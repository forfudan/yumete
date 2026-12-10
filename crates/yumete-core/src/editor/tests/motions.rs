//! Motions: words, sentences, paragraphs, lines, finds and counts, under both
//! keymaps.

use super::*;

#[test]
fn one_g_goes_to_the_first_line() {
    // `1G` went to the *last* line: the count had already been taken by the
    // time `G` asked whether there was one.
    let mut ed = typed("一\n二\n三\n四\n");
    press(&mut ed, "1G");
    assert_eq!(ed.cursor_line(), 0, "1G is the first line");
    press(&mut ed, "3G");
    assert_eq!(ed.cursor_line(), 2);
    // 不帶數的 `G` 在 helix 鍵位下不動（對齊 helix）：末行是 `ge`。
    // The flavour's `bare_g_last_line` (basic) moves it; off, helix's.
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    press(&mut ed, "G");
    assert_eq!(ed.cursor_line(), 2, "a bare G stands still here");
    press(&mut ed, "ge");
    assert_eq!(ed.cursor_line(), 3, "ge is the last line");
}

#[test]
fn a_sentence_motion_stops_before_the_next_sentence() {
    // `)d` deletes this sentence and not *the first character of the next
    // one*: the motion lands on the next sentence's start, so the selection
    // has to step back one character, as `w` does for exactly this reason.
    // Warning: On `L`/`H` — `(`/`)` are Helix's for cycling selections, and
    // squatting on them would mean moving twice (#404).
    let mut ed = typed("第一句。第二句。第三句。\n");
    press(&mut ed, "Ld");
    assert_eq!(ed.current_buffer().text(), "第二句。第三句。\n");
    // The same for a paragraph.
    let mut ed = typed("第一段。\n第二段。\n");
    press(&mut ed, "}d");
    assert_eq!(ed.current_buffer().text(), "第二段。\n");

    // …and standing **on** the 。, where the next sentence begins one grapheme
    // away. It does not collapse to take only the 。; it takes the **next**
    // sentence whole, which is what `w` does in the same position and what
    // makes the key repeatable at all.
    let mut ed = typed("第一句。第二句。第三句。\n");
    press(&mut ed, "lllLd");
    assert_eq!(ed.current_buffer().text(), "第一句。第三句。\n");
}

/// **The end of a line is its last character, not the break after it** (#382).
///
/// `motion::line_end` is the *insert* point, and `A` is right to ask for it.
/// `gl` and `End` leave the caret somewhere, so they must not ask for the
/// same thing — the caret would stand on the newline, where nothing is
/// written, and every verb would aim at the break: `a` opening on the next
/// line, `d` welding two lines into one. Both keys, because one rule has two
/// entrances and `End` is the one no offscreen test can press.
#[test]
fn the_end_of_a_line_is_its_last_character_not_the_break() {
    for end_key in [vec![Key::Char('g'), Key::Char('l')], vec![Key::End]] {
        let press = |ed: &mut Editor| {
            for key in &end_key {
                ed.on_key(*key);
            }
        };

        // Five characters, so the last one is at 4 and the break is at 5.
        let mut ed = typed("AAAAA\nBBBBB\n");
        press(&mut ed);
        assert_eq!(ed.selection(), (4, 5), "on the last A, not on the newline");

        // `a` appends after the caret, which is *inside* the line.
        ed.on_key(Key::Char('a'));
        for c in "XXX".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Esc);
        assert_eq!(ed.current_buffer().text(), "AAAAAXXX\nBBBBB\n");

        // `d` takes that last character, not the line break.
        let mut ed = typed("AAAAA\nBBBBB\n");
        press(&mut ed);
        ed.on_key(Key::Char('d'));
        assert_eq!(
            ed.current_buffer().text(),
            "AAAA\nBBBBB\n",
            "the break stays"
        );

        // A wide character is one grapheme, and the caret lands on the whole
        // of it — not between its halves.
        let mut ed = typed("那年\n");
        press(&mut ed);
        assert_eq!(ed.selection(), (1, 2), "on 年");

        // An empty line has no last character, so the caret does not move.
        // (What a collapsed caret *covers* there is the break itself — that is
        // how every caret on an empty line reads, `gg` included.)
        let mut ed = typed("\nBBB\n");
        let before = ed.selection();
        press(&mut ed);
        assert_eq!(
            ed.selection(),
            before,
            "nothing to stand on, so stand still"
        );

        // The last line of a file that does not end in a newline.
        let mut ed = typed("AAA\nBB");
        ed.on_key(Key::Char('j'));
        press(&mut ed);
        assert_eq!(ed.selection(), (5, 6), "on the second B");
    }
}

#[test]
fn a_count_prefix_repeats_a_motion() {
    let mut ed = typed("一二三四五六七八");
    press(&mut ed, "3l");
    assert_eq!(ed.cursor(), 3);
    // Digits accumulate, and the count is spent by the motion.
    press(&mut ed, "2h");
    assert_eq!(ed.cursor(), 1);
    assert_eq!(ed.pending_count(), None);
    // A count that runs off the end stops rather than spinning.
    press(&mut ed, "999l");
    assert_eq!(ed.cursor(), 8);
}

#[test]
fn a_leading_zero_is_not_a_count() {
    let mut ed = typed("一二三");
    press(&mut ed, "0");
    assert_eq!(ed.pending_count(), None, "0 alone must not start a count");
    // …but it extends one already under way.
    press(&mut ed, "1");
    press(&mut ed, "0");
    assert_eq!(ed.pending_count(), Some(10));
}

/// **Dates, blocks and completion**, each against helix 25.07.1 or nvim
/// 0.12.5.
#[test]
fn counts_blocks_and_pinyin_after_the_review() {
    use yumete_cjk::KeyPreset;
    let text = |ed: &Editor| ed.current_buffer().text().to_string();
    // The count is the amount: helix `3 C-a` on `7` is `10`, on `23:59:59` a
    // time three minutes on; vim's count is the amount too.
    let bump = |start: &str, keys: &str, preset: KeyPreset| {
        let mut ed = typed(start);
        ed.set_key_preset(preset);
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.count = Some(3);
        ed.on_key(Key::Ctrl('a'));
        text(&ed)
    };
    assert_eq!(bump("7", "", KeyPreset::Helix), "10");
    assert_eq!(bump("23:59:59", "v7l", KeyPreset::Helix), "00:02:59");
    assert_eq!(bump("7", "", KeyPreset::Vim), "10");
    // A date at the edge of four-digit years still steps down.
    let mut ed = typed("9999-12-31");
    press(&mut ed, "ggv9l");
    ed.on_key(Key::Ctrl('x'));
    assert_eq!(text(&ed), "9999-12-30");

    // A block takes the column the cursor was aiming at (nvim: `af`).
    let mut ed = typed_vim("abcdef\nab\nabcdef\n");
    press(&mut ed, "llllj");
    ed.on_key(Key::Ctrl('v'));
    press(&mut ed, "jd");
    assert_eq!(text(&ed), "abcdef\na\naf\n");
    // vim's `$` sticks to the line end, past a short line.
    let mut ed = typed_vim("abcdef\nab\nabcdef\n");
    press(&mut ed, "llll");
    ed.on_key(Key::Ctrl('v'));
    press(&mut ed, "j$jd");
    assert_eq!(text(&ed), "abcd\nab\nabcd\n");
    let mut ed = typed_vim("abcdef\nab\nabcdef\n");
    press(&mut ed, "llllvj$jd");
    assert_eq!(text(&ed), "abcd\n");

    // `C-x` over a list typing opened asks again by hand, pinyin included.
    let mut ed = typed("在學習裏。xuexiing\n");
    ed.set_word_completion(4);
    ed.set_segmenter(Box::new(crate::DictionarySegmenter::new(
        [("學習".to_string(), 100)],
        1,
    )));
    press(&mut ed, "Go");
    press(&mut ed, "xuexi");
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    assert_eq!(labels(&ed), ["xuexiing"], "typing opened the Latin list");
    ed.on_key(Key::Ctrl('x'));
    assert_eq!(labels(&ed), ["xuexiing", "學習"]);
}

#[test]
fn alt_dot_repeats_the_last_find() {
    let mut ed = typed("a,b,c,d");
    press(&mut ed, "f,");
    assert_eq!(ed.cursor(), 1);
    ed.on_key(Key::Alt('.'));
    assert_eq!(ed.cursor(), 3);
    ed.on_key(Key::Alt('.'));
    assert_eq!(ed.cursor(), 5);
}

/// **全是空白的那一行，`gs` 回行首；全角空格也算空白**（照 helix 比出來的）。
///
/// `line_first_non_blank` 的註釋寫着「or the line start if the line is all
/// blanks or empty」。Warning: 走完所有空白就停，在只有空白的行上停的是**換行
/// 符**——站在換行符上 `selection()` 會把下一個字素也算進來，於是 `x` 選中兩行、
/// `xd` 把下面那一行一起刪了。helix 的 `goto_first_nonwhitespace_impl` 在那一行
/// 上原地不動。
///
/// 第二半：這是寫中文稿子的編輯器，不只認 ASCII 的空格和製表符——`　` 縮進的那一
/// 行和空格縮進的那一行，同一個鍵一個答案。
#[test]
fn the_first_non_blank_of_a_blank_line_is_the_line_start() {
    use crate::motion::line_first_non_blank;
    let rope = crate::Rope::from_str("first\n   \nthird\n");
    let blank = rope.line_to_char(1);
    assert_eq!(line_first_non_blank(&rope, blank), blank, "整行空白就不動");

    // 於是 `x` 只選中那一行，`xd` 只刪那一行。
    let mut ed = typed("first\n   \nthird\n");
    press(&mut ed, "2ggxd");
    assert_eq!(ed.current_buffer().rope().to_string(), "first\nthird\n");

    // 全角空格也是空白。
    let rope = crate::Rope::from_str("first\n\u{3000}\u{3000}中文\n");
    let line = rope.line_to_char(1);
    assert_eq!(
        line_first_non_blank(&rope, line),
        line + 2,
        "兩個全角空格之後纔是第一個字"
    );

    // 空行同理，而且不許越到下一行去。
    let rope = crate::Rope::from_str("a\n\nb\n");
    let empty = rope.line_to_char(1);
    assert_eq!(line_first_non_blank(&rope, empty), empty);
}

/// **`f`/`t` 的數目是「第 n 個」，重複要往前挪一個，不夠就整個不動**
/// （拿 nvim 量出來的）。
///
/// 三件事都不能靠「把這一支叫 n 遍」做，那對 `f`/`t` 一件都不對：每一趟都從上一
/// 個落點重新下錨（`2f,` 選的會是第一個逗號到第二個）；`t` 落在目標前一格，再叫
/// 一遍又配上同一個目標（`;` 永遠不前進，`tdtd` 的第二下把第一下選中的收成一點）；
/// 數目超出的時候留下走成的那幾跳（`d9f,` 默默吃掉三十二個字）。
#[test]
fn a_count_on_find_is_the_nth_and_a_repeat_moves_on() {
    let col = |keys: &str| {
        let mut ed = typed("a,b,c,d,e\n");
        press(&mut ed, keys);
        ed.sel.head()
    };
    // 0 起算；逗號在 1、3、5、7。Under the helix keymap `t` steps off the
    // comma right next to it, as helix's does (measured: 2, 4, 6); vim's
    // stays put, and the vim half is below.
    assert_eq!(col("t,"), 2, "t,");
    assert_eq!(col("2t,"), 4, "2t,");
    assert_eq!(col("3t,"), 6, "3t,");
    assert_eq!(col("f,"), 1, "f,");
    assert_eq!(col("2f,"), 3, "2f, 是第二個逗號");
    assert_eq!(col("9f,"), 0, "只有四個逗號，整個動作不動");

    // Warning: **重複那一鍵兩套不同**，而這是寫下來的：helix 的 `;` 是「收成一點」，
    // 重複走 `A-.`；vim 的 `;` 纔是重複（`Editor::cmd_repeat_find`）。所以這一段分兩邊問。
    let mut ed = typed("a,b,c,d,e\n");
    press(&mut ed, "t,");
    ed.on_key(Key::Alt('.'));
    assert_eq!(ed.sel.head(), 4, "helix：A-. 要前進");
    ed.on_key(Key::Alt('.'));
    assert_eq!(ed.sel.head(), 6, "再一下");

    let mut ed = typed("a,b,c,d,e\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "t,;");
    assert_eq!(ed.sel.head(), 2, "vim：; 要前進");
    press(&mut ed, ";");
    assert_eq!(ed.sel.head(), 4, "再一下");

    // 帶算子的那一路（vim）同樣。最後一條是會吃字的那一條。
    let vim = |keys: &str| {
        let mut ed = typed("a,b,c,d,e\n");
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        press(&mut ed, keys);
        ed.current_buffer().rope().to_string()
    };
    assert_eq!(vim("d2f,"), "c,d,e\n");
    assert_eq!(vim("d3f,"), "d,e\n");
    assert_eq!(vim("d2t,"), ",c,d,e\n");
    assert_eq!(vim("d9f,"), "a,b,c,d,e\n", "數目不夠就一個字都不許動");
}

#[test]
fn normal_motions_move_the_cursor() {
    let mut ed = Editor::new();
    // Set up two lines via insert mode.
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "中x\nabc");
    ed.on_key(Key::Esc);

    // gg (goto mode) to the top.
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    assert_eq!(ed.cursor(), 0);

    // l moves over the wide "中" (one grapheme, one char, width 2).
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.cursor(), 1);
    assert_eq!(ed.cursor_visual_column(), 2);

    // j keeps the visual column: column 2 on "abc" is after "ab" (char 5).
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.cursor_line(), 1);
    assert_eq!(ed.cursor_visual_column(), 2);

    // gh / gl to line start / end on the second line.
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('h'));
    assert_eq!(ed.cursor(), 3);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('l'));
    // On the `c`, which is 5 — **not** 6, which is one past the last
    // character (#382). An assertion must catch that, not write it down.
    assert_eq!(ed.cursor(), 5);

    // ge goes to the start of the last line.
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('e'));
    assert_eq!(ed.cursor_line(), 1);
}

#[test]
fn find_char_moves_and_selects_within_the_line() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "hello world");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g')); // cursor at 0

    // f + 'w' jumps to the 'w' of "world" (char index 6) and selects
    // through it — `f` is inclusive, so `f。d` takes the 。 with it.
    ed.on_key(Key::Char('f'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.cursor(), 6);
    assert_eq!(ed.selection(), (0, 7));

    // `t` is the table group, in every mode — there is no vi till here, and
    // with the verb last (`f，d`) it would be one keystroke from `f` anyway.

    // A missing target reports and does not move.
    let was = ed.cursor();
    ed.on_key(Key::Char('f'));
    ed.on_key(Key::Char('z'));
    assert_eq!(ed.cursor(), was);
    assert!(!ed.status().is_empty());
}

/// **The paragraph actions go a paragraph**, not a line: helix's keys are
/// `]p` and `[p`, not `gj`/`gk`.
#[test]
fn the_paragraph_actions_go_a_paragraph() {
    let mut a = typed("one\ntwo\n\nthree\nfour\n");
    let mut b = typed("one\ntwo\n\nthree\nfour\n");
    press(&mut a, "gg");
    press(&mut b, "gg");
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("Q".to_string(), "goto_next_paragraph".to_string());
    a.set_key_aliases(aliases);
    a.on_key(Key::Char('Q'));
    press(&mut b, "]p");
    assert_eq!(a.cursor(), b.cursor());
    assert_ne!(a.cursor_line(), 1, "not one line down");
}

#[test]
fn a_count_before_f_finds_the_nth_occurrence() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "a.b.c.d")
        .expect("the fixture buffer is writable");
    // `3f.` is the third dot, not the first — the count belongs to the `f`,
    // which has already spent it by the time the target arrives.
    type_keys(&mut ed, "3f.");
    assert_eq!(ed.cursor(), 5);
    type_keys(&mut ed, "gg");
    type_keys(&mut ed, "f.");
    assert_eq!(ed.cursor(), 1);
}

#[test]
fn a_count_before_gg_is_a_line_number() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "一\n二\n  三\n四\n")
        .expect("the fixture buffer is writable");
    // `3gg` lands on the first non-blank of line 3, past its indent.
    type_keys(&mut ed, "3gg");
    assert_eq!(ed.cursor_line(), 2);
    assert_eq!(ed.cursor(), 6);
    // A bare `gg` is still the top of the file.
    type_keys(&mut ed, "gg");
    assert_eq!(ed.cursor(), 0);
    // Past the end clamps rather than doing nothing.
    type_keys(&mut ed, "99gg");
    assert_eq!(ed.cursor_line(), 3);
}

/// `h` and `l` walk the **page**, not the line: off the end of one line is
/// the start of the next, and back again. A reader proof-reading a novel
/// steps character by character through a paragraph, and a line break is
/// not a wall they asked for.
#[test]
fn stepping_sideways_crosses_the_line_break() {
    let mut ed = typed("甲乙\n丙丁\n");
    let line = |e: &Editor| {
        let rope = e.current_buffer().rope();
        rope.char_to_line(e.sel.head())
    };
    assert_eq!(line(&ed), 0);
    for _ in 0..3 {
        ed.on_key(Key::Char('l'));
    }
    assert_eq!(line(&ed), 1, "three steps off a two-character line");
    assert_eq!(ed.sel.head(), ed.current_buffer().rope().line_to_char(1));

    ed.on_key(Key::Char('h'));
    assert_eq!(line(&ed), 0, "and back over the break");
    for _ in 0..3 {
        ed.on_key(Key::Char('h'));
    }
    assert_eq!(ed.sel.head(), 0, "the top of the file is where it stops");
}

/// **A find with nothing to find looks once** (#318).
#[test]
fn a_huge_count_on_f_costs_one_look_when_the_character_is_not_there() {
    let dir = tmp().join(format!("yumete-find-count-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("long.txt");
    std::fs::write(&path, format!("{}\n", "雪".repeat(20_000))).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    let started = std::time::Instant::now();
    press(&mut ed, "1000000fZ");
    assert_eq!(ed.sel.head(), 0, "there is no Z on the line");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "one look, not a million: {:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **vim 的 `H`/`M`/`L` 是屏幕的頂/中/底**。
///
/// ⚠ 「句子是寫小說按得最多的單位」不是不讓的理由（§5.94）：一個鍵都没丟，vim 的
/// 句子動作本來就是 `(`/`)`。
#[test]
fn the_vim_hml_go_to_the_screen() {
    let mut ed = typed_vim(
        &(0..40)
            .map(|n| format!("第{n:02}行。\n"))
            .collect::<String>(),
    );
    // 屏幕畫了哪一段是前端交的——這裏自己交，同 `gw` 那幾格測試。
    let rope = ed.current_buffer().rope().clone();
    let from = rope.line_to_char(10);
    let to = rope.line_to_char(30);
    ed.set_page_span(from, to);
    ed.goto_line(20);
    let at = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.sel.head());
    press(&mut ed, "H");
    assert_eq!(at(&ed), 10, "屏幕頂");
    press(&mut ed, "L");
    assert_eq!(at(&ed), 29, "屏幕底");
    press(&mut ed, "M");
    assert_eq!(at(&ed), 19, "屏幕中");
    // 數目是「從那一邊數第幾行」，同 vim（`:h H`）。
    press(&mut ed, "3H");
    assert_eq!(at(&ed), 12, "頂上數第三行");
    press(&mut ed, "3L");
    assert_eq!(at(&ed), 27, "底下數第三行");

    // **算子接得住它，整行整行地取**（§5.97 補的）。`dL` 從光標那一行吃到屏幕底。
    let page = |ed: &mut Editor| {
        let rope = ed.current_buffer().rope().clone();
        ed.set_page_span(rope.line_to_char(10), rope.line_to_char(30));
    };
    let mut ed = typed_vim(
        &(0..40)
            .map(|n| format!("第{n:02}行。\n"))
            .collect::<String>(),
    );
    page(&mut ed);
    ed.goto_line(20);
    press(&mut ed, "dL");
    let left = ed.current_buffer().text().to_string();
    assert!(!left.contains("第19行。"), "第 19 行（光標那一行）吃掉了");
    assert!(!left.contains("第29行。"), "一直吃到屏幕底那一行");
    assert!(
        left.contains("第18行。") && left.contains("第30行。"),
        "兩頭之外一行不動"
    );

    // 往上也一樣，而且 `dH` 不是「刪一句」——句子那一對在 `(`/`)` 上。
    let mut ed = typed_vim(
        &(0..40)
            .map(|n| format!("第{n:02}行。\n"))
            .collect::<String>(),
    );
    page(&mut ed);
    ed.goto_line(20);
    press(&mut ed, "dH");
    let left = ed.current_buffer().text().to_string();
    assert!(left.contains("第09行。"), "屏幕頂之上一行不動");
    assert!(
        !left.contains("第10行。") && !left.contains("第19行。"),
        "從屏幕頂吃到光標那一行"
    );
    assert!(left.contains("第20行。"), "光標下面那一行留着");

    // 還没畫過一幀的時候整個動作失敗，不許拿整份檔當屏幕。
    let mut ed = typed_vim("一\n二\n三\n");
    ed.goto_line(2);
    press(&mut ed, "dL");
    assert_eq!(
        ed.current_buffer().text(),
        "一\n二\n三\n",
        "没有視口就什麼都不做"
    );

    // 句子還在：vim 的句子動作是 `(`/`)`。
    let mut ed = typed_vim("一句。二句。三句。\n");
    press(&mut ed, ")");
    assert!(ed.selection().1 > 1, "`)` 還是下一句");

    // **helix 的 `gt`/`gc`/`gb` 走光標，兩套鍵位下都在**。Warning: 和 `z` 那一層
    // 反着：`zt` 挪視窗，`gt` 挪光標。
    let mut ed = typed(
        &(0..40)
            .map(|n| format!("第{n:02}行。\n"))
            .collect::<String>(),
    );
    let rope = ed.current_buffer().rope().clone();
    ed.set_page_span(rope.line_to_char(10), rope.line_to_char(30));
    ed.goto_line(20);
    let at = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.sel.head());
    press(&mut ed, "gt");
    assert_eq!(at(&ed), 10, "屏幕頂");
    press(&mut ed, "gb");
    assert_eq!(at(&ed), 29, "屏幕底");
    press(&mut ed, "gc");
    assert_eq!(at(&ed), 19, "屏幕中");
    press(&mut ed, "3gt");
    assert_eq!(at(&ed), 12, "頂上數第三行");

    // Warning: **helix 鍵位下 `H`/`L` 照舊是句子**——那一端的 `H`/`L` 本來就不是
    // 屏幕位置，而 #404 把句子放在那裏是這個倉自己的事。
    let mut ed = typed("一句。二句。三句。\n");
    press(&mut ed, "ggL");
    assert_eq!(ed.selection(), (0, 3), "helix：還是一句");
}

/// **vim 鍵位下光標不停在換行符上**（十三條的第 9 條）。
///
/// 規劃在 §5.85，四條守衛都在 [`Editor::keep_off_the_newline`] 的文檔裏。神諭掃完
/// 只剩 9 格不同；檔尾那條虛行上一格都不差。
#[test]
fn the_vim_caret_never_rests_on_a_line_break() {
    let vim = |text: &str, steps: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed
    };
    // 第二下 `x` 不把下一行接上來。
    // Warning: **行末那一鍵在 vim 鍵位下是 `$`**：`gh`/`gl` 那兩個字母在那一套裏
    // 按不出來，vim 自己也是這麽拼的。
    let ed = vim("abc\ndef\n", "$xx");
    assert_eq!(ed.current_buffer().text(), "a\ndef\n", "不許吃掉換行");
    // 走到行尾就停在最後一個字上，再走不出去。
    let ed = vim("abc\ndef\n", "lllll");
    assert_eq!(ed.sel.head(), 2, "停在 c 上");
    // **檔尾那條虛行**：以換行結尾的檔，rope 多數一行，vim 没有它。
    let ed = vim("abc\ndef\n", "jjj");
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.sel.head()),
        1,
        "下不到第三行"
    );
    // 空行上停在換行符上——没別的地方可去，照 vim。
    let ed = vim("abc\n\ndef\n", "j");
    assert_eq!(ed.sel.head(), 4, "空行就是那個換行符");
    // **插入態不夾**，不然 `A` 到不了行尾之後。
    let mut ed = vim("abc\n", "A");
    press(&mut ed, "d");
    assert_eq!(ed.current_buffer().text(), "abcd\n");
    // **`V` 選的整行不夾**：那一段含換行，夾了 `Vd` 會留下空行。
    let ed = vim("一\n二\n三\n", "Vd");
    assert_eq!(ed.current_buffer().text(), "二\n三\n", "整行連換行一起走");
    // Warning: **helix 鍵位一個字都不動**——那一端的選區本來就含換行符，光標停得上去。
    // `x` 選整行（連換行），`;` 收成一點就落在那個換行符上。
    let mut ed = typed("abc\ndef\n");
    press(&mut ed, "ggx;");
    assert_eq!(ed.sel.head(), 3, "helix：光標就停在換行符上");
    // Warning: **`V` 之後不動手就走，那個「整行」旗標不許把夾這件事關掉**。它只在
    // `d`/`c`/`y` 幾個 arm 裏花掉，所以守衛問的是「**現在**還是不是整行可視
    // 選區」，不是光看旗標。
    let mut ed = typed("abc\ndef\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggV");
    ed.on_key(Key::Esc);
    press(&mut ed, "$");
    assert_eq!(ed.sel.head(), 2, "夾還在管事");
}

/// **不帶數的 `G` 隨鍵位**（與 helix 對齊）。
///
/// helix 的 `G` 是 `goto_line`，不帶數就不動（`ge` 纔是末行）；vim 的 `G` 是末行。
/// 量這一條起點不許在第 1 行，不然「不動」和「去第 1 行」分不開。
#[test]
fn a_bare_g_is_the_last_line_only_under_the_vim_keymap() {
    let line_of = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.sel.head());
    // helix 鍵位：`jG` 停在第二行，和 `j` 一樣。
    // (The flavour's `bare_g_last_line` takes it to the last line; off,
    // helix's.)
    let mut ed = typed("a\nb\nc\nd\n");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    press(&mut ed, "ggj");
    let after_j = ed.sel.head();
    press(&mut ed, "G");
    assert_eq!(ed.sel.head(), after_j, "helix：不帶數的 G 不動");
    // 帶數的照走。
    press(&mut ed, "3G");
    assert_eq!(line_of(&ed), 2, "helix：3G 去第三行");
    press(&mut ed, "ge");
    assert_eq!(line_of(&ed), 3, "helix：ge 纔是末行");
    // vim 鍵位：末行。
    let mut ed = typed("a\nb\nc\nd\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggjG");
    assert_eq!(line_of(&ed), 3, "vim：G 去末行");
}

/// **vim 的 `(`/`)`/`_`**。
///
/// helix 鍵位下 `(`/`)` 是「換主選區」，而 vim 的手按的是上一句/下一句。helix 鍵位
/// 下句子在 `H`/`L` 上（#404），vim 鍵位下那三個鍵讓給了屏幕的頂/中/底（§5.94），
/// 所以 vim 這一端只有這一對走句子。`_` 是「這一行」的另一個拼法（`:h _`）：`d_`
/// 就是 `dd`。
#[test]
fn vim_sentences_and_the_underscore_line() {
    let vim = |text: &str, steps: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed.current_buffer().text().to_string()
    };
    // `d)` 吃到下一句，`d(` 往回。
    assert_eq!(vim("一句。二句。三句。\n", "d)"), "二句。三句。\n");
    // **`)` 停在下一句的頭一格，同 vim**（§5.97）。句子動作有兩種讀法：「選中一
    // 句」（#404，helix 鍵位下的 `H`/`L` 要的正是它，停在這一句的末一格）與跳轉
    // （vim 的 `)`）。兩種讀法並存（B3，`w` 是同一個分法），vim 這一支問的是跳轉。
    assert_eq!(vim("一句。二句。三句。\n", "))d("), "一句。三句。\n");
    // 不帶動詞的 `)` 是跳轉，落在下一句的頭一格，不選中任何東西。
    let mut ed = typed("一句。二句。\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg)");
    // 一格寬，就是「光標站在那裏」在這個模型裏的樣子（没有選中一段）。
    assert_eq!(ed.selection(), (3, 4), ") 跳到下一句的頭一格");
    // **句子跨行，一段之內一直走**（§5.97，拿 nvim 逐欄量的）。不是每一行的頭一個
    // 非空白都開一句——那樣 `d)` 停在行末，過不去下一行。
    assert_eq!(vim("一行\n二行\n\n下一段\n", "d)"), "\n下一段\n");
    // 段落邊界也是句子邊界：空行就是 `)` 的落點。
    assert_eq!(vim("一行\n\n下一段\n", "d)"), "\n下一段\n");
    // `d_` ＝ `dd`，`2d_` ＝ 兩行。
    assert_eq!(vim("一\n二\n三\n", "d_"), "二\n三\n");
    assert_eq!(vim("一\n二\n三\n", "2d_"), "三\n");
    assert_eq!(vim("一\n二\n三\n", "y_jp"), "一\n二\n一\n三\n");
}

/// **vim 的段落斷在空行上，這個編輯器的段落是一行**。
///
/// 兩個定義都對，各對各的鍵位：中文手稿一段一行、開了自動換行之後 `j`/`k` 走的
/// 是視覺行，所以 helix 這一端的「一段」只能是邏輯行；vim 没有自動換行，它的一
/// 段是空行隔開的那一叢（`:h paragraph`）。不分的話 `d}` 對 nvim 184 格全不一樣。
/// 同一支還釘住三件拿 nvim 量出來的規矩。
#[test]
fn vim_paragraphs_break_on_blank_lines() {
    let vim = |text: &str, steps: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed.current_buffer().text().to_string()
    };
    // `}` 走到空行上，而不是下一行上。
    assert_eq!(vim("一行\n二行\n\n下一段\n", "d}"), "\n下一段\n");
    // helix 鍵位下一段仍是一行：`}` 選中的到第一行為止，刪掉只少一行。
    let mut ed = typed("一行\n二行\n\n下一段\n");
    press(&mut ed, "gg}d");
    assert_eq!(
        ed.current_buffer().text(),
        "二行\n\n下一段\n",
        "helix: 一段就是一行"
    );
    // 只有空白的一行不算邊界（nvim 實測：`a\n   \nb\nc` 上 `}` 直接走到檔尾）。
    assert_eq!(vim("一行\n  \n二行\n", "d}"), "");
    // 數目走不完，整個動作不做：只有一個空行的時候 `d3}` 一個字都不刪。
    assert_eq!(vim("一行\n\n下一段\n", "d3}"), "一行\n\n下一段\n");
    // 第一行上 `{` 退到檔首，第二下退不動——所以 `d2{` 什麼都不做。
    assert_eq!(vim("一行\n\n下一段\n", "lld2{"), "一行\n\n下一段\n");
    assert_eq!(vim("一行\n\n下一段\n", "lld{"), "行\n\n下一段\n");
    // **動不了的動作把動詞一起廢掉**：第一行上 `k` 在 vim 裏是一聲響，`dk` 不刪。
    assert_eq!(vim("一\n二\n三\n", "dk"), "一\n二\n三\n");
    assert_eq!(vim("一\n二\n三\n", "jdk"), "三\n");
}

/// **A count, written where vim writes it** (#428).
///
/// Three places: before the operator (`3dw`), after it (`d3w`), and both at
/// once (`2d3w`, which vim multiplies). Warning: The word ones are the reason
/// `{n}` exists: `3w` here is the *third* word, not three words, so the
/// expansion extends the selection and the count has to land on the `w`
/// rather than on the `v` that opens it.
#[test]
fn a_count_goes_before_a_vim_sequence_inside_it_or_both() {
    let vim = || {
        let mut ed = typed("one two three four five six seven eight\n");
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    let text = |ed: &Editor| ed.current_buffer().text();

    let mut ed = vim();
    press(&mut ed, "dw");
    assert_eq!(
        text(&ed),
        "two three four five six seven eight\n",
        "one word"
    );

    let mut ed = vim();
    press(&mut ed, "3dw");
    assert_eq!(
        text(&ed),
        "four five six seven eight\n",
        "three, counted first"
    );

    let mut ed = vim();
    press(&mut ed, "d3w");
    assert_eq!(
        text(&ed),
        "four five six seven eight\n",
        "three, counted after `d`"
    );

    let mut ed = vim();
    press(&mut ed, "2d3w");
    assert_eq!(text(&ed), "seven eight\n", "six: vim multiplies the two");

    // A count written inside a sequence that turns out not to be one goes to
    // whatever follows it, rather than to the keys that were held.
    let mut ed = vim();
    press(&mut ed, "10w");
    assert_eq!(
        text(&ed),
        "one two three four five six seven eight\n",
        "`w` only moves"
    );

    // …and line-wise counts, which were already right, stay right.
    let mut ed = typed("一\n二\n三\n四\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg3dd");
    assert_eq!(ed.current_buffer().text(), "四\n", "three lines");
}

/// **`Enter`、`+`、`-`：下一行，從它的字開始**（B4）。
#[test]
fn enter_and_plus_go_to_the_next_lines_first_word() {
    let mut ed = typed("alpha\n    indented\nthird\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    let line_col = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.cursor());
        (line, ed.cursor() - rope.line_to_char(line))
    };
    ed.on_key(Key::Enter);
    assert_eq!(line_col(&ed), (1, 4), "縮進之後的第一個字");
    press(&mut ed, "-");
    assert_eq!(line_col(&ed), (0, 0));
    press(&mut ed, "+");
    assert_eq!(line_col(&ed), (1, 4), "`+` 是同一個動作");
}

/// **vim 一致性語料** — 判準抄自 vim 自己的文檔（`:h word-motions`、`:h cw`）。
#[test]
fn vim_conformance() {
    let case = |text: &str, keys: &str| -> String {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    let cursor = |text: &str, keys: &str| -> usize {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.cursor()
    };
    let mut bad: Vec<String> = Vec::new();
    let mut check = |what: &str, got: String, want: &str| {
        if got != want {
            bad.push(format!("{what}\n     得到 {got:?}\n     應是 {want:?}"));
        }
    };

    // ① w 落在下一個詞的頭上
    let at = cursor("alpha beta gamma\n", "w");
    check("① w 落點（應是 beta 的 b）", at.to_string(), "6");
    // ② dw 在行末不跨行（:h word-motions）
    check(
        "② dw 行末",
        case("alpha beta\n  indented\n", "wdw"),
        "alpha \n  indented\n",
    );
    // ③ cw 當 ce 用（:h cw）
    check("③ cw 不吃空白", case("alpha beta\n", "cwX"), "X beta\n");
    // ④ dw 從詞中間只刪後半截
    check("④ dw 詞中", case("alpha beta\n", "lldw"), "albeta\n");
    // ⑤ dd 帶走換行，cc 留着
    check("⑤ dd", case("one\ntwo\n", "dd"), "two\n");
    check("⑤ cc", case("one\ntwo\n", "ccX"), "X\ntwo\n");
    // ⑥ x 一個字，3x 三個
    check("⑥ x", case("abcdef\n", "x"), "bcdef\n");
    check("⑥ 3x", case("abcdef\n", "3x"), "def\n");
    // ⑦ 行與文件
    check("⑦ d$", case("alpha beta\n", "lld$"), "al\n");
    check("⑦ d0", case("alpha beta\n", "lld0"), "pha beta\n");
    check("⑦ dG", case("one\ntwo\nthree\n", "jdG"), "one\n");
    // ⑧ f 含落點，t 停在前一格
    check("⑧ df,", case("a,b,c\n", "df,"), "b,c\n");
    check("⑧ dt,", case("a,b,c\n", "dt,"), ",b,c\n");
    // ⑨ 文本對象
    check("⑨ diw", case("alpha beta\n", "diw"), " beta\n");
    check("⑨ daw", case("alpha beta\n", "daw"), "beta\n");
    check("⑨ di(", case("say (hi) now\n", "wdi("), "say () now\n");
    // ⑩ V 之後 j 擴選
    check("⑩ Vjd", case("one\ntwo\nthree\n", "Vjd"), "three\n");

    // ⑪ `h`/`l` 也是動作（B5）。少了它們，`dl`、`d3l`、`yl`、`c2h` 這些每天都按
    //    的鍵全部落在地上——動作表裏没有，操作符就等不到東西。
    check("⑪ dl", case("abc\n", "dl"), "bc\n");
    check("⑪ d3l", case("abcdef\n", "d3l"), "def\n");
    check("⑪ dh", case("abc\n", "lldh"), "ac\n");
    check("⑪ c2l", case("abcdef\n", "c2lX"), "Xcdef\n");
    // Warning: **前後不對稱，而那是 vim 自己的規矩。** `l` 停在行末的最後一格上還是
    // 要取走那一格（`dl` 就是 `x`），`h` 停在第 0 欄卻什麽都不做——向後的區間
    // 是「從目標到光標自己那一格」，目標没動就成了「取走我後面那一格」，而後面
    // 什麽都没有。
    check("⑪ dl 在行末不吃換行", case("ab\ncd\n", "ldl"), "a\ncd\n");
    check("⑪ dh 在行首什麽都不做", case("ab\ncd\n", "dh"), "ab\ncd\n");

    // ⑫ 段落對象（B5）。Warning: **一段是幾「行」不是幾個字**：當普通區間交給刀
    //    子的話，`dip` 取走那幾行的正文卻把換行留下，原地多出兩個空行。它走
    //    `dd`/`cc` 那條路——`d` 帶走末尾那個換行，`c` 留着。
    let para = "aa\n\nbb\ncc\n\ndd\n";
    check("⑫ dip", case(para, "jjdip"), "aa\n\n\ndd\n");
    check("⑫ dap 連下面的空行一起", case(para, "jjdap"), "aa\n\ndd\n");
    check("⑫ cip 留着行", case(para, "jjcipX"), "aa\n\nX\n\ndd\n");
    // 光標停在空行上，那一段就是那幾個空行——vim 自己的規矩。
    check("⑫ dip 在空行上", case("aa\n\n\nbb\n", "jdip"), "aa\nbb\n");
    // 開頭那一段没有上面的空行可借，就取下面的。
    check("⑫ dap 首段", case("aa\nbb\n\ncc\n", "dap"), "cc\n");

    // ⑬ **動不了算不算數，問的是動作的類**（拿 nvim 逐欄量出來的，
    //    `:h exclusive`）：排他的落在原處就是零寬，整個不做；包含的落在原處就是
    //    你站的那一格；整行的落在原處就是這一行。
    check("⑬ d^ 已在首個非空白上", case("abc\n", "d^"), "abc\n");
    check("⑬ d0 在第 1 欄", case("abc\n", "d0"), "abc\n");
    check("⑬ db 在檔首", case("abc\n", "db"), "abc\n");
    check("⑬ dT, 緊貼逗號後面", case("a,bc\n", "lldT,"), "a,bc\n");
    check("⑬ d$ 在行末那一格", case("abc\n", "lld$"), "ab\n");
    check("⑬ dgg 在第 1 行", case("one\ntwo\n", "dgg"), "two\n");
    // 帶着動詞的 `l` 可以落到行末的後面一格，所以 `d2l` 在倒數第二格上刪兩個。
    check("⑬ d2l 到行末", case("abc\n", "ld2l"), "a\n");

    // ⑭ **`cw` 不是 `ce`**（`:h cw`）：換的是**所在**那一段的末尾，而 `e` 站在詞
    //    的最後一格上會跳到下一個詞去。數目只管最後那一個詞。
    check(
        "⑭ cw 在詞的最後一格",
        case("alpha beta\n", "4lcwX"),
        "alphX beta\n",
    );
    check("⑭ cw 在標點上", case("a, b\n", "lcwX"), "aX b\n");
    check("⑭ c2w", case("alpha beta, c\n", "c2wX"), "X, c\n");

    // ⑮ **`;` 和 `,` 是動作**（`:h ;`）：`d;` 把剛纔那個 `f`/`t` 再做一遍。
    check("⑮ f, 之後 d;", case("a,b,c,d\n", "f,d;"), "ac,d\n");
    check(
        "⑮ t, 之後 d; 跳過貼着的那一個",
        case("a,b,c,d\n", "t,d;"),
        ",c,d\n",
    );
    check("⑮ f, 兩下之後 d,", case("a,b,c,d\n", "f,;d,"), "a,c,d\n");
    // 往回的 `F`/`T` 是排他的，退不動就整個不做。
    check("⑮ f, 之後 d,", case("a,b,c,d\n", "f,d,"), "a,b,c,d\n");
    check("⑮ d2; 没有第二個", case("a,b\n", "f,d2;"), "a,b\n");

    // ⑯ **`ge` 在 vim 鍵位下是 vim 的 `ge`**（照參考實現）：往回到上一個詞的末
    //    尾，而且是**包含**的——連光標自己那一格一起取。
    check(
        "⑯ dge 從空白上",
        case("alpha beta\n", "5ldge"),
        "alphbeta\n",
    );
    check("⑯ dge 在詞中", case("alpha beta\n", "ldge"), "pha beta\n");
    check(
        "⑯ dge 在檔首什麽都不做",
        case("alpha beta\n", "dge"),
        "alpha beta\n",
    );
    // 逗號自己是一個詞，`ge` 停在它上面；`gE` 把 `beta,` 當一個 WORD，退到 alpha。
    check(
        "⑯ ge 的落點",
        cursor("alpha beta, gamma\n", "10lge").to_string(),
        "9",
    );
    check(
        "⑯ gE 跳過標點",
        cursor("alpha beta, gamma\n", "10lgE").to_string(),
        "4",
    );

    // ⑰ **vim 鍵位下光標坐不到換行上**（`:h l`）。helix 鍵位照舊走一頁，那是
    //    `h`/`l` 那一條有意的偏離。
    check(
        "⑰ l 停在最後一個字上",
        case("ab\ncd\n", "lllllx"),
        "a\ncd\n",
    );
    check("⑰ h 停在第 1 欄", case("ab\ncd\n", "jhhhhx"), "ab\nd\n");

    assert!(
        bad.is_empty(),
        "vim 語料紅了 {} 條：\n  {}",
        bad.len(),
        bad.join("\n  ")
    );
}

/// **vim 下獨立的 `f` 是跳轉，不是選擇**。
///
/// B3 的規矩是「獨立的動作讀光標、命令裏的動作讀跨度」，`w B e { } H L` 與
/// `f F t T` 都照它——否則 vim 手指按 `f,` 跳過去，跳過的那一整段是選中的，再按
/// 一下 `~` 就把那一段全變了大寫。
#[test]
fn a_standalone_find_in_the_vim_preset_moves_the_caret_and_paints_nothing() {
    let mut ed = typed("alpha, beta\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    press(&mut ed, "f,");
    assert_eq!(ed.cursor(), 5, "f 跳到逗號上");
    // 一格就是「没選」——yumete 的光標自己佔一格。
    assert_eq!(ed.selection(), (5, 6), "而且什麽都没選");

    // helix 那一邊照舊：跳過去的那一段就是選中的那一段。
    let mut ed = typed("alpha, beta\n");
    press(&mut ed, "gg");
    press(&mut ed, "f,");
    let (a, b) = ed.selection();
    assert!(b > a, "helix 的 f 選中跳過的那一段，得到 {a}..{b}");
}

/// **vim's `{count}%`** (measured in vim 9.1 and nvim 0.12 on ten lines):
/// `50%` is line 5, `(count × lines + 99) / 100`; with an operator the far
/// line is left out, so `d50%` takes lines 1 to 4.
#[test]
fn vims_count_percent_goes_that_far_down_the_file() {
    let ten: String = (1..=10).map(|n| format!("line {n}\n")).collect();
    let mut ed = typed_vim(&ten);
    press(&mut ed, "50%");
    assert_eq!(ed.cursor_line(), 4, "line 5");
    press(&mut ed, "gg30%");
    assert_eq!(ed.cursor_line(), 2, "line 3");
    press(&mut ed, "gg101%");
    assert_eq!(ed.cursor_line(), 0, "over 100 does nothing");
    let left = |keys: &str| {
        let mut ed = typed_vim(&ten);
        press(&mut ed, keys);
        ed.current_buffer()
            .text()
            .lines()
            .map(|l| l.trim_start_matches("line ").to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    assert_eq!(left("d50%"), "5,6,7,8,9,10");
    assert_eq!(left("Gd50%"), "1,2,3,4,10");
    assert_eq!(
        left("jjjjd50%"),
        "1,2,3,4,5,6,7,8,9,10",
        "on the line itself, nothing"
    );
    assert_eq!(
        left("v50%d"),
        "ine 5,6,7,8,9,10",
        "Visual: charwise, to line 5"
    );
}

/// **行首是 tab 的時候 `j`/`k` 要落在同一列上**（例如 go 代碼的 tab 縮進）。
///
/// 一個 tab 在這個編輯器裏是**一格真字符 ＋ 一段畫出來的空白**（到下一個制表位，
/// `Editor::tab_stops_on_line`）。算目標列的那一支（`wrap::position`）把畫出來的那
/// 幾格算進去了，落點那一支（`wrap::char_at_column`）也要算——只數真字符的話，行首
/// 一個 tab（八格）就差七格，`j` 一下偏十四格：站在第三行第 15 列的 `e` 上按 `j`，
/// 落在第四行第 22 列的第二個 `=` 上，而不是第 15 列那個空格。
#[test]
fn j_keeps_its_column_on_a_tab_indented_line() {
    let mut ed =
        typed("func f() {\n\t// After tab.\n\treturn 0xFFFFFFFF\n    // After spaces.\n}\n");
    // 第二行，tab 之後第七個字——`// Afte` 的那個 `e`，螢幕上第 15 列。
    ed.goto_line(2);
    for _ in 0..6 {
        press(&mut ed, "l");
    }
    assert_eq!(ed.caret_in_line(), (1, 7), "站在 `e` 上");

    // 往下：第三行同一列，是 `return` 後面那個空格。
    press(&mut ed, "j");
    assert_eq!(ed.caret_in_line(), (2, 7), "同一列：`\\treturn` 後面那一格");
    assert_eq!(ed.char_at_cursor(), Some(' '));

    // 再往下：那一行用四個空格縮進，同一列是第 15 個字。
    press(&mut ed, "j");
    assert_eq!(ed.caret_in_line(), (3, 14), "空格縮進的行上也是第 15 列");

    // 原路走回去，一格不差。
    press(&mut ed, "k");
    assert_eq!(ed.caret_in_line(), (2, 7));
    press(&mut ed, "k");
    assert_eq!(ed.caret_in_line(), (1, 7), "回到那個 `e`");
}

/// **打字不許算目標列**（否則打一個字 75 毫秒）。
///
/// `sample` 指的是這一條路：`on_insert_key` → `refresh_goal_column` →
/// `wrap::position` → `line_rows_for_caret`，把整行的字素走一遍。所以打字只「忘掉」
/// 目標列，那一筆挪到真按 `j` 的那一下，付一次——而 `j`／`k` 的答案一個字不變，下面
/// 兩半各盯一半。
#[test]
fn typing_forgets_the_goal_column_instead_of_working_it_out() {
    let mut ed = typed("abcdefghijklmnop\nxy\nabcdefghijklmnop\n");
    press(&mut ed, "gg");
    press(&mut ed, "10l");
    // 動過光標，目標列是「還没算」——按 `j` 的那一下纔算。
    assert_eq!(ed.sel.goal(), None, "動完不算");
    press(&mut ed, "j");
    assert_eq!(ed.sel.goal(), Some(10), "`j` 現算一次並記住");
    // 插入態每一鍵都忘一次，而不是每一鍵算一次。
    press(&mut ed, "ix");
    assert_eq!(ed.sel.goal(), None, "打字只忘，不算");
    ed.on_key(Key::Esc);

    // 而 `j`／`k` 保得住那一列：短行夾到行尾，回到長行還是原來那一列。
    let column = |ed: &Editor| -> usize { ed.cursor_visual_column() + 1 };
    let mut ed = typed("abcdefghijklmnop\nxy\nabcdefghijklmnop\n");
    press(&mut ed, "gg");
    press(&mut ed, "10l");
    assert_eq!(column(&ed), 11);
    press(&mut ed, "j");
    assert_eq!(column(&ed), 3, "短行夾到它的行尾");
    press(&mut ed, "j");
    assert_eq!(column(&ed), 11, "回到長行還是第 11 列");
    press(&mut ed, "k");
    assert_eq!(column(&ed), 3);
    press(&mut ed, "k");
    assert_eq!(column(&ed), 11);
}

/// **狀態欄那個「字」數的是字素**。
///
/// 嚴格意義上 char 應該是 grapheme cluster 而不是 codepoint。`葛`＋U+E0100 是一個
/// 字：狀態欄的字號不從 1 跳到 3，和列數一致。
///
/// 長行那一枝走 [`crate::wrap::Widths`] 的字簇前綴索引（切點每 `BLOCK` 個字一條），
/// 所以這裏的靶子要比 `BLOCK` 長，不然走的是短行那一枝。
#[test]
fn the_caret_is_counted_in_graphemes_not_codepoints() {
    let ivs = "\u{845B}\u{E0100}";
    // 短行：索引根本不建。
    let mut ed = typed(&format!("{ivs}乙🙂丙\n"));
    press(&mut ed, "gg");
    assert_eq!(ed.cursor_grapheme(), 0, "行首");
    for want in [1, 2, 3] {
        press(&mut ed, "l");
        assert_eq!(ed.cursor_grapheme(), want, "走第 {want} 下 l");
    }
    // 而字符下標另算——內嵌 preedit 與 `drawn_runs` 要的是它。
    assert_eq!(
        ed.cursor_column(),
        4,
        "三個字素走完是第 4 個字符（異體字佔兩個）"
    );

    // 長行：過了 `BLOCK` 纔有索引，兩枝的答案要一樣。
    let long = format!("{}{ivs}甲\n", "文".repeat(crate::wrap::BLOCK + 500));
    let mut ed = loaded(&long);
    press(&mut ed, "gg");
    press(&mut ed, "gl");
    // 一行是 BLOCK+500 個「文」、一個異體字組、一個「甲」；`gl` 停在最後一個字上。
    assert_eq!(ed.cursor_grapheme(), crate::wrap::BLOCK + 501, "索引那一枝");
    assert_eq!(
        ed.cursor_column(),
        crate::wrap::BLOCK + 502,
        "字符下標比它多一個——異體字選擇符"
    );
}

/// **vim 鍵位：空行上的 `dd`／`dw`、空行上的 `p`、末行的 `yy`**（四條都拿
/// `nvim --clean` 逐格對過）。
///
/// - 空行上 `dd`／`dw` 刪得掉那一行：「段落在換行符上就不做」的閘是為 `D`（`d$`）
///   加的，`dd` 產生的正是同一形狀的段，不許一起被擋住。`dw` 另走 vim 排他的第一條
///   規矩（`:h exclusive`）：終點落在第 1 欄就退到上一行末尾、動作變成包含式——空
///   行上一個詞都沒走過，取的就是那個換行。
/// - 空行上 `p` 不許貼到**下一行**之後：定位用的 `end` 是排他的，空行上它正是下一
///   行的第一個字。
/// - 末行沒有終止符時 `yy` 也要取得到換行：貼回去那一支是靠「結尾有沒有換行」認整
///   行的。
#[test]
fn vim_keys_on_an_empty_line_and_at_the_end_of_the_file() {
    let book = "foo\n\nbar\n\nhello\n";
    let after = |text: &str, keys: &str| -> String {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    // 空行（第 2 行）上刪得掉。
    assert_eq!(after(book, "2Gdd"), "foo\nbar\n\nhello\n", "空行上的 `dd`");
    assert_eq!(after(book, "2Gdw"), "foo\nbar\n\nhello\n", "空行上的 `dw`");
    // 空行上 `p` 貼在**這一行**之後，不是下一行之後。
    assert_eq!(
        after(book, "yy2Gp"),
        "foo\n\nfoo\nbar\n\nhello\n",
        "空行上的 `p`"
    );
    // 末行沒有終止符：`yy` 取的仍是整行，`p` 另起一行。
    assert_eq!(
        after("foo\nbar", "Gyyp"),
        "foo\nbar\nbar",
        "末行的 `yy` ＋ `p`"
    );
    assert_eq!(
        after("foo\nbar", "yyGp"),
        "foo\nbar\nfoo",
        "貼到沒有終止符的末行後面"
    );
}

/// **helix's `f` runs on over line breaks, vim's does not, and the sentence
/// for 「not there」 names the stretch that was searched.**
#[test]
fn find_crosses_lines_under_helix_and_says_where_it_looked() {
    let mut ed = typed("ab\ncd\n");
    press(&mut ed, "fd");
    assert_eq!(
        ed.current_buffer().rope().char(ed.caret()),
        'd',
        "{}",
        ed.status()
    );
    assert_eq!(ed.cursor_line(), 1, "on the line below");

    let mut ed = typed("ab\ncd\n");
    press(&mut ed, "fq");
    assert_eq!(ed.status(), say!("find.no-such-character-ahead", 'q'));
    press(&mut ed, "jFq");
    assert_eq!(ed.status(), say!("find.no-such-character-behind", 'q'));

    let mut ed = typed("ab\ncd\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "fd");
    assert_eq!(ed.cursor_line(), 0, "vim's f stays on its line");
    assert_eq!(
        ed.status(),
        say!("find.no-such-character-on-this-line", 'd')
    );
}

/// **`d%`, `d+`, `d-` and `d<Enter>` under the vim keymap**, measured
/// against nvim: each is a motion.
#[test]
fn vim_operators_take_percent_plus_minus_and_enter() {
    // Off a bracket, `%` finds the first one along the line.
    let mut ed = typed_vim("a (b c) d\n");
    press(&mut ed, "ld%");
    assert_eq!(ed.current_buffer().rope().to_string(), "a d\n");
    let mut ed = typed_vim("a (b c) d\n");
    press(&mut ed, "lld%");
    assert_eq!(ed.current_buffer().rope().to_string(), "a  d\n");
    // The partner behind the cursor: from it to the cursor, nothing further.
    let mut ed = typed_vim("a(b\nx)y\n");
    press(&mut ed, "jd%");
    assert_eq!(ed.current_buffer().rope().to_string(), "a)y\n");
    // And `%` itself, measured the same way; helix's `mm` does not move.
    let mut ed = typed_vim("call(foo, \"bar\") end\n");
    press(&mut ed, "%iZ");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "call(foo, \"bar\"Z) end\n"
    );
    let mut ed = typed("call(foo, \"bar\") end\n");
    press(&mut ed, "ggmmiZ");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "Zcall(foo, \"bar\") end\n"
    );
    for (keys, enter) in [("d+", false), ("jd-", false), ("d", true)] {
        let mut ed = typed_vim("one\ntwo\nthree\nfour\n");
        press(&mut ed, keys);
        if enter {
            ed.on_key(Key::Enter);
        }
        assert_eq!(
            ed.current_buffer().rope().to_string(),
            "three\nfour\n",
            "{keys}"
        );
    }
}

/// **vim's `w` and `b` stop on an empty line** (measured in nvim).
#[test]
fn vim_word_motions_stop_on_an_empty_line() {
    for (keys, want) in [
        ("wwwiZ", "one two three\nZ\nfour five\n"),
        ("wwwwiZ", "one two three\n\nZfour five\n"),
        ("jjbiZ", "one two three\nZ\nfour five\n"),
    ] {
        let mut ed = typed_vim("one two three\n\nfour five\n");
        press(&mut ed, keys);
        assert_eq!(ed.current_buffer().rope().to_string(), want, "{keys}");
    }
}

/// **vim's `H` `M` `L` keep the column**: nvim's default is 'nostartofline',
/// so the cursor keeps the column it wants, `$`'s end of line too; helix's
/// `gt` `gc` `gb` go to the first non-blank.
#[test]
fn vims_h_m_l_keep_the_column() {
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
    let view = |ed: &mut Editor| {
        let rope = ed.current_buffer().rope().clone();
        ed.set_page(10, 80);
        ed.set_page_span(rope.line_to_char(14), rope.line_to_char(24));
        ed.page_inset(Some(5), false, 9, 0);
    };
    let mut ed = typed_vim(&text);
    press(&mut ed, "20G8l");
    view(&mut ed);
    press(&mut ed, "H");
    assert_eq!(at(&ed), (15, 9), "nvim: 15,9 on an indented line");
    view(&mut ed);
    press(&mut ed, "M");
    assert_eq!(at(&ed), (19, 9));
    view(&mut ed);
    press(&mut ed, "L");
    assert_eq!(at(&ed), (24, 9));
    press(&mut ed, "20G$");
    view(&mut ed);
    press(&mut ed, "H");
    assert_eq!(at(&ed), (15, 23), "the end of line");
    press(&mut ed, "20G08lj");
    assert_eq!(at(&ed), (21, 2), "a short line");
    view(&mut ed);
    press(&mut ed, "H");
    assert_eq!(at(&ed), (15, 9), "the column it wanted");

    let mut ed = typed(&text);
    press(&mut ed, "20gg8l");
    view(&mut ed);
    press(&mut ed, "gt");
    assert_eq!(at(&ed), (15, 5), "helix: the first non-blank");
}

/// **vim's `G` and `gg` keep the column**: nvim's default is
/// 'nostartofline', so `G`, `gg` and `{count}G` land at the column the
/// cursor wants, `$`'s end of line too. helix's `gg` and `ge` go to the
/// line's start.
#[test]
fn vims_g_and_gg_keep_the_column() {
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
    for (keys, want) in [
        ("20G8lG", (100, 9)),
        ("20G8lgg", (1, 9)),
        ("20G8l15G", (15, 9)),
        ("20G8l3gg", (3, 9)),
        ("20G$15G", (15, 23)),
        ("20G$G", (100, 20)),
        ("20G8ljG", (100, 9)),
    ] {
        let mut ed = typed_vim(&text);
        press(&mut ed, keys);
        assert_eq!(at(&ed), want, "nvim: {keys}");
    }
    let mut ed = typed(&text);
    press(&mut ed, "8lgg");
    assert_eq!(at(&ed), (1, 1), "helix: gg");
    press(&mut ed, "20gg8lge");
    assert_eq!(at(&ed), (100, 1), "helix: ge");
}

/// **vim's line jumps count a tab to its stop** (nvim 0.12, measured with
/// `scripts/oracle/vim_sweep.py`): a wanted column inside a tab lands on the
/// tab, one inside a wide character on it, and a cursor standing on a tab
/// wants the tab's last column — never past it, as counting a tab as one
/// column would.
#[test]
fn vims_line_jumps_count_a_tab_to_its_stop() {
    let text = "  he said (no) then;\n\t你也是人類, ok\nz\n\ntail 段\n";
    for (keys, want) in [
        ("l2Gx", "  he said (no) then;\n你也是人類, ok\n"),
        ("7l2Gx", "  he said (no) then;\n你也是人類, ok\n"),
        ("8l2Gx", "  he said (no) then;\n\t也是人類, ok\n"),
        ("9l2Gx", "  he said (no) then;\n\t也是人類, ok\n"),
        ("10l2Gx", "  he said (no) then;\n\t你是人類, ok\n"),
        ("l30%x", "  he said (no) then;\n你也是人類, ok\n"),
        ("l3G2Gx", "  he said (no) then;\n你也是人類, ok\n"),
        ("2G0kx", "  he sad (no) then;\n\t你也是人類, ok\n"),
        ("2G0ggx", "  he sad (no) then;\n\t你也是人類, ok\n"),
    ] {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        let got = ed.current_buffer().rope().to_string();
        assert!(
            got.starts_with(want),
            "nvim: {keys} leaves {want:?}, not {got:?}"
        );
    }
}

/// **vim's other `z` keys** (numbers from nvim on 22 rows): `z<CR>` `z.`
/// `z-` put the cursor past the indent, `z+` `z^` turn a page, `zx` `zX` put
/// the folds back to the level, `zp` `zy` are `p` `y`.
#[test]
fn vims_other_z_keys() {
    use crate::editor::Aim;
    let text: String = (1..=200).map(|n| format!("    line {n}\n")).collect();
    let at = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.sel.head());
        (line, ed.sel.head() - rope.line_to_char(line))
    };
    let mut ed = typed_vim(&text);
    let page = |ed: &mut Editor| {
        let rope = ed.current_buffer().rope().clone();
        ed.set_page_span(rope.line_to_char(39), rope.line_to_char(61));
    };
    press(&mut ed, "50G0ll");
    ed.on_key(Key::Char('z'));
    ed.on_key(Key::Enter);
    assert_eq!(at(&ed), (49, 4));
    assert!(matches!(ed.aim, Some(Aim::Top)));
    press(&mut ed, "50G0llz.");
    assert!(at(&ed) == (49, 4) && matches!(ed.aim, Some(Aim::Middle)));
    press(&mut ed, "50G0llz-");
    assert!(at(&ed) == (49, 4) && matches!(ed.aim, Some(Aim::Bottom)));
    press(&mut ed, "50G");
    page(&mut ed);
    press(&mut ed, "z+");
    assert!(
        at(&ed) == (61, 4) && matches!(ed.aim, Some(Aim::Top)),
        "nvim: line 62 at the top"
    );
    press(&mut ed, "50G");
    page(&mut ed);
    press(&mut ed, "z^");
    assert!(
        at(&ed) == (38, 4) && matches!(ed.aim, Some(Aim::Bottom)),
        "nvim: line 39 at the bottom"
    );
    page(&mut ed);
    press(&mut ed, "100z^");
    assert_eq!(at(&ed), (78, 4), "nvim: line 79 at the bottom");
    page(&mut ed);
    press(&mut ed, "30z+");
    assert!(at(&ed) == (29, 4) && matches!(ed.aim, Some(Aim::Top)));
    press(&mut ed, "ggyyzp");
    assert!(ed
        .current_buffer()
        .text()
        .starts_with("    line 1\n    line 1\n"));

    let doc = "# 一\n\n甲。\n\n## 二\n\n乙。\n\n# 三\n\n丙。\n";
    let mut ed = markdown(doc);
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggzMzr");
    assert!(ed.fold_head(4) && !ed.fold_head(0), "zM then zr: level 1");
    press(&mut ed, "5Gzo9Gzc");
    assert!(
        !ed.fold_head(4) && ed.fold_head(8),
        "opened and closed by hand"
    );
    press(&mut ed, "ggzX");
    assert!(
        ed.fold_head(4) && !ed.fold_head(0) && !ed.fold_head(8),
        "zX: back to level 1"
    );
    press(&mut ed, "5Gzx");
    assert!(
        !ed.fold_head(4),
        "zx: back to the level, then open to the cursor"
    );
}

/// **Small vim counts and empty changes** (measured in nvim): `2$` is the
/// next line's end, after `v`, `d` or as `2D`; `c0` and `c^` at the line's
/// start type in front of it, and `cb` at the file's start does not; `v$d`
/// on a last line with no break leaves it there, empty.
#[test]
fn a_count_on_dollar_and_an_empty_change_go_as_in_vim() {
    let cases = [
        ("abc\ndef\n", "c0X\u{1b}", "Xabc\ndef\n"),
        ("abc\n", "c^X\u{1b}", "Xabc\n"),
        ("abc\n", "ggcbX\u{1b}", "abc\n"),
        ("a,bc\n", "ct,X\u{1b}", "X,bc\n"),
        ("abc def\nghi\njkl\n", "lv2$d", "ajkl\n"),
        ("abc def\nghi\njkl\n", "ld2$", "a\njkl\n"),
        ("abc def\nghi\njkl\n", "l2D", "a\njkl\n"),
        ("abc\ndef", "jv$d", "abc\n\n"),
    ];
    for (start, keys, end) in cases {
        let mut ed = typed_vim(start);
        for c in keys.chars() {
            ed.on_key(if c == '\u{1b}' {
                Key::Esc
            } else {
                Key::Char(c)
            });
        }
        assert_eq!(ed.current_buffer().text(), end, "{keys:?}");
    }
}

/// **A linewise motion past the last line fails whole** (measured against
/// nvim 0.12): nothing deleted, changed or yanked, and `Enter`, `+` and
/// `-` stay where they are when they cannot move.
#[test]
fn vims_line_motions_past_the_end_fail() {
    let two = "one two\nthree four\n";
    for keys in ["jdj", "jd+", "jd\n", "jc\nX\x1b", "j>j", "jgUj"] {
        assert_eq!(
            vim_after(two, keys).current_buffer().text().to_string(),
            two,
            "{keys:?}"
        );
    }
    for keys in ["jyj", "jy\n"] {
        assert_eq!(
            vim_after(two, keys).register_contents(None),
            "",
            "{keys:?} yanks nothing"
        );
    }
    assert_eq!(
        vim_after("only line here\n", "wdj")
            .current_buffer()
            .text()
            .to_string(),
        "only line here\n"
    );
    // `Enter` on the last line stays, as `+` does; `-` on the first.
    assert_eq!(vim_after(two, "jw\n").cursor(), 14);
    assert_eq!(vim_after(two, "jw+").cursor(), 14);
    assert_eq!(vim_after(two, "w-").cursor(), 4);
    // A count past the end stops on the last line's first non-blank.
    assert_eq!(vim_after("one two\n  three four\n", "w5\n").cursor(), 10);
    assert_eq!(vim_after("one two\n  three four\n", "w5+").cursor(), 10);
    // Still a line when there is one to take.
    assert_eq!(
        vim_after("a\nb\nc\n", "5dj")
            .current_buffer()
            .text()
            .to_string(),
        ""
    );
    assert_eq!(
        vim_after("a\nb\nc\n", "dk")
            .current_buffer()
            .text()
            .to_string(),
        "a\nb\nc\n"
    );
}

/// **A side set to a step is where `w` walks on from**, and the change is
/// echoed as `w` echoes it; setting the step it is already at says nothing,
/// so a drag that stays on one step does not repeat itself.
#[test]
fn a_step_set_by_hand_is_where_w_walks_on_from() {
    use crate::sidebar::{Side, Width};
    let mut ed = Editor::new();
    let step = |n: usize| Width::every().find(|w| w.fraction().0 == n).unwrap();
    assert_eq!(ed.width_of(Side::Right), step(3), "3/10 out of the box");
    ed.set_width_of(Side::Right, step(5));
    assert_eq!(ed.width_of(Side::Right), step(5));
    assert_eq!(
        ed.width_of(Side::Left),
        step(3),
        "the other side keeps its own"
    );
    assert_eq!(
        ed.status(),
        say!("sidebar.width", 5, 10),
        "echoed as w echoes it"
    );
    ed.murmur(String::new());
    ed.set_width_of(Side::Right, step(5));
    assert_eq!(ed.status(), "", "the same step says nothing");
    assert_eq!(
        step(5).next(),
        step(1),
        "and w walks on from it, round to the narrowest"
    );
}

/// **An empty line is one of the words a counted `w` crosses under an
/// operator** (measured in nvim): `d2w` from a line's last word stops in
/// the empty line's first column, so it takes the word and its line break;
/// `y2w` holds them charwise, and from the line's start `d3w` takes the
/// lines down to the empty one whole.
#[test]
fn a_counted_word_motion_counts_an_empty_line() {
    let text = "sun moon\n\nsky blue\nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("wd2w", "sun \nsky blue\nend\n", (1, 4)),
        ("wd2W", "sun \nsky blue\nend\n", (1, 4)),
        ("wd3w", "sun blue\nend\n", (1, 5)),
        ("wy2wP", "sun moon\nmoon\n\nsky blue\nend\n", (1, 5)),
        ("d3w", "sky blue\nend\n", (1, 1)),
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

/// **`ge` from below an empty line stops on it** (measured in nvim), as
/// `b` does: an empty line is a word, and a line of blanks is not.
#[test]
fn ge_stops_on_an_empty_line() {
    let text = "red fox\n\nblue sky\n\n\ngreen\n  \nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("jjge", text, (2, 1)),
        ("jjgE", text, (2, 1)),
        ("5j2ge", text, (4, 1)),
        ("5j3ge", text, (3, 8)),
        ("7jge", text, (6, 5)),
        ("jjdge", "red fox\nlue sky\n\n\ngreen\n  \nend\n", (2, 1)),
        ("5jd3ge", "red fox\n\nblue skreen\n  \nend\n", (3, 8)),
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

/// **vim's `^` on a line of blanks stops on the last one** (measured in
/// nvim), and so do `_`, `'a` and `d^`, which takes the blanks before it.
#[test]
fn first_non_blank_on_a_line_of_blanks_is_its_last_blank() {
    let text = "sun\n    \n\t\t\nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("0j^", text, (2, 4)),
        ("0jj^", text, (3, 2)),
        ("0j_", text, (2, 4)),
        ("0jmagg'a", text, (2, 4)),
        ("0jd^", "sun\n \n\t\t\nend\n", (2, 1)),
        ("0j$d^", text, (2, 4)),
        ("0jy^P", "sun\n       \n\t\t\nend\n", (2, 3)),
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

/// **vim's `w` cannot leave the empty last line** (measured in nvim): a
/// counted `d2w` or `y2w` whose count runs out there ends on that line's
/// column 1, taking no line break, and `dw` on that line takes nothing.
#[test]
fn a_counted_word_motion_stops_at_an_empty_last_line() {
    let cases: &[(&str, &str, &str, (usize, usize))] = &[
        ("ox fox\n\n", "wd2w", "ox \n\n", (1, 3)),
        ("ox fox\n\n", "wd3w", "ox \n\n", (1, 3)),
        ("ox fox\n\n", "wy2wP", "ox foxfox\n\n", (1, 6)),
        ("ox fox\n\n", "d3w", "\n", (1, 1)),
        ("ox fox\n\n", "jdw", "ox fox\n\n", (2, 1)),
        ("ox fox\n\n", "jcwZ⎋", "ox fox\nZ\n", (2, 1)),
        ("ox fox\n\n\n", "wd2w", "ox \n\n", (1, 3)),
    ];
    for &(text, keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys} on {text:?}"
        );
    }
}

/// **vim's `}` and `{` from among empty lines cross them** (measured in
/// nvim): the empty line they stop on comes after a line with text, so `}`
/// on an empty line followed by another goes past the paragraph after them,
/// and `d}` takes it.
#[test]
fn a_paragraph_motion_from_among_empty_lines_crosses_them() {
    let cases: &[(&str, &str, &str, (usize, usize))] = &[
        ("\n\nfig\n\nkiwi\n", "}", "\n\nfig\n\nkiwi\n", (4, 1)),
        ("\n\nfig\n\nkiwi\n", "d}", "\nkiwi\n", (1, 1)),
        (
            "lime\n\n\nfig\nyam\n\n\nkiwi\n",
            "j}",
            "lime\n\n\nfig\nyam\n\n\nkiwi\n",
            (6, 1),
        ),
        (
            "lime\n\n\nfig\nyam\n\n\nkiwi\n",
            "Gk{",
            "lime\n\n\nfig\nyam\n\n\nkiwi\n",
            (3, 1),
        ),
        (
            "lime\n\n\nfig\nyam\n\n\nkiwi\n",
            "Gkd{",
            "lime\n\n\nkiwi\n",
            (3, 1),
        ),
    ];
    for &(text, keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys} on {text:?}"
        );
    }
}

/// **vim's bare ranges go to their line** (`:h :range`, measured in nvim):
/// `:$`, `:+3`, `:-3`, `:.5`, `:$-1`, held within the file, and like `:40`
/// they keep the cursor's column. One before line 0 fails and moves
/// nothing. helix's keymap reads them as before.
#[test]
fn vims_line_addresses_go_to_their_line_and_keep_the_column() {
    let text = "one two three\n  four five\nsix seven\n    eight nine\nten\n";
    for (keys, at) in [
        ("ll:$⏎", (5, 3)),
        ("ll:+3⏎", (4, 3)),
        ("G:-3⏎", (2, 1)),
        ("jj:-⏎", (2, 1)),
        ("llll:2⏎", (2, 5)),
        (":.5⏎", (5, 1)),
        (":$-1⏎", (4, 1)),
        ("jjll:+2-1⏎", (4, 3)),
        ("G:+3⏎", (5, 1)),
        ("G:-10⏎", (5, 1)),
        ("jll:-2⏎", (1, 3)),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
    let mut ed = typed(text);
    ed.execute(":keymap helix").unwrap();
    assert!(ed.execute(":$").is_err());
    assert!(ed.execute(":+3").is_ok());
    assert_eq!(ed.current_buffer().rope().char_to_line(ed.caret()), 2);
}

/// **A count of vim paragraphs is all or nothing** (measured in nvim): a
/// count that runs past the file's end moves nothing, bare or after an
/// operator, while a last hop that only reaches the end still counts, so
/// `d2}` from a paragraph before a closing empty line takes everything.
#[test]
fn a_paragraph_count_past_the_end_moves_nothing() {
    let mut ed = typed_vim("oak\nelm\n\nfir\n");
    feed_vim(&mut ed, "5}");
    assert_eq!(vim_at(&ed), (1, 1));
    feed_vim(&mut ed, "d5}");
    assert_eq!(ed.current_buffer().text(), "oak\nelm\n\nfir\n");
    feed_vim(&mut ed, "2}");
    assert_eq!(vim_at(&ed), (4, 3));
    feed_vim(&mut ed, "3{");
    assert_eq!(vim_at(&ed), (4, 3));
    let mut ed = typed_vim("oak\nelm\n\n");
    feed_vim(&mut ed, "d2}");
    assert_eq!(ed.current_buffer().text(), "\n");
}

/// **vim's `ap` on blank lines at the end of the file takes nothing**
/// (measured in nvim): there is no paragraph after them, so `cap`, `dap`
/// and `yap` change nothing and leave the cursor where it was.
#[test]
fn vims_ap_on_trailing_blank_lines_takes_nothing() {
    for keys in ["jcapq⎋", "jdap", "jyapP", "Gdap"] {
        let mut ed = typed_vim("pen\n\n\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), "pen\n\n\n", "{keys}");
    }
    let mut ed = typed_vim("pen\n\n\nink\n");
    feed_vim(&mut ed, "jdap");
    assert_eq!(ed.current_buffer().text(), "pen\n");
}

/// **vim's `g_` is the last non-blank of the line, a count going lines
/// down** (measured in nvim): a line of blanks or an empty one gives its
/// first column, a count past the end stops on the last line, and in
/// Visual mode the selection reaches it, the character included.
#[test]
fn vims_g_underscore_goes_to_the_last_non_blank() {
    let text = "ab cd  \n  ef gh\t\n\n   \nxy\n";
    for (keys, at) in [
        ("g_", (1, 5)),
        ("2g_", (2, 7)),
        ("3g_", (3, 1)),
        ("4g_", (4, 1)),
        ("9g_", (5, 2)),
        ("3gg2g_", (4, 1)),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "v2g_d");
    assert_eq!(ed.current_buffer().text(), "\t\n\n   \nxy\n");
}

/// **helix's `g|` is the count's character of the line** (helix's
/// `goto_column_impl`): by character, not screen cell, held within the
/// line, a jump `C-o` comes back from, and extending in select mode. vim's
/// `|` stays a screen column, and extends in Visual mode (measured in
/// nvim: `v5|d` takes five characters).
#[test]
fn helix_g_bar_goes_to_a_column_and_vims_bar_extends_in_visual() {
    let mut ed = typed("中文字abc\n第二行\n");
    press(&mut ed, "3g|");
    assert_eq!(ed.cursor(), 2, "the third character, 字");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor(), 0, "a jump");
    press(&mut ed, "99g|");
    assert!(
        (5..=6).contains(&ed.cursor()),
        "held in the line: {}",
        ed.cursor()
    );
    let mut ed = typed("中文字abc\n第二行\n");
    press(&mut ed, "v5g|");
    assert_eq!(
        (ed.sel.anchor(), ed.sel.head()),
        (0, 4),
        "select mode extends"
    );

    let mut ed = typed_vim("中文字abc\n");
    press(&mut ed, "5|");
    assert_eq!(ed.cursor(), 2, "vim's fifth screen column is 字");
    let mut ed = typed_vim("abcdefg\n");
    press(&mut ed, "v5|d");
    assert_eq!(ed.current_buffer().text(), "fg\n");
}
