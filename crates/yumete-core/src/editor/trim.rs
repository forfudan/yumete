//! **Trailing blanks taken off**: `:trim`, and a save the writer types
//! under an `.editorconfig` that says `trim_trailing_whitespace = true`.
//!
//! Only a typed save trims. A recovery copy, the session file, an export
//! and every other write the editor makes by itself write the text as it
//! stands, so nothing changes under a writer who did not ask.

use super::*;

/// What a trim did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trimmed {
    /// So many lines lost their trailing blanks.
    Lines(usize),
    /// None had any to lose.
    Nothing,
    /// The buffer is locked, or a table row would gain or lose a cell.
    Refused,
}

impl Editor {
    /// **Take the trailing blanks off the current buffer**, by the
    /// Markdown rule when `markdown` says so ([`crate::whitespace::trailing`]),
    /// as one step `u` takes back. Nothing to take is no edit at all, so the
    /// buffer is not marked changed.
    ///
    /// `shown` says the buffer is the one the cursor is in: its selections
    /// move with the cut, else the place it was left at does.
    pub(super) fn trim_trailing(&mut self, markdown: bool, shown: bool) -> Trimmed {
        let rope = self.current_buffer().rope();
        let cuts = crate::whitespace::trailing(rope, markdown);
        let (Some(first), Some(last)) = (cuts.first(), cuts.last()) else {
            return Trimmed::Nothing;
        };
        if self.current_buffer().is_readonly() {
            return Trimmed::Refused;
        }
        // One rewrite from the first line cut to the last cut's end, so the
        // lines between move as lines and the change is one stretch.
        let start = rope.line_to_char(rope.char_to_line(first.start));
        let end = last.end;
        let mut piece = String::new();
        let mut at = start;
        for cut in &cuts {
            piece.extend(rope.slice(at..cut.start).chars());
            at = cut.end;
        }
        if self.grid_shape_here().is_some() {
            let mut rebuilt: String = rope.slice(..start).chars().collect();
            rebuilt.push_str(&piece);
            rebuilt.extend(rope.slice(end..).chars());
            if self.substitution_breaks_the_grid(&rebuilt).is_some() {
                return Trimmed::Refused;
            }
        }
        // A place in what was cut lands where the cut began.
        let carry = |place: usize| -> usize {
            let mut gone = 0;
            for cut in &cuts {
                if cut.end <= place {
                    gone += cut.end - cut.start;
                } else if cut.start < place {
                    return cut.start - gone;
                } else {
                    break;
                }
            }
            place - gone
        };
        match shown {
            true => self.snapshot(),
            false => {
                let at = self.current_buffer().saved_cursor();
                self.current_buffer_mut().snapshot(at);
            }
        }
        let done = self.without_cell_guard(|e| e.current_buffer_mut().rewrite(start..end, &piece));
        if done.is_err() {
            return Trimmed::Refused;
        }
        match shown {
            true => {
                self.sel.map(|mut one| {
                    one.anchor = carry(one.anchor);
                    one.head = carry(one.head);
                    one
                });
                self.clamp_cursor();
            }
            false => {
                let at = carry(self.current_buffer().saved_cursor());
                self.current_buffer_mut().save_cursor(at);
            }
        }
        Trimmed::Lines(cuts.len())
    }

    /// **Trim before a save the writer typed**, when the `.editorconfig`
    /// files over `target` say `trim_trailing_whitespace = true`: the
    /// current buffer's own when there is no `target`, else those of the
    /// name it is being saved under, with the markup that name gives it.
    pub(super) fn trim_for_save(&mut self, target: Option<&std::path::Path>, shown: bool) {
        let (said, syntax) = match target {
            None => (
                self.current_buffer().editorconfig().trim_trailing,
                self.current_buffer().syntax(),
            ),
            Some(path) => (
                self.editorconfig_of(path).trim_trailing,
                self.current_buffer().syntax_as(path),
            ),
        };
        if said == Some(true) {
            self.trim_trailing(syntax == crate::syntax::Syntax::Markdown, shown);
        }
    }

    /// **`:trim`**: the current buffer, now, whatever EditorConfig says.
    pub(super) fn trim_command(&mut self) {
        if self.refuse_readonly() {
            return;
        }
        let markdown = self.current_buffer().syntax() == crate::syntax::Syntax::Markdown;
        self.status = match self.trim_trailing(markdown, true) {
            Trimmed::Lines(n) => say!("trim.done", n),
            Trimmed::Nothing => say!("trim.nothing"),
            Trimmed::Refused => say!("trim.breaks-grid"),
        };
    }
}
