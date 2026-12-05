//! **The Windows keys of Insert mode**: the flavour's `windows_keys`,
//! the set vim ships as `mswin.vim`, in Insert mode alone.
//!
//! - `C-s` saves; `C-z` and `C-y` step the typing back and on a point at a
//!   time ([`Editor::step_the_typing`]), where a point is a sentence;
//!   `C-v` pastes the system clipboard at the caret.
//! - Shift with an arrow, Home or End selects: the caret moves as the key
//!   without Shift moves it and the other end stays. `C-a` selects
//!   everything. A drag of the mouse in Insert mode selects the same way.
//! - Over that selection, typing, a paste and an input method's commit
//!   replace it, `Backspace` and `Delete` delete it, `C-c` copies it and
//!   `C-x` cuts it. Any other key ends the selection and does what it
//!   always does, as vim's `keymodel=stopsel`.
//!
//! It comes after the reader's own `[keys.insert]` and before Insert mode's
//! keymap. Normal mode's keys are not touched.

use super::*;
use crate::input::Key;
use yumete_cjk::FlavorItem;

impl Editor {
    /// Whether the Windows keys are read here: Insert mode with the item
    /// on, no key waited for, one caret.
    fn windows_keys_here(&self) -> bool {
        self.mode == Mode::Insert
            && self.flavor_on(FlavorItem::WindowsKeys)
            && self.pending == Pending::None
            && !self.sel.is_plural()
    }

    /// **Whether Shift with an arrow, Home or End is a key of its own
    /// here.** Everywhere else a front end sends the key without Shift, as
    /// it always did, and [`Editor::on_key`] reads one that arrives anyway
    /// (a macro, a binding) as that.
    pub fn selects_with_shift(&self) -> bool {
        self.windows_keys_here()
    }

    /// The selection the Windows keys made, as a range, when one stands.
    pub(super) fn windows_selection(&self) -> Option<(usize, usize)> {
        let (anchor, head) = (self.sel.anchor(), self.sel.head());
        (self.mode == Mode::Insert && self.windows_selecting && anchor != head)
            .then(|| (anchor.min(head), anchor.max(head)))
    }

    /// End the selection where the caret is.
    fn drop_the_windows_selection(&mut self) {
        self.windows_selecting = false;
        let head = self.sel.head();
        self.sel.set_anchor(head);
    }

    /// **Delete the selection the Windows keys made**, before text goes in
    /// its place: called by everything that types in Insert mode. `false`
    /// when a cell refused, and then nothing is to be typed.
    pub(super) fn replace_the_windows_selection(&mut self) -> bool {
        let Some((from, to)) = self.windows_selection() else {
            return true;
        };
        self.windows_selecting = false;
        if !self.edit_remove(from..to) {
            self.drop_the_windows_selection();
            return false;
        }
        self.set_cursor(from);
        true
    }

    /// The selection on the system clipboard and in the unnamed register.
    fn copy_the_windows_selection(&mut self) {
        let Some((from, to)) = self.windows_selection() else {
            return;
        };
        let text = self.current_buffer().rope().slice(from..to).to_string();
        let n = text.chars().count();
        self.store(text.clone());
        self.clipboard_request = Some(text);
        self.status = say!("edit.copied-to-clipboard", n);
    }

    /// Move the caret as `plain` moves it in Insert mode, the other end of
    /// the selection staying where it is, or where the caret was when no
    /// selection stood.
    fn select_by(&mut self, plain: Key) {
        let anchor = match self.windows_selection() {
            Some(_) => self.sel.anchor(),
            None => self.sel.head(),
        };
        self.windows_selecting = false;
        self.insert_typed(plain);
        if self.mode != Mode::Insert {
            return;
        }
        let len = self.current_buffer().rope().len_chars();
        self.insert_keeps_tail = false;
        self.keep_anchor_while_inserting = false;
        self.sel.set_anchor(anchor.min(len));
        self.windows_selecting = true;
    }

    /// **A drag of the mouse in Insert mode selects as Shift and an arrow
    /// do**, with the item on: what is typed next replaces it.
    pub(super) fn a_drag_selects_as_windows_does(&mut self) {
        if self.mode == Mode::Insert
            && self.flavor_on(FlavorItem::WindowsKeys)
            && !self.sel.is_plural()
        {
            self.insert_keeps_tail = false;
            self.keep_anchor_while_inserting = false;
            self.windows_selecting = true;
        }
    }

    /// **One key through the Windows keys**: `true` when they took it.
    /// `false` leaves it to Insert mode's keymap, the selection already
    /// deleted for a key that types and ended for any other.
    pub(super) fn windows_key(&mut self, key: Key) -> bool {
        if !self.windows_keys_here() {
            return false;
        }
        if let Some(plain) = key.unshifted() {
            self.select_by(plain);
            return true;
        }
        let selected = self.windows_selection().is_some();
        match key {
            Key::Ctrl('s') => self.run_bound_command("write-if-changed"),
            Key::Ctrl('z') | Key::Ctrl('y') => {
                self.drop_the_windows_selection();
                self.step_the_typing(key == Key::Ctrl('z'));
            }
            Key::Ctrl('v') => self.clipboard_read = Some(crate::editor::Pasting::Typed),
            Key::Ctrl('a') => {
                let len = self.current_buffer().rope().len_chars();
                self.insert_keeps_tail = false;
                self.keep_anchor_while_inserting = false;
                self.sel.set_anchor(0);
                self.sel.set_head(len);
                self.refresh_goal_column();
                self.windows_selecting = true;
            }
            Key::Ctrl('c') if selected => self.copy_the_windows_selection(),
            Key::Ctrl('x') if selected => {
                self.copy_the_windows_selection();
                self.replace_the_windows_selection();
            }
            Key::Backspace | Key::Delete if selected => {
                self.replace_the_windows_selection();
            }
            // A key that types replaces the selection with what it types.
            Key::Char(_) | Key::Enter | Key::Tab if selected => {
                return !self.replace_the_windows_selection()
            }
            _ => {
                if selected {
                    self.drop_the_windows_selection();
                }
                self.windows_selecting = false;
                return false;
            }
        }
        true
    }
}
