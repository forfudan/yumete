//! The vertical page: zong and their order, hung marks and emphasis dots,
//! tatechuyoko, rotated punctuation, bands and the ruled margin.

use super::*;

/// The same page set vertically, where these pages are actually read.
///
/// 縱書 draws every slot off the line's own style, so a note would be set
/// in the manuscript's ink unless the ink is carried down into the grid —
/// which is why [`yumete_core::drawn::Ink`] reaches `zong::Slot` at all.
#[test]
fn a_note_set_vertically_is_not_read_as_the_manuscript() {
    let mut editor = editor_with("他說,好");
    editor.execute(":view-punct").unwrap();
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 30, 12);
    // Down the rightmost 縱: 他 說 ␣ ︐ 好 — the half-width comma is hung
    // in the margin (its slot is blank) and the note is rotated like any
    // other 句讀 the 縱 carries.
    let column: Vec<String> = (0..5).map(|y| at(&buffer, 28, y)).collect();
    assert_eq!(column, ["他", "說", " ", "︐", "好"]);
    let ink = ink(&config);
    assert_eq!(buffer[(28, 3)].fg, ink.marker(), "the note");
    assert_ne!(buffer[(28, 0)].fg, ink.marker(), "…but not 他");
}

#[test]
fn vertical_layout_stacks_characters_down_from_the_right_edge() {
    let mut editor = editor_with("春江潮水");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    // The first 縱 occupies the two rightmost cells, reading downward.
    for (row, expected) in ["春", "江", "潮", "水"].iter().enumerate() {
        assert_eq!(at(&buffer, 28, row as u16), *expected, "row {row}");
    }
}

#[test]
fn paragraphs_stack_leftward_one_gap_apart() {
    let mut editor = editor_with("上\n中\n下");
    let mut config = vertical_config();
    // A one-cell gap, which the factory page does not have (`:view-margin`).
    config.editor.zong_gap = 1;
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    // Two cells per 縱 plus a one-cell gap: 28, 25, 22, right to left.
    assert_eq!(at(&buffer, 28, 0), "上");
    assert_eq!(at(&buffer, 25, 0), "中");
    assert_eq!(at(&buffer, 22, 0), "下");
}

#[test]
fn a_long_paragraph_wraps_into_the_next_zong() {
    // Six rows of text area (8 minus the status line and the spare caret
    // row) means the 縱 wraps every six characters, however long the
    // configured 縱 is. The command row is off: this is about the 縱, and a
    // row spent on the footer would only move every coordinate below.
    let mut editor = editor_with(&"字".repeat(8));
    let mut config = vertical_config();
    config.editor.command_line = false;
    // A one-cell gap, which the factory page does not have (`:view-margin`).
    config.editor.zong_gap = 1;
    let buffer = render_vertical(&mut editor, &config, 20, 8);

    assert_eq!(at(&buffer, 18, 0), "字");
    assert_eq!(at(&buffer, 18, 5), "字");
    // The seventh character starts the next 縱, to the left.
    assert_eq!(at(&buffer, 15, 0), "字");
    assert_eq!(at(&buffer, 15, 1), "字");
    assert_eq!(at(&buffer, 15, 2), " ");
}

#[test]
fn hung_marks_sit_in_the_margin_tinted_apart_from_a_reading() {
    let mut editor = editor_with("曰：「學");
    editor.set_hanging_punctuation(true);
    let config = vertical_config();
    let buffer = render_vertical_ruby(&mut editor, &config, 20, 12);

    // The text column carries only text; the marks are beside it, in the
    // one-cell margin — half-width, which is what lets them fit in it.
    assert_eq!(at(&buffer, 17, 0), "曰");
    assert_eq!(at(&buffer, 17, 1), "學", "the bracket costs no row");
    assert_eq!(at(&buffer, 19, 0), ":");
    assert_eq!(at(&buffer, 19, 1), "｢", "beside 學, which it introduces");

    // A mark is tinted apart from a reading, which is set back instead.
    let mark = buffer[(19, 0)].style();
    assert!(mark.fg.is_some(), "a hung mark has a colour of its own");
    assert!(
        !mark.add_modifier.contains(Modifier::DIM),
        "it is punctuation, not an annotation"
    );
}

/// **光標蓋得住吊到旁邊的句讀**。
#[test]
fn the_caret_covers_a_mark_hung_into_the_margin() {
    let probe = |steps: usize| {
        let mut editor = editor_with("曰：「學");
        editor.set_hanging_punctuation(true);
        for _ in 0..steps {
            editor.on_key(Key::Char('l'));
        }
        let config = vertical_config();
        let buffer = render_vertical_ruby(&mut editor, &config, 20, 12);
        let block = |x: u16, y: u16| blocked(&buffer, x, y, ink(&config));
        (block(17, 0), block(19, 0), block(19, 1))
    };
    // 站在 曰 上：反白蓋的是正文那一格，旁邊兩個標記一個都不碰。
    assert_eq!(probe(0), (true, false, false), "站在 曰 上");
    // 站在 ： 上：它整個在旁邊那一欄，反白要跟過去。
    assert_eq!(probe(1), (false, true, false), "站在 ： 上");
    // 站在 「 上：同一欄，下面一行。
    assert_eq!(probe(2), (false, false, true), "站在 「 上");
}

/// 漢字 do not lean. The Chinese setting of `<em>` is a dot beside every
/// character of the run, and 縱書 puts it in the margin (Feature #236).
#[test]
fn an_emphasised_word_is_dotted_down_the_margin_beside_it() {
    let mut editor = editor_with("一*二三*四");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // The markers are still on the page (`:render basic` is the default), so
    // the 縱 reads 一 * 二 三 * 四 and the run is the two in the middle.
    let x = (0..20).find(|&x| at(&buffer, x, 0) == "一").unwrap();
    assert_eq!(at(&buffer, x, 2), "二");
    assert_eq!(at(&buffer, x, 3), "三");
    assert_eq!(at(&buffer, x + 2, 2), "·", "着重號 beside 二");
    assert_eq!(at(&buffer, x + 2, 3), "·", "着重號 beside 三");
    // …and beside nothing else, the markers included.
    for row in [0u16, 1, 4, 5] {
        assert_eq!(at(&buffer, x + 2, row), " ", "row {row} is not emphasised");
    }
}

/// `**` is a weight, not a 着重號; dotting both would put dots down half a
/// page. A line with no emphasis on it pays nothing for the feature — the
/// rightmost 縱 stays flush against the edge of the page.
#[test]
fn strong_is_a_weight_and_costs_the_page_no_margin() {
    let mut editor = editor_with("一**二三**四");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);
    let x = (0..20).find(|&x| at(&buffer, x, 0) == "一").unwrap();
    assert_eq!(x, 18, "flush right: nothing asked for a margin");
}

/// A 着重號 is bought the way a reading is: the layout pays a cell for the
/// 縱 that needs one. So on the factory page — `:view-margin dense`, no gap,
/// no 稿紙 rule — the dots are there, and they never land on the next 縱's
/// writing.
#[test]
fn a_dense_margin_buys_the_cell_a_dot_needs() {
    let mut editor = editor_with("甲乙丙丁\n一*二三*四");
    editor.set_margin(yumete_cjk::Margin::Dense);
    let mut config = vertical_config();
    config.editor.zong_gap = 0;
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // The first paragraph has no emphasis and pays nothing: flush right.
    let first = (0..20).find(|&x| at(&buffer, x, 0) == "甲").unwrap();
    assert_eq!(first, 18);
    // The second does, so the page opens a cell between the two — the only
    // thing that ever moves a 縱 on a dense page is a margin something
    // needs.
    let second = (0..20).find(|&x| at(&buffer, x, 0) == "一").unwrap();
    assert_eq!(first - second, 3, "two cells of writing and one of margin");
    assert_eq!(at(&buffer, second + 2, 2), "·", "着重號 beside 二");
    assert_eq!(at(&buffer, second + 2, 3), "·", "着重號 beside 三");
    // …and the 縱 to its right is untouched.
    for (row, ch) in ["甲", "乙", "丙", "丁"].iter().enumerate() {
        assert_eq!(at(&buffer, first, row as u16), *ch, "row {row}");
    }
}

/// `:view-margin`'s four answers, down the page: one paragraph folded into
/// two 縱 with a 着重號 **only in the first**, then a short paragraph.
///
/// Where each 縱 lands is the whole answer — a 縱 that buys the lane is a
/// cell wider, and everything to its left moves over.
#[test]
fn view_margin_decides_which_zong_buy_the_lane() {
    use yumete_cjk::Margin;
    let lefts = |margin: Margin| -> (Vec<u16>, bool) {
        let mut editor = editor_with("*甲*乙丙丁戊己庚辛\n末");
        editor.set_margin(margin);
        let mut config = vertical_config();
        config.editor.command_line = false;
        config.editor.zong_gap = 0;
        let buffer = render_vertical(&mut editor, &config, 20, 8);
        let find = |ch: &str, row: u16| (0..20).find(|&x| at(&buffer, x, row) == ch).unwrap();
        let dotted = (0..20).any(|x| (0..8).any(|y| at(&buffer, x, y) == "·"));
        (vec![find("甲", 1), find("戊", 0), find("末", 0)], dotted)
    };
    // Six to a 縱 here, and a half-width `*` is a square of its own:
    // 「*甲*乙丙丁」 then 「戊己庚辛」 — the emphasis is in the first alone.
    assert_eq!(
        lefts(Margin::Never),
        (vec![18, 16, 14], false),
        "nothing bought, no dots"
    );
    assert_eq!(
        lefts(Margin::Dense),
        (vec![17, 15, 13], true),
        "only the first 縱 carries the dot, so only it is a cell wider"
    );
    assert_eq!(
        lefts(Margin::Loose),
        (vec![17, 14, 12], true),
        "the paragraph carries one, so both its 縱 buy the lane; 末 does not"
    );
    assert_eq!(lefts(Margin::Always), (vec![17, 14, 11], true), "every 縱");
}

/// The cell a 縱 blanks is the one **it** bought, not the one the widest
/// 縱 on the page bought. A full-width reading covers the cell after it and
/// has to clear it; a 着重號 in a one-cell margin must not, or it rubs out
/// the 縱 to its right — which on this page is the one carrying the reading.
#[test]
fn a_dot_blanks_only_the_cell_its_own_zong_bought() {
    let mut editor = editor_with("<ruby>永<rt>ㄩㄥˇ</rt></ruby>和平\n一*二三*四");
    let config = vertical_config();
    let buffer = render_vertical_ruby(&mut editor, &config, 24, 12);

    let on_page = |c: &str| {
        (0..12)
            .flat_map(|y| (0..24).map(move |x| (x, y)))
            .any(|(x, y)| at(&buffer, x, y) == c)
    };
    for ch in ["永", "和", "平"] {
        assert!(on_page(ch), "{ch} was rubbed out by the dots beside it");
    }
    assert!(on_page("·"), "and the dots are drawn");
}

#[test]
fn a_hung_mark_does_not_paint_over_the_zong_beside_it() {
    // The margin is one cell. A full-width mark in it spills onto the 縱 to
    // the right and the character there is never drawn at all — which is
    // what a reader sees as "hanging hides my text".
    let mut editor = editor_with("一二三。四五\n甲乙丙丁戊己");
    editor.set_hanging_punctuation(true);
    editor.set_zong_length(6);
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // Two 縱: the first paragraph on the right, the second to its left.
    let first = (0..20).find(|&x| at(&buffer, x, 0) == "一").unwrap();
    let second = (0..20).find(|&x| at(&buffer, x, 0) == "甲").unwrap();
    assert!(second < first);
    // The mark hangs beside 三…
    assert_eq!(at(&buffer, first + 2, 2), "｡");
    // …and every character of the 縱 to its left is still on the page.
    for (row, ch) in ["甲", "乙", "丙", "丁", "戊", "己"].iter().enumerate() {
        assert_eq!(at(&buffer, second, row as u16), *ch, "row {row}");
    }
}

#[test]
fn digits_are_set_tatechuyoko_when_asked() {
    let mut editor = editor_with("第12章");
    editor.set_tatechuyoko(2);
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // Three rows, not four: the pair shares one slot and fills both cells.
    assert_eq!(at(&buffer, 18, 0), "第");
    assert_eq!(at(&buffer, 18, 1), "12");
    assert_eq!(at(&buffer, 18, 2), "章");
}

/// A group longer than the 字 is still **one row**, and hangs out of its
/// own 縱 into the 行間: short words and numbers are shown inline, and
/// widening the 縱距 for them is acceptable.
#[test]
fn a_long_tatechuyoko_group_hangs_into_the_gap() {
    let mut editor = editor_with("第1997章\n甲乙");
    editor.set_tatechuyoko(4);
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // One row of four cells, hung by its **right** edge against the 縱's
    // own, so the group's tail lines up with the 漢字 over it.
    assert_eq!(at(&buffer, 18, 0), "第");
    let group: Vec<String> = (16..20).map(|x| at(&buffer, x, 1)).collect();
    assert_eq!(group, ["1", "9", "9", "7"]);
    assert_eq!(at(&buffer, 18, 2), "章");

    // And the 縱 beside it stands two cells further off: the page bought
    // those cells for the group, the way it buys a reading its lane.
    assert_eq!(at(&buffer, 14, 0), "甲");
}

#[test]
fn punctuation_is_rotated_on_screen_but_not_in_the_buffer() {
    let mut editor = editor_with("「甲」。");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    assert_eq!(at(&buffer, 18, 0), "﹁");
    assert_eq!(at(&buffer, 18, 1), "甲");
    assert_eq!(at(&buffer, 18, 2), "﹂");
    assert_eq!(at(&buffer, 18, 3), "︒");
    // What is saved to disk keeps the ordinary characters.
    assert_eq!(editor.current_buffer().text(), "「甲」。");
}

#[test]
fn hjkl_keep_their_screen_meaning_when_vertical() {
    let mut editor = editor_with("一二三\n四五六");
    editor.set_layout(WritingLayout::Vertical);
    // **這一條講的就是「跟着版面走」那一套**，而那是要撥的：出廠是行文那一套
    // （`h` `l` 走字、`j` `k` 走行，和橫排逐鍵相同）。
    editor.set_vertical_keys(yumete_cjk::VerticalKeys::Visual);
    editor.set_zong_length(32);

    // `j` reads onward down the 縱...
    editor.on_key(Key::Char('j'));
    assert_eq!(editor.cursor(), 1);
    editor.on_key(Key::Char('k'));
    assert_eq!(editor.cursor(), 0);
    // ...and `h` steps left, which is the next 縱 at the same depth.
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('h'));
    assert_eq!(editor.cursor_line(), 1);
    assert_eq!(editor.zong_position().slot, 1);
    // `l` steps back to the right.
    editor.on_key(Key::Char('l'));
    assert_eq!(editor.cursor_line(), 0);
    assert_eq!(editor.zong_position().slot, 1);
}

#[test]
fn the_page_the_cursor_moves_on_is_the_page_that_is_drawn() {
    // Three parts of the program worked the geometry out separately — the
    // drawing, the mouse, and the event loop settling the 縱 length before
    // the keys that use it. They disagreed by the command row, the tab bar and
    // the detail panel, so the 縱 the cursor moved on was longer than the
    // 縱 on the screen and a click resolved to the wrong character.
    let mut editor = editor_with("一二三四五六七八九十\n");
    editor.set_layout(WritingLayout::Vertical);
    let config = vertical_config();
    let area = Rect::new(0, 0, 40, 20);
    let page = page_areas(&editor, &config, area, 0).panes[0];
    // Twenty rows, less the status line and the command row.
    assert_eq!(page.height, 18, "the page is not the terminal");
    let look = vertical::Look::of(&editor, &config);
    let lines = editor.current_buffer().line_count();
    let motion = vertical::zong_length_for(&config, page.height, lines, look);
    let drawn = vertical::Metrics::new(&config, page.height, lines, look).zong_len;
    assert_eq!(motion, drawn, "and both sides measure the same one");
}

#[test]
fn two_bands_read_top_right_to_bottom_left() {
    // 段組: a 縱 of fifty characters is tiring to read, and the traditional
    // answer is to halve the page and use the width instead. A terminal is
    // a wide, short shape, which is exactly what 段組 is for.
    let text: String = (0..12).map(|_| "一二三四五六七八\n").collect();
    let mut editor = editor_with(&text);
    editor.set_layout(WritingLayout::Vertical);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.paper_ticks = 0;

    // Narrow enough that twelve paragraphs cannot fit in one band.
    let one = render(&editor, &config, 14, 21);
    editor.set_pages_vertical(2);
    let two = render(&editor, &config, 14, 21);
    assert_ne!(buffer_text(&one), buffer_text(&two), "the page changed");

    let has = |b: &ratatui::buffer::Buffer, rows: std::ops::Range<u16>| {
        rows.flat_map(|y| (0..14u16).map(move |x| (x, y)))
            .any(|(x, y)| at(b, x, y) == "一")
    };
    assert!(has(&two, 0..2), "the first band opens at the top");
    assert!(has(&two, 8..14), "and the second band is a page of its own");
    // With one band the page runs top to bottom and there is no second one.
    assert!(!has(&one, 8..14), "one band: nothing starts halfway down");
}

/// **The cursor walks on into the lower band**, rather than staying at the
/// top band's left edge while the page scrolls one 縱 at a time. A frame
/// is drawn after every key, as in use, so each step is a step and not a
/// jump.
#[test]
fn the_cursor_walks_from_the_top_band_into_the_lower_one() {
    let text: String = (0..150).map(|_| "一二三\n").collect();
    let mut editor = editor_with(&text);
    editor.set_layout(WritingLayout::Vertical);
    editor.set_pages_vertical(2);
    let config = Config::default();
    let _ = ink(&config);
    let (w, h) = (40u16, 16u16);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut lowest = 0;
    for _ in 0..40 {
        editor.on_key(Key::Char('h'));
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        lowest = lowest.max(caret_of(&mut terminal, &config).y);
    }
    assert!(
        lowest >= h / 2,
        "the caret reached the lower band: lowest row {lowest}"
    );
}

/// **沒有邊欄就沒有地方畫稿紙的點**。
///
/// [`crate::vertical::Metrics::ticks`] 的註釋寫着「Ticks live in the lane;
/// with no lane there is nowhere to rule」，畫的那一句也要問它，不能直接讀配置。
/// 不然 `:view-margin never` 底下點照樣畫，而那時它落腳的那一格**是右邊那一縱
/// 自己的字欄**——人家那裏沒字的時候，點就進了人家的欄。
#[test]
fn with_no_lane_there_is_nowhere_to_rule() {
    let mut editor = editor_with("一二三\n甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉\n春夏秋冬\n");
    let mut config = vertical_config();
    config.editor.paper_ticks = 4;

    // 有邊欄的時候點是在的——不然這條測試驗的是「本來就沒有點」。
    let dense = render_vertical(&mut editor, &config, 30, 14);
    let dots = |b: &ratatui::buffer::Buffer| {
        (0..30u16)
            .flat_map(|x| (0..13u16).map(move |y| (x, y)))
            .filter(|&(x, y)| at(b, x, y) == ".")
            .count()
    };
    assert!(dots(&dense) > 0, "稿紙的點本來就該在");

    editor.execute("view-margin never").unwrap();
    let bare = render_vertical(&mut editor, &config, 30, 14);
    assert_eq!(dots(&bare), 0, "沒有邊欄，一個點都不許畫");
}

#[test]
fn no_margin_spends_every_column_on_writing() {
    // More text than the page can hold, so what is measured is how much of
    // it fits.
    let mut editor = editor_with(&"字".repeat(600));
    let mut config = vertical_config();
    config.editor.zong_gap = 0;
    config.editor.paper_ticks = 10;

    // With ticks a 縱 costs three cells: two for the 字 and one for its tick.
    let loose = render_vertical(&mut editor, &config, 40, 14);
    let fits = |b: &ratatui::buffer::Buffer| {
        // The text area only: the status line is inside the window and is
        // not writing, and its message differs between the two renders.
        (0..40u16)
            .flat_map(|x| (0..13u16).map(move |y| (x, y)))
            .filter(|&(x, y)| at(b, x, y) == "字")
            .count()
    };
    let before = fits(&loose);

    // With no margin a 縱 is two cells — one 漢字 — and nothing else is spent.
    editor.execute("view-margin never").unwrap();
    let tight = render_vertical(&mut editor, &config, 40, 14);
    assert!(
        fits(&tight) > before,
        "more of the writing is on the page: {} then {}",
        before,
        fits(&tight)
    );
    // The 稿紙 ticks are gone: that column is the whole point.
    assert!(
        (0..40u16).all(|x| (0..14u16).all(|y| at(&tight, x, y) != ".")),
        "no ticks without a margin"
    );

    // …and it comes back, because a toggle that does not is not one.
    editor.execute("view-margin dense").unwrap();
    let loose = render_vertical(&mut editor, &config, 40, 14);
    assert_eq!(fits(&loose), before, "back to where it was");
}

/// 竪排的號碼是**兩位一行**的，而隔一縱換一檔把它們分開（#512）。
///
/// Warning: 不是一位一行。密排時 `119` `118` 會讀成 `11` `11` 疊着 `9` `8`——
/// 這個理由成立，而解法是把**鄰居**分開，不必把號碼拉長。
#[test]
fn a_zong_number_is_two_digits_to_a_row_and_its_neighbour_is_a_rung_back() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    for i in 0..125 {
        for c in format!("{i}").chars() {
            editor.on_key(Key::Char(c));
        }
        editor.on_key(Key::Enter);
    }
    editor.on_key(Key::Esc);
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    editor.execute("view-margin never").unwrap();
    editor.execute("1").unwrap();
    let buffer = render_vertical(&mut editor, &config, 40, 16);

    // 126 lines: three digits, so **two** header rows, not three — and the
    // numbers sit on the bottom one, the row against the text.
    let rightmost = 40 - 1;
    let head = 1u16;
    let numbers: String = (0..40u16).map(|x| at(&buffer, x, head)).collect();
    assert!(
        numbers.ends_with("1110 9 8 7 6 5 4 3 2 1"),
        "20 down to 1, two digits to a row: {numbers:?}"
    );
    assert_eq!(at(&buffer, rightmost, 0), " ", "the row above is blank");

    // 縱 12 is 「12」 — both cells of one slot, one row.
    let x12 = rightmost - 11 * 2;
    let pair = format!("{}{}", at(&buffer, x12 - 1, head), at(&buffer, x12, head));
    assert_eq!(pair, "12", "two digits, one row: {pair:?}");

    // …and 11 beside it is drawn a rung back, or the two would read as one
    // run of four digits.
    let ink11 = buffer[(rightmost - 10 * 2, head)].style().fg;
    let ink12 = buffer[(x12, head)].style().fg;
    assert_ne!(
        ink11, ink12,
        "neighbouring numbers are told apart by colour"
    );
}

#[test]
fn a_vertical_page_is_ruled_like_稿紙() {
    let mut editor = editor_with(&"字".repeat(24));
    let mut config = vertical_config();
    config.editor.paper_ticks = 10;
    let buffer = render_vertical(&mut editor, &config, 20, 14);

    // Ruling the page gives every 縱 a margin — the rightmost included, which
    // otherwise sits flush against the edge — so the page steps in a column.
    // The first 縱 is the rightmost, so look from the right edge inward.
    let x = (0..20)
        .rev()
        .find(|&x| at(&buffer, x, 0) == "字")
        .expect("the 縱");
    assert_eq!(x, 17, "the page made room for the rule");
    // A tick at the tenth character down, and nowhere in between.
    assert_eq!(at(&buffer, x + 2, 9), ".", "the tenth 字");
    assert_eq!(at(&buffer, x + 2, 4).trim(), "", "and not the fifth");
}

/// **竪排插入態：線在邊界上，光標在字上**。
///
/// 在「餅」上按 `i`，光標應該在「餅」上：終端會在光標的位置畫 inline preedit，
/// 光標若在下一個字上就把它蓋住了。The rule and the anchor want different
/// cells, so the rule is painted and the terminal's cursor is left on the
/// character the text will appear at.
#[test]
fn the_vertical_insert_rule_sits_above_the_character_the_caret_is_on() {
    let mut editor = editor_with("雞蛋餅");
    // Warning: **Turn the page first.** `render_vertical_caret` sets the layout
    // when it draws, and `j` on a page that is still across moves by
    // *line* — on a one-line fixture, nowhere at all.
    editor.execute(":vertical").expect("the page turns");
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('i'));
    let config = vertical_config();
    let (buffer, caret) = render_vertical_caret(&mut editor, &config, 20, 8);
    let rows: Vec<String> = (0..8).map(|y| row_text(&buffer, y)).collect();
    let row_of = |c: &str| {
        (0..8u16)
            .find(|&y| rows[y as usize].contains(c))
            .unwrap_or_else(|| panic!("{rows:?}"))
    };
    let (egg, cake) = (row_of("蛋"), row_of("餅"));
    assert_eq!(cake, egg + 1, "餅 is the slot under 蛋: {rows:?}");
    // The rule is an underline on 蛋 — the boundary 餅 will be pushed down
    // from — and it is in the page, so a photograph has it.
    let underlined = |y: u16| {
        (0..20u16).any(|x| {
            buffer[(x, y)]
                .style()
                .add_modifier
                .contains(Modifier::UNDERLINED)
        })
    };
    assert!(underlined(egg), "the rule is on 蛋's slot: {rows:?}");
    assert!(!underlined(cake), "and not on 餅's: {rows:?}");
    // Warning: **而光標那一格在「餅」上**，不在「蛋」上：系統輸入法把 preedit 畫在
    // 光標格上，而文字出現的地方是「餅」。
    let at = caret.expect("insert leaves the terminal a cursor to anchor on");
    assert_eq!(at.y, cake, "the anchor is on 餅: {rows:?}");
}
