//! **Folds**: ranges of lines a window shows as one row.
//!
//! Vim's keys and behaviour under the vim keymap; folds from Markdown and Typst
//! headings as a flavour item, all open at first; manual folds (`zf`)
//! alongside; one set per window, as vim keeps them; the session keeps
//! them.
//!
//! This is the bookkeeping half. A manual fold is stored as characters —
//! the start of its first line and the end of its last — so it moves with
//! every edit the way the `gi` stop does, and the buffer keeps the sets in
//! its undo points, so `u` brings back a fold an edit took away (vim does
//! not). A heading fold is not stored at all: the headings are read again,
//! and only which ones are closed is kept, by their text.

use std::collections::BTreeMap;

/// A manual fold: from the start of its first line to the end of its last
/// line (its line break, or the end of the text). Which lines those are is
/// asked of the rope each time, so an edit that moves a line break inside
/// the fold only changes how many lines it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fold {
    pub id: u64,
    pub from: usize,
    pub to: usize,
    pub closed: bool,
}

/// One window's folds in one buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoldSet {
    /// The folds made with `zf`, in no particular order; they nest when one
    /// holds another.
    pub manual: Vec<Fold>,
    /// The heading folds that are closed: where the heading's line starts,
    /// moved with every edit as a manual fold is, and its text. A heading
    /// is closed while its line starts there and still reads so, so typing
    /// another heading with the same text closes nothing, and one
    /// rewritten or deleted is open.
    pub closed_headings: Vec<(usize, String)>,
    /// vim's `zn` (and `zi`): every fold drawn open while set, and kept.
    pub disabled: bool,
    /// vim's 'foldlevel', once `zm` `zr` `zM` `zR` have set it: folds deeper
    /// than it are closed when `zx` `zX` put them back. Unset, every fold is
    /// open, as a file is when it opens.
    pub level: Option<usize>,
    /// The folds deleted with `zd` `zD` `zE`, so that `u` does not bring
    /// them back (vim's `u` leaves folds alone).
    pub deleted: Vec<u64>,
    next_id: u64,
}

/// Every window's folds in one buffer, by window.
pub type FoldMap = BTreeMap<u64, FoldSet>;

/// What an edit was, for moving folds through it: `taken` characters at
/// `at` were replaced by `put`, the text put in began or ended with a line
/// break, and `at` was the start of a line.
#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub at: usize,
    pub taken: usize,
    pub put: usize,
    pub starts_line: bool,
    pub put_starts_with_break: bool,
    pub put_ends_with_break: bool,
    /// The first line break at or after the end of what was taken, in the
    /// text as it was: where the line a join pulls up ends.
    pub break_after: Option<usize>,
}

impl FoldSet {
    /// A new manual fold over `from..=to` (characters as [`Fold`] has
    /// them), closed as `zf` leaves it. Answers its id.
    /// The id the next fold made will be over: every fold with a larger id
    /// was made after this set was copied.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn add(&mut self, from: usize, to: usize) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.manual.push(Fold {
            id,
            from,
            to,
            closed: true,
        });
        id
    }

    /// Move every manual fold through `change`, as vim moves its folds
    /// (measured in nvim): lines put in or taken out inside a
    /// fold grow or shrink it; whole lines put in at its first line's start
    /// (`O`) push it down; a line opened after its last line (`o`) stays
    /// outside; a fold whose lines are all taken goes.
    pub fn shift(&mut self, change: Change) {
        let Change {
            at,
            taken,
            put,
            starts_line,
            put_starts_with_break,
            put_ends_with_break,
            break_after,
        } = change;
        let end = at + taken;
        self.manual.retain_mut(|fold| {
            // The taking.
            let joined = fold.from > at && fold.from <= end && !starts_line && !put_ends_with_break;
            if let (true, Some(b)) = (joined && taken > 0, break_after.filter(|&b| b < fold.to)) {
                // A join pulled its first line up onto the line above
                // (`J`): that line is gone from the fold, which starts at the
                // next (as nvim does).
                fold.from = b + 1 - taken + put;
                fold.to = fold.to - taken + put;
                return true;
            }
            if taken > 0 {
                if end <= fold.from {
                    fold.from -= taken;
                    fold.to -= taken;
                } else if at == fold.to && starts_line && at > fold.from {
                    // Its last line was empty, so the fold ended where that
                    // line starts, and that line went: it ends at the line
                    // before.
                    fold.to = at - 1;
                } else if at >= fold.to {
                    // After its last line's text: a join onto its last line.
                } else if at <= fold.from && end > fold.to {
                    return false;
                } else {
                    if fold.from >= end {
                        fold.from -= taken;
                    } else if fold.from > at {
                        fold.from = at;
                    }
                    if fold.to >= end {
                        fold.to -= taken;
                    } else {
                        // Its last lines went: it ends at the line before.
                        fold.to = match starts_line && at > fold.from {
                            true => at - 1,
                            false => at,
                        };
                    }
                }
            }
            // The putting.
            if put > 0 {
                if at < fold.from
                    || (at == fold.from && starts_line && put_ends_with_break && taken == 0)
                {
                    fold.from += put;
                    fold.to += put;
                } else if at < fold.to || (at == fold.to && !put_starts_with_break) {
                    fold.to += put;
                }
            }
            fold.from <= fold.to
        });
        for (anchor, _) in &mut self.closed_headings {
            if taken > 0 {
                if end <= *anchor {
                    *anchor -= taken;
                } else if at < *anchor {
                    *anchor = at;
                }
            }
            if put > 0
                && (at < *anchor
                    || (at == *anchor && starts_line && put_ends_with_break && taken == 0))
            {
                *anchor += put;
            }
        }
    }

    /// Every fold moved through `to` (see [`crate::buffer::Buffer::put_folds_through`]):
    /// both ends of a manual fold and each closed heading's anchor. A fold
    /// whose two ends land the other way round spans the rearranged text,
    /// and holds all of it.
    pub fn remap(&mut self, to: &dyn Fn(usize) -> usize) {
        for fold in &mut self.manual {
            let (from, end) = (to(fold.from), to(fold.to));
            fold.from = from.min(end);
            fold.to = from.max(end);
        }
        for (anchor, _) in &mut self.closed_headings {
            *anchor = to(*anchor);
        }
    }

    /// The manual folds as `restored` had them (an undo point), each open
    /// or closed as it is now when it is still here.
    ///
    /// A fold made since that point stays, moved through `undone`, the
    /// change the undo made; one deleted since with `zd` stays deleted
    /// (`u` must not take the first away or bring the second back).
    pub fn restore(&mut self, restored: &FoldSet, undone: Option<Change>) {
        let now = std::mem::take(&mut self.manual);
        let deleted = &self.deleted;
        let mut later = FoldSet {
            manual: now
                .iter()
                .filter(|f| f.id > restored.next_id)
                .cloned()
                .collect(),
            ..FoldSet::default()
        };
        if let Some(change) = undone {
            later.shift(change);
            // The closed headings are kept as they are now, moved back
            // through what the undo did.
            let mut headings = FoldSet {
                closed_headings: std::mem::take(&mut self.closed_headings),
                ..FoldSet::default()
            };
            headings.shift(change);
            self.closed_headings = headings.closed_headings;
        }
        self.manual = restored
            .manual
            .iter()
            .filter(|fold| !deleted.contains(&fold.id))
            .map(|fold| Fold {
                closed: now
                    .iter()
                    .find(|f| f.id == fold.id)
                    .map_or(fold.closed, |f| f.closed),
                ..fold.clone()
            })
            .chain(later.manual)
            .collect();
        self.next_id = self.next_id.max(restored.next_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(at: usize, taken: usize, put: &str, starts_line: bool) -> Change {
        Change {
            at,
            taken,
            put: put.chars().count(),
            starts_line,
            put_starts_with_break: put.starts_with('\n'),
            put_ends_with_break: put.ends_with('\n'),
            break_after: TEXT[at + taken..].find('\n').map(|i| at + taken + i),
        }
    }

    const TEXT: &str = "aa\nbb\ncc\ndd\nee\n";

    /// The text is `aa\nbb\ncc\ndd\nee\n`: lines start at 0 3 6 9 12. The
    /// fold is lines 1–3, `bb` to `dd`: from 3 to 11 (the break after dd).
    fn set() -> FoldSet {
        let mut set = FoldSet::default();
        set.add(3, 11);
        set
    }

    #[test]
    fn a_fold_moves_as_vim_moves_it() {
        // A line put in above pushes it down.
        let mut s = set();
        s.shift(change(0, 0, "zz\n", true));
        assert_eq!((s.manual[0].from, s.manual[0].to), (6, 14));
        // `O` on its first line: whole lines at its start push it down.
        let mut s = set();
        s.shift(change(3, 0, "zz\n", true));
        assert_eq!((s.manual[0].from, s.manual[0].to), (6, 14));
        // Typing at its first line's start grows it.
        let mut s = set();
        s.shift(change(3, 0, "z", true));
        assert_eq!((s.manual[0].from, s.manual[0].to), (3, 12));
        // `yyp` inside grows it.
        let mut s = set();
        s.shift(change(6, 0, "cc\n", true));
        assert_eq!((s.manual[0].from, s.manual[0].to), (3, 14));
        // `o` on its last line stays outside; `A` there grows it.
        let mut s = set();
        s.shift(change(11, 0, "\nzz", false));
        assert_eq!((s.manual[0].from, s.manual[0].to), (3, 11));
        let mut s = set();
        s.shift(change(11, 0, "z", false));
        assert_eq!((s.manual[0].from, s.manual[0].to), (3, 12));
        // `dd` inside shrinks it; `dd` on its last line ends it a line up.
        let mut s = set();
        s.shift(change(6, 3, "", true));
        assert_eq!((s.manual[0].from, s.manual[0].to), (3, 8));
        let mut s = set();
        s.shift(change(9, 3, "", true));
        assert_eq!((s.manual[0].from, s.manual[0].to), (3, 8));
        // Taking all its lines takes it.
        let mut s = set();
        s.shift(change(3, 9, "", true));
        assert!(s.manual.is_empty());
        // A line taken above pulls it up; one below leaves it.
        let mut s = set();
        s.shift(change(0, 3, "", true));
        assert_eq!((s.manual[0].from, s.manual[0].to), (0, 8));
        let mut s = set();
        s.shift(change(12, 3, "", true));
        assert_eq!((s.manual[0].from, s.manual[0].to), (3, 11));
        // `J` on the line above: its first line is pulled up out of it, and
        // it is lines 2–3 of what is left (`cc` `dd`), as nvim has it.
        let mut s = set();
        s.shift(change(2, 1, " ", false));
        assert_eq!((s.manual[0].from, s.manual[0].to), (6, 11));
    }

    #[test]
    fn an_undo_point_brings_folds_back_as_they_are_now() {
        let mut s = set();
        let kept = s.clone();
        s.manual[0].closed = false;
        s.shift(change(3, 9, "", true));
        assert!(s.manual.is_empty());
        s.restore(&kept, None);
        assert_eq!(s.manual.len(), 1);
        assert!(s.manual[0].closed, "gone and back: as it was kept");
        let mut s = set();
        let kept = s.clone();
        s.manual[0].closed = false;
        s.restore(&kept, None);
        assert!(!s.manual[0].closed, "still here: as it is now");
    }
}
