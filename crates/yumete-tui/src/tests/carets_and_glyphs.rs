//! Carets and cursors as they are drawn, and glyphs that are not one plain
//! cell: wide, private-use, combining and control characters.

use super::*;

/// **Every cursor is drawn, in every mode, on a line end too**
/// (as helix draws them): a second cursor stays when insert mode begins
/// (a caret has no width), and one standing on a line break is not cut
/// off at the row's last character.
#[test]
fn every_cursor_is_drawn_in_insert_mode_and_on_a_line_end() {
    let config = Config::default();
    let ink = ink(&config);
    let (w, h) = (40u16, 8u16);
    // Whether the cell just after `word` on its row wears the selection's
    // ground, and the same for the cell under `word`'s first letter.
    let lit_after = |editor: &Editor, word: &str, offset: usize| -> bool {
        let mut seats = Seats::default();
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        for y in 0..h {
            let row: String = (0..w).map(|x| buffer[(x, y)].symbol()).collect();
            if let Some(at) = row.find(&format!("  {word} ")) {
                let x = (at + 2 + offset) as u16;
                return buffer[(x, y)].style().bg == Some(ink.selection());
            }
        }
        panic!("no row holds {word:?}");
    };
    let press = |editor: &mut Editor, keys: &[Key]| {
        for &key in keys {
            editor.on_key(key);
        }
    };

    // `A` on three lines: the two secondaries sit on line breaks.
    let mut editor = editor_with("ab\nabcd\nabc\n");
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    press(
        &mut editor,
        &[Key::Char('%'), Key::Alt('s'), Key::Char('A')],
    );
    assert!(lit_after(&editor, "abcd", 4), "insert mode, on the break");
    assert!(lit_after(&editor, "abc", 3), "insert mode, on the break");

    // `i` on cursors: the cell after each caret.
    let mut editor = editor_with("ab\nabcd\nabc\n");
    press(
        &mut editor,
        &[Key::Char('j'), Key::Char('C'), Key::Char('i')],
    );
    assert!(lit_after(&editor, "abcd", 0), "insert mode, on a character");
    assert!(!lit_after(&editor, "abcd", 1), "one cell, not two");
    // `i` on selections keeps them, drawn whole while typing, as helix.
    let mut editor = editor_with("ab\nabcd\nabc\n");
    press(
        &mut editor,
        &[Key::Char('%'), Key::Alt('s'), Key::Char('i')],
    );
    assert!(lit_after(&editor, "abcd", 0) && lit_after(&editor, "abcd", 3));

    // Normal mode: `C` from a line's break puts the first cursor there.
    let mut editor = editor_with("ab\nabcd\nabc\n");
    press(
        &mut editor,
        &[Key::Char('l'), Key::Char('l'), Key::Char('C')],
    );
    assert!(lit_after(&editor, "ab", 2), "normal mode, on the break");
}

/// **While `v` is on, the primary cursor keeps its block**: after `v`
/// `jjjj` `s2` the first `2` has a block as the four others do, not only
/// the terminal's underline; helix paints it too.
#[test]
fn the_primary_keeps_its_block_in_select_mode() {
    let config = Config::default();
    let ink = ink(&config);
    let mut editor = editor_with("a2\nb2\nc2\n");
    for key in [
        Key::Char('v'),
        Key::Char('j'),
        Key::Char('j'),
        Key::Char('l'),
        Key::Char('s'),
        Key::Char('2'),
        Key::Enter,
    ] {
        editor.on_key(key);
    }
    assert!(editor.is_extending());
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(30, 6)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let at = caret_of(&mut terminal, &config);
    let buffer = terminal.backend().buffer().clone();
    let cell = &buffer[(at.x, at.y)];
    assert_eq!(cell.symbol(), "2");
    assert_eq!(
        cell.style().bg,
        ink.reversed(Style::default()).bg,
        "the primary's block"
    );
}

/// **Insert leaves the character alone.** The rule is drawn on the boundary
/// above it; the character itself keeps the page's own ink and no block.
#[test]
fn the_insert_caret_does_not_repaint_the_character() {
    let mut editor = editor_with("甲乙丙");
    editor.set_layout(WritingLayout::Vertical);
    editor.on_key(Key::Char('j')); // onto 乙, so the rule has a slot above
    editor.on_key(Key::Char('i'));
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    let style = buffer[(18, 1)].style();
    assert!(
        !style.add_modifier.contains(Modifier::REVERSED),
        "no block in Insert"
    );
    assert!(
        !style.add_modifier.contains(Modifier::UNDERLINED),
        "the rule is not on it"
    );
    assert_eq!(
        style.fg,
        ink(&config).page().fg,
        "the character keeps the page's own ink"
    );
}

/// Typing inserts *before* the character the cursor is on, so the boundary
/// the text arrives at is that character's **top** edge — drawn here as an
/// underline on the slot above it.
///
/// Warning: **The rule and the terminal's cursor are two different things.**
/// The terminal's underscore cursor put on the slot above, so that the line
/// it draws at the bottom of its cell lands on the boundary, would leave
/// the cursor *cell* on the wrong character, and a macOS input method
/// draws its inline preedit there — over the character above the one
/// being typed in front of. So the rule is painted into the page and the
/// cursor stays where the text will appear, hidden
/// (`backend::keep_the_cursor_hidden`).
#[test]
fn the_insert_caret_marks_the_boundary_text_arrives_at() {
    let mut editor = editor_with("甲乙丙");
    editor.set_layout(WritingLayout::Vertical);
    editor.on_key(Key::Char('j')); // onto 乙
    editor.on_key(Key::Char('i')); // insert before it
    let config = vertical_config();
    let (buffer, caret) = render_vertical_caret(&mut editor, &config, 20, 12);

    // 乙 is row 1, and the rule is the underline on 甲's slot above it.
    assert_eq!(at(&buffer, 18, 1), "乙");
    let underlined = |y: u16| {
        (0..20u16).any(|x| {
            buffer[(x, y)]
                .style()
                .add_modifier
                .contains(Modifier::UNDERLINED)
        })
    };
    assert!(underlined(0), "the rule is on the boundary above 乙");
    assert!(
        !underlined(1),
        "and not under 乙, which would read as 「after it」"
    );
    // The anchor is on 乙 — where what you type will appear.
    assert_eq!(
        caret.map(|p| p.y),
        Some(1),
        "on the character, not above it"
    );
    assert_eq!(caret.map(|p| p.x), Some(18));
}

/// The terminal sizes its cursor to the grapheme under it, so a blank slot
/// would give a caret half the width of the 縱.
#[test]
fn a_blank_caret_slot_is_filled_so_the_rule_spans_it() {
    let mut editor = Editor::new();
    editor.set_layout(WritingLayout::Vertical);
    editor.on_key(Key::Char('i')); // Insert on an empty buffer
    let config = vertical_config();
    let (buffer, caret) = render_vertical_caret(&mut editor, &config, 20, 12);

    let at_caret = caret.expect("a caret in Insert mode");
    assert_eq!(
        at(&buffer, at_caret.x, at_caret.y),
        "\u{3000}",
        "an ideographic space fills the slot so the rule spans it"
    );
}

#[test]
fn the_cursor_is_drawn_as_a_block_over_its_slot() {
    // A half-width character, so both cells of the slot are real cells in
    // the rendered buffer — behind a full-width glyph the second column is
    // the first one's continuation and never drawn separately.
    let mut editor = editor_with("甲a丙");
    editor.set_layout(WritingLayout::Vertical);
    // Warning: **走字用方向鍵**：`Down` 在竪排下永遠是下一個
    // 字，而哪個字母走字歸 `vertical_keys` 管。這幾條驗的是畫面，不是鍵。
    editor.on_key(Key::Down); // down the 縱, onto the `a`
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    let reversed = |x: u16, y: u16| blocked(&buffer, x, y, ink(&config));
    // Half-width characters hang against the slot's right edge.
    assert_eq!(at(&buffer, 19, 1), "a");
    assert!(reversed(18, 1), "cursor cell not highlighted");
    assert!(reversed(19, 1), "cursor must cover both cells of the slot");
    assert!(!reversed(18, 0), "the character above must stay plain");
    assert!(!reversed(18, 2), "the character below must stay plain");
}

/// A control character in the file is a control character on the page
/// (#398).
///
/// A NUL handed straight to the terminal draws nothing, so the cell it was
/// charged for came up blank and the file looked like a file with nothing
/// there — the one failure a reader cannot report, because there is
/// nothing to point at. It gets its Control Picture instead, on both
/// pages, and the byte is untouched.
#[test]
fn a_control_character_is_drawn_as_its_picture() {
    let path = std::env::temp_dir().join(format!("yumete-nul-{}.txt", std::process::id()));
    std::fs::write(&path, "a\u{0}b\u{1}\u{7f}\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&path).unwrap();

    let page = page_text(&render_with(&editor, &Config::default(), no_ime(), 30, 8));
    assert!(page.contains("a␀b␁␡"), "{page:?}");

    // …and on the 縱書 page, where the same character had the same nothing.
    let config = vertical_config();
    let down = buffer_text(&render_vertical_with(
        &mut editor,
        &config,
        no_ime(),
        30,
        12,
    ));
    assert!(down.contains('␀'), "{down:?}");

    // The buffer is unchanged: this is a face, not an edit.
    assert_eq!(editor.current_buffer().text(), "a\u{0}b\u{1}\u{7f}\n");
    let _ = std::fs::remove_file(&path);
}

/// **A combining mark with no base fills the cell it was charged for.**
///
/// The editor counts such a cluster one cell (`grapheme_width` `.max(1)`,
/// so a stranded 濁點 draws and `が` does not come out `か`), and
/// `ratatui` draws it in none — so without filling, the row comes out a
/// cell short and `abc` sits where a row with no mark in it would put it.
#[test]
fn a_mark_with_no_base_takes_the_cell_the_editor_charged_it() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    let mut editor = editor_with("\u{0301}abc\ne\u{0301}f\n");
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);

    let buffer = render_wrapped(&mut editor, &config, 20, 6);
    assert_eq!(row_text(&buffer, 0).trim_end(), "\u{25cc}abc");
    // A mark that has a base is drawn with it and gets no circle.
    assert_eq!(row_text(&buffer, 1).trim_end(), "e\u{0301}f");
}

/// **一個分解寫的假名，點不許在畫面上丟掉**。
///
/// 着色的那一段按**字符**切，而分詞給的下標也是字符下標；一個詞的邊界落在基字
/// 和它的組合符號之間，那個符號就自己成了一段，而一段只有一個零寬符號畫不出任
/// 何一格——屏幕上 `が`（か＋U+3099）會成了 `か`，**換了一個字**。
#[test]
fn a_combining_mark_is_never_left_alone_in_its_own_span() {
    /// 一個只在基字和它的組合符號之間斷開的分詞器——真的詞典就是這麼斷的
    /// （下標是**字符**下標，而組合符號自己佔一個字符）。
    struct SplitsClusters;
    impl yumete_cjk::Segmenter for SplitsClusters {
        fn segment(&self, s: &str) -> Vec<(usize, usize)> {
            (0..s.chars().count()).map(|i| (i, i + 1)).collect()
        }
    }

    let config = Config::default();
    for text in ["A\u{304b}\u{3099}B\n", "\u{306f}\u{309a}\n", "e\u{301}x\n"] {
        let mut editor = editor_with(text);
        editor.set_segmenter(Box::new(SplitsClusters));
        editor.execute("word-mark color").unwrap();
        let shot = frame_to_text(
            &mut editor,
            &config,
            &ImeSession::empty(Scheme::LINGMING),
            40,
            8,
            None,
        );
        for c in text.chars().filter(|c| *c != '\n') {
            assert!(shot.contains(c), "{:?} 裏的 {c:?} 沒畫出來：\n{shot}", text);
        }
    }
}

#[test]
fn the_insert_caret_does_not_paint_out_a_half_width_character() {
    // A digit hangs against the slot's right edge. Asking only the left
    // cell whether the slot is blank says yes, and the caret's ideographic
    // space then covers the digit — which is what "I typed 1 and got a
    // space, and the 1 appeared only when I typed the next character"
    // looks like from the writing end.
    let mut editor = editor_with("輸入法");
    editor.on_key(Key::Char('A')); // insert at the end of the line
    editor.on_key(Key::Char('1'));
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    let found = (0..30)
        .flat_map(|x| (0..12).map(move |y| (x, y)))
        .any(|(x, y)| at(&buffer, x, y) == "1");
    assert!(found, "the digit was painted over by the caret");
}

/// **縱中橫裏，反白的是光標那一個字，不是整組**。
///
/// 整組反白就看不清光標位置，按 j/k 調整時沒有任何反饋，一直按 j 時光標像是
/// 卡在詞裏不動。`1997` 是四個落腳點，四幀要各不相同。
#[test]
fn the_caret_inside_a_緃中横_group_marks_one_character() {
    let mut config = vertical_config();
    config.editor.tatechuyoko = 4;
    let reversed = |buf: &ratatui::buffer::Buffer, w: u16, h: u16| -> Vec<(u16, u16, String)> {
        (0..w)
            .flat_map(|x| (0..h).map(move |y| (x, y)))
            .filter(|&(x, y)| blocked(buf, x, y, ink(&config)))
            .map(|(x, y)| (x, y, buf[(x, y)].symbol().to_string()))
            .collect()
    };
    // 光標逐個走過 `1`、`9`、`9`、`7`：每一步反白一格，而且是**不同的**一格。
    let mut seen: Vec<(u16, u16, String)> = Vec::new();
    for (n, want) in [(3usize, "1"), (4, "9"), (5, "9"), (6, "7")] {
        let mut editor = editor_with("那是 1997 年的事");
        // 走字用方向鍵：`Down` 在竪排下永遠是「縱裏往下一個字」。
        editor.set_layout(WritingLayout::Vertical);
        // Warning: **這一格是 `settings.rs` 推進來的，測試裏要自己撥**——不撥
        // 的話 `1997` 一個數字一格，根本不成組，這一條就什麼都沒驗到。
        editor.set_tatechuyoko(config.editor.tatechuyoko);
        for _ in 0..n {
            editor.on_key(Key::Down);
        }
        let buffer = render_vertical(&mut editor, &config, 52, 12);
        let marked = reversed(&buffer, 52, 12);
        assert_eq!(marked.len(), 1, "l×{n}：只反白一格，{marked:?}");
        assert_eq!(marked[0].2, want, "l×{n}");
        assert!(
            !seen.contains(&marked[0]),
            "l×{n}：和前一步是同一格，等於沒反饋"
        );
        seen.push(marked[0].clone());
    }
}

/// **A 字根 takes the two cells it is drawn in**.
///
/// Annex #11 calls the private-use area Ambiguous, so the width crate
/// — and ratatui with it — gives it one cell; but every glyph in the font
/// that carries 宇浩's 字根 (Yuniversus.ttf, 1000 units each) is full
/// width, so the ink would paint over whatever stood in the next cell.
///
/// The row below is the whole of it: a 字根 has to leave the same cells
/// blank that a 漢字 in its place would.
#[test]
fn a_private_use_character_is_drawn_two_cells_wide() {
    let cells = |text: &str| -> Vec<String> {
        let editor = editor_with(text);
        let buffer = render(&editor, &Config::default(), 24, 4);
        (0..8)
            .map(|x| buffer[(x, 0)].symbol().to_string())
            .collect()
    };
    let han = cells("A\u{4e00}B");
    let root = cells("A\u{e000}B");
    assert_eq!(han[5], " ", "a 漢字 leaves its second cell blank: {han:?}");
    assert_eq!(han[6], "B", "{han:?}");
    assert_eq!(root[5], " ", "and so does a 字根: {root:?}");
    assert_eq!(root[6], "B", "{root:?}");
}

/// **The block cursor is painted into the page, and is as wide as what it
/// stands on**.
///
/// Painted by the editor, the horizontal block matches the vertical one:
/// its colour and size are under control, and `--shot` captures it.
#[test]
fn the_block_cursor_is_painted_and_covers_what_it_stands_on() {
    let config = Config::default();
    // `ink()` settles the mood first; `Palette::of` on its own panics in a
    // test build (see `theme.rs`).
    let block = ink(&config).reversed(Style::default());
    let under = |text: &str, keys: &[Key], x: u16| {
        let mut editor = editor_with(text);
        for key in keys {
            editor.on_key(*key);
        }
        let buffer = render(&editor, &config, 24, 4);
        let cell = &buffer[(x, 0)];
        cell.bg == block.bg.expect("a ground") && Some(cell.fg) == block.fg
    };
    // Warning: **A wide glyph carries its own second cell.** ratatui resets the
    // cell a wide symbol runs into and the terminal paints the glyph across
    // both from the leading cell's style, so a 漢字 needs the block on its
    // first cell and nothing on the one after. A 字根 is the other case:
    // ratatui thinks it narrow, so the cell beside it is a real one holding
    // the space this editor pads with — and that one has to be painted.
    assert!(under("那年", &[], 3), "the block is on 那");
    assert!(!under("那年", &[], 5), "and not on 年");
    // A letter is one cell.
    assert!(under("ab", &[], 3));
    assert!(!under("ab", &[], 4));
    // **In Insert there is no block** — the bar is the terminal's, and it
    // paints nothing into the page.
    assert!(!under("那年", &[Key::Char('i')], 3), "a bar paints nothing");
    // **On a line break it is one cell**, after a 漢字 as after a letter:
    // the break is what it stands on, not the character before it.
    let past_the_end = |text: &str, x: u16| {
        let mut editor = editor_with(text);
        editor.execute(":keymap helix").unwrap();
        for key in [Key::Char('g'), Key::Char('l'), Key::Char('l')] {
            editor.on_key(key);
        }
        let buffer = render(&editor, &config, 24, 4);
        let cell = &buffer[(x, 0)];
        cell.bg == block.bg.expect("a ground") && Some(cell.fg) == block.fg
    };
    assert!(past_the_end("那年\nab", 7), "the block is on the break");
    assert!(!past_the_end("那年\nab", 8), "one cell, not 年's two");
    assert!(past_the_end("ab\ncd", 5) && !past_the_end("ab\ncd", 6));
}

/// **A block cursor on a 字根 covers both of its cells**, in the horizontal
/// layout too. The terminal draws its own block as wide as *it* thinks the
/// character is, and it thinks one cell; the other one is painted into the
/// page.
#[test]
fn a_block_cursor_on_a_private_use_character_covers_both_cells() {
    let painted = |text: &str, keys: &[Key]| {
        let mut editor = editor_with(text);
        for key in keys {
            editor.on_key(*key);
        }
        let buffer = render(&editor, &Config::default(), 24, 4);
        buffer[(5, 0)].style()
    };
    // Cell 5 is the second half of the character at cell 4.
    let plain = painted("A\u{e000}B", &[]);
    let under = painted("A\u{e000}B", &[Key::Char('l')]);
    assert_ne!(
        under, plain,
        "the other half is painted when the caret is on it"
    );
    // Warning: **Only under a block.** In Insert the caret is a bar, and half a
    // block beside a bar says something that is not true.
    let typing = painted("A\u{e000}B", &[Key::Char('l'), Key::Char('i')]);
    assert_eq!(typing, plain, "a bar paints nothing");
    // And a 漢字 needs none of it — the terminal knows that one is wide.
    let han = painted("A\u{4e00}B", &[]);
    let han_under = painted("A\u{4e00}B", &[Key::Char('l')]);
    assert_eq!(han_under, han, "nothing is painted for a 漢字");
}

#[test]
fn the_caret_follows_the_cursor_onto_the_second_row() {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏秋冬")
        .expect("the fixture buffer is writable");
    let config = wrap_config();
    render_wrapped(&mut editor, &config, 8, 5);
    editor.on_key(Key::Char('j'));
    let mut terminal = Terminal::new(TestBackend::new(8, 5)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut viewport, None))
        .unwrap();
    let at = caret_of(&mut terminal, &config);
    assert_eq!((at.x, at.y), (0, 1));
}

/// **豎線＝下一個鍵是字，方塊＝下一個鍵是命令**。
///
/// 六個輸入行一律是豎線：`/`、`:`、`::`、注音、挑選器的查詢、搜索面板的
/// 三個框。不統一會讓人覺得奇怪。
#[test]
fn the_caret_is_a_bar_wherever_a_key_is_a_character() {
    use yumete_core::input::Mode;
    // `SetCursorStyle` 沒有 `Debug`，而它 `Display` 出來的正是那串終端轉義，
    // 三種形狀三個字符串——比記住 `\x1b[5 q` 是哪一個好讀。
    let shape = |mode, vertical, extending| format!("{}", caret_shape(mode, vertical, extending));
    let bar = format!("{}", SetCursorStyle::SteadyBar);
    let under = format!("{}", SetCursorStyle::SteadyUnderScore);
    let block = format!("{}", SetCursorStyle::SteadyBlock);
    assert_ne!(bar, block, "三個形狀真的不一樣");
    // 每一個自己佔一行打字的地方。
    for mode in [
        Mode::Command,
        Mode::Search,
        Mode::Ruby,
        Mode::Picker,
        Mode::Lookfor,
        Mode::Field,
    ] {
        assert!(mode.is_prompt(), "{mode:?} 該是一條輸入行");
        assert_eq!(shape(mode, false, false), bar, "{mode:?}");
        // Warning: **竪排下也是豎線**：提示行、邊欄的框、挑選器都是橫的，
        // 頁面轉了它們不轉。
        assert_eq!(shape(mode, true, false), bar, "{mode:?} 在竪排下");
    }
    // 正文裏那兩檔原樣不動。
    assert_eq!(shape(Mode::Insert, false, false), bar);
    assert_eq!(shape(Mode::Insert, true, false), under, "竪排的槓要橫着");
    assert_eq!(shape(Mode::Normal, false, false), block);
    assert_eq!(shape(Mode::Normal, false, true), under, "v 開着");
}

/// **A value typed in the settings panel has the bar, on a vertical page
/// too**, not an underline. The value is a line of horizontal text,
/// whatever way the page behind it runs.
#[test]
fn typing_a_setting_on_a_vertical_page_has_the_bar() {
    let bar = format!("{}", SetCursorStyle::SteadyBar);
    let block = format!("{}", SetCursorStyle::SteadyBlock);
    let under = format!("{}", SetCursorStyle::SteadyUnderScore);
    let mut editor = editor_with("那年冬天很冷。\n");
    editor.set_layout(WritingLayout::Vertical);
    let (shown, shape) = caret_now(&editor, true);
    assert_eq!(shown, (Mode::Insert, false), "read as typing");
    assert_eq!(
        format!("{shape}"),
        bar,
        "the bar, not the vertical page's underline"
    );
    assert_eq!(
        format!("{}", caret_now(&editor, false).1),
        block,
        "the page behind is in Normal"
    );
    editor.on_key(Key::Char('i'));
    assert_eq!(
        format!("{}", caret_now(&editor, false).1),
        under,
        "the page's own Insert keeps its underline"
    );
    editor.on_key(Key::Esc);
    editor.set_layout(WritingLayout::Horizontal);
    assert_eq!(format!("{}", caret_now(&editor, true).1), bar, "and across");
}

/// **鍵在框裏的時候，正文上不許有光標**。
///
/// `空格 /` 開出來那一下框裏整條是選中的，於是框不交光標位置回來——那一支不許
/// 掉到「把光標放在正文」上去。一根光標在稿子上閃，打的字卻進搜索框；
/// Warning: 而 macOS 的系統輸入法跟着的正是那一格，候選框會畫到稿子上。
#[test]
fn the_manuscript_keeps_no_caret_while_the_keys_are_in_a_box() {
    let mut editor = editor_with("那年冬天很冷。\n");
    // `/冷⏎` 先記下這個詞，再 `:search` 開面板——那一下整條選中。
    editor.on_key(Key::Char('/'));
    editor.on_key(Key::Char('冷'));
    editor.on_key(Key::Enter);
    editor.execute(":search").unwrap();
    assert_eq!(editor.mode(), yumete_core::input::Mode::Field, "鍵在框裏");

    let config = Config::default();
    let [left, _right] = sidebar_columns(&editor, 60);
    // Warning: **驗的是「不在正文裏」，不是「藏起來了」**：`TestBackend` 沒有
    // 「光標藏着」這個狀態可問，`get_cursor_position` 在藏起來的時候照樣
    // 交回 `(0, 0)`。而 `(0, 0)` 本來就在邊欄那一側，所以這一句對兩種情形
    // 說的是同一件事——而那件事正是要守的：鍵在框裏，稿子上就不許有光標。
    let (buf, at) = render_caret(&editor, &config, 60, 12);
    let at = at.expect("總有一個位置");
    assert!(
        at.x < left,
        "整條選中：x={} 該在 {left} 左邊\n{}",
        at.x,
        buffer_text(&buf)
    );

    // 打一個字，選中沒了，光標就該落在框裏——還是不在正文。
    editor.on_key(Key::Char('霜'));
    let (buf, at) = render_caret(&editor, &config, 60, 12);
    let at = at.expect("打字的時候要有光標");
    assert!(
        at.x < left,
        "打字時：x={} 該在 {left} 左邊\n{}",
        at.x,
        buffer_text(&buf)
    );
    assert!(at.y > 0, "而且在框那一行上，不是左上角：{at:?}");
}

/// **一個字簇佔幾格，不是逐字加得出來的**（#422）。
///
/// `Warning: ` 是兩個 `char`（U+26A0 ＋ VS16）：`Warning: ` 單獨一格，跟上 VS16 就成了 emoji
/// 呈現、兩格。`char_width` 一次只看一個字，看不見這件事，於是逐字加出來是
/// **1**，而 `str_width` 與真終端都說 **2**。
///
/// Warning: **寫 `Warning: ` 後面永遠跟一個空格，所以這一族看不出來**——蓋住的是空格。
#[test]
fn a_glyph_made_of_two_chars_takes_both_of_the_cells_it_is_drawn_in() {
    let mut editor = editor_with("\u{26a0}\u{fe0f}後\n");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    let buffer = render(&editor, &config, 20, 6);
    // Warning: **這一條現在是綠的，留着是釘子。** 普通的橫排正文是把整行交給 ratatui
    // 畫的，而它自己按字簇的寬度推進——所以這條路本來就對。錯的是**我們自己算
    // 欄號**的那些地方（見下一條）。哪天有人把這一行改成逐字畫，這裏會說話。
    assert_eq!(at(&buffer, 0, 0), "\u{26a0}\u{fe0f}", "第一格是它");
    // Warning: **第二格讀不出東西**：`TestBackend` 裏寬字的第二格永遠是空的，所以
    // 驗的是**第三格**——後面那個字有沒有被推到它該在的地方。
    assert_eq!(
        at(&buffer, 2, 0),
        "後",
        "逐字加把 U+26A0 算成一格，後面整行往前挪了一格：{:?}",
        (0..6).map(|x| at(&buffer, x, 0)).collect::<Vec<_>>()
    );
}

/// **截一行給搜索結果，不許超格，也不許從一個字簇中間切開**（#422）。
///
/// `fit_around` 逐 `char` 累加 `char_width`，而 `Warning: ` 是兩個 `char`：`Warning: ` 算
/// 一格、VS16 算零格，加起來 1，真終端給 2。兩個後果——① 交回來的東西比 `room`
/// 寬，結果行會頂穿面板的右牆；② 長度正好卡在中間的時候，切點落在 `Warning: ` 和 VS16
/// 之間，剩下一個光禿禿的 `Warning: `（一格、另一個字形）和一個沒人要的 VS16。
#[test]
fn a_row_cut_to_fit_never_overruns_and_never_splits_a_glyph() {
    let text = "前面Warning: 中間Warning: 後面的字還有很多很多";
    let chars: Vec<char> = text.chars().collect();
    // 「中間」那兩個字，按 char 數。
    let start = text.chars().take_while(|&c| c != '中').count();
    let mark = start..start + 2;
    assert_eq!(
        chars[mark.clone()].iter().collect::<String>(),
        "中間",
        "靶子對"
    );

    for room in 1..=yumete_cjk::str_width(text) + 2 {
        let (before, lit, after) = fit_around(text, mark.clone(), room);
        let whole = format!("{before}{lit}{after}");
        assert!(
            yumete_cjk::str_width(&whole) <= room,
            "room={room} 交回 {} 格：{whole:?}",
            yumete_cjk::str_width(&whole)
        );
        // 不許出現孤零零的 VS16，也不許出現後面沒跟 VS16 的 U+26A0。
        // Warning: 這一段量的就是那個警告記號本身，所以這裏留着它的碼位。
        for piece in [&before, &lit, &after] {
            assert!(
                !piece.starts_with('\u{fe0f}'),
                "room={room}：一段以 VS16 開頭，字簇被切開了 {piece:?}"
            );
        }
        let kept: String = whole
            .chars()
            .filter(|&c| c == '\u{26a0}' || c == '\u{fe0f}')
            .collect();
        assert!(
            kept.chars().count().is_multiple_of(2),
            "room={room}：U+26A0 和 VS16 的個數對不上 {whole:?}"
        );
    }
}
