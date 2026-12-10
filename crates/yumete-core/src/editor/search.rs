//! Search and substitute (#14 / #15).

use super::*;

impl Editor {
    // ---- Search (Feature #14) ---------------------------------------------

    /// Compile a search or substitution pattern, remembering the last one.
    ///
    /// Patterns are **regular expressions**, as they are in vi and Helix: half
    /// the work of revising a manuscript is a pattern rather than a string —
    /// 「行首的『他說』」, 「連續兩個以上的驚嘆號」, 「每個。後面斷行」. The
    /// cost is that `.` `*` `(` mean something; `\.` is a full stop.
    ///
    /// `n` and `N` ask for the same pattern over and over, so the compiled form
    /// is kept until the pattern changes.
    pub(super) fn compile(&self, pattern: &str) -> Result<Regex, String> {
        self.compile_exactly(&self.smart_cased(pattern))
    }

    /// [`Self::compile`]，但**不走**智能大小寫 —— `:s` 走這一條。
    ///
    /// 替換本質上是一條正則，正則默認嚴格；`/` 放寬了智能大小寫，這一點要說明。
    ///
    /// 量過三家：helix 的 `/` 是智能大小寫（`search.smart-case` 出廠 `true`，書裏寫的
    /// 是「case-insensitive unless pattern contains upper case characters」，和
    /// 這一頭逐字相同），而 **helix 根本没有 `:s`**；vim 的 `/` 與 `:s` 兩個都分大小
    /// 寫。所以 `:s` 這一格没有 helix 的答案可抄，而 vim 的答案是「分」。
    ///
    /// 放寬那一次要在 `:s/…/…/i` 裏明說。
    pub(super) fn compile_exactly(&self, pattern: &str) -> Result<Regex, String> {
        // **Keyed on the pattern that is actually compiled**, not on what was
        // typed: `(?i)` is part of it, so `/todo` and `/TODO` are two entries
        // and never hand each other their answer.
        if let Some((cached, re)) = self.compiled.borrow().as_ref() {
            if cached == pattern {
                return Ok(re.clone());
            }
        }
        // vim's `\zs` and `\ze` go in as groups, which the scanner reads.
        match Regex::new(&super::find::with_match_marks(pattern)) {
            Ok(re) => {
                *self.compiled.borrow_mut() = Some((pattern.to_string(), re.clone()));
                Ok(re)
            }
            // The writer needs to know *which* part of their pattern is wrong,
            // and regex's own message says so; its multi-line form does not fit
            // a status line.
            Err(err) => Err(format!(
                "bad pattern: {}",
                err.to_string().lines().last().unwrap_or("").trim()
            )),
        }
    }

    /// Smart case (#301): a pattern with no capital in it ignores case.
    ///
    /// Typing a capital is how you ask for the case to matter — nothing else
    /// has to be turned on or off, and the whole rule is one line to explain.
    /// `(?-i)` in front of the pattern is the way to say 「lower case, and mean
    /// it」; `[editor] smart_case = false` turns the rule off for good.
    fn smart_cased(&self, pattern: &str) -> String {
        match self.smart_case && !pattern.chars().any(char::is_uppercase) {
            true => format!("(?i){pattern}"),
            false => pattern.to_string(),
        }
    }

    /// Where the panel's 模糊 switch starts — `[editor] fuzzy_search`.
    ///
    /// Only the starting position: the switch itself is on the panel, and
    /// `:replace` puts it down whatever this says.
    pub fn set_fuzzy_search(&mut self, on: bool) {
        self.search.fuzzy = on;
    }

    /// Turn smart case off (or back on) — `[editor] smart_case`.
    pub fn set_smart_case(&mut self, on: bool) {
        self.smart_case = on;
        // The cache is keyed on the compiled pattern, and the rule that builds
        // it has just changed underneath it.
        *self.compiled.borrow_mut() = None;
    }

    /// **The scanner for [`Self::last_search`]**, as `/` and the panel
    /// both read it.
    fn last_search_look(&self) -> Result<super::find::Look, String> {
        let pattern = &self.last_search;
        let re = self.compile(pattern)?;
        // **`/` 和面板走同一支掃描器**。通配關着的時候這就是一條光
        // 禿禿的式子，答案與拿裸正則掃的逐字相同；開着的時候同一個 `Look` 多
        // 帶了折過的字形與讀音，而掃描器一個字都不用改。
        Ok(match self.search.wild {
            false => super::find::Look::plain(re),
            // 折不出來（式子解析不了）就照舊用那條光禿禿的——通配是錦上添花，
            // 添不上就不添，同 `search_pattern` 裏那一條。
            true => self
                .wild_look(pattern)
                .unwrap_or_else(|| super::find::Look::plain(re)),
        })
    }

    /// The scanner for the last pattern, or `None` having said why there
    /// is none (nothing searched yet, a pattern that does not compile).
    fn look_for_a_motion(&mut self) -> Option<super::find::Look> {
        if self.last_search.is_empty() {
            self.status = say!("find.nothing-searched-yet");
            self.fail_the_motion();
            return None;
        }
        match self.last_search_look() {
            Ok(look) => Some(look),
            Err(message) => {
                self.status = message;
                self.fail_the_motion();
                None
            }
        }
    }

    /// **Where `n` would land, `count` times over, without going there** —
    /// the match an operator takes up to (`d/eta⏎`, `dn`, `dN`): forward, a
    /// match starting after `from`; backward, one starting before it. It
    /// wraps at the ends as `n` does. `None` says so on the status line.
    pub(super) fn search_hit_from(
        &mut self,
        forward: bool,
        from: usize,
        count: usize,
    ) -> Option<(usize, usize)> {
        let look = self.look_for_a_motion()?;
        let within = self.search_rows();
        let end_is_last = self.keymap_rules().caret_off_newline;
        let rope = self.current_buffer().rope();
        let len = rope.len_chars();
        let mut at = from;
        let mut hit = None;
        for _ in 0..count.max(1) {
            hit = match forward {
                true => search_forward(rope, &look, (at + 1).min(len), within.clone(), end_is_last),
                false => search_backward(rope, &look, at, within.clone()),
            };
            let Some((start, _)) = hit else { break };
            at = start;
        }
        if hit.is_none() {
            self.status = say!("find.not-found", as_typed(&self.last_search));
            self.fail_the_motion();
        }
        hit
    }

    /// **The match vim's `gn` / `gN` takes** (`current_search` in vim's
    /// `search.c`): forward, the `count`-th match whose last character is at
    /// or after `at`, so a match the cursor stands in is the first; backward,
    /// the `count`-th whose first character is at or before `at`. Both wrap.
    /// A match of no width counts as covering the character it stands
    /// before, so `/^$` takes the empty line the cursor is on.
    pub(super) fn gn_hit(
        &mut self,
        forward: bool,
        at: usize,
        count: usize,
    ) -> Option<(usize, usize)> {
        let look = self.look_for_a_motion()?;
        let within = self.search_rows();
        let rope = self.current_buffer().rope();
        let len = rope.len_chars();
        let at = at.min(len);
        let mut hit = match forward {
            // A match never crosses a line, so the one the cursor stands in
            // starts on the cursor's line: its matches, found once, up to the
            // first that reaches the cursor, else the next one past the line.
            true => {
                let line = rope.char_to_line(at);
                let start = rope.line_to_char(line);
                let mut from = start;
                let mut here = None;
                if within.contains(&line) {
                    let text = rope.line(line).to_string();
                    let (body, _) = crate::editor::line_body(&text);
                    for (a, b) in look.spans(body) {
                        if start + a < from {
                            continue;
                        }
                        if start + b.max(a + 1) > at {
                            here = Some((start + a, start + b));
                            break;
                        }
                        from = start + a + 1;
                    }
                }
                here.or_else(|| search_forward(rope, &look, from, within.clone(), false))
            }
            false => search_backward(rope, &look, (at + 1).min(len), within.clone()),
        };
        for _ in 1..count.max(1) {
            let Some((start, _)) = hit else { break };
            hit = match forward {
                true => search_forward(rope, &look, (start + 1).min(len), within.clone(), false),
                false => search_backward(rope, &look, start, within.clone()),
            };
        }
        if hit.is_none() {
            self.status = say!("find.not-found", as_typed(&self.last_search));
            self.fail_the_motion();
        }
        hit
    }

    /// The lines a search may land in: the table's own rows while the grid
    /// holds the pane, and the whole buffer otherwise (#354) — without the
    /// empty line after the last line break where the caret never stands
    /// on a break, so vim's `/^$` does not find the file's end.
    fn search_rows(&self) -> std::ops::Range<usize> {
        self.table_search_rows()
            .unwrap_or_else(|| self.every_search_row())
    }

    /// Every line a search may land in, the table aside.
    fn every_search_row(&self) -> std::ops::Range<usize> {
        let rope = self.current_buffer().rope();
        match self.keymap_rules().caret_off_newline {
            true => 0..motion::last_line(rope) + 1,
            false => 0..rope.len_lines(),
        }
    }

    /// The table's rows, when the grid holds the pane and a search keeps to
    /// them.
    fn table_search_rows(&self) -> Option<std::ops::Range<usize>> {
        if !self.table().is_some_and(|view| view.takes_the_pane()) {
            return None;
        }
        self.table_row_span().map(|(first, last)| first..last + 1)
    }

    pub(super) fn repeat_search(&mut self, forward: bool) {
        // `n` with nothing to repeat says so: doing nothing and saying nothing
        // reads as a key that is broken rather than one with no answer yet.
        if self.last_search.is_empty() {
            self.status = say!("find.nothing-searched-yet");
            self.fail_the_motion();
            return;
        }
        // **The caller notes the jump**: confirming `/` does,
        // as in helix and vim; `n`/`N` do under vim only — helix's do not,
        // so forty hits are not forty steps of `C-o`.
        self.jumped = true;
        // helix centres a hit off the page (`search_impl`).
        self.centre_off_the_page();
        let pattern = self.last_search.clone();
        let look = match self.last_search_look() {
            Ok(look) => look,
            Err(message) => {
                self.status = message;
                return;
            }
        };
        let rope = self.current_buffer().rope();
        let len = rope.len_chars();

        // Line by line, not over the whole buffer: a pattern cannot contain a
        // newline (Enter submits the prompt), so a match never straddles a line
        // break, and materialising the document for every `n` costs an 800 KB
        // copy on a novel.
        // **Where a hit is allowed to be** (#354). With the grid holding the
        // pane the cursor is held inside the table (`tables.rs`), so a hit
        // outside it is one `n` can never reach — the reader watches the
        // search find something and the cursor refuse to go, and `n` stops
        // going round. The rows of the table are the whole document as far as
        // this search is concerned.
        let within = self.search_rows();
        let end_is_last = self.keymap_rules().caret_off_newline;
        // A table that keeps the search to fewer lines than the file's says
        // so when nothing is found there.
        let scoped = within != self.every_search_row();
        // Warning: **往回找要從這一處的開頭數起，不是從光標數起**。一次搜索落地之後光標停在匹配的**最後
        // 一個字**上，開頭在 `anchor`；而 `search_backward` 找的是「開頭在
        // `from` 之前的最後一處」，拿光標去問，當前這一處的開頭就在光標之前，
        // 於是它把自己又找了一遍，光標紋絲不動。
        //
        // Warning: **匹配只有一個字的時候兩種問法一樣**——那時光標就在開頭上，所以
        // 拿一個字母去試看不出這個分別。
        // vim's cursor already stands on a match's first character, Visual
        // or not, and the anchor of a Visual selection is wherever it began.
        let vim = self
            .acting_as_vim
            .unwrap_or(self.keymap_rules().search_moves_caret);
        let back_from = match vim {
            true => self.sel.head(),
            false => self.sel.anchor().min(self.sel.head()),
        };
        // **vim's offset** (`/pat/e`): the search starts where the cursor
        // would be without it, and lands where it says.
        let offset = match vim {
            true => self.search_offset,
            false => SearchOffset::None,
        };
        let from = offset.undone(rope, self.sel.head());
        let back_from = match vim {
            true => from,
            false => back_from,
        };
        let found = if forward {
            search_forward(
                rope,
                &look,
                (from + 1).min(len),
                within.clone(),
                end_is_last,
            )
        } else {
            let hit = search_backward(rope, &look, back_from, within.clone());
            // Counted from its end, the match the cursor stands at the end
            // of is not the one before it.
            match (offset, hit) {
                (SearchOffset::End(_), Some((pos, end)))
                    if motion::prev_grapheme(rope, end).max(pos) >= from =>
                {
                    search_backward(rope, &look, pos, within.clone())
                }
                _ => hit,
            }
        };
        let landing = found.map_or(0, |(pos, end)| offset.applied(rope, pos, end.min(len)));
        let counted = found.map(|(pos, _)| super::count_matches(rope, &look, within, pos));
        let (counted, hit_lines) = match counted {
            Some((nth, total, lines)) => (Some((nth, total)), lines),
            None => (None, Vec::new()),
        };
        let id = self.current_buffer().id();
        let revision = self.current_buffer().revision();

        match found {
            // The match itself becomes the selection. Every motion leaves one —
            // that is the first thing the manual says about this editor — and a
            // search that only moved the cursor made `/` the one motion after
            // which `d` did something other than what the screen showed.
            Some((pos, end)) => {
                // On the match's last grapheme, not one past it — the selection
                // covers the cursor's own grapheme.
                let end = end.min(len);
                let head = motion::prev_grapheme(rope, end).max(pos);
                self.search_hit_lines = hit_lines;
                self.search_stand = counted.map(|(nth, total)| super::SearchStand {
                    buffer: id,
                    revision,
                    from: pos,
                    to: end.max(pos + 1),
                    nth,
                    total,
                });
                // **選區模式裏搜索是延伸，不是跳走**（對齊 helix）。
                // helix 的 select 下 `n`/`N` 綁的是 `extend_search_next`/`_prev`
                // （`keymap/default.rs` 的 select 層），而 `/` 的 `search` 在 select 下走
                // `Movement::Extend`、**模式不變**（`commands.rs` 的 `search_impl`）。
                // 所以這裏不許無條件 `self.extend = false`：那樣 `v` 之後按一下 `/`
                // 就掉回 Normal，選區也没了。錨點留着，頭走到這一處**去的那一頭**：往前是最後一個字，
                // 往回是第一個字。
                //
                // **…and under helix the match is a selection of its own**
                // (`e` `*` `v` `n` `n` `c` gives `X dog X dog X` there, not one
                // selection from the first `cat` to the last). `search_impl` with
                // `Movement::Extend` *pushes* the match and makes it primary;
                // the selections already made stay. vim's visual `n` grows the
                // one selection, and the vim keymap keeps that.
                // `n` and `N` are twins and say which; `/` asks the rule.
                match (self.extend, vim) {
                    (true, false) => {
                        let mut found = crate::selection::Range::new(pos, head);
                        if !forward {
                            found = crate::selection::Range::new(head, pos);
                        }
                        let merged = self.sel.push(found);
                        self.say_the_merge(merged);
                    }
                    // vim's Visual cursor goes to the match's first
                    // character either way, as Normal mode's does.
                    (true, true) => self.sel.set_head(landing),
                    // vim's cursor goes to the match's first character
                    // (on the last, `/bar` then `x` would take the `r`).
                    (false, true) => {
                        self.sel.set_anchor(landing);
                        self.sel.set_head(landing);
                        let merged = self.sel.normalize();
                        self.say_the_merge(merged);
                    }
                    // The primary moves to the match and the others stay, as
                    // helix's `Movement::Move` does — and if it lands on one of
                    // them, the two are one.
                    (false, false) => {
                        self.sel.set_anchor(pos);
                        self.sel.set_head(head);
                        let merged = self.sel.normalize();
                        self.say_the_merge(merged);
                    }
                }
                self.refresh_goal_column();
            }
            // Warning: **說給人看的式子裏不許有我們自己加的那一段**。智能大小寫把 `(?i)` 寫進式子裏（`smart_cased`，那是正則引擎自
            // 己的旗標，不另外實現一套）；面板那一路要是把穿好衣服的那一整條存進
            // `last_search`，找不到的時候狀態欄就寫着「找不到：(?i)zhongguo」，而那
            // 四個字符不是打的人寫的。
            None if scoped => {
                self.fail_the_motion();
                self.search_stand = None;
                self.status = say!("find.not-in-table", as_typed(&pattern));
            }
            None => {
                self.fail_the_motion();
                self.search_stand = None;
                self.status = say!("find.not-found", as_typed(&pattern));
            }
        }
    }

    /// **`[3/17]`: which match the caret stands in, and of how many** — vim's
    /// `searchcount()`, shown after `/`, `n` and `N`. Gone once the caret
    /// leaves the match or the text changes, so it never counts a stale list.
    pub fn search_index(&self) -> Option<(usize, usize)> {
        let stand = self.search_stand?;
        let buffer = self.current_buffer();
        let here = self.caret();
        let fresh = stand.buffer == buffer.id() && stand.revision == buffer.revision();
        (fresh && (stand.from..stand.to).contains(&here)).then_some((stand.nth, stand.total))
    }

    /// **The lines the search found hits on**, for the scrollbar: while the
    /// status line counts them ([`Self::search_index`]) and only then, so
    /// the marks go with the count — at the first edit, and once the caret
    /// leaves the hit. Kept from the pass that counted them; nothing is
    /// searched again to draw them.
    pub fn search_hit_lines(&self) -> &[u32] {
        match self.search_index() {
            Some(_) => &self.search_hit_lines,
            None => &[],
        }
    }

    /// **The other hits of `/`, `n` and `N` on the page** (#1118), as char
    /// spans in order, the one the caret stands in left out: lit the faint
    /// ground the search panel gives its other hits, while the status line
    /// counts them ([`Self::search_index`]) and only then, so they go with the
    /// count and the scrollbar's marks — at the first edit, and once the caret
    /// leaves the hit.
    ///
    /// `spans` are the char ranges the front end draws, as
    /// [`Self::selection_copies`] takes them. Only a line the count found a
    /// hit on is read again, from its start so that `^` and `\b` read as they
    /// did, and no further than the page draws of it and a few hundred
    /// characters more: a line of a megabyte costs what is on the screen.
    pub fn search_hits_in(&self, spans: &[(usize, usize)]) -> Vec<(usize, usize)> {
        let Some(stand) = self.search_stand.filter(|_| self.search_index().is_some()) else {
            return Vec::new();
        };
        let Ok(look) = self.last_search_look() else {
            return Vec::new();
        };
        let rope = self.current_buffer().rope();
        let len = rope.len_chars();
        let mut out: Vec<(usize, usize)> = Vec::new();
        // Each line once, from its start, to the end of the last span drawn
        // of it.
        let mut lines: Vec<(usize, usize)> = Vec::new();
        for &(from, to) in spans {
            let (from, to) = (from.min(len), to.min(len));
            for line in rope.char_to_line(from)..=rope.char_to_line(to) {
                match lines.last_mut() {
                    Some((l, end)) if *l == line => *end = (*end).max(to),
                    _ => lines.push((line, to)),
                }
            }
        }
        for (line, drawn_to) in lines {
            if self.search_hit_lines.binary_search(&(line as u32)).is_err() {
                continue;
            }
            let start = rope.line_to_char(line);
            let end = motion::line_end(rope, start).min(drawn_to.max(start) + 256);
            let text = rope.slice(start..end).to_string();
            out.extend(
                look.spans(&text)
                    .into_iter()
                    .map(|(a, b)| (start + a, start + b))
                    .filter(|&(a, _)| a != stand.from),
            );
        }
        out
    }

    // ---- Substitute (Feature #15) -----------------------------------------

    /// **`:s` as typed**: a range written backwards asked about first
    /// (`line` is run again on the answer), an empty pattern taken as the
    /// last one searched for, and the substitution kept for `:&`.
    pub(super) fn substitute_command(&mut self, how: Substitution<'_>, line: &str) {
        if self.asks_to_swap_rows(Some(&how.rows), line) {
            return;
        }
        // **An empty pattern is the last one searched for**, as in
        // vim (`:s//X/`); under vim a pattern written here is the
        // one `n` and `:s//` take next.
        let last;
        let pattern = match how.pattern.is_empty() {
            true => {
                last = self.last_search.clone();
                last.as_str()
            }
            false => how.pattern,
        };
        if pattern.is_empty() {
            self.status = say!("find.nothing-searched-yet");
            self.command_failed = true;
            return;
        }
        if self.as_vim()
            && !how.literal
            && !how.pinyin
            && !how.glyphs
            && self.last_search != pattern
        {
            self.last_search = pattern.to_string();
            self.hits = None;
        }
        let flags: String = [
            (how.global, 'g'),
            (how.ignore_case, 'i'),
            (how.literal, 'f'),
            (how.confirm, 'c'),
            (how.count_only, 'n'),
            (how.reshape, 't'),
            (how.pinyin, 'y'),
            (how.glyphs, 'j'),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, c)| *c)
        .collect();
        self.last_substitution = Some((pattern.to_string(), how.replacement.to_string(), flags));
        self.substitute(Substitution { pattern, ..how });
    }

    /// Replace `pattern` with `replacement` on the cursor's line, or on every
    /// line when `whole_file`; `global` replaces every match on a line.
    pub(super) fn substitute(&mut self, how: Substitution<'_>) {
        // **Failed until it finds a match**, as vim's `:s` is (E486): every
        // early return below is a failure that ends its `|` line.
        self.command_failed = true;
        if self.refuse_readonly() {
            return;
        }
        let Substitution {
            pattern,
            replacement,
            global,
            ignore_case,
            literal,
            confirm,
            count_only,
            reshape,
            pinyin,
            glyphs,
            rows,
        } = how;
        if pattern.is_empty() {
            self.status = say!("find.empty-pattern");
            return;
        }
        // **`f` — 照字面.** A manuscript is full of characters the regex engine
        // reads as instructions: `。` is safe, but `(注)`, `A.B`, `第1章*` and
        // every URL are not, and without it the writer who wants those characters
        // has to know which ones to backslash. `f` says 「these are the characters」
        // and does the escaping.
        let wanted = match literal {
            true => regex::escape(pattern),
            false => pattern.to_string(),
        };
        // `i` is the regex engine's own flag, so it is written into the
        // pattern rather than reimplemented here.
        let cased = match ignore_case {
            true => format!("(?i){wanted}"),
            false => wanted,
        };
        // `\n` matches a line break (vim's `:%s/,\n/, /` joins lines), and
        // only then are the lines read as one text: every other pattern goes
        // line by line, which keeps a long line's substitution to its length.
        let across = !literal && breaks_lines(pattern);
        let cased = match across {
            true => across_lines(&cased),
            false => cased,
        };
        // **替換不走智能大小寫**（見 [`Self::compile_exactly`]）：`i` 旗標是放寬那
        // 一次的唯一辦法，而 `cased` 上面已經按它寫好了。
        let re = match self.compile_exactly(&cased) {
            Ok(re) => re,
            Err(message) => {
                self.status = message;
                return;
            }
        };
        // The right-hand side goes literal too: with the pattern escaped there
        // are no groups for a `$1` to name, so a `$` can only be the writer's
        // own — a price, a shell line, a LaTeX formula. `\r` and `\t` still
        // resolve, because Enter submits the prompt and there is no other way
        // to type them.
        let ending = self.current_buffer().ending();
        let replacement = match (literal, self.as_vim()) {
            (true, _) => unescape_replacement(replacement, ending).replace('$', "$$"),
            (false, true) => {
                let written = with_previous_replacement(replacement, &self.last_vim_substitute);
                let template = unescape_replacement(&vim_replacement(&written), ending);
                self.last_vim_substitute = written;
                template
            }
            (false, false) => unescape_replacement(replacement, ending),
        };

        // 同 `/` 那一頭：一支匹配器，兩個旗標只改它怎麼造。
        //
        // `j` 折字形是**式子變換**（折完還是一條正則，`$1` 照樣展得開），`y` 讀音
        // 是**另一組跨度**——兩樣都掛在同一個 `Look` 上，疊得起來。
        let look = match (pinyin, glyphs) {
            (false, false) => super::find::Look::plain(re),
            _ => self
                .flagged_look(&cased, pinyin, glyphs)
                .unwrap_or_else(|| super::find::Look::plain(re)),
        };
        let text = self.current_buffer().text();
        let chosen = match self.substitution_rows(rows) {
            Ok(chosen) => chosen,
            Err(why) => {
                self.status = why;
                return;
            }
        };
        // **`c` — 逐處確認** (#415): 「防止一下子全部都替换了」. `n` still wins
        // when both were written: it says change nothing, which is the safer
        // of the two readings of a line that asks for both.
        if confirm && !count_only {
            self.start_confirming(&look, &replacement, global, &chosen, reshape, across);
            return;
        }
        let mut count = 0usize;
        let mut rebuilt = String::with_capacity(text.len());
        // The last line substituted, counted in the new text.
        let (mut row, mut last_hit) = (0usize, None);
        // The line each line now begins on, for the marks, and the lines a
        // match joined to the one above.
        let (mut rows, mut joined) = (Vec::new(), Vec::new());
        // vim reads `:s/\n//` as a join (`ex_join`), which leaves the cursor
        // where the last line was joined on.
        let mut joined_at = None;
        // …and moves the marks on the lines it joins as `J` does, onto the
        // line above, where vim's other joins delete them.
        let mut shifts = Vec::new();

        if across {
            let done = replace_across_lines(&text, &look, &replacement, global, &chosen);
            (rebuilt, count, rows, joined, last_hit) =
                (done.text, done.count, done.rows, done.joined, done.last_row);
            if pattern == "\\n"
                && replacement.is_empty()
                && !ignore_case
                && !reshape
                && !pinyin
                && !glyphs
            {
                joined_at = done.last_join;
                shifts = join_shifts(&text, &joined);
            }
        } else {
            for (idx, line) in text.split_inclusive('\n').enumerate() {
                rows.push(row);
                if chosen.has(idx) {
                    // 換行符不進正則，原樣寫回去（CRLF 也原樣）——見
                    // [`crate::editor::line_body`]。
                    let (body, eol) = crate::editor::line_body(line);
                    let (new_line, n) =
                        replace_in_line(body, &look, &replacement, global, self.as_vim());
                    count += n;
                    let breaks = new_line.matches('\n').count();
                    if n > 0 {
                        last_hit = Some(row + breaks);
                    }
                    row += breaks;
                    rebuilt.push_str(&new_line);
                    rebuilt.push_str(eol);
                    // A last line with no break of its own that now ends in
                    // one made a line after it, which needs its own break, as
                    // vim's last line has.
                    if eol.is_empty() && n > 0 && new_line.ends_with('\n') {
                        rebuilt.push_str(ending);
                    }
                } else {
                    rebuilt.push_str(line);
                }
                row += usize::from(line.ends_with('\n'));
            }
        }

        // A substitution rewrites whole lines, so the cell guard cannot judge it
        // character by character. What it can check is the thing the guard
        // exists to protect: that no row gained or lost a cell.
        if count > 0 && !reshape {
            if let Some(why) = self.substitution_breaks_the_grid(&rebuilt) {
                self.status = why;
                return;
            }
        }
        // `n` in vi means "count, and change nothing".
        self.command_failed = count == 0;
        if count_only {
            self.status = say!("find.substitute-nothing-changed", count);
            return;
        }
        // Warning: **配中了不等於改了**。零寬的式子（` *$`、`x*`）每一行都配得中，
        // 而換上去的和換下來的一模一樣；這時不許記撤銷點、掛 `[+]`、讓 `:w` 真的寫一
        // 遍盤。報的處數不動（vim 也報配中幾處），只是檔没
        // 變就什麽都不做。
        if count > 0 && rebuilt != text {
            self.snapshot();
            let len = self.current_buffer().char_count();
            let done = self.without_cell_guard(|e| {
                e.current_buffer_mut()
                    .rewrite_rows(0..len, &rebuilt, &rows, &joined, &shifts)
            });
            if !self.applied(done) {
                self.command_failed = true;
                return;
            }
            self.clamp_cursor();
            self.sel.set_anchor(self.sel.head());
            self.refresh_goal_column();
        }
        // **The cursor goes to the last line substituted**, on its first
        // non-blank, even when the text came out the same (vim's `:h :s`,
        // as nvim does).
        if let Some(at) = joined_at {
            self.set_cursor(at);
        } else if let Some(line) = last_hit {
            let rope = self.current_buffer().rope();
            let line = line.min(motion::last_line(rope));
            let at = motion::line_first_non_blank(rope, rope.line_to_char(line));
            self.set_cursor(at);
        }
        self.status = say!("find.substitute-changed", count);
    }

    /// **The last `:s` again** (vim's `:&`, `&`, `g&`): its pattern, or the
    /// last one searched for when `searched`, and its replacement, with its
    /// flags when `keep_flags` and `flags` added, over `rows`.
    pub(super) fn substitute_again(
        &mut self,
        keep_flags: bool,
        flags: &str,
        rows: crate::command::Rows,
        searched: bool,
    ) {
        let Some((pattern, replacement, kept)) = self.last_substitution.clone() else {
            self.status = say!("find.nothing-substituted-yet");
            self.command_failed = true;
            return;
        };
        let pattern = match searched && !self.last_search.is_empty() {
            true => self.last_search.clone(),
            false => pattern,
        };
        let flags = match keep_flags {
            true => format!("{kept}{flags}"),
            false => flags.to_string(),
        };
        let on = |c: char| flags.contains(c);
        self.substitute(Substitution {
            pattern: &pattern,
            replacement: &replacement,
            global: on('g'),
            ignore_case: on('i'),
            literal: on('f'),
            confirm: on('c'),
            count_only: on('n'),
            reshape: on('t'),
            pinyin: on('y'),
            glyphs: on('j'),
            rows,
        });
    }

    /// **這個範圍是反的嗎** —— 是就交寫的那兩個行號。
    ///
    /// 只有 `Rows::Span` 可能反。交的是 **讀者寫的那兩個數**，所以 `:$,1s` 在三行的檔上報的是「第 3 行到第 1 行」，
    /// 而不是 `$`。對調本身照舊由 [`Self::substitution_rows`] 做。
    ///
    /// 行號越界的那一種不在這裏答——那一支是 [`Self::substitution_rows`]，它報
    /// 「没有第 N 行」，而一個不存在的行談不上方向。
    pub(super) fn a_backwards_range(&self, rows: &crate::command::Rows) -> Option<(usize, usize)> {
        use crate::command::{Bound, Rows};
        let Rows::Span(a, b) = rows else { return None };
        let rope = self.current_buffer().rope();
        let last = motion::last_line(rope);
        let cursor = rope.char_to_line(self.caret().min(rope.len_chars())) + 1;
        let shown = |b: &Bound| {
            b.number(cursor, last + 1, |name| {
                Ok::<_, ()>(self.mark_line(name).map_or(0, |line| line + 1))
            })
            .unwrap_or(0)
        };
        let (first, second) = (shown(a), shown(b));
        (first > second && second >= 0).then_some((first as usize, second as usize))
    }

    /// The lines a `:s` range names, as a question a line number can be put to.
    pub(super) fn substitution_rows(&self, rows: crate::command::Rows) -> Result<Chosen, String> {
        use crate::command::{Bound, Rows};
        let rope = self.current_buffer().rope();
        let last_line = motion::last_line(rope);
        // Warning: **没有的那一行不許悄悄夾到末行**。寫成
        // `n.saturating_sub(1).min(last_line)` 的話，三行的檔上 `:99s/a/X/` 改的是**第
        // 三行**，還報「換了 1 處」——把 `:9s` 打成 `:91s` 就會改掉一章的結尾。
        // vim 報 `E16: Invalid range`，一個字不動。Line 0 is the first line,
        // as in vim (`:0s`, `:0,2s`).
        let cursor = rope.char_to_line(self.caret().min(rope.len_chars())) + 1;
        let resolve = |b: Bound| -> Result<usize, String> {
            match b.number(cursor, last_line + 1, |name| {
                self.mark_line(name).map(|line| line + 1)
            })? {
                n if n < 0 => Err(say!("find.line-before-the-first", n)),
                0 => Ok(0),
                n if n as usize > last_line + 1 => Err(say!("find.no-such-line", n, last_line + 1)),
                n => Ok(n as usize - 1),
            }
        };
        // A range that names the selection names every one of them under
        // helix's keymap, as the commands that act on each selection do.
        let naming_it = matches!(
            rows,
            Rows::Selection | Rows::Span(Bound::Mark('<'), Bound::Mark('>'))
        );
        if let Some(lines) = self.every_selected_line().filter(|_| naming_it) {
            return Ok(Chosen::These(lines));
        }
        Ok(match rows {
            Rows::All => Chosen::Span(0, last_line),
            Rows::Span(a, b) => {
                let (a, b) = (resolve(a)?, resolve(b)?);
                Chosen::Span(a.min(b), a.max(b))
            }
            // No range written: the lines the *selection* covers. Reading the
            // cursor's line instead meant that after `x` — which leaves the
            // cursor on the line below the one it selected — `:s` edited a
            // line the writer had not selected and could not see was selected.
            Rows::Selection => {
                let (first, last) = self.selected_lines();
                Chosen::Span(first, last)
            }
        })
    }

    /// **The lines every selection covers**, each once and in order, when
    /// helix's keymap holds more than one.
    fn every_selected_line(&self) -> Option<Vec<usize>> {
        if self.as_vim() || !self.sel.is_plural() {
            return None;
        }
        let rope = self.current_buffer().rope();
        let mut lines = Vec::new();
        for range in self.sel.iter() {
            let (start, end) = range.span();
            // The character the caret stands on is selected too, as in
            // [`Self::selection`].
            let end = match self.mode == Mode::Insert {
                true => end,
                false => motion::next_grapheme(rope, end),
            };
            let first = rope.char_to_line(start.min(rope.len_chars()));
            let last = match end > start {
                true => rope.char_to_line((end - 1).min(rope.len_chars())),
                false => first,
            };
            lines.extend(first..=last);
        }
        lines.sort_unstable();
        lines.dedup();
        Some(lines)
    }

    /// The first and last line the selection covers.
    pub(super) fn selected_lines(&self) -> (usize, usize) {
        let rope = self.current_buffer().rope();
        let (start, end) = self.selection();
        let first = rope.char_to_line(start);
        let last = match end > start {
            true => rope.char_to_line(end.saturating_sub(1)),
            false => first,
        };
        (first, last)
    }

    /// **The line vim's `'<` or `'>` names in a range**: the first or last
    /// line of the selection up, when the line was given from Visual mode,
    /// else of the last Visual selection (`:h '<`), as vim reads them.
    /// Under helix, where a selection stands without a mode, always of the
    /// selection.
    pub(super) fn mark_line(&self, name: char) -> Result<usize, String> {
        if matches!(name, '<' | '>') && (self.extend || self.block.is_some() || !self.as_vim()) {
            let (first, last) = self.selected_lines();
            return Ok(if name == '<' { first } else { last });
        }
        let at = self
            .mark_here(name)
            .ok_or_else(|| say!("goto.no-such-mark", name))?;
        Ok(self.current_buffer().rope().char_to_line(at))
    }

    // ---- `:s …c` — one match at a time (#415) -----------------------------

    /// Open the walk and put the first question.
    fn start_confirming(
        &mut self,
        look: &super::find::Look,
        replacement: &str,
        global: bool,
        chosen: &Chosen,
        reshape: bool,
        across: bool,
    ) {
        let text = self.current_buffer().text();
        let ending = self.current_buffer().ending();
        let hits = match across {
            true => hits_across_lines(&text, look, replacement, global, chosen),
            false => hits_in_lines(
                &text,
                look,
                replacement,
                global,
                chosen,
                ending,
                self.as_vim(),
            ),
        };
        self.command_failed = hits.is_empty();
        self.ask_or_finish(Confirming {
            reshape,
            hits,
            next: 0,
            shift: 0,
            changed: 0,
            skipped: 0,
            all: false,
            snapped: false,
            rest: None,
            land: None,
        });
    }

    /// Write every match still undecided, in **one** pass.
    ///
    /// Warning: This is what `a` runs, and it exists because the obvious loop is
    /// quadratic. `write_one` copies the whole document for the grid guard —
    /// fine at one keystroke per `y`, ruinous when `a` does it N times with
    /// no key in between: on a 680 KB chapter with 20,000 matches that loop
    /// ran for half a minute on the main thread, with no progress and no key
    /// that could stop it. A writer watching a frozen screen kills the
    /// process, and loses both the substitution and the last few seconds of
    /// typing.
    ///
    /// One pass, one grid check, one `replace` — the same shape [`substitute`]
    /// uses.
    ///
    /// [`substitute`]: Self::substitute
    fn finish_all(&mut self, walk: &mut Confirming) -> Option<String> {
        let text = self.current_buffer().text();
        let rest = &walk.hits[walk.next.min(walk.hits.len())..];
        let mut rebuilt = String::with_capacity(text.len());
        // Char and byte of the text copied so far; the hits come in order.
        let (mut char_at, mut byte_at) = (0usize, 0usize);
        let mut byte_of = |to: usize| {
            byte_at += text[byte_at..]
                .chars()
                .take(to.saturating_sub(char_at))
                .map(char::len_utf8)
                .sum::<usize>();
            char_at = char_at.max(to);
            byte_at
        };
        let mut copied = 0usize;
        // Where the last replacement ends in the text rebuilt, in chars.
        let (mut grown, mut last_end) = (0isize, None);
        for hit in rest {
            let at = |n: usize| n.checked_add_signed(walk.shift).unwrap_or(0);
            let (b0, b1) = (byte_of(at(hit.start)), byte_of(at(hit.end)));
            rebuilt.push_str(&text[copied..b0]);
            rebuilt.push_str(&hit.text);
            copied = b1;
            let put = hit.text.chars().count();
            last_end = (at(hit.start) + put).checked_add_signed(grown);
            grown += put as isize - (hit.end - hit.start) as isize;
        }
        rebuilt.push_str(&text[copied..]);
        let changed = rest.len();
        walk.next = walk.hits.len();
        let why = self.write_the_rest(walk, &rebuilt, changed);
        if let (None, Some(end)) = (&why, last_end) {
            let rope = self.current_buffer().rope();
            let end = end.min(rope.len_chars());
            walk.land = Some(motion::line_first_non_blank(
                rope,
                rope.line_to_char(rope.char_to_line(end)),
            ));
        }
        why
    }

    /// The end of [`Self::finish_all`]: write `rebuilt`, which changed
    /// `changed` matches, as one step.
    fn write_the_rest(
        &mut self,
        walk: &mut Confirming,
        rebuilt: &str,
        changed: usize,
    ) -> Option<String> {
        if changed == 0 {
            return None;
        }
        // The grid guard, once for the whole batch rather than once per match.
        // Refusing the batch is the honest answer: every `y` already given is
        // in the buffer and stays there, and the walk closes saying why.
        if !walk.reshape {
            if let Some(why) = self.substitution_breaks_the_grid(rebuilt) {
                return Some(why);
            }
        }
        // **One `u` undoes the whole walk** — see `write_one`.
        if !walk.snapped {
            self.snapshot();
            walk.snapped = true;
        }
        let len = self.current_buffer().char_count();
        let done = self.without_cell_guard(|e| e.current_buffer_mut().rewrite(0..len, rebuilt));
        if !self.applied(done) {
            return Some(self.status.clone());
        }
        walk.changed += changed;
        None
    }

    /// Show the next match and wait for a key, or close the walk and report.
    fn ask_or_finish(&mut self, mut walk: Confirming) {
        if walk.all {
            let why = self.finish_all(&mut walk);
            self.close_confirming(&walk, why);
            return;
        }
        // `if`, not `while`: with `a` handled above, the body always either
        // puts the question and returns or falls through to the close.
        if let Some(hit) = walk.next_hit() {
            // **The match is the selection**, so the writer is looking at the
            // thing the question is about — and at the sentence around it,
            // which is what they are actually judging.
            let head = {
                let rope = self.current_buffer().rope();
                let end = hit.end.min(rope.len_chars());
                motion::prev_grapheme(rope, end).max(hit.start)
            };
            self.sel.set_anchor(hit.start);
            self.sel.set_head(head);
            self.extend = false;
            self.refresh_goal_column();
            self.status = say!("substitute.confirm-this-one", hit.found, hit.text);
            self.pending = Pending::Confirm;
            self.confirming = Some(walk);
            return;
        }
        self.close_confirming(&walk, None);
    }

    /// Write one match, or say why it cannot be written.
    fn write_one(&mut self, walk: &mut Confirming, hit: &Hit) -> Option<String> {
        if !walk.reshape {
            // The grid guard, asked one match at a time — so a substitution
            // that would break a row is refused **at the match that breaks
            // it**, and every answer already given still stands.
            let rope = self.current_buffer().rope();
            let (from, to) = (rope.char_to_byte(hit.start), rope.char_to_byte(hit.end));
            let mut rebuilt = rope.to_string();
            rebuilt.replace_range(from..to, &hit.text);
            if let Some(why) = self.substitution_breaks_the_grid(&rebuilt) {
                return Some(why);
            }
        }
        // **One `u` undoes the whole walk.** A writer who says 「算了」 after
        // twenty `y`s means all twenty, not the twentieth. Taken at the first
        // accepted change, so answering `n` to everything leaves no undo step
        // standing for a document nothing happened to.
        if !walk.snapped {
            self.snapshot();
            walk.snapped = true;
        }
        let done = self.without_cell_guard(|e| {
            e.current_buffer_mut()
                .replace(hit.start..hit.end, &hit.text)
        });
        if !self.applied(done) {
            return Some(self.status.clone());
        }
        walk.changed += 1;
        walk.next += 1;
        walk.shift += hit.text.chars().count() as isize - (hit.end - hit.start) as isize;
        let rope = self.current_buffer().rope();
        let end = (hit.start + hit.text.chars().count()).min(rope.len_chars());
        walk.land = Some(rope.line_to_char(rope.char_to_line(end)));
        None
    }

    /// Close the walk and say what it did.
    fn close_confirming(&mut self, walk: &Confirming, why: Option<String>) {
        self.pending = Pending::None;
        self.confirming = None;
        if let Some(at) = walk.land.filter(|_| why.is_none() && self.as_vim()) {
            self.sel = crate::selection::Selections::one(crate::selection::Range::at(at));
        }
        self.clamp_cursor();
        self.sel.set_anchor(self.sel.head());
        self.refresh_goal_column();
        // A walk stopped by a refusal ends its line there, as a failing
        // command does.
        let rest = walk.rest.clone().filter(|_| why.is_none());
        self.status = match (why, walk.changed + walk.skipped) {
            (Some(why), _) => why,
            // Nothing matched at all: the ordinary answer, not 「0 換 0 跳」.
            (None, 0) => say!("find.substitute-changed", 0),
            (None, _) => say!("substitute.confirm-done", walk.changed, walk.skipped),
        };
        if let Some(rest) = rest {
            self.run_the_rest_of_the_line(&rest);
        }
    }

    /// **Run what followed a `c` walk on its `|` line**, in the walk's undo
    /// step: one `u` takes back the whole line, as in vim. A walk the rest
    /// opens joins the same step.
    fn run_the_rest_of_the_line(&mut self, rest: &str) {
        let said = std::mem::take(&mut self.status);
        let was = self.current_buffer_mut().begin_undo_group();
        let id = self.current_buffer().id();
        match self.execute(rest) {
            Ok(CommandOutcome::Quit) => self.quit_from_binding = true,
            Ok(CommandOutcome::Continue) => {}
            Err(err) => self.status = err.to_string(),
        }
        if let Some(i) = self.buffer_with(id) {
            self.with_buffer(i, |e| e.current_buffer_mut().end_undo_group(was));
        }
        if let Some(walk) = self.confirming.as_mut() {
            walk.snapped = true;
        }
        if self.status.is_empty() {
            self.status = said;
        }
    }

    /// Answer the question a `:s …c` is asking (#415).
    pub(super) fn answer_confirm(&mut self, key: Key) {
        let Some(mut walk) = self.confirming.take() else {
            self.pending = Pending::None;
            return;
        };
        // The match on screen is the next undecided one — nothing can have
        // touched the buffer since, because this pending eats every key.
        let Some(hit) = walk.next_hit() else {
            self.close_confirming(&walk, None);
            return;
        };
        match key {
            Key::Char('y') => {
                if let Some(why) = self.write_one(&mut walk, &hit) {
                    self.close_confirming(&walk, Some(why));
                    return;
                }
            }
            Key::Char('n') => {
                walk.skipped += 1;
                walk.next += 1;
                walk.land = Some(hit.start);
            }
            Key::Char('a') => walk.all = true,
            Key::Char('l') => {
                let why = self.write_one(&mut walk, &hit);
                self.close_confirming(&walk, why);
                return;
            }
            Key::Char('q') | Key::Esc => {
                walk.land = Some(hit.start);
                self.close_confirming(&walk, None);
                return;
            }
            // **Any other key leaves the question standing.** This is the flag
            // whose whole job is not changing what the writer has not looked
            // at; a stray keystroke must not be able to answer it.
            _ => {}
        }
        self.ask_or_finish(walk);
    }
}

impl Confirming {
    /// The next match still to be decided, where it stands now.
    fn next_hit(&self) -> Option<Hit> {
        let hit = self.hits.get(self.next)?;
        let at = |n: usize| n.checked_add_signed(self.shift).unwrap_or(0);
        Some(Hit {
            start: at(hit.start),
            end: at(hit.end),
            found: hit.found.clone(),
            text: hit.text.clone(),
        })
    }
}

/// **How far right `J` moves the places on each joined line**: the length
/// of the line it now follows, the lines joined before it included, for
/// `joined` in order.
fn join_shifts(text: &str, joined: &[usize]) -> Vec<usize> {
    let bodies: Vec<usize> = text
        .split_inclusive('\n')
        .map(|line| crate::editor::line_body(line).0.chars().count())
        .collect();
    let mut shifts: Vec<usize> = Vec::with_capacity(joined.len());
    for (i, &line) in joined.iter().enumerate() {
        let before = line
            .checked_sub(1)
            .and_then(|above| bodies.get(above))
            .copied()
            .unwrap_or(0);
        let carried = match i.checked_sub(1) {
            Some(j) if joined[j] + 1 == line => shifts[j],
            _ => 0,
        };
        shifts.push(carried + before);
    }
    shifts
}

/// **一條式子裏，打的人自己寫的那一段** —— 報給他看的時候用這一支。
///
/// 智能大小寫把 `(?i)` 寫在式子前面（見 [`Editor::smart_cased`]：那是正則引擎自己的
/// 旗標，不另外實現一套），而搜索面板把穿好衣服的那一整條存進了 `last_search`。於是
/// 找不到的時候狀態欄寫着「找不到：(?i)zhongguo」——那四個字符是編輯器加的，不該讓
/// 人回去找自己哪裏打錯了。
fn as_typed(pattern: &str) -> &str {
    pattern.strip_prefix("(?i)").unwrap_or(pattern)
}

/// **vim's search offset** (`:h search-offset`), what follows the closing
/// `/` of a `/` line (`?` of a `?` one): kept with the pattern, so `n` and
/// `N` go where the search went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SearchOffset {
    #[default]
    None,
    /// `/pat/+2`, `/pat/-`: lines from the match's, at the line's start; an
    /// operator takes whole lines.
    Lines(isize),
    /// `/pat/s-1`, `/pat/b+2`: characters from the match's first.
    Start(isize),
    /// `/pat/e`, `/pat/e+1`: characters from the match's last; an operator
    /// takes the character it lands on.
    End(isize),
}

impl SearchOffset {
    /// The offset `text` spells; anything after it is let go, as vim does
    /// (`/and/or` looks for `and`).
    pub(super) fn read(text: &str) -> Self {
        let number = |s: &str| -> isize {
            let (sign, rest) = match s.strip_prefix('-') {
                Some(rest) => (-1, rest),
                None => (1, s.strip_prefix('+').unwrap_or(s)),
            };
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            match digits.parse::<isize>() {
                Ok(n) => sign * n,
                Err(_) if s.starts_with(['+', '-']) => sign,
                Err(_) => 0,
            }
        };
        match text.chars().next() {
            Some('e') => Self::End(number(&text[1..])),
            Some('s' | 'b') => Self::Start(number(&text[1..])),
            Some(c) if c.is_ascii_digit() || c == '+' || c == '-' => Self::Lines(number(text)),
            _ => Self::None,
        }
    }

    /// Where a match from `start` to `end` (one past its last character)
    /// puts the cursor.
    pub(super) fn applied(self, rope: &ropey::Rope, start: usize, end: usize) -> usize {
        match self {
            Self::None => start,
            Self::Start(n) => step_past_breaks(rope, start, n),
            Self::End(n) => step_past_breaks(rope, motion::prev_grapheme(rope, end).max(start), n),
            Self::Lines(n) => {
                let line = (rope.char_to_line(start.min(rope.len_chars())) as isize + n)
                    .clamp(0, motion::last_line(rope) as isize);
                rope.line_to_char(line as usize)
            }
        }
    }

    /// Where the next search starts from `at`, the offset taken back, so a
    /// search does not stand still on its own offset (`/pat/s-2` then `n`).
    pub(super) fn undone(self, rope: &ropey::Rope, at: usize) -> usize {
        match self {
            Self::Start(n) | Self::End(n) => step_past_breaks(rope, at, -n),
            _ => at,
        }
    }
}

/// `n` characters on from `at` (back when negative), as vim's `incl` and
/// `decl` count them: a non-empty line's break is no place to stand.
fn step_past_breaks(rope: &ropey::Rope, mut at: usize, n: isize) -> usize {
    let len = rope.len_chars();
    let breaks = |c: char| c == '\n' || c == '\r';
    for _ in 0..n.unsigned_abs() {
        if n > 0 {
            let next = motion::next_grapheme(rope, at);
            if next >= len {
                break;
            }
            let line = rope.char_to_line(next);
            at = match breaks(rope.char(next)) && next > rope.line_to_char(line) {
                true if line + 1 < rope.len_lines() && rope.line_to_char(line + 1) < len => {
                    rope.line_to_char(line + 1)
                }
                true => break,
                false => next,
            };
        } else {
            if at == 0 {
                break;
            }
            let line = rope.char_to_line(at);
            let prev = motion::prev_grapheme(rope, at);
            at = match at == rope.line_to_char(line)
                && line > 0
                && rope.line_to_char(line - 1) < prev
            {
                true => motion::prev_grapheme(rope, prev),
                false => prev,
            };
        }
    }
    at
}

/// A `/` line split where vim splits it: the pattern, and what follows its
/// first unescaped `delim`, when there is one.
pub(super) fn split_search_offset(line: &str, delim: char) -> Option<(&str, &str)> {
    let mut escaped = false;
    for (at, c) in line.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            c if c == delim => return Some((&line[..at], &line[at + c.len_utf8()..])),
            _ => {}
        }
    }
    None
}
