//! Insert mode: typing, auto-pairs, indentation, list continuation, comments,
//! the insert-mode keys, and `.` repeating a change.

use super::*;

#[test]
fn insert_takes_back_a_word_and_a_line() {
    // `C-w` and `C-u` exist in vi, Helix, readline and every terminal
    // prompt, and Insert mode ate both of them.
    let mut ed = typed("春天到了很好\n");
    ed.goto_line(1);
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    let after = ed.current_buffer().text();
    assert!(
        after.starts_with("春天到了") && after.trim_end() != "春天到了很好",
        "one word, not the whole paragraph: {after:?}"
    );
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.current_buffer().text(), "\n", "and C-u takes the line");
    // One undo point each, and the line comes back.
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), after);
}

#[test]
fn dot_repeats_the_last_insert() {
    let mut ed = typed("");
    ed.on_key(Key::Char('i'));
    for c in "春".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    press(&mut ed, "..");
    assert_eq!(ed.current_buffer().text(), "春春春");
    // With a count, too.
    press(&mut ed, "2.");
    assert_eq!(ed.current_buffer().text(), "春春春春春");
}

#[test]
fn indent_adds_and_removes_a_level() {
    let mut ed = typed("一\n二");
    ed.set_indent_width(2);
    press(&mut ed, "%>");
    assert_eq!(ed.current_buffer().text(), "  一\n  二");
    press(&mut ed, "%<");
    assert_eq!(ed.current_buffer().text(), "一\n二");
}

/// helix's rule under the helix keymap: only a selection that is a number,
/// whole, which then covers the new one (helix 25.07.1). vim's reaches ahead.
/// **Auto-pairs**: helix's rules, measured on 25.07.1, at three levels; the
/// input method's commits pair as keys do under `full`.
#[test]
fn brackets_and_quotes_close_themselves() {
    use crate::editor::AutoPairs;
    let text = |ed: &Editor| ed.current_buffer().text().to_string();
    // Type `keys` into `start` from Insert at its end (`A`); `|` marks the
    // caret.
    let run = |start: &str, level: AutoPairs, keys: &str| {
        let mut ed = typed(start);
        ed.set_auto_pairs(level);
        press(&mut ed, "A");
        press(&mut ed, keys);
        let at = ed.cursor();
        let mut out = text(&ed);
        out.insert(
            out.char_indices().nth(at).map_or(out.len(), |(i, _)| i),
            '|',
        );
        out
    };
    let basic = AutoPairs::Basic;
    assert_eq!(run("", basic, "("), "(|)");
    assert_eq!(run("", basic, "(x)"), "(x)|", "the closer steps over");
    assert_eq!(run("", basic, "\""), "\"|\"");
    assert_eq!(run("a", basic, "\""), "a\"|", "a quote after a letter");
    assert_eq!(run("don", basic, "'"), "don'|");
    assert_eq!(run("", basic, "(())"), "(())|");
    assert_eq!(run("", basic, "<"), "<|", "not one of helix's six");
    assert_eq!(run("", basic, "「"), "「|");
    assert_eq!(run("", AutoPairs::Full, "「"), "「|」");
    assert_eq!(run("", AutoPairs::Full, "「話」"), "「話」|");
    assert_eq!(run("", AutoPairs::Full, "<"), "<|", "`a < b` is not a pair");
    assert_eq!(run("", AutoPairs::Full, "《"), "《|》");
    assert_eq!(run("", AutoPairs::Off, "("), "(|");

    // Not before a letter, a digit or 漢字.
    let mut ed = typed("中文");
    press(&mut ed, "gg");
    press(&mut ed, "i(");
    assert_eq!(text(&ed), "(中文");

    // Backspace inside an empty pair takes both.
    let mut ed = typed("");
    press(&mut ed, "i(");
    ed.on_key(Key::Backspace);
    assert_eq!(text(&ed), "");

    // Through the input method under `full`: `“` pairs, and the `”` the next
    // `"` commits steps over the closer.
    let mut ed = typed("");
    ed.set_auto_pairs(AutoPairs::Full);
    press(&mut ed, "i");
    ed.insert_committed("“");
    ed.insert_committed("好");
    ed.insert_committed("”");
    ed.insert_committed("。");
    assert_eq!(text(&ed), "“好”。");

    // At every cursor.
    let mut ed = typed("a\nb\n");
    press(&mut ed, "ggC");
    press(&mut ed, "A(");
    assert_eq!(text(&ed), "a()\nb()\n");

    // `[^` finished by Tab keeps the one closer the pair wrote.
    let mut ed = typed("正文[^注]。\n\n[^注]: 一\n");
    press(&mut ed, "ggA");
    press(&mut ed, "[^");
    ed.on_key(Key::Tab);
    press(&mut ed, "X");
    assert_eq!(
        text(&ed),
        "正文[^注]。[^注]X\n\n[^注]: 一\n",
        "the caret steps past the closer"
    );
}

/// **Auto-pairs, `minimal` and runs of a quote**: `minimal` pairs the three
/// brackets and no quote; a quote does not pair right after the same quote,
/// at every level and in every file type, so `"""` and a fence come out as
/// typed (helix writes four, its issue #13697).
#[test]
fn a_run_of_one_quote_is_typed_as_it_reads() {
    use crate::editor::AutoPairs;
    // `keys` typed from Insert into an empty buffer of `syntax`, `\n` being
    // Enter; `|` marks the caret.
    let run = |syntax: crate::syntax::Syntax, level: AutoPairs, keys: &str| {
        let mut ed = typed("");
        ed.current_buffer_mut().set_syntax_by_hand(syntax);
        ed.set_auto_pairs(level);
        press(&mut ed, "i");
        for c in keys.chars() {
            ed.on_key(if c == '\n' { Key::Enter } else { Key::Char(c) });
        }
        let at = ed.cursor();
        let mut out = ed.current_buffer().text().to_string();
        out.insert(
            out.char_indices().nth(at).map_or(out.len(), |(i, _)| i),
            '|',
        );
        out
    };
    let md = crate::syntax::Syntax::Markdown;
    let py = crate::syntax::Syntax::Code(crate::code::Language::Python);

    // `minimal`: brackets, not quotes.
    let minimal = AutoPairs::Minimal;
    assert_eq!(run(md, minimal, "("), "(|)");
    assert_eq!(run(md, minimal, "["), "[|]");
    assert_eq!(run(md, minimal, "{"), "{|}");
    assert_eq!(run(md, minimal, "(x)"), "(x)|");
    assert_eq!(run(md, minimal, "\""), "\"|");
    assert_eq!(run(md, minimal, "'"), "'|");
    assert_eq!(run(md, minimal, "`"), "`|");

    for level in [AutoPairs::Basic, AutoPairs::Full] {
        for syntax in [md, py] {
            assert_eq!(run(syntax, level, "\""), "\"|\"", "{level:?}");
            assert_eq!(
                run(syntax, level, "\"\""),
                "\"\"|",
                "{level:?}: the second steps over"
            );
            assert_eq!(run(syntax, level, "\"\"\""), "\"\"\"|", "{level:?}");
            assert_eq!(run(syntax, level, "'''"), "'''|", "{level:?}");
            assert_eq!(run(syntax, level, "```"), "```|", "{level:?}");
            assert_eq!(
                run(syntax, level, "```\n"),
                "```\n|",
                "{level:?}: nothing stray after a fence"
            );
            assert_eq!(run(syntax, level, "```rust\n"), "```rust\n|", "{level:?}");
            assert_eq!(run(syntax, level, "don't"), "don't|", "{level:?}");
            assert_eq!(run(syntax, level, "(\""), "(\"|\")", "{level:?}");
        }
    }
    assert_eq!(
        run(md, AutoPairs::Full, "＂＂＂"),
        "＂＂＂|",
        "the full-width forms too"
    );
    assert_eq!(run(md, AutoPairs::Full, "＂"), "＂|＂");

    // Backspace still takes an empty pair, a quote's as a bracket's.
    for (level, open) in [
        (AutoPairs::Minimal, "("),
        (AutoPairs::Basic, "\""),
        (AutoPairs::Basic, "["),
    ] {
        let mut ed = typed("");
        ed.set_auto_pairs(level);
        press(&mut ed, "i");
        press(&mut ed, open);
        ed.on_key(Key::Backspace);
        assert_eq!(
            ed.current_buffer().text().to_string(),
            "",
            "{level:?} {open}"
        );
    }
}

/// **The levels' names**, as the config and `:auto-pairs` spell them.
#[test]
fn auto_pairs_levels_round_trip() {
    use crate::editor::AutoPairs;
    for level in [
        AutoPairs::Off,
        AutoPairs::Minimal,
        AutoPairs::Basic,
        AutoPairs::Full,
    ] {
        assert_eq!(AutoPairs::parse(level.name()), Some(level));
    }
    assert_eq!(AutoPairs::parse(" Minimal "), Some(AutoPairs::Minimal));
    assert_eq!(AutoPairs::parse("true"), Some(AutoPairs::Basic));
    assert_eq!(AutoPairs::parse("false"), Some(AutoPairs::Off));
    assert_eq!(AutoPairs::parse("brackets"), None);
    assert_eq!(AutoPairs::default(), AutoPairs::Basic);
}

/// **Auto-pairs**, each against helix 25.07.1 or vim.
#[test]
fn auto_pairs_after_the_review() {
    use crate::editor::AutoPairs;
    let text = |ed: &Editor| ed.current_buffer().text().to_string();
    // Stepping over a closer is typing: `a` keeps its selection (helix: ` bar`).
    let mut ed = typed("foo bar\n");
    press(&mut ed, "gge");
    press(&mut ed, "a(x)");
    ed.on_key(Key::Esc);
    press(&mut ed, "d");
    assert_eq!(text(&ed), " bar\n");
    // And `i` on a selection (helix: `ab(x)cd`).
    let mut ed = typed("ab  cd\n");
    press(&mut ed, "ggllwi(x)");
    ed.on_key(Key::Esc);
    press(&mut ed, "d");
    assert_eq!(text(&ed), "ab(x)cd\n");

    // A vim block `A` copies the closer its typing owed.
    let mut ed = typed_vim("foo\nbar\n");
    ed.on_key(Key::Ctrl('v'));
    press(&mut ed, "j$A(x");
    ed.on_key(Key::Esc);
    assert_eq!(text(&ed), "foo(x)\nbar(x)\n");

    // A counted `o` types each line through the pairs, as `3A` does.
    let mut ed = typed_vim("foo\n");
    press(&mut ed, "3o(x");
    ed.on_key(Key::Esc);
    assert_eq!(text(&ed), "foo\n(x)\n(x)\n(x)\n");

    // **A counted insert repeats the typing, as `.` does**: each copy
    // after the closer the last one left, not inside it (helix ignores a
    // count on an insert, so it has no say here).
    for (keys, want) in [
        ("3A(x", "foo(x)(x)(x)\n"),
        ("3i(x", "(x(x(xfoo\n"),
        ("2A \"x", "foo \"x\" \"x\"\n"),
        ("3A(x)", "foo(x)(x)(x)\n"),
        ("2A[(", "foo[()][()]\n"),
        ("3Ax", "fooxxx\n"),
    ] {
        let mut ed = typed_vim("foo\n");
        press(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert_eq!(text(&ed), want, "{keys}");
    }
    let mut ed = typed_vim("foo\nbar\n");
    press(&mut ed, "A(x");
    ed.on_key(Key::Esc);
    press(&mut ed, "j.");
    assert_eq!(
        text(&ed),
        "foo(x)\nbar(x)\n",
        "`.` writes the same flat copy"
    );

    // An input-method commit of several characters pairs as they would typed.
    let mut ed = typed("");
    ed.set_auto_pairs(AutoPairs::Full);
    press(&mut ed, "i");
    ed.insert_committed("“你好");
    assert_eq!(text(&ed), "“你好”");
    ed.insert_committed("”");
    assert_eq!(text(&ed), "“你好”");
}

#[test]
fn a_repeat_can_never_repeat_itself() {
    // `d`, `3`, `.`, `.` must not abort the process — a stack overflow does
    // not unwind, so every unsaved buffer would go with it. Two guards, both
    // here: a count must not make `.` the *second* key of its own definition,
    // and a repeat must not re-enter.
    //
    // helix's `.` repeats the last insert (#413), so the change is an `iX`;
    // helix 25.07.1 gives the same six `X`.
    let mut ed = typed("一二三四五六七八九十\n");
    ed.execute("1").unwrap();
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('X'));
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('3'));
    ed.on_key(Key::Char('.'));
    ed.on_key(Key::Char('.'));
    ed.on_key(Key::Char('.'));
    assert_eq!(ed.current_buffer().text(), "XXXXXX一二三四五六七八九十\n");
}

#[test]
fn dot_repeats_the_change_and_the_count_it_was_given() {
    // `3x` deletes three, and `.` three again: the digit key does not start a
    // fresh recording and throw the count away. vim's `.` (helix's repeats
    // only inserts, #413); nvim gives `de` / `ij` too.
    let mut ed = typed("abcde\nfghij\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.goto_line(1);
    press(&mut ed, "3xj.");
    assert_eq!(ed.current_buffer().text(), "de\nij\n");
}

#[test]
fn switching_buffers_is_not_the_change_dot_repeats() {
    // `finish_watching` compared a revision with a *different* buffer's,
    // so after `gn` a pure motion looked like a change and `.` came to
    // mean 「switch buffer」 — the common case at a hundred chapters.
    let mut ed = typed("一\n");
    ed.execute("new").unwrap();
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Esc);
    ed.goto_line(1);
    press(&mut ed, ">");
    let indented = ed.current_buffer().text();
    press(&mut ed, "gp");
    press(&mut ed, "gn");
    ed.on_key(Key::Char('.'));
    assert_ne!(ed.current_buffer().text(), indented, "`.` indented again");
    assert!(ed.current_buffer().text().contains("甲"), "…in this buffer");
}

#[test]
fn comment_keys_follow_helix_and_keep_the_stand_off_shape_in_prose() {
    // Shaped by how a writer and a code user each work.
    let text = |ed: &Editor| ed.current_buffer().text();
    let code = |src: &str, language| {
        let mut ed = typed(src);
        ed.current_buffer_mut()
            .set_syntax(crate::syntax::Syntax::Code(language));
        press(&mut ed, "gg");
        ed
    };

    // Markdown `Space c`: each line its own comment, and back.
    let mut ed = markdown("甲。\n乙。\n");
    press(&mut ed, "xx");
    type_keys(&mut ed, " c");
    assert_eq!(text(&ed), "<!-- 甲。 -->\n<!-- 乙。 -->\n");
    type_keys(&mut ed, " c");
    assert_eq!(text(&ed), "甲。\n乙。\n");

    // `Space C` on half a sentence wraps exactly that.
    let mut ed = markdown("那年冬天，山下起了大雪。\n");
    press(&mut ed, "f山;vt。");
    type_keys(&mut ed, " C");
    assert_eq!(
        text(&ed),
        "那年冬天，<!-- 山下起了大雪 -->。\n",
        "{}",
        ed.status()
    );

    // `Space C` on whole lines in prose: one pair on lines of their own.
    let mut ed = markdown("甲。\n乙。\n");
    press(&mut ed, "xx");
    type_keys(&mut ed, " C");
    assert_eq!(text(&ed), "<!--\n甲。\n乙。\n-->\n");
    type_keys(&mut ed, " C");
    assert_eq!(text(&ed), "甲。\n乙。\n", "and back");
    // Off (`[editor] block_comment_lines = false`), helix's inline shape;
    // the flavour has no say in it.
    let mut ed = markdown("甲。\n乙。\n");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    press(&mut ed, "xx");
    type_keys(&mut ed, " C");
    assert_eq!(
        text(&ed),
        "<!--\n甲。\n乙。\n-->\n",
        "flavour off, setting on"
    );
    let mut ed = markdown("甲。\n乙。\n");
    ed.set_block_comment_lines(false);
    press(&mut ed, "xx");
    type_keys(&mut ed, " C");
    assert_eq!(text(&ed), "<!-- 甲。\n乙。 -->\n");

    // Two comments side by side come off as two.
    let mut ed = markdown("<!-- 甲 -->\n<!-- 乙 -->\n");
    press(&mut ed, "xx");
    type_keys(&mut ed, " c");
    assert_eq!(text(&ed), "甲\n乙\n");

    // A comment would not nest in Markdown: refused, and said.
    let mut ed = markdown("甲 <!-- 注 --> 乙\n");
    press(&mut ed, "x");
    type_keys(&mut ed, " C");
    assert_eq!(text(&ed), "甲 <!-- 注 --> 乙\n");
    assert!(!ed.status().is_empty());

    // Code: `Space c` takes a block comment off, keeping the indent; a doc
    // comment comes off whole; `Space A-c` is line comments only.
    let mut ed = code("    /* x(); */\n", crate::code::Language::Rust);
    type_keys(&mut ed, " c");
    assert_eq!(text(&ed), "    x();\n");
    let mut ed = code("/// doc\n", crate::code::Language::Rust);
    type_keys(&mut ed, " c");
    assert_eq!(text(&ed), "doc\n");
    let mut ed = code("x();\n", crate::code::Language::Rust);
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Alt('c'));
    assert_eq!(text(&ed), "// x();\n");

    // A fenced block in Markdown is commented in its own language.
    let mut ed = markdown("前言。\n\n```rust\nx();\n```\n");
    press(&mut ed, "jjj");
    type_keys(&mut ed, " c");
    assert_eq!(text(&ed), "前言。\n\n```rust\n// x();\n```\n");
}

#[test]
fn vim_gc_comments_lines_as_neovim_does() {
    // The flavour's `vim_comment_keys`: vim 9.1's package and Neovim's
    // `gc{motion}`, `gcc`, Visual `gc`.
    let rust = |src: &str| {
        let mut ed = typed_vim(src);
        ed.current_buffer_mut()
            .set_syntax(crate::syntax::Syntax::Code(crate::code::Language::Rust));
        press(&mut ed, "gg");
        ed
    };
    let mut ed = rust("a();\nb();\nc();\n");
    press(&mut ed, "gcc");
    assert_eq!(
        ed.current_buffer().text(),
        "// a();\nb();\nc();\n",
        "{}",
        ed.status()
    );
    press(&mut ed, "gcc");
    assert_eq!(ed.current_buffer().text(), "a();\nb();\nc();\n");
    press(&mut ed, "gcj");
    assert_eq!(ed.current_buffer().text(), "// a();\n// b();\nc();\n");
    let mut ed = rust("a();\nb();\nc();\n");
    press(&mut ed, "jVjgc");
    assert_eq!(ed.current_buffer().text(), "a();\n// b();\n// c();\n");
    // Markdown: each line its own block.
    let mut ed = typed_vim("甲。\n");
    ed.execute(":syntax markdown").unwrap();
    press(&mut ed, "gggcc");
    assert_eq!(ed.current_buffer().text(), "<!-- 甲。 -->\n");
    // Off, vim has no `gc`.
    let mut ed = rust("a();\n");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    press(&mut ed, "gcc");
    assert_eq!(ed.current_buffer().text(), "a();\n");
}

#[test]
fn a_full_stop_typed_into_the_text_is_still_an_edit() {
    let mut ed = typed("第一行。\n第二行。\n");
    press(&mut ed, "gg");
    // An edit with a `.` in it — a decimal, as in a 拆分表 cell.
    press(&mut ed, "i");
    type_keys(&mut ed, "3.14");
    ed.on_key(Key::Esc);
    // …and one with a `u` and a `q` in it, which are the other two.
    press(&mut ed, "j");
    press(&mut ed, "i");
    type_keys(&mut ed, "qu");
    ed.on_key(Key::Esc);
    assert!(ed.current_buffer().text().contains("qu"));

    // `.` repeats *that*, not something from earlier in the session.
    press(&mut ed, "j");
    ed.on_key(Key::Char('.'));
    let text = ed.current_buffer().text();
    assert_eq!(text.matches("qu").count(), 2, "{text}");
    assert_eq!(text.matches("3.14").count(), 1, "{text}");

    // And the three keystrokes that could abort the process do not define
    // anything: `.` after `3.` repeats the insertion, once more.
    press(&mut ed, "3");
    ed.on_key(Key::Char('.'));
    let text = ed.current_buffer().text();
    assert!(text.matches("qu").count() > 2, "{text}");
}

#[test]
fn insert_mode_types_text_and_esc_returns_to_normal() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    assert_eq!(ed.mode(), Mode::Insert);
    type_keys(&mut ed, "你好");
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal);
    assert_eq!(ed.current_buffer().text(), "你好");
    assert_eq!(ed.cursor(), 2);
}

#[test]
fn o_opens_a_line_below_in_insert_mode() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "first");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('o'));
    assert_eq!(ed.mode(), Mode::Insert);
    type_keys(&mut ed, "second");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "first\nsecond");
}

#[test]
fn dot_repeats_the_change_it_actually_follows() {
    // **Each keymap's own `.`** (#413). vim's repeats the change it follows,
    // a delete included: `x.` deletes twice.
    let mut ed = typed("abcdef\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.goto_line(1);
    press(&mut ed, "x.");
    assert_eq!(
        ed.current_buffer().text(),
        "cdef\n",
        "x then . deletes twice"
    );

    // helix's repeats the last insert, whatever came after it: `iX Esc gg
    // d .` writes the `X` again instead of deleting again (helix 25.07.1
    // gives `Xabcdef` too).
    let mut ed = typed("abcdef\n");
    ed.goto_line(1);
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "X");
    ed.on_key(Key::Esc);
    type_keys(&mut ed, "ggd.");
    assert_eq!(ed.current_buffer().text(), "Xabcdef\n");
}

#[test]
fn dot_repeats_an_operator_so_the_proofreading_loop_works() {
    // `n . n .` — search, fix, search, fix. The loop a manuscript is
    // proofread in, and the reason `.` matters.
    //
    // helix's loop is `c`, the change being an insert (#413; helix 25.07.1
    // gives the same text).
    let mut ed = typed("裏面\n那裏\n這裏\n");
    press(&mut ed, "gg");
    press(&mut ed, "/裏");
    ed.on_key(Key::Enter);
    press(&mut ed, "c");
    ed.on_key(Key::Char('裡'));
    ed.on_key(Key::Esc);
    press(&mut ed, "n.n.");
    assert_eq!(ed.current_buffer().text(), "裡面\n那裡\n這裡\n");

    // vim's is `r`: it and its operand are one change, so `.` plays both back.
    let mut ed = typed("裏面\n那裏\n這裏\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "gg");
    press(&mut ed, "/裏");
    ed.on_key(Key::Enter);
    press(&mut ed, "r");
    ed.on_key(Key::Char('裡'));
    press(&mut ed, "n");
    ed.on_key(Key::Char('.'));
    press(&mut ed, "n");
    ed.on_key(Key::Char('.'));
    assert_eq!(ed.current_buffer().text(), "裡面\n那裡\n這裡\n");
}

// ---- Commenting out (#409) ----------------------------------------------

/// **Two keys, and each one says which form it means** (#409).
///
/// Typst is the one format that has both, so it is the one place the keys can
/// be told apart; Markdown answers both with `<!-- -->` because that is the
/// only form it has, and plain text says so out loud rather than inventing a
/// convention for a file that has none.
#[test]
fn the_two_comment_keys_each_force_their_own_form() {
    let mut ed = typed("甲乙\n丙丁\n");
    ed.execute(":syntax typst").unwrap();
    press(&mut ed, " c");
    assert_eq!(
        ed.current_buffer().text(),
        "// 甲乙\n丙丁\n",
        "空格 c is by the line"
    );
    press(&mut ed, " c");
    assert_eq!(
        ed.current_buffer().text(),
        "甲乙\n丙丁\n",
        "and pressing it again undoes it"
    );

    press(&mut ed, " C");
    assert_eq!(
        ed.current_buffer().text(),
        "/* 甲乙 */\n丙丁\n",
        "空格 C is a block"
    );
    press(&mut ed, " C");
    assert_eq!(ed.current_buffer().text(), "甲乙\n丙丁\n");
}

#[test]
fn a_format_with_one_form_gives_it_to_both_keys() {
    // The line selected with `x`: `Space C` wraps exactly what is selected,
    // as helix's does.
    for key in ["x c", "x C"] {
        let mut ed = typed("甲乙\n");
        ed.execute(":syntax markdown").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, key);
        assert_eq!(
            ed.current_buffer().text(),
            "<!-- 甲乙 -->\n",
            "Markdown has no line comment, so `{key}` writes the one it has"
        );
    }
}

/// A key that writes nothing must say why — the commonest failure is the
/// one where nothing happens and nothing is said.
#[test]
fn plain_text_has_no_comment_and_the_key_says_so() {
    let mut ed = typed("甲乙\n");
    ed.execute(":syntax text").unwrap();
    press(&mut ed, " c");
    assert_eq!(ed.current_buffer().text(), "甲乙\n", "nothing written");
    assert!(!ed.status().is_empty(), "and it does not fail silently");
}

/// The selection is widened to whole lines, and the same lines come back
/// selected — so the key can be pressed twice and the second press undoes the
/// first, which is what a toggle is.
#[test]
fn commenting_takes_whole_lines_and_keeps_them_selected() {
    let mut ed = typed("甲乙\n丙丁\n戊己\n");
    ed.execute(":syntax typst").unwrap();
    press(&mut ed, "lvj");
    press(&mut ed, " c");
    assert_eq!(
        ed.current_buffer().text(),
        "// 甲乙\n// 丙丁\n戊己\n",
        "both lines, whole"
    );
    press(&mut ed, " c");
    assert_eq!(
        ed.current_buffer().text(),
        "甲乙\n丙丁\n戊己\n",
        "and both come back"
    );
}

/// #418 一. A Markdown list carries its marker down, and the Enter on an item
/// with nothing in it ends the list rather than writing a fourth empty one.
#[test]
fn a_list_carries_itself_down() {
    let mut ed = typed("- 甲\n");
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.current_buffer().text(),
        "- 甲\n- \n",
        "the marker comes down"
    );
    ed.on_key(Key::Char('乙'));
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char('丙'));
    assert_eq!(ed.current_buffer().text(), "- 甲\n- 乙\n- 丙\n");

    // Nothing typed into the fourth item: that Enter clears the line, and the
    // caret is left at its start with the list behind it.
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "- 甲\n- 乙\n- 丙\n- \n");
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.current_buffer().text(),
        "- 甲\n- 乙\n- 丙\n\n",
        "and the list ends"
    );
    ed.on_key(Key::Char('丁'));
    assert_eq!(
        ed.current_buffer().text(),
        "- 甲\n- 乙\n- 丙\n丁\n",
        "as prose"
    );
}

/// #418 一 ③. The number below steps on; the ones already written do not move.
/// Renumbering a list is a command somebody runs on purpose.
#[test]
fn an_ordered_list_steps_on_without_renumbering_what_is_above() {
    let mut ed = typed("1. 甲\n1. 乙\n");
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "1. 甲\n2. \n1. 乙\n");
}

/// #418 一. The indent, the task box and the quote, each carried as it stands.
#[test]
fn an_indent_a_box_and_a_quote_all_come_down() {
    for (wrote, expected) in [
        ("    - 甲\n", "    - 甲\n    - \n"),
        ("- [x] 甲\n", "- [x] 甲\n- [ ] \n"),
        ("> 甲\n", "> 甲\n> \n"),
        ("> - 甲\n", "> - 甲\n> - \n"),
    ] {
        let mut ed = typed(wrote);
        ed.on_key(Key::Char('A'));
        ed.on_key(Key::Enter);
        assert_eq!(ed.current_buffer().text(), expected, "{wrote:?}");
    }
}

/// `o`, `O` and Enter keep a line's indent in Markdown, and `o` writes no
/// marker, so the new line may go on with the item above it.
#[test]
fn an_indent_comes_down_in_markdown() {
    let list = "- 甲\n  - 乙\n    丙\n  - 丁\n";
    for (line, indent) in [(0, ""), (1, "  "), (2, "    "), (3, "  ")] {
        for key in ['o', 'O'] {
            let mut ed = typed(list);
            for _ in 0..line {
                ed.on_key(Key::Char('j'));
            }
            ed.on_key(Key::Char(key));
            ed.on_key(Key::Char('戊'));
            let mut lines: Vec<&str> = list.lines().collect();
            let new = format!("{indent}戊");
            lines.insert(line + usize::from(key == 'o'), &new);
            assert_eq!(
                ed.current_buffer().text(),
                lines.join("\n") + "\n",
                "{key} on line {line}"
            );
        }
    }

    // Enter on a line with no marker of its own.
    let mut ed = typed("- 甲\n  乙\n");
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char('丙'));
    assert_eq!(ed.current_buffer().text(), "- 甲\n  乙\n  丙\n");

    // A paragraph's U+3000 is not structure, and stays its own.
    let mut ed = typed("\u{3000}\u{3000}甲\n");
    ed.on_key(Key::Char('o'));
    ed.on_key(Key::Char('乙'));
    assert_eq!(ed.current_buffer().text(), "\u{3000}\u{3000}甲\n乙\n");

    // Plain text gains no blank nobody typed.
    let mut ed = typed("  甲\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Text);
    ed.on_key(Key::Char('o'));
    ed.on_key(Key::Char('乙'));
    assert_eq!(ed.current_buffer().text(), "  甲\n乙\n");
}

/// #418 一 ①, and the two other places an Enter is not a continuation.
#[test]
fn what_is_not_a_list_gets_a_plain_line_break() {
    // A `|` row is a table's: Enter splits it, and adding a marker to the
    // half below would put a list inside a grid.
    let mut ed = typed("| 甲 | 乙 |\n");
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "| 甲 | 乙 |\n\n");

    // A novel is not Markdown, and a dash in one is a dash.
    let mut ed = typed("- 甲\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Text);
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "- 甲\n\n");

    // Inside the marker the Enter is splitting what was typed on purpose.
    let mut ed = typed("- 甲\n");
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "\n- 甲\n");
}

/// #418 一 ②. The continuation is part of the Insert session, not an undo
/// point of its own: one `u` takes back the whole of what was typed.
#[test]
fn a_continuation_earns_no_undo_point_of_its_own() {
    let mut ed = typed("- 甲\n");
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char('乙'));
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "- 甲\n");

    // And the Enter that ends a list is one edit too.
    let mut ed = typed("- 甲\n- \n");
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "- 甲\n\n");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "- 甲\n- \n");
}

/// Tab types spaces to the next indent stop, Shift-Tab a TAB — and
/// `:indent-tab tab` swaps them.
#[test]
fn tab_types_spaces_to_the_next_stop_and_shift_tab_types_a_tab() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char('a'));
    ed.on_key(Key::Char('b'));
    ed.on_key(Key::Tab);
    // Shift-Tab's other indent is the flavour's `shift_tab_other_indent`
    // (full); helix's types the file's own.
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Full);
    ed.on_key(Key::BackTab);
    assert_eq!(ed.current_buffer().text(), "    ab  \t");
    ed.on_key(Key::Esc);
    ed.execute(":indent-tab tab").unwrap();
    ed.execute(":indent-width 2").unwrap();
    ed.current_buffer_mut()
        .set_syntax_by_hand(crate::syntax::Syntax::Text);
    ed.on_key(Key::Char('o'));
    ed.on_key(Key::Tab);
    ed.on_key(Key::BackTab);
    assert!(
        ed.current_buffer().text().ends_with("\n\t  "),
        "{:?}",
        ed.current_buffer().text()
    );
}

/// **`5ix` 打五個 `x`**（`:h count`）。
///
/// 數字配插入那六個鍵在 vim 裏是「這段話打幾遍」。記在進門那一刻，花在出門那一刻
/// ——重複的是整段打字，而那是什麼，到 `Esc` 才知道。
#[test]
fn a_count_before_insert_types_it_that_many_times() {
    let vim = |steps: &str, text: &str| {
        let mut ed = typed("");
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, steps);
        press(&mut ed, text);
        ed.on_key(Key::Esc);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(vim("5i", "x"), "xxxxx");
    assert_eq!(vim("3a", "ab"), "ababab");
    // `o`/`O` 重複的是「新開一行，上面寫這個」。
    assert_eq!(vim("3o", "甲"), "\n甲\n甲\n甲");
    // 一遍就是一遍。
    assert_eq!(vim("i", "x"), "x");
    // 整段是一個命令：`u` 一下全回去。
    let mut ed = typed("");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "5i");
    press(&mut ed, "x");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "xxxxx");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "", "一下撤完");

    // Warning: **helix 鍵位下不吃這個計數**（它的 `i` 本來就不吃）。
    let mut ed = typed("");
    press(&mut ed, "5i");
    press(&mut ed, "x");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "x");
}

/// **`]空格`/`[空格` 加一條空行，人不動**（對齊 helix）。
///
/// 不是 `o`/`O`：那兩個開一行**並且開始打字**。這一個是把兩段推開而眼睛不離開
/// 原處，所以 helix 給了它自己的鍵，也所以它不動光標。
#[test]
fn a_blank_line_either_side_and_the_cursor_stays() {
    let mut ed = typed("甲\n乙\n");
    press(&mut ed, "gg");
    press(&mut ed, "]\u{20}");
    assert_eq!(ed.current_buffer().text(), "甲\n\n乙\n");
    assert_eq!(ed.selection().0, 0, "光標没動");
    assert_eq!(ed.mode(), Mode::Normal, "没進插入態");
    press(&mut ed, "[\u{20}");
    assert_eq!(ed.current_buffer().text(), "\n甲\n\n乙\n");
    assert_eq!(ed.selection().0, 1, "上面加了一行，光標跟着那一行走");
    // `]p`/`[p` 和 `}`/`{` 是同一件事，helix 的手按的是前一個拼法。
    let mut ed = typed("一段。\n\n二段。\n");
    press(&mut ed, "gg]p");
    let hop = ed.selection();
    let mut ed = typed("一段。\n\n二段。\n");
    press(&mut ed, "gg}");
    assert_eq!(ed.selection(), hop, "]p 就是 }}");
}

/// **One `Esc` closes the list and leaves Insert**, as helix's popup and
/// vim's menu do; and no way out of Insert leaves the list standing over
/// Normal mode.
#[test]
fn esc_closes_the_list_and_leaves_insert_at_once() {
    for keymap in ["helix", "vim"] {
        let mut ed = typed("alpha alphabet\n");
        ed.execute(&format!(":keymap {keymap}")).unwrap();
        press(&mut ed, "Go");
        press(&mut ed, "alp");
        ed.on_key(Key::Ctrl('x'));
        assert!(ed.offers_here().is_some(), "{keymap}: the list is up");
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode(), Mode::Normal, "{keymap}: one Esc");
        assert!(ed.offers_here().is_none(), "{keymap}: and the list is gone");
        assert_eq!(
            ed.current_buffer().text(),
            "alpha alphabet\nalp\n",
            "{keymap}: nothing taken"
        );
    }
    // `C-c` with the list open is the list's, as in helix: it closes the list
    // and Insert stays, under vim too; a second one leaves Insert.
    let mut ed = typed_vim("alpha alphabet\n");
    press(&mut ed, "Go");
    press(&mut ed, "alp");
    ed.on_key(Key::Ctrl('x'));
    ed.on_key(Key::Ctrl('c'));
    assert_eq!(ed.mode(), Mode::Insert);
    assert!(ed.offers_here().is_none(), "C-c closes the list");
    ed.on_key(Key::Ctrl('c'));
    assert_eq!(ed.mode(), Mode::Normal);
}

/// **代碼裏按 Enter，縮進跟着下來**：go 檔裏代碼塊中按 Enter，自動縮到上一行的縮
/// 進層級。vim 的 `autoindent`、helix 的 `insert_newline` 都做這件事。
///
/// `o`/`O` 是同一件事的另外兩個入口，一起。
#[test]
fn enter_and_o_carry_the_indent_down_in_code() {
    let code = |text: &str| {
        let mut ed = typed(text);
        ed.current_buffer_mut()
            .set_syntax(crate::syntax::Syntax::Code(crate::code::Language::Go));
        ed
    };
    // Enter 在行尾：下一行從同一列起。
    let mut ed = code("func f() {\n\treturn 1\n}\n");
    ed.goto_line(2);
    press(&mut ed, "A");
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.current_buffer().text(),
        "func f() {\n\treturn 1\n\t\n}\n"
    );

    // `o` 也是。
    let mut ed = code("func f() {\n\treturn 1\n}\n");
    ed.goto_line(2);
    press(&mut ed, "o");
    assert_eq!(
        ed.current_buffer().text(),
        "func f() {\n\treturn 1\n\t\n}\n"
    );

    // `O` 開在上面那一行，縮進照這一行的來。
    let mut ed = code("func f() {\n\treturn 1\n}\n");
    ed.goto_line(2);
    press(&mut ed, "O");
    assert_eq!(
        ed.current_buffer().text(),
        "func f() {\n\t\n\treturn 1\n}\n"
    );

    // **真行首按下去什麼都不帶**（`gh` 走到第 0 列）：被推下去的那一行自己帶着
    // 縮進，憑空再加一截就是往稿子裏寫没打過的空白。
    let mut ed = code("func f() {\n\treturn 1\n}\n");
    ed.goto_line(2);
    press(&mut ed, "gh");
    press(&mut ed, "i");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "func f() {\n\n\treturn 1\n}\n");

    // **helix 停在縮進裏面按 Enter，是在行首斷行**（`insert_newline`，實測 hx）：
    // 上一行空着，這一行連同它的縮進整個推下去。
    let mut ed = code("func f() {\n\treturn 1\n}\n");
    ed.goto_line(2);
    press(&mut ed, "i");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "func f() {\n\n\treturn 1\n}\n");

    // **純文字不帶**：小說的首行縮進是畫出來的，檔案裏没有空白——自動加一截就是
    // 替寫的人寫字。
    let mut ed = typed("    甲\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Text);
    ed.goto_line(1);
    press(&mut ed, "A");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "    甲\n\n");
}

/// **插入態打 `(` 就問一次簽名**：函數的說明在打 `(` 時出現。
///
/// 三條規矩一起釘住：只在代碼裏、只在插入態、`)` 之後服務器說没有就收。
#[test]
fn typing_an_open_bracket_asks_what_goes_in_it() {
    let dir = tmp().join(format!("yumete-sig-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn main() {\n    v.push\n}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.goto_line(2);
    press(&mut ed, "A");

    // `(` 問出去。
    ed.on_key(Key::Char('('));
    assert!(ed.take_signature_query().is_some(), "`(` 問了一次");
    // 答案回來，插入態裏看得見。
    ed.show_signature(Some(
        crate::lsp::Signature {
            label: "fn push(&mut self, value: T)".into(),
            active: Some((8, 17)),
            ..Default::default()
        }
        .into(),
    ));
    assert_eq!(
        ed.signature_here().map(|s| s.label()).as_deref(),
        Some("fn push(&mut self, value: T)")
    );
    // `,` 再問一次——下一個參數。
    ed.on_key(Key::Char('1'));
    ed.on_key(Key::Char(','));
    assert!(ed.take_signature_query().is_some(), "`,` 也問");
    // `)`: the call is filled in. It closes (helix's rule) when the server,
    // asked again, says the caret has left the call.
    ed.on_key(Key::Char(')'));
    ed.signature_due = Some(std::time::Instant::now());
    ed.signature_tick();
    assert!(ed.take_signature_query().is_some(), "asked again after `)`");
    ed.show_signature(None);
    assert!(ed.signature_here().is_none(), "`)` 之後不畫了");

    // 出插入態也收——它是打字當口的東西。
    ed.on_key(Key::Char('('));
    ed.show_signature(Some(
        crate::lsp::Signature {
            label: "fn push(&mut self, value: T)".into(),
            active: None,
            ..Default::default()
        }
        .into(),
    ));
    assert!(ed.signature_here().is_some());
    ed.on_key(Key::Esc);
    assert!(ed.signature_here().is_none(), "Esc 之後不畫了");

    // 散文裏一個字都不問——那裏没有函數。
    let mut prose = typed("那年冬天。\n");
    press(&mut prose, "A");
    prose.on_key(Key::Char('('));
    assert!(prose.take_signature_query().is_none(), "散文不問");

    std::fs::remove_dir_all(&dir).ok();
}

/// **出插入態要退一格，兩個神諭的答案在這裏是同一個**。
///
/// 一步都不退的話，行末 `a` `Esc` 之後 `字` 比那一行的字數大一個，再按 `l` 跳行、
/// `d` 吃換行符；行中也偏右一格。真機量出來的那張表（vim 9.1／nvim 0.12.5 逐格相同、
/// helix 25.07.1）就是下面這幾格——`A` 那一條兩家**不同**，所以它分鍵位。
#[test]
fn leaving_insert_steps_the_caret_back_the_way_vim_and_helix_do() {
    // `press` 不認 Esc，所以這裏逐鍵走：`^` 當 Esc。
    let at = |preset, keys: &str| -> usize {
        let mut ed = typed("abcde\nzzz\n");
        ed.set_key_preset(preset);
        for c in keys.chars() {
            let _ = match c {
                '^' => ed.on_key(Key::Esc),
                c => ed.on_key(Key::Char(c)),
            };
        }
        // 1 起算的「字」，與狀態欄同一個數。
        ed.caret() - ed.current_buffer().rope().line_to_char(0) + 1
    };
    use yumete_cjk::KeyPreset::{Helix, Vim};
    // 行末（`gl` 落在最後一個字上，兩家都是這個答案）。
    assert_eq!(at(Helix, "gl"), 5, "helix：`gl`");
    assert_eq!(at(Helix, "gla^"), 5, "helix：`a` 記了 restore_cursor");
    assert_eq!(at(Helix, "glA^"), 6, "helix：`A` 不記，停在行尾那一格");
    assert_eq!(at(Helix, "gli^"), 5, "helix：`i` 不退");
    // vim 鍵位下行首行末是 `0`/`$`，`gh`/`gl` 按不出來。
    assert_eq!(at(Vim, "$a^"), 5, "vim：無條件退一格");
    assert_eq!(at(Vim, "$A^"), 5, "vim：`A` 也退");
    assert_eq!(at(Vim, "$i^"), 4, "vim：`i` 也退");
    // 行中：`a` 在兩套鍵位下都不許偏右一格。
    assert_eq!(at(Helix, "ghll"), 3, "站在 `c` 上");
    assert_eq!(at(Helix, "ghlla^"), 3, "helix：回到 `c`");
    assert_eq!(at(Vim, "0lla^"), 3, "vim：回到 `c`");
    assert_eq!(at(Vim, "0lli^"), 2, "vim：退到 `b`");
    // 列 1 上退不動。
    assert_eq!(at(Vim, "0i^"), 1, "vim：行首不動");
    assert_eq!(at(Helix, "gha^"), 1, "helix：行首的 `a` 退回第一個字");
}

/// **行尾一個 `(`，下一行多縮一級**（查過三家之後定的）。
///
/// vim 的 `autoindent` 不縮、`smartindent` 只認 `{`、`cindent` 和 helix 都縮——跟的是
/// helix 那一套：語法樹說差幾級，上一行的真實縮進當基準（helix 的 `Hybrid`）。
#[test]
fn an_open_bracket_indents_the_next_line_one_more_level() {
    let code = |text: &str| {
        let dir = tmp().join(format!("yumete-tsindent-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("a.rs");
        std::fs::write(&file, text).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&file).unwrap();
        ed
    };
    // 塊裏一行，行尾是 `(`，而括號在下面關着——下一行該縮到兩級。
    let mut ed = code("fn f() {\n    go(\n        1,\n    );\n}\n");
    ed.goto_line(2);
    press(&mut ed, "A");
    ed.on_key(Key::Enter);
    let line = ed
        .current_buffer()
        .text()
        .lines()
        .nth(2)
        .unwrap_or_default()
        .to_string();
    assert_eq!(line, "        ", "八格：塊一級 ＋ 括號一級");

    // 行尾不是括號：照抄上一行（autoindent）。
    let mut ed = code("fn f() {\n    let x = 1;\n}\n");
    ed.goto_line(2);
    press(&mut ed, "A");
    ed.on_key(Key::Enter);
    let line = ed
        .current_buffer()
        .text()
        .lines()
        .nth(2)
        .unwrap_or_default()
        .to_string();
    assert_eq!(line, "    ", "四格：和上一行齊");

    // Warning: **半截的源碼問不出東西，就照抄上一行**——不是答錯，是答不出來。
    // `fn f() {` 自己一份檔，tree-sitter 給的是 `(source_file (ERROR …))`。
    let mut ed = code("fn f() {\n");
    ed.goto_line(1);
    press(&mut ed, "A");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "fn f() {\n\n", "答不出來就不動");

    let _ = std::fs::remove_dir_all(tmp().join(format!("yumete-tsindent-{}", std::process::id())));
}

/// **Enter between a pair opens it onto three lines, and `o` takes the
/// levels the syntax tree opens**, as helix does (measured with
/// `scripts/oracle/hx_keys.py`). The closer does not ride down stuck to the
/// caret (`{\n    x}`), and `o` after `fn f() {` does not start at column 0.
#[test]
fn enter_between_a_pair_and_o_after_an_opener_indent_as_helix_does() {
    let dir = tmp().join(format!("yumete-pairopen-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let code = |name: &str, text: &str| {
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&file).unwrap();
        ed.set_auto_pairs(AutoPairs::Basic);
        ed
    };
    let enter_in = |ed: &mut Editor, open: &str| {
        ed.goto_line(1);
        press(ed, "A");
        press(ed, open);
        ed.on_key(Key::Enter);
        press(ed, "x");
        ed.on_key(Key::Esc);
        ed.current_buffer().text()
    };
    let mut ed = code("a.rs", "fn f() \n");
    assert_eq!(enter_in(&mut ed, "{"), "fn f() {\n    x\n}\n");
    let mut ed = code("b.rs", "    if a \n");
    assert_eq!(
        enter_in(&mut ed, "{"),
        "    if a {\n        x\n    }\n",
        "the closer keeps the opener's indent"
    );

    // Prose opens the pair too, and takes no indent (the prose rule).
    let mut ed = typed("see \n");
    ed.set_auto_pairs(AutoPairs::Basic);
    assert_eq!(enter_in(&mut ed, "("), "see (\nx\n)\n");

    // With auto-pairs off nothing was closed for you, so nothing opens; and
    // an unclosed `{` is a tree the indent cannot be read from, so no level
    // either (helix gives the same).
    let mut ed = code("c.rs", "fn f() \n");
    ed.set_auto_pairs(AutoPairs::Off);
    assert_eq!(enter_in(&mut ed, "{"), "fn f() {\nx\n");

    // `o` after an opener goes one level in, as Enter did already.
    let mut ed = code("d.rs", "fn f() {\n}\n");
    ed.goto_line(1);
    press(&mut ed, "ox");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "fn f() {\n    x\n}\n");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **vim's `=` re-indents by the syntax tree**, the levels Enter opens:
/// `gg=G` on this Rust file gives what nvim 0.12 `--clean` gives with its
/// Rust indent script, and `==`, `=ip`, a count and Visual `=` take their
/// lines, one undo step, the cursor on the first line in the column it
/// wanted. Prose has no indent rules, and `=` there changes nothing.
#[test]
fn vims_equals_reindents_code_by_the_syntax_tree() {
    let text = "fn main() {\nlet x = 1;\n        if x {\nfoo(1,\n2);\n}\n}\n";
    let run = |keys: &str| {
        let mut ed = typed(text);
        ed.current_buffer_mut()
            .set_syntax_by_hand(crate::syntax::Syntax::Code(crate::code::Language::Rust));
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        ed.execute("set et sw=4").unwrap();
        ed.execute("goto 1").unwrap();
        feed_vim(&mut ed, keys);
        (ed.current_buffer().text(), vim_at(&ed))
    };
    let all =
        "fn main() {\n    let x = 1;\n    if x {\n        foo(1,\n            2);\n    }\n}\n";
    assert_eq!(run("gg=G"), (all.into(), (1, 1)));
    assert_eq!(run("j=ip"), (all.into(), (1, 1)));
    assert_eq!(
        run("j=="),
        (
            "fn main() {\n    let x = 1;\n        if x {\nfoo(1,\n2);\n}\n}\n".into(),
            (2, 1)
        )
    );
    assert_eq!(
        run("jjjl=="),
        (
            "fn main() {\nlet x = 1;\n        if x {\n        foo(1,\n2);\n}\n}\n".into(),
            (4, 2)
        )
    );
    assert_eq!(
        run("jj3==").0,
        "fn main() {\nlet x = 1;\n    if x {\n        foo(1,\n            2);\n}\n}\n"
    );
    assert_eq!(
        run("jVj=").0,
        "fn main() {\n    let x = 1;\n    if x {\nfoo(1,\n2);\n}\n}\n"
    );
    assert_eq!(run("gg=Gu").0, text, "one step");
    let mut ed = typed_vim("  one\n    two\n");
    feed_vim(&mut ed, "==");
    assert_eq!(ed.current_buffer().text(), "  one\n    two\n");
    assert_eq!(ed.status(), say!("keys.reindent-no-rules"));
}

/// **插入態的 `→` 走得到行末那一格**。
///
/// vim 鍵位的插入態裏，`→` 走得到檔中最後一個字的右邊，不必回普通態用 `A` 或 `a`。
///
/// 普通態停不到換行符上是 vim 自己的規矩（`line_last`），而插入態不是——那一格正是
/// 打字的地方。兩態不共用普通態那個界：共用的話一行的末字就走不過去，多行檔裏 `→`
/// 一步也前進不了。
///
/// 數字照 nvim --clean 量的（`abc`，插入態從第一欄起，按完插一個 `X` 看落點）：
/// 一下 `aXbc`、兩下 `abXc`、三下 `abcX`、四下還是 `abcX`。
#[test]
fn the_right_arrow_reaches_the_end_of_the_line_while_typing() {
    let after = |presses: usize| -> String {
        let mut ed = typed("abc\ndef");
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        ed.execute("goto 1").unwrap();
        ed.on_key(Key::Char('i'));
        for _ in 0..presses {
            ed.on_key(Key::Right);
        }
        ed.on_key(Key::Char('X'));
        ed.current_buffer()
            .text()
            .lines()
            .next()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(after(1), "aXbc");
    assert_eq!(after(2), "abXc");
    // 這一格就是普通態的界到不了的那一格。
    assert_eq!(after(3), "abcX");
    // …而且到了就停住：出廠 `whichwrap` 不含 `]`，不跨到下一行去。
    assert_eq!(after(4), "abcX");
    assert_eq!(after(9), "abcX");

    // 普通態一個字都沒變：那裏的界還是最後一個字。
    let mut ed = typed("abc\ndef");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.execute("goto 1").unwrap();
    for _ in 0..9 {
        ed.on_key(Key::Right);
    }
    ed.on_key(Key::Char('a'));
    ed.on_key(Key::Char('X'));
    assert_eq!(
        ed.current_buffer()
            .text()
            .lines()
            .next()
            .unwrap_or_default(),
        "abcX"
    );
}

/// **`a` 打完 `Esc`，剛寫的那一段連同原來那個字就是選區**（照 helix）。
///
/// helix 的光標本來就是一個寬度 1 的選區，而 `a` 是「在**選區**後面插入」
/// （`book/src/keymap.md`）：頭往前推一格，插入點落在選區裏面，打進去的字自然被
/// 圈進來。它自己的測試釘着這一條：`("#[foo|]#", "abar<esc>", "#[foobar|]#")`。
///
/// Warning: **vim 不是這樣。** 那邊 `a` 打完 `Esc` 只剩一個字的光標，所以這一條
/// 兩套鍵位各走各的。
#[test]
fn append_leaves_what_you_typed_selected_in_helix_but_not_in_vim() {
    let span = |vim: bool| -> (usize, usize) {
        let mut ed = typed("abc");
        ed.set_key_preset(match vim {
            true => yumete_cjk::KeyPreset::Vim,
            false => yumete_cjk::KeyPreset::Helix,
        });
        ed.execute("goto 1").unwrap();
        for key in "la".chars() {
            ed.on_key(Key::Char(key));
        }
        for key in "XY".chars() {
            ed.on_key(Key::Char(key));
        }
        ed.on_key(Key::Esc);
        ed.selection()
    };
    // `abXYc`：錨點在 `b`（下標 1），選區到 `Y`（下標 3）為止，交出來的末端是排他的。
    assert_eq!(span(false), (1, 4), "helix：b X Y 都在選區裏");
    // vim：只剩一個字的光標，停在剛打的最後一個字上。
    assert_eq!(span(true), (3, 4), "vim：一個字的光標");
}

/// **vim's Insert `C-u` and `C-w` stop where the Insert began**, each
/// measured in nvim.
#[test]
fn vim_insert_takes_back_what_it_typed_first() {
    let run = |keys: &str, ctrl: char, after: &str| {
        let mut ed = typed_vim("foo bar baz\n");
        press(&mut ed, keys);
        ed.on_key(Key::Ctrl(ctrl));
        press(&mut ed, after);
        ed.on_key(Key::Esc);
        ed.current_buffer().rope().to_string()
    };
    assert_eq!(run("Afoo bar", 'u', ""), "foo bar baz\n");
    assert_eq!(run("wiab", 'u', ""), "foo bar baz\n");
    assert_eq!(run("Afoo", 'w', "X"), "foo bar bazX\n");
    assert_eq!(run("A  ", 'w', "X"), "foo bar bazX\n");
}

/// **vim's `gi` inserts where the last Insert stopped** (nvim).
#[test]
fn vim_gi_resumes_the_last_insert() {
    let mut ed = typed_vim("foo bar\nbaz\n");
    press(&mut ed, "wiX");
    ed.on_key(Key::Esc);
    press(&mut ed, "jgiY");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().rope().to_string(), "foo XYbar\nbaz\n");
}

/// **vim's `a` on an empty line types on that line** (nvim).
#[test]
fn vim_append_on_an_empty_line_stays_on_it() {
    let mut ed = typed_vim("\nfoo\n");
    press(&mut ed, "aZ");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().rope().to_string(), "Z\nfoo\n");
}

/// **helix's Insert `A-d` takes to the end of the word** (measured): the
/// spaces after it stay.
#[test]
fn insert_alt_d_takes_to_the_end_of_the_word() {
    let mut ed = typed("foo   bar\n");
    press(&mut ed, "ggi");
    ed.on_key(Key::Alt('d'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().rope().to_string(), "   bar\n");
    let mut ed = typed("foo   bar\n");
    press(&mut ed, "gglllli");
    ed.on_key(Key::Alt('d'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().rope().to_string(), "foo \n");
}

/// **Visual `>`/`<`: the cursor keeps its own column on the first line, and
/// `.` repeats the indent** (nvim with `set sw=4 et`).
#[test]
fn vim_visual_indent_keeps_the_column_and_repeats() {
    let mut ed = typed_vim("  ab cd\n  ef gh\nx\n");
    press(&mut ed, "lllVj<iZ");
    assert_eq!(ed.current_buffer().rope().to_string(), "ab Zcd\nef gh\nx\n");
    let mut ed = typed_vim("a\nb\nc\nd\n");
    press(&mut ed, "V>.jiZ");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "        a\nZb\nc\nd\n"
    );
}

/// **vim's `3.` replaces the change's count** (nvim: `rXj3.` writes three,
/// and a bare `.` after it writes three again).
#[test]
fn vim_counted_dot_replaces_the_count() {
    let mut ed = typed_vim("abcdef\nabcdef\nabcdef\n");
    press(&mut ed, "rXj3.j.");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "Xbcdef\nXXXdef\nabXXXf\n"
    );
    let mut ed = typed_vim("1\n2\n3\n4\n5\n6\n");
    press(&mut ed, "2dd3.");
    assert_eq!(ed.current_buffer().rope().to_string(), "6\n");
}

/// **vim's `2R` writes what was typed twice, over the text** (nvim:
/// `2RXY<Esc>` on `abcdef` gives `XYXYef`).
#[test]
fn vim_replace_mode_takes_a_count() {
    let mut ed = typed_vim("abcdef\n");
    press(&mut ed, "2RXY");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().rope().to_string(), "XYXYef\n");
    press(&mut ed, "iZ");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "XYXZYef\n",
        "the cursor on the last one written"
    );
}

/// **`>` leaves a line with nothing on it alone**: vim skips an empty line,
/// helix a blank one too.
#[test]
fn indenting_skips_empty_lines() {
    let mut ed = typed_vim("a\n\n  \nb\n");
    press(&mut ed, "gg>3j");
    assert_eq!(
        ed.current_buffer().text(),
        "    a\n\n      \n    b\n",
        "vim: only the empty line is skipped"
    );
    let mut ed = typed("a\n\n  \nb\n");
    press(&mut ed, "%>");
    assert_eq!(
        ed.current_buffer().text(),
        "    a\n\n  \n    b\n",
        "helix: blank lines too"
    );
}

/// **vim's Enter in code drops the blanks after the caret** (autoindent,
/// measured in nvim): in a line's indent it moves the line down with only
/// the indent before the caret, and after `cw` no blank is left in front of
/// what went down. Markdown does as code; plain text keeps them, having no
/// autoindent.
#[test]
fn vims_enter_in_code_drops_the_blanks_after_the_caret() {
    let code = "fn main() {\n    let a = b + c;\n}\n";
    let vim = |keys: &str| {
        let mut ed = typed(code);
        ed.execute(":syntax rust").unwrap();
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        keyed(&mut ed, keys);
        ed.on_key(Key::Esc);
        (ed.current_buffer().text(), vim_at(&ed))
    };
    let want = |text: &str, at| (text.to_string(), at);
    assert_eq!(
        vim("j0i⏎"),
        want("fn main() {\n\nlet a = b + c;\n}\n", (3, 1))
    );
    assert_eq!(
        vim("j02li⏎"),
        want("fn main() {\n  \n  let a = b + c;\n}\n", (3, 2))
    );
    assert_eq!(
        vim("jwwcwx⏎"),
        want("fn main() {\n    let x\n    = b + c;\n}\n", (3, 4))
    );
    assert_eq!(
        vim("jwwcw⏎"),
        want("fn main() {\n    let \n    = b + c;\n}\n", (3, 4))
    );
    let mut ed = typed_vim("a\n    b c\n");
    keyed(&mut ed, "jwcwx⏎⎋");
    assert_eq!(ed.current_buffer().text(), "a\n    x\n    c\n");
    let mut ed = typed_vim("a\n    b c\n");
    ed.current_buffer_mut()
        .set_syntax_by_hand(crate::syntax::Syntax::Text);
    keyed(&mut ed, "jwcwx⏎⎋");
    assert_eq!(
        ed.current_buffer().text(),
        "a\n    x\n c\n",
        "plain text keeps them"
    );
}

/// **vim's `cc`, `S` and linewise `c` keep the first line's indent in code**
/// (autoindent, measured in nvim), and the indent goes again when nothing is
/// typed after it, after `o`, `O` and Enter too. A text file keeps the
/// line's own leading blanks and adds none.
#[test]
fn vims_linewise_change_keeps_the_indent_in_code() {
    let code = "fn main() {\n    let a = 1;\n      \n\n\tb();\n}\n";
    let vim = |keys: &str| {
        let mut ed = typed(code);
        ed.execute(":syntax rust").unwrap();
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        keyed(&mut ed, keys);
        ed.on_key(Key::Esc);
        ed.current_buffer().text()
    };
    assert_eq!(vim("jccq"), "fn main() {\n    q\n      \n\n\tb();\n}\n");
    assert_eq!(vim("jSq"), "fn main() {\n    q\n      \n\n\tb();\n}\n");
    assert_eq!(
        vim("jcjq"),
        "fn main() {\n    q\n\n\tb();\n}\n",
        "the first line's indent"
    );
    assert_eq!(
        vim("jVjcq"),
        "fn main() {\n    q\n\n\tb();\n}\n",
        "Visual V c is cc"
    );
    assert_eq!(
        vim("4jccq"),
        "fn main() {\n    let a = 1;\n      \n\n\tq\n}\n"
    );
    assert_eq!(
        vim("jccq⎋3j."),
        "fn main() {\n    q\n      \n\n\tq\n}\n",
        ". keeps that line's own"
    );
    assert_eq!(
        vim("jcc"),
        "fn main() {\n\n      \n\n\tb();\n}\n",
        "nothing typed: the indent goes"
    );
    assert_eq!(
        vim("jo"),
        "fn main() {\n    let a = 1;\n\n      \n\n\tb();\n}\n",
        "o too"
    );
    assert_eq!(
        vim("jO"),
        "fn main() {\n\n    let a = 1;\n      \n\n\tb();\n}\n",
        "O too"
    );
    assert_eq!(
        vim("jccx«"),
        "fn main() {\n    \n      \n\n\tb();\n}\n",
        "a key typed keeps it"
    );
    assert_eq!(
        vim("2jccq"),
        "fn main() {\n    let a = 1;\n      q\n\n\tb();\n}\n",
        "a line of blanks keeps them"
    );
    assert_eq!(
        vim("2jcjq"),
        "fn main() {\n    let a = 1;\n      q\n\tb();\n}\n"
    );
    assert_eq!(
        vim("2jcc"),
        "fn main() {\n    let a = 1;\n\n\n\tb();\n}\n",
        "and they go if nothing is typed"
    );
    // An empty line changed is not joined to the next.
    assert_eq!(
        vim("3jccq"),
        "fn main() {\n    let a = 1;\n      \nq\n\tb();\n}\n"
    );
    assert_eq!(
        vim("3jVcq"),
        "fn main() {\n    let a = 1;\n      \nq\n\tb();\n}\n"
    );
    assert_eq!(
        vim("3jVd"),
        "fn main() {\n    let a = 1;\n      \n\tb();\n}\n",
        "V on an empty line is that line"
    );
    // Enter on a line of autoindent alone empties it; the next keeps it.
    assert_eq!(
        vim("jA⏎⏎x"),
        "fn main() {\n    let a = 1;\n\n    x\n      \n\n\tb();\n}\n"
    );
    // Prose keeps the line's own blanks, and they go with nothing typed.
    let prose = |text: &str, keys: &str| {
        let mut ed = typed_vim(text);
        keyed(&mut ed, keys);
        ed.on_key(Key::Esc);
        ed.current_buffer().text()
    };
    assert_eq!(prose("a\n    b\n", "jccq"), "a\n    q\n");
    assert_eq!(prose("a\n\t b\n", "jSq"), "a\n\t q\n");
    assert_eq!(prose("a\n  b\n    c\n", "jcjq"), "a\n  q\n");
    assert_eq!(prose("a\n  b\n    c\n", "jVjcq"), "a\n  q\n");
    assert_eq!(prose("a\n    b\n", "jcc"), "a\n\n");
    assert_eq!(prose("a\nb\n", "jccq"), "a\nq\n", "none added");
    assert_eq!(
        prose("a\n    b\n", "jo"),
        "a\n    b\n\n",
        "o still adds none"
    );
}

/// **A file's own indentation sets the indent unit when it is opened**
/// (helix's `auto_detect_indent_style`), under either keymap: `>` and Tab
/// write it, a modeline and a typed setting win over it, a file that shows
/// none keeps the settings, and `:info` says where it came from.
#[test]
fn a_files_own_indentation_sets_the_indent_unit() {
    let dir = std::env::temp_dir().join(format!("yumete-guess-indent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let open = |name: &str, text: &str, keymap: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let mut ed = Editor::new();
        ed.execute(&format!(":keymap {keymap}")).unwrap();
        ed.execute(&format!(":open {}", path.display())).unwrap();
        ed
    };
    let mut ed = open("list.md", "- a\n  - b\n    - c\n- d\n", "vim");
    assert_eq!((ed.indent_width(), ed.tab_spaces()), (2, true));
    press(&mut ed, "G>>");
    assert_eq!(ed.current_buffer().text(), "- a\n  - b\n    - c\n  - d\n");
    let guessed = say!("file.indent-guessed", say!("file.indent-spaces", 2));
    assert!(
        ed.file_report(None, false).contains(&guessed),
        "{}",
        ed.file_report(None, false)
    );
    ed.execute(":indent-width 3").unwrap();
    assert_eq!(
        (ed.indent_width(), ed.tab_spaces()),
        (3, true),
        "a typed setting wins"
    );
    let mut ed = open("tabs.rs", "fn a() {\n\tb();\n}\n", "helix");
    assert_eq!((ed.indent_width(), ed.tab_spaces()), (ed.tab_stop(), false));
    press(&mut ed, "j>");
    assert_eq!(ed.current_buffer().text(), "fn a() {\n\t\tb();\n}\n");
    let ed = open("modeline.py", "if a:\n    b\n# vim: set sw=3:\n", "vim");
    assert_eq!(
        (ed.indent_width(), ed.tab_spaces()),
        (3, true),
        "the modeline wins"
    );
    let ed = open("prose.txt", "one line\n\nanother\n", "vim");
    assert_eq!(
        (ed.indent_width(), ed.tab_spaces()),
        (4, true),
        "the settings"
    );
    assert!(!ed
        .file_report(None, false)
        .contains(&say!("file.indent-guessed", say!("file.indent-spaces", 4))));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **An autoindent nothing was typed after goes when the line is left**
/// (measured in nvim and in hx). Under vim: on Enter, `Esc`, `C-o`, or an
/// arrow to another line, the caret keeping its column. Under helix: on
/// `Esc` when the line break was all the Insert wrote, and Enter after
/// nothing but blanks breaks the line at its start. Blanks typed by hand
/// stay.
/// **helix's Enter after nothing but blanks breaks the line at its start
/// in prose too** (measured in hx on `.md` and `.txt`): the line moves down
/// whole, the caret in its column.
#[test]
fn helixs_enter_in_the_blanks_of_prose_breaks_at_the_line_start() {
    for syntax in [":syntax markdown", ":syntax text"] {
        for (keys, want) in [
            ("lllli", "\n    Qabc\n"),
            ("lli", "\n  Q  abc\n"),
            ("i", "\nQ    abc\n"),
        ] {
            let mut ed = typed("    abc\n");
            ed.execute(syntax).unwrap();
            ed.execute(":keymap helix").unwrap();
            press(&mut ed, "gg");
            press(&mut ed, keys);
            ed.on_key(Key::Enter);
            press(&mut ed, "Q");
            ed.on_key(Key::Esc);
            assert_eq!(ed.current_buffer().text(), want, "{syntax} {keys}");
        }
    }
}

#[test]
fn an_autoindent_left_untyped_goes() {
    let code = "fn main() {\n    let a = 1;\n    b();\n}\n";
    let run = |keymap: &str, text: &str, keys: &str| {
        let mut ed = typed(text);
        ed.execute(":syntax rust").unwrap();
        ed.execute(&format!(":keymap {keymap}")).unwrap();
        press(&mut ed, "gg");
        for c in keys.chars() {
            ed.on_key(match c {
                '⎋' => Key::Esc,
                '⏎' => Key::Enter,
                'ᵒ' => Key::Ctrl('o'),
                '↑' => Key::Up,
                '↓' => Key::Down,
                '←' => Key::Left,
                c => Key::Char(c),
            });
        }
        ed.on_key(Key::Esc);
        ed.current_buffer().text()
    };
    let vim = |keys: &str| run("vim", code, keys);
    assert_eq!(
        vim("jA⏎↓x"),
        "fn main() {\n    let a = 1;\n\n    xb();\n}\n"
    );
    assert_eq!(
        vim("jA⏎↑x"),
        "fn main() {\n    xlet a = 1;\n\n    b();\n}\n"
    );
    assert_eq!(
        vim("jA⏎ᵒ:⎋x"),
        "fn main() {\n    let a = 1;\nx\n    b();\n}\n",
        "C-o"
    );
    assert_eq!(vim("jO↓x"), "fn main() {\n\n    xlet a = 1;\n    b();\n}\n");
    assert_eq!(
        vim("joᵒkx"),
        "fn main() {\n    xlet a = 1;\n\n    b();\n}\n",
        "C-o keeps the column"
    );
    assert_eq!(
        vim("joᵒjx"),
        "fn main() {\n    let a = 1;\n\n    xb();\n}\n",
        "C-o keeps the column"
    );
    assert_eq!(
        vim("jo⎋kx"),
        "fn main() {\n    et a = 1;\n\n    b();\n}\n",
        "Esc keeps the column"
    );
    assert_eq!(
        vim("jA⏎←"),
        "fn main() {\n    let a = 1;\n    \n    b();\n}\n",
        "still on the line"
    );
    assert_eq!(
        vim("3jA⏎  ↑"),
        "fn main() {\n    let a = 1;\n    b();\n}\n  \n",
        "typed by hand"
    );
    let helix = |keys: &str| run("helix", code, keys);
    assert_eq!(helix("jA⏎"), "fn main() {\n    let a = 1;\n\n    b();\n}\n");
    assert_eq!(
        helix("jA;⏎"),
        "fn main() {\n    let a = 1;;\n    \n    b();\n}\n",
        "not all the Insert wrote"
    );
    assert_eq!(
        helix("jA⏎⏎"),
        "fn main() {\n    let a = 1;\n\n    \n    b();\n}\n"
    );
    assert_eq!(helix("jo"), "fn main() {\n    let a = 1;\n\n    b();\n}\n");
    assert_eq!(helix("jO"), "fn main() {\n\n    let a = 1;\n    b();\n}\n");
    assert_eq!(
        run("helix", "    a\n", "O"),
        "    \n    a\n",
        "helix's `O` on the first line"
    );
    assert_eq!(
        helix("jA⏎↓q"),
        "fn main() {\n    let a = 1;\n    \n    qb();\n}\n",
        "an arrow keeps it"
    );
    assert_eq!(
        helix("jlli⏎"),
        "fn main() {\n\n    let a = 1;\n    b();\n}\n",
        "Enter in the blanks"
    );
}

/// **vim's `>`/`<` and Insert Tab with `ts=4 sw=6 noet`** (nvim): `>>`
/// writes the indent afresh as a TAB and two spaces; Tab in the indent goes
/// to the next multiple of `sw` the same way ('smarttab'), Backspace there
/// back to the last; Tab after text is a TAB.
#[test]
fn vims_shift_and_tab_write_tabs_when_tab_types_tabs() {
    let vim = |text: &str, keys: &str| {
        let mut ed = typed(text);
        ed.execute(":syntax rust").unwrap();
        ed.execute(":keymap vim").unwrap();
        ed.set_tab_stop(4);
        ed.set_indent_width(6);
        ed.set_tab_spaces(false);
        press(&mut ed, "gg");
        keyed(&mut ed, keys);
        ed.current_buffer().text()
    };
    assert_eq!(vim("x\n", ">>"), "\t  x\n");
    assert_eq!(vim("x\n", ">>>>"), "\t\t\tx\n");
    assert_eq!(vim("    y\n", ">>"), "\t\t  y\n");
    assert_eq!(vim("\tz\n", "<<"), "z\n");
    assert_eq!(vim("\t\t\tz\n", "<<"), "\t  z\n");
    assert_eq!(vim("ab\n", "I»q⎋"), "\t  qab\n", "in the indent: to sw");
    assert_eq!(vim("    y\n", "I»q⎋"), "\t  qy\n");
    assert_eq!(vim("ab\n", "A»q⎋"), "ab\tq\n", "after text: a TAB");
    assert_eq!(
        vim("ab\n", "I»»«q⎋"),
        "\t  qab\n",
        "Backspace in the indent: back to sw"
    );
    // With Tab typing spaces, a line indented with TABs keeps them, a TAB a
    // level, under either keymap and for Insert `C-t`/`C-d` too: what `o`
    // carries down on that line.
    for keymap in ["vim", "helix"] {
        let shifted = |text: &str, keys: &str| {
            let mut ed = typed(text);
            ed.execute(&format!(":keymap {keymap}")).unwrap();
            ed.set_tab_stop(8);
            ed.set_indent_width(4);
            press(&mut ed, "gg");
            keyed(&mut ed, keys);
            ed.current_buffer().text()
        };
        let (right, left) = if keymap == "vim" {
            (">>", "<<")
        } else {
            (">", "<")
        };
        assert_eq!(
            shifted("\t\treturn y\n", right),
            "\t\t\treturn y\n",
            "{keymap}"
        );
        assert_eq!(shifted("\t\treturn y\n", left), "\treturn y\n", "{keymap}");
        assert_eq!(
            shifted("    y\n", right),
            "        y\n",
            "{keymap}: spaces stay spaces"
        );
    }
    let mut ed = typed("\tz\n");
    ed.execute(":keymap vim").unwrap();
    ed.set_tab_stop(8);
    press(&mut ed, "ggA");
    ed.on_key(Key::Ctrl('t'));
    assert_eq!(ed.current_buffer().text(), "\t\tz\n", "C-t");
    ed.on_key(Key::Ctrl('d'));
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(ed.current_buffer().text(), "z\n", "C-d");
    // Helix's `>` is as it was.
    let mut ed = typed("x\n");
    ed.set_tab_stop(4);
    ed.set_indent_width(6);
    ed.set_tab_spaces(false);
    press(&mut ed, ">");
    assert_eq!(ed.current_buffer().text(), "      x\n", "helix untouched");
}

/// **vim's `.` repeats a Visual operator on as much text from the cursor**
/// (`:h visual-repeat`): as many characters, as many lines, to the line's
/// end after `$`, and on several lines up to the same column on the last.
#[test]
fn dot_repeats_a_visual_operator_on_as_much_text() {
    let mut ed = typed_vim("abcdefgh\n");
    press(&mut ed, "vld.");
    assert_eq!(
        ed.current_buffer().text(),
        "efgh\n",
        "`vld.` takes two characters twice"
    );
    let mut ed = typed_vim("a\nb\nc\nd\ne\n");
    press(&mut ed, "Vjd.");
    assert_eq!(
        ed.current_buffer().text(),
        "e\n",
        "`Vjd.` takes two lines twice"
    );
    let mut ed = typed_vim("one two\nthree four\nfive\n");
    press(&mut ed, "v$d.");
    assert_eq!(
        ed.current_buffer().text(),
        "five\n",
        "`v$d.` takes each line with its break"
    );
    let mut ed = typed_vim("ABCD\n");
    press(&mut ed, "vlull.");
    assert_eq!(
        ed.current_buffer().text(),
        "abcd\n",
        "Visual `u` changes case, and `.` does it again"
    );
    let mut ed = typed_vim("abcdef\n");
    press(&mut ed, "vlcX");
    ed.on_key(Key::Esc);
    press(&mut ed, "l.");
    assert_eq!(
        ed.current_buffer().text(),
        "XXef\n",
        "`c` and what was typed"
    );
    let mut ed = typed_vim("abcdef\nabcdef\nabcdef\n");
    press(&mut ed, "lvjld.");
    assert_eq!(
        ed.current_buffer().text(),
        "adef\n",
        "two lines, up to the same column on the last"
    );
}

/// **A new draft carries a `- ` list on** before it is known to be
/// Markdown; a buffer set to plain text does not.
#[test]
fn a_new_draft_carries_a_list_on() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    press(&mut ed, "- a");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "- a\n- ");
    let mut ed = Editor::new();
    ed.execute(":syntax text").unwrap();
    ed.on_key(Key::Char('i'));
    press(&mut ed, "- a");
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.current_buffer().text(),
        "- a\n",
        "plain text chosen keeps its dash"
    );
}

/// **vim's Tab in the indent with `noet`** (nvim's `smarttab`, measured):
/// to the next multiple of `sw`, a TAB when that is a whole tab stop and
/// spaces when it is less.
#[test]
fn tab_in_the_indent_with_noet_goes_as_in_vim() {
    for (opts, end) in [
        ("noet ts=8 sw=4", "abc\n    x\n"),
        ("noet ts=8 sw=8", "abc\n\tx\n"),
        ("noet ts=4 sw=4", "abc\n\tx\n"),
    ] {
        let mut ed = typed_vim("abc\n");
        ed.execute(&format!(":set {opts}")).unwrap();
        ed.on_key(Key::Char('o'));
        ed.on_key(Key::Tab);
        ed.on_key(Key::Char('x'));
        ed.on_key(Key::Esc);
        assert_eq!(ed.current_buffer().text(), end, "{opts}");
    }
}

/// **`o` in a Python block keeps the block's indent**: one level more after
/// a header, the same in the middle and at the end, and another level under
/// a nested `if`.
#[test]
fn o_in_a_python_block_keeps_its_indent() {
    let source = "def f():\n    x = 1\n    if x:\n        y = 2\n    z = 3\n";
    for (keys, line, indent) in [
        ("o", 1, 4),
        ("jo", 2, 4),
        ("jjo", 3, 8),
        ("jjjo", 4, 8),
        ("jjjjo", 5, 4),
    ] {
        let mut ed = typed_vim(source);
        ed.execute(":syntax python").unwrap();
        press(&mut ed, keys);
        press(&mut ed, "w");
        ed.on_key(Key::Esc);
        let text = ed.current_buffer().text();
        let got = text.lines().nth(line).unwrap_or_default();
        assert_eq!(got, format!("{}w", " ".repeat(indent)), "{keys}: {text:?}");
    }
    // A bracket closed on the line opens nothing.
    let mut ed = typed_vim("def f():\n    print(x)\n    y = 1\n");
    ed.execute(":syntax python").unwrap();
    press(&mut ed, "jow");
    ed.on_key(Key::Esc);
    let text = ed.current_buffer().text();
    assert_eq!(text.lines().nth(2).unwrap_or_default(), "    w", "{text:?}");
}

/// **`C-w` and `C-u` leave the closer an opener they take had written**,
/// as helix 25.07.1 does (measured): only Backspace inside an empty pair
/// takes both halves. `delete_word_backward` and `kill_to_line_start` know
/// nothing of pairs there.
#[test]
fn control_w_and_u_leave_an_auto_paired_closer_as_helix_does() {
    for (keys, want) in [
        (
            vec![
                Key::Char('A'),
                Key::Char(' '),
                Key::Char('('),
                Key::Ctrl('w'),
            ],
            "Some text here )\n",
        ),
        (
            "A say \""
                .chars()
                .map(Key::Char)
                .chain([Key::Ctrl('w')])
                .collect(),
            "Some text here say \"\n",
        ),
        (
            vec![Key::Char('A'), Key::Char('('), Key::Ctrl('w')],
            "Some text here)\n",
        ),
        (
            vec![
                Key::Char('A'),
                Key::Char(' '),
                Key::Char('('),
                Key::Ctrl('u'),
            ],
            ")\n",
        ),
        (
            vec![
                Key::Char('A'),
                Key::Char(' '),
                Key::Char('('),
                Key::Backspace,
            ],
            "Some text here \n",
        ),
    ] {
        let mut ed = typed("Some text here\n");
        for key in &keys {
            ed.on_key(*key);
        }
        ed.on_key(Key::Esc);
        assert_eq!(ed.current_buffer().text(), want, "{keys:?}");
    }
}

/// **vim's Insert `C-t` and `C-d` shift the line by one indent width,
/// rounded to a multiple of it** (`:h i_CTRL-T`), every row measured in
/// nvim 0.12 `--clean` with `sw=4 et`: the cursor stays on its text, and
/// inside the indent it keeps its distance from the first non-blank.
#[test]
fn vims_insert_control_t_and_d_shift_the_line_as_nvim_does() {
    let text = "alpha beta\n  two sp\n      six\n\nlast\n";
    for (keys, want, at) in [
        (
            "wiᵗX",
            "    alpha Xbeta\n  two sp\n      six\n\nlast\n",
            (1, 11),
        ),
        (
            "iᵗX",
            "    Xalpha beta\n  two sp\n      six\n\nlast\n",
            (1, 5),
        ),
        (
            "AᵗX",
            "    alpha betaX\n  two sp\n      six\n\nlast\n",
            (1, 15),
        ),
        (
            "jiᵗX",
            "alpha beta\n  X  two sp\n      six\n\nlast\n",
            (2, 3),
        ),
        (
            "jAᵗᵗX",
            "alpha beta\n        two spX\n      six\n\nlast\n",
            (2, 15),
        ),
        (
            "jjiᵗX",
            "alpha beta\n  two sp\n  X      six\n\nlast\n",
            (3, 3),
        ),
        (
            "jjlliᵗX",
            "alpha beta\n  two sp\n    X    six\n\nlast\n",
            (3, 5),
        ),
        (
            "jjaᵗX",
            "alpha beta\n  two sp\n   X     six\n\nlast\n",
            (3, 4),
        ),
        (
            "jjjiᵗX",
            "alpha beta\n  two sp\n      six\n    X\nlast\n",
            (4, 5),
        ),
        ("jjwiᵈX", "alpha beta\n  two sp\n    Xsix\n\nlast\n", (3, 5)),
        ("jjiᵈX", "alpha beta\n  two sp\nX    six\n\nlast\n", (3, 1)),
        (
            "jjlllliᵈX",
            "alpha beta\n  two sp\n  X  six\n\nlast\n",
            (3, 3),
        ),
        ("jjAᵈᵈX", "alpha beta\n  two sp\nsixX\n\nlast\n", (3, 4)),
        ("jwiᵗᵈX", "alpha beta\nXtwo sp\n      six\n\nlast\n", (2, 1)),
        (
            "wiᵗᵗᵈX",
            "    alpha Xbeta\n  two sp\n      six\n\nlast\n",
            (1, 11),
        ),
        (
            "wiᵗX⎋j.",
            "    alpha Xbeta\n    two sXp\n      six\n\nlast\n",
            (2, 10),
        ),
    ] {
        let mut ed = typed_vim(text);
        ed.current_buffer_mut()
            .set_syntax_by_hand(crate::syntax::Syntax::Text);
        feed_vim(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert_eq!(ed.current_buffer().text(), want, "nvim: {keys}");
        // nvim's cursor is read after the `Esc` that leaves Insert.
        assert_eq!(vim_at(&ed), at, "nvim: {keys}");
    }
}

/// **vim's Insert `C-v` reads a character's code** (`:h i_CTRL-V_digit`),
/// every row measured in nvim 0.12 `--clean`: three decimal digits at most
/// and 255 at most, `x` two hex digits, `o` three octal, `u` four hex, `U`
/// eight; a key that is not a digit ends the code early and is typed, and
/// a base letter is taken wherever it comes. Enter is a carriage return.
#[test]
fn vims_insert_control_v_reads_codes_as_nvim_does() {
    for (keys, want) in [
        ("aᵛ065", "aAb\n"),
        ("aᵛ65x", "aAb\n"),
        ("aᵛ6x1", "aab\n"),
        ("aᵛ0651", "aA1b\n"),
        ("aᵛu4e2d", "a中b\n"),
        ("aᵛu4e2dz", "a中zb\n"),
        ("aᵛu41z", "aAzb\n"),
        ("aᵛU0001F600", "a😀b\n"),
        ("aᵛU4e2dq", "a中qb\n"),
        ("aᵛx41", "aAb\n"),
        ("aᵛx4g", "a\u{4}gb\n"),
        ("aᵛo101", "aAb\n"),
        ("aᵛo1011", "aA1b\n"),
        ("aᵛX41", "aAb\n"),
        ("aᵛO101", "aAb\n"),
        ("aᵛ256", "aÿb\n"),
        ("aᵛo777", "aÿb\n"),
        ("aᵛuz", "azb\n"),
        ("aᵛxg", "agb\n"),
        ("aᵛ000", "a\0b\n"),
        ("aᵛ6 ", "a\u{6} b\n"),
        ("aᵛ12⏎", "a\u{c}\nb\n"),
        ("aᵛo18", "a\u{1}8b\n"),
        ("aᵛ⏎", "a\rb\n"),
        ("aᵛ⎋", "a\u{1b}b\n"),
        ("aᵛᵛ", "a\u{16}b\n"),
        ("aᵛ(", "a(b\n"),
        ("aᵛ065⎋.", "aAAb\n"),
        ("aᵛu4e2d⎋j.", "a中中b\n"),
        ("qaaᵛu4e2d⎋q@a", "a中中b\n"),
    ] {
        let mut ed = typed_vim("ab\n");
        feed_vim(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert_eq!(ed.current_buffer().text(), want, "nvim: {keys}");
    }
    // A paste over lines with digits and base letters in it plays back as
    // it went in, from a macro and from `.`.
    let mut ed = typed_vim("ab\n");
    press(&mut ed, "qaA");
    ed.paste_text("1x\n(o2");
    ed.on_key(Key::Esc);
    press(&mut ed, "q");
    assert_eq!(ed.current_buffer().text(), "ab1x\n(o2\n");
    press(&mut ed, "@a");
    assert_eq!(ed.current_buffer().text(), "ab1x\n(o21x\n(o2\n");
    press(&mut ed, ".");
    assert_eq!(ed.current_buffer().text(), "ab1x\n(o21x\n(o21x\n(o2\n");
}

/// **helix's `>` puts one indent unit before the line and keeps what was
/// there** (`indent`, helix 25.07.1): a TAB before a line indented with
/// TABs or with spaces and a TAB, spaces before one indented with spaces;
/// `<` on a line indented with TABs takes one off.
#[test]
fn helix_shift_puts_one_indent_unit_before_the_line() {
    let shifted = |text: &str, keys: &str| {
        let mut ed = typed(text);
        ed.set_tab_stop(8);
        ed.set_indent_width(4);
        ed.set_tab_spaces(true);
        press(&mut ed, "gg");
        keyed(&mut ed, keys);
        ed.current_buffer().text()
    };
    assert_eq!(shifted("  \t玄黄\n", ">"), "\t  \t玄黄\n");
    assert_eq!(shifted("\t  天地\n", ">"), "\t\t  天地\n");
    assert_eq!(shifted("\t\t宇宙\n", ">"), "\t\t\t宇宙\n");
    assert_eq!(shifted("  洪荒\n", ">"), "      洪荒\n");
    assert_eq!(shifted("\t\t宇宙\n", "<"), "\t宇宙\n");
}

/// **An empty line opened after a last line with no break is kept** (as
/// nvim keeps it): `o` or `A` Enter, then Esc with nothing typed, leaves an
/// empty last line, which a file with no final break could not hold. Left
/// by an arrow first, it stays as well.
#[test]
fn an_empty_line_opened_after_an_unterminated_last_line_is_kept() {
    for (keys, want, at) in [
        ("jo⎋", "sea\nsky\n\n", (3, 1)),
        ("jA⏎⎋", "sea\nsky\n\n", (3, 1)),
        ("jo⏎⎋", "sea\nsky\n\n\n", (4, 1)),
        ("jox⎋", "sea\nsky\nx", (3, 1)),
        ("jo⎋u", "sea\nsky", (2, 1)),
        ("jo↑x⎋", "sea\nxsky\n\n", (2, 1)),
        ("jo↑⎋", "sea\nsky\n\n", (2, 1)),
        ("jox⏎↑⎋", "sea\nsky\nx\n\n", (3, 1)),
        ("jo↑↓⎋", "sea\nsky\n\n", (3, 1)),
    ] {
        let mut ed = typed_vim("sea\nsky");
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **Insert's `C-o` sees a line opened past an unterminated end** (measured
/// in nvim): `k` from it lands on the last line of the file, not the one
/// above; back in Insert, text typed on it still ends the file without a
/// break, and `Esc` with nothing typed keeps it as before.
#[test]
fn insert_ctrl_o_sees_a_line_opened_after_an_unterminated_last_line() {
    for (keys, want, at) in [
        ("joᵒkx⎋", "sea\nxsky\n\n", (2, 1)),
        ("joᵒk⎋", "sea\nsky\n\n", (2, 1)),
        ("joᵒj⎋", "sea\nsky\n\n", (3, 1)),
        ("joᵒ0x⎋", "sea\nsky\nx", (3, 1)),
        ("joᵒ0⎋", "sea\nsky\n\n", (3, 1)),
        ("joᵒk⎋u", "sea\nsky", (2, 1)),
    ] {
        let mut ed = typed_vim("sea\nsky");
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **vim's Enter in Replace mode replaces nothing** (`:h Replace`, measured
/// in nvim): it splits the line as Insert's Enter does, and Backspace takes
/// back the indent, then the break, with the blanks it took down put back.
/// Before where the Replace began, Backspace only moves back.
#[test]
fn vims_enter_in_replace_mode_splits_the_line_and_backspace_joins_it() {
    let text = "fn main() {\n    let x = a +   b;\n}\n";
    let run = |keys: &str, backs: usize, then: &str| {
        let mut ed = typed_vim(text);
        ed.execute(":syntax rust").unwrap();
        feed_vim(&mut ed, keys);
        for _ in 0..backs {
            ed.on_key(Key::Backspace);
        }
        feed_vim(&mut ed, &format!("{then}⎋"));
        ed.current_buffer().text()
    };
    assert_eq!(
        run("jwR⏎", 0, ""),
        "fn main() {\n    \n    let x = a +   b;\n}\n"
    );
    assert_eq!(
        run("jwR⏎", 1, ""),
        "fn main() {\n    \nlet x = a +   b;\n}\n"
    );
    assert_eq!(run("jwR⏎", 2, ""), text);
    assert_eq!(
        run("jf+lR⏎", 0, ""),
        "fn main() {\n    let x = a +\n    b;\n}\n"
    );
    assert_eq!(run("jf+lR⏎", 2, ""), text);
    assert_eq!(run("jjR", 2, "x"), "fn main() {\n    let x = a +   bx\n}\n");
}

/// **Backspace after Replace mode's Enter under a TAB indent takes the
/// indent back, then the break** (measured in nvim with `ai sw=4 sts=4`,
/// the indent this keymap keeps): the TAB carried down goes back to four
/// spaces, then to none, and the next Backspace joins the line as it was.
#[test]
fn replace_mode_backspace_under_a_tab_indent_joins_the_line_back() {
    let text = "void f() {\n\tputs(s);\n}\n";
    let run = |backs: usize| {
        let mut ed = typed_vim(text);
        ed.execute(":syntax c").unwrap();
        feed_vim(&mut ed, "jwR⏎");
        for _ in 0..backs {
            ed.on_key(Key::Backspace);
        }
        feed_vim(&mut ed, "⎋");
        ed.current_buffer().text()
    };
    assert_eq!(run(1), "void f() {\n\t\n    puts(s);\n}\n");
    assert_eq!(run(2), "void f() {\n\t\nputs(s);\n}\n");
    assert_eq!(run(3), text);
}

/// **vim's counted `o` and `O` open every line even with nothing typed**
/// (measured in nvim): `3o` then Esc leaves three empty lines, the cursor
/// on the last; and `3O` writes its copies one below the other, ending on
/// the lowest, a copy of several lines kept whole.
#[test]
fn a_counted_open_line_opens_every_line() {
    let mut ed = typed_vim("top\nend\n");
    feed_vim(&mut ed, "3o⎋");
    assert_eq!(ed.current_buffer().text(), "top\n\n\n\nend\n");
    assert_eq!(vim_at(&ed), (4, 1));
    let mut ed = typed_vim("top\nend\n");
    feed_vim(&mut ed, "j2O⎋");
    assert_eq!(ed.current_buffer().text(), "top\n\n\nend\n");
    assert_eq!(vim_at(&ed), (3, 1));
    let mut ed = typed_vim("top\n");
    feed_vim(&mut ed, "2Ofig⏎leaf⎋");
    assert_eq!(ed.current_buffer().text(), "fig\nleaf\nfig\nleaf\ntop\n");
    assert_eq!(vim_at(&ed), (4, 4));
}

/// **vim's `C-o` in Insert drops the Insert's count** (measured in nvim):
/// `3o` or `3O` then `C-o` opens one line, and `3i` types once.
#[test]
fn ctrl_o_in_insert_drops_the_count() {
    let text = "red fox\nend\n";
    for (keys, want, at) in [
        ("3oᵒx⎋", "red fox\n\nend\n", (2, 1)),
        ("3Oᵒx⎋", "\nred fox\nend\n", (1, 1)),
        ("3oxᵒx⎋", "red fox\n\nend\n", (2, 1)),
        ("3iabᵒhc⎋", "acbred fox\nend\n", (1, 2)),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **vim's Insert `C-o` past a line's end comes back past it** (measured in
/// nvim): when the cursor ends on that line's last character, or the column
/// it wants lies further right, as after `$`.
#[test]
fn vims_insert_ctrl_o_at_the_line_end_comes_back_past_it() {
    let mut ed = typed_vim("ab\n");
    feed_vim(&mut ed, "3oxᵒhy⎋");
    assert_eq!(ed.current_buffer().text(), "ab\nxy\n");
    let mut ed = typed_vim("abc\n");
    feed_vim(&mut ed, "Aᵒ$y⎋");
    assert_eq!(ed.current_buffer().text(), "abcy\n");
    let mut ed = typed_vim("abc\n");
    feed_vim(&mut ed, "izᵒ$y⎋");
    assert_eq!(ed.current_buffer().text(), "zabcy\n");
    let mut ed = typed_vim("ab\n");
    feed_vim(&mut ed, "Aᵒhy⎋");
    assert_eq!(ed.current_buffer().text(), "yab\n");
}

/// **vim's `0`, `^` and `Home` after Insert `C-o` stay in front of a
/// one-character line** (vim's `nv_beginline` forgets that `C-o` was
/// pressed past the end, measured in nvim), under `d` too; `|` does not.
#[test]
fn vims_line_start_after_insert_ctrl_o_stays_in_front() {
    for keys in ["Aᵒ0Q⎋", "Aᵒ^Q⎋"] {
        let mut ed = typed_vim("z\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), "Qz\n", "{keys}");
    }
    let mut ed = typed_vim("z\n");
    feed_vim(&mut ed, "Aᵒ");
    ed.on_key(Key::Home);
    feed_vim(&mut ed, "Q⎋");
    assert_eq!(ed.current_buffer().text(), "Qz\n");
    for keys in ["Aᵒd0Q⎋", "Aᵒd^Q⎋"] {
        let mut ed = typed_vim("red fox jumps\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), "Qs\n", "{keys}");
    }
    let mut ed = typed_vim("z\n");
    feed_vim(&mut ed, "Aᵒ|Q⎋");
    assert_eq!(ed.current_buffer().text(), "zQ\n");
}

/// **vim's Insert `C-o` then `:`, `/` or `?` comes back to Insert when the
/// line ends** (measured in nvim), by Enter or by `Esc`, and after the
/// question the line asked.
#[test]
fn vims_insert_ctrl_o_comes_back_after_a_command_line() {
    let text = "abc\nfoo\n";
    for (keys, want) in [
        ("iᵒ:⎋Q⎋", "Qabc\nfoo\n"),
        ("iᵒ:2⏎Q⎋", "abc\nQfoo\n"),
        ("iᵒ/foo⏎Q⎋", "abc\nQfoo\n"),
        ("iᵒ/foo⎋Q⎋", "Qabc\nfoo\n"),
        ("jiᵒ?abc⏎Q⎋", "Qabc\nfoo\n"),
        ("jiᵒ?abc⎋Q⎋", "abc\nQfoo\n"),
        ("Aᵒ:⎋Q⎋", "abcQ\nfoo\n"),
        ("Aᵒ/o⏎Q⎋", "abc\nfQoo\n"),
        ("iᵒ:s/b/X/c⏎yQ⎋", "QaXc\nfoo\n"),
        ("Aᵒ:normal x⏎Q⎋", "abQ\nfoo\n"),
        ("iᵒ:normal ix⏎Q⎋", "Qxabc\nfoo\n"),
        ("iᵒ:2normal x⏎Q⎋", "abc\nQoo\n"),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
        assert_eq!(ed.mode, Mode::Normal, "{keys}");
    }
}

/// **vim's Insert `C-o` pressed past a line's end wants the column past
/// it** (vim's `curswant`, measured in nvim): a line moved to that is
/// longer gets the typing in that column, not one before it.
#[test]
fn vims_insert_ctrl_o_past_the_end_keeps_the_column() {
    let mut ed = typed_vim("pen\npencil\n");
    feed_vim(&mut ed, "Aᵒjq⎋");
    assert_eq!(ed.current_buffer().text(), "pen\npenqcil\n");
    for keys in ["jAᵒkq⎋", "jAᵒggq⎋", "jAᵒ2kq⎋"] {
        let mut ed = typed_vim("pencil\npen\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), "penqcil\npen\n", "{keys}");
    }
    let mut ed = typed_vim("pen\npencil\n");
    feed_vim(&mut ed, "Aᵒddq⎋");
    assert_eq!(ed.current_buffer().text(), "penqcil\n");
    // The column wanted from the longer line above is kept past a
    // shorter one.
    let mut ed = typed_vim("pencils\nab\npencil\n");
    feed_vim(&mut ed, "Aᵒjᵒjq⎋");
    assert_eq!(ed.current_buffer().text(), "pencils\nab\npencilq\n");
}

/// **vim's `d0`, `d^`, `y0` and `y^` after Insert `C-o` forget the column
/// wanted** as `0` and `^` do: one that moves nothing still comes back in
/// front of a line's last character.
#[test]
fn vims_insert_ctrl_o_d0_comes_back_in_front() {
    for (text, keys, want) in [
        ("o\n", "Aᵒd0q⎋", "qo\n"),
        ("o\n", "Aᵒy0q⎋", "qo\n"),
        ("\tz\n", "Aᵒd^q⎋", "\tqz\n"),
        ("\tz\n", "Aᵒy^q⎋", "\tqz\n"),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys} on {text:?}");
    }
}

/// **vim's Insert `C-o` comes back to Insert after a command that waits
/// for a character** (measured in nvim): `f`, `t`, `F`, `T` and `r`,
/// answered by a key or by the input method, a find that fails, and a
/// register named before the command.
#[test]
fn vims_insert_ctrl_o_comes_back_after_a_waiting_command() {
    for (keys, want) in [
        ("jIᵒffX⎋", "pen\nloXfty\n"),
        ("jIᵒtfX⎋", "pen\nlXofty\n"),
        ("jAᵒFoX⎋", "pen\nlXofty\n"),
        ("jAᵒToX⎋", "pen\nloXfty\n"),
        ("jIᵒrRX⎋", "pen\nXRofty\n"),
        ("jIᵒFqX⎋", "pen\nXlofty\n"),
        ("jIᵒ2fqX⎋", "pen\nXlofty\n"),
        ("jIᵒ\"ayyX⎋", "pen\nXlofty\n"),
        ("jIᵒ\"_dlX⎋", "pen\nXofty\n"),
    ] {
        let mut ed = typed_vim("pen\nlofty\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
    }
    for (keys, commit, want) in [
        ("jIᵒf", "f", "pen\nloXfty\n"),
        ("jIᵒr", "R", "pen\nXRofty\n"),
    ] {
        let mut ed = typed_vim("pen\nlofty\n");
        feed_vim(&mut ed, keys);
        ed.insert_committed(commit);
        feed_vim(&mut ed, "X⎋");
        assert_eq!(ed.current_buffer().text(), want, "{keys} {commit}");
    }
}

/// **[`loaded`] leaves what [`typed`] leaves**, as far as the tests that use
/// it can see: the text, the caret and selection, the mode, the syntax, the
/// auto-pairs, one undo step, the modified flag and a quiet status line —
/// and the same again after `u`.
#[test]
fn loaded_leaves_what_typed_leaves() {
    let show = |ed: &Editor| {
        format!(
            "{:?} caret {} selection {:?} {:?} {:?} {:?} undo {} modified {} status {:?}",
            ed.current_buffer().rope().to_string(),
            ed.cursor(),
            ed.selection(),
            ed.mode(),
            ed.syntax(),
            ed.auto_pairs(),
            ed.current_buffer().undo_depth(),
            ed.current_buffer().is_modified(),
            ed.status(),
        )
    };
    for text in [
        "",
        "abc",
        "春夏\n秋冬\n",
        "- a\n- b (c\n\n  x  \n",
        "one two three\nfour",
    ] {
        let mut by_key = typed(text);
        let mut at_once = loaded(text);
        assert_eq!(show(&by_key), show(&at_once), "{text:?}");
        by_key.on_key(Key::Char('u'));
        at_once.on_key(Key::Char('u'));
        assert_eq!(show(&by_key), show(&at_once), "{text:?} after u");
    }
}

/// **vim's Insert `C-a`** (`:h i_CTRL-A`), measured in nvim: the text the
/// last Insert typed goes in again, as typed, and becomes part of this
/// Insert's, so `.` and `".` have all of it.
#[test]
fn vims_insert_control_a_types_the_last_insert_again() {
    let vim = |keys: &[Key]| {
        let mut ed = loaded("ab\ncd\n  ef\n");
        ed.execute(":keymap vim").unwrap();
        for &key in keys {
            ed.on_key(key);
        }
        ed.current_buffer().text().to_string()
    };
    let k = |s: &str| -> Vec<Key> {
        s.chars()
            .map(|c| match c {
                '\u{1}' => Key::Ctrl('a'),
                '\u{1b}' => Key::Esc,
                '\n' => Key::Enter,
                c => Key::Char(c),
            })
            .collect()
    };
    assert_eq!(vim(&k("Afoo\u{1b}A\u{1}\u{1b}")), "abfoofoo\ncd\n  ef\n");
    assert_eq!(
        vim(&k("Afoo\u{1b}A\u{1}\u{1b}j.")),
        "abfoofoo\ncdfoo\n  ef\n"
    );
    assert_eq!(
        vim(&k("Afoo\u{1b}jA\u{1}x\u{1b}j.")),
        "abfoo\ncdfoox\n  effoox\n"
    );
    assert_eq!(vim(&k("A\u{1}z\u{1b}")), "abz\ncd\n  ef\n", "nothing yet");
    // A line break goes in as a typed one.
    assert_eq!(
        vim(&k("Ax\ny\u{1b}jjA\u{1}\u{1b}")),
        vim(&k("Ax\ny\u{1b}jjAx\ny\u{1b}"))
    );
    let mut ed = typed_vim("ab\n");
    for key in k("Afoo\u{1b}A\u{1}\u{1b}") {
        ed.on_key(key);
    }
    assert_eq!(ed.register_text(Some('.')), "foo");
}

/// **vim's `gI`** (`:h gI`), measured in nvim: Insert at column 1, before
/// the indent, a count typing the text that many times, and `.` doing it
/// again at column 1.
#[test]
fn vims_g_capital_i_inserts_before_the_indent() {
    let vim = |keys: &str| {
        let mut ed = typed_vim("ab\ncd\n  ef\n");
        press_keys(&mut ed, keys);
        let rope = ed.current_buffer().rope();
        let head = ed.sel.head();
        let line = rope.char_to_line(head);
        (
            ed.current_buffer().text().to_string(),
            (line, head - rope.line_to_char(line)),
        )
    };
    assert_eq!(vim("jjgIx\u{1b}"), ("ab\ncd\nx  ef\n".into(), (2, 0)));
    assert_eq!(vim("jjll3gIx\u{1b}"), ("ab\ncd\nxxx  ef\n".into(), (2, 2)));
    assert_eq!(vim("jjgIx\u{1b}j."), ("ab\ncd\nxx  ef\n".into(), (2, 0)));
    assert_eq!(vim("jjlgI\u{1b}").1, (2, 0));
}
