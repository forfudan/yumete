//! Changing the text, and the registers and macros around it (#296).
//!
//! Features #9 / #10: every edit goes through `edit_insert` / `edit_remove`,
//! which is where undo, the table's cell guard and the readonly refusal all
//! hang. Yank, paste, the paste picker and macro recording came to sit here
//! because they are the same subject seen from the keyboard.

use super::*;

/// **寫作進度只記得動一本書**。記的是「開檔那一刻有多少字」，而數一
/// 遍是整份的——一份語料檔既不該進進度表，也不值那一趟。
pub(super) const BIGGEST_TO_LOG: usize = 16 * 1024 * 1024;

/// How long a yank stays lit: nvim's `vim.hl.on_yank` default.
pub const YANK_FLASH: std::time::Duration = std::time::Duration::from_millis(150);

/// What one yank lit, and until when ([`Editor::yank_flash`]).
#[derive(Debug, Clone)]
pub(super) struct YankFlash {
    until: std::time::Instant,
    buffer: u64,
    revision: u64,
    /// The several-cursor round it was lit in: a round's yanks light together.
    round: u64,
    ranges: Vec<(usize, usize)>,
}

impl Editor {
    // ---- Editing (Features #9 / #10) --------------------------------------

    /// Put `text` into the buffer, unless a grid says it must not go in.
    ///
    /// **One gate, not ten.** Text reaches a cell by many ways — typing, a
    /// paste, the clipboard, an IME commit, `:s`, `r`, `R` — and any of them
    /// that writes a comma into a cell and then writes the file out silently
    /// shifts every column after it. Text reaches the buffer through exactly
    /// two calls; this is one of them, and the check lives here so that adding
    /// another way in cannot open a hole.
    pub(super) fn edit_insert(&mut self, at: usize, text: &str) -> bool {
        if self.refuse_readonly() {
            return false;
        }
        if let Some(why) = self.cell_refuses_text_at(Some(at), text) {
            self.status = why;
            return false;
        }
        let done = self.current_buffer_mut().insert(at, text);
        self.applied(done)
    }

    /// Whether a rewritten document would change any row's shape.
    ///
    /// `:s` is the one edit that rewrites whole lines at once, so it is checked
    /// as a whole: same number of rows, and each row with the same number of
    /// cells it had. A substitution that only changes what is *inside* cells
    /// passes, which is the useful kind — `:%s/⿰木/⿰禾/g` over a 拆分表.
    pub(super) fn substitution_breaks_the_grid(&self, rebuilt: &str) -> Option<String> {
        self.grid_refusal(rebuilt, false)
    }

    /// The same check, worded for the `:replace` panel.
    ///
    /// Only the wording differs, and it has to: the `:s` refusal tells the
    /// writer to 「add the t flag」, and there is nowhere in the panel to type
    /// one. What the panel takes is the bang of `:replace!`.
    pub(super) fn replace_breaks_the_grid(&self, rebuilt: &str) -> Option<String> {
        self.grid_refusal(rebuilt, true)
    }

    /// Whether a rewritten document would change any row's shape, said in the
    /// name of whichever command asked.
    fn grid_refusal(&self, rebuilt: &str, panel: bool) -> Option<String> {
        // **A table is a table whether or not `:table` was typed.** This check
        // does not start from `self.table`: `:replace` reaches every file
        // `:grep` found, including files never opened, and must not break the
        // tables in them.
        let separator = self.grid_shape_here()?;
        let rows_only = separator == Separator::Pipe;
        // A delimited file is all cells. A document is not: only its table
        // rows are, and a paragraph that gains a `|` has gained a character.
        // Counting the whole document refused `:%s/前文/前 | 文/` on a line
        // nowhere near the table.
        let before = self.current_buffer().rope().to_string();
        // Numbered by the **document's** lines, not by the filtered list: for a
        // Markdown table the filtered index is a table-row number, and 「第 3
        // 行」 then names a line the writer cannot find.
        let count = |text: &str| -> Vec<(usize, usize)> {
            let rows = crate::mdtable::row_lines(text);
            text.lines()
                .enumerate()
                .filter(|(n, _)| !rows_only || rows.get(*n).copied().unwrap_or(false))
                .map(|(n, l)| {
                    // Unescaped only: `\|` is a pipe *inside* a cell, and the
                    // manual promises it works — so a substitution that adds
                    // one must not be refused as if it split a row.
                    let cells = match separator {
                        Separator::Pipe => crate::mdtable::pipes_from(l, false).len(),
                        Separator::Delimiter(d) => l.chars().filter(|&c| c == d).count(),
                    };
                    (n, cells)
                })
                .collect()
        };
        // **And a rule row has to stay one.** The counts above are cells, and
        // `| --- |` → `| xxx |` keeps every one of them — so without this
        // `:%s/---/xxx/g` would go through, and the file would stop being a
        // table at all: no header, no columns, prose. Markdown knows
        // that row by its shape, not by its width, so the shape is what has
        // to be asked about.
        if rows_only {
            let rule = |text: &str| -> Vec<bool> {
                text.lines()
                    .map(|l| crate::mdtable::rule_of(l).is_some())
                    .collect()
            };
            let (was, now) = (rule(&before), rule(rebuilt));
            if was.iter().zip(&now).any(|(a, b)| *a && !*b) {
                return Some(say!("table.rule-row-is-drawn"));
            }
        }
        let (was, now) = (count(&before), count(rebuilt));
        if was.len() != now.len() {
            return Some(say!(
                "table.substitution-would-change-rows",
                was.len(),
                now.len()
            ));
        }
        let (line, from, to) = was
            .iter()
            .zip(&now)
            .find(|((_, a), (_, b))| a != b)
            .map(|((n, a), (_, b))| (*n, *a, *b))?;
        // **A refusal that names no way through is a wall.** It does not point
        // at `:table-render off`: the check does not ask whether table mode is
        // on, so turning it off is no escape.
        Some(match panel {
            true => say!(
                "table.replace-would-change-width",
                line + 1,
                from + 1,
                to + 1
            ),
            false => say!(
                "table.substitution-would-change-width",
                line + 1,
                from + 1,
                to + 1
            ),
        })
    }

    /// **`:read`**: the file `path`, or with `shell` what the command `path`
    /// writes, put in on new lines below the cursor's line or the last line
    /// `after` names. `line` is the command line, run again when a range
    /// written backwards is asked about.
    pub(super) fn read_into(
        &mut self,
        path: String,
        shell: bool,
        after: Option<command::Rows>,
        line: &str,
    ) -> Result<CommandOutcome, EditorError> {
        if self.refuses_readonly() {
            return Ok(CommandOutcome::Continue);
        }
        if self.asks_to_swap_rows(after.as_ref(), line) {
            return Ok(CommandOutcome::Continue);
        }
        // **Below which line**: the cursor's, or the last one a range
        // named, `0` being above the first (vim's `:0r`). A range
        // written backwards was asked about and swapped, so its last
        // line is its larger end.
        let rope = self.current_buffer().rope();
        let lines = motion::last_line(rope) + 1;
        let below_end = |e: &Self, end: command::Bound| {
            let n = end.number(e.cursor_line() + 1, lines, |name| {
                e.mark_line(name).map(|line| line + 1)
            })?;
            match n {
                n if n < 0 => Err(say!("find.line-before-the-first", n)),
                n if n as usize <= lines => Ok(n as usize),
                n => Err(say!("find.no-such-line", n, lines)),
            }
        };
        let below = match after {
            None | Some(command::Rows::Selection) => Ok(self.cursor_line() + 1),
            Some(command::Rows::All) => Ok(lines),
            Some(command::Rows::Span(a, b)) => {
                below_end(self, a).and_then(|a| Ok(a.max(below_end(self, b)?)))
            }
        };
        let below = match below {
            Ok(below) => below,
            Err(why) => {
                self.status = why;
                return Ok(CommandOutcome::Continue);
            }
        };
        if shell {
            self.last_bang = Some(path.clone());
            self.ask_the_shell(path, crate::editor::Put::Lines(below));
            return Ok(CommandOutcome::Continue);
        }
        // The name goes into the error, as vim's E484 has it: a bare
        // "No such file or directory" does not say which.
        // In this buffer's encoding first, then as it looks: a Big5 note read into a Big5 chapter.
        let encoding = self.current_buffer().encoding();
        let text = crate::encoding::read_file(&self.here_path(&path), encoding, true)
            .map_err(|e| EditorError::Io(std::io::Error::new(e.kind(), format!("{path}: {e}"))))?;
        // An empty file puts nothing in, not an empty line (vim).
        if text.is_empty() {
            return Ok(CommandOutcome::Continue);
        }
        // Lines take this file's ending and lose the other file's
        // byte-order mark, as vim reads them: a CRLF file read into an
        // LF one does not leave it with two kinds of line.
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let ending = self.current_buffer().ending();
        let text = text.replace("\r\n", "\n");
        let text = match ending {
            "\n" => text,
            _ => text.replace('\n', ending),
        };
        self.read_in(&text, below, false);
        Ok(CommandOutcome::Continue)
    }

    /// Put `text` (a file `:read` took in) into the buffer: on new lines
    /// below line `below` (`0` above the first), the cursor at the first
    /// non-blank of the first of them (vim's `:r`) or, for a command's
    /// output, of the last (vim's `:r !cmd`), under every keymap.
    pub(super) fn read_in(&mut self, text: &str, below: usize, on_the_last: bool) {
        self.snapshot();
        let rope = self.current_buffer().rope();
        let len = rope.len_chars();
        let at = match below < rope.len_lines() {
            true => rope.line_to_char(below),
            false => len,
        };
        // The last line has no line break of its own to stand on.
        let ending = self.current_buffer().ending();
        let lead = match at == len && len > 0 && rope.char(len - 1) != '\n' {
            true => ending,
            false => "",
        };
        let tail = match text.ends_with('\n') {
            true => "",
            false => ending,
        };
        if self.overwrite(at, at, &format!("{lead}{text}{tail}")) {
            let rope = self.current_buffer().rope();
            let first = at + lead.chars().count();
            let line = match on_the_last {
                true => {
                    rope.char_to_line(first)
                        + format!("{text}{tail}")
                            .matches('\n')
                            .count()
                            .saturating_sub(1)
                }
                false => rope.char_to_line(first),
            };
            let line = line.min(motion::last_line(rope));
            let to = motion::line_first_non_blank(rope, rope.line_to_char(line));
            self.sel.set_anchor(to);
            self.sel.set_head(to);
            self.clamp_cursor();
            self.refresh_goal_column();
        }
    }

    /// vim's `:put [x]` and `:put! [x]`: the register on lines of its own
    /// below the last line `at` names, or the cursor's (`:0put` above the
    /// first; a closed fold counts as its last line, or its first for
    /// `:put!`), the cursor at the first non-blank of the last line put.
    /// Text that is not whole lines goes in as whole lines; `"_` puts an
    /// empty line.
    pub(super) fn put_lines_command(
        &mut self,
        register: Option<char>,
        above: bool,
        at: Option<crate::command::Rows>,
    ) {
        use crate::command::{Bound, Rows};
        self.command_failed = true;
        if self.refuse_readonly() {
            return;
        }
        let rope = self.current_buffer().rope();
        let lines = motion::last_line(rope) + 1;
        // The line it goes against, counted from 1, `0` above the first.
        let named = |e: &Self, end: Bound| {
            let n = end.number(e.cursor_line() + 1, lines, |name| {
                e.mark_line(name).map(|line| line + 1)
            })?;
            match n {
                n if n < 0 => Err(say!("find.line-before-the-first", n)),
                n if n as usize <= lines => Ok(n as usize),
                n => Err(say!("find.no-such-line", n, lines)),
            }
        };
        let line = match at {
            None | Some(Rows::Selection) => Ok(self.cursor_line() + 1),
            Some(Rows::All) => Ok(lines),
            Some(Rows::Span(a, b)) => named(self, a).and_then(|a| Ok(a.max(named(self, b)?))),
        };
        let line = match line {
            Ok(line) => line,
            Err(why) => {
                self.status = why;
                return;
            }
        };
        let line = match (line, self.shut_around(line.saturating_sub(1))) {
            (0, _) | (_, None) => line,
            (_, Some((first, last))) => match above {
                true => first + 1,
                false => last + 1,
            },
        };
        let below = match above {
            true => line.saturating_sub(1),
            false => line,
        };
        let text = match register {
            Some('_') => String::new(),
            name => self.register_text(name),
        };
        if text.is_empty() && register != Some('_') {
            self.status = match register {
                Some(name) => say!("register.empty", name),
                None => say!("register.nothing-yanked"),
            };
            return;
        }
        let text = match text.ends_with('\n') {
            true => text,
            false => text + "\n",
        };
        let text = self.in_the_buffer_ending(text);
        self.extend = false;
        self.read_in(&text, below, true);
        self.command_failed = false;
    }

    /// vim's `:delete [x] [count]`: the lines `rows` names, or the cursor's,
    /// into register `x` as `dd` takes them (`"1` and the rest move down);
    /// with `count`, that many lines from the range's last. The cursor goes
    /// to the first non-blank of the line that comes up.
    pub(super) fn delete_lines_command(
        &mut self,
        register: Option<char>,
        count: Option<usize>,
        rows: Option<crate::command::Rows>,
    ) {
        self.command_failed = true;
        let Some((first, last)) = self.command_lines(count, rows) else {
            return;
        };
        let revision = self.current_buffer().revision();
        self.extend = false;
        self.pending_register = register;
        self.count = None;
        self.do_vim_lines('d', first, last);
        self.pending_register = None;
        if self.current_buffer().revision() == revision {
            return;
        }
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head().min(rope.len_chars()));
        let at = motion::line_first_non_blank(rope, rope.line_to_char(line));
        self.set_cursor(at);
        self.refresh_goal_column();
        self.command_failed = false;
    }

    /// vim's `:yank [x] [count]`: the lines [`Self::delete_lines_command`]
    /// would take, copied into register `x` as `yy` copies them; the cursor
    /// stays where it is.
    pub(super) fn yank_lines_command(
        &mut self,
        register: Option<char>,
        count: Option<usize>,
        rows: Option<crate::command::Rows>,
    ) {
        self.command_failed = true;
        let Some((first, last)) = self.command_lines(count, rows) else {
            return;
        };
        let sel = self.sel.clone();
        self.extend = false;
        self.pending_register = register;
        self.count = None;
        self.do_vim_lines('y', first, last);
        self.pending_register = None;
        self.sel = sel;
        self.command_failed = false;
    }

    /// The lines a `:delete` or `:yank` takes, first and last from 0: the
    /// range's, or the cursor's without one, and with `count` that many
    /// from the range's last. `None` when the range names no line, and the
    /// status says why.
    fn command_lines(
        &mut self,
        count: Option<usize>,
        rows: Option<crate::command::Rows>,
    ) -> Option<(usize, usize)> {
        let (first, last) = match rows {
            None => self.selected_lines(),
            Some(rows) => match self.substitution_rows(rows) {
                Ok(super::Chosen::Span(first, last)) => (first, last),
                // Under helix a range naming several selections takes the
                // primary's lines.
                Ok(super::Chosen::These(_)) => self.selected_lines(),
                Err(why) => {
                    self.status = why;
                    return None;
                }
            },
        };
        let end = motion::last_line(self.current_buffer().rope());
        let (first, last) = match count {
            Some(n) => (last, last.saturating_add(n - 1).min(end)),
            None => (first, last.min(end)),
        };
        Some((first, last))
    }

    /// Write `text` over `start..end`, unless a grid says either half must not
    /// happen.
    ///
    /// Both halves are checked *before* either runs, so a refusal leaves the
    /// buffer exactly as it was rather than half-edited.
    pub(super) fn overwrite(&mut self, start: usize, end: usize, text: &str) -> bool {
        self.write_over(start, end, text, false)
    }

    /// [`Self::overwrite`] for text written over in place, as `~` and `r`
    /// write it: the marks keep their lines and columns
    /// ([`crate::buffer::Buffer::rewrite`]).
    pub(super) fn overwrite_in_place(&mut self, start: usize, end: usize, text: &str) -> bool {
        self.write_over(start, end, text, true)
    }

    fn write_over(&mut self, start: usize, end: usize, text: &str, in_place: bool) -> bool {
        if let Some(why) = self
            .cell_refuses_cut(start..end)
            .or_else(|| self.cell_refuses_text(text))
        {
            self.status = why;
            return false;
        }
        // **This is the one that had no gate of its own** (§5.2.3 ⑤): six
        // callers reach it, and the ones that did not refuse first wrote
        // nothing and then moved the cursor over it. It asks the buffer now,
        // and the buffer answers.
        let done = match in_place {
            true => self.current_buffer_mut().rewrite(start..end, text),
            false => self.current_buffer_mut().replace(start..end, text),
        };
        self.applied(done)
    }

    /// Take a range out of the buffer, unless it would take a cell boundary
    /// with it.
    ///
    /// The other half of the invariant: **a row's delimiter count never
    /// changes while it is being read as a grid.** Deleting is how it was most
    /// easily broken — `d` on an empty cell sits exactly on the delimiter, so
    /// the collapsed selection covered it and two cells became one.
    pub(super) fn edit_remove(&mut self, range: std::ops::Range<usize>) -> bool {
        if self.refuse_readonly() {
            return false;
        }
        if let Some(why) = self.cell_refuses_cut(range.clone()) {
            self.status = why;
            return false;
        }
        let done = self.current_buffer_mut().remove(range);
        self.applied(done)
    }

    /// **A yank or a put leaves `` `] `` on its last character**, not past it
    /// as typing does; a whole line's last character is the one before its
    /// line break (nvim: `yyp` gives `` `] `` on the pasted line's last letter),
    /// and an empty last line's is its start.
    fn mark_change_to_last(&mut self, start: usize, end: usize) {
        let rope = self.current_buffer().rope();
        let mut last = end.saturating_sub(1).max(start);
        if last > start && rope.get_char(last) == Some('\n') {
            let line_start = rope.line_to_char(rope.char_to_line(last));
            if last > line_start && rope.get_char(last - 1) == Some('\r') {
                last -= 1;
            }
            if last > line_start {
                last = motion::prev_grapheme(rope, last);
            }
        }
        self.current_buffer_mut().set_change_span(start, last);
    }

    /// Take the buffer's answer to an edit, and say so if it refused.
    ///
    /// `true` means the text moved and the caller may move the state around it
    /// — the cursor, the anchor, the status line. `false` means the buffer is
    /// read-only, the status line already says so, and **the caller must not
    /// touch any of that**: moving a cursor over text that was never written
    /// is the whole fault this returns a value to prevent (§5.2.3 ⑤).
    ///
    /// Most callers reach it after [`Editor::refuse_readonly`] has already
    /// turned them back, so the `Err` arm is unreachable there. That is the
    /// intent: the guard is the message, this is the proof.
    #[must_use]
    pub(super) fn applied(&mut self, done: crate::buffer::Edit) -> bool {
        match done {
            Ok(()) => true,
            Err(crate::buffer::ReadOnly) => {
                self.status = say!("readonly.refused");
                false
            }
        }
    }

    /// Say why nothing happened, when the buffer is locked (Feature #213).
    ///
    /// `true` means the caller must not edit. The refusal that *matters* is in
    /// [`Buffer::insert`](crate::buffer::Buffer::insert) — the rope does not
    /// move whatever anyone here forgets. This one exists so the writer is told:
    /// an editor that swallows keystrokes in silence is one you stop trusting
    /// long before you work out why.
    pub(super) fn refuse_readonly(&mut self) -> bool {
        if !self.current_buffer().is_readonly() {
            return false;
        }
        self.status = say!("readonly.refused");
        true
    }

    /// Whether the buffer on screen refuses to be edited (Feature #213).
    ///
    /// What draws `[只讀]` on the status line.
    pub fn is_readonly(&self) -> bool {
        self.current_buffer().is_readonly()
    }

    /// Lock every file this session opens, including the ones already open
    /// (`--readonly`).
    pub fn set_readonly_default(&mut self, on: bool) {
        self.readonly_default = on;
        if on {
            for buffer in &mut self.buffers {
                buffer.set_readonly(true);
            }
        }
        // Turning it *off* unlocks nothing on its own: a buffer the disk
        // itself calls read-only is locked for a reason of its own, and
        // `:readonly` (off) is how one buffer says otherwise.
    }

    /// Make this a pager session (`ye --pager`): `q` leaves at once.
    pub fn set_pager(&mut self, on: bool) {
        self.pager = on;
    }

    /// Whether a clean buffer re-reads itself when the file changes underneath
    /// it (Feature #214).
    pub fn reload_auto(&self) -> bool {
        self.reload_auto
    }

    /// 配置說它開不開（它進得了 `config.toml`）。
    pub fn set_reload_auto(&mut self, on: bool) {
        self.reload_auto = on;
    }

    /// Insert `text` at the cursor and advance past it.
    pub(super) fn insert_str(&mut self, text: &str) {
        let at = self.sel.head();
        // **覆寫模式先讓位**（vim 的 `R`）。一個進去的字蓋一個，蓋到
        // 行尾就不再蓋——vim 的 `R` 在行尾是接着寫，不吃換行。蓋掉的記下來，退格
        // 照着還回去。
        if self.overwriting {
            let rope = self.current_buffer().rope();
            let room = motion::line_end(rope, at).saturating_sub(at);
            let want = text.chars().count();
            let take = want.min(room);
            let gone: Vec<Overwrote> = (0..want)
                .map(|n| Overwrote::Char((n < take).then(|| rope.char(at + n))))
                .collect();
            if take > 0 && !self.edit_remove(at..at + take) {
                return;
            }
            self.overwritten.extend(gone);
        }
        let past_the_end = self.unterminated_end(at) && text.contains('\n');
        if !self.edit_insert(at, text) {
            return;
        }
        self.opened_past_the_end |= past_the_end;
        let n = text.chars().count();
        // `i`'s selection is ahead of the caret, and moves with the text.
        let tail = self.sel.anchor();
        self.sel.set_head(at + n);
        // **`a` 開的那一趟不塌錨點**（照 helix）：選區跟着打的字長。
        if self.insert_keeps_tail && tail > at {
            self.sel.set_anchor(tail + n);
        } else if !self.keep_anchor_while_inserting {
            self.sel.set_anchor(self.sel.head());
        }
        self.refresh_goal_column();
    }

    /// Carry a Markdown or Typst list marker down to the next line, or end
    /// the list (#418, #1119). Whether it answered the Enter.
    ///
    /// **The Enter that ends the list is the half that matters.** Continuing a
    /// list is a convenience; without a way out of one, the only way to stop
    /// is to backspace the marker the editor just wrote, and a writer who has
    /// to undo the help twice a paragraph turns the help off. So an Enter on
    /// an item with nothing typed into it clears that line instead — which is
    /// what every editor that does this does, and what the hand already
    /// expects.
    ///
    /// It costs no undo point of its own, in either half: an Insert session
    /// announces one snapshot when it opens and this writes inside it, the
    /// same as every character typed.
    pub(super) fn continue_the_list(&mut self) -> bool {
        // Only where a `- ` *is* a list. In a novel it is a dash, and a
        // manuscript that gains markers it did not ask for is worse off than
        // one that carries none down. A draft whose kind is still guessed as
        // it is written counts as Markdown: it is guessed again only outside
        // Insert mode, so its first list would never be carried on.
        let draft =
            self.current_buffer().sniffs_as_typed() && self.syntax() == crate::syntax::Syntax::Text;
        let typst = self.syntax() == crate::syntax::Syntax::Typst;
        if !self.writes_markup() && !draft {
            return false;
        }
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head().min(rope.len_chars()));
        let start = rope.line_to_char(line);
        let text = self.line_text(line).unwrap_or_default();
        let text = text.trim_end_matches(['\n', '\r']).to_string();
        let open = match typst {
            true => crate::markdown::typst::opening(&text),
            false => crate::markdown::opening(&text),
        };
        let Some(open) = open else {
            return false;
        };
        // Inside the marker itself the Enter is splitting `- [` in half, and
        // that is a thing the writer typed on purpose.
        if self.sel.head() < start + open.width {
            return false;
        }
        // A listing quoted in a fence is written out as it is; the markers in
        // it are somebody's example.
        //
        // Warning: **Asked last, and only of a line that already looks like an
        // item.** `block_of` walks from the top of the file, and its cache is
        // keyed on the revision — which every Enter has just changed — so
        // asking it first made every line break in a Markdown buffer re-scan
        // the whole document, and the test fixtures that type a chapter in
        // through `Key::Enter` stopped finishing at all. Down here it is paid
        // for by lists only, where one walk per item is a walk per paragraph.
        //
        // Warning: `:render off` reports every line as prose, so under it a fenced
        // list does carry down — the same blind spot
        // [`Self::replacement_reshapes_the_grid`] has, and the same reason:
        // the scan is only kept warm while there is markup on the screen.
        //
        // Typst asks the scan of the file as written, drawn or not: it is
        // kept up line by line, so one Enter does not walk the document.
        // A raw block, a code body, a note and an equation's lines are not
        // writing, whatever they start with.
        if typst {
            if !matches!(
                self.scanned_block(line),
                crate::markdown::Block::Prose | crate::markdown::Block::Item { .. }
            ) {
                return false;
            }
        } else if self.block_of(line).is_literal() {
            return false;
        }
        if open.empty {
            let end = start + text.chars().count();
            let done = self.without_cell_guard(|e| e.current_buffer_mut().replace(start..end, ""));
            if !self.applied(done) {
                return false;
            }
            self.sel.set_head(start);
            self.sel.set_anchor(start);
            self.refresh_goal_column();
            return true;
        }
        // One insert, so it is one edit: the line ending the file already uses
        // (#309) and the marker after it.
        let carried = format!("{}{}", self.current_buffer().ending(), open.next);
        self.insert_recording.push_str(&carried);
        self.insert_str(&carried);
        true
    }

    /// Open a new line below the cursor and enter Insert mode (`o`).
    /// **這一行開頭那一段空白**——`o`、`O` 和 Enter 拿它把縮進帶下去。
    ///
    /// vim 的 `autoindent`、helix 的 `insert_newline` 都做這件事：代碼檔裏按 Enter，
    /// 新那一行與上一行同一級縮進，不回到第 0 列。
    ///
    /// Warning: **不許「發明」空白。** `upto` 是光標在這一行的第幾個字——光標停在縮進
    /// *裏面*的時候只帶它前面那一截，於是 `\t\tfoo` 在兩個 tab 中間按 Enter 得到
    /// `\t` ＋ `\tfoo`，兩行加起來一個字符不多不少。行首（第 0 列）按下去因此什麼
    /// 都不帶，而被推下去的那一行本來就帶着自己的縮進——同 vim。
    ///
    /// Warning: **純文字檔裏什麼都不帶**。散文這一頭有自己的首行縮進
    /// （`paragraph_indent`，那是畫出來的，檔案裏没有空白）——給一本小說自動帶
    /// 縮進，是往稿子裏寫寫的人没打的空白。
    ///
    /// **In Markdown and Typst the indent comes down**, as in vim and helix:
    /// there it says which list item a line belongs to. Only spaces and TABs,
    /// since a U+3000 opens a paragraph and says nothing about structure.
    /// Enter on an item is [`Self::continue_the_list`]'s, asked first; `o` and
    /// `O` write no marker, so the new line may go on with the item.
    ///
    /// 代碼檔裏全角空格（U+3000）也算空白：它在代碼註釋裏真出現過。
    pub(super) fn indent_of_line(&self, line: usize, upto: Option<usize>) -> String {
        let mut indent = self.leading_blanks(line);
        if !self.writes_code() {
            if !self.writes_markup() {
                return String::new();
            }
            let kept = indent.find('\u{3000}').unwrap_or(indent.len());
            indent.truncate(kept);
        }
        match upto {
            Some(n) => indent.chars().take(n).collect(),
            None => indent,
        }
    }

    /// The blanks a line starts with (spaces, TABs, U+3000), whatever the
    /// file is written in.
    pub(super) fn leading_blanks(&self, line: usize) -> String {
        let text = self.line_text(line).unwrap_or_default();
        text.chars()
            .take_while(|c| *c == ' ' || *c == '\t' || *c == '\u{3000}')
            .collect()
    }

    /// **vim's linewise `c`** (`cc`, `S`, `cj`, Visual `V` `c`): the lines'
    /// text goes, the last one's break stays, and Insert starts there. An
    /// empty last line is not joined to the next.
    ///
    /// **The first line's leading blanks stay** (autoindent, as nvim does),
    /// as `o` keeps them in code; a line of blanks keeps them all, and they
    /// go again if nothing is typed after them. In prose too: the blanks are
    /// the writer's own, already in the file, and none are added.
    pub(super) fn change_whole_lines(&mut self, first: usize, last: usize, cut: bool) {
        let rope = self.current_buffer().rope();
        let start = rope.line_to_char(first);
        let end = motion::line_end(rope, rope.line_to_char(last)).max(start);
        let indent = self.leading_blanks(first);
        if end == start && cut {
            self.store("\n".to_string());
        }
        let emptied_past_the_end = self.emptied_past_the_end(start, end);
        self.cut_range((start, end), cut);
        // The line stays a line, as in `cut_range`.
        if emptied_past_the_end && self.current_buffer().char_count() == start {
            let ending = self.current_buffer().ending();
            let done = self.current_buffer_mut().insert(start, ending);
            if !self.applied(done) {
                return;
            }
            self.set_cursor(start);
        }
        self.enter_insert();
        if indent.is_empty() || self.mode != Mode::Insert {
            return;
        }
        let at = self.sel.head();
        if self.edit_insert(at, &indent) {
            self.set_cursor(at + indent.chars().count());
            self.note_fresh_indent(indent.chars().count(), false);
        }
    }

    /// Mark the `len` characters before the caret as autoindent, so `Esc`
    /// or Enter with nothing typed takes them back.
    pub(super) fn note_fresh_indent(&mut self, len: usize, recorded: bool) {
        self.fresh_indent = (len > 0).then(|| {
            let buffer = self.current_buffer();
            (
                buffer.id(),
                buffer.revision(),
                self.sel.head(),
                len,
                recorded,
            )
        });
    }

    /// Whether this Insert has changed nothing yet, and the command that
    /// began it changed nothing first.
    pub(super) fn insert_untouched(&self) -> bool {
        let buffer = self.current_buffer();
        self.insert_untouched == Some((buffer.id(), buffer.revision()))
    }

    /// **vim drops an autoindent the caret leaves** (`:h autoindent`): moved
    /// to another line with nothing typed, as `Esc` takes it. The caret keeps
    /// its column. helix keeps it.
    pub(super) fn drop_the_indent_left_behind(&mut self) {
        let Some((id, revision, at, len, _)) = self.fresh_indent else {
            return;
        };
        if !self.keymap_rules().vim_indent_keys || self.mode != Mode::Insert {
            return;
        }
        let buffer = self.current_buffer();
        let rope = buffer.rope();
        let head = self.sel.head().min(rope.len_chars());
        if buffer.id() != id || buffer.revision() != revision || at > rope.len_chars() {
            return;
        }
        if rope.char_to_line(head) == rope.char_to_line(at) {
            return;
        }
        let blank = at >= len
            && at == motion::line_end(rope, at)
            && rope.line_to_char(rope.char_to_line(at)) == at - len;
        self.fresh_indent = None;
        if blank && self.edit_remove(at - len..at) && head > at {
            self.set_cursor(head - len);
        }
    }

    /// **vim drops an autoindent nothing was typed after** (`:h autoindent`),
    /// and so does helix on `Esc`: a line that is only that indent, the caret
    /// at its end, goes back to empty. Under vim the column the caret stood
    /// in stays the one `j` and `k` want, as vim's `curswant` does: `o`, then
    /// `Esc` or `C-o`, then `k` lands in the indented column above.
    pub(super) fn take_back_fresh_indent(&mut self) -> bool {
        let Some((id, revision, at, len, recorded)) = self.fresh_indent.take() else {
            return false;
        };
        let buffer = self.current_buffer();
        let rope = buffer.rope();
        let fresh = buffer.id() == id
            && buffer.revision() == revision
            && self.sel.head() == at
            && at >= len
            && at == motion::line_end(rope, at)
            && rope.line_to_char(rope.char_to_line(at)) == at - len;
        if !fresh {
            return false;
        }
        let column = self.line_column(at);
        if !self.edit_remove(at - len..at) {
            return false;
        }
        self.set_cursor(at - len);
        if self.keymap_rules().vim_indent_keys {
            self.sel.set_goal(Some(column));
        }
        if recorded {
            let keep = self.insert_recording.chars().count().saturating_sub(len);
            self.insert_recording = self.insert_recording.chars().take(keep).collect();
        }
        true
    }

    /// 眼下這一行要帶下去的那一段縮進（Enter 用的，截到光標為止）。
    ///
    /// **外加語法樹說的那幾級**：行尾一個 `(`、`{`、`[`，下一
    /// 行就多縮一級；新那一行開頭是 `}` 之類就少一級。差由 [`Editor::levels_to_open_at`]
    /// 算（helix 的 `Hybrid`），這裏只負責把它換成真的空白。
    pub(super) fn indent_to_carry(&self) -> String {
        let (line, at) = self.caret_in_line();
        self.indent_for_a_line_after(line, Some(at), self.sel.head())
    }

    /// The indent a line opened at `pos` gets: what `line` carries down (up
    /// to column `upto`), plus the levels the syntax tree opens there. `o`
    /// asks at the end of its line, Enter at the caret.
    fn indent_for_a_line_after(&self, line: usize, upto: Option<usize>, pos: usize) -> String {
        let carried = self.indent_of_line(line, upto);
        if !self.writes_code() {
            return carried;
        }
        let levels = self.levels_to_open_at(pos, None);
        let unit = self.indent_unit(&carried);
        match levels {
            0 => carried,
            n if n > 0 => format!("{carried}{}", unit.repeat(n as usize)),
            // 退級：從帶下來的那一段尾巴上拿掉幾個單位。
            n => {
                let mut kept = carried;
                for _ in 0..(-n) {
                    match kept.strip_suffix(&unit) {
                        Some(less) => kept = less.to_string(),
                        None => break,
                    }
                }
                kept
            }
        }
    }

    /// **一級是多少格，照這一行自己的寫法**：它用 tab 就加一個 tab，用空格就加
    /// `indent_width` 個空格。問這一行比問設置準——一份檔混着兩種的時候，跟着
    /// 眼前這一段走纔不會把兩種拌在一起。
    pub(super) fn indent_unit(&self, carried: &str) -> String {
        match carried.contains('\t') || (carried.is_empty() && !self.tab_spaces()) {
            true => "\t".to_string(),
            false => " ".repeat(self.indent_width()),
        }
    }

    /// Whether cutting `start..end` under vim leaves empty a last line with
    /// no break of its own.
    fn emptied_past_the_end(&self, start: usize, end: usize) -> bool {
        self.keymap_rules().vim_registers
            && self.unterminated_end(end)
            && start > 0
            && self.current_buffer().rope().char(start - 1) == '\n'
    }

    /// Whether `at` is the end of a file whose last line has no line break.
    fn unterminated_end(&self, at: usize) -> bool {
        let rope = self.current_buffer().rope();
        at == rope.len_chars() && at > 0 && rope.char(at - 1) != '\n'
    }

    /// **An empty line opened after a last line with no break is kept**
    /// when Insert ends with nothing typed on it, as vim keeps it: the
    /// buffer's text would read that line as the break the file lacks, so
    /// one more break holds it, as the break vim adds on writing would.
    /// Wherever the caret is: an arrow that left the line left it standing
    /// too. Says whether it put the break in.
    pub(super) fn keep_the_line_opened_past_the_end(&mut self) -> bool {
        if !std::mem::take(&mut self.opened_past_the_end) || !self.keymap_rules().vim_registers {
            return false;
        }
        let rope = self.current_buffer().rope();
        let len = rope.len_chars();
        if len == 0 || rope.char(len - 1) != '\n' {
            return false;
        }
        let ending = self.current_buffer().ending().to_string();
        let at_the_end = self.sel.head() == len;
        if !self.edit_insert(len, &ending) {
            return false;
        }
        if at_the_end {
            self.set_cursor(len);
        }
        true
    }

    /// **Insert's `C-o` makes that line a real one for its Normal command**,
    /// as vim's buffer already has it: Normal mode cannot stand past the
    /// last break, so the caret on the opened line would be clamped onto
    /// the line above before the command ran, and `k` would land a line
    /// too high.
    pub(super) fn lend_the_line_opened_past_the_end(&mut self) {
        self.lent_past_the_end = None;
        if self.keep_the_line_opened_past_the_end() {
            let buffer = self.current_buffer();
            self.lent_past_the_end = Some((buffer.id(), buffer.revision()));
        }
    }

    /// **Back in Insert, the lent break goes again** if the command left the
    /// buffer as it was lent, as an autoindent nothing was typed after goes:
    /// the line is once more the one after the file's last break, so text
    /// typed on it ends the file without one (vim: `o`, `C-o 0`, `x` writes
    /// no final break) and `Esc` with nothing typed keeps it as before. A
    /// command that edited has made the line part of the file.
    pub(super) fn take_back_the_lent_line(&mut self) {
        let Some((id, revision)) = self.lent_past_the_end.take() else {
            return;
        };
        let buffer = self.current_buffer();
        if buffer.id() != id || buffer.revision() != revision {
            return;
        }
        let ending = buffer.ending().chars().count();
        let len = buffer.rope().len_chars();
        let head = self.sel.head();
        if len >= ending && self.edit_remove(len - ending..len) {
            self.opened_past_the_end = true;
            if head > len - ending {
                self.set_cursor(len - ending);
            }
        }
    }

    pub(super) fn open_line_below(&mut self) {
        if self.refuse_readonly() {
            return;
        }
        // On a closed fold the new line goes after its last line, and the
        // fold stays closed (vim's `o`).
        if let Some((_, last)) = self.shut_around(self.cursor_line()) {
            let at = self.current_buffer().rope().line_to_char(last);
            self.sel.set_anchor(at);
            self.sel.set_head(at);
        }
        // **格內的 `o` 開的是這一格的一行**（設計 §03）。
        if self.open_a_line_in_the_cell(true) {
            return;
        }
        if self.open_a_row(true) {
            return;
        }
        // **Below the record, not below the line.** A field holding a line
        // break makes a record of two lines, and opening the new row at the
        // end of the *cursor's* line would wedge it between them — the quoting
        // would then wrap the wreck in quotes of its own.
        let end = match self.record_lines_here() {
            Some((_, through)) => {
                let rope = self.current_buffer().rope();
                motion::line_end(rope, rope.line_to_char(through))
            }
            None => motion::line_end(self.current_buffer().rope(), self.sel.head()),
        };
        let row = self.blank_row();
        // 縮進跟着下來，同 vim 的 `o`. **And the levels the syntax tree opens
        // at the end of the line**, as helix's `o` does: after `fn f() {` or
        // `def f():` the new line goes one in, as Enter's does.
        let indent = self.indent_for_a_line_after(self.cursor_line(), None, end);
        // **The file's own line ending** (#309), not a literal `\n`.
        let ending = self.current_buffer().ending();
        let past_the_end = self.unterminated_end(end);
        let done = self.without_cell_guard(|e| {
            e.current_buffer_mut()
                .insert(end, &format!("{ending}{indent}{row}"))
        });
        if !self.applied(done) {
            return;
        }
        self.sel
            .set_head(end + ending.chars().count() + indent.chars().count());
        self.sel.set_anchor(self.sel.head());
        // The column wanted is the new line's, so an arrow goes on from it.
        self.sel.set_goal(None);
        self.insert_begins_the_change();
        self.enter_insert();
        self.opened_past_the_end = past_the_end;
        self.note_fresh_indent(indent.chars().count(), false);
    }

    /// **vim's `` `[ `` and `` `] `` after `o` and `O` name what is typed
    /// on the new line** (Insert's start, `Insstart`), not the line break
    /// that opened it: `Go…Esc` then `` `[ `` is on the new line.
    fn insert_begins_the_change(&mut self) {
        if self.as_vim() {
            let at = self.sel.head();
            self.current_buffer_mut().set_change_span(at, at);
        }
    }

    /// **`o`/`O` inside a `|` table open a *row*, the way `t r` does.**
    ///
    /// A plain open line here would write `{ending}{indent}{blank row}` and
    /// put the caret on the **first character of what it inserted** — the
    /// row's leading wall. The first key typed would land before the pipe and
    /// the new line would stop being a row: `空格 t t` → `o` → `wl` would write
    /// `wl|  |  |  |` and split the table in two. `O` on the header is worse:
    /// it would wedge a blank row between the header and its `| --- |`, and
    /// Markdown needs those adjacent, so the file would stop being that table
    /// at all.
    ///
    /// `md_new_row` rebuilds the region from its parsed parts, so the header
    /// and the rule keep their places and the caret lands in a cell; `t r`/
    /// `t R` use it too. A delimited file has no header problem and no
    /// leading delimiter, so it keeps the plain path.
    ///
    /// Answers whether it handled the key.
    fn open_a_row(&mut self, below: bool) -> bool {
        if self.md_region().is_none() || !self.table_here() {
            return false;
        }
        self.snapshot();
        let _ = self.md_new_row(below);
        self.seat_in_a_cell();
        self.enter_insert();
        true
    }

    /// Open a new line above the cursor and enter Insert mode (`O`).
    pub(super) fn open_line_above(&mut self) {
        if self.refuse_readonly() {
            return;
        }
        if self.open_a_line_in_the_cell(false) {
            return;
        }
        if self.open_a_row(false) {
            return;
        }
        // **Above the record** — see the note in [`Self::open_line_below`].
        let start = match self.record_lines_here() {
            Some((first, _)) => self.current_buffer().rope().line_to_char(first),
            None => motion::line_start(self.current_buffer().rope(), self.sel.head()),
        };
        let row = self.blank_row();
        // 同 `o`：縮進照這一行的來。
        let line = self.cursor_line();
        let indent = self.indent_of_line(line, None);
        let ending = self.current_buffer().ending();
        let done = self.without_cell_guard(|e| {
            e.current_buffer_mut()
                .insert(start, &format!("{indent}{row}{ending}"))
        });
        if !self.applied(done) {
            return;
        }
        self.sel.set_head(start + indent.chars().count());
        self.sel.set_anchor(self.sel.head());
        // The column wanted is the new line's, so an arrow goes on from it.
        self.sel.set_goal(None);
        self.insert_begins_the_change();
        self.enter_insert();
        // helix's `O` breaks the line above, so on the first line, where it
        // writes the indent ahead of the break, the indent stays.
        if self.keymap_rules().vim_indent_keys || line > 0 {
            self.note_fresh_indent(indent.chars().count(), false);
        }
    }

    /// **A blank line, and stay where you are** — helix's `]空格` / `[空格`
    /// (`add_newline_below` / `add_newline_above`).
    ///
    /// Not `o` / `O`: those open a line *and start typing in it*. This one is
    /// for pushing a paragraph apart without leaving where the eye is, which
    /// is why helix gives it a key of its own and why it does not move the
    /// cursor. **It takes no indent either** — a blank line with trailing
    /// spaces on it is a blank line that greps wrong.
    /// Warning: **每一段選區各插一條，而且不碰選區**。同 helix 的
    /// `add_newline_impl`：對每一段各做一次、吃計數、一段選區都不動——「不動光標」
    /// 說的是頭和錨都不動，不許把選區塌成一個光標。
    pub(super) fn add_blank_line(&mut self, below: bool, count: usize) {
        if self.refuse_readonly() {
            return;
        }
        self.edit_each(|e| e.add_one_blank_line(below, count));
    }

    /// One selection's worth: `count` breaks, and the selection stays where
    /// it was pointing at the same text.
    fn add_one_blank_line(&mut self, below: bool, count: usize) {
        // Warning: **插在行首，不是行尾**，而且問的是**選區跨到哪一行**，不是光標那
        // 一行——逐條照 helix 的 `add_newline_impl`：`Open::Below` 算的是
        // `line_to_char(最後一行 + 1)`，也就是下一行的開頭（換行符後面）。插在
        // `line_end`（換行符上）等於插進了這一行的末尾，一個頭停在換行符上的選區
        // 會被撐大一格。
        let rope = self.current_buffer().rope();
        let (from, to) = self.selection();
        let first = rope.char_to_line(from);
        let last = rope.char_to_line(to.saturating_sub(1).max(from));
        let at = match below {
            true => rope.line_to_char((last + 1).min(rope.len_lines())),
            false => rope.line_to_char(first),
        };
        // **A blank line inside a table cuts it in two.** A table ends where
        // its rows end, so `] 空格` between two rows would leave a headerless,
        // ruleless second table below the gap — and through
        // `without_cell_guard`, where no other door can see it. `t r` is the key that adds a row, which is what this one
        // means here.
        let rows = self.table_row_span_at(rope.char_to_line(from));
        let splits = rows.is_some_and(|(top, bottom)| {
            let line = match below {
                true => last,
                false => first.saturating_sub(1),
            };
            self.table_here() && (top..bottom).contains(&line)
        });
        if splits {
            self.status = say!("table.no-blank-line-inside");
            return;
        }
        let ending = self.current_buffer().ending().to_string();
        let breaks = ending.repeat(count.max(1));
        let grew = breaks.chars().count();
        let (anchor, head) = (self.sel.anchor(), self.sel.head());
        self.snapshot();
        let done = self.without_cell_guard(|e| e.current_buffer_mut().insert(at, &breaks));
        if !self.applied(done) {
            return;
        }
        // Inserting above pushes everything from the line's start onward, this
        // selection included; inserting below is past both ends and moves
        // nothing. Either way **both** ends travel together — the selection is
        // on the same text it was on.
        let shift = |one: usize| match one >= at {
            true => one + grew,
            false => one,
        };
        self.sel.set_anchor(shift(anchor));
        self.sel.set_head(shift(head));
        self.clamp_cursor();
    }

    /// **`5ix<Esc>` types five `x`** (`:h count`).
    ///
    /// Remembered on the way *in* and spent on the way out, because what gets
    /// repeated is the whole typing session and nobody knows what that is
    /// until `Esc`. `opened` says whether a new line is part of the thing
    /// being repeated: `3ohi<Esc>` is three new lines, not one line with
    /// `hihihi` on it.
    ///
    /// Warning: **vim only.** helix's `i` ignores a count.
    pub(super) fn type_it_again(&mut self, count: usize, opened: Option<bool>) {
        self.insert_again = match self.as_vim() {
            true => count.saturating_sub(1),
            false => 0,
        };
        self.insert_opened = opened;
    }

    /// Put `typed` in `again` more times, as the insert session ends.
    ///
    /// One undo point for the whole thing: `5ix` is one command, so `u` takes
    /// back all five — the same rule [`Self::repeat`] keeps for a counted
    /// motion. The snapshot was already taken when `i` was pressed.
    pub(super) fn spend_the_insert_count(&mut self, again: usize, typed: &str) {
        let opened = self.insert_opened.take();
        let ending = self.current_buffer().ending().to_string();
        let owed = self.closers_owed(typed);
        for _ in 0..again {
            match opened {
                // `i a I A` — 接着打，就在光標這裏。
                // **Each copy after the closers the last one left open**,
                // as `.` writes it: `3A(x` is `(x)(x)(x)`, not three pairs
                // inside each other.
                None => {
                    let rope = self.current_buffer().rope();
                    let at = self.sel.head().min(rope.len_chars());
                    let n = owed.chars().count();
                    if n > 0
                        && rope
                            .slice(at..(at + n).min(rope.len_chars()))
                            .chars()
                            .eq(owed.chars())
                    {
                        self.set_cursor(at + n);
                    }
                    self.type_through_pairs(typed);
                }
                // Warning: **`o`/`O` 這兩路要自己拼字串，不許叫 `add_blank_line`**。
                // ① 那一支自己 `snapshot()`，叫了它「整段算一個命令」就是假的——`3o`
                // 打完要按三下 `u` 纔回得去；② 它把光標跟着原來那段文字往下挪。
                // **Each copy goes below the one before it, for `O` too**, as
                // vim's `3O` writes them: the line break at the end of the copy
                // the cursor is on, then the text typed through the pairs, so
                // `3o(x` closes every copy and the cursor ends on the last.
                Some(_) => {
                    let at = motion::line_end(self.current_buffer().rope(), self.sel.head());
                    if !self.edit_insert(at, &ending) {
                        return;
                    }
                    self.set_cursor(at + ending.chars().count());
                    self.type_through_pairs(typed);
                    let end = motion::line_end(self.current_buffer().rope(), self.sel.head());
                    self.set_cursor(end);
                }
            }
        }
        self.refresh_goal_column();
    }

    /// Backspace over a line break Replace mode's Enter made: the break
    /// goes, and the blanks it took down come back after the caret.
    pub(super) fn join_the_break_back(&mut self, dropped: &str) {
        let at = self.sel.head();
        let back = motion::prev_grapheme(self.current_buffer().rope(), at);
        if back >= at || !self.edit_remove(back..at) {
            return;
        }
        if !dropped.is_empty() && !self.edit_insert(back, dropped) {
            return;
        }
        self.set_cursor(back);
    }

    /// 覆寫模式下退格：往回一格，把 `was` 放回去（`None` 是那裏本來就没有字）。
    pub(super) fn put_back_what_was_overwritten(&mut self, was: Option<char>) {
        let at = self.sel.head();
        let rope = self.current_buffer().rope();
        let back = motion::prev_grapheme(rope, at).max(self.insert_floor());
        if back >= at {
            return;
        }
        if !self.edit_remove(back..at) {
            return;
        }
        match was {
            Some(c) => {
                let mut buf = [0u8; 4];
                let one = c.encode_utf8(&mut buf).to_string();
                if self.edit_insert(back, &one) {
                    self.set_cursor(back);
                }
            }
            None => self.set_cursor(back),
        }
    }

    /// Take back the word before the cursor (`C-w` in Insert).
    ///
    /// The word is the segmenter's, not a run of non-space: this is an editor
    /// for a language that does not put spaces between words, and `C-w` that
    /// deleted the whole paragraph would be worse than not having it.
    pub(super) fn delete_word_before_cursor(&mut self) {
        let at = self.sel.head();
        self.start_the_insert_over(at);
        let rope = self.current_buffer().rope();
        let mut from =
            motion::prev_word_start(rope, at, self.word_grain(), self.segmenter.as_ref());
        // At the start of a word, the word to take back is the one before it.
        if from >= at {
            from = motion::line_start(rope, at);
        }
        // vim stops once where this Insert began (`:h i_CTRL-W`, measured):
        // `Afoo<C-w>` takes back `foo` and not the word it was typed onto.
        if let Some(began) = self.vim_insert_began(at) {
            if from < began {
                from = began;
                self.insert_began = None;
            }
        }
        // Never out of the cell it is typing in, and never over a line break:
        // both are the invariants Insert mode already keeps.
        from = from.max(self.insert_floor());
        if from >= at {
            return;
        }
        self.snapshot();
        if self.edit_remove(from..at) {
            self.set_cursor(from);
            // What `.` replays has to match what happened.
            let taken = at - from;
            for _ in 0..taken {
                self.insert_recording.pop();
            }
        }
    }

    /// **Take the word ahead** (`A-d` in Insert) — the other half of `C-w`.
    ///
    /// helix binds it (`delete_word_forward`), and so does readline.
    ///
    /// The word is the segmenter's, for the reason `C-w` gives: a rule written
    /// as 「up to the next space」 eats a whole Chinese paragraph. And it never
    /// crosses the line, which is what every other Insert-mode edit here does
    /// — `next_word_start` is deliberately a crossing motion, so the ceiling
    /// is applied here.
    pub(super) fn delete_word_after_cursor(&mut self) {
        let at = self.sel.head();
        let rope = self.current_buffer().rope();
        // **To the end of the word, not the start of the next** (helix's
        // `delete_word_forward`): `foo   bar` with the
        // cursor on `f` keeps its spaces; from the spaces it takes `   bar`.
        let (_, last) = motion::next_word_end(rope, at, self.word_grain(), self.segmenter.as_ref());
        let mut to = match last >= at && last < rope.len_chars() {
            true => motion::next_grapheme(rope, last),
            false => motion::next_word_start(rope, at, self.word_grain(), self.segmenter.as_ref()),
        };
        // Nothing further on this line: take the rest of the line's text.
        // Only blanks left (`a␣␣` with the cursor on the first blank) is
        // that case too: helix takes them all, not one.
        let line_end = motion::line_end(rope, at);
        if rope.slice(at..line_end).chars().all(char::is_whitespace) {
            to = line_end;
        }
        to = to.min(line_end).min(self.insert_ceiling());
        if to <= at {
            return;
        }
        self.snapshot();
        if self.edit_remove(at..to) {
            self.set_cursor(at);
        }
    }

    /// The far side of what Insert mode may touch — a cell's end inside a
    /// grid, and the line's end outside one. The twin of [`Self::insert_floor`].
    fn insert_ceiling(&self) -> usize {
        match self.insert_bounds() {
            Some((_, end)) => end,
            None => motion::line_end(self.current_buffer().rope(), self.caret()),
        }
    }

    /// Take back everything from the start of the line to the cursor (`C-u`).
    /// **刪到行尾**（Insert 裏的 `C-k`）。
    ///
    /// `C-u` 是它的另一半。這一對在 readline 裏是一起的，而一個只做了一半的
    /// 對子比兩個都没有更難記。
    ///
    /// Warning: **不跨行**：光標已經在行尾的時候什麼都不做，不去吃那個換行。readline 的
    /// `C-k` 在行尾也不吃下一行。
    pub(super) fn delete_to_line_end(&mut self) {
        let at = self.sel.head();
        let rope = self.current_buffer().rope();
        // Warning: **不是 `line_last`**：那一支回的是最後一個字自己的下標，用它當上界會把行
        // 末那一個字留下。要的是這一行的**內容**有多長（不含換行）。
        let line = rope.char_to_line(at);
        let mut to = rope.line_to_char(line) + crate::zong::line_chars(rope, line).len();
        // **At the line's end it takes the break** (helix's
        // `kill_to_line_end`: 「if the cursor is on the newline char delete
        // that」). Not in a cell, whose walls a join would break, and not
        // under vim, whose `C-k` is a digraph.
        if to <= at
            && !self.as_vim()
            && self.insert_bounds().is_none()
            && line < motion::last_line(rope)
        {
            to = motion::past_the_break(rope, at);
        }
        if to <= at {
            return;
        }
        self.snapshot();
        if self.edit_remove(at..to) {
            self.set_cursor(at);
        }
    }

    /// **vim's Insert `C-a`** (`:h i_CTRL-A`): the last Insert's text, typed
    /// again, so it is this Insert's too and a line break in it takes the
    /// indent as Enter does. Nothing inserted yet, nothing happens.
    pub(super) fn insert_last_inserted(&mut self) {
        let text = match self.repeating_edit {
            true => self.inserted_again.clone(),
            false => {
                self.inserted_again.clone_from(&self.last_inserted);
                self.last_inserted.clone()
            }
        };
        for (n, piece) in text.split('\n').enumerate() {
            if n > 0 {
                self.insert_newline();
            }
            let piece = piece.trim_end_matches('\r');
            if !piece.is_empty() {
                self.insert_recording.push_str(piece);
                self.insert_str(piece);
            }
        }
    }

    /// **把一個寄存器的內容插進來**（Insert 裏的 `C-r`）。
    ///
    /// Warning: **省掉的是一個撤銷點。** 沒有它，寫到一半要放一個剛複製的人名，得
    /// `Esc`、`p`、再 `i` 回來——而這個倉的規矩是「一次插入是一次撤銷」（§5.12.3），
    /// 那一出一進白白多出一個撤銷點，一句話要按兩次 `u` 纔退得乾淨。
    pub(super) fn insert_register(&mut self, name: Option<char>) {
        // The registers `"ap` reads, the ones that answer (`%` `/` `.` `#`)
        // too. A block named by its register goes in as a block, as
        // `C-r C-o` puts it; the unnamed one's pieces go in as lines, a break
        // between each and none after the last (measured in nvim 0.12).
        let text = match (self.held_block(name), name) {
            (Some(_), Some(named)) if named != '"' => {
                return self.put_register_in_insert(name, false)
            }
            (Some((pieces, _)), _) => pieces.join(self.current_buffer().ending()),
            (None, _) => self.register_text(name),
        };
        let text = self.in_the_buffer_ending(text);
        if text.is_empty() {
            self.status = say!("edit.register-is-empty");
            return;
        }
        let at = self.sel.head();
        // Its line breaks go in as typed ones, which split the line.
        let splits = self.as_vim();
        self.current_buffer_mut().split_lines(splits);
        let put_in = self.edit_insert(at, &text);
        self.current_buffer_mut().split_lines(false);
        if put_in {
            self.set_cursor(at + text.chars().count());
        }
    }

    /// **vim's Insert `C-r C-o` and `C-r C-p`**: the register put as `P`
    /// puts it, the cursor left just past it (vim's `do_put` with
    /// `PUT_CURSEND`). A block goes in as a block from the cursor's column
    /// down, the cursor after its last line's piece; lines go above the
    /// cursor's line, the cursor at that line's start, and with `C-p` they
    /// take its indent; text within lines goes in as `C-r` puts it.
    pub(super) fn put_register_in_insert(&mut self, name: Option<char>, fix_indent: bool) {
        if let Some((pieces, width)) = self.held_block(name) {
            let grouping = self.current_buffer_mut().begin_undo_group();
            let before = self.current_buffer().revision();
            self.paste_goes_past = true;
            self.paste_pieces(false, &pieces, width);
            self.paste_goes_past = false;
            self.current_buffer_mut().end_undo_group(grouping);
            // The Insert goes on from there, and `` `] `` with it.
            if let (true, Some((first, _))) = (
                self.current_buffer().revision() != before,
                self.current_buffer().change_span(),
            ) {
                let past = self.sel.head();
                self.current_buffer_mut().set_change_span(first, past);
            }
            return;
        }
        let text = self.register_text(name);
        let kind = name
            .filter(|n| n.is_ascii_alphanumeric())
            .map_or('"', |n| n.to_ascii_lowercase());
        if !text.ends_with('\n') || self.charwise_breaks.contains(&kind) {
            return self.insert_register(name);
        }
        let text = self.in_the_buffer_ending(text);
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head().min(rope.len_chars()));
        let at = rope.line_to_char(line);
        // **`` `[ `` keeps the line and column the Insert began at** (vim's
        // `Insstart`, which the put does not move): when that is on the line
        // the lines go above, it names the first line put, at that column.
        let began = self
            .insert_began
            .filter(|&b| {
                self.as_vim() && b >= at && rope.char_to_line(b.min(rope.len_chars())) == line
            })
            .map(|b| b - at);
        let want = fix_indent.then(|| self.indent_columns(line));
        if !self.edit_insert(at, &text) {
            return;
        }
        let mut len = text.chars().count();
        if let Some(want) = want {
            len = len.saturating_add_signed(
                self.fix_pasted_indent(line..line + text.matches('\n').count(), want),
            );
        }
        self.set_cursor(at + len);
        // The Insert goes on from the line's start, and `` `] `` with it,
        // as vim's ends where the Insert ends.
        if let Some((first, _)) = self.current_buffer().change_span() {
            let first = match began {
                Some(column) => {
                    (at + column).min(motion::line_last(self.current_buffer().rope(), at))
                }
                None => first,
            };
            self.current_buffer_mut().set_change_span(first, at + len);
        }
    }

    /// Where this Insert began, when vim's keys should stop there: under the
    /// vim keymap, on the cursor's line, and before the cursor.
    fn vim_insert_began(&self, at: usize) -> Option<usize> {
        let began = self.insert_began?;
        let rope = self.current_buffer().rope();
        // And inside what Insert may touch: in a table, the Insert may have
        // begun in another cell of this line (`Tab` then `C-u`: the span
        // would cross the cell's wall).
        (self.as_vim()
            && began < at
            && began <= rope.len_chars()
            && began >= self.insert_floor()
            && rope.char_to_line(began) == rope.char_to_line(at))
        .then_some(began)
    }

    /// **vim's Insert starts over at `C-u` and `C-w`** (nvim maps each to
    /// `<C-G>u` first): `` `[ `` then names where the cursor stood as the key
    /// was pressed ([`Self::mark_where_the_insert_started_over`]). `.`
    /// plays the keys back without the mappings, so its Insert never starts
    /// over and `` `[ `` stays where it began.
    fn start_the_insert_over(&mut self, at: usize) {
        if self.as_vim() && self.mode == Mode::Insert && !self.repeating_edit {
            let rope = self.current_buffer().rope();
            let line = rope.char_to_line(at.min(rope.len_chars()));
            self.insert_restart = Some((line, at - rope.line_to_char(line)));
        }
    }

    /// As Insert ends, `` `[ `` at the line and column it last started over
    /// at, clamped to the line as vim's mark is read; `` `] `` stays where
    /// the Insert ended.
    pub(super) fn mark_where_the_insert_started_over(&mut self) {
        let Some((line, column)) = self.insert_restart.take() else {
            return;
        };
        let Some((_, end)) = self.current_buffer().change_span() else {
            return;
        };
        let rope = self.current_buffer().rope();
        let start = rope.line_to_char(line.min(motion::last_line(rope)));
        let at = (start + column).min(motion::line_last(rope, start));
        self.current_buffer_mut().set_change_span(at, end);
    }

    pub(super) fn delete_to_line_start(&mut self) {
        let at = self.sel.head();
        self.start_the_insert_over(at);
        // vim's `C-u` takes back what this Insert typed first (`:h i_CTRL-U`,
        // measured: `Afoo bar<C-u>` leaves the line as it was).
        if let Some(began) = self.vim_insert_began(at) {
            self.insert_began = None;
            self.snapshot();
            if self.edit_remove(began..at) {
                self.set_cursor(began);
                for _ in 0..at - began {
                    self.insert_recording.pop();
                }
            }
            return;
        }
        let from = motion::line_start(self.current_buffer().rope(), at).max(self.insert_floor());
        // **Helix's `kill_to_line_start`**: back to the
        // first non-blank when the cursor is past it, so the indent stays; at
        // the very start of a line, back over the break into the line above.
        // Not in a cell (its wall is the floor), and not under vim.
        let from = match !self.as_vim() && self.insert_bounds().is_none() {
            true => {
                let rope = self.current_buffer().rope();
                let line = rope.char_to_line(at);
                let first = motion::line_first_non_blank(rope, at);
                if at == from && line > 0 {
                    motion::line_end(rope, rope.line_to_char(line - 1))
                } else if first < at
                    && first < motion::line_end(rope, at)
                    && !rope.char(first).is_whitespace()
                {
                    first
                } else {
                    from
                }
            }
            false => from,
        };
        if from >= at {
            return;
        }
        self.snapshot();
        if self.edit_remove(from..at) {
            self.set_cursor(from);
            for _ in 0..(at - from) {
                self.insert_recording.pop();
            }
        }
    }

    /// The earliest character an Insert-mode deletion may reach.
    ///
    /// The start of the cell when typing in a grid, and the start of the line
    /// otherwise — the two places where deleting one character further would
    /// join two things the file keeps apart.
    fn insert_floor(&self) -> usize {
        match self.insert_bounds() {
            Some((start, _)) => start,
            None => motion::line_start(self.current_buffer().rope(), self.caret()),
        }
    }

    /// Where `a` (append) places the cursor: after the selection, or one grapheme
    /// past the cursor when the selection is collapsed.
    pub(super) fn append_position(&self) -> usize {
        self.selection().1
    }

    /// Select the current line, extending line-wise on repeated presses (`x`).
    pub(super) fn select_line(&mut self) {
        let rope = self.current_buffer().rope();
        let last = motion::last_line(rope);
        let (start, end) = self.selection();
        let anchor_line = rope.char_to_line(start);
        // **算末行之前先退一個字簇**（照 helix 的 `Range::line_range`）。
        //
        // 選區的末端是**開區間**，所以光標停在行尾那個換行上的時候它已經落在下
        // 一行的開頭了——照它算行號就多算一行，`x` 會選上兩行。helix 在那裏只選
        // 這一行。
        //
        // Warning: **「已經選滿了」和「光標停在行尾」要分得開。** helix 的選區**含**
        // 行尾那個換行，所以它一句 `range.to() == end` 就問得出「這一行整個在選區
        // 裏嗎」；這裏的選區**不含**換行（頭停在最後一個看得見的字上），兩種情形
        // 的 `end` 長得一樣，只能各問各的。
        //
        // 所以：末端落在換行上纔退一格（那是「光標停在行尾」），而「已經選滿」由
        // `covers_whole_lines` 另外答——它答是，就往下再吃一行，這就是 helix 連按
        // `x` 一次多一行的那條路。
        // **末端是開區間，所以算行號之前退一格**（照 helix 的
        // `Range::line_range`）。
        //
        // `selection()` 回的 `end` 在光標站的那一格**後面**：光標停在行尾那個換行
        // 上時 `end` 已經落在下一行的第一個字上，照它算行號就多算一行，`x` 會
        // 選上兩行。helix 在那裏只選這一行。
        let last_char = motion::prev_grapheme(rope, end).max(start);
        let cursor_line = rope.char_to_line(last_char);
        let sel_start = rope.line_to_char(anchor_line);
        // 這一段是不是正好從行首到行尾：是的話 `x` 再按一下往下長一行。
        let line_tail = match cursor_line + 1 > last {
            true => rope.len_chars(),
            false => motion::prev_grapheme(rope, rope.line_to_char(cursor_line + 1)),
        };
        // **「已經選滿」只有真的是一段選區時纔算數。** 光標停在行尾的時候 `start`
        // 和 `end` 是同一點，照「頭在行尾」判就把它也當成選滿了，於是 `x` 又往下
        // 多吃一行。
        // Warning: **比的是頭站的那一格，不是開區間的 `end`。** 一行只有一個字的
        // 時候 `end` 正好等於 `line_tail`，照它判第一下 `x` 就被當成「已經選滿」、
        // 一口吃兩行（`一\n二\n三\n四\n` 上的 `xxx` 會選上四行）。
        let covers_whole_lines = start == sel_start && last_char == line_tail;
        // 已經選滿了就往下再吃一行（連按 `x` 一次多一行），否則就是「把這一行
        // 整個選上」。Warning: **兩個 `match` 加起來永遠是 `+1` 的寫法等於没寫**——
        // 那樣「已經選滿」那一支永遠不起作用。
        let mut next_line = match covers_whole_lines {
            true => cursor_line + 2,
            false => cursor_line + 1,
        };
        // **In 全窗 it stops at the table's last row.** Without the ceiling,
        // `4x` on a table with three rows left would run off the end, and
        // 「窗子拉得住你」 would pull the caret back and **collapse the
        // selection** — so the `d` that followed would delete a single
        // character from a reader who had asked for four rows.
        if self.grid_has_the_pane() {
            if let Some((_, bottom)) = self.table_row_span() {
                next_line = next_line.min(bottom + 1);
            }
        }
        let sel_end = if next_line > last {
            rope.len_chars()
        } else {
            rope.line_to_char(next_line)
        };
        let sel_end = motion::prev_grapheme(rope, sel_end).max(sel_start);
        self.sel.set_anchor(sel_start);
        self.sel.set_head(sel_end);
        self.refresh_goal_column();
    }

    /// **The line above, as `x` the line below** (`extend_line_above`,
    /// helix's): the selection's lines whole, the head at the first one's
    /// start; already whole, one more line upward.
    pub(super) fn select_line_above(&mut self) {
        let rope = self.current_buffer().rope();
        let (start, end) = self.selection();
        let last_char = motion::prev_grapheme(rope, end).max(start);
        let first = rope.char_to_line(start);
        let last = rope.char_to_line(last_char);
        let tail = match last + 1 > motion::last_line(rope) {
            true => rope.len_chars(),
            false => rope.line_to_char(last + 1),
        };
        let tail = motion::prev_grapheme(rope, tail).max(rope.line_to_char(last));
        let covers_whole_lines =
            start == rope.line_to_char(first) && last_char == tail && start != last_char;
        let top = match covers_whole_lines {
            true => first.saturating_sub(1),
            false => first,
        };
        let head = rope.line_to_char(top);
        self.sel.set_anchor(tail);
        self.sel.set_head(head);
        self.refresh_goal_column();
    }

    /// `A-j`/`A-k`: a heading's section past its siblings when the cursor
    /// is bare on the heading's line, the selected lines otherwise.
    pub(super) fn move_lines_or_section(&mut self, count: usize, down: bool) {
        if self.bare_on_a_heading() {
            let line = self.cursor_line();
            self.move_section(line, count, down);
            return;
        }
        self.move_selected_lines(count, down);
    }

    /// **The selected lines, moved `count` lines down or up**
    /// (`move_selected_lines_down`/`_up`, the flavour's `A-j`/`A-k`): in
    /// prose a line is a paragraph, so this moves paragraphs. The selection
    /// goes with them, as it was on their text.
    pub(super) fn move_selected_lines(&mut self, count: usize, down: bool) {
        let rope = self.current_buffer().rope();
        let (start, end) = self.selection();
        let last_char = motion::prev_grapheme(rope, end).max(start);
        let first = rope.char_to_line(start);
        let last = rope.char_to_line(last_char);
        let bottom = motion::last_line(rope);
        let by = match down {
            true => count.max(1).min(bottom.saturating_sub(last)),
            false => count.max(1).min(first),
        };
        if by == 0 {
            return;
        }
        let (lo, hi) = match down {
            true => (first, last + by),
            false => (first - by, last),
        };
        // Each line without its break; the region's own ending is kept, so
        // the file's last line keeps having none if it had none.
        let line = |i: usize| -> String {
            let text = rope.line(i).to_string();
            text.trim_end_matches(['\n', '\r']).to_string()
        };
        let lines: Vec<String> = (lo..=hi).map(line).collect();
        let block = last - first + 1;
        let moved: Vec<String> = match down {
            true => lines[block..]
                .iter()
                .chain(&lines[..block])
                .cloned()
                .collect(),
            false => lines[by..].iter().chain(&lines[..by]).cloned().collect(),
        };
        let from = rope.line_to_char(lo);
        let to = rope.line_to_char(hi) + line(hi).chars().count();
        let shift = |at: usize| -> usize {
            // How far the selection's own text travels: past the lines it
            // crossed, each with its break.
            let crossed: usize = match down {
                true => (last + 1..=hi).map(|i| line(i).chars().count() + 1).sum(),
                false => (lo..first).map(|i| line(i).chars().count() + 1).sum(),
            };
            match down {
                true => at + crossed,
                false => at - crossed,
            }
        };
        let (anchor, head) = (shift(self.sel.anchor()), shift(self.sel.head()));
        self.snapshot();
        if self.overwrite(from, to, &moved.join("\n")) {
            self.sel.set_anchor(anchor);
            self.sel.set_head(head);
            self.refresh_goal_column();
        }
    }

    /// Grow a collapsed selection rightward by `n` graphemes, so a count in
    /// front of `d` or `c` names how much to take.
    pub(super) fn extend_by_graphemes(&mut self, n: usize) {
        let rope = self.current_buffer().rope();
        let mut end = self.sel.head();
        // `n` graphemes counted from the cursor's own, which is already in the
        // selection, so the head moves `n - 1` further.
        for _ in 1..n {
            let next = motion::right(rope, end);
            if next == end {
                break;
            }
            end = next;
        }
        self.sel.set_anchor(self.sel.head());
        self.sel.set_head(end);
    }

    /// Delete the current selection (`d`), **leaving the register alone**.
    ///
    /// A collapsed selection deletes the grapheme under the cursor. The caller
    /// takes the undo snapshot.
    ///
    /// Warning: **Deleting is not copying** — the reason this half exists at all
    /// (#492): a cutting `d` pollutes the register. The register is a clipboard of
    /// one, so under a yanking `d` every tidy-up between a copy and a paste
    /// silently throws the copy away — yank a paragraph, take out a stray 、
    /// before pasting it, and the paragraph is gone.
    ///
    /// Warning: **Which key this is under** (#405): `A-d` and `A-c`, which is
    /// Helix's own spelling; `d` and `c` yank, which is
    /// also Helix's. In a grid it is `D` (`tables.rs`), because a grid has no
    /// `A-d`.
    pub(super) fn delete_selection(&mut self) {
        self.cut_selection(false);
    }

    /// Take the selection out **and put it in the register** (`D`).
    ///
    /// The other half of the pair above: cutting is a deliberate word, and it
    /// gets the deliberate key. `D` and `C` were unbound in Helix, so this
    /// costs nothing that was already spoken for.
    pub(super) fn cut_selection_to_register(&mut self) {
        self.cut_selection(true);
    }

    /// Cut up to `count` graphemes **before** the cursor into the register,
    /// stopping at the start of the line — vim's `X`. The cursor ends on the
    /// character it was on.
    pub(super) fn cut_before_cursor(&mut self, count: usize) {
        if self.refuse_unwritable_register() {
            return;
        }
        let (start, last) = {
            let rope = self.current_buffer().rope();
            let line_start = motion::line_start(rope, self.sel.head());
            let mut start = self.sel.head();
            for _ in 0..count.max(1) {
                if start <= line_start {
                    break;
                }
                start = motion::prev_grapheme(rope, start);
            }
            (start, motion::prev_grapheme(rope, self.sel.head()))
        };
        if start == self.sel.head() {
            return;
        }
        // **Ask before moving the selection.** A grid may turn this cut away —
        // the character before the cursor can be the quote that makes the
        // cell a quoted one — and a refusal that arrives after the selection
        // has been laid over the thing that was not cut leaves the caret
        // outside its own cell.
        if let Some(why) = self.cell_refuses_cut(start..self.sel.head()) {
            self.status = why;
            return;
        }
        // vim's `X` is `dh`: its `u` comes back to where the cut begins.
        if self.as_vim() {
            self.undo_lands_at = Some(start);
            self.snapshot();
        }
        self.sel.set_anchor(start);
        self.sel.set_head(last);
        self.cut_selection_to_register();
        self.undo_lands_at = None;
    }

    /// The one implementation of both: `yanks` says whether the text taken out
    /// goes into the register on its way.
    fn cut_selection(&mut self, yanks: bool) {
        self.cut_range(self.selection(), yanks)
    }

    /// **The knife** — it is handed the range rather than reading the
    /// selection itself (B2).
    ///
    /// That one parameter is the whole of what a second grammar needed: vim's
    /// `dw` has no selection to read, only the span its motion just returned.
    /// One knife, two grammars; `cut_selection` is helix passing its own.
    fn cut_range(&mut self, (start, end): (usize, usize), yanks: bool) {
        if end > start {
            // Deleting yanks, as it does in Helix: `d` then `p` moves text.
            // **Say the reason it gave**, not a stock one. `cell_refuses_cut`
            // answers with the refusal that fits — the rule row's names
            // `t < = >`, which is the way through — and printing
            // 「分隔符删不掉」 over the top would make the one message that
            // tells the reader what to press instead unreachable from `d`.
            if let Some(why) = self.cell_refuses_cut(start..end) {
                self.status = why;
                return;
            }
            if yanks {
                let text = self.current_buffer().rope().slice(start..end).to_string();
                self.store(text);
            }
            let charwise = !(self.yank_whole_lines || self.vim_lines || self.lines_at_key);
            let emptied_past_the_end = charwise && self.emptied_past_the_end(start, end);
            // **Nothing below this line may run on a refusal**: collapsing the
            // selection onto `start` over text that is still there is the
            // fault §5.2.3 ⑤ closes.
            let done = self.current_buffer_mut().remove(start..end);
            if !self.applied(done) {
                return;
            }
            // **A last line with no break, cut empty, stays a line**, as
            // vim's does (`dw` on its only word, not `dd`): the text would
            // read the break before it as the file's last, so one more holds
            // it, as the break vim adds on writing would.
            if emptied_past_the_end {
                let ending = self.current_buffer().ending();
                let done = self.current_buffer_mut().insert(start, ending);
                if !self.applied(done) {
                    return;
                }
            }
        }
        self.sel.set_head(start);
        self.sel.set_anchor(start);
        self.extend = false;
        self.clamp_cursor();
        // A whole-row cut leaves the head on the next row's leading wall —
        // see `seat_in_a_cell`, which is where that story is told.
        self.seat_in_a_cell();
        self.refresh_goal_column();
    }

    /// Move by whole pages, or half of one.
    ///
    /// A page means what is on screen, and *which way* it runs depends on the
    /// layout: down the lines when set horizontally, across the 縱 when set
    /// vertically. Both are "onward through the text", which is what the key
    /// means.
    ///
    /// **翻頁走的是視窗，光標只是跟着**。只挪光標、讓視窗靠 `page_inset` 那條
    /// 「離邊上不足 scrolloff 就推一把」的規矩跟的話，按 `C-d` 的手感是一下一下
    /// **跳**的：
    ///
    /// ```text
    /// 66 行的屏幕，光標在第 33 行（正中）
    ///   C-d → 光標 66 行，上 62 下 3   ← 視窗只挪了 3 行
    ///   C-d → 光標 99 行，上 32 下 33  ← 視窗一口氣挪了 63 行
    /// ```
    ///
    /// helix 的 `scroll()` 是**先把視窗挪半頁、再把光標同步過去**
    /// （`page_cursor_half_down`），vim 的 `CTRL-D` 一樣：
    /// 「the cursor stays in the same screen line」。這裏没有「視窗位置」這個
    /// 概念（§5.98），同一件事的說法是**光標坐在第幾行不變**。
    pub(super) fn move_page(&mut self, count: usize, back: bool, fraction: f64) {
        let vertical = self.layout() == Layout::Vertical;
        let page = if vertical {
            self.page_columns
        } else {
            self.page_lines
        };
        // 挪之前先記下它坐在第幾行——挪完就問不出來了。
        let sat_at = self.sat_at();
        // helix's half page is the height halved and rounded down
        // (`page_cursor_half_down`): five rows of an eleven-row view.
        let helix_half = fraction == 0.5 && !self.keymap_rules().vim_scrolling;
        let steps = match helix_half {
            true => (page / 2).max(1) * count,
            false => ((page as f64 * fraction).round() as usize).max(1) * count,
        };
        // **Every cursor moves by the half page** (helix's
        // `page_cursor_half_down`/`_up`: `scroll` with `sync_cursor` transforms
        // each selection), not only the primary. A whole page (`C-f`, `PgDn`) is helix's `page_down`, which scrolls
        // without syncing and so moves the primary alone — measured, and kept.
        if self.sel.is_plural() && fraction < 1.0 {
            let before = self.sel.head();
            self.each_selection(|e| {
                for _ in 0..steps {
                    let was = e.sel.head();
                    match vertical {
                        true => e.move_zong_from(!back, true),
                        false => e.move_vertical(back),
                    }
                    if e.sel.head() == was {
                        break;
                    }
                }
            });
            if let (true, Some(row)) = (self.sel.head() != before, sat_at) {
                self.aim = Some(crate::editor::Aim::Row(row));
            }
            return;
        }
        let mut moved = 0usize;
        for _ in 0..steps {
            let before = self.sel.head();
            if vertical {
                self.move_zong_from(!back, true);
            } else {
                self.move_vertical(back);
            }
            if self.sel.head() == before {
                break;
            }
            moved += 1;
        }
        // **helix's view moves the whole step even where the cursor stops
        // short** at the file's end (`scroll` moves the view, then the
        // cursor with it): `ge C-d` leaves the cursor six rows down, not where
        // it sat, and a second `C-d` scrolls on to scrolloff above the end.
        // The row the cursor sits on rises by the steps it could not take;
        // scrolloff holds it on the next frame. At the top the view stops
        // where the cursor does, at the first line, so only the end needs it.
        if !self.keymap_rules().vim_scrolling && !vertical && !back && moved < steps {
            if let Some(row) = sat_at {
                self.aim = Some(crate::editor::Aim::Row(row.saturating_sub(steps - moved)));
            }
            return;
        }
        // Warning: **一步都没挪就別釘**（到頭了）：釘住反而會把視窗拉過來，而使用者
        // 看到的是「按了没反應，頁面卻動了一下」。
        if moved > 0 {
            if let Some(row) = sat_at {
                self.aim = Some(crate::editor::Aim::Row(row));
            }
        }
    }

    /// helix's `Q`: start recording into the register a `"` named, `@`
    /// when none did, or stop and keep what was recorded there.
    pub(super) fn toggle_recording(&mut self) {
        match self.recording.is_some() {
            true => self.stop_recording(),
            false => {
                let register = self.pending_register.take().unwrap_or('@');
                self.start_recording(register);
            }
        }
    }

    /// Record the keys from now on, for `register`.
    pub(super) fn start_recording(&mut self, register: char) {
        self.recording = Some(Vec::new());
        self.recording_from = 0;
        self.recording_commits.clear();
        self.recording_into = register;
        self.status = say!("macro.recording");
    }

    /// **Text that reaches the page without its keys goes into the recording
    /// as the characters it typed**: an input method's commit (its code
    /// letters went to the input method, never to [`Self::on_key`]) and a
    /// terminal's paste. Played back, they are typed as keys, with no input
    /// method in between, so the macro writes the same text on any machine.
    pub(super) fn record_typed_text(&mut self, text: &str) {
        if self.replaying || self.expanding_alias {
            return;
        }
        if let Some(keys) = self.recording.as_mut() {
            keys.extend(text.chars().filter(|&c| c != '\r').map(|c| match c {
                '\n' => Key::Enter,
                c => Key::Char(c),
            }));
        }
    }

    /// **A commit of several characters `r` takes goes in as one commit**:
    /// `r` writes the whole of it over the selection, where its characters
    /// played as keys would be `r`'s one character and then commands. Played back, it is committed
    /// again ([`Self::play_register`]), so the macro does what the commit did.
    pub(super) fn record_commit(&mut self, text: &str) {
        if self.replaying || self.expanding_alias {
            return;
        }
        if let Some(keys) = self.recording.as_mut() {
            let from = keys.len();
            keys.extend(text.chars().filter(|&c| c != '\r').map(|c| match c {
                '\n' => Key::Enter,
                c => Key::Char(c),
            }));
            self.recording_commits.push(from..keys.len());
        }
    }

    /// **Text kept as keys that write it as it is**: each character after
    /// vim's Insert `C-v` ([`Pending::Literal`]), so `.` and a macro put a
    /// paste or a completed word back without auto-pairs closing a bracket
    /// in it or a list opening (vim's redo keeps a paste the same way,
    /// `AppendToRedobuffLit`).
    pub(super) fn literal_keys(text: &str) -> Vec<Key> {
        text.chars()
            .filter(|&c| c != '\r')
            .flat_map(|c| {
                let keys: Vec<Key> = match c {
                    '\n' => vec![Key::Ctrl('j')],
                    '\t' => vec![Key::Tab],
                    // After `C-v` these begin a code, so they are written as
                    // one, three decimal digits (as vim's redo writes `0`).
                    c if c.is_ascii_digit() || matches!(c, 'x' | 'X' | 'o' | 'O' | 'u' | 'U') => {
                        format!("{:03}", c as u32).chars().map(Key::Char).collect()
                    }
                    c => vec![Key::Char(c)],
                };
                std::iter::once(Key::Ctrl('v')).chain(keys)
            })
            .collect()
    }

    /// A paste in Insert, into the recording and into what `.` repeats, as
    /// [`Self::literal_keys`] (vim's paste sets the redo, `nvim_paste`).
    pub(super) fn record_pasted_text(&mut self, text: &str) {
        if self.replaying || self.expanding_alias || self.repeating_edit {
            return;
        }
        let keys = Self::literal_keys(text);
        if let Some(recording) = self.recording.as_mut() {
            recording.extend(keys.iter().copied());
        }
        self.edit_keys.extend(keys);
    }

    /// Stop recording and write the keys into their register as text
    /// ([`crate::input::macro_text_with_commits`]), as helix and vim keep a macro. vim's `qA`
    /// adds to register `a`.
    pub(super) fn stop_recording(&mut self) {
        let Some(mut keys) = self.recording.take() else {
            return;
        };
        keys.truncate(self.recording_from);
        let n = keys.len();
        let mut commits = std::mem::take(&mut self.recording_commits);
        commits.retain(|run| run.end <= n);
        let text = crate::input::macro_text_with_commits(&keys, &commits);
        let into = self.recording_into;
        let (name, text) = match into.is_ascii_uppercase() && self.keymap_rules().vim_registers {
            true => {
                let name = into.to_ascii_lowercase();
                (name, self.held(name) + &text)
            }
            false => (into, text),
        };
        self.registers.insert(name, vec![text]);
        self.block_registers.remove(&name);
        self.last_recorded = Some(name);
        self.status = say!("macro.recorded-keys", n);
    }

    /// helix's `q`: play the register a `"` named, `@` when none did.
    pub(super) fn replay_macro(&mut self, count: usize) {
        let register = self.pending_register.take().unwrap_or('@');
        self.play_register(register, count);
    }

    /// Play the keys `register` holds, `count` times. `"` is the unnamed
    /// register, as vim's `@"` reads it.
    ///
    /// A macro cannot start while one is playing, and cannot play inside
    /// itself: `q` recorded into a macro would otherwise recurse until the
    /// stack ran out.
    /// **vim's `@:`**: the last `:` line run again, `count` times, each
    /// its own command; `@@` after it runs it again. With none run yet it
    /// fails as an empty register does (vim's E30).
    pub(super) fn run_the_last_command_line(&mut self, count: usize) {
        let Some(line) = self.last_command_here.clone() else {
            self.status = say!("macro.no-command-line-yet");
            self.fail_the_motion();
            return;
        };
        self.last_played = Some(':');
        for _ in 0..count.clamp(1, Self::WRITING_MAX) {
            self.command_failed = false;
            match self.execute(&line) {
                Ok(crate::editor::CommandOutcome::Quit) => {
                    self.quit_from_binding = true;
                    return;
                }
                Ok(crate::editor::CommandOutcome::Continue) => {}
                Err(err) => {
                    self.status = err.to_string();
                    self.fail_the_motion();
                    return;
                }
            }
            if self.command_failed {
                self.fail_the_motion();
                return;
            }
        }
    }

    pub(super) fn play_register(&mut self, register: char, count: usize) {
        if self.replaying && !self.keymap_rules().vim_registers {
            return;
        }
        let text = match register {
            '"' => self.register_text(None),
            name => self.held(name),
        };
        // **A register set to nothing plays nothing** under vim, as `qaq`
        // leaves `a` for the `qaqqa…@aq` idiom, and the keys after it run.
        let set_to_nothing = self.as_vim()
            && !matches!(register, '"' | '@')
            && self.registers.contains_key(&register);
        if text.is_empty() && set_to_nothing {
            return;
        }
        // **A register never set fails as a motion does** (vim's
        // `do_execreg`): inside a macro or a `:normal` it ends the keys
        // still to press.
        if text.is_empty() {
            self.status = match register {
                '@' => say!("macro.nothing-recorded"),
                name => say!("register.empty", name),
            };
            self.fail_the_motion();
            return;
        }
        let steps = match crate::input::macro_steps(&text) {
            Ok(steps) => steps,
            Err(bad) => {
                self.status = say!("macro.cannot-read", register, bad);
                return;
            }
        };
        self.last_played = Some(register);
        // **Played inside a macro, as vim's recursive `@a`**: its keys go in
        // front of the ones still to press, `count` times, and the macro
        // playing presses them. A motion that fails ends them all, as it
        // ends vim's; a macro that only ever plays itself stops at the
        // writing ceiling, which counts how deep the plays go, not how many.
        let depth = if self.replaying {
            self.macro_depth + 1
        } else {
            0
        };
        if depth > Self::WRITING_MAX {
            self.macro_failed = true;
            self.status = say!("count.writing-ceiling", Self::WRITING_MAX);
            return;
        }
        if self.replaying
            && self.macro_level == (self.normal_depth, self.expanding_alias, self.binding_depth)
        {
            for _ in 0..count.clamp(1, Self::WRITING_MAX) {
                for step in steps.iter().rev() {
                    self.macro_queue.push_front((step.clone(), depth));
                }
            }
            return;
        }
        // Played from the top, or from deeper than the queue is pressed:
        // the queue of the macro outside waits until this one is done.
        let outer = self.replaying.then(|| {
            (
                std::mem::take(&mut self.macro_queue),
                self.macro_level,
                self.macro_depth,
            )
        });
        self.replaying = true;
        // **A macro's keys are read as typed**, even when a key binding
        // played it: vim's `x` in it is vim's, not the keys a binding's run
        // is pressed as.
        let expanding = self.expanding_alias;
        if self.as_vim() {
            self.expanding_alias = false;
        }
        // The reader's own bindings too, as in vim, where `:normal!` and a
        // `noremap` leave a register's keys mapped.
        let was_plain = self.plain_keys;
        if was_plain {
            self.plain_keys = false;
            self.lay_aliases();
        }
        self.macro_level = (self.normal_depth, self.expanding_alias, self.binding_depth);
        // A macro may write, so it answers to the writing ceiling; and a round
        // that moved nothing and changed nothing will never move anything on
        // the next one either, so stop (#318). `revision`, not `char_count`:
        // a macro that types a character and rubs it out has still worked.
        let clipped = count.min(Self::WRITING_MAX);
        // **數目是一條命令，和 `100p` 同一條規矩**（#323，同 [`Editor::repeat`]）。
        // 第一趟照常掙它自己那幾個撤回點——巨集裏每一條命令各算一步，vim 也是這樣；
        // 第二趟起就不再掙了，所以 `10q` 和 `1q` 按同樣多下 `u` 撤得掉。
        //
        // Warning: **開在哪一份上就關在哪一份上。** 巨集裏什麼鍵都可能有，包括換稿子
        // 的那幾個；拿 `current_buffer_mut()` 關的話，換過之後關的是別人，而開着
        // 那一份的 `grouping` 永遠是 `true`——**從此一個撤回點都不記**，而且一聲
        // 不吭。所以記下號碼，照號碼關。
        let mut group: Option<(u64, bool)> = None;
        self.macro_failed = false;
        let mut failed = false;
        'rounds: for _ in 0..clipped {
            let before = (
                self.current,
                self.sel.head(),
                self.sel.anchor(),
                self.current_buffer().revision(),
            );
            self.macro_queue = steps.iter().map(|step| (step.clone(), depth)).collect();
            while let Some((step, at)) = self.macro_queue.pop_front() {
                self.macro_depth = at;
                match step {
                    crate::input::MacroStep::Key(key) => {
                        self.on_key(key);
                    }
                    crate::input::MacroStep::Commit(text) => self.insert_committed(&text),
                }
                // vim flushes the rest of the macro, every round still to
                // come included, at the first motion that fails.
                if std::mem::take(&mut self.macro_failed) {
                    failed = true;
                    break 'rounds;
                }
            }
            if (
                self.current,
                self.sel.head(),
                self.sel.anchor(),
                self.current_buffer().revision(),
            ) == before
            {
                break;
            }
            if group.is_none() {
                let id = self.current_buffer().id();
                group = Some((id, self.current_buffer_mut().begin_undo_group()));
            }
        }
        if let Some((id, was)) = group {
            if let Some(i) = self.buffer_with(id) {
                self.with_buffer(i, |e| e.current_buffer_mut().end_undo_group(was));
            }
        }
        self.expanding_alias = expanding;
        if was_plain {
            self.plain_keys = true;
            self.lay_aliases();
        }
        match outer {
            // A failure ends the keys of the `:normal` or binding that
            // played this one.
            Some((queue, level, at)) => {
                (self.macro_queue, self.macro_level, self.macro_depth) = (queue, level, at);
                self.macro_failed = failed;
            }
            None => {
                self.replaying = false;
                self.macro_queue.clear();
                self.macro_depth = 0;
                // A macro `:normal` or a binding plays fails the keys still
                // to press there with it.
                self.macro_failed = failed && (self.normal_depth > 0 || self.binding_depth > 0);
            }
        }
        if count > clipped {
            self.status = say!("count.writing-ceiling", Self::WRITING_MAX);
        }
    }

    /// How deep `:normal` may run inside the keys of a `:normal`.
    const NORMAL_DEPTH: usize = 10;

    /// **vim's `:normal`**: `keys` pressed as typed in Normal mode, once
    /// where the cursor is, or with the cursor put at the start of each line
    /// of `rows` in turn (the selected lines when the line was given from
    /// Visual mode). The lines are taken by number as vim takes them, one
    /// past the end standing for the last, so keys that add or take lines
    /// move what the later numbers name.
    ///
    /// A vim motion that fails ends that line's keys, as it ends a macro, and
    /// a command left unfinished at the end — an operator waiting, Insert, a
    /// `:` or `/` line — is given up as `Esc` gives it up. The whole run is
    /// one undo point, and none of its keys goes into a recording. `plain`
    /// (`!`) leaves the reader's own key bindings out while it runs.
    pub(super) fn run_normal_command(
        &mut self,
        keys: &str,
        plain: bool,
        rows: Option<crate::command::Rows>,
    ) -> Result<(), String> {
        if self.normal_depth >= Self::NORMAL_DEPTH {
            return Ok(());
        }
        let keys = crate::input::typed_keys(keys);
        let rows = match rows {
            None if self.extend || self.block.is_some() => Some(crate::command::Rows::Selection),
            rows => rows,
        };
        let lines: Option<Vec<usize>> = match rows {
            None => None,
            Some(rows) => Some(match self.substitution_rows(rows)? {
                Chosen::Span(first, last) => (first..=last).collect(),
                Chosen::These(mut lines) => {
                    lines.sort_unstable();
                    lines.dedup();
                    lines
                }
            }),
        };
        if lines.is_some() && (self.extend || self.block.is_some()) {
            self.on_key(Key::Esc);
        }
        let recording = self.recording.take();
        self.normal_depth += 1;
        let was_plain = self.plain_keys;
        self.plain_keys |= plain;
        if self.plain_keys != was_plain {
            self.lay_aliases();
        }
        // **One undo point**: announced here, and every command the keys run
        // inside the group goes back to it.
        self.snapshot();
        let id = self.current_buffer().id();
        let was = self.current_buffer_mut().begin_undo_group();
        match lines {
            None => self.press_normal_keys(&keys),
            Some(lines) => {
                for line in lines {
                    let rope = self.current_buffer().rope();
                    let at = rope.line_to_char(line.min(motion::last_line(rope)));
                    self.sel = crate::selection::Selections::one(crate::selection::Range::at(at));
                    self.refresh_goal_column();
                    self.press_normal_keys(&keys);
                }
            }
        }
        if let Some(i) = self.buffer_with(id) {
            self.with_buffer(i, |e| e.current_buffer_mut().end_undo_group(was));
        }
        if self.plain_keys != was_plain {
            self.plain_keys = was_plain;
            self.lay_aliases();
        }
        self.normal_depth -= 1;
        self.recording = recording;
        Ok(())
    }

    /// One round of `:normal`'s keys, stopped at a failing vim motion, and
    /// what they leave unfinished given up.
    fn press_normal_keys(&mut self, keys: &[Key]) {
        self.macro_failed = false;
        for key in keys {
            self.on_key(*key);
            if std::mem::take(&mut self.macro_failed) {
                break;
            }
        }
        // `Esc` until nothing waits: an operator's count or register first,
        // then the operator; Insert; a `:` or `/` line. Visual mode is not
        // unfinished, and stays (as nvim's does).
        for _ in 0..4 {
            let waiting = self.mode != Mode::Normal
                || self.pending != Pending::None
                || self.count.is_some()
                || self.pending_register.is_some()
                || !self.alias_held.is_empty();
            if !waiting {
                break;
            }
            self.on_key(Key::Esc);
        }
        self.macro_failed = false;
    }

    /// **A vim motion that could not move**: `j` on the last line, `f`
    /// with nothing to find, `n` with no match. vim beeps, and a beep ends
    /// the macro that is playing (`beep_flush`); helix's macros play every
    /// key, so only the vim keymap asks.
    pub(super) fn fail_the_motion(&mut self) {
        if (self.replaying
            || self.normal_depth > 0
            || self.repeating_edit
            || self.binding_depth > 0)
            && self.as_vim()
        {
            self.macro_failed = true;
        }
    }

    /// **vim's `J` with nothing below to join** (`nv_join`): one join asked
    /// for (`J`, `2J`, `J` on one line in Visual) where the first line is the
    /// last beeps, and the beep ends the macro playing. `3J` there joins
    /// what there is and does not.
    pub(super) fn fail_the_joining(&mut self) {
        let rope = self.current_buffer().rope();
        let (start, _) = self.selection();
        if rope.char_to_line(start.min(rope.len_chars())) >= motion::last_line(rope) {
            self.fail_the_motion();
        }
    }

    /// Read the register the next command should use, and forget the request.
    fn take_register(&mut self) -> Option<char> {
        self.pending_register.take()
    }

    /// **vim's `""` named for a yank or a delete is `"0`** (nvim's
    /// `get_yank_register`): `""yy` and `""dd` fill `"0`, and the unnamed
    /// register then holds what `"0` does. Read by a put, `""` is the
    /// unnamed register itself.
    pub(super) fn register_to_write(&self, named: Option<char>) -> Option<char> {
        match named {
            Some('"') if self.keymap_rules().vim_registers => Some('0'),
            named => named,
        }
    }

    /// **一格寄存器裝着的那一整份**——N 段存進去的接起來。
    pub(super) fn held(&self, name: char) -> String {
        self.registers
            .get(&name)
            .map(|p| p.concat())
            .unwrap_or_default()
    }

    /// **The block register `name` holds** (the unnamed one for `None`):
    /// its pieces and its width, or `None` when it holds text or lines.
    pub(super) fn held_block(&self, name: Option<char>) -> Option<(Vec<String>, usize)> {
        match name.map(|name| name.to_ascii_lowercase()) {
            None | Some('"') => self
                .register_block
                .then(|| (self.block_register(), self.register_block_width)),
            Some(name) => {
                let width = *self.block_registers.get(&name)?;
                Some((self.registers.get(&name)?.clone(), width))
            }
        }
    }

    /// Put `text` in the register named by a pending `"`, or the unnamed one.
    pub(super) fn store(&mut self, text: String) {
        // **Whatever the grid remembered about this register is now stale.**
        // The one key that may set it sets it after this call.
        self.register_grid = None;
        self.register_block = false;
        // 整行取出來的要帶着行尾——見 [`Editor::yank_whole_lines`]。
        let text = match self.yank_whole_lines && !text.is_empty() && !text.ends_with('\n') {
            true => text + self.current_buffer().ending(),
            false => text,
        };
        // **一段選區一份**（見 [`Editor::register_parts`]）。有名字的格子和
        // 無名那一格走同一條規矩——helix 的寄存器無論叫不叫得出名字都是一串值。
        //
        // `edit_nth` 是這一段在**文檔次序**裏的序號（`#` 寄存器讀的也是它），所以收下來
        // 那幾份本來就是按順序排好的，哪一趟先跑不要緊。
        //
        // Warning: **「這一趟」要分得出來**：`edit_each` 每開一輪就把 `edit_round` 往上加
        // 一格，而這裏記下存的時候是第幾輪。不記的話，下一個命令的第一段會接在上一個
        // 命令留下的那幾份後面。
        let nth = self.edit_nth.unwrap_or(0);
        let fresh = match self.edit_nth {
            None => true,
            Some(_) => {
                let first = self.parts_round != self.edit_round;
                self.parts_round = self.edit_round;
                first
            }
        };
        let named = self.take_register();
        let named = self.register_to_write(named);
        if let Some(name) = named {
            self.block_registers.remove(&name.to_ascii_lowercase());
        }
        // **vim keeps the kind with the register** (`:h linewise-register`):
        // `v$y` holds a line break but is charwise, so
        // `p` puts it inside the line, not on a line of its own; so does the
        // lone break `ygn` takes on `/$`.
        let charwise = self.keymap_rules().vim_registers
            && ((self.extend && !self.vim_lines && !self.lines_at_key) || self.take_the_break)
            && text.ends_with('\n');
        let kept = named.is_none_or(|n| n.is_ascii_alphanumeric());
        for key in ['"']
            .into_iter()
            .chain(
                named
                    .filter(|n| n.is_ascii_alphanumeric())
                    .map(|n| n.to_ascii_lowercase()),
            )
            .filter(|_| kept)
        {
            match charwise {
                true => self.charwise_breaks.insert(key),
                false => self.charwise_breaks.remove(&key),
            };
        }
        // **vim's `"1`–`"9`: the last nine deletes of a line or more**
        // (`:h quote1`), each pushing the older ones down — a register named
        // for the delete gets it too, and so does `"1` — and the short
        // deletes of `:h quote1`'s motions ([`Editor::use_reg_one`]).
        let numbered = fresh
            && self.keymap_rules().vim_registers
            && !self.storing_a_yank
            && (text.contains('\n') || self.use_reg_one);
        match named {
            // **`"_` keeps nothing and `"+` / `"*` are the system clipboard**,
            // as in helix and vim: `"_d` deletes without touching
            // what `p` puts, and `"+y` copies out of the editor.
            Some('_') => {}
            // The read-only registers are answers, not places to keep text.
            Some(name)
                if self.register_is_read_only(name) || self.register_refuses_writes(name) => {}
            Some('+' | '*') => {
                if numbered {
                    self.push_numbered(vec![text.clone()]);
                }
                self.clipboard_request = Some(text);
            }
            // **vim's `"A` adds to register `a`** (`:h quote_alpha`): lines added to text, or text to lines,
            // make lines.
            Some(name) if name.is_ascii_uppercase() && self.keymap_rules().vim_registers => {
                if numbered {
                    self.push_numbered(vec![text.clone()]);
                }
                let name = name.to_ascii_lowercase();
                let mut held = self.held(name);
                let mut text = text;
                if held.ends_with('\n') || text.ends_with('\n') {
                    if !held.is_empty() && !held.ends_with('\n') {
                        held.push('\n');
                    }
                    if !text.ends_with('\n') {
                        text.push('\n');
                    }
                }
                self.registers.insert(name, vec![held + &text]);
                self.unnamed_follows(name);
            }
            Some(name) => {
                if numbered {
                    self.push_numbered(vec![text.clone()]);
                }
                let parts = self.registers.entry(name).or_default();
                if fresh {
                    parts.clear();
                }
                keep_one_piece(parts, nth, text);
                self.unnamed_follows(name);
            }
            None => {
                // The ring keeps what the register is about to lose. Not
                // duplicates of the top — `yy` twice is one thing you took, not
                // two — and not nothing.
                if !text.is_empty() && self.yanks.first() != Some(&text) {
                    self.yanks.insert(0, text.clone());
                    self.yanks.truncate(YANKS);
                }
                let short = !text.contains('\n');
                if fresh {
                    self.register_parts.clear();
                }
                keep_one_piece(&mut self.register_parts, nth, text);
                self.register = self.register_parts.concat();
                if numbered {
                    self.push_numbered(self.register_parts.clone());
                }
                // **vim's `"-`: a delete within one line** (`:h quote_-`),
                // whether or not `"1` took it as well.
                if short && fresh && self.keymap_rules().vim_registers && !self.storing_a_yank {
                    self.registers.insert('-', self.register_parts.clone());
                    self.block_registers.remove(&'-');
                }
            }
        }
    }

    /// Put a delete in `"1`, the older ones moving down to `"9` and the
    /// ninth falling off (`:h quote_number`).
    pub(super) fn push_numbered(&mut self, parts: Vec<String>) {
        for n in (b'1'..b'9').rev() {
            if let Some(older) = self.registers.remove(&(n as char)) {
                self.registers.insert((n + 1) as char, older);
                match self.block_registers.remove(&(n as char)) {
                    Some(width) => self.block_registers.insert((n + 1) as char, width),
                    None => self.block_registers.remove(&((n + 1) as char)),
                };
                // Each keeps its kind as it moves down (`v$d` then `"2p`).
                match self.charwise_breaks.remove(&(n as char)) {
                    true => self.charwise_breaks.insert((n + 1) as char),
                    false => self.charwise_breaks.remove(&((n + 1) as char)),
                };
            }
        }
        self.registers.insert('1', parts);
        self.block_registers.remove(&'1');
        // Of the kind the delete just stored for the unnamed register.
        match self.charwise_breaks.contains(&'"') {
            true => self.charwise_breaks.insert('1'),
            false => self.charwise_breaks.remove(&'1'),
        };
    }

    /// **vim's `""` follows the register just written** (`:h quotequote`):
    /// `"ayy` then `p` puts that line. helix's `"` is a
    /// register like the others.
    fn unnamed_follows(&mut self, name: char) {
        if self.keymap_rules().vim_registers {
            self.register_parts = self.registers.get(&name).cloned().unwrap_or_default();
            self.register = self.register_parts.concat();
        }
    }

    /// Open the picker over everything that could be pasted (`Space \"`).
    pub(super) fn open_paste_picker(&mut self) {
        // 右邊那半扇要畫系統剪貼板，而只有前端讀得了它——問一次，面板開着的這
        // 一趟都用那一份。
        self.clipboard_peek = true;
        self.clipboard_seen = None;
        let mut items = vec![crate::picker::Item::Paste(
            None,
            say!("register.system-clipboard"),
        )];
        items.extend(
            self.paste_menu()
                .into_iter()
                .enumerate()
                .map(|(i, (name, text))| {
                    crate::picker::Item::Paste(Some(i), format!("{name}  {}", one_line(&text)))
                }),
        );
        if items.len() == 1 {
            self.status = say!("edit.nothing-yanked-yet");
        }
        self.show_the_picker(crate::picker::Picker::new(&say!("picker.paste"), items));
    }

    /// Everything that could be pasted, newest first, for the picker to show.
    ///
    /// The unnamed register's history, then the named ones. The system
    /// clipboard is offered too but is not in this list: only the front end can
    /// read it, so it is a row that asks rather than a row that holds.
    pub fn paste_menu(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for (i, text) in self.yanks.iter().enumerate() {
            out.push((format!("{i}"), text.clone()));
        }
        let mut named: Vec<&char> = self.registers.keys().collect();
        named.sort();
        for name in named {
            out.push((format!("\"{name}"), self.held(*name)));
        }
        out
    }

    /// Paste one of the things `paste_menu` offered.
    pub(super) fn paste_from_menu(&mut self, which: usize) {
        let menu = self.paste_menu();
        let Some((name, text)) = menu.get(which) else {
            return;
        };
        let (name, text) = (name.clone(), text.clone());
        self.register = text;
        self.pending_register = None;
        self.paste(true);
        self.status = say!("edit.pasted", name);
    }

    /// The contents of the register a command should read from, **taking the
    /// pending `"` with it**.
    pub(super) fn recall(&mut self) -> String {
        let name = self
            .take_register()
            .filter(|&name| !(name == '"' && self.keymap_rules().vim_registers));
        self.register_text(name)
    }

    /// The same contents, **leaving the pending `"` where it is** — so one key
    /// may ask what *kind* of thing is in there and then still read it.
    ///
    /// Warning: **`recall` consumes the name**, so asking twice for one
    /// keystroke reads `"aP` out of register `a` the first time and out of the
    /// unnamed one the second.
    pub(super) fn peek_register(&self) -> String {
        self.register_text(self.pending_register)
    }

    /// What `p` would paste from register `name` (the unnamed one for
    /// `None`), for a front end's own one-line fields: the settings panel's
    /// `p` and `"ap`.
    pub fn register_contents(&self, name: Option<char>) -> String {
        self.register_text(name)
    }

    /// **Copy `text` as `y` copies**, into the register a pending `"`
    /// named or the unnamed one, for a front end's panel: the settings
    /// panel's `y` copies a value.
    pub fn yank_text(&mut self, text: &str) {
        let named = self.pending_register;
        let whole = std::mem::replace(&mut self.yank_whole_lines, false);
        self.storing_a_yank = true;
        self.store(text.to_string());
        self.storing_a_yank = false;
        self.yank_whole_lines = whole;
        if named.is_none() && self.keymap_rules().vim_registers {
            self.keep_the_yank_in_zero();
        }
    }

    /// **vim's `"0` is the last yank** (`:h quote0`), of the kind the
    /// unnamed register now holds: a charwise yank ending in a line break
    /// (`v$y`, `ygn` on `/^$`) is put by `"0p` as text, as `p` puts it.
    fn keep_the_yank_in_zero(&mut self) {
        self.registers.insert('0', self.register_parts.clone());
        self.block_registers.remove(&'0');
        match self.charwise_breaks.contains(&'"') {
            true => self.charwise_breaks.insert('0'),
            false => self.charwise_breaks.remove(&'0'),
        };
    }

    pub(super) fn register_text(&self, name: Option<char>) -> String {
        match name {
            // **`#` 是選區的序號**（#405 Phase 3，helix 也是這個名字）。它不是一個存東
            // 西的格子，是一個問題的答案：「這是第幾段」。`"#p` 於是在第一段貼「1」、
            // 第二段貼「2」——編號列表那個用例就是這麼解開的。
            //
            // Warning: **只有一段的時候它是「1」**，不是空的：`"#p` 在一個光標上貼一個 1 是
            // 說得通的，而貼一個空字符串看起來像鍵没按上。
            Some('#') => (self.edit_nth.unwrap_or(0) + 1).to_string(),
            // vim's `""` read is the unnamed register.
            Some('"') if self.keymap_rules().vim_registers => self.register_text(None),
            // **The read-only registers** (`:h quote.`, helix's `%`, `:`
            // and `/`): the file's name, the last `:` line, the last search,
            // and under vim the last Insert's text.
            // **helix's `"."` is the selections' text**, each selection its own
            // (helix's `Registers::read`): `".p` puts a copy of what is
            // selected after it.
            Some('.') if !self.keymap_rules().vim_registers => {
                let (start, end) = self.selection();
                self.current_buffer().rope().slice(start..end).to_string()
            }
            Some(name) if self.register_is_read_only(name) => match name {
                '.' => self.last_inserted.clone(),
                '%' => self.file_name_as_register(),
                ':' => self.last_command_here.clone().unwrap_or_default(),
                _ => self.last_search.clone(),
            },
            // `"Ap` puts register `a`, as vim's does.
            Some(name) if name.is_ascii_uppercase() && self.keymap_rules().vim_registers => {
                self.held(name.to_ascii_lowercase())
            }
            Some(name) => match self.registers.get(&name) {
                Some(parts) if parts.len() > 1 => Self::part_for(parts, self.edit_nth),
                Some(parts) => parts.concat(),
                None => String::new(),
            },
            // **一段選區一份**：N 段剪下來、N 段貼回去，逐字節還原——`d` 再 `P`
            // 是「把它放回去」的那一下，每一段都要放得回去。
            None => match self.register_parts.len() > 1 {
                true => Self::part_for(&self.register_parts, self.edit_nth),
                false => self.register.clone(),
            },
        }
    }

    /// Whether `name` is a register that answers rather than holds: `%` `:`
    /// `/` under both keymaps (helix and vim give them the same meaning),
    /// and `.` under vim, where helix's `.` is the selections' text.
    fn register_is_read_only(&self, name: char) -> bool {
        match name {
            '%' | ':' | '/' => true,
            '.' => self.keymap_rules().vim_registers,
            _ => false,
        }
    }

    /// Whether `name` refuses to be written: vim's `%` `:` `/` `.`
    /// (`valid_yank_reg` with `writing`), helix's `%` `#` `.`
    /// (`Registers::write`). helix's `:` and `/` take text.
    fn register_refuses_writes(&self, name: char) -> bool {
        match self.keymap_rules().vim_registers {
            true => self.register_is_read_only(name),
            false => matches!(name, '%' | '#' | '.'),
        }
    }

    /// **A cut or a copy into a register that cannot take it is refused
    /// whole**, as vim and helix refuse it: `"%dd` deletes nothing, where
    /// doing the edit and keeping nothing would lose the text. `true` when
    /// it was refused; the status line says why.
    pub(super) fn refuse_unwritable_register(&mut self) -> bool {
        let Some(name) = self
            .pending_register
            .filter(|&n| self.register_refuses_writes(n))
        else {
            return false;
        };
        self.pending_register = None;
        self.count = None;
        self.alias_count = None;
        self.status = say!("register.read-only", name);
        true
    }

    /// `"%`: the file's name as helix and vim show it, from the working
    /// directory when the file is under it, and empty for a scratch buffer.
    fn file_name_as_register(&self) -> String {
        let Some(path) = self.current_buffer().path() else {
            return String::new();
        };
        let here = std::env::current_dir()
            .ok()
            .and_then(|d| std::fs::canonicalize(d).ok());
        match here.as_deref().and_then(|d| path.strip_prefix(d).ok()) {
            Some(inside) => inside.to_string_lossy().into_owned(),
            None => path.to_string_lossy().into_owned(),
        }
    }

    /// **Which of several copied pieces the `nth` selection gets** (as helix's
    /// `paste_impl`): its own, and the last one when there are more selections
    /// than pieces. One cursor gets the first piece, not all of them joined:
    /// copying two cursors' words and pasting at one cursor pastes one word.
    fn part_for(parts: &[String], nth: Option<usize>) -> String {
        let nth = nth.unwrap_or(0);
        parts.get(nth).or(parts.last()).cloned().unwrap_or_default()
    }

    /// **Do `op` to `span`** — the one door every verb goes through (B2).
    ///
    /// helix hands it the selection; vim (B3) will hand it whatever its motion
    /// returned, without either of them knowing the other exists. Warning: A
    /// [`motion::Span::Missed`] does **nothing** — not 「operate on an empty
    /// range」, which would let a failed motion eat one character.
    pub(super) fn apply(&mut self, op: motion::Operator, span: motion::Span) {
        let motion::Span::Over { anchor, head } = span else {
            return;
        };
        // Warning: **A span is in the caret's coordinates, a range is not** — and the
        // difference is one grapheme. `Span::Over { head }` names a cell the
        // caret lands *on*; what a verb takes runs one grapheme past it,
        // because the cursor's own grapheme is inside the selection in this
        // editor (see `selection`). Passing the span through unchanged left
        // the last character of every `d` behind — `f。d` and the 。 again,
        // which is the bug `selection` exists to prevent.
        //
        // A span may also run either way (`b` selects backwards); a range does
        // not.
        let (start, last) = (anchor.min(head), anchor.max(head));
        let range = (
            start,
            motion::next_grapheme(self.current_buffer().rope(), last),
        );
        // **vim never takes the file's last line break** (as nvim): charwise Visual may stand on a break, and on the
        // last line `v$d` leaves `abcd\n`, not `abcd`. Linewise operators
        // keep their own rule.
        //
        // Warning: **A yank does not take it either**: on the last line nvim's
        // `v$y` holds `last one`, not `last one\n`, so `p` puts no empty line
        // after it.
        let range = match op {
            _ if self.keymap_rules().vim_registers
                && self.extend
                && !self.vim_lines
                && !self.lines_at_key =>
            {
                let rope = self.current_buffer().rope();
                let len = rope.len_chars();
                match range.1 == len && range.1 > range.0 && rope.get_char(len - 1) == Some('\n') {
                    true => (range.0, len - 1),
                    false => range,
                }
            }
            _ => range,
        };
        match op {
            motion::Operator::Delete => self.cut_range(range, false),
            motion::Operator::Cut => self.cut_range(range, true),
            motion::Operator::Change { cut } => {
                self.cut_range(range, cut);
                self.enter_insert();
            }
            motion::Operator::Yank => self.yank_range(range),
        }
    }

    /// Copy a range into the register and say how much (`y`).
    ///
    /// Warning: No special case for a collapsed selection: there is no such thing —
    /// the cursor's own grapheme is always inside one.
    pub(super) fn yank_range(&mut self, (start, end): (usize, usize)) {
        let text = self.current_buffer().rope().slice(start..end).to_string();
        let named = self.pending_register;
        self.storing_a_yank = true;
        self.store(text);
        self.storing_a_yank = false;
        // **vim's `"0` is the last yank** (`:h quote0`): a delete
        // fills the unnamed register, and `"0p` still has what was yanked.
        if named.is_none() && self.keymap_rules().vim_registers {
            self.keep_the_yank_in_zero();
        }
        self.status = say!("edit.yanked-characters", end - start);
        self.mark_change_to_last(start, end);
        self.light_the_yank((start, end));
    }

    /// **Light what a yank copied** (`[editor] yank_flash`): the
    /// front end draws [`Editor::yank_flash`] on the selection's ground until
    /// [`YANK_FLASH`] is up, as nvim's `vim.hl.on_yank` does. Recorded
    /// whatever the setting says: the front end is the one that reads it.
    ///
    /// Several cursors yank in one round and light together. Not while a
    /// macro plays (nvim's `on_macro = false`): a flash for each pass of a
    /// replay is noise.
    fn light_the_yank(&mut self, range: (usize, usize)) {
        if self.replaying || range.0 >= range.1 {
            return;
        }
        let now = std::time::Instant::now();
        let buffer = self.current_buffer().id();
        let revision = self.current_buffer().revision();
        match self.yank_lit.as_mut() {
            Some(lit)
                if lit.round == self.edit_round
                    && lit.buffer == buffer
                    && lit.revision == revision
                    && now < lit.until =>
            {
                lit.ranges.push(range);
            }
            _ => {
                self.yank_lit = Some(YankFlash {
                    until: now + YANK_FLASH,
                    buffer,
                    revision,
                    round: self.edit_round,
                    ranges: vec![range],
                });
            }
        }
    }

    /// What is lit after a yank, as character ranges of the buffer on screen:
    /// empty once the moment is up, the text has changed, or another buffer
    /// is shown.
    pub fn yank_flash(&self) -> Vec<(usize, usize)> {
        let Some(lit) = self.yank_lit.as_ref() else {
            return Vec::new();
        };
        let here = self.current_buffer();
        match lit.buffer == here.id()
            && lit.revision == here.revision()
            && std::time::Instant::now() < lit.until
        {
            true => lit.ranges.clone(),
            false => Vec::new(),
        }
    }

    /// How long until the lit yank goes out; `None` when nothing is lit.
    pub fn yank_flash_due_in(&self) -> Option<std::time::Duration> {
        let lit = self.yank_lit.as_ref()?;
        Some(
            lit.until
                .saturating_duration_since(std::time::Instant::now()),
        )
    }

    /// The moment is up: put the light out, so the loop stops waking for it.
    pub fn yank_flash_tick(&mut self) {
        if self
            .yank_lit
            .as_ref()
            .is_some_and(|lit| std::time::Instant::now() >= lit.until)
        {
            self.yank_lit = None;
        }
    }

    /// Paste the register after (`p`) or before (`P`) the selection, and select
    /// the pasted text. Does nothing when the register is empty.
    pub(super) fn paste(&mut self, after: bool) {
        // `"+p` asks the front end for the system clipboard and pastes what
        // comes back, the way `Space p` does.
        if matches!(self.pending_register, Some('+' | '*')) {
            self.pending_register = None;
            self.clipboard_paste(after);
            return;
        }
        // Read before `recall`, which *takes* it: asking afterwards always
        // answers `None`, and the reader who named a register would be told
        // 「nothing has been yanked」 about a register they had just named.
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
            self.paste_fixes_indent = false;
            return;
        }
        // Whole lines go back as whole lines. `xy` copies a line *with* its
        // break, and dropping that in the middle of another line cuts it in
        // two — which is exactly what the standard way of moving a paragraph
        // (`xy`, move, `p`) does most.
        let kind = named
            .filter(|n| n.is_ascii_alphanumeric())
            .map_or('"', |n| n.to_ascii_lowercase());
        let line_wise = text.ends_with('\n')
            && !(self.keymap_rules().vim_registers && self.charwise_breaks.contains(&kind));
        self.put_text(after, text, line_wise);
    }

    /// Put `text` after (`p`) or before (`P`) the selection, as lines when
    /// `line_wise`; the rest of [`Self::paste`], once the text is known.
    /// **Register text with this buffer's line breaks**: vim's registers
    /// hold lines, and a put writes them with the file's own ending, so a
    /// line yanked in a LF file goes into a CRLF one as CRLF and back.
    ///
    /// Only between those two: vim reads a file with both kinds as `unix`,
    /// its carriage returns part of the lines, so text put into one, or
    /// taken from one with both kinds in it, keeps its breaks as they are.
    pub(super) fn in_the_buffer_ending(&self, text: String) -> String {
        if !self.keymap_rules().vim_registers || !text.contains('\n') {
            return text;
        }
        let theirs = match (text.matches("\r\n").count(), text.matches('\n').count()) {
            (0, _) => "\n",
            (crlf, breaks) if crlf == breaks => "\r\n",
            _ => return text,
        };
        match self.current_buffer().uniform_ending() {
            Some("\n") if theirs == "\r\n" => text.replace("\r\n", "\n"),
            Some("\r\n") if theirs == "\n" => text.replace('\n', "\r\n"),
            _ => text,
        }
    }

    pub(super) fn put_text(&mut self, after: bool, text: String, line_wise: bool) {
        let text = self.in_the_buffer_ending(text);
        let fix_indent = std::mem::take(&mut self.paste_fixes_indent);
        self.snapshot();
        let (start, end) = self.selection();
        let (start, end) = (start, end.max(start));
        let at = if line_wise {
            let rope = self.current_buffer().rope();
            // Warning: **`end` 是排他的**。選區含光標那一格，所以 `end` 指着它
            // **後面**那一個字——空行上那正是下一行的第一個字，照它算「貼在這一行
            // 之後」就成了「貼在下一行之後」。要的是選區**最後一個字**那一行。
            let last = end.max(start).saturating_sub(1).max(start);
            let line = rope.char_to_line(if after { last } else { start });
            // A closed fold is one line: `p` puts after its last, `P`
            // before its first (as nvim).
            let line = match self.shut_around(line) {
                Some((first, last)) => match after {
                    true => last,
                    false => first,
                },
                None => line,
            };
            if after {
                let next = line + 1;
                if next < rope.len_lines() {
                    rope.line_to_char(next)
                } else {
                    rope.len_chars()
                }
            } else {
                rope.line_to_char(line)
            }
        } else if after {
            // **vim's caret on a line's break is an empty line**, and `p`
            // there puts the text into that line (nvim: `yiwjp` over a blank
            // line fills it), not at the start of the next. helix's caret on
            // a break selects the break, and after it is the next line.
            let rope = self.current_buffer().rope();
            let on_empty_line = self.keymap_rules().caret_off_newline
                && self.mode == Mode::Normal
                && self.sel.anchor() == self.sel.head()
                && matches!(rope.get_char(self.sel.head()), Some('\n' | '\r') | None);
            if on_empty_line {
                self.sel.head()
            } else if start == end {
                motion::right(self.current_buffer().rope(), self.sel.head())
            } else {
                end
            }
        } else {
            start
        };
        // **貼在沒有終止符的末行後面：先補一個行尾**。不補的話
        // 整行就貼進了同一行——`Gyyp` 出 `barbar`。取來那一份自己的行尾不要了：原本
        // 沒有末尾換行的檔，別從這裏憑空多出來一個（存檔那一側另有規矩）。
        let rope = self.current_buffer().rope();
        let at_the_unterminated_end =
            line_wise && after && at == rope.len_chars() && at > 0 && rope.char(at - 1) != '\n';
        // Warning: **an empty last line keeps its break**: dropped, `jyyGp`
        // of an empty line would put nothing but the break the file lacked,
        // and the line would be gone (nvim puts it: `first`, ``, `last`, ``).
        let text = match at_the_unterminated_end {
            true => {
                let ending = self.current_buffer().ending().to_string();
                match text.strip_suffix(ending.as_str()) {
                    Some(kept) if !kept.is_empty() && !kept.ends_with('\n') => {
                        format!("{ending}{kept}")
                    }
                    _ => format!("{ending}{text}"),
                }
            }
            false => text,
        };
        // **Text ending in a line break put after a last line with none**
        // opens an empty line there, as in vim, where the break the file
        // lacks is only added on writing: one more break keeps that line,
        // which would otherwise read as the missing break.
        let rope = self.current_buffer().rope();
        let opens_a_line = self.keymap_rules().vim_registers
            && !line_wise
            && at == rope.len_chars()
            && at > 0
            && rope.char(at - 1) != '\n'
            && text.ends_with('\n');
        let put = match opens_a_line {
            true => format!("{text}{}", self.current_buffer().ending()),
            false => text.clone(),
        };
        let mut len = text.chars().count();
        // The cursor's line, for `]p`, read before the paste moves it.
        let indent_here = fix_indent.then(|| {
            self.indent_columns(self.current_buffer().rope().char_to_line(self.sel.head()))
        });
        // vim's charwise put splits the line it goes into, even from its
        // first column: the marks on that line stay, only those below move.
        let splits = !line_wise && self.as_vim();
        self.current_buffer_mut().split_lines(splits);
        let put_in = self.edit_insert(at, &put);
        self.current_buffer_mut().split_lines(false);
        if !put_in {
            return;
        }
        // vim's `]p` `[p`: the lines put in take the cursor line's indent
        // (`:h ]p`; vim's `do_put` with `PUT_FIXINDENT`). Whole lines all
        // shift; text within a line keeps its first line where it lands.
        if let Some(want) = indent_here {
            let rope = self.current_buffer().rope();
            let first = rope.char_to_line(at) + usize::from(at_the_unterminated_end || !line_wise);
            let lines = text.matches('\n').count();
            len = len.saturating_add_signed(self.fix_pasted_indent(first..first + lines, want));
        }
        // **A record pasted into a grid may be several lines of it**: a field with a line break in it is one record over two
        // lines, so which lines are rows has changed.
        self.rescan_records();
        let go_past = std::mem::take(&mut self.paste_goes_past);
        self.mark_put_text(at, at + len, line_wise, go_past);
        // The pasted text becomes the selection, ending on its last grapheme.
        let rope = self.current_buffer().rope();
        let head = motion::prev_grapheme(rope, at + len).max(at);
        // **Under the vim keymap there is no selection to leave** (`:h p`, as
        // nvim): a charwise paste puts the cursor on its last character, a
        // linewise one on the first non-blank of its first line. Leaving the
        // pasted text selected would make the next `i` type at its start.
        if self.as_vim() {
            if go_past {
                let to = self.just_past_the_put(at + len, line_wise);
                self.sel.set_anchor(to);
                self.sel.set_head(to);
                self.refresh_goal_column();
                return;
            }
            let to = match line_wise {
                true => {
                    let first = match at_the_unterminated_end {
                        true => rope.line_to_char(rope.char_to_line(at) + 1),
                        false => at,
                    };
                    motion::line_first_non_blank(rope, first)
                }
                // Charwise over several lines: on the first character pasted
                // (`:h p`, measured: `vjyG0P` leaves it on the pasted `a`).
                false if text.contains('\n') => at,
                false => head,
            };
            self.sel.set_anchor(to);
            self.sel.set_head(to);
            self.refresh_goal_column();
            return;
        }
        self.sel.set_anchor(at);
        self.sel.set_head(head);
        self.refresh_goal_column();
    }

    /// **`` `[ `` and `` `] `` over text just put** from `start` to `end`
    /// (vim's `do_put`). `` `] `` stands on the last character put, a
    /// whole line's being the one before its break. Text over lines, which
    /// ends on its last line's last character, ends at that line's start
    /// when nothing of it is on that line; after `gp` (`PUT_CURSEND`) a
    /// last line of one byte leaves `` `] `` just past it, where the cursor
    /// goes.
    pub(super) fn mark_put_text(
        &mut self,
        start: usize,
        end: usize,
        line_wise: bool,
        go_past: bool,
    ) {
        let Some((first, _)) = self.current_buffer().change_span() else {
            return;
        };
        let rope = self.current_buffer().rope();
        let tail_start = rope.line_to_char(rope.char_to_line(end));
        if line_wise || tail_start <= start {
            return self.mark_change_to_last(first, end);
        }
        let tail: String = rope.slice(tail_start..end).chars().collect();
        let last = match tail.len() {
            0 => end,
            1 if go_past => end,
            _ => motion::prev_grapheme(rope, end),
        };
        self.current_buffer_mut().set_change_span(first, last);
    }

    /// **Where vim's `gp` leaves the cursor**, `end` being just past the
    /// text put (`do_put` with `PUT_CURSEND`): put lines leave it at the
    /// start of the line after them, or on the last line when they were put
    /// at the end of the file; text within lines leaves it on the character
    /// after it, or on the line's last character when nothing follows.
    pub(super) fn just_past_the_put(&self, end: usize, line_wise: bool) -> usize {
        let rope = self.current_buffer().rope();
        let end = end.min(rope.len_chars());
        let line = rope.char_to_line(end);
        if line_wise {
            return rope.line_to_char(line.min(motion::last_line(rope)));
        }
        // Insert's cursor may stand past a line's last character.
        if self.mode == Mode::Insert {
            return end;
        }
        match rope.get_char(end) {
            Some('\n' | '\r') | None if end > rope.line_to_char(line) => {
                motion::prev_grapheme(rope, end)
            }
            _ => end,
        }
    }

    /// The indent of `line` in columns, as vim's `get_indent` counts it:
    /// spaces and tabs only.
    fn indent_columns(&self, line: usize) -> usize {
        let rope = self.current_buffer().rope();
        let mut columns = 0;
        for c in rope.line(line).chars() {
            match c {
                ' ' => columns += 1,
                '\t' => columns += self.tab_stop() - columns % self.tab_stop(),
                _ => break,
            }
        }
        columns
    }

    /// Shift `lines` so the first that is not empty has `want` columns of
    /// indent and the rest keep their place against it (none goes below
    /// zero), as vim's `]p` does. Empty lines stay empty. The new indent
    /// is written as the Tab setting says, as vim's follows 'expandtab'
    /// (measured: a tab-indented line under `et` gets spaces). Answers how
    /// many characters that added (or took, when negative).
    fn fix_pasted_indent(&mut self, lines: std::ops::Range<usize>, want: usize) -> isize {
        let mut shift: Option<isize> = None;
        let mut grew = 0;
        for line in lines {
            let rope = self.current_buffer().rope();
            if line >= rope.len_lines() {
                break;
            }
            let start = rope.line_to_char(line);
            let blank = rope
                .line(line)
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .count();
            if matches!(rope.line(line).chars().next(), None | Some('\n' | '\r')) {
                continue;
            }
            let had = self.indent_columns(line);
            let new = match shift {
                None => {
                    shift = Some(want as isize - had as isize);
                    want
                }
                Some(by) => (had as isize + by).max(0) as usize,
            };
            let indent = match !self.tab_spaces() {
                true => format!(
                    "{}{}",
                    "\t".repeat(new / self.tab_stop()),
                    " ".repeat(new % self.tab_stop())
                ),
                false => " ".repeat(new),
            };
            let old: String = rope.slice(start..start + blank).to_string();
            if old != indent && self.overwrite(start, start + blank, &indent) {
                grew += indent.chars().count() as isize - blank as isize;
            }
        }
        grew
    }

    /// Delete the grapheme before the cursor (Insert-mode Backspace).
    pub(super) fn delete_before_cursor(&mut self) {
        if self.sel.head() == 0 {
            return;
        }
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head());
        let line_start = rope.line_to_char(line);
        let start = if self.sel.head() == line_start {
            // At the start of a line: delete the preceding newline (join lines).
            self.sel.head() - 1
        } else {
            motion::left(rope, self.sel.head())
        };
        let range = start..self.sel.head();
        if !self.edit_remove(range) {
            return;
        }
        self.sel.set_head(start);
        self.sel.set_anchor(self.sel.head());
        self.refresh_goal_column();
    }

    /// Delete the grapheme **after** the cursor (Insert-mode Delete).
    ///
    /// Backspace's mirror: it takes the character the cursor is sitting in
    /// front of and leaves the cursor where it is. At the end of a line it
    /// takes the newline, joining the line below — which is what Backspace
    /// does at the start of one.
    pub(super) fn delete_at_cursor(&mut self) {
        let rope = self.current_buffer().rope();
        if self.sel.head() >= rope.len_chars() {
            return;
        }
        let line = rope.char_to_line(self.sel.head());
        let line_end = rope.line_to_char(line) + rope.line(line).len_chars();
        let end = match self.sel.head() + 1 >= line_end {
            // At the end of the line: the newline itself.
            true => self.sel.head() + 1,
            false => motion::right(rope, self.sel.head()),
        };
        let end = end.min(rope.len_chars());
        if end <= self.sel.head() {
            return;
        }
        if !self.edit_remove(self.sel.head()..end) {
            return;
        }
        self.sel.set_anchor(self.sel.head());
        self.refresh_goal_column();
    }

    /// Add a buffer and make it active.
    ///
    /// If the only open buffer is the pristine, empty scratch buffer that
    /// [`Editor::new`] starts with, it is *replaced* rather than stacked on top
    /// of, so `yumete file` results in exactly one buffer.
    pub(super) fn add_buffer(&mut self, buffer: Buffer) {
        self.add_buffer_kept(buffer, true)
    }

    /// [`Self::add_buffer`], saying whether the pristine scratch buffer may
    /// be replaced. A blank window must not replace it: the window it was
    /// split from is still showing it.
    pub(super) fn add_buffer_kept(&mut self, mut buffer: Buffer, replace_pristine: bool) {
        if let Some(dir) = &self.drafts_dir {
            buffer.keep_copies_in(dir);
        }
        // Remember where the buffer being left had its cursor, so coming back
        // to it returns to the same place.
        let at = self.sel.head();
        self.buffers[self.current].save_cursor(at);
        // **剛纔看的是哪一份**（`ga`）。開一份新的也算換過，所以這裏和
        // [`Editor::show_buffer`] 都要記——Warning: 那一支只收「已經開着的」，開新檔走的是
        // 這裏，兩條路都記上 `ga` 纔一直有答案。
        let leaving = self.current_buffer().id();
        // A preview is no empty scratch to be taken over.
        let pristine = replace_pristine
            && self.buffers.len() == 1
            && self.buffers[0].path().is_none()
            && !self.buffers[0].is_preview()
            && self.buffers[0].char_count() == 0;
        if !pristine && !self.walking_jumps {
            self.note_where_we_came_from();
        }
        if pristine {
            // 被頂掉的那一份不存在了，回不去。
            self.buffers[0] = buffer;
            self.current = 0;
            self.last_file = None;
        } else {
            self.buffers.push(buffer);
            self.current = self.buffers.len() - 1;
            self.last_file = Some(leaving);
        }
        self.hand_marks_to(self.current);
        self.just_switched = !pristine;
        // What this file held when the session first saw it, so that a day
        // whose row is opened at four in the afternoon counts from the morning
        // (Feature #244). Asked once per path: reopening a file that is already
        // in the map is the same session still writing it.
        let opened = self.buffers[self.current].path().map(Path::to_path_buf);
        // **大過這個就不記起點**：數漢字是整份的，而這個數的用處是
        // 「今天寫了多少」——語料檔不是稿子。沒有這一格，進度那一支回落到「現在這
        // 個數」，也就是當天零字，正是想要的。量過：3.91 GB 的檔上這一句 3.2 秒。
        let small_enough = self.buffers[self.current].rope().len_bytes() <= BIGGEST_TO_LOG;
        if let Some(path) = opened.filter(|_| small_enough) {
            if !self.opened_with.contains_key(&path) {
                let han = self.units_in_rope(self.buffers[self.current].rope());
                self.opened_with.insert(path, han);
            }
        }
        // A freshly focused buffer starts at the top in Normal mode. The
        // segmentation cache is keyed by line number, and these are the lines
        // of a different document now.
        self.segment_memo.forget();
        self.sel.set_head(0);
        // Whether *this* buffer is a grid is asked again, the way `show_buffer`
        // asks it. Without this, `:table` and then `:!wc -l` would leave the
        // shell output being edited as a table: `o` would open `|  |  |` in it
        // and `:s` would be guarded against a table that is in another file.
        self.leave_table_quietly();
        self.md_cache.borrow_mut().take();
        self.md_tables.borrow_mut().take();
        self.table_on_open();
        self.sel.set_anchor(0);
        self.sel.set_goal(None);
        self.mode = Mode::Normal;
        self.extend = false;
        self.pending = Pending::None;
        // A half-answered `:s …c` belonged to the buffer being left; what it
        // already wrote stands, and the questions it had left do not follow
        // the writer into another file.
        self.confirming = None;
        self.operator_count = None;
        // A half-typed table command belonged to the buffer that is being left
        // — `t1a` and then `:e other.md` must not leave a column named for the
        // next file's table. From the keyboard the key that opens a buffer has
        // already cleared these; a command line and a restored session have
        // not.
        self.sequence = None;
        self.sort_keys.clear();
        // 問服務器的那幾句記的是字元下標，換了文檔就不算了——見
        // [`Editor::forget_what_was_asked`]，換檔那一條路也叫它。
        self.forget_what_was_asked();
    }
    /// Comment the selected lines out, or bring them back (#409).
    ///
    /// **Whole lines, always.** A comment that begins in the middle of a line
    /// and ends in the middle of another is a thing nobody can read back, and
    /// a line comment has nowhere else to go. So the selection is widened to
    /// the lines it touches before anything is written, and the selection that
    /// comes back covers the same lines.
    pub(super) fn toggle_comment(&mut self, key: CommentKey) {
        if self.refuse_readonly() {
            return;
        }
        // A fenced block in Markdown is commented in its own language.
        let syntax = match self.fence_language_here() {
            Some(language) => crate::syntax::Syntax::Code(language),
            None => self.syntax(),
        };
        let crate::comment::Marks { line, block } = crate::comment::marks(syntax);
        if line.is_none() && block.is_none() {
            // **Said, not silently skipped.** A key that writes nothing and
            // says nothing is the bug this project has fixed most often.
            self.status = say!("comment.none");
            return;
        }
        let rope = self.current_buffer().rope().clone();
        let whole = self.comment_whole_lines(&rope);
        let each_line = |spans: &[(usize, usize, bool)]| comment_each_line(&rope, spans);
        let text_of = |spans: &[(usize, usize, bool)]| -> Vec<String> {
            spans
                .iter()
                .map(|&(a, b, _)| rope.slice(a..b).to_string())
                .collect()
        };
        let wrapped_all = |spans: &[(usize, usize, bool)], (open, close): (&str, &str)| {
            let texts = text_of(spans);
            texts.iter().any(|t| !t.trim().is_empty())
                && texts.iter().all(|t| {
                    t.trim().is_empty() || crate::comment::wrapped(t, open, close).is_some()
                })
        };
        match key {
            CommentKey::Block => {
                let Some(marks) = block else {
                    return self.comment_lines(&whole, line.unwrap_or_default());
                };
                let spans = self.comment_selections(&rope);
                if wrapped_all(&spans, marks) {
                    return self.rewrite_comment_spans(
                        &spans,
                        &crate::comment::toggle_spans(&text_of(&spans), marks.0, marks.1),
                        None,
                    );
                }
                // **Whole lines in prose: one pair on lines of their own**
                // (`[editor] block_comment_lines`).
                let prose = matches!(
                    syntax,
                    crate::syntax::Syntax::Markdown
                        | crate::syntax::Syntax::Typst
                        | crate::syntax::Syntax::Code(crate::code::Language::Html)
                );
                let lines_only = spans.iter().all(|&(a, b, _)| {
                    a == rope.line_to_char(rope.char_to_line(a))
                        && (b == rope.len_chars() || b == rope.line_to_char(rope.char_to_line(b)))
                });
                let several = spans
                    .iter()
                    .any(|&(a, b, _)| rope.slice(a..b).to_string().trim_end().contains('\n'));
                if prose && lines_only && several && self.block_comment_lines {
                    let texts = text_of(&whole);
                    if crate::comment::would_nest(&texts, marks.0, marks.1) {
                        self.status = say!("comment.would-nest");
                        return;
                    }
                    let ending = self.current_buffer().ending().to_string();
                    let rebuilt: Vec<String> = texts
                        .iter()
                        .map(|t| crate::comment::stand_off(t, marks.0, marks.1, &ending))
                        .collect();
                    return self.rewrite_comment_spans(&whole, &rebuilt, None);
                }
                let texts = text_of(&spans);
                if crate::comment::would_nest(&texts, marks.0, marks.1) {
                    self.status = say!("comment.would-nest");
                    return;
                }
                self.rewrite_comment_spans(
                    &spans,
                    &crate::comment::toggle_spans(&texts, marks.0, marks.1),
                    None,
                )
            }
            CommentKey::Lines => match (line, block) {
                (Some(mark), _) => self.comment_lines(&whole, mark),
                (None, Some(marks)) => {
                    self.comment_each_line_in_blocks(&whole, &each_line(&whole), marks)
                }
                (None, None) => {}
            },
            CommentKey::Toggle => {
                if let Some(marks) = block {
                    let lines = each_line(&whole);
                    // A block comment on each line, or round the selection,
                    // comes off first (helix's `toggle_comments`).
                    if wrapped_all(&lines, marks) {
                        return self.comment_each_line_in_blocks(&whole, &lines, marks);
                    }
                    let spans = self.comment_selections(&rope);
                    if wrapped_all(&spans, marks) {
                        return self.rewrite_comment_spans(
                            &spans,
                            &crate::comment::toggle_spans(&text_of(&spans), marks.0, marks.1),
                            None,
                        );
                    }
                    if line.is_none() {
                        return self.comment_each_line_in_blocks(&whole, &lines, marks);
                    }
                }
                if let Some(mark) = line {
                    self.comment_lines(&whole, mark);
                }
            }
        }
    }

    /// Every selection's whole lines, merged where they share one, each
    /// marked when it holds the primary.
    fn comment_whole_lines(&self, rope: &ropey::Rope) -> Vec<(usize, usize, bool)> {
        let primary = self.sel.primary();
        let mut spans: Vec<(usize, usize, bool)> = self
            .sel
            .iter()
            .map(|one| {
                let (from, to) = self.drawn(*one);
                let (start, end) = lines_of(rope, from, to);
                (start, end, *one == primary)
            })
            .collect();
        merge_spans(&mut spans);
        spans
    }

    /// The selections themselves, as drawn, merged where they meet.
    fn comment_selections(&self, _rope: &ropey::Rope) -> Vec<(usize, usize, bool)> {
        let primary = self.sel.primary();
        let mut spans: Vec<(usize, usize, bool)> = self
            .sel
            .iter()
            .map(|one| {
                let (from, to) = self.drawn(*one);
                (from, to, *one == primary)
            })
            .collect();
        merge_spans(&mut spans);
        spans
    }

    /// Line comments on these runs of lines, decided together.
    fn comment_lines(&mut self, whole: &[(usize, usize, bool)], mark: &str) {
        if mark.is_empty() {
            return;
        }
        let rope = self.current_buffer().rope().clone();
        let texts: Vec<String> = whole
            .iter()
            .map(|&(a, b, _)| rope.slice(a..b).to_string())
            .collect();
        // Splitting on `\n` leaves each piece carrying its own `\r`, so a
        // CRLF file comes back out of this one unchanged.
        let pieces: Vec<Vec<&str>> = texts.iter().map(|t| t.split('\n').collect()).collect();
        let every: Vec<&str> = pieces.iter().flatten().copied().collect();
        let mut toggled = crate::comment::toggle_line(&every, mark).into_iter();
        let rebuilt: Vec<String> = pieces
            .iter()
            .map(|lines| {
                toggled
                    .by_ref()
                    .take(lines.len())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect();
        self.rewrite_comment_spans(whole, &rebuilt, None);
    }

    /// A block comment on each line of these runs, or off each (helix's way
    /// in a format with only a block form); the runs stay selected.
    fn comment_each_line_in_blocks(
        &mut self,
        whole: &[(usize, usize, bool)],
        lines: &[(usize, usize, bool)],
        (open, close): (&str, &str),
    ) {
        let rope = self.current_buffer().rope().clone();
        let texts: Vec<String> = lines
            .iter()
            .map(|&(a, b, _)| rope.slice(a..b).to_string())
            .collect();
        let all = texts
            .iter()
            .all(|t| t.trim().is_empty() || crate::comment::wrapped(t, open, close).is_some());
        if !all && crate::comment::would_nest(&texts, open, close) {
            self.status = say!("comment.would-nest");
            return;
        }
        let rebuilt = crate::comment::toggle_spans(&texts, open, close);
        self.rewrite_comment_spans(lines, &rebuilt, Some(whole));
    }

    /// **Write the rebuilt spans in one undo step**, from the last up so the
    /// earlier starts still hold, then select what was rewritten: each span,
    /// or each of `groups` (the runs of lines the spans were cut from), so
    /// the key pressed twice undoes itself.
    fn rewrite_comment_spans(
        &mut self,
        spans: &[(usize, usize, bool)],
        rebuilt: &[String],
        groups: Option<&[(usize, usize, bool)]>,
    ) {
        let rope = self.current_buffer().rope().clone();
        let texts: Vec<String> = spans
            .iter()
            .map(|&(a, b, _)| rope.slice(a..b).to_string())
            .collect();
        if rebuilt == texts {
            return;
        }
        self.snapshot();
        let grouping = self.current_buffer_mut().begin_undo_group();
        for (&(start, end, _), text) in spans.iter().zip(rebuilt).rev() {
            if !self.overwrite(start, end, text) {
                self.current_buffer_mut().end_undo_group(grouping);
                return;
            }
        }
        self.current_buffer_mut().end_undo_group(grouping);
        // Where an old place is now: moved by every span wholly before it
        // (a start), or by every span that begins before it (an end).
        let grown: Vec<(usize, usize, isize)> = spans
            .iter()
            .zip(rebuilt)
            .map(|(&(a, b, _), text)| (a, b, text.chars().count() as isize - (b - a) as isize))
            .collect();
        let place = |at: usize, closing: bool| -> usize {
            let moved: isize = grown
                .iter()
                .filter(|&&(a, b, _)| if closing { a < at } else { b <= at })
                .map(|&(_, _, by)| by)
                .sum();
            (at as isize + moved).max(0) as usize
        };
        let targets = groups.unwrap_or(spans);
        let mut ranges = Vec::with_capacity(targets.len());
        let mut which = 0;
        for (nth, &(start, end, main)) in targets.iter().enumerate() {
            let (from, to) = (place(start, false), place(end, true));
            let head = crate::motion::prev_grapheme(self.current_buffer().rope(), to).max(from);
            ranges.push(crate::selection::Range::new(from, head));
            if main {
                which = nth;
            }
        }
        self.sel.rebuild(ranges, which);
        self.refresh_goal_column();
    }
}

/// The whole lines `from..to` touches, as `(start, end)` without the last
/// line's break.
///
/// **The last line the selection covers, not the one after it.** A selection
/// made with `x` ends on the *start* of the following line, so `line_end`
/// there would reach past the last line's break: the break would go inside the
/// comment (a blank line before the closing mark) and the file would lose its
/// final newline.
/// Which comment key was pressed (helix's three).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommentKey {
    /// `toggle_comments`: `C-c`, `Space c`.
    Toggle,
    /// `toggle_line_comments`: `Space A-c`.
    Lines,
    /// `toggle_block_comments`: `Space C`.
    Block,
}

/// Spans sorted and merged where they meet, keeping which held the primary.
fn merge_spans(spans: &mut Vec<(usize, usize, bool)>) {
    spans.sort();
    let mut merged: Vec<(usize, usize, bool)> = Vec::new();
    for &(start, end, main) in spans.iter() {
        match merged.last_mut() {
            Some(last) if start <= last.1 => {
                last.1 = last.1.max(end);
                last.2 |= main;
            }
            _ => merged.push((start, end, main)),
        }
    }
    *spans = merged;
}

/// Each line of these runs, without its line break.
fn comment_each_line(
    rope: &ropey::Rope,
    runs: &[(usize, usize, bool)],
) -> Vec<(usize, usize, bool)> {
    let mut out = Vec::new();
    for &(start, end, main) in runs {
        let (first, last) = (
            rope.char_to_line(start),
            rope.char_to_line(end.saturating_sub(1).max(start)),
        );
        for line in first..=last {
            let from = rope.line_to_char(line);
            let text = rope.line(line).to_string();
            let body = text.trim_end_matches(['\n', '\r']).chars().count();
            if from >= end {
                break;
            }
            out.push((from, from + body, main));
        }
    }
    out
}

fn lines_of(rope: &ropey::Rope, from: usize, to: usize) -> (usize, usize) {
    let start = crate::motion::line_start(rope, from.min(rope.len_chars()));
    let to = to.min(rope.len_chars());
    let to = match to > start && crate::motion::line_start(rope, to) == to {
        true => to - 1,
        false => to,
    };
    (start, crate::motion::line_end(rope, to))
}

/// **把一截擺進第 `nth` 格**，短了就先補空格子（`store` 的兩條路共用）。
///
/// Warning: **不許 `push`。** 逐段編輯是**從後往前**跑的，所以到手的次序和格子的次序
/// 正好相反；`nth` 是文檔次序，照它落座纔對得上貼回去那一下。
fn keep_one_piece(parts: &mut Vec<String>, nth: usize, text: String) {
    if parts.len() <= nth {
        parts.resize(nth + 1, String::new());
    }
    parts[nth] = text;
}
