//! Operators and visual mode: deletes, changes, joins, `r`, case, reflow, and
//! visual, linewise and block selections under the vim keymap.

use super::*;

#[test]
fn r_writes_one_character_over_the_whole_selection() {
    let mut ed = typed("甲乙丙");
    press(&mut ed, "%"); // select all
    press(&mut ed, "r");
    ed.on_key(Key::Char('〇'));
    assert_eq!(
        ed.current_buffer().text(),
        "〇〇〇",
        "one for one, not one character replacing the lot"
    );

    // With nothing selected it overwrites the character under the cursor.
    let mut ed = typed("甲乙丙");
    press(&mut ed, "gglr");
    ed.on_key(Key::Char('〇'));
    assert_eq!(ed.current_buffer().text(), "甲〇丙");
}

/// **The flavour's `D` and `A-D`** (`d_to_line_end`): to the line's end,
/// the break kept; `D` fills the register and `A-D` does not, and
/// `delete_keeps_register` swaps them as it swaps `d` and `A-d`.
#[test]
fn d_and_alt_d_take_the_rest_of_the_line() {
    let mut ed = typed("甲乙丙\n丁\n");
    press(&mut ed, "ggl");
    press(&mut ed, "D");
    assert_eq!(ed.current_buffer().text(), "甲\n丁\n");
    assert_eq!(ed.paste_menu()[0].1, "乙丙", "D cuts");

    let mut ed = typed("甲乙丙\n丁\n");
    press(&mut ed, "ggy");
    press(&mut ed, "l");
    ed.on_key(Key::Alt('D'));
    assert_eq!(ed.current_buffer().text(), "甲\n丁\n");
    assert_eq!(ed.paste_menu()[0].1, "甲", "A-D leaves the register");

    let mut ed = typed("甲乙丙\n丁\n");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Full);
    press(&mut ed, "ggy");
    press(&mut ed, "lD");
    assert_eq!(ed.paste_menu()[0].1, "甲", "full: D deletes only");
}

#[test]
fn join_omits_the_space_between_two_wide_characters() {
    // CJK prose carries no space across a line break…
    let mut ed = typed("上山\n下海");
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "上山下海");
    // …but Latin words still need one.
    let mut ed = typed("up hill\ndown dale");
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "up hill down dale");
    // Indentation on the joined line is swallowed, not doubled.
    let mut ed = typed("one\n    two");
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "one two");

    // **行尾的空白也吞掉**（#326）：接縫自己補一個空格，留着行尾的空白，
    // `"  \n漢字"` 就會合成 `"   漢字"`——三個空格。
    let mut ed = typed("上山  \n下海");
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "上山下海", "行尾空白不算字");
    let mut ed = typed("up hill \t\ndown dale");
    press(&mut ed, "J");
    assert_eq!(
        ed.current_buffer().text(),
        "up hill down dale",
        "一個空格，不是三個"
    );
    // 兩邊都吃掉，只留下那一個接縫。
    let mut ed = typed("one   \n    two");
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "one two");
    // 整行都是空白：合完就剩下一行，前面不留東西。
    let mut ed = typed("   \n下海");
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "下海", "空行合過來不帶空格");
    // 一頭全角一頭半角照舊留一個——`hello 漢字` 讀得順，這是有意的。
    let mut ed = typed("hello  \n漢字");
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "hello 漢字");
}

/// `gJ` 合幾行，三種說法（#518）。
///
/// Warning: **選區合的是選中的每一行**，不是頭兩行（只動一對看起來也像做完了）；
/// 序列内的數字（`g3J` 裏 `g` 之後那個 `3`）是序列自己的參數，不是 `g` *之前*
/// 打的那個數。隔壁 `g30g` 也是這樣讀的。
#[test]
fn join_takes_the_selection_the_sequence_count_or_the_vi_count() {
    let five = "一\n二\n三\n四\n五\n";

    // 一、選區跨幾行就合幾次——helix 的 `J`、vi 在 visual 模式下的 `J`。
    let mut ed = typed(five);
    press(&mut ed, "xxx");
    press(&mut ed, "J");
    assert_eq!(
        ed.current_buffer().text(),
        "一二三\n四\n五\n",
        "選三行合成一行"
    );

    // **數字說的是「幾行併成一行」**，vi 的規矩：`3J` 把三行焊成一行，也就是兩
    // 次併。
    //
    // Warning: **没有 `g3J` 那一種**：`J` 自己就是合併行，`gJ` 連同序列内的數字
    // 都不綁。vi 的 `3J` 在，下面這一條就是。
    let mut ed = typed(five);
    press(&mut ed, "3J");
    assert_eq!(ed.current_buffer().text(), "一二三\n四\n五\n");

    // 數字在命令前面，vi 的順序。「四行併成一行」。
    let mut ed = typed(five);
    press(&mut ed, "4J");
    assert_eq!(ed.current_buffer().text(), "一二三四\n五\n");

    // 不給數字也不選：還是「和下一行合併」。
    let mut ed = typed(five);
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "一二\n三\n四\n五\n");

    // Joining upwards is `k` then `J`, which is how vim and helix both say it;
    // there is no `gK`, being in neither of them.
    let mut ed = typed(five);
    ed.goto_line(3);
    press(&mut ed, "k2J");
    assert_eq!(
        ed.current_buffer().text(),
        "一\n二三\n四\n五\n",
        "{}",
        ed.current_buffer().text()
    );

    // **From the line break itself, with Latin text** (`4J` joins four lines,
    // not one): a join puts a space where the `\n` was and leaves the cursor
    // on the seam, so the count's early stop — 「nothing moved」 — must not
    // read the first join as a no-op.
    let mut ed = typed("aa\nbb\ncc\ndd\nee\n");
    press(&mut ed, "ll");
    press(&mut ed, "4J");
    assert_eq!(
        ed.current_buffer().text(),
        "aa bb cc dd\nee\n",
        "{}",
        ed.current_buffer().text()
    );
}

#[test]
fn the_case_group_leaves_han_alone() {
    // 漢字 is why these three stopped being top-level keys (§5.2.3 ②):
    // whichever one you press, the manuscript is unchanged.
    let mut ed = typed("aB漢c");
    press(&mut ed, "%``");
    assert_eq!(ed.current_buffer().text(), "Ab漢C");
    press(&mut ed, "%`l");
    assert_eq!(ed.current_buffer().text(), "ab漢c");
    press(&mut ed, "%`u");
    assert_eq!(ed.current_buffer().text(), "AB漢C");
}

#[test]
fn control_a_and_x_step_the_number_under_the_cursor() {
    let bump = |text: &str, keys: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.on_key(Key::Ctrl('a'));
        ed.current_buffer().text().to_string()
    };
    let mut ed = typed("第 9 章");
    press(&mut ed, "ggll");
    ed.on_key(Key::Ctrl('a'));
    assert_eq!(ed.current_buffer().text(), "第 10 章");
    assert_eq!(ed.selection(), (2, 4), "the new number is selected");
    ed.on_key(Key::Ctrl('x'));
    assert_eq!(ed.current_buffer().text(), "第 9 章");
    assert_eq!(
        bump("ab 12 x", "lll"),
        "ab 22 x",
        "the selected digit alone"
    );
    assert_eq!(bump("ab 12 x", ""), "ab 12 x", "a letter is no number");
    assert_eq!(bump("ab 12 x", "ww"), "ab 12 x", "nor is `12 `");
    assert_eq!(bump("v007", "lvll"), "v008", "zero padding survives");
    assert_eq!(bump("ab -5", "lllvl"), "ab -4");
    assert_eq!(bump("ab 0x0f", "lllvlll"), "ab 0x10");
    assert_eq!(bump("ab 0xFF", "lllvlll"), "ab 0x100");
    // A selected date steps by days and a time by minutes, as in helix.
    let mut ed = typed("on 2024-01-31.");
    press(&mut ed, "gglllv9l");
    ed.on_key(Key::Ctrl('a'));
    assert_eq!(ed.current_buffer().text(), "on 2024-02-01.");
    assert_eq!(ed.selection(), (3, 13), "the new date is selected");
    assert_eq!(bump("at 23:59", "lllv4l"), "at 00:00");
    assert_eq!(
        bump("on 2024-02-30", "lllv9l"),
        "on 2024-02-30",
        "no such day"
    );

    let mut ed = typed("第 9 章");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "gg");
    ed.on_key(Key::Ctrl('a'));
    assert_eq!(ed.current_buffer().text(), "第 10 章", "vim reaches ahead");
    let mut ed = typed("2024-01-31");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "gg");
    ed.on_key(Key::Ctrl('a'));
    assert_eq!(ed.current_buffer().text(), "2025-01-31", "vim has no dates");
}

/// **vim 那一套：第 1 欄按 `db` 不許焊行，檔首按 `db` 什麼都不做**
/// （拿 nvim 量出來的）。
///
/// `prev_grapheme(start)` 在第 1 欄上**就是那個換行**，不擋的話 `j0db` 把兩行焊
/// 成一行——這是「`dw` 不跨行」（§5.11 B3）的鏡像，往前那一支擋，往回這一支也
/// 擋。vim 把它寫成通則（`:h exclusive`）：排他的動作停在第 1 欄，終點就退到上一
/// 行的末尾，動作變成包含的。
///
/// 第二條：檔首按 `db`，`prev_word_start` 回 0（它從不 `Missed`），不許做出一格
/// 的跨度刪掉一個字；nvim 在那裏整個動作失敗。
#[test]
fn vims_backward_delete_neither_welds_lines_nor_eats_a_character() {
    let vim = |text: &str, keys: &str| {
        let mut ed = typed(text);
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        press(&mut ed, keys);
        ed.current_buffer().rope().to_string()
    };

    // 第 1 欄：上一行留着，換行也留着。
    assert_eq!(
        vim("alpha beta gamma\nsecond line here\n", "j0db"),
        "alpha beta \nsecond line here\n"
    );
    // 檔首：一個字都不許動。
    assert_eq!(
        vim("alpha beta gamma\nsecond line here\n", "db"),
        "alpha beta gamma\nsecond line here\n"
    );
    // 本該對的那幾個不許變。
    assert_eq!(
        vim("alpha beta gamma\nsecond line here\n", "jwdb"),
        "alpha beta gamma\nline here\n"
    );
    // `$` 停在最後一個字上，`dw` 刪到詞尾——就是那一個字。拿 nvim 對過。
    assert_eq!(
        vim("alpha beta gamma\nsecond line here\n", "$dw"),
        "alpha beta gamm\nsecond line here\n"
    );
}

/// **`x` 在行尾只選這一行**（照 helix）。
///
/// 在行尾按 `x` 不連下一行一起選；helix 只選這一行。
#[test]
fn x_at_the_end_of_a_line_takes_that_line_and_no_more() {
    let text = "第一行\n第二行\n第三行\n";
    let after = |keys: &str| {
        let mut ed = typed(text);
        press(&mut ed, keys);
        let (a, h) = ed.selection();
        (
            a,
            h,
            ed.current_buffer().rope().char_to_line(a),
            ed.cursor(),
        )
    };
    // 先量清楚光標停在哪：`gl` 是行尾。
    let (_, _, _, at) = after("gl");
    assert!(at <= 3, "行尾在 0..=3 之間，量到 {at}");
    // **`A` 打完 `Esc` 也是行尾**，走的和 `gl` 同一條路。
    let mut ed = typed(text);
    press(&mut ed, "A");
    ed.on_key(Key::Esc);
    press(&mut ed, "xd");
    assert_eq!(
        ed.current_buffer().text(),
        "第二行\n第三行\n",
        "只去掉第一行"
    );

    let mut ed = typed(text);
    press(&mut ed, "glxd");
    assert_eq!(
        ed.current_buffer().text(),
        "第二行\n第三行\n",
        "只去掉第一行"
    );

    // 連按照舊一次多一行。
    let mut ed = typed(text);
    press(&mut ed, "xxd");
    assert_eq!(ed.current_buffer().text(), "第三行\n", "兩行");
    let mut ed = typed(text);
    press(&mut ed, "xd");
    assert_eq!(ed.current_buffer().text(), "第二行\n第三行\n", "一行");
}

/// **`` `f ``／`` `h ``：全形 ↔ 半形**。
///
/// 只動 Unicode 那張正式的對應表，所以來回一趟一個字不差；中文標點不在那張表
/// 上，一個都不碰。
#[test]
fn width_goes_both_ways_and_leaves_the_chinese_marks_alone() {
    let both = "甲（１２３，ＡＢ）乙「丙」、丁。";
    let half = "甲(123,AB)乙「丙」、丁。";

    let mut ed = typed(both);
    press(&mut ed, "x`h");
    assert_eq!(
        ed.current_buffer().text().trim_end(),
        half,
        "全形那一批轉過去了"
    );
    assert!(
        ed.current_buffer().text().contains("「丙」、丁。"),
        "中文標點一個都不許碰：{}",
        ed.current_buffer().text()
    );

    // 轉回去，一個字不差——這正是「只走那張表」換來的。
    press(&mut ed, "x`f");
    assert_eq!(
        ed.current_buffer().text().trim_end(),
        both,
        "來回一趟回到原樣"
    );

    // 全形空格也在那張表上（`3000` 對 `20`）。
    let mut ed = typed("甲\u{3000}乙");
    press(&mut ed, "x`h");
    assert_eq!(ed.current_buffer().text().trim_end(), "甲 乙");
}

#[test]
fn d_deletes_grapheme_and_backspace_joins_lines() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "ab\ncd");
    ed.on_key(Key::Esc);

    // Cursor at end after Esc; go to start of line 2 and backspace to join.
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('h')); // start of "cd"
    assert_eq!(ed.cursor(), 3);
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Backspace); // deletes the newline, joining "ab" + "cd"
    assert_eq!(ed.current_buffer().text(), "abcd");

    // Back to normal, gg, then d deletes the first char (Helix delete).
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), "bcd");
}

/// **Joining upwards is `k` then `J`** — one edit, reached from either side
/// (#485).
///
/// There is no `gK`: it is in neither vim nor helix, and in both the answer
/// is to step up a line and join downwards. The seam rule is the thing worth
/// pinning, and there is only one of it: no space between two 漢字, one
/// between Latin words, and the next line's indent swallowed.
#[test]
fn joining_up_is_a_step_up_and_a_join_down() {
    let from = |keys: &str, line: usize| -> String {
        let mut ed = typed("那年冬天\n山下起了雪\n");
        ed.goto_line(line);
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    // `J` on the first line and `kJ` on the second give the same text, down to
    // the seam: two 漢字 get no space between them.
    assert_eq!(from("J", 1), from("kJ", 2));
    assert_eq!(from("J", 1), "那年冬天山下起了雪\n");

    // A space between Latin words, from either side.
    let latin = |keys: &str, line: usize| -> String {
        let mut ed = typed("one\ntwo\n");
        ed.goto_line(line);
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    assert_eq!(latin("J", 1), latin("kJ", 2));
    assert_eq!(latin("J", 1), "one two\n");

    // On the first line `k` has nowhere to go, so `J` joins downwards from
    // where it already is — the ordinary `J`, not a refusal.
    let mut ed = typed("那年冬天\n山下起了雪\n");
    ed.goto_line(1);
    press(&mut ed, "kJ");
    assert_eq!(ed.current_buffer().text(), "那年冬天山下起了雪\n");
}

#[test]
fn what_the_cursor_covers_is_what_an_edit_takes() {
    // `f` and `t` reach through their target.
    let mut ed = typed("那年冬天，雪下得早。");
    press(&mut ed, "gg");
    press(&mut ed, "f，");
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), "雪下得早。");

    // `e` reaches the end of its word.
    let mut ed = typed("hello world");
    press(&mut ed, "gge");
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), " world");

    // One `l` in select mode covers two characters, not one.
    let mut ed = typed("春江潮水");
    press(&mut ed, "ggvl");
    assert_eq!(ed.selection(), (0, 2));

    // And a bare cursor is a selection of one, so `d` takes that one.
    let mut ed = typed("春江潮水");
    press(&mut ed, "gg");
    assert!(!ed.has_selection(), "standing on a 字 is not selecting it");
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), "江潮水");
}

#[test]
fn a_count_reaches_the_operators_too() {
    let mut ed = typed("abcdef");
    type_keys(&mut ed, "gg3d");
    assert_eq!(ed.current_buffer().text(), "def");
}

#[test]
fn line_operators_follow_the_selection_not_the_cursor() {
    // `x` parks the cursor on the line *after* the one it selected, so
    // anything reading the cursor's line would act on a line the writer had
    // not selected and could not see was selected.
    // Warning: **三行合成一行**（#518）——not the first pair and no more, which
    // is not what anybody selecting three lines means. The point this test is
    // *for*: the lines acted on are the selection's, not the cursor's, and `x`
    // parks the cursor on the line after.
    let mut ed = typed("一\n二\n三\n四\n");
    type_keys(&mut ed, "ggxxxJ");
    assert_eq!(ed.current_buffer().text(), "一二三\n四\n");

    let mut ed = typed("甲甲\n甲甲\n");
    type_keys(&mut ed, "ggx");
    ed.execute(":s/甲/乙/g").unwrap();
    assert_eq!(ed.current_buffer().text(), "乙乙\n甲甲\n");
}

#[test]
fn delete_takes_the_character_the_cursor_is_in_front_of() {
    // The key did nothing at all before this: `KeyCode::Delete` was not in
    // the table that turns a terminal's keys into the editor's, so it fell
    // off the end in every mode.
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "那年冬天\n下雪")
        .expect("the fixture buffer is writable");
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Delete);
    assert_eq!(ed.current_buffer().text(), "年冬天\n下雪");
    assert_eq!(ed.cursor(), 0, "the cursor stays where it is");
    // Backspace's mirror at the edges: at the end of a line it takes the
    // newline, joining the line below.
    ed.on_key(Key::Char('l'));
    for _ in 0..3 {
        ed.on_key(Key::Delete);
    }
    assert_eq!(ed.current_buffer().text(), "l\n下雪");
    ed.on_key(Key::Delete);
    assert_eq!(ed.current_buffer().text(), "l下雪");
    // …and nothing at the very end of the buffer.
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('G'));
    ed.on_key(Key::Char('i'));
    let before = ed.current_buffer().text();
    for _ in 0..5 {
        ed.on_key(Key::Delete);
    }
    assert!(ed.current_buffer().text().len() <= before.len());

    // On the `:` line it takes the character under the caret.
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char(':'));
    type_keys(&mut ed, "wq");
    ed.on_key(Key::Left);
    ed.on_key(Key::Delete);
    assert_eq!(
        ed.prompt().map(|(_, line)| line.to_string()),
        Some("w".into())
    );
}

/// **The operator waits for a motion** (#429) — which is what makes `d$`,
/// `de`, `dG`, `df,` and `di(` possible at all. A translation table could
/// spell `dw` and `dd`; it could not spell a grammar.
#[test]
fn a_vim_operator_waits_for_any_motion_the_editor_has() {
    let vim = || {
        let mut ed = typed("alpha, beta gamma\nsecond line\nthird (inside) line\n");
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    let text = |ed: &Editor| ed.current_buffer().text();

    let mut ed = vim();
    press(&mut ed, "d$");
    assert_eq!(
        text(&ed),
        "\nsecond line\nthird (inside) line\n",
        "to the end of the line"
    );

    let mut ed = vim();
    press(&mut ed, "de");
    assert_eq!(
        text(&ed),
        ", beta gamma\nsecond line\nthird (inside) line\n",
        "a word"
    );

    // A motion that is told a character.
    let mut ed = vim();
    press(&mut ed, "df,");
    assert_eq!(
        text(&ed),
        " beta gamma\nsecond line\nthird (inside) line\n",
        "up to the comma"
    );

    // Line-wise: `dj` takes both lines whole, as vim does.
    let mut ed = vim();
    press(&mut ed, "dj");
    assert_eq!(text(&ed), "third (inside) line\n", "this line and the next");

    // …and to the end of the file.
    let mut ed = vim();
    press(&mut ed, "jdG");
    assert_eq!(
        text(&ed),
        "alpha, beta gamma\n",
        "from here to the last line"
    );

    // A text object.
    let mut ed = vim();
    press(&mut ed, "jjwwdi(");
    assert_eq!(
        text(&ed),
        "alpha, beta gamma\nsecond line\nthird () line\n",
        "inside the pair"
    );

    // **The register is filled**, because vim's `d` fills it — and `y` leaves
    // the cursor at the head of what it took, so `yyp` puts the copy directly
    // under the line rather than one line further down.
    let mut ed = vim();
    press(&mut ed, "ddp");
    assert_eq!(
        text(&ed),
        "second line\nalpha, beta gamma\nthird (inside) line\n"
    );
    let mut ed = vim();
    press(&mut ed, "yyp");
    assert_eq!(
        text(&ed),
        "alpha, beta gamma\nalpha, beta gamma\nsecond line\nthird (inside) line\n"
    );

    // A key that is not a motion says so rather than doing something else.
    let mut ed = vim();
    ed.on_key(Key::Char('d'));
    ed.on_key(Key::Char('z'));
    assert_eq!(
        text(&ed),
        "alpha, beta gamma\nsecond line\nthird (inside) line\n"
    );
    assert!(ed.status().contains('z'), "{}", ed.status());

    // With something already selected the operator acts at once — vim's
    // visual mode, and this editor's own way round.
    let mut ed = vim();
    press(&mut ed, "v3ld");
    assert_eq!(
        text(&ed),
        "a, beta gamma\nsecond line\nthird (inside) line\n"
    );
}

/// **`gv` 重選上一次那一段，插入態 `C-o` 做一個命令就回來**（vim）。
#[test]
fn vim_reselects_and_borrows_one_normal_key() {
    // ---- `gv` ------------------------------------------------------------
    let mut ed = typed_vim("alpha beta gamma\n");
    press(&mut ed, "vll");
    let was = ed.selection();
    ed.on_key(Key::Esc);
    press(&mut ed, "gg");
    press(&mut ed, "gv");
    assert!(ed.is_extending(), "回到延伸裏");
    assert_eq!(ed.selection(), was, "就是剛才那一段");
    // 動完手的那一段也記得——同 vim。
    let mut ed = typed_vim("一二三四\n");
    press(&mut ed, "vld");
    press(&mut ed, "gv");
    assert!(ed.is_extending());
    // 這一趟還没選過東西就說一句，不是一聲不吭。
    let mut ed = typed_vim("abc\n");
    press(&mut ed, "gv");
    assert!(!ed.status().is_empty(), "要說一句");

    // ---- 插入態的 `C-o` --------------------------------------------------
    // 寫到一半 `C-o` 再 `gg`，跳到開頭並且**還在插入態**。
    let mut ed = typed_vim("甲\n乙\n丙\n");
    press(&mut ed, "jjA");
    press(&mut ed, "X");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.mode(), Mode::Normal, "借走了這一鍵");
    press(&mut ed, "gg");
    assert_eq!(ed.mode(), Mode::Insert, "一鍵走完就回插入態");
    assert_eq!(ed.current_buffer().rope().char_to_line(ed.sel.head()), 0);
    press(&mut ed, "Y");
    // The column it wants lies past `甲`, so it types after it, as in vim.
    assert_eq!(ed.current_buffer().text(), "甲Y\n乙\n丙X\n", "接着打字");

    // Warning: **進了別的模式就不拽回來**——`C-o` 之後按 `:` 是人自己要去的地方。
    let mut ed = typed_vim("甲\n");
    press(&mut ed, "A");
    ed.on_key(Key::Ctrl('o'));
    press(&mut ed, ":");
    assert_eq!(ed.mode(), Mode::Command);

    // Warning: **helix 鍵位下插入態的 `C-o` 什麼都不是。**
    let mut ed = typed("甲\n");
    press(&mut ed, "ggA");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.mode(), Mode::Insert, "helix 不借這一鍵");
}

/// **vim 的 `R`：打一個字蓋一個字**（只在 vim 鍵位下）。
#[test]
fn the_vim_r_writes_over_what_is_there() {
    let vim = |text: &str, steps: &str, typed: &str| {
        let mut ed = typed_vim(text);
        press(&mut ed, steps);
        press(&mut ed, typed);
        ed.on_key(Key::Esc);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(vim("abcdef\n", "R", "XY"), "XYcdef\n");
    assert_eq!(vim("abcdef\n", "llR", "XY"), "abXYef\n");
    // 行尾之後是接着寫，不吃換行——同 vim。
    assert_eq!(vim("ab\ncd\n", "R", "XYZ"), "XYZ\ncd\n");
    // 中文一個字蓋一個字（按**字**，不按顯示寬度，同 vim）。
    assert_eq!(vim("甲乙丙\n", "R", "一"), "一乙丙\n");

    // 退格把蓋掉的還回去。
    let mut ed = typed_vim("abcdef\n");
    press(&mut ed, "R");
    press(&mut ed, "XY");
    assert_eq!(ed.current_buffer().text(), "XYcdef\n");
    ed.on_key(Key::Backspace);
    assert_eq!(ed.current_buffer().text(), "Xbcdef\n", "b 還回來了");
    ed.on_key(Key::Backspace);
    assert_eq!(ed.current_buffer().text(), "abcdef\n", "a 也是");

    // 狀態欄那一格寫 REP。
    let mut ed = typed_vim("abc\n");
    press(&mut ed, "R");
    assert_eq!(ed.mode_label().as_deref(), Some("REP"));
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode_label().as_deref(), Some("NOR"));

    // 整段算一次撤銷。
    let mut ed = typed_vim("abcdef\n");
    press(&mut ed, "R");
    press(&mut ed, "XYZ");
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "abcdef\n", "一下撤完");

    // Warning: **helix 鍵位下 `R` 照舊是「用寄存器換掉選區」。**
    let mut ed = typed("abcdef\n");
    press(&mut ed, "ggR");
    assert_eq!(ed.mode(), Mode::Normal, "helix 的 R 不進插入態");
}

/// **vim 可視模式下那六個按錯了會改錯字的鍵**。
///
/// 它們在 vim 鍵位表上不許被 `;`（收成一點）劫走，也不許做 Normal 那件事：否則
/// `vjo` 在稿子裏留下一行、`vjx` 只刪一個字符、`dwvju` 把剛才那個 `dw` 撤銷了。
#[test]
fn vim_visual_mode_acts_on_the_whole_selection() {
    let vim = |text: &str, steps: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed.current_buffer().text().to_string()
    };
    // `o` 換到選區的另一頭，不開新行。
    let mut ed = typed("alpha beta\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggvll");
    let (from, to) = ed.selection();
    press(&mut ed, "o");
    assert_eq!(ed.current_buffer().text(), "alpha beta\n", "没動稿子");
    assert_eq!(ed.selection(), (from, to), "還是那一段");
    assert_eq!(ed.sel.head(), from, "頭換到了另一頭");
    // `x`/`s` 對整個選區動手。
    assert_eq!(vim("一二三\n四五六\n", "vjx"), "五六\n", "x 刪整個選區");
    assert_eq!(vim("一二三\n", "vlls"), "\n", "s 刪掉選區並進插入");
    // `u`/`U` 轉大小寫，不是撤銷/重做。
    assert_eq!(vim("Alpha Beta\n", "vllllu"), "alpha Beta\n");
    assert_eq!(vim("alpha beta\n", "vllllU"), "ALPHA beta\n");
    assert_eq!(vim("aLPHA\n", "vllll~"), "Alpha\n");
    // `p` 用寄存器換掉選區。
    assert_eq!(vim("甲乙\n丙丁\n", "vlyjvlp"), "甲乙\n甲乙\n");
    // `y` 複製完就回 Normal，光標落在那一段的開頭——vim 的可視模式一動完就結束。
    let mut ed = typed("甲乙丙\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggvly");
    assert!(!ed.is_extending(), "y 之後回 Normal");
    assert_eq!(ed.sel.head(), 0, "光標落在那一段的開頭");

    // Warning: **只在 vim 鍵位下。** helix 的 select mode 裏 `u` 還是撤銷——這裏
    // 它把剛打進去的整段都撤掉了，那正說明它没去轉大小寫。
    let mut ed = typed("Alpha\n");
    press(&mut ed, "ggvllll");
    press(&mut ed, "u");
    assert_ne!(
        ed.current_buffer().text(),
        "alpha\n",
        "helix 鍵位下 u 不轉小寫"
    );
}

/// Warning: **換行符不算改動。** 倉裏開着 `core.autocrlf` 的時候 `HEAD` 裏存的是
/// CRLF 而緩衝區是 LF，逐字節比會說每一行都改過——helix 就會這麽把整篇文章標成紫
/// 色的。兩邊都把行尾的 `\r` 去掉。
#[test]
fn a_line_ending_is_not_a_change() {
    let changes = crate::vcs::Changes::against("一\r\n二\r\n三\r\n", "一\n二\n三\n", 3)
        .expect("git diff --no-index");
    assert!(changes.is_empty(), "{changes:?}");
}

/// **`{count}%` under an operator is exclusive, to the column wanted**
/// (each case measured against nvim 0.12 on indented lines): from the indent
/// it takes the lines short of the far one and lands on the first non-blank;
/// past the indent it is charwise; onto its own line `c` still enters Insert.
#[test]
fn vims_count_percent_under_an_operator_is_exclusive() {
    let ten: String = (1..=10).map(|n| format!("  line {n} text\n")).collect();
    let run = |keys: &str| {
        let mut ed = typed_vim(&ten);
        press(&mut ed, keys);
        ed
    };
    let first = |ed: &Editor| {
        ed.current_buffer()
            .text()
            .lines()
            .next()
            .unwrap_or("")
            .to_string()
    };
    let ed = run("0d50%x");
    assert_eq!(
        first(&ed),
        "  ine 5 text",
        "lines 1 to 4, then the first non-blank"
    );
    let ed = run("0llllllld50%x");
    assert_eq!(
        first(&ed),
        "  line  text",
        "charwise: `  line ` and line 5's `5 text`, the cursor on the `5`"
    );
    assert_eq!(ed.current_buffer().text().lines().count(), 6);
    let mut ed = run("4j0llc50%X");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text().lines().nth(4),
        Some("  Xline 5 text"),
        "an empty change still types"
    );
    let ed = run("G0lllllld50%x");
    assert_eq!(
        ed.current_buffer().text().lines().nth(4),
        Some("  line10 text"),
        "upward, charwise"
    );
}

/// **vim's charwise Visual reaches the line break** (measured against
/// nvim): `v$` and `l` stand on it, `d` joins the next line, a copy that ends
/// in a break pastes inside the line, and the file's last break is never
/// deleted.
#[test]
fn vims_visual_dollar_takes_the_line_break() {
    let text = |ed: &Editor| ed.current_buffer().text();
    let mut ed = typed_vim("abcdef\nxyz\n");
    press(&mut ed, "llv$d");
    assert_eq!(text(&ed), "abxyz\n", "v$d joins");
    let mut ed = typed_vim("abcdef\nxyz\n");
    press(&mut ed, "llllvlld");
    assert_eq!(text(&ed), "abcdxyz\n", "l reaches the break");
    let mut ed = typed_vim("abcdef\nxyz\n");
    press(&mut ed, "llv$y");
    press(&mut ed, "j$p");
    assert_eq!(
        text(&ed),
        "abcdef\nxyzcdef\n\n",
        "a charwise copy pastes in the line"
    );
    let mut ed = typed_vim("abcdef\nxyz\n");
    press(&mut ed, "Vyjp");
    assert_eq!(text(&ed), "abcdef\nxyz\nabcdef\n", "V still copies lines");
    let mut ed = typed_vim("abcdef\nxyz\n");
    press(&mut ed, "jlv$d");
    assert_eq!(text(&ed), "abcdef\nx\n", "the last break stays");
    // …and is not yanked (nvim gives `abcdefyz\nxyz\n`).
    let mut ed = typed_vim("abcdef\nxyz\n");
    press(&mut ed, "jlv$ygg$p");
    assert_eq!(text(&ed), "abcdefyz\nxyz\n", "the last break is not copied");
    // Normal mode's `$` and `l` still stop on the last character.
    let mut ed = typed_vim("abcdef\nxyz\n");
    press(&mut ed, "$x");
    assert_eq!(text(&ed), "abcde\nxyz\n");
}

/// **併一個空行不留下行尾空格**（拿 nvim 比出來的）。
///
/// 除了「行尾本來就有的空白」（#326），還有「空白從下一行來」這一種：空行在接縫
/// 那一支裏露面的樣子是一個換行符，既不全角也不是空白，不許掉進「補一個空格」。
#[test]
fn joining_an_empty_line_leaves_no_trailing_space() {
    let mut ed = typed("first\n\nsecond\n");
    press(&mut ed, "gg");
    press(&mut ed, "J");
    assert_eq!(
        ed.current_buffer().text(),
        "first\nsecond\n",
        "行尾不許多一個空格"
    );

    // 旁邊那幾種照舊：拉丁詞之間要空格，漢字之間不要。
    let mut ed = typed("first\nsecond\n");
    press(&mut ed, "gg");
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "first second\n");
    let mut ed = typed("第一句。\n第二句。\n");
    press(&mut ed, "gg");
    press(&mut ed, "J");
    assert_eq!(
        ed.current_buffer().text(),
        "第一句。第二句。\n",
        "漢字之間不補空格"
    );
}

/// **vim 的 `gJ` 併行而不補空格**（`:h gJ`）。
#[test]
fn vim_g_join_adds_nothing_at_the_seam() {
    // 裸 `J` 在兩個拉丁詞之間補一個空格，`gJ` 不補。
    let mut ed = typed_vim("alpha\nbeta\n");
    press(&mut ed, "ggJ");
    assert_eq!(ed.current_buffer().text(), "alpha beta\n", "J 補一個空格");
    let mut ed = typed_vim("alpha\nbeta\n");
    press(&mut ed, "gg");
    press(&mut ed, "gJ");
    assert_eq!(ed.current_buffer().text(), "alphabeta\n", "gJ 什麼都不補");

    // 下一行的縮進也不吞——「什麼都別算」是這個鍵的全部意義。
    let mut ed = typed_vim("甲\n    乙\n");
    press(&mut ed, "gg");
    press(&mut ed, "gJ");
    assert_eq!(ed.current_buffer().text(), "甲    乙\n", "縮進原樣留着");

    // 漢字之間裸 `J` 本來就不補，所以兩個鍵在這裏答得一樣。
    let mut ed = typed_vim("甲\n乙\n");
    press(&mut ed, "gg");
    press(&mut ed, "gJ");
    assert_eq!(ed.current_buffer().text(), "甲乙\n");

    // 最後一行上按下去什麼都不做。
    let mut ed = typed_vim("甲\n");
    press(&mut ed, "gg");
    press(&mut ed, "gJ");
    assert_eq!(ed.current_buffer().text(), "甲\n", "没有下一行");
}

/// **`A-J` 併行，並且選中補出來的那一格**（helix 的 `join_selections_space`）。
#[test]
fn alt_j_leaves_the_seam_selected() {
    // 拉丁詞之間補一個空格——選中的就是那一格。
    let mut ed = typed("alpha\nbeta\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Alt('J'));
    assert_eq!(ed.current_buffer().text(), "alpha beta\n");
    let (from, to) = ed.selection();
    assert_eq!(
        ed.current_buffer().rope().slice(from..to).to_string(),
        " ",
        "選中的正是補出來的那一格"
    );

    // 漢字之間不補，所以没有接縫可選，收成一點。
    let mut ed = typed("甲\n乙\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Alt('J'));
    assert_eq!(ed.current_buffer().text(), "甲乙\n");
    let (from, to) = ed.selection();
    assert!(to - from <= 1, "没有接縫就不留選區");

    // 裸 `J` 不選接縫——兩個鍵的分別只在這一件事上。
    let mut ed = typed("alpha\nbeta\n");
    press(&mut ed, "ggJ");
    let (from, to) = ed.selection();
    assert!(to - from <= 1, "J 收成一點");
}

/// **vim 的 `x` 不吃換行符**（`:h x`「does not delete a line break」）。
///
/// 不守的話按住 `x` 會走過整篇稿子：一行的字用完了，helix 那一格寬的光標罩着的就是
/// 換行符，第六下把兩行併了，第七下開始啃下一段，而**屏幕上一處都不停**。`D` 在那
/// 一端拼成 `d$`，空行上那一段寬是零而 `apply` 要多吃一個字素，同一個洞。
///
/// 每一格都和 nvim 對過。helix 那一邊**不許跟着改**：那裏 `gldd` 本來就是刪末字再
/// 併行，拿真 helix 逐格對過。
#[test]
fn vim_x_and_d_stop_at_the_line_break() {
    let after = |keys: &str| -> String {
        let mut ed = typed_vim("abcde\nsecond\n");
        press(&mut ed, keys);
        ed.current_buffer().rope().to_string()
    };
    // 一行五個字，第六下什麽都不做。
    assert_eq!(after("x"), "bcde\nsecond\n");
    assert_eq!(after("6x"), "\nsecond\n", "`6x`：五個字刪完就停");
    assert_eq!(after("20x"), "\nsecond\n");
    assert_eq!(after("xxxxxx"), "\nsecond\n", "按住不放也停");
    // `D` 拼成 `d$`，空行上同樣不做。
    assert_eq!(after("DD"), "\nsecond\n");
    assert_eq!(after("D."), "\nsecond\n");
    assert_eq!(after("Dx"), "\nsecond\n");
    // 整行那一路照舊：`dd` 連換行一起拿走，那是 vim 的規矩。
    assert_eq!(after("dd"), "second\n", "`dd` 是整行的");
    assert_eq!(after("2dd"), "", "兩行都走");
    // 非空行的末字上照舊刪得掉那個字。
    assert_eq!(after("$x"), "abcd\nsecond\n");
    assert_eq!(after("dl"), "bcde\nsecond\n");
}

/// **vim's `gq` fills lines, and in visual mode `gq` and `gU` take the
/// selection** (nvim with `tw=12` was asked the same cases in
/// `reflow::tests`). Visual `gU` does not wait for a motion with a selection
/// already there, which would let the next key go having done nothing.
#[test]
fn gq_fills_lines_and_visual_g_operators_take_the_selection() {
    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        ed.goto_line(1);
        ed
    };
    let long = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen\nseventeen\n\nnext\n";
    let mut ed = vim(long);
    press(&mut ed, "gqip");
    assert_eq!(
        ed.current_buffer().text(),
        "one two three four five six seven eight nine ten eleven twelve thirteen\nfourteen fifteen sixteen seventeen\n\nnext\n",
        "nvim's answer, at its width of 79"
    );
    assert_eq!(
        ed.cursor_line(),
        1,
        "on the last line written, as vim leaves it"
    );

    let mut ed = vim("ab\ncd\nef\n");
    press(&mut ed, "Vjgq");
    assert_eq!(ed.current_buffer().text(), "ab cd\nef\n");

    let mut ed = vim("abc def\n");
    press(&mut ed, "vlgU");
    assert_eq!(ed.current_buffer().text(), "ABc def\n");
}

/// **helix's `:reflow`** refills the selection, as helix's does (measured
/// with `scripts/oracle/hx_keys.py`, `x` then `:reflow 20`).
#[test]
fn reflow_refills_the_selection() {
    let mut ed = typed("one two three four five six seven eight nine ten\neleven twelve\n");
    ed.goto_line(1);
    press(&mut ed, "x");
    ed.execute(":reflow 20").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "one two three four\nfive six seven eight\nnine ten\neleven twelve\n"
    );
}

/// **vim's forced motions** (`:h o_v`, `:h o_V`), every row measured in
/// nvim 0.12 `--clean`: `v` makes a linewise motion charwise and exclusive
/// and turns inclusive and exclusive about, `V` makes a charwise motion
/// linewise; a count goes on either side, every operator takes it, and the
/// column-1 rules of an exclusive motion still hold.
#[test]
fn vims_forced_motions_change_what_an_operator_takes() {
    let text = "foo bar baz\nqux quux\nend\n";
    let run = |keys: &str| {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        (
            ed.current_buffer().text(),
            vim_at(&ed),
            ed.register_text(None),
        )
    };
    assert_eq!(
        run("dvw"),
        ("ar baz\nqux quux\nend\n".into(), (1, 1), "foo b".into())
    );
    assert_eq!(
        run("dve"),
        ("o bar baz\nqux quux\nend\n".into(), (1, 1), "fo".into())
    );
    assert_eq!(
        run("ldvj"),
        ("fux quux\nend\n".into(), (1, 2), "oo bar baz\nq".into())
    );
    assert_eq!(
        run("jldvk"),
        ("fux quux\nend\n".into(), (1, 2), "oo bar baz\nq".into())
    );
    assert_eq!(
        run("dVw"),
        ("qux quux\nend\n".into(), (1, 1), "foo bar baz\n".into())
    );
    assert_eq!(run("dv$").0, "z\nqux quux\nend\n");
    assert_eq!(run("wdvh").0, "fooar baz\nqux quux\nend\n");
    assert_eq!(run("wdvb").0, "ar baz\nqux quux\nend\n");
    assert_eq!(run("dv2w").0, "az\nqux quux\nend\n");
    assert_eq!(run("2dvw").0, "az\nqux quux\nend\n");
    assert_eq!(run("cvwX⎋").0, "Xo bar baz\nqux quux\nend\n");
    assert_eq!(run("lyvj"), (text.into(), (1, 2), "oo bar baz\nq".into()));
    assert_eq!(run("wdVe").0, "qux quux\nend\n");
    assert_eq!(run("wdvl").0, "foo r baz\nqux quux\nend\n");
    assert_eq!(run("wdvfz").0, "foo z\nqux quux\nend\n");
    assert_eq!(run("wdvtz").0, "foo az\nqux quux\nend\n");
    assert_eq!(
        run("jdvgg").0,
        "qux quux\nend\n",
        "an exclusive end in column 1 still makes lines"
    );
    assert_eq!(
        run("ldvjp").0,
        "fuoo bar baz\nqx quux\nend\n",
        "what it took is charwise"
    );
}

/// **`R` 之後選區正好是換上去的那一段**。
///
/// helix 鍵位下按 `R`，選中的字換成寄存器裏的那一段，選區不往後**延伸**到下一個
/// 字。看不見顏色的地方怎麼驗選區：**按 `d` 看刪掉了什麼**——這個倉的兩個神諭用的
/// 也是這一招。
#[test]
fn what_r_puts_in_is_what_is_selected_afterwards() {
    let after = |keys: &str| -> String {
        let mut ed = typed("abcde");
        ed.execute("goto 1").unwrap();
        for key in keys.chars() {
            ed.on_key(Key::Char(key));
        }
        ed.current_buffer().rope().to_string()
    };
    // `y` 取走 `a`，`ll` 站到 `c` 上，`R` 把 `c` 換成 `a`。
    assert_eq!(after("yllR"), "abade");
    // 再按 `d`：選區只有剛換上去的那一個字，所以只刪它——不是 `abe`，後面那個 `d`
    // 不被一起帶走。
    assert_eq!(after("yllRd"), "abde");
}

/// 同一條在行尾最難看：多出來的那一格是換行符，於是兩行被接成一行。
#[test]
fn r_at_the_end_of_a_line_does_not_swallow_the_line_ending() {
    let mut ed = typed("abcde\nfghij");
    ed.execute("goto 1").unwrap();
    for key in "yllllRd".chars() {
        ed.on_key(Key::Char(key));
    }
    // 不是 `abcdfghij`：兩行没接成一行。
    assert_eq!(ed.current_buffer().rope().to_string(), "abcd\nfghij");
}

/// **`s` 是一筆，不是「剪掉 ＋ 插入」兩筆**。
///
/// `2s` 替換輸入，重做是一步，不是先刪再插兩步——vim 下 `2s` 和 `cw` 一樣只有一步
/// 替換動作。vim 自己說 `s` 是 `cl` 的同義詞（`:h s`）。
#[test]
fn vim_s_is_one_change_like_cw() {
    let after = |keys: &str, esc: bool| -> String {
        let mut ed = typed("abcdef\n");
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, keys);
        if esc {
            ed.on_key(Key::Esc);
            press(&mut ed, "u");
        }
        ed.current_buffer().text()
    };
    assert_eq!(after("gg2sXY", false), "XYcdef\n", "`2s` 換掉兩個字");
    assert_eq!(after("gg2sXY", true), "abcdef\n", "一次 `u` 就回去了");
    assert_eq!(after("ggcwXY", true), "abcdef\n", "`cw` 本來就是一筆");
}

/// **vim's `C-v`, measured against vim 9.1**: `I` skips a short line and `A`
/// pads one, `$A` writes at line ends, the typed text is copied on `Esc`, `c`
/// is one undo, `r` covers a wide character's two cells, a block taken is
/// pasted as one, and `.` repeats from the cursor.
#[test]
fn vims_block_mode_writes_on_every_line_as_vim_does() {
    let run = |text: &str, keys: &[Key]| -> String {
        let mut ed = typed(text);
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        press(&mut ed, "gg");
        for &key in keys {
            ed.on_key(key);
        }
        ed.current_buffer().text()
    };
    let k = |s: &str| -> Vec<Key> {
        let mut out = Vec::new();
        for c in s.chars() {
            out.push(match c {
                '^' => Key::Ctrl('v'),
                '\u{1b}' => Key::Esc,
                '\n' => Key::Enter,
                c => Key::Char(c),
            });
        }
        out
    };
    assert_eq!(run("abc\na\nabc\n", &k("l^jjIX\u{1b}")), "aXbc\naX\naXbc\n");
    assert_eq!(
        run("abc\na\nabcde\n", &k("l^jjAX\u{1b}")),
        "abXc\na X\nabXcde\n"
    );
    assert_eq!(
        run("abc\na\nabcde\n", &k("^jj$AX\u{1b}")),
        "abcX\naX\nabcdeX\n"
    );
    assert_eq!(run("abc\nabc\nabc\n", &k("l^jjd")), "ac\nac\nac\n");
    assert_eq!(
        run("abc\nabc\nabc\n", &k("l^jjcX\u{1b}u")),
        "abc\nabc\nabc\n"
    );
    assert_eq!(run("漢字ab\n漢字ab\n", &k("^jrX")), "XX字ab\nXX字ab\n");
    assert_eq!(run("abc\nabc\n", &k("l^jlyP")), "abcbc\nabcbc\n");
    assert_eq!(
        run("abc\nabc\nabc\n", &k("^jjIX\u{1b}j.")),
        "Xabc\nXXabc\nXXabc\n"
    );
    // A typed line break is not copied.
    assert_eq!(run("abc\nabc\n", &k("^jIX\nY\u{1b}")), "X\nYabc\nabc\n");
}

/// **Block mode counts a tab to its stop and a combining mark as nothing**,
/// and a block pasted past the file's end lands one piece per line, as vim's
/// does.
#[test]
fn block_mode_measures_tabs_and_marks_and_pastes_past_the_end() {
    use yumete_cjk::KeyPreset;
    let text = |ed: &Editor| ed.current_buffer().text().to_string();
    let mut ed = typed("\tab\nxxxxxxxxab\n");
    ed.set_key_preset(KeyPreset::Vim);
    press(&mut ed, "ggl");
    ed.on_key(Key::Ctrl('v'));
    press(&mut ed, "jd");
    assert_eq!(text(&ed), "\tb\nxxxxxxxxb\n", "the tab is eight columns");

    let mut ed = typed("e\u{301}xy\nabc\n");
    ed.set_key_preset(KeyPreset::Vim);
    press(&mut ed, "gg");
    ed.on_key(Key::Ctrl('v'));
    press(&mut ed, "jd");
    assert_eq!(text(&ed), "xy\nbc\n", "the accent goes with its letter");

    let mut ed = typed("ab\ncd\nef\n");
    ed.set_key_preset(KeyPreset::Vim);
    press(&mut ed, "gg");
    ed.on_key(Key::Ctrl('v'));
    press(&mut ed, "jjlyGp");
    assert_eq!(
        text(&ed),
        "ab\ncd\neabf\n cd\n ef\n",
        "one piece per line, as vim"
    );

    // A wide character the block cuts in half leaves a space for the half
    // outside it (nvim 0.12.5).
    let cut = |keys: &str| {
        let mut ed = typed("xyzw\na漢bc\n");
        ed.set_key_preset(KeyPreset::Vim);
        press(&mut ed, "ggll");
        ed.on_key(Key::Ctrl('v'));
        press(&mut ed, keys);
        text(&ed)
    };
    assert_eq!(cut("jld"), "xy\na c\n");
    assert_eq!(cut("jlld"), "xy\na \n");

    // A yank takes the cut part as spaces, and `c` pads as `d` does, then
    // types at the block's left edge (nvim 0.12.5, every row).
    let block = |start: &str, keys: &str, then: &str| {
        let mut ed = typed(start);
        ed.set_key_preset(KeyPreset::Vim);
        press(&mut ed, "gg");
        press(&mut ed, &keys[..keys.find('|').unwrap()]);
        ed.on_key(Key::Ctrl('v'));
        press(&mut ed, &keys[keys.find('|').unwrap() + 1..]);
        press(&mut ed, then);
        match then {
            "c" => press(&mut ed, "XY"),
            "d" => return text(&ed),
            // Put what was yanked on a line of its own at the end.
            _ => press(&mut ed, "Go"),
        }
        ed.on_key(Key::Esc);
        if then == "y" {
            press(&mut ed, "P");
        }
        text(&ed)
    };
    // The column survives a line too short for it, as vim's `curswant`.
    assert_eq!(
        block("abcdef\nab\nabcdef\n", "4l|jj", "d"),
        "abcdf\nab\nabcdf\n"
    );
    let wide = "abcd\na中b\nabcd\n";
    let tabbed = "abcdefghij\nab\tc\nabcdefghij\n";
    for (start, keys, yanked, changed) in [
        (wide, "|ljj", ["ab", "a ", "ab"], "XYcd\nXY b\nXYcd\n"),
        (wide, "2l|ljj", ["cd", " b", "cd"], "abXY\na XY\nabXY\n"),
        (
            tabbed,
            "3l|ljj",
            ["de", "  ", "de"],
            "abcXYfghij\nab XY   c\nabcXYfghij\n",
        ),
        (
            tabbed,
            "|lllljj",
            ["abcde", "ab   ", "abcde"],
            "XYfghij\nXY   c\nXYfghij\n",
        ),
    ] {
        let want = format!("{start}{}\n{}\n{}\n", yanked[0], yanked[1], yanked[2]);
        assert_eq!(block(start, keys, "y"), want, "y {keys}");
        assert_eq!(block(start, keys, "c"), changed, "c {keys}");
    }
}

/// `ß` keeps its shape when the case typed is followed (vim's 'infercase').
#[test]
fn eszett_survives_the_case_typed() {
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    let mut ed = typed("Straßenbahn fährt\n");
    ed.set_word_completion(4);
    press(&mut ed, "Go");
    press(&mut ed, "STRA");
    assert_eq!(labels(&ed), ["STRAßENBAHN"]);
}

/// **`r` and `~` with counts, and `r<Enter>`**, each measured against nvim
/// (vim keymap) and helix 25.07.1 (helix keymap).
#[test]
fn replace_and_switch_case_take_counts_and_enter() {
    for (text, keys, want) in [
        ("foo bar\n", "3rX", "XXX bar\n"),
        ("中文abc测试\n", "3rX", "XXXbc测试\n"),
        ("foo bar baz\n", "$5rX", "foo bar baz\n"),
        ("foo bar\n", "3~", "FOO bar\n"),
    ] {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().rope().to_string(),
            want,
            "vim {keys} on {text:?}"
        );
    }
    let mut ed = typed_vim("foo bar baz\n");
    press(&mut ed, "wr");
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "foo \nar baz\n",
        "vim r<Enter>"
    );

    let mut ed = typed("foo bar baz\n");
    press(&mut ed, "ggwr");
    ed.on_key(Key::Enter);
    press(&mut ed, "iZ");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "Z\n\n\n\nbar baz\n",
        "helix r<Enter>"
    );
    let mut ed = typed("foo bar baz\n");
    press(&mut ed, "ggwy3piZ");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "foo Zfoo foo foo bar baz\n",
        "helix 3p"
    );
}

/// **Visual `J`, `r`, `>` end Visual mode, and `>>` keeps the column**,
/// measured against nvim with `set et sw=4`.
#[test]
fn vim_visual_line_operators_return_to_normal() {
    for (text, keys, want) in [
        ("a\nb\nc\n", "vjJiZ", "aZ b\nc\n"),
        ("foo bar\n", "wvlr-iZ", "foo Z--r\n"),
        ("a\nb\n", "Vj>iZ", "Z    a\n    b\n"),
        ("a\nb\n", ">>iZ", "Z    a\nb\n"),
    ] {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().rope().to_string(),
            want,
            "{keys} on {text:?}"
        );
    }
}

/// **`r` over a grapheme of several code points**: the selection is measured
/// on the new text, or the end of the file panics.
#[test]
fn replacing_a_long_grapheme_measures_what_was_written() {
    let mut ed = typed("e\u{301}");
    press(&mut ed, "ggrG");
    assert_eq!(ed.current_buffer().rope().to_string(), "G");
    let mut ed =
        typed("x \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466} abcdefgh\nmore\n");
    press(&mut ed, "ggllrGd");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "x  abcdefgh\nmore\n"
    );
}

/// **`gUgU` and friends are the line, as `gUU` is** (nvim).
#[test]
fn doubled_g_operators_spelled_with_their_g_take_the_line() {
    let mut ed = typed_vim("foo bar\nbaz\n");
    press(&mut ed, "gUgUjgugu");
    assert_eq!(ed.current_buffer().rope().to_string(), "FOO BAR\nbaz\n");
    let mut ed = typed_vim("Foo\n");
    press(&mut ed, "g~g~");
    assert_eq!(ed.current_buffer().rope().to_string(), "fOO\n");
}

/// **`A-J` joins every line a selection spans** (helix).
#[test]
fn alt_j_joins_every_line_of_the_selection() {
    let mut ed = typed("foo bar baz\nqux quux\nend\n");
    press(&mut ed, "%");
    ed.on_key(Key::Alt('J'));
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "foo bar baz qux quux end\n"
    );
}

/// **Visual `gJ` returns to Normal, and `;` repeats a find made under an
/// operator** (nvim).
#[test]
fn vim_visual_gj_and_finds_under_operators() {
    let mut ed = typed_vim("a\nb\nc\n");
    press(&mut ed, "vjgJiZ");
    assert_eq!(ed.current_buffer().rope().to_string(), "aZb\nc\n");
    let mut ed = typed_vim("banana bandana\n");
    press(&mut ed, "dfa;.");
    assert_eq!(ed.current_buffer().rope().to_string(), "n bandana\n");
}

/// `:hard-wrap`: the selection, or the unit under the cursor, re-filled
/// without changing what the Markdown means; bare asks the setting; `0`
/// joins.
#[test]
fn hard_wrap_takes_the_selection_or_the_unit_and_keeps_the_meaning() {
    let dir = tmp().join(format!("yumete-hard-wrap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let md = dir.join("a.md");
    std::fs::write(&md, "# Title\n\njumps  \nover the lazy dog and keeps going on\n\n- item with words to wrap\n  more\n\n```\ncode is long enough to wrap\n```\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&md).unwrap();

    // Bare, nothing set: a sentence, no change.
    ed.goto_line(4);
    ed.execute(":hard-wrap").unwrap();
    assert_eq!(ed.status(), say!("hard-wrap.unset"));
    assert!(ed
        .current_buffer()
        .text()
        .contains("over the lazy dog and keeps going on\n"));

    // The unit under the cursor: the paragraph, hard break kept.
    ed.execute(":hard-wrap 20").unwrap();
    let text = ed.current_buffer().text();
    assert!(
        text.contains("jumps  \nover the lazy dog\nand keeps going on\n\n- item"),
        "{text}"
    );
    assert_eq!(ed.status(), say!("hard-wrap.done", 2, 3, 20));
    // One undo step.
    ed.on_key(Key::Char('u'));
    assert!(ed
        .current_buffer()
        .text()
        .contains("over the lazy dog and keeps going on\n"));

    // On a heading: nothing to do, said so.
    ed.goto_line(1);
    ed.execute(":hard-wrap 20").unwrap();
    assert_eq!(ed.status(), say!("hard-wrap.nothing"));

    // The whole file selected: the fence is untouched, the item hangs.
    press(&mut ed, "%");
    ed.execute(":hard-wrap 20").unwrap();
    let text = ed.current_buffer().text();
    assert!(
        text.contains("- item with words to\n  wrap more\n"),
        "{text}"
    );
    assert!(
        text.contains("```\ncode is long enough to wrap\n```"),
        "{text}"
    );

    // `0` joins each unit; the setting makes bare work.
    ed.set_hard_wrap(0);
    ed.goto_line(7);
    ed.execute(":hard-wrap 0").unwrap();
    assert!(
        ed.current_buffer()
            .text()
            .contains("- item with words to wrap more\n"),
        "{}",
        ed.current_buffer().text()
    );
    ed.set_hard_wrap(12);
    ed.execute(":hard-wrap").unwrap();
    assert!(
        ed.current_buffer()
            .text()
            .contains("- item with\n  words to\n  wrap more\n"),
        "{}",
        ed.current_buffer().text()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **vim's linewise operators keep the column** (nvim's 'nostartofline'):
/// `d` leaves the cursor on the line after what it took, `y`, `gU`, `>` and
/// `zf` on the first line taken, all at the column the cursor wants; `gUU`
/// goes to the line's start. A count on `G` or `gg` after an operator, or
/// before it, names the line.
#[test]
fn vims_linewise_operators_keep_the_column() {
    let text: String = (1..=100)
        .map(|n| match n % 7 {
            0 => "ab\n".to_string(),
            _ => format!(
                "{}line number {n} here\n",
                if n % 3 == 0 { "    " } else { "" }
            ),
        })
        .collect();
    let at = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.sel.head());
        (line + 1, ed.sel.head() - rope.line_to_char(line) + 1)
    };
    for (keys, want, lines) in [
        ("20G8ldj", (20, 9), 99),
        ("20G8ldk", (19, 2), 99),
        ("20G8ldd", (20, 2), 100),
        ("20G8l3dd", (20, 9), 98),
        ("20G8ldG", (19, 9), 20),
        ("20G8ldgg", (1, 2), 81),
        ("20G8ld25G", (20, 9), 95),
        ("20G8ld15G", (15, 2), 95),
        ("20G8l5dG", (5, 2), 85),
        ("20G8ld5gg", (5, 2), 85),
        ("20G8l2d5G", (10, 2), 90),
        ("20G8lyk", (19, 9), 101),
        ("20G$yk", (19, 19), 101),
        ("20G8ly5G", (5, 9), 101),
        ("20G8lgUj", (20, 9), 101),
        ("20G14lgUU", (20, 1), 101),
        ("20G14l>k", (19, 15), 101),
        ("20G14lzfk", (19, 15), 101),
    ] {
        let mut ed = typed_vim(&text);
        press(&mut ed, keys);
        assert_eq!(at(&ed), want, "nvim: {keys}");
        assert_eq!(
            ed.current_buffer().rope().len_lines(),
            lines,
            "{keys}: the lines taken"
        );
    }
}

/// **A block's corner may stand just past a short line's end**, as vim's
/// Visual cursor may: `C-v j l` over `abc` and `d` is two columns wide, the
/// columns coming from the cursor's, not from the short line's last
/// character. Every row measured in nvim 0.12 `--clean`.
#[test]
fn a_vim_block_reaches_past_a_short_line_as_nvim_does() {
    for (text, keys, want, at) in [
        ("abc\nd\n", "ᵛjld", "c\n\n", (1, 1)),
        ("abc\nd\n", "ᵛjly$p", "abcab\nd  d\n", (1, 4)),
        ("abc\nd\n", "ᵛjlAZ⎋", "abZc\nd Z\n", (1, 1)),
        ("abc\nd\n", "ᵛjlcZ⎋", "Zc\nZ\n", (1, 1)),
        ("abc\nd\n", "ᵛjlkd", "c\nd\n", (1, 1)),
        ("abc\nd\n", "ᵛjllld", "c\n\n", (1, 1)),
        ("abc\nd\n", "ᵛjlhd", "bc\n\n", (1, 1)),
        ("abc\nd\n", "ᵛjlrZ", "ZZc\nZ\n", (1, 1)),
        ("abc\nd\n", "ᵛjl⎋", "abc\nd\n", (2, 1)),
        ("abc\nd\nxyz\n", "ᵛjljd", "c\n\nz\n", (1, 1)),
        ("abcd\nd\nxyz\n", "lᵛjljd", "acd\nd\nxz\n", (1, 2)),
        ("d\nabc\n", "ᵛljd", "\nc\n", (1, 1)),
        ("a中文b\nd\n", "lᵛjld", "a文b\nd\n", (1, 2)),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert_eq!(ed.current_buffer().text(), want, "nvim: {keys} on {text:?}");
        assert_eq!(vim_at(&ed), at, "nvim: {keys} on {text:?}");
    }
}

/// **`gv` selects the last block again, and the `<` `>` marks are where the
/// last selection began and ended** (`:h gv`, `:h '<`, measured in nvim
/// 0.12): ordered as they stand in the text, so on a block they are its
/// two corners in that order; on whole lines `` `> `` is the last line's
/// last character. They are motions, with operators too.
#[test]
fn vim_reselects_a_block_and_goes_to_the_selection_marks() {
    let four = "one two three\nfour five\nsix seven eight nine\nten\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "ll^jjl\u{1b}Ggvd",
            "ontwo three\nfo five\nsiseven eight nine\nten\n",
            (1, 3),
        ),
        ("5l^jjhhh\u{1b}gg0`<", four, (1, 6)),
        ("5l^jjhhh\u{1b}gg0`>", four, (3, 3)),
        ("5l^jjhhh\u{1b}G$'<", four, (1, 1)),
        ("5l^jjhhh\u{1b}gg'>", four, (3, 1)),
        ("jjll^jkk\u{1b}gg0`<", four, (2, 3)),
        ("jjll^jkk\u{1b}gg0`>", four, (3, 3)),
        ("jll^j\u{1b}gg0d`>", "x seven eight nine\nten\n", (1, 1)),
        ("jll^j\u{1b}G$d`<", "one two three\nfon\n", (2, 3)),
        ("jll^j\u{1b}gg0d'>", "ten\n", (1, 1)),
        ("jllVj\u{1b}gg0`<", four, (2, 1)),
        ("jllVj\u{1b}gg0`>", four, (3, 20)),
        ("jllVj\u{1b}gg0d`>", "e\nten\n", (1, 1)),
        ("jllVj\u{1b}G$d`<", "one two three\nn\n", (2, 1)),
        ("jllvjl\u{1b}gg0d`>", " seven eight nine\nten\n", (1, 1)),
        ("jllvjl\u{1b}G$d`<", "one two three\nfon\n", (2, 3)),
        ("jllvjlo\u{1b}gg0`<", four, (2, 3)),
        ("jllvjlo\u{1b}gg0`>", four, (3, 4)),
        (
            "jllvjlo\u{1b}Ggvd",
            "one two three\nfoseven eight nine\nten\n",
            (2, 3),
        ),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(four, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
    let (ed, ..) = vim_block_run(four, "jllvjl\u{1b}gg0y`<");
    assert_eq!(ed.register, "one two three\nfo");
    let (ed, ..) = vim_block_run(four, "5l^jjhhh\u{1b}gg0y`>");
    assert_eq!(ed.register, "one two three\nfour five\nsi");
}

/// **`$` then `C-v` makes a block that runs to every line's end** (vim's
/// `curswant` of `MAXCOL`, measured in nvim 0.12): `d`, `y`, `A` and `gv`
/// act to each line's end. Its corner stands past the line's end, so `h`
/// steps back onto the last character, and `0` brings it home.
#[test]
fn a_vim_block_after_dollar_runs_to_every_line_end() {
    let text = "abc\nabcdef\nab\nabcdefgh\nxyz\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("$^jjd", "ab\nab\nab\nabcdefgh\nxyz\n", (1, 2)),
        (
            "$^jjjAX\u{1b}",
            "abcX\nabcdefX\nabX\nabcdefghX\nxyz\n",
            (1, 3),
        ),
        ("$^jy0P", "c   abc\ncdefabcdef\nab\nabcdefgh\nxyz\n", (1, 1)),
        ("$^jjhd", "a\nadef\na\nabcdefgh\nxyz\n", (1, 1)),
        ("$^jj0d", "\ndef\n\nabcdefgh\nxyz\n", (1, 1)),
        ("$^jj\u{1b}gvd", "ab\nab\nab\nabcdefgh\nxyz\n", (1, 2)),
        ("^jj$hd", "c\ncdef\n\nabcdefgh\nxyz\n", (1, 1)),
        ("j$^jj2hd", "abc\nabcde\nab\nabcdeh\nxyz\n", (2, 5)),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **`gv` and the `<` `>` marks move with the lines added or taken above
/// them**, as vim's marks do (`mark_adjust`, measured in nvim 0.12), for
/// `v`, `V` and `C-v`: the operator that ends the selection moves it too
/// (`Vjd` leaves it on the line after), lines joined carry it onto the
/// joined line, and `u` brings back the selection the change began with.
#[test]
fn a_vim_last_selection_moves_with_the_lines() {
    let text = "one two\nthree four\nfive six\nseven eight\nnine ten\nlast line\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "jjvjl\u{1b}ggOnew\u{1b}gvd",
            "new\none two\nthree four\nven eight\nnine ten\nlast line\n",
            (4, 1),
        ),
        (
            "jjVj\u{1b}ggOnew\u{1b}gvd",
            "new\none two\nthree four\nnine ten\nlast line\n",
            (4, 1),
        ),
        (
            "jjl^jl\u{1b}ggOnew\u{1b}gvd",
            "new\none two\nthree four\nfe six\nsen eight\nnine ten\nlast line\n",
            (4, 2),
        ),
        (
            "jjvjl\u{1b}ggddgvd",
            "three four\nven eight\nnine ten\nlast line\n",
            (2, 1),
        ),
        (
            "jjVj\u{1b}ggddgvd",
            "three four\nnine ten\nlast line\n",
            (2, 1),
        ),
        (
            "jjl^jl\u{1b}ggddgvd",
            "three four\nfe six\nsen eight\nnine ten\nlast line\n",
            (2, 2),
        ),
        (
            "jjvjl\u{1b}ggOnew\u{1b}`<x",
            "new\none two\nthree four\nive six\nseven eight\nnine ten\nlast line\n",
            (4, 1),
        ),
        (
            "jjvjl\u{1b}ggdd`>x",
            "three four\nfive six\nsven eight\nnine ten\nlast line\n",
            (3, 2),
        ),
        ("jjVjdgvd", "one two\nthree four\nlast line\n", (3, 1)),
        (
            "jjvjdgvd",
            "one two\nthree four\nven eight\nnine ten\nlast line\n",
            (3, 1),
        ),
        (
            "jjVjJgvd",
            "one two\nthree four\nnine ten\nlast line\n",
            (3, 1),
        ),
        (
            "jjVjcxx\u{1b}gvd",
            "one two\nthree four\nlast line\n",
            (3, 1),
        ),
        (
            "jjVjdugvd",
            "one two\nthree four\nnine ten\nlast line\n",
            (3, 1),
        ),
        (
            "jjvjl\u{1b}ggddugvd",
            "one two\nthree four\nven eight\nnine ten\nlast line\n",
            (3, 1),
        ),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **A linewise Visual `d`, `>` or `<` leaves the cursor in the column it
/// wanted** (nvim's 'nostartofline', measured with `sw=4 et`): the one on
/// the screen when `V` was pressed, a wide character counting two, `$`
/// the line's end, not the first column.
#[test]
fn a_vim_linewise_visual_operator_keeps_the_column() {
    let text = "alpha beta\nshort\n    indented line\n天地玄黄宇宙洪荒\n\nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("jjlllVkkd", "天地玄黄宇宙洪荒\n\nend\n", (1, 2)),
        (
            "jj$Vd",
            "alpha beta\nshort\n天地玄黄宇宙洪荒\n\nend\n",
            (3, 8),
        ),
        (
            "jjjjVjd",
            "alpha beta\nshort\n    indented line\n天地玄黄宇宙洪荒\n",
            (4, 1),
        ),
        (
            "5lvjVd",
            "    indented line\n天地玄黄宇宙洪荒\n\nend\n",
            (1, 6),
        ),
        (
            "jjjllV>",
            "alpha beta\nshort\n    indented line\n    天地玄黄宇宙洪荒\n\nend\n",
            (4, 5),
        ),
        (
            "jj$Vj>",
            "alpha beta\nshort\n        indented line\n    天地玄黄宇宙洪荒\n\nend\n",
            (3, 21),
        ),
        (
            "jjlllVkk>",
            "    alpha beta\n    short\n        indented line\n天地玄黄宇宙洪荒\n\nend\n",
            (1, 4),
        ),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **`C`, `cw`, `ciw` and `s` on an empty line open Insert there** and
/// leave the next line alone; `cw` changes the empty line as `cc` does,
/// the others take nothing. `.` repeats each (measured against nvim).
#[test]
fn a_change_on_an_empty_line_writes_there() {
    let run = |keys: &str| {
        let mut ed = typed_vim("first\n\nnext word here\nlast\n");
        keyed(&mut ed, keys);
        ed.current_buffer().text()
    };
    for change in ["C", "cw", "cW", "ciw", "s", "3s", "cl"] {
        assert_eq!(
            run(&format!("j{change}X⎋")),
            "first\nX\nnext word here\nlast\n",
            "{change}"
        );
    }
    assert_eq!(run("jCX⎋j."), "first\nX\nX\nlast\n");
    assert_eq!(run("jcwX⎋j."), "first\nX\nX word here\nlast\n");
    assert_eq!(run("jciwX⎋j."), "first\nX\nX word here\nlast\n");
    assert_eq!(run("jsX⎋j."), "first\nX\nXext word here\nlast\n");
    // `cw` takes the empty line into the register, as `cc` does; `C` and
    // `s` take nothing.
    assert_eq!(run("jcw⎋Gp"), "first\n\nnext word here\nlast\n\n");
    assert_eq!(run("jC⎋Gp"), "first\n\nnext word here\nlast\n");
    assert_eq!(run("j2cwX⎋"), "first\nXword here\nlast\n");
}

/// **A doubled operator with a count fails on the last line** (vim's
/// `cursor_down`, measured in nvim): `2dd`, `2yy`, `2cc` and `2gUU` there
/// do nothing, where `5dd` two lines from the end takes those two.
#[test]
fn a_counted_line_operator_on_the_last_line_does_nothing() {
    let text = "天地玄黄\nsea and sky\nlast words\n";
    for keys in ["G2dd", "G2yyP", "G2ccX⎋", "G2gUU", "G3dd"] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (text, (3, 1)),
            "{keys}"
        );
    }
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "j5dd");
    assert_eq!(ed.current_buffer().text(), "天地玄黄\n");
}

/// **A backward exclusive motion from column 1 goes linewise when it lands
/// in an indent** (`:h exclusive-linewise`, measured in nvim): `d{` from a
/// paragraph's first column, `db` and `dB` onto a line's only word take
/// whole lines and leave the cursor where the writing begins; landing
/// mid-line, the end stops on the line above's last character.
#[test]
fn a_backward_exclusive_motion_from_column_one_takes_whole_lines() {
    let text = "wind\n玄黄 宇宙\n\n  sun moon\nstars\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("jdb", "玄黄 宇宙\n\n  sun moon\nstars\n", (1, 1)),
        ("jdB", "玄黄 宇宙\n\n  sun moon\nstars\n", (1, 1)),
        ("jjjd{", "wind\n玄黄 宇宙\n  sun moon\nstars\n", (3, 3)),
        ("Gd{", "wind\n玄黄 宇宙\nstars\n", (3, 1)),
        ("Gdb", "wind\n玄黄 宇宙\n\n  sun \nstars\n", (4, 6)),
        (
            "Gy{P",
            "wind\n玄黄 宇宙\n\n  sun moon\n\n  sun moon\nstars\n",
            (3, 1),
        ),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **The count before a `g` operator goes with it** (measured in nvim):
/// `2gUU` and `2g~~` take two lines, `2gUw` two words, and `2gUU` on the
/// last line does nothing, as `2dd` there does.
#[test]
fn a_count_before_a_g_operator_counts() {
    let text = "sun moon star\nsea sky\nend\n";
    let cases: &[(&str, &str)] = &[
        ("2gUU", "SUN MOON STAR\nSEA SKY\nend\n"),
        ("2g~~", "SUN MOON STAR\nSEA SKY\nend\n"),
        ("2gUgU", "SUN MOON STAR\nSEA SKY\nend\n"),
        ("2gUw", "SUN MOON star\nsea sky\nend\n"),
        ("G2gUU", text),
    ];
    for &(keys, want) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
    }
}

/// **vim's `g` takes no count after it** (measured in nvim): `g2` is no
/// command and is dropped, and the keys after it start afresh, so `g2UU`
/// changes nothing, `g2~~` switches two characters and `g2dd` deletes one
/// line.
#[test]
fn a_digit_after_vims_g_drops_the_g() {
    let text = "sun moon star\nsea sky\nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("g2UU", text, (1, 1)),
        ("g2~~", "SUn moon star\nsea sky\nend\n", (1, 3)),
        ("2g2UU", text, (1, 1)),
        ("g2gUU", "SUN MOON STAR\nsea sky\nend\n", (1, 1)),
        ("g2dd", "sea sky\nend\n", (1, 1)),
        ("g2j", text, (2, 1)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **vim's Esc after `V` and `j` or `k` leaves the cursor in the column
/// on the screen they kept** (measured in nvim), over wide characters and
/// tabs; and `j` under `V` on the last line does not reach past it.
#[test]
fn esc_after_a_linewise_visual_keeps_the_screen_column() {
    let text = "天地玄黄\nab\n宇宙洪荒x\n\tabcdefgh\nlast line\n";
    let cases: &[(&str, (usize, usize))] = &[
        ("0llVjjj⎋", (4, 1)),
        ("03GllVj⎋", (4, 1)),
        ("04GwlVk⎋", (3, 5)),
        ("0llVjjj⎋j", (5, 8)),
        ("0llVjj⎋", (3, 3)),
        ("0GVj⎋", (5, 1)),
        ("0GV5j⎋", (5, 1)),
    ];
    for &(keys, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "0GkVjjd");
    assert_eq!(ed.current_buffer().text(), "天地玄黄\nab\n宇宙洪荒x\n");
}

/// **After a linewise delete the column the cursor wants is where it
/// lands** (measured in nvim): onto a tab-indented line that is the tab's
/// end, so `.` or `j` next goes under it; onto a short line, its last
/// character, not the column the cursor had before.
#[test]
fn a_linewise_delete_wants_the_column_it_lands_in() {
    let text = "天地玄黄\nab\n宇宙洪荒x\n\tabcdefgh\nlast line\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("03GVdjx", "天地玄黄\nab\n\tabcdefgh\nlast lie\n", (4, 8)),
        ("03Gddjx", "天地玄黄\nab\n\tabcdefgh\nlast lie\n", (4, 8)),
        ("03GVd.", "天地玄黄\nab\nlast line\n", (3, 8)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
    let short = "abcdef\nabcdef\nxy\nabcdef\nabcdef\n";
    for keys in ["04ljddjx", "0$jddjx", "04ljVdjx"] {
        let mut ed = typed_vim(short);
        feed_vim(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().text(),
            "abcdef\nxy\nacdef\nabcdef\n",
            "{keys}"
        );
    }
}

/// **A motion inside vim's `V` moves the column the cursor wants** (measured
/// in nvim): `Vd`, `V>` and Esc put the cursor in the column the last motion
/// left it wanting, not the one `V` was pressed in; `o` swaps the two.
#[test]
fn a_motion_inside_linewise_visual_moves_the_wanted_column() {
    let text = "monday\ntuesday\nwednesday\nthursday\n";
    let cases: &[(&str, (usize, usize))] = &[
        ("llVj0d", (1, 1)),
        ("llVjwd", (1, 1)),
        ("llVjhd", (1, 2)),
        ("llVjld", (1, 4)),
        ("llVj$d", (1, 9)),
        ("llVj0>", (1, 1)),
        ("llVj0⎋", (2, 1)),
        ("llVjll⎋", (2, 5)),
        ("llVjloo⎋", (2, 4)),
        ("llVo⎋", (1, 3)),
        ("jlvjl⎋ggV'>d", (1, 1)),
        ("llvjVd", (1, 3)),
        ("llVj⎋gvd", (1, 3)),
        ("llVj⎋gv⎋", (2, 3)),
    ];
    for &(keys, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **A last line with no break, cut empty, stays a line** (nvim writes it
/// as an empty line): `dw` on its only word, `D`, `cc` then Esc; `dd` still
/// takes the line, and `u` gives the word back.
#[test]
fn cutting_an_unterminated_last_line_empty_keeps_the_line() {
    for (keys, want) in [
        ("Gdw", "one two\n\n"),
        ("GD", "one two\n\n"),
        ("Gcc⎋", "one two\n\n"),
        ("Gdd", "one two\n"),
        ("Gdwu", "one two\nthree"),
    ] {
        let mut ed = typed_vim("one two\nthree");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
    }
}

/// **vim's capital Visual operators take whole lines** (measured in nvim):
/// `X`, `D`, `Y`, `C` and `R` under `v` act on the lines as under `V`; in a
/// block `X` and `Y` are `d` and `y`, and `D` runs to the lines' ends.
#[test]
fn visual_capital_operators_take_whole_lines() {
    let text = "plum tree here\nfig vine there\nlast\n";
    let both = "plum tree here\nfig vine there\nlast\nplum tree here\nfig vine there\n";
    for (keys, want, at) in [
        ("wwVjX", "last\n", (1, 4)),
        ("wvjX", "last\n", (1, 4)),
        ("jwvkX", "last\n", (1, 4)),
        ("wvjD", "last\n", (1, 4)),
        ("wwVjD", "last\n", (1, 4)),
        ("wvjYGp", both, (4, 1)),
        ("wwVjYGp", both, (4, 1)),
        ("wvjCx⎋", "x\nlast\n", (1, 1)),
        ("wVjCx⎋", "x\nlast\n", (1, 1)),
        ("wvjRx⎋", "x\nlast\n", (1, 1)),
        ("wvjXu", text, (1, 1)),
        ("wᵛjX", "plum ree here\nfig vne there\nlast\n", (1, 6)),
        (
            "wᵛjYGp",
            "plum tree here\nfig vine there\nlastt\n    i\n",
            (3, 5),
        ),
        ("wᵛjD", "plum \nfig v\nlast\n", (1, 5)),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **vim's cursor keeps its own column under `V`** (measured in nvim):
/// motions move it from where it stood, Esc, `o`, `gv`, `<` and `d` honour
/// the column it reached, `$` stands past the last character so `$h` comes
/// back onto it, and the selection still covers the whole lines.
#[test]
fn linewise_visual_keeps_the_cursor_column() {
    let text = "maple leaf\na much longer line\nbirch\n";
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "llV");
    assert_eq!(vim_at(&ed), (1, 3));
    assert_eq!(ed.selection(), (0, 10), "the whole first line");
    feed_vim(&mut ed, "fe⎋");
    assert_eq!(vim_at(&ed), (1, 5));
    let cases: &[(&str, (usize, usize))] = &[
        ("lllVhhj<", (1, 2)),
        ("llVll⎋", (1, 5)),
        ("jwwVj$h⎋", (3, 5)),
        ("jwwV$h⎋", (2, 18)),
        ("llVlo⎋", (1, 3)),
        ("llVl⎋ggjgv⎋", (1, 4)),
        ("lllVhhjd", (1, 2)),
    ];
    for &(keys, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **vim's `v`, `V` and `C-v` switch Visual mode's kind, keeping both
/// ends, and the one already up leaves it** (measured in nvim): `Vjv`
/// deletes characters from where `V` was pressed, `VV` selects nothing,
/// and a block becomes characters or lines over its two corners.
#[test]
fn visual_kinds_switch_and_keep_both_ends() {
    let text = "red fox jumps\nblue owl sings\ngrey cat naps\n";
    let cases: &[(&str, &str)] = &[
        ("wVjvd", "red owl sings\ngrey cat naps\n"),
        ("wVVd⎋", text),
        ("wVjᵛd", "red ox jumps\nblueowl sings\ngrey cat naps\n"),
        ("wᵛjvd", "red owl sings\ngrey cat naps\n"),
        ("wᵛjVd", "grey cat naps\n"),
    ];
    for &(keys, after) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), after, "{keys}");
        assert_eq!(vim_at(&ed), (1, 5), "{keys}");
    }
}

/// **vim's `v` in a block keeps a corner past a short line's end**
/// (measured in nvim): Visual mode then takes that line's break too, so
/// `d` joins the line after it, from either corner.
#[test]
fn visual_from_a_block_keeps_a_corner_past_the_line_end() {
    let text = "plum tree\n\tkiwi fig jam\n石榴苹果香蕉\nsoy\n\nlast row here\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "jjlllᵛjvd",
            "plum tree\n\tkiwi fig jam\n石榴苹\nlast row here\n",
            (3, 3),
        ),
        ("jlllᵛjjvd", "plum tree\n\tki\nlast row here\n", (2, 3)),
        ("jlllᵛjjovd", "plum tree\n\tki\nlast row here\n", (2, 3)),
    ];
    for &(keys, after, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), after, "{keys}");
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **vim's `~` sets the column the cursor wants** (measured in nvim): to
/// the one it steps to, or the one it stays on at a line's end, so `~j~`
/// works down a column.
#[test]
fn vims_switch_case_sets_the_column_j_keeps() {
    let mut ed = typed_vim("plain\nplain\nplain\n");
    feed_vim(&mut ed, "ll~j~j~");
    assert_eq!(ed.current_buffer().text(), "plAin\nplaIn\nplaiN\n");
    let mut ed = typed_vim("plain\npl\nplain\n");
    feed_vim(&mut ed, "llll~j~j~");
    assert_eq!(ed.current_buffer().text(), "plaiN\npL\npLain\n");
    assert_eq!(vim_at(&ed), (3, 3));
}

/// **vim's `R` in a block changes the block's whole lines** (measured in
/// nvim), as `V` then `c` would.
#[test]
fn vims_block_r_changes_whole_lines() {
    let mut ed = typed_vim("abcd\nefgh\nijkl\n");
    feed_vim(&mut ed, "lᵛjlRXY⎋");
    assert_eq!(ed.current_buffer().text(), "XY\nijkl\n");
    assert_eq!(vim_at(&ed), (1, 2));
}

/// **`.` after vim's `R` in a block changes as many whole lines**, as
/// after `V` then `c` (measured in nvim), and `u` comes back to the second
/// line of the change, as after `V` then `c`.
#[test]
fn vims_block_r_repeats_over_whole_lines() {
    let mut ed = typed_vim("ant\nbee\ncat\ndog\nelk\n");
    feed_vim(&mut ed, "lᵛjRpq⎋j.");
    assert_eq!(ed.current_buffer().text(), "pq\npq\nelk\n");
    let mut ed = typed_vim("ant\nbee\ncat\ndog\nelk\n");
    feed_vim(&mut ed, "lᵛjRpq⎋u");
    assert_eq!(ed.current_buffer().text(), "ant\nbee\ncat\ndog\nelk\n");
    assert_eq!(vim_at(&ed), (2, 1));
}

/// **After any vim operator the column wanted is where the cursor stands**
/// (`w_set_curswant`), so `$` stops being sticky: `$yj` and then `j` keep
/// the column `y` left, where `$` alone would go on to the line's end
/// (measured in nvim).
#[test]
fn vims_column_wanted_is_worked_out_again_after_an_operator() {
    for (keys, want) in [
        ("2G$yjj", (3, 2)),
        ("2G$yyj", (3, 2)),
        ("2G$gUjj", (3, 2)),
        ("3G$ykjj", (4, 2)),
        ("2G$djj", (3, 7)),
        ("2G$j", (3, 6)),
    ] {
        let mut ed = typed_vim("pq\nab\nabcdef\nghijklm\nnopqrstu\n");
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), want, "{keys}");
    }
}

/// **vim's `-` and `+` under an operator land on the first non-blank**,
/// and the operator begins at whichever of that and the cursor comes first
/// (measured in nvim); `d` still lands in the column it wanted. `gUU`,
/// `guu`, `g~~` and `zf_` begin at the first non-blank too.
#[test]
fn vims_minus_and_plus_under_an_operator_go_to_the_first_non_blank() {
    for (keys, want) in [
        ("3G4ly-", (2, 3)),
        ("2G4ly+", (2, 5)),
        ("3G4lgU-", (2, 3)),
        ("3G4lzf-", (2, 3)),
        ("3G4ld-u", (2, 3)),
        ("3G4lc-X⎋u", (3, 3)),
        ("3G4ly-j", (3, 3)),
        ("3G4ld-", (2, 5)),
        ("2G4lgUU", (2, 3)),
        ("2G4lgu_", (2, 3)),
        ("2G4lg~~", (2, 3)),
        ("2G4l2gUU", (2, 5)),
        ("2G4lzf_", (2, 3)),
    ] {
        let mut ed = typed_vim("pq\n  abcdef\n  ghijklm\nlonger line\n");
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), want, "{keys}");
    }
    let mut ed = typed_vim("pq\n  abcdef\n  ghijklm\n");
    feed_vim(&mut ed, "$y+j");
    assert_eq!(vim_at(&ed), (2, 2));
}

/// **vim's charwise `gU`, `gu` and `g~` leave the cursor where the text
/// they changed begins** (`op_tilde`), as one cursor, not a selection
/// running to the last character changed: `l`, `x`, `a` and `j` go on from
/// there, and Insert `C-o` comes back there (measured in nvim).
#[test]
fn vims_case_operators_leave_the_cursor_at_the_start() {
    for (keys, want, text) in [
        ("wgUiwx", (1, 5), "abc EF ghi\nsecond line\n"),
        ("wgUiwl", (1, 6), "abc DEF ghi\nsecond line\n"),
        ("wgUiwj", (2, 5), "abc DEF ghi\nsecond line\n"),
        ("wgUbx", (1, 1), "BC def ghi\nsecond line\n"),
        ("$gu0x", (1, 1), "bc def ghi\nsecond line\n"),
        ("wg~iwaX⎋", (1, 6), "abc DXEF ghi\nsecond line\n"),
        ("wiᵒgUwX⎋", (1, 5), "abc XDEF ghi\nsecond line\n"),
    ] {
        let mut ed = typed_vim("abc def ghi\nsecond line\n");
        feed_vim(&mut ed, keys);
        assert_eq!(
            (vim_at(&ed), ed.current_buffer().rope().to_string().as_str()),
            (want, text),
            "{keys}"
        );
    }
}

/// **vim's counts in Visual mode** (nvim `--clean`): `3v` selects three
/// characters and `2V` two lines (`nv_visual`), and `V2>` shifts twice.
/// **`O` in a block whose cursor's line is too short for the other column
/// leaves both corners** (`v_swap_corners`).
#[test]
fn vim_visual_counts_and_the_block_corners() {
    for (keys, want) in [
        ("3vd", "ha beta, gamma\nxx yy\nq\n"),
        ("2Vd", "q\n"),
        ("V2>", "        alpha beta, gamma\nxx yy\nq\n"),
        ("6lᵛjlOd", "alphaeta, gamma\nxx yy\nq\n"),
        ("6lᵛjlOhd", "alpheta, gamma\nxx y\nq\n"),
    ] {
        let mut ed = typed_vim("alpha beta, gamma\nxx yy\nq\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().rope().to_string(), want, "{keys}");
    }
}

/// **helix's `c` over whole lines leaves a line to write on**
/// (`delete_selection_impl`, then `open` above), and only when every
/// selection is whole lines; measured in hx 25.07.1.
#[test]
fn helix_change_over_whole_lines_keeps_a_line() {
    for (keys, want) in [
        ("xcZ⎋", "Z\nthree one four\nfive\n"),
        ("xxcZ⎋", "Z\nfive\n"),
        ("jjxcZ⎋", "one two one\nthree one four\nZ\n"),
        ("%cZ⎋", "Z\n"),
        ("xCcZ⎋", "Zur\nfive\n"),
    ] {
        let mut ed = typed("one two one\nthree one four\nfive\n");
        press(&mut ed, "gg");
        feed_helix(&mut ed, keys);
        assert_eq!(ed.current_buffer().rope().to_string(), want, "{keys}");
    }
}

/// Keys as a string with `\u{1}` for `C-a`, `\u{18}` for `C-x`, `\u{16}`
/// for `C-v` and `\u{1b}` for Esc.
fn press_ctrl(ed: &mut Editor, keys: &str) {
    for c in keys.chars() {
        ed.on_key(match c {
            '\u{1}' => Key::Ctrl('a'),
            '\u{18}' => Key::Ctrl('x'),
            '\u{16}' => Key::Ctrl('v'),
            '\u{1b}' => Key::Esc,
            c => Key::Char(c),
        });
    }
}

/// **vim's Visual `C-a`, `C-x` and their `g` forms** (`:h v_CTRL-A`,
/// `:h v_g_CTRL-A`), measured against nvim: the first number in the selected
/// part of each line, a count added to each, or with `g` the count times
/// how many numbers have been changed so far; the cursor at the selection's
/// start and Visual mode over.
#[test]
fn vims_visual_control_a_steps_every_selected_line() {
    let vim = |text: &str, keys: &str| {
        let mut ed = typed_vim(text);
        press_ctrl(&mut ed, keys);
        let rope = ed.current_buffer().rope();
        let head = ed.sel.head();
        let line = rope.char_to_line(head);
        (
            ed.current_buffer().text().to_string(),
            (line, head - rope.line_to_char(line)),
            ed.extend,
        )
    };
    let rows = "a 1 b 5\na 1 b 5\na 1 b 5\nx\nno num\na 1 b 5\n";
    let text = |keys: &str| vim(rows, keys).0;
    assert_eq!(
        text("Vjj\u{1}"),
        "a 2 b 5\na 2 b 5\na 2 b 5\nx\nno num\na 1 b 5\n"
    );
    assert_eq!(
        text("Vjj3\u{1}"),
        "a 4 b 5\na 4 b 5\na 4 b 5\nx\nno num\na 1 b 5\n"
    );
    assert_eq!(
        text("Vjj\u{18}"),
        "a 0 b 5\na 0 b 5\na 0 b 5\nx\nno num\na 1 b 5\n"
    );
    assert_eq!(
        text("Vjjg\u{1}"),
        "a 2 b 5\na 3 b 5\na 4 b 5\nx\nno num\na 1 b 5\n"
    );
    assert_eq!(
        text("Vjj2g\u{1}"),
        "a 3 b 5\na 5 b 5\na 7 b 5\nx\nno num\na 1 b 5\n"
    );
    assert_eq!(
        text("Vjjg\u{18}"),
        "a 0 b 5\na -1 b 5\na -2 b 5\nx\nno num\na 1 b 5\n"
    );
    // A line with no number is not counted.
    assert_eq!(
        text("Vjjjjjg\u{1}"),
        "a 2 b 5\na 3 b 5\na 4 b 5\nx\nno num\na 5 b 5\n"
    );
    // Charwise: from the start on the first line, to the end on the last.
    assert_eq!(
        vim(rows, "llllvjj\u{1}"),
        (
            "a 1 b 6\na 2 b 5\na 2 b 5\nx\nno num\na 1 b 5\n".to_string(),
            (0, 4),
            false
        )
    );
    assert_eq!(
        text("llllvjjg\u{1}"),
        "a 1 b 6\na 3 b 5\na 4 b 5\nx\nno num\na 1 b 5\n"
    );
    // Linewise: the cursor goes to the first line's start.
    assert_eq!(vim(rows, "jjlllllVkk\u{1}").1, (0, 0));
    // Blockwise: only what the block covers.
    assert_eq!(
        vim(rows, "llll\u{16}jjlll\u{1}"),
        (
            "a 1 b 6\na 1 b 6\na 1 b 6\nx\nno num\na 1 b 5\n".to_string(),
            (0, 4),
            false
        )
    );
    assert_eq!(
        text("llll\u{16}jjlll3\u{1}"),
        "a 1 b 8\na 1 b 8\na 1 b 8\nx\nno num\na 1 b 5\n"
    );
    assert_eq!(
        text("llll\u{16}jjlll2g\u{1}"),
        "a 1 b 7\na 1 b 9\na 1 b 11\nx\nno num\na 1 b 5\n"
    );
    assert_eq!(
        text("ll\u{16}jjj\u{1}"),
        "a 2 b 5\na 2 b 5\na 2 b 5\nx\nno num\na 1 b 5\n"
    );
    // A block holding no number changes nothing, and Visual mode ends.
    let (same, at, visual) = vim(rows, "G\u{16}kkkkk\u{1}");
    assert_eq!((same.as_str(), at, visual), (rows, (0, 0), false));
    // `.` repeats it over as many lines from the cursor.
    assert_eq!(
        text("Vjj\u{1}jj."),
        "a 2 b 5\na 2 b 5\na 3 b 5\nx\nno num\na 1 b 5\n"
    );
    assert_eq!(
        text("Vjjg\u{1}."),
        "a 3 b 5\na 5 b 5\na 7 b 5\nx\nno num\na 1 b 5\n"
    );
    assert_eq!(
        text("llll\u{16}jlll2g\u{1}j."),
        "a 1 b 7\na 1 b 11\na 1 b 9\nx\nno num\na 1 b 5\n"
    );
    // One undo takes the whole change back.
    assert_eq!(text("Vjjg\u{1}u"), rows);
    // `g C-a` outside Visual mode does nothing.
    assert_eq!(text("g\u{1}"), rows);

    let marks = "x 123 y\nx -5 y\nx 0x0f y\nx 007 y\n";
    let text = |keys: &str| vim(marks, keys).0;
    // Digits outside the selection are not part of the number…
    assert_eq!(text("llvl\u{1}"), "x 133 y\nx -5 y\nx 0x0f y\nx 007 y\n");
    // …nor is a `-` before it.
    assert_eq!(text("jlllv\u{1}"), "x 123 y\nx -6 y\nx 0x0f y\nx 007 y\n");
    assert_eq!(text("jllv\u{1}"), marks, "a `-` alone is no number");
    assert_eq!(text("jVjj\u{1}"), "x 123 y\nx -4 y\nx 0x10 y\nx 008 y\n");
    assert_eq!(text("jVjj5\u{18}"), "x 123 y\nx -10 y\nx 0x0a y\nx 002 y\n");
}

/// **vim's `C-a` and `C-x` read numbers as nvim's default `nrformats=bin,hex`
/// does** (measured in nvim 0.12, `nvim --clean`): a `0b` or `0x` number is
/// found from any of its characters, the `0` and the letter too, or ahead
/// along the line; it keeps its digit count, its prefix and the case of its
/// last letter, and wraps round 64 bits. A decimal number is 64 bits and a
/// sign: past the top it turns negative, and one too big to read becomes the
/// largest. The cursor ends on the number's last character.
#[test]
fn vims_control_a_reads_binary_and_hex_numbers_as_nvim_does() {
    let ones = "1".repeat(64);
    let normal = |text: &str, col: usize, keys: &str| {
        let mut ed = typed_vim(text);
        press(&mut ed, &"l".repeat(col));
        press_ctrl(&mut ed, keys);
        (ed.current_buffer().text().to_string(), ed.sel.head())
    };
    for (text, col, keys, want, at) in [
        ("0b101", 0, "\u{1}", "0b110", 4),
        ("0b0011", 0, "\u{1}", "0b0100", 5),
        ("0B0011", 0, "\u{1}", "0B0100", 5),
        ("0b0011", 0, "20\u{1}", "0b10111", 6),
        ("0b1000", 0, "\u{18}", "0b0111", 5),
        ("0b0", 0, "\u{18}", &format!("0b{ones}"), 65),
        ("0b2", 0, "\u{1}", "1b2", 0),
        ("0b123", 4, "\u{1}", "0b1023", 3),
        ("ab 0b11", 4, "\u{18}", "ab 0b10", 6),
        ("0x1f", 0, "\u{18}", "0x1e", 3),
        ("0x1f", 1, "\u{18}", "0x1e", 3),
        ("0x1f", 3, "\u{18}", "0x1e", 3),
        ("ab 0x1f", 0, "\u{18}", "ab 0x1e", 6),
        ("0x0", 0, "\u{18}", "0xffffffffffffffff", 17),
        ("0X0", 0, "\u{18}", "0XFFFFFFFFFFFFFFFF", 17),
        ("0xaB", 0, "\u{1}", "0xAC", 3),
        ("0XA0e", 0, "\u{1}", "0Xa0f", 4),
        ("0x100", 0, "\u{18}", "0x0ff", 4),
        ("0xffffffffffffffff", 0, "\u{1}", "0x0000000000000000", 17),
        ("0x1ffffffffffffffff", 0, "\u{1}", "0x0ffffffffffffffff", 18),
        ("-0x1", 0, "\u{1}", "-0x2", 3),
        ("12", 0, "\u{1}", "13", 1),
        ("-007", 0, "\u{1}", "-006", 3),
        ("0010", 0, "20\u{18}", "-0010", 4),
        (
            "9223372036854775807",
            0,
            "10\u{1}",
            "9223372036854775817",
            18,
        ),
        (
            "18446744073709551615",
            0,
            "\u{1}",
            "-18446744073709551615",
            20,
        ),
        (
            "18446744073709551616",
            0,
            "\u{1}",
            "18446744073709551615",
            19,
        ),
        (
            "-18446744073709551615",
            0,
            "\u{18}",
            "18446744073709551615",
            19,
        ),
        (
            "18446744073709551610",
            0,
            "9\u{1}",
            "-18446744073709551612",
            20,
        ),
    ] {
        assert_eq!(
            normal(text, col, keys),
            (want.to_string(), at),
            "{text} {col} {keys:?}"
        );
    }
    let visual = |text: &str, keys: &str| {
        let mut ed = typed_vim(text);
        press_ctrl(&mut ed, keys);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(visual("0b101", "V\u{1}"), "0b110");
    assert_eq!(visual("a 0b0 b", "V\u{18}"), format!("a 0b{ones} b"));
    assert_eq!(visual("a 0x0 b", "V\u{18}"), "a 0xffffffffffffffff b");
    assert_eq!(visual("a -0x1 b", "V\u{1}"), "a -0x2 b");
    // From the `b` on, the `0` is not selected and `11` is decimal.
    assert_eq!(visual("a 0b11 b", "lllv$\u{1}"), "a 0b12 b");
    assert_eq!(
        visual("a 9223372036854775807 b", "V10\u{1}"),
        "a 9223372036854775817 b"
    );
    assert_eq!(
        visual("a 18446744073709551615 b", "V\u{1}"),
        "a -18446744073709551615 b"
    );
}

/// **helix's `C-a` and `C-x` step only what is selected**
/// (`helix-core/src/increment/integer.rs`): the cursor on the `0` of `0x1f`
/// selects a `0`, which goes to `-1`; a selected `0b` number is binary; a
/// `0x` number stops at zero; a decimal one is read wider than 64 bits.
#[test]
fn helix_control_a_steps_the_selected_number_as_helix_does() {
    let helix = |text: &str, keys: &str, key: Key| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.on_key(key);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(helix("0x1f", "", Key::Ctrl('x')), "-1x1f");
    assert_eq!(helix("0b101", "v4l", Key::Ctrl('a')), "0b110");
    assert_eq!(helix("0b0011", "v5l", Key::Ctrl('a')), "0b0100");
    assert_eq!(helix("0b0", "v2l", Key::Ctrl('x')), "0b0");
    assert_eq!(helix("0x0", "v2l", Key::Ctrl('x')), "0x0");
    // Lowercase hex unless capitals are the most of its letters; `0X` and
    // a sign before a prefix are no number; `0o` is octal; a `_` stays
    // where it was, and more are put in as the number grows.
    assert_eq!(helix("0xaB1c", "v5l", Key::Ctrl('a')), "0xab1d");
    assert_eq!(helix("0xAB1c", "v5l", Key::Ctrl('a')), "0xAB1D");
    assert_eq!(helix("0XFF", "v3l", Key::Ctrl('a')), "0XFF");
    assert_eq!(helix("0o17", "v3l", Key::Ctrl('a')), "0o20");
    assert_eq!(helix("1_000", "v4l", Key::Ctrl('a')), "1_001");
    assert_eq!(helix("9_999", "v4l", Key::Ctrl('a')), "10_000");
    assert_eq!(helix("_1", "vl", Key::Ctrl('a')), "_1");
    assert_eq!(
        helix("0xffffffffffffffff", "v17l", Key::Ctrl('a')),
        "0x10000000000000000"
    );
    let mut ed = typed("9223372036854775807");
    press(&mut ed, "ggv18l");
    ed.count = Some(10);
    ed.on_key(Key::Ctrl('a'));
    assert_eq!(ed.current_buffer().text(), "9223372036854775817");
}

/// **A count on vim's `.` after a Visual change is not used** (nvim, `:h
/// visual-repeat`): the repeat covers as much text as the change did, with
/// the change's own count.
#[test]
fn a_count_on_dot_after_a_visual_change_is_not_used() {
    let vim = |text: &str, keys: &str| {
        let mut ed = typed_vim(text);
        press_ctrl(&mut ed, keys);
        ed.current_buffer().text().to_string()
    };
    let ones = "1\n1\n1\n1\n1\n1\n1\n1\n";
    let abs = "ab\nab\nab\nab\nab\nab\nab\nab\n";
    assert_eq!(vim(ones, "Vj\u{1}jj2."), "2\n2\n2\n2\n1\n1\n1\n1\n");
    assert_eq!(vim(ones, "Vj3\u{1}jj2."), "4\n4\n4\n4\n1\n1\n1\n1\n");
    assert_eq!(vim(ones, "Vjg\u{1}jj2."), "2\n3\n2\n3\n1\n1\n1\n1\n");
    assert_eq!(vim(ones, "Vjd3."), "1\n1\n1\n1\n");
    assert_eq!(vim(abs, "VjUjj3."), "AB\nAB\nAB\nAB\nab\nab\nab\nab\n");
    assert_eq!(vim(abs, "vjUjj3."), "AB\nAb\nAB\nAb\nab\nab\nab\nab\n");
    assert_eq!(vim(abs, "vjdj3."), "b\nb\nab\nab\nab\nab\n");
    assert_eq!(vim(abs, "\u{16}jUjj3."), "Ab\nAb\nAb\nAb\nab\nab\nab\nab\n");
    let letters = "a\nb\nc\nd\ne\nf\ng\nh\n";
    assert_eq!(vim(letters, "VjJj3."), "a b\nc d\ne\nf\ng\nh\n");
    assert_eq!(vim(letters, "Vjcxx\u{1b}j3."), "xx\nxx\ne\nf\ng\nh\n");
    let shifted = vim(letters, "Vj>jj3.");
    assert_eq!(shifted.lines().filter(|l| l.starts_with(' ')).count(), 4);
}

/// **vim's `g_` and `|` are motions after an operator** (measured in nvim
/// 0.12): `g_` is inclusive, to the last non-blank a count less one lines
/// down, and `d` over whole lines from the line's start takes them whole;
/// `|` is exclusive, to the screen column the count names, either side of
/// the cursor.
#[test]
fn vims_g_underscore_and_bar_follow_an_operator() {
    let text = "ab cd ef  \nxy zw qr  \nlast\n";
    for (keys, first, at) in [
        ("dg_", "  ", (1, 1)),
        ("wdg_", "ab   ", (1, 4)),
        ("d2g_", "last", (1, 1)),
        ("$dg_", "ab cd e", (1, 7)),
        ("$hdg_", "ab cd e ", (1, 8)),
        ("yg_P", "ab cd efab cd ef  ", (1, 8)),
        ("cg_X\u{1b}", "X  ", (1, 1)),
        ("lldg_.", "a ", (1, 2)),
        ("d5|", "d ef  ", (1, 1)),
        ("$d3|", "ab ", (1, 3)),
        ("c3|X\u{1b}", "X cd ef  ", (1, 1)),
        ("wd|", "cd ef  ", (1, 1)),
        ("4ld5|", "ab cd ef  ", (1, 5)),
        ("d2|", "b cd ef  ", (1, 1)),
    ] {
        let (_, after, cursor) = vim_block_run(text, keys);
        assert_eq!(after.lines().next(), Some(first), "{keys}");
        assert_eq!(cursor, at, "{keys}");
    }
}

/// **A count on vim's `.` replaces the whole count of the change**, the one
/// before the operator and the one after it, which were multiplied (nvim:
/// `d3w` then `2.` deletes two words; `2d3w` then `.` six, then `4.` four;
/// `d3|` then `2.` deletes to the second column).
#[test]
fn a_count_on_dot_replaces_the_count_after_the_operator_too() {
    let vim = |text: &str, keys: &str| {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        ed.current_buffer().text().to_string()
    };
    let words = "a b c d e f g h i j k\na b c d e f g h i j k\nz\n";
    assert_eq!(
        vim(words, "0d3wj2."),
        "d e f g h i j k\nc d e f g h i j k\nz\n"
    );
    assert_eq!(
        vim(words, "0d3wj."),
        "d e f g h i j k\nd e f g h i j k\nz\n"
    );
    assert_eq!(vim(words, "02d3wj."), "g h i j k\ng h i j k\nz\n");
    assert_eq!(vim(words, "02d3wj4."), "g h i j k\ne f g h i j k\nz\n");
    let letters = "abcdefghijklmnop\nabcdefghijklmnop\n";
    assert_eq!(vim(letters, "0d3lj2."), "defghijklmnop\ncdefghijklmnop\n");
    assert_eq!(vim(letters, "0d3|j2."), "cdefghijklmnop\nbcdefghijklmnop\n");
    assert_eq!(vim(letters, "0d3|j."), "cdefghijklmnop\ncdefghijklmnop\n");
    assert_eq!(vim(letters, "02d3lj4."), "ghijklmnop\nefghijklmnop\n");
}

/// **vim's `d{N}|` past the end of the line stops at its last character**,
/// as `{N}|` does, and the motion is exclusive (nvim: `0ld99|` on `abcdef`
/// leaves `af`; `d3|` on `a` leaves `a`).
#[test]
fn a_bar_past_the_line_end_after_an_operator_keeps_the_last_character() {
    for (text, keys, after) in [
        ("abcdef\n", "0ld99|", "af\n"),
        ("abcdef\n", "0d99|", "f\n"),
        ("abcdef\n", "$d99|", "abcdef\n"),
        ("a\n", "d3|", "a\n"),
    ] {
        let (_, got, _) = vim_block_run(text, keys);
        assert_eq!(got, after, "{keys} on {text:?}");
    }
}

/// **vim's `|` counts a tab as the columns it is drawn over** (nvim: `6|`
/// on `a⇥bcdefgh` lands on the tab, `9|` on `b`; `fdd9|` leaves `a⇥defgh`,
/// `fdd2|` `adefgh`).
#[test]
fn vims_bar_counts_a_tab_by_its_columns() {
    for (keys, after, at) in [
        ("06|", "a\tbcdefgh\n", (1, 2)),
        ("09|", "a\tbcdefgh\n", (1, 3)),
        ("010|", "a\tbcdefgh\n", (1, 4)),
        ("0fdd9|", "a\tdefgh\n", (1, 3)),
        ("0fdd2|", "adefgh\n", (1, 2)),
    ] {
        let (_, got, cursor) = vim_block_run("a\tbcdefgh\n", keys);
        assert_eq!(got, after, "{keys}");
        assert_eq!(cursor, at, "{keys}");
    }
}

/// **vim's `.` after a Visual `r` writes over as much text again, and a
/// count on it is not used** (nvim: `vlrx j0 .` and `vlrx j0 5.` both
/// write two).
#[test]
fn dot_after_a_visual_r_writes_over_as_much_again() {
    for keys in ["vlrxj0.", "vlrxj05."] {
        let mut ed = typed_vim("abcdef\nabcdef\n");
        press(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), "xxcdef\nxxcdef\n", "{keys}");
    }
    for count in ["", "5"] {
        let mut ed = typed_vim("abcdef\nabcdef\n");
        press(&mut ed, "vlr");
        ed.insert_committed("好");
        press(&mut ed, "j0");
        press(&mut ed, count);
        press(&mut ed, ".");
        assert_eq!(
            ed.current_buffer().text(),
            "好好cdef\n好好cdef\n",
            "{count}."
        );
    }
}

/// **When `d2g_` takes whole lines the cursor keeps its column**, as after
/// `dj` (nvim: both leave the cursor in the third column).
#[test]
fn d_g_underscore_over_lines_keeps_the_column() {
    for text in ["  abc  \n  def  \nxyz\n", "  abc  \n  def  \n      xyz\n"] {
        let (_, _, by_g) = vim_block_run(text, "0lld2g_");
        let (_, _, by_j) = vim_block_run(text, "0lldj");
        assert_eq!(by_g, (1, 3), "{text:?}");
        assert_eq!(by_g, by_j, "{text:?}");
    }
    let (_, _, at) = vim_block_run("  abc  \n  def  \nx\n", "0lld2g_");
    assert_eq!(at, (1, 1));
}
