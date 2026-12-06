//! The horizontal page: wrapping, the measure, centred pages and spreads,
//! sideways scrolling, margins, paragraph indents and focus.

use super::*;

/// With `:view-wrap` (off) the page follows the caret off the right edge
/// (Feature #221).
///
/// A paragraph is then one row of whatever length it happens to be, and
/// a window showing its first screenful and nothing else would let `gl`
/// walk the cursor to the end of the line into writing that is never drawn.
#[test]
fn the_page_scrolls_sideways_to_keep_the_caret_on_it() {
    let mut editor = editor_with("abcdefghijklmnopqrstuvwxyz");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor.set_soft_wrap(false);
    let config = bare();

    // At the head of the line the page is not scrolled at all.
    let (buffer, at) = render_caret(&editor, &config, 10, 4);
    assert!(row_text(&buffer, 0).starts_with("abcdefghij"));
    assert_eq!(at.map(|p| p.x), Some(0));

    // `gl` — the end of the line, twenty-six columns along a ten-column
    // window.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('l'));
    // On the `z`, which is 25 — not `26, "past the last character"`,
    // which would be writing #382 down rather than catching it.
    assert_eq!(editor.cursor(), 25, "on the last character");
    let (buffer, at) = render_caret(&editor, &config, 10, 4);
    assert_eq!(
        row_text(&buffer, 0).trim_end(),
        // Ten columns of writing, `q` through `z`: the caret stands *on*
        // the `z`, not one past it (#382), so the window ends on a
        // character instead of on nothing.
        "qrstuvwxyz",
        "the tail of the line, not its head"
    );
    assert_eq!(at.map(|p| p.x), Some(9), "the caret is on the page");

    // …and back: `gh` is the head of the line, and the page comes with it.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('h'));
    let (buffer, at) = render_caret(&editor, &config, 10, 4);
    assert!(row_text(&buffer, 0).starts_with("abcdefghij"));
    assert_eq!(at.map(|p| p.x), Some(0));
}

/// One column at a time, not a screenful.
///
/// A caret walking along a long line should not make the whole page slide
/// out from under the reader every tenth character.
#[test]
fn the_page_slides_by_the_one_column_it_needs() {
    let mut editor = editor_with("abcdefghijklmnopqrstuvwxyz");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_soft_wrap(false);
    let config = bare();
    for _ in 0..10 {
        editor.on_key(Key::Char('l'));
    }
    let (buffer, at) = render_caret(&editor, &config, 10, 4);
    assert_eq!(row_text(&buffer, 0).trim_end(), "bcdefghijk");
    assert_eq!(at.map(|p| p.x), Some(9));
}

/// **`:view-pages-horizontal 2`: two pages, one text running through
/// them**. The right page starts where the left one ends,
/// the cursor walks on into it, a click there lands in its text, and a
/// window too narrow for two pages of thirty cells gets one.
/// **With a row of air above every row, the caret stays on a page**:
/// with readings and two pages the scroll must not count one tall page,
/// since each page drops a row whose reading does not fit — or the caret
/// ends on neither page. An odd page height leaves each page one spare
/// screen row.
#[test]
fn the_caret_stays_on_a_page_when_rows_take_two() {
    let text: String = (1..=40).map(|n| format!("line{n:02}\n")).collect();
    let config = Config::default();
    let _ = ink(&config);
    let w = 90u16;
    let (h, page) = (10u16..20)
        .map(|h| {
            let mut editor = editor_with(&text);
            editor.set_pages_horizontal(2);
            (
                h,
                page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).panes[0],
            )
        })
        .find(|(_, page)| page.height % 2 == 1)
        .expect("an odd page height");
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    editor.execute(":view-margin always").unwrap();
    settle_the_pages(&mut editor, &config, page);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let per_page = page.height as usize / 2;
    for _ in 0..2 * per_page {
        editor.on_key(Key::Char('j'));
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
    }
    let caret = caret_of(&mut terminal, &config);
    let buffer = terminal.backend().buffer().clone();
    let line: String = (0..w)
        .map(|x| buffer[(x, caret.y)].symbol().to_string())
        .collect();
    let want = format!("line{:02}", 2 * per_page + 1);
    assert!(
        line.contains(&want),
        "the caret's row shows {want}: {line:?}"
    );
}

/// **Only the page the caret is on slides sideways**: with the caret at
/// the end of a long unwrapped line on the right page, the left page
/// keeps its text and the right page, where the caret is, moves.
#[test]
fn only_the_caret_page_slides_sideways() {
    // A table row is never wrapped, pages or not: what runs past the edge
    // is reached sideways.
    let mut text: String = (1..=12).map(|n| format!("line{n:02}\n")).collect();
    text.push_str("| a | b |\n|---|---|\n");
    for _ in 0..12 {
        text.push_str(&format!("| {} | end |\n", "x".repeat(150)));
    }
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    let config = Config::default();
    let _ = ink(&config);
    let (w, h) = (90u16, 10u16);
    let page = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).panes[0];
    settle_the_pages(&mut editor, &config, page);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    // Walked, not jumped, to line 15, a table row past the left page's
    // rows (a jump lands mid-chain, on the left page's last row).
    assert!(page.height < 14, "line 15 is on the right page");
    for _ in 0..14 {
        editor.on_key(Key::Char('j'));
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
    }
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('l'));
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let caret = caret_of(&mut terminal, &config);
    let buffer = terminal.backend().buffer().clone();
    let [left, right] = horizontal_pages(&editor, &config, page)[..] else {
        panic!("two pages")
    };
    let row = |r: Rect, y: u16| -> String {
        (r.x..r.x + r.width)
            .map(|x| buffer[(x, y)].symbol().to_string())
            .collect()
    };
    assert!(
        row(left, left.y).contains("line"),
        "the left page keeps its text: {:?}",
        row(left, left.y)
    );
    assert!(
        caret.x >= right.x && caret.x < right.x + right.width,
        "the caret is drawn on the right page: {caret:?}"
    );
    let shown: String = (left.y..left.y + left.height)
        .map(|y| row(right, y))
        .collect();
    assert!(
        shown.contains("end"),
        "the right page slid to the line's end"
    );
}

#[test]
fn two_horizontal_pages_carry_one_text_left_to_right() {
    let text: String = (1..=40).map(|n| format!("line{n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    let config = Config::default();
    let _ = ink(&config);
    let (w, h) = (90u16, 10u16);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let page = areas.panes[0];
    assert_eq!(horizontal_pages(&editor, &config, page).len(), 2);
    settle_the_pages(&mut editor, &config, page);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut frame_of = |editor: &Editor, seats: &mut Seats| {
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), seats, None))
            .unwrap();
        let caret = caret_of(&mut terminal, &config);
        (terminal.backend().buffer().clone(), caret)
    };
    let (buffer, _) = frame_of(&editor, &mut seats);
    let right = horizontal_pages(&editor, &config, page)[1];
    let first_right: String = (right.x..right.x + right.width)
        .map(|x| buffer[(x, right.y)].symbol().to_string())
        .collect();
    let rows = page.height as usize;
    assert!(
        first_right.contains(&format!("line{:02}", rows + 1)),
        "the right page goes on from the left one: {first_right:?}"
    );
    // The cursor walks on into the right page, one frame a key.
    let mut furthest = 0;
    let mut last = buffer;
    for _ in 0..rows + 2 {
        editor.on_key(Key::Char('j'));
        let (buffer, caret) = frame_of(&editor, &mut seats);
        furthest = furthest.max(caret.x);
        last = buffer;
    }
    assert!(
        furthest >= right.x,
        "the caret reached the right page: x {furthest}"
    );
    let shown: String = (right.x..right.x + right.width)
        .map(|x| last[(x, right.y)].symbol().to_string())
        .collect();
    let shown_line = shown
        .split("line")
        .nth(1)
        .and_then(|tail| tail.get(..2))
        .and_then(|n| n.parse::<usize>().ok())
        .expect("a line on the right page's first row")
        - 1;
    // A click on the right page's first row is that row's line.
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: right.x + right.width - 4,
        row: right.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    let at = text_at(&editor, &config, Some((w, h).into()), &seats, mouse).expect("a character");
    let line = editor.current_buffer().rope().char_to_line(at);
    assert_eq!(
        line, shown_line,
        "the click lands on the line drawn there: {shown:?}"
    );
    // Too narrow for two pages of thirty cells: one.
    let narrow = Rect::new(0, 0, 50, 8);
    assert_eq!(horizontal_pages(&editor, &config, narrow).len(), 1);
}

/// **The margins split the spare width, the odd cell to the right**, and
/// a block wider than the room has none.
#[test]
fn a_centred_block_splits_the_spare_width_odd_cell_right() {
    assert_eq!(centred_margin(60, 20), 20, "even spare: equal margins");
    assert_eq!(
        centred_margin(61, 20),
        20,
        "odd spare: the right margin takes the odd cell"
    );
    assert_eq!(centred_margin(20, 20), 0, "no spare");
    assert_eq!(
        centred_margin(15, 20),
        0,
        "narrower than the block: no margin"
    );
}

/// **`:view-wrap-width 20` stands the text in the middle of the window**,
/// its line numbers with it; the status line keeps the whole width;
/// `:view-centre` off puts it back against the left edge, and with no
/// width set nothing moves.
#[test]
fn a_page_at_a_measure_stands_centred_with_its_numbers() {
    let text = "one two three four five six seven eight nine ten\nshort\n";
    let mut config = bare();
    // Sixty for the page once the scrollbar has the last column.
    let (w, h) = (61u16, 8u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(text);
    editor.execute(":view-wrap-width 20").unwrap();
    assert!(editor.centre(), "on out of the box");
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(20),
        "no gutter: (60 - 20) / 2:\n{}",
        buffer_to_text(&buffer)
    );
    let status = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).status;
    assert_eq!(
        (status.x, status.width),
        (0, w),
        "the status line is the window's width"
    );
    // Numbers on: a gutter of three goes with the text, and the block of
    // 23 leaves 37, eighteen on the left and the odd cell on the right.
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(18),
        "the number leads the block:\n{}",
        buffer_to_text(&buffer)
    );
    assert_eq!(buffer[(18, 0)].symbol(), "1");
    assert_eq!(
        first_ink(&buffer, 1),
        Some(21),
        "a wrapped row starts past the gutter"
    );
    // Off: back to the left edge.
    editor.execute(":view-centre").unwrap();
    assert!(!editor.centre());
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(0),
        "left aligned:\n{}",
        buffer_to_text(&buffer)
    );
    // On again, and no width: nothing to centre.
    editor.execute(":view-centre on").unwrap();
    editor.execute(":view-wrap-width 0").unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(0),
        "the window's width:\n{}",
        buffer_to_text(&buffer)
    );
    // Narrower than the width: no margin.
    editor.execute(":view-wrap-width 80").unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(0),
        "no room for a margin:\n{}",
        buffer_to_text(&buffer)
    );
}

/// **The caret is drawn on its character and a click lands on the
/// character under it**, margins and all: a click in the left margin is
/// the row's first character, one in the right margin is on the row, and
/// `j` walks the rows the page drew.
#[test]
fn a_centred_page_maps_the_caret_and_clicks_through_its_margins() {
    let text = "one two three four five six seven eight nine ten\nshort\n";
    let config = bare();
    let (w, h) = (61u16, 8u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(text);
    editor.execute(":view-wrap-width 20").unwrap();
    // 61 - 20 = 41: twenty on the left, twenty-one on the right.
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(first_ink(&buffer, 0), Some(20));
    assert_eq!(
        caret,
        Position::new(20, 0),
        "the caret on the first character"
    );
    for _ in 0..8 {
        editor.on_key(Key::Char('l'));
    }
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(editor.cursor(), 8, "on `three`");
    assert_eq!(
        (caret.x, caret.y),
        (28, 0),
        "drawn on it:\n{}",
        buffer_to_text(&buffer)
    );
    editor.on_key(Key::Char('j'));
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let row: String = (0..w)
        .map(|x| buffer[(x, 1)].symbol().to_string())
        .collect();
    assert_eq!(caret.y, 1, "`j` goes down one drawn row");
    assert!(
        caret.x >= 20 && caret.x < 40,
        "inside the column: {caret:?} {row:?}"
    );
    let rope = editor.current_buffer().rope().clone();
    let under = |x: u16, y: u16| {
        text_at(
            &editor,
            &config,
            Some((w, h).into()),
            &seats,
            left_click(x, y),
        )
    };
    let at = under(28, 0).expect("a character");
    assert_eq!(rope.char(at), 't', "a click on `three` lands on it");
    assert_eq!(
        under(3, 0),
        Some(0),
        "the left margin is the row's first character"
    );
    let end = under(w - 2, 0).expect("the right margin is on the row");
    assert_eq!(rope.char_to_line(end), 0);
    assert!(end > at, "past the click inside the row: {end}");
    let word = row.trim_start().split(' ').next().unwrap().to_string();
    let first_of_row = rope.to_string().find(&word).unwrap();
    assert_eq!(
        under(5, 1),
        Some(first_of_row),
        "the left margin of a wrapped row is that row's start: {row:?}"
    );
}

/// **Each window centres in its own width**: two side by side, the same
/// text, each with its own two margins.
#[test]
fn windows_side_by_side_each_centre_in_their_own_width() {
    let config = bare();
    let mut editor = editor_with("one two three four five six seven eight nine ten\n");
    editor.execute(":view-wrap-width 20").unwrap();
    editor.execute(":vsplit").unwrap();
    let (w, h) = (101u16, 8u16);
    let mut seats = Seats::default();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(areas.panes.len(), 2, "side by side");
    for pane in &areas.panes {
        let from = (pane.x..pane.x + pane.width)
            .find(|&x| !buffer[(x, pane.y)].symbol().trim().is_empty());
        assert_eq!(
            from,
            Some(pane.x + centred_margin(pane.width, 20)),
            "a window {} wide at {}:\n{}",
            pane.width,
            pane.x,
            buffer_to_text(&buffer)
        );
    }
}

/// **Two pages at a measure are one spread, centred as one**: each page
/// its gutter and the measure wide, the gap between them, the margins
/// either side.
#[test]
fn two_pages_at_a_measure_are_centred_as_one_spread() {
    let text: String = (1..=40).map(|n| format!("line{n:02}\n")).collect();
    let config = bare();
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    editor.execute(":view-wrap-width 30").unwrap();
    let page = Rect::new(0, 0, 100, 8);
    let [left, right] = horizontal_pages(&editor, &config, page)[..] else {
        panic!("two pages")
    };
    // 30 + 2 + 30 = 62 of 100: nineteen cells either side.
    assert_eq!(left, Rect::new(19, 0, 30, 8));
    assert_eq!(right.x, 19 + 30 + PAGE_GAP, "the gap between them");
    assert_eq!(
        right.x + right.width,
        100,
        "the last page keeps the window's right edge"
    );
    editor.execute(":view-centre off").unwrap();
    assert_eq!(
        horizontal_pages(&editor, &config, page)[0].x,
        0,
        "off: from the left edge"
    );
}

/// A 漢字 the scroll cuts in half is drawn as air, not as half a 字.
#[test]
fn a_character_split_by_the_scroll_becomes_a_blank() {
    let mut editor = editor_with(&"字".repeat(20));
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_soft_wrap(false);
    let config = bare();
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('l'));
    // The caret rests on the twentieth 字, columns 38 and 39, and the whole
    // of it is brought into a window nine columns wide, its second half
    // too. The cut then falls at column 31, inside a 字.
    let (buffer, caret) = render_caret(&editor, &config, 9, 4);
    assert_eq!(caret.map(|p| p.x), Some(7), "the caret's 字 is on the page");
    assert_eq!(at(&buffer, 0, 0), " ", "the half 字 is air");
    assert_eq!(at(&buffer, 1, 0), "字", "and the whole ones follow it");
}

#[test]
fn the_measure_is_tinted_and_never_ruled() {
    let mut editor = editor_with(&"字".repeat(30));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    config.editor.tint_past = 20;
    let tint = Some(ink(&config).at(yumete_config::rung::BAND));
    // The measure is twenty columns of *writing*; with the gutter off it is
    // also cell twenty, which is what makes the coordinates below readable.
    assert_eq!(config.editor.line_numbers, LineNumbers::None);

    // Soft wrap on: the text past the measure is tinted — which is what
    // somebody breaking long sentences by hand is looking for — and there
    // is no line, because the edge of the tint already is one.
    let buffer = render_wrapped(&mut editor, &config, 40, 8);
    assert_ne!(buffer[(18, 0)].style().bg, tint, "before the measure");
    assert_eq!(buffer[(20, 0)].style().bg, tint, "past it");
    assert_ne!(at(&buffer, 20, 0), "│", "no line while it wraps");

    // Wrap off: still the tint, and still no line — in the cells the text
    // does not fill as well as in those it does.
    editor.set_soft_wrap(false);
    let buffer = render_wrapped(&mut editor, &config, 40, 8);
    assert!(
        (0..8).all(|y| at(&buffer, 20, y) != "│"),
        "no line with wrap off either"
    );
    assert_eq!(
        buffer[(20, 4)].style().bg,
        tint,
        "the blank past it is tinted"
    );
    assert_ne!(
        buffer[(18, 4)].style().bg,
        tint,
        "the blank before it is not"
    );

    // The measure is counted in writing, not in cells: turning the gutter
    // on moves the tint over rather than eating twenty columns of text.
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let buffer = render_wrapped(&mut editor, &config, 40, 8);
    let gutter = gutter_width(
        editor.current_buffer().line_count(),
        LineNumbers::Absolute,
        false,
    );
    assert_eq!(buffer[(20 + gutter as u16, 4)].style().bg, tint);
    assert_ne!(buffer[(18 + gutter as u16, 4)].style().bg, tint);
}

/// `:view-wrap 50` then `:view-wrap off` must not leave a rule down the
/// middle of the page with the writing running straight through it.
///
/// The measure is kept on purpose — `:view-wrap` on its own has to be able to
/// put it back — but a measure nothing is folded at is not a margin, and
/// the furniture that says 「the paper ends here」 is not drawn.
#[test]
fn a_measure_wrapping_stopped_at_rules_nothing() {
    let mut editor = editor_with(&"字".repeat(30));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    // Nothing configured: every mark on this page comes from `:view-wrap-width 20`.
    assert_eq!(config.editor.tint_past, 0);
    let tint = Some(ink(&config).at(yumete_config::rung::BAND));

    // Centred, as out of the box: ten cells of margin either side of
    // the twenty, both in the tint — in the forty the window keeps once
    // its scrollbar has the last column.
    editor.execute("view-wrap-width 20").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 41, 8);
    assert_eq!(buffer[(30, 0)].style().bg, tint, "the measure is in force");
    assert_eq!(
        buffer[(5, 0)].style().bg,
        tint,
        "on the left of the centred page too"
    );
    assert_eq!(
        at(&buffer, 10, 0),
        "字",
        "which starts after the left margin"
    );

    // `:view-wrap` (off): the rows are not folded at twenty, so nothing on
    // the page may claim they are — no margin, and the page against the
    // left edge again.
    editor.execute("view-wrap").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 41, 8);
    assert_ne!(buffer[(20, 0)].style().bg, tint, "no margin past it");
    assert_ne!(buffer[(5, 0)].style().bg, tint, "nor before it");
    assert_eq!(at(&buffer, 0, 0), "字", "nothing to centre");
    assert!(
        (0..8).all(|y| at(&buffer, 20, y) != "│"),
        "and no rule at it"
    );

    // …and `:view-wrap` alone puts the measure — and its margin — back.
    editor.execute("view-wrap").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 41, 8);
    assert_eq!(buffer[(30, 0)].style().bg, tint, "the number was kept");
}

/// **`w` 走五檔：1/10 → 2/10 → 3/10 → 4/10 → 5/10**。
///
/// Warning: **寬度只看檔位，不是「攤開到剛好讀得下最長那一條」**：最長那一行通常比
/// 下限短，clamp 就落回下限，`w` 十次有九次沒反應。面板自身不能改變側欄的寬度，
/// 它只是借用了側欄這個容器。
#[test]
fn w_walks_the_five_widths_and_wraps() {
    let mut editor = editor_with("那年冬天");
    let config = Config::default();
    let dir = std::env::temp_dir().join(format!("yumete-wide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("洞庭湖之舊硯臺.md"), "# 一\n").unwrap();
    editor.open_sidebar_at(&dir);

    // 80 欄窗口：1/10 ＝ 8、2/10 ＝ 16、3/10 ＝ 24、4/10 ＝ 32、5/10 ＝ 40。裏面那一堵牆
    // 畫在最後一欄上，所以它的座標是寬度減一。
    let inner = |editor: &Editor| -> u16 {
        let buffer = render_with(editor, &config, no_ime(), 80, 12);
        (0..80u16)
            .rfind(|&x| is_rule(&buffer, x, 1))
            .expect("a rule somewhere")
    };
    assert_eq!(inner(&editor), 23, "出廠 3/10");
    for want in [31, 39, 7, 15, 23] {
        editor.on_key(Key::Char('w'));
        assert_eq!(inner(&editor), want, "下一檔");
    }

    // 攤到 5/10（40 欄）讀得下整個名字——這是寬檔存在的理由。
    for _ in 0..2 {
        editor.on_key(Key::Char('w'));
    }
    let buffer = render_with(&editor, &config, no_ime(), 80, 12);
    let rule = inner(&editor);
    let name: String = (1..rule)
        .map(|x| at(&buffer, x, 1))
        .collect::<String>()
        .replace(' ', "");
    assert!(
        name.contains("洞庭湖之舊硯臺"),
        "the whole name is readable: {name:?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_measure_set_by_hand_folds_the_rows_and_leaves_a_margin() {
    let mut editor = editor_with(&"字".repeat(30));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    let tint = Some(ink(&config).at(yumete_config::rung::BAND));
    // No configured tint: the measure is the only thing saying where the
    // page ends.
    assert_eq!(config.editor.tint_past, 0);

    // Against the left edge, so the margin is all on the right.
    editor.execute("view-centre off").unwrap();
    editor.execute("view-wrap-width 20").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 40, 8);

    // Twenty columns is ten 字, so the eleventh is on the second row.
    assert_eq!(at(&buffer, 0, 1), "字", "folded at the measure");
    assert_eq!(at(&buffer, 20, 0), " ", "and nothing written past it");

    // The margin is a region, not a scattering: every cell past the
    // measure is tinted, on rows that reach it and rows that do not.
    assert_ne!(buffer[(19, 0)].style().bg, tint, "inside the measure");
    assert_eq!(buffer[(20, 0)].style().bg, tint, "the first cell past it");
    assert_eq!(buffer[(38, 0)].style().bg, tint, "out to the scrollbar");
    assert_eq!(
        buffer[(39, 0)].style().bg,
        Some(ink(&config).scrollbar_track()),
        "the bar's column is its track"
    );
    assert_eq!(buffer[(20, 5)].style().bg, tint, "and down the empty rows");

    // Giving the window back takes the margin with it.
    editor.execute("view-wrap-width 0").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 40, 8);
    assert_ne!(buffer[(20, 0)].style().bg, tint);
    assert_eq!(at(&buffer, 20, 0), "字", "the row runs the full width");
}

#[test]
fn the_indent_moves_the_cursor_as_well_as_the_page() {
    // The renderer wrapped with the indent and every motion wrapped
    // without it, so `j` and `k` landed on the character under a column
    // nobody was looking at, and a click was two cells off.
    let mut editor = editor_with("甲\n\n一二三四五六七八\n");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_indent(2);
    editor.set_soft_wrap(true);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    // About the rows the indent makes, not where scrolloff puts the page.
    config.editor.scrolloff = 0;
    // Eight cells: two go to the indent, so the first row holds three 字
    // and the rows under it hold four. Read from the *first* paragraph,
    // where the cursor is not standing — the one it is standing in is
    // shown as the file has it, flush and with its blank line back.
    let buffer = render_wrapped(&mut editor, &config, 8, 8);
    assert_eq!(at(&buffer, 0, 1), " ");
    assert_eq!(at(&buffer, 2, 1), "一");
    assert_eq!(at(&buffer, 0, 2), "四", "the second row starts flush");
    // Down into it, and it opens: no indent, and the blank line above it
    // is drawn again.
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('j'));
    let buffer = render_wrapped(&mut editor, &config, 8, 8);
    assert_eq!(at(&buffer, 0, 2), "一", "the paragraph being stood in");
    // …and the second `j` stepped one *visual* row inside it: open, eight
    // cells hold four 字, so the row under 一 begins at 五.
    assert_eq!(
        editor.current_buffer().rope().char(editor.cursor()),
        '五',
        "one row down, same column"
    );
}

#[test]
fn a_paragraph_opens_two_squares_in_on_the_page() {
    // A Chinese paragraph is marked by an indent of two 字, and the blank
    // line it replaces costs a whole row.
    let mut editor = editor_with("那年冬天很冷。\n# 第一章\n窗外落着雪。\n");
    editor.set_indent(2);
    // …off the first paragraph, which is shown as the file has it while
    // the cursor is standing in it.
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('j'));
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(at(&buffer, 0, 0), " ");
    assert_eq!(at(&buffer, 1, 0), " ");
    assert_eq!(at(&buffer, 2, 0), "那", "two squares, then the paragraph");
    // A heading carries its own leading structure and is not pushed right.
    assert_eq!(at(&buffer, 0, 1), "#");
    // The caret sits on the first character, not in the indent.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    assert_eq!(
        yumete_core::wrap::column_of(
            editor.current_buffer().rope(),
            editor.cursor(),
            yumete_core::wrap::Measure::plain(40).with_indent(2)
        ),
        2
    );
}

#[test]
fn the_indent_takes_the_blank_line_off_the_page() {
    // Both marks at once is the one thing no typesetter does: the file
    // keeps the blank line (it is what makes it a paragraph in Markdown),
    // the page shows the indent instead. The numbers then run 1, 3, 5 —
    // which is the file's own numbering, not a renumbering.
    let mut editor = editor_with("第一段\n\n第二段\n\n第三段\n");
    editor.set_indent(2);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::Absolute;
    let buffer = render(&editor, &config, 40, 8);
    let row = |y: u16| row_text(&buffer, y).trim_end().to_string();
    assert!(row(0).ends_with("第一段"), "{:?}", row(0));
    assert!(row(1).ends_with("第二段"), "{:?}", row(1));
    assert!(row(2).ends_with("第三段"), "{:?}", row(2));
    assert!(row(0).starts_with('1'), "{:?}", row(0));
    assert!(
        row(1).starts_with('3'),
        "the file's own numbers: {:?}",
        row(1)
    );
    assert!(row(2).starts_with('5'), "{:?}", row(2));

    // `j` steps over it rather than onto it — a row nobody can see is not
    // a row the cursor may rest on.
    editor.on_key(Key::Char('j'));
    assert_eq!(editor.cursor_line(), 2, "j landed on the folded blank line");

    // With no indent the page is the file again.
    editor.set_indent(0);
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(row_text(&buffer, 1).trim_end(), "2");
}

/// 疏排 on the horizontal page: a row of air above every row.
#[test]
fn an_always_margin_keeps_a_row_of_air_across_the_page() {
    let mut editor = editor_with("那年冬天。\n雪一直下。\n山路斷了。\n");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.command_line = false;
    let rows = |editor: &Editor| -> Vec<String> {
        let b = render(editor, &config, 30, 10);
        (0..b.area.height)
            .map(|y| {
                (0..b.area.width)
                    .map(|x| at(&b, x, y))
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    };
    // The factory margin: nothing to read, so the rows are against each other.
    assert!(rows(&editor)[1].contains("雪"), "{:?}", rows(&editor));

    editor.execute(":view-margin always").unwrap();
    let loose = rows(&editor);
    assert!(loose[0].trim().is_empty(), "a row of air first: {loose:?}");
    assert!(loose[1].contains("那"), "{loose:?}");
    assert!(loose[2].trim().is_empty(), "and between them: {loose:?}");
    assert!(loose[3].contains("雪"), "{loose:?}");

    // …and the caret follows the page it is drawn on.
    editor.on_key(Key::Char('j'));
    let (_, caret) = render_caret(&editor, &config, 30, 10);
    assert_eq!(caret.map(|p| p.y), Some(3), "the second row is drawn at 3");

    editor.execute(":view-margin dense").unwrap();
    assert!(rows(&editor)[1].contains("雪"));
}

/// 焦點模式: the 段 being written keeps the page's ink and the rest of it
/// stands back a rung — the same recession a peeked pane is drawn at.
#[test]
fn focus_stands_the_rest_of_the_page_back_and_leaves_the_paragraph_lit() {
    let mut editor = editor_with("第一段。\n第二段。\n第三段。\n");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    config.editor.show_segmentation = false;
    editor.on_key(Key::Char('j'));

    let lit = render_wrapped(&mut editor, &config, 30, 8);
    // Warning: **Past the caret** — its block is painted into the page, so the
    // cell it stands on carries the block's ink, not the row's.
    let ink =
        |b: &ratatui::buffer::Buffer, y: u16| style_at(b, &config, 0, y).fg.unwrap_or(Color::Reset);
    // Nothing is stood back until it is asked for.
    assert_eq!(ink(&lit, 0), ink(&lit, 1), "{:?}", ink(&lit, 0));

    editor.execute(":view-focus").unwrap();
    let focused = render_wrapped(&mut editor, &config, 30, 8);
    // The cursor's own 段 is drawn exactly as it was.
    assert_eq!(ink(&focused, 1), ink(&lit, 1));
    // The others are not, and they are the *same* other — one rung, not a
    // gradient away from the cursor.
    assert_ne!(ink(&focused, 0), ink(&lit, 0));
    assert_eq!(ink(&focused, 0), ink(&focused, 2));

    editor.execute(":view-focus").unwrap();
    let again = render_wrapped(&mut editor, &config, 30, 8);
    assert_eq!(ink(&again, 0), ink(&lit, 0));
}

/// …and on a page whose ground the reader kept.
///
/// `[theme] ground = "terminal"` leaves the writing with no colour of its
/// own, so swapping palettes moves nothing: `:view-focus` said 「開」 in the
/// status line and drew an identical page. Standing a row back has to name
/// the ink out loud, which is what 縱書 has always done.
#[test]
fn focus_is_not_a_no_op_on_a_page_that_kept_the_terminal_ground() {
    let mut editor = editor_with("第一段。\n第二段。\n第三段。\n");
    let mut config = Config::default();
    config.theme.ground = yumete_config::Ground::Terminal;
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    config.editor.show_segmentation = false;
    editor.on_key(Key::Char('j'));

    let lit = render_wrapped(&mut editor, &config, 30, 8);
    // Warning: **Past the caret** — see the twin test above.
    let ink =
        |b: &ratatui::buffer::Buffer, y: u16| style_at(b, &config, 0, y).fg.unwrap_or(Color::Reset);
    // The reader's own ink, on the reader's own ground.
    assert_eq!(ink(&lit, 0), ratatui::style::Color::Reset);

    editor.execute(":view-focus").unwrap();
    let focused = render_wrapped(&mut editor, &config, 30, 8);
    // The cursor's 段 is still the reader's ink — that is the promise the
    // setting makes — and the rest of the page is now a colour.
    assert_eq!(ink(&focused, 1), ratatui::style::Color::Reset);
    assert_ne!(ink(&focused, 0), ratatui::style::Color::Reset);
    assert_eq!(
        ink(&focused, 0),
        ink(&focused, 2),
        "one rung, not a gradient"
    );
}

/// The same, set vertically — where the unit is the 縱 the 段 is written
/// down, and a paragraph that wraps keeps every 縱 it wraps into.
#[test]
fn focus_lights_the_whole_paragraph_even_where_it_wraps() {
    // Two paragraphs, the first long enough to need two 縱 at this height.
    let mut editor = editor_with(&format!("{}\n短。\n", "長".repeat(12)));
    let mut config = vertical_config();
    config.editor.command_line = false;
    // A one-cell gap, which the factory page does not have (`:view-margin`).
    config.editor.zong_gap = 1;
    editor.execute(":view-focus").unwrap();
    let buffer = render_vertical(&mut editor, &config, 20, 8);

    // The cursor is in the first paragraph, which wraps: the rightmost two
    // 縱 are both it, and both are lit.
    //
    // Warning: **not the cursor's own cell.** The block is painted as two
    // explicit colours rather than as `Modifier::REVERSED`
    // (see `Palette::reversed`), so the cell the cursor stands on says the
    // cursor's ink, not the paragraph's. Ask the slot below it — same 縱,
    // same 段, no block on it.
    let ink = |x: u16, y: u16| buffer[(x, y)].fg;
    assert_eq!(at(&buffer, 18, 1), "長");
    assert_eq!(at(&buffer, 15, 0), "長", "the same 段, wrapped");
    assert_eq!(
        ink(18, 1),
        ink(15, 0),
        "a wrap point is not a unit of writing"
    );
    // The next paragraph is another one, and stands back.
    assert_eq!(at(&buffer, 12, 0), "短");
    assert_ne!(ink(12, 0), ink(18, 1));
}

/// **`PAN.INS` 下，整扇面板退後一步，只剩正在打字的那一行亮着**：把左邊欄中
/// 除了輸入框外的其他字灰掉，人就立馬知道自己在 insert 模式。
///
/// 走的是挑選器開着時正文退後的同一支 `stand_back`。
#[test]
fn the_panel_stands_back_except_the_box_being_typed_in() {
    let mut editor = editor_with("那年冬天很冷。\n");
    let config = Config::default();
    editor.execute(":search").unwrap();

    // 面板開出來就在 `PAN.INS`；`Esc` 退到 `PAN.NOR`。
    assert_eq!(editor.mode(), Mode::Field, "開出來就能打字");
    let typing = render(&editor, &config, 80, 24);
    editor.on_key(Key::Esc);
    assert_ne!(editor.mode(), Mode::Field);
    let resting = render(&editor, &config, 80, 24);

    // Warning: **比的是兩個標籤，不是整行。** 框裏那一段底色本來就隨模式變
    // （「三檔底色」：沒選中是中間色、選中是白、insert 是全黑），拿它比就分
    // 不出「退後了」和「換了一檔底色」。標籤在框外面，兩個模式下本該一模一樣。
    let find_one = |want: char| {
        (0..24u16)
            .flat_map(|y| (0..24u16).map(move |x| (x, y)))
            .find(|&(x, y)| at(&resting, x, y) == want.to_string())
            .unwrap_or_else(|| panic!("面板上找不到「{want}」"))
    };
    // 「位置」那一行是開關那一列的，在搜索框下面——該退後。
    let (x, y) = find_one('位');
    assert_ne!(
        resting[(x, y)].style(),
        typing[(x, y)].style(),
        "「位置」那一行沒退後"
    );
    // Warning: **亮着的是那個框，不是那一行**。
    // 「搜: 」這個標籤和那一行兩頭的邊條都該跟着退後——人要找的是「我在哪個
    // 框裏打字」，標籤不是框。認後面那個冒號：面板的標題也是「搜索」。
    let (x, y) = (0..24u16)
        .flat_map(|y| (0..24u16).map(move |x| (x, y)))
        .find(|&(x, y)| at(&resting, x, y) == "搜" && at(&resting, x + 2, y) == ":")
        .expect("找得到「搜: 」那一行");
    assert_ne!(
        resting[(x, y)].style(),
        typing[(x, y)].style(),
        "「搜: 」那個標籤沒退後"
    );

    // 框本身沒退後。Warning: **不能拿兩個模式的樣式相比**——框裏那一段底色本來
    // 就隨模式變（「三檔底色」）。退後是**往紙色混**，而打字態那一檔比紙還
    // 暗，所以「仍然比紙暗」就說明沒被混過。
    let ink = crate::theme::Palette::of(&config);
    let Color::Rgb(pr, pg, pb) = ink.paper() else {
        panic!("主題的紙色該是 RGB")
    };
    let paper = pr as u32 + pg as u32 + pb as u32;
    let box_at = (x + 3..24)
        .find(|&x| !at(&typing, x, y).trim().is_empty())
        .expect("標籤後面是那個框");
    let Some(Color::Rgb(r, g, b)) = typing[(box_at, y)].style().bg else {
        panic!("框的底色該是 RGB")
    };
    assert!(
        r as u32 + g as u32 + b as u32 <= paper,
        "框被往紙色拉亮了，也就是跟着退後了"
    );
}

/// 焦點模式 dims the writing, not the page's furniture.
///
/// The 縱書 number band is the page's own — it is painted before any 縱 is
/// drawn and stays where it is — so the digits standing on it have to stay
/// too. Dimmed against a band that did not move, a stood-back 縱's number
/// measured 1.39:1.
#[test]
fn focus_leaves_the_number_band_where_it_is_digits_and_all() {
    let mut editor = editor_with("第一段。\n第二段。\n第三段。\n");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    config.editor.line_number_fill = true;
    config.editor.command_line = false;

    let lit = render_vertical(&mut editor, &config, 30, 12);
    editor.execute(":view-focus").unwrap();
    let focused = render_vertical(&mut editor, &config, 30, 12);

    // The band's rows are above the text; find the one carrying a digit on
    // a 縱 that is not the cursor's.
    // Warning: **Not the last row.** The status line carries digits too
    // (`Ln 1, Col 1`), and scanning the whole frame would make which
    // columns are found depend on how the status line happens to be laid
    // out — #394 (whole fields giving way on a narrow window) moves them,
    // and this test has nothing to do with the status line.
    let digit = |b: &ratatui::buffer::Buffer, x: u16| {
        (0..b.area.height.saturating_sub(1))
            .find(|&y| b[(x, y)].symbol().chars().any(|c| c.is_ascii_digit()))
            .map(|y| (b[(x, y)].fg, b[(x, y)].bg))
    };
    // The rightmost 縱 is the cursor's; the next 縱 leftward is not.
    let columns: Vec<u16> = (0..lit.area.width)
        .filter(|&x| digit(&lit, x).is_some())
        .collect();
    let x = columns[columns.len() - 2];
    assert!(digit(&lit, x).is_some(), "a number is on the band");
    assert_eq!(
        digit(&focused, x),
        digit(&lit, x),
        "the band and its digits both stay"
    );
}

/// `never` spends every column on writing: the 稿紙 ticks, which buy a cell
/// beside every 縱, have nowhere to go. The gap between 縱 is **not** one of
/// the things it takes — that is `zong_gap`, zero here so the ticks are the
/// whole difference being measured.
/// **窄到放不下八格的時候，一個字都不許丟**。
///
/// Warning: `set_wrap_width` 的 `.max(MIN_WRAP_WIDTH)` 若排在 `.min(available)` 後面，
/// 正文欄不到八格的時候按八格折、只畫得下五格——**中間那幾個字一格都沒畫，也
/// 走不到**（軟折行開着，沒有橫向滾動）。八格的窗口上三十六個字母會丟十二個。
#[test]
fn a_window_too_narrow_to_wrap_in_still_shows_every_character() {
    let config = Config::default();
    let all = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    for width in 8u16..=14 {
        let mut editor = editor_with(&format!("{all}\n"));
        let shot = frame_to_text(
            &mut editor,
            &config,
            &ImeSession::empty(Scheme::LINGMING),
            width,
            24,
            None,
        );
        for c in all.chars() {
            assert!(shot.contains(c), "{width} 欄下 {c} 沒畫出來：\n{shot}");
        }
    }
}

#[test]
fn a_long_paragraph_continues_on_the_next_row() {
    let mut editor = Editor::new();
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏秋冬春夏")
        .expect("the fixture buffer is writable");
    let buf = render_wrapped(&mut editor, &wrap_config(), 8, 5);
    assert_eq!(row_text(&buf, 0), "春夏秋冬");
    assert_eq!(row_text(&buf, 1), "春夏秋冬");
    assert_eq!(row_text(&buf, 2).trim_end(), "春夏");
}

#[test]
fn without_wrapping_the_tail_of_a_paragraph_is_clipped() {
    let mut editor = Editor::new();
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏秋冬春夏")
        .expect("the fixture buffer is writable");
    editor.set_soft_wrap(false);
    let buf = render_wrapped(&mut editor, &wrap_config(), 8, 5);
    assert_eq!(row_text(&buf, 0), "春夏秋冬");
    assert_eq!(row_text(&buf, 1).trim(), "");
}

#[test]
fn j_walks_the_rows_the_reader_sees() {
    let mut editor = Editor::new();
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏秋冬")
        .expect("the fixture buffer is writable");
    let config = wrap_config();
    render_wrapped(&mut editor, &config, 8, 5);
    // One paragraph, two rows: `j` from the first character lands under it
    // rather than at the end of the buffer.
    editor.on_key(Key::Char('j'));
    assert_eq!(editor.cursor(), 4);
    editor.on_key(Key::Char('k'));
    assert_eq!(editor.cursor(), 0);
}

#[test]
fn a_wrapped_paragraph_scrolls_by_row_not_by_paragraph() {
    let mut editor = Editor::new();
    // One paragraph of forty 漢字: five rows at width sixteen, in a
    // terminal that can show three of them.
    let text: String = "春夏秋冬".repeat(10);
    editor
        .current_buffer_mut()
        .insert(0, &text)
        .expect("the fixture buffer is writable");
    let config = wrap_config();
    for _ in 0..8 {
        editor.on_key(Key::Char('j'));
    }
    let buf = render_wrapped(&mut editor, &config, 16, 4);
    // The cursor left the first row behind, so the page did too — which is
    // impossible when a page is anchored at a paragraph.
    assert_eq!(editor.cursor_line(), 0);
    assert!(row_text(&buf, 0).contains('春'));
    let mut terminal = Terminal::new(TestBackend::new(16, 4)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut viewport, None))
        .unwrap();
    let at = caret_of(&mut terminal, &config);
    assert!(at.y < 3, "the caret stays on the page, was at row {}", at.y);
}

/// 疏排 and a reading over a paragraph that wraps: the row of air is bought
/// for every row, and a row bought has to be a row drawn.
///
/// `rows_on_screen` spends the screen row — the mouse, the scroll and the
/// caret are placed off it — so the painter must ask the same thing, not
/// `reading_line`. On the **tail** of a wrapped line that has ruby
/// somewhere on it the two disagree: the group is drawn over the row its
/// base begins on, so the tail's answer is 「nothing to draw」 and its air
/// row is never pushed. Everything below it then sits one row higher than
/// the page believes, and a click lands a line off.
/// `:view-margin`'s four answers, across the page: a line with a reading
/// **on its first row only**, wrapped into two, then a line with none.
#[test]
fn view_margin_decides_which_rows_buy_the_row_above() {
    use yumete_cjk::Margin;
    let rows = |margin: Margin| -> Vec<String> {
        let mut editor =
            editor_with("<ruby>永<rt>ㄩㄥˇ</rt></ruby>和九年歲在癸丑暮春之初\n後面一行");
        // About the text's own cells: no scrollbar's column.
        editor.set_scrollbar(false);
        let mut config = Config::default();
        config.editor.line_numbers = yumete_config::LineNumbers::None;
        config.editor.command_line = false;
        editor.set_margin(margin);
        let buffer = render_with_ruby(&mut editor, &config, 16, 10);
        (0..buffer.area.height)
            .map(|y| row_text(&buffer, y).trim_end().to_string())
            .take_while(|r| !r.contains("NORMAL"))
            .collect()
    };
    let head = |r: Vec<String>, n: usize| r.into_iter().take(n).collect::<Vec<_>>();
    assert_eq!(
        head(rows(Margin::Never), 3),
        ["永和九年歲在癸丑", "暮春之初", "後面一行"],
        "no row above anything, reading and all"
    );
    assert_eq!(
        head(rows(Margin::Dense), 4),
        ["ㄩㄥˇ", "永和九年歲在癸丑", "暮春之初", "後面一行"],
        "only the row the reading is over"
    );
    assert_eq!(
        head(rows(Margin::Loose), 5),
        ["ㄩㄥˇ", "永和九年歲在癸丑", "", "暮春之初", "後面一行"],
        "both rows of the read line; the unread line keeps none"
    );
    assert_eq!(
        head(rows(Margin::Always), 6),
        ["ㄩㄥˇ", "永和九年歲在癸丑", "", "暮春之初", "", "後面一行"],
        "every row"
    );
}

#[test]
fn a_loose_page_keeps_its_air_over_the_tail_of_a_read_paragraph() {
    let mut editor = editor_with("<ruby>永<rt>ㄩㄥˇ</rt></ruby>和九年歲在癸丑暮春之初\n後面一行");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.command_line = false;
    editor.execute(":view-margin always").unwrap();
    let buffer = render_with_ruby(&mut editor, &config, 16, 10);
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| row_text(&buffer, y).trim_end().to_string())
        .collect();
    assert_eq!(
        &rows[..6],
        ["ㄩㄥˇ", "永和九年歲在癸丑", "", "暮春之初", "", "後面一行",],
        "air over the tail as well as over the head: {rows:#?}"
    );
    // …and the caret is placed off the same count, so a page that lost the
    // row would put it on the wrong line of the terminal.
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('j'));
    let (_, caret) = render_caret(&editor, &config, 16, 10);
    assert_eq!(caret.map(|p| p.y), Some(5), "{rows:#?}");
}
