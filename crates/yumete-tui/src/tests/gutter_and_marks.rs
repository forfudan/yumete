//! The gutter and the marks drawn beside or over the writing: numbers, the
//! change bar, diagnostics, fold marks, indent guides, whitespace and line
//! break marks, flashes and rulers.

use super::*;

/// #283. The fold mark stands out so it is not taken for a plain `>`.
/// The glyph itself cannot change — every
/// ellipsis Unicode has is East Asian *Ambiguous*, and a table is where the
/// two width tables must agree to the cell — so the ink carries it: 金, and
/// bold, on a page that is otherwise a run of greys.
#[test]
fn the_fold_mark_is_not_in_the_ink_of_the_writing_it_stands_after() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃宇宙洪荒日月盈昃";
    let source = format!("| 地名 | 小傳 |\n| --- | --- |\n| 洛陽 | {long} |");
    let config = Config::default();
    // **The pane is the only surface the mark is drawn on**: in `tb`
    // mode no letter or symbol of the source is hidden on the prose page,
    // and the pane opens on 軟折行 — so the cap has to be asked for with
    // one `␣t w`, which is the ring's second stop.
    for keys in [vec!['j', 'j', ' ', 't', 't', ' ', 't', 'w']] {
        let mut editor = editor_with(&source);
        for key in keys.iter().copied() {
            editor.on_key(Key::Char(key));
        }
        let how: String = keys.iter().collect();
        // Narrower than the cell, so the cut column cannot be given all
        // of it back out of the spare width (`table::share_spare`).
        let frame = render(&editor, &config, 60, 10);
        // The grid alone: the pane's panel prints the whole cell down the
        // right, and the mark is never drawn in it.
        let rows: Vec<String> = (0..10).map(|y| grid_half(&frame, y)).collect();
        let y = rows
            .iter()
            // **The row this test is about**: the one that has the name
            // *and* a fold mark on it. A bare `洛陽` is on the page twice
            // — the panel beside the prose page lists the cells too — and
            // it matched the rule row's half of it. Asking for both is
            // also the only needle that works in either drawing, since the
            // pane re-glyphs the pipes away. (#379 moved the column strip
            // down a level, which is what turned this up.)
            .position(|row| row.contains("洛陽") && row.contains('>'))
            .unwrap_or_else(|| panic!("the row is on the page ({how}):\n{}", rows.join("\n")))
            as u16;
        let text = &rows[y as usize];
        let mark = frame[(column_of(text, ">"), y)].style();
        let word = frame[(column_of(text, "甲"), y)].style();
        assert!(
            mark.add_modifier.contains(Modifier::BOLD),
            "the mark is bold ({how}): {mark:?}"
        );
        assert!(
            !word.add_modifier.contains(Modifier::BOLD),
            "and the writing beside it is not ({how}): {word:?}"
        );
        assert_ne!(
            mark.fg, word.fg,
            "and it is not in the writing's ink ({how})"
        );
    }
}

/// The gutter is furniture: it does not scroll with the writing.
///
/// Line numbers that slid away with the text would leave the reader with
/// no way to say where they are.
/// Relative numbers count from the head of a selection and from the
/// primary cursor, as vim and helix were measured to.
#[test]
fn relative_numbers_count_from_the_head_and_the_primary_cursor() {
    let text: String = (1..=12).map(|i| format!("line {i}\n")).collect();
    let mut editor = editor_with(&text);
    let mut config = bare();
    config.editor.line_numbers = LineNumbers::Relative;
    // The rows below are counted at the old default of three.
    config.editor.scrolloff = 3;
    let gutter = |buffer: &ratatui::buffer::Buffer, row: u16| -> String {
        row_text(buffer, row)
            .chars()
            .take(3)
            .collect::<String>()
            .trim()
            .to_string()
    };
    // Cursor on line 5: its own number, the others their distance.
    for _ in 0..4 {
        editor.on_key(Key::Char('j'));
    }
    let buffer = render(&editor, &config, 30, 13);
    assert_eq!(gutter(&buffer, 4), "5");
    assert_eq!(
        (gutter(&buffer, 3), gutter(&buffer, 5)),
        ("1".into(), "1".into())
    );
    assert_eq!(gutter(&buffer, 0), "4");
    // Lines 5 to 8 selected downward: the count runs from the head, 8.
    for _ in 0..4 {
        editor.on_key(Key::Char('x'));
    }
    let buffer = render(&editor, &config, 30, 13);
    assert_eq!(gutter(&buffer, 7), "8");
    assert_eq!(gutter(&buffer, 4), "3", "line 5 is three above the head");
    assert_eq!(gutter(&buffer, 8), "1");
    // Cursors on 5, 6, 7 and 8 (`C` adds one below, and the newest is
    // the primary): the count runs from 8, as helix counts.
    let mut editor = editor_with(&text);
    for _ in 0..4 {
        editor.on_key(Key::Char('j'));
    }
    for _ in 0..3 {
        editor.on_key(Key::Char('C'));
    }
    let buffer = render(&editor, &config, 30, 13);
    assert_eq!(gutter(&buffer, 7), "8");
    assert_eq!(
        gutter(&buffer, 4),
        "3",
        "line 5, the first cursor, is three above the primary"
    );
    assert_eq!(gutter(&buffer, 8), "1");
}

#[test]
fn the_gutter_stays_where_it_is_while_the_writing_slides() {
    let mut editor = editor_with("abcdefghijklmnopqrstuvwxyz");
    editor.set_soft_wrap(false);
    let mut config = bare();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('l'));
    let buffer = render(&editor, &config, 14, 4);
    let row = row_text(&buffer, 0);
    assert!(
        row.trim_start().starts_with('1'),
        "the number is still there: {row:?}"
    );
    assert!(
        row.trim_end().ends_with("xyz"),
        "and the tail of the line beside it: {row:?}"
    );
}

#[test]
fn the_change_bar_colours_the_cell_between_the_number_and_the_writing() {
    // 第 2 行新添、第 3 行改過，第 1、4 行没動過。
    let mut editor = editor_with("一\n二\n三\n四");
    with_diff(&mut editor, "@@ -1,0 +2,1 @@\n@@ -3 +3 @@\n");
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    let ink = ink(&config);
    let bar = bar_column(&editor, &config);
    let page = ink.page().bg;
    // **一個字，不是一塊底色**（同 helix：更細，而且和正文中間還有一些
    // 距離）。`▍` 只佔格子的八分之五又靠左，右邊那條縫
    // 是字形自己留的。所以驗的是**墨**和**那個字**，底色一路是紙。
    assert_eq!(buffer[(bar, 0)].symbol(), " ", "第 1 行没動過");
    assert_eq!(
        buffer[(bar, 1)].symbol(),
        super::CHANGE_BAR,
        "第 2 行是新添的"
    );
    assert_eq!(
        buffer[(bar, 1)].style().fg,
        Some(ink.vcs(crate::theme::Accent::Green)),
        "新添是綠的"
    );
    assert_eq!(buffer[(bar, 2)].symbol(), super::CHANGE_BAR, "第 3 行改過");
    assert_eq!(
        buffer[(bar, 2)].style().fg,
        Some(ink.vcs(crate::theme::Accent::Azure)),
        "改過是藍的"
    );
    assert_eq!(buffer[(bar, 3)].symbol(), " ", "第 4 行没動過");
    assert_eq!(buffer[(bar, 1)].style().bg, page, "底色一路是紙");
    // Warning: **號碼一個都没丟，正文一欄都没挪。** 這一條佔的是本來就空着的那
    // 一格（`GUTTER_AIR`），所以版心不動——功能落地那天頁面重排是這個設計
    // 從一開始要躲開的事。
    assert_eq!(row_text(&buffer, 1).trim_end(), "2 ▍二");
}

#[test]
fn a_deletion_is_an_edge_on_the_line_under_the_gap_not_a_filled_cell() {
    // 舊檔的第 3 行整個没了：`+2,0` 的 2 是缺口**上面**那一行。
    let mut editor = editor_with("一\n二\n三\n四");
    with_diff(&mut editor, "@@ -3,1 +2,0 @@\n");
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    let ink = ink(&config);
    let bar = bar_column(&editor, &config);
    assert_eq!(at(&buffer, bar, 2), "▔", "剪口畫在缺口下面那一行的頭上");
    assert_eq!(at(&buffer, bar, 1), " ", "缺口上面那一行自己没動過");
    // 一條邊，不是一格底色：那一行還在，塗滿會説成「這一行没了」。
    assert_eq!(buffer[(bar, 2)].style().bg, ink.page().bg);
    assert_eq!(buffer[(bar, 2)].style().fg, Some(ink.mark()));
}

#[test]
fn the_cut_falls_back_to_ascii_where_a_block_would_take_two_cells() {
    // U+2580–U+259F 整塊是 East Asian Ambiguous：CJK 字體的終端把它畫成兩
    // 格，而這一格只有一格寬——多出來的那一格會把整行推歪。
    assert_eq!(cut_glyph(true, true), "▔");
    assert_eq!(cut_glyph(false, true), "▁");
    assert_eq!(cut_glyph(true, false), "-");
    assert_eq!(cut_glyph(false, false), "_");
    for glyph in [cut_glyph(true, false), cut_glyph(false, false)] {
        assert!(
            glyph.is_ascii(),
            "退路要是任何字體都只佔一格的東西：{glyph}"
        );
    }
}

/// 次序照 helix：**診斷｜空｜號碼｜空｜改動條**
/// （`GutterConfig::default`，25.07.1 的出廠值）。
#[test]
fn a_servers_complaint_takes_the_leftmost_column_the_way_helix_orders_them() {
    use yumete_core::problem::Severity;
    let (mut editor, path) = editor_on_disk("a.rs", "一\n二\n三\n四\n");
    editor.set_problems(
        path,
        "test".into(),
        vec![said(1, Severity::Error), said(2, Severity::Warn)],
    );
    // The lane is the subject: the message after the line is not.
    editor.set_end_of_line_diagnostics(None);
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    let ink = ink(&config);
    let cell = PROBLEM_COLUMN;
    assert_eq!(buffer[(cell, 0)].style().bg, ink.page().bg, "第 1 行没話說");
    assert_eq!(
        buffer[(cell, 1)].style().bg,
        Some(ink.mark()),
        "第 2 行有個錯：朱"
    );
    assert_eq!(
        buffer[(cell, 2)].style().bg,
        Some(ink.short_wash(crate::theme::Accent::Amber)),
        "第 3 行是個警告：淡琥珀"
    );
    // Warning: **錯那一格不寫字，另外三檔寫**：朱靠一塊滿的
    // 顏色說話，而淡底太淡，光靠它認不出是哪一檔。
    assert_eq!(at(&buffer, cell, 1), " ", "朱是一塊滿的顏色");
    assert_eq!(at(&buffer, cell, 2), "!", "警告有個字");
    // 診斷和號碼中間有一格空氣，那也是 helix 的（`Spacer`）。
    assert_eq!(row_text(&buffer, 1).trim_end(), "  2  二");
    assert_eq!(
        row_text(&buffer, 0).trim_end(),
        "  1  一",
        "没話說的那一行照舊"
    );
}

/// Warning: **散文稿一格都不多花。** 那兩欄是從正文身上要的，而中文裏兩格是一個
/// 整字——一本小説永遠不會有語言服務器，卻要為它讓出一個字的版心，是不划算
/// 的。判準是緩衝區的語法，不是「服務器起來了没有」：後者會讓版心隨一個子
/// 進程的生死伸縮。
#[test]
fn a_manuscript_does_not_pay_for_a_column_it_can_never_use() {
    let (prose, _) = editor_on_disk("第一章.md", "一\n二\n三\n四\n");
    let (code, _) = editor_on_disk("c.rs", "一\n二\n三\n四\n");
    let mode = LineNumbers::Absolute;
    assert_eq!(
        gutter_width(4, mode, prose.writes_code()),
        3,
        "號碼 ＋ 兩格空氣"
    );
    assert_eq!(
        gutter_width(4, mode, code.writes_code()),
        5,
        "再加診斷那一欄"
    );

    let config = Config::default();
    let buffer = render(&prose, &config, 20, 8);
    assert_eq!(row_text(&buffer, 0).trim_end(), "1  一");
}

/// **End-of-line diagnostics**: off out of the factory; `basic` writes
/// errors and warnings after their line, `full` every level; the loudest
/// on a line wins, cut with `…` at the edge, not on the line being typed,
/// and moving with an inserted line.
#[test]
fn a_complaint_is_written_after_its_line() {
    use yumete_core::problem::{Problem, Severity};
    let (mut editor, path) = editor_on_disk("e.rs", "fn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n");
    let one = |line: usize, severity: Severity, message: &str| Problem {
        line,
        utf16_column: 0,
        severity,
        message: message.into(),
        source: None,
        code: None,
    };
    editor.set_problems(
        path,
        "test".into(),
        vec![
            one(0, Severity::Note, "only a note"),
            one(1, Severity::Hint, "just a hint"),
            one(1, Severity::Error, "unknown thing"),
            one(
                2,
                Severity::Warn,
                "a warning long enough that it cannot fit on a narrow page",
            ),
            one(3, Severity::Hint, "only a hint"),
        ],
    );
    let config = Config::default();
    let row = |b: &ratatui::buffer::Buffer, y: u16| row_text(b, y);
    // The gutter's lane and the cursor's hint say their own part either
    // way; the subject is the text written after each line.
    let after = |b: &ratatui::buffer::Buffer, y: u16, line: &str| {
        let row = row(b, y);
        row.split_once(line)
            .map(|(_, rest)| rest.trim_start().to_string())
            .unwrap_or_default()
    };
    let plain = ["fn a() {}", "fn b() {}", "fn c() {}", "fn d() {}"];
    let buffer = render(&editor, &config, 60, 8);
    for (y, line) in plain.iter().enumerate() {
        let rest = after(&buffer, y as u16, line);
        assert!(
            rest.is_empty() || rest.starts_with('╭') || rest.starts_with('│'),
            "off out of the factory: {:?}",
            row(&buffer, y as u16)
        );
    }

    editor.execute("view-diagnostics basic").unwrap();
    let buffer = render(&editor, &config, 60, 8);
    assert!(
        !row(&buffer, 0).contains("only a note"),
        "basic draws no note: {:?}",
        row(&buffer, 0)
    );
    assert!(
        row(&buffer, 1).contains("fn b() {}  unknown thing"),
        "the loudest: {:?}",
        row(&buffer, 1)
    );
    assert!(!row(&buffer, 1).contains("just a hint"));
    assert!(
        row(&buffer, 2).contains("a warning"),
        "basic draws a warning: {:?}",
        row(&buffer, 2)
    );
    assert!(
        !row(&buffer, 3).contains("only a hint"),
        "basic draws no hint: {:?}",
        row(&buffer, 3)
    );
    let narrow = render(&editor, &config, 40, 8);
    assert!(
        row(&narrow, 2).trim_end().ends_with('…'),
        "cut at the edge: {:?}",
        row(&narrow, 2)
    );

    editor.execute("view-diagnostics full").unwrap();
    let buffer = render(&editor, &config, 60, 8);
    assert!(
        row(&buffer, 0).contains("fn a() {}  only a note"),
        "{:?}",
        row(&buffer, 0)
    );
    assert!(
        row(&buffer, 1).contains("fn b() {}  unknown thing"),
        "still the loudest: {:?}",
        row(&buffer, 1)
    );
    assert!(row(&buffer, 2).contains("a warning"));
    assert!(
        row(&buffer, 3).contains("fn d() {}  only a hint"),
        "{:?}",
        row(&buffer, 3)
    );
    editor.execute("view-diagnostics off").unwrap();
    assert!(!row(&render(&editor, &config, 60, 8), 1).contains("unknown"));
    editor.execute("view-diagnostics").unwrap();
    assert!(
        !row(&render(&editor, &config, 60, 8), 1).contains("unknown"),
        "the bare word reports, it does not cycle"
    );
    editor.execute("view-diagnostics full").unwrap();

    // Typing on line 2: not there while it is typed; a line opened above
    // moves the message with its line.
    editor.execute(":2").unwrap();
    editor.on_key(yumete_core::input::Key::Char('i'));
    assert!(!row(&render(&editor, &config, 60, 8), 1).contains("unknown"));
    editor.on_key(yumete_core::input::Key::Esc);
    editor.on_key(yumete_core::input::Key::Char('O'));
    editor.on_key(yumete_core::input::Key::Esc);
    let buffer = render(&editor, &config, 60, 8);
    assert!(
        row(&buffer, 2).contains("fn b() {}  unknown thing"),
        "moved down: {:?}",
        row(&buffer, 2)
    );
}

/// **vim's `C-d` pages through a Markdown table**: it counts the grid's
/// rows, not the text's, so it does not bounce between two rows with the
/// view standing still. The bounce itself needs the live loop's settled
/// page and is measured in a pty (`:keymap-actions`, 80x24); this keeps
/// the path covered.
/// **helix's indent guides**: a rule at each level of the
/// leading blanks, a blank line taking the line above's, the cursor's
/// block a rung darker, and only in code, only with the setting on.
#[test]
fn indent_guides_stand_at_each_level_and_mark_the_cursor_s_block() {
    let text = "fn a() {\n    if x {\n        one();\n\n        two();\n    }\n}\n";
    let (mut editor, _path) = editor_on_disk("a.rs", text);
    editor.set_indent_width(4);
    for c in "jjj".chars() {
        editor.on_key(Key::Char(c));
    }
    let mut config = Config::default();
    config.editor.indent_guides = true;
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let palette = ink(&config);
    let buffer = render_with(&editor, &config, no_ime(), 40, 10);
    let row = |y: u16| row_text(&buffer, y);
    let x0 = row(0).find("fn").unwrap() as u16;
    let glyph = |x: u16, y: u16| buffer[(x, y)].symbol().to_string();
    assert_eq!(
        (glyph(x0, 1), glyph(x0 + 4, 1)),
        ("│".into(), "i".into()),
        "one level: a rule at 0\n{}",
        row(1)
    );
    assert_eq!(
        (glyph(x0, 2), glyph(x0 + 4, 2)),
        ("│".into(), "│".into()),
        "two levels\n{}",
        row(2)
    );
    assert_eq!(glyph(x0 + 4, 3), "│", "a blank line takes the line above's");
    assert_eq!(glyph(x0, 0), "f", "no indent, no rule");
    // The cursor is on the blank line inside `if`: that block's rule is darker.
    assert_eq!(
        buffer[(x0 + 4, 2)].fg,
        palette.furniture(),
        "the block's rule"
    );
    assert_eq!(buffer[(x0, 2)].fg, palette.rule(), "the outer one");

    config.editor.indent_guides = false;
    let buffer = render_with(&editor, &config, no_ime(), 40, 10);
    assert_eq!(buffer[(x0, 2)].symbol(), " ", "off");

    let mut prose = editor_with("    an indented paragraph\n");
    prose.execute(":syntax markdown").unwrap();
    config.editor.indent_guides = true;
    let buffer = render_with(&prose, &config, no_ime(), 40, 6);
    assert!(
        !row_text(&buffer, 0).contains('│'),
        "not in prose: {}",
        row_text(&buffer, 0)
    );
}

/// **A tag in a comment takes the diagnostics' colours** (as
/// helix's comment grammar): in code's comments and prose's, not in a
/// sentence.
#[test]
fn a_todo_in_a_comment_is_marked_and_a_note_in_a_sentence_is_not() {
    let config = Config::default();
    let palette = ink(&config);
    let at = |buffer: &ratatui::buffer::Buffer, word: &str| {
        let row = (0..buffer.area.height)
            .find(|&y| row_text(buffer, y).contains(word))
            .expect("drawn");
        let x = row_text(buffer, row).find(word).unwrap() as u16;
        buffer[(x, row)].style()
    };
    let (editor, _path) =
        editor_on_disk("a.rs", "fn one() {} // TODO: later\n// FIXME(ann): now\n");
    let buffer = render_with(&editor, &config, no_ime(), 60, 8);
    assert_eq!(at(&buffer, "TODO").fg, Some(palette.azure()), "info");
    assert!(at(&buffer, "TODO").add_modifier.contains(Modifier::BOLD));
    assert_eq!(at(&buffer, "FIXME").fg, Some(palette.mark()), "error");
    assert_ne!(
        at(&buffer, "later").fg,
        Some(palette.azure()),
        "only the tag"
    );

    let editor = editor_with("NOTE: a sentence.\n\nText %%TODO: check%% more.\n");
    let buffer = render_with(&editor, &config, no_ime(), 60, 8);
    assert_ne!(
        at(&buffer, "NOTE").fg,
        Some(palette.azure()),
        "a sentence's word"
    );
    assert_eq!(
        at(&buffer, "TODO").fg,
        Some(palette.azure()),
        "a note to oneself"
    );
}

/// **What a yank copied wears the selection's ground for a moment**, and
/// only with `[editor] yank_flash` on.
#[test]
fn a_yank_is_lit_only_when_the_setting_is_on() {
    let mut editor = editor_with("alpha beta\n");
    editor.execute(":keymap vim").unwrap();
    for c in "wyiw".chars() {
        editor.on_key(Key::Char(c));
    }
    let lit = |on: bool| {
        let mut config = Config::default();
        config.editor.yank_flash = on;
        let buffer = render_with(&editor, &config, no_ime(), 40, 6);
        let row = row_text(&buffer, 0);
        // `t`: in the word, off the cursor's own cell.
        let x = row.find("beta").expect("drawn") as u16 + 2;
        buffer[(x, 0)].style().bg == Some(ink(&config).selection())
    };
    assert!(lit(true), "lit with the setting on");
    assert!(!lit(false), "dark with it off");

    // Under helix's keys the copy stays selected, so the flash is drawn
    // reversed over it.
    let mut editor = editor_with("alpha beta\n");
    for c in "xy".chars() {
        editor.on_key(Key::Char(c));
    }
    let mut config = Config::default();
    let ground = |config: &Config| {
        let buffer = render_with(&editor, config, no_ime(), 40, 6);
        let x = row_text(&buffer, 0).find("beta").expect("drawn") as u16 + 2;
        buffer[(x, 0)].style().bg
    };
    let selected = ground(&config);
    assert_eq!(
        selected,
        Some(ink(&config).selection()),
        "selected, flash off"
    );
    config.editor.yank_flash = true;
    assert_ne!(
        ground(&config),
        selected,
        "the flash is seen over the selection"
    );
}

/// **The selection's other copies wear the search panel's faint ground**
/// (`[editor] selection_highlight`), under either keymap, and only with
/// the setting on; the selection keeps its own ground.
#[test]
fn a_selection_s_copies_are_lit_only_when_the_setting_is_on() {
    // Where each `word` starts on row `y`, by cell.
    let starts = |buffer: &ratatui::buffer::Buffer, y: u16, word: &str| -> Vec<u16> {
        let row: Vec<String> = (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol().to_string())
            .collect();
        let want: Vec<String> = word.chars().map(String::from).collect();
        (0..row.len().saturating_sub(want.len()))
            .filter(|&x| row[x..x + want.len()] == want[..])
            .map(|x| x as u16)
            .collect()
    };
    for keymap in [":keymap helix", ":keymap vim"] {
        let mut editor = editor_with("rain on the rain\ndrain\n");
        editor.execute(keymap).unwrap();
        for c in "vlll".chars() {
            editor.on_key(Key::Char(c));
        }
        assert_eq!(editor.selection(), (0, 4), "{keymap}: `rain` selected");
        let grounds = |on: bool| {
            let mut config = Config::default();
            config.editor.line_numbers = LineNumbers::None;
            config.editor.selection_highlight = on;
            let buffer = render_with(&editor, &config, no_ime(), 40, 6);
            let ink = ink(&config);
            let first = starts(&buffer, 0, "rain");
            let second = starts(&buffer, 1, "rain");
            assert_eq!((first.len(), second.len()), (2, 1), "{keymap}: drawn");
            let ground = |x: u16, y: u16| buffer[(x + 1, y)].style().bg;
            assert_eq!(
                ground(first[0], 0),
                Some(ink.selection()),
                "{keymap}: the selection's own"
            );
            [ground(first[1], 0), ground(second[0], 1)].map(|bg| bg == Some(ink.faint_wash()))
        };
        assert_eq!(
            grounds(true),
            [true, true],
            "{keymap}: lit with the setting on"
        );
        assert_eq!(grounds(false), [false, false], "{keymap}: dark with it off");
    }
}

/// **A vertical page lights the copies too**, on the same ground.
#[test]
fn a_vertical_page_lights_the_selection_s_copies() {
    let mut editor = editor_with("雨水和雨水\n");
    let mut config = vertical_config();
    render_vertical(&mut editor, &config, 30, 12);
    editor.on_key(Key::Char('v'));
    editor.on_key(Key::Char('j'));
    assert_eq!(editor.selection(), (0, 2), "雨水 selected down the 縱");
    let ink = ink(&config);
    let lit = |editor: &mut Editor, config: &Config| {
        let buffer = render_vertical(editor, config, 30, 12);
        assert_eq!(at(&buffer, 28, 3), "雨");
        [3u16, 4].map(|y| buffer[(28, y)].style().bg == Some(ink.faint_wash()))
    };
    assert_eq!(lit(&mut editor, &config), [false, false], "off");
    config.editor.selection_highlight = true;
    assert_eq!(lit(&mut editor, &config), [true, true], "on");
}

/// The text row `y` of a page drawn with `[editor] whitespace = word`,
/// trailing blanks off.
fn row_with_blanks(editor: &Editor, word: &str, y: u16) -> String {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.whitespace = word.to_string();
    let buffer = render_with(editor, &config, no_ime(), 40, 6);
    row_text(&buffer, y).trim_end().to_string()
}

/// **Whitespace marks follow their mode** (`[editor] whitespace`): a dot
/// in a space's cell, an arrow in the first cell of the room a tab
/// opens and the rest of it blank; the one space between two words is
/// left bare by `boundary`, and `selection` marks only inside it.
#[test]
fn whitespace_marks_follow_their_mode() {
    let mut editor = editor_with("ab\tc d  e \n");
    let room = editor.tab_stop() - 2 % editor.tab_stop();
    let tab = format!("\u{21e5}{}", " ".repeat(room - 1));
    assert_eq!(
        row_with_blanks(&editor, "off", 0),
        format!("ab{}c d  e", " ".repeat(room))
    );
    assert_eq!(
        row_with_blanks(&editor, "all", 0),
        format!("ab{tab}c\u{22c5}d\u{22c5}\u{22c5}e\u{22c5}")
    );
    assert_eq!(
        row_with_blanks(&editor, "boundary", 0),
        format!("ab{tab}c d\u{22c5}\u{22c5}e\u{22c5}")
    );
    assert_eq!(
        row_with_blanks(&editor, "trailing", 0),
        format!("ab{}c d  e\u{22c5}", " ".repeat(room))
    );
    assert_eq!(
        row_with_blanks(&editor, "selection", 0),
        format!("ab{}c d  e", " ".repeat(room)),
        "a bare cursor"
    );
    // `v` on one space: a selection of one character, marked.
    for keymap in ["helix", "vim"] {
        let mut one = editor_with("ab\tc d  e \n");
        one.execute(&format!(":keymap {keymap}")).unwrap();
        for c in "0llllv".chars() {
            one.on_key(Key::Char(c));
        }
        assert_eq!(
            row_with_blanks(&one, "selection", 0),
            format!("ab{}c\u{22c5}d  e", " ".repeat(room)),
            "{keymap}: v on a space"
        );
        one.on_key(Key::Esc);
        assert_eq!(
            row_with_blanks(&one, "selection", 0),
            format!("ab{}c d  e", " ".repeat(room)),
            "{keymap}: a bare cursor on a space"
        );
    }
    for c in "vllll".chars() {
        editor.on_key(Key::Char(c));
    }
    assert_eq!(
        editor.selection(),
        (0, 5),
        "ab, the tab, c and a space selected"
    );
    assert_eq!(
        row_with_blanks(&editor, "selection", 0),
        format!("ab{tab}c\u{22c5}d  e")
    );
    // A glyph the page could not draw in one cell is the factory's.
    let mut config = Config::default();
    config.editor.whitespace_space_character = "\u{6c34}".to_string();
    assert_eq!(BlankMarks::of(&config, false, Vec::new()).space, '\u{22c5}');
    assert_eq!(
        BlankMarks::of(&config, true, Vec::new()).show,
        yumete_core::whitespace::Show::Off,
        "a peek"
    );
}

/// **A mark changes a blank cell's glyph and ink and nothing else**: with
/// a selection and its copies lit on the faint ground the search panel's
/// hits share, every ground and the caret are where they were with the
/// marks off.
#[test]
fn whitespace_marks_leave_every_ground_and_the_caret_alone() {
    let mut editor = editor_with("ab  cd ab  cd\n\tab cd \n");
    for c in "vlll".chars() {
        editor.on_key(Key::Char(c));
    }
    assert_eq!(editor.selection(), (0, 4), "`ab` and two spaces selected");
    let drawn = |word: &str| {
        let mut config = Config::default();
        config.editor.line_numbers = LineNumbers::None;
        config.editor.selection_highlight = true;
        config.editor.whitespace = word.to_string();
        let (buffer, caret) = render_caret(&editor, &config, 40, 6);
        (buffer, caret, ink(&config))
    };
    let (bare, caret, ink) = drawn("off");
    let (marked, marked_caret, _) = drawn("all");
    assert_eq!(marked_caret, caret, "the caret");
    let mut changed = 0;
    for y in 0..6 {
        for x in 0..40 {
            let (a, b) = (&bare[(x, y)], &marked[(x, y)]);
            assert_eq!(a.bg, b.bg, "the ground at {x},{y}");
            if a.symbol() != b.symbol() {
                assert_eq!(a.symbol(), " ", "only a blank cell changes, at {x},{y}");
                assert!(
                    ["\u{22c5}", "\u{21e5}"].contains(&b.symbol()),
                    "{x},{y}: {:?}",
                    b.symbol()
                );
                assert_eq!(b.fg, ink.rule(), "the guide's ink at {x},{y}");
                changed += 1;
            }
        }
    }
    assert_eq!(
        changed, 8,
        "six spaces on the first line, a tab and two spaces on the second"
    );
    assert!(
        bare.content().iter().any(|c| c.bg == ink.selection()),
        "a selection drawn"
    );
    assert!(
        bare.content().iter().any(|c| c.bg == ink.faint_wash()),
        "copies drawn"
    );
}

/// **A vertical page marks its blanks too**, a slot each.
#[test]
fn a_vertical_page_marks_its_blanks() {
    let count = |buffer: &ratatui::buffer::Buffer, glyph: &str| {
        buffer
            .content()
            .iter()
            .filter(|c| c.symbol() == glyph)
            .count()
    };
    let mut editor = editor_with("\u{6c34} \u{706b}  \u{6728}\t\u{91d1} \n");
    let mut config = vertical_config();
    for (word, spaces, tabs) in [
        ("off", 0, 0),
        ("all", 4, 1),
        ("boundary", 3, 1),
        ("trailing", 1, 0),
    ] {
        config.editor.whitespace = word.to_string();
        let buffer = render_vertical(&mut editor, &config, 30, 12);
        assert_eq!(
            (count(&buffer, "\u{22c5}"), count(&buffer, "\u{21e5}")),
            (spaces, tabs),
            "{word}"
        );
    }
}

/// **Prose too, after the paragraph's last row**, as
/// helix and nvim: a spelling checker's word seen without moving.
#[test]
fn a_complaint_follows_a_paragraphs_last_row() {
    use yumete_core::problem::{Problem, Severity};
    let text = "A paragraph long enough that it has to wrap onto a second row here.\n";
    let (mut editor, path) = editor_on_disk("p.md", text);
    editor.mark_served(path.clone());
    editor.set_problems(
        path,
        "test".into(),
        vec![Problem {
            line: 0,
            utf16_column: 2,
            severity: Severity::Warn,
            message: "spelling".into(),
            source: None,
            code: None,
        }],
    );
    editor.execute("view-diagnostics basic").unwrap();
    let buffer = render_wrapped(&mut editor, &Config::default(), 50, 8);
    assert!(
        !row_text(&buffer, 0).contains("spelling"),
        "{:?}",
        row_text(&buffer, 0)
    );
    assert!(
        row_text(&buffer, 1).contains("  spelling"),
        "{:?}",
        row_text(&buffer, 1)
    );
}

#[test]
fn a_complaint_and_a_change_sit_in_their_own_cells() {
    use yumete_core::problem::Severity;
    let (mut editor, path) = editor_on_disk("b.rs", "一\n二\n三\n四\n");
    editor.set_problems(path, "test".into(), vec![said(1, Severity::Error)]);
    // The lane is the subject: the message after the line is not.
    editor.set_end_of_line_diagnostics(None);
    with_diff(&mut editor, "@@ -1,0 +2,1 @@\n");
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    // 同一行上兩件事，各佔各的一格，誰也不蓋誰。
    let ink = ink(&config);
    assert_eq!(
        buffer[(PROBLEM_COLUMN, 1)].style().bg,
        Some(ink.mark()),
        "診斷是一塊朱"
    );
    assert_eq!(
        at(&buffer, bar_column(&editor, &config), 1),
        super::CHANGE_BAR
    );
    assert_eq!(row_text(&buffer, 1).trim_end(), "  2 ▍二");
}

/// Warning: **四檔分兩級，而那是唯一的第二條線索**。不用字形、只要鋪滿，分得出
/// 四檔的只剩顏色——而百個男人裏有八個分不出紅綠。所以朱是**原色**那一檔，
/// 另外三個是 1.5:1 的淡底：分不出顏色的人照樣分得出「亮的一塊」和「淡的一塊」，
/// 也就照樣看得見哪一行是錯。這個明暗差是要求，不是風格。
#[test]
fn the_error_block_is_louder_than_the_other_three() {
    use yumete_core::problem::Severity;
    let config = Config::default();
    let ink = ink(&config);
    let ground = |s: Severity| match super::problem_cell(s, ink, Style::default()).style.bg {
        Some(ratatui::style::Color::Rgb(r, g, b)) => (r, g, b),
        other => panic!("一塊鋪滿的顏色，不是 {other:?}"),
    };
    let paper = match ink.page().bg {
        Some(ratatui::style::Color::Rgb(r, g, b)) => (r, g, b),
        other => panic!("{other:?}"),
    };
    let away = |c: (u8, u8, u8)| {
        let d = |a: u8, b: u8| f64::from(a).max(f64::from(b)) - f64::from(a).min(f64::from(b));
        d(c.0, paper.0) + d(c.1, paper.1) + d(c.2, paper.2)
    };
    let error = away(ground(Severity::Error));
    for quiet in [Severity::Warn, Severity::Note, Severity::Hint] {
        assert!(
            away(ground(quiet)) < error,
            "{quiet:?} 不許和朱一樣響：{:?} vs {:?}",
            ground(quiet),
            ground(Severity::Error)
        );
    }
    // …而每一格都是一塊真的顏色，不是紙——四檔都要看得見。
    for any in [
        Severity::Error,
        Severity::Warn,
        Severity::Note,
        Severity::Hint,
    ] {
        assert_ne!(ground(any), paper, "{any:?} 畫在紙上等於没畫");
    }
    // Warning: **安靜的三檔靠字認，朱靠顏色認。** 底淡到分不出是哪一檔的時候，
    // 字是唯一還說得出話的東西。
    let glyph = |s: Severity| {
        super::problem_cell(s, ink, Style::default())
            .content
            .to_string()
    };
    assert_eq!(glyph(Severity::Error), " ", "朱不寫字");
    for quiet in [Severity::Warn, Severity::Note, Severity::Hint] {
        assert_ne!(glyph(quiet), " ", "{quiet:?} 要有個字");
        // 一格，不管終端把 `·` 算幾格——那個退路（`.`）就是為這件事寫的。
        assert_eq!(
            yumete_cjk::str_width(&glyph(quiet)),
            1,
            "{quiet:?} 只許佔一格"
        );
    }
    // Warning: **四檔要兩兩分得開。** 把 `Note` 與 `Hint` 改成和 `Warn` 逐字
    // 相同，別的測試照樣全綠——而這一節的整個立論正是「三檔彼此認得出」。
    let all = [
        Severity::Error,
        Severity::Warn,
        Severity::Note,
        Severity::Hint,
    ];
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            assert_ne!(
                (ground(*a), glyph(*a)),
                (ground(*b), glyph(*b)),
                "{a:?} 和 {b:?} 畫得一模一樣"
            );
        }
    }
}

#[test]
fn a_deletion_at_the_foot_is_an_edge_under_the_last_line() {
    let mut editor = editor_with("一\n二\n三\n四");
    with_diff(&mut editor, "@@ -5,2 +4,0 @@\n");
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    let bar = bar_column(&editor, &config);
    assert_eq!(at(&buffer, bar, 3), "▁", "下面没有行了，綫畫在最後一行腳下");
}

#[test]
fn a_wrapped_paragraph_carries_the_bar_the_whole_way_down() {
    // 一段折成好幾行，改動條是「條」——整段每一列都有。剪口反過來只在段首
    // 那一列：折行折出來的每一列並不是一段的開頭。
    let mut editor = editor_with("甲乙丙丁戊己庚辛壬癸子丑寅卯\n二\n三");
    let config = Config::default();
    let gutter = gutter_width(3, config.editor.line_numbers, editor.writes_code());
    editor.set_wrap_width(12usize.saturating_sub(gutter));
    with_diff(&mut editor, "@@ -1 +1 @@\n");
    let buffer = render(&editor, &config, 12, 8);

    let ink = ink(&config);
    let bar = bar_column(&editor, &config);
    let changed = Some(ink.vcs(crate::theme::Accent::Azure));
    let page = ink.page().bg;
    // 第 1 段折成四列，四列都是它。
    for y in 0..4 {
        assert_eq!(
            buffer[(bar, y)].symbol(),
            super::CHANGE_BAR,
            "折出來的第 {y} 列"
        );
        assert_eq!(buffer[(bar, y)].style().fg, changed, "折出來的第 {y} 列");
    }
    assert_eq!(buffer[(bar, 4)].symbol(), " ", "下一段不是它");
    assert_eq!(buffer[(bar, 4)].style().bg, page, "下一段不是它");

    // 剪口反過來：同一段折成四列，綫只畫在段首那一列。
    let mut editor = editor_with("甲乙丙丁戊己庚辛壬癸子丑寅卯\n二\n三");
    editor.set_wrap_width(12usize.saturating_sub(gutter));
    with_diff(&mut editor, "@@ -1,1 +0,0 @@\n");
    let buffer = render(&editor, &config, 12, 8);
    let rows: Vec<String> = (0..5).map(|y| at(&buffer, bar, y)).collect();
    assert_eq!(rows[0], "▔");
    assert_eq!(rows.iter().filter(|s| *s == "▔").count(), 1, "{rows:?}");
}

#[test]
fn the_change_bar_draws_nothing_until_it_is_asked_for() {
    // 出廠的 `Editor` 是關着的——開它的是配置與 `:view-diff`。關着的時候
    // 連一個子進程都不許生，更不許在紙上留一筆。
    let mut editor = editor_with("一\n二");
    assert!(!editor.diff_gutter());
    editor.set_vcs(yumete_core::vcs::Changes::from_diff("@@ -1,0 +1,2 @@\n", 2));
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 6);

    let bar = bar_column(&editor, &config);
    let page = ink(&config).page().bg;
    assert_eq!(buffer[(bar, 0)].style().bg, page);
    assert_eq!(buffer[(bar, 1)].style().bg, page);
}

/// **A vertical page opens its number band with a row for diagnostics**
/// when the gutter has a lane for them and the numbers are shown — the
/// row costs the 縱 a character — and the sign over a paragraph's first
/// 縱 has every diagnostic of the line in a hover panel.
#[test]
fn a_vertical_page_signs_its_diagnostics_above_the_numbers() {
    use yumete_core::problem::Severity;
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    let (mut editor, path) = editor_on_disk("vertical-signs.md", "第一段。\n第二段。\n第三段。\n");
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let look = vertical::Look::of(&editor, &config);
    let off = vertical::Metrics::new(&config, 12, 3, look);
    editor.mark_served(path.clone());
    assert!(editor.has_a_problem_lane());
    let look = vertical::Look::of(&editor, &config);
    let on = vertical::Metrics::new(&config, 12, 3, look);
    assert_eq!((off.problem_row, on.problem_row), (0, 1));
    assert_eq!(on.head_rows, off.head_rows + 1);
    assert_eq!(on.zong_len, off.zong_len - 1);

    editor.set_problems(path, "test".into(), vec![said(1, Severity::Error)]);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let palette = ink(&config);
    // Right to left, two cells a 縱: the second paragraph's at 26.
    assert_eq!(
        buffer[(26, 0)].bg,
        palette.mark(),
        "the error's sign over the second 縱\n{}",
        buffer_to_text(&buffer)
    );
    assert_eq!(buffer[(27, 0)].bg, palette.mark());
    assert_ne!(
        buffer[(28, 0)].bg,
        palette.mark(),
        "the first paragraph has none"
    );
    assert_eq!(at(&buffer, 27, 1), "2", "the number under the sign");
    let (shown, screen) = rested_on_with(&editor, &config, no_ime(), (w, h), (27, 0));
    assert!(shown, "a panel on the sign:\n{screen}");
    assert!(screen.contains("說不通"), "{screen}");
    let (shown, _) = rested_on_with(&editor, &config, no_ime(), (w, h), (28, 0));
    assert!(!shown, "no sign, no panel");

    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let look = vertical::Look::of(&editor, &config);
    assert_eq!(
        vertical::Metrics::new(&config, 12, 3, look).problem_row,
        0,
        "gone with the numbers"
    );
}

#[test]
fn the_change_bar_goes_with_the_numbers() {
    // 它是行號那一條的一部分：`line_numbers = "none"` 連 gutter 都没有，
    // 那一格也就不在了——兩邊同一條規矩，竪排見下。
    let mut editor = editor_with("一\n二");
    with_diff(&mut editor, "@@ -1,0 +1,2 @@\n");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let buffer = render(&editor, &config, 20, 6);

    let ink = ink(&config);
    assert_eq!(gutter_width(2, LineNumbers::None, false), 0);
    assert_eq!(
        gutter_width(2, LineNumbers::None, true),
        0,
        "没有號碼帶就什麼都没有"
    );
    assert_ne!(
        buffer[(0, 0)].style().bg,
        Some(ink.vcs(crate::theme::Accent::Green)),
        "没有 gutter 就没有那一格，正文一欄都不讓"
    );
}

#[test]
fn the_change_bar_turns_ninety_degrees_into_a_row_of_its_own() {
    // 竪排：號碼帶底下自己多一列，貼着縱頭。**不是塗在號碼底下**——竪排的
    // 號碼坐在正文自己那兩格上，底下一上色，灰數字就壓在一塊 3:1 的綠上。
    let mut editor = editor_with("春江\n潮水");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    with_diff(&mut editor, "@@ -1,0 +2,1 @@\n");
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    let ink = ink(&config);
    let numbers = vertical::number_rows(LineNumbers::Absolute, 2);
    // 號碼一列，改動條一列。
    let lane = numbers;
    let green = Some(ink.vcs(crate::theme::Accent::Green));
    // 縱從右往左排：第 1 段在最右，第 2 段挨着它。
    assert_eq!(buffer[(26, lane)].style().bg, green, "第 2 段的左格");
    assert_eq!(buffer[(27, lane)].style().bg, green, "第 2 段的右格");
    assert_ne!(buffer[(28, lane)].style().bg, green, "第 1 段没動過");
    // 號碼還在它自己那一列上，一個都没被壓住。
    assert_eq!(at(&buffer, 27, numbers - 1), "2");
    assert_eq!(at(&buffer, 29, numbers - 1), "1");
    // …正文從改動條那一列的下面開始。
    assert_eq!(at(&buffer, 26, lane + 1), "潮");
}

#[test]
fn a_deletion_in_the_vertical_page_is_the_right_half_of_the_slot() {
    // 竪排從右往左讀，上一段在它**右邊**，那道縫就在那一側：兩格裏只上右
    // 邊那一格，半格的寬度本身説了「這不是一整段，是一道邊」。
    let mut editor = editor_with("春江\n潮水");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    with_diff(&mut editor, "@@ -2,1 +1,0 @@\n");
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    let ink = ink(&config);
    let lane = vertical::number_rows(LineNumbers::Absolute, 2);
    assert_eq!(buffer[(27, lane)].style().bg, Some(ink.mark()), "右半格");
    assert_ne!(
        buffer[(26, lane)].style().bg,
        Some(ink.mark()),
        "左半格不上"
    );
}

#[test]
fn the_vertical_change_bar_costs_its_row_only_when_it_is_on() {
    let mut editor = editor_with("春江\n潮水");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let look = vertical::Look::of(&editor, &config);
    let off = vertical::Metrics::new(&config, 12, 2, look);
    editor.set_diff_gutter(true);
    let look = vertical::Look::of(&editor, &config);
    let on = vertical::Metrics::new(&config, 12, 2, look);

    assert_eq!(off.diff_row, 0);
    assert_eq!(on.diff_row, 1);
    assert_eq!(on.head_rows, off.head_rows + 1);
    assert_eq!(on.zong_len, off.zong_len - 1, "一列的代價是縱短一個字");

    // 行號關掉，那一列也跟着没有——它是行號那一條的一部分。
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let look = vertical::Look::of(&editor, &config);
    assert_eq!(vertical::Metrics::new(&config, 12, 2, look).diff_row, 0);
}

#[test]
fn the_number_band_is_a_gutter_of_its_own_colour() {
    // …when it is asked for. Off by default, and off in both layouts
    // alike.
    // Set vertically the numbers sit above the 縱, in the text's own
    // columns. Position separates nothing, so the band has to be told apart
    // by colour or it reads as digits somebody typed.
    let mut editor = editor_with("春江\n潮水");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    editor.set_number_fill(true);
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    let band = Some(ink(&config).at(yumete_config::rung::HEAD));
    let head = vertical::number_rows(LineNumbers::Absolute, 3);
    assert!(head > 0);
    for x in 0..30 {
        assert_eq!(buffer[(x, head - 1)].style().bg, band, "gutter at {x}");
    }
    // …and the text below it is not on the band.
    assert_ne!(buffer[(28, head)].style().bg, band);
}

/// **`[editor] show_line_breaks`**: the table's `␊` after every line that
/// ends in a line break, in the gutter's ink, and nowhere while it is off.
#[test]
fn a_line_break_is_marked_with_the_tables_glyph_when_asked() {
    let mut config = Config::default();
    config.editor.show_segmentation = false;
    let text = "first\nsecond\n\nlast";
    let mark = yumete_cjk::LINE_FEED_PICTURE;

    let mut editor = editor_with(text);
    crate::settings::view_back_to_config(&mut editor, &config);
    assert!(!editor.line_breaks(), "off out of the box");
    let off = render_wrapped(&mut editor, &config, 30, 8);
    assert!(
        page_rows(&off).iter().all(|row| !row.contains(mark)),
        "{:#?}",
        page_rows(&off)
    );

    config.editor.show_line_breaks = true;
    crate::settings::view_back_to_config(&mut editor, &config);
    assert!(editor.line_breaks(), "the config turns it on");
    let on = render_wrapped(&mut editor, &config, 30, 8);
    let rows = page_rows(&on);
    let ends = |row: &str| row.ends_with(mark);
    assert!(ends(&rows[0]) && rows[0].contains("first"), "{rows:#?}");
    assert!(ends(&rows[1]) && rows[1].contains("second"), "{rows:#?}");
    assert!(ends(&rows[2]), "a blank line has its break too: {rows:#?}");
    // **No mark after a last line with no line break.**
    assert!(
        rows[3].contains("last") && !rows[3].contains(mark),
        "{rows:#?}"
    );
    // The rows are the same rows, mark aside.
    let stripped: Vec<String> = rows
        .iter()
        .map(|r| r.replace(mark, "").trim_end().to_string())
        .collect();
    assert_eq!(stripped, page_rows(&off));

    // Quiet: the gutter's ink, the way a line number is drawn.
    let y = 0;
    let x = (0..30)
        .find(|&x| on[(x, y)].symbol() == mark.to_string())
        .expect("the mark");
    assert_eq!(on[(x, y)].style().fg, Some(ink(&config).furniture()));

    // `:view-line-breaks` flips it, and the `:` line reads the switch.
    editor.execute(":view-line-breaks").unwrap();
    assert!(!editor.line_breaks());
    assert_eq!(editor.switch_state(":view-line-breaks"), Some(false));
    editor.execute(":view-line-breaks on").unwrap();
    assert!(editor.line_breaks());
}

/// **The mark never moves the writing.** A row that wraps keeps the
/// break where it falls without the mark, and a row that fills the width puts its mark in
/// the scrollbar's column past it, rather than covering its last
/// character or pushing it onto a row of its own; with no such column
/// (`:view-scrollbar off`) it goes without.
#[test]
fn the_line_break_mark_does_not_change_the_wrap() {
    let mut config = Config::default();
    config.editor.show_segmentation = false;
    let w = 24u16;
    for bar in [true, false] {
        let gutter = gutter_in(w as usize, 3, config.editor.line_numbers, false);
        let room = w as usize - usize::from(bar) - gutter;
        let full = format!("{}y", "x".repeat(room - 1));
        let wide = format!("{}漢", "x".repeat(room - 2));
        let long = "word ".repeat(10);
        let text = format!("{full}\n{wide}\n{long}\nend");
        let mark = yumete_cjk::LINE_FEED_PICTURE;

        let mut editor = editor_with(&text);
        editor.set_scrollbar(bar);
        let off = page_rows(&render_wrapped(&mut editor, &config, w, 12));
        editor.set_line_breaks(true);
        let buffer = render_wrapped(&mut editor, &config, w, 12);
        let on = page_rows(&buffer);

        assert_eq!(on.len(), off.len(), "no row added: {on:#?}");
        let stripped: Vec<String> = on
            .iter()
            .map(|r| r.replace(mark, "").trim_end().to_string())
            .collect();
        assert_eq!(stripped, off, "every row breaks where it did");
        assert!(
            stripped[0].ends_with(&full),
            "a full row keeps its last character: {on:#?}"
        );
        assert!(
            stripped[1].ends_with(&wide),
            "a wide last character too: {on:#?}"
        );
        match bar {
            true => {
                // In the scrollbar's column, the window's last.
                for y in [0, 1] {
                    assert_eq!(
                        buffer[(w - 1, y)].symbol(),
                        mark.to_string(),
                        "row {y} marks past the page: {on:#?}"
                    );
                }
                assert_eq!(
                    buffer[(w - 1, 0)].style().fg,
                    Some(ink(&config).furniture()),
                    "in the quiet ink"
                );
            }
            false => {
                assert!(
                    !on[0].contains(mark) && !on[1].contains(mark),
                    "no room for the mark: {on:#?}"
                );
            }
        }
        // The long line's own last row carries it, and only that one.
        let marked = on[2..].iter().filter(|row| row.contains(mark)).count();
        assert_eq!(marked, 1, "{on:#?}");
    }
}

/// A vertical page puts the mark in the slot under a 縱's last character —
/// the slot it keeps spare for the caret — and only where the line breaks.
#[test]
fn a_line_break_is_marked_under_the_zong_that_ends_it() {
    let config = vertical_config();
    let mut editor = editor_with("春江\n潮水連海");
    let off = render_vertical(&mut editor, &config, 30, 12);
    editor.set_line_breaks(true);
    let on = render_vertical(&mut editor, &config, 30, 12);
    let mark = yumete_cjk::LINE_FEED_PICTURE.to_string();
    let cells = |buffer: &ratatui::buffer::Buffer| -> Vec<(u16, u16)> {
        let area = buffer.area;
        (0..area.height)
            .flat_map(|y| (0..area.width).map(move |x| (x, y)))
            .filter(|&at| buffer[at].symbol() == mark)
            .collect()
    };
    assert!(cells(&off).is_empty());
    let marks = cells(&on);
    assert_eq!(
        marks.len(),
        1,
        "the first line breaks, the last does not: {marks:?}"
    );
    let (x, y) = marks[0];
    // Under 「江」, in the same 縱 (hung right, so one of its two cells).
    let above = |at: u16| on[(at, y - 1)].symbol().to_string();
    assert!(above(x) == "江" || above(x - 1) == "江", "{}", above(x));
}

#[test]
fn paragraph_numbers_label_only_the_zong_that_starts_a_paragraph() {
    let mut editor = editor_with("甲乙丙\n丁戊己");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    // A one-cell gap, which the factory page does not have (`:view-margin`).
    config.editor.zong_gap = 1;
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // One header row for a two-paragraph buffer, the number right-aligned
    // in its 縱 and the text starting on the row below.
    // Half-width throughout, right-aligned, so a two-digit number lines up
    // with a one-digit one rather than mixing the two widths.
    assert_eq!(at(&buffer, 19, 0), "1");
    assert_eq!(at(&buffer, 18, 1), "甲");
    assert_eq!(at(&buffer, 16, 0), "2");
    assert_eq!(at(&buffer, 15, 1), "丁");
}

/// **A one-cell text column draws no 漢字 at all.**
///
/// At a frame width of 4 a 3-cell gutter would leave 1; a two-cell
/// glyph does not go into one cell, so 春夏秋冬 would come out as blank
/// rows while Latin beside it stays readable. Helix 25.07.1 drops its
/// gutter below 8 columns and draws 春夏 at 4 (measured in a pty); the
/// gutter goes here too, whenever keeping it would leave the writing fewer
/// than two cells.
#[test]
fn a_frame_too_narrow_for_the_gutter_gives_the_writing_the_whole_width() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::Absolute;
    let mut editor = editor_with("春夏秋冬\nabcd\n");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);

    let buffer = render_wrapped(&mut editor, &config, 4, 6);
    assert_eq!(
        row_text(&buffer, 0),
        "春夏",
        "the gutter went, the 漢字 stayed"
    );
    assert_eq!(row_text(&buffer, 1), "秋冬");

    // One more cell and the gutter fits beside two cells of writing.
    let buffer = render_wrapped(&mut editor, &config, 5, 6);
    assert_eq!(row_text(&buffer, 0), "1  春");
    assert_eq!(row_text(&buffer, 1), "   夏");
}

#[test]
fn a_continuation_row_carries_no_line_number() {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏")
        .expect("the fixture buffer is writable");
    let mut config = wrap_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let buf = render_wrapped(&mut editor, &config, 12, 5);
    let gutter = gutter_width(1, LineNumbers::Absolute, false);
    let first = row_text(&buf, 0);
    assert!(first.starts_with(&gutter_text(0, 0, gutter, LineNumbers::Absolute, false)));
    // The second row of the same paragraph is numberless: the number names
    // the paragraph, not the screen row.
    let second = row_text(&buf, 1);
    assert!(second.starts_with(&" ".repeat(gutter)), "{second:?}");
    // Warning: Twelve cells, a two-cell gutter and 漢字 two cells wide: four
    // characters fit on the first row now rather than five (#484).
    assert_eq!(second.trim(), "春夏", "{first:?} / {second:?}");
}

#[test]
fn the_row_a_final_newline_draws_is_not_numbered() {
    // 最後一行的 `\n` 不顯示爲新行：那一格是上一行的結束符畫出來的，
    // 所以它報 `~`，不報一個行號。helix 一樣。
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "春\n")
        .expect("the fixture buffer is writable");
    let mut config = wrap_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let buf = render_wrapped(&mut editor, &config, 12, 5);
    assert_eq!(row_text(&buf, 0).trim_end(), "1  春");
    assert_eq!(row_text(&buf, 1).trim_end(), "~");
    // 空檔只有一行，而那一行不是誰的結束符：它照樣報 1。
    let mut editor = Editor::new();
    let buf = render_wrapped(&mut editor, &config, 12, 5);
    assert_eq!(row_text(&buf, 0).trim_end(), "1");
}

#[test]
fn a_selection_shows_the_line_break_it_covers() {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "甲\n\n乙\n")
        .expect("the fixture buffer is writable");
    let config = wrap_config();
    // Select the whole file: the blank paragraph in the middle is inside
    // the selection and must look like it.
    editor.on_key(Key::Char('%'));
    let buf = render_wrapped(&mut editor, &config, 8, 5);
    assert_eq!(
        buf[(0, 1)].style().bg,
        Some(ink(&config).selection()),
        "空行落在選區裏卻看不出來"
    );
}

/// **底紋跱到哪個漢字就塗整個字**。
///
/// Warning: **一道底紋落在漢字的後半格上，整行就沒有了。** 一個漢字佔兩格，而
/// ratatui 把第二格存成一個默認樣式的空格；終端畫完寬字形就**跳過那一格**，
/// 於是塗在那裏的顏色寫進了緩衝區、永遠送不出去。一頁中文看着就是一道忽粗
/// 忽斷的線。半格畫不出來，所以往左退一格塗整個字。
#[test]
fn a_rule_that_lands_inside_a_han_character_tints_the_whole_of_it() {
    let config = Config::default();
    let ink = ink(&config);
    let tint = ink.at(yumete_config::rung::BAND);
    // 一行漢字：每一個佔兩格，所以**奇數欄全是後半格**。
    let mut editor = editor_with(&"那年冬天很冷".repeat(4));
    let band = {
        let buffer = render(&editor, &config, 90, 6);
        (0..90u16)
            .find(|&x| buffer.cell((x, 0)).is_some_and(|c| c.symbol() == "那"))
            .expect("找得到正文第一格")
    };

    // 第 4 欄是「年」的後半格（1-2 那、3-4 年）。
    editor.execute(":rulers 4").unwrap();
    let shot = render(&editor, &config, 90, 6);
    let lead = band + 2;
    assert_eq!(
        shot.cell((lead, 0)).map(|c| c.symbol().to_string()),
        Some("年".into())
    );
    assert!(
        shot.cell((lead, 0)).is_some_and(|c| c.bg == tint),
        "跱在後半格上，塗的是整個「年」"
    );

    // 第 3 欄是同一個字的前半格——塗的還是它，不是左邊那個。
    editor.execute(":rulers 3").unwrap();
    let shot = render(&editor, &config, 90, 6);
    assert!(
        shot.cell((lead, 0)).is_some_and(|c| c.bg == tint),
        "前半格照舊"
    );
    assert!(
        shot.cell((band, 0)).is_none_or(|c| c.bg != tint),
        "不許連左邊那個「那」一起塗"
    );
}

/// **`:rulers` 在指定的欄上鋪一道底紋**（#424）。
///
/// 出廠一道都沒有；`:rulers 80 100 120` 繪製多條。
///
/// Warning: **量的是格子的底色，不是 HTML 的 span 數。** 相鄰同色的格會併成
/// 一個 span，所以數 span 數不出鋪了幾格。
#[test]
fn rulers_tint_the_columns_they_name() {
    let config = Config::default();
    // Warning: 讀墨色要先定明暗，見 §5.12.58——`ink()` 那一支會先定。
    let ink = ink(&config);
    let (paper, tint) = (ink.paper(), ink.at(yumete_config::rung::BAND));
    assert_ne!(paper, tint, "底紋和紙要分得出來");
    let mut editor = editor_with(&format!(
        "{}\n{}\n{}",
        "x".repeat(70),
        "x".repeat(70),
        "x".repeat(70)
    ));
    let gutter = |ed: &Editor| -> u16 {
        // 行號那一條的寬度：第 1 欄畫在它右邊第一格。
        let buffer = render(ed, &config, 90, 8);
        let row = 0;
        (0..90u16)
            .find(|&x| buffer.cell((x, row)).is_some_and(|c| c.symbol() == "x"))
            .expect("找得到正文第一格")
    };
    let band = gutter(&editor);

    // 沒撥的時候一格都不鋪。
    let before = render(&editor, &config, 90, 8);
    assert!(
        (0..90u16).all(|x| before.cell((x, 0)).is_none_or(|c| c.bg != tint)),
        "出廠一道都沒有"
    );

    // 撥兩道：正好那兩欄變色，別的不變。
    editor.execute(":rulers 5 12").unwrap();
    let after = render(&editor, &config, 90, 8);
    for (column, want) in [
        (5u16, true),
        (12, true),
        (4, false),
        (6, false),
        (11, false),
    ] {
        let x = band + column - 1;
        let got = after.cell((x, 0)).map(|c| c.bg == tint).unwrap_or(false);
        assert_eq!(got, want, "第 {column} 欄（x={x}）該不該有底紋");
    }
    // 每一行都鋪，不只第一行。
    assert!(
        (0..3u16).all(|y| after.cell((band + 4, y)).is_some_and(|c| c.bg == tint)),
        "整條鋪下來"
    );

    // `off` 收乾淨。
    editor.execute(":rulers off").unwrap();
    let gone = render(&editor, &config, 90, 8);
    assert!(
        (0..90u16).all(|x| gone.cell((x, 0)).is_none_or(|c| c.bg != tint)),
        "關掉就一格都沒有"
    );

    // 光禿禿的 `:rulers` ＝ 第 80 和第 100 欄。
    editor.execute(":rulers").unwrap();
    assert_eq!(
        editor.rulers(),
        &[80, 100],
        "光禿禿的是兩道：文檔字串一道，代碼一道"
    );
}

/// **The lines a selection touches carry a lit number**: the
/// writing's ink, where every other number is furniture. `x` takes a line
/// and its break, and the line after it stays unlit.
#[test]
fn a_selected_line_has_its_number_in_the_writings_ink() {
    let mut editor = editor_with("one\ntwo\nthree\nfour\n");
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('x'));
    editor.on_key(Key::Char('x'));
    let config = Config::default();
    let buffer = render(&editor, &config, 30, 8);
    let number = |row: u16| {
        (0..6)
            .map(|x| buffer[(x, row)].clone())
            .find(|cell| {
                cell.symbol().trim().chars().all(|c| c.is_ascii_digit())
                    && !cell.symbol().trim().is_empty()
            })
            .and_then(|cell| cell.style().fg)
    };
    let ink = ink(&config);
    assert_eq!(number(0), Some(ink.furniture()), "line 1 is not selected");
    assert_eq!(number(1), Some(ink.text()), "line 2 is");
    assert_eq!(number(2), Some(ink.text()), "and line 3");
    assert_eq!(
        number(3),
        Some(ink.furniture()),
        "line 4 is past the break `x` took"
    );
}

/// #1118. **`/` and `n` light the other hits on the page**, in the faint
/// ground the search panel gives its own, under both keymaps; the hit the
/// caret stands in keeps the selection's, and leaving it puts them out.
#[test]
fn a_search_lights_its_other_hits_on_the_page() {
    for keymap in [":keymap helix", ":keymap vim"] {
        let mut editor = editor_with("rain on the rain\ndrain\n");
        editor.execute(keymap).unwrap();
        for key in "/rain".chars().map(Key::Char).chain([Key::Enter]) {
            editor.on_key(key);
        }
        let mut config = Config::default();
        config.editor.line_numbers = LineNumbers::None;
        let ink = ink(&config);
        let grounds = |editor: &Editor| {
            let buffer = render_with(editor, &config, no_ime(), 40, 6);
            // The `a` of each `rain`: the first, the second on row 0, the
            // one inside `drain` on row 1.
            [(1u16, 0u16), (13, 0), (2, 1)].map(|(x, y)| buffer[(x + 1, y)].style().bg)
        };
        // `/` from the top lands on the second.
        let [first, second, third] = grounds(&editor);
        assert_eq!(first, Some(ink.faint_wash()), "{keymap}: another hit");
        assert_ne!(second, Some(ink.faint_wash()), "{keymap}: the hit stood in");
        assert_eq!(third, Some(ink.faint_wash()), "{keymap}: on the next line");
        editor.on_key(Key::Char('j'));
        assert!(
            !grounds(&editor).contains(&Some(ink.faint_wash())),
            "{keymap}: out once the caret leaves the hit"
        );
    }
}
