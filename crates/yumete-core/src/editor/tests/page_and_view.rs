//! The page and the view: vertical layout, margins, wrapping, scrolling and
//! the wheel, the screen keys, colouring and how a page is drawn.

use super::*;

#[test]
fn drawn_runs_are_held_wholesale_and_answered_by_line() {
    let mut ed = typed("春夏\n秋冬\n");
    assert!(
        !ed.has_candidate(),
        "a page with no candidate on it pays nothing"
    );
    assert!(ed.drawn_on_line(0).is_empty());

    // Out of order on the way in, in column order on the way out: the
    // renderer, the wrap and the mouse all walk it forwards.
    ed.set_candidate(vec![
        (0, 2, "補".to_string()),
        (1, 1, "候".to_string()),
        (0, 1, "候".to_string()),
    ]);
    assert!(ed.has_candidate());
    assert_eq!(
        ed.drawn_on_line(0),
        vec![(1, "候".to_string()), (2, "補".to_string())]
    );
    assert_eq!(ed.drawn_on_line(1), vec![(1, "候".to_string())]);
    assert!(ed.drawn_on_line(2).is_empty());

    // Wholesale, never appended — a committed candidate leaves nothing.
    ed.set_candidate(Vec::new());
    assert!(!ed.has_candidate());
    assert!(ed.drawn_on_line(0).is_empty());
}

#[test]
fn a_comma_inside_a_fence_is_code_and_is_left_alone() {
    let mut ed = typed("```rust\nlet a = (1,2);\n```\n他說,好\n");
    ed.execute(":view-punct").unwrap();
    assert!(ed.drawn_on_line(1).is_empty(), "{:?}", ed.drawn_on_line(1));
    assert_eq!(ed.drawn_on_line(3), vec![(3, "，".to_string())]);
}

#[test]
fn render_off_asks_for_the_file_and_gets_the_file() {
    let mut ed = typed("他說,好\n");
    ed.execute(":view-punct").unwrap();
    assert!(!ed.drawn_on_line(0).is_empty());
    ed.execute(":render off").unwrap();
    assert!(ed.drawn_on_line(0).is_empty(), "{:?}", ed.drawn_on_line(0));
}

/// 縱書的 `橫` 和 `字` 會分家（#500）。
///
/// 緃中横把**兩個半角字擠進一個格**，所以一串寫成數字的縱，格數比字數少。
/// 「纵和字是相等的……如果有可能不相等，那就也加一下字」——會，所以狀態欄兩個都報。
#[test]
fn a_tatechuyoko_pair_makes_the_slot_and_the_character_part_company() {
    // Warning: **設定是一個數，不是開關**：`tatechuyoko = 2` 只擠兩個，長過它的一串
    // 數字照日文書的辦法一個一格豎着排（`1997` 擠成 `19`/`97` 讀起來是兩個數）。
    let mut ed = typed("26年的冬天\n");
    ed.execute(":vertical").unwrap();

    // 緃中横關着：一個字一格，兩個數一路相等。
    // Warning: **走字用方向鍵**：`Down` 在竪排下永遠是下一個字，而哪個字母走字歸
    // `vertical_keys` 管——這一條驗的是格與字，不是鍵，所以不該跟着出廠值翻。
    ed.set_tatechuyoko(0);
    for _ in 0..2 {
        ed.on_key(Key::Down);
    }
    let at = ed.zong_position();
    assert_eq!(ed.cursor(), 2, "兩個字下去，停在「年」上");
    assert_eq!(
        (at.slot_in_line, ed.cursor_column()),
        (2, 2),
        "没有緃中横，格與字同步"
    );

    // 開着：`26` 佔一格，所以「年」這個第三個字只在第二格上。
    ed.set_tatechuyoko(2);
    let at = ed.zong_position();
    assert_eq!(ed.cursor_column(), 2, "還是第三個字");
    assert_eq!(at.slot_in_line, 1, "可是只走了一格：{at:?}");
}

/// 一串長過兩個的半角字：**一格，不是一疊**。
///
/// 單詞和數字在竪排裏合成一格：`tatechuyoko = 4` 之下 `1997` 是一行四格寬，多出
/// 來的兩格從行間借；`12345` 五個字超了那個數，退回一個一格。格與字分家分得更開，
/// 狀態欄照樣兩個都報。
#[test]
fn a_long_group_is_one_slot_and_a_longer_one_is_not_packed_at_all() {
    // 兩個的設定裝不下四個數：一個一格，四下纔走到「年」。
    let mut ed = typed("1997年\n");
    ed.execute(":vertical").unwrap();
    ed.set_tatechuyoko(2);
    // Warning: 走字用方向鍵，理由同上一條。
    for _ in 0..4 {
        ed.on_key(Key::Down);
    }
    assert_eq!(ed.cursor(), 4, "1/9/9/7 各一格");
    assert_eq!(ed.zong_position().slot_in_line, 4);

    // 四個的設定：`1997` 是**一格**——四個數走過去，格數一個都没動；「年」纔是
    // 第二格。光標仍然一個字一個字地走（格是畫面上的單位，不是光標的）。
    let mut ed = typed("1997年\n");
    ed.execute(":vertical").unwrap();
    ed.set_tatechuyoko(4);
    for step in 1..=3 {
        ed.on_key(Key::Down);
        let at = ed.zong_position();
        assert_eq!(ed.cursor(), step, "第 {step} 個字");
        assert_eq!(at.slot_in_line, 0, "還在那一格裏：{at:?}");
    }
    ed.on_key(Key::Down);
    let at = ed.zong_position();
    assert_eq!(ed.cursor(), 4, "「年」");
    assert_eq!(at.slot_in_line, 1, "第二格：{at:?}");

    // 五個超過了那個數，於是**整串都不擠**——半格半格地填會讀成兩個數。
    let mut ed = typed("12345年\n");
    ed.execute(":vertical").unwrap();
    ed.set_tatechuyoko(4);
    for step in 1..=5 {
        ed.on_key(Key::Down);
        assert_eq!(ed.zong_position().slot_in_line, step, "一個數一格");
    }
}

#[test]
fn a_packed_page_still_says_where_a_paragraph_begins() {
    // A packed page is the default page, so masking the indent under it would
    // make 首行縮進 invisible out of the box. What `:view-margin never` drops each
    // costs a *column*; the indent costs two squares, and it is what replaces
    // the blank line — which costs a whole 縱.
    let mut ed = Editor::new();
    ed.set_layout(crate::zong::Layout::Vertical);
    ed.set_indent(2);
    ed.set_margin(yumete_cjk::Margin::Never);
    assert_eq!(ed.paragraph_indent(), 2);
    let nothing = |_: usize| Vec::new();
    let never = |_: usize| false;
    let bare = |_: usize| Vec::new();
    let never_turned = |_: usize| false;
    let grid = ed.grid_with(&nothing, &never, &bare, &never_turned);
    assert_eq!(grid.indent, 2);
    assert!(!grid.readings, "…while the reading column still goes");
}

#[test]
fn the_blank_line_an_indent_replaces_comes_off_the_page() {
    // The file is Markdown and keeps its blank lines; the page is a book
    // and shows the indent instead. Both marks at once is the one thing
    // no typesetter does.
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "第一段\n\n第二段\n\n\n第三段\n# 標題\n\n```\n\n```\n")
        .expect("the fixture buffer is writable");
    assert!(
        !ed.line_is_folded(1),
        "nothing folds until there is an indent"
    );
    ed.set_indent(2);
    assert!(ed.line_is_folded(1), "the one between two paragraphs");
    // Two blanks is a scene break — the writer meant the second one.
    assert!(!ed.line_is_folded(3));
    assert!(!ed.line_is_folded(4));
    // A blank line inside a fence is code, not a paragraph break.
    assert!(!ed.line_is_folded(8), "inside the fence");
    // …and the vertical page, which carries a span rather than a map, is
    // told to leave that whole part of the file alone.
    let (first, last) = ed.fold_free_span();
    assert!(
        first <= 8 && last >= 8,
        "the fence is in the span: {first}..{last}"
    );
    // …and a heading is not in it: a novel's chapters are not prose
    // either, and a span from the first heading to the last would be the
    // whole book.
    assert!(first > 6, "the heading is not in the span: {first}..{last}");
    let hidden = |line: usize| ed.markup_hidden_on_line(line);
    let folded = |line: usize| ed.line_is_folded(line);
    let drawn = |line: usize| ed.drawn_runs_on_line(line);
    let never_turned = |_: usize| false;
    assert!(!crate::zong::folded(
        ed.current_buffer().rope(),
        8,
        ed.grid_with(&hidden, &folded, &drawn, &never_turned)
    ));
    // And never the line the cursor is on, or you could not type into it.
    ed.execute(":2").unwrap();
    assert_eq!(ed.cursor_line(), 1);
    assert!(!ed.line_is_folded(1));
}

/// `:view-margin never` lays no reading out — but it still **reads** the ruby
/// markup, so the tags stay off the page and the base is where it belongs.
/// `:view-dense` hid readings by turning the dialects off, which put the
/// `<ruby>…<rt>…</rt></ruby>` source on the page.
#[test]
fn no_margin_lays_out_no_reading_but_still_reads_the_markup() {
    use yumete_cjk::Margin;
    let text = "<ruby>永<rt>ㄩㄥˇ</rt></ruby>和";
    let mut ed = Editor::new();
    assert_eq!(ed.margin(), Margin::Dense, "dense out of the box");
    ed.set_layout(crate::zong::Layout::Vertical);
    let slots = |ed: &Editor| {
        let nothing = |_: usize| Vec::new();
        let never = |_: usize| false;
        let bare = |_: usize| Vec::new();
        let never_turned = |_: usize| false;
        let grid = ed.grid_with(&nothing, &never, &bare, &never_turned);
        crate::zong::line_slots_in(text, grid, &[])
    };
    assert!(
        slots(&ed).iter().any(|s| s.ruby.is_some()),
        "a reading down the margin"
    );
    ed.set_margin(Margin::Never);
    assert!(!ed.ruby().is_empty(), "the markup is still read");
    let bare = slots(&ed);
    assert!(
        bare.iter().all(|s| s.ruby.is_none()),
        "…but no reading is dealt out"
    );
    let drawn: String = bare.iter().map(|s| s.text.clone()).collect();
    assert!(
        !drawn.contains('<') && drawn.contains('永'),
        "tags off, base on: {drawn:?}"
    );
    assert_eq!(bare.len(), 2, "one square each for 永 and 和: {drawn:?}");
}

/// The gap between 縱 is its own setting: no margin answer touches it. It was
/// one of `:view-dense`'s five jobs, which forced it to nothing.
#[test]
fn the_gap_between_columns_is_not_the_margin() {
    use yumete_cjk::Margin;
    let mut ed = Editor::new();
    assert_eq!(
        ed.zong_gap(),
        None,
        "the config's, until the writer sets one"
    );
    for margin in Margin::ALL {
        ed.set_margin(margin);
        assert_eq!(ed.zong_gap(), None, "{margin:?}");
    }
    assert_eq!(yumete_cjk::DEFAULT_ZONG_GAP, 0, "the page it always drew");
}

/// Four words and nothing else, and the bare command says which is in force.
#[test]
fn view_margin_takes_four_words_and_reports_bare() {
    use yumete_cjk::Margin;
    let mut ed = Editor::new();
    for margin in Margin::ALL {
        assert!(ed
            .execute(&format!(":view-margin {}", margin.name()))
            .is_ok());
        assert_eq!(ed.margin(), margin);
    }
    ed.execute(":view-margin").unwrap();
    assert_eq!(ed.margin(), Margin::Always, "bare changes nothing");
    assert!(ed.status().contains("總是"), "{}", ed.status());
    // The old two-way words are not synonyms: whatever `off` answers, it does
    // not quietly pick one of the middle two.
    let _ = ed.execute(":view-margin off");
    assert_eq!(ed.margin(), Margin::Always);
    assert!(ed.execute(":view-dense").is_err(), "the old name is gone");
}

/// **Before a frame there is no page for the wheel to move**, so the
/// cursor walks the steps the page would have, the way the text runs.
#[test]
fn before_a_frame_the_wheel_walks_the_cursor_the_way_the_text_runs() {
    // Horizontally a notch goes down the lines…
    let text = (0..40).map(|_| "字").collect::<Vec<_>>().join("\n");
    let mut ed = typed(&text);
    press(&mut ed, "gg");
    ed.scroll(3, false);
    assert_eq!(ed.cursor_line(), 3);
    ed.scroll(3, true);
    assert_eq!(ed.cursor_line(), 0);
    ed.scroll(3, true);
    assert_eq!(ed.cursor_line(), 0, "and stops at the top");

    // …vertically it goes across the 縱, which is what makes it useful on a
    // page of them.
    let mut ed = typed(&text);
    ed.set_layout(crate::zong::Layout::Vertical);
    ed.set_zong_length(32);
    press(&mut ed, "gg");
    ed.scroll(3, false);
    assert_eq!(
        ed.zong_position().line,
        3,
        "three paragraphs across, not three characters down"
    );
}

#[test]
fn a_page_motion_moves_by_what_is_on_screen() {
    let text = (0..100).map(|_| "字").collect::<Vec<_>>().join("\n");
    let mut ed = typed(&text);
    ed.set_page(20, 10);
    press(&mut ed, "gg");
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(ed.cursor_line(), 10, "half of twenty lines");
    ed.on_key(Key::Ctrl('f'));
    assert_eq!(ed.cursor_line(), 30, "a whole page");
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.cursor_line(), 20);
    // It stops at the end rather than running on.
    ed.on_key(Key::Ctrl('f'));
    ed.on_key(Key::Ctrl('f'));
    ed.on_key(Key::Ctrl('f'));
    ed.on_key(Key::Ctrl('f'));
    assert_eq!(ed.cursor_line(), 99);
}

/// **整行只有一種分隔符，那是一條線，不是強調**。
///
/// 十四個 `=` 自己一行，不許被當成反覆的 `==高亮==` 一對一對吃掉：那樣畫出來只
/// 剩六個，而且光標走過去的時候那一行在 6/10/14 格之間變來變去。setext 標題的下
/// 劃線和散文裏的 `*****` 分隔線同理。
#[test]
fn a_line_of_nothing_but_delimiters_is_a_rule_not_emphasis() {
    for line in ["==============", "*****", "~~~~", "____"] {
        let mut ed = typed(&format!("前面\n\n{line}\n"));
        ed.execute(":render full").unwrap();
        assert!(
            ed.hidden_on_line(2).is_empty(),
            "{line:?} 被當成強調吃掉了：{:?}",
            ed.hidden_on_line(2)
        );
    }

    // 而真的強調照舊：這一行不是「整行只有分隔符」。
    let mut ed = typed("正文 ==高亮== 正文\n");
    ed.execute(":render full").unwrap();
    assert!(!ed.hidden_on_line(0).is_empty(), "真的高亮還要認得");
}

/// **換一個檔就換一套顏色**。
///
/// Warning: `by_chunk` 要記**是哪個檔**，不只記「第幾塊」。否則先開一份 Rust 再從
/// picker 開一份 Python（或反過來），第 0 塊早就在那張表裏了，Python 那一份拿到
/// 的是**上一個檔的顏色**——而且 `hold_the_tree` 連叫都叫不到，那一格永遠不清。
#[test]
fn a_second_buffer_gets_its_own_colours_not_the_first_ones() {
    use crate::code::Language;
    let dir = tmp().join(format!("yumete-two-tongues-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rs = dir.join("a.rs");
    let py = dir.join("b.py");
    // 同一行號上兩種語言各有各的關鍵字，而且**字數一樣**，所以比的是顏色不是長短。
    std::fs::write(&rs, "fn main() {\n    let x = 1;\n}\n").unwrap();
    std::fs::write(&py, "def main():\n    x = 1\n    return x\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&rs).unwrap();
    let rust_first = ed.code_file_line(0, Language::Rust);
    assert!(!rust_first.is_empty(), "Rust 那一行有顏色");

    // 同一個編輯器裏開第二份，第 0 塊在那張表裏已經有東西了。
    ed.open_file(&py).unwrap();
    let python_first = ed.code_file_line(0, Language::Python);
    assert!(!python_first.is_empty(), "Python 那一行也要有顏色");
    assert_ne!(
        rust_first, python_first,
        "Warning: 兩份檔第 0 行拿到了同一套顏色——那就是上一個檔的"
    );

    // 再切回去，Rust 那一份也要是它自己的。
    ed.execute(":buffer 1").ok();
    if ed.current_buffer().path() == Some(rs.as_path()) {
        assert_eq!(
            ed.code_file_line(0, Language::Rust),
            rust_first,
            "切回來還是它自己的"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_chords_turn_the_page() {
    let text = (1..=60)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let mut ed = typed(&text);
    ed.set_page(20, 10);
    press(&mut ed, "gg");

    // Warning: **`J`/`K` are helix's join and keep-selections**, not paging —
    // four chords turn the page: `C-d`/`C-u` (half), `C-f`/`C-b` (whole).
    // `H`/`L` are a sentence apiece (#404).
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(ed.cursor_line(), 10, "half of twenty lines");
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(ed.cursor_line(), 20);
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.cursor_line(), 10);

    // **`C-n` and `C-p` turn nothing under helix's keys**, as in helix: they
    // are the next and the previous entry wherever there is a list, and
    // nothing in Normal mode.
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(ed.cursor_line(), 10, "C-n is not a page");
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(ed.cursor_line(), 10, "C-p is not a page");

    // The two-thirds page is still a command, for whoever binds it.
    let bound: std::collections::HashMap<String, String> = [
        ("C-n", "two_thirds_page_down"),
        ("C-p", "two_thirds_page_up"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    ed.set_key_aliases(bound);
    ed.on_key(Key::Ctrl('n'));
    assert!(ed.cursor_line() > 10, "bound by hand, it turns the page");
    let turned = ed.cursor_line();
    ed.on_key(Key::Ctrl('p'));
    assert!(ed.cursor_line() < turned);

    // And `J` is the join, which is what helix and vi both spell `J`.
    let mut ed = typed("上山\n下海");
    press(&mut ed, "J");
    assert_eq!(ed.current_buffer().text(), "上山下海");
}

#[test]
fn both_layouts_ask_the_same_page() {
    // **The differential test.** Every defect in this class was invisible
    // because each side asked its own implementation: 縱書 worked out what
    // was off the page from the bare line — no syntax, no block — while
    // 橫排 was handed the answer. So it ate the `**` inside a fence, hid
    // two asterisks where Typst has one, hid four under `:syntax text`,
    // and folded blank lines by a different rule. This asks both.
    let document = "---\ntitle: 甲\n---\n\n那**年**冬天。\n\n# 第一章\n\n```\n\n程式 **很好** 碼。\n```\n\n最後一段。\n";
    for syntax in [
        crate::syntax::Syntax::Markdown,
        crate::syntax::Syntax::Typst,
        crate::syntax::Syntax::Text,
    ] {
        for indent in [0usize, 2] {
            let mut ed = Editor::new();
            ed.current_buffer_mut()
                .insert(0, document)
                .expect("the fixture buffer is writable");
            ed.set_default_syntax(Some(syntax));
            ed.set_indent(indent);
            ed.set_render(Render::Full);
            let rope = ed.current_buffer().rope();
            let hidden = |line: usize| ed.markup_hidden_on_line(line);
            let folded = |line: usize| ed.line_is_folded(line);
            let drawn = |line: usize| ed.drawn_runs_on_line(line);
            let never_turned = |_: usize| false;
            let grid = ed.grid_with(&hidden, &folded, &drawn, &never_turned);
            for line in 0..rope.len_lines() {
                assert_eq!(
                    crate::zong::folded(rope, line, grid),
                    ed.line_is_folded(line),
                    "{syntax:?} indent={indent}: line {line} folds differently in the two \
                     layouts"
                );
                // …and what is off the page is one answer, not two: the
                // slots of a 縱 cover exactly the characters that are not
                // hidden, plus the hidden ones joined to their neighbours.
                let text = crate::zong::line_chars(rope, line);
                let slots = crate::zong::line_slots_in(
                    &rope.line(line).to_string(),
                    grid,
                    &ed.markup_hidden_on_line(line),
                );
                for at in 0..text.len() {
                    assert!(
                        slots.iter().any(|s| at >= s.start && at < s.end)
                            || slots.iter().all(|s| s.start == 0 && s.end == 0),
                        "{syntax:?}: char {at} of line {line} is in no slot — the cursor \
                         could stand where nothing is drawn"
                    );
                }
            }
        }
    }
}

#[test]
fn turning_the_page_reads_onward_whichever_way_the_page_is_set() {
    // 縱書: `j` runs down a 縱 and `C-d` turns the page onward, whichever way
    // the page is set. A key that read one way across and the other way down
    // would be one key meaning two directions. (`J`/`K` are helix's join and
    // keep-selections; the chords are what turn the page.)
    //
    // Warning: **The rule is about screen quantities, and only those.** `H`/`L`
    // take a *sentence*, and this editor's text units never flip — `w` `e` `b`
    // and their capitals read onward in both layouts. The second half of this
    // test is that distinction (#404).
    let mut ed = loaded(&"字\n".repeat(400));
    ed.set_layout(Layout::Vertical);
    ed.set_page(20, 30);
    ed.execute("200").unwrap();
    let middle = ed.cursor_line();

    ed.on_key(Key::Ctrl('d'));
    assert!(ed.cursor_line() > middle, "C-d reads on, as j does");
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.cursor_line(), middle, "and C-u comes back");

    // Horizontally the same pair, same meaning.
    ed.set_layout(Layout::Horizontal);
    ed.execute("200").unwrap();
    ed.on_key(Key::Ctrl('d'));
    assert!(ed.cursor_line() > middle, "C-d reads on");
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.cursor_line(), middle);
}

/// **A sentence reads the same way whichever way the page is set** (#404).
///
/// `H`/`L` are a text unit, not a screen quantity: `L` is the sentence after,
/// in 橫排 and in 縱書 alike. The page-turning chords are the ones that follow
/// the direction the text is read.
#[test]
fn the_sentence_pair_does_not_flip_with_the_layout() {
    let text = "第一句。第二句。第三句。\n";
    let end_of_first = |vertical: bool| {
        let mut ed = typed(text);
        if vertical {
            ed.set_layout(Layout::Vertical);
        }
        press(&mut ed, "L");
        ed.selection()
    };
    assert_eq!(end_of_first(false), (0, 4), "橫排：第一句。");
    assert_eq!(end_of_first(true), (0, 4), "縱書：the same sentence");

    // …and pressed twice it goes on, rather than sticking on the 。 it just
    // landed on — easy to miss, because nobody presses `)` twice.
    let mut ed = typed(text);
    press(&mut ed, "LL");
    assert_eq!(ed.selection(), (4, 8), "第二句。");
    let mut ed = typed(text);
    press(&mut ed, "3L");
    assert_eq!(ed.selection(), (8, 12), "a count goes as far");
}

/// #222: how far a notch of the wheel moves is the reader's, not a
/// `const` in the front end that nobody can reach.
#[test]
fn the_wheel_step_can_be_said_and_asked_about() {
    let mut ed = typed("那年冬天，山下起了大雪。");
    assert_eq!(ed.wheel_step(), 3, "three, as a terminal scrolls three");

    // Asking is a use of its own: the number may come from a config file
    // the reader never wrote.
    ed.execute("wheel").unwrap();
    assert!(ed.status().contains('3'), "{}", ed.status());
    assert_eq!(ed.wheel_step(), 3, "asking changes nothing");

    ed.execute("wheel 1").unwrap();
    assert_eq!(ed.wheel_step(), 1);

    // Zero is the terminal's own step — one unit a notch — and not 「do
    // not scroll」, which is a setting nobody wants and which would be
    // indistinguishable from a broken mouse.
    ed.execute("wheel 0").unwrap();
    assert_eq!(ed.wheel_step(), 1);

    assert!(ed.execute("wheel 三").is_err(), "a word is not a number");
}

/// A width or a column length past its bounds is set to the bound, and the
/// status says that it was, rather than reading as if the number were taken.
#[test]
fn a_measure_past_its_bounds_says_it_was_held_to_them() {
    let mut ed = typed("那年冬天，山下起了大雪。");
    ed.execute("view-wrap-width 99999").unwrap();
    assert_eq!(ed.measure(), Some(400));
    assert_eq!(ed.status, say!("layout.measure-clamped", 400, 8, 400));
    ed.execute("view-wrap-width 3").unwrap();
    assert_eq!(ed.status, say!("layout.measure-clamped", 8, 8, 400));
    ed.execute("view-wrap-width 60").unwrap();
    assert_eq!(
        ed.status,
        say!("layout.measure-columns", 60),
        "a number inside says only the number"
    );

    ed.execute("vertical").unwrap();
    ed.execute("view-wrap-height 500").unwrap();
    assert_eq!(ed.zong_measure(), Some(64));
    assert_eq!(ed.status, say!("layout.zong-measure-clamped", 64, 8, 64));
    ed.execute("view-wrap-height 30").unwrap();
    assert_eq!(ed.status, say!("layout.zong-measure", 30));
}

#[test]
fn a_measure_is_a_width_to_write_to_and_a_column_has_its_own() {
    let mut ed = typed("那年冬天，山下起了大雪。");
    ed.set_wrap_width(120);
    assert_eq!(ed.wrap_width(), Some(120), "the window, to begin with");

    // `:view-wrap-width 50` is a measure: rows fold at fifty however wide the window.
    ed.execute("view-wrap-width 50").unwrap();
    assert_eq!(ed.measure(), Some(50));
    ed.set_wrap_width(120);
    assert_eq!(ed.wrap_width(), Some(50));

    // …but only downwards. A row that does not fit cannot be read, so a
    // narrow window still wins.
    ed.set_wrap_width(30);
    assert_eq!(ed.wrap_width(), Some(30));

    // Setting one turns wrapping on, because fifty columns of text running
    // off the edge is not writing to a measure of fifty.
    ed.set_soft_wrap(false);
    ed.execute("view-wrap-width 40").unwrap();
    assert!(ed.soft_wrap());

    // **竖排那一個是另一條命令，另一格數**：一件事只有一條命令——view-wrap 只在
    // 橫排生效，view-wrap-vertical 只在竖排生效。兩件事不共用 `measure` 一格：橫排
    // 是行寬，共用的話一切到竖排同一個數就成了一列的長度。
    ed.execute("vertical").unwrap();
    ed.execute("view-wrap-height 12").unwrap();
    assert_eq!(ed.zong_measure(), Some(12));
    assert_eq!(ed.measure(), Some(40), "橫排那一格一動没動");
    ed.execute("view-wrap-width 20").unwrap();
    assert_eq!(ed.zong_measure(), Some(12), "橫排那條命令伸不進竖排");

    // 下界 8 兩頭同一個，比它窄會把一個全角字擠到自己那一行上。
    ed.execute("view-wrap-height 2").unwrap();
    assert_eq!(ed.zong_measure(), Some(8), "夾到安全線上");

    // `0` 把窗口還回去。
    ed.execute("view-wrap-height 0").unwrap();
    assert_eq!(ed.zong_measure(), None);

    // 平的 `:view-wrap` 照舊只是把折行打開，不動寬度。
    ed.execute("view-wrap").unwrap();
    assert_eq!(ed.measure(), Some(20), "`:view-wrap` is not `:view-wrap 0`");
    ed.execute("view-wrap-width 0").unwrap();
    assert_eq!(ed.measure(), None);
    ed.set_wrap_width(120);
    assert_eq!(ed.wrap_width(), None, "vertical does not wrap");

    assert!(ed.execute("view-wrap wide").is_err(), "not a width");
}

/// 縱書 has no 折行 to turn off, and says so.
///
/// A 縱 is broken by the height of the window. `:wrap off` there must not
/// answer 「長段落跑出右邊」 — a right edge this page does not have — while
/// changing nothing the reader can see.
#[test]
fn wrap_on_and_off_are_refused_in_vertical_and_say_why() {
    let mut ed = typed("那年冬天，山下起了大雪。");
    ed.execute("vertical").unwrap();
    assert!(ed.soft_wrap(), "on, as it always is");

    ed.execute("view-wrap").unwrap();
    assert!(ed.soft_wrap(), "…and untouched: there was nothing to turn");
    assert!(
        ed.status().contains(&say!("wrap.vertical-has-no-wrap")),
        "{}",
        ed.status()
    );

    // 一列幾個字是另一個問題，而且歸另一條命令。
    ed.execute("view-wrap-height 12").unwrap();
    assert_eq!(ed.zong_measure(), Some(12));

    // Horizontally it works as it always did.
    ed.execute("vertical off").unwrap();
    ed.execute("view-wrap").unwrap();
    assert!(!ed.soft_wrap());
}

#[test]
fn the_mouse_points_at_a_character_and_drags_a_selection() {
    let mut ed = typed("那年冬天");
    ed.point_at(1);
    assert_eq!(ed.selection(), (1, 2), "one 字, the one pointed at");
    ed.drag_to(3);
    assert_eq!(ed.selection(), (1, 4), "年冬天");
    // Copying hands it to the front end *and* fills the register, because
    // having copied something the next thing a hand reaches for is `p`.
    type_keys(&mut ed, " y");
    assert_eq!(ed.take_clipboard_request().as_deref(), Some("年冬天"));
    press(&mut ed, "gg");
    ed.on_key(Key::Char('p'));
    assert_eq!(ed.current_buffer().text(), "那年冬天年冬天");
}

/// **開場屏改過一次就不回來**（照 vim）。
///
/// 開場屏只在新建一個檔時顯示；一編輯過，就算刪空了也不再出現。nvim 量過
/// （`--clean`，按完重畫一次再看那一屏在不在）：打一個字之後刪空不回來，undo 也
/// 不回來。
#[test]
fn the_intro_does_not_come_back_once_the_buffer_has_been_edited() {
    let fresh = || {
        let mut ed = Editor::new();
        ed.opened_with_nothing();
        ed
    };
    let mut ed = fresh();
    assert!(ed.intro(), "空手打開就畫");

    // 不改稿子的鍵不趕它走——走一步、翻一頁，它照舊在。
    // Warning: **別用 `g` 收尾**：那一鍵是半句話，會把下一個 `i` 當成 `gi` 吃掉。
    press(&mut ed, "jk");
    ed.on_key(Key::Down);
    assert!(ed.intro(), "走路的鍵不算改");

    // 打一個字就没了。
    press(&mut ed, "ix");
    ed.on_key(Key::Esc);
    assert!(!ed.intro(), "有字就不畫");

    // **刪空也不回來**。
    // Warning: **全選再刪**：`Esc` 把光標留在剛打的那個字**後面**（列 2），光一個
    // `d` 在那裏什麽都刪不掉，於是斷言「緩衝確實空了」紅得莫名其妙。
    press(&mut ed, "%d");
    assert_eq!(ed.current_buffer().char_count(), 0, "緩衝確實空了");
    assert!(!ed.intro(), "空了也不回來");

    // **undo 也不回來**：動過就是動過。
    let mut ed = fresh();
    press(&mut ed, "ix");
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().char_count(), 0, "undo 把它撤回了空的");
    assert!(!ed.intro(), "undo 之後也不回來");
}

#[test]
fn a_count_moves_that_many_zong() {
    // 兩套鍵位各問各的那個「走字」鍵：行文那一套是 `l`，版面那一套是 `j`。驗的是
    // 數目到不到得了竪排那幾支，不是哪個字母。
    for (way, key) in [
        (yumete_cjk::VerticalKeys::Logical, '5'),
        (yumete_cjk::VerticalKeys::Visual, '5'),
    ] {
        let walk = match way {
            yumete_cjk::VerticalKeys::Logical => "5l",
            yumete_cjk::VerticalKeys::Visual => "5j",
        };
        let _ = key;
        let mut ed = typed("一二三四五六七八九十");
        ed.set_layout(crate::zong::Layout::Vertical);
        ed.set_vertical_keys(way);
        ed.set_zong_length(32);
        type_keys(&mut ed, "gg");
        let before = ed.cursor();
        type_keys(&mut ed, walk);
        assert_eq!(
            ed.cursor() - before,
            5,
            "{way:?}：vertical hjkl dropped the count"
        );
    }
}

/// A row nobody touched keeps last time's lists (#316), so what the memo
/// hands back has to be **what a cold walk would have said** — the column a
/// reused row sits in belongs to the whole table, and one cell growing moves
/// every other row.
///
/// Told by asking twice: once with the memo warm from the keystroke that
/// just landed, and once with it thrown away.
#[test]
fn a_reused_row_says_what_a_cold_walk_would_have_said() {
    // Sixteen 漢字 is 32 columns — the cap — so the first cell folds, and its
    // fold moves with every character typed into it.
    // Laid out already, because `Esc` only keeps a table square — it never
    // squares one up that nobody asked it to (#329).
    let mut ed = typed(&format!(
        "| 甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳 | 乙 |\n| {} | -- |\n| 丙{} | 丁 |\n",
        "-".repeat(32),
        " ".repeat(30),
    ));
    ed.execute(":render full").unwrap();
    // **没有摺疊可借**：頁面一個字都不藏，所以「一行的單子值得留着」的理由是排齊
    // 本身——一格長出來，同一欄的每一行都得跟着動。
    press(&mut ed, " tb");

    // Into the *first* row's first cell, which the last row never reads —
    // except through the width of the column they share.
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('i'));
    for c in "戊己庚".chars() {
        ed.on_key(Key::Char(c));
    }
    let agrees = |ed: &Editor, when: &str| {
        let warm: Vec<_> = (0..3).map(|i| ed.drawn_on_line(i)).collect();
        ed.pad_cache.borrow_mut().take();
        let cold: Vec<_> = (0..3).map(|i| ed.drawn_on_line(i)).collect();
        assert_eq!(warm, cold, "{when}");
    };
    // Between keystrokes the other rows' text has not moved at all.
    assert_eq!(
        ed.line_text(2).as_deref(),
        Some(format!("| 丙{} | 丁 |\n", " ".repeat(30)).as_str()),
        "the last row's own text never moved",
    );
    agrees(
        &ed,
        "the rows carried forward still fit a cell being typed in",
    );

    // And `Esc` squares the table up in the *file*: now every row's text has
    // moved, with the caret on none of them, which is the other way a
    // carried-forward answer could go stale.
    ed.on_key(Key::Char('辛'));
    ed.on_key(Key::Esc);
    assert_ne!(
        ed.line_text(2).as_deref(),
        Some(format!("| 丙{} | 丁 |\n", " ".repeat(30)).as_str()),
        "the last row was padded out further in the file",
    );
    agrees(
        &ed,
        "the rows carried forward still fit a table that squared up",
    );
}

/// The other way a carried-forward row goes stale (#316): 所見即所得 puts a
/// construct's markup back on the page under the caret, so a row's own list
/// moves when the caret walks on or off it — with the text never touched.
#[test]
fn a_caret_walking_off_a_row_puts_its_markup_back_away() {
    let mut ed =
        typed("| 甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳 | 乙 |\n| --- | --- |\n| **丙** | 丁 |\n");
    ed.execute(":render full").unwrap();
    let agrees = |ed: &Editor, when: &str| {
        let warm: Vec<_> = (0..3).map(|i| ed.drawn_on_line(i)).collect();
        ed.pad_cache.borrow_mut().take();
        let cold: Vec<_> = (0..3).map(|i| ed.drawn_on_line(i)).collect();
        assert_eq!(warm, cold, "{when}");
    };

    // Onto the 丙, which is inside `**丙**` — so that row keeps its stars.
    ed.execute(":3").unwrap();
    // Down into the cell, where `l` is a character.
    //
    // Warning: **`空格 t T` and not `Enter`**, because a `:N` jump leaves the grid
    // without the keys for exactly one keystroke: `prose_region` is `None`
    // right after it and `Some` after the next key, so an `Enter` sent here
    // falls through to the ordinary editor and the layer never moves. The one
    // key late is older than the layers and is not fixed; three keys whose
    // first one settles it are.
    press(&mut ed, " tT");
    assert_eq!(ed.table_layer(), Layer::Inside, "{}", ed.status());
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('l'));
    assert!(
        ed.hidden_on_line(2).is_empty(),
        "the caret's own construct is never hidden: {:?}",
        ed.hidden_on_line(2),
    );
    agrees(&ed, "the row under the caret is drawn with its markup on");

    // Off it again, and the stars go back off the page — two columns
    // narrower, on a row whose text never moved.
    ed.on_key(Key::Char('k'));
    assert!(
        !ed.hidden_on_line(2).is_empty(),
        "the stars are off the page again"
    );
    agrees(&ed, "a row the caret walked off is worked out again");
}

/// A `.md` that holds a table anywhere is opened with a grid view over it,
/// so that its columns are drawn without anyone asking. The guard on the
/// other half — what may be cut — read that view as 「this file is a grid」
/// and refused the line break at the end of every paragraph in the book:
/// `d` on prose answered 「格與格之間的分隔符刪不掉」 about cells that were
/// nowhere near it. **A grid guards the lines it occupies and no others.**
#[test]
fn prose_beside_a_table_still_gives_up_its_line_break() {
    let dir = tmp().join(format!("yumete-cut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("beside.md");
    std::fs::write(&path, "甲乙\n丙丁\n\n| a | b |\n| - | - |\n| c | d |\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    assert!(ed.table.is_some(), "the file is drawn as a grid");

    // To the end of the first paragraph line, on the break itself, and cut.
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('d'));
    assert!(
        ed.current_buffer().text().starts_with("甲乙丙丁\n"),
        "the two lines joined: {:?} — {}",
        ed.current_buffer().text().lines().next(),
        ed.status,
    );

    // And the row's own delimiter is still untouchable.
    let before = ed.current_buffer().text();
    ed.execute(":4").unwrap();
    for _ in 0..3 {
        ed.on_key(Key::Char('l'));
    }
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), before, "a row keeps its walls");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A whole-document rewrite asks the grid the same question `:s` does**
/// (#350).
///
/// `without_cell_guard` is the moment table mode's one promise — a row never
/// gains or loses a cell — can be broken, so every place that lifts the guard
/// asks first, the two that rewrite the *entire* document included:
/// `replace_everything`, which is how a front end hands back a formatted
/// buffer, and `:convert`.
#[test]
fn a_whole_document_rewrite_will_not_break_a_row() {
    let dir = tmp().join(format!("yumete-rewrite-grid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("人物.csv");
    std::fs::write(&path, "字,序\n甲,1\n乙,2\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();

    // A cell that gained a comma is a row that gained a cell.
    assert!(
        !ed.replace_everything("字,序\n甲,一,1\n乙,2\n"),
        "a row that gained a cell went in anyway"
    );
    assert_eq!(
        ed.current_buffer().text(),
        "字,序\n甲,1\n乙,2\n",
        "and the table is as it was"
    );
    assert!(!ed.status().is_empty(), "refused, and said why");

    // What the check is *for* is letting the useful kind through: everything
    // inside the cells may change.
    assert!(ed.replace_everything("字,序\n丙,3\n丁,4\n"));
    assert_eq!(ed.current_buffer().text(), "字,序\n丙,3\n丁,4\n");

    let _ = std::fs::remove_dir_all(&dir);
}

/// A fence's body comes back in its grammar's runs; its fences, a language
/// this build does not know, and `:view-code` (off) come back with none (#420).
#[test]
fn a_fence_is_coloured_by_its_own_grammar_and_nothing_else_is() {
    use crate::code::Token;
    use crate::markdown::Kind;
    // Warning: `rust` 是**認得**的，所以這裏換一種真的没帶的語法來說「不認得就不
    // 塗」。
    let ed = markdown("```python\ndef f():\n```\n\n```haskell\nf = id\n```\n\ndef 不是代碼");
    let tokens = |ed: &Editor, line: usize| -> Vec<Kind> {
        ed.markup_line_in(line, ed.block_of(line))
            .iter()
            .map(|s| s.kind)
            .collect()
    };
    assert_eq!(tokens(&ed, 1).first(), Some(&Kind::Token(Token::Keyword)));
    assert!(tokens(&ed, 0).is_empty(), "the opening fence is Markdown's");
    assert!(tokens(&ed, 2).is_empty(), "so is the closing one");
    assert!(tokens(&ed, 5).is_empty(), "haskell is not shipped");
    assert!(
        tokens(&ed, 8).iter().all(|k| !matches!(k, Kind::Token(_))),
        "prose is never parsed"
    );

    let mut ed = ed;
    ed.set_code_colours(false);
    assert!(tokens(&ed, 1).is_empty(), ":view-code off");
}

/// **A block too long to colour says so when asked.**
///
/// Parsing runs on every edit, so a pasted data file has a cap — but a cap
/// that says nothing reads as a broken feature (「顏色到這裏就没了」).
/// `:view-code` says so when it turns the colours on.
///
/// Warning: **閘只給稿子裏貼的那一段**（#423）。整份是代碼的檔走另一條路——留樹、
/// 只查看得見的那一塊、改一個字走增量——多長都染得起，所以那一種問 `:view-code`
/// 什麽都不該說。這一條兩種都驗。
#[test]
fn a_block_past_the_cap_keeps_one_colour_and_view_code_says_why() {
    use crate::markdown::Kind;
    let long: String = (0..5_100).map(|i| format!("x{i} = {i}\n")).collect();
    let tokens = |ed: &Editor, line: usize| -> Vec<Kind> {
        ed.markup_line_in(line, ed.block_of(line))
            .iter()
            .map(|s| s.kind)
            .collect()
    };

    // **整份是代碼的檔：没有閘了，照樣染。**
    let mut whole = loaded(&long);
    whole.execute(":syntax python").unwrap();
    assert!(
        tokens(&whole, 0)
            .iter()
            .any(|k| matches!(k, Kind::Token(_))),
        "兩萬行也染得起：{:?}",
        tokens(&whole, 0)
    );
    assert!(
        tokens(&whole, 5_000)
            .iter()
            .any(|k| matches!(k, Kind::Token(_))),
        "第五千行之後也染"
    );
    whole.execute(":view-code").unwrap();
    assert!(
        !whole.status().contains("5000"),
        "不該再說有閘：{}",
        whole.status()
    );

    // **稿子裏貼的那一段：閘還在。** 那一種是整份解析的，而一份貼進來的數據檔
    // 没人靠顏色讀。
    let mut ed = loaded(&format!("# 註\n\n```python\n{long}```\n"));
    assert!(
        tokens(&ed, 3).is_empty(),
        "past the cap nothing is coloured"
    );

    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('j'));
    // A plain toggle: off, then on again, and turning it on says why this
    // block keeps one colour.
    ed.execute(":view-code").unwrap();
    assert!(!ed.code_colours());
    ed.execute(":view-code").unwrap();
    assert!(ed.code_colours());
    let said = ed.status().to_string();
    assert!(
        said.contains("5100") || said.contains("5101"),
        "how long it is: {said}"
    );
    assert!(said.contains("5000"), "and what the cap is: {said}");

    // A short one says nothing about length, and is coloured.
    let mut ed = typed("x = 1\n");
    ed.execute(":syntax python").unwrap();
    ed.execute(":view-code").unwrap();
    ed.execute(":view-code").unwrap();
    assert!(!ed.status().contains("5000"), "{}", ed.status());
    assert!(!tokens(&ed, 0).is_empty());
}

/// A file that is code is one fence from top to bottom, and has no markup:
/// `# 註` in Python is a comment, not a heading (#420).
#[test]
fn a_code_file_is_coloured_whole_and_has_no_headings() {
    use crate::code::{Language, Token};
    use crate::markdown::{Block, Kind};
    assert_eq!(
        crate::syntax::from_extension("a.py"),
        Some(crate::syntax::Syntax::Code(Language::Python))
    );
    assert_eq!(
        crate::syntax::Syntax::parse("yml"),
        Some(crate::syntax::Syntax::Code(Language::Yaml))
    );
    let mut ed = typed("# 註\ndef f():\n    return 1");
    ed.execute(":syntax python").unwrap();
    assert_eq!(ed.block_of(0), Block::Prose, "not a heading");
    let kinds = |ed: &Editor, line: usize| -> Vec<Kind> {
        ed.markup_line_in(line, ed.block_of(line))
            .iter()
            .map(|s| s.kind)
            .collect()
    };
    assert_eq!(kinds(&ed, 0), [Kind::Token(Token::Comment)]);
    assert_eq!(kinds(&ed, 1).first(), Some(&Kind::Token(Token::Keyword)));
    // **`#` 開頭那一行不是章節**，這一條守着；而大綱本身列的是這個檔自己的符號
    // （照 helix 的 `空格 s`），所以它不是空的。
    let outline = ed.outline();
    assert!(
        !outline.iter().any(|(_, _, title)| title.contains("註")),
        "a comment is not a chapter: {outline:?}"
    );
    assert!(
        outline
            .iter()
            .any(|(_, _, title)| title.starts_with("def f")),
        "而函數在大綱上: {outline:?}"
    );
}

/// helix's four, on the horizontal page — `gj`/`gk` a line of the *file*,
/// `gh`/`gl` its ends — and **the same four, unturned, on a 縱書 page**.
///
/// 竪排的視覺方案只影響 `hjkl` 四個鍵：它們最常用，使用者難以自己調整。`gh gj gk
/// gl` 的邏輯性更大，不需要轉——它們名字裏那件事（一段、它的兩端）本來就不分方
/// 向。
#[test]
fn gj_gk_gh_gl_are_helix_s_four_and_do_not_turn_with_the_page() {
    let text = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳\n天地玄黃\n";
    let at = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.sel.head());
        (line, ed.sel.head() - rope.line_to_char(line))
    };
    let mut ed = typed(text);
    ed.set_wrap_width(10); // five characters a row: line 0 is four rows
    press(&mut ed, "ggll");
    press(&mut ed, "j");
    assert_eq!(at(&ed).0, 0, "j walks a drawn row, inside the paragraph");
    press(&mut ed, "gj");
    assert_eq!(at(&ed).0, 1, "gj is the next line of the file");
    press(&mut ed, "gk");
    assert_eq!(at(&ed).0, 0);
    press(&mut ed, "gl");
    assert_eq!(at(&ed), (0, 15));
    press(&mut ed, "gh");
    assert_eq!(at(&ed), (0, 0));

    // 竪排：**兩套方案逐格相同**，而且和橫排那四句話相同。
    for way in [
        yumete_cjk::VerticalKeys::Visual,
        yumete_cjk::VerticalKeys::Logical,
    ] {
        let mut ed = typed(text);
        ed.set_layout(crate::zong::Layout::Vertical);
        ed.set_vertical_keys(way);
        ed.set_zong_length(5); // 一縱五個字：第一段四縱
        press(&mut ed, "gg");
        press(&mut ed, "gj");
        assert_eq!(at(&ed).0, 1, "{way:?}：`gj` 是檔案的下一行");
        press(&mut ed, "gk");
        assert_eq!(at(&ed).0, 0, "{way:?}：`gk` 回去");
        press(&mut ed, "gl");
        assert_eq!(at(&ed), (0, 15), "{way:?}：`gl` 是段末");
        press(&mut ed, "gh");
        assert_eq!(at(&ed), (0, 0), "{way:?}：`gh` 是段首");
    }
}

/// **vim 鍵位下檔尾那條虛行進不去，helix 鍵位下進得去**。
///
/// 兩半：畫法一樣（那一格照畫，`~` 當行號，同 helix），走法隨鍵位。vim 裏末行
/// 按 `j` 是一次**失手**，連列都不動——不是走過去再夾回來，那樣光標會落在行尾，
/// 看着像往右跳了一格（`crates/yumete-core/src/editor/keys.rs` 的
/// `vim_cannot_reach` 記了為什麽）。
#[test]
fn the_row_a_final_newline_draws_is_vim_unreachable() {
    let mut ed = typed("foo\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    let was = ed.sel.head();
    press(&mut ed, "j");
    assert_eq!(ed.sel.head(), was, "vim：末行按 j 原地不動，連列都不動");
    press(&mut ed, "G");
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.sel.head()),
        0,
        "vim：G 也不去"
    );
    // helix 鍵位進得去：那一格是下一段要寫的地方。
    let mut ed = typed("foo\n");
    press(&mut ed, "gg");
    press(&mut ed, "j");
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.sel.head()),
        1,
        "helix：進得去"
    );
}

/// **程序文件一律橫排，而那不動讀者的設定**。
///
/// 縮進與對齊是那門語言語法的一部分，竪排把它們全毀了；行號、診斷那一欄也都
/// 建立在「一行一列」上。所以 `.rs` 畫成橫的——但小說那一份的竪排照舊留着，
/// 開一眼代碼再回去，稿子還是竪的。
#[test]
fn a_program_file_is_drawn_across_and_the_manuscript_keeps_its_vertical() {
    use crate::zong::Layout;
    let mut ed = Editor::new();
    ed.set_layout(Layout::Vertical);
    assert_eq!(ed.layout(), Layout::Vertical, "稿子是竪的");

    ed.set_syntax(crate::syntax::Syntax::Code(crate::code::Language::Rust));
    assert!(ed.writes_code());
    assert_eq!(ed.layout(), Layout::Horizontal, "程序畫成橫的");
    assert_eq!(ed.layout_wanted(), Layout::Vertical, "設定一個字没動");

    // `:vertical` 在程序文件上是**說一句**，不是偷偷把設定關掉。
    ed.execute(":vertical").unwrap();
    assert_eq!(ed.status(), say!("layout.code-is-horizontal"));
    assert_eq!(ed.layout_wanted(), Layout::Vertical, "說完了設定還在");

    // 回到稿子——竪排還在。
    ed.set_syntax(crate::syntax::Syntax::Markdown);
    assert_eq!(ed.layout(), Layout::Vertical, "回來還是竪的");
}

/// **`z` 那一層**（`zt`/`zz`/`zb`）。
///
/// Warning: 這個編輯器没有 viewport——視口住在 TUI 那一側，核心只回答「光標該坐在頁面第幾行」
/// （`page_inset`）。所以 `z` 那一層是往那個答案上加一次性的覆蓋。
#[test]
fn the_z_layer_aims_at_a_row_the_next_frame_will_leave_alone() {
    let (last, scrolloff) = (20usize, 3usize);
    let mut ed = typed("甲\n乙\n丙\n");
    // Warning: `typed()` 收尾按的是 `gg`，那是一次跳轉，而跳轉落中間。先按一個不是跳轉的鍵。
    press(&mut ed, "l");

    // 没按 `z` 的時候：光標舒舒服服在頁面上，別動。
    assert_eq!(ed.page_inset(Some(10), false, last, scrolloff), None);

    // `zt` 瞄的是第 `scrolloff` 行，不是第 0 行。
    press(&mut ed, "zt");
    let row = ed
        .page_inset(Some(0), false, last, scrolloff)
        .expect("有覆蓋");
    assert_eq!(row, scrolloff, "zt");

    // Warning: **這一條是整件事成不成立的關鍵。** 覆蓋是一次性的（下一個鍵清掉），視口是靠
    // 下一幀 `page_inset` 回一句「別動」纔留在原地的。瞄第 0 行的話，下一幀那句
    // `d < scrolloff` 立刻把它推開——按完 `zt` 隨便動一下，頁面自己往下跳三行。
    press(&mut ed, "l");
    assert_eq!(
        ed.page_inset(Some(row), false, last, scrolloff),
        None,
        "下一幀不會把它推開"
    );

    // `zz` 中間，`zc` 也是（同 helix）。
    press(&mut ed, "zz");
    assert_eq!(
        ed.page_inset(Some(0), false, last, scrolloff),
        Some(last / 2)
    );
    press(&mut ed, "l");
    press(&mut ed, "zc");
    assert_eq!(
        ed.page_inset(Some(0), false, last, scrolloff),
        Some(last / 2)
    );

    // `zb` 往回留一截，理由同 `zt`。
    press(&mut ed, "l");
    press(&mut ed, "zb");
    let row = ed
        .page_inset(Some(last), false, last, scrolloff)
        .expect("有覆蓋");
    assert_eq!(row, last - scrolloff, "zb");
    press(&mut ed, "l");
    assert_eq!(ed.page_inset(Some(row), false, last, scrolloff), None);

    // `z` 後面按了別的：說一句，不動。
    press(&mut ed, "l");
    press(&mut ed, "zx");
    assert_eq!(
        ed.page_inset(Some(10), false, last, scrolloff),
        None,
        "没有覆蓋"
    );
    assert!(!ed.status().is_empty(), "要說一句：{:?}", ed.status());
}

/// **The Unicode alarm names what the tinted cell stands for** (#252): on
/// the cell after a zero-width space, on the hidden one itself, and on an
/// odd space; nothing on an ordinary letter.
#[test]
fn the_alarm_names_the_hidden_character_at_the_caret() {
    let mut ed = typed("pri\u{200B}ce a\u{00A0}b\n");
    ed.goto_line(1);
    assert_eq!(ed.alarm_at_cursor(), None, "p is just p");
    press(&mut ed, "lll");
    assert_eq!(ed.alarm_at_cursor(), Some('\u{200B}'), "on the hidden one");
    press(&mut ed, "l");
    assert_eq!(
        ed.alarm_at_cursor(),
        Some('\u{200B}'),
        "on the c it hides before"
    );
    press(&mut ed, "llll");
    assert_eq!(
        ed.alarm_at_cursor(),
        Some('\u{00A0}'),
        "on the no-break space"
    );
}

/// **一行長過門槛就不上色、不藏標記、不分詞**（`:view-long-line`）。
///
/// vim 的 `synmaxcol`，同數（3000）。量出來的：一行 150 萬 ASCII 的 `.js`，
/// 一幀從 2.54 秒變成 0.05 秒；同樣字數切成 15000 行是 0.04 秒，兩邊一樣。
#[test]
fn a_line_past_the_limit_is_left_plain() {
    let short = "**粗**一句話。\n";
    let mut ed = typed(short);
    assert!(!ed.markup_runs_for_test(0).is_empty(), "短行照舊上色");
    assert!(!ed.segment_line(0).is_empty(), "短行照舊分詞");

    // 門槛改成 5：同一行立刻超標。
    ed.set_long_line(Some(5));
    assert!(ed.markup_runs_for_test(0).is_empty(), "超標了就不上色");
    assert!(ed.segment_line(0).is_empty(), "超標了也不分詞");

    // `off` ＝没有上限，多長都照舊畫。
    ed.set_long_line(None);
    assert!(!ed.markup_runs_for_test(0).is_empty(), "没有上限就照舊");
    assert_eq!(ed.long_line(), None);

    // 命令走得通，而且裸的是報告。
    ed.execute(":view-long-line 3000").unwrap();
    assert_eq!(ed.long_line(), Some(3000));
    ed.execute(":view-long-line").unwrap();
    assert_eq!(ed.long_line(), Some(3000), "裸的只報告，不改");
    assert_eq!(ed.status, say!("layout.long-line-on", 3000usize));
    ed.execute(":view-long-line off").unwrap();
    assert_eq!(ed.long_line(), None);
    assert_eq!(ed.status, say!("layout.long-line-off"));
}

/// **一行裏有一個製表符，那一行就不該每幀重算一遍**。
///
/// 50 萬字的文章每個按鍵要幾秒，200 萬字的卻不卡——量出來的差別就是那 97 個製表
/// 符：同樣長、同樣內容，有製表符的一幀 0.43 秒，没有的 0.04 秒。
///
/// 這支測試攣的是「答案記起來了」：同一行問兩次，第二次不再算。攣法是數時間——
/// 備忘命中與不命中的差距在長行上是兩個數量級，不會因為機器快慢而翻盤。
#[test]
fn a_tab_on_a_very_long_line_is_measured_once_not_once_a_row() {
    let mut line = String::new();
    for i in 0..200_000 {
        line.push(if i % 4000 == 3999 { '\t' } else { '一' });
    }
    line.push('\n');
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(&line));
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Text);
    ed.set_wrap_width(80);

    // 第一次：真算一遍。
    let cold = std::time::Instant::now();
    let first = ed.drawn_on_line(0).len();
    let cold = cold.elapsed();
    assert!(first >= 40, "五十個製表符都畫了格寬：{first}");

    // 後面幾次：記著的。折行每量一行就問一次，所以這才是常態。
    let warm = std::time::Instant::now();
    for _ in 0..20 {
        assert_eq!(ed.drawn_on_line(0).len(), first);
    }
    let warm = warm.elapsed();
    assert!(
        warm < cold,
        "二十次記著的比一次真算的還慢：{warm:?} 對 {cold:?}"
    );
}

/// **`j`/`k` 是 vim 和 helix 真的答不一樣的一處**（量出來的）。
///
/// vim 的 `j` 走文件的行——一段是一行，所以在長段落裏它跳整段——而 `gj` 走屏幕
/// 的行；helix 正好反過來（`default.rs` 的 `"j" | "down" => move_visual_line_down`，
/// `g` 那一層纔是 `move_line_down`）。兩套不共用一份。
///
/// Warning: **這一式只能在這一層驗。** `--shot --keys` 在畫第一幀**之前**重放按鍵，
/// 而折行寬度是 `frame_to()` 裏纔設的（`yumete-tui/src/lib.rs`），所以那一頭
/// `wrap_width()` 恆為 `None`，`move_row` 一律回落到文件的行——兩套鍵位看起來
/// 一模一樣，而那是離屏的假象，不是編輯器的行為。
#[test]
fn j_walks_the_screen_in_helix_and_the_file_in_vim() {
    // 一段長到要折三行，後面跟着另一段。
    let long = "那年冬天山下起了大雪".repeat(6);
    let where_to = |vim: bool| -> (usize, usize) {
        let mut ed = typed(&format!("{long}\n第二段。"));
        if vim {
            ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        }
        ed.set_wrap_width(40);
        ed.execute("goto 1").unwrap();
        ed.on_key(Key::Char('j'));
        let rope = ed.current_buffer().rope();
        let at = ed.cursor();
        (
            rope.char_to_line(at),
            at - rope.line_to_char(rope.char_to_line(at)),
        )
    };
    // helix：一屏行，所以還在第一段裏，只是往後挪了一屏的字。
    let (line, column) = where_to(false);
    assert_eq!(line, 0, "helix 的 j 還在第一段裏");
    assert!(column > 0, "而且往後挪了：第 {column} 個字");
    // vim：一整段，所以落在第二段的開頭。
    assert_eq!(where_to(true), (1, 0), "vim 的 j 跳到下一段");
}

/// `gj`/`gk` 是同一對的另一半，所以跟着翻過來。
#[test]
fn gj_walks_the_file_in_helix_and_the_screen_in_vim() {
    let long = "那年冬天山下起了大雪".repeat(6);
    let where_to = |vim: bool| -> (usize, usize) {
        let mut ed = typed(&format!("{long}\n第二段。"));
        if vim {
            ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        }
        ed.set_wrap_width(40);
        ed.execute("goto 1").unwrap();
        ed.on_key(Key::Char('g'));
        ed.on_key(Key::Char('j'));
        let rope = ed.current_buffer().rope();
        let at = ed.cursor();
        (
            rope.char_to_line(at),
            at - rope.line_to_char(rope.char_to_line(at)),
        )
    };
    assert_eq!(where_to(false), (1, 0), "helix 的 gj 跳到下一段");
    let (line, column) = where_to(true);
    assert_eq!(line, 0, "vim 的 gj 還在第一段裏");
    assert!(column > 0, "而且往後挪了：第 {column} 個字");
}

/// **vim's `g0`, `g^`, `gm` and `g$` go by the screen row** (`:h g0`),
/// measured in nvim 0.12 `--clean` at 20 columns, ten wide characters to a
/// row: the row's first character, its first non-blank, the one half the
/// width into it (its last on a short row), and its last; `3g$` goes two
/// rows down first. `dg0` is exclusive and `dg$` inclusive.
#[test]
fn vims_g0_and_g_dollar_go_by_the_screen_row() {
    let text = "一二三四五六七八九十甲乙丙丁戊己庚辛壬癸子丑寅卯辰\n  xy\n";
    let run = |keys: &str| {
        let mut ed = typed(text);
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        ed.set_wrap_width(20);
        ed.execute("goto 1").unwrap();
        press(&mut ed, keys);
        (ed.current_buffer().text(), vim_at(&ed))
    };
    assert_eq!(run("15lg0").1, (1, 11));
    assert_eq!(run("15lg^").1, (1, 11));
    assert_eq!(run("15lgm").1, (1, 16));
    assert_eq!(run("15lg$").1, (1, 20));
    assert_eq!(run("g$").1, (1, 10));
    assert_eq!(run("3g$").1, (1, 25));
    assert_eq!(run("gm").1, (1, 6));
    assert_eq!(run("22lgm").1, (1, 25), "a short row's last");
    assert_eq!(run("jg^").1, (2, 3));
    assert_eq!(
        run("15ldg0"),
        (
            "一二三四五六七八九十己庚辛壬癸子丑寅卯辰\n  xy\n".into(),
            (1, 11)
        )
    );
    assert_eq!(
        run("15ldg$"),
        (
            "一二三四五六七八九十甲乙丙丁戊子丑寅卯辰\n  xy\n".into(),
            (1, 16)
        )
    );
}

/// **vim 的 `whichwrap`：哪些鍵走得出一行的兩頭**。
///
/// 出廠和 vim 出廠一樣（`b`，也就是只有普通模式的退格跨得出去）；`h` `l` `<` `>`
/// 各管各的鍵，所以 `which_wrap = "h"` 只放開 `h`，方向鍵照舊停在行頭。
#[test]
fn which_wrap_says_which_keys_step_across_a_line_end() {
    // `abc` / `def`：往右跨落在 `d`（下一行第一個字），往左跨落在 `c`。
    let at = |flags: &str, keys: &[Key], vim: bool| -> usize {
        let mut ed = typed("abc\ndef");
        ed.set_key_preset(match vim {
            true => yumete_cjk::KeyPreset::Vim,
            false => yumete_cjk::KeyPreset::Helix,
        });
        ed.set_which_wrap(flags.to_string());
        ed.execute("goto 1").unwrap();
        for key in keys {
            ed.on_key(*key);
        }
        ed.cursor()
    };
    let (l, r, bs) = (Key::Char('l'), Key::Right, Key::Backspace);
    // 行尾按 `l`：没有那個字母就停在 `c`（下標 2），有就到 `d`（下標 4）。
    assert_eq!(at("", &[l, l, l], true), 2, "出廠不跨");
    assert_eq!(at("l", &[l, l, l], true), 4, "寫了 l 就跨");
    // **方向鍵歸 `<`/`>` 管，不歸 `h`/`l`。** vim 分開管，我們也分開。
    assert_eq!(at("l", &[l, l, r], true), 2, "l 放開了，→ 照舊停住");
    assert_eq!(at(">", &[l, l, r], true), 4, "寫了 > 纔輪到 →");
    // 往左：`h` 從下一行的行頭回到上一行最後一個字，不是回到換行符。
    assert_eq!(
        at("h", &[Key::Char('j'), Key::Char('h')], true),
        2,
        "回到 c"
    );
    assert_eq!(
        at("", &[Key::Char('j'), Key::Char('h')], true),
        4,
        "没寫就不動"
    );
    // 普通模式的退格是 `b`，而它是出廠就開着的那一個（同 vim）。
    assert_eq!(at("b", &[Key::Char('j'), bs], true), 2, "退格跨得回去");
    assert_eq!(at("", &[Key::Char('j'), bs], true), 4, "没寫就不動");
    // **helix 鍵位讀都不讀它**：那一邊本來就永遠跨。
    assert_eq!(at("", &[l, l, l], false), 3, "helix 走到換行符上");
}

/// **竪排下「走字」那個鍵走得出一段**——而**那個鍵是誰，兩套鍵位不同**。
///
/// 竪排裏「一行」是一整段，按 `j`/`k` 要跨得過去。`whichwrap` 管的是
/// `h`/`l`/`<`/`>` 這幾個**字母**，不是「只在橫排管」：視覺那一套下走字的是
/// `j`/`k`，vim 的 `whichwrap` 裏没有這兩個字母，照舊跨；行文那一套下走字的是
/// `h`/`l`，vim 鍵位下它們停在段尾，而 `[editor] which_wrap` 撥得開。helix 没有這道
/// 閘，兩套方案都跨。
#[test]
fn the_character_key_walks_out_of_a_paragraph_in_vertical() {
    use yumete_cjk::VerticalKeys::{Logical, Visual};
    // Warning: **問的是「走字那個鍵」，不是字母 `j`**：行文那一套下走字的是 `l`，
    // 視覺那一套下纔是 `j`。
    let after = |vim: bool, way: yumete_cjk::VerticalKeys, presses: usize, wrap: &str| -> usize {
        let mut ed = typed("那年冬天。\n雪下得早。");
        ed.set_key_preset(match vim {
            true => yumete_cjk::KeyPreset::Vim,
            false => yumete_cjk::KeyPreset::Helix,
        });
        ed.set_layout(yumete_cjk::Layout::Vertical);
        ed.set_vertical_keys(way);
        ed.set_which_wrap(wrap.to_string());
        ed.execute("goto 1").unwrap();
        let walk = match way {
            Logical => 'l',
            Visual => 'j',
        };
        for _ in 0..presses {
            ed.on_key(Key::Char(walk));
        }
        ed.cursor()
    };
    // 第一段五個字（下標 0–4），下標 5 是換行，6 起是第二段。
    for way in [Logical, Visual] {
        for vim in [false, true] {
            assert_eq!(
                after(vim, way, 4, ""),
                4,
                "vim={vim} {way:?}：走到段尾那個字"
            );
            // 這一格是唯一停下來的：vim 的 `l`，而 `whichwrap` 空着。
            let crosses = !(vim && way == Logical);
            assert_eq!(
                after(vim, way, 6, "") >= 6,
                crosses,
                "vim={vim} {way:?}：走得出去嗎，拿到 {}",
                after(vim, way, 6, "")
            );
        }
    }
    // 撥開那一格：`l` 寫進 `which_wrap`，vim 的行文那一套也跨得出去。
    assert!(
        after(true, Logical, 6, "l") >= 6,
        "which_wrap = \"l\" 之後跨得出去，拿到 {}",
        after(true, Logical, 6, "l")
    );
    // 而方向鍵永遠跨：它不歸 `vertical_keys` 管，也不歸 `whichwrap` 的字母管。
    let mut ed = typed("那年冬天。\n雪下得早。");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.set_layout(yumete_cjk::Layout::Vertical);
    ed.set_vertical_keys(Logical);
    ed.execute("goto 1").unwrap();
    for _ in 0..6 {
        ed.on_key(Key::Down);
    }
    assert!(ed.cursor() >= 6, "`Down` 走得出去，拿到 {}", ed.cursor());
}

/// **翻頁走的是視窗，光標只是跟着**。
///
/// 一直按 `C-d` 翻頁，光標不許在屏幕中間與底部之間來回跳。量出來的形狀（66 行的
/// 屏幕，光標在正中第 33 行）：
///
/// ```text
///        只按 scrolloff 跟      整半頁
///   C-d  視窗 4..69          視窗 34..99
///   C-d  視窗 67..132        視窗 67..132
///   C-u  視窗 67..132        視窗 34..99
/// ```
///
/// 視窗只按 `scrolloff` 跟一步的話，隔一下又追一大步；每一下都是整半頁，光標在屏
/// 幕上一動不動——vim 的 `CTRL-D`（「the cursor stays in the same screen line」）和
/// helix 的 `page_cursor_half_down` 都是這樣。
#[test]
fn a_half_page_keeps_the_cursor_on_the_same_screen_row() {
    let text: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    let mut ed = loaded(&text);
    ed.set_page(66, 10);
    ed.goto_line(33);
    // 跳轉那一格是一次性的，按一下清掉——不清的話下面問到的是「跳轉落在正中」。
    ed.on_key(Key::Char('l'));
    // 畫一幀：視窗 1..66，光標第 33 行，坐在第 32 列。
    assert_eq!(
        ed.page_inset(Some(32), false, 65, 3),
        None,
        "舒舒服服在頁面上，別動"
    );
    assert_eq!(ed.sat_at(), Some(32), "坐在第幾行，畫的那一支自己記下來");

    ed.on_key(Key::Ctrl('d'));
    assert_eq!(ed.cursor_line(), 65, "光標走了半頁");
    // 走完之後它離舊視窗的頭 65 行——換句話說貼着底邊。釘住的話視窗跟着挪。
    assert_eq!(
        ed.page_inset(Some(65), false, 65, 3),
        Some(32),
        "視窗跟着走，光標原地不動"
    );

    // 回來一樣。Warning: **`C-u` 常常正好落在視窗上邊一行**，而畫的那一支有一條
    // 「貼上邊就推 scrolloff」的修正——指定過坐在第幾行的時候那一條要讓路，
    // 否則視窗只挪三行而光標一下跳到頂上（`editor.aimed()`）。
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.cursor_line(), 32);
    assert!(ed.aimed(), "釘住了，畫的那一支不許再推它");
    assert_eq!(ed.page_inset(None, false, 65, 3), Some(32));
}

/// 到頭了就別釘：一步都没挪的時候釘住反而會把視窗拉過來，而使用者看到的是
/// 「按了没反應，頁面卻動了一下」。
#[test]
fn a_half_page_that_cannot_move_does_not_pin_the_page() {
    let text: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    let mut ed = loaded(&text);
    ed.set_page(66, 10);
    ed.goto_line(1);
    ed.on_key(Key::Char('l'));
    ed.page_inset(Some(0), false, 65, 3);
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.cursor_line(), 0, "已經在第一行");
    assert!(!ed.aimed(), "没挪就不釘");
}

#[test]
fn vertical_hjkl_say_the_same_thing_as_horizontal_by_default() {
    use crate::zong::Layout;
    use yumete_cjk::VerticalKeys::Logical;
    for keys in ["ll", "llh", "lll l", "llj", "lljk", "ll3j", "3lj", "ll3h"] {
        let keys: String = keys.chars().filter(|c| !c.is_whitespace()).collect();
        assert_eq!(
            walked(Layout::Vertical, Logical, &keys),
            walked(Layout::Horizontal, Logical, &keys),
            "`{keys}`：竪排和橫排說的不是同一句話"
        );
    }
}

/// 視覺那一套照舊——四個鍵指哪就走哪，等於把橫排那一套順時針轉九十度。
#[test]
fn the_visual_setting_turns_the_four_keys_ninety_degrees() {
    use crate::zong::Layout::Vertical;
    use yumete_cjk::VerticalKeys::{Logical, Visual};
    // 竪排視覺下 `3h` 走三**行**，而行文那一套下 `3j` 纔走三行。
    assert_eq!(
        walked(Vertical, Visual, "3h"),
        walked(Vertical, Logical, "3j")
    );
    // 反過來：視覺的 `3j` ＝ 行文的 `3l`，三個**字**。
    assert_eq!(
        walked(Vertical, Visual, "3j"),
        walked(Vertical, Logical, "3l")
    );
    // 而且兩套真的不同——上面兩條若是恆等式就什麼都没驗到。
    assert_ne!(
        walked(Vertical, Visual, "3h"),
        walked(Vertical, Logical, "3h")
    );
}

/// **方向鍵永遠視覺，不跟這個開關**。
///
/// 三家參考都按名字分家：Emacs 的 `C-f` 永遠邏輯而 `→` 看方向，CSS 規範裏
/// `forward`/`backward` 是邏輯而 `left`/`right` 是視覺。一個箭頭是方向的圖。
#[test]
fn the_arrow_keys_point_where_they_point_in_either_setting() {
    use crate::zong::Layout::Vertical;
    use yumete_cjk::VerticalKeys::{Logical, Visual};
    let arrow = |way, key| {
        let mut ed = typed(
            "第一行天地玄黃宇宙
第二行天地玄黃宇宙
第三行天地玄黃宇宙
",
        );
        ed.set_layout(Vertical);
        ed.set_vertical_keys(way);
        ed.on_key(Key::Char('g'));
        ed.on_key(Key::Char('g'));
        // Warning: **起手式也得是方向鍵**：`l` 在兩個模式下說的不是同一句話，
        // 拿它開頭，兩邊的目標欄就從不同的地方出發，驗到的是起手式不是箭頭。
        ed.on_key(Key::Down);
        ed.on_key(key);
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.cursor());
        (line, ed.cursor() - rope.line_to_char(line))
    };
    for key in [Key::Left, Key::Right, Key::Up, Key::Down] {
        assert_eq!(arrow(Logical, key), arrow(Visual, key), "{key:?}");
    }
    // 竪排下 `←` 走的是下一**行**（行往左排），`↓` 走的是下一個**字**。
    assert_eq!(arrow(Logical, Key::Left).0, 1, "← 到了第二行");
    assert_eq!(arrow(Logical, Key::Down), (0, 2), "↓ 再走一個字");
    assert_eq!(arrow(Logical, Key::Up), (0, 0), "↑ 走回去");
}

/// **只換使用者親手敲的鍵**，同 vim 的 `NV_RL`（`normal.c:874`：「not when the
/// result of a mapping or `x` translated to `dl`」）。
///
/// `[keys.normal]` 裏寫 `"Q" = "l"` 的人說的是「下一個字」。視覺那一套下若連展開
/// 出來的 `l` 也轉，它就成了「上一行」——而寫那一行的人看不見這一層。
#[test]
fn an_alias_expansion_is_not_turned_with_the_typed_keys() {
    use crate::zong::Layout::Vertical;
    use yumete_cjk::VerticalKeys::Logical;
    let mut aliased = std::collections::HashMap::new();
    aliased.insert("Q".to_string(), "@l".to_string());
    let go = |alias: bool| {
        let mut ed = typed(
            "第一行天地玄黃宇宙
第二行天地玄黃宇宙
",
        );
        ed.set_layout(Vertical);
        ed.set_vertical_keys(Logical);
        if alias {
            ed.set_key_aliases(aliased.clone());
        }
        ed.on_key(Key::Char('g'));
        ed.on_key(Key::Char('g'));
        ed.on_key(Key::Char(if alias { 'Q' } else { 'l' }));
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.cursor());
        (line, ed.cursor() - rope.line_to_char(line))
    };
    assert_eq!(go(true), go(false), "`Q` 展開成 `l`，走的該和 `l` 一樣");
}

/// **逐鍵把關：竪排行文那一套，每一個動作都該和橫排說同一句話**——`gj` `gk`、`J`
/// 這一類也在內。出廠是視覺那一套，而這一條守的是行文那一套。
///
/// 一頁的大小兩邊撥成一樣（`set_page`），於是連翻頁那一族都比得了——不然竪排一
/// 頁幾縱和橫排一頁幾行本來就不同，差出來的是螢幕不是鍵。
///
/// Warning: **這一條是張網，不是一條規矩。** 往後誰再給哪個鍵加一條「竪排下特別
/// 處理」，它當場紅。
#[test]
fn every_motion_lands_in_the_same_place_in_either_layout() {
    use crate::zong::Layout;
    let land = |layout: Layout, preset: yumete_cjk::KeyPreset, keys: &str| -> (usize, usize) {
        // Warning: **每一段都要短過兩邊的折行寬度**。`j` 走的是**畫出來的**那一
        // 行（橫排）／那一縱（竪排），`gj` 纔是檔案的行——helix 的分法，兩種排
        // 版逐鍵相同。段落一旦折了，兩邊折的寬度不同，差出來的是折行不是鍵。
        let text: String = (1..=60).map(|n| format!("第{n}行天地玄黃。\n")).collect();
        let mut ed = loaded(&text);
        ed.set_key_preset(preset);
        ed.set_layout(layout);
        // Warning: **要驗的那一套要自己釘住**：這一張網問的是「行文那一套下兩種排版
        // 說同一句話嗎」，而出廠值是視覺那一套。靠出廠值的話，出廠值一改這一條就紅，
        // 而紅的不是它要守的那件事。
        ed.set_vertical_keys(yumete_cjk::VerticalKeys::Logical);
        // 兩邊一樣大，翻頁那一族纔比得了。
        ed.set_page(12, 12);
        ed.set_zong_length(40);
        type_keys(&mut ed, "20G");
        // 從中段、行中出發：貼着邊的時候「走不動」和「走對了」長得一樣。
        type_keys(&mut ed, "lll");
        type_keys(&mut ed, keys);
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.cursor());
        (line, ed.cursor() - rope.line_to_char(line))
    };
    let every = [
        "h", "l", "j", "k", "3h", "3l", "3j", "3k", "w", "b", "e", "W", "B", "E", "0", "$", "^",
        "gh", "gl", "gj", "gk", "gs", "gg", "ge", "{", "}", "(", ")", "H", "L", "+", "-", "J", "K",
        "f天", "t天", "F天", "T天",
    ];
    for preset in [yumete_cjk::KeyPreset::Helix, yumete_cjk::KeyPreset::Vim] {
        for keys in every {
            assert_eq!(
                land(Layout::Vertical, preset, keys),
                land(Layout::Horizontal, preset, keys),
                "{preset:?} `{keys}`：竪排和橫排落在不同的地方"
            );
        }
    }
}

/// **`j` 走畫出來的那一行，`gj` 走檔案的那一行——兩種排版同一條規矩**。
///
/// 這是 helix 的分法，而竪排的「畫出來的那一行」就是一縱：一段折成三縱，`j` 走
/// 一縱，`gj` 直接到下一段。別把它當成不一致——橫排那邊没折、竪排那邊折了，看起
/// 來像兩個鍵說了兩句話，其實是折行寬度不同。
#[test]
fn j_walks_a_drawn_row_and_gj_walks_a_line_in_either_layout() {
    use crate::zong::Layout;
    let at = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        rope.char_to_line(ed.cursor())
    };
    // 一段二十四個字，折成每行／每縱八個：三行三縱。
    let text = "一二三四五六七八九十甲乙丙丁戊己庚辛壬癸子丑寅卯\n天地玄黃\n";
    for layout in [Layout::Horizontal, Layout::Vertical] {
        let mut ed = typed(text);
        ed.set_layout(layout);
        // 同上：這一條驗的是行文那一套下 `j` 與 `gj` 的分工。
        ed.set_vertical_keys(yumete_cjk::VerticalKeys::Logical);
        ed.set_wrap_width(16); // 八個漢字
        ed.set_zong_length(8);
        type_keys(&mut ed, "gg");
        type_keys(&mut ed, "j");
        assert_eq!(
            at(&ed),
            0,
            "{layout:?}：`j` 還在這一段裏，走的是畫出來的那一行"
        );
        type_keys(&mut ed, "gj");
        assert_eq!(at(&ed), 1, "{layout:?}：`gj` 是檔案的下一行");
    }
}

/// **太大的代碼檔不建樹**（3.91 GB 的 JSON 開進來會佔 40 GB）。
///
/// 量過的代價：361 MB 的 JSON，關掉上色峰值 1165 MB，開着 3526 MB——**檔案的 6.5
/// 倍**，而且三份都是整份的（逐行的 `Vec<String>`、接回去的 `source`、整份解析的那
/// 棵樹）。#423 對這一類檔不設五千行閘，理由是增量解析省得起時間——省的是時間，不
/// 是記憶體。
#[test]
fn a_code_file_past_the_cap_gets_no_tree() {
    // Warning: **靶寫成檔再開，別用 `typed`**：那一支是逐鍵輸入的，16 MiB 要跑 91
    // 秒，而這一條驗的是閘，不是輸入。
    let dir = tmp().join(format!("yumete-big-code-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let one = "fn 甲() { let 乙 = 丙(丁); }\n";
    let open = |name: &str, many: usize| {
        let at = dir.join(name);
        std::fs::write(&at, one.repeat(many)).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&at).unwrap();
        ed
    };
    let big = open("大.rs", (16 * 1024 * 1024) / one.len() + 64);
    assert!(
        big.current_buffer().rope().len_bytes() > 16 * 1024 * 1024,
        "靶要過得了閘"
    );
    assert!(
        big.code_file_line(0, crate::code::Language::Rust)
            .is_empty(),
        "過了閘就没有顏色"
    );

    // 同一份正文，小一點：照舊上色。
    let small = open("小.rs", 64);
    assert!(
        !small
            .code_file_line(0, crate::code::Language::Rust)
            .is_empty(),
        "閘底下的檔照舊上色"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **折了行的那一縱纔分得出兩套鍵位**。
///
/// vim 的 `j` 是行文的一行、`gj` 是視覺行；helix 正好相反。竪排下「視覺行」就是一
/// 縱，所以一段折成兩縱的時候，vim 的 `j` 要跨到**下一段**去，`gj` 只走到同一段的
/// 第二縱。兩套鍵位在竪排下不逐鍵相同：四個字母轉一圈進竪排那一支，拿到的是螢幕
/// 的單位。
///
/// Warning: **`every_motion_lands_in_the_same_place_in_either_layout` 攔不住它**，
/// 而且是結構上攔不住：那一張網的固定裝置每一段都**短過**兩邊的折行寬度（它自己
/// 的註釋寫着為什麼），於是「下一縱」和「下一段」是同一格，錯的和對的長得一樣。
/// 要分得出來，段落必須折。
#[test]
fn a_wrapped_column_tells_the_two_presets_apart() {
    use crate::zong::Layout;
    use yumete_cjk::KeyPreset::{Helix, Vim};
    // 兩段各二十二個字，一縱十一個：各折成兩縱。
    let text = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥\n\
                一二三四五六七八九十百千萬億兆京垓秭穰溝澗正\n";
    let at = |preset, keys: &str| -> (usize, usize) {
        let mut ed = typed(text);
        ed.set_key_preset(preset);
        ed.set_layout(Layout::Vertical);
        ed.set_vertical_keys(yumete_cjk::VerticalKeys::Logical);
        ed.set_zong_length(11);
        type_keys(&mut ed, "gg");
        type_keys(&mut ed, keys);
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.cursor());
        (line, ed.cursor() - rope.line_to_char(line))
    };
    // `lll` 先走到第四個字上——貼着邊的時候「走不動」和「走對了」長得一樣。
    assert_eq!(
        at(Vim, "lllj"),
        (1, 3),
        "vim 的 `j` 是行文的一行：下一段，同一個字序"
    );
    assert_eq!(
        at(Vim, "lllgj"),
        (0, 14),
        "vim 的 `gj` 是視覺行：同一段的第二縱"
    );
    assert_eq!(at(Helix, "lllj"), (0, 14), "helix 的 `j` 是視覺行");
    assert_eq!(at(Helix, "lllgj"), (1, 3), "helix 的 `gj` 是檔案的一行");
    // 回頭那一半也要對，不然 `gk` 會掉進退化的那一支去。
    assert_eq!(at(Vim, "lllgjgk"), (0, 3), "vim 的 `gk` 走回第一縱");
    assert_eq!(at(Vim, "llljk"), (0, 3), "vim 的 `k` 走回上一段");
    // **vim 的 `h`/`l` 不出這一段**：`whichwrap` 出廠不含 `h`。
    assert_eq!(at(Vim, "jh"), (1, 0), "段首按 `h` 停在原地");
    assert_eq!(at(Helix, "gjh"), (0, 22), "helix 那一邊照舊走出去——有意的");
}

/// **`:view-pages-vertical` / `:view-pages-horizontal` take 1–4 and nothing
/// else**: a count, not a switch, so `on`, `off`, `0` and `5` are refused,
/// and a bare one says the number.
#[test]
fn the_page_counts_take_one_to_four() {
    let mut ed = typed("x\n");
    assert!(ed.execute("view-pages-horizontal 2").is_ok());
    assert_eq!(ed.pages_horizontal(), 2);
    assert!(ed.execute("view-pages-vertical 3").is_ok());
    assert_eq!(ed.pages_vertical(), 3);
    assert_eq!(ed.pages_horizontal(), 2, "each layout keeps its own");
    for bad in ["on", "off", "0", "5"] {
        assert!(
            ed.execute(&format!("view-pages-horizontal {bad}")).is_err(),
            "{bad}"
        );
    }
    assert_eq!(ed.pages_horizontal(), 2);
    assert!(ed.execute("view-pages-horizontal").is_ok());
    assert!(!ed.status().is_empty(), "a bare one says the number");
    assert!(ed.execute("view-bands 2").is_err(), "the old name is gone");
}

/// `:line-numbers`: a word sets how the gutter counts for the session, bare
/// says which is on; the config seeds the baseline.
#[test]
fn line_numbers_are_chosen_for_the_session_and_reported_bare() {
    use crate::editor::LineNumbers;
    let mut ed = typed("一\n二\n三\n");
    assert_eq!(ed.line_numbers(), LineNumbers::Absolute);
    ed.execute(":line-numbers").unwrap();
    assert_eq!(
        ed.status(),
        say!("view.line-numbers", say!("label.line-numbers.absolute"))
    );
    ed.execute(":line-numbers relative").unwrap();
    assert_eq!(ed.line_numbers(), LineNumbers::Relative);
    assert_eq!(
        ed.status(),
        say!("view.line-numbers", say!("label.line-numbers.relative"))
    );
    ed.execute(":ln none").unwrap();
    assert_eq!(ed.line_numbers(), LineNumbers::None);
    assert!(ed.execute(":line-numbers sideways").is_err());
    // The config's word is only the baseline under the session's choice.
    ed.set_line_numbers_baseline(LineNumbers::Relative);
    assert_eq!(ed.line_numbers(), LineNumbers::None);
}

/// **A count goes through `z`** (measured in nvim and helix): vim's `20zt`
/// puts line 20 at the top, the column kept, and `3zF` folds three lines;
/// helix's `3zj` scrolls three, and so do `z3j` and `Z3j`, where a count
/// before `Z` is dropped.
#[test]
fn a_count_goes_through_z() {
    let text: String = (0..40).map(|n| format!("第{n:02}行。\n")).collect();
    let at = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.sel.head());
        (line, ed.sel.head() - rope.line_to_char(line))
    };
    let mut ed = typed_vim(&text);
    press(&mut ed, "30Gll20zt");
    assert_eq!(at(&ed), (19, 2));
    assert!(matches!(ed.aim, Some(crate::editor::Aim::Top)));
    press(&mut ed, "gg3zF");
    assert!(ed.fold_head(0) && ed.line_is_folded(2) && !ed.line_is_folded(3));

    let row = |ed: &Editor| match ed.aim {
        Some(crate::editor::Aim::Row(n)) => n,
        _ => usize::MAX,
    };
    let mut ed = typed(&text);
    let rope = ed.current_buffer().rope().clone();
    let page = |ed: &mut Editor| ed.set_page_span(rope.line_to_char(10), rope.line_to_char(30));
    ed.goto_line(21);
    page(&mut ed);
    press(&mut ed, "3zj");
    assert_eq!(row(&ed), 7, "3zj: the top from 10 to 13");
    page(&mut ed);
    press(&mut ed, "zj");
    assert_eq!(row(&ed), 9, "the count is spent");
    page(&mut ed);
    press(&mut ed, "z3j");
    assert_eq!(row(&ed), 7, "z3j");
    page(&mut ed);
    press(&mut ed, "Z3j");
    assert_eq!(row(&ed), 7, "Z3j");
    page(&mut ed);
    press(&mut ed, "j");
    assert_eq!(row(&ed), 9, "the next key in Z starts from no count");
    ed.on_key(Key::Esc);
    page(&mut ed);
    press(&mut ed, "3Zj");
    assert_eq!(row(&ed), 9, "a count before Z is dropped");
}

/// **A page scrolls the view and pushes the cursor in by scrolloff**, on
/// numbers measured in nvim (22 rows, scrolloff 5) and in helix: vim's `C-f`
/// is the height less two lines, `count` times, the column kept; helix's is
/// the height, the cursor at the line's start.
#[test]
fn a_page_scrolls_the_view_and_pushes_the_cursor_by_scrolloff() {
    let text: String = (1..=200).map(|n| format!("    line {n}\n")).collect();
    let at = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.sel.head());
        (line, ed.sel.head() - rope.line_to_char(line))
    };
    let view = |ed: &mut Editor, top: usize| {
        let rope = ed.current_buffer().rope().clone();
        ed.set_page_span(rope.line_to_char(top), rope.line_to_char(top + 22));
        ed.page_inset(Some(0), false, 21, 5);
    };
    let mut ed = typed_vim(&text);
    press(&mut ed, "gg0ll");
    view(&mut ed, 0);
    ed.on_key(Key::Ctrl('f'));
    assert_eq!(at(&ed), (25, 2), "nvim: top 21, cursor 26, column kept");
    view(&mut ed, 0);
    press(&mut ed, "gg0");
    press(&mut ed, "3");
    ed.on_key(Key::Ctrl('f'));
    assert_eq!(at(&ed).0, 65, "nvim: 3 C-f, top 61, cursor 66");
    press(&mut ed, "100G0");
    view(&mut ed, 89);
    ed.on_key(Key::Ctrl('b'));
    assert_eq!(at(&ed).0, 85, "nvim: top 70, cursor 86");

    let mut ed = loaded(&text);
    press(&mut ed, "ggll");
    view(&mut ed, 0);
    ed.on_key(Key::Ctrl('f'));
    assert_eq!(at(&ed), (27, 0), "helix: a whole height, the line's start");
    press(&mut ed, "gg");
    view(&mut ed, 0);
    press(&mut ed, "zj");
    assert_eq!(
        at(&ed).0,
        6,
        "helix: zj at the top pushes the cursor to top + scrolloff"
    );
}

/// **A page counted short is not the file's end**: when the rows this side
/// counts on the drawn page fall short of the window (an indented front
/// matter wrapped with its hanging indent), vim's `C-d` must not read it as
/// the end of the file, refuse to scroll, and send the cursor back to the
/// page's first line.
#[test]
fn vims_half_page_scrolls_a_page_counted_short() {
    let text: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    let mut ed = typed_vim(&text);
    press(&mut ed, "gg");
    let rope = ed.current_buffer().rope().clone();
    // Ten rows on the screen, eight of them counted here.
    ed.set_page(10, 80);
    ed.set_page_span(0, rope.line_to_char(8));
    ed.page_inset(Some(0), false, 9, 0);
    ed.on_key(Key::Ctrl('d'));
    let top = ed.current_buffer().rope().char_to_line(ed.page_span.0) + 1;
    let line = ed.current_buffer().rope().char_to_line(ed.sel.head()) + 1;
    assert!(
        top > 1 && line > 1,
        "C-d scrolls on: top {top}, cursor {line}"
    );
}

/// **vim's `C-d` `C-u` and the ends of the file** (numbers from nvim on 10
/// rows of 100 lines): a count is 'scroll' from then on, the cursor moves as
/// far as the view would whatever the view does, and scrolloff is kept in
/// from the edges but not past the file's ends. `C-f` with the last line in
/// view shows it alone at the top. helix's `C-d` takes no count.
#[test]
fn vims_half_page_keeps_its_count_and_the_ends_of_the_file() {
    let text: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    let line = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.sel.head()) + 1;
    let top = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.page_span.0) + 1;
    let view = |ed: &mut Editor, top: usize, so: usize| {
        let rope = ed.current_buffer().rope().clone();
        let end = (top - 1 + 10).min(100);
        let to = match end {
            100 => rope.len_chars(),
            _ => rope.line_to_char(end),
        };
        ed.set_page(10, 80);
        ed.set_page_span(rope.line_to_char(top - 1), to);
        ed.page_inset(Some(0), false, 9, so);
    };
    let mut ed = typed_vim(&text);
    press(&mut ed, "gg");
    view(&mut ed, 1, 3);
    ed.on_key(Key::Ctrl('d'));
    assert_eq!((top(&ed), line(&ed)), (6, 9), "nvim: top 6, cursor 9");
    // 'scroll' from a count, kept.
    press(&mut ed, "gg");
    view(&mut ed, 1, 0);
    press(&mut ed, "3");
    ed.on_key(Key::Ctrl('d'));
    assert_eq!((top(&ed), line(&ed)), (4, 4));
    ed.on_key(Key::Ctrl('d'));
    assert_eq!((top(&ed), line(&ed)), (7, 7), "the count stays");
    press(&mut ed, "50G");
    view(&mut ed, 46, 3);
    press(&mut ed, "3");
    ed.on_key(Key::Ctrl('u'));
    assert_eq!((top(&ed), line(&ed)), (43, 47));
    // The last line in view: the cursor moves, the view does not.
    press(&mut ed, "95G");
    view(&mut ed, 91, 3);
    press(&mut ed, "5");
    ed.on_key(Key::Ctrl('d'));
    assert_eq!((top(&ed), line(&ed)), (91, 100));
    press(&mut ed, "92G");
    view(&mut ed, 92, 0);
    ed.on_key(Key::Ctrl('f'));
    assert_eq!((top(&ed), line(&ed)), (100, 100), "nvim: line 100 alone");
    // `H` and `L` keep scrolloff from the edges, but none above line 1.
    press(&mut ed, "gg");
    view(&mut ed, 1, 3);
    press(&mut ed, "L");
    assert_eq!(line(&ed), 7);
    press(&mut ed, "H");
    assert_eq!(line(&ed), 1);
    press(&mut ed, "50G");
    view(&mut ed, 46, 3);
    press(&mut ed, "H");
    assert_eq!(line(&ed), 49);

    let mut ed = typed(&text);
    press(&mut ed, "gg");
    view(&mut ed, 1, 0);
    press(&mut ed, "3");
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(line(&ed), 6, "helix: half the view, the count not read");
}

/// **vim's margin below the cursor rounds up** (nvim's `cursor_correct`):
/// with scrolloff at least half the window, `C-b`, `C-y` and `L` leave the
/// cursor on the upper of the two middle rows, as `C-f` and `H` do.
#[test]
fn vims_margin_below_the_cursor_rounds_up() {
    let text: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    let line = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.sel.head()) + 1;
    let view = |ed: &mut Editor, top: usize, rows: usize| {
        let rope = ed.current_buffer().rope().clone();
        ed.set_page(rows, 80);
        ed.set_page_span(
            rope.line_to_char(top - 1),
            rope.line_to_char(top - 1 + rows),
        );
        ed.page_inset(Some(0), false, rows - 1, 5);
    };
    let mut ed = typed_vim(&text);
    press(&mut ed, "60G");
    view(&mut ed, 58, 6);
    ed.on_key(Key::Ctrl('b'));
    assert_eq!(line(&ed), 56, "nvim: six rows, top 54, the third row");
    press(&mut ed, "60G");
    view(&mut ed, 56, 10);
    ed.on_key(Key::Ctrl('b'));
    assert_eq!(line(&ed), 52, "nvim: ten rows, top 48, the fifth row");
    press(&mut ed, "50G");
    view(&mut ed, 46, 10);
    ed.on_key(Key::Ctrl('y'));
    assert_eq!(line(&ed), 49, "nvim: C-y, top 45");
    press(&mut ed, "50G");
    view(&mut ed, 46, 10);
    press(&mut ed, "L");
    assert_eq!(line(&ed), 50, "nvim: L, the fifth row");
    press(&mut ed, "60G");
    view(&mut ed, 56, 10);
    ed.on_key(Key::Ctrl('f'));
    assert_eq!(
        line(&ed),
        68,
        "C-f was right already: top 64, the fifth row"
    );
}

/// **Where vim's page puts a cursor that left it** (nvim's `update_topline`
/// on 100 numbered lines): a step just past the top scrolls by scrolloff
/// unless that is half the window, and then the cursor is centred with the
/// page filled to the file's end; a page `C-f` left at the end stays until
/// the cursor moves.
#[test]
fn vims_page_follows_a_cursor_above_it_as_nvim_does() {
    use crate::editor::Landing;
    // `G C-f k`, scrolloff 3: line 99, one row above the page at line 100.
    assert_eq!(
        Editor::vim_landing_row(10, 3, Landing::Above(1), 1),
        8,
        "ten rows: top 91"
    );
    assert_eq!(
        Editor::vim_landing_row(20, 3, Landing::Above(1), 1),
        3,
        "twenty rows: top 96"
    );
    assert_eq!(
        Editor::vim_landing_row(10, 3, Landing::Above(3), 3),
        6,
        "G C-f 3k: top 91"
    );
    assert_eq!(
        Editor::vim_landing_row(10, 3, Landing::Above(3), 50),
        4,
        "50G 7k: top 39"
    );
    // The page `C-f` left holds through a count.
    let text: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    let mut ed = typed_vim(&text);
    press(&mut ed, "G");
    let rope = ed.current_buffer().rope().clone();
    ed.set_page(10, 80);
    ed.set_page_span(rope.line_to_char(90), rope.len_chars());
    ed.page_inset(Some(9), false, 9, 3);
    ed.on_key(Key::Ctrl('f'));
    assert_eq!(
        ed.page_inset(Some(0), false, 9, 3),
        Some(0),
        "line 100 alone at the top"
    );
    press(&mut ed, "3");
    assert_eq!(
        ed.page_inset(Some(0), false, 9, 3),
        None,
        "a count does not move the page"
    );
    press(&mut ed, "k");
    assert_eq!(ed.page_inset(None, false, 9, 3), Some(4), "a move does");
}

/// **helix halves a large scrolloff unevenly** (`view.rs`): on a ten-row page
/// scrolloff 5 keeps (10−1)/2 = 4 rows above the cursor and 10/2 = 5 below,
/// so `50gg` puts line 50 on the fifth row (top 46).
#[test]
fn helix_keeps_one_row_more_below_on_an_even_page() {
    let text: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    let mut ed = typed(&text);
    ed.note_scrolloff(5);
    let (last, so) = (9, 4);
    press(&mut ed, "50gg");
    assert_eq!(
        ed.page_inset(None, false, last, so),
        Some(4),
        "50gg: top 46"
    );
    assert_eq!(
        ed.page_inset(Some(5), false, last, so),
        Some(4),
        "row 5 is inside the five below"
    );
    assert_eq!(
        ed.page_inset(Some(4), false, last, so),
        None,
        "row 4 leaves five below"
    );
    assert_eq!(
        ed.page_inset(None, true, last, so),
        Some(4),
        "from below: four above"
    );
    // vim keeps the even split.
    let mut ed = typed(&text);
    ed.execute(":keymap vim").unwrap();
    ed.note_scrolloff(5);
    press(&mut ed, "50gg");
    assert_eq!(ed.page_inset(Some(5), false, last, so), None);
}

/// **helix's page centres only some moves off it** (hx 25.07.1, 200 lines on
/// 22 rows, scrolloff 5): a search hit and the jump list land in the middle
/// (`ensure_cursor_in_view_center`); `ge`, `gg`, `30j` scroll as little as
/// scrolloff allows (`ensure_cursor_in_view`). vim's other surfaces centre
/// them all.
#[test]
fn helix_centres_a_search_and_the_jump_list_and_nothing_else() {
    let text: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    let (last, so) = (21, 5);
    let mut ed = loaded(&text);
    press(&mut ed, "ge");
    assert_eq!(
        ed.page_inset(None, false, last, so),
        Some(last - so),
        "ge: top 184"
    );
    press(&mut ed, "gg");
    assert_eq!(
        ed.page_inset(None, true, last, so),
        Some(so),
        "gg from the end"
    );
    press(&mut ed, "30j");
    assert_eq!(
        ed.page_inset(None, false, last, so),
        Some(last - so),
        "30j: top 15"
    );
    press(&mut ed, "/line 150");
    ed.on_key(Key::Enter);
    assert_eq!(ed.cursor_line(), 149);
    assert_eq!(
        ed.page_inset(None, false, last, so),
        Some(last / 2),
        "a search: top 140"
    );
    // A hit on the page leaves it, as before.
    assert_eq!(
        ed.page_inset(Some(8), false, last, so),
        None,
        "a hit in view"
    );
    press(&mut ed, "gg");
    press(&mut ed, "n");
    assert_eq!(ed.page_inset(None, false, last, so), Some(last / 2), "n");
    // Back to where `/` was typed (helix's `n` notes no jump).
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor_line(), 30);
    assert_eq!(ed.page_inset(None, true, last, so), Some(last / 2), "C-o");
    ed.on_key(Key::Ctrl('i'));
    assert_eq!(ed.page_inset(None, false, last, so), Some(last / 2), "C-i");
    // A step after a jump is a step again.
    press(&mut ed, "30j");
    assert_eq!(
        ed.page_inset(None, false, last, so),
        Some(last - so),
        "30j after C-i"
    );

    let mut ed = typed_vim(&text);
    press(&mut ed, "G");
    assert_eq!(ed.page_inset(None, false, last, so), Some(last / 2), "vim");
    press(&mut ed, "30k");
    assert_eq!(ed.page_inset(None, true, last, so), Some(last / 2), "vim");
}

/// **helix's `gd` centres even a place on the page** (`align_view`, hx
/// 25.07.1: `gd` from line 104 to line 100 on a page from line 88 leaves line
/// 90 at the top), until the cursor moves on. vim's leaves the page.
#[test]
fn helix_centres_a_definition_even_on_the_page() {
    let dir = tmp().join(format!("yumete-centred-definition-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.rs");
    std::fs::write(
        &path,
        (1..=200).map(|n| format!("// {n}\n")).collect::<String>(),
    )
    .unwrap();
    for vim in [false, true] {
        let mut ed = Editor::new();
        if vim {
            ed.execute(":keymap vim").unwrap();
        }
        ed.open_file(&path).unwrap();
        ed.asked_where_from = Some((ed.current_buffer().id(), ed.sel.head()));
        ed.go_to_definition(&crate::lsp::Place {
            path: path.clone(),
            line: 99,
            utf16_column: 0,
        });
        assert_eq!(ed.cursor_line(), 99);
        let want = (!vim).then_some(10);
        assert_eq!(ed.page_inset(Some(7), false, 21, 5), want, "vim {vim}");
        // The wheel can move the cursor with no key: the page is left alone.
        ed.scroll(1, false);
        assert_eq!(ed.page_inset(Some(11), false, 21, 5), None, "vim {vim}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **vim's page below the cursor** (nvim, ten rows, 100 lines): near, the
/// page scrolls as far as scrolloff asks; far enough that the rows fill the
/// window, the cursor is centred one row low on an even window (`20G` from
/// the top: the sixth row); further than the window, one row high.
#[test]
fn vims_page_follows_a_cursor_below_it_as_nvim_does() {
    use crate::editor::Landing;
    let row =
        |height, so, rows| Editor::vim_landing_row(height, so, Landing::Below(Some(rows)), 80);
    assert_eq!(row(10, 0, 19), 5, "20G: top 15");
    assert_eq!(row(10, 0, 49), 4, "50G: top 46");
    assert_eq!(Editor::vim_landing_row(10, 0, Landing::Below(None), 80), 4);
    assert_eq!(row(10, 0, 10), 9, "j off the bottom: one row");
    assert_eq!(row(10, 0, 14), 9, "9j5j: still the bottom row");
    assert_eq!(row(10, 0, 15), 5, "9j6j: top 11");
    assert_eq!(row(10, 0, 20), 5, "9j11j: top 16");
    assert_eq!(row(10, 0, 21), 4, "9j12j: top 18");
    assert_eq!(row(11, 0, 21), 5, "eleven rows, 10j11j: top 17");
    assert_eq!(row(10, 3, 14), 6, "scrolloff 3, 9j8j: top 12");
    assert_eq!(row(10, 3, 15), 5, "scrolloff 3, 9j9j: top 14");
    // At the end of the file the page fills down to its last line.
    assert_eq!(
        Editor::vim_landing_row(10, 0, Landing::Below(None), 0),
        9,
        "G: the last row"
    );
    assert_eq!(
        Editor::vim_landing_row(10, 3, Landing::Below(Some(10)), 1),
        8,
        "j onto line 99: top 91"
    );
    // scrolloff half an even window (the default 5 on ten rows): `17G`
    // from the top lands on the fifth row, top 13, as nvim's.
    assert_eq!(row(10, 5, 16), 4, "17G, scrolloff 5: top 13");
}

/// **A scrolloff over half the window and vim's `zb`** (nvim, six rows,
/// scrolloff 5): `zb` leaves the cursor on the third row, as `zt` does, not
/// the fourth that scrolloff halved would say.
#[test]
fn vims_zb_with_a_scrolloff_over_half_the_window() {
    let text: String = (1..=100).map(|n| format!("line {n}\n")).collect();
    let mut ed = typed_vim(&text);
    press(&mut ed, "50G");
    ed.note_scrolloff(5);
    ed.page_inset(Some(2), false, 5, 2);
    press(&mut ed, "zb");
    assert_eq!(
        ed.page_inset(Some(2), false, 5, 2),
        Some(2),
        "nvim: the third row"
    );
    press(&mut ed, "zt");
    assert_eq!(ed.page_inset(Some(2), false, 5, 2), Some(2));
    ed.note_scrolloff(3);
    press(&mut ed, "zb");
    assert_eq!(
        ed.page_inset(Some(2), false, 5, 2),
        Some(3),
        "scrolloff 3: the fourth, as before"
    );
}

/// **vim's `zt` `zz` `zb` near the ends of the file with scrolloff at least
/// half the window** (nvim 0.12, measured with `scripts/oracle/view_sweep.py`):
/// they land where vim's scrolling functions count them to, not a line or two
/// off. `zt` on the second line from the end keeps scrolloff above, the lines
/// below not being there; `zz` is corrected for scrolloff while the page is
/// full.
#[test]
fn vims_z_near_the_ends_with_a_scrolloff_of_half_the_window() {
    let text: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    // (keys, rows, scrolloff, nvim's top line)
    for (keys, rows, so, top) in [
        ("199Gzt", 8, 5, 194),
        ("196Gzt", 10, 5, 191),
        ("198Gzt", 5, 3, 196),
        ("5Gzb", 8, 5, 1),
        ("100Gzb", 6, 5, 98),
        ("197Gzz", 6, 3, 194),
        ("198Gzz", 6, 3, 196),
        ("198Gzz", 4, 2, 196),
    ] {
        let mut ed = typed_vim(&text);
        ed.note_scrolloff(so);
        let last = rows - 1;
        let (line, z) = keys.split_at(keys.len() - 2);
        press(&mut ed, line);
        ed.page_inset(None, false, last, so.min(last / 2));
        press(&mut ed, z);
        let row = ed.page_inset(Some(0), false, last, so.min(last / 2));
        assert_eq!(
            row.map(|r| ed.cursor_line() + 1 - r),
            Some(top),
            "nvim: {keys}, {rows} rows, scrolloff {so}"
        );
    }
}

/// **vim's `z` is vim's**: no helix view keys in it (`z␣` `z⌫` `z/` …), and
/// `Z` with the flavour off does not go into helix's sticky view through the
/// held `Z` of `ZZ`. With the flavour on, the sticky view is helix's whole:
/// `j` scrolls there.
#[test]
fn vims_z_is_vims_and_its_sticky_z_is_helixs() {
    let text: String = (0..40).map(|n| format!("第{n:02}行。\n")).collect();
    let line = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.sel.head());
    let mut ed = typed_vim(&text);
    press(&mut ed, "gg");
    ed.on_key(Key::Char('z'));
    ed.on_key(Key::Char(' '));
    assert!(
        ed.status().contains('z'),
        "z␣ is not a key here: {}",
        ed.status()
    );
    assert!(ed.pending == Pending::None);
    ed.execute(":keymap-yumete-flavor off").unwrap();
    press(&mut ed, "Zjx");
    assert!(ed.pending == Pending::None, "no sticky view");
    assert!(
        ed.current_buffer().text().starts_with("00行"),
        "j eaten, x deleted on line 1"
    );
    ed.execute(":keymap-yumete-flavor basic").unwrap();
    let rope = ed.current_buffer().rope().clone();
    ed.set_page_span(rope.line_to_char(0), rope.line_to_char(20));
    press(&mut ed, "ggZjj");
    assert!(ed.pending == Pending::AimStuck);
    assert_eq!(line(&ed), 2, "j scrolls in Z, pushing the cursor along");
    ed.on_key(Key::Esc);
}

/// **The view sideways** with wrapping off (numbers from nvim on 80
/// columns): vim's `zh` `zl` `zH` `zL` `zs` `ze`, helix's `zm`; the view
/// stops at the cursor line's last character and pushes the cursor in.
#[test]
fn the_view_goes_sideways_with_wrapping_off() {
    let long: String = (0..300).map(|i| (b'a' + (i % 26) as u8) as char).collect();
    let text = format!("xxxxxxxxxx {long}\nshort line\n");
    let col = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        ed.sel.head() - rope.line_to_char(rope.char_to_line(ed.sel.head()))
    };
    let mut ed = typed_vim(&text);
    ed.execute(":view-wrap").unwrap();
    let run = |ed: &mut Editor, left: usize, keys: &str| {
        ed.note_sideways(left, 80);
        press(ed, keys);
        ed.take_side_aim()
    };
    assert_eq!(run(&mut ed, 0, "gg0zl"), Some(1));
    assert_eq!(col(&ed), 1, "nvim: leftcol 1, cursor pushed to col 2");
    assert_eq!(run(&mut ed, 0, "gg050zl"), Some(50));
    assert_eq!(col(&ed), 50);
    assert_eq!(run(&mut ed, 0, "gg0zL"), Some(40));
    assert_eq!(run(&mut ed, 20, "gg099lzh"), Some(19));
    assert_eq!(col(&ed), 98, "nvim: col 99, pushed in from the right edge");
    assert_eq!(run(&mut ed, 20, "gg099lzH"), Some(0));
    assert_eq!(col(&ed), 79, "nvim: pushed to the right edge");
    assert_eq!(run(&mut ed, 20, "gg099lzs"), Some(99));
    assert_eq!(run(&mut ed, 20, "gg099lze"), Some(20));
    assert_eq!(
        run(&mut ed, 0, "2G050zl"),
        Some(9),
        "nvim: no further than the line's last character"
    );
    assert_eq!(col(&ed), 9);
    assert_eq!(run(&mut ed, 0, "gg0z5l"), Some(5), "z5l is 5zl");
    assert_eq!(
        run(&mut ed, 0, "gg02z5l"),
        Some(10),
        "the two counts multiply"
    );
    assert_eq!(run(&mut ed, 0, "gg0z5j"), None, "z5j is not a key");
    assert!(ed.pending == Pending::None);

    let mut ed = loaded(&text);
    ed.execute(":view-wrap").unwrap();
    ed.note_sideways(0, 80);
    press(&mut ed, "gg99lzm");
    assert_eq!(
        ed.take_side_aim(),
        Some(59),
        "helix: the cursor's column in the middle"
    );

    let mut ed = typed_vim(&text);
    ed.note_sideways(0, 80);
    press(&mut ed, "gg0zl");
    assert_eq!(ed.take_side_aim(), None, "wrapped: nothing to the side");
}

/// **A line of more than one key stays in the text**: binding `gh` leaves
/// the preview's `g` alone, so `gg` still goes to the top and `gn` to the
/// next tab.
#[test]
fn a_two_key_line_leaves_the_pages_g_alone() {
    let (mut ed, dir) = a_typst_book("gh");
    let main = dir.join("main.typ");
    ed.open_page_window(main.clone()).unwrap();
    ed.set_key_aliases(key_lines(&[("gh", "goto_line_start")]));
    press(&mut ed, " ww");
    assert!(ed.page_window_has_the_keys());
    press(&mut ed, "G");
    press(&mut ed, "gg");
    press(&mut ed, "3gg");
    assert_eq!(
        ed.take_page_steps(),
        vec![PageStep::Bottom, PageStep::Top, PageStep::Goto(3)]
    );
    press(&mut ed, "gn");
    assert!(!ed.page_window_has_the_keys(), "gn went to the next tab");
    std::fs::remove_dir_all(&dir).ok();
}

/// **Switching the layout moves no window**: a Markdown file with its
/// preview on the right stays so through `:vertical` on and off in
/// the text — the screen is not laid out by the page the keys are on. A
/// preview opened from a 縱書 page goes below it, where the columns leave
/// room, and `C-w j` `k` go to the window drawn there.
/// **`:redraw`**, and `:preview-redraw` its second spelling, ask the front
/// end once for the whole screen; typing asks nothing.
#[test]
fn redraw_is_taken_once() {
    let (mut ed, dir) = a_markdown_note("redraw");
    assert!(!ed.take_redraw());
    for spelling in [":redraw", ":preview-redraw", ":redr"] {
        ed.execute(spelling).unwrap();
        assert!(ed.take_redraw(), "{spelling}");
        assert!(!ed.take_redraw(), "{spelling} taken");
    }
    for c in "ihello".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    assert!(!ed.take_redraw(), "typing");
    std::fs::remove_dir_all(&dir).ok();
}

/// **The wheel over a window opened to show something leaves it showing
/// it**: the mark, the caption and the `Esc` that puts it away all stay,
/// and only its caret moves.
#[test]
fn the_wheel_over_a_shown_window_keeps_what_it_was_opened_to_show() {
    let text: String = (1..=60).map(|n| format!("line {n:02}\n")).collect();
    let mut ed = typed(&text);
    let at = ed.current_buffer().rope().line_to_char(30);
    ed.show_in_split(at, Some((at, at + 4)), "hit".to_string());
    let shown = ed.other_window().expect("a window opened");
    let live = (ed.live_window(), ed.sel.head());
    ed.scroll_window(shown, 3, false, None);
    let pane = &ed.panes[&shown];
    assert_eq!(
        ed.current_buffer().rope().char_to_line(pane.cursor()),
        33,
        "the window scrolled"
    );
    assert_eq!(pane.highlight, Some((at, at + 4)), "its mark stays");
    assert!(
        pane.preview,
        "it is still a window opened to show something"
    );
    assert_eq!(pane.caption, "hit", "its caption stays");
    assert_eq!(
        (ed.live_window(), ed.sel.head()),
        live,
        "the keys and their caret stay"
    );
    ed.on_key(Key::Esc);
    assert_eq!(ed.windows().len(), 1, "Esc still puts it away");
}

/// **The wheel over another file's window touches nothing of the live
/// file's**: the outline keeps the row picked in it, and a question out to
/// the language server about the live file is still out.
#[test]
fn the_wheel_over_another_files_window_leaves_the_live_files_state_alone() {
    let (mut ed, other) = two_files_side_by_side();
    ed.execute(":sidebar-outline").unwrap();
    let side = ed.panel_focus().expect("the outline has the keys");
    press(&mut ed, "jj");
    let picked = ed.panel(side).expect("open").selected();
    let live = ed.live_window();
    ed.focus_window(live);
    assert!(ed.panel_focus().is_none());
    let asked = Some((tmp().join("asked.md"), 1, 2));
    ed.completion_query = asked.clone();
    let (current, head) = (ed.current, ed.sel.head());
    ed.scroll_window(other, 3, false, None);
    assert_eq!(
        ed.panel(side).expect("open").selected(),
        picked,
        "the outline keeps its row"
    );
    assert_eq!(ed.completion_query, asked, "the question is still out");
    assert_eq!(
        (ed.current, ed.sel.head(), ed.live_window()),
        (current, head, live),
        "the live window is as it was"
    );
    let pane = &ed.panes[&other];
    let rope = ed
        .buffers
        .iter()
        .find(|b| b.id() == pane.buffer)
        .expect("its file")
        .rope();
    assert_eq!(
        rope.char_to_line(pane.cursor()),
        3,
        "the other window scrolled in its own file"
    );
}

/// **The window under the pointer scrolls with the keys in a sidebar**,
/// and the keys stay there.
#[test]
fn the_wheel_over_a_window_scrolls_it_with_the_keys_in_a_sidebar() {
    let (mut ed, other) = two_files_side_by_side();
    ed.execute(":sidebar-outline").unwrap();
    let side = ed.panel_focus().expect("the outline has the keys");
    let head = ed.sel.head();
    ed.scroll_window(other, 3, false, None);
    let pane = &ed.panes[&other];
    let rope = ed
        .buffers
        .iter()
        .find(|b| b.id() == pane.buffer)
        .expect("its file")
        .rope();
    assert_eq!(
        rope.char_to_line(pane.cursor()),
        3,
        "the window under the pointer scrolled"
    );
    assert_eq!(ed.sel.head(), head, "the live window did not");
    assert_eq!(ed.panel_focus(), Some(side), "the keys stay in the sidebar");
}

/// **Another window's rows are its own width's**: a notch over a narrow
/// window steps one of its rows, not one of the live window's.
#[test]
fn the_wheel_steps_another_windows_rows_at_its_own_width() {
    let mut ed = typed(&format!("{}\nend\n", "a".repeat(100)));
    ed.set_soft_wrap(true);
    ed.set_wrap_width(80);
    ed.execute(":vsplit").unwrap();
    let other = ed.other_window().expect("two windows");
    ed.scroll_window(
        other,
        1,
        false,
        Some(crate::editor::DrawnWindow {
            width: 20,
            span: None,
            rows: 10,
        }),
    );
    assert_eq!(ed.panes[&other].cursor(), 20, "one row of twenty");
    assert_eq!(
        ed.wrap_width(),
        Some(80),
        "the live window folds at its own width again"
    );
}
