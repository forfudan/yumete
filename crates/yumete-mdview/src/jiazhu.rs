//! **A 雙行夾注 divided among the lines of the text**, as a printed book
//! sets it: the note begins right after the text, fills what is left of that
//! line with two small lines, and goes on from the head of the next line,
//! again as two small lines; the text goes on in the line the note ends in.
//!
//! Within one line the whole first small line is read, then the whole
//! second, then the next line's part. So a part that is not the last holds
//! as many graphemes as the two small lines have room for, and the last
//! holds the rest, the first small line the longer by the odd one.
//!
//! The second small line of a part, and the part after it, do not begin
//! with a closing mark ([`yumete_core::jiazhu::CLOSING`]): the grapheme
//! before the mark goes over with it, and its place is left empty. Room
//! for one grapheme only, the next a closing mark, is left blank, and the
//! part begins the next line.
//!
//! Everything here is counted along the line, whichever way the line runs:
//! across the page ([`crate::layout`]) the lengths are widths, down it
//! ([`crate::vertical`]) heights.

use std::ops::Range;

/// **A note's graphemes, measured**: how long each is along the line at the
/// note's size, and whether it is a closing mark.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Measured {
    pub lengths: Vec<f32>,
    pub closes: Vec<bool>,
}

/// **One line's part of a note**: the graphemes of its two small lines, and
/// how long the part is along the line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Part {
    pub first: Range<usize>,
    pub second: Range<usize>,
    pub length: f32,
}

/// Whether `c` is a mark no small line begins with.
pub(crate) fn closes(c: char) -> bool {
    yumete_core::jiazhu::CLOSING.contains(c)
}

/// What two lengths may differ by and still be the same.
const NEAR: f32 = 0.01;

impl Measured {
    /// How many graphemes the note has.
    pub fn len(&self) -> usize {
        self.lengths.len()
    }

    /// How long graphemes `range` are, set in one line.
    pub fn length(&self, range: Range<usize>) -> f32 {
        self.lengths[range].iter().sum()
    }

    /// How long the note is set in two lines without a break: the least
    /// room it asks of a line that holds all of it.
    pub fn least(&self) -> f32 {
        self.length(0..self.len()) / 2.0
    }

    /// **The part that begins at grapheme `at`** in a line with `room` left,
    /// `strict` when no small line may begin with a closing mark.
    ///
    /// The rest of the note, when its two halves fit: the first small line
    /// is the longer, by the odd grapheme when all are as long, and takes a
    /// closing mark that would begin the second. Else each small line is
    /// filled in turn with what the room holds, one grapheme at the least,
    /// so a note always goes on; a grapheme that would leave a closing mark
    /// at the head of what follows goes over with the mark. Where the room
    /// holds one grapheme and the next is a closing mark, nothing can go
    /// over: the part is empty, the room left blank.
    ///
    /// A part that ends the note is as long as its longer small line; one
    /// that does not is as long as the room.
    pub fn part(&self, at: usize, room: f32, strict: bool) -> Part {
        let n = self.len();
        let fits = |range: Range<usize>| self.length(range) <= room + NEAR;
        let closes = |k: usize| strict && self.closes.get(k).copied().unwrap_or(false);
        let whole = |half: usize| Part {
            first: at..half,
            second: half..n,
            length: self.length(at..half).max(self.length(half..n)),
        };
        let rest = self.length(at..n);
        let (mut even, mut before) = (at, 0.0);
        while even < n && before + NEAR < rest - before {
            before += self.lengths[even];
            even += 1;
        }
        let mut half = even;
        while half < n && closes(half) {
            half += 1;
        }
        if fits(at..half) && fits(half..n) {
            return whole(half);
        }
        let mut half = at + 1;
        while half < n && fits(at..half + 1) {
            half += 1;
        }
        if half == at + 1 && closes(half) {
            return Part {
                first: at..at,
                second: at..at,
                length: room,
            };
        }
        while half > at + 1 && closes(half) {
            half -= 1;
        }
        let mut end = half;
        while end < n && fits(half..end + 1) {
            end += 1;
        }
        while end > half && closes(end) {
            end -= 1;
        }
        match end == n {
            true => whole(half),
            false => Part {
                first: at..half,
                second: half..end,
                length: room,
            },
        }
    }

    /// **The note divided among lines with `rooms` left**, one part a room,
    /// in order, and how many graphemes they hold: fewer than the note has
    /// when the rooms are too few.
    pub fn divide(&self, rooms: &[f32], strict: bool) -> (Vec<Part>, usize) {
        let mut parts = Vec::new();
        let mut at = 0;
        for &room in rooms {
            if at >= self.len() {
                break;
            }
            let part = self.part(at, room, strict);
            at = part.second.end;
            parts.push(part);
        }
        (parts, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A note of `text`, every grapheme one long.
    fn note(text: &str) -> Measured {
        let closes: Vec<bool> = text.chars().map(closes).collect();
        Measured {
            lengths: vec![1.0; closes.len()],
            closes,
        }
    }

    /// The parts of `text` in `rooms`, as the words of their small lines.
    fn parts(text: &str, rooms: &[f32]) -> Vec<(String, String)> {
        let chars: Vec<char> = text.chars().collect();
        let words = |r: &Range<usize>| chars[r.clone()].iter().collect::<String>();
        let (parts, held) = note(text).divide(rooms, true);
        assert_eq!(held, chars.len(), "the rooms hold the note");
        parts
            .iter()
            .map(|p| (words(&p.first), words(&p.second)))
            .collect()
    }

    fn pair(first: &str, second: &str) -> (String, String) {
        (first.to_string(), second.to_string())
    }

    #[test]
    fn a_note_that_fits_is_halved_the_first_line_the_longer() {
        assert_eq!(parts("包曰同門曰朋", &[10.0]), [pair("包曰同", "門曰朋")]);
        assert_eq!(
            parts("孔子弟子有若也", &[4.0]),
            [pair("孔子弟子", "有若也")]
        );
        assert_eq!(parts("悅", &[1.0]), [pair("悅", "")]);
        let p = note("孔子弟子有若也").part(0, 9.0, true);
        assert_eq!(p.length, 4.0, "as long as its longer line");
    }

    #[test]
    fn a_long_note_fills_each_line_and_goes_on_from_the_next() {
        // Three squares left in the first line, five in the second.
        let got = parts("馬曰子者男子之通稱謂孔子也", &[3.0, 5.0]);
        assert_eq!(got, [pair("馬曰子", "者男子"), pair("之通稱謂", "孔子也")]);
        // The part that is not the last is as long as its room.
        let (parts, _) = note("馬曰子者男子之通稱謂孔子也").divide(&[3.0, 5.0], true);
        assert_eq!((parts[0].length, parts[1].length), (3.0, 4.0));
    }

    #[test]
    fn rooms_too_few_leave_the_rest() {
        let (parts, held) = note("馬曰子者男子之通稱謂孔子也").divide(&[2.0], true);
        assert_eq!((parts.len(), held), (1, 4));
        // A room shorter than a grapheme still takes one.
        let (parts, held) = note("馬曰").divide(&[0.2], true);
        assert_eq!(
            (parts[0].first.clone(), parts[0].second.clone(), held),
            (0..1, 1..1, 1)
        );
    }

    #[test]
    fn no_small_line_begins_with_a_closing_mark() {
        // Halved evenly the second line would begin with 「。」: the first
        // line takes it when there is room.
        assert_eq!(
            parts("言凡事乎。得無素", &[5.0]),
            [pair("言凡事乎。", "得無素")]
        );
        // With no room for it the first line gives up its last grapheme.
        assert_eq!(
            parts("言凡事乎。得無", &[4.0]),
            [pair("言凡事", "乎。得無")]
        );
        assert_eq!(note("言凡事乎。得無").part(0, 4.0, true).length, 4.0);
        assert_eq!(
            parts("言凡事乎。得無素", &[4.0, 4.0]),
            [pair("言凡事", "乎。得無"), pair("素", "")]
        );
        // A part that fills its line: the second line does not begin with
        // the mark, and neither does the part after it.
        assert_eq!(
            parts("得無素。不講習而傳之乎", &[3.0, 9.0]),
            [pair("得無", "素。不"), pair("講習而", "傳之乎")]
        );
        assert_eq!(
            parts("得無素不講習。而傳之乎", &[3.0, 9.0]),
            [pair("得無素", "不講"), pair("習。而", "傳之乎")]
        );
        // One grapheme to a small line: the second is left empty for the
        // grapheme the mark follows, and a room that could only part the
        // two is left blank.
        assert_eq!(
            parts("包曰：同門曰朋", &[1.0, 9.0]),
            [pair("包", ""), pair("曰：同", "門曰朋")]
        );
        assert_eq!(
            parts("乎。得無素", &[1.0, 9.0]),
            [pair("", ""), pair("乎。得", "無素")]
        );
        // Not strict, the marks fall where they fall.
        let (loose, _) = note("得無素。不講習而傳之乎").divide(&[3.0, 9.0], false);
        assert_eq!(loose[0].second, 3..6);
    }

    #[test]
    fn graphemes_of_many_lengths_fill_by_length() {
        let m = Measured {
            lengths: vec![1.0, 0.5, 0.5, 1.0, 1.0, 1.0, 1.0],
            closes: vec![false; 7],
        };
        let (parts, held) = m.divide(&[2.0, 9.0], true);
        assert_eq!(held, 7);
        assert_eq!(
            (parts[0].first.clone(), parts[0].second.clone()),
            (0..3, 3..5)
        );
        assert_eq!(
            (parts[1].first.clone(), parts[1].second.clone()),
            (5..6, 6..7)
        );
        // The rest is halved by length: the first small line the longer.
        let m = Measured {
            lengths: vec![1.0, 1.0, 1.0, 3.0, 2.0],
            closes: vec![false; 5],
        };
        let p = m.part(0, 9.0, true);
        assert_eq!((p.first, p.second, p.length), (0..4, 4..5, 6.0));
    }
}
