//! **The path of the heading the caret is under**, on one row at the top of
//! a Markdown or Typst window (`:view-heading-path`, `[editor]
//! heading_path`).
//!
//! The row is the window's own, taken off its top where its status line is
//! taken off its foot ([`page_areas`]), and it is always the one row: a path
//! wider than the window is shortened ([`fit`]) and never folded, so the
//! writing under it stays where it is when the caret crosses a heading. A
//! window before its first heading keeps the row blank.

use super::*;

/// What stands between two levels of the path.
pub(crate) const BETWEEN: &str = " \u{203a} ";

/// What stands for what was cut: the end of a title, or whole levels.
const CUT: &str = "\u{2026}";

/// The fewest cells an ancestor is shortened to before levels are left out.
const FLOOR: usize = 8;

/// The blank cells at each end of the row.
const MARGIN: u16 = 1;

/// One piece of the row as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) text: String,
    /// The levels of the path it stands for: one heading, or the run of them
    /// a single `…` replaces.
    pub(crate) levels: std::ops::Range<usize>,
}

/// **Where a heading of the row was drawn**, for a click on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Seat {
    /// Its cells on the row, from the first to one past the last.
    pub(crate) cells: (u16, u16),
    /// The line the heading is written on.
    pub(crate) line: usize,
}

/// A title cut on its right to `to` cells, its head kept and `…` for the
/// rest: 「第3節」 is at the head of a title, and the head is what tells one
/// section from the next. Whole when it fits.
fn shortened(title: &str, to: usize) -> String {
    if yumete_cjk::str_width(title) <= to {
        return title.to_string();
    }
    if to == 0 {
        return String::new();
    }
    let mut kept = String::new();
    let mut wide = yumete_cjk::str_width(CUT);
    for g in yumete_cjk::graphemes(title) {
        let w = yumete_cjk::grapheme_width(g);
        if wide + w > to {
            break;
        }
        wide += w;
        kept.push_str(g);
    }
    format!("{}{CUT}", kept.trim_end())
}

/// **The path in `room` cells**, outermost level first, whole characters
/// only and measured in cells.
///
/// What fits is written whole. What does not gives way in the order that
/// costs the reader least, the innermost heading — where the caret is —
/// last of all:
///
/// 1. the levels above it are cut on their right, the longest first, each
///    no shorter than [`FLOOR`] cells;
/// 2. the levels between the first and the innermost become one `…`;
/// 3. the first level goes too, the `…` standing for all of them;
/// 4. the innermost is cut on its right.
pub(crate) fn fit(titles: &[&str], room: usize) -> Vec<Piece> {
    let Some(last) = titles.len().checked_sub(1) else {
        return Vec::new();
    };
    if room == 0 {
        return Vec::new();
    }
    let (between, cut) = (yumete_cjk::str_width(BETWEEN), yumete_cjk::str_width(CUT));
    let whole: Vec<usize> = titles.iter().map(|t| yumete_cjk::str_width(t)).collect();
    let piece = |level: usize, to: usize| Piece {
        text: shortened(titles[level], to),
        levels: level..level + 1,
    };
    let left_out = |levels: std::ops::Range<usize>| Piece {
        text: CUT.to_string(),
        levels,
    };
    let mut want = whole.clone();
    let over = |want: &[usize]| (want.iter().sum::<usize>() + between * last) > room;
    while over(&want) {
        // The longest level above the innermost that may still give a cell;
        // of two as long, the outer one.
        let Some(level) = (0..last)
            .filter(|&level| want[level] > FLOOR)
            .max_by_key(|&level| (want[level], std::cmp::Reverse(level)))
        else {
            break;
        };
        want[level] -= 1;
    }
    if !over(&want) {
        return (0..=last).map(|level| piece(level, want[level])).collect();
    }
    if last >= 2 {
        let rest = between + cut + between + whole[last];
        if rest + whole[0].min(FLOOR) <= room {
            return vec![
                piece(0, room - rest),
                left_out(1..last),
                piece(last, whole[last]),
            ];
        }
    }
    let lead = cut + between;
    if last >= 1 && lead + whole[last].min(FLOOR) <= room {
        return vec![left_out(0..last), piece(last, room - lead)];
    }
    vec![piece(last, room)]
}

/// **Draw a window's path row**: the headings above the caret's line of the
/// text the window shows, the levels above the innermost in the quiet ink
/// and the innermost in its own level's colour, on the page's ground. Each
/// heading's cells are kept in `seats` for a click, and a piece that was cut
/// says the whole of itself under the pointer.
pub(crate) fn draw(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    row: Rect,
    peek: bool,
    seats: &mut Vec<Seat>,
) {
    let ink = crate::theme::Palette::of(config);
    let ink = match peek {
        false => ink,
        true => ink.reading(editor.focus()),
    };
    let ground = ink.page();
    frame.render_widget(Paragraph::new("").style(ground), row);
    let path = editor.heading_path_at(editor.cursor_line());
    let titles: Vec<std::borrow::Cow<'_, str>> = path.iter().map(|h| drawable(&h.title)).collect();
    let titles: Vec<&str> = titles.iter().map(|t| t.as_ref()).collect();
    let room = row.width.saturating_sub(2 * MARGIN) as usize;
    let pieces = fit(&titles, room);
    let quiet = ground.fg(ink.quiet());
    let mut spans = vec![Span::styled(" ".repeat(MARGIN as usize), ground)];
    let mut x = row.x + MARGIN;
    for (n, piece) in pieces.iter().enumerate() {
        if n > 0 {
            spans.push(Span::styled(BETWEEN, quiet));
            x += yumete_cjk::str_width(BETWEEN) as u16;
        }
        let wide = yumete_cjk::str_width(&piece.text) as u16;
        let one = piece.levels.len() == 1;
        let style = match one && piece.levels.end == path.len() {
            true => {
                let level = path[piece.levels.start].level;
                match markup::heading_style(level, ink).fg {
                    Some(colour) => ground.fg(colour),
                    None => quiet,
                }
            }
            false => quiet,
        };
        spans.push(Span::styled(piece.text.clone(), style));
        if one {
            seats.push(Seat {
                cells: (x, x + wide),
                line: path[piece.levels.start].line,
            });
        }
        crate::hover::offer(Rect::new(x, row.y, wide, 1), false, |_| {
            crate::hover::cut_words(&titles[piece.levels.clone()].join(BETWEEN), &piece.text)
        });
        x += wide;
    }
    frame.render_widget(Paragraph::new(room_for_wide_glyphs(Line::from(spans))), row);
}

/// **The path row under the pointer**, by the rectangles the frame drew:
/// whose window it is, and the line of the heading pointed at — none on the
/// row's blank cells, the marks between two levels, or a `…` that stands
/// for several.
pub(crate) fn row_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<(yumete_core::window::WindowId, Option<usize>)> {
    if !editor.heading_path() {
        return None;
    }
    let areas = drawn_areas(editor, config, size?, seats);
    let which = areas.paths.iter().position(|row| {
        row.height > 0 && mouse.row == row.y && (row.x..row.x + row.width).contains(&mouse.column)
    })?;
    let window = *editor.windows().leaves().get(which)?;
    let heading = seats[which]
        .path
        .iter()
        .find(|seat| (seat.cells.0..seat.cells.1).contains(&mouse.column))
        .map(|seat| seat.line);
    Some((window, heading))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The row as one string, as it is written.
    fn written(titles: &[&str], room: usize) -> String {
        let pieces = fit(titles, room);
        let row = pieces
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(BETWEEN);
        assert!(
            yumete_cjk::str_width(&row) <= room,
            "{row:?} in {room} cells"
        );
        row
    }

    const BOOK: [&str; 3] = [
        "第二卷 霧中的渡口與往來的船隻",
        "第七章 守燈人講起他年輕時候的事",
        "第3節 潮水退去以後留在灘上的東西",
    ];

    /// Four levels, short enough to be told apart at their floor.
    const SHORT: [&str; 4] = [
        "第二卷 渡口",
        "第七章 守燈人",
        "第四節 燈",
        "第3節 潮水退去以後",
    ];

    /// **A path that fits is written whole**, and one level is itself.
    #[test]
    fn a_path_that_fits_is_whole() {
        assert_eq!(written(&["渡口"], 20), "渡口");
        assert_eq!(
            written(&SHORT, 62),
            "第二卷 渡口 › 第七章 守燈人 › 第四節 燈 › 第3節 潮水退去以後"
        );
        assert_eq!(written(&[], 40), "");
        assert_eq!(fit(&["渡口"], 0), Vec::new());
    }

    /// **At 80 columns the levels above the innermost are cut on their
    /// right**, the longest first until they are as long as each other,
    /// their heads kept, and the innermost stays whole.
    #[test]
    fn at_80_columns_the_ancestors_are_cut_and_keep_their_heads() {
        // 29, 31 and 32 cells and two marks of three: 98, in the 78 a window
        // of 80 columns has between its margins.
        assert_eq!(BOOK.map(yumete_cjk::str_width), [29, 31, 32]);
        assert_eq!(
            written(&BOOK, 78),
            "第二卷 霧中的渡口與… › 第七章 守燈人講起他… › 第3節 潮水退去以後留在灘上的東西"
        );
        let pieces = fit(&BOOK, 78);
        assert_eq!(pieces[2].text, BOOK[2], "the innermost whole");
        assert_eq!(
            pieces.iter().map(|p| p.levels.clone()).collect::<Vec<_>>(),
            [0..1, 1..2, 2..3],
            "a piece a level"
        );
    }

    /// **At 64 columns the ancestors are shorter still**, as long as each
    /// other, and every level is still named.
    #[test]
    fn at_64_columns_the_ancestors_are_shorter_still() {
        assert_eq!(
            written(&BOOK, 62),
            "第二卷 霧中… › 第七章 守燈… › 第3節 潮水退去以後留在灘上的東西"
        );
    }

    /// **An ancestor is cut no shorter than eight cells**: where every one
    /// stands at that floor and the path fits, every level is named; a cell
    /// less, and the middle levels become one `…` — which leaves the first
    /// the room to be whole again.
    #[test]
    fn the_ancestors_stop_at_their_floor_and_then_the_middle_goes() {
        assert_eq!(
            written(&SHORT, 51),
            "第二卷… › 第七章… › 第四節… › 第3節 潮水退去以後"
        );
        for piece in &fit(&SHORT, 51)[..3] {
            assert!(yumete_cjk::str_width(&piece.text) <= FLOOR, "{piece:?}");
        }
        assert_eq!(written(&SHORT, 50), "第二卷 渡口 › … › 第3節 潮水退去以後");
        assert_eq!(
            fit(&SHORT, 50)[1].levels,
            1..3,
            "the `…` stands for the two between"
        );
    }

    /// **At 40 columns whole levels give way**: the middle ones to a single
    /// `…` while the first still fits beside the innermost, at its floor if
    /// it must; then the first as well; and last the innermost is cut on
    /// its right, alone once there is no room to say levels were left out.
    #[test]
    fn at_40_columns_levels_are_left_out_and_then_the_innermost_is_cut() {
        assert_eq!(written(&SHORT, 38), "第二卷 渡口 › … › 第3節 潮水退去以後");
        assert_eq!(written(&SHORT, 33), "第二卷… › … › 第3節 潮水退去以後");
        assert_eq!(written(&SHORT, 32), "… › 第3節 潮水退去以後");
        assert_eq!(
            fit(&SHORT, 32)[0].levels,
            0..3,
            "the `…` stands for all three"
        );
        assert_eq!(written(&BOOK, 38), "… › 第3節 潮水退去以後留在灘上的東西");
        assert_eq!(written(&BOOK, 30), "… › 第3節 潮水退去以後留在灘…");
        assert_eq!(written(&BOOK, 9), "第3節 潮…");
        assert_eq!(written(&["第3節 潮水退去以後"], 12), "第3節 潮水…");
    }
}
