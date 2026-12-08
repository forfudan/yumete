//! The heading path: the one row at the top of a Markdown or Typst window
//! that names the headings its caret is under.

use super::*;

/// The cells of `rect`'s first row, as text.
fn row_in(buffer: &ratatui::buffer::Buffer, rect: Rect) -> String {
    let mut out = String::new();
    let mut x = rect.x;
    while x < rect.x + rect.width {
        let symbol = buffer[(x, rect.y)].symbol();
        out.push_str(symbol);
        x += grapheme_width(symbol).max(1) as u16;
    }
    out.trim_end().to_string()
}

/// A book of three levels with long titles, a line of prose before its
/// first heading and enough under each to scroll.
fn harbour_book() -> String {
    let mut text = String::from("卷首的一行話。\n\n");
    text.push_str("# 第二卷 霧中的渡口與往來的船隻\n\n霧。\n\n");
    text.push_str("## 第七章 守燈人講起他年輕時候的事\n\n燈。\n\n");
    text.push_str("### 第3節 潮水退去以後留在灘上的東西\n\n");
    for n in 1..=30 {
        text.push_str(&format!("灘上的第{n}件。\n\n"));
    }
    text.push_str("## 第八章 船\n\n船。\n");
    text
}

/// `editor` with the path row on, as `:view-heading-path on` leaves it.
fn with_the_path(text: &str) -> Editor {
    let mut editor = editor_with(text);
    editor.execute(":view-heading-path on").unwrap();
    editor
}

/// Put the caret on the first line holding `word`.
fn go_to(editor: &mut Editor, word: &str) {
    let text = editor.current_buffer().text();
    let line = text
        .lines()
        .position(|l| l.contains(word))
        .unwrap_or_else(|| panic!("no {word:?}"));
    editor.execute(&format!(":{}", line + 1)).unwrap();
}

/// **The row is the window's first, and one row always**: off, a window's
/// writing starts at its top; on, the row is taken off the writing as the
/// status line is — the scrollbar's column with it — and where the caret
/// stands changes what the row says and never where anything is.
#[test]
fn the_path_takes_one_row_off_the_top_of_the_window() {
    let config = bare();
    let (w, h) = (80u16, 16u16);
    let mut editor = editor_with(&harbour_book());
    let all = Rect::new(0, 0, w, h);
    let off = page_areas(&editor, &config, all, 0);
    assert_eq!(off.paths[0].height, 0, "off out of the box");
    editor.execute(":view-heading-path").unwrap();
    assert!(editor.heading_path(), "the bare command turns it on");
    let on = page_areas(&editor, &config, all, 0);
    assert_eq!(
        on.paths[0],
        Rect::new(off.panes[0].x, off.panes[0].y, w, 1),
        "the window's first row, its whole width"
    );
    assert_eq!(
        on.panes[0],
        Rect {
            y: off.panes[0].y + 1,
            height: off.panes[0].height - 1,
            ..off.panes[0]
        }
    );
    assert_eq!(
        (on.bars[0].y, on.bars[0].height),
        (on.panes[0].y, on.panes[0].height),
        "the scrollbar is the writing's"
    );
    assert_eq!(on.lines, off.lines, "the status line where it was");
    let mut seats = Seats::default();
    let mut said = Vec::new();
    for word in ["卷首", "霧。", "燈。", "第9件", "第30件", "船。"] {
        go_to(&mut editor, word);
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let now = page_areas(&editor, &config, all, 0);
        assert_eq!(
            (now.paths[0], now.panes[0], now.bars[0]),
            (on.paths[0], on.panes[0], on.bars[0]),
            "{word}: nothing moves"
        );
        said.push(row_in(&buffer, on.paths[0]));
    }
    assert_eq!(said[0], "", "blank before the first heading");
    assert_eq!(said[1], " 第二卷 霧中的渡口與往來的船隻");
    assert_eq!(
        said[2],
        " 第二卷 霧中的渡口與往來的船隻 › 第七章 守燈人講起他年輕時候的事"
    );
    assert_eq!(said[3], said[4], "the same section, scrolled");
    assert_eq!(
        said[5], " 第二卷 霧中的渡口與往來的船隻 › 第八章 船",
        "a chapter closes the section before it"
    );
    editor.execute(":view-heading-path off").unwrap();
    assert_eq!(page_areas(&editor, &config, all, 0).panes, off.panes);
}

/// **A path wider than the window is shortened on its one row**: at 80
/// columns the two levels above the innermost are cut on their right, at
/// 64 further, and at 40 they give way to one `…`; the innermost stays
/// whole while it fits, and the row keeps a blank cell at each end.
#[test]
fn a_long_path_is_fitted_to_80_64_and_40_columns() {
    let config = bare();
    let wants = [
        (
            80u16,
            " 第二卷 霧中的渡口與… › 第七章 守燈人講起他… › 第3節 潮水退去以後留在灘上的東西",
        ),
        (
            64,
            " 第二卷 霧中… › 第七章 守燈… › 第3節 潮水退去以後留在灘上的東西",
        ),
        (40, " … › 第3節 潮水退去以後留在灘上的東西"),
    ];
    for (w, want) in wants {
        let mut editor = with_the_path(&harbour_book());
        go_to(&mut editor, "第9件");
        let mut seats = Seats::default();
        let (buffer, _) = centred_frame(&mut editor, &config, w, 16, &mut seats);
        let row = page_areas(&editor, &config, Rect::new(0, 0, w, 16), 0).paths[0];
        let said = row_in(&buffer, row);
        assert_eq!(said, want, "{w} columns");
        assert!(yumete_cjk::str_width(&said) < w as usize, "{w} columns");
        assert_eq!(
            row_in(
                &buffer,
                Rect {
                    y: row.y + 1,
                    ..row
                }
            )
            .trim(),
            row_text(&buffer, row.y + 1).trim(),
            "one row: the writing starts under it"
        );
    }
}

/// **The levels above the innermost are quiet and the innermost is in its
/// own level's colour**, all on the page's ground.
#[test]
fn the_innermost_heading_is_in_its_levels_colour() {
    let config = bare();
    let (w, h) = (100u16, 16u16);
    let mut editor = with_the_path(&harbour_book());
    go_to(&mut editor, "第9件");
    let mut seats = Seats::default();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let ink = ink(&config);
    let row = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).paths[0];
    let seat = &seats[0].path;
    assert_eq!(seat.len(), 3, "a seat a heading");
    for (n, heading) in seat.iter().enumerate() {
        let cell = &buffer[(heading.cells.0, row.y)];
        let want = match n {
            2 => markup::heading_style(3, ink).fg.unwrap(),
            _ => ink.quiet(),
        };
        assert_eq!(cell.fg, want, "level {n}");
        assert_eq!(Some(cell.bg), ink.page().bg, "level {n}: the page's ground");
    }
    // The mark between two levels is quiet too.
    let between = &buffer[(seat[0].cells.1 + 1, row.y)];
    assert_eq!(between.symbol(), "\u{203a}");
    assert_eq!(between.fg, ink.quiet());
}

/// **A Typst window's path reads its `=` headings**, and a heading written
/// with an underline is one in Markdown.
#[test]
fn typst_and_underlined_headings_make_a_path() {
    let config = bare();
    let (w, h) = (60u16, 12u16);
    let all = Rect::new(0, 0, w, h);
    let mut seats = Seats::default();
    let mut typst = with_the_path("= 潮汐表 <tides>\n\n說明。\n\n== 春季\n\n數字。\n");
    typst.execute(":syntax typst").unwrap();
    go_to(&mut typst, "數字");
    let (buffer, _) = centred_frame(&mut typst, &config, w, h, &mut seats);
    let row = page_areas(&typst, &config, all, 0).paths[0];
    assert_eq!(row_in(&buffer, row), " 潮汐表 › 春季");

    let mut setext = with_the_path(
        "海邊的集子\n=========\n\n開頭。\n\n夜航\n----\n\n```\n# 不是標題\n```\n\n字。\n",
    );
    go_to(&mut setext, "字。");
    let (buffer, _) = centred_frame(&mut setext, &config, w, h, &mut Seats::default());
    let row = page_areas(&setext, &config, all, 0).paths[0];
    assert_eq!(row_in(&buffer, row), " 海邊的集子 › 夜航");
}

/// **A 縱書 window keeps the same row**, written across its top as its
/// status line is written across its foot, and the 縱 stand under it.
#[test]
fn a_vertical_window_writes_its_path_across_its_top() {
    let config = vertical_config();
    let (w, h) = (60u16, 16u16);
    let all = Rect::new(0, 0, w, h);
    let mut editor = with_the_path("# 渡口\n\n霧起的時候沒有船。\n\n## 守燈人\n\n他把燈點上。\n");
    editor.set_layout(WritingLayout::Vertical);
    go_to(&mut editor, "他把燈");
    let mut seats = Seats::default();
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let areas = page_areas(&editor, &config, all, 0);
    let (row, pane) = (areas.paths[0], areas.panes[0]);
    assert_eq!((row.height, row.width), (1, w), "one row, the whole width");
    assert_eq!(pane.y, row.y + 1, "the page under it");
    assert_eq!(row_in(&buffer, row), " 渡口 › 守燈人");
    // The page is vertical: its first 縱 holds the title's characters one
    // under another, at the right, below the row.
    let column: String = (pane.y..pane.y + 4)
        .map(|y| row_text(&buffer, y))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !row_text(&buffer, pane.y).contains("渡口"),
        "not written across:\n{column}"
    );
    assert!(buffer_to_text(&buffer).contains('渡'), "the page is drawn");
}

/// **Each window of a split has its own row and its own path**: side by
/// side or one above the other, the window without the keys says where its
/// own caret is.
#[test]
fn each_window_of_a_split_has_its_own_path() {
    let config = bare();
    for split in [":vsplit", ":hsplit"] {
        let (w, h) = (100u16, 24u16);
        let all = Rect::new(0, 0, w, h);
        let mut editor =
            with_the_path("# 北岸\n\n霜。\n\n## 麥田\n\n風。\n\n# 南岸\n\n## 稻田\n\n雨。\n");
        go_to(&mut editor, "風。");
        editor.execute(split).unwrap();
        go_to(&mut editor, "雨。");
        let mut seats = Seats::default();
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let areas = page_areas(&editor, &config, all, 0);
        assert_eq!(areas.paths.len(), 2, "{split}");
        let live = editor.live_pane();
        for (which, (row, pane)) in areas.paths.iter().zip(&areas.panes).enumerate() {
            assert_eq!(
                (row.x, row.y + 1, row.height),
                (pane.x, pane.y, 1),
                "{split}: window {which}"
            );
            let want = match which == live {
                true => " 南岸 › 稻田",
                false => " 北岸 › 麥田",
            };
            assert_eq!(
                row_in(&buffer, *row),
                want,
                "{split}: window {which}\n{}",
                buffer_to_text(&buffer)
            );
        }
    }
}

/// **No row where there is no path to write**: zen, plain text, a program,
/// a comparison in two columns, a preview of either kind, and a window with
/// no row of writing to spare.
#[test]
fn zen_plain_text_code_and_previews_keep_no_row() {
    let config = bare();
    let all = Rect::new(0, 0, 100, 24);
    let rows = |editor: &Editor, area: Rect| -> Vec<u16> {
        page_areas(editor, &config, area, 0)
            .paths
            .iter()
            .map(|r| r.height)
            .collect()
    };
    let mut editor = with_the_path("# 渡口\n\n霧。\n");
    assert_eq!(rows(&editor, all), [1]);
    editor.execute(":view-zen").unwrap();
    assert_eq!(rows(&editor, all), [0], "zen is the page alone");
    let (buffer, _) = centred_frame(&mut editor, &config, 100, 24, &mut Seats::default());
    assert!(
        !buffer_to_text(&buffer).contains("\u{203a}"),
        "and draws none"
    );
    editor.execute(":view-zen off").unwrap();
    assert_eq!(rows(&editor, all), [1]);
    assert_eq!(
        rows(&editor, Rect::new(0, 0, 100, 2)),
        [0],
        "a window of one row of writing keeps it for the writing"
    );
    editor.execute(":syntax text").unwrap();
    assert_eq!(rows(&editor, all), [0], "plain text");
    let (mut code, _) = editor_on_disk("tide.rs", "fn tide() {}\n");
    code.execute(":view-heading-path on").unwrap();
    assert_eq!(rows(&code, all), [0], "a program");

    let (mut compared, _) = editor_on_disk("tide-table.md", "# 渡口\n\n霧。\n");
    compared.execute(":view-heading-path on").unwrap();
    assert_eq!(rows(&compared, all), [1]);
    let len = compared.current_buffer().char_count();
    let _ = compared
        .current_buffer_mut()
        .replace(0..len, "# 渡口\n\n霧散了。\n");
    compared.execute(":diff").unwrap();
    assert!(compared.diff_in_view());
    assert_eq!(rows(&compared, all), [0], "two texts in one window");

    for name in ["notes.md", "notes.typ"] {
        let (mut editor, path) = editor_on_disk(name, "= 渡口\n\n霧。\n");
        editor.execute(":view-heading-path on").unwrap();
        page_areas(&editor, &config, all, 0);
        let page = editor.open_page_window(path).expect("room for a preview");
        let leaves = editor.windows().leaves();
        let heights = rows(&editor, all);
        for (which, &window) in leaves.iter().enumerate() {
            assert_eq!(
                heights[which],
                u16::from(window != page),
                "{name}: the preview keeps none, the text beside it one"
            );
        }
    }
}

/// **A click on a heading of the row goes to it**, in the window whose row
/// it is, and is a jump: `C-o` comes back. A click on the row's blank end
/// moves nothing.
#[test]
fn a_click_on_a_heading_of_the_path_goes_to_it() {
    let config = bare();
    let (w, h) = (120u16, 16u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let mut editor = with_the_path(&harbour_book());
    go_to(&mut editor, "第9件");
    let was = editor.cursor_line();
    let mut seats = Seats::default();
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let row = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).paths[0];
    let seat = seats[0].path.clone();
    assert_eq!(seat.len(), 3);
    let mut pointer = Pointer::default();
    let mut press = |editor: &mut Editor, seats: &mut Seats, x: u16| {
        for kind in ["down", "up"] {
            left_button(
                editor,
                &config,
                size,
                seats,
                &mut pointer,
                button(kind, x, row.y),
            );
        }
    };
    press(&mut editor, &mut seats, row.x + row.width - 2);
    assert_eq!(editor.cursor_line(), was, "the blank end of the row");
    press(&mut editor, &mut seats, seat[1].cells.0 + 2);
    let chapter = editor.cursor_line();
    assert!(
        editor
            .current_buffer()
            .text()
            .lines()
            .nth(chapter)
            .is_some_and(|l| l.starts_with("## 第七章")),
        "line {chapter}"
    );
    editor.on_key(Key::Ctrl('o'));
    assert_eq!(editor.cursor_line(), was, "a jump: `C-o` comes back");
    // The row is drawn again for the caret's new place before the next
    // click reads it.
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let first = seats[0].path[0].cells.0;
    press(&mut editor, &mut seats, first);
    assert_eq!(editor.cursor_line(), 2, "the first level");

    // In a split, a click on the other window's row gives that window the
    // keys and moves its caret, not this one's.
    let mut editor = with_the_path("# 北岸\n\n霜。\n\n## 麥田\n\n風。\n\n# 南岸\n\n雨。\n");
    go_to(&mut editor, "風。");
    editor.execute(":vsplit").unwrap();
    go_to(&mut editor, "雨。");
    let mut seats = Seats::default();
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let (live, here) = (editor.live_pane(), editor.live_window());
    let other = 1 - live;
    let target = seats[other].path[0];
    let row = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).paths[other];
    for kind in ["down", "up"] {
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button(kind, target.cells.0, row.y),
        );
    }
    assert_ne!(editor.live_window(), here, "the other window has the keys");
    assert_eq!(editor.cursor_line(), 0, "on its first level");
}

/// **A piece that was cut says the whole of itself under the pointer**,
/// the `…` that stands for levels says those levels, and a piece written
/// whole says nothing.
#[test]
fn a_cut_piece_of_the_path_says_itself_whole_under_the_pointer() {
    let config = bare();
    let (w, h) = (64u16, 16u16);
    let mut editor = with_the_path(&harbour_book());
    go_to(&mut editor, "第9件");
    let mut seats = Seats::default();
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let seat = seats[0].path.clone();
    let row = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).paths[0];
    let (shown, screen) = rested_on_with(
        &editor,
        &config,
        no_ime(),
        (w, h),
        (seat[0].cells.0 + 1, row.y),
    );
    assert!(shown, "{screen}");
    assert!(screen.contains("第二卷 霧中的渡口與往來的船隻"), "{screen}");
    let (shown, screen) = rested_on_with(
        &editor,
        &config,
        no_ime(),
        (w, h),
        (seat[2].cells.0 + 1, row.y),
    );
    assert!(!shown, "the innermost is whole:\n{screen}");

    // At 40 columns one `…` stands for the two levels above.
    let (w, h) = (40u16, 16u16);
    let (shown, screen) = rested_on_with(&editor, &config, no_ime(), (w, h), (1, 0));
    assert!(shown, "{screen}");
    assert!(
        screen.contains("第二卷 霧中的渡口與往來的船隻 \u{203a} 第七"),
        "both levels the `…` stands for:\n{screen}"
    );
}
