//! Ruby mode — 注音/拼音 above the line (#65).

use super::*;
use yumete_cjk::actions::PlaceCmd;

impl Editor {
    // ---- Ruby mode (Feature #65) ------------------------------------------

    /// The dialect this buffer is written in, from its file extension — and
    /// the brace form in a Markdown file where it is the only spelling read:
    /// a writer who turned the others off writes `{…|…}`.
    fn file_dialect(&self) -> Dialect {
        let read = self.ruby_configured();
        let markdown = self.current_buffer().syntax() == crate::syntax::Syntax::Markdown;
        if markdown && read == Dialects::only(Dialect::Markdown) {
            return Dialect::Markdown;
        }
        self.current_buffer()
            .path()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .and_then(Dialect::for_extension)
            .unwrap_or(Dialect::Html)
    }

    /// `:ruby-auto` — write the readings in, by word (Feature #234).
    ///
    /// **Why a word and not a character.** 了 is `le` in 為了 and `liǎo` in
    /// 了解, and every tool that annotates 拼音 one character at a time gets one
    /// of those wrong — Word's 拼音指南 included, which is why nobody uses it
    /// twice. The reading comes from the 讀音表 by whole word, so the polyphone
    /// is settled by the word it is in rather than by a coin toss over a
    /// dictionary entry; see [`yumete_cjk::Reader`].
    ///
    /// **What it cannot settle: a polyphone whose readings differ only in
    /// tone.** The 讀音表 is toneless — 認為 is stored `ren wei` — so 為 `wéi`
    /// and 為 `wèi` ask it the same question and it gives the same answer;
    /// 難, 好, 教 and 中 are the same shape. Those take the common reading and
    /// may need a hand. 了, 行, 和 and 長 differ in spelling and are settled.
    ///
    /// **`rare` is the one people actually want.** A novel with a reading over
    /// every character is a textbook, not a novel; a novel with a reading over
    /// the handful nobody knows is a novel a reader can finish. So `:ruby-auto
    /// rare` keeps only the words holding a character that **no** standard in
    /// current use carries — 通用規範, 通規繁, 臺灣, 香港 — and keeps the
    /// *word*, because one character of a two-character word read alone is
    /// worse typography than either extreme.
    ///
    /// The markup is mono-ruby ([`crate::ruby::SPLIT`]): one group per
    /// character, which is how CJK ruby is set and what [`crate::zong`] already
    /// spaces the 縱 out for.
    pub(super) fn auto_ruby(&mut self, rare: bool) {
        if self.refuse_readonly() {
            return;
        }
        if !self.reader.available() {
            self.status = say!("ruby.auto-no-readings");
            return;
        }
        let dialect = self.file_dialect();
        // A standing selection is the region; without one it is the whole file,
        // which is the pass a manuscript is actually given. `u` takes all of it
        // back in one step either way.
        let (from, to) = if self.sel.anchor() == self.sel.head() {
            (0, self.current_buffer().char_count())
        } else {
            self.selection()
        };
        let rebuilt = {
            let rope = self.current_buffer().rope();
            let first = rope.char_to_line(from);
            let last = rope.char_to_line(to.saturating_sub(1).max(from));
            let mut edits: Vec<(usize, usize, String)> = Vec::new();
            for line in first..=last.min(rope.len_lines().saturating_sub(1)) {
                let line_start = rope.line_to_char(line);
                let chars: Vec<char> = crate::zong::line_chars(rope, line);
                // Whatever is already annotated stays as it is: a reader who
                // corrected one reading by hand does not get it overwritten by
                // the command that offered to help.
                let groups = crate::ruby::all_groups(&chars);
                // The segmenter itself, not [`Self::segment_line`]: that one
                // drops words the reader can already see the edges of, which is
                // right for the overlay and wrong here — 字 sitting alone after
                // a `</ruby>` is exactly a word this pass has to annotate.
                let text: String = chars.iter().collect();
                for (ws, we) in self.segmenter.segment(&text) {
                    let (start, end) = (line_start + ws, line_start + we);
                    if start < from || end > to || we > chars.len() {
                        continue;
                    }
                    if groups.iter().any(|g| ws < g.end && g.start < we) {
                        continue;
                    }
                    let word: String = chars[ws..we].iter().collect();
                    if word.is_empty() || !word.chars().all(is_han) {
                        continue;
                    }
                    if rare && !word.chars().any(|c| self.reader.is_rare(c) == Some(true)) {
                        continue;
                    }
                    let Some(readings) = self.reader.read(&word) else {
                        continue;
                    };
                    // A reading that does not cover the word is not a reading —
                    // writing it would put syllables over the wrong characters.
                    if readings.len() != we - ws {
                        continue;
                    }
                    let split = crate::ruby::SPLIT.to_string();
                    let markup =
                        crate::ruby::markup(&chars[ws..we], &readings.join(&split), dialect);
                    edits.push((start, end, markup));
                }
            }
            if edits.is_empty() {
                None
            } else {
                let mut out = String::with_capacity(rope.len_chars());
                let mut at = 0usize;
                for (start, end, markup) in &edits {
                    out.push_str(&rope.slice(at..*start).to_string());
                    out.push_str(markup);
                    at = *end;
                }
                out.push_str(&rope.slice(at..rope.len_chars()).to_string());
                Some((edits.len(), out))
            }
        };
        let Some((n, rebuilt)) = rebuilt else {
            self.status = say!("ruby.auto-none");
            return;
        };
        // The same rule `:replace` and `:format ruby` keep: a 拆分表 whose cells
        // hold readings must not gain a field because a command rewrote it.
        if let Some(why) = self.substitution_breaks_the_grid(&rebuilt) {
            self.status = why;
            return;
        }
        self.snapshot();
        let len = self.current_buffer().char_count();
        let done = self.current_buffer_mut().rewrite(0..len, &rebuilt);
        if !self.applied(done) {
            return;
        }
        self.clamp_cursor();
        self.status = say!("ruby.auto-added", n);
    }

    /// Which lines `:ruby-format` must leave exactly as they stand (#333).
    ///
    /// A ``` fence is somebody's **example** of the markup, and the book most
    /// likely to hold one is a book about ruby — so the document that most
    /// wants this command was the one it damaged. Front matter goes with it:
    /// it is data, not prose.
    fn lines_of_code(&self) -> Vec<bool> {
        let lines = self.current_buffer().rope().len_lines();
        self.blocks_through(lines.saturating_sub(1))
            .into_iter()
            .map(|block| {
                matches!(
                    block,
                    crate::markdown::Block::Code { .. } | crate::markdown::Block::FrontMatter
                )
            })
            .collect()
    }

    /// Rewrite every reading in the buffer into one dialect (`:format-ruby-…`).
    pub(super) fn format_ruby(&mut self, dialect: Dialect) {
        if self.refuse_readonly() {
            return;
        }
        let text = self.current_buffer().text();
        let mut from = Dialects::NONE;
        for each in Dialect::ALL {
            if each != Dialect::Markdown || self.reads_braces() || dialect == Dialect::Markdown {
                from.insert(each);
            }
        }
        let Some((formatted, left)) = reformat_prose(&text, &self.lines_of_code(), dialect, from)
        else {
            self.status = say!("ruby.already-in-that-form", dialect.name());
            return;
        };
        // The same rule `:replace` keeps, in the sibling that rewrites just as
        // much text: `#ruby("永", "ㄩㄥˇ")` carries a comma, so reformatting a
        // 拆分表 whose cells hold readings gave every one of those rows an
        // extra field — silently, in one keystroke, across the whole file.
        if let Some(why) = self.substitution_breaks_the_grid(&formatted) {
            self.status = why;
            return;
        }
        self.snapshot();
        let len = self.current_buffer().char_count();
        let done = self.current_buffer_mut().rewrite(0..len, &formatted);
        if !self.applied(done) {
            return;
        }
        self.clamp_cursor();
        // **What it could not read, it says so about** (#331). A `<ruby>` this
        // parser cannot make sense of — one inside another, one that never
        // closes, `<rtc>`'s second annotation — is left exactly as it stands,
        // which is right; reporting the file converted while some of it was
        // not is what left the writer with a document in two dialects and no
        // way to know.
        self.status = match left {
            0 => say!("ruby.rewritten-as", dialect.name()),
            n => say!("ruby.rewritten-but-some-left", dialect.name(), n),
        };
    }

    /// Step Tab's completion through the matching commands, writing each onto
    /// the command line in turn.
    ///
    /// Only the command *word* completes: once there is a space the rest is an
    /// argument, and a file name is not something this list knows about.
    pub(super) fn cycle_completion(&mut self, step: isize) {
        let prefix = match &self.completion {
            Some((prefix, _)) => prefix.clone(),
            None => self.command_line.clone(),
        };
        // ⇥ 走的是面板畫的那一張，猜的那幾條也在上面。
        //
        // Warning: **不許先把 `completion` 取走**：取走之後
        // [`Self::command_rows`] 就退回去問命令行現在那一行，那是錯的。它自己認得
        // 存着的前綴。
        let (matches, _) = self.command_rows();
        if matches.is_empty() {
            return;
        }
        let n = matches.len() as isize;
        let next = match &self.completion {
            Some((_, i)) => (*i as isize + step).rem_euclid(n),
            // The first Tab lands on the first match going forward, and on the
            // last going back.
            None if step > 0 => 0,
            None => n - 1,
        } as usize;
        // Replace the word being completed, not the whole line: `:yume sch`
        // has to become `:yume-scheme`, not `scheme`.
        let (start, _) = command::complete_at(&prefix);
        if matches[next].name.is_empty() {
            return;
        }
        // A word promoted out of its parent's list writes the parent too:
        // picking `scheme` out of what `:yume` takes leaves `:yume-scheme`.
        let chosen = matches[next].written();
        self.command_line = format!("{}{chosen}", &prefix[..start.min(prefix.len())]);
        self.command_caret = self.command_line.chars().count();
        self.completion = Some((prefix, next));
    }

    /// Open Ruby mode on whatever the cursor is pointing at.
    ///
    /// Inside an existing group, the current reading is loaded so it can be
    /// corrected rather than retyped — and cleared and submitted to take the
    /// annotation off again. Over a selection, the reading typed here wraps it.
    pub(super) fn enter_ruby_mode(&mut self) {
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head());
        let line_start = rope.line_to_char(line);
        let chars: Vec<char> = crate::zong::line_chars(rope, line);
        let col = self.sel.head() - line_start;

        if let Some(group) = crate::ruby::group_at(&chars, col) {
            // As it reads, a reading per character with bars between: what
            // [`crate::ruby::markup`] takes back.
            self.command_line = group.reading_of(&chars);
            self.command_caret = self.command_line.chars().count();
            self.ruby_target = Some(RubyTarget::Existing {
                span: (line_start + group.start, line_start + group.end),
                base: (line_start + group.base.0, line_start + group.base.1),
                dialect: group.dialect,
            });
            self.mode = Mode::Ruby;
            return;
        }

        // With no selection this annotates the character under the cursor,
        // which is in the selection like any other; only an empty buffer has
        // nothing to annotate.
        let (start, end) = self.selection();
        if end <= start {
            self.status = say!("ruby.put-cursor-in-a-reading");
            return;
        }
        self.command_line.clear();
        self.command_caret = self.command_line.chars().count();
        self.ruby_target = Some(RubyTarget::New { span: (start, end) });
        self.mode = Mode::Ruby;
    }

    pub(super) fn on_ruby_key(&mut self, key: Key) {
        if self.register_into_the_line(key) {
            return;
        }
        let place = yumete_cjk::actions::Place::Prompt;
        match self.commands_in(place, key) {
            Some(commands) => {
                self.run_in_place(place, &commands, |e, name| e.reading_command(name))
            }
            None => {
                if let Key::Char(c) = key {
                    self.type_into_prompt(c);
                }
            }
        }
    }

    /// One of a prompt's commands, on the line a reading is typed into.
    pub(super) fn reading_command(&mut self, name: PlaceCmd) {
        match name {
            PlaceCmd::NormalMode => {
                self.command_line.clear();
                self.command_caret = self.command_line.chars().count();
                self.ruby_target = None;
                self.mode = Mode::Normal;
            }
            // Backspacing to empty does *not* leave: an empty reading is a
            // meaningful thing to submit here — it is how an annotation is
            // taken off — so it has to be reachable. Esc is the way out.
            PlaceCmd::DeleteCharBackward if self.command_line.is_empty() => {}
            PlaceCmd::Confirm => {
                let reading = std::mem::take(&mut self.command_line);
                let target = self.ruby_target.take();
                self.mode = Mode::Normal;
                self.command_caret = 0;
                if let Some(target) = target {
                    self.apply_reading(target, &reading);
                }
            }
            // **The same prompt keys as everywhere else.** A reading is typed
            // text like a command or a search, and this mode had no caret at
            // all: no `Left`, no `Home`, no `C-a`, no `C-w` — a typo in the
            // middle of a reading meant deleting back to it.
            other => self.edit_prompt(other),
        }
    }

    /// Write `reading` onto `target`, or strip the markup when it is empty.
    fn apply_reading(&mut self, target: RubyTarget, reading: &str) {
        if self.refuse_readonly() {
            return;
        }
        let (span, base, dialect) = match target {
            RubyTarget::Existing {
                span,
                base,
                dialect,
            } => (span, base, Some(dialect)),
            RubyTarget::New { span } => (span, span, None),
        };
        let rope = self.current_buffer().rope();
        if base.1 > rope.len_chars() || span.1 > rope.len_chars() {
            return;
        }
        // The base as it reads: written again, it is escaped again.
        let raw: String = rope.slice(base.0..base.1).chars().collect();
        let base_chars: Vec<char> = dialect
            .map_or(raw.clone(), |d| d.unescape(&raw))
            .chars()
            .collect();
        // An empty reading is how an annotation is removed: what is left is the
        // base, with the markup gone.
        let text = if reading.is_empty() {
            base_chars.iter().collect()
        } else {
            crate::ruby::markup(
                &base_chars,
                reading,
                dialect.unwrap_or_else(|| self.ruby_configured().writer()),
            )
        };

        // A reading is text, and text going into a row obeys the row's rule:
        // `a,b` typed as a reading must not go straight into the rope, past
        // every gate, giving the row it is on a field. Asked of the
        // *file*, not of `:table`, since nobody turns table mode on to annotate
        // a character.
        if let Some(why) = self.replacement_reshapes_the_grid(span, &text) {
            self.status = why;
            return;
        }
        self.snapshot();
        let done = self.current_buffer_mut().replace(span.0..span.1, &text);
        if !self.applied(done) {
            return;
        }
        self.sel.set_anchor(span.0);
        self.sel.set_head(span.0);
        self.clamp_cursor();
        self.status = if reading.is_empty() {
            say!("ruby.removed")
        } else {
            say!("ruby.set", reading)
        };
    }

    /// Write `n` as the count of the change `.` repeats, in place of the one
    /// it was made with: after a register (`"a`), before the command.
    pub(super) fn recount_the_last_edit(&mut self, n: usize) {
        let keys = &self.last_edit_keys;
        let lead = match keys.first() {
            Some(Key::Char('"')) if keys.len() >= 2 => 2,
            _ => 0,
        };
        let mut end = lead;
        while let Some(Key::Char(c)) = keys.get(end) {
            let first = end == lead;
            if !c.is_ascii_digit() || (first && *c == '0') {
                break;
            }
            end += 1;
        }
        // The count after the operator goes too (`d3w`, `g~2w`): the two
        // were multiplied into one, and that one is what `N.` replaces.
        let operator = match (keys.get(end), keys.get(end + 1)) {
            (Some(Key::Char('d' | 'c' | '<' | '>' | '=' | '!')), _) => 1,
            (Some(Key::Char('g')), Some(Key::Char('~' | 'u' | 'U' | '?' | 'q' | 'w' | '@'))) => 2,
            (Some(Key::Char('z')), Some(Key::Char('f'))) => 2,
            _ => 0,
        };
        if operator > 0 {
            let from = end + operator;
            let mut to = from;
            while let Some(Key::Char(c)) = keys.get(to) {
                if !c.is_ascii_digit() || (to == from && *c == '0') {
                    break;
                }
                to += 1;
            }
            self.last_edit_keys.drain(from..to);
        }
        let digits = n.to_string().chars().map(Key::Char).collect::<Vec<_>>();
        self.last_edit_keys.splice(lead..end, digits);
    }

    /// Replay the text typed during the last Insert session (Helix `.`).
    /// Do the last change again (`.`).
    ///
    /// The whole change, not only a typing session: `r`, `~`, `d`, `c…Esc`,
    /// `ms(`, a paste. Which makes `n.n.n.` — search, fix, search, fix — work,
    /// and that is the loop a manuscript is proofread in.
    ///
    /// It plays the *keys* back rather than re-running a remembered operation,
    /// so every command is repeatable the day it is written and none of them
    /// has to be taught about `.` — the price being that the keys act on where
    /// the cursor is *now*, which is exactly what a person pressing `.` means.
    ///
    /// Warning: **Under the helix keymap it is helix's `.`**, which repeats the
    /// last *insert* only (`EditorView::last_insert`, measured with
    /// `scripts/oracle/hx_keys.py`: `iX Esc d .` writes the `X` again; it does
    /// not delete again). The wide one is vim's: with the selection acting
    /// first a stray `.` would delete whatever is selected now (#413).
    pub(super) fn repeat_edit(&mut self) {
        let keys = match self.as_vim() {
            false => &self.last_insert_keys,
            true => &self.last_edit_keys,
        };
        if keys.is_empty() {
            self.status = say!("edit.nothing-to-repeat");
            return;
        }
        // …and a guard, the way `replay_macro` has one: whatever the recorder
        // manages to record, a repeat may never repeat itself.
        if self.repeating_edit {
            return;
        }
        // **`.` after a put from `"1`–`"8` puts from the next one**
        // (`:h redo-register`), so `"1p..` walks back through the deletes.
        if self.as_vim() {
            if let [Key::Char('"'), Key::Char(n @ '1'..='8'), rest @ ..] = keys.as_slice() {
                let command = rest
                    .iter()
                    .find(|k| !matches!(k, Key::Char(c) if c.is_ascii_digit()));
                if matches!(command, Some(Key::Char('p' | 'P'))) {
                    let next = (*n as u8 + 1) as char;
                    self.last_edit_keys[1] = Key::Char(next);
                }
            }
        }
        let keys = match self.as_vim() {
            false => &self.last_insert_keys,
            true => &self.last_edit_keys,
        };
        let keys = keys.clone();
        self.repeating_edit = true;
        self.macro_failed = false;
        for key in keys {
            self.on_key(key);
            // **A motion that fails ends the repeat**, as vim's beep flushes
            // what is left of it: `.` after `cgnX⎋` with no match left
            // changes nothing, where playing on would press `X` in Normal
            // mode. Selecting the area again for a Visual or block change
            // stops short at the file's end instead, as vim's visual-repeat
            // does, and goes on.
            if self.macro_failed {
                if self.extend || self.block.is_some() {
                    self.macro_failed = false;
                    continue;
                }
                break;
            }
        }
        // A macro or `:normal` playing this `.` stops with it.
        self.macro_failed &= self.replaying || self.normal_depth > 0;
        // An IME `r` left `Pending::Replace` armed — its answer came from the
        // candidate panel, not from a key, so there is nothing in `keys` to
        // supply it. Supply it here, or `.` would leave `r` waiting and eat
        // whatever the reader pressed next.
        if self.pending == Pending::Replace && !self.last_replacement.is_empty() {
            self.pending = Pending::None;
            let text = self.last_replacement.clone();
            // One character takes the count back, as a typed one does.
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if self.as_vim() => self.replace_by_key(c),
                _ => self.replace_str(&text),
            }
        }
        self.repeating_edit = false;
    }
}

/// Rewrite the prose into `dialect` and hand the code back untouched (#333),
/// with the count of what the parser could not read.
///
/// **The count is of the prose only.** A `<ruby>` inside a fence was never
/// going to be rewritten, and reporting it as 「還有幾處没讀懂」 would send the
/// writer hunting for a fault that is an example.
///
/// Runs, not lines: a group may be written across a line break, and cutting
/// the document into single lines would hide it from the parser. The cut is
/// made only where prose meets code, which is the one place a group cannot
/// reach across.
fn reformat_prose(
    text: &str,
    code: &[bool],
    dialect: Dialect,
    from: Dialects,
) -> Option<(String, usize)> {
    let mut runs: Vec<(bool, String)> = Vec::new();
    for (line, written) in text.split_inclusive('\n').enumerate() {
        let is_code = code.get(line).copied().unwrap_or(false);
        match runs.last_mut() {
            Some((was, run)) if *was == is_code => run.push_str(written),
            _ => runs.push((is_code, written.to_string())),
        }
    }
    let mut out = String::with_capacity(text.len());
    let mut left = 0usize;
    let mut changed = false;
    for (is_code, run) in &runs {
        if *is_code {
            out.push_str(run);
            continue;
        }
        let run = match crate::ruby::reformat(run, dialect, from) {
            Some(rewritten) => {
                changed = true;
                rewritten
            }
            None => run.clone(),
        };
        left += crate::ruby::unread(&run, dialect);
        out.push_str(&run);
    }
    changed.then_some((out, left))
}

#[cfg(test)]
mod brace_tests {
    use super::*;

    fn with(text: &str, syntax: crate::syntax::Syntax) -> Editor {
        let mut ed = Editor::new();
        ed.current_buffer_mut().set_syntax_by_hand(syntax);
        let _ = ed.current_buffer_mut().replace(0..0, text);
        ed.execute(":ruby-render full").unwrap();
        ed
    }

    /// **A spelling typed alone is turned round from whether it is read**,
    /// at 中階 too, where nothing is drawn: the first bare `:ruby-markdown`
    /// or `:ruby-html` turns its spelling off, the next on and drawn.
    #[test]
    fn a_bare_spelling_turns_round_what_is_read() {
        let mut ed = Editor::new();
        ed.current_buffer_mut()
            .set_syntax_by_hand(crate::syntax::Syntax::Markdown);
        let _ = ed
            .current_buffer_mut()
            .replace(0..0, "山顶的{气象站|qìxiàngzhàn}。");
        ed.execute(":ruby-render basic").unwrap();
        assert!(ed.ruby_configured().contains(Dialect::Markdown) && ed.ruby().is_empty());
        for dialect in [Dialect::Markdown, Dialect::Html] {
            ed.execute(&format!(":ruby-{}", dialect.name())).unwrap();
            assert!(
                !ed.ruby_configured().contains(dialect),
                "{dialect:?} off: {}",
                ed.status()
            );
            assert!(ed.ruby().is_empty(), "nothing drawn");
            ed.execute(&format!(":ruby-{}", dialect.name())).unwrap();
            assert!(
                ed.ruby().contains(dialect),
                "{dialect:?} on and drawn: {}",
                ed.status()
            );
            ed.execute(":ruby-render basic").unwrap();
        }
    }

    /// **The brace form is read in a Markdown file, and elsewhere when asked**:
    /// `:ruby-markdown` on, off, and bare to flip.
    #[test]
    fn the_brace_form_is_read_in_markdown_and_where_asked() {
        let mut ed = with(
            "山顶的{气象站|qìxiàngzhàn}。",
            crate::syntax::Syntax::Markdown,
        );
        let found = ed.readings_on_line(0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].dialect, Dialect::Markdown);
        ed.execute(":ruby-markdown off").unwrap();
        assert!(ed.readings_on_line(0).is_empty());
        ed.execute(":ruby-markdown").unwrap();
        assert_eq!(ed.readings_on_line(0).len(), 1, "{}", ed.status());

        let mut ed = with("let f = {a|b};", crate::syntax::Syntax::Typst);
        assert!(
            ed.readings_on_line(0).is_empty(),
            "a Typst file's braces are its own"
        );
        ed.execute(":ruby-markdown on").unwrap();
        assert_eq!(ed.readings_on_line(0).len(), 1);
        // The level, assigned outright, gives the file its own say back.
        ed.execute(":ruby-render full").unwrap();
        assert!(ed.readings_on_line(0).is_empty());
    }

    /// **A reading in braces may be written into a table cell**:
    /// its bar is the cell's, as everywhere a row is split, and a bare bar is
    /// still refused; cutting the closing brace, which would leave the bar a
    /// wall, is refused too.
    #[test]
    fn a_reading_in_braces_goes_into_a_table_cell() {
        let mut ed = with(
            "| 月份 | 备注 |\n| --- | --- |\n| 七月 | 雨多 |\n",
            crate::syntax::Syntax::Markdown,
        );
        ed.sel.set_anchor(26);
        ed.sel.set_head(26);
        assert!(ed.enter_table(), "{}", ed.status());
        let at = ed
            .current_buffer()
            .text()
            .find("雨多")
            .map(|b| ed.current_buffer().text()[..b].chars().count())
            .unwrap();
        assert_eq!(ed.cell_refuses_text_at(Some(at), "{雨|yǔ}"), None);
        assert!(ed.cell_refuses_text_at(Some(at), "|").is_some());
        let _ = ed.current_buffer_mut().replace(at..at + 1, "{雨|yǔ}");
        let close = at + 5;
        assert!(
            ed.cell_refuses_cut(close..close + 1).is_some(),
            "the bar would open a cell"
        );
        assert_eq!(
            ed.cell_refuses_cut(at + 2..at + 3),
            None,
            "without its bar the reading is the cell's text"
        );
        assert_eq!(
            ed.cell_refuses_cut(at..at + 6),
            None,
            "the whole reading goes"
        );
    }

    /// `:ruby-format markdown` writes every reading as braces, and back; the
    /// reading under the cursor opens as it reads.
    #[test]
    fn readings_are_rewritten_into_braces_and_edited_there() {
        let mut ed = with(
            "看<ruby>雨<rt>yǔ</rt></ruby>和#ruby(\"雪\", \"xuě\")",
            crate::syntax::Syntax::Markdown,
        );
        ed.execute(":ruby-format markdown").unwrap();
        assert_eq!(ed.current_buffer().text(), "看{雨|yǔ}和{雪|xuě}");
        ed.execute(":ruby-format html").unwrap();
        assert_eq!(
            ed.current_buffer().text(),
            "看<ruby>雨<rt>yǔ</rt></ruby>和<ruby>雪<rt>xuě</rt></ruby>"
        );

        let mut ed = with("{气象|qì|xiàng}站", crate::syntax::Syntax::Markdown);
        ed.execute(":ruby").unwrap();
        assert_eq!(ed.command_line, "qì|xiàng");
        ed.command_line = "qì|xiāng".to_string();
        ed.on_key(Key::Enter);
        assert_eq!(
            ed.current_buffer().text(),
            "{气象|qì|xiāng}站",
            "the spelling it was written in"
        );
    }
}
