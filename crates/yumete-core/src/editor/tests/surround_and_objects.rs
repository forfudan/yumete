//! Text objects, the `m` group and surround, matching pairs, and the syntax
//! tree keys.

use super::*;

/// **`mi c` 是光標所在的那一格**。
///
/// 按字之後，「把這一格整個換掉」是表格裏最常用的動作，所以它有自己的鍵。
#[test]
fn mi_c_takes_the_cell_and_still_takes_a_comment_in_code() {
    let text = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    let table = "| who | verb |\n| --- | --- |\n| some people | love me |\n| x |  |\n";

    // 全窗：第二格整格。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    press(&mut ed, " tt");
    for _ in 0..12 {
        ed.on_key(Key::Char('l'));
    }
    press(&mut ed, "mil");
    assert_eq!(text(&ed), "love me", "{}", ed.status());
    press(&mut ed, "d");
    assert!(
        ed.current_buffer().text().contains("| some people |  |"),
        "清空了這一格：{}",
        ed.current_buffer().text()
    );

    // **每一層都算數**，不只全窗：`t f` 裏同樣是這一格。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "mil");
    assert_eq!(text(&ed), "some people", "{}", ed.status());
    // `c` is the comment, since the cell is `l`.
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "mic");
    assert_ne!(text(&ed), "some people", "{}", ed.status());

    // 空格子也選得中它那一個位置，接着就打得了字。
    let mut ed = typed(table);
    ed.execute("goto 4").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    // ⚠ 數着按走不到：`t b` 把補白留在頁面上，隔幾格是排版算出來的。
    for i in 0.. {
        if ed.cell_position().map(|(_, c)| c) == Some(1) {
            break;
        }
        assert!(i < 20, "`l` 走不到那個空格子上");
        ed.on_key(Key::Char('l'));
    }
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(1), "在空格子裏");
    press(&mut ed, "milc填上");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("填上"),
        "{}",
        ed.current_buffer().text()
    );

    // **代碼檔裏照舊是註釋**（helix 的 `mi c`）。
    let mut ed = typed("fn main() {\n    // a comment here\n    let x = 1;\n}\n");
    ed.execute(":syntax rust").unwrap();
    ed.execute("goto 2").unwrap();
    for _ in 0..8 {
        ed.on_key(Key::Char('l'));
    }
    press(&mut ed, "mic");
    assert!(text(&ed).contains("comment"), "註釋：{:?}", text(&ed));
}

#[test]
fn match_mode_jumps_between_cjk_brackets() {
    let mut ed = typed("他說「你好」。");
    press(&mut ed, "2l"); // onto 「
    assert_eq!(ed.cursor(), 2);
    press(&mut ed, "mm");
    assert_eq!(ed.cursor(), 5, "should land on 」");
    press(&mut ed, "mm");
    assert_eq!(ed.cursor(), 2, "and back again");
}

#[test]
fn match_mode_selects_inside_and_around_a_pair() {
    let mut ed = typed("他說「你好」。");
    press(&mut ed, "3l"); // inside the quotes
    press(&mut ed, "mi「");
    assert_eq!(ed.selection(), (3, 5));
    press(&mut ed, "ma「");
    assert_eq!(ed.selection(), (2, 6));
    // Either half of the pair names it — from back inside the quotes, since
    // `ma` left the cursor past the closer.
    press(&mut ed, "gg3l");
    press(&mut ed, "mi」");
    assert_eq!(ed.selection(), (3, 5));
}

#[test]
fn surround_adds_deletes_and_replaces() {
    let mut ed = typed("你好");
    press(&mut ed, "%ms「");
    assert_eq!(ed.current_buffer().text(), "「你好」");
    press(&mut ed, "gg2l");
    press(&mut ed, "mr「《");
    assert_eq!(ed.current_buffer().text(), "《你好》");
    // `md` 等一個字符說拆哪一種（跟 helix 對齊）；`m` 就是最內層那一對。
    press(&mut ed, "mdm");
    assert_eq!(ed.current_buffer().text(), "你好");
}

/// **`md`/`mr` 吃一個字符說拆哪一種**。
///
/// helix 的 `surround_delete` 是吃的（`commands.rs`：`Some('m') => None,
/// // m selects the closest surround pair`），同一個鍵在兩個編輯器裏是同一件事。
/// 不管是 vim 還是 helix，都與它們的行為對齊，不讓使用者意外。
#[test]
fn md_and_mr_are_told_which_pair() {
    let run = |steps: &str| {
        let mut ed = typed("（甲「乙」丙）\n");
        press(&mut ed, "gg3l"); // 站在「乙」上，兩對都套着它
        press(&mut ed, steps);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(run("mdm"), "（甲乙丙）\n", "m：最內層那一對");
    assert_eq!(run("md「"), "（甲乙丙）\n", "指名引號");
    assert_eq!(run("md（"), "甲「乙」丙\n", "指名括號，跳過內層");
    assert_eq!(run("md）"), "甲「乙」丙\n", "另一半也認");
    assert_eq!(run("mrm《"), "（甲《乙》丙）\n", "mr 的 m 也是最內層");
    assert_eq!(run("mr（《"), "《甲「乙」丙》\n", "mr 指名外層");
}

/// **vim-surround 的三個拼法**。
///
/// `ys{動作}{括號}`、`ds{括號}`、`cs{舊}{新}`，外加 `yss` 整行。`s` 不在
/// [`yumete_cjk::VIM_MOTIONS`] 上，所以這三條和在原生 vim 裏一樣没人佔。
#[test]
fn vim_keys_spell_surround_the_way_vim_surround_does() {
    let vim = |text: &str, steps: &str| {
        let mut ed = typed(text);
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed.current_buffer().text().to_string()
    };
    // 尾巴上的空白留在括號外面，同 vim-surround 的 `s:opfunc`。
    assert_eq!(
        vim("hello world\n", "ysw「"),
        "「hello」 world\n",
        "ys 加一個動作"
    );
    // `yss` 是 `^v$h`：縮進在開括號外面，換行在閉括號外面。
    assert_eq!(
        vim("hello world\n", "yss「"),
        "「hello world」\n",
        "yss 是整行"
    );
    assert_eq!(
        vim("    hello\n", "yss「"),
        "    「hello」\n",
        "yss 不把縮進括進去"
    );
    assert_eq!(
        vim("「甲」乙\n", "lds「"),
        "甲乙\n",
        "ds 指名要去掉的那一種"
    );
    assert_eq!(vim("「甲」乙\n", "ldsm"), "甲乙\n", "ds 的 m 也是最內層");
    assert_eq!(vim("「甲」乙\n", "lcs「《"), "《甲》乙\n", "cs 換一種");
    // 這三個只在 vim 鍵位下；helix 鍵位下 `d` 不是算子，`ds` 是「刪掉選區再選行」。
    let mut ed = typed("「甲」乙\n");
    press(&mut ed, "gglds「");
    assert_ne!(ed.current_buffer().text(), "甲乙\n", "helix 鍵位下不認 ds");
}

/// `text` under the vim keymap, `keys` pressed from the top; the text after.
fn vim_surround(text: &str, keys: &str) -> String {
    let mut ed = typed_vim(text);
    press_vim_surround(&mut ed, keys);
    ed.current_buffer().text().to_string()
}

/// **An opening bracket puts a space inside, a closing one does not**
/// (vim-surround's `surround.txt`: 「Similar behavior can be found with (,
/// {, and [ (but not <), which append an additional space to the inside」),
/// and taking a pair off by its opener takes the spaces inside with it.
#[test]
fn vim_surround_opening_brackets_put_a_space_inside() {
    assert_eq!(vim_surround("hello\n", "ysiw("), "( hello )\n");
    assert_eq!(vim_surround("hello\n", "ysiw)"), "(hello)\n");
    assert_eq!(vim_surround("hello\n", "ysiw["), "[ hello ]\n");
    assert_eq!(vim_surround("hello\n", "ysiw]"), "[hello]\n");
    assert_eq!(vim_surround("hello\n", "ysiw{"), "{ hello }\n");
    assert_eq!(vim_surround("hello\n", "ysiw}"), "{hello}\n");
    assert_eq!(
        vim_surround("hello\n", "ysiw>"),
        "<hello>\n",
        "> wraps; < asks for a tag"
    );
    assert_eq!(vim_surround("hello world\n", "yss("), "( hello world )\n");
    // The examples of `surround.txt`.
    assert_eq!(vim_surround("if x>3 {\n", "3lysW("), "if ( x>3 ) {\n");
    assert_eq!(vim_surround("[123+4*56]/2\n", "lcs])"), "(123+4*56)/2\n");
    // Taking off: the opener trims, the closer keeps.
    assert_eq!(vim_surround("( hello )\n", "3lds("), "hello\n");
    assert_eq!(vim_surround("( hello )\n", "3lds)"), " hello \n");
    assert_eq!(vim_surround("{  a  }\n", "3lds{"), "a\n");
    assert_eq!(vim_surround("(hello)\n", "lcs)["), "[ hello ]\n");
    assert_eq!(vim_surround("( hello )\n", "3lcs(]"), "[hello]\n");
    // `s:opfunc` ends with `` `[ ``: the caret on the opener.
    let mut ed = typed_vim("say hello\n");
    press(&mut ed, "wysiw)");
    assert_eq!((ed.sel.anchor(), ed.sel.head()), (4, 4), "on the (");
    // helix's `ms(` stays one character each side.
    let mut ed = typed("hello\n");
    press(&mut ed, "ggwms(");
    assert_eq!(ed.current_buffer().text(), "(hello)\n", "helix: no space");
}

/// **`b` `B` `r` `a` are `)` `}` `]` `>`** (vim-surround), and `q` is a
/// straight quote (mini.surround, which yumete reads onto these keys).
/// Any other letter puts nothing, as vim-surround's 「with the exception of
/// alphabetic characters」 says.
#[test]
fn vim_surround_takes_the_letter_aliases() {
    assert_eq!(vim_surround("hello\n", "ysiwb"), "(hello)\n");
    assert_eq!(vim_surround("hello\n", "ysiwB"), "{hello}\n");
    assert_eq!(vim_surround("hello\n", "ysiwr"), "[hello]\n");
    assert_eq!(vim_surround("hello\n", "ysiwa"), "<hello>\n");
    assert_eq!(vim_surround("hello\n", "ysiwq"), "\"hello\"\n");
    assert_eq!(
        vim_surround("hello\n", "ysiwx"),
        "hello\n",
        "an unnamed letter puts nothing"
    );
    assert_eq!(
        vim_surround("hello\n", "ysiws"),
        " hello\n",
        "s: a space before"
    );
    assert_eq!(
        vim_surround("( a )\n", "2ldsb"),
        " a \n",
        "b is ), which keeps the spaces"
    );
    assert_eq!(vim_surround("{a}\n", "ldsB"), "a\n");
    assert_eq!(vim_surround("[a]\n", "ldsr"), "a\n");
    assert_eq!(vim_surround("<a>\n", "ldsa"), "a\n");
    assert_eq!(vim_surround("x 'a' y\n", "3ldsq"), "x a y\n");
    assert_eq!(vim_surround("(a)\n", "lcsbB"), "{a}\n");
    assert_eq!(vim_surround("[a]\n", "lcsrq"), "\"a\"\n");
    // helix has none of them: any character wraps as itself.
    let mut ed = typed("hello\n");
    press(&mut ed, "ggwmsb");
    assert_eq!(ed.current_buffer().text(), "bhellob\n");
}

/// **The aliases reach mini.surround's keys**: its import binds `gsa` to
/// `@ys`, `gsd` to `@ds` and `gsr` to `@cs`.
#[test]
fn mini_surround_keys_take_the_same_aliases() {
    let mut ed = typed_vim("hello\n");
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("gsa".to_string(), "@ys".to_string());
    aliases.insert("gsd".to_string(), "@ds".to_string());
    aliases.insert("gsr".to_string(), "@cs".to_string());
    ed.set_key_aliases(aliases);
    press_vim_surround(&mut ed, "gsaiwb");
    assert_eq!(ed.current_buffer().text(), "(hello)\n");
    press_vim_surround(&mut ed, "lgsrbq");
    assert_eq!(ed.current_buffer().text(), "\"hello\"\n");
    // `cs` leaves the caret on the new opener, as vim-surround does.
    press_vim_surround(&mut ed, "lgsaiwtem\n");
    assert_eq!(ed.current_buffer().text(), "\"<em>hello</em>\"\n");
    press_vim_surround(&mut ed, "gsdt");
    assert_eq!(ed.current_buffer().text(), "\"hello\"\n");
}

/// **`t` asks for a tag** on the value line, which takes it with the input
/// method off; `<` asks too, and a `>` typed there ends the answer
/// (vim-surround maps it to `><CR>`). `dst` takes the tags off, `cst`
/// changes them and keeps the attributes unless the answer ends in `>`.
#[test]
fn vim_surround_t_asks_for_a_tag() {
    let mut ed = typed_vim("hello\n");
    press_vim_surround(&mut ed, "ysiwt");
    assert_eq!(ed.mode(), Mode::Value, "the value line asks");
    press_vim_surround(&mut ed, "em\n");
    assert_eq!(ed.current_buffer().text(), "<em>hello</em>\n");
    assert_eq!(ed.mode(), Mode::Normal);
    assert_eq!(
        ed.take_value_answer(),
        None,
        "the answer is the editor's, not a front end's"
    );

    assert_eq!(
        vim_surround("hello\n", "ysiw<em>"),
        "<em>hello</em>\n",
        "> ends it"
    );
    assert_eq!(
        vim_surround("hello\n", "ysiwta href=\"x\"\n"),
        "<a href=\"x\">hello</a>\n"
    );
    assert_eq!(vim_surround("hello\n", "ysiwtbr/\n"), "<br />hello\n");
    assert_eq!(
        vim_surround("hello\n", "ysiwt\x1b"),
        "hello\n",
        "Esc: nothing"
    );
    assert_eq!(
        vim_surround("hello\n", "ysiwt\n"),
        "hello\n",
        "an empty answer: nothing"
    );

    assert_eq!(vim_surround("<em>hello</em>\n", "6ldst"), "hello\n");
    assert_eq!(
        vim_surround("<em>hello</em>\n", "dst"),
        "hello\n",
        "the caret on a tag is in its pair"
    );
    assert_eq!(
        vim_surround("<b><i>x</i></b>\n", "6ldst"),
        "<b>x</b>\n",
        "the innermost"
    );
    assert_eq!(
        vim_surround("<b><i>x</i></b>\n", "6l2dst"),
        "<i>x</i>\n",
        "a count goes out"
    );
    assert_eq!(
        vim_surround("\"Look ma, I'm HTML!\"\n", "lcs\"<q>"),
        "<q>Look ma, I'm HTML!</q>\n",
        "surround.txt's example"
    );
    assert_eq!(
        vim_surround("<p class=\"x\">hi</p>\n", "14lcsttdiv\n"),
        "<div class=\"x\">hi</div>\n"
    );
    assert_eq!(
        vim_surround("<p class=\"x\">hi</p>\n", "14lcst<div>"),
        "<div>hi</div>\n"
    );
    assert_eq!(vim_surround("<em>hi</em>\n", "4lcst)"), "(hi)\n");
}

/// **`f` asks for a function's name** (vim-surround's `ysiwf`), `F` puts
/// spaces inside its brackets; `dsf` takes the name and the brackets off
/// (mini.surround's, which yumete reads onto `ds`).
#[test]
fn vim_surround_f_asks_for_a_function() {
    assert_eq!(vim_surround("hello\n", "ysiwfprint\n"), "print(hello)\n");
    assert_eq!(vim_surround("hello\n", "ysiwFprint\n"), "print( hello )\n");
    assert_eq!(
        vim_surround("hello\n", "ysiwfprint(\n"),
        "print(hello)\n",
        "a ( typed at the end is the one"
    );
    assert_eq!(vim_surround("print(hello)\n", "7ldsf"), "hello\n");
    assert_eq!(
        vim_surround("print(hello)\n", "dsf"),
        "hello\n",
        "the caret on the name"
    );
    assert_eq!(
        vim_surround("a(b(c))\n", "4ldsf"),
        "a(c)\n",
        "the innermost call"
    );
    assert_eq!(vim_surround("a(b(c))\n", "4l2dsf"), "b(c)\n");
    assert_eq!(
        vim_surround("x (y)\n", "3ldsf"),
        "x (y)\n",
        "brackets with no name are not a call"
    );
    assert_eq!(vim_surround("f(a)\n", "2lcsfb"), "(a)\n");
    assert_eq!(vim_surround("(a)\n", "lcsbfg\n"), "g(a)\n");
}

/// **`.` repeats a surround**: the add, the delete, the change, and a name
/// asked for, which `.` gives again without asking.
#[test]
fn vim_dot_repeats_a_surround() {
    assert_eq!(vim_surround("one two\n", "ysiw($."), "( one ) ( two )\n");
    assert_eq!(vim_surround("(a) (b)\n", "lds)4l."), "a b\n");
    assert_eq!(vim_surround("(a) (b)\n", "lcs)]4l."), "[a] [b]\n");
    assert_eq!(
        vim_surround("one two\n", "ysiwtem\n$."),
        "<em>one</em> <em>two</em>\n"
    );
    assert_eq!(vim_surround("one two\n", "ysiwfg\n$."), "g(one) g(two)\n");
    assert_eq!(vim_surround("<i>a</i> <i>b</i>\n", "3ldst5l."), "a b\n");
    // The character after `ys` may come from the input method, as a commit
    // (#414): the commit ends the command, and `.` has it too.
    for (commit, after, want) in [
        ("(", "$.", "( one ) ( two )\n"),
        ("「", "$.", "「one」 「two」\n"),
        ("t", "em\n$.", "<em>one</em> <em>two</em>\n"),
    ] {
        let mut ed = typed_vim("one two\n");
        press(&mut ed, "ysiw");
        ed.insert_committed(commit);
        press_vim_surround(&mut ed, after);
        assert_eq!(ed.current_buffer().text(), want, "{commit}");
    }
}

/// `text` under the vim keymap after `keys`: the text, and the cursor as
/// vim's `line('.')` and `col('.')` count it.
fn vim_surround_at(text: &str, keys: &str) -> (String, (usize, usize)) {
    let mut ed = typed_vim(text);
    press_vim_surround(&mut ed, keys);
    let rope = ed.current_buffer().rope();
    let head = ed.sel.head();
    let line = rope.char_to_line(head);
    (
        ed.current_buffer().text().to_string(),
        (line + 1, head - rope.line_to_char(line) + 1),
    )
}

/// **A count before `ys` is the motion's** (`ys` is vim's `g@`, and
/// `2g@w` is `g@2w`), and a count on the object counts it; the trailing
/// blanks stay outside. Every result measured in nvim 0.12 with
/// vim-surround loaded.
#[test]
fn vim_surround_keeps_the_count_before_ys() {
    assert_eq!(
        vim_surround("one two three four\n", "2ysw("),
        "( one two ) three four\n"
    );
    assert_eq!(
        vim_surround("one two three four\n", "ys2w("),
        "( one two ) three four\n"
    );
    assert_eq!(
        vim_surround("one two three four\n", "2ys2w)"),
        "(one two three four)\n",
        "the two multiplied"
    );
    assert_eq!(
        vim_surround("one two three\n", "2ysiw("),
        "( one ) two three\n",
        "2iw is the word and its gap"
    );
    assert_eq!(
        vim_surround("one two three\n", "ys2iw("),
        "( one ) two three\n"
    );
    assert_eq!(
        vim_surround("one two three\n", "ys3iw("),
        "( one two ) three\n"
    );
    assert_eq!(
        vim_surround("foo bar\nbaz\n", "2yss("),
        "( foo bar\nbaz )\n",
        "yss with a count: that many lines"
    );
    assert_eq!(
        vim_surround_at("  foo bar\nbaz\n", "yss("),
        ("  ( foo bar )\nbaz\n".to_string(), (1, 3))
    );
}

/// **The marks on lines of their own** (vim-surround's `s:wrap` for a
/// linewise register): `ys` over lines puts them at the first line's
/// indent; `ySS`, `ySs` and `yS` over lines also indent what they wrap
/// one level, blank lines too; `ySiw` keeps the opener where the word
/// was. The level is `>>`'s (four spaces here; vim's `shiftwidth`).
#[test]
fn vim_surround_puts_marks_on_lines_of_their_own() {
    let at = |text, keys| vim_surround_at(text, keys);
    assert_eq!(
        at("foo bar\nbaz\n", "ysj("),
        ("(\nfoo bar\nbaz\n)\n".to_string(), (1, 1))
    );
    assert_eq!(
        vim_surround("  foo\n  bar\nbaz\n", "ysj{"),
        "  {\n  foo\n  bar\n  }\nbaz\n"
    );
    assert_eq!(
        at("  foo bar\nbaz\n", "ySS{"),
        ("  {\n      foo bar\n  }\nbaz\n".to_string(), (1, 1))
    );
    assert_eq!(
        vim_surround("  foo bar\nbaz\n", "ySS("),
        "  (\n      foo bar\n  )\nbaz\n",
        "no spaces inside"
    );
    assert_eq!(
        vim_surround("  foo bar\nbaz\n", "ySs{"),
        "  {\n      foo bar\n  }\nbaz\n"
    );
    assert_eq!(
        vim_surround("foo bar\nbaz\nqux\n", "2ySS{"),
        "{\n    foo bar\n    baz\n}\nqux\n"
    );
    assert_eq!(
        vim_surround("foo\n\nbar\n", "yS2j{"),
        "{\n    foo\n    \n    bar\n}\n"
    );
    assert_eq!(
        at("  foo bar\nbaz\n", "^wySiw("),
        ("  foo (\n      bar\n  )\nbaz\n".to_string(), (1, 7))
    );
    assert_eq!(
        vim_surround("  foo bar\nbaz\n", "^wySiwB"),
        "  foo {\n      bar\n  }\nbaz\n"
    );
    assert_eq!(
        vim_surround("one two\n", "ySStem\n"),
        "<em>\n    one two\n</em>\n"
    );
    assert_eq!(
        vim_surround("one\ntwo\n", "ySSbj."),
        "(\n    (\n        one\n    )\n)\ntwo\n",
        ". again"
    );
}

/// **Visual mode's `S`** (vim-surround's `vS`): charwise it wraps the
/// selection as it stands, trailing blanks included; linewise the marks
/// go on lines of their own and the lines are indented, as `ySS`. It ends
/// Visual mode with the cursor on the opener, or the first line's start.
#[test]
fn vim_visual_s_wraps_the_selection() {
    let at = |text, keys| vim_surround_at(text, keys);
    assert_eq!(
        at("my str = whee!;\n", "fwvllllS'"),
        ("my str = 'whee!';\n".to_string(), (1, 10))
    );
    assert_eq!(
        vim_surround("my str = whee!;\n", "fwvllllS("),
        "my str = ( whee! );\n"
    );
    assert_eq!(vim_surround("one two \n", "veS)"), "(one) two \n");
    assert_eq!(
        vim_surround("one two \n", "vlllS)"),
        "(one )two \n",
        "the blank stays inside"
    );
    assert_eq!(vim_surround("one\ntwo\n", "vjS("), "( one\nt )wo\n");
    assert_eq!(
        at("foo\nbar\nbaz\n", "VjS{"),
        ("{\n    foo\n    bar\n}\nbaz\n".to_string(), (1, 1))
    );
    assert_eq!(
        at("foo\nbar\nbaz\n", "jVS{"),
        ("foo\n{\n    bar\n}\nbaz\n".to_string(), (2, 1))
    );
    assert_eq!(
        vim_surround("  foo\nbar\n", "VS{"),
        "  {\n      foo\n  }\nbar\n"
    );
    assert_eq!(vim_surround("one two\n", "veStem\n"), "<em>one</em> two\n");
    assert_eq!(
        vim_surround("one two\n", "VStem\n"),
        "<em>\n    one two\n</em>\n"
    );
    assert_eq!(vim_surround("one two\n", "veSfg\n"), "g(one) two\n");
    assert_eq!(
        vim_surround("one two\n", "veSx"),
        "one two\n",
        "a letter puts nothing"
    );
    let mut ed = typed_vim("one two\n");
    press_vim_surround(&mut ed, "veS)");
    assert!(!ed.extend, "Visual mode ends");
    // `.` selects as much again from the cursor (`:h visual-repeat`).
    assert_eq!(vim_surround("ab cd\n", "vlS)$h."), "(ab) (cd)\n");
    // helix keeps its own `S`: split the selection, not surround.
    let mut ed = typed("one two\n");
    press(&mut ed, "ggvlS");
    assert!(ed.pending != Pending::Surround, "helix's S");
}

/// **`S` on a block wraps each line's piece** (vim-surround's `s:wrap` for
/// a blockwise register), the cursor on the block's top-left corner; `.`
/// does it again on a block of the same size from the cursor. A line that
/// does not reach the block is left alone, where vim-surround pads it.
#[test]
fn vim_block_s_wraps_each_line() {
    let at = |text, keys| vim_surround_at(text, keys);
    assert_eq!(
        at("abcd\nefgh\nijkl\n", "l\x16jjlS("),
        ("a( bc )d\ne( fg )h\ni( jk )l\n".to_string(), (1, 2))
    );
    assert_eq!(
        vim_surround("abcd\nefgh\nijkl\n", "l\x16jjlS)"),
        "a(bc)d\ne(fg)h\ni(jk)l\n"
    );
    assert_eq!(
        vim_surround("abcd\nefgh\n", "l\x16j$S)"),
        "a(bcd)\ne(fgh)\n"
    );
    assert_eq!(
        vim_surround("ab\nx\nijkl\n", "l\x16jjlS)"),
        "a(b)\nx\ni(jk)l\n",
        "ragged: what each line has"
    );
    assert_eq!(
        vim_surround("abcd\nefgh\n", "l\x16jlStb\n"),
        "a<b>bc</b>d\ne<b>fg</b>h\n"
    );
    assert_eq!(
        vim_surround("abcd\nefgh\nijkl\nmnop\n", "l\x16jlS)jj0."),
        "a(bc)d\ne(fg)h\n(ij)kl\n(mn)op\n"
    );
    assert_eq!(
        vim_surround("abcd\nefgh\nijkl\nmnop\n", "l\x16jlStb\njj0."),
        "a<b>bc</b>d\ne<b>fg</b>h\n<b>ij</b>kl\n<b>mn</b>op\n",
        ". without asking again"
    );
    assert_eq!(
        vim_surround("abcd\nefgh\n", "l\x16jlS\x1b"),
        "abcd\nefgh\n",
        "Esc: nothing"
    );
}

/// **The menus after `ys`, `ds` and `cs` list vim-surround's keys**, from
/// the table the code reads: `t` and `f`, the letters `b B r a q`, the
/// brackets, aliases sharing a row.
#[test]
fn vim_surround_menus_list_its_keys() {
    let rows_after = |pressed: &str| -> Vec<String> {
        let mut ed = typed_vim("(one)\n");
        press_vim_surround(&mut ed, pressed);
        let Hint::Keys(_, rows) = ed.hint() else {
            panic!("{pressed}: no key list")
        };
        rows.into_iter().map(|(k, _)| k.into_owned()).collect()
    };
    let put = rows_after("ysiw");
    for row in [
        "(", ") b", "{", "} B", "[", "] r", "< t", "> a", "f", "F", "s", "q \"", "'", "`",
    ] {
        assert!(put.iter().any(|r| r == row), "ys lists {row}: {put:?}");
    }
    let without_enter = |rows: Vec<String>| {
        rows.into_iter()
            .filter(|r| r != "Enter")
            .collect::<Vec<_>>()
    };
    assert_eq!(
        without_enter(rows_after("lcs)")),
        without_enter(put.clone()),
        "cs's new pair: the same keys"
    );
    assert_eq!(rows_after("vS"), put, "and Visual mode's S");
    let off = rows_after("ds");
    for row in [
        "(", ") b", "{", "} B", "[", "] r", "<", "> a", "t", "f", "q", "m", "k",
    ] {
        assert!(off.iter().any(|r| r == row), "ds lists {row}: {off:?}");
    }
    assert!(
        !off.iter().any(|r| r == "s" || r == "F"),
        "nothing to take off under s or F: {off:?}"
    );
    assert_eq!(rows_after("cs"), off, "cs's old pair: the same keys");
}

/// **vim 鍵位下 `m` 是設標記**。
///
/// 讓得出來是因為 match 那一族在 vim 鍵位下另有拼法：`%` 跳配對、`di(`/`vi(`
/// 走算子加對象、`ys`/`ds`/`cs` 加去換括號。
#[test]
fn vim_m_sets_a_mark_and_percent_still_jumps() {
    let mut ed = typed("（甲乙丙）\n第二行\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "ggjma"); // 第二行，設標記 a
    press(&mut ed, "gg");
    assert_eq!(ed.sel.head(), 0);
    press(&mut ed, "\'a");
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.sel.head()),
        1,
        "跳回標記那一行"
    );
    // `%` 展開成 `mm`，而展開出來的鍵不再過別名層，所以它没被上面那一行劫走。
    press(&mut ed, "gg%");
    assert_eq!(ed.sel.head(), 4, "% 仍跳到配對的那一半");
}

/// **`md k` 去得掉 markdown 的標記**。
///
/// 「只想刪掉 `**`，最快怎麼辦」：在一部以 markdown 為主的編輯器裏，這件事該是三
/// 個鍵，不是 `mim` 複製、`mam` 選中、`R` 貼回去那四步八鍵。所以 `md` 不只查
/// `PAIRS`（那張表裏只有括號和引號，没有 `*`/`_`/`~`），也不寫死每邊刪**一個**
/// 字——`**` 是兩個。照 helix，`m` 只管最近的一對括號或引號，標記歸 `k`。
#[test]
fn md_takes_off_markdown_marks_too() {
    let off = |text: &str, steps: &str, keys: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, steps);
        press(&mut ed, keys);
        ed.current_buffer().text().to_string()
    };
    // 一邊一個字的、一邊兩個字的、一邊一片的，都走同一個鍵。
    assert_eq!(
        off("這是 **一句話** 的例子。\n", "8l", "mdk"),
        "這是 一句話 的例子。\n"
    );
    assert_eq!(
        off("這是 *一句話* 的例子。\n", "7l", "mdk"),
        "這是 一句話 的例子。\n"
    );
    assert_eq!(
        off("這是 ~~一句話~~ 的例子。\n", "8l", "mdk"),
        "這是 一句話 的例子。\n"
    );
    assert_eq!(
        off("這是 ==標出== 的例子。\n", "6l", "mdk"),
        "這是 標出 的例子。\n"
    );
    assert_eq!(
        off("這是 `一句話` 的例子。\n", "7l", "mdk"),
        "這是 一句話 的例子。\n"
    );
    // 鏈接整個拆掉，不是只摘方括號——留下 `字(網址)` 是一句壞語法。
    assert_eq!(
        off("這是 [字](http://a) 的例子\n", "4l", "mdk"),
        "這是 字 的例子\n"
    );
    assert_eq!(
        off("這是 [[條目]] 的例子。\n", "5l", "mdk"),
        "這是 條目 的例子。\n"
    );
    // …而 `md m` 是最近的那一對，照 helix：鏈接上它只摘方括號。
    assert_eq!(
        off("這是 [字](http://a) 的例子\n", "4l", "mdm"),
        "這是 字(http://a) 的例子\n"
    );

    // `k` 只管標記，`m` 只管括號：同一個位置，各取各的。
    assert_eq!(
        off("這是 (**粗**) 的例子。\n", "7l", "mdk"),
        "這是 (粗) 的例子。\n",
        "去掉 **，括號留着"
    );
    assert_eq!(
        off("這是 (**粗**) 的例子。\n", "7l", "mdm"),
        "這是 **粗** 的例子。\n",
        "去掉括號，** 留着"
    );
    assert_eq!(
        off("這是 **(a)** 的例子。\n", "6l", "mdm"),
        "這是 **a** 的例子。\n"
    );
    assert_eq!(
        off("這是 **粗*斜*粗** 的例子。\n", "7l", "mdk"),
        "這是 **粗斜粗** 的例子。\n",
        "套起來的強調：去掉裏面那一層"
    );

    // 括號那一族一個字都没變。
    assert_eq!(
        off("這是（全角）的例子。\n", "5l", "mdm"),
        "這是全角的例子。\n"
    );
    // 什麼都没有：一個字都不動。
    for keys in ["mdm", "mdk"] {
        let mut ed = typed("這是没有標記的一句話。\n");
        press(&mut ed, "gg5l");
        press(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().text(),
            "這是没有標記的一句話。\n",
            "{keys}"
        );
    }
}

/// **Each step of `m` lists what it takes**, as helix's do — not a line
/// saying 「type a bracket」.
#[test]
fn every_step_of_m_lists_its_choices() {
    let keys_after = |pressed: &str| -> Vec<String> {
        let mut ed = typed("（甲）\n");
        press(&mut ed, pressed);
        let Hint::Keys(_, rows) = ed.hint() else {
            panic!("{pressed}: no key list")
        };
        rows.into_iter().map(|(k, _)| k.into_owned()).collect()
    };
    let mi = keys_after("mi");
    for k in ["w", "W", "s", "p", "m", "k", "f", "t", "a", "c"] {
        assert!(mi.iter().any(|r| r == k), "mi lists {k}: {mi:?}");
    }
    assert_eq!(keys_after("ma"), mi, "ma takes the same objects");
    let ms = keys_after("ms");
    assert!(
        ms.iter().any(|r| r.starts_with('(')) && !ms.iter().any(|r| r == "m"),
        "{ms:?}"
    );
    let md = keys_after("md");
    assert!(
        md.iter().any(|r| r == "m") && md.iter().any(|r| r == "k"),
        "{md:?}"
    );
    let mr = keys_after("mr");
    assert!(
        mr.iter().any(|r| r == "m") && !mr.iter().any(|r| r == "k"),
        "{mr:?}"
    );
    let to = keys_after("mr(");
    assert!(
        to.iter().any(|r| r.starts_with('[')) && !to.iter().any(|r| r == "m"),
        "{to:?}"
    );

    // What `ms` and `mr`'s second key write is the key's own pair, not its
    // family: `ms[` writes `[…]` and nothing else.
    let shown = |pressed: &str| -> Vec<(String, String)> {
        let mut ed = typed("（甲）\n");
        press(&mut ed, pressed);
        let Hint::Keys(_, rows) = ed.hint() else {
            panic!("{pressed}: no key list")
        };
        rows.into_iter()
            .map(|(k, what)| (k.into_owned(), what))
            .collect()
    };
    for pressed in ["ms", "mr("] {
        let rows = shown(pressed);
        assert!(
            rows.contains(&("[".into(), "[ ]".into())),
            "{pressed}: {rows:?}"
        );
        assert!(
            rows.contains(&("<".into(), "< >".into())),
            "{pressed}: {rows:?}"
        );
    }
    assert!(
        shown("md").contains(&("[".into(), "[ 「 【 〔 …".into())),
        "md finds the family"
    );
    // `ms` also lists `Enter`, which puts the selection on lines of its own;
    // `mr(` does not take it.
    assert!(
        shown("ms").iter().any(|(k, _)| k == "Enter"),
        "ms lists Enter"
    );
    assert!(
        !shown("mr(").iter().any(|(k, _)| k == "Enter"),
        "mr( does not"
    );
}

/// Under the vim keymap `dik`/`dak` are the Markdown marks and `dim` the
/// nearest pair, the same letters as `mi`.
#[test]
fn vim_objects_follow_the_m_and_k_split() {
    let vim = |steps: &str| {
        let mut ed = Editor::new();
        ed.execute(":syntax markdown").unwrap();
        ed.on_key(Key::Char('i'));
        for c in "a **bold** b (day)".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Esc);
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        press(&mut ed, "0");
        press(&mut ed, steps);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(vim("fldik"), "a **** b (day)");
    assert_eq!(vim("fldak"), "a  b (day)");
    assert_eq!(vim("fydim"), "a **bold** b ()");
    assert_eq!(vim("fydam"), "a **bold** b ");
}

/// **Any character is a pair of itself** in `ms`, `md`, `mr` and, when it is
/// not a letter or a digit, in `mi`/`ma` (helix's `m` group).
#[test]
fn any_character_acts_as_a_pair() {
    let run = |text: &str, keys: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(run("foo bar\n", "ems*"), "*foo* bar\n");
    assert_eq!(run("a *x* b\n", "fx;md*"), "a x b\n");
    assert_eq!(run("a $x$ b\n", "fx;mr$("), "a (x) b\n");
    assert_eq!(run("a (x) b\n", "fx;mr(_"), "a _x_ b\n");
    assert_eq!(run("a $xy$ b\n", "fx;mi$d"), "a $$ b\n");
    // Read as a quote is, and helix's `ma"` takes the marks and no blank
    // (25.07.1; vim's `a"` takes the blank after, under the vim keymap).
    assert_eq!(run("a $xy$ b\n", "fx;ma$d"), "a  b\n");
    // A letter is an object's name, and one that names nothing is nothing.
    let mut ed = typed("a x b\n");
    press(&mut ed, "ggfx;mix");
    assert_eq!(
        ed.selection(),
        (2, 3),
        "the selection is where `fx;` left it"
    );
}

/// **`ms`, `md`, `mr` and `mi` act on every selection** (helix's `m`
/// group); `md`/`mr` refuse the whole command when a cursor has no pair or
/// two share one, as helix's do.
#[test]
fn the_m_group_acts_on_every_selection() {
    // A cursor on the first line's `b` (`fb;`), copied to the line below (`C`).
    let run = |text: &str, keys: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, keys);
        (ed.current_buffer().text().to_string(), ed.status.clone())
    };
    assert_eq!(
        run("a b c\na b c\n", "fb;Cms(").0,
        "a (b) c\na (b) c\n",
        "ms wraps both"
    );
    assert_eq!(
        run("a (b) c\na (b) c\n", "fb;Cmd(").0,
        "a b c\na b c\n",
        "md takes off both"
    );
    assert_eq!(
        run("a (b) c\na (b) c\n", "fb;Cmr([").0,
        "a [b] c\na [b] c\n",
        "mr changes both"
    );
    assert_eq!(
        run("a *b* c\na *b* c\n", "fb;Cmd*").0,
        "a b c\na b c\n",
        "any character too"
    );
    // `mi(` selects inside each one's own pair, so `d` empties both.
    assert_eq!(
        run("(ab) (cd)\n(ab) (cd)\n", "fa;Cmi(d").0,
        "() (cd)\n() (cd)\n"
    );

    // A cursor with no pair: the whole command is refused, not half done.
    let (text, said) = run("a (b) c\na b c\n", "fb;Cmd(");
    assert_eq!(text, "a (b) c\na b c\n", "nothing taken off");
    assert_eq!(said, say!("edit.no-pair-to-delete"));

    // Two cursors in one pair: taking it off twice would take the outer pair
    // too, so nothing changes and the status line says why.
    let mut ed = typed("[(a a)]\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Char('x'));
    ed.on_key(Key::Char('s'));
    ed.on_key(Key::Char('a'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.len(), 2, "a cursor on each a");
    press(&mut ed, "md(");
    assert_eq!(
        ed.current_buffer().text(),
        "[(a a)]\n",
        "neither pair taken off"
    );
    assert_eq!(ed.status, say!("edit.one-pair-for-two-cursors"));
}

/// **Counts in the `m` group are pairs out** (each measured against helix
/// 25.07.1 on the same text): `2mi(`, `2md(`, `2mr([`, and with `m` the
/// count-th pair of any kind. Too few pairs: nothing changes.
#[test]
fn a_count_in_the_m_group_is_that_many_pairs_out() {
    let run = |text: &str, keys: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(run("f(a(b)c)\n", "fb;2mi(d"), "f()\n");
    assert_eq!(run("f(a(b)c)\n", "fb;2md("), "fa(b)c\n");
    assert_eq!(run("f(a(b)c)\n", "fb;2mr(["), "f[a(b)c]\n");
    assert_eq!(run("f[a(b)c]\n", "fb;2mdm"), "fa(b)c\n");
    assert_eq!(run("f[a(b)c]\n", "fb;2mimd"), "f[]\n");
    assert_eq!(run("f(a(b)c)\n", "fb;3md("), "f(a(b)c)\n", "no third pair");
    // A count is `m`'s for the commands that take one, and not left over.
    assert_eq!(
        run("f(a(b)c)\n", "fb;2mm;md("),
        "f(abc)\n",
        "`mm` spent it; `md(` took one"
    );
}

/// **Outside any pair, `mi(`/`ma(` jump ahead under the vim keymap only**
/// (measured: vim 9.1 and nvim 0.12.5 take the next `(…)`, helix 25.07.1
/// selects nothing).
#[test]
fn only_the_vim_keymap_reaches_ahead_for_a_pair() {
    let mut ed = typed("ab (cd) ef\n");
    press(&mut ed, "gg");
    press(&mut ed, "ma(");
    assert_eq!(
        ed.selection(),
        (0, 1),
        "helix: the selection stays where it was"
    );

    let mut ed = typed("ab (cd) ef\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "gg");
    press(&mut ed, "da(");
    assert_eq!(ed.current_buffer().text(), "ab  ef\n", "vim: the next pair");
}

/// **`mr` shows the pair it found before the second key** (helix's
/// `surround_replace`): the selection is the two brackets, and the next key
/// — the new pair, or `Esc` — puts the reader's selection back.
#[test]
fn mr_shows_the_pair_before_it_changes_it() {
    let mut ed = typed("a (bc) d\n");
    press(&mut ed, "gg");
    press(&mut ed, "fb;");
    let before = ed.sel.clone();
    press(&mut ed, "mr(");
    let shown: Vec<_> = ed.sel.iter().map(|r| r.span()).collect();
    assert_eq!(shown, [(2, 2), (5, 5)], "a cursor on each bracket");
    ed.on_key(Key::Esc);
    assert_eq!(ed.sel, before, "Esc gives the selection back");
    assert_eq!(
        ed.current_buffer().text(),
        "a (bc) d\n",
        "and changes nothing"
    );

    press(&mut ed, "mr([");
    assert_eq!(ed.current_buffer().text(), "a [bc] d\n");
    assert_eq!(ed.sel, before, "the reader's selection, not the brackets");

    // Two cursors, two pairs: four brackets shown.
    let mut ed = typed("(a) (a)\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Char('x'));
    ed.on_key(Key::Char('s'));
    ed.on_key(Key::Char('a'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.len(), 2, "a cursor on each a");
    press(&mut ed, "mr(");
    assert_eq!(ed.sel.len(), 4, "both pairs shown");
    press(&mut ed, "[");
    assert_eq!(ed.current_buffer().text(), "[a] [a]\n");
    assert_eq!(ed.sel.len(), 2, "and the two cursors back");

    // No pair: said at the first key, not after the second.
    let mut ed = typed("a bc d\n");
    press(&mut ed, "gg");
    press(&mut ed, "fb;mr(");
    assert!(ed.pending == Pending::None, "nothing left waiting");
    assert!(!ed.status.is_empty());
}

/// **`ms` then `Enter` puts the selection on lines of its own** (helix's
/// `surround_add`; measured there: `x` `ms` `Enter` on `foo` gives
/// `\nfoo\n\n`). The selection takes in both breaks.
#[test]
fn ms_enter_surrounds_with_line_breaks() {
    let mut ed = typed("foo bar\n");
    press(&mut ed, "gge");
    press(&mut ed, "ms");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "\nfoo\n bar\n");
    assert_eq!(ed.selection(), (0, 5), "the word and both breaks");

    let mut ed = typed("foo\n");
    press(&mut ed, "ggx");
    press(&mut ed, "ms");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "\nfoo\n\n", "as helix gives it");

    // On every selection, as the characters are.
    let mut ed = typed("a b\na b\n");
    press(&mut ed, "ggfb;C");
    press(&mut ed, "ms");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "a \nb\n\na \nb\n\n");
}

/// **`mi g` / `ma g` select the change around the caret**, whole lines
/// (helix's `g`); a line in no change, and a file git does not track, leave
/// the selection where it was and say why.
#[test]
fn mig_selects_the_change_around_the_caret() {
    let dir = tmp().join(format!("yumete-mig-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| crate::vcs::git_at(&dir, 1_700_000_000, args);
    git(&["init", "-q", "."]);
    let file = dir.join("a.md");
    std::fs::write(&file, "一\n二\n三\n四\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "one"]);

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    // Change lines 2 and 3, then stand on line 3.
    for line in [2, 3] {
        ed.goto_line(line);
        press(&mut ed, "A改");
        ed.on_key(Key::Esc);
    }
    press(&mut ed, "mig");
    let (from, to) = ed.selection();
    let got: String = ed.current_buffer().rope().slice(from..to).chars().collect();
    assert_eq!(got, "二改\n三改\n", "both changed lines, whole");

    // Line 1 was not changed: the selection stays, and the line says so.
    ed.goto_line(1);
    let before = ed.selection();
    press(&mut ed, "mig");
    assert_eq!(ed.selection(), before);
    assert_eq!(ed.status, say!("change.none-here"));

    // A file git does not track.
    let mut ed = typed("一\n");
    press(&mut ed, "ggmig");
    assert_eq!(ed.status, say!("edit.no-diff-here"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`mi f` / `mi a` / `mi c` reach into the code fence the caret is in**:
/// a Markdown file has code in its fences.
#[test]
fn code_objects_reach_into_a_markdown_fence() {
    let doc =
        "说明。\n\n```rust\n// 两数相加\nfn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n```\n";
    let took = |steps: &str| {
        let mut ed = Editor::new();
        ed.on_key(Key::Char('i'));
        for c in doc.chars() {
            ed.on_key(if c == '\n' { Key::Enter } else { Key::Char(c) });
        }
        ed.on_key(Key::Esc);
        press(&mut ed, "gg");
        press(&mut ed, steps);
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    assert_eq!(took("4jfb;mia"), "b: i32", "the parameter");
    assert!(took("4jfb;mif").starts_with("fn add("), "the function");
    assert!(took("3jmic").contains("两数相加"), "the comment");
    // Outside the fence there is no code to take.
    assert_eq!(took("mif"), "说", "the selection stays");
}

/// **`mi T`, `mi e`, `mi x`** (helix's `T` `e` `x`) through real files: a
/// test function, a key with its value, an HTML element.
#[test]
fn mi_takes_a_test_an_entry_and_an_element() {
    let dir = tmp().join(format!("yumete-tex-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let took = |name: &str, text: &str, steps: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&path).unwrap();
        press(&mut ed, "gg");
        press(&mut ed, steps);
        let (from, to) = ed.selection();
        (
            ed.current_buffer().rope().slice(from..to).to_string(),
            ed.status.clone(),
        )
    };
    let (got, _) = took(
        "t.rs",
        "#[test]\nfn adds_two() {\n    assert!(true);\n}\n",
        "2jmiT",
    );
    assert!(
        got.starts_with("fn adds_two()") && got.trim_end().ends_with('}'),
        "{got:?}"
    );
    let (got, _) = took("c.json", "{\"name\": \"x\", \"version\": 13}\n", "f1;mie");
    assert_eq!(got, "\"version\": 13");
    let (got, _) = took("c.toml", "[editor]\nremember = false\n", "jmie");
    assert_eq!(got, "remember = false");
    let (got, _) = took("p.html", "<p>今天<b>下雨</b></p>\n", "f雨;mix");
    assert_eq!(got, "<b>下雨</b>");
    // Not in one: the status line says so.
    let (_, said) = took("u.rs", "fn plain() {}\n", "miT");
    assert_eq!(said, say!("code.no-test-here"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `mi m` is the nearest pair, whichever kind (helix's `m`).
#[test]
fn mim_takes_the_nearest_pair_of_any_kind() {
    let mut ed = typed("他說：「今天（星期三）下雨。」\n");
    press(&mut ed, "gg");
    press(&mut ed, "f期;");
    press(&mut ed, "mim");
    let (from, to) = ed.selection();
    let got: String = ed.current_buffer().rope().slice(from..to).chars().collect();
    assert_eq!(got, "星期三");
    press(&mut ed, ";mam");
    let (from, to) = ed.selection();
    let got: String = ed.current_buffer().rope().slice(from..to).chars().collect();
    assert_eq!(got, "（星期三）");
}

#[test]
fn nested_pairs_match_the_innermost() {
    let mut ed = typed("（甲（乙）丙）");
    press(&mut ed, "3l"); // onto 乙, inside both pairs
    press(&mut ed, "mi（");
    assert_eq!(ed.selection(), (3, 4), "the inner pair, not the outer");
}

/// **詞對象認數目**（從 nvim 神諭上量出來的，182 格）。
///
/// vim 的 `2iw` 是「兩個單位」，單位在詞和空白之間交替；`2aw` 是兩個「詞連着它
/// 旁邊那道縫」。數目在對象這條路上不許掉：`d2iw` 和 `diw` 不一樣。
#[test]
fn a_word_object_takes_as_many_as_it_is_asked_for() {
    // Warning: **起點要釘死。** `typed` 把光標留在正文末尾，而 `goto_line` 記着那
    // 一行的目標欄——`goto_line(1)` 之後光標不在第 0 欄上。這一條第一版就是這麼
    // 寫的，兩格裏有一格是矇對的。`gg0` 和神諭那一支用的是同一串鍵。
    let vim = |text: &str, at: usize| {
        let mut ed = typed(text);
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        press(&mut ed, "gg0");
        for _ in 0..at {
            ed.on_key(Key::Char('l'));
        }
        assert_eq!(ed.cursor(), at, "起點");
        ed
    };

    // `2iw` ＝ 詞 ＋ 它後面那道縫。
    let mut ed = vim("he said one\nxx\n", 0);
    press(&mut ed, "d2iw");
    assert_eq!(ed.current_buffer().text(), "said one\nxx\n");

    // `3iw` 再加一個詞。
    let mut ed = vim("he said one\nxx\n", 0);
    press(&mut ed, "d3iw");
    assert_eq!(ed.current_buffer().text(), " one\nxx\n");

    // **`2aw`：那條「後面没縫就取前面」的退路問的是整個對象。** `beta` 後面跟
    // 的是逗號，可第二個單位後面有縫，所以 `alpha` 後面那個空格留着。
    let line = "alpha beta, gamma delta\nxx\n";
    let mut ed = vim(line, 6);
    press(&mut ed, "d2aw");
    assert_eq!(ed.current_buffer().text(), "alpha gamma delta\nxx\n");

    // 從空白起的 `2aw`：兩個單位是「縫 ＋ 詞」兩回。
    let mut ed = vim("  he said (no)\nxx\n", 0);
    press(&mut ed, "d2aw");
    assert_eq!(ed.current_buffer().text(), " (no)\nxx\n");

    // **要不夠就一個都不取**（問過 nvim：`one two` 上 `d9iw` 整行不動）。
    let mut ed = vim("one two\nxx\n", 0);
    press(&mut ed, "d9iw");
    assert_eq!(ed.current_buffer().text(), "one two\nxx\n", "湊不齊就不動");
    // 剛好夠的那一下照做。
    let mut ed = vim("one two\nxx\n", 0);
    press(&mut ed, "d3iw");
    assert_eq!(ed.current_buffer().text(), "\nxx\n");
}

/// **`iW`／`aW` 是「一串非空白」，不是「一次一類」**（從 nvim 神諭上量出來的，
/// 103 格）。
///
/// `Grain::Big` 和 `Grain::Coarse` 的名字裏都有一個「粗」字，而它們是兩條規矩。
/// 挑錯那一格的話 `diW` 做的是 `diw` 的事：站在 `(no, yes)` 的 `(` 上只刪掉一個
/// 括號，而 vim 刪 `(no,`。
#[test]
fn a_big_word_object_runs_to_the_blanks() {
    let line = "he said (no, yes) then";
    let at = |n: usize| {
        let mut ed = typed(&format!("{line}\nxx\n"));
        // `diW` 是 vim 鍵位的寫法；出廠是 helix，那邊 `d` 刪完 `i` 就進插入了。
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        press(&mut ed, "gg0");
        for _ in 0..n {
            ed.on_key(Key::Char('l'));
        }
        assert_eq!(ed.cursor(), n, "起點");
        ed
    };
    // 站在 `(` 上：整串 `(no,` 都是一個 WORD。
    let mut ed = at(line.find('(').unwrap());
    press(&mut ed, "diW");
    assert_eq!(
        ed.current_buffer().text(),
        "he said  yes) then\nxx\n",
        "標點和字同屬一串"
    );

    // 站在 `no,` 的 `n` 上：同一串，答案一樣。
    let mut ed = at(line.find("no,").unwrap());
    press(&mut ed, "diW");
    assert_eq!(
        ed.current_buffer().text(),
        "he said  yes) then\nxx\n",
        "從串中間按也是整串"
    );

    // `iw` 照舊按類分：只拿 `no`。
    let mut ed = at(line.find("no,").unwrap());
    press(&mut ed, "diw");
    assert_eq!(
        ed.current_buffer().text(),
        "he said (, yes) then\nxx\n",
        "小寫那一個不變"
    );
}

#[test]
fn alt_o_and_alt_i_walk_the_syntax_tree() {
    // helix's `A-o` `A-i` `A-n` `A-e` `A-b`, on a code file.
    let dir = tmp().join(format!("yumete-tree-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn a() { let x = 1; let y = 2; }\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    let text = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    press(&mut ed, "fx;");
    assert_eq!(text(&ed), "x");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "let x = 1;", "{}", ed.status());
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "{ let x = 1; let y = 2; }");
    // `A-i` takes back what `A-o` grew, newest first.
    ed.on_key(Key::Alt('i'));
    assert_eq!(text(&ed), "let x = 1;");
    // The next node beside it.
    ed.on_key(Key::Alt('n'));
    assert_eq!(text(&ed), "let y = 2;");
    ed.on_key(Key::Alt('p'));
    assert_eq!(text(&ed), "let x = 1;");
    // `A-a`: every statement in the block.
    ed.on_key(Key::Alt('a'));
    assert_eq!(ed.sel.len(), 2);
    // `A-e` / `A-b`: to the end and the start of the node around the cursor.
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "f1;");
    ed.on_key(Key::Alt('b'));
    assert_eq!(
        ed.cursor(),
        9,
        "already at the integer's start: the statement's start"
    );
    ed.on_key(Key::Alt('e'));
    assert_eq!(ed.cursor(), 19, "one past the statement's end");
    // Every selection is walked: two statements, each with two children.
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "fx;");
    ed.on_key(Key::Alt('o'));
    ed.on_key(Key::Alt('a'));
    ed.on_key(Key::Alt('I'));
    assert_eq!(ed.sel.len(), 4, "{}", ed.status());
    // A fenced block in Markdown has the tree of its language.
    let mut ed = markdown("前言。\n\n```rust\nlet x = 1;\n```\n");
    press(&mut ed, "jjjfx;");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "let x = 1;", "{}", ed.status());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn alt_o_in_prose_climbs_the_writing_units() {
    // The prose ladder (「折中」): from a bare cursor the block, from a clause
    // or a sentence the rung above; down, sentences.
    let doc = "## 第一章\n\n那年冬天，山下起了大雪。我们出门时，路已经看不见了。\n\n第二段。\n\n## 第二章\n\n- 甲。\n- 乙。\n";
    let text = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    let at = |key: &str| {
        let mut ed = markdown(doc);
        press(&mut ed, key);
        ed
    };
    // A bare cursor: the paragraph, then the section, then the file.
    let mut ed = at("jjf冬;");
    ed.on_key(Key::Alt('o'));
    assert_eq!(
        text(&ed),
        "那年冬天，山下起了大雪。我们出门时，路已经看不见了。\n"
    );
    ed.on_key(Key::Alt('o'));
    assert!(
        text(&ed).starts_with("## 第一章") && text(&ed).ends_with("第二段。\n\n"),
        "{:?}",
        text(&ed)
    );
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), doc);
    // `A-i` takes them back.
    ed.on_key(Key::Alt('i'));
    ed.on_key(Key::Alt('i'));
    assert!(text(&ed).starts_with("那年冬天"));
    // A clause grows to its sentence, a sentence to its block.
    let mut ed = at("jjf冬;miu");
    assert_eq!(text(&ed), "那年冬天");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "那年冬天，山下起了大雪。");
    // The next sentence beside it.
    ed.on_key(Key::Alt('n'));
    assert_eq!(text(&ed), "我们出门时，路已经看不见了。");
    ed.on_key(Key::Alt('p'));
    assert_eq!(text(&ed), "那年冬天，山下起了大雪。");
    // Every clause in the sentence.
    ed.on_key(Key::Alt('I'));
    assert_eq!(ed.sel.len(), 2);
    // `x A-I`: every sentence in the paragraph.
    let mut ed = at("jjx");
    ed.on_key(Key::Alt('I'));
    assert_eq!(ed.sel.len(), 2, "{}", text(&ed));
    // A list: the item first, then the list.
    let mut ed = at("Gkf乙;");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "- 乙。\n");
    ed.on_key(Key::Alt('p'));
    assert_eq!(text(&ed), "- 甲。\n");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "- 甲。\n- 乙。\n");
    // Plain text: the paragraph, then the file.
    let mut ed = typed("甲。乙。\n\n丙。\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "甲。乙。\n");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "甲。乙。\n\n丙。\n");
}

/// **The prose ladder's finer rungs**: a clause takes the comma or colon
/// that ends it, the sentence's last clause stops before its 。, and a
/// quotation is a rung of its own. `A-n` in select mode stays helix's.
#[test]
fn prose_clauses_take_their_commas_and_quotations_are_a_rung() {
    let text = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    let pieces = |ed: &Editor| -> Vec<String> {
        ed.sel
            .iter()
            .map(|r| {
                let (from, to) = (r.anchor.min(r.head), r.anchor.max(r.head) + 1);
                ed.current_buffer().rope().slice(from..to).to_string()
            })
            .collect()
    };
    let mut ed = markdown("那年冬天，山下起了大雪。\n");
    press(&mut ed, "miu");
    assert_eq!(text(&ed), "那年冬天");
    ed.on_key(Key::Alt('o'));
    assert_eq!(
        text(&ed),
        "那年冬天，山下起了大雪。",
        "mi u then A-o is the sentence"
    );
    ed.on_key(Key::Alt('I'));
    assert_eq!(pieces(&ed), ["那年冬天，", "山下起了大雪"]);
    // From the first clause the next one.
    let mut ed = markdown("那年冬天，山下起了大雪。\n");
    press(&mut ed, "x");
    ed.on_key(Key::Alt('I'));
    ed.on_key(Key::Alt('i'));
    assert_eq!(text(&ed), "那年冬天，", "{}", ed.status());
    ed.on_key(Key::Alt('n'));
    assert_eq!(text(&ed), "山下起了大雪");

    // A quotation.
    let doc = "他说：「我们走吧，天黑了。」她没回答。\n";
    let mut ed = markdown(doc);
    press(&mut ed, "f走;miu");
    assert_eq!(text(&ed), "我们走吧");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "「我们走吧，天黑了。」", "{}", ed.status());
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "他说：「我们走吧，天黑了。」");
    ed.on_key(Key::Alt('I'));
    assert_eq!(
        pieces(&ed),
        ["他说：", "「我们走吧，天黑了。」"],
        "the quotation is one child"
    );
    let mut ed = markdown(doc);
    press(&mut ed, "f走;miu");
    ed.on_key(Key::Alt('o'));
    ed.on_key(Key::Alt('I'));
    assert_eq!(
        pieces(&ed),
        ["我们走吧，", "天黑了"],
        "a quotation of one sentence: its clauses"
    );
    let mut ed = markdown(doc);
    press(&mut ed, "f走;miu");
    ed.on_key(Key::Alt('o'));
    ed.on_key(Key::Alt('p'));
    assert_eq!(text(&ed), "他说：");
    // A quotation of two sentences holds them.
    let mut ed = markdown("「走吧。天黑了。」他说。\n");
    press(&mut ed, "f走;miu");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "走吧。");
    ed.on_key(Key::Alt('o'));
    assert_eq!(text(&ed), "「走吧。天黑了。」");
    ed.on_key(Key::Alt('I'));
    assert_eq!(pieces(&ed), ["走吧。", "天黑了。"]);
    ed.on_key(Key::Alt('o'));
    ed.on_key(Key::Alt('o'));
    assert_eq!(
        text(&ed),
        "「走吧。天黑了。」他说。\n",
        "then the paragraph"
    );
}

#[test]
fn bracket_keys_select_the_next_syntax_object() {
    // helix's `]a` `[a` and its other `]`/`[` tree objects: the object is
    // selected, a count goes further, and `]f` does the same.
    let dir = tmp().join(format!("yumete-bracket-objects-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn a(x: u8, y: u8, z: u8) {}\nfn b() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    let text = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    press(&mut ed, "]a");
    assert_eq!(text(&ed), "x: u8", "{}", ed.status());
    press(&mut ed, "2]a");
    assert_eq!(text(&ed), "z: u8");
    press(&mut ed, "[a");
    assert_eq!(text(&ed), "y: u8");
    press(&mut ed, "]f");
    assert_eq!(text(&ed), "fn b() {}");
    // Not under vim: Neovim's `]a` is the argument list.
    let mut vim = Editor::new();
    vim.execute(":keymap vim").unwrap();
    vim.open_file(&file).unwrap();
    press(&mut vim, "]a");
    assert_eq!(vim.selection().1 - vim.selection().0, 1, "{}", vim.status());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **語法樹那一族：`]f` `]t` `]c` `mi f` `mi t` `mi c`**（helix 的那幾個）。
///
/// ⚠ 用的是**語法 crate 自己帶的 `TAGS_QUERY`**，不是 helix 的 `textobjects.scm`
/// ——那些檔是 MPL-2.0，這個倉是 Apache-2.0。見 `code::Language::tags`。
#[test]
fn the_syntax_tree_gives_up_its_functions_and_classes() {
    let py = "def one():\n    return 1\n\n\nclass Two:\n    def three(self):\n        return 3\n\n\ndef four():\n    return 4\n";
    let code = || {
        let mut ed = Editor::new();
        ed.current_buffer_mut()
            .set_syntax_by_hand(crate::syntax::Syntax::Code(crate::code::Language::Python));
        ed.replace_everything(py);
        ed.goto_line(1);
        ed
    };
    // Where the selection starts: `]f` selects the function (helix's), so
    // its start is the line it went to.
    let line = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.selection().0);

    // `]f` 一個一個函數走，到頭繞回去。
    let mut ed = code();
    press(&mut ed, "]f");
    assert_eq!(line(&ed), 5, "def three");
    press(&mut ed, "]f");
    assert_eq!(line(&ed), 9, "def four");
    press(&mut ed, "]f");
    assert_eq!(line(&ed), 0, "繞回 def one");
    press(&mut ed, "[f");
    assert_eq!(line(&ed), 9, "往回也繞");

    // `]t` 走類。
    let mut ed = code();
    press(&mut ed, "]t");
    assert_eq!(line(&ed), 4, "class Two");

    // `mi f` 選中光標所在的那個函數——**取最裏面那一個**（`def three` 在
    // `class Two` 裏，而 `mi f` 要的是函數不是類）。
    let mut ed = code();
    ed.goto_line(7);
    press(&mut ed, "mif");
    let (from, to) = ed.selection();
    assert_eq!(
        ed.current_buffer().rope().char_to_line(from),
        5,
        "從 def three 起"
    );
    assert_eq!(
        ed.current_buffer().rope().char_to_line(to - 1),
        6,
        "到 return 3 止"
    );

    // `mi t` 在同一處選的是整個類。
    let mut ed = code();
    ed.goto_line(7);
    press(&mut ed, "mit");
    let (from, to) = ed.selection();
    assert_eq!(
        ed.current_buffer().rope().char_to_line(from),
        4,
        "從 class Two 起"
    );
    assert_eq!(ed.current_buffer().rope().char_to_line(to - 1), 6);

    // 不在任何定義裏就說一句，不是一聲不吭。
    let mut ed = code();
    ed.goto_line(3);
    press(&mut ed, "mif");
    assert!(!ed.status().is_empty());

    // Warning: **`]c` 是註釋，`]m` 纔是合併衝突**。`m` ＝ merge，helix 那張表上那
    // 個字母空着。
    let mut ed = typed("那年冬天。\n");
    press(&mut ed, "gg]m");
    assert!(ed.status().contains("衝突"), "{}", ed.status());
    // 代碼檔裏 `]c` 走註釋。
    let mut ed = code();
    press(&mut ed, "]c");
    assert!(!ed.status().contains("衝突"), "{}", ed.status());
}

/// **`w` 是一個文本對象**。`mi w`/`ma w` 是 helix 的寫法，vim 的 `ciw` `diw`
/// `daw` 走的是同一扇門——只認括號的話，vim 手指最熟的那一組按下去什麽也不發生
/// （更糟：剪掉光標底下那一個字就進了插入）。
#[test]
fn a_word_is_a_text_object_for_both_spellings() {
    let vim = |text: &str, keys: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    assert_eq!(vim("alpha beta\n", "diw"), " beta\n", "詞本身");
    assert_eq!(vim("alpha beta\n", "daw"), "beta\n", "連它後面那一段空白");
    // Warning: vim 預設的 `w` 是它自己的（B3），不借本編輯器的 `w`（那一個連着邊
    // 界一起取、走完停在**空格**上，`wdiw` 會刪那一串空白）：`w` 落在 `beta` 的頭
    // 上，`wdiw` 刪的就是 `beta`——真 vim 按下去也是這個結果。
    assert_eq!(
        vim("alpha beta\n", "wdiw"),
        "alpha \n",
        "落在詞上，刪那個詞"
    );
    assert_eq!(
        vim("alpha beta gamma\n", "wdaw"),
        "alpha gamma\n",
        "連它後面的空白"
    );
    // 空白本身仍然是一個對象——光標**真的停在空白上**的時候。
    assert_eq!(
        vim("alpha beta\n", "llllldiw"),
        "alphabeta\n",
        "空白也是一個詞"
    );
    // Warning: 一個字的選區和「没動」都是 `anchor == cursor`，所以對象自己說有没有
    // 命中——不然 `wdiw` 會被「動作找不到東西」那道閘拒掉。
    assert_eq!(vim("alpha\n", "di("), "alpha\n", "外面没有括號就什麽都不做");
}

/// **`mi p`/`ma p` — 段落，helix 也有這一個**（B5）。
///
/// helix 的 `select_textobject` 把 `p` 交給 `textobject_paragraph`，所以這不是
/// 給 vim 開的後門，是本來就該有的一格。而在稿子裏它比 `miw` 還順手：一「段」
/// 是寫稿的人搬來搬去的單位，一個詞是他們回頭改的單位。
#[test]
fn a_paragraph_is_a_text_object_in_both_presets() {
    let para = "第一段。\n\n第二段上。\n第二段下。\n\n第三段。\n";
    // helix：先選，再動刀。
    let mut ed = typed(para);
    press(&mut ed, "gg");
    press(&mut ed, "jj");
    press(&mut ed, "mip");
    let (a, b) = ed.selection();
    assert_eq!(
        ed.current_buffer().rope().slice(a..b).to_string(),
        // Warning: **末尾那個換行在裏面**，helix 也是（`textobject.rs`：anchor 與
        // head 都是行首）。少了它，`d` 會取走正文卻把空行留下。
        "第二段上。\n第二段下。\n",
        "選中整段，連末尾那個換行"
    );
    press(&mut ed, "d");
    assert_eq!(ed.current_buffer().text(), "第一段。\n\n\n第三段。\n");

    // Warning: **空行上也答得出**：那一段就是那幾個空行，所以 `mip` 在段與段之間按
    // 下去收得掉多餘的空當，而不是說「這裏没有段落」。
    let mut ed = typed("甲\n\n\n\n乙\n");
    press(&mut ed, "gg");
    press(&mut ed, "jmipd");
    assert_eq!(ed.current_buffer().text(), "甲\n乙\n");
}

/// **`iw` 走分詞器**：`diw` 刪光標所在的詞，中文詞也由分詞器切。
///
/// `word_object_span` 與 `w`/`b` 一樣問 `word_grain()`，不寫死 `Grain::Coarse`——
/// 同一個編輯器對「詞」只有一個答案。
///
/// Warning: **這一條要開 vim 預設纔驗得到 `diw`**：原生鍵位下 `d` 不是運算符，`diw` 是「刪一個
/// 字、進插入、打一個 w」，三句斷言全都會假綠。原生那一邊的拼法是 `mi w`，下面一起驗。
#[test]
fn the_word_object_walks_the_segmenter_like_w_does() {
    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.set_segmenter(Box::new(some_words()));
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };

    // 分詞器認得的詞不止一個，否則這一條驗不出東西來。
    let ed = vim("今天天氣很好。\n");
    let words = ed.segment_line(0);
    assert!(words.len() >= 2, "這一行要分得出好幾個詞：{words:?}");
    let first = words[0].1;
    assert!(first < 6, "第一個詞不該是整串漢字：{words:?}");

    let mut ed = vim("今天天氣很好。\n");
    press(&mut ed, "diw");
    let left: String = "今天天氣很好。\n".chars().skip(first).collect();
    assert_eq!(
        ed.current_buffer().text(),
        left,
        "只去掉分詞器認的第一個詞：{:?}",
        ed.current_buffer().text()
    );

    // Warning: **`diW` 是「一串非空白」，整行連句號一起没了**。
    //
    // `iW` 不是 `Grain::Coarse`（一次一類，標點自成一類）——那樣句號會留着，而那
    // 不是 vim「一串非空白」的完整意思。nvim 問過了（`diW` 在這一行上寫出一個空
    // 檔），兩邊一樣。
    let mut ed = vim("今天天氣很好。\n");
    press(&mut ed, "diW");
    assert_eq!(
        ed.current_buffer().text(),
        "\n",
        "W 數的是空白，而這一行一個空白都没有：{:?}",
        ed.current_buffer().text()
    );

    // 原生鍵位的拼法：`mi w` 同樣走分詞器。
    let mut ed = typed("今天天氣很好。\n");
    ed.set_segmenter(Box::new(some_words()));
    press(&mut ed, "gg");
    press(&mut ed, "miw");
    assert_eq!(
        ed.selection().1,
        first,
        "選中的是第一個詞：{:?}",
        ed.selection()
    );
}

/// **vim 預設下 `vi(` 選中括號裏那一段，不進插入模式**。
///
/// Warning: **原生鍵位不同，因為 helix 就是這樣**：它的 select 模式整份繼承 normal
/// （`keymap/default.rs` 的 `select = normal.clone()`），`i` 没被蓋掉，所以 helix 按 `vi` 也是進插入。原生那一端
/// 取物件的拼法是 `mi(`。
#[test]
fn the_vim_preset_takes_an_object_from_visual_mode() {
    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };

    // 光標要先站進括號裏——`vi(` 在括號外面本來就取不到東西，vim 也一樣。
    // 他說（不要走）然後走了。 ＝ 0他 1說 2（ 3不 …
    let mut ed = vim("他說（不要走）然後走了。\n");
    press(&mut ed, "lll");
    press(&mut ed, "v");
    assert!(ed.is_extending(), "v 開了延伸模式");
    press(&mut ed, "i（");
    assert_eq!(ed.mode(), Mode::Normal, "没有進插入模式：{}", ed.status());
    let (from, to) = ed.selection();
    let took: String = ed.current_buffer().rope().slice(from..to).chars().collect();
    assert_eq!(took, "不要走", "選中的是括號裏那一段：{took:?}");
    assert!(ed.is_extending(), "還在可視模式裏，同 vim");

    // `viw` 同樣走得通。
    let mut ed = vim("hello world\n");
    press(&mut ed, "v");
    press(&mut ed, "iw");

    assert_eq!(ed.mode(), Mode::Normal, "{}", ed.status());
    let (from, to) = ed.selection();
    let took: String = ed.current_buffer().rope().slice(from..to).chars().collect();
    assert_eq!(took, "hello", "選中光標所在的詞：{took:?}");

    // Warning: 原生鍵位那一端照舊進插入。
    let mut ed = typed("他說（不要走）然後走了。\n");
    press(&mut ed, "gg");
    press(&mut ed, "v");
    press(&mut ed, "i");
    assert_eq!(ed.mode(), Mode::Insert, "原生鍵位同 helix：{}", ed.status());
}

/// **一個括號鍵管一族括號**：`di(` `di[` 這些不分全半角，見到成對的括號都執行內
/// 部刪除。
#[test]
fn a_bracket_key_reaches_its_whole_family() {
    let vim = |text: &str, steps: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed
    };

    // 全角圓括號：按 ASCII 的 `(` 找得到。
    let ed = vim("他說（不要走）然後走了。\n", "llldi(");
    assert_eq!(ed.current_buffer().text(), "他說（）然後走了。\n");

    // 方引號掛在 `[` 上，不在 `＂` 上。
    let ed = vim("他說「不要走」然後走了。\n", "llldi[");
    assert_eq!(ed.current_buffer().text(), "他說「」然後走了。\n");

    // Warning: 套在裏面那一層歸 `{`：『』是「」的內層，〖〗是【】的白身。
    let ed = vim("他說『不要走』然後走了。\n", "llldi{");
    assert_eq!(ed.current_buffer().text(), "他說『』然後走了。\n");
    let ed = vim("他說〖不要走〗然後走了。\n", "llldi{");
    assert_eq!(ed.current_buffer().text(), "他說〖〗然後走了。\n");

    // 引號：`"` 管 " 與 “”，`'` 管 ' 與 ‘’。
    let ed = vim("他說“不要走”然後走了。\n", "llldi\"");
    assert_eq!(ed.current_buffer().text(), "他說“”然後走了。\n");

    // 方頭括號同一族。
    let ed = vim("他說【不要走】然後走了。\n", "llldi[");
    assert_eq!(ed.current_buffer().text(), "他說【】然後走了。\n");

    // 書名號掛在 `<` 上。
    let ed = vim("他讀《紅樓夢》很久了。\n", "llldi<");
    assert_eq!(ed.current_buffer().text(), "他讀《》很久了。\n");

    // Warning: **兩頭都認**：按全角的那一個，也找得到半角的。
    let ed = vim("他說(不要走)然後走了。\n", "llldi（");
    assert_eq!(ed.current_buffer().text(), "他說()然後走了。\n");

    // Warning: **同一族套着的時候取最裏面那一對**，和 `md` 一致。
    let ed = vim("【他說「不要走」啊】\n", "lllllda[");
    assert_eq!(
        ed.current_buffer().text(),
        "【他說啊】\n",
        "拿掉的是裏面那一對"
    );

    // Warning: **不同族的不搶**：按 `[` 只在 `[` 那一族裏找，`（）` 不歸它，所以拿到的是
    // 外面那一對 `【】`。這是有意的——按哪個鍵就找哪一族，想「不管哪一對」用 `md`。
    let ed = vim("【他說（不要走）啊】\n", "lllllda[");
    assert_eq!(ed.current_buffer().text(), "\n", "（）不在 [ 這一族裏");
}

/// **`mi k`/`ma k`：光標所在的那一段 Markdown 標記**（一個鍵管九種；`m` 照 helix
/// 只管最近的一對）。
#[test]
fn the_markup_object_takes_whatever_marks_the_cursor_is_in() {
    let took = |text: &str, steps: &str| {
        let mut ed = Editor::new();
        ed.execute(":syntax markdown").unwrap();
        ed.on_key(Key::Char('i'));
        for c in text.chars() {
            ed.on_key(if c == '\n' { Key::Enter } else { Key::Char(c) });
        }
        ed.on_key(Key::Esc);
        press(&mut ed, "gg");
        press(&mut ed, steps);
        let (from, to) = ed.selection();
        let got: String = ed.current_buffer().rope().slice(from..to).chars().collect();
        got
    };

    // **粗** ＝ 0* 1* 2粗 3* 4*；光標走到「粗」上。
    assert_eq!(took("**粗**", "llmik"), "粗", "i 取裏面");
    assert_eq!(took("**粗**", "llmak"), "**粗**", "a 連標記一起");

    // 一個字符的標記與兩個字符的標記走同一句話。
    assert_eq!(took("`碼`", "lmik"), "碼");
    assert_eq!(took("~~刪~~", "llmik"), "刪");
    assert_eq!(took("==標==", "llmik"), "標");
    assert_eq!(took("*斜*", "lmik"), "斜");

    // 鏈接：`i` 取看得見的文字，`a` 連地址一起。
    assert_eq!(took("[文字](地址)", "lmik"), "文字");
    assert_eq!(took("[文字](地址)", "lmak"), "[文字](地址)");
    assert_eq!(took("[[雙鏈]]", "llmik"), "雙鏈");
    assert_eq!(took("%%批注%%", "llmik"), "批注");

    // Warning: **光標停在標記本身上也算**——它和裏面那段文字是同一個構造。
    assert_eq!(took("**粗**", "mik"), "粗", "站在第一個星號上");

    // Warning: **套着的時候取最裏面那一層**——解析器是套的，拿到的不是整段。
    assert_eq!(
        took("**粗的`碼`**", "lllllmik"),
        "碼",
        "站在「碼」上取的是行內代碼"
    );
    assert_eq!(
        took("**粗的`碼`**", "lllllmak"),
        "`碼`",
        "a 連那一對反引號一起"
    );
    assert_eq!(
        took("[**粗**的](x)", "llmik"),
        "粗",
        "鏈接文字裏的粗體也取得到"
    );
}

/// Warning: **跟着語言走**：`:syntax text` 的檔裏一個標記都没有。
#[test]
fn the_markup_object_is_bound_to_the_syntax() {
    let mut ed = typed("**粗**");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Text);
    press(&mut ed, "gg");
    press(&mut ed, "llmik");
    assert_eq!(ed.selection(), (2, 3), "什麼都没選中，還是光標那一格");
    assert!(!ed.status().is_empty(), "要說一句：{:?}", ed.status());
}

/// **`mi s` 取光標所在的那一句**（§5.17）。
///
/// 這個編輯器是三家裏唯一把「句」立成單位的（`H`/`L` 按句走、`:view-sentence` 一句一縱、
/// `:check-punct` 按句查），所以「改寫這一句」也要做得到。
#[test]
fn the_sentence_object_takes_the_sentence_the_cursor_is_in() {
    let took = |text: &str, steps: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, steps);
        let (from, to) = ed.selection();
        ed.current_buffer()
            .rope()
            .slice(from..to)
            .chars()
            .collect::<String>()
    };

    let line = "那年冬天，雪下得早。山路斷了。她站了很久。";
    // 第一句：光標在行首。
    assert_eq!(took(line, "mis"), "那年冬天，雪下得早。");
    // 第二句：走到「山」上（前一句十個字）。
    assert_eq!(took(line, "10lmis"), "山路斷了。");
    // 句中任何一個字都取到同一句。
    assert_eq!(took(line, "12lmis"), "山路斷了。");
    // 最後一句。
    assert_eq!(took(line, "16lmis"), "她站了很久。");

    // Warning: **中文句子之間没有空白，所以 `as` 和 `is` 拿到同一段**——vim 那條規矩在没有
    // 空白的文字裏的自然結果，不是算錯。
    assert_eq!(took(line, "mas"), "那年冬天，雪下得早。");

    // 西文那一側 `as` 真的多帶一個空格。
    assert_eq!(took("One two. Three four.", "mis"), "One two.");
    assert_eq!(took("One two. Three four.", "mas"), "One two. ");
}

/// **`mis` never selects the line break**: not even after a paragraph's
/// last sentence. vim's `dis` removes that break only when it turns linewise
/// (`:h exclusive-linewise`), and that rule stays with the vim operator —
/// measured against vim 9.1, `One. Two.` + blank line.
#[test]
fn the_sentence_object_stops_before_the_line_break() {
    let took = |text: &str, steps: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, steps);
        let (from, to) = ed.selection();
        ed.current_buffer()
            .rope()
            .slice(from..to)
            .chars()
            .collect::<String>()
    };
    assert_eq!(
        took("今天下雨。明天晴天。\n\n下一段\n", "f明mis"),
        "明天晴天。"
    );
    assert_eq!(
        took("今天下雨。明天晴天。\n\n下一段\n", "f明mas"),
        "明天晴天。"
    );
    assert_eq!(took("One. Two.\n\nNext.\n", "fTmis"), "Two.");
    assert_eq!(took("alpha beta\nxx\n\nNext.\n", "mis"), "alpha beta\nxx");

    // Under the vim keymap the operator turns linewise exactly where vim does.
    let vim = |text: &str, steps: &str| {
        let mut ed = typed(text);
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed.current_buffer().text()
    };
    assert_eq!(vim("One. Two.\n\nNext.\n", "fTdis"), "One. \n\nNext.\n");
    assert_eq!(vim("One.\nTwo.\n\nNext.\n", "jdis"), "One.\n\nNext.\n");
    assert_eq!(
        vim("One.\nTwo.\nThree.\n\nN.\n", "jdis"),
        "One.\nThree.\n\nN.\n"
    );
    assert_eq!(vim("alpha beta\nxx\n\nNext.\n", "dis"), "\nNext.\n");
    // No line after it: characterwise, the empty line stays.
    assert_eq!(vim("One.\nTwo.\n", "jdis"), "One.\n\n");
}

/// **`mi u`: 短句, up to any punctuation.** Brackets and quotes end it too;
/// a mark inside a word (`3.14`, `don't`) does not.
#[test]
fn the_clause_object_stops_at_any_punctuation() {
    let took = |text: &str, steps: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, steps);
        let (from, to) = ed.selection();
        ed.current_buffer()
            .rope()
            .slice(from..to)
            .chars()
            .collect::<String>()
    };
    let zh = "他说：「今天（星期三）要下雨，记得带伞。」\n";
    assert_eq!(took(zh, "f雨miu"), "要下雨");
    assert_eq!(took(zh, "f期miu"), "星期三");
    assert_eq!(took(zh, "f带miu"), "记得带伞");
    assert_eq!(took(zh, "f带mau"), "记得带伞。」");
    // On a mark: the clause it ends.
    assert_eq!(took(zh, "f，miu"), "要下雨");
    assert_eq!(took(zh, "miu"), "他说");
    let en = "Well, it's 3.14 today; don't go.\n";
    assert_eq!(took(en, "ftmiu"), "it's 3.14 today");
    assert_eq!(took(en, "ftmau"), "it's 3.14 today; ");
    assert_eq!(took(en, "fnmiu"), "don't go");
    // A hard-wrapped clause crosses its line break, and `mau` takes no break.
    assert_eq!(took("one two\nthree, four\n", "miu"), "one two\nthree");
    assert_eq!(took("一二三\n", "mau"), "一二三");
    // Under the vim keymap it is `iu`.
    let mut ed = typed(zh);
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "gg");
    press(&mut ed, "f雨diu");
    assert_eq!(
        ed.current_buffer().text(),
        "他说：「今天（星期三），记得带伞。」\n"
    );
}

/// **mini.splitjoin's `gS`**: the brackets round the cursor onto lines and
/// back, commas inside nested brackets and strings kept, one indent in from
/// the opener's line, one undo, both keymaps, a flavour key.
#[test]
fn gs_splits_the_brackets_and_joins_them_back() {
    let once = "    call(a, \"b, c\", [d, e], f(g, h))\n";
    let split =
        "    call(\n        a,\n        \"b, c\",\n        [d, e],\n        f(g, h)\n    )\n";
    for keymap in ["helix", "vim"] {
        let mut ed = typed(once);
        ed.set_indent_width(4);
        ed.execute(&format!(":keymap {keymap}")).unwrap();
        press(&mut ed, "gg");
        press(&mut ed, "f(");
        press(&mut ed, "gS");
        assert_eq!(ed.current_buffer().text(), split, "{keymap}: split");
        press(&mut ed, "jj");
        press(&mut ed, "gS");
        assert_eq!(ed.current_buffer().text(), once, "{keymap}: joined back");
        press(&mut ed, "u");
        assert_eq!(ed.current_buffer().text(), split, "{keymap}: one undo");
    }

    // The innermost pair: on `g`, the call's own brackets.
    let mut ed = typed("x = [1, f(g, h), 2]\n");
    press(&mut ed, "fg");
    ed.execute(":split-join").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "x = [1, f(\n    g,\n    h\n), 2]\n"
    );

    // Nowhere to split, and nothing in the brackets.
    let mut ed = typed("plain words ()\n");
    press(&mut ed, "gS");
    assert_eq!(ed.current_buffer().text(), "plain words ()\n");
    assert!(!ed.status().is_empty(), "says why");
    press(&mut ed, "$gS");
    assert_eq!(
        ed.current_buffer().text(),
        "plain words ()\n",
        "empty brackets"
    );

    // A flavour key: off, `gS` does nothing.
    let mut ed = typed("f(a, b)\n");
    ed.execute(":keymap-yumete-flavor off").unwrap();
    press(&mut ed, "fagS");
    assert_eq!(ed.current_buffer().text(), "f(a, b)\n", "flavour off");
}

/// **對象找不着就往前找**——vim 的 `current_block`／`current_quote` 都有這一步
/// （從 nvim 神諭上量的）。
///
/// 不只認「包着光標的那一對」：`ab (cd) ef` 上光標在行首按 `di(`，vim 刪掉 `cd`。
/// 括號往前找**不限行**（vim 的 `findmatchlimit(FM_FORWARD)`），引號只在自己那一行
/// 上找。
#[test]
fn a_bracket_object_looks_ahead_and_a_quote_object_only_on_its_line() {
    let after = |text: &str, keys: &str| -> String {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg0");
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    // 同一行上，光標在 `(` 之前。
    assert_eq!(after("ab (cd) ef\nxx\n", "di("), "ab () ef\nxx\n");
    // 下一行纔有——括號那一族不限行。
    assert_eq!(after("ab\n(cd) ef\nxx\n", "di("), "ab\n() ef\nxx\n");
    // 引號只在自己那一行上找，所以這一格一動不動。
    assert_eq!(after("ab\n\"cd\" ef\nxx\n", "di\""), "ab\n\"cd\" ef\nxx\n");
    // 同一行上的就找得到。
    assert_eq!(after("ab \"cd\" ef\nxx\n", "di\""), "ab \"\" ef\nxx\n");
    // Warning: **一對引號不許跨行。** 掃整棵繩子的話會把換行一起吞了。
    assert_eq!(
        after("a \"one\ntwo\" b\nxx\n", "lldi\""),
        "a \"one\ntwo\" b\nxx\n"
    );
}

/// **光標正停在引號上的時候，從行首一對一對數起**（vim 的 `current_quote`，
/// `textobject.c:1747`）。
///
/// `a "b" "c" d` 上光標停在 `"b"` 的收引號上：往回最近的引號就是它自己，當成開
/// 引號配下一對的開引號，`di"` 刪的是兩段之間那個空格。vim 刪的是 `b`。
#[test]
fn a_quote_under_the_cursor_is_paired_from_the_start_of_the_line() {
    let mut ed = typed("a \"b\" \"c\" d\nxx\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg0lllldi\"");
    assert_eq!(ed.current_buffer().text(), "a \"\" \"c\" d\nxx\n");
}

/// **`a"` 連空白一起拿，`a(` 不拿**（vim 的 `current_quote` 末尾）：收引號後面
/// 那一串，没有就拿開引號前面那一串。和 `aw` 同一條規矩。
#[test]
fn the_a_quote_object_takes_the_space_beside_it() {
    let after = |text: &str, keys: &str| -> String {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg0");
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    assert_eq!(
        after("ab \"cd\" ef\nxx\n", "lllllda\""),
        "ab ef\nxx\n",
        "後面那一串"
    );
    assert_eq!(
        after("ab \"cd\"ef\nxx\n", "lllllda\""),
        "abef\nxx\n",
        "後面没有就拿前面"
    );
    // 括號那一族没有這一條。
    assert_eq!(after("ab (cd) ef\nxx\n", "llllllda("), "ab  ef\nxx\n");
}

/// **`ib` 和 `iB` 是 vim 給括號的兩個別名**：`ib` ＝ `i(`、`iB` ＝ `i{`。它們不落
/// 到「這個字符是哪一對的半邊」那一支——`b` 一對都不是，那樣三個鍵一聲不吭地散掉。
#[test]
fn ib_and_ib_capital_are_vims_two_names_for_the_bracket_objects() {
    let after = |text: &str, keys: &str| -> String {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg0");
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    assert_eq!(after("ab (cd) ef\nxx\n", "dib"), "ab () ef\nxx\n");
    assert_eq!(after("ab {cd} ef\nxx\n", "diB"), "ab {} ef\nxx\n");
    assert_eq!(after("ab (cd) ef\nxx\n", "dab"), "ab  ef\nxx\n");
}

/// **`aw` 那一串空白跨得過一個換行，`iw` 跨不過**（從神諭上量的）。
///
/// Warning: **至多一個。** 下一行是空行的時候 vim 停在那裏——空行在它眼裏自成一
/// 個「詞」，不歸這一串空白。
#[test]
fn an_around_word_on_trailing_space_reaches_over_one_line_break() {
    let after = |text: &str, keys: &str| -> String {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg0");
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    assert_eq!(
        after("ab  \ncd ef\nxx\n", "lldaw"),
        "ab ef\nxx\n",
        "空白 ＋ 下一行那個詞"
    );
    assert_eq!(
        after("ab  \ncd ef\nxx\n", "lldiw"),
        "ab\ncd ef\nxx\n",
        "`iw` 停在行末"
    );
    assert_eq!(
        after("ab  \n\ncd\nxx\n", "lldaw"),
        "ab\ncd\nxx\n",
        "下一行是空行就停"
    );
}

/// **An empty line is a word unit of its own** (measured in nvim): `aw` on
/// it reaches the next line's first word, a count counts it, and `d` that
/// starts in the indent and leaves only blanks takes whole lines.
#[test]
fn vim_word_objects_count_an_empty_line_as_a_unit() {
    let after = |text: &str, keys: &str| -> (String, (usize, usize)) {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg0");
        press_vim_surround(&mut ed, keys);
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.cursor());
        (
            ed.current_buffer().text(),
            (line, ed.cursor() - rope.line_to_char(line)),
        )
    };
    let text = "sun moon\n\n  star sky cloud\nrain\n";
    assert_eq!(after(text, "jdaw").0, "sun moon\n sky cloud\nrain\n");
    assert_eq!(
        after(text, "jcawup\x1b").0,
        "sun moon\nup sky cloud\nrain\n"
    );
    assert_eq!(
        after(text, "jyawP").0,
        "sun moon\n\n  star\n  star sky cloud\nrain\n"
    );
    assert_eq!(after(text, "jd2aw").0, "sun moon\n cloud\nrain\n");
    assert_eq!(
        after(text, "jd3aw").0,
        "sun moon\nrain\n",
        "the rest is blank: whole lines"
    );
    assert_eq!(after(text, "jd2iw").0, "sun moon\nstar sky cloud\nrain\n");
    assert_eq!(
        after(text, "jdiw").0,
        text,
        "one empty line holds nothing to take"
    );
    assert_eq!(after(text, "jvawd").0, "sun moon\n sky cloud\nrain\n");
    // Two empty lines: `daw` stops on the second and takes both lines; a
    // count past the column-one end leaves the caret on the first non-blank.
    let two = "sun\n\n\n  star sky\nrain\n";
    assert_eq!(after(two, "jdaw").0, "sun\n  star sky\nrain\n");
    assert_eq!(
        after(two, "jd2iw"),
        ("sun\n  star sky\nrain\n".to_string(), (1, 2))
    );
    // From a word, the count goes on over the empty lines.
    assert_eq!(after("sun moon\n\n\nstar sky\n", "wd3aw").0, "sun sky\n");
    // A count the text runs out of takes nothing; the caret stays where
    // vim's walk gave up.
    assert_eq!(
        after("sun moon\nrain\n", "jd2iw"),
        ("sun moon\nrain\n".to_string(), (1, 3))
    );
}

/// **數目：括號往外數一層，引號連引號一起拿，詞對象跨得過換行**（逐條問過
/// nvim）。
#[test]
fn a_count_on_an_object_reads_the_way_vim_reads_it() {
    let after = |text: &str, keys: &str| -> String {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg0");
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    // `2i(` ＝ 往外第二層——**光標在裏面的時候**。
    assert_eq!(after("a (b (c) d) e\nxx\n", "lllllld2i("), "a () e\nxx\n");
    // Warning: **一對都没包着光標的時候，那個數目換了意思**：往前數第幾個開括
    // 號。vim 的 `current_block` 兩條路各用各的（`findmatch` 往回 vs
    // `findmatchlimit(FM_FORWARD)` 往前，各連叫 count 次）。行首按 `d2a(` 刪的
    // 是**裏面**那一對，不是外面那一層。
    assert_eq!(after("a (b (c) d) e\nxx\n", "d2a("), "a (b  d) e\nxx\n");
    assert_eq!(after("a (b (c) d) e\nxx\n", "d2i("), "a (b () d) e\nxx\n");
    // Warning: **層數不夠就一個字都不動**，同 `d9iw`。
    assert_eq!(after("a (b) c\nxx\n", "llld2i("), "a (b) c\nxx\n");
    // 引號上 `2i"` ＝ 連引號一起（vim 的 `count < 2` 那一條），空白不拿。
    assert_eq!(after("a \"b\" c\nxx\n", "llld2i\""), "a  c\nxx\n");
    // 詞對象的單位跨得過換行，而換行**自己不算一個單位**——`;` 和 `ef` 是兩個，
    // 中間那個換行是順帶被圈進來的。
    assert_eq!(after("ab cd;\nef gh\nxx\n", "llllld2iw"), "ab cd gh\nxx\n");
    assert_eq!(after("ab cd;\nef gh\nxx\n", "d5iw"), " gh\nxx\n");
}

/// **The `m` group's edges**: `m` passes over straight quotes; `md"` on a
/// quote mark takes the pair `mi"` would; a count steps out to the pair that
/// holds this one, never a sibling, and across a family.
#[test]
fn the_m_group_after_the_review() {
    let run = |start: &str, keys: &str, at: usize| {
        let mut ed = typed(start);
        ed.set_cursor(at);
        press(&mut ed, keys);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(
        run("(don't go, it's fine)\n", "mdm", 7),
        "don't go, it's fine\n",
        "apostrophes are not a pair to `m`"
    );
    assert_eq!(
        run("say \"a\" and \"b\" ok\n", "md\"", 6),
        "say a and \"b\" ok\n",
        "the pair `mi\"` would take"
    );
    assert_eq!(
        run("[[a][b]]\n", "2md[", 5),
        "[a][b]\n",
        "out to the holder, not the sibling"
    );
    assert_eq!(run("[(a)(b)]\n", "2mdm", 5), "(a)(b)\n");
    assert_eq!(
        run("（a (b) c）\n", "2md(", 4),
        "a (b) c\n",
        "a count crosses the family"
    );
    // helix counts quotes mark by mark outward (25.07.1): on the `b` of
    // `x "a "b" c" y`, `2mi"` is `a "b" c`, `3mi"` nothing, `2md"` the
    // outer two, and `ma"` the quotes with no blank.
    assert_eq!(run("x \"a \"b\" c\" y\n", "2mi\"cQ", 6), "x \"Q\" y\n");
    assert_eq!(run("x \"a \"b\" c\" y\n", "2ma\"cQ", 6), "x Q y\n");
    assert_eq!(
        run("x \"a \"b\" c\" y\n", "3mi\"cQ", 6),
        "x \"a \"Q\" c\" y\n"
    );
    assert_eq!(run("x \"a \"b\" c\" y\n", "2md\"", 6), "x a \"b\" c y\n");
    assert_eq!(run("x \"a \"b\" c\" y\n", "ma\"cQ", 6), "x \"a Q c\" y\n");
    // The selection goes through `md`, as helix 25.07.1 keeps it.
    assert_eq!(run("a (bcd) e\n", "vlmd(cQ", 3), "a Qd e\n");
    assert_eq!(run("a (bcd) e\n", "md(cQ", 3), "a Qcd e\n");
    assert_eq!(run("a (*bcd*) e\n", "vlmd*cQ", 4), "a (Qd) e\n");
}

/// **`ds` and `cs` reach ahead on the line** when no pair holds the
/// cursor, as vim-surround does through vim's own `a(` and `a"`.
#[test]
fn vim_surround_reaches_ahead_to_the_next_pair() {
    assert_eq!(vim_surround("a c (d) e\n", "ds)"), "a c d e\n");
    assert_eq!(vim_surround("a c ( d ) e\n", "ds("), "a c d e\n");
    assert_eq!(vim_surround("a c \"d\" e\n", "ds\""), "a c d e\n");
    assert_eq!(vim_surround("a c (d) e\n", "cs)]"), "a c [d] e\n");
    assert_eq!(vim_surround("\"b\" c \"d\" e\n", "fbds\"W."), "b c d e\n");
    assert_eq!(
        vim_surround("a (b (c) d) e\n", "2ds)"),
        "a (b c d) e\n",
        "the second opener ahead"
    );
    assert_eq!(
        vim_surround("a c\n(d) e\n", "ds)"),
        "a c\nd e\n",
        "a bracket past the line"
    );
    // Inside a pair a count too large is refused, not sent ahead.
    assert_eq!(vim_surround("a (b) c (d)\n", "fb2ds)"), "a (b) c (d)\n");
}

/// **vim-surround's caret**: on the opening mark after `ds`, `cs` and
/// `ys`, and `u` back where vim puts it (measured against nvim with
/// vim-surround).
#[test]
fn vim_surround_leaves_the_caret_where_vim_surround_does() {
    let text = "call( world ) end\n";
    for keys in ["fwds(", "fwds)", "fwcs(]", "fwcs)["] {
        assert_eq!(vim_after(text, keys).cursor(), 4, "{keys:?}");
    }
    assert_eq!(vim_after("f((a (in) b)) z\n", "fi2ds(").cursor(), 2);
    assert_eq!(vim_after("say \"hello\" now\n", "fods\"").cursor(), 4);
    assert_eq!(vim_after("hello world foo\n", "wllysiw)").cursor(), 6);
    // `u` goes back to where the wrapped text begins, or inside the pair.
    assert_eq!(vim_after("hello world foo\n", "wllysiw)u").cursor(), 6);
    assert_eq!(vim_after("hello world foo\n", "wllys$)u").cursor(), 8);
    assert_eq!(vim_after(text, "fwds)u").cursor(), 5);
    assert_eq!(vim_after("a (hello) b\n", "wllcs)]u").cursor(), 3);
    // A tag asked for and let go of leaves the caret where the word begins.
    let mut ed = vim_after("hello world foo\n", "wllysiwt");
    press_vim_surround(&mut ed, "em\x1b");
    assert_eq!(ed.cursor(), 6);
    assert_eq!(ed.current_buffer().text().to_string(), "hello world foo\n");
}

/// **The pending echo says the keys vim's reader typed**: `ds`, `cs)`,
/// `ysiw`, Visual `S`, not this editor's `md` `mr` `ms`.
#[test]
fn vims_pending_echo_spells_vim_surrounds_keys() {
    let text = "say (hello) now\n";
    for (keys, echo) in [
        ("fhds", "ds"),
        ("fhcs", "cs"),
        ("fhcs)", "cs)"),
        ("ysiw", "ysiw"),
        ("viwS", "S"),
        ("2ds", "2ds"),
    ] {
        assert_eq!(vim_after(text, keys).typed_so_far(), echo, "{keys:?}");
    }
    let mut ed = typed(text);
    press(&mut ed, "ggmd");
    assert_eq!(ed.typed_so_far(), "md", "helix's own keys under helix");
}

/// **A letter the open surround menu lists is that entry**, not the
/// first letter of an input-method code; punctuation, and every letter
/// after `f`, still go to the input method.
#[test]
fn a_surround_menus_letters_are_taken_before_the_input_method() {
    let mut ed = typed("say “hi” now\n");
    press(&mut ed, "ggmd");
    assert!(ed.takes_as_a_menu_entry(Key::Char('m')));
    assert!(ed.takes_as_a_menu_entry(Key::Char('k')));
    assert!(
        !ed.takes_as_a_menu_entry(Key::Char('(')),
        "punctuation goes through the input method"
    );
    assert!(
        !ed.takes_as_a_menu_entry(Key::Char('x')),
        "a letter the menu does not list"
    );
    let ed = vim_after("say <b>hi</b> now\n", "fhds");
    for c in ['t', 'b', 'f', 'q', 'm'] {
        assert!(ed.takes_as_a_menu_entry(Key::Char(c)), "{c}");
    }
    let ed = vim_after("say hi now\n", "wysiw");
    assert!(ed.takes_as_a_menu_entry(Key::Char('b')));
    let ed = vim_after("say hi now\n", "f");
    assert!(
        !ed.takes_as_a_menu_entry(Key::Char('m')),
        "after `f` a letter is text"
    );
}

/// **vim's `ip` and `ap` in Visual mode** (measured in nvim): charwise
/// `vip` turns to whole lines with the cursor at the last one's start, and
/// `V` on a lone blank line, or a selection over several lines, grows by a
/// paragraph from the cursor's end instead of taking the same lines again.
#[test]
fn visual_paragraph_objects_grow_as_vim_does() {
    let text = "one fish\ntwo fish\n\nred fish\nblue fish\n\nend\n";
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "wvip");
    assert_eq!(vim_at(&ed), (2, 1));
    let cases: &[(&str, &str)] = &[
        ("jjVipd", "one fish\ntwo fish\n\nend\n"),
        ("wVjipd", "red fish\nblue fish\n\nend\n"),
        ("jjjjVkapd", "\nend\n"),
    ];
    for &(keys, after) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), after, "{keys}");
    }
}

/// **vim's `ap` and `ip` after an operator take their count** (`current_par`,
/// measured in nvim): `2dap` takes two paragraphs and the blank lines after
/// each, `d3ip` three runs counting the blank ones, and a count that runs
/// off the file takes nothing.
#[test]
fn vims_paragraph_objects_take_a_count() {
    for (keys, text) in [
        ("2dap", "ee\n"),
        ("3dap", ""),
        ("4dap", "aa\nbb\n\ncc\ndd\n\nee\n"),
        ("G2dap", "aa\nbb\n\ncc\ndd\n\nee\n"),
        ("4G2dap", "aa\nbb\n"),
        ("d3ip", "\nee\n"),
        ("d5ip", ""),
        ("d6ip", "aa\nbb\n\ncc\ndd\n\nee\n"),
    ] {
        let mut ed = typed_vim("aa\nbb\n\ncc\ndd\n\nee\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().rope().to_string(), text, "{keys}");
    }
}

/// **vim's text objects in Visual mode take their count** (measured in
/// nvim): `v2iw` two words, the blank between them one, `v2i(` the second
/// pair out, `v2ap` two paragraphs.
#[test]
fn vims_visual_objects_take_a_count() {
    for (text, keys, after) in [
        ("abc def ghi\n", "v2iwd", "def ghi\n"),
        ("abc def ghi\n", "v3awd", "\n"),
        ("a (b (c d) e) f\n", "6lv2i(d", "a () f\n"),
        ("a (b (c d) e) f\n", "6lv2a(d", "a  f\n"),
        ("aa\nbb\n\ncc\ndd\n\nee\n", "v2apd", "ee\n"),
        ("aa\nbb\n\ncc\ndd\n\nee\n", "v2ipd", "cc\ndd\n\nee\n"),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().rope().to_string(), after, "{keys}");
    }
}

/// **vim's `iw` and `aw` grow a Visual selection of more than one
/// character** from the cursor's end (`current_word`); from one character
/// they take the word, `V` turning charwise and `C-v` keeping its block.
/// Each measured in nvim `--clean`.
#[test]
fn vim_visual_word_objects_grow_the_selection() {
    for (keys, want) in [
        ("vjiwd", " yy\nq\n"),
        ("veawd", ", gamma\nxx yy\nq\n"),
        ("vawawd", ", gamma\nxx yy\nq\n"),
        ("viwiwd", "beta, gamma\nxx yy\nq\n"),
        ("Vawd", "beta, gamma\nxx yy\nq\n"),
        ("ᵛiwd", " beta, gamma\nxx yy\nq\n"),
        ("ᵛjiwd", "pha beta, gamma\n yy\nq\n"),
    ] {
        let mut ed = typed_vim("alpha beta, gamma\nxx yy\nq\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().rope().to_string(), want, "{keys}");
    }
}
