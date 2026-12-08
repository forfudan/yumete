//! Scrollbars: the thumb and the track, the marks on the bar, and pressing
//! and dragging on it.

use super::*;

/// **The thumb's maths**: as long as the view is of the whole, at least
/// a cell, at the top only at the start and at the bottom only at the
/// end; nothing at all while everything is in view.
#[test]
fn the_thumb_is_as_long_as_the_view_and_where_it_is() {
    // Ten cells over a hundred units, twenty in view: two cells.
    assert_eq!(span_thumb(10, (0, 20), 100), Some((0, 2)), "at the top");
    assert_eq!(span_thumb(10, (40, 60), 100), Some((4, 2)), "in the middle");
    assert_eq!(span_thumb(10, (80, 100), 100), Some((8, 2)), "at the end");
    assert_eq!(
        span_thumb(10, (1, 21), 100),
        Some((0, 2)),
        "one unit down is not yet a cell"
    );
    assert_eq!(
        span_thumb(10, (79, 99), 100),
        Some((8, 2)),
        "the last cell only at the very end, rounded"
    );
    assert_eq!(
        span_thumb(10, (0, 1), 10_000),
        Some((0, 1)),
        "never less than a cell"
    );
    assert_eq!(
        span_thumb(10, (5, 99), 100),
        Some((0, 10)),
        "never more than the bar"
    );
    assert_eq!(
        span_thumb(10, (0, 100), 100),
        None,
        "the whole in view: no thumb"
    );
    assert_eq!(span_thumb(10, (0, 120), 100), None, "past the end too");
    assert_eq!(span_thumb(0, (0, 20), 100), None, "no bar to put it in");
    assert_eq!(span_thumb(10, (0, 0), 0), None, "nothing to scroll");
}

/// Where the scrollbar of a frame's window `which` is, and which of its
/// cells carry the thumb's tint.
fn thumb_cells(buffer: &ratatui::buffer::Buffer, config: &Config, bar: Rect) -> String {
    let tint = ink(config).scrollbar();
    (bar.y..bar.y + bar.height)
        .map(|y| {
            if buffer[(bar.x, y)].bg == tint {
                '#'
            } else {
                '.'
            }
        })
        .collect()
}

/// **Every text window keeps its last column for the scrollbar**: the
/// rows fold one cell short of the window, the column is the window's
/// for a click that picks a window, and `:view-scrollbar off` gives it
/// back to the text.
#[test]
fn the_scrollbar_keeps_a_column_and_the_rows_fold_short_of_it() {
    let config = bare();
    let (w, h) = (30u16, 8u16);
    let mut editor = editor_with(&"word ".repeat(40));
    assert!(editor.scrollbar(), "on out of the box");
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(
        (areas.panes[0].width, areas.bars[0]),
        (29, Rect::new(29, 0, 1, areas.panes[0].height))
    );
    settle_the_pages(&mut editor, &config, areas.panes[0]);
    assert_eq!(
        editor.wrap_width(),
        Some(29),
        "folded at the window less the column"
    );
    let seats = Seats::default();
    let click = left_click(29, 1);
    assert_eq!(
        window_at(&editor, &config, Some((w, h).into()), &seats, click),
        Some(editor.live_window()),
        "the column is the window's"
    );
    assert_eq!(
        text_at(&editor, &config, Some((w, h).into()), &seats, click),
        None,
        "a click in it does nothing"
    );
    editor.execute(":view-scrollbar off").unwrap();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(
        (areas.panes[0].width, areas.bars[0].width),
        (30, 0),
        "off: the whole width"
    );
    settle_the_pages(&mut editor, &config, areas.panes[0]);
    assert_eq!(editor.wrap_width(), Some(30));
    // 竪排 keeps no column: its bar lies along the page's foot.
    editor.execute(":view-scrollbar on").unwrap();
    editor.execute(":vertical").unwrap();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let pane = areas.panes[0];
    assert_eq!(pane.width, 30, "vertical: the whole width");
    assert_eq!(
        areas.bars[0],
        Rect::new(0, pane.y + pane.height - 1, 30, 1),
        "vertical: the foot row"
    );
}

/// **The thumb says where the page is in the file**, by rows: at
/// the top on the first page, at the bottom on the last, and the column
/// blank — a margin — while the whole file fits.
#[test]
fn the_thumb_follows_the_page_down_the_file() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 11u16);
    let mut seats = Seats::default();
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    assert_eq!(bar.height, 9, "nine rows of writing");
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        "##.......",
        "nine of forty rows, at the top:\n{}",
        buffer_to_text(&buffer)
    );
    assert!(
        (0..bar.height).all(|y| buffer[(bar.x, bar.y + y)].symbol() == " "),
        "a tint, not a glyph"
    );
    editor.on_key(Key::Char('G'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        ".......##",
        "at the end, at the bottom:\n{}",
        buffer_to_text(&buffer)
    );
    let mut short = editor_with("one\ntwo\n");
    let (buffer, _) = centred_frame(&mut short, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        ".........",
        "the whole file in view: no thumb"
    );
    let track = ink(&config).scrollbar_track();
    assert!(
        (0..bar.height).all(|y| buffer[(bar.x, bar.y + y)].bg == track),
        "the track all the way down"
    );
    assert_ne!(
        buffer[(bar.x - 1, 0)].bg,
        track,
        "the page beside it keeps its own ground"
    );
}

/// **The track fills the column, the thumb stands on it, and a mark
/// keeps the track as its ground**: every cell of the bar off the thumb
/// is the track, and the `▐` of a search hit drawn there has the
/// track's ground and the mark's ink.
#[test]
fn the_track_fills_the_column_under_the_thumb_and_the_marks() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&harbour_lines());
    search_for(&mut editor, "harbour");
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let palette = ink(&config);
    let grounds: String = (bar.y..bar.y + bar.height)
        .map(|y| match buffer[(bar.x, y)].bg {
            bg if bg == palette.scrollbar() => '#',
            bg if bg == palette.scrollbar_track() => '.',
            _ => '?',
        })
        .collect();
    assert!(
        !grounds.contains('?') && grounds.contains('#') && grounds.contains('.'),
        "{grounds}\n{}",
        buffer_to_text(&buffer)
    );
    let off_the_thumb: Vec<u16> = (bar.y..bar.y + bar.height)
        .filter(|&y| {
            buffer[(bar.x, y)].symbol() == scrollbar::MARK
                && buffer[(bar.x, y)].bg != palette.scrollbar()
        })
        .collect();
    assert!(
        !off_the_thumb.is_empty(),
        "hits off the thumb: {}",
        mark_cells(&buffer, &config, bar)
    );
    for y in off_the_thumb {
        let cell = &buffer[(bar.x, y)];
        assert_eq!(
            cell.bg,
            palette.scrollbar_track(),
            "a mark on the track keeps the track's ground"
        );
        assert_eq!(
            cell.fg,
            scrollbar::colour(scrollbar::Mark::Search, palette),
            "in the mark's ink"
        );
    }
}

/// **A centred page's scrollbar stands at the window's right edge**,
/// in the margin past the measure: the column is kept before the page
/// is centred, so the margins are equal in what is left, and the column
/// is the track outside the thumb, beside the margin's tint.
#[test]
fn a_centred_pages_scrollbar_stands_in_its_right_margin() {
    let config = bare();
    ink(&config);
    let (w, h) = (61u16, 6u16);
    let mut seats = Seats::default();
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.execute(":view-wrap-width 20").unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(20),
        "(60 - 20) / 2:\n{}",
        buffer_to_text(&buffer)
    );
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    assert_eq!(bar.x, 60, "the window's last column");
    assert_eq!(
        thumb_cells(&buffer, &config, bar).chars().next(),
        Some('#'),
        "the thumb at the top"
    );
    let band = ink(&config).at(yumete_config::rung::BAND);
    assert_eq!(
        buffer[(bar.x, bar.y + bar.height - 1)].bg,
        ink(&config).scrollbar_track(),
        "outside the thumb, the track"
    );
    assert_eq!(
        buffer[(59, bar.y + bar.height - 1)].bg,
        band,
        "the margin beside it keeps its tint"
    );
}

/// **Two pages side by side have one bar, for the spread**, at the
/// window's right edge: the view runs from the first page's top to the
/// second page's foot.
#[test]
fn two_pages_have_one_bar_for_the_spread() {
    let config = bare();
    ink(&config);
    let (w, h) = (101u16, 7u16);
    let mut seats = Seats::default();
    let text: String = (1..=50).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let strips = horizontal_pages(&editor, &config, areas.panes[0]);
    assert_eq!(strips.len(), 2, "two pages");
    assert_eq!(areas.bars[0].x, 100, "one bar, at the window's edge");
    // Ten of fifty rows on the spread, five rows tall: a single cell.
    assert_eq!(
        thumb_cells(&buffer, &config, areas.bars[0]),
        "#....",
        "{}",
        buffer_to_text(&buffer)
    );
    let gap = strips[0].x + strips[0].width;
    assert!(
        (0..areas.bars[0].height).all(|y| buffer[(gap, y)].bg != ink(&config).scrollbar()),
        "none in the gap"
    );
}

/// A document whose screens hold very different amounts of text: a
/// heading, a run of blank lines, a paragraph that wraps to several rows.
fn uneven_document() -> String {
    (1..=12)
        .map(|n| {
            format!(
                "# Part {n}\n\n\n\n{}\n\n",
                "words in a long paragraph ".repeat(5)
            )
        })
        .collect()
}

/// **The thumb keeps its length while the page scrolls**: as long as the
/// window is of the document's rows, whichever rows are on screen — a
/// screen of blank lines holds fewer characters than one of prose, and
/// the thumb does not grow and shrink with that. It only ever moves down
/// as the page does.
#[test]
fn the_thumb_keeps_its_length_down_an_uneven_file() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&uneven_document());
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let mut seen = Vec::new();
    for key in
        std::iter::repeat_n(Key::Char('j'), 80).chain(std::iter::repeat_n(Key::Char('k'), 30))
    {
        editor.on_key(key);
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let cells = thumb_cells(&buffer, &config, bar);
        seen.push((
            cells.find('#').expect("a thumb"),
            cells.matches('#').count(),
            cells,
        ));
    }
    let length = seen[0].1;
    assert!(
        seen.iter().all(|(_, n, _)| *n == length),
        "one length all the way: {seen:?}"
    );
    let downs: Vec<usize> = seen[..80].iter().map(|(at, _, _)| *at).collect();
    assert!(
        downs.windows(2).all(|p| p[0] <= p[1]),
        "only ever down on the way down: {downs:?}"
    );
    assert!(downs[79] > downs[0], "and it does go down");
}

/// **`gg` puts the thumb at the top and `G` at the bottom**, whatever the
/// estimate made of the rows between.
#[test]
fn gg_and_g_put_the_thumb_at_the_ends() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&uneven_document());
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    editor.on_key(Key::Char('G'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert!(
        thumb_cells(&buffer, &config, bar).ends_with('#'),
        "G: at the bottom:\n{}",
        buffer_to_text(&buffer)
    );
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let cells = thumb_cells(&buffer, &config, bar);
    assert!(
        cells.starts_with('#') && !cells.ends_with('#'),
        "gg: at the top: {cells}"
    );
}

/// **The rows are counted once for a text and a width**: scrolling the
/// page asks the same table, an edit or a new width builds it again.
#[test]
fn the_rows_are_counted_again_only_for_a_new_text_or_width() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&uneven_document());
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let built = seats.rows.builds;
    assert!(built >= 1, "counted for the first frame");
    for _ in 0..40 {
        editor.on_key(Key::Char('j'));
        centred_frame(&mut editor, &config, w, h, &mut seats);
    }
    assert_eq!(seats.rows.builds, built, "a scroll counts nothing");
    for key in [Key::Char('i'), Key::Char('z'), Key::Esc] {
        editor.on_key(key);
    }
    centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(seats.rows.builds, built + 1, "an edit counts once");
    centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(seats.rows.builds, built + 1, "and once only");
    centred_frame(&mut editor, &config, w + 10, h, &mut seats);
    assert_eq!(seats.rows.builds, built + 2, "a new width counts once");
    // One file in two windows of different widths: both tables kept.
    for _ in 0..3 {
        centred_frame(&mut editor, &config, w, h, &mut seats);
        centred_frame(&mut editor, &config, w + 10, h, &mut seats);
    }
    assert_eq!(
        seats.rows.builds,
        built + 2,
        "two widths of one text are both kept"
    );
}

/// **A table slow to count waits for the typing to stop**: typed into,
/// the thumb stands on the text as it was, the loop is owed a wake, and
/// the first frame after the pause counts it again.
#[test]
fn a_slow_table_waits_for_the_typing_to_stop() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&uneven_document());
    editor.on_key(Key::Esc);
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let built = seats.rows.builds;
    assert_eq!(seats.rows.due_in(), None, "nothing owed");
    seats.rows.as_if(true, false);
    for key in [Key::Char('i'), Key::Char('z'), Key::Char('z')] {
        editor.on_key(key);
        centred_frame(&mut editor, &config, w, h, &mut seats);
    }
    assert_eq!(seats.rows.builds, built, "typed into: the table as it was");
    assert!(seats.rows.due_in().is_some(), "and a wake owed");
    seats.rows.as_if(false, true);
    centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        seats.rows.builds,
        built + 1,
        "counted once the typing is still"
    );
    assert_eq!(seats.rows.due_in(), None, "nothing owed after");
    // A new width is not typing: counted at once, slow or not.
    seats.rows.as_if(true, false);
    centred_frame(&mut editor, &config, w + 10, h, &mut seats);
    assert_eq!(seats.rows.builds, built + 2);
    // Typed into and no frame since: once the pause is over, a table no
    // window asks for owes the loop no wake.
    seats.rows.as_if(true, false);
    editor.on_key(Key::Char('z'));
    centred_frame(&mut editor, &config, w + 10, h, &mut seats);
    assert!(
        seats.rows.due_in().is_some(),
        "a wake owed while the pause runs"
    );
    seats.rows.as_if(false, true);
    assert_eq!(seats.rows.due_in(), None, "and none once it is over");
}

/// The marks on a frame's scrollbar, a letter a cell: `s` a search hit,
/// `l` a listing's row, `e` an error, `w` a warning, `a`, `r` and `c` an
/// added, a removed and a changed line, `h` a selection's head, `.` none. A mark is read in the
/// colour it has where it stands, softer on the thumb, so one in the
/// wrong colour for its place is `?`.
fn mark_cells(buffer: &ratatui::buffer::Buffer, config: &Config, bar: Rect) -> String {
    use crate::scrollbar::{on_the_thumb, Mark, MARK};
    let ink = ink(config);
    let letters = [
        (Mark::Search, 's'),
        (Mark::Listing, 'l'),
        (Mark::Error, 'e'),
        (Mark::Warning, 'w'),
        (Mark::Added, 'a'),
        (Mark::Removed, 'r'),
        (Mark::Changed, 'c'),
        (Mark::Selection, 'h'),
    ];
    (bar.y..bar.y + bar.height)
        .map(|y| {
            let cell = &buffer[(bar.x, y)];
            let thumb = cell.bg == ink.scrollbar();
            match cell.symbol() == MARK {
                true => letters
                    .iter()
                    .find(|(m, _)| on_the_thumb(*m, ink, thumb) == cell.fg)
                    .map(|(_, c)| *c)
                    .unwrap_or('?'),
                false => '.',
            }
        })
        .collect()
}

/// A frame, and the marks on its live window's bar, the bar asked of
/// the layout as it stands after the frame.
fn frame_marks(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
    seats: &mut Seats,
) -> (String, String) {
    let (buffer, _) = centred_frame(editor, config, w, h, seats);
    let bar = page_areas(editor, config, Rect::new(0, 0, w, h), 0).bars[editor.live_pane()];
    (mark_cells(&buffer, config, bar), buffer_to_text(&buffer))
}

/// A hundred and twenty lines with `harbour` on every seventeenth.
fn harbour_lines() -> String {
    (1..=120)
        .map(|n| match n % 17 {
            0 => format!("line {n} with the harbour\n"),
            _ => format!("line {n} plain\n"),
        })
        .collect()
}

fn search_for(editor: &mut Editor, word: &str) {
    editor.on_key(Key::Char('/'));
    for c in word.chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Enter);
}

/// **A search marks its hits on the bar while the status line counts
/// them**: each hit's line in the cell its row falls in, gone once the
/// caret leaves the hit, back with `n`, gone at the first edit.
#[test]
fn search_hits_mark_the_bar_while_they_are_counted() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&harbour_lines());
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        ".".repeat(bar.height as usize),
        "nothing searched"
    );
    search_for(&mut editor, "harbour");
    assert!(editor.search_index().is_some());
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let cells = mark_cells(&buffer, &config, bar);
    // Seven hits, lines 17, 34 … 119, in twelve cells of 121 rows.
    let want: String = (0..bar.height as usize)
        .map(|cell| {
            match [16usize, 33, 50, 67, 84, 101, 118]
                .iter()
                .any(|l| l * 12 / 121 == cell)
            {
                true => 's',
                false => '.',
            }
        })
        .collect();
    assert_eq!(cells, want, "{}", buffer_to_text(&buffer));
    editor.on_key(Key::Char('j'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert!(
        !mark_cells(&buffer, &config, bar).contains('s'),
        "the caret left the hit"
    );
    editor.on_key(Key::Char('n'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        want,
        "`n` counts them again"
    );
    for key in [Key::Char('i'), Key::Char('x'), Key::Esc] {
        editor.on_key(key);
    }
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert!(
        !mark_cells(&buffer, &config, bar).contains('s'),
        "an edit takes them away"
    );
}

/// **A visible line's mark lands on the thumb**: the bar places lines in
/// the rows the thumb is measured in.
#[test]
fn a_visible_hits_mark_lands_on_the_thumb() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&harbour_lines());
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    for hit in 1..=7 {
        search_for(&mut editor, "harbour");
        for _ in 1..hit {
            editor.on_key(Key::Char('n'));
        }
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let line = editor.cursor_line();
        let cell = line * bar.height as usize / 121;
        let thumb = thumb_cells(&buffer, &config, bar);
        let (first, last) = (thumb.find('#').unwrap(), thumb.rfind('#').unwrap());
        assert!(
            first.saturating_sub(1) <= cell && cell <= last + 1,
            "line {line}: cell {cell}, thumb {thumb}"
        );
        assert_eq!(
            mark_cells(&buffer, &config, bar).chars().nth(cell),
            Some('s'),
            "line {line}"
        );
    }
}

/// **The rows of the last listing mark the file they point into**, and
/// no other; closing the listing takes them away.
#[test]
fn a_listings_rows_mark_their_own_file_until_it_is_closed() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let text: String = (1..=120)
        .map(|n| match n {
            10 | 90 => "他说,好的。\n".to_string(),
            _ => format!("第{n}行。\n"),
        })
        .collect();
    let (mut editor, _) = editor_on_disk("listing-marks.md", &text);
    editor.execute(":check-punct").unwrap();
    let listing = editor.current_buffer().id();
    editor.execute(":buffer-previous").unwrap();
    assert_ne!(editor.current_buffer().id(), listing);
    let (cells, shown) = frame_marks(&mut editor, &config, w, h, &mut seats);
    let want: String = (0..cells.len())
        .map(
            |cell| match [9usize, 89].iter().any(|l| l * cells.len() / 121 == cell) {
                true => 'l',
                false => '.',
            },
        )
        .collect();
    assert_eq!(cells, want, "{shown}");
    // Another file: nothing of the listing's.
    let other = std::env::temp_dir()
        .join(format!("yumete-problem-{}", std::process::id()))
        .join("listing-other.md");
    std::fs::write(&other, &text).unwrap();
    editor.open_file(&other).unwrap();
    assert!(
        !frame_marks(&mut editor, &config, w, h, &mut seats)
            .0
            .contains('l'),
        "not this file's listing"
    );
    editor.execute(":buffer-close").unwrap();
    // Close the listing, and the marks go with it.
    while editor.current_buffer().id() != listing {
        editor.execute(":buffer-next").unwrap();
    }
    editor.execute(":buffer-close").unwrap();
    assert_ne!(editor.current_buffer().id(), listing);
    let (cells, shown) = frame_marks(&mut editor, &config, w, h, &mut seats);
    assert!(
        cells.chars().all(|c| c == '.'),
        "the listing is closed: {shown}"
    );
}

/// **Changes and the servers' complaints are off out of the box**, and
/// one word each turns them on: added lines fill the cells they span,
/// errors and warnings their own, a note nothing.
#[test]
fn changes_and_problems_wait_to_be_asked_for() {
    use yumete_core::problem::Severity;
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let text: String = (1..=120).map(|n| format!("line {n}\n")).collect();
    let (mut editor, path) = editor_on_disk("change-marks.md", &text);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    editor.set_diff_gutter(true);
    let lines = editor.current_buffer().rope().len_lines();
    editor.set_vcs(yumete_core::vcs::Changes::from_diff(
        "@@ -0,0 +1,20 @@\n",
        lines,
    ));
    editor.set_problems(
        path,
        "test".into(),
        vec![
            said(60, Severity::Error),
            said(100, Severity::Warn),
            said(80, Severity::Note),
        ],
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        ".".repeat(bar.height as usize),
        "off out of the box"
    );
    editor.execute(":view-scrollbar-marks changes on").unwrap();
    editor.execute(":view-scrollbar-marks problems").unwrap();
    assert_eq!(
        editor.scrollbar_marks().words(),
        ["search", "listing", "selections", "changes", "problems"]
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    // Twenty added lines of 121 rows in twelve cells: the first two.
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        "aa...e...w..",
        "{}",
        buffer_to_text(&buffer)
    );
    editor.execute(":view-scrollbar-marks changes off").unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(mark_cells(&buffer, &config, bar), ".....e...w..");
}

/// **One cell, the loudest mark**: a selection over an error, an error
/// over a search hit, a hit over a listing's row, a listing's row over a
/// warning, a warning over a change, a change over lines only one side
/// has.
#[test]
fn the_loudest_mark_takes_a_shared_cell() {
    use crate::scrollbar::Mark;
    use yumete_core::problem::Severity;
    assert!(Mark::Selection > Mark::Error);
    assert!(Mark::Error > Mark::Search && Mark::Search > Mark::Listing);
    assert!(
        Mark::Listing > Mark::Warning
            && Mark::Warning > Mark::Changed
            && Mark::Changed > Mark::Removed
            && Mark::Removed > Mark::Added
    );
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let text: String = (1..=120)
        .map(|n| match n {
            50 => "他说,好的。\n".to_string(),
            _ => format!("line {n}\n"),
        })
        .collect();
    let (mut editor, path) = editor_on_disk("loudest-marks.md", &text);
    editor.execute(":check-punct").unwrap();
    editor.execute(":buffer-previous").unwrap();
    let at = |editor: &mut Editor, seats: &mut Seats| {
        let (cells, _) = frame_marks(editor, &config, w, h, seats);
        cells.chars().nth(49 * cells.len() / 121)
    };
    assert_eq!(at(&mut editor, &mut seats), Some('l'), "the listing's row");
    editor.execute(":view-scrollbar-marks problems on").unwrap();
    editor.set_problems(path.clone(), "test".into(), vec![said(49, Severity::Warn)]);
    assert_eq!(
        at(&mut editor, &mut seats),
        Some('l'),
        "a listing's row over a warning"
    );
    search_for(&mut editor, "他说");
    assert_eq!(
        at(&mut editor, &mut seats),
        Some('s'),
        "a hit over a listing's row"
    );
    editor.set_problems(path, "test".into(), vec![said(49, Severity::Error)]);
    assert_eq!(
        at(&mut editor, &mut seats),
        Some('e'),
        "an error over a hit"
    );
}

/// **A side-by-side view marks its differences on its bar**, read off
/// the alignment it is drawn from: lines only the new text has in 綠,
/// lines only the old text has in 朱, lines both have and wrote
/// differently as a change, each over the rows it takes — filler rows
/// and all, so the bar reads the same whichever column has the keys. They
/// come with `:view-scrollbar-marks changes`, with no `:view-diff`, and go
/// with it.
#[test]
fn a_side_by_side_view_marks_its_differences() {
    let config = bare();
    ink(&config);
    let (w, h) = (60u16, 16u16);
    let mut seats = Seats::default();
    let old: Vec<String> = (1..=120).map(|n| format!("line {n}")).collect();
    let (mut editor, _) = editor_on_disk("compare-marks.md", &(old.join("\n") + "\n"));
    // Line 30 rewritten, ten lines in after line 60, lines 90 to 99 out.
    let mut new = old.clone();
    new[29] = "line thirty, rewritten".to_string();
    new.drain(89..99);
    for n in (1..=10).rev() {
        new.insert(60, format!("an added line {n}"));
    }
    let len = editor.current_buffer().char_count();
    let _ = editor
        .current_buffer_mut()
        .replace(0..len, &(new.join("\n") + "\n"));
    editor.execute(":diff").unwrap();
    assert!(editor.diff_in_view());
    assert!(!editor.diff_gutter(), "no :view-diff");
    let (cells, shown) = frame_marks(&mut editor, &config, w, h, &mut seats);
    assert!(
        cells.chars().all(|c| c == '.'),
        "off out of the box: {shown}"
    );
    editor.execute(":view-scrollbar-marks changes on").unwrap();
    // 121 lines a side, and a filler row beside each line only one side
    // has: 131 rows. The change at row 29, the added lines at 60-69, the
    // removed ones at 99-108.
    let (cells, shown) = frame_marks(&mut editor, &config, w, h, &mut seats);
    let n = cells.len();
    let span = |from: usize, to: usize| from * n / 131..=((to * n).div_ceil(131) - 1);
    let want: String = (0..n)
        .map(|cell| match cell {
            c if c == 29 * n / 131 => 'c',
            c if span(60, 70).contains(&c) => 'a',
            c if span(99, 109).contains(&c) => 'r',
            _ => '.',
        })
        .collect();
    assert_eq!(cells, want, "the new column has the keys: {shown}");
    // With the change on screen its mark is on the thumb, softer.
    editor.execute(":30").unwrap();
    for key in "zt".chars() {
        editor.on_key(Key::Char(key));
    }
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[editor.live_pane()];
    assert_eq!(
        thumb_cells(&buffer, &config, bar).chars().nth(29 * n / 131),
        Some('#'),
        "{}",
        buffer_to_text(&buffer)
    );
    assert_eq!(mark_cells(&buffer, &config, bar), want, "on the thumb");
    assert!(editor.diff_to_column(true));
    let (cells, shown) = frame_marks(&mut editor, &config, w, h, &mut seats);
    assert_eq!(cells, want, "the old column has the keys: {shown}");
    editor.execute(":view-scrollbar-marks changes off").unwrap();
    let (cells, shown) = frame_marks(&mut editor, &config, w, h, &mut seats);
    assert!(cells.chars().all(|c| c == '.'), "switched off: {shown}");
}

/// **A mark on the thumb is softer and still a mark**, in every built-in
/// theme and both moods, of every kind: half the thumb's tint takes it
/// visibly off its own colour, so the thumb reads as one band, and leaves
/// it plainly off the thumb and further still off the track.
#[test]
fn marks_on_the_thumb_stay_marks() {
    use crate::scrollbar::{colour, on_the_thumb, Mark};
    use crate::theme::{apart, Palette};
    let names = built_in_themes();
    assert!(names.len() >= 10, "{names:?}");
    let kinds = [
        Mark::Added,
        Mark::Removed,
        Mark::Changed,
        Mark::Warning,
        Mark::Listing,
        Mark::Search,
        Mark::Error,
        Mark::Selection,
    ];
    let mut short = Vec::new();
    for name in names {
        let theme = yumete_config::ThemeConfig::named(name).unwrap();
        for dark in [false, true] {
            let ink = Palette::of_theme(&theme, dark);
            let (thumb, track) = (ink.scrollbar(), ink.scrollbar_track());
            for mark in kinds {
                let (pure, soft) = (colour(mark, ink), on_the_thumb(mark, ink, true));
                let gaps = [
                    ("off its own colour", apart(soft, pure), 8.0),
                    ("off the thumb", apart(soft, thumb), 10.0),
                    ("off the track", apart(soft, track), 20.0),
                ];
                for (what, gap, least) in gaps {
                    if gap < least {
                        short.push(format!("{name} dark={dark} {mark:?} {what}: ΔE {gap:.1}"));
                    }
                }
                if apart(soft, thumb) >= apart(pure, thumb) {
                    short.push(format!("{name} dark={dark} {mark:?}: no nearer the thumb"));
                }
            }
        }
    }
    assert!(short.is_empty(), "{short:#?}");
}

/// Every built-in theme's name, as the settings panel lists them.
fn built_in_themes() -> Vec<&'static str> {
    yumete_config::settings_ui::SETTINGS
        .iter()
        .filter(|s| (s.table, s.key) == ("theme", "name"))
        .flat_map(|s| match s.kind {
            yumete_config::settings_ui::Kind::Pick(choices)
            | yumete_config::settings_ui::Kind::PickOr(choices) => choices,
            _ => &[],
        })
        .map(|c| c.word)
        .collect()
}

/// **A selection's mark is told from a search hit's and a change's**, in
/// every built-in theme and both moods: it is drawn in the caret's ink,
/// which is no accent, and stands well off the hit's azure and the diff's
/// three colours. On the thumb every mark is softened toward one tint, so
/// they stand nearer; the lines under the thumb are on the page as well,
/// where the selections themselves are drawn.
#[test]
fn a_selections_mark_is_told_from_a_hits_and_a_changes() {
    use crate::scrollbar::{on_the_thumb, Mark};
    use crate::theme::{apart, Palette};
    let others = [Mark::Added, Mark::Removed, Mark::Changed, Mark::Search];
    let names = built_in_themes();
    assert!(names.len() >= 10, "{names:?}");
    let mut near = Vec::new();
    for name in names {
        let theme = yumete_config::ThemeConfig::named(name).unwrap();
        for dark in [false, true] {
            let ink = Palette::of_theme(&theme, dark);
            for (thumb, least) in [(false, 20.0), (true, 6.0)] {
                let own = on_the_thumb(Mark::Selection, ink, thumb);
                for other in others {
                    let gap = apart(own, on_the_thumb(other, ink, thumb));
                    if gap < least {
                        near.push(format!(
                            "{name} dark={dark} thumb={thumb} {other:?}: ΔE {gap:.1}"
                        ));
                    }
                }
            }
        }
    }
    assert!(near.is_empty(), "{near:#?}");
}

/// Every `word` of the file its own selection: `%`, `s`, the word.
fn select_every(editor: &mut Editor, word: &str) {
    editor.on_key(Key::Char('%'));
    editor.on_key(Key::Char('s'));
    for c in word.chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Enter);
}

/// **The selections mark the bar while there is more than one**: a lone
/// caret marks nothing; each selection's line is marked in the cell its
/// row falls in, the ones off the page in the caret's ink and the ones on
/// it softer, on the thumb; back to one selection, the marks go, and
/// `:view-scrollbar-marks selections off` draws none.
#[test]
fn selections_mark_the_bar_while_there_is_more_than_one() {
    use crate::scrollbar::{colour, on_the_thumb, Mark};
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&harbour_lines());
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let none = ".".repeat(bar.height as usize);
    assert_eq!(
        editor.scrollbar_marks().words(),
        ["search", "listing", "selections"],
        "on out of the box"
    );
    editor.on_key(Key::Char('G'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(mark_cells(&buffer, &config, bar), none, "one caret");
    select_every(&mut editor, "harbour");
    assert_eq!(editor.selection_counter().map(|(_, n)| n), Some(7));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let cells = mark_cells(&buffer, &config, bar);
    // Seven heads, lines 17, 34 … 119, in twelve cells of 121 rows.
    let want: String = (0..bar.height as usize)
        .map(|cell| {
            match [16usize, 33, 50, 67, 84, 101, 118]
                .iter()
                .any(|l| l * 12 / 121 == cell)
            {
                true => 'h',
                false => '.',
            }
        })
        .collect();
    assert_eq!(cells, want, "{}", buffer_to_text(&buffer));
    let ink = ink(&config);
    let thumb = thumb_cells(&buffer, &config, bar);
    let inks = |on: bool| -> Vec<Color> {
        cells
            .char_indices()
            .filter(|&(n, c)| c == 'h' && (thumb.as_bytes()[n] == b'#') == on)
            .map(|(n, _)| buffer[(bar.x, bar.y + n as u16)].fg)
            .collect()
    };
    let (off, on) = (inks(false), inks(true));
    assert!(!off.is_empty() && !on.is_empty(), "{cells}\n{thumb}");
    assert!(
        off.iter().all(|&c| c == colour(Mark::Selection, ink)),
        "off the page: the caret's ink"
    );
    assert_eq!(colour(Mark::Selection, ink), ink.text(), "the caret's ink");
    assert!(
        on.iter()
            .all(|&c| c == on_the_thumb(Mark::Selection, ink, true) && !off.contains(&c)),
        "on the thumb: softer"
    );
    editor
        .execute(":view-scrollbar-marks selections off")
        .unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(mark_cells(&buffer, &config, bar), none, "the kind off");
    editor.execute(":view-scrollbar-marks selections").unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(mark_cells(&buffer, &config, bar), want, "and on again");
    editor.on_key(Key::Char(','));
    assert!(!editor.has_many_selections());
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(mark_cells(&buffer, &config, bar), none, "one selection");
}

/// **A selection's mark takes a cell an error and a search hit share**,
/// and the cells that hold a hit alone keep the hit's.
#[test]
fn a_selection_outranks_a_hit_and_an_error_in_one_cell() {
    use yumete_core::problem::Severity;
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let text: String = (1..=120)
        .map(|n| match n {
            50 | 51 | 90 => "by the lantern\n".to_string(),
            _ => format!("line {n}\n"),
        })
        .collect();
    let (mut editor, path) = editor_on_disk("selection-over-all.md", &text);
    editor.execute(":view-scrollbar-marks problems on").unwrap();
    editor.set_problems(path, "test".into(), vec![said(49, Severity::Error)]);
    search_for(&mut editor, "lantern");
    let (cells, screen) = frame_marks(&mut editor, &config, w, h, &mut seats);
    let (shared, alone) = (49 * cells.len() / 121, 89 * cells.len() / 121);
    assert_eq!(cells.chars().nth(shared), Some('e'), "{screen}");
    assert_eq!(cells.chars().nth(alone), Some('s'), "{screen}");
    // The hit copied onto the next line, and the first one primary again:
    // the caret stands in the hit, so the search still counts.
    editor.on_key(Key::Char('C'));
    editor.on_key(Key::Char('('));
    assert_eq!(editor.selection_counter(), Some((1, 2)));
    assert!(editor.search_index().is_some());
    let (cells, screen) = frame_marks(&mut editor, &config, w, h, &mut seats);
    assert_eq!(cells.chars().nth(shared), Some('h'), "{screen}");
    assert_eq!(cells.chars().nth(alone), Some('s'), "{screen}");
}

/// **Ten thousand selections are placed as two are**: every cell a head
/// falls in is marked and no other, with a stretch of the file that holds
/// none left clear — the walk goes cell by cell, not selection by
/// selection, and misses none.
#[test]
fn a_file_of_selections_marks_every_cell_one_falls_in() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let holds = |n: usize| !(4_000..7_000).contains(&n);
    let text: String = (0..10_000)
        .map(|n| match holds(n) {
            true => format!("row {n} of reed\n"),
            false => format!("row {n}\n"),
        })
        .collect();
    let (mut editor, _) = editor_on_disk("many-selections.md", &text);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    select_every(&mut editor, "reed");
    assert_eq!(editor.selection_counter().map(|(_, n)| n), Some(7_000));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let cells = bar.height as usize;
    let mut want = vec!['.'; cells];
    for line in (0..10_000).filter(|&n| holds(n)) {
        want[line * cells / 10_001] = 'h';
    }
    let want: String = want.into_iter().collect();
    assert!(want.contains('.'), "{want}");
    assert_eq!(mark_cells(&buffer, &config, bar), want);
}

/// **Resting on a selection's mark says how many selections its cell
/// holds.**
#[test]
fn a_selections_mark_says_how_many_it_holds() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let text: String = (1..=120)
        .map(|n| match n {
            95..=97 => "a gull on the mast\n".to_string(),
            _ => format!("line {n}\n"),
        })
        .collect();
    let mut editor = editor_with(&text);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    select_every(&mut editor, "gull");
    assert_eq!(editor.selection_counter().map(|(_, n)| n), Some(3));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let cells = mark_cells(&buffer, &config, bar);
    let n = cells.find('h').unwrap_or_else(|| panic!("{cells}"));
    assert_eq!(cells.matches('h').count(), 1, "{cells}");
    let (shown, screen) = rested_on_with(
        &editor,
        &config,
        no_ime(),
        (w, h),
        (bar.x, bar.y + n as u16),
    );
    assert!(shown, "a panel on the mark:\n{screen}");
    assert!(
        screen.contains(&yumete_core::say!("hover.scrollbar-selections", 3)),
        "{screen}"
    );
}

/// **The selections mark a vertical page's bar too**, along its foot.
#[test]
fn selections_mark_a_vertical_pages_bar() {
    use crate::scrollbar::{on_the_thumb, Mark};
    let config = vertical_config();
    let (w, h) = (40u16, 14u16);
    let text: String = (1..=60)
        .map(|n| match n {
            10 | 50 => "這一段裏有一隻白鷺。\n".to_string(),
            _ => format!("第{n}段寫在這裏，長短不一。\n"),
        })
        .collect();
    let mut editor = editor_with(&text);
    editor.on_key(Key::Esc);
    let mut seats = Seats::default();
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let marked = |buffer: &ratatui::buffer::Buffer| -> Vec<usize> {
        (0..bar.width as usize)
            .filter(|&n| buffer[(vertical::along_x(bar, n), bar.y)].symbol() == scrollbar::MARK)
            .collect()
    };
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    assert!(marked(&buffer).is_empty(), "one caret");
    select_every(&mut editor, "白鷺");
    assert_eq!(editor.selection_counter().map(|(_, n)| n), Some(2));
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let at = marked(&buffer);
    assert_eq!(at.len(), 2, "{}", buffer_to_text(&buffer));
    assert!(
        at[0] < bar.width as usize / 2 && at[1] > bar.width as usize / 2,
        "lines 10 and 50 of 60, from the right: {at:?}"
    );
    let ink = ink(&config);
    for n in at {
        let cell = &buffer[(vertical::along_x(bar, n), bar.y)];
        let thumb = cell.bg == ink.scrollbar();
        assert_eq!(cell.fg, on_the_thumb(Mark::Selection, ink, thumb));
    }
}

/// **A window without the keys marks no selections**: they are the keyed
/// window's, and the other keeps one caret.
#[test]
fn a_window_without_the_keys_marks_no_selections() {
    let config = bare();
    let (w, h) = (61u16, 16u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&harbour_lines());
    editor.execute(":vsplit").unwrap();
    select_every(&mut editor, "harbour");
    assert!(editor.has_many_selections());
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let live = editor.live_pane();
    for (which, bar) in areas.bars.iter().enumerate() {
        let cells = mark_cells(&buffer, &config, *bar);
        assert_eq!(
            cells.contains('h'),
            which == live,
            "window {which}: {cells}\n{}",
            buffer_to_text(&buffer)
        );
    }
}

/// **No marks while the file fits**: no thumb, and nowhere else for a
/// line to be.
#[test]
fn a_file_that_fits_has_no_marks() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let mut editor = editor_with("one harbour\ntwo\nthree harbour\n");
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    search_for(&mut editor, "harbour");
    assert!(editor.search_index().is_some());
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        ".".repeat(bar.height as usize)
    );
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        ".".repeat(bar.height as usize)
    );
}

/// **A window each, a bar each**: side by side, each bar at its own
/// window's right edge; one above the other, the same.
#[test]
fn each_window_of_a_split_has_its_own_bar() {
    let config = bare();
    ink(&config);
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    for split in [":vsplit", ":hsplit"] {
        let mut editor = editor_with(&text);
        editor.execute(split).unwrap();
        let (w, h) = (61u16, 16u16);
        let mut seats = Seats::default();
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
        assert_eq!(areas.bars.len(), 2, "{split}");
        for (pane, bar) in areas.panes.iter().zip(&areas.bars) {
            assert_eq!(
                (bar.x, bar.y, bar.width, bar.height),
                (pane.x + pane.width, pane.y, 1, pane.height),
                "{split}"
            );
            assert!(
                thumb_cells(&buffer, &config, *bar).starts_with('#'),
                "{split}: {}",
                buffer_to_text(&buffer)
            );
        }
    }
}

/// The lines the live window's last frame drew, first and last.
fn lines_shown(editor: &Editor, seats: &Seats) -> (usize, usize) {
    let (a, b) = seats[editor.live_pane()].drawn_span.expect("a frame");
    let rope = editor.current_buffer().rope();
    (
        rope.char_to_line(a),
        rope.char_to_line(b.min(rope.len_chars())),
    )
}

/// Whether the caret's line is among the lines drawn.
fn caret_shown(editor: &Editor, seats: &Seats) -> bool {
    let (first, last) = lines_shown(editor, seats);
    (first..=last).contains(&editor.cursor_line())
}

/// **Dragging one window's thumb scrolls that window and no other**, the
/// same buffer in both or not: the scroll's row aim belongs to the
/// window that scrolled, and a window drawn beside it keeps its page.
#[test]
fn dragging_one_windows_thumb_leaves_the_other_window_where_it_was() {
    let config = bare();
    ink(&config);
    let (w, h) = (81u16, 12u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    for same in [true, false] {
        let mut seats = Seats::default();
        let mut editor = two_windows_framed(same, &config, (w, h), &mut seats);
        let mut pointer = Pointer::default();
        let live = editor.live_pane();
        let other = 1 - live;
        let before = spans(&seats, 2);
        let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[live];
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", bar.x, bar.y + bar.height / 2),
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        centred_frame(&mut editor, &config, w, h, &mut seats);
        let after = spans(&seats, 2);
        assert_ne!(
            after[live], before[live],
            "same buffer {same}: the dragged window scrolls"
        );
        assert_eq!(
            after[other], before[other],
            "same buffer {same}: the other window keeps its page"
        );
    }
}

/// **The thumb dragged to the foot of its bar shows the end** — the
/// page `G` shows, the thumb at the bottom — and dragged back up, the
/// top; the caret is kept on the page as `C-e` keeps it, and a drag
/// that started on the bar picks out nothing, the release ends it.
#[test]
fn dragging_the_thumb_scrolls_from_end_to_end() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 11u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(thumb_cells(&buffer, &config, bar), "##.......");
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", bar.x, bar.y),
    );
    assert_eq!(
        lines_shown(&editor, &seats).0,
        0,
        "a press on the thumb moves nothing"
    );
    // Down past the bar's foot, and across the text on the way.
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", 3, bar.y + 4),
    );
    centred_frame(&mut editor, &config, w, h, &mut seats);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, bar.y + bar.height + 3),
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        ".......##",
        "{}",
        buffer_to_text(&buffer)
    );
    let last = editor.current_buffer().rope().len_lines() - 1;
    assert_eq!(
        lines_shown(&editor, &seats),
        (last - 8, last),
        "a full page, ending on the last line"
    );
    assert!(caret_shown(&editor, &seats), "the caret on the page");
    let (from, to) = editor.selection();
    assert!(to - from <= 1, "nothing picked out: {from}..{to}");
    // Back up to the top.
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, 0),
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(thumb_cells(&buffer, &config, bar), "##.......");
    assert_eq!(lines_shown(&editor, &seats).0, 0);
    assert!(caret_shown(&editor, &seats));
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", bar.x, 0),
    );
    assert!(pointer.bar.is_none(), "let go");
    // A drag after the release is a drag in the text again.
    let before = lines_shown(&editor, &seats);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, bar.y + 8),
    );
    centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(lines_shown(&editor, &seats), before, "no thumb held");
}

/// **The thumb keeps the cell it was taken by under the pointer**, and
/// a press off the thumb jumps it to stand centred on the press, from
/// where the drag carries on.
#[test]
fn the_thumb_keeps_its_grab_and_a_press_off_it_jumps() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 11u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    for keymap in ["helix", "vim"] {
        let mut editor = editor_with(&text);
        editor.execute(&format!(":keymap {keymap}")).unwrap();
        let mut seats = Seats::default();
        let mut pointer = Pointer::default();
        let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
        centred_frame(&mut editor, &config, w, h, &mut seats);
        // Taken by its second cell and dragged four down.
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + 1),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", bar.x, bar.y + 5),
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(
            thumb_cells(&buffer, &config, bar),
            "....##...",
            "{keymap}: the second cell under the pointer:\n{}",
            buffer_to_text(&buffer)
        );
        assert!(caret_shown(&editor, &seats), "{keymap}");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", bar.x, bar.y + 5),
        );
        // A press on the thumb where it stands moves nothing.
        let shown = lines_shown(&editor, &seats);
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + 4),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", bar.x, bar.y + 4),
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(
            lines_shown(&editor, &seats),
            shown,
            "{keymap}: a press on the thumb"
        );
        // A press below it: centred on the press.
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + 7),
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(
            thumb_cells(&buffer, &config, bar),
            "......##.",
            "{keymap}: jumped:\n{}",
            buffer_to_text(&buffer)
        );
        // …and held there: one up takes it one up.
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", bar.x, bar.y + 6),
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(thumb_cells(&buffer, &config, bar), ".....##..", "{keymap}");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", bar.x, bar.y + 6),
        );
        // A press above it, at the top cell: the top.
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y),
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(thumb_cells(&buffer, &config, bar), "##.......", "{keymap}");
        assert_eq!(lines_shown(&editor, &seats).0, 0, "{keymap}");
    }
}

/// **A click after the bar has scrolled moves the caret, not the
/// page**: the row the scroll left the caret on does not hold the
/// clicked line to it.
#[test]
fn a_click_after_the_bar_leaves_the_page() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 23u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=80).map(|n| format!("line {n:02}\n")).collect();
    for keymap in ["helix", "vim"] {
        let mut editor = editor_with(&text);
        editor.execute(&format!(":keymap {keymap}")).unwrap();
        let mut seats = Seats::default();
        let mut pointer = Pointer::default();
        let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
        centred_frame(&mut editor, &config, w, h, &mut seats);
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + 12),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", bar.x, bar.y + 12),
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        let shown = lines_shown(&editor, &seats);
        assert!(shown.0 > 0, "{keymap}: scrolled");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", 2, 11),
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(lines_shown(&editor, &seats), shown, "{keymap}");
        assert_eq!(editor.cursor_line(), shown.0 + 11, "{keymap}");
    }
}

/// **A click on the text still puts the caret there**, and a drag from
/// the text still picks out a range; while the whole file fits the bar
/// has no thumb and a press on it does nothing.
#[test]
fn the_text_takes_clicks_beside_the_bar() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 11u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let at = text_at(&editor, &config, size, &seats, button("down", 2, 3)).expect("a character");
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", 2, 3),
    );
    assert_eq!(editor.cursor(), at);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", 5, 6),
    );
    let (from, to) = editor.selection();
    assert!(to - from > 1, "a range: {from}..{to}");
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", 5, 6),
    );
    let mut short = editor_with("one\ntwo\n");
    let mut seats = Seats::default();
    centred_frame(&mut short, &config, w, h, &mut seats);
    let bar = page_areas(&short, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let caret = short.cursor();
    left_button(
        &mut short,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", bar.x, bar.y + 5),
    );
    left_button(
        &mut short,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, bar.y + 7),
    );
    assert!(pointer.bar.is_none(), "no thumb to hold");
    assert_eq!(short.cursor(), caret);
}

/// **A press on another window's bar gives that window the keys**, as
/// a click on its text does, and scrolls that window only; side by side
/// and one above the other.
#[test]
fn a_press_on_another_windows_bar_scrolls_that_window() {
    let config = bare();
    ink(&config);
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    for split in [":vsplit", ":hsplit"] {
        let mut editor = editor_with(&text);
        editor.execute(split).unwrap();
        let (w, h) = (61u16, 16u16);
        let size = Some(ratatui::layout::Size::new(w, h));
        let mut seats = Seats::default();
        let mut pointer = Pointer::default();
        centred_frame(&mut editor, &config, w, h, &mut seats);
        let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
        let live = editor.live_pane();
        let other = 1 - live;
        let leaves = editor.windows().leaves();
        let bar = areas.bars[other];
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + bar.height - 1),
        );
        assert_eq!(
            editor.live_window(),
            leaves[other],
            "{split}: the keys go to it"
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let moved = thumb_cells(&buffer, &config, bar);
        assert!(
            moved.ends_with('#') && !moved.starts_with('#'),
            "{split}: {moved}\n{}",
            buffer_to_text(&buffer)
        );
        assert!(
            thumb_cells(&buffer, &config, areas.bars[live]).starts_with('#'),
            "{split}: the first window stays"
        );
        assert_eq!(seats[live].top.line, 0, "{split}");
        assert!(seats[other].top.line > 0, "{split}");
    }
}

/// **Two pages side by side scroll as one spread** by their one bar: at
/// its foot the second page ends on the document's last row.
#[test]
fn the_spreads_bar_scrolls_the_spread() {
    let config = bare();
    ink(&config);
    let (w, h) = (101u16, 7u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=50).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", bar.x, bar.y),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, bar.y + bar.height - 1),
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        "....#",
        "{}",
        buffer_to_text(&buffer)
    );
    let rope = editor.current_buffer().rope();
    assert_eq!(
        seats[0].top.line,
        rope.len_lines() - 10,
        "ten rows to the spread, the last of them the last line"
    );
    assert!(caret_shown(&editor, &seats));
}

/// **The caret after a row that fills the page stands in the
/// scrollbar's column**: no empty row opens for it, and `A` on such a
/// row puts the caret in the window's last column, on the row's own row.
#[test]
fn the_caret_after_a_full_row_stands_in_the_scrollbars_column() {
    let config = bare();
    ink(&config);
    let (w, h) = (21u16, 6u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&format!("{}\nnext\n", "x".repeat(20)));
    editor.on_key(Key::Char('A'));
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        caret,
        Position::new(20, 0),
        "in the column, on the row:\n{}",
        buffer_to_text(&buffer)
    );
    assert_eq!(
        row_text(&buffer, 1).trim_end(),
        "next",
        "no row opened for it"
    );
    editor.on_key(Key::Esc);
    editor.execute(":view-scrollbar off").unwrap();
    // Without the column the row is one cell wider, so fill it again.
    let mut editor = editor_with(&format!("{}\nnext\n", "x".repeat(21)));
    editor.set_scrollbar(false);
    editor.on_key(Key::Char('A'));
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        caret,
        Position::new(0, 1),
        "off: a row of its own:\n{}",
        buffer_to_text(&buffer)
    );
}

/// A vertical page's bar read from its first cell, the right, to its
/// last: `#` the thumb, `.` the track, ` ` neither.
fn along_cells(buffer: &ratatui::buffer::Buffer, config: &Config, bar: Rect) -> String {
    let palette = ink(config);
    (0..bar.width as usize)
        .map(|n| match buffer[(vertical::along_x(bar, n), bar.y)].bg {
            bg if bg == palette.scrollbar() => '#',
            bg if bg == palette.scrollbar_track() => '.',
            _ => ' ',
        })
        .collect()
}

/// Paragraphs enough to fill several vertical pages.
fn long_vertical_text() -> String {
    (1..=60)
        .map(|n| format!("第{n}段寫在這裏，長短不一。\n"))
        .collect()
}

/// **A vertical page keeps its scrollbar along its foot**: the pane's
/// last row, the spare one below a full 縱, so no 縱 is shortened; the
/// thumb starts at the right, where the text begins, and stands at the
/// left once the page has reached the end; a document on one page has
/// the track alone; `:view-scrollbar off` gives the row back to nothing.
#[test]
fn a_vertical_page_keeps_its_scrollbar_along_its_foot() {
    let config = vertical_config();
    let (w, h) = (40u16, 14u16);
    let mut editor = editor_with(&long_vertical_text());
    editor.set_layout(WritingLayout::Vertical);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let (pane, bar) = (areas.panes[0], areas.bars[0]);
    assert_eq!(
        bar,
        Rect::new(pane.x, pane.y + pane.height - 1, pane.width, 1),
        "the foot row, inside the pane"
    );
    assert_eq!(areas.with_bar(0), pane, "nothing beside it");
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(&editor, &config);
    let rows = vertical::Metrics::new(&config, pane.height, lines, look).zong_len;
    assert_eq!(
        rows,
        pane.height as usize - 1,
        "the 縱 as long as before: the bar takes the spare row"
    );

    let mut seats = Seats::default();
    editor.on_key(Key::Esc);
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let at_start = along_cells(&buffer, &config, bar);
    assert!(
        at_start.starts_with('#') && at_start.ends_with('.'),
        "{at_start}\n{}",
        buffer_to_text(&buffer)
    );
    assert!(seats[0].held > 1, "the page says how many 縱 it held");
    editor.on_key(Key::Char('G'));
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let at_end = along_cells(&buffer, &config, bar);
    assert!(
        at_end.ends_with('#') && at_end.starts_with('.'),
        "{at_end}\n{}",
        buffer_to_text(&buffer)
    );

    let mut short = editor_with("短短一段。");
    let buffer = vertical_frame(&mut short, &config, w, h, &mut Seats::default());
    assert_eq!(
        along_cells(&buffer, &config, bar),
        ".".repeat(bar.width as usize),
        "fits: the track alone"
    );

    short.execute(":view-scrollbar off").unwrap();
    let areas = page_areas(&short, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(areas.bars[0].width, 0, "off: no bar");
}

/// **A search's hits mark a vertical page's bar**, placed as its thumb
/// is, and resting on a mark says what its cell holds.
#[test]
fn search_hits_mark_a_vertical_pages_bar_and_say_so() {
    let config = vertical_config();
    let (w, h) = (40u16, 14u16);
    let text: String = (1..=60)
        .map(|n| match n {
            45 => "這一段藏着燈塔兩個字。\n".to_string(),
            _ => format!("第{n}段寫在這裏，長短不一。\n"),
        })
        .collect();
    let mut editor = editor_with(&text);
    editor.on_key(Key::Esc);
    let mut seats = Seats::default();
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    search_for(&mut editor, "燈塔");
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let marked: Vec<usize> = (0..bar.width as usize)
        .filter(|&n| buffer[(vertical::along_x(bar, n), bar.y)].symbol() == scrollbar::MARK)
        .collect();
    assert_eq!(
        marked.len(),
        1,
        "one hit, one mark\n{}",
        buffer_to_text(&buffer)
    );
    let n = marked[0];
    assert!(
        n > bar.width as usize / 2,
        "line 45 of 60, past the middle from the right: {n}"
    );
    let (shown, screen) = rested_on_with(
        &editor,
        &config,
        no_ime(),
        (w, h),
        (vertical::along_x(bar, n), bar.y),
    );
    assert!(shown, "a panel on the mark:\n{screen}");
    assert!(
        screen.contains(&yumete_core::say!("hover.scrollbar")),
        "{screen}"
    );
    let (shown, _) = rested_on_with(
        &editor,
        &config,
        no_ime(),
        (w, h),
        (vertical::along_x(bar, 0), bar.y),
    );
    assert!(!shown, "an unmarked cell says nothing");
}

/// **A press at the left end of a vertical page's bar turns the page to
/// the document's end**, the caret pushed onto the page, and dragging
/// the thumb back to the right turns it back to the start.
#[test]
fn a_vertical_pages_bar_turns_the_page() {
    let config = vertical_config();
    let (w, h) = (40u16, 14u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let mut editor = editor_with(&long_vertical_text());
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", bar.x, bar.y),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", bar.x, bar.y),
    );
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let len = editor.current_buffer().rope().len_chars();
    let (a, b) = seats[0].drawn_span.expect("a frame");
    assert!(
        a > 0 && b >= len,
        "the page shows the end: {a}..{b} of {len}\n{}",
        buffer_to_text(&buffer)
    );
    assert!(
        (a..=b).contains(&editor.cursor()),
        "the caret is on the page"
    );
    assert!(along_cells(&buffer, &config, bar).ends_with('#'));

    let right = bar.x + bar.width - 1;
    let (at, _) = held_bar(&mut editor, &config, size, &mut seats)
        .map(|held| held.thumb)
        .expect("a thumb");
    let x = vertical::along_x(bar, at);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", x, bar.y),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", right, bar.y),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", right, bar.y),
    );
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        seats[0].drawn_span.map(|(a, _)| a),
        Some(0),
        "back at the start\n{}",
        buffer_to_text(&buffer)
    );
    assert!(along_cells(&buffer, &config, bar).starts_with('#'));
}

/// **What a mark says stands clear of the status line and the command
/// row**: resting on a mark near the bar's foot, the panel goes above the
/// pointer when it does not fit between it and the status line.
#[test]
fn a_marks_words_keep_off_the_status_line() {
    let config = bare();
    let (w, h) = (40u16, 14u16);
    let text: String = (1..=120)
        .map(|n| match n % 4 {
            0 => format!("row {n} holds the lantern\n"),
            _ => format!("row {n} plain\n"),
        })
        .collect();
    let mut editor = editor_with(&text);
    let mut seats = Seats::default();
    ink(&config);
    centred_frame(&mut editor, &config, w, h, &mut seats);
    search_for(&mut editor, "lantern");
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let (plain, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let marked: Vec<u16> = (bar.y..bar.y + bar.height)
        .filter(|&y| plain[(bar.x, y)].symbol() == scrollbar::MARK)
        .collect();
    assert_eq!(
        marked.len(),
        bar.height as usize,
        "a mark in every cell:\n{}",
        buffer_to_text(&plain)
    );
    let mut t = std::time::Instant::now();
    seats
        .hover
        .configure(true, std::time::Duration::from_millis(500));
    for y in marked {
        seats.hover.moved(Some((bar.x, y)), t);
        t += std::time::Duration::from_millis(500);
        seats.hover.tick(t);
        let (hovered, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let screen = buffer_to_text(&hovered);
        assert!(seats.hover.on_screen(), "a panel on row {y}:\n{screen}");
        assert!(
            screen.contains(&yumete_core::say!("hover.scrollbar")),
            "{screen}"
        );
        assert_eq!(
            status_line(&hovered),
            status_line(&plain),
            "the status line as it was, the pointer on row {y}:\n{screen}"
        );
        assert_eq!(
            command_line(&hovered),
            command_line(&plain),
            "the command row as it was, the pointer on row {y}:\n{screen}"
        );
        t += std::time::Duration::from_millis(500);
    }
}
