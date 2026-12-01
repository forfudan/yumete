//! **The colours a program wrote into its output** (`ye --pager`).
//!
//! `git log --color`, `ls --color` and `man` mark their text with SGR escape
//! sequences and backspace overstrikes. The pager takes those out of the
//! text and keeps what they said as runs over the characters of each line;
//! the front end draws them over the page's own colours. Only what is set is
//! kept: a run with no colour leaves the theme's ink and paper alone.

/// A colour named by the input: one of the terminal's 256 palette entries
/// (0–15 are its sixteen own, which the reader's theme decides), or an exact
/// one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shade {
    Palette(u8),
    Rgb(u8, u8, u8),
}

/// How a run of characters is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ink {
    pub fg: Option<Shade>,
    pub bg: Option<Shade>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    /// Ink and paper swapped.
    pub reverse: bool,
}

impl Ink {
    /// Nothing set: the page's own colours.
    pub fn is_plain(&self) -> bool {
        *self == Ink::default()
    }
}

/// `ink` over the characters `start..end` of a line (char indices).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InkRun {
    pub start: usize,
    pub end: usize,
    pub ink: Ink,
}

/// The runs of a text, by line: only lines with a run are listed, in order,
/// so a long input written in no colour costs nothing.
pub type InkLines = Vec<(usize, Vec<InkRun>)>;

/// **The runs held for one buffer**, valid for the revision they were laid
/// on. An edit moves the text under them, so they are not carried through
/// edits: a buffer whose revision has moved on draws without them.
#[derive(Debug, Clone, Default)]
pub struct HeldInk {
    pub revision: u64,
    pub lines: InkLines,
}

impl HeldInk {
    /// The runs of `line`, or none.
    pub fn on_line(&self, line: usize) -> &[InkRun] {
        match self.lines.binary_search_by_key(&line, |(at, _)| *at) {
            Ok(i) => &self.lines[i].1,
            Err(_) => &[],
        }
    }

    /// Add `more`, which comes after what is held. A line already held (the
    /// one an earlier piece ended in the middle of) takes the new runs after
    /// its own.
    pub fn extend(&mut self, more: InkLines) {
        for (line, runs) in more {
            match self.lines.last_mut() {
                Some((last, held)) if *last == line => held.extend(runs),
                _ => self.lines.push((line, runs)),
            }
        }
    }
}
