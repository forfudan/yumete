//! **Insert mode's keys, each a named command** (step 6 of the keymap plan; helix's `insert` keymap, `keymap/default.rs`).
//!
//! [`INSERT_KEYS`] says which command each key runs; a key it does not name
//! types itself. Before it come the layers that depend on where the caret
//! is (a completion list open, a table cell, a vertical page), as Normal
//! mode's table and vertical layers come before its keymap, and before
//! those the reader's own `[keys.insert]` ([`Editor::insert_binding`]).
//!
//! A command shared with Normal mode (`normal_mode`, `delete_char_backward`,
//! `move_char_left`) is one command, as in helix, and does in Insert mode
//! what its key always did there.

use super::normal::NormalCommand;
use super::*;
use crate::input::Key;
use crate::motion;
use yumete_cjk::actions::NormalCmd;
use yumete_cjk::FlavorItem;

/// Where an Insert-mode key holds.
type InsertWhen = Option<fn(&Editor) -> bool>;

/// Insert mode's default keymap: a key, the command it runs, and where it
/// holds (the vim preset's `C-o`, a flavour item's keys).
pub(super) const INSERT_KEYS: &[(Key, NormalCmd, InsertWhen)] = &[
    (Key::Esc, NormalCmd::NormalMode, None),
    (Key::Enter, NormalCmd::InsertNewline, None),
    (Key::Ctrl('j'), NormalCmd::InsertNewline, None),
    (Key::Backspace, NormalCmd::DeleteCharBackward, None),
    (Key::Ctrl('h'), NormalCmd::DeleteCharBackward, None),
    (Key::Delete, NormalCmd::DeleteCharForward, None),
    // vim's Insert `C-t` and `C-d` put an indent on the line and take one
    // off; helix's `C-d` deletes forward.
    (
        Key::Ctrl('t'),
        NormalCmd::VimInsertIndent,
        Some(|e| e.vim_keymap()),
    ),
    (
        Key::Ctrl('d'),
        NormalCmd::VimInsertUnindent,
        Some(|e| e.vim_keymap()),
    ),
    (Key::Ctrl('d'), NormalCmd::DeleteCharForward, None),
    (
        Key::Alt('d'),
        NormalCmd::DeleteWordForward,
        Some(|e| e.flavor_on(FlavorItem::HelixKeysUnderVim)),
    ),
    (Key::Ctrl('w'), NormalCmd::DeleteWordBackward, None),
    (
        Key::Ctrl('u'),
        NormalCmd::VimKillToLineStart,
        Some(|e| e.vim_keymap()),
    ),
    (
        Key::Ctrl('k'),
        NormalCmd::VimKillToLineEnd,
        Some(|e| e.vim_keymap() && e.flavor_on(FlavorItem::HelixKeysUnderVim)),
    ),
    (Key::Ctrl('u'), NormalCmd::KillToLineStart, None),
    (
        Key::Ctrl('k'),
        NormalCmd::KillToLineEnd,
        Some(|e| !e.vim_keymap()),
    ),
    (Key::Ctrl('r'), NormalCmd::InsertRegister, None),
    (
        Key::Ctrl('o'),
        NormalCmd::RunOneNormalCommand,
        Some(|e| e.vim_keymap()),
    ),
    (Key::Left, NormalCmd::MoveCharLeft, None),
    (Key::Right, NormalCmd::MoveCharRight, None),
    (Key::Up, NormalCmd::MoveVisualLineUp, None),
    (Key::Down, NormalCmd::MoveVisualLineDown, None),
    (Key::PageUp, NormalCmd::PageUp, None),
    (Key::PageDown, NormalCmd::PageDown, None),
    (Key::Home, NormalCmd::GotoLineStart, None),
    // vim's `C-a`, where the flavour leaves the key free.
    (
        Key::Ctrl('a'),
        NormalCmd::InsertLastInserted,
        Some(|e| e.vim_keymap() && !e.flavor_on(FlavorItem::InsertExtras)),
    ),
    (
        Key::Ctrl('a'),
        NormalCmd::GotoLineStart,
        Some(|e| e.flavor_on(FlavorItem::InsertExtras)),
    ),
    (Key::End, NormalCmd::GotoLineEndNewline, None),
    // vim's `C-y` `C-e`: the character above or below the cursor, typed.
    (
        Key::Ctrl('y'),
        NormalCmd::InsertCharAbove,
        Some(|e| e.vim_keymap()),
    ),
    (
        Key::Ctrl('e'),
        NormalCmd::InsertCharBelow,
        Some(|e| e.vim_keymap()),
    ),
    (
        Key::Ctrl('e'),
        NormalCmd::GotoLineEndNewline,
        Some(|e| e.flavor_on(FlavorItem::InsertExtras)),
    ),
    // vim's `C-g u` (helix's `C-s`, which a terminal takes for XOFF).
    (
        Key::Ctrl('g'),
        NormalCmd::CommitUndoCheckpoint,
        Some(|e| e.vim_keymap() || e.flavor_on(FlavorItem::InsertExtras)),
    ),
    // vim's `i_CTRL-C` leaves Insert; under helix it is the flavour's.
    (
        Key::Ctrl('c'),
        NormalCmd::NormalMode,
        Some(|e| e.vim_keymap() || e.flavor_on(FlavorItem::InsertCtrlC)),
    ),
    (Key::Tab, NormalCmd::InsertTab, None),
    (
        Key::BackTab,
        NormalCmd::InsertOtherTab,
        Some(|e| e.flavor_on(FlavorItem::ShiftTabOtherIndent)),
    ),
    (Key::BackTab, NormalCmd::InsertTab, None),
    // The signature float's overloads: helix's `A-n` `A-p` in its popup,
    // Neovim's `i_CTRL-S`, which asks when nothing is up. They do nothing
    // while the float is down or holds one. With the flavour's Windows keys
    // on, `C-s` saves: that layer comes before this table, as it does for
    // vim's `C-y`.
    (Key::Alt('n'), NormalCmd::SignatureNext, None),
    (Key::Alt('p'), NormalCmd::SignaturePrev, None),
    (Key::Ctrl('s'), NormalCmd::SignatureHelp, None),
];

/// **The commands only Insert mode's keys run.** Bound in Normal mode they
/// do the same thing there (`insert_newline` writes a line break).
pub(super) const INSERT_COMMANDS: &[NormalCommand] = &[
    (
        NormalCmd::InsertNewline,
        |e, _| e.insert_newline(),
        Key::Enter,
    ),
    (
        NormalCmd::DeleteCharForward,
        |e, _| e.delete_at_cursor(),
        Key::Delete,
    ),
    (
        NormalCmd::DeleteWordForward,
        |e, _| e.delete_word_after_cursor(),
        Key::Alt('d'),
    ),
    (
        NormalCmd::DeleteWordBackward,
        |e, _| e.delete_word_before_cursor(),
        Key::Ctrl('w'),
    ),
    (
        NormalCmd::KillToLineStart,
        |e, _| e.acting(false, |e| e.delete_to_line_start()),
        Key::Ctrl('u'),
    ),
    (
        NormalCmd::KillToLineEnd,
        |e, _| e.acting(false, |e| e.delete_to_line_end()),
        Key::Ctrl('k'),
    ),
    // vim's: `C-u` back to where this Insert began, `C-k` never the break.
    (
        NormalCmd::VimKillToLineStart,
        |e, _| e.acting(true, |e| e.delete_to_line_start()),
        Key::Ctrl('u'),
    ),
    (
        NormalCmd::VimKillToLineEnd,
        |e, _| e.acting(true, |e| e.delete_to_line_end()),
        Key::Ctrl('k'),
    ),
    (
        NormalCmd::InsertRegister,
        |e, _| e.pending = Pending::Register,
        Key::Ctrl('r'),
    ),
    // vim's `i_CTRL-O`: one Normal-mode command, then back. The Insert's
    // count goes, as vim's does: `3o` then `C-o` opens one line. The
    // Insert after it is a new one for `` `[ ``, which no longer starts over
    // where an earlier `C-u` or `C-w` stood. Pressed past a line's end, the
    // column it wants is at least one past the line's last character, where
    // Normal mode cannot stand: `j` then goes to that column of a longer
    // line, as vim's `curswant` does, and a column wanted further right
    // from an earlier `j` is kept.
    (
        NormalCmd::RunOneNormalCommand,
        |e, _| {
            // An autoindent nothing was typed after goes, as on `Esc` (vim).
            e.take_back_fresh_indent();
            e.lend_the_line_opened_past_the_end();
            e.insert_again = 0;
            let rope = e.current_buffer().rope();
            let head = e.sel.head().min(rope.len_chars());
            e.one_normal_eol =
                (head == motion::line_end(rope, head)).then(|| rope.char_to_line(head));
            if e.one_normal_eol.is_some() {
                let column = e.line_column(head);
                if e.sel.goal().is_none_or(|goal| goal < column) {
                    e.sel.set_goal(Some(column));
                }
            }
            e.insert_restart = None;
            e.one_normal_key = Some(Mode::Insert);
            e.mode = Mode::Normal;
        },
        Key::Ctrl('o'),
    ),
    (
        NormalCmd::GotoLineEndNewline,
        |e, _| {
            let pos = motion::line_end(e.current_buffer().rope(), e.sel.head());
            e.set_cursor(pos);
        },
        Key::End,
    ),
    (
        NormalCmd::CommitUndoCheckpoint,
        |e, _| {
            e.snapshot();
            e.pending = Pending::UndoBreak;
            e.set_status(say!("edit.undo-break"));
        },
        Key::Ctrl('g'),
    ),
    (
        NormalCmd::InsertCharAbove,
        |e, _| e.insert_char_from_line(false),
        Key::Ctrl('y'),
    ),
    (
        NormalCmd::InsertCharBelow,
        |e, _| e.insert_char_from_line(true),
        Key::Ctrl('e'),
    ),
    (
        NormalCmd::InsertLastInserted,
        |e, _| e.insert_last_inserted(),
        Key::Ctrl('a'),
    ),
    (
        NormalCmd::VimInsertIndent,
        |e, _| e.shift_line_in_insert(true),
        Key::Ctrl('t'),
    ),
    (
        NormalCmd::VimInsertUnindent,
        |e, _| e.shift_line_in_insert(false),
        Key::Ctrl('d'),
    ),
    (NormalCmd::InsertTab, |e, _| e.insert_indent(true), Key::Tab),
    (
        NormalCmd::InsertOtherTab,
        |e, _| e.insert_indent(false),
        Key::BackTab,
    ),
    (
        NormalCmd::SignatureNext,
        |e, _| {
            e.cycle_signature(true);
        },
        Key::Alt('n'),
    ),
    (
        NormalCmd::SignaturePrev,
        |e, _| {
            e.cycle_signature(false);
        },
        Key::Alt('p'),
    ),
    (
        NormalCmd::SignatureHelp,
        |e, _| e.signature_by_hand(),
        Key::Ctrl('s'),
    ),
    // Bound by nobody out of the box: `Tab` is the guess's once it stands.
    (
        NormalCmd::GhostTextAsk,
        |e, _| e.wish_for_a_ghost(),
        Key::Tab,
    ),
];

impl Editor {
    /// **vim's Insert `C-t` / `C-d`** (`:h i_CTRL-T`): the cursor line's
    /// indent one indent width more or less, rounded to a multiple of it
    /// (vim's `change_indent` with `shiftround` behaviour), written afresh as
    /// `>>` writes it. The cursor stays on its text; inside the indent it
    /// keeps its distance from the first non-blank, never going before the
    /// line's start.
    pub(super) fn shift_line_in_insert(&mut self, add: bool) {
        let rope = self.current_buffer().rope();
        let head = self.sel.head().min(rope.len_chars());
        let line = rope.char_to_line(head);
        let start = rope.line_to_char(line);
        let old: String = rope
            .line(line)
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let ts = self.tab_stop().max(1);
        let column_of = |text: &str| {
            text.chars().fold(0, |col, c| match c {
                '\t' => col + ts - col % ts,
                _ => col + 1,
            })
        };
        let cols = column_of(&old);
        let sw = self.shift_step(&old);
        let new_cols = match add {
            true => (cols / sw + 1) * sw,
            false if cols == 0 => return,
            false => (cols - 1) / sw * sw,
        };
        let new = self.indent_text_like(&old, new_cols);
        let (o, n) = (old.chars().count(), new.chars().count());
        let offset = head - start;
        let to = match offset >= o {
            true => start + offset - o + n,
            false => {
                let before: String = old.chars().take(offset).collect();
                let want = new_cols.saturating_sub(cols - column_of(&before));
                // The characters of the new indent that end at or before it.
                let mut column = 0;
                let taken = new
                    .chars()
                    .take_while(|&c| {
                        column += match c {
                            '\t' => ts - column % ts,
                            _ => 1,
                        };
                        column <= want
                    })
                    .count();
                start + taken
            }
        };
        if old != new && !self.overwrite(start, start + o, &new) {
            return;
        }
        self.sel = crate::selection::Selections::one(crate::selection::Range::at(to));
        self.refresh_goal_column();
    }

    /// **vim's Insert `C-y` / `C-e`**: the character in the line above (or
    /// below) at the cursor's screen column, typed here. A wide character
    /// covers two columns and is found from either.
    pub(super) fn insert_char_from_line(&mut self, below: bool) {
        let rope = self.current_buffer().rope();
        let head = self.sel.head().min(rope.len_chars());
        let line = rope.char_to_line(head);
        let start = rope.line_to_char(line);
        let column = yumete_cjk::str_width(&rope.slice(start..head).to_string());
        let target = match below {
            true => line + 1,
            false => match line.checked_sub(1) {
                Some(l) => l,
                None => return,
            },
        };
        if target > crate::motion::last_line(rope) {
            return;
        }
        let text: String = rope
            .line(target)
            .chars()
            .take_while(|c| *c != '\n' && *c != '\r')
            .collect();
        let mut at = 0usize;
        let found = text.chars().find(|c| {
            let w = yumete_cjk::str_width(&c.to_string()).max(1);
            let hit = column < at + w;
            at += w;
            hit
        });
        if let Some(c) = found {
            self.insert_str(&c.to_string());
        }
    }

    /// **The command `key` runs in Insert mode**, by the default keymap.
    pub(super) fn insert_command_for(&self, key: Key) -> Option<&'static str> {
        INSERT_KEYS
            .iter()
            .find(|(k, _, when)| *k == key && when.is_none_or(|holds| holds(self)))
            .map(|(_, name, _)| name.name())
    }

    /// **The reader's `[keys.insert]`, asked first**: `true`
    /// when it took the key. A key that begins a longer binding is held, as
    /// `j` of `jk` is, and typed after all when the next key does not finish
    /// one.
    pub(super) fn insert_binding(&mut self, key: Key) -> bool {
        if self.insert_aliases.is_empty() || self.expanding_alias {
            return false;
        }
        let typed = match key {
            Key::Char(c) => Some(c.to_string()),
            Key::Alt(c) => Some(format!("{}{c}", yumete_cjk::actions::ALT)),
            key => super::keys::typed_as(key).map(|c| c.to_string()),
        };
        let earlier = std::mem::take(&mut self.insert_held);
        let Some(typed) = typed else {
            self.type_held(&earlier);
            return false;
        };
        let held = format!("{earlier}{typed}");
        if self
            .insert_aliases
            .keys()
            .any(|k| k.len() > held.len() && k.starts_with(held.as_str()))
        {
            self.insert_held = held;
            return true;
        }
        if let Some(commands) = self.insert_aliases.get(&held).cloned() {
            self.run_binding(&commands, true);
            return true;
        }
        if earlier.is_empty() {
            return false;
        }
        // What was held is typed, and the key that did not finish it may
        // begin a binding of its own.
        self.type_held(&earlier);
        self.insert_binding(key)
    }

    /// Type keys a binding held and did not use, as if pressed then.
    fn type_held(&mut self, held: &str) {
        let mut chars = held.chars();
        while let Some(c) = chars.next() {
            let key = match c {
                yumete_cjk::actions::ALT => match chars.next() {
                    Some(next) => Key::Alt(next),
                    None => break,
                },
                c => super::keys::pressed(c),
            };
            self.insert_typed(key);
        }
    }

    /// Install Insert mode's lines (`[keys.insert]`).
    pub fn set_insert_aliases<C: crate::editor::BindingCommands>(
        &mut self,
        aliases: HashMap<String, C>,
    ) {
        self.user_insert = aliases
            .into_iter()
            .map(|(k, v)| (k, v.into_commands()))
            .collect();
        // Laid with the keymap's own Insert lines over them.
        self.lay_aliases();
    }
}
