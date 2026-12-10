//! Counts, repetition, and the Helix tutorial verbs (#296).
//!
//! `3w`, `.`, `%`, `x`, `J`, `r`, `>`, `<`, `C-a` — the verbs a Helix hand
//! reaches for, plus the count that prefixes them.

use super::*;

/// **The width vim's `gq` fills to** with its factory `textwidth` of 0:
/// 「the screen width, with a maximum width of 79」 (`:h gq`). A terminal
/// narrower than that is rare enough that the maximum is the answer.
const VIM_TEXT_WIDTH: usize = 79;

/// **The width helix's `:reflow` fills to** without an argument: its
/// factory `text-width`.
pub(super) const HELIX_TEXT_WIDTH: usize = 80;

impl Editor {
    // ---- Counts, repetition, and the Helix tutorial verbs -----------------

    /// Enter Insert mode, starting a fresh recording for `.` to replay.
    pub(super) fn enter_insert(&mut self) {
        // A locked buffer does not get an Insert mode to type into
        // (Feature #213). Refusing here rather than at each keystroke is the
        // difference between 「只讀」 once and a status line that says it forty
        // times while the writer works out that nothing is going in.
        if self.refuse_readonly() {
            return;
        }
        // **A record over several lines is editable**: the caret and the span
        // it edits are both the *value* ([`Editor::value_span`]), so typing
        // does not land in front of the opening `"` — which would turn
        // `alpha,"first line` into `alpha,ZZ"first line` and stop the record
        // parsing.
        // 延伸模式 is left at the door. It is a *mode* kept outside `Mode`, so
        // every operation would have to remember to clear it — else `v i X Esc`
        // comes back to Normal still extending, and the next `j` grows a
        // selection instead of moving.
        self.extend = false;
        self.edit_was_insert = true;
        self.insert_recording.clear();
        self.fresh_indent = None;
        let here = (self.current_buffer().id(), self.current_buffer().revision());
        self.insert_untouched = (here == self.edit_revision).then_some(here);
        // Warning: **没花掉的插入計數在這裏清**。回 Normal 的路不止 `Esc` 那一條
        // （`show_buffer` 就是一條），只在 `Esc` 那一臂清的話，一個没走完的 `5i`
        // 會把那個 5 記到下一次插入上——下一次打一個字就
        // 變成五個。進門清，比每一條出門的路都清一遍可靠。
        self.insert_again = 0;
        self.opened_past_the_end = false;
        self.lent_past_the_end = None;
        self.insert_opened = None;
        // 出門退不退那一格，由進門的那一個鍵說（`a` 說退）——所以進門先清。
        self.restore_caret = false;
        self.insert_keeps_tail = false;
        self.windows_selecting = false;
        // 覆寫是 `R` 自己打開的，別的入口一律是普通插入。
        self.overwriting = false;
        self.overwritten.clear();
        self.reference = None;
        self.insert_began = Some(self.sel.head());
        self.insert_restart = None;
        self.mode = Mode::Insert;
    }

    /// **出插入態的時候光標往回退一格**（兩個神諭量出來的）。
    ///
    /// 這一條不是「對齊哪一邊」的取捨：`a` 打完按 `Esc`，**vim 與 helix 的答案是同
    /// 一個**——回到剛纔站的那個字上。一步都不退的話，行末 `a` `Esc` 之後光標停在
    /// 最後一個字**之外**，狀態欄報的 `字` 比那一行的字數還大一個，再按 `l` 直接跳
    /// 到下一行，`d` 吃掉的是換行符。行中也一樣偏右一格（插點在 `c` 上 `a` `Esc`，
    /// 兩家都回 `c`）。
    ///
    /// 兩套鍵位的規矩不同，都是量出來的：
    ///
    /// | | 退不退 |
    /// | --- | --- |
    /// | vim | **無條件退一格**（`a` `A` `i` `o` `R` 都退，列 1 上不動） |
    /// | helix | 只有 `a` 退（`restore_cursor`）；`A` 停在行尾那一格 |
    ///
    /// Warning: **格子裏不許退出那一格。** 表格的插入態是按單元格劃界的
    /// （[`Editor::insert_bounds`]），退到格子的左牆為止——不然 `a` 打完一個格子，
    /// 光標就落進左邊那一格的字裏了。
    pub(super) fn step_back_out_of_insert(&mut self) {
        let back = self.keymap_rules().step_back_after_insert || self.restore_caret;
        let keeping = std::mem::take(&mut self.keep_anchor_while_inserting);
        self.restore_caret = false;
        // `i`'s selection: the far end goes back from the gap after the last
        // character to the character itself (see `insert_keeps_tail`).
        if std::mem::take(&mut self.insert_keeps_tail) {
            let rope = self.current_buffer().rope().clone();
            self.sel.map(|one| match one.anchor > one.head {
                true => crate::selection::Range {
                    anchor: motion::prev_grapheme(&rope, one.anchor).max(one.head),
                    ..one
                },
                false => one,
            });
        }
        if !back {
            return;
        }
        // **Every selection steps back, not the primary alone** (measured
        // against helix 25.07.1: `C` `a` `X` `Esc` gives every selection `aX`).
        // Helix's `enter_normal_mode` transforms the whole selection. A grid
        // never holds several selections (`can_be_plural`), so the cell's
        // wall below concerns the single one only.
        if self.sel.is_plural() {
            let rope = self.current_buffer().rope().clone();
            self.sel.map(|one| {
                let stepped = motion::left(&rope, one.head);
                match keeping && stepped >= one.anchor {
                    true => crate::selection::Range {
                        head: stepped,
                        goal: None,
                        ..one
                    },
                    false => crate::selection::Range::at(stepped),
                }
            });
            return;
        }
        let stepped = motion::left(self.current_buffer().rope(), self.sel.head());
        let stepped = match self.insert_bounds() {
            Some((start, _)) => stepped.max(start),
            None => stepped,
        };
        // **留住錨點的那一趟，出門只動頭**：剛打的那一段連同原來那個字就是新的
        // 選區（照 helix 的 `restore_cursor`）。退到錨點前面就塌回一
        // 點——刪回頭了，選區没有東西可圈。
        match keeping && stepped >= self.sel.anchor() {
            true => self.sel.set_head(stepped),
            false => self.set_cursor(stepped),
        }
    }

    /// **An insert key, with `i`'s selection carried along**.
    ///
    /// Typing shifts it in [`Self::insert_str`]; this answers the rest. A
    /// deletion before it shifts it back by what went, but not behind the
    /// caret; a move that changes no text drops it, as helix's `i` then `→`
    /// leaves one cursor.
    pub(super) fn insert_key_carrying_the_tail(&mut self, key: crate::input::Key) {
        if !self.insert_keeps_tail {
            return self.on_insert_key(key);
        }
        let (tail, head) = (self.sel.anchor(), self.sel.head());
        let before = self.current_buffer().rope().len_chars();
        self.on_insert_key(key);
        // A closer stepped over moved the caret and wrote nothing: the kept
        // tail stays where it is.
        if tail <= head || self.mode != Mode::Insert || self.stepped_over {
            return;
        }
        let after = self.current_buffer().rope().len_chars();
        let now = self.sel.head();
        if after == before {
            if now != head {
                self.sel.set_anchor(now);
            }
            return;
        }
        let moved = tail as isize + after as isize - before as isize;
        self.sel.set_anchor((moved.max(0) as usize).max(now));
    }

    /// Take the pending count prefix, defaulting to one.
    pub(super) fn take_count(&mut self) -> usize {
        self.count.take().unwrap_or(1).max(1)
    }

    /// Run `action` `n` times — how a count prefix is applied to a motion or an
    /// edit. Stops early once the action stops moving the cursor, so `999j` at
    /// the end of the buffer costs one step rather than a thousand.
    pub(super) fn repeat(&mut self, n: usize, mut action: impl FnMut(&mut Self)) {
        // **A count is one command.** The first pass announces the undo point
        // the whole run goes back to; the rest are the same command still
        // running, so their announcements are suppressed (#323). Without this
        // `100p` took a hundred presses of `u` to take back one keystroke.
        let mut group: Option<bool> = None;
        for _ in 0..n {
            let (before, anchor) = (self.sel.head(), self.sel.anchor());
            // Warning: **The buffer's revision, not its length**. A join swaps
            // one `\n` for one space and leaves the cursor on the seam, so by
            // length and position it looks like nothing happened, and `4J` with
            // the cursor on the line break would join once and stop. The revision moves on every edit, however it nets out.
            let revision = self.current_buffer().revision();
            action(self);
            if self.sel.head() == before
                && self.sel.anchor() == anchor
                && self.current_buffer().revision() == revision
            {
                break;
            }
            group.get_or_insert_with(|| self.current_buffer_mut().begin_undo_group());
        }
        if let Some(was) = group {
            self.current_buffer_mut().end_undo_group(was);
        }
    }

    /// The ceiling on a count that **writes**.
    ///
    /// A motion may be handed a million and cost almost nothing: it walks to
    /// the end of the buffer and [`Editor::repeat`] breaks. An edit has no such
    /// floor — every pass really does its work, so `1000000p` is a million
    /// pastes, a million undo snapshots, and a buffer that grows until the
    /// process dies (#318). Ten thousand is far above any count a hand types
    /// on purpose and far below the count that hangs the editor.
    pub(super) const WRITING_MAX: usize = 10_000;

    /// [`Editor::repeat`], for an action that changes the text.
    ///
    /// Clips the count to [`Editor::WRITING_MAX`] and **says so** — a silently
    /// shortened `50000p` would look like a paste that lost half its work.
    pub(super) fn repeat_writing(&mut self, n: usize, action: impl FnMut(&mut Self)) {
        self.repeat(n.min(Self::WRITING_MAX), action);
        // After, not before: the notice is the one thing the writer has to
        // read, and an action that sets its own status would bury it.
        if n > Self::WRITING_MAX {
            self.status = say!("count.writing-ceiling", Self::WRITING_MAX);
        }
    }

    /// Select the whole buffer (Helix `%`).
    ///
    /// Warning: **收成一段，不是把主選區撐大**。
    ///
    /// `set_anchor`/`set_head` 問的永遠是主選區，所以撐大的話 `CC` 之後按 `%`，手上是
    /// **三段**：一段蓋住全檔，兩段是舊的、躲在它裏面。接着按 `d`，`edit_each` 逐段
    /// 做——第一段把整檔刪光，輪到第二段的時候它指着已經不存在的地方，`apply` 裏的
    /// `next_grapheme` 當場 panic。
    ///
    /// 而且就算不崩，「全選」之後還剩三段也說不通：`%` 這個字的意思就是「這一份，一
    /// 段」。helix 的 `select_all` 同樣是造一段新的，不是改舊的。
    pub(super) fn select_all(&mut self) {
        let rope = self.current_buffer().rope();
        // On the last grapheme, not one past it: the selection now covers the
        // grapheme the cursor is on.
        let last = motion::prev_grapheme(rope, rope.len_chars());
        self.sel = crate::selection::Selections::one(crate::selection::Range {
            anchor: 0,
            head: last,
            goal: None,
            goal_slot: None,
        });
    }

    /// Grow the selection outward to whole lines (Helix `X`).
    pub(super) fn extend_to_line_bounds(&mut self) {
        let (start, end) = self.selection();
        let rope = self.current_buffer().rope();
        let first = rope.char_to_line(start);
        let last = rope.char_to_line(end.saturating_sub(1).max(start));
        let head = rope.line_to_char(first);
        let tail = if last + 1 < rope.len_lines() {
            rope.line_to_char(last + 1)
        } else {
            rope.len_chars()
        };
        let tail = motion::prev_grapheme(rope, tail).max(head);
        self.sel.set_anchor(head);
        self.sel.set_head(tail);
    }

    /// **縮到整行**（`A-x`，helix 的 `shrink_to_line_bounds`）——`X` 的反面。
    ///
    /// 逐條照 helix（`helix-term/src/commands.rs` 的 `shrink_to_line_bounds`）：
    /// 跨不過一行的選區**一個字都不動**（它自己的註釋說，那是為了不必為那一種
    /// 另寫一套規矩）；跨得過的，開頭不在行首就挪到下一行的行首，末尾不在行尾
    /// 就退到上一行。方向留着。
    pub(super) fn shrink_to_line_bounds(&mut self) {
        let rope = self.current_buffer().rope().clone();
        self.sel.map(|one| {
            let (from, to) = one.span();
            let first = rope.char_to_line(from);
            let last = rope.char_to_line(to.min(rope.len_chars()));
            if first == last {
                return one;
            }
            let mut start = rope.line_to_char(first);
            let mut end = rope.line_to_char((last + 1).min(rope.len_lines()));
            if start != from {
                start = rope.line_to_char((first + 1).min(rope.len_lines()));
            }
            // Warning: **`to + 1`，不是 `to`**。helix 的 `if end != range.to()` 裏
            // `range.to()` 是**半開**的上界，這個倉的 `span().1` 是最後那個字符
            // **自己**。差一格的話這個條件恆真——「末尾已經落在行界上」那條路一次都
            // 走不到，每一次都退掉最後一行：`xx` 選整整兩行之後 `A-x` 只剩第一行，
            // 而 helix 一個字都不動。
            if end != to + 1 {
                end = rope.line_to_char(last);
            }
            let (start, end) = (start.min(end), start.max(end));
            // Warning: **這個倉的 `head` 停在最後那個字上**，不是它後面一格——helix 的
            // `Range` 是半開的。`extend_to_line_bounds` 也在這一步退一個字素。
            let end = motion::prev_grapheme(&rope, end).max(start);
            match one.anchor <= one.head {
                true => crate::selection::Range {
                    anchor: start,
                    head: end,
                    ..one
                },
                false => crate::selection::Range {
                    anchor: end,
                    head: start,
                    ..one
                },
            }
        });
        self.clamp_cursor();
    }

    /// Join the line below onto this one (Helix `J`).
    ///
    /// Helix always inserts a space; yumete does not put one between two
    /// full-width characters, because in CJK prose a line break carries no
    /// space and joining two 漢字 with one would insert text nobody ever
    /// typed. Between Latin words the space is kept.
    ///
    /// **vim's `gJ`: join, adding no space and removing no whitespace**
    /// (`:h gJ`).
    ///
    /// [`Self::join_lines`] works the seam out: a space between Latin words,
    /// none between two 漢字, and the next line's indent swallowed. The whole
    /// point of vim's `gJ` is to have **none of that** — the line break comes
    /// out and not another byte moves. Writing prose, that says 「these two
    /// lines were always one line; I broke it by hand」.
    pub(super) fn join_lines_raw(&mut self) {
        if self.refuse_readonly() {
            return;
        }
        let rope = self.current_buffer().rope();
        let (start, _) = self.selection();
        let line = rope.char_to_line(start);
        if line >= motion::last_line(rope) {
            return;
        }
        let seam = motion::line_end(rope, start);
        // **The whole break, not one character of it** — a CRLF pair is one
        // break, and `seam + 1` would leave its `\n` behind.
        let past = motion::past_the_break(rope, start);
        self.snapshot();
        let _ = self.current_buffer_mut().replace(seam..past, "");
        let at = seam.min(self.current_buffer().rope().len_chars());
        self.sel.set_head(at);
        self.sel.set_anchor(at);
    }

    pub(super) fn join_lines(&mut self) {
        if self.refuse_readonly() {
            return;
        }
        let rope = self.current_buffer().rope();
        // The *selection's* first line, not the cursor's: `x` parks the cursor
        // on the line after the one it selected, so joining from the cursor
        // joined the wrong pair — and after `xxx` joined nothing at all.
        let (start, _) = self.selection();
        let line = rope.char_to_line(start);
        if line >= motion::last_line(rope) {
            return;
        }
        let len = rope.len_chars();
        let blank = |c: char| matches!(c, ' ' | '\t' | '\u{3000}');
        // Swallow the break and any indentation that follows it. **The break
        // may be two characters**, so this is asked for rather than counted:
        // on a CRLF file `line_end + 1` landed between the `\r` and the `\n`,
        // and the `\n` then read as 「the next line is blank」 below.
        let mut next = motion::past_the_break(rope, start);
        while next < len && blank(rope.char(next)) {
            next += 1;
        }
        // **…and the blanks in front of it** (#326). A seam beginning at
        // `line_end` would keep the two spaces of `"  \n漢字"` and take a
        // third from the `_` arm below. A line's trailing blanks are not text
        // a reader typed on purpose — they are what a break was standing in
        // for — and left there they defeat the wide/wide rule: the character
        // before the seam is a space, not the 漢字 the eye sees there.
        let head = motion::line_start(rope, start);
        let mut end = motion::line_end(rope, start);
        while end > head && blank(rope.char(end - 1)) {
            end -= 1;
        }
        let before = (end > head).then(|| rope.char(end - 1));
        let after = (next < len).then(|| rope.char(next));
        // **接縫是一支一支寫出來的，不是從 `_` 掉出來的**（#326）。
        let glue = match (before, after) {
            // 一頭是空的——行首或檔尾——就没有接縫可言。
            (None, _) | (_, None) => "",
            // Warning: **下一行是空行，也没有接縫**（拿 nvim 比過）。空行在這裏露面
            // 的樣子是一個換行符，而它既不是全角也不是空白，掉進底下那個 `_` 的話
            // `first\n\nsecond` 併出來是 `first \n` ——**行尾多一個誰也没打過的
            // 空格**，而 nvim 併出來的是乾淨的 `first`。
            (_, Some('\n' | '\r')) => "",
            // 兩邊都是全角：中文行末本來就不帶空格，補一個就是插進了没人打過
            // 的字。
            (Some(a), Some(b)) if is_wide(a) && is_wide(b) => "",
            // 一頭全角一頭半角：`hello 漢字` 讀得順，這是有意的。
            // 兩頭都是半角：拉丁詞之間本來就要一個空格。
            _ => " ",
        };
        // **The marks on the line joined go onto the joined line**, past the
        // seam (vim's `do_join` moves them before it deletes the line), a
        // line of nothing but blanks among them.
        let carried: Vec<(char, crate::buffer::NamedMark)> = match self.as_vim() {
            true => {
                let below = rope.line_to_char(line + 1);
                let taken = next - below;
                let seam = end - head + glue.chars().count();
                self.current_buffer()
                    .named_marks()
                    .filter(|(_, mark)| mark.place.0 == line + 1)
                    .map(|(name, mark)| {
                        let column = seam + mark.place.1.saturating_sub(taken);
                        (
                            name,
                            crate::buffer::NamedMark {
                                place: (line, column),
                                ..mark
                            },
                        )
                    })
                    .collect()
            }
            false => Vec::new(),
        };
        self.snapshot();
        let done = self.current_buffer_mut().replace(end..next, glue);
        if !self.applied(done) {
            return;
        }
        for (name, mark) in carried {
            self.current_buffer_mut().set_named_mark(name, Some(mark));
        }
        // **`A-J` 選中補出來的那一格**（helix 的 `join_selections_space`）。
        // 接縫是算出來的，所以人看不見補了没有——選中它就看得見了，而且要改成
        // 別的（換行、全角空格）當場就打得掉。接縫是空的就退回原來那樣，收成一點。
        match self.select_the_seam && !glue.is_empty() {
            true => {
                self.sel.set_anchor(end);
                self.sel.set_head(end + glue.chars().count() - 1);
            }
            false => {
                self.sel.set_head(end);
                self.sel.set_anchor(end);
            }
        }
        self.clamp_cursor();
    }

    /// **vim's `gq`**: the selected lines filled to vim's width, or this
    /// file's `tw` (see
    /// [`crate::reflow::fill_like_vim`]), and the cursor on the first non-blank
    /// of the last line written, where vim leaves it. The caller has taken the
    /// undo point.
    pub(super) fn fill_selected_lines(&mut self) {
        if self.refuse_readonly() {
            return;
        }
        let (start, end) = self.selection();
        let rope = self.current_buffer().rope();
        let first = rope.char_to_line(start);
        let last = rope.char_to_line(end.saturating_sub(1).max(start));
        let lines: Vec<String> = (first..=last).map(|n| motion::line_text(rope, n)).collect();
        // **This file's `tw` is vim's `textwidth`**: a modeline's or `:set`'s
        // width, and 0 is vim's 0, the factory width.
        let width = self
            .text_width()
            .filter(|w| *w > 0)
            .unwrap_or(VIM_TEXT_WIDTH);
        let filled = crate::reflow::fill_like_vim(&lines, width, self.writes_code());
        let from = rope.line_to_char(first);
        let to = motion::line_end(rope, rope.line_to_char(last));
        let text = filled.join(self.current_buffer().ending());
        if rope.slice(from..to) != text.as_str() {
            let done = self.current_buffer_mut().replace(from..to, &text);
            if !self.applied(done) {
                return;
            }
        }
        let line = first + filled.len().saturating_sub(1);
        let rope = self.current_buffer().rope();
        let lead = motion::line_text(rope, line)
            .chars()
            .take_while(|c| c.is_whitespace())
            .count();
        let at = rope.line_to_char(line) + lead;
        self.sel.set_head(at);
        self.sel.set_anchor(at);
        self.refresh_goal_column();
        self.clamp_cursor();
    }

    /// `[editor] line_numbers`, as the config set it — the baseline a
    /// session's `:line-numbers` sits over.
    pub fn set_line_numbers_baseline(&mut self, mode: crate::editor::LineNumbers) {
        self.line_numbers_baseline = mode;
    }

    /// What `:line-numbers` chose this session, if anything.
    pub fn line_numbers_chosen(&self) -> Option<crate::editor::LineNumbers> {
        self.line_numbers_chosen
    }

    /// How lines are numbered now: the session's choice over the config's.
    pub fn line_numbers(&self) -> crate::editor::LineNumbers {
        self.line_numbers_chosen
            .unwrap_or(self.line_numbers_baseline)
    }

    /// `[editor] hard_wrap`, as the config set it.
    pub fn set_hard_wrap(&mut self, width: usize) {
        self.hard_wrap = width;
    }

    /// The width `:hard-wrap` fills to: this buffer's own (a modeline's
    /// `tw`, an `.editorconfig`'s `max_line_length`), else the config's.
    pub fn hard_wrap(&self) -> usize {
        self.text_width().unwrap_or(self.hard_wrap)
    }

    /// **`:hard-wrap [N]`**: the selected lines, or the unit
    /// under the cursor, re-filled under the syntax's rules
    /// ([`crate::hardwrap`]); `0` joins each unit into one line. With no
    /// width and none set, it says so and changes nothing.
    pub(super) fn hard_wrap_lines(&mut self, asked: Option<usize>) {
        if self.refuse_readonly() {
            return;
        }
        let width = match asked {
            Some(w) => w,
            None if self.hard_wrap() > 0 => self.hard_wrap(),
            None => {
                self.status = say!("hard-wrap.unset");
                return;
            }
        };
        let syntax = self.current_buffer().syntax();
        let rope = self.current_buffer().rope();
        let all: Vec<String> = (0..rope.len_lines())
            .map(|n| motion::line_text(rope, n))
            .collect();
        let (first, last) = match self.has_selection() {
            true => {
                let (start, end) = self.selection();
                (
                    rope.char_to_line(start),
                    rope.char_to_line(end.saturating_sub(1).max(start)),
                )
            }
            false => {
                let here = rope.char_to_line(self.sel.head());
                match crate::hardwrap::unit_around(&all, syntax, here) {
                    Some(range) => (range.start, range.end - 1),
                    None => {
                        self.status = say!("hard-wrap.nothing");
                        return;
                    }
                }
            }
        };
        let last = last.min(all.len().saturating_sub(1));
        let lines = &all[first..=last];
        let filled = crate::hardwrap::hard_wrap_within(&all, syntax, width, first..last + 1);
        let from = rope.line_to_char(first);
        let to = motion::line_end(rope, rope.line_to_char(last));
        let text = filled.join(self.current_buffer().ending());
        if rope.slice(from..to) != text.as_str() {
            self.snapshot();
            let done = self.current_buffer_mut().replace(from..to, &text);
            if !self.applied(done) {
                return;
            }
        }
        self.status = match width {
            0 => say!("hard-wrap.joined", lines.len(), filled.len()),
            w => say!("hard-wrap.done", lines.len(), filled.len(), w),
        };
        let rope = self.current_buffer().rope();
        let lead = motion::line_text(rope, first)
            .chars()
            .take_while(|c| c.is_whitespace())
            .count();
        let at = rope.line_to_char(first) + lead;
        self.sel.set_head(at);
        self.sel.set_anchor(at);
        self.refresh_goal_column();
        self.clamp_cursor();
    }

    /// **helix's `:reflow`**: the selection refilled to `width` (see
    /// [`crate::reflow::refill_like_helix`]), and selected again, as helix
    /// leaves it. The breaks it writes are the file's own (#309).
    pub(super) fn reflow_selection(&mut self, width: usize) {
        if self.refuse_readonly() {
            return;
        }
        let (start, end) = self.selection();
        let end = end.min(self.current_buffer().char_count());
        if start >= end {
            return;
        }
        let text = self.current_buffer().rope().slice(start..end).to_string();
        let filled = crate::reflow::refill_like_helix(&text, width.max(1))
            .replace('\n', self.current_buffer().ending());
        if filled == text {
            return;
        }
        self.snapshot();
        if !self.overwrite(start, end, &filled) {
            return;
        }
        let end = start + filled.chars().count();
        self.sel.set_anchor(start);
        self.sel
            .set_head(motion::prev_grapheme(self.current_buffer().rope(), end).max(start));
    }

    /// **mini.splitjoin's `gS`**: the innermost `()` `[]` `{}`
    /// around the cursor, one item per line if it is on one line, back onto
    /// one line if it is not.
    ///
    /// As mini's: the items are split after each comma not inside a nested
    /// bracket or a string, one indent in from the opener's line, the closer
    /// on a line of its own at the opener's indent, no comma added. Joining
    /// trims every line and puts one space between them, no padding inside
    /// the brackets. Full-width （） are left alone: they are prose.
    pub(super) fn split_join_here(&mut self) {
        if self.refuse_readonly() {
            return;
        }
        let rope = self.current_buffer().rope();
        let caret = self.caret();
        let Some((open, close)) = [('(', ')'), ('[', ']'), ('{', '}')]
            .into_iter()
            .filter_map(|(o, c)| super::surrounding(rope, caret, o, c))
            .max_by_key(|&(start, _)| start)
        else {
            self.status = say!("edit.no-brackets-to-split");
            return;
        };
        let inner: Vec<char> = rope.slice(open + 1..close).chars().collect();
        let ending = self.current_buffer().ending().to_string();
        let new = match rope.char_to_line(open) == rope.char_to_line(close) {
            true => {
                let pieces = split_items(&inner);
                if pieces.is_empty() {
                    self.status = say!("edit.no-brackets-to-split");
                    return;
                }
                let line = rope.line(rope.char_to_line(open)).to_string();
                let indent: String = line
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .collect();
                let deeper = format!("{indent}{}", self.indent_unit(&indent));
                let mut out = String::new();
                for piece in pieces {
                    out.push_str(&ending);
                    out.push_str(&deeper);
                    out.push_str(&piece);
                }
                out.push_str(&ending);
                out.push_str(&indent);
                out
            }
            false => {
                let text: String = inner.iter().collect();
                text.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        };
        let was: String = inner.iter().collect();
        if new == was {
            return;
        }
        self.snapshot();
        if !self.overwrite(open + 1, close, &new) {
            return;
        }
        self.sel.set_anchor(open);
        self.sel.set_head(open);
    }

    /// **mini.align, as a command** (`:align =`): the selected
    /// lines lined up on the first `sign` in each, the parts before it
    /// padded to one display width, one space on either side of it.
    ///
    /// As mini.align's `=` preset, `=` takes the run it stands in (`+=`,
    /// `==`, `=>`, `<=`) as one sign. Lines without the sign are left as
    /// they are. Under helix `s=` then `&` does it with the keys; this is
    /// the way under vim, where `ga` is vim's own.
    pub(super) fn align_lines(&mut self, sign: &str) {
        if self.refuse_readonly() || sign.is_empty() {
            return;
        }
        let rope = self.current_buffer().rope();
        let (start, end) = self.selection();
        let first = rope.char_to_line(start);
        let last = rope.char_to_line(end.saturating_sub(1).max(start));
        let from = rope.line_to_char(first);
        let to = rope.line_to_char(last) + rope.line(last).len_chars();
        let lines: Vec<String> = (first..=last).map(|n| rope.line(n).to_string()).collect();
        let found: Vec<Option<(usize, usize)>> =
            lines.iter().map(|line| find_the_sign(line, sign)).collect();
        if found.iter().flatten().count() < 2 {
            self.status = say!("edit.nothing-to-align", sign);
            return;
        }
        let width = lines
            .iter()
            .zip(&found)
            .filter_map(|(line, at)| at.map(|(a, _)| yumete_cjk::str_width(line[..a].trim_end())))
            .max()
            .unwrap_or(0);
        // **A full-width sign takes no spaces**: Chinese puts none around
        // its own punctuation, and the padding is in full-width spaces, as
        // `姓　　名：` is lined up by hand; a half column left over is one
        // ASCII space.
        let wide = sign
            .chars()
            .all(|c| yumete_cjk::str_width(c.encode_utf8(&mut [0; 4])) == 2);
        let mut out = String::new();
        for (line, at) in lines.iter().zip(&found) {
            match *at {
                Some((a, b)) => {
                    let left = line[..a].trim_end();
                    let pad = width - yumete_cjk::str_width(left);
                    let rest = line[b..].trim_start_matches([' ', '\t']);
                    out.push_str(left);
                    match wide {
                        true => {
                            out.push_str(&"\u{3000}".repeat(pad / 2));
                            out.push_str(&" ".repeat(pad % 2));
                        }
                        false => {
                            out.push_str(&" ".repeat(pad));
                            out.push(' ');
                        }
                    }
                    out.push_str(&line[a..b]);
                    if !wide && !rest.is_empty() && !rest.starts_with(['\n', '\r']) {
                        out.push(' ');
                    }
                    out.push_str(rest);
                }
                None => out.push_str(line),
            }
        }
        let was: String = lines.concat();
        if out == was {
            return;
        }
        self.snapshot();
        if !self.overwrite(from, to, &out) {
            return;
        }
        self.clamp_cursor();
    }

    /// **`:sort`**: with several selections helix's, their texts sorted among
    /// themselves ([`Self::sort_selections`]); with one, vim's `:sort` on the
    /// lines it covers, or on the whole buffer when nothing is selected.
    ///
    /// By code point, as both of them compare: a run of 漢字 comes out in
    /// Unicode order, not by reading or by stroke. The sort is stable, so
    /// lines equal under `insensitive` keep their order, as vim's `:sort i`
    /// and helix's `-i` keep it.
    ///
    /// A range written in front (`:%sort`, `:2-5sort`, `:2,3sort`) takes the
    /// place of the selection; a list of lines (`,`) sorts those lines among
    /// their own places, the ones between left alone.
    pub(super) fn sort(
        &mut self,
        how: crate::command::SortHow,
        rows: Option<crate::command::Rows>,
    ) {
        if self.refuse_readonly() {
            return;
        }
        if rows.is_none() && self.sel.is_plural() {
            self.sort_selections(how);
            return;
        }
        let rope = self.current_buffer().rope();
        // The line after the last newline is no line when it is empty.
        let lines = match rope.len_lines() > 1 && rope.line(rope.len_lines() - 1).len_chars() == 0 {
            true => rope.len_lines() - 1,
            false => rope.len_lines(),
        };
        let chosen: Vec<usize> = match rows {
            Some(rows) => match self.substitution_rows(rows) {
                Ok(super::Chosen::Span(a, b)) => (a..=b).collect(),
                Ok(super::Chosen::These(mut these)) => {
                    these.sort_unstable();
                    these.dedup();
                    these
                }
                Err(why) => {
                    self.status = why;
                    return;
                }
            },
            None => match self.has_selection() {
                true => {
                    let (start, end) = self.selection();
                    (rope.char_to_line(start)..=rope.char_to_line(end.saturating_sub(1).max(start)))
                        .collect()
                }
                false => (0..lines.max(1)).collect(),
            },
        };
        let chosen: Vec<usize> = chosen.into_iter().filter(|&n| n < lines.max(1)).collect();
        let (Some(&first), Some(&last)) = (chosen.first(), chosen.last()) else {
            return;
        };
        let rope = self.current_buffer().rope();
        let from = rope.line_to_char(first);
        let to = rope.line_to_char(last) + rope.line(last).len_chars();
        let was: String = rope.slice(from..to).chars().collect();
        let ended = was.ends_with('\n');
        let text_of = |n: usize| {
            rope.line(n)
                .to_string()
                .trim_end_matches(['\n', '\r'])
                .to_string()
        };
        let mut sorted: Vec<String> = chosen.iter().map(|&n| text_of(n)).collect();
        sort_lines(&mut sorted, how);
        // The lines between a list's lines stay; a listed line with no text
        // left for it (`u` took its twin) goes.
        let mut sorted = sorted.into_iter();
        let out_rows: Vec<String> = (first..=last)
            .filter_map(|n| match chosen.binary_search(&n) {
                Ok(_) => sorted.next(),
                Err(_) => Some(text_of(n)),
            })
            .collect();
        let ending = self.current_buffer().ending().to_string();
        let mut out = out_rows.join(&ending);
        if ended {
            out.push_str(&ending);
        }
        if out == was {
            return;
        }
        self.snapshot();
        if !self.overwrite(from, to, &out) {
            return;
        }
        // vim's `'[` and `']` are the range's first and last lines, at their
        // starts (measured in nvim).
        let rope = self.current_buffer().rope();
        let last = first + out_rows.len().saturating_sub(1);
        let last_start = rope.line_to_char(last.min(motion::last_line(rope)));
        self.current_buffer_mut().set_change_span(from, last_start);
        // vim leaves the cursor at the start of the range.
        self.sel.set_anchor(from);
        self.sel.set_head(from);
        self.clamp_cursor();
        self.refresh_goal_column();
    }

    /// Rewrite every character of the selection through `f` (`~`, `` ` ``).
    pub(super) fn map_selection(&mut self, f: impl Fn(char) -> String) {
        let (start, selected) = self.selection();
        let collapsed = selected == start;
        let end = if collapsed {
            motion::right(self.current_buffer().rope(), start).max(start + 1)
        } else {
            selected
        };
        let end = end.min(self.current_buffer().char_count());
        if start >= end {
            return;
        }
        // **A case change may be more than one character** (#325). `ﬁ`
        // upper-cases to `FI`, `ß` to `SS`, and taking only the first of them
        // — which is what a `char -> char` signature forces — would delete the
        // rest, silently: `ﬁ` would come back `F` and `ß` `S`. Ligatures
        // pasted out of a PDF and German `ß` are ordinary in an English
        // manuscript.
        let text: String = self
            .current_buffer()
            .rope()
            .slice(start..end)
            .chars()
            .map(f)
            .collect();
        self.snapshot();
        if !self.overwrite_in_place(start, end, &text) {
            return;
        }
        // …so the selection is measured off what was written, not off what
        // was there.
        let end = start + text.chars().count();
        // The head sits on the selection's last grapheme, not one past it: the
        // selection covers the cursor's own grapheme, so a head at `end` would
        // put the *next* character inside the highlight — and the next edit
        // would take one more than the highlight showed.
        self.sel.set_anchor(start);
        self.sel
            .set_head(motion::prev_grapheme(self.current_buffer().rope(), end).max(start));
    }

    /// Overwrite every character of the selection with `c` (Helix `r`).
    ///
    /// The selection keeps its length — this writes over the text rather than
    /// replacing it with one character — so `r` on a selected word turns the
    /// whole word into that character, one for one.
    /// **`r` and the key after it**. Under the vim keymap a count
    /// writes over that many characters of the line, failing (changing
    /// nothing) when the line has fewer, and `r<Enter>` turns them into one
    /// line break (`:h r`, measured against nvim). Otherwise it is helix's
    /// `r`: every character of the selection.
    pub(super) fn replace_by_key(&mut self, c: char) {
        let count = self.operator_count.take().unwrap_or(1).max(1);
        // vim's `r` writes on the line a closed fold hides the cursor on.
        if !self.extend {
            self.stand_where_hidden(true);
        }
        if !self.keymap_rules().replace_from_caret {
            return self.replace_chars(c);
        }
        // Visual `r` writes over the selection and leaves Visual mode, the
        // cursor at its start (`:h v_r`).
        if self.extend {
            // The character can come as a commit of the input method, not
            // through the Normal key that names this start for every verb.
            let lands = self.vim_visual_start();
            if self.vim_lines {
                self.extend_to_line_bounds();
                self.vim_lines = false;
            }
            let start = self.selection().0;
            let was = std::mem::replace(&mut self.undo_lands_at, lands);
            self.replace_chars(c);
            self.undo_lands_at = was;
            self.extend = false;
            self.sel.set_anchor(start);
            self.sel.set_head(start);
            self.clamp_cursor();
            return;
        }
        let rope = self.current_buffer().rope();
        let head = self.sel.head();
        if head >= rope.len_chars() || matches!(rope.char(head), '\n' | '\r') {
            return;
        }
        let last = motion::line_last(rope, head);
        let mut end = head;
        for _ in 1..count {
            let next = motion::next_grapheme(rope, end);
            if next > last {
                return;
            }
            end = next;
        }
        if c == '\n' {
            // The file's own line ending: a CRLF file gets `\r\n`.
            let ending = self.current_buffer().ending().to_string();
            let stop = motion::next_grapheme(rope, end);
            self.snapshot();
            if self.overwrite(head, stop, &ending) {
                let after = head + ending.chars().count();
                self.sel.set_anchor(after);
                self.sel.set_head(after);
                self.clamp_cursor();
            }
            return;
        }
        // Head at the start, so the undo point remembers the start and `u`
        // lands there, as in vim (`w3rXu` stands on the first one).
        self.sel.set_anchor(end);
        self.sel.set_head(head);
        self.replace_chars(c);
        // The cursor ends on the last character written, as vim leaves it,
        // and `j` then keeps that column (nvim: `3rXj` stands on column 2).
        let at = self.sel.head();
        self.sel.set_anchor(at);
        self.clamp_cursor();
        self.refresh_goal_column();
    }

    pub(super) fn replace_chars(&mut self, c: char) {
        let (start, end) = self.selection();
        let end = end.min(self.current_buffer().char_count());
        if start >= end {
            return;
        }
        // Over the *characters*, not over the range: a line ending is not a
        // character you meant to write over. `x` selects a line including its
        // newline, so over the range `x r Z` would run the line into the next
        // one — a lost paragraph, silently, from two keys that mean "blank
        // this out".
        // **One grapheme in, one out** (#324). Over `chars()` this would write
        // a `Z` per *code point*, so `r Z` on a ZWJ family emoji would lay down
        // five of them, and on a decomposed か (か + U+3099) two. `h` and `l` walk
        // by grapheme, so what a writer selected was one glyph and what they
        // got back was however many code points happened to be inside it —
        // and NFD Japanese and emoji are ordinary in a mixed manuscript.
        let slice = self.current_buffer().rope().slice(start..end).to_string();
        // `r<Enter>` writes the file's own line ending, not LF in CRLF.
        let ending = self.current_buffer().ending().to_string();
        let text: String = yumete_cjk::graphemes(&slice)
            .map(|had| match had.starts_with(['\n', '\r']) {
                // A line ending is not a character anybody meant to write
                // over: `x` selects a line including its newline, and `x r Z`
                // must not run the line into the next one.
                true => had.to_string(),
                false if c == '\n' => ending.clone(),
                false => c.to_string(),
            })
            .collect();
        self.snapshot();
        if !self.overwrite_in_place(start, end, &text) {
            return;
        }
        // The selection is what it was: `r` writes over the text without moving
        // through it, so `r` then `l` steps one character, not two.
        //
        // **Measured on the new text**: a family emoji is seven chars and
        // becomes one, so the old end lies past it — near the end of the file
        // that would panic, elsewhere it would select text that was not
        // written, and the next `d` would take it.
        let end = start + text.chars().count();
        let head = motion::prev_grapheme(self.current_buffer().rope(), end).max(start);
        self.sel.set_anchor(start);
        self.sel.set_head(head);
        self.clamp_cursor();
    }

    /// Replace the selection with already-composed text — `r` running the IME.
    ///
    /// One character keeps [`Self::replace_chars`]'s promise and fills the
    /// whole selection: 「錢塘江」 `r` ■ is ■■■, because that is what `r` has
    /// always meant and one 字 is what `r` has always taken.
    ///
    /// More than one character is a different intent. 「錢」 `r` 春天 is 春天 —
    /// there is no way to fill a three-character selection with a two-character
    /// word, so the selection is replaced instead of written over. A trailing
    /// line ending is still not part of it: `x r` must not run two paragraphs
    /// together, whichever length the reader committed.
    pub(super) fn replace_str(&mut self, text: &str) {
        let mut chars = text.chars();
        let (first, second) = (chars.next(), chars.next());
        if second.is_none() {
            if let Some(c) = first {
                self.replace_chars(c);
            }
            return;
        }
        let (start, mut end) = self.selection();
        end = end.min(self.current_buffer().char_count());
        let rope = self.current_buffer().rope();
        while end > start && matches!(rope.char(end - 1), '\n' | '\r') {
            end -= 1;
        }
        if start >= end {
            return;
        }
        self.snapshot();
        if !self.overwrite(start, end, text) {
            return;
        }
        // The new text is the selection, the way `c` leaves what it inserted:
        // the reader looked at a word and now looks at the word that took its
        // place.
        let end = start + text.chars().count();
        self.sel.set_anchor(start);
        self.sel
            .set_head(motion::prev_grapheme(self.current_buffer().rope(), end).max(start));
        self.clamp_cursor();
    }

    /// Swap which end of the selection the cursor sits on (Helix `A-;`).
    ///
    /// Only the cursor moves; the selection is the same range. It is how you
    /// extend a selection from the other end without starting it again.
    pub(super) fn flip_selection(&mut self) {
        self.sel.flip();
        self.refresh_goal_column();
    }

    /// Replace the selection with the yank register (Helix `R`).
    pub(super) fn replace_with_register(&mut self) {
        // `"+R` replaces with the system clipboard once the front end has it.
        if matches!(self.pending_register, Some('+' | '*')) {
            self.pending_register = None;
            self.clipboard_read = Some(crate::editor::Pasting::Replace);
            return;
        }
        // Read before `recall`, which *takes* it: asking afterwards always
        // answered `None`, so the reader who named a register was told 「nothing
        // has been yanked」 about a register they had just named.
        let named = self.pending_register;
        let copies = std::mem::replace(&mut self.paste_copies, 1).max(1);
        let text = self.recall().repeat(copies);
        if text.is_empty() {
            // A key that does nothing and says nothing is indistinguishable
            // from a key that is broken — and the reader whose `y` went to a
            // named register is the one most likely to press this.
            self.status = match named {
                Some(name) => say!("register.empty", name),
                None => say!("register.nothing-yanked"),
            };
            return;
        }
        let (start, end) = self.selection();
        self.snapshot();
        if !self.overwrite(start, end.max(start), &text) {
            return;
        }
        // **頭是新文本的最後一個字素，不是它後面那一格**。
        // 這一頭的約定是光標**在選區裏**，而 `selection()` 交出來的末端是光標再
        // 往前一個字素（`modes.rs` 的 `next_grapheme`）——所以把頭放在排他的末端
        // 上，選區就寬了一格：`R` 之後按 `d`，連下一個字一起刪掉，而在行尾那一格
        // 是換行符，於是兩行被悄悄接成一行。
        //
        // 隔壁兩支 `r`（`replace_str`、`replace_chars`）也退這一步。helix 的 `replace_with_yanked` 連選區都不自己設，純靠舊區間
        // 過一次變更映射，落下來正好是那一段替換文本。
        let end = start + text.chars().count();
        self.sel.set_anchor(start);
        self.sel
            .set_head(motion::prev_grapheme(self.current_buffer().rope(), end).max(start));
        self.clamp_cursor();
    }
    /// **vim's Visual `p`/`P`**: the selection goes and the register comes
    /// in its place, each keeping its own kind (`:h v_p`, measured in nvim).
    /// Over whole lines (`V`) a charwise register becomes a line of its own
    /// (`yiwjVp` leaves `alpha` on the line, not joined to the next); over
    /// characters a linewise register splits the line, its lines going in
    /// between the two halves (`yyjvep`). Answers where the cursor lands: on
    /// the first non-blank of the first line put, or for text within a
    /// line on its last character (its first, over several lines), as
    /// vim's `p` leaves it. `None` when nothing was put.
    pub(super) fn vim_put_over_selection(&mut self, lines: bool) -> Option<usize> {
        if matches!(self.pending_register, Some('+' | '*')) {
            self.replace_with_register();
            return None;
        }
        let named = self.pending_register;
        // **A block over characters is put as a block** where they began;
        // over lines its pieces are put as lines (nvim's `PUT_LINE`).
        let block = self.held_block(named);
        if named.is_some() && block.is_some() {
            self.pending_register = None;
        }
        if let (Some((pieces, width)), false) = (&block, lines) {
            return self.put_block_over_chars(pieces, *width);
        }
        let copies = std::mem::replace(&mut self.paste_copies, 1).max(1);
        let ending = self.current_buffer().ending().to_string();
        let (text, line_wise) = match block {
            Some((pieces, _)) => (
                pieces
                    .iter()
                    .map(|piece| format!("{piece}{ending}"))
                    .collect::<String>(),
                true,
            ),
            None => {
                let text = self.recall();
                let text = self.in_the_buffer_ending(text);
                let kind = named
                    .filter(|n| n.is_ascii_alphanumeric())
                    .map_or('"', |n| n.to_ascii_lowercase());
                let line_wise = text.ends_with('\n') && !self.charwise_breaks.contains(&kind);
                (text, line_wise)
            }
        };
        // Text put over lines is a line, and each copy one of its own.
        let text = match (lines, line_wise) {
            (true, false) if !text.is_empty() => vec![text; copies].join(ending.as_str()),
            _ => text.repeat(copies),
        };
        if text.is_empty() {
            self.status = match named {
                Some(name) => say!("register.empty", name),
                None => say!("register.nothing-yanked"),
            };
            return None;
        }
        let (start, end) = self.selection();
        let end = end.max(start);
        let rope = self.current_buffer().rope();
        let took_break = end > start && rope.char(end - 1) == '\n';
        // The selection ran to the end of a file with no final break: the
        // line left behind is an empty last line, which only a break after
        // it keeps (as `p` after such a line does).
        let unterminated_end = end == rope.len_chars() && !took_break;
        let whole_file = start == 0 && end >= rope.len_chars();
        let new = match (lines, line_wise) {
            (true, false) if took_break => format!("{text}{ending}"),
            // The last line of a file with no final break stays without
            // one, unless dropping it would drop a last line that is empty.
            (true, true) if !took_break => match text.strip_suffix(ending.as_str()) {
                Some(kept) if !kept.is_empty() && !kept.ends_with('\n') => kept.to_string(),
                _ => text.clone(),
            },
            (false, true) if unterminated_end => format!("{ending}{text}{ending}"),
            (false, true) => format!("{ending}{text}"),
            _ => text.clone(),
        };
        self.snapshot();
        if !self.overwrite(start, end, &new) {
            return None;
        }
        self.mark_put_text(
            start,
            start + new.chars().count(),
            lines || line_wise,
            self.paste_goes_past,
        );
        // Lines put between a line's two halves begin `` `[ `` on the first
        // of them, not at the split (vim's `PUT_LINE_SPLIT`).
        if let (false, true, Some((_, last))) =
            (lines, line_wise, self.current_buffer().change_span())
        {
            let rope = self.current_buffer().rope();
            let first = rope.line_to_char(rope.char_to_line(start) + 1).min(last);
            self.current_buffer_mut().set_change_span(first, last);
        }
        if self.paste_goes_past {
            // **Lines put over the whole file leave `gp`'s cursor at the
            // end of the last line** (vim's `nv_put`): the empty line the
            // delete left behind goes, and the cursor past the put with it.
            if whole_file && (line_wise || lines) {
                let rope = self.current_buffer().rope();
                return Some(motion::line_last(
                    rope,
                    rope.line_to_char(motion::last_line(rope)),
                ));
            }
            return Some(self.just_past_the_put(start + new.chars().count(), line_wise || lines));
        }
        let rope = self.current_buffer().rope();
        let to = match (lines, line_wise) {
            (false, true) => {
                motion::line_first_non_blank(rope, rope.line_to_char(rope.char_to_line(start) + 1))
            }
            (true, _) => motion::line_first_non_blank(rope, start),
            _ if text.contains('\n') => start,
            _ => motion::prev_grapheme(rope, start + text.chars().count()).max(start),
        };
        Some(to)
    }

    /// [`Self::vim_put_over_selection`] of a block over characters: they go,
    /// and the block is put where they began, or after the line's last
    /// character when they ran to its end (as vim's cursor, which cannot
    /// stand past it, puts it). Answers where the cursor lands.
    fn put_block_over_chars(&mut self, pieces: &[String], width: usize) -> Option<usize> {
        let copies = std::mem::replace(&mut self.paste_copies, 1).max(1);
        let (start, end) = self.selection();
        self.snapshot();
        let grouping = self.current_buffer_mut().begin_undo_group();
        if !self.overwrite(start, end.max(start), "") {
            self.current_buffer_mut().end_undo_group(grouping);
            return None;
        }
        let rope = self.current_buffer().rope();
        let line_start = rope.line_to_char(rope.char_to_line(start));
        let forward = start == motion::line_end(rope, line_start) && start > line_start;
        let cursor = match forward {
            true => motion::prev_grapheme(rope, start),
            false => start,
        };
        self.sel = crate::selection::Selections::one(crate::selection::Range::at(cursor));
        self.paste_copies = copies;
        self.paste_pieces(forward, pieces, width);
        self.current_buffer_mut().end_undo_group(grouping);
        Some(self.sel.head())
    }

    /// Indent (`>`) or unindent (`<`) every line a selection touches.
    ///
    /// **Every line once, however many selections touch it, and the
    /// selections move with their text** (measured against helix 25.07.1,
    /// whose `indent` collects the lines of the whole selection and maps each
    /// range through the change). Run once per selection, two cursors on one
    /// line would indent it twice, and the cursor would stay where the line
    /// used to start, on the new indent.
    pub(super) fn indent(&mut self, add: bool) {
        let rope = self.current_buffer().rope().clone();
        let mut lines: Vec<usize> = Vec::new();
        for one in self.sel.iter() {
            let (start, end) = self.drawn(*one);
            let first = rope.char_to_line(start.min(rope.len_chars()));
            let last = rope.char_to_line(end.saturating_sub(1).max(start).min(rope.len_chars()));
            lines.extend(first..=last);
        }
        lines.sort_unstable();
        lines.dedup();
        // Where the shifted text begins, by its column, for vim's `` `[ ``.
        let opened = self
            .sel
            .iter()
            .map(|one| self.drawn(*one).0.min(rope.len_chars()))
            .min()
            .map(|start| start - rope.line_to_char(rope.char_to_line(start)));
        let primary = self.sel.primary();
        let which = self.sel.iter().position(|one| *one == primary).unwrap_or(0);
        let mut ranges: Vec<crate::selection::Range> = self.sel.iter().copied().collect();
        self.snapshot();
        // Bottom-up, so earlier edits do not shift the lines still to come.
        let vim = self.as_vim();
        for &line in lines.iter().rev() {
            let at = self.current_buffer().rope().line_to_char(line);
            // **A line with nothing on it is not indented**: vim skips an
            // empty line (`op_shift`), helix a blank one, spaces only
            // (`indent`).
            if add {
                let text = self.current_buffer().rope().line(line);
                let mut chars = text.chars().filter(|c| *c != '\n' && *c != '\r');
                let skip = match vim {
                    true => chars.next().is_none(),
                    false => chars.all(char::is_whitespace),
                };
                if skip {
                    continue;
                }
            }
            // **vim shifts by columns and writes the indent afresh**
            // (`shift_line`, measured in nvim): tabs as far as they go and
            // spaces for the rest, unless Tab types spaces. So `ts=4 sw=6
            // noet` gives a TAB and two spaces, not six spaces.
            //
            // **helix's `>` puts one indent unit before the line** (`indent`,
            // helix 25.07.1) and leaves what was there: a TAB where the line
            // indents with TABs, as helix's own unit is in a file it finds
            // indented so, else `indent_width` spaces. Its `<` takes whole characters of the
            // indent until a level's columns are gone, which for a
            // TAB-indented line is what the shift below writes.
            let leading: String = self
                .current_buffer()
                .rope()
                .line(line)
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            let tabbed = leading.contains('\t');
            if vim || (tabbed && !add) {
                if let Some((old, new)) = self.vim_shifted_indent(line, add) {
                    let spaces = |s: &str| s.chars().all(|c| c == ' ');
                    if !(spaces(&old) && spaces(&new)) {
                        let (o, n) = (old.chars().count(), new.chars().count());
                        if (o > 0 && !self.edit_remove(at..at + o))
                            || (n > 0 && !self.edit_insert(at, &new))
                        {
                            continue;
                        }
                        let moved = |p: usize| match p >= at + o {
                            true => p + n - o,
                            false => p.min(at + n),
                        };
                        for one in ranges.iter_mut() {
                            one.anchor = moved(one.anchor);
                            one.head = moved(one.head);
                            one.goal = None;
                        }
                        continue;
                    }
                }
            }
            // `(at, n, grows)`: what changed at `at`, for moving the ranges.
            let change = if add {
                let unit = match tabbed {
                    true => "\t".to_string(),
                    false => " ".repeat(self.indent_width()),
                };
                self.edit_insert(at, &unit)
                    .then_some((at, unit.chars().count(), true))
            } else {
                let rope = self.current_buffer().rope();
                let len = rope.len_chars();
                let mut n = 0;
                while n < self.indent_width() && at + n < len && rope.char(at + n) == ' ' {
                    n += 1;
                }
                (n > 0 && self.edit_remove(at..at + n)).then_some((at, n, false))
            };
            let Some((at, n, grows)) = change else {
                continue;
            };
            let moved = |p: usize| match grows {
                true if p >= at => p + n,
                false if p >= at + n => p - n,
                false if p > at => at,
                _ => p,
            };
            for one in ranges.iter_mut() {
                one.anchor = moved(one.anchor);
                one.head = moved(one.head);
                one.goal = None;
            }
        }
        self.sel.rebuild(ranges, which);
        self.clamp_cursor();
        if let (true, Some(&first), Some(&last), Some(column)) =
            (vim, lines.first(), lines.last(), opened)
        {
            self.mark_shifted_lines(first, column, last);
        }
    }

    /// **vim's `` `[ `` and `` `] `` after `>` and `<`** (`op_shift`,
    /// measured in nvim): `` `[ `` on the first line at the column the
    /// operator started from, before the shift moved the text, and `` `] ``
    /// on the last line's last character.
    pub(super) fn mark_shifted_lines(&mut self, first: usize, column: usize, last: usize) {
        let rope = self.current_buffer().rope();
        let last = last.min(motion::last_line(rope));
        let first = first.min(last);
        let on_line = |line: usize, column: usize| {
            let len = crate::zong::line_chars(rope, line).len();
            rope.line_to_char(line) + column.min(len.saturating_sub(1))
        };
        let (start, end) = (on_line(first, column), on_line(last, usize::MAX));
        self.current_buffer_mut().set_change_span(start, end);
    }

    /// A line's indent and what vim's `>`/`<` make of it, `None` when `<`
    /// has nothing to take.
    fn vim_shifted_indent(&self, line: usize, add: bool) -> Option<(String, String)> {
        let rope = self.current_buffer().rope();
        let old: String = rope
            .line(line)
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let ts = self.tab_stop();
        let cols = old.chars().fold(0, |col, c| match c {
            '\t' => col + ts - col % ts,
            _ => col + 1,
        });
        if !add && cols == 0 {
            return None;
        }
        let step = self.shift_step(&old);
        let cols = match add {
            true => cols + step,
            false => cols.saturating_sub(step),
        };
        let new = self.indent_text_like(&old, cols);
        Some((old, new))
    }

    /// **How far one shift goes, by the line's own indent**: where Tab types
    /// spaces but the line is indented with TABs, a level is a TAB (what `o`
    /// carries down, `indent_unit`); else `indent_width` columns, as vim's
    /// `sw`. Counting a TAB's columns against the setting would turn a Go
    /// file's `\t\t` into twenty spaces.
    pub(super) fn shift_step(&self, old: &str) -> usize {
        match old.contains('\t') && self.tab_spaces() {
            true => self.tab_stop().max(1),
            false => self.indent_width().max(1),
        }
    }

    /// `cols` columns of indent written as the line already writes its own:
    /// TABs and spaces after them on a TAB-indented line, else as
    /// [`vim_indent_text`](Self::vim_indent_text) does.
    pub(super) fn indent_text_like(&self, old: &str, cols: usize) -> String {
        let ts = self.tab_stop().max(1);
        match old.contains('\t') {
            true => format!("{}{}", "\t".repeat(cols / ts), " ".repeat(cols % ts)),
            false => self.vim_indent_text(cols),
        }
    }

    /// `cols` columns of indent as vim writes them: spaces when Tab types
    /// spaces, else as many TABs as fit and spaces after.
    pub(super) fn vim_indent_text(&self, cols: usize) -> String {
        match self.tab_spaces() {
            true => " ".repeat(cols),
            false => format!(
                "{}{}",
                "\t".repeat(cols / self.tab_stop()),
                " ".repeat(cols % self.tab_stop())
            ),
        }
    }

    /// **The number vim's `C-a` at `at` changes** ([`vim_number_at`]).
    /// Character positions, half-open.
    pub(super) fn number_from(&self, at: usize) -> Option<(usize, usize)> {
        let rope = self.current_buffer().rope();
        let at = at.min(rope.len_chars());
        let line = rope.char_to_line(at);
        let line_start = rope.line_to_char(line);
        let chars: Vec<char> = rope.line(line).chars().collect();
        let (start, end) = vim_number_at(&chars, at - line_start)?;
        Some((line_start + start, line_start + end))
    }

    /// **The number `C-a` and `C-x` change for one selection.** vim's rule
    /// reaches ahead along the line from the cursor. helix's changes only a
    /// selection that is a number, whole (measured against helix
    /// 25.07.1: the cursor on the `1` of `12` makes it `22`, a letter or
    /// `12 ` with its space changes nothing). A selection that is a date or a
    /// time is one too ([`crate::dates`]).
    pub(super) fn number_to_bump(&self, anchor: usize, head: usize) -> Option<(usize, usize)> {
        if self.as_vim() {
            return self.number_from(head);
        }
        let rope = self.current_buffer().rope();
        let len = rope.len_chars();
        let start = anchor.min(head).min(len);
        let end = motion::next_grapheme(rope, anchor.max(head).min(len));
        let text: String = rope.slice(start..end).to_string();
        let whole = stepped_number(&text, 0).is_some();
        (whole || crate::dates::reads(&text)).then_some((start, end))
    }

    /// Add `delta` to the number [`Self::number_to_bump`] finds: as vim
    /// does under the vim keys ([`vim_stepped`]), else as helix does
    /// ([`stepped_number`]), where a date steps by days and a time by
    /// minutes.
    pub(super) fn bump_number(&mut self, delta: i64) {
        if self.refuse_readonly() {
            return;
        }
        let Some((from, to)) = self.number_to_bump(self.sel.anchor(), self.sel.head()) else {
            return;
        };
        let digits: String = self.current_buffer().rope().slice(from..to).to_string();
        // helix tries a number first, then a date or a time.
        let stepped = match self.as_vim() {
            true => vim_stepped(&digits, delta),
            false => {
                stepped_number(&digits, delta).or_else(|| crate::dates::stepped(&digits, delta))
            }
        };
        if let Some(text) = stepped {
            self.put_the_bumped(from, to, &text);
        }
    }

    /// **vim's `C-a` and `C-x` in Visual mode** (`:h v_CTRL-A`, `:h
    /// v_g_CTRL-A`): the first number in the selected part of each line
    /// ([`number_within`]), `delta` added; with `progressive`, `delta` times
    /// how many numbers have been changed so far, this one counted, so `g
    /// C-a` over a column of zeros numbers it 1, 2, 3. Visual mode ends with
    /// the cursor at the selection's start, a block's top left.
    pub(super) fn bump_visual_numbers(&mut self, delta: i64, progressive: bool) {
        if self.refuse_readonly() {
            return;
        }
        if let Some(block) = self.block {
            return self.bump_block_numbers(block, delta, progressive);
        }
        let (from, to) = self.selection();
        let rope = self.current_buffer().rope();
        let (first, last) = (
            rope.char_to_line(from),
            rope.char_to_line(to.saturating_sub(1).max(from)),
        );
        let pieces: Vec<(usize, usize)> = (first..=last)
            .map(|line| {
                let start = rope.line_to_char(line);
                (from.max(start), to.min(motion::line_end(rope, start)))
            })
            .collect();
        self.extend = false;
        self.vim_lines = false;
        self.bump_numbers_in(&pieces, delta, progressive);
        self.sel = crate::selection::Selections::one(crate::selection::Range::at(from));
        self.clamp_cursor();
        self.refresh_goal_column();
    }

    /// Step the first number in each of `pieces` (half-open character
    /// ranges, one a line, top to bottom), as one change. Whether any was
    /// there to step.
    pub(super) fn bump_numbers_in(
        &mut self,
        pieces: &[(usize, usize)],
        delta: i64,
        progressive: bool,
    ) -> bool {
        let rope = self.current_buffer().rope();
        let mut found = 0i64;
        let changes: Vec<(usize, usize, String)> = pieces
            .iter()
            .filter(|(a, b)| a < b)
            .filter_map(|&(a, b)| {
                let chars: Vec<char> = rope.slice(a..b).chars().collect();
                let (start, end) = number_within(&chars)?;
                found += 1;
                let step = match progressive {
                    true => delta.saturating_mul(found),
                    false => delta,
                };
                let digits: String = chars[start..end].iter().collect();
                vim_stepped(&digits, step).map(|text| (a + start, a + end, text))
            })
            .collect();
        if changes.is_empty() {
            return false;
        }
        self.snapshot();
        let grouping = self.current_buffer_mut().begin_undo_group();
        for (from, to, text) in changes.into_iter().rev() {
            let done = self.current_buffer_mut().replace(from..to, &text);
            if !self.applied(done) {
                break;
            }
        }
        self.current_buffer_mut().end_undo_group(grouping);
        true
    }

    /// Write the changed number over `from..to`. vim's cursor goes to its
    /// last character; helix's selection covers the new number.
    fn put_the_bumped(&mut self, from: usize, to: usize, text: &str) {
        self.snapshot();
        let done = self.current_buffer_mut().replace(from..to, text);
        if !self.applied(done) {
            return;
        }
        let last = from + text.chars().count() - 1;
        match self.as_vim() {
            true => self.sel.set_anchor(last),
            false => self.sel.set_anchor(from),
        }
        self.sel.set_head(last);
        self.clamp_cursor();
    }
}

/// `text` with `delta` added as helix's `C-a` adds it, rule for rule
/// (`helix-core/src/increment/integer.rs`): `0x`, `0o` and `0b` numbers keep
/// their base and width and stop at zero, a `0x` one in capitals only when
/// they are most of its letters; a decimal one, read 128 bits wide, keeps
/// its zero padding; a `_` stays where it was, counted from the right, and
/// more are put in at the same spacing as the number grows. Text that does
/// not start and end with a digit, or does not read whole, is no number.
fn stepped_number(text: &str, delta: i64) -> Option<String> {
    const SEPARATOR: char = '_';
    if text.is_empty() || text.ends_with(SEPARATOR) || text.starts_with(SEPARATOR) {
        return None;
    }
    let radix = match text.get(..2) {
        Some("0x") => 16,
        Some("0o") => 8,
        Some("0b") => 2,
        _ => 10,
    };
    let separators: Vec<usize> = text
        .chars()
        .rev()
        .enumerate()
        .filter_map(|(i, c)| (c == SEPARATOR).then_some(i))
        .collect();
    let word: String = text.chars().filter(|&c| c != SEPARATOR).collect();
    let mut new_text = if radix == 10 {
        let value = i128::from_str_radix(&word, radix).ok()?;
        let new_value = value.saturating_add(i128::from(delta));
        let width = match (value.is_negative(), new_value.is_negative()) {
            (true, false) => word.len().saturating_sub(1),
            (false, true) => word.len() + 1,
            _ => word.len(),
        }
        .saturating_sub(separators.len());
        match word.starts_with('0') || word.starts_with("-0") {
            true => format!("{new_value:0width$}"),
            false => new_value.to_string(),
        }
    } else {
        let number = &word[2..];
        let value = u128::from_str_radix(number, radix).ok()?;
        let new_value = (value as i128).saturating_add(i128::from(delta)).max(0);
        let width = text.len() - 2 - separators.len();
        match radix {
            2 => format!("0b{new_value:0width$b}"),
            8 => format!("0o{new_value:0width$o}"),
            _ => {
                let lower = number.chars().filter(char::is_ascii_lowercase).count();
                let upper = number.chars().filter(char::is_ascii_uppercase).count();
                match upper > lower {
                    true => format!("0x{new_value:0width$X}"),
                    false => format!("0x{new_value:0width$x}"),
                }
            }
        }
    };
    for &from_right in &separators {
        if from_right < new_text.len() {
            let at = new_text.len().saturating_sub(from_right);
            if at > 0 {
                new_text.insert(at, SEPARATOR);
            }
        }
    }
    if new_text.len() > text.len() && !separators.is_empty() {
        let spacing = match separators.as_slice() {
            [.., b, a] => a - b - 1,
            _ => separators[0],
        };
        let prefix = if radix == 10 { 0 } else { 2 };
        if let Some(mut at) = new_text.find(SEPARATOR) {
            while at - prefix > spacing {
                at -= spacing;
                new_text.insert(at, SEPARATOR);
            }
        }
    }
    Some(new_text)
}

/// `text`, a number as [`prefixed_number`] reads it with any `-` before a
/// decimal one, with `delta` added as nvim's `C-a` adds it (`do_addsub`):
/// a `0x` or `0b` number wraps round 64 bits, keeps its prefix, at least
/// as many digits as it had and the case of its last letter, the `x`
/// counted; a decimal one is 64 bits and a sign, turns over to the other
/// sign past the top, and keeps its digit count when it started with a
/// zero. One too big to read becomes the largest there is, unstepped.
fn vim_stepped(text: &str, delta: i64) -> Option<String> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let chars: Vec<char> = body.chars().collect();
    let (radix, prefix, len) = prefixed_number(&chars);
    if len != chars.len() || len == prefix {
        return None;
    }
    let digits = &body[prefix..];
    let (mut n, read) = match u64::from_str_radix(digits, radix) {
        Ok(n) => (n, true),
        Err(_) => (u64::MAX, false),
    };
    let mut negative = negative && radix == 10;
    if read {
        let subtract = (delta < 0) != negative;
        let old = n;
        n = match subtract {
            true => n.wrapping_sub(delta.unsigned_abs()),
            false => n.wrapping_add(delta.unsigned_abs()),
        };
        if radix == 10 {
            if subtract && n > old {
                n = n.wrapping_neg();
                negative = !negative;
            } else if !subtract && n < old {
                n = !n;
                negative = !negative;
            }
            negative &= n != 0;
        }
    }
    let upper = body
        .chars()
        .rev()
        .find(char::is_ascii_alphabetic)
        .is_some_and(|c| c.is_ascii_uppercase());
    let new = match radix {
        2 => format!("{n:b}"),
        16 if upper => format!("{n:X}"),
        16 => format!("{n:x}"),
        _ => n.to_string(),
    };
    let width = match body.starts_with('0') {
        true => digits.len(),
        false => 0,
    };
    Some(format!(
        "{}{}{new:0>width$}",
        if negative { "-" } else { "" },
        &body[..prefix]
    ))
}

/// **A number at the start of `chars` as nvim reads it** (`vim_str2nr`,
/// `nrformats=bin,hex`): its base, how many characters its `0x` or `0b`
/// takes (none for a decimal one) and how many it takes in all. A prefix
/// counts only with a digit of its base after it, so `0x` alone is the
/// decimal `0`.
fn prefixed_number(chars: &[char]) -> (u32, usize, usize) {
    let digit_after = |radix: u32| chars.get(2).is_some_and(|c| c.is_digit(radix));
    let radix = match (chars.first(), chars.get(1)) {
        (Some('0'), Some('x' | 'X')) if digit_after(16) => 16,
        (Some('0'), Some('b' | 'B')) if digit_after(2) => 2,
        _ => 10,
    };
    let prefix = if radix == 10 { 0 } else { 2 };
    let len = chars[prefix..]
        .iter()
        .take_while(|c| c.is_digit(radix))
        .count();
    (radix, prefix, prefix + len)
}

/// **Where vim's `C-a` finds a number on a line, from column `col`** (nvim's
/// `do_addsub`, `nrformats=bin,hex`): a `0x` or `0b` number the cursor is
/// on anywhere, its `0` and its letter too; else the decimal digits under
/// the cursor or the first ones after it, with a `-` just before them.
/// Indices into `chars`, half-open.
fn vim_number_at(chars: &[char], col: usize) -> Option<(usize, usize)> {
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let prefix_at = |i: usize, letter: char, radix: u32| {
        i > 0
            && at(i).eq_ignore_ascii_case(&letter)
            && at(i - 1) == '0'
            && at(i + 1).is_digit(radix)
    };
    let mut i = col;
    while i > 0 && at(i).is_ascii_hexdigit() {
        i -= 1;
    }
    if !prefix_at(i, 'x', 16) {
        i = col;
        while i > 0 && at(i).is_ascii_digit() {
            i -= 1;
        }
    }
    let prefixed = prefix_at(i, 'x', 16) || prefix_at(i, 'b', 2);
    let start = match prefixed {
        true => i - 1,
        false => {
            let mut i = (col..chars.len()).find(|&i| chars[i].is_ascii_digit())?;
            while i > 0 && chars[i - 1].is_ascii_digit() {
                i -= 1;
            }
            i
        }
    };
    let (radix, _, len) = prefixed_number(&chars[start..]);
    let signed = radix == 10 && start > 0 && chars[start - 1] == '-';
    Some((start - usize::from(signed), start + len))
}

/// **The number vim's Visual `C-a` finds in a line's selected part**: the
/// first digits there, a `0x` or `0b` number whole ([`prefixed_number`]),
/// a `-` just before decimal digits when it is selected too. Nothing
/// outside the part belongs to it. Indices into `chars`, half-open.
fn number_within(chars: &[char]) -> Option<(usize, usize)> {
    let start = chars.iter().position(|c| c.is_ascii_digit())?;
    let (radix, _, len) = prefixed_number(&chars[start..]);
    let signed = radix == 10 && start > 0 && chars[start - 1] == '-';
    Some((start - usize::from(signed), start + len))
}

/// `:sort`'s order, helix's comparators: by code point, `insensitive` on the
/// lower-cased texts, and stable either way; `reverse` turns the comparator
/// round, so equal texts keep their order.
pub(super) fn sort_texts(texts: &mut [String], how: crate::command::SortHow) {
    texts.sort_by(|a, b| match how.reverse {
        true => compare_lines(a, b, how).reverse(),
        false => compare_lines(a, b, how),
    });
}

/// Two lines in `:sort`'s order: by number with `n`, else by text, case
/// folded with `i`.
fn compare_lines(a: &str, b: &str, how: crate::command::SortHow) -> std::cmp::Ordering {
    match (how.numeric, how.insensitive) {
        (true, _) => first_number(a).cmp(&first_number(b)),
        (false, true) => a.to_lowercase().cmp(&b.to_lowercase()),
        (false, false) => a.cmp(b),
    }
}

/// **vim's `:sort` on lines** (`ex_sort`): a stable sort by text, or by
/// number with `n`; `!` the sorted order turned round, so equal lines come
/// out last first; `u` then keeps the first of each run of equal lines.
pub(super) fn sort_lines(rows: &mut Vec<String>, how: crate::command::SortHow) {
    rows.sort_by(|a, b| compare_lines(a, b, how));
    if how.reverse {
        rows.reverse();
    }
    if how.unique {
        rows.dedup_by(|later, kept| match how.insensitive {
            true => later.to_lowercase() == kept.to_lowercase(),
            false => later == kept,
        });
    }
}

/// The first decimal number in `line` with a `-` right before it taken in,
/// as vim's `:sort n` reads one (`skiptodigit`); `None` sorts before every
/// number. Past `i64` it stays at the edge, as `strtol` does.
fn first_number(line: &str) -> Option<i64> {
    let at = line.find(|c: char| c.is_ascii_digit())?;
    let digits = &line[at..];
    let digits = &digits[..digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len())];
    let negative = line[..at].ends_with('-');
    let value = digits.bytes().fold(0i64, |n, d| {
        n.saturating_mul(10).saturating_add(i64::from(d - b'0'))
    });
    Some(match negative {
        true => -value,
        false => value,
    })
}

/// Where the first `sign` stands in `line`, as byte offsets, outside a
/// string. `=` grows to the run around it, as mini.align's `=` preset:
/// punctuation before it, more `=` and `<` `>` `~` after (`+=`, `==`, `=>`).
fn find_the_sign(line: &str, sign: &str) -> Option<(usize, usize)> {
    let mut quote: Option<char> = None;
    let mut at = None;
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if line[i..].starts_with(sign) => {
                at = Some((i, i + sign.len()));
                break;
            }
            None => {}
        }
    }
    let (mut a, mut b) = at?;
    if sign == "=" {
        let bytes = line.as_bytes();
        while a > 0
            && bytes[a - 1].is_ascii_punctuation()
            && !matches!(bytes[a - 1], b'"' | b'\'' | b')' | b']' | b'}')
        {
            a -= 1;
        }
        while b < bytes.len() && matches!(bytes[b], b'=' | b'<' | b'>' | b'~') {
            b += 1;
        }
    }
    Some((a, b))
}

/// The items between a pair of brackets, each trimmed and keeping its comma:
/// split after every comma outside a nested bracket or a string (mini.splitjoin's
/// `exclude_regions`). Empty when there is nothing but blanks.
fn split_items(inner: &[char]) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut piece = String::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for &c in inner {
        piece.push(c);
        match quote {
            Some(q) => {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '\'' | '`' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => pieces.push(std::mem::take(&mut piece)),
                _ => {}
            },
        }
    }
    pieces.push(piece);
    pieces
        .into_iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}
