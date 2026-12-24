//! Typst: how a manuscript is coloured and cut into pieces, its comments and
//! headings.

use super::*;

/// **`:export typst vertical` says Typst cannot set it**, rather than
/// writing a horizontal file as if that were what was asked for.
#[test]
fn a_typst_export_says_what_it_cannot_set() {
    let dir = tmp().join(format!("yumete-typst-says-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let md = dir.join("ch1.md");
    std::fs::write(&md, "# 第一章\n\n那年冬天。\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&md).unwrap();
    ed.execute(":export typst").unwrap();
    assert_eq!(
        ed.status(),
        say!("export.wrote", md.with_extension("typ").display())
    );
    ed.execute(":export! typst vertical hanging").unwrap();
    assert_eq!(
        ed.status(),
        say!(
            "export.wrote-not-for-typst",
            md.with_extension("typ").display(),
            "vertical, hanging"
        )
    );
    ed.execute(":export! html vertical").unwrap();
    assert_eq!(
        ed.status(),
        say!("export.wrote", md.with_extension("html").display())
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_txt_that_is_typst_is_read_as_typst() {
    let dir = tmp().join(format!("yumete-syn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // A novel written in Typst but filed as `.txt` is an ordinary thing to
    // have, and read as Markdown its `#import` looks like a heading.
    std::fs::write(
        dir.join("ch01.txt"),
        "#import \"lib.typ\": chapter\n\n= 第一章\n\n那年冬天，雪下得*很早*。\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("ch02.txt"),
        "# 第二章\n\n那年冬天，雪下得**很早**。\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", dir.join("ch01.txt").display()))
        .unwrap();
    assert_eq!(ed.syntax(), crate::syntax::Syntax::Typst);
    // `*很早*` is bold in Typst; in Markdown it would be emphasis.
    let kinds: Vec<crate::markdown::Kind> = ed.markup_line(4).into_iter().map(|s| s.kind).collect();
    assert!(kinds.contains(&crate::markdown::Kind::Strong), "{kinds:?}");

    // The plain Markdown one is still read as Markdown.
    ed.execute(&format!(":open {}", dir.join("ch02.txt").display()))
        .unwrap();
    assert_eq!(ed.syntax(), crate::syntax::Syntax::Markdown);

    // …and a guess can be overruled.
    ed.execute(":syntax typst").unwrap();
    assert_eq!(ed.syntax(), crate::syntax::Syntax::Typst);
    ed.execute(":syntax").unwrap();
    assert!(ed.status().contains("typst"), "{}", ed.status());

    std::fs::remove_dir_all(&dir).ok();
}

/// Typst's `/* … */` over several lines is a comment on every one of them,
/// as Markdown's `<!-- -->` is.
#[test]
fn a_typst_block_comment_over_several_lines_is_a_comment() {
    use crate::markdown::{Block, Kind};
    let mut ed = typed("正文 /* 想想\n= 不是一章\n*不粗*\n再想想 */之後*粗*\n尾巴");
    ed.execute(":syntax typst").unwrap();
    let kinds = |line: usize| -> Vec<Kind> {
        ed.markup_line_in(line, ed.block_of(line))
            .iter()
            .map(|s| s.kind)
            .collect()
    };
    assert_eq!(ed.block_of(1), Block::Comment { close: None });
    assert_eq!(
        kinds(1),
        [Kind::Comment],
        "the = inside the comment is the comment's"
    );
    assert_eq!(kinds(2), [Kind::Comment], "and so is the *");
    assert_eq!(ed.block_of(3), Block::Comment { close: Some(4) });
    assert_eq!(
        kinds(3)[0],
        Kind::Comment,
        "the */ is the comment's: {:?}",
        kinds(3)
    );
    assert!(
        kinds(3).contains(&Kind::Strong),
        "after the closer the line is itself: {:?}",
        kinds(3)
    );
    assert_eq!(ed.block_of(4), Block::Prose, "closed");
    let chapters: Vec<String> = ed.outline().into_iter().map(|(_, _, t)| t).collect();
    assert!(
        chapters.is_empty(),
        "a = in a comment is not a chapter: {chapters:?}"
    );
}

/// The scan reads a Typst line whole only when it holds a `/*` (a URL's
/// `/` costs nothing), and still finds one split across the rope's chunks.
#[test]
fn only_a_line_with_a_slash_star_is_read_for_a_typst_comment() {
    use super::render::opens_a_block_comment;
    let rope = |text: &str| ropey::Rope::from_str(text);
    assert!(!opens_a_block_comment(
        rope("見 https://a.b/c 頁").slice(..)
    ));
    assert!(!opens_a_block_comment(rope("a */ b").slice(..)));
    assert!(opens_a_block_comment(rope("a /* b").slice(..)));
    let long = format!("{}/*{}", "x".repeat(5000), "y".repeat(5000));
    assert!(opens_a_block_comment(rope(&long).slice(..)));
}

/// **Typst is code where it is code**: in a served `.typ`, the caret on
/// `#footnotes` asks the server (`Space k`, `gd`, completion, signature
/// help); on writing it asks the wiki and the words. It is decided by where
/// the caret is, not by the file, or tinymist would never be asked anything.
#[test]
fn typst_asks_the_server_on_code_and_the_wiki_on_writing() {
    let dir = tmp().join(format!("yumete-typst-spot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("書.typ");
    std::fs::write(
        &path,
        "#footnotes\n\n那年冬天，$x^2$ 很冷。\n\n#let n = 1\n",
    )
    .unwrap();
    let open = |served: bool| {
        let mut ed = Editor::new();
        ed.open_file(&path).unwrap();
        if served {
            ed.mark_served(path.clone());
        }
        ed
    };

    // `Space k` on code: the server.
    let mut ed = open(true);
    press(&mut ed, "ggll");
    press(&mut ed, " k");
    assert!(ed.take_hover_query().is_some(), "#footnotes asks tinymist");
    // On writing: the wiki, and no question to the server.
    press(&mut ed, "2gg");
    press(&mut ed, " k");
    assert!(ed.take_hover_query().is_none(), "prose is the wiki's");
    // Maths is code.
    press(&mut ed, "2gg0");
    press(&mut ed, "f$l");
    press(&mut ed, " k");
    assert!(ed.take_hover_query().is_some(), "$x^2$ asks tinymist");
    // `gd` on code asks the server too.
    press(&mut ed, "ggll");
    press(&mut ed, "gd");
    assert!(ed.take_definition_query().is_some(), "gd on code asks");

    // Completion: `#` opens code and asks; a word of writing does not.
    press(&mut ed, "Go");
    ed.on_key(Key::Char('#'));
    assert!(ed.take_completion_query().is_some(), "`#` asks");
    for c in "fig".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(ed.take_completion_query().is_some(), "#fig asks");
    // …and `(` after it asks for the signature.
    ed.on_key(Key::Char('('));
    assert!(
        ed.take_signature_query().is_some(),
        "#fig( asks for a signature"
    );
    ed.on_key(Key::Esc);
    press(&mut ed, "o");
    for c in "冬天 and (snow".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(
        ed.take_completion_query().is_none(),
        "writing never asks the server"
    );
    assert!(
        ed.take_signature_query().is_none(),
        "nor does a `(` in writing"
    );
    ed.on_key(Key::Esc);

    // Not served (no tinymist): code says so rather than showing the wiki.
    let mut ed = open(false);
    press(&mut ed, "ggll");
    press(&mut ed, " k");
    assert!(ed.take_hover_query().is_none());
    assert_eq!(ed.status(), say!("lsp.not-served"));

    std::fs::remove_dir_all(&dir).ok();
}

/// **A template's `#let style(body) = { … }` is code on every line**, past
/// its blank lines, each line read from the brackets it begins inside: a rule
/// is code, a note in it a comment, and the writing in its `[…]` writing —
/// not one purple down to the first blank line and plain text after it. The
/// same text as Markdown has no code in it.
#[test]
fn a_typst_code_block_is_coloured_as_code_on_every_line() {
    use crate::markdown::{Block, Kind};
    let text = "#let style(body) = {\n  set text(font: \"宋體\", size: 10pt)\n\n  // 標題\n  show heading: it => [第 #it.body 章]\n  body\n}\n那年*冬*天\n";
    let mut ed = typed(text);
    ed.execute(":syntax typst").unwrap();
    let kinds = |ed: &Editor, line: usize| -> Vec<Kind> {
        ed.markup_line_in(line, ed.block_of(line))
            .iter()
            .map(|s| s.kind)
            .collect()
    };
    assert_eq!(ed.block_of(1), Block::Code { inside: None });
    assert_eq!(kinds(&ed, 1), [Kind::Code2], "a rule is code");
    assert_eq!(
        ed.block_of(3),
        Block::Code { inside: None },
        "past the blank line"
    );
    assert_eq!(
        kinds(&ed, 3),
        [Kind::Code2, Kind::Comment],
        "the indent, then the note"
    );
    let show = kinds(&ed, 4);
    assert!(
        show.contains(&Kind::Token(crate::code::Token::Plain)),
        "the writing in [] is writing: {show:?}"
    );
    assert_eq!(
        kinds(&ed, 5),
        [Kind::Code2],
        "after the content, code again"
    );
    assert_eq!(kinds(&ed, 6), [Kind::Code2], "the closing brace");
    assert_eq!(ed.block_of(7), Block::Prose);
    assert!(
        kinds(&ed, 7).contains(&Kind::Strong),
        "and the writing after it is writing"
    );

    ed.execute(":syntax markdown").unwrap();
    assert!(
        !kinds(&ed, 1).contains(&Kind::Code2),
        "Markdown has no Typst code: {:?}",
        kinds(&ed, 1)
    );
    assert_eq!(ed.block_of(3), Block::Prose);
}

/// **A Typst manuscript's colours come from its tree, reparsed on each
/// edit**, and only its colours: the runs the page hides and shows are the
/// block scanner's.
#[test]
fn a_typst_manuscript_is_coloured_by_its_tree() {
    use crate::markdown::Kind;
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "= 第一章\n\n那年冬天很冷。\n\n#let n = 1 // 註\n")
        .expect("the fixture buffer is writable");
    ed.set_syntax(crate::syntax::Syntax::Typst);
    let kinds = |ed: &Editor, line: usize| -> Vec<Kind> {
        ed.typst_colours(line)
            .expect("a tree for it")
            .into_iter()
            .map(|s| s.kind)
            .collect()
    };
    assert!(kinds(&ed, 0).contains(&Kind::Heading));
    assert!(kinds(&ed, 2).is_empty(), "prose has no runs");
    assert!(kinds(&ed, 4).contains(&Kind::Token(crate::code::Token::Comment)));
    // A keystroke: `很冷` made strong. The tree is the edited one.
    let at = ed.current_buffer().rope().line_to_char(2) + 4;
    ed.current_buffer_mut().insert(at, "*").unwrap();
    ed.current_buffer_mut().insert(at + 3, "*").unwrap();
    assert!(kinds(&ed, 2).contains(&Kind::Strong), "{:?}", kinds(&ed, 2));
    assert!(
        ed.markup_line(2).iter().any(|s| s.kind == Kind::Strong),
        "and the scanner still reads it, for what the page hides"
    );
    // Where the tree does not speak, the runs colour the line.
    ed.set_code_colours(false);
    assert!(ed.typst_colours(2).is_none(), ":view-code off");
    ed.set_code_colours(true);
    ed.set_syntax(crate::syntax::Syntax::Markdown);
    assert!(ed.typst_colours(0).is_none(), "not Typst");
}

/// **A manuscript read in pieces is coloured as it would be read whole**,
/// before and after edits — one in a piece, one opening a raw block across
/// pieces and closing it again, one deleting across pieces.
#[test]
fn a_typst_manuscript_in_pieces_is_coloured_as_it_would_be_whole() {
    let mut text = String::new();
    for n in 0..700 {
        text.push_str(&format!(
            "= 第{n}章 <c{n}>\n\n那年*冬天*很冷，#emph[雪]下得早，見 @c{n} 與 $x^{n} + pi$。\n\n\
             #let f{n}(x) = {{\n  let y = x\n\n  y + {n}\n}}\n\n\
             ```rust\nfn main() {{\n\n    let s = \"字\";\n}}\n```\n\n\
             /* 註\n\n   還是註 */\n#figure[\n  圖\n\n  說明\n]\n\n- 一項\n\n  接着說\n\n"
        ));
    }
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, &text)
        .expect("the fixture buffer is writable");
    ed.set_syntax(crate::syntax::Syntax::Typst);
    let whole = |ed: &Editor| -> Vec<Vec<crate::markdown::Span>> {
        let source = ed.current_buffer().rope().to_string();
        let tree = crate::code::parse(crate::code::Language::Typst, &source, None).unwrap();
        let starts = crate::code::line_starts(&source);
        crate::code::paint_typst(&source, &tree, &starts, 0..starts.len())
    };
    // Where each run is and what it is; `construct` counts from the piece.
    let runs = |spans: &[crate::markdown::Span]| -> Vec<(usize, usize, crate::markdown::Kind)> {
        spans.iter().map(|s| (s.start, s.end, s.kind)).collect()
    };
    let check = |ed: &Editor, when: &str| {
        let want = whole(ed);
        for (line, want) in want.iter().enumerate() {
            let got = ed.typst_colours(line).expect("a tree for it");
            assert_eq!(
                runs(&got),
                runs(want),
                "{when}: line {line}: {:?}",
                ed.current_buffer().rope().line(line)
            );
        }
    };
    check(&ed, "as opened");
    let pieces = ed.typst_pieces();
    assert!(pieces >= 3, "cut into pieces: {pieces}");
    // A word made strong in the middle.
    let at = ed.current_buffer().rope().line_to_char(4001) + 2;
    ed.current_buffer_mut().insert(at, "*重*").unwrap();
    check(&ed, "after a word in a piece");
    // A raw block opened above a cut and left open, then closed further down.
    let at = ed.current_buffer().rope().line_to_char(3000);
    ed.current_buffer_mut().insert(at, "```\n").unwrap();
    check(&ed, "with a raw block left open");
    let at = ed.current_buffer().rope().line_to_char(5200);
    ed.current_buffer_mut().insert(at, "```\n").unwrap();
    check(&ed, "with it closed");
    // A stretch deleted across pieces.
    let (from, to) = (
        ed.current_buffer().rope().line_to_char(1000),
        ed.current_buffer().rope().line_to_char(2600),
    );
    ed.current_buffer_mut().remove(from..to).unwrap();
    check(&ed, "after a deletion across pieces");
}

/// A Typst book of our own words, `chapters` chapters long: headings,
/// paragraphs, maths, code, a raw block, a comment, a figure and a list.
#[cfg(test)]
fn typst_book(chapters: usize) -> String {
    let mut text = String::new();
    for n in 0..chapters {
        text.push_str(&format!(
            "= 第{n}章 <c{n}>\n\n那年*冬天*很冷，#emph[雪]下得早，見 @c{n} 與 $x^{n} + pi$。\n\n\
             #let f{n}(x) = {{\n  let y = x\n\n  y + {n}\n}}\n\n\
             ```rust\nfn main() {{\n\n    let s = \"字\";\n}}\n```\n\n\
             /* 註\n\n   還是註 */\n#figure[\n  圖\n\n  說明\n]\n\n- 一項\n\n  接着說\n\n"
        ));
    }
    text
}

/// What a keystroke costs on a long Typst book: the block scan and the
/// colours of a screen.
///
///     cargo test --release -p yumete-core typst_keystroke_costs -- --ignored --nocapture
#[test]
#[ignore]
fn typst_keystroke_costs() {
    let text = typst_book(4000);
    let mut ed = Editor::new();
    ed.current_buffer_mut().insert(0, &text).unwrap();
    ed.set_syntax(crate::syntax::Syntax::Typst);
    ed.scan_blocks();
    let line = 20_000;
    for l in line..line + 40 {
        let _ = ed.typst_colours(l);
    }
    let at = ed.current_buffer().rope().line_to_char(line + 2) + 3;
    let (mut scan, mut colours) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    let keys: u32 = std::env::var("TYPST_KEYS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(20);
    for _ in 0..keys {
        ed.current_buffer_mut().insert(at, "字").unwrap();
        let t = std::time::Instant::now();
        ed.scan_blocks();
        scan += t.elapsed();
        let t = std::time::Instant::now();
        for l in line..line + 40 {
            let _ = ed.typst_colours(l);
        }
        colours += t.elapsed();
    }
    eprintln!(
        "{} bytes, {} pieces: scan {:?}, colours {:?} a keystroke",
        text.len(),
        ed.typst_pieces(),
        scan / keys,
        colours / keys
    );
}

/// The lines of a Typst buffer whose colours differ from those of the whole
/// file parsed at once, in `rows`.
#[cfg(test)]
fn typst_lines_unlike_the_whole(ed: &Editor, rows: std::ops::Range<usize>) -> Vec<String> {
    let source = ed.current_buffer().rope().to_string();
    let tree = crate::code::parse(crate::code::Language::Typst, &source, None).unwrap();
    let starts = crate::code::line_starts(&source);
    typst_lines_unlike(ed, &source, &tree, &starts, rows)
}

/// [`typst_lines_unlike_the_whole`] against a parse already made of the
/// buffer's text as it stands — `source`, its `tree` and its line `starts` —
/// for a caller that asks of several stretches of the same text.
#[cfg(test)]
fn typst_lines_unlike(
    ed: &Editor,
    source: &str,
    tree: &tree_sitter::Tree,
    starts: &[usize],
    rows: std::ops::Range<usize>,
) -> Vec<String> {
    let rows = rows.start..rows.end.min(starts.len());
    let want = crate::code::paint_typst(source, tree, starts, rows.clone());
    let runs = |spans: &[crate::markdown::Span]| -> Vec<(usize, usize, crate::markdown::Kind)> {
        spans.iter().map(|s| (s.start, s.end, s.kind)).collect()
    };
    let mut unlike = Vec::new();
    for (i, want) in want.iter().enumerate() {
        let line = rows.start + i;
        let got = ed.typst_colours(line).unwrap_or_default();
        if runs(&got) != runs(want) {
            unlike.push(format!(
                "line {line} {:?}",
                ed.current_buffer().rope().line(line).to_string()
            ));
        }
    }
    unlike
}

/// **A comment inside a comment, across a cut.** Typst's comments nest, so a
/// chapter put inside `/* … */` with an old `/* note */` at its head is all
/// comment down to the last `*/`. The scan must not close it at the note's
/// `*/` and allow cuts below, or every line from the next cut down is drawn
/// as writing.
#[test]
fn a_nested_comment_across_a_typst_cut_is_one_comment() {
    let mut text = String::new();
    for n in 0..1500 {
        text.push_str(&format!("第{n}段，那年冬天很冷，雪下得早。\n\n"));
    }
    text.push_str("/* 刪去的一章\n/* 舊註 */\n\n");
    for n in 0..3000 {
        text.push_str(&format!("刪{n}段，雪停了又下。\n\n"));
    }
    text.push_str("*/\n\n");
    for n in 0..1500 {
        text.push_str(&format!("後{n}段。\n\n"));
    }
    let mut ed = Editor::new();
    ed.current_buffer_mut().insert(0, &text).unwrap();
    ed.set_syntax(crate::syntax::Syntax::Typst);
    let total = ed.current_buffer().rope().len_lines();
    let mut row = 0;
    while row < total {
        let _ = ed.typst_colours(row);
        row += 40;
    }
    assert!(ed.typst_pieces() >= 2, "{}", ed.typst_pieces());
    let unlike = typst_lines_unlike_the_whole(&ed, 0..total);
    assert!(
        unlike.is_empty(),
        "{} lines, first {:?}",
        unlike.len(),
        unlike.first()
    );
    // Inside, no cut: the note's own `*/` closes only the note.
    let note = 3001;
    assert!(
        matches!(
            ed.block_of(note),
            crate::markdown::Block::Comment { close: None }
        ),
        "{:?}",
        ed.block_of(note)
    );
    assert!((note..note + 6000).all(|line| !ed.typst_cut_before(line)));
    // And typed as a writer would: the inner pair closes, the outer runs on.
    let at = ed.current_buffer().rope().line_to_char(note + 3);
    ed.current_buffer_mut()
        .insert(at, "/* 又一則 */ 還在註裏\n")
        .unwrap();
    let unlike = typst_lines_unlike_the_whole(&ed, note..note + 200);
    assert!(
        unlike.is_empty(),
        "{} lines, first {:?}",
        unlike.len(),
        unlike.first()
    );
}

/// An unclosed `/*` at the end of a piece is something left open, though
/// tree-sitter-typst calls it no error: a comment, nested as Typst nests it.
#[test]
fn an_unclosed_typst_comment_is_open_at_its_end() {
    for (source, open) in [
        ("甲 /* 乙\n\n丙\n", true),
        ("甲 /* 乙 /* 丙 */\n\n丁\n", true),
        ("甲 /* 乙 */\n", false),
        ("/* 甲 /* 乙 */ 丙 */\n\n丁\n", false),
        ("甲 // /* 乙\n", false),
    ] {
        let tree = crate::code::parse(crate::code::Language::Typst, source, None).unwrap();
        assert_eq!(crate::code::open_at_end(&tree, source), open, "{source:?}");
    }
}

/// **The Typst block scan, taken up where the text changed, says what a
/// scan from the top says**: random edits over a book — a fence, a comment,
/// a bracket opened and closed, maths, a merge marker, lines added and taken
/// away, undone and redone — and after each, every line's block, frames and
/// cut against a fresh editor's.
#[test]
fn the_typst_scan_from_an_edit_reads_as_a_scan_from_the_top() {
    let snippets = [
        "/* c */",
        "/*",
        "*/",
        "/* a /* b */",
        "```\n",
        "```",
        "#let z = {",
        "}",
        "\n  y\n",
        "#emph[",
        "]",
        "$",
        "$x$",
        "\n\n",
        "\n",
        "= 新\n",
        "<<<<<<< ours\n",
        "=======\n",
        ">>>>>>> theirs\n",
        "#{",
        "(",
        ")",
        "\\",
        "x",
    ];
    for seed in 1..=8u64 {
        let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        let mut ed = Editor::new();
        ed.current_buffer_mut().insert(0, &typst_book(40)).unwrap();
        ed.set_syntax(crate::syntax::Syntax::Typst);
        let mut done = Vec::new();
        for step in 0..60 {
            let len = ed.current_buffer().rope().len_chars();
            match next() % 10 {
                0..=5 => {
                    let at = (next() as usize) % (len + 1);
                    let s = snippets[(next() as usize) % snippets.len()];
                    ed.current_buffer_mut().insert(at, s).unwrap();
                    done.push(format!("insert {at} {s:?}"));
                }
                6..=7 if len > 0 => {
                    let at = (next() as usize) % len;
                    let n = 1 + (next() as usize) % if next() % 4 == 0 { 400 } else { 6 };
                    ed.current_buffer_mut()
                        .remove(at..(at + n).min(len))
                        .unwrap();
                    done.push(format!("remove {at}+{n}"));
                }
                8 => {
                    let _ = ed.current_buffer_mut().undo(0);
                    done.push("undo".into());
                }
                _ => {
                    let _ = ed.current_buffer_mut().redo(0);
                    done.push("redo".into());
                }
            }
            let mut fresh = Editor::new();
            fresh
                .current_buffer_mut()
                .insert(0, &ed.current_buffer().rope().to_string())
                .unwrap();
            fresh.set_syntax(crate::syntax::Syntax::Typst);
            let total = ed.current_buffer().rope().len_lines();
            for line in 0..total {
                let said = |e: &Editor| {
                    (
                        format!("{:?}", e.block_of(line)),
                        e.typst_frames(line).map(|f| f.to_vec()),
                        e.typst_cut_before(line),
                    )
                };
                assert_eq!(
                    said(&ed),
                    said(&fresh),
                    "seed {seed} step {step} line {line}, after {:?}",
                    &done[done.len().saturating_sub(3)..]
                );
            }
        }
    }
}

/// **A comment opened where the writing goes on runs on as Typst reads
/// it**: inside strong text (`*冬/*天*` is strong text holding a comment,
/// not strong text closed at the comment's star), after the `]` that
/// closes a `#figure[`, and after an empty raw ``` `` ```. Every later note
/// is balanced, so the rest of the book is comment and no piece may begin
/// below it.
#[test]
fn a_comment_opened_in_writing_holds_across_typst_pieces() {
    for (after, typed) in [("那年*冬", "/*"), ("  說明\n]", "/*"), ("\n那年", "``/*`")] {
        let mut ed = Editor::new();
        ed.current_buffer_mut().insert(0, &typst_book(280)).unwrap();
        ed.set_syntax(crate::syntax::Syntax::Typst);
        let total = ed.current_buffer().rope().len_lines();
        let mut row = 0;
        while row < total {
            let _ = ed.typst_colours(row);
            row += 40;
        }
        let text = ed.current_buffer().text();
        let at = text[..text.find(after).unwrap() + after.len()]
            .chars()
            .count();
        ed.current_buffer_mut().insert(at, typed).unwrap();
        let total = ed.current_buffer().rope().len_lines();
        let unlike = typst_lines_unlike_the_whole(&ed, total - 300..total);
        assert!(
            unlike.is_empty(),
            "{typed:?} after {after:?}: {} lines, first {:?}",
            unlike.len(),
            unlike.first()
        );
        assert_eq!(
            ed.typst_pieces(),
            1,
            "{typed:?} after {after:?}: no cut under an open comment"
        );
    }
}

/// **A piece joined for a moment is cut again**: a fence typed and closed
/// again joins every piece drawn so far into one, and it must not stay one
/// until the buffer is left.
#[test]
fn a_joined_typst_piece_is_cut_again() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, &typst_book(1500))
        .unwrap();
    ed.set_syntax(crate::syntax::Syntax::Typst);
    let total = ed.current_buffer().rope().len_lines();
    let mut row = 0;
    while row < total {
        let _ = ed.typst_colours(row);
        row += 40;
    }
    let pieces = ed.typst_pieces();
    assert!(pieces >= 5, "{pieces}");
    // A fence opened near the top, everything drawn, then closed.
    let line = 600;
    let at = ed.current_buffer().rope().line_to_char(line);
    ed.current_buffer_mut().insert(at, "```\n").unwrap();
    let _ = ed.typst_colours(line + 1);
    let _ = ed.typst_colours(total - 2);
    assert!(
        ed.typst_pieces() < pieces,
        "joined while the fence is open: {}",
        ed.typst_pieces()
    );
    let at = ed.current_buffer().rope().line_to_char(line + 1);
    ed.current_buffer_mut().insert(at, "```\n").unwrap();
    let _ = ed.typst_colours(line);
    let _ = ed.typst_colours(total - 2);
    assert!(
        ed.typst_pieces() + 1 >= pieces,
        "cut again once it is closed: {} of {pieces}",
        ed.typst_pieces()
    );
    let unlike = typst_lines_unlike_the_whole(&ed, line.saturating_sub(100)..line + 300);
    assert!(
        unlike.is_empty(),
        "{} lines, first {:?}",
        unlike.len(),
        unlike.first()
    );
}

/// **A Typst book drawn in pieces is coloured as the whole file parsed at
/// once**, through random edits — backticks anywhere among them, as Typst's
/// raw text closes at a run of backticks mid-line — whenever the whole file
/// parses without an error. A few seeds here, and the ones that found a
/// difference (403: a `/*` typed inside strong text; 1156: a `/*` after the
/// `]` that closes a `#figure[`; 1241: a `/*` after an empty raw ``` `` ```,
/// which a code span hid); a thorough run takes a
/// thousand or more, about a third of a second each, and a range runs from
/// where one stopped:
///
///     YUMETE_TYPST_SEEDS=1500 cargo test --release -p yumete-core typst_pieces_are_coloured_as_the_whole_file
///     YUMETE_TYPST_SEEDS=1500..3000 cargo test --release -p yumete-core typst_pieces_are_coloured_as_the_whole_file
#[test]
fn typst_pieces_are_coloured_as_the_whole_file() {
    let asked = std::env::var("YUMETE_TYPST_SEEDS").unwrap_or_default();
    let seeds: Vec<u64> = match asked.split_once("..") {
        Some((from, to)) => (from.parse().unwrap_or(1)..=to.parse().unwrap_or(0)).collect(),
        None => match asked.parse() {
            Ok(upto) => (1..=upto).collect(),
            Err(_) => vec![1, 2, 3, 403, 1156, 1241],
        },
    };
    let snippets = [
        "/* c */",
        "/*",
        "*/",
        "#emph[x]",
        "#{ 1 }",
        "```\nraw\n```\n",
        "```\n",
        "```",
        "`",
        "``",
        "````",
        "```rust x```",
        ";```",
        "\n\n",
        "#let z = {",
        "}",
        "[",
        "]",
        "$",
        "// x",
        "\"",
        "*",
        "_",
        "(",
        ")",
        "\n",
        "\n\n= 新\n\n",
        "\\",
        "x",
    ];
    let mut failed = Vec::new();
    for seed in seeds {
        let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        let crlf = seed % 3 == 0;
        let ending = |s: &str| {
            if crlf {
                s.replace('\n', "\r\n")
            } else {
                s.to_string()
            }
        };
        let mut ed = Editor::new();
        ed.current_buffer_mut()
            .insert(0, &ending(&typst_book(280)))
            .unwrap();
        ed.set_syntax(crate::syntax::Syntax::Typst);
        let mut done: Vec<String> = Vec::new();
        'steps: for step in 0..30 {
            let len = ed.current_buffer().rope().len_chars();
            match next() % 10 {
                0..=6 => {
                    let at = (next() as usize) % (len + 1);
                    let s = ending(snippets[(next() as usize) % snippets.len()]);
                    ed.current_buffer_mut().insert(at, &s).unwrap();
                    done.push(format!("insert {at} {s:?}"));
                }
                7..=8 if len > 0 => {
                    let at = (next() as usize) % len;
                    let n = 1 + (next() as usize) % if next() % 4 == 0 { 3000 } else { 5 };
                    ed.current_buffer_mut()
                        .remove(at..(at + n).min(len))
                        .unwrap();
                    done.push(format!("remove {at}+{n}"));
                }
                _ => {
                    let _ = ed.current_buffer_mut().undo(0);
                    done.push("undo".into());
                }
            }
            // One parse a step: the three stretches below are of the same text.
            let source = ed.current_buffer().rope().to_string();
            let tree = crate::code::parse(crate::code::Language::Typst, &source, None).unwrap();
            let starts = crate::code::line_starts(&source);
            let total = starts.len();
            let valid = !tree.root_node().has_error();
            for _ in 0..3 {
                let top = (next() as usize) % total;
                let rows = top..(top + 40).min(total);
                if !valid {
                    // Drawn all the same, so the pieces go on being cut and
                    // joined as they are while writing.
                    rows.for_each(|row| drop(ed.typst_colours(row)));
                    continue;
                }
                if let Some(line) = typst_lines_unlike(&ed, &source, &tree, &starts, rows).first() {
                    failed.push(format!(
                        "seed {seed} step {step} {line}, after {:?}",
                        &done[done.len().saturating_sub(4)..]
                    ));
                    break 'steps;
                }
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// **Typst headings follow the same way** — a different reader of the text,
/// the same stamp.
#[test]
fn the_outline_follows_typst_headings() {
    let mut ed = typed("= One\n\ntext\n");
    ed.execute(":syntax typst").unwrap();
    ed.execute(":sidebar-outline").unwrap();
    ed.on_key(Key::Enter);
    assert_eq!(outline_titles(&ed), ["One"]);
    ed.outline_never_waits = true;
    press(&mut ed, "Go== Two");
    ed.on_key(Key::Esc);
    assert_eq!(outline_titles(&ed), ["One", "Two"]);
}

#[test]
fn sort_sections_in_typst_and_not_in_plain_text() {
    let mut ed = markdown("= 天\n正文\n= 山\n");
    ed.execute(":syntax typst").unwrap();
    ed.execute(":sort-sections").unwrap();
    assert_eq!(ed.current_buffer().text(), "= 山\n= 天\n正文\n");

    let mut ed = typed("第二章\n正文\n第一章\n正文\n");
    ed.execute(":syntax text").unwrap();
    ed.execute(":sort-sections").unwrap();
    assert_eq!(ed.status(), say!("sections.sort-markup-only"));
}

#[test]
fn heading_numbering_leaves_typst_to_its_own_numbering() {
    let mut ed = markdown("= 天\n");
    ed.execute(":syntax typst").unwrap();
    ed.execute(":heading-numbering").unwrap();
    assert_eq!(ed.current_buffer().text(), "= 天\n");
    assert_eq!(ed.status(), say!("sections.numbering-typst"));
}

#[test]
fn heading_level_in_typst_and_not_in_plain_text() {
    let mut ed = markdown("= 一\n== 二\n= 三\n");
    ed.execute(":syntax typst").unwrap();
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(ed.current_buffer().text(), "== 一\n=== 二\n= 三\n");

    let mut ed = typed("第一章\n正文\n");
    ed.execute(":syntax text").unwrap();
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(ed.status(), say!("sections.level-markup-only"));
    assert_eq!(ed.current_buffer().text(), "第一章\n正文\n");
}

/// A Typst buffer holding `text`, cursor at the top.
fn typst_typed(text: &str) -> Editor {
    let mut ed = typed(text);
    ed.execute(":syntax typst").unwrap();
    ed
}

/// #1119. Typst's three lists carry their markers down on Enter: a bullet
/// as it is, a `+ ` as `+ ` (Typst numbers it), a spelled-out number stepped
/// on, a term as its `/ ` alone, each with its indent.
#[test]
fn a_typst_list_carries_itself_down() {
    for (wrote, expected) in [
        ("- 甲\n", "- 甲\n- \n"),
        ("+ 甲\n", "+ 甲\n+ \n"),
        ("1. 甲\n", "1. 甲\n2. \n"),
        ("/ 名: 甲\n", "/ 名: 甲\n/ \n"),
        ("  - 甲\n", "  - 甲\n  - \n"),
    ] {
        let mut ed = typst_typed(wrote);
        ed.on_key(Key::Char('A'));
        ed.on_key(Key::Enter);
        assert_eq!(ed.current_buffer().text(), expected, "{wrote:?}");
    }

    // Nothing typed into an item: that Enter ends the list.
    let mut ed = typst_typed("+ 甲\n");
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "+ 甲\n\n");
    ed.on_key(Key::Char('乙'));
    assert_eq!(ed.current_buffer().text(), "+ 甲\n乙\n");
}

/// #1119. A marker in a raw block, in code or inside an equation is not an
/// item, and an Enter there carries the indent alone.
#[test]
fn a_typst_marker_that_is_not_writing_is_not_carried() {
    for (wrote, line, indent) in [
        ("```\n- 甲\n```\n", 1, ""),
        ("#let f = {\n  - 1\n}\n", 1, "  "),
        ("$ x\n- y $\n", 1, ""),
        ("甲 $x +\n- y$\n", 1, ""),
    ] {
        let mut ed = typst_typed(wrote);
        for _ in 0..line {
            ed.on_key(Key::Char('j'));
        }
        ed.on_key(Key::Char('A'));
        ed.on_key(Key::Enter);
        let lines: Vec<String> = ed
            .current_buffer()
            .text()
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(lines[line + 1], indent, "{wrote:?}: {lines:?}");
    }

    // `* ` is Typst's strong text, not a bullet.
    let mut ed = typst_typed("* 甲\n");
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "* 甲\n\n");
}
