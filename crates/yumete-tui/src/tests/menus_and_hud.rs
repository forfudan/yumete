//! Menus and the HUD: the key menu, the command menu, the keys typed so far,
//! jump labels, the completion list and the question box.

use super::*;

/// **`[^` opens the completion panel under the caret**, as word completion
/// does, not at the foot like the `:` menu; and the command row says
/// `Tab` and how far down the list the choice is.
#[test]
fn the_reference_panel_stands_under_the_caret_and_the_row_says_its_keys() {
    let mut ed = editor_with("正文[^舊註]。\n\n[^舊註]: 從前的話\n");
    ed.set_auto_pairs(yumete_core::editor::AutoPairs::Off);
    for k in "A[^".chars() {
        ed.on_key(Key::Char(k));
    }
    ed.on_key(Key::Tab);
    let config = Config::default();
    let (w, h) = (60u16, 16u16);
    let buf = render(&ed, &config, w, h);
    let caret_row = (0..h)
        .find(|&y| row_text(&buf, y).contains("正文[^舊註]。[^舊註]"))
        .expect("the line");
    let under = row_text(&buf, caret_row + 1);
    assert!(
        under.contains("› 舊註") && under.contains("從前的話"),
        "under the caret: {under:?}"
    );
    let ground = crate::status_bar_style(&config).bg.unwrap();
    let at = under
        .find('›')
        .map(|i| {
            under[..i]
                .chars()
                .map(|c| grapheme_width(&c.to_string()).max(1))
                .sum::<usize>()
        })
        .unwrap() as u16;
    assert_eq!(
        buf[(at, caret_row + 1)].bg,
        ground,
        "the status bar's ground"
    );
    let last = row_text(&buf, h - 1);
    assert!(last.contains("Tab"), "the command row: {last:?}");
    assert!(last.contains("1/2"), "where the choice is: {last:?}");
}

#[test]
fn the_row_below_says_what_would_finish_what_you_started() {
    let mut editor = editor_with("那年冬天");
    let mut config = Config::default();
    // The name in the corner of an empty row is not something said.
    config.editor.signature = false;
    // A wide glyph covers two cells and only the first carries it, so the
    // row reads back with a gap after every 字.
    let hint = move |e: &Editor| -> String {
        let b = render(e, &config, 100, 10);
        command_line(&b).replace(' ', "")
    };

    // Nothing begun, nothing to say: the row is blank rather than filled
    // with something to read.
    assert_eq!(hint(&editor).trim(), "");

    // **A half-pressed sequence belongs to the panel now**, not to this
    // row: a row holds four keys and `空格` has fourteen. The row keeps
    // what it was always for — what just happened — and the two surfaces
    // stop saying the same thing.
    // What stands on the row is only the key typed so far, at its right
    // end (vim's showcmd).
    for key in ['m', 'g', ' '] {
        editor.on_key(Key::Char(key));
        let typed = editor.typed_so_far().replace(' ', "");
        assert!(!typed.is_empty());
        assert_eq!(hint(&editor).trim(), typed, "{key} belongs to the panel");
        editor.on_key(Key::Esc);
    }
}

/// **What you have typed is on the screen** — twice: at the status line's
/// right edge, where vi has put it since 1976, and beside the caret, where
/// the eyes are.
#[test]
fn what_has_been_typed_shows_beside_the_caret_and_in_the_corner() {
    let mut editor = editor_with("那年冬天，山下起了大雪。\n雪一直下到開春。\n");
    // 出廠是 `full`; this one is about the 藥丸.
    editor.set_hud(Hud::Basic);
    let config = Config::default();
    let page = |editor: &Editor| -> String {
        let b = render(editor, &config, 60, 10);
        (0..b.area.height)
            .map(|y| (0..b.area.width).map(|x| at(&b, x, y)).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
            .replace(' ', "")
    };
    assert!(
        !page(&editor).contains("╰"),
        "nothing pending, nothing drawn"
    );

    editor.on_key(Key::Char('3'));
    let drawn = page(&editor);
    assert!(drawn.contains("╰3"), "beside the caret: {drawn}");
    // **The status line's right end**, which is the row above the hint row.
    // Split on `\n` rather than `lines()`: the hint row is blank when it
    // carries no 落款, and `lines()` drops a blank last row.
    let status = |page: &str| -> String {
        let rows: Vec<&str> = page.split('\n').collect();
        rows[rows.len() - 2].to_string()
    };
    assert!(status(&drawn).ends_with('3'), "and in the corner: {drawn}");

    // `30` is not `3`, which is the whole point.
    editor.on_key(Key::Char('0'));
    assert!(page(&editor).contains("╰30"), "{}", page(&editor));

    // The command completes and it is gone.
    editor.on_key(Key::Char('l'));
    assert!(!page(&editor).contains("╰"), "{}", page(&editor));

    // Insert mode never draws it: nothing may flicker beside the writing.
    editor.on_key(Key::Char('i'));
    editor.on_key(Key::Char('甲'));
    assert!(!page(&editor).contains("╰"));
}

/// **The nearest margin, not the first row that has one** (#269).
///
/// The old rule was 「the row below, else the row above」 — it asked whether
/// a row had room and never asked how far away the room was. So a short
/// line being typed on with a long line under it put the mark at the far
/// end of *that* line, half a screen from the caret, while the empty margin
/// one row up went unused.
#[test]
fn the_hud_takes_the_nearest_margin_not_the_first_row_with_room() {
    let config = Config::default();
    // Which row the mark landed on, and which corner it drew — the corner
    // says where it thinks the caret is: `─` beside, `╰` below, `╭` above.
    let mark = |editor: &Editor, w: u16, h: u16| -> (Option<(usize, String)>, Vec<String>) {
        let b = render(editor, &config, w, h);
        let rows: Vec<String> = (0..b.area.height)
            .map(|y| (0..b.area.width).map(|x| at(&b, x, y)).collect())
            .collect();
        let found = rows.iter().enumerate().find_map(|(y, row)| {
            ["─ 3", "╰ 3", "╭ 3"]
                .iter()
                .find(|mark| row.contains(**mark))
                .map(|mark| (y, mark.to_string()))
        });
        (found, rows)
    };

    // One: the caret's own row is a candidate, and usually the winner.
    // The line under it reaches the right edge, and the old rule — which
    // could only look below and above — drew nothing at all here.
    let full = "那年冬天山下起了大雪一直下到開春天氣才回暖起來了。";
    let mut editor = editor_with(&format!("短。\n{full}\n"));
    // 出廠是 `full`; this one is about the 藥丸's margin.
    editor.set_hud(Hud::Basic);
    editor.on_key(Key::Char('3'));
    let (found, rows) = mark(&editor, 30, 8);
    assert_eq!(
        found,
        Some((0, "─ 3".to_string())),
        "the margin on the caret's own row is the nearest there is: {rows:#?}",
    );

    // Two: when that row *is* full, it flips — to the nearer side. Both
    // sides have room: above's margin starts four columns from the caret
    // and below's eighteen, and the old rule took below every time, because
    // below was simply tried first.
    let brim = "那年冬天山下起了大雪一直下到";
    let mut editor = editor_with(&format!("短。\n{brim}\n回暖起來了天氣才好\n"));
    editor.set_hud(Hud::Basic);
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('3'));
    let (found, rows) = mark(&editor, 30, 8);
    assert_eq!(
        found,
        Some((0, "╭ 3".to_string())),
        "the short line above, not the far end of the wrapped line below: {rows:#?}",
    );
}

/// **Three levels, and the loud one is what a window opens at** (#284).
///
/// 「不畫、藥丸、面板」. `off` leaves the status line's right edge and
/// nothing else — #193's floor, which no level takes away. `full` is the
/// one a window opens at: a ring, pinned under the caret, over whatever
/// is written there. It does cover writing — in Normal the HUD carries
/// the *count*, so the panel hides some of what `3` is counting — and
/// `basic` is one word away for anyone who would rather keep the prose.
#[test]
fn the_hud_has_three_levels_and_only_the_loud_one_covers_the_writing() {
    let config = Config::default();
    // A wide glyph reads back as its own cell and an empty one beside it,
    // so the spaces are dropped before anything is looked for — every
    // 漢字 on the page would otherwise have one inside it.
    let rows = |editor: &Editor| -> Vec<String> {
        let b = render(editor, &config, 60, 10);
        (0..b.area.height)
            .map(|y| {
                (0..b.area.width)
                    .map(|x| at(&b, x, y))
                    .collect::<String>()
                    .replace(' ', "")
            })
            .collect()
    };
    let mut editor = editor_with("那年冬天，山下起了大雪。\n短。\n回暖起來了天氣才好。\n");
    editor.on_key(Key::Char('3'));

    // 出廠 is the loud one. Ask for the 藥丸 first: it
    // sits in the margin and leaves the writing under it untouched.
    assert_eq!(editor.hud(), Hud::Full);
    editor.set_hud(Hud::Basic);
    let page = rows(&editor).concat();
    assert!(page.contains("╰3"), "beside the caret: {page}");
    assert!(page.contains("回暖起來了天氣才好。"), "{page}");

    // `off`: only the corner of the status line is left.
    editor.set_hud(Hud::Off);
    let drawn = rows(&editor);
    assert!(
        !drawn.concat().contains("╰ 3"),
        "nothing beside the caret: {drawn:#?}",
    );
    assert!(
        drawn[drawn.len() - 2].ends_with('3'),
        "and the status line still says it: {drawn:#?}",
    );

    // `full`: a ring under the caret, and it is over the writing — which
    // is the whole reason it is not the factory level.
    editor.set_hud(Hud::Full);
    let drawn = rows(&editor);
    let page = drawn.concat();
    assert!(page.contains("│3│"), "a bordered panel: {drawn:#?}");
    assert!(
        !page.contains("回暖起來了天氣才好。"),
        "and it covers what was there: {drawn:#?}",
    );
}

/// **A pinned HUD cannot see what it would land on** (#284).
///
/// `basic` reads the drawn buffer back, and that one question — 「is
/// anything here」 — keeps it off the writing *and* off the which-key
/// panel, the command menu, the picker and the detail panel at the same
/// time. `full` covers writing on purpose, so 「有字」 and 「有面板」 read
/// alike and the answer stops working. Every panel says where it went.
#[test]
fn the_pinned_hud_still_keeps_off_the_other_panels() {
    let config = Config::default();
    // Short enough that the which-key panel is right under the caret.
    let lines: String = (1..=12).map(|i| format!("第{i}行的字。\n")).collect();
    let mut editor = editor_with(&lines);
    editor.set_hud(Hud::Full);
    // The last line, so the pinned place — one row under the caret — is
    // inside the menu that is about to open.
    editor.on_key(Key::Char('G'));
    editor.on_key(Key::Char('3'));
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('t'));
    // One row per key in the `t` menu, and the menu grows — so the window
    // is sized to hold the menu **and** leave the pinned HUD somewhere to
    // stand, which is what this is testing.
    let b = render(&editor, &config, 46, 20);
    let drawn: Vec<String> = (0..b.area.height)
        .map(|y| (0..b.area.width).map(|x| at(&b, x, y)).collect())
        .collect();
    assert!(
        drawn.concat().contains("t│"),
        "the panel is drawn: {drawn:#?}",
    );
    // Every row of the menu still ends in its own right edge — a HUD
    // pinned over it would have taken one out.
    //
    // Warning: **問的是每一行完不完整，不是有幾行**。數「收尾是 `│` 的行有幾行」
    // 的話，`空格 t` 的單子一多出一條、鋪成兩欄、行數反而變少，這一條就紅了——
    // 而它要防的那件事（HUD 蓋掉右邊那一豎）一點沒發生。
    let walls: Vec<&String> = drawn
        .iter()
        .filter(|row| row.trim_start().starts_with('│'))
        .collect();
    assert!(!walls.is_empty(), "the menu is drawn: {drawn:#?}");
    assert!(
        walls.iter().all(|row| row.trim_end().ends_with('│')),
        "the menu's rows are whole: {drawn:#?}"
    );
}

/// **The vertical reader had no HUD at all** (#284).
///
/// 「margin」 was the column after the last glyph drawn on the row, which is
/// the margin only on a page that fills left to right. 縱書 fills right to
/// left, so on every row carrying any writing that column sat hard against
/// the right edge, every candidate failed to fit, and what you had typed
/// was never drawn beside the caret — a whole writing direction with only
/// the status line. Blank *runs* are the same answer in both directions.
#[test]
fn the_vertical_page_gets_the_hud_too() {
    let mut editor = editor_with("那年冬天，山下起了大雪。\n短。\n回暖起來了天氣才好。\n");
    editor.on_key(Key::Char('3'));
    // 出廠是 `full`; this one is about the 藥丸.
    editor.set_hud(Hud::Basic);
    let config = vertical_config();
    // Warning: **46×22, not 40×16**. A bare count opens a panel of its own
    // (`COUNT_KEYS`), and on the smaller page that panel stands where the
    // bottom of the 縱 is — so the assertion below, which is about the
    // *pill* never covering the writing, would fail on the panel instead.
    // A page that holds both is the one this test is asking about.
    let buffer = render_vertical(&mut editor, &config, 46, 22);
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| (0..buffer.area.width).map(|x| at(&buffer, x, y)).collect())
        .collect();
    // 縱書 puts the margin on the caret's *left*, so the corner hangs off
    // the far end and points back — `╰ 3` would point away from the caret.
    assert!(
        rows.iter().any(|row| row.contains("3 ─")),
        "what was typed is beside the caret: {rows:#?}",
    );
    // And it is still never over the writing: the 縱 it sits beside keeps
    // every one of its characters.
    let page: String = rows.concat();
    for ch in "那年冬天山下起了大雪短回暖來天氣才好".chars() {
        assert!(page.contains(ch), "{ch} was painted over: {rows:#?}");
    }
}

/// The panel says what can finish the key you pressed, and stands on the
/// side of the page the cursor is not on.
#[test]
fn the_panel_lists_what_would_finish_the_sequence() {
    let mut editor = editor_with("那年冬天，山下起了大雪。\n");
    // 出廠是 `full`; this one is about the 藥丸.
    editor.set_hud(Hud::Basic);
    let config = Config::default();
    // A wide glyph leaves its second cell empty, so the spaces come out.
    let drawn = |editor: &Editor| -> Vec<String> {
        let b = render(editor, &config, 60, 14);
        (0..b.area.height)
            .map(|y| {
                (0..b.area.width)
                    .map(|x| at(&b, x, y))
                    .collect::<String>()
                    .replace(' ', "")
            })
            .collect()
    };

    // Nothing pending: no panel.
    assert!(!drawn(&editor)
        .iter()
        .any(|row| row.contains(&say!("hint.match.pair"))));

    editor.on_key(Key::Char('m'));
    let page = drawn(&editor);
    let panel: Vec<&String> = page.iter().filter(|r| r.contains('│')).collect();
    assert!(!panel.is_empty(), "a bordered panel: {page:?}");
    assert!(
        page.iter().any(|r| r.contains(&say!("hint.match.pair")))
            && page
                .iter()
                .any(|r| r.contains(&say!("hint.match.surround"))),
        "{page:?}"
    );
    // Its title is in its own border.
    assert!(page.iter().any(|r| r.contains('m')), "{page:?}");

    // The cursor is at the line's start, so the panel keeps to the right:
    // the panel's rows are the ones with a ring on them, and they start
    // well past the middle of the page.
    //
    // Warning: **100 columns, not 60**. The `m` panel's rows say what they
    // do in a sentence （「選擇配對符號和内部字符」）and it is **54** wide.
    // On a 60-column page it cannot keep to the right — it starts at
    // column 6 and fills the width, which is the panel doing the best it
    // can rather than the rule breaking.
    let b = render(&editor, &config, 100, 14);
    let ring = (0..b.area.height)
        .find_map(|y| {
            (0..b.area.width)
                .find(|&x| at(&b, x, y) == "│")
                .map(|x| (x, y))
        })
        .expect("a ring");
    assert!(ring.0 > 40, "the panel is on the right: {ring:?}");
    editor.on_key(Key::Esc);
}

#[test]
fn the_question_is_drawn_in_the_middle_with_its_three_answers() {
    // #295. Every other panel here dodges the caret; this one does not,
    // because the editor is stopped behind it. Centre, border, name in
    // gold — and the numbers on the page, so the answer can be checked.
    let dir = tmp().join(format!("yumete-295-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chapter = dir.join("ch1.md");
    std::fs::write(&chapter, "第一稿。\n".repeat(2_000)).unwrap();

    let mut editor = Editor::new();
    editor
        .execute(&format!(":open {}", chapter.display()))
        .unwrap();
    editor.paste_text(&"甲乙丙丁戊己庚辛。\n".repeat(40_000));
    editor.execute(":w").unwrap();
    assert!(editor.query().is_some(), "the save stopped to ask");

    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let buffer = render(&editor, &config, 72, 20);
    let rows: Vec<String> = (0..20)
        .map(|y| row_text(&buffer, y).trim_end().to_string())
        .collect();
    let page = rows.join("\n");

    assert!(
        page.contains(&say!("write.oversize-title")),
        "the panel is named: {page}"
    );
    for answer in [
        say!("write.oversize-go"),
        say!("write.oversize-look"),
        say!("write.oversize-no"),
    ] {
        assert!(page.contains(&answer), "{answer} is offered: {page}");
    }
    assert!(page.contains("MB"), "the sizes are on the page: {page}");
    // Middle, not a corner: the top and bottom rows of the window are the
    // manuscript's, and the ring is somewhere between them.
    let ring = rows.iter().position(|r| r.contains('─')).expect("a border");
    assert!(
        ring > 1 && ring < 18,
        "the panel is in the middle, at row {ring}: {page}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **`gw`：一眼跳到屏幕上任何地方**（#406）。
///
/// 一條測試管一整條路，因為它們是同一條路上的幾步：畫一幀量出這一頁的範圍、
/// 落腳點落在 `e` 的單位上、標籤蓋住那個字而**不推開版面**、打下去跳過去。
/// **The completion list shows `completion_page_size` at a time**:
/// six at the factory, as the input method's candidates.
#[test]
fn the_completion_list_shows_its_page_size() {
    let words: Vec<String> = (0..10)
        .map(|n| format!("wordy{}", char::from(b'a' + n)))
        .collect();
    let mut editor = editor_with(&format!("{}\n", words.join(" ")));
    let mut config = Config::default();
    config.editor.command_line = false;
    let rows = |ed: &mut Editor, config: &Config| -> usize {
        frame_to_text(ed, config, no_ime(), 120, 24, None)
            .lines()
            .filter(|line| line.contains("wordy"))
            .count()
            - 1
    };
    editor.on_key(yumete_core::input::Key::Char('G'));
    editor.on_key(yumete_core::input::Key::Char('o'));
    editor.set_word_completion(4);
    for c in "word".chars() {
        editor.on_key(yumete_core::input::Key::Char(c));
    }
    assert_eq!(rows(&mut editor, &config), 6, "six at the factory");
    config.editor.completion_page_size = 3;
    assert_eq!(rows(&mut editor, &config), 3);
}

#[test]
fn jump_labels_stand_on_the_page_without_moving_it() {
    let mut editor = editor_with("那年冬天，雪下得早。\n山路斷了、她在門口站了很久。\n");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;

    // Warning: **`frame_to_text`，不是 `render`**：標籤是**畫出來的那一幀**的性質，
    // 落腳點只算屏幕上的，而哪一段在屏幕上是畫的時候量的。所以主循環是「畫完
    // 一幀、把範圍取下來、跑掉欠着的那一次、再畫一幀」，而 `frame_to`（`--shot`
    // 走的那一支）自己畫兩趟。`render` 每次新開一個 viewport，量出來的範圍留
    // 不住，看不見標籤——那不是標籤的毛病。
    let ime = no_ime();
    let shot = |ed: &mut Editor| -> Vec<String> {
        frame_to_text(ed, &config, ime, 40, 8, None)
            .lines()
            .take(2)
            .map(|r| r.trim_end().to_string())
            .collect()
    };
    let plain = shot(&mut editor);
    assert_eq!(plain[0], "那年冬天，雪下得早。", "先看清楚原文");

    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('w'));
    assert!(editor.owes_a_jump(), "按鍵只記一筆，等畫完那一幀");
    let rows = shot(&mut editor);
    assert!(editor.jumping(), "畫完就亮起來了");
    // **落腳點是 `e` 的單位**：「那年冬天」「雪下得早」是兩處，不是六個詞；
    // 標點自成一段，不給標籤。
    //
    // 這一屏只有四處，**不到二十六個所以標籤是一個字母**（見 `editor/labels.rs`
    // 的 `LABEL`）。Warning: **一個字母一格，而它底下那個漢字兩格**——剩下那一格是
    // 這裏補上去的，不補就會在金底中間露出一格頁面底色。
    assert_eq!(rows[0], "a 年冬天，b 下得早。", "{rows:#?}");
    assert_eq!(rows[1], "c 路斷了、d 在門口站了很久。", "{rows:#?}");
    // Warning: **版面一格都沒動**：一個漢字兩格，標籤連同補的那一格也是兩格，
    // 所以每一行還是原來那麼寬。推開的話後面的字全往右擠，而按 `gw` 之前眼睛
    // 已經鎖定了要去的地方。
    for (now, was) in rows.iter().zip(&plain) {
        assert_eq!(
            yumete_cjk::str_width(now),
            yumete_cjk::str_width(was),
            "這一行的寬度變了：{was:?} → {now:?}"
        );
    }

    // 打下去就跳過去，而且 `C-o` 回得來。這一屏是單字母標籤，所以一鍵。
    editor.on_key(Key::Char('d'));
    assert!(!editor.jumping(), "跳完標籤就收了");
    let at = editor.cursor();
    assert_eq!(
        editor.current_buffer().rope().chars_at(at).next(),
        Some('她'),
        "d 那一個標籤站在「她」上"
    );
    editor.on_key(Key::Ctrl('o'));
    assert_eq!(editor.cursor(), 0, "C-o 回得來");
}

/// **不認得的鍵收掉標籤，而且吃掉它自己**（#406）。
///
/// 「按錯一個鍵就跳到別處去」比「按錯一個鍵什麼都沒發生」壞得多——標籤亮着的
/// 時候整個鍵盤都是標籤，而打錯的那一下不該變成一條命令。
#[test]
fn a_key_that_is_not_a_label_only_takes_the_labels_away() {
    let mut editor = editor_with("那年冬天，雪下得早。\n");
    let config = Config::default();
    let ime = no_ime();
    let text = editor.current_buffer().text();
    // Warning: 挑的都是**第一個字母就不可能是標籤**的鍵：標籤是 `aa`…`az`，所以
    // `a` 之外的字母打下去當場落空。`d` 在正文裏是刪，正是不許漏過去的那一種。
    for key in [Key::Char('z'), Key::Esc, Key::Char('x'), Key::Char('d')] {
        editor.on_key(Key::Char('g'));
        editor.on_key(Key::Char('w'));
        let _ = frame_to_text(&mut editor, &config, ime, 40, 8, None);
        assert!(editor.jumping(), "{key:?} 之前標籤是亮的");
        editor.on_key(key);
        assert!(!editor.jumping(), "{key:?} 之後收掉了");
        assert_eq!(editor.current_buffer().text(), text, "{key:?} 動了正文");
    }
}

/// **竪排下也有，而且一個縱正好裝得下一個標籤**（#406）。
///
/// 一個縱兩格：兩個字母並排就是縱中橫（同行號那一套）。**一個字母的時候**走的
/// 是 `put_slot_right`，它先把整個縱填成空格再把那個字母寫在右邊——所以兩種都
/// 把那一格填滿，竪排這一頭不必為「留一個洞」再想一次辦法。
#[test]
fn jump_labels_fill_a_縱_on_the_vertical_page() {
    let mut editor = editor_with("那年冬天，雪下得早。\n她伸手去碰，指尖一涼。\n");
    editor.set_layout(WritingLayout::Vertical);
    let config = vertical_config();
    let ime = no_ime();

    let plain = frame_to_text(&mut editor, &config, ime, 30, 16, None);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('w'));
    let shot = frame_to_text(&mut editor, &config, ime, 30, 16, None);
    assert!(editor.jumping(), "竪排下也亮得起來：\n{shot}");
    // Warning: **版面一格沒動**，同橫排那一條：標籤是寫進那個縱自己那兩格的，所以
    // 每一行還是原來那麼寬。
    for (now, was) in shot.lines().zip(plain.lines()) {
        assert_eq!(
            yumete_cjk::str_width(now),
            yumete_cjk::str_width(was),
            "這一行寬了：{was:?} → {now:?}"
        );
    }
    // 這一屏四處，所以標籤是一個字母。
    assert_eq!(editor.jump_labels().len(), 4, "四處：\n{shot}");
    assert!(
        editor
            .jump_labels()
            .iter()
            .all(|(_, l)| l.chars().count() == 1),
        "單字母標籤：{:?}",
        editor.jump_labels()
    );

    // Warning: **每一個標籤都要長得一樣**，竪排的也是金色底色。竪排的光標是畫進頁面的
    // 一塊反白，而第一個落腳點常常正是光標站的那一格——它會把金底深字翻成深底
    // 金字，滿屏標籤裏就有一個是另一種東西。
    let buffer = render_vertical(&mut editor, &config, 30, 16);
    // 頁面那幾行裏所有拉丁字母的底色——全是標籤（正文是漢字），該只有一種。
    // Warning: 只看頁面，不看狀態行：那裏的 `NOR`、`c.md` 也是拉丁字母。
    let page_rows = buffer.area.height.saturating_sub(3);
    let grounds: std::collections::BTreeSet<String> = (0..buffer.area.width)
        .flat_map(|x| (0..page_rows).map(move |y| (x, y)))
        .filter(|&(x, y)| {
            at(&buffer, x, y).chars().all(|c| c.is_ascii_lowercase())
                && !at(&buffer, x, y).is_empty()
        })
        // Warning: **整個 style，不只是 `bg`**：光標那一塊是 `Modifier::REVERSED`，
        // 它不動存下來的底色，是畫的時候纔把前景背景對調——只比 `bg` 的話這條
        // 測試照樣綠（試過）。
        .map(|(x, y)| format!("{:?}", buffer[(x, y)].style()))
        .collect();
    assert_eq!(
        grounds.len(),
        1,
        "標籤的樣式不止一種（光標底下那個被反白翻過去了）：{grounds:?}"
    );

    // 打下去就跳過去。單字母標籤，所以一鍵。
    editor.on_key(Key::Char('b'));
    assert!(!editor.jumping());
    let at = editor.cursor();
    assert_eq!(
        editor.current_buffer().rope().chars_at(at).next(),
        Some('雪'),
        "b 那一個站在「雪下得早」的頭上"
    );
}

/// **`[editor] key_menu_delay` in the live loop**: a wait not yet run
/// out draws no menu and the command row names the group alone; `0`
/// draws it; once up, the next level comes at once; below zero never,
/// in a still too. The editor's half-pressed state is the same either
/// way, so `Esc` ends the sequence whether the menu was up or not. The
/// `/` note is not a key menu and does not follow the setting.
#[test]
fn the_key_menu_waits_its_delay_and_the_row_names_the_group() {
    let editor_text = "那年冬天";
    let draw_live = |editor: &Editor, config: &Config, seats: &mut Seats| {
        crate::theme::settle(config, None);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        seats.key_menu.configure(config.editor.key_menu_delay);
        terminal
            .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    let open_file: String = say!("hint.space.open-file").chars().take(4).collect();
    let title = say!("hint.space.title");
    let mut config = Config::default();

    // A wait that cannot run out inside a test: no menu, the group named.
    config.editor.key_menu_delay = 5000;
    let mut editor = editor_with(editor_text);
    let mut seats = Seats::default();
    editor.on_key(Key::Char(' '));
    let held = draw_live(&editor, &config, &mut seats);
    let text = page_text(&held);
    assert!(!text.contains(&open_file), "the menu waits: {text:?}");
    let last = row_text(&held, 23);
    assert!(
        last.contains(&title),
        "the command row names the group: {last:?}"
    );
    assert!(
        !last.contains(&open_file),
        "and lists none of its keys: {last:?}"
    );
    assert!(
        seats.key_menu.due_in(std::time::Instant::now()).is_some(),
        "an alarm is owed"
    );
    // The keys never wait: Esc ends the sequence the menu never showed.
    editor.on_key(Key::Esc);
    assert!(editor.pending_menu().is_none());

    // `0` is at once; once up, the next level needs no second wait.
    config.editor.key_menu_delay = 0;
    let mut seats = Seats::default();
    editor.on_key(Key::Char(' '));
    assert!(page_text(&draw_live(&editor, &config, &mut seats)).contains(&open_file));
    config.editor.key_menu_delay = 5000;
    editor.on_key(Key::Char(','));
    let deeper = draw_live(&editor, &config, &mut seats);
    let (deeper_title, _) = editor.pending_menu().expect("空格 , is a menu");
    assert!(
        page_text(&deeper).contains(&deeper_title),
        "the next level at once: {:?}",
        page_text(&deeper)
    );
    editor.on_key(Key::Esc);
    editor.on_key(Key::Esc);

    // Below zero: never, live or in a still; the `/` note stays.
    config.editor.key_menu_delay = -1;
    let mut seats = Seats::default();
    editor.on_key(Key::Char(' '));
    assert!(!page_text(&draw_live(&editor, &config, &mut seats)).contains(&open_file));
    assert!(!page_text(&render_with(&editor, &config, no_ime(), 80, 24)).contains(&open_file));
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('/'));
    let regex: String = say!("ui.search-is-a-regex").chars().take(4).collect();
    assert!(
        page_text(&render_with(&editor, &config, no_ime(), 80, 24)).contains(&regex),
        "the / note is not a key menu"
    );
}

/// **A menu with no room rings the loop once, not forever**: a pending
/// `C-r` under the `:` menu, whose corner that menu holds, and `空格` in a
/// terminal too small for the panel, owe no alarm once their wait is
/// over. And a count, whose menu's title is only what was typed, leaves
/// the held-back row's left side empty rather than say it twice.
#[test]
fn a_key_menu_with_no_room_owes_no_alarm_after_its_wait() {
    let mut config = Config::default();
    config.editor.key_menu_delay = 1;
    let owed_after_the_wait = |editor: &Editor, (w, h): (u16, u16)| {
        crate::theme::settle(&config, None);
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        let mut seats = Seats::default();
        seats.key_menu.configure(config.editor.key_menu_delay);
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        seats.key_menu.due_in(std::time::Instant::now())
    };
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Ctrl('r'));
    assert!(
        editor.pending_menu().is_some(),
        "C-r on the : line waits for a register"
    );
    assert_eq!(
        owed_after_the_wait(&editor, (100, 30)),
        None,
        "under the : menu"
    );
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(' '));
    assert_eq!(
        owed_after_the_wait(&editor, (6, 6)),
        None,
        "in a terminal too small for it"
    );

    config.editor.key_menu_delay = 5000;
    crate::theme::settle(&config, None);
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char('3'));
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut seats = Seats::default();
    seats.key_menu.configure(config.editor.key_menu_delay);
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let last = row_text(terminal.backend().buffer(), 23);
    assert!(
        last.matches('3').count() <= 1,
        "a count is not said twice: {last:?}"
    );
}

#[test]
fn space_lists_what_it_offers_and_the_picker_replaces_it() {
    let mut editor = editor_with("那年冬天");
    let config = Config::default();

    // Space alone says what its second half can be — which-key, so the set
    // is discoverable without leaving the page.
    editor.on_key(Key::Char(' '));
    // 80 columns: with helix's `S`, `l` and `L` the menu has
    // 34 rows, and 60 columns by 24 lines shows all but the last two
    // under its 「還有 2 個」.
    let text = page_text(&render_with(&editor, &config, no_ime(), 80, 24));
    // Warning: **每一格的字數隨着條數走**。24 行的窗口給這張表 9 行深——27 條
    // 三欄剛好鋪滿，29 條就得開第四欄，於是每一格窄了一截，「文件挑選器(項目路徑)」
    // 畫成「文件挑選…」。斷言問的是「這張表列得出它收的鍵」，不是哪一格有
    // 幾個字，所以問到鍵名為止。
    let open_file: String = say!("hint.space.open-file").chars().take(4).collect();
    assert!(text.contains(&open_file), "{text:?}");
    assert!(text.contains("緩衝區"), "{text:?}");
    // 新來的那兩個也要在上面——這張表是 which-key，列不出就等於没有。
    assert!(
        text.contains("下一頁") && text.contains("上一頁"),
        "{text:?}"
    );

    // `b` replaces it with the picker, which names where you are in a list
    // it does not have to show all of.
    editor.on_key(Key::Char('b'));
    let buffer = render_with(&editor, &config, no_ime(), 60, 24);
    let text = page_text(&buffer);
    assert!(text.contains("緩衝區"), "{text:?}");
    assert!(!text.contains(&open_file), "the menu is gone: {text:?}");
    // And it is a box in the middle of the page, not the page: **three
    // quarters** of the window and three rows of furniture.
    //
    // Warning: **Counted off the ring, not off the ground.** A hard-coded
    // ground colour finds nothing once the palette moves, and an assertion
    // of 「at most nine rows」 is satisfied by zero. A test that passes by
    // measuring nothing is worse than no test; the border is drawn by
    // definition.
    let drawn = (0..buffer.area.height)
        .filter(|&y| {
            (0..buffer.area.width)
                .any(|x| matches!(buffer[(x, y)].symbol(), "│" | "╭" | "╰" | "┌" | "└"))
        })
        .count();
    assert!(
        (10..=24 * 9 / 10).contains(&drawn),
        "窗口的九成，而且不少於十行：{drawn}"
    );
}

/// Which rows a command menu covers, and where its columns start.
///
/// Counted off the colons every entry begins with, not off the ground it is
/// drawn on: the menu's ground *is* the page's ground on a painted theme,
/// so a `bg` test either matches the whole window or — with a dark colour
/// written out by hand under a light default — nothing at all, and the two
/// assertions it was carrying had never once run.
fn menu_shape(
    buffer: &ratatui::buffer::Buffer,
) -> (
    std::collections::BTreeSet<u16>,
    std::collections::BTreeSet<u16>,
) {
    let mut colons: Vec<(u16, u16)> = (0..buffer.area.height)
        .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
        .filter(|&(x, y)| buffer[(x, y)].symbol() == ":")
        .collect();
    // The prompt's own colon is the lowest of them; drop that row.
    if let Some(prompt) = colons.iter().map(|&(_, y)| y).max() {
        colons.retain(|&(_, y)| y < prompt);
    }
    // **The footer is not an entry**, however much it looks like one: it
    // is the highlighted row's help, and a help that names a command —
    // 「`:view-wrap 50` 定寬度」 — put a colon on the line and was counted
    // as a ninth row of eight. It is the last line inside the ring, so it
    // is the last row with a colon on it and nothing but the ring below.
    if let Some(footer) = colons.iter().map(|&(_, y)| y).max() {
        let entries = colons.iter().filter(|&&(_, y)| y == footer).count();
        if entries == 1 {
            colons.retain(|&(_, y)| y < footer);
        }
    }
    (
        colons.iter().map(|&(_, y)| y).collect(),
        colons.iter().map(|&(x, _)| x).collect(),
    )
}

#[test]
fn the_command_menu_lists_and_narrows() {
    let mut editor = editor_with("那年冬天");
    let config = Config::default();

    // `:` on its own offers a *window* onto the list — capped, the way
    // Helix caps its completion popup — with a count saying how much more
    // there is. Every command with its help at once covered the page.
    editor.on_key(Key::Char(':'));
    let buffer = render_with(&editor, &config, no_ime(), 90, 24);
    let text = buffer_text(&buffer);
    assert!(text.contains(":open"), "menu should list commands: absent");
    // The commands, and the aliases that name a whole line (#363) — they
    // are in the list beside the names, so they are in the count.
    // What the menu actually lists: the families are folded (#369).
    let total = yumete_core::command::complete("").len();
    assert!(
        text.contains(&format!("1/{total}")),
        "how much more there is"
    );
    // …written on the bottom border, as every floating panel writes its
    // count, and not on a row of its own.
    assert!(
        text.contains(&format!("╰ 1/{total} ─")),
        "the count stands on the floor"
    );
    // The menu is a handful of rows, not the screen: **two thirds of the
    // window is the ceiling**, rings included (#372).
    let (rows, _) = menu_shape(&buffer);
    assert!(!rows.is_empty(), "a menu was drawn");
    assert!(
        rows.len() + 2 <= 24 * 2 / 3,
        "two thirds of a 24-row window, and the menu took {}",
        rows.len()
    );

    // Typing narrows it, and the commands that do not match go away.
    for c in "ruby-render".chars() {
        editor.on_key(Key::Char(c));
    }
    let buffer = render_with(&editor, &config, no_ime(), 90, 24);
    let text = buffer_text(&buffer);
    assert!(text.contains("ruby"), "still matching");
    assert!(!text.contains("write"), "no longer matching");

    // A space asks the other question — not "which command" but "what may
    // follow it" — and the menu answers with the words and their help.
    editor.on_key(Key::Char(' '));
    let buffer = render_with(&editor, &config, no_ime(), 90, 24);
    let text = buffer_text(&buffer);
    assert!(
        text.contains("basic"),
        "the words `:ruby-render` takes: {text:?}"
    );
    assert!(
        !text.contains(":basic"),
        "a word is not a command, so no colon"
    );
    // **說明說的是按下 Enter 會發生什麼**。`:ruby ` 末尾那一個空格還沒挑中任何
    // 一個詞，按下 Enter 跑的是**裸** `:ruby`——所以那一段說的是裸命令的事，
    // 不是單子上第一個詞（`off`）的事。
    let squashed = text.replace(' ', "");
    assert!(
        squashed.contains(&say!("cmd.commands.ruby-render").replace(' ', "")),
        "裸命令的事: {squashed:?}"
    );

    // 挑中一個詞之後纔說那個詞的事。
    for c in "off".chars() {
        editor.on_key(Key::Char(c));
    }
    let buffer = render_with(&editor, &config, no_ime(), 90, 24);
    let squashed = buffer_text(&buffer).replace(' ', "");
    assert!(
        squashed.contains("顯示源碼"),
        "挑中 off 之後說 off 的事: {squashed:?}"
    );
}

/// **The shape is two caps, and a taller window does not change them**.
/// As deep as the whole list needs, or two thirds of the
/// window when that is shorter; and as many columns as the width holds,
/// up to six.
///
/// It does not grow to the fewest columns that show every entry: then the
/// menu would be three columns of eighteen at one moment and eight of six
/// at the next, and a place on it would not be worth learning. A list too
/// long for the caps scrolls, as a list too long for the window does.
#[test]
fn the_command_menu_is_the_same_shape_however_tall_the_window() {
    let config = Config::default();
    let total = yumete_core::command::complete("").len();
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(':'));

    let tall = render_with(&editor, &config, no_ime(), 160, 60);
    // Twenty-eight rows: the shortest that holds all 85.
    let short = render_with(&editor, &config, no_ime(), 160, 28);
    let (deep, wide) = menu_shape(&tall);
    assert_eq!(
        wide.len(),
        MENU_COLUMNS,
        "six columns at this width: {wide:?}"
    );
    assert_eq!(
        deep.len(),
        total.div_ceil(MENU_COLUMNS),
        "as deep as six columns need to hold {total}: {deep:?}"
    );
    assert_eq!(
        menu_shape(&short).0.len(),
        deep.len(),
        "and a shorter window does not change it"
    );
    assert!(buffer_text(&tall).contains(&format!("1/{total}")));

    // …until two thirds of the window is less than that, which is where
    // it stops: on twelve rows, ten and a footer would leave nothing of
    // the page the menu is *for*.
    let squat = render_with(&editor, &config, no_ime(), 160, 12);
    assert!(
        menu_shape(&squat).0.len() < deep.len(),
        "two thirds of twelve"
    );

    // **Typing narrows the panel without moving its rows**, which is what
    // measuring the shape off the whole list buys.
    //
    // Warning: **數的是框裏那幾行，不是帶冒號的那幾行**。單子上混着三種東西：
    // 命令、它底下那幾個詞（`view-hanging on`，沒有冒號）、以及猜出來的那幾條。
    // `menu_shape` 數冒號，所以它量的不是深淺。框自己說得準：橫線（或者上邊框）
    // 到下邊框之間有幾行。
    let rows_in = |buffer: &ratatui::buffer::Buffer| -> usize {
        let wall = |y: u16| buffer[(0, y)].symbol().to_string();
        let top = (0..buffer.area.height)
            .find(|y| wall(*y) == "╭")
            .expect("a panel");
        let rule = (top..buffer.area.height).find(|y| wall(*y) == "├");
        let foot = (top..buffer.area.height)
            .find(|y| wall(*y) == "╰")
            .expect("a floor");
        match rule {
            // 有說明塊：橫線到下邊框之間全是條目。
            Some(rule) => (foot - rule - 1) as usize,
            // 沒有說明塊：上邊框到下邊框之間全是條目，計數在下邊框上。
            None => (foot - top - 1) as usize,
        }
    };
    let before = rows_in(&tall);
    for c in "view".chars() {
        editor.on_key(Key::Char(c));
    }
    let narrowed = render_with(&editor, &config, no_ime(), 160, 60);
    assert_eq!(
        rows_in(&narrowed),
        before,
        "twelve `view-…` still stand on the rows the whole list settled"
    );
}

#[test]
fn the_command_menu_leaves_a_short_window_something_to_look_at() {
    // The eight-row floor keeps a menu worth opening on a small window,
    // but on a twelve-row terminal eight rows and two rings are ten of the
    // twelve — the page it is a menu *for* would be gone. Two thirds is
    // where the floor stops: six rows of commands, four of the page.
    let config = Config::default();
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(':'));
    let buffer = render_with(&editor, &config, no_ime(), 120, 12);
    let (rows, _) = menu_shape(&buffer);
    assert!(!rows.is_empty(), "a menu at all");
    assert!(
        rows.len() <= 6,
        "at most two thirds, rings and all: {rows:?}"
    );
}

/// A real 碼表 in each table mode, for looking at (#374).
#[test]
#[ignore = "a picture, not a test"]
fn the_code_table_in_every_mode() {
    let dir = tmp().join(format!("yumete-mabiao-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("m.txt");
    std::fs::write(
        &path,
        "ch\t錐\ndl\t叭\nsbi\t埭\nsbfr\t壚\nsbjj\t埈\nfvtf\t裘\n",
    )
    .unwrap();
    let config = Config::default();
    for keys in ["", "tf", "tb", "tt", "to"] {
        let mut ed = Editor::new();
        ed.open_file(&path).unwrap();
        for c in keys.chars() {
            ed.on_key(Key::Char(c));
        }
        let buffer = render_with(&ed, &config, no_ime(), 40, 12);
        println!("=== `{keys}` ===");
        for y in 0..8 {
            println!("|{}|", row_text(&buffer, y).trim_end());
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// Draw the `:` menu narrowed by typing, for looking at.
#[test]
#[ignore = "a picture, not a test"]
fn the_menu_drawn_narrowed() {
    let config = Config::default();
    for typed in ["", "view", "t"] {
        let mut ed = editor_with("那年冬天");
        ed.on_key(Key::Char(':'));
        for c in typed.chars() {
            ed.on_key(Key::Char(c));
        }
        let buffer = render_with(&ed, &config, no_ime(), 160, 60);
        println!("=== `:{typed}` ===");
        for y in 0..60 {
            let line = row_text(&buffer, y);
            if line.contains('│') || line.contains('╭') || line.contains('╰') {
                println!("{}", line.trim_end());
            }
        }
    }
}

/// Draw the `:` menu at a real size, for looking at.
#[test]
#[ignore = "a picture, not a test"]
fn the_menu_drawn_wide() {
    let config = Config::default();
    let mut wide = editor_with("那年冬天");
    wide.on_key(Key::Char(':'));
    for (w, h) in [(160u16, 40u16), (100, 30), (80, 24)] {
        let buffer = render_with(&wide, &config, no_ime(), w, h);
        println!("=== {w}x{h} ===");
        for y in 0..h {
            let line = row_text(&buffer, y);
            if line.contains('│') || line.contains('╭') || line.contains('╰') {
                println!("{}", line.trim_end());
            }
        }
    }
}

#[test]
fn the_command_menu_spreads_across_a_wide_window() {
    let config = Config::default();
    // The commands, and the aliases that name a whole line (#363) — they
    // are in the list beside the names, so they are in the count.
    // What the menu actually lists: the families are folded (#369).
    let total = yumete_core::command::complete("").len();

    // Wide: every command at once, in columns, rather than a third of them
    // with the rest of the page standing empty beside it.
    let mut wide = editor_with("那年冬天");
    wide.on_key(Key::Char(':'));
    let buffer = render_with(&wide, &config, no_ime(), 140, 28);
    let text = buffer_text(&buffer);
    assert!(text.contains(":open"), "{text:?}");
    assert!(
        text.contains(":render"),
        "a command from the far end of the list"
    );
    assert!(
        text.contains(&format!("1/{total}")),
        "the count is still there"
    );

    // The list runs *down* first and then across, like a list of files:
    // more than one column, and no taller than a menu is allowed to be on
    // a window this short — two thirds of it, rings included.
    let (rows, columns) = menu_shape(&buffer);
    assert!(
        rows.len() <= 28 * 2 / 3 - 2,
        "a menu is glanced at, not read: {rows:?}"
    );
    assert!(columns.len() >= 3, "several columns: {columns:?}");
    assert!(
        columns.len() <= MENU_COLUMNS,
        "and not past the half-dozen a glance can hold: {columns:?}"
    );
    // Wide enough that the whole list fits without scrolling — which is
    // the point of the columns, and what folding the families keeps true
    // (#369): flattening the tree took the top level well past what a
    // window holds, and a menu is glanced at rather than read.
    assert!(
        rows.len() * columns.len() >= total,
        "all {total} of them: {} slots",
        rows.len() * columns.len()
    );
    assert!(
        total < yumete_core::command::COMMANDS.len(),
        "and it is the folded list: {total}"
    );

    // Narrow: one column, and the count says how much did not fit.
    let mut narrow = editor_with("那年冬天");
    narrow.on_key(Key::Char(':'));
    let buffer = render_with(&narrow, &config, no_ime(), 30, 24);
    let text = buffer_text(&buffer);
    assert!(text.contains(":open"));
    assert!(
        !text.contains(":render"),
        "no room for the far end: {text:?}"
    );
}

#[test]
fn tab_inks_its_pick_in_the_menu() {
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('r'));
    let config = Config::default();

    let plain = render_with(&editor, &config, no_ime(), 90, 24);
    // Above the footing: the status line is the page turned over and is
    // inked along its whole length whether or not anything is picked.
    let inked = |b: &ratatui::buffer::Buffer| {
        (0..b.area.height - 2)
            .any(|y| (0..b.area.width).any(|x| b[(x, y)].style().bg == Some(ink(&config).text())))
    };
    assert!(!inked(&plain), "nothing picked until Tab is pressed");

    editor.on_key(Key::Tab);
    let picked = render_with(&editor, &config, no_ime(), 90, 24);
    assert!(inked(&picked), "Tab's pick should be inked");
}

#[test]
fn the_command_menu_sits_above_the_command_line() {
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('r'));
    let config = Config::default();
    let buffer = render_with(&editor, &config, no_ime(), 90, 24);

    // The command line is the last row; the menu is directly above it and
    // never covers it.
    let last: String = (0..buffer.area.width)
        .map(|x| buffer[(x, buffer.area.height - 1)].symbol())
        .collect();
    assert!(last.starts_with(":r"), "command line intact: {last:?}");
    // **底下那一道框壓在狀態欄上**（同 helix）：命令行和面板之間不隔着
    // 一行別的東西，而計數就寫在那道框上，省掉一行。
    let rule: String = (0..buffer.area.width)
        .map(|x| buffer[(x, buffer.area.height - 2)].symbol())
        .collect();
    assert!(rule.contains('/'), "計數寫在下邊框上: {rule:?}");
    assert!(
        rule.starts_with('╰') || rule.starts_with('└'),
        "那一行是框: {rule:?}"
    );
    // **撑滿終端的寬度**：右邊那片空白是留給說明的。
    assert!(
        rule.ends_with('╯') || rule.ends_with('┘'),
        "一直畫到最右邊: {rule:?}"
    );
    let text = buffer_text(&buffer);
    assert!(text.contains("ruby") || text.contains("redo"), "{text:?}");
}

/// The command panel has a border and a 「命令」 title at its top left, as
/// the which-key panel does.
///
/// A rectangle of ground with no edge and no name would be a thing that
/// appears beside the writing, where the which-key panel two keystrokes
/// away is a named ring. One panel, one idea.
#[test]
fn the_command_menu_wears_the_same_ring_as_the_which_key_panel() {
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(':'));
    let config = Config::default();
    let buffer = render_with(&editor, &config, no_ime(), 90, 24);
    // A wide glyph covers two cells and only the first carries it.
    let text = buffer_text(&buffer).replace(' ', "");
    assert!(text.contains("命令"), "the panel says what it is: {text:?}");
    // The rule runs down the left edge, beside the entries — which is
    // where the colons are, one cell in from it.
    let (rows, columns) = menu_shape(&buffer);
    let top = *rows.iter().next().expect("a menu was drawn");
    assert_eq!(*columns.iter().next().unwrap(), 2, "inside the ring");
    assert_eq!(buffer[(0, top)].symbol(), "│", "a ring around it");
    // **什麼都沒打的時候沒有說明塊**：按下 Enter 什麼都不會
    // 發生，而一段說着 `:cd` 的話會是假話。所以緊挨着頭一行條目的是上邊框。
    assert_eq!(buffer[(0, top - 1)].symbol(), "╭", "and a corner to it");

    // **打出一條命令，說明塊就出來了，底下一道橫線隔開。**
    for c in "cd".chars() {
        editor.on_key(Key::Char(c));
    }
    let buffer = render_with(&editor, &config, no_ime(), 90, 24);
    let top = *menu_shape(&buffer)
        .0
        .iter()
        .next()
        .expect("a menu was drawn");
    assert_eq!(
        buffer[(0, top - 1)].symbol(),
        "├",
        "a rule under the description"
    );
    let corner = (0..top)
        .rev()
        .find(|y| buffer[(0, *y)].symbol() == "╭")
        .expect("a corner above the description");
    assert!(corner < top - 1, "說明塊夾在角和橫線之間");
    let said = buffer_text(&buffer).replace(" ", "");
    assert!(
        said.contains(&say!("cmd.commands.cd").replace(' ', "")),
        "說的是 cd 的事: {said:?}"
    );
}

/// A search prompt is not a command line and gets no menu.
#[test]
fn only_the_command_line_gets_a_menu() {
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char('/'));
    let config = Config::default();
    let buffer = render_with(&editor, &config, no_ime(), 90, 24);
    assert!(!buffer_text(&buffer).contains("redo"));
}

/// **The `::` panel covers the status line**, as the `:` panel does: its
/// bottom edge is the status row, empty or not, so the panel does not jump a
/// row the moment the first word finds something.
#[test]
fn the_find_a_command_panel_covers_the_status_line_empty_or_not() {
    let mut editor = editor_with("那年冬天，山下起了大雪。\n");
    let config = Config::default();
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char(':'));
    let status_row = |editor: &Editor| -> String {
        let b = render(editor, &config, 70, 24);
        (0..b.area.width)
            .map(|x| at(&b, x, b.area.height - 2))
            .collect()
    };
    let empty = status_row(&editor);
    assert!(empty.starts_with('╰'), "nothing typed yet: {empty}");
    for c in "sort".chars() {
        editor.on_key(Key::Char(c));
    }
    let found = status_row(&editor);
    assert!(found.starts_with('╰'), "with matches: {found}");
}

/// **The `:` panel never stands on the row the line is typed on**: in a
/// window too short for its list and all of its words, the list stays and
/// the words are cut from their end, the cut said with an ellipsis.
#[test]
fn the_command_panel_keeps_off_the_row_the_line_is_typed_on() {
    let config = Config::default();
    let mut editor = editor_with("reed\nheron\n");
    editor.on_key(Key::Char('!'));
    let label = editor.prompt_label().expect("a prompt");
    let last_words = say!("ui.shell-line-keys.run");
    for h in [6u16, 8, 9, 10, 11, 20] {
        let buffer = render(&editor, &config, 100, h);
        let screen = buffer_to_text(&buffer);
        assert!(
            command_line(&buffer).trim_start().starts_with(label.trim()),
            "the line's own row at {h} rows:\n{screen}"
        );
        assert!(
            screen.contains(&say!("ui.commands")) && screen.contains(":!command"),
            "the panel and its list at {h} rows:\n{screen}"
        );
        // Top wall, five rows of words, the rule, the list's row, and the
        // bottom wall on the status line: nine rows above the line's own.
        assert_eq!(
            screen.contains(&last_words),
            h >= 10,
            "the last of the words at {h} rows:\n{screen}"
        );
        assert_eq!(
            screen.contains('…'),
            h < 10,
            "a cut is said, and only a cut, at {h} rows:\n{screen}"
        );
    }
}

/// **A shell line's list of names stands above the panel**, so the words
/// the panel says about the line stay readable under it.
#[test]
fn a_shell_lines_names_stand_above_the_panels_words() {
    let dir = tmp().join(format!("yumete-shell-float-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["reedbed.md", "reedmace.md"] {
        std::fs::write(dir.join(name), "").unwrap();
    }
    let config = Config::default();
    let mut editor = editor_with("heron\n");
    assert!(editor.set_working_dir(&dir));
    for c in ":!wc reed".chars() {
        editor.on_key(Key::Char(c));
    }
    assert!(editor.shell_offers().is_some());
    let buffer = render(&editor, &config, 100, 24);
    let screen = buffer_to_text(&buffer);
    let row_of = |word: &str| {
        screen
            .lines()
            .position(|row| row.contains(word))
            .unwrap_or_else(|| panic!("{word:?} is not on the screen:\n{screen}"))
    };
    let top = row_of(&say!("ui.commands"));
    assert!(
        row_of("reedbed.md") < top && row_of("reedmace.md") < top,
        "{screen}"
    );
    for key in [
        "ui.shell-line-keys.complete",
        "ui.shell-line-keys.take",
        "ui.shell-line-keys.history",
        "ui.shell-line-keys.run",
    ] {
        let words = yumete_core::messages::say(key, &[]);
        assert!(row_of(&words) > top, "{words:?} under the list:\n{screen}");
    }
    std::fs::remove_dir_all(&dir).ok();
}
