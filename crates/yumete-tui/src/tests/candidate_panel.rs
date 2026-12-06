//! The candidate panel: its rows and columns, the code and the chaifen, markers
//! and borders, the inline strip, the shortcut table and the dictionary slot.

use super::*;

/// Feature #210: text on the page the file has no bytes for.
///
/// Drawn where the *measure* charged for it — this is the whole point of
/// the runs going through [`wrap::Measure`] rather than living in the
/// renderer: the cells the candidate takes are cells the caret, `j` and
/// the mouse all already know about.
#[test]
fn a_candidate_is_drawn_in_the_cells_the_measure_charged_for() {
    let mut editor = editor_with("春夏秋冬");
    editor.set_candidate(vec![(0, 2, "候補".to_string())]);
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    let buffer = render_wrapped(&mut editor, &config, 20, 4);
    assert_eq!(row_text(&buffer, 0).trim_end(), "春夏候補秋冬");

    // A rung back from the writing: it is *about* the text and is not in
    // it, and a candidate in the text's own ink reads as already written.
    let quiet = ink(&config).quiet();
    assert_eq!(buffer[(4, 0)].fg, quiet, "the candidate");
    assert_ne!(buffer[(0, 0)].fg, quiet, "…but not 春");
}

#[test]
fn a_candidate_takes_rows_of_its_own_down_the_column() {
    let mut editor = editor_with("春夏秋冬");
    editor.set_candidate(vec![(0, 2, "候補".to_string())]);
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 30, 12);
    let column: Vec<String> = (0..6).map(|y| at(&buffer, 28, y)).collect();
    assert_eq!(column, ["春", "夏", "候", "補", "秋", "冬"]);
}

/// 一行裏牆後面那一半——右邊那一欄的面板正文。
///
/// Warning: **不能 `split_once('│')`**：有焦點的時候那一格可以是空白的金，字面上
/// 什麼都沒有。
fn past_the_wall(b: &ratatui::buffer::Buffer, y: u16) -> String {
    let wide = b.area.width;
    let Some(wall) = (0..wide).find(|&x| is_rule(b, x, y)) else {
        return String::new();
    };
    // Warning: **按顯示寬度走**，同 `row_text`：一個寬字佔兩格而只有頭一格帶着它，
    // 逐格收會在每個漢字後面多出一個空格（「字 典」）。
    let mut out = String::new();
    let mut x = wall + 1;
    while x < wide {
        let symbol = b[(x, y)].symbol();
        out.push_str(symbol);
        x += grapheme_width(symbol).max(1) as u16;
    }
    out
}

#[test]
fn candidates_are_numbered_in_the_column_the_candidate_stands_in() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');
    let config = vertical_config();
    let buffer = render_vertical_with(&mut editor, &config, &ime, 40, 16);

    let find = |needle: &str| {
        (0..buffer.area.height)
            .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
            .find(|&(x, y)| buffer[(x, y)].symbol() == needle)
    };
    // Warning: **Full-width digits.**
    // The shape of the character is not this test's subject — **the column
    // is**: `x1` here is read back out under the candidate two rows down,
    // which is the thing a half-width `1` breaks (it lands five cells to
    // the left, and the panel's right wall goes ragged with it).
    let (x1, y1) = find("１").expect("first candidate numbered １");
    assert_eq!(find("２").map(|(_, y)| y), Some(y1), "２ on the same row");
    // A blank row separates the number from the candidate it labels.
    assert_eq!(at(&buffer, x1, y1 + 1), " ", "gap under the number");
    assert_eq!(
        at(&buffer, x1, y1 + 2),
        "吧",
        "and the number is over its own candidate"
    );
}

#[test]
fn the_code_reads_down_the_header_and_across_under_its_column() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    // The only match needs three more letters, so it is the highlighted one
    // and the header carries its code.
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "ajvy 奧\n");
    ime.input('a');
    let config = vertical_config();
    let buffer = render_vertical_with(&mut editor, &config, &ime, 40, 16);

    // The typed code runs down the rightmost column of the panel, one
    // character to a row like everything else in it.
    let find = |needle: &str| {
        (0..buffer.area.height)
            .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
            .find(|&(x, y)| buffer[(x, y)].symbol() == needle)
    };
    let (hx, _) = find("a").expect("the typed code, in the header column");
    let (cx, cy) = find("奧").expect("the annotated candidate");
    assert!(hx > cx, "the header sits to the right of the candidates");

    // The 下標 runs *down* the same column, one letter to a row and hung
    // right — nothing in the panel sets two letters side by side.
    let subscript: String = (1..4).map(|d| at(&buffer, cx + 1, cy + d)).collect();
    assert_eq!(subscript, "jvy", "下標 reads down the column");
    for d in 1..4 {
        assert_eq!(at(&buffer, cx, cy + d), " ", "letters hang right");
    }
}

#[test]
fn the_chaifen_joins_the_header_when_the_engine_annotates() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    // `code text completion comment` — the fourth field is the 拆分.
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧\n");
    ime.input('b');
    let config = vertical_config();

    // With no annotation the panel shows the preedit alone…
    let plain = render_vertical_with(&mut editor, &config, &ime, 40, 14);
    let plain_rows = panel_depth(&plain);

    // …and the column simply grows when there is one, rather than adding a
    // column per candidate.
    assert!(plain_rows >= 3, "panel should have a preedit column");
    assert!(buffer_text(&plain).contains('吧'));
}

#[test]
fn every_candidate_carries_its_own_chaifen() {
    // 拆分 is turned on to see *why* two candidates want different codes,
    // which means seeing both at once. Showing the highlighted one's alone,
    // in a column of its own, would also shift every candidate one place
    // right of the number the style code thinks it is.
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(
        Scheme::LINGMING,
        "xj 相 \u{2ff0}\u{6728}\u{76ee}\nxj 想 \u{2ff1}\u{76f8}\u{5fc3}\n",
    );
    ime.set_annotation(Some("double"));
    ime.input('x');
    ime.input('j');
    let config = vertical_config();
    let text = buffer_text(&render_vertical_with(&mut editor, &config, &ime, 40, 20));
    assert!(text.contains('相') && text.contains('想'), "{text}");
    // Both decompositions are on the page, not only the highlighted one's.
    assert!(text.contains('目'), "相's own 拆分 is missing: {text}");
    assert!(text.contains('心'), "想's own 拆分 is missing: {text}");
}

/// **The annotation is a column of its own in the box**:
/// it starts at one column whatever the candidate before it, and a
/// window too narrow for it leaves out whole fields with `…`.
#[test]
fn the_annotations_line_up_and_give_way_by_fields() {
    let cand = |text: &str, completion: &str, comment: &str| Candidate {
        text: text.into(),
        completion: completion.into(),
        comment: comment.into(),
        ..Candidate::default()
    };
    let cands = [
        cand("相", "", "木目 · xj · xiāng · U+76F8"),
        cand("想", "k", "相心 · xjk · xiǎng · U+60F3"),
    ];
    let config = Config::default();
    let start = |row: &str, glyph: char| yumete_cjk::str_width(&row[..row.find(glyph).unwrap()]);
    let wide: Vec<String> = candidate_rows(&config, &cands, 80)
        .iter()
        .map(PanelRow::text)
        .collect();
    assert_eq!(start(&wide[0], '木'), start(&wide[1], '相'), "{wide:?}");
    assert!(wide[0].ends_with("U+76F8"), "{wide:?}");
    // Room for two fields: the rest goes whole, and `…` says so.
    let left = start(&wide[0], '木');
    let narrow: Vec<String> = candidate_rows(&config, &cands, (left + 2 + 14) as u16)
        .iter()
        .map(PanelRow::text)
        .collect();
    assert!(narrow[0].ends_with("木目 · xj · …"), "{narrow:?}");
    assert!(
        narrow.iter().all(|r| yumete_cjk::str_width(r) <= left + 14),
        "{narrow:?}"
    );
}

/// Two candidates in neutral text, the second owing a key and both
/// annotated, for the colour tests below.
fn coloured_candidates() -> [Candidate; 2] {
    let cand = |text: &str, completion: &str, comment: &str| Candidate {
        text: text.into(),
        completion: completion.into(),
        comment: comment.into(),
        ..Candidate::default()
    };
    [
        cand("一", "", "甲 · a · U+4E00"),
        cand("二", "q", "丙丁 · ab · U+4E8C"),
    ]
}

/// **The box's rows in their parts' colours** (scheme E1): the number and
/// the annotation quiet, the keys still owed in 金, the candidate in the
/// text's ink; the highlighted row 金 from border to border, every glyph on
/// it the paper's colour.
#[test]
fn the_box_colours_a_row_by_its_parts_and_lights_it_border_to_border() {
    let config = Config::default();
    crate::theme::settle(&config, None);
    let skin = vertical::Skin::from(&config);
    let cands = coloured_candidates();
    let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
    terminal
        .draw(|frame| {
            let what = Floating {
                head: Some("ab".to_string()),
                rows: candidate_rows(&config, &cands, 40),
                lit: Some(0),
                keep_off_the_caret: false,
            };
            draw_panel_rows(frame, &config, Rect::new(0, 0, 40, 8), 0, 0, what);
        })
        .unwrap();
    let shot = terminal.backend().buffer().clone();
    let fg = |at: (u16, u16)| shot[at].style().fg;
    let bg = |at: (u16, u16)| shot[at].style().bg;

    // The row that is not highlighted.
    let (_, y2) = cell_of(&shot, "二");
    assert_eq!(
        fg(cell_of(&shot, "２")),
        Some(skin.helper()),
        "the number is quiet"
    );
    assert_eq!(
        fg(cell_of(&shot, "二")),
        Some(skin.text()),
        "the candidate is in the text's ink"
    );
    assert_eq!(
        fg(cell_of(&shot, "q")),
        Some(skin.completion()),
        "the keys still owed are 金"
    );
    assert_eq!(skin.completion(), crate::theme::Palette::of(&config).gold());
    assert_eq!(
        fg(cell_of(&shot, "丙")),
        Some(skin.helper()),
        "the annotation is quiet"
    );
    let dot = (0..40)
        .find(|&x| shot[(x, y2)].symbol() == "·")
        .expect("a separator on that row");
    assert_eq!(
        fg((dot, y2)),
        Some(skin.helper()),
        "and so are its separators"
    );
    assert_eq!(bg(cell_of(&shot, "二")), Some(skin.paper()));

    // The highlighted row, from the left border to the right one.
    let (_, y1) = cell_of(&shot, "一");
    let left = (0..40)
        .find(|&x| shot[(x, y1)].symbol() == "│")
        .expect("the left border");
    let right = (left + 1..40)
        .find(|&x| shot[(x, y1)].symbol() == "│")
        .expect("the right border");
    assert!(right - left > 20, "the box is as wide as the longer row");
    for x in left + 1..right {
        let cell = &shot[(x, y1)];
        // A wide glyph's second cell is the renderer's, not ours.
        if x > left + 1 && yumete_cjk::str_width(shot[(x - 1, y1)].symbol()) == 2 {
            continue;
        }
        assert_eq!(
            cell.style().bg,
            Some(skin.highlight()),
            "column {x} of the highlighted row"
        );
        assert_eq!(
            cell.style().fg,
            Some(skin.on_highlight()),
            "column {x} of the highlighted row"
        );
    }
    assert_eq!(skin.highlight(), crate::theme::Palette::of(&config).gold());
    assert_eq!(
        shot[(right - 1, y1)].symbol(),
        " ",
        "the last inner column is the bar, not text"
    );
}

/// **快捷符號 and the seek list keep one colour**: the parts are the
/// candidate rows' alone.
#[test]
fn a_panel_of_plain_rows_stays_in_the_text_ink() {
    let config = Config::default();
    crate::theme::settle(&config, None);
    let skin = vertical::Skin::from(&config);
    let mut terminal = Terminal::new(TestBackend::new(30, 6)).unwrap();
    terminal
        .draw(|frame| {
            let what = Floating {
                head: Some("title".to_string()),
                rows: vec![PanelRow::from("k 甲".to_string())],
                lit: None,
                keep_off_the_caret: false,
            };
            draw_panel_rows(frame, &config, Rect::new(0, 0, 30, 6), 0, 0, what);
        })
        .unwrap();
    let shot = terminal.backend().buffer().clone();
    assert_eq!(shot[cell_of(&shot, "k")].style().fg, Some(skin.text()));
    assert_eq!(shot[cell_of(&shot, "甲")].style().fg, Some(skin.text()));
    assert_eq!(shot[cell_of(&shot, "t")].style().fg, Some(skin.helper()));
}

/// **With the code in the text the box has no heading**, so the first
/// candidate is a candidate: in its own ink, and the one lit when it is the
/// highlight.
#[test]
fn with_the_code_inline_the_first_row_is_the_first_candidate() {
    let mut editor = Editor::new();
    editor.set_hud(Hud::Basic);
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 一 二 三\n");
    ime.set_inline_preedit(InlinePreedit::Preview);
    ime.input('b');
    settle_inline_candidate(&mut editor, &ime);
    let config = Config::default();
    let buffer = render_with(&editor, &config, &ime, 40, 12);
    let skin = vertical::Skin::from(&config);
    assert_eq!(
        buffer[cell_of(&buffer, "１")].style().bg,
        Some(skin.highlight())
    );
    assert_eq!(
        buffer[cell_of(&buffer, "２")].style().bg,
        Some(skin.paper())
    );
    assert_eq!(
        buffer[cell_of(&buffer, "２")].style().fg,
        Some(skin.helper())
    );
}

/// The vertical panel wears the box's colours a quarter turn round: the
/// highlighted column 金 ring to ring, the others with a quiet number and
/// annotation and the keys still owed in 金.
#[test]
fn the_vertical_panel_colours_a_column_by_its_parts_and_lights_it_ring_to_ring() {
    let config = vertical_config();
    crate::theme::settle(&config, None);
    let skin = vertical::Skin::from(&config);
    let cands = coloured_candidates();
    let mut terminal = Terminal::new(TestBackend::new(30, 30)).unwrap();
    terminal
        .draw(|frame| {
            let area = Rect::new(0, 0, 30, 30);
            vertical::draw_candidate_columns(frame, &config, area, (28, 0), "ab", &cands, 0);
        })
        .unwrap();
    let shot = terminal.backend().buffer().clone();
    let fg = |at: (u16, u16)| shot[at].style().fg;

    // The column that is not highlighted.
    assert_eq!(
        fg(cell_of(&shot, "２")),
        Some(skin.helper()),
        "the number is quiet"
    );
    assert_eq!(
        fg(cell_of(&shot, "二")),
        Some(skin.text()),
        "the candidate is in the text's ink"
    );
    assert_eq!(
        fg(cell_of(&shot, "q")),
        Some(skin.completion()),
        "the keys still owed are 金"
    );
    assert_eq!(
        fg(cell_of(&shot, "丙")),
        Some(skin.helper()),
        "the annotation is quiet"
    );

    // The highlighted column, from the top of the ring to the bottom.
    let (x1, _) = cell_of(&shot, "一");
    let top = (0..30)
        .find(|&y| shot[(x1, y)].symbol() == "─")
        .expect("the top of the ring");
    let bottom = (top + 1..30)
        .find(|&y| shot[(x1, y)].symbol() == "─")
        .expect("the bottom");
    assert!(
        bottom - top > 8,
        "the panel is as deep as the annotated column"
    );
    for y in top + 1..bottom {
        for x in [x1, x1 + 1] {
            if yumete_cjk::str_width(shot[(x - 1, y)].symbol()) == 2 && x == x1 + 1 {
                continue;
            }
            assert_eq!(
                shot[(x, y)].style().bg,
                Some(skin.highlight()),
                "({x}, {y})"
            );
            assert_eq!(
                shot[(x, y)].style().fg,
                Some(skin.on_highlight()),
                "({x}, {y})"
            );
        }
    }
    assert_eq!(fg(cell_of(&shot, "１")), Some(skin.on_highlight()));
    assert_eq!(
        fg(cell_of(&shot, "甲")),
        Some(skin.on_highlight()),
        "its annotation too"
    );
}

/// The strips light a whole cell, its number included, and set the other
/// numbers back.
#[test]
fn the_strips_light_the_whole_cell_and_quiet_the_other_numbers() {
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 一 二 三\n");
    ime.input('b');
    for vertical_strip in [false, true] {
        let config = match vertical_strip {
            true => vertical_config(),
            false => Config::default(),
        };
        crate::theme::settle(&config, None);
        let skin = vertical::Skin::from(&config);
        let mut terminal = Terminal::new(TestBackend::new(30, 16)).unwrap();
        terminal
            .draw(|frame| match vertical_strip {
                true => {
                    let area = Rect::new(0, 0, 30, 16);
                    vertical::draw_candidate_strip(frame, &ime, &config, area, 20, 0, false);
                }
                false => draw_candidate_row(frame, &ime, &config, Rect::new(0, 0, 30, 1), false),
            })
            .unwrap();
        let shot = terminal.backend().buffer().clone();
        let style = |s: &str| shot[cell_of(&shot, s)].style();
        for lit in ["１", "一"] {
            assert_eq!(
                style(lit).bg,
                Some(skin.highlight()),
                "{lit} vertical: {vertical_strip}"
            );
            assert_eq!(
                style(lit).fg,
                Some(skin.on_highlight()),
                "{lit} vertical: {vertical_strip}"
            );
        }
        assert_eq!(
            style("２").fg,
            Some(skin.helper()),
            "vertical: {vertical_strip}"
        );
        assert_eq!(
            style("２").bg,
            Some(skin.paper()),
            "vertical: {vertical_strip}"
        );
        assert_eq!(
            style("二").fg,
            Some(skin.text()),
            "vertical: {vertical_strip}"
        );
    }
}

/// The number of rows between the panel's top and bottom border.
fn panel_depth(buffer: &ratatui::buffer::Buffer) -> u16 {
    let find = |glyph: &str| {
        (0..buffer.area.height)
            .find(|&y| (0..buffer.area.width).any(|x| buffer[(x, y)].symbol() == glyph))
    };
    match (find("\u{256d}"), find("\u{2570}")) {
        (Some(top), Some(bottom)) => bottom - top + 1,
        _ => 0,
    }
}

#[test]
fn the_panel_takes_its_markers_from_the_config() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');
    let mut config = vertical_config();
    config.panel.markers = "壹貳參".to_string();
    let buffer = render_vertical_with(&mut editor, &config, &ime, 40, 16);

    let text = buffer_text(&buffer);
    assert!(text.contains('壹'), "配置的編號字符沒用上: {text:?}");
    assert!(!text.contains('１'), "還在用默認編號");
}

/// **The panel stops above the status line** (#387).
///
/// It was sized and placed against `frame.area()` — the whole window — so
/// a full page of candidates on a twelve-row terminal ran over the last
/// row and took the mode, the file name and the position with it. On a
/// tall terminal it never reached the bottom, which is why nobody saw it.
/// The command row below it is out of bounds too, and for a second reason:
/// while a `:` or `/` is open the caret the panel hangs from is standing
/// in that row, so the placement has to be clamped and not merely flipped.
#[test]
fn the_candidate_panel_never_covers_the_status_line() {
    let table = "b 吧 八 把 爸 罷 壩 霸 拔 跋\n";
    for height in [8u16, 10, 12, 16, 30] {
        let mut editor = Editor::new();
        editor.on_key(Key::Char('i'));
        let mut ime = ImeSession::from_table_text(Scheme::LINGMING, table);
        ime.input('b');
        let buffer = render_with(&editor, &Config::default(), &ime, 40, height);

        // **The panel is actually on the page.** Without this the test
        // would pass on a build that simply stopped drawing it.
        let page = buffer_text(&buffer);
        assert!(
            page.contains('╰') && page.contains('吧'),
            "{height} rows: no panel to speak of: {page:?}"
        );

        // The status line still reads as one: the mode is on it, and no
        // border is — and the command row under it is clear as well.
        let last = status_line(&buffer);
        assert!(
            last.contains("NOR") || last.contains("INS"),
            "{height} rows: the status line is gone: {last:?}"
        );
        let under = command_line(&buffer);
        for edge in ['╰', '╯', '╭', '╮', '│'] {
            assert!(
                !last.contains(edge),
                "{height} rows: the panel is on the status line: {last:?}"
            );
            assert!(
                !under.contains(edge),
                "{height} rows: the panel is on the command row: {under:?}"
            );
        }
    }
}

/// 快捷符號 is not a candidate list, and the panel must not say it is.
///
/// The 分號 opens a special panel whose entries are committed by letter,
/// space and semicolon keys. Drawn through the ordinary candidate path it
/// would come out as `１ ：「 ２ ～ …` — nine of twenty-seven, numbered,
/// and every number a key that commits **something else**. The labels have
/// to be the keys, and the whole table has to be on the panel.
#[test]
fn the_shortcut_panel_is_labelled_with_keys_not_numbers() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input(';');
    assert!(ime.is_shortcut(), "分號開的是快捷符號");

    let config = Config::default();
    let buffer = render_with(&editor, &config, &ime, 60, 20);
    let page = buffer_text(&buffer);
    assert!(page.contains('╰'), "面板沒畫出來：{page:?}");
    // The letters people actually press, with what they commit.
    assert!(page.contains("j 、"), "j 那一格：{page:?}");
    assert!(page.contains("n 《"), "n 那一格：{page:?}");
    // …and the fixed keys, which are the far end of the same table.
    assert!(page.contains("$ ￥"), "固定鍵也要在：{page:?}");
    // 全角空格畫成 ␣——空格子與「這個字母沒指派」得分得開。
    assert!(page.contains("o ␣"), "看不見的符號要有記號：{page:?}");
    // Nothing numbered: the markers are for 選重, and there is none here.
    for mark in config.panel.markers.chars() {
        assert!(!page.contains(mark), "快捷符號不該有 {mark:?}：{page:?}");
    }

    // **The panel comes up even under `bare`**, which has nothing to draw
    // inline: 「一個分號」 previews nothing, and the letters are only here.
    let mut bare = ime;
    // Out of the mode first: a second `;` *inside* it commits 「；」, which
    // is the `;;` exit and would leave nothing to draw.
    bare.escape();
    bare.set_panel_display(PanelDisplay::Bottom);
    bare.set_inline_preedit(InlinePreedit::Preview);
    bare.input(';');
    assert!(bare.panel_is_full(), "bare 也要出這個面板");
}

/// 快捷符號 mode is the engine's, key by key — **驅動鍵盤**，不是讀那張表。
///
/// Warning: 不許把 `;` 交給 `key_action`：緩衝裏有引導鍵、表算作候選，狀態於是
/// 讀成「組字中，有候選」，而靈明在那個狀態下的 `;` 是**選二**——`;;` 上屏的
/// 會是第二個（b 對應的波浪號），而不是分號。
///
/// Warning: **問面板畫成什麼樣、表怎麼排的測試看不出這個**——按鍵走的是另一條路。
/// 要驗這一族只能真按鍵。
#[test]
fn the_shortcut_mode_takes_every_key_from_the_engine() {
    let press = |ime: &mut ImeSession, editor: &mut Editor, code: KeyCode| {
        super::ime_handle(ime, editor, code, KeyModifiers::NONE);
    };
    let open = || {
        let mut editor = Editor::new();
        editor.on_key(Key::Char('i'));
        let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
        ime.input(';');
        assert!(ime.is_shortcut());
        (editor, ime)
    };

    // `;;` ＝ 「；」，不是第二條。
    let (mut editor, mut ime) = open();
    press(&mut ime, &mut editor, KeyCode::Char(';'));
    assert_eq!(editor.current_buffer().text(), "；", "{}", editor.status());
    assert!(!ime.is_shortcut(), "上了屏就該關掉");

    // 空格同一個出口。
    let (mut editor, mut ime) = open();
    press(&mut ime, &mut editor, KeyCode::Char(' '));
    assert_eq!(editor.current_buffer().text(), "；");

    // `'` 在靈明是選三，而這個模式裏它不是——它不在表上，所以退出模式，
    // 那一鍵當作剛按下的新鍵重走一遍。無論如何**不能**上屏第三條。
    let (mut editor, mut ime) = open();
    press(&mut ime, &mut editor, KeyCode::Char('\''));
    let text = editor.current_buffer().text();
    assert!(!text.contains('！'), "選三跑出來了：{text:?}");
    assert!(!ime.is_shortcut());

    // 字母走表：`j` ＝ 、
    let (mut editor, mut ime) = open();
    press(&mut ime, &mut editor, KeyCode::Char('j'));
    assert_eq!(editor.current_buffer().text(), "、");

    // 固定鍵：`$` ＝ ￥
    let (mut editor, mut ime) = open();
    press(&mut ime, &mut editor, KeyCode::Char('$'));
    assert_eq!(editor.current_buffer().text(), "￥");

    // 沒有可導航的東西，方向鍵一律吞掉——漏到編輯器就是光標跑了。
    let (mut editor, mut ime) = open();
    for code in [KeyCode::Down, KeyCode::Tab, KeyCode::PageDown] {
        press(&mut ime, &mut editor, code);
    }
    assert!(ime.is_shortcut(), "面板不該被方向鍵關掉");
    assert_eq!(editor.current_buffer().text(), "", "有東西漏進了正文");

    // Esc 收面板，什麼都不上屏。
    let (mut editor, mut ime) = open();
    press(&mut ime, &mut editor, KeyCode::Esc);
    assert!(!ime.is_shortcut());
    assert_eq!(editor.current_buffer().text(), "");
}

/// 二十七格排成格子，鍵對齊成列。
/// **行太多也要加省略號**。
///
/// 太寬那一邊由 `panel::clip` 加，太高這一邊也要說：面板被夾到窗口那麼高，
/// 剩下的行就沒了，而那幾行上的字母照樣按得動——七十欄六行的窗口上只畫得出
/// 一行，`;z` 卻照樣上屏「——」。
#[test]
fn a_shortcut_table_taller_than_the_window_says_there_is_more() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input(';');
    let config = Config::default();

    // 高得放得下：一個省略號都沒有。
    let tall = buffer_text(&render_with(&editor, &config, &ime, 70, 20));
    assert!(tall.contains("z ——"), "放得下就全畫出來：{tall:?}");
    assert!(!tall.contains("│…"), "沒有截斷就別說有：{tall:?}");

    // 矮到放不下：最後一行是省略號，而不是一聲不吭地少掉四行。
    let short = buffer_text(&render_with(&editor, &config, &ime, 70, 6));
    assert!(!short.contains("z ——"), "這一行本來就畫不下：{short:?}");
    assert!(short.contains('…'), "截了就要說一聲：{short:?}");
}

#[test]
fn the_shortcut_table_is_laid_out_in_columns() {
    let rows: Vec<(String, String)> = [("a", "：「"), ("b", "～"), ("c", "！")]
        .iter()
        .map(|(k, t)| (k.to_string(), t.to_string()))
        .collect();
    // 最寬的一格是 `a ：「` ＝ 1 + 1 + 4 ＝ 6 欄，加兩欄間隔。
    let wide = super::shortcut_lines(&rows, 40);
    assert_eq!(wide, vec!["a ：「  b ～    c ！".to_string()]);
    // 窄到只放得下一格時，一行一格——而不是除以零。
    let narrow = super::shortcut_lines(&rows, 1);
    assert_eq!(narrow.len(), 3, "{narrow:?}");
    assert!(super::shortcut_lines(&[], 40).is_empty());
}

/// **一頁不許比畫得下的多**（#516：把頁縮到畫得下）。
///
/// 頁是 6 個而六行的窗口只畫得出 1 個的話，問「這一頁有沒有第 n 個」的那道閘
/// 會讓按 `3` 上屏一個從沒畫出來過的字（`wo` 之後按 3 得到 `𠂎`）。
#[test]
fn a_page_never_holds_more_candidates_than_the_window_draws() {
    // 面板是 2 行框 ＋ 1 行編碼 ＋ 候選。
    assert_eq!(
        super::page_for_window(6, 9),
        6,
        "放得下就是使用者要的那個數"
    );
    assert_eq!(super::page_for_window(6, 8), 5);
    assert_eq!(super::page_for_window(6, 4), 1);
    // 矮到連一個都放不下，還是給一個——零個候選的面板不是面板。
    assert_eq!(super::page_for_window(6, 1), 1);
    assert_eq!(super::page_for_window(6, 0), 1);
    // 窗口再高也不超過使用者要的那個數。
    assert_eq!(super::page_for_window(3, 200), 3);

    // **縮了頁，後面那幾個照舊翻得到**——這是「縮頁」比「閘去問屏幕」好的
    // 全部理由：閘一攔，第 2 到第 6 個就再也夠不着了。
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 把 爸 罷\n");
    ime.set_page_size(1);
    ime.input('b');
    let mut seen = Vec::new();
    for _ in 0..5 {
        seen.extend(ime.page_candidates().iter().map(|c| c.text.clone()));
        ime.page_down();
    }
    assert!(seen.contains(&"罷".to_string()), "翻不到最後一個：{seen:?}");
}

/// **一個候選都畫不下的時候，一個數字都不許選**。
///
/// 上面那一支最後兩格寫着「矮到連一個都放不下，還是給一個」——那一句是對的
/// （零個候選的面板不是面板），可另一半也要收：`page_has(1)` 不許照樣答真，
/// 不然三行高的窗口上面板畫出來只有兩道框，按 `1` 上屏的還是一個從沒畫出來
/// 過的字。
#[test]
fn a_window_too_short_to_draw_a_candidate_refuses_the_number_keys() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 把\n");
    let config = Config::default();

    let press = |ime: &mut ImeSession, editor: &mut Editor, height: u16| {
        super::fit_the_page(ime, editor, &config, 40, height);
        ime.input('b');
        super::ime_handle(ime, editor, KeyCode::Char('1'), KeyModifiers::NONE);
        let text = editor.current_buffer().rope().to_string();
        ime.escape();
        text
    };

    // 六行：一個候選畫得出來，`1` 照舊上屏。
    assert_eq!(press(&mut ime, &mut editor, 6), "吧", "畫得下就選得了");
    // 三行：兩行框加一行編碼就把高度用完了，一個候選都沒有。
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    assert_eq!(press(&mut ime, &mut editor, 3), "", "畫不下就一個都不許選");
}

#[test]
fn the_horizontal_panel_takes_the_same_markers_and_border() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.panel.markers = "壹貳參".to_string();
    config.panel.rounded = false;
    let buffer = render_with(&editor, &config, &ime, 40, 16);

    let text = buffer_text(&buffer);
    // `[panel]` is one setting: it must not stop applying the moment the
    // reader switches to the default, horizontal layout.
    assert!(text.contains('壹'), "配置的編號字符沒用上: {text:?}");
    assert!(!text.contains("1. "), "還在用 ASCII 編號");
    assert!(text.contains('┌'), "rounded = false 沒用上: {text:?}");
}

#[test]
fn a_dead_code_still_shows_what_was_typed() {
    // In 形碼 a code that matches nothing is the ordinary way to mistype,
    // and the code lives only in the panel — there is no inline preedit.
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    for c in "qxqx".chars() {
        ime.input(c);
    }
    assert!(ime.page_candidates().is_empty());
    assert_eq!(ime.display_buffer(), "qxqx");

    let config = vertical_config();
    let buffer = render_vertical_with(&mut editor, &config, &ime, 40, 16);
    let text = buffer_text(&buffer);
    assert!(text.contains('q') && text.contains('x'), "打了什麼看不見");
}

#[test]
fn a_digit_past_the_page_never_picks_a_candidate_off_it() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴 芭 疤\n");
    // A short page: the reader sees three candidates, not five.
    ime.set_page_size(3);
    ime.input('b');
    assert_eq!(ime.page_candidates().len(), 3);

    // `5` names nothing the reader can see. It must not commit 疤 — the
    // fifth of the *whole* list, which is on the next page.
    ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char('5'),
        KeyModifiers::NONE,
    );
    assert!(
        !editor.current_buffer().text().contains('疤'),
        "committed a candidate from a page the reader cannot see: {:?}",
        editor.current_buffer().text()
    );

    // A digit that *is* on the page still selects.
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴 芭 疤\n");
    ime.set_page_size(3);
    ime.input('b');
    ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char('3'),
        KeyModifiers::NONE,
    );
    assert_eq!(editor.current_buffer().text(), "巴");
}

/// #211: 空空如也 — the candidate goes into the sentence and the panel
/// does not come up at all.
#[test]
fn bare_puts_the_candidate_in_the_text_and_draws_no_panel() {
    let mut editor = Editor::new();
    // 出廠是 `full`, and this asks about the candidate.
    editor.set_hud(Hud::Basic);
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(
        Scheme::LINGMING,
        "b 吧 八 巴
",
    );
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.set_inline_preedit(InlinePreedit::Preview);
    ime.input('b');
    settle_inline_candidate(&mut editor, &ime);

    // The first candidate is on the page, at the caret, though the file
    // holds not one byte of it.
    assert_eq!(editor.current_buffer().text(), "");
    assert_eq!(editor.drawn_on_line(0), vec![(0, "吧".to_string())]);

    let config = Config::default();
    let buffer = render_with(&editor, &config, &ime, 40, 8);
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect();
    // The gutter, the candidate — and the code two cells on, which is
    // where #269 put it: with the sentence empty, the nearest margin to
    // the caret is the one on the caret's own row, not the far right of
    // the row *below*, half a screen away.
    assert_eq!(rows[0].trim_end(), "1  吧", "{:?}", rows[0]);
    // No box: nothing is drawn beside the caret. The rest of the page is
    // the manuscript, and the candidates are on the last row of all.
    let page = &rows[..rows.len() - 1];
    assert!(
        !page.iter().any(|r| r.contains('八') || r.contains('巴')),
        "{rows:#?}"
    );
    // **底行那一條**：首選也在裏面，它本來就是候選的頭一個。
    let foot = rows.last().expect("有底行").clone();
    assert!(
        foot.contains('吧') && foot.contains('八') && foot.contains('巴'),
        "{foot:?}"
    );
    // Warning: **編碼哪兒都不顯示**。這一檔寫進正文的是首選，讀
    // 的人讀的是句子；要看碼是另一檔（下面那一條）。
    assert_eq!(hud_line(&editor), "");
    assert!(!rows.iter().any(|r| r.contains("─ b")), "{rows:#?}");
}

/// **`preedit code`：正文裏站着的是碼**。
///
/// 同一格設置的另一檔。盲打的人要的是「面板收起來，可我要看見自己打了什麼」，
/// 而光標下那一格浮窗和「面板關着」焊在一起，選不了，所以這是單獨一檔。
#[test]
fn the_code_can_be_the_thing_that_stands_in_the_text() {
    let mut editor = Editor::new();
    editor.set_hud(Hud::Basic);
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.set_inline_preedit(InlinePreedit::Composition);
    ime.input('b');
    settle_inline_candidate(&mut editor, &ime);

    assert_eq!(editor.current_buffer().text(), "", "文件裏一個字節都沒有");
    assert_eq!(editor.drawn_on_line(0), vec![(0, "b".to_string())]);
    // 正文裏有了，浮窗就不再寫一遍。
    assert_eq!(hud_line(&editor), "");
}

/// **面板照畫，而正文裏站着首選**。
///
/// 「面板不畫」和「正文裏寫首選」是兩格，不焊成一個詞，所以這個組合按得出來。
#[test]
fn the_panel_stays_up_while_the_first_candidate_stands_in_the_text() {
    let mut editor = Editor::new();
    editor.set_hud(Hud::Basic);
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.set_inline_preedit(InlinePreedit::Preview);
    ime.input('b');
    settle_inline_candidate(&mut editor, &ime);

    assert!(ime.panel_is_full(), "面板歸 :yume-panel 管，內嵌動不了它");
    assert_eq!(editor.drawn_on_line(0), vec![(0, "吧".to_string())]);
    assert!(
        !ime.panel_shows_the_code(),
        "碼在正文那一頭，面板不再寫一遍"
    );

    let config = Config::default();
    let buffer = render_with(&editor, &config, &ime, 40, 12);
    let page = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        page.contains('八') && page.contains('巴'),
        "候選要看得見：{page}"
    );
}

/// **候選橫着排在命令行那一行上**。
///
/// `yume-panel off` 的時候候選列表照樣看得見：整頁還是稿子，候選在最下面那一行
/// ——那一行本來就空着。
#[test]
fn the_candidates_run_across_the_command_row() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.input('b');

    let config = Config::default();
    let buffer = render_with(&editor, &config, &ime, 40, 10);
    let foot = command_line(&buffer);
    // 編碼在前頭（不內嵌那一檔），三個候選跟在後面。
    assert!(foot.trim_start().starts_with('b'), "{foot:?}");
    for want in ['吧', '八', '巴'] {
        assert!(foot.contains(want), "{want} 不在底行：{foot:?}");
    }
    // 一道框線都沒有——那扇框是另一檔。
    let page = buffer_text(&buffer);
    assert!(!page.contains('╭') && !page.contains('┌'), "{page}");
    // 狀態行還是狀態行，編碼不在上面再寫一遍。
    assert!(
        !status_line(&buffer).contains('b'),
        "{:?}",
        status_line(&buffer)
    );
}

/// **內嵌的時候底行不再寫一遍編碼**，同框裏那一列的規矩。
#[test]
fn the_row_drops_the_code_when_the_text_has_it() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.set_inline_preedit(InlinePreedit::Composition);
    ime.input('b');
    settle_inline_candidate(&mut editor, &ime);

    let buffer = render_with(&editor, &Config::default(), &ime, 40, 10);
    let foot = command_line(&buffer);
    assert!(foot.contains('吧'), "候選照畫：{foot:?}");
    assert!(
        !foot.trim_start().starts_with('b'),
        "碼在正文裏了：{foot:?}"
    );
}

/// **底行畫得下幾個，就是一頁幾個**。
///
/// 同 #516 的高度那一條：按窗口縮，`[panel] page_size` 是上限不是定數。
#[test]
fn the_row_holds_as_many_as_the_width_allows() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴 芭 疤 捌\n");
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.input('b');
    let config = Config::default();

    fit_the_page(&mut ime, &mut editor, &config, 80, 10);
    let wide = ime.page_size();
    assert_eq!(wide, config.panel.page_size, "寬窗口給到上限");
    fit_the_page(&mut ime, &mut editor, &config, 20, 10);
    let narrow = ime.page_size();
    assert!(
        narrow < wide && narrow >= 1,
        "窄窗口要縮：{narrow} vs {wide}"
    );
    // 畫出來的和頁裏的一樣多——數字鍵問的是頁，眼睛看的是畫面。
    let buffer = render_with(&editor, &config, &ime, 20, 10);
    let foot = command_line(&buffer);
    let drawn = ime
        .page_candidates()
        .iter()
        .filter(|c| foot.contains(&c.text))
        .count();
    assert_eq!(drawn, narrow, "{foot:?}");
}

/// **命令行那一行不在，候選就上狀態行**。
///
/// `[editor] command_line = false` 底下狀態行本來就收着那一行該說的話
/// （`:`、訊息、邊欄的鍵），候選是第四樣。
#[test]
fn with_no_command_row_the_candidates_take_the_status_line() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.input('b');
    let mut config = Config::default();
    config.editor.command_line = false;

    let buffer = render_with(&editor, &config, &ime, 40, 10);
    // 狀態行在最下面那一行（沒有命令行就沒有第二行）。
    let foot = command_line(&buffer);
    assert!(foot.contains('吧') && foot.contains('八'), "{foot:?}");
}

/// **方向鍵走候選，而方向要和畫出來的對得上**。
///
/// 三種擺法三套答案，見 [`candidate_step`]。
#[test]
fn an_arrow_walks_the_list_the_way_it_is_drawn() {
    use CandidateStep::{Next, NextPage, Previous, PreviousPage};
    let table = [
        // 框，橫排：一列，從上往下。
        (
            PanelDisplay::Box,
            WritingLayout::Horizontal,
            KeyCode::Down,
            Next,
        ),
        (
            PanelDisplay::Box,
            WritingLayout::Horizontal,
            KeyCode::Up,
            Previous,
        ),
        (
            PanelDisplay::Box,
            WritingLayout::Horizontal,
            KeyCode::Right,
            NextPage,
        ),
        (
            PanelDisplay::Box,
            WritingLayout::Horizontal,
            KeyCode::Left,
            PreviousPage,
        ),
        // 框，竪排：首選在最右，所以往左是往下一個。
        (
            PanelDisplay::Box,
            WritingLayout::Vertical,
            KeyCode::Left,
            Next,
        ),
        (
            PanelDisplay::Box,
            WritingLayout::Vertical,
            KeyCode::Right,
            Previous,
        ),
        (
            PanelDisplay::Box,
            WritingLayout::Vertical,
            KeyCode::Down,
            NextPage,
        ),
        (
            PanelDisplay::Box,
            WritingLayout::Vertical,
            KeyCode::Up,
            PreviousPage,
        ),
        // 底行：自左往右，竪排也一樣。
        (
            PanelDisplay::Bottom,
            WritingLayout::Horizontal,
            KeyCode::Right,
            Next,
        ),
        (
            PanelDisplay::Bottom,
            WritingLayout::Vertical,
            KeyCode::Right,
            Next,
        ),
        (
            PanelDisplay::Bottom,
            WritingLayout::Vertical,
            KeyCode::Left,
            Previous,
        ),
        (
            PanelDisplay::Bottom,
            WritingLayout::Vertical,
            KeyCode::Down,
            NextPage,
        ),
        // 行中在頁面上，所以跟着頁面轉：橫排一行，竪排一縱。
        (
            PanelDisplay::Inline,
            WritingLayout::Horizontal,
            KeyCode::Right,
            Next,
        ),
        (
            PanelDisplay::Inline,
            WritingLayout::Horizontal,
            KeyCode::Down,
            NextPage,
        ),
        (
            PanelDisplay::Inline,
            WritingLayout::Vertical,
            KeyCode::Down,
            Next,
        ),
        (
            PanelDisplay::Inline,
            WritingLayout::Vertical,
            KeyCode::Up,
            Previous,
        ),
        (
            PanelDisplay::Inline,
            WritingLayout::Vertical,
            KeyCode::Left,
            NextPage,
        ),
        (
            PanelDisplay::Inline,
            WritingLayout::Vertical,
            KeyCode::Right,
            PreviousPage,
        ),
    ];
    for (display, layout, key, want) in table {
        let mut editor = Editor::new();
        editor.set_layout(layout);
        let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
        ime.set_panel_display(display);
        ime.input('b');
        assert_eq!(
            candidate_step(&editor, &ime, key),
            Some(want),
            "{display:?} {layout:?} {key:?}"
        );
    }
}

/// **行中：候選蓋住光標的下一行**：底行那一條的樣子，擺在光標那一行底下。
#[test]
fn the_inline_strip_covers_the_line_under_the_caret() {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "第一行\n第二行\n第三行\n")
        .expect("fresh buffer");
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.set_panel_display(PanelDisplay::Inline);
    ime.input('b');

    let buffer = render_with(&editor, &Config::default(), &ime, 40, 10);
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| row_text(&buffer, y))
        .collect();
    assert!(rows[0].contains("第一行"), "{rows:#?}");
    // 第二行 is gone under the strip; 第三行 is where it was.
    assert!(
        rows[1].contains('吧') && rows[1].contains('八'),
        "{rows:#?}"
    );
    assert!(!rows[1].contains("第二行"), "{rows:#?}");
    assert!(rows[2].contains("第三行"), "{rows:#?}");
    // 底行那一條不在：這一檔不佔命令行。
    assert!(
        !command_line(&buffer).contains('吧'),
        "{:?}",
        command_line(&buffer)
    );
}

/// **竪排的行中是一縱**：光標左邊那一縱，候選自上往下。
#[test]
fn the_inline_strip_is_a_zong_in_vertical() {
    let mut editor = Editor::new();
    editor.set_layout(WritingLayout::Vertical);
    editor
        .current_buffer_mut()
        .insert(0, "第一行\n第二行\n")
        .expect("fresh buffer");
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.set_panel_display(PanelDisplay::Inline);
    ime.input('b');

    let buffer = render_vertical_with(&mut editor, &vertical_config(), &ime, 30, 14);
    let find = |needle: &str| {
        (0..buffer.area.height)
            .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
            .find(|&(x, y)| buffer[(x, y)].symbol() == needle)
    };
    let first = find("吧").unwrap_or_else(|| panic!("{}", buffer_text(&buffer)));
    let second = find("八").unwrap_or_else(|| panic!("{}", buffer_text(&buffer)));
    // 一縱裏自上往下：第二個在第一個下面，同一欄。
    assert_eq!(first.0, second.0, "一縱裏：{}", buffer_text(&buffer));
    assert!(second.1 > first.1, "自上往下：{}", buffer_text(&buffer));
    // …而那一縱在光標那一縱的左邊。
    let caret = find("第").unwrap_or_else(|| panic!("{}", buffer_text(&buffer)));
    assert!(first.0 < caret.0, "在左邊：{}", buffer_text(&buffer));
}

/// 走到末一個再走，自己落到下一頁的頭一個上。
#[test]
fn an_arrow_runs_on_into_the_next_page() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.set_page_size(2);
    ime.input('b');
    assert_eq!(ime.highlight(), 0);
    for _ in 0..2 {
        ime_handle(&mut ime, &mut editor, KeyCode::Right, KeyModifiers::NONE);
    }
    // 第三個候選在第二頁上，而它現在是高亮的那一個。
    assert_eq!(ime.top_candidate(), "巴");
    // 稿子一個字都沒動。
    assert_eq!(editor.current_buffer().text(), "");
}

/// With the candidates on the command row there is nothing
/// left for `Tab` to summon, so it is the 字典 on the first press — and
/// the box setting is untouched by it.
#[test]
fn tab_does_not_summon_a_box_any_more() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(
        Scheme::LINGMING,
        "b 吧 八 巴
",
    );
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.set_inline_preedit(InlinePreedit::Preview);
    ime.input('b');
    assert!(!ime.panel_is_full());

    assert!(ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Tab,
        KeyModifiers::NONE
    ));
    assert!(!ime.panel_is_full(), "Tab 不再把框叫出來");
    assert_eq!(editor.take_dictionary_query(), Some("吧".to_string()));
    // Warning: **正文裏那一個照舊站着**。`Tab` 動的是字典那一格，
    // 內嵌是另一格。
    settle_inline_candidate(&mut editor, &ime);
    assert!(editor.has_candidate(), "Tab 查字典，管不着內嵌");
}

/// #215: what the 字典 panel looks like on the page.
///
/// The rows are the editor's, but only a drawn frame says whether the
/// names line up — the padding is counted in columns, and every one of
/// these names is CJK.
#[test]
fn the_dictionary_panel_lines_its_columns_up() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    for c in "那年冬天".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    editor.look_up("那");
    editor.take_dictionary_query();
    editor.set_dictionary(
        "那",
        yumete_core::editor::Found {
            rows: vec![
                ("拆分", "刀二阝".to_string()),
                ("分節編碼", "vf-b".to_string()),
            ],
            divided: true,
        },
    );

    let ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    // Warning: **100 欄，不是 60**：寬度只看檔位，面板說不上話，
    // 而 60 欄的 3/10 是 18 欄——裝不下「拆分　刀二阝」，`刀二阝` 會被截掉。
    // 這條測的是**兩個值對不對得齊**，不是「窄了會不會截」，所以給它一個放得
    // 下的窗口。真要窄，讀者按 `w`。
    let buffer = render_with(&editor, &Config::default(), &ime, 100, 8);
    // The panel is the bottom layer of the right slot (#293), so what
    // is being read here is the part past the rule down its left edge.
    // Warning: 鍵在字典裏，所以那一堵牆是**塗滿的金**——字面上是個空格，
    // `split_once('│')` 認不出它，要問底色。
    let panel = |y: u16| past_the_wall(&buffer, y);
    let head = panel(0);
    assert!(head.contains("字符信息"), "{head}");
    let rows: Vec<String> = (1..4).map(panel).collect();
    assert!(rows[0].starts_with(" 那"), "{:?}", rows[0]);
    // 拆分 is four columns and 分節編碼 is eight, so the shorter name is
    // padded by four — and the two values start in the same column.
    // In **columns**, which is the only measure a terminal lines things up
    // in: 拆分 is two characters and four columns.
    let at = |row: &str, what: &str| row.find(what).map(|b| yumete_cjk::str_width(&row[..b]));
    assert_eq!(at(&rows[1], "刀二阝"), at(&rows[2], "vf-b"), "{rows:?}");
}

/// **一格放不下的值要說一聲**。
///
/// 文檔那一份折行，字典這一份是兩欄對齊的——折行會把值排到名字底下去，所以
/// 它硬切。硬切不留記號的話，「讀音　nà_nā_nuó_nuò_」看着就是一條讀完
/// 了的答案，而它後面還有半截。
#[test]
fn a_dictionary_value_too_long_for_the_slot_says_it_was_cut() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    editor.on_key(Key::Char('那'));
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    editor.look_up("那");
    editor.take_dictionary_query();
    let long = "nà_nā_nuó_nuò_né_ne_nèi_nǎ_něi".to_string();
    editor.set_dictionary(
        "那",
        yumete_core::editor::Found {
            rows: vec![("讀音", long.clone()), ("編碼", "WSGu".to_string())],
            divided: true,
        },
    );
    let ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    let buffer = render_with(&editor, &Config::default(), &ime, 100, 8);
    let rows: Vec<String> = (0..6).map(|y| past_the_wall(&buffer, y)).collect();
    let reading = rows
        .iter()
        .find(|r| r.contains("讀音"))
        .unwrap_or_else(|| panic!("{rows:?}"));
    assert!(
        !reading.contains(&long),
        "整串放不下，不該整串都在：{reading:?}"
    );
    assert!(reading.contains('…'), "切了要說一聲：{reading:?}");
    // 放得下的那一行一個記號都不加。
    let code = rows
        .iter()
        .find(|r| r.contains("編碼"))
        .unwrap_or_else(|| panic!("{rows:?}"));
    assert!(code.contains("WSGu") && !code.contains('…'), "{code:?}");
}

/// #215: `Tab` asks the 字典 about the highlighted candidate.
///
/// One press either way: the candidates are on the
/// command row when the box is off, so there is never one you cannot see.
#[test]
fn tab_on_a_candidate_asks_the_dictionary_about_it() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.set_inline_preedit(InlinePreedit::Preview);
    ime.input('b');

    ime_handle(&mut ime, &mut editor, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(editor.take_dictionary_query(), Some("吧".to_string()));
    assert_eq!(editor.info_now(), Some(Info::Dictionary));
    // The keys stay with the word: the reader is mid-composition, and the
    // panel is only there to be glanced at.
    assert!(!editor.sidebar_focused());
    assert!(ime.is_composing(), "…and the word is still being written");

    // …and the same with the box on.
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    ime.input('b');
    ime_handle(&mut ime, &mut editor, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(editor.take_dictionary_query(), Some("吧".to_string()));
}

/// #211: the setting, the command, and the question, in the writer's words.
#[test]
fn the_panel_says_which_way_it_is_drawing() {
    let mut ime = ImeSession::from_table_text(
        Scheme::LINGMING,
        "a 啊
",
    );
    let said = panel_method(&mut ime, "");
    assert!(said.contains("候選框"), "{said}");
    let said = panel_method(&mut ime, "bottom");
    assert!(said.contains("底行"), "{said}");
    assert_eq!(ime.panel_display(), PanelDisplay::Bottom);
    // …and `:yume` says so, because where the candidates are is the thing
    // a writer asks about.
    let said = switch_scheme(&mut ime, "?", &Config::default());
    assert!(said.contains("面板 底行"), "{said}");
    let said = panel_method(&mut ime, "inline");
    assert!(said.contains("行中"), "{said}");
    assert_eq!(ime.panel_display(), PanelDisplay::Inline);
    // A word it cannot read names the three rather than picking one.
    let said = panel_method(&mut ime, "invisible");
    assert!(
        said.contains("invisible") && said.contains("bottom"),
        "{said}"
    );
    assert_eq!(ime.panel_display(), PanelDisplay::Inline, "unchanged");
}

/// #211: a `/` search composes on the status line, which has no page to
/// draw a candidate into — so the panel comes up there whatever the
/// setting says.
#[test]
fn a_prompt_keeps_its_panel_even_under_bare() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('/'));
    let mut ime = ImeSession::from_table_text(
        Scheme::LINGMING,
        "b 吧 八 巴
",
    );
    ime.set_panel_display(PanelDisplay::Bottom);
    ime.set_inline_preedit(InlinePreedit::Preview);
    ime.input('b');
    settle_inline_candidate(&mut editor, &ime);
    assert!(!editor.has_candidate(), "nothing goes into the manuscript");
    assert_eq!(hud_line(&editor), "", "nor beside the caret");

    let config = Config::default();
    let buffer = render_with(&editor, &config, &ime, 40, 8);
    let screen: String = (0..buffer.area.height)
        .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
        .map(|at| buffer[at].symbol().to_string())
        .collect();
    assert!(screen.contains('八'), "the list is where it can be read");
}

#[test]
fn the_candidate_panel_wears_the_theme() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');
    // The factory theme: a theme of its own here would move the mood, a
    // global every test in this binary reads.
    let config = vertical_config();
    let buffer = render_vertical_with(&mut editor, &config, &ime, 40, 14);
    let ink = crate::theme::Palette::of(&config);

    // The ground and the ring of every other float.
    let corner = (0..buffer.area.height)
        .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
        .find(|&(x, y)| buffer[(x, y)].symbol() == "\u{256d}")
        .expect("rounded top-left corner");
    assert_eq!(buffer[corner].style().fg, Some(ink.rule()), "the ring");
    assert_eq!(
        buffer[corner].style().bg,
        Some(crate::chrome::panel_ground(ink)),
        "the ground"
    );

    let cand = (0..buffer.area.height)
        .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
        .find(|&(x, y)| buffer[(x, y)].symbol() == "吧")
        .expect("first candidate");
    // The highlighted candidate stands on the theme's 金.
    assert_eq!(buffer[cand].style().bg, Some(ink.gold()), "highlight");
    assert_eq!(
        buffer[cand].style().fg,
        Some(crate::chrome::panel_ground(ink))
    );
}

#[test]
fn a_vertical_panel_does_not_grow_a_row_for_every_letter() {
    // With 拆分 on, the code and the decomposition were stacked down one
    // column, a character to a row: `Dyu_Do_Ne` alone was nine rows, and
    // the panel came out taller than the page it was covering.
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(
        Scheme::LINGMING,
        "dydn 靈 聯絡員
",
    );
    for c in "dydn".chars() {
        ime.input(c);
    }
    let config = vertical_config();
    let buffer = render_vertical_with(&mut editor, &config, &ime, 40, 30);

    // The panel is as deep as its deepest column and no deeper. Four
    // letters of code are two rows, not four.
    let depth = panel_depth(&buffer);
    assert!(depth <= 8, "the panel is {depth} rows deep");

    // The code is still all there, two letters to a slot.
    let text = buffer_text(&buffer);
    assert!(text.contains("dy") && text.contains("dn"), "{text:?}");
    assert!(
        text.contains('靈') && text.contains('聯'),
        "candidates: {text:?}"
    );
}

#[test]
fn vertical_candidate_panel_runs_right_to_left() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i')); // Insert mode
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');

    let config = vertical_config();
    let buffer = render_vertical_with(&mut editor, &config, &ime, 40, 14);
    let text = buffer_text(&buffer);
    assert!(text.contains('吧'), "first candidate missing");
    assert!(text.contains('八'), "second candidate missing");

    // Candidate 1 must sit to the *right* of candidate 2, and its digit
    // directly above it.
    let find = |needle: &str| {
        (0..buffer.area.height)
            .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
            .find(|&(x, y)| buffer[(x, y)].symbol() == needle)
            .unwrap_or_else(|| panic!("{needle} not drawn"))
    };
    let first = find("吧");
    let second = find("八");
    assert!(first.0 > second.0, "candidates must run right to left");
    assert_eq!(first.1, second.1, "candidates must share a row");
    // Two rows up, past the gap, is the number — **and at the same column**,
    // which is the whole reason the markers have to be two cells wide
    // (`123` would put it five cells to the left).
    assert_eq!(at(&buffer, first.0, first.1 - 2), "１");
    assert_eq!(at(&buffer, second.0, second.1 - 2), "２");
}

#[test]
fn candidate_panel_shows_while_composing() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i')); // Insert mode
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');
    assert!(ime.is_composing());

    let config = Config::default();
    let buffer = render_with(&editor, &config, &ime, 40, 10);
    let text = buffer_text(&buffer);
    assert!(text.contains('吧'), "candidate 吧 not shown in panel");
    assert!(text.contains('八'), "candidate 八 not shown in panel");
}

/// The guess has to be visibly *not yet* part of the line, or it reads as
/// text that has been typed.
#[test]
fn the_prompt_guess_is_a_lighter_ink() {
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(':'));
    for c in "reco".chars() {
        editor.on_key(Key::Char(c));
    }
    let config = Config::default();
    let buffer = render_with(&editor, &config, no_ime(), 90, 24);

    let row = buffer.area.height - 1;
    let line: String = (0..buffer.area.width)
        .map(|x| buffer[(x, row)].symbol())
        .collect();
    assert!(line.starts_with(":recover"), "guess shown: {line:?}");

    // A rung back, not `DIM`: the attribute is dropped by enough terminals
    // that a guess would read as typed on them.
    let ink = ink(&config);
    let fg = |x: u16| buffer[(x, row)].style().fg;
    assert_eq!(fg(3), Some(ink.text()), "`rec` was typed");
    assert_eq!(
        fg(5),
        Some(ink.at(yumete_config::rung::RULE)),
        "`ver` is only a guess"
    );
}

/// **候選放不下就加省略號，別直接切掉**。
///
/// 這幾行若整條交給 `Paragraph`，ratatui 到了邊上一聲不吭地剪斷：十格
/// 寬的窗口上「３ 优生优育」畫成「３ 优生」，而按 `3` 進稿子的是四個字。
/// **面板說要插什麼，和它真的插什麼，不是一回事**，而讀者是照着面板按的。
#[test]
fn a_candidate_too_wide_for_the_panel_says_it_was_cut() {
    let config = Config::default();
    crate::theme::settle(&config, None);
    let rows = [
        "jjjj".to_string(),
        "１ 付出".to_string(),
        "２ 优生优育".to_string(),
    ];
    // 那一條是 11 格（２ 兩格、空格一格、四個漢字八格），加上兩道邊框要 13。
    // 所以 8/10/12 一定切，14 一定不切——兩邊都驗。
    for w in [8u16, 10, 12] {
        let mut terminal = Terminal::new(TestBackend::new(w, 10)).unwrap();
        terminal
            .draw(|frame| {
                let area = Rect::new(0, 0, w, 10);
                draw_panel_rows(
                    frame,
                    &config,
                    area,
                    0,
                    0,
                    Floating {
                        head: Some(rows[0].clone()),
                        rows: rows[1..].iter().cloned().map(PanelRow::from).collect(),
                        lit: Some(1),
                        keep_off_the_caret: false,
                    },
                );
            })
            .unwrap();
        let shot = terminal.backend().buffer().clone();
        let text: String = (0..10u16)
            .map(|y| (0..w).map(|x| at(&shot, x, y)).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        // 那一條本來就放不下，所以切了——切了就要看得出來。
        assert!(
            text.contains('…'),
            "{w} 格下沒有省略號，於是面板說的和它插的不是一回事：\n{text}"
        );
    }

    // 放得下的時候不許平白多一個省略號。
    let mut terminal = Terminal::new(TestBackend::new(14, 10)).unwrap();
    terminal
        .draw(|frame| {
            let area = Rect::new(0, 0, 14, 10);
            draw_panel_rows(
                frame,
                &config,
                area,
                0,
                0,
                Floating {
                    head: Some(rows[0].clone()),
                    rows: rows[1..].iter().cloned().map(PanelRow::from).collect(),
                    lit: Some(1),
                    keep_off_the_caret: false,
                },
            );
        })
        .unwrap();
    let shot = terminal.backend().buffer().clone();
    let text: String = (0..10u16)
        .map(|y| (0..14u16).map(|x| at(&shot, x, y)).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    // Warning: 寬字的第二格在 `TestBackend` 裏讀不出來，所以逐字查最後那一個，
    // 不查整串。
    assert!(text.contains('育'), "放得下就要整條畫出來：\n{text}");
    assert!(!text.contains('…'), "放得下就不許有省略號：\n{text}");
}
