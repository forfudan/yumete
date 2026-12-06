//! Colours: the themes, Markdown and Typst highlighting, grounds and weights
//! of markup, the word overlays and the bracket pair.

use super::*;

/// **Inside `[[ ]]` the link's colour wins**: a wiki name written as the
/// page of a link — aliased or not, with a `#heading` or not — and as an
/// alias takes no gold; the same name in prose does. The name opens a
/// longer page name, 辭典上卷, because that is where the segmenter cuts it
/// out inside the brackets.
#[test]
fn a_wiki_name_inside_a_link_takes_no_gold() {
    let dir = tmp().join(format!("yumete-tui-wiki-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(dir.join(".yumete/wiki.md"), "## 辭典\n一部書。\n").unwrap();
    std::fs::write(dir.join("辭典上卷.md"), "# 卷首\n").unwrap();
    let file = dir.join("雨夜.md");
    std::fs::write(
        &file,
        "他翻開辭典。\n見[[辭典上卷|宗門]]與[[辭典上卷]]，[[辭典上卷#卷首]]，[[宗門|辭典上卷]]。\n",
    )
    .unwrap();
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.open_file(&file).unwrap();
    editor.reload_project_words();
    editor.execute(":wiki-mark color").unwrap();
    // On the links' line, so every bracket and target is on the page.
    editor.on_key(Key::Char('j'));
    let config = Config::default();
    let gold = ink(&config).gold();
    let buffer = render(&editor, &config, 80, 6);

    let prose = row_text(&buffer, 0);
    let x = column_of(&prose, "辭典");
    assert_eq!(
        buffer[(x, 0)].style().fg,
        Some(gold),
        "the name in prose is gold: {prose:?}"
    );
    assert_eq!(
        buffer[(x + 2, 0)].style().fg,
        Some(gold),
        "both characters: {prose:?}"
    );

    let links = row_text(&buffer, 1);
    let at: Vec<u16> = links
        .match_indices("辭典")
        .map(|(i, _)| yumete_cjk::str_width(&links[..i]) as u16)
        .collect();
    assert_eq!(
        at.len(),
        4,
        "the target twice, the page with a heading, the alias: {links:?}"
    );
    for x in at {
        for cell in [x, x + 2] {
            assert_ne!(
                buffer[(cell, 1)].style().fg,
                Some(gold),
                "column {cell} inside a link: {links:?}"
            );
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **A few words, written here**, for the tests that need a line to cut
/// into more than single 漢字. The binary carries no bundled list, and an
/// installed 宇浩 is on some machines only, so without these CI would cut
/// one 漢字 at a time.
fn some_words() -> DictionarySegmenter {
    DictionarySegmenter::from_text("今天\n天氣\n很好\n山路\n你好\n世界\n那年\n冬天\n", 0)
}

/// The ground of the cell at `x, y`, stepping past the caret's block.
///
/// The block is painted into the page, so to anything reading
/// the buffer back it is a ground like any other — and a test asking 「what
/// colour is this row」 that happens to sample the cell the caret stands on
/// reads the block instead of the row. Every one of these tests is about a
/// *row's* ground, and a row's ground is the same all the way across, so
/// the honest reading is the first cell on it that is not the caret.
fn ground_at(buffer: &ratatui::buffer::Buffer, config: &Config, x: u16, y: u16) -> Option<Color> {
    style_at(buffer, config, x, y).bg
}

/// Feature #248: a note is drawn, and drawn in its own ink.
///
/// The candidate is quiet because it is *about to be* the text; a note
/// never will be, so it takes the marker's colour — the rung the editor
/// uses when it is pointing at something rather than saying it.
#[test]
fn a_note_is_drawn_in_the_ink_of_something_pointed_at() {
    let mut editor = editor_with("他說,好");
    editor.execute(":view-punct").unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    let buffer = render_wrapped(&mut editor, &config, 20, 4);
    assert_eq!(row_text(&buffer, 0).trim_end(), "他說,，好");

    let column = column_of(&row_text(&buffer, 0), "，");
    let ink = ink(&config);
    assert_eq!(buffer[(column, 0)].fg, ink.marker(), "the note");
    assert_ne!(buffer[(0, 0)].fg, ink.marker(), "…but not 他");
}

#[test]
fn the_segmentation_overlay_tints_words_down_the_zong() {
    let mut editor = editor_with("你好世界");
    editor.set_segmenter(Box::new(some_words()));
    editor.set_segmentation_visible(true);
    let mut config = vertical_config();
    config.editor.show_segmentation = true;
    // 出廠是 ink 了（#456）；這一條驗的是 tint，所以明說。
    editor.set_word_mark(yumete_cjk::WordMark::Tint);
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // Successive words alternate tint down the 縱. Only the leading cell of
    // each slot is asserted: a full-width glyph's second column is its
    // continuation, which the renderer skips rather than drawing, so the
    // terminal paints both columns from the style set here.
    let (tint, page) = (Some(ink(&config).word()), Some(ink(&config).paper()));
    let bg = |x: u16, y: u16| buffer[(x, y)].style().bg;
    assert_eq!(bg(18, 1), tint, "第一詞 tinted");
    assert_eq!(bg(18, 2), page, "第二詞 left as the page");
}

#[test]
fn segmentation_overlay_tints_words() {
    let mut editor = Editor::new();
    editor.set_segmenter(Box::new(some_words()));
    editor.set_segmentation_visible(true);
    // Type a two-word CJK phrase, then return to Normal mode.
    editor.on_key(Key::Char('i'));
    for c in "你好世界".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Esc);

    // 出廠是 ink 了（#456）；這一條驗的是 tint，所以明說。
    editor.set_word_mark(yumete_cjk::WordMark::Tint);
    let config = Config::default();
    let buffer = render(&editor, &config, 40, 6);

    // One tint, every other word, and bare page between — so both the
    // tint and the page must appear.
    let tint_a = ink(&config).word();
    let tint_b = ink(&config).paper();
    let mut seen_a = false;
    let mut seen_b = false;
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            match buffer[(x, y)].style().bg {
                Some(bg) if bg == tint_a => seen_a = true,
                Some(bg) if bg == tint_b => seen_b = true,
                _ => {}
            }
        }
    }
    assert!(seen_a, "first word tint not rendered");
    assert!(seen_b, "second word tint not rendered");
}

#[test]
fn the_other_mark_moves_the_writing_and_leaves_the_paper_alone() {
    // 字色 (#278): the same alternation, said with ink instead of ground —
    // for a page that is tinted for something else already, and for a
    // reader to whom a band under the writing is heavier than the writing.
    let mut editor = Editor::new();
    editor.set_segmenter(Box::new(some_words()));
    editor.set_segmentation_visible(true);
    editor.on_key(Key::Char('i'));
    for c in "你好世界".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Esc);
    assert!(editor.execute("word-mark 字色").is_ok());
    assert_eq!(editor.word_mark(), yumete_cjk::WordMark::Ink);

    let config = Config::default();
    let buffer = render(&editor, &config, 40, 6);
    let quiet = ink(&config).word_ink();
    let tint = ink(&config).word();
    let mut marked = 0;
    let mut tinted = 0;
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            if buffer[(x, y)].style().fg == Some(quiet) {
                marked += 1;
            }
            if buffer[(x, y)].style().bg == Some(tint) {
                tinted += 1;
            }
        }
    }
    // 你好 is the first word. Two cells, not four: a 漢字 is two columns
    // wide and the buffer carries its style on the leading one.
    assert_eq!(marked, 2, "the first word is not in the second ink");
    assert_eq!(tinted, 0, "the paper was painted anyway");
}

#[test]
fn no_overlay_when_disabled() {
    let mut editor = Editor::new();
    editor.set_segmenter(Box::new(some_words()));
    editor.set_segmentation_visible(false);
    editor.on_key(Key::Char('i'));
    for c in "你好世界".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Esc);

    let config = Config::default();
    let buffer = render(&editor, &config, 40, 6);
    let tint_a = ink(&config).word();
    let any_tint = (0..buffer.area.height)
        .any(|y| (0..buffer.area.width).any(|x| buffer[(x, y)].style().bg == Some(tint_a)));
    assert!(!any_tint, "overlay should be hidden when disabled");
}

#[test]
fn the_paragraph_the_cursor_is_in_is_shown_as_the_file_has_it() {
    // 所見即所得's bargain, one construct larger: the paragraph you are
    // standing in is shown as it really is — no indent the file does not
    // contain, and the blank line above it back — so there is never a
    // question about what is there. Exactly one is open at a time, so
    // moving between them closes one and opens another and the page below
    // does not shift.
    let mut editor = editor_with("第一段\n\n第二段\n\n第三段\n");
    editor.set_indent(2);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;

    // The cursor is in the first: it is flush, and the others are a book.
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(row_text(&buffer, 0).trim_end(), "第一段");
    assert_eq!(row_text(&buffer, 1).trim_end(), "  第二段");
    assert_eq!(row_text(&buffer, 2).trim_end(), "  第三段");

    // Down to the second: its blank line comes back above it, and the
    // first closes up.
    editor.on_key(Key::Char('j'));
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(row_text(&buffer, 0).trim_end(), "  第一段");
    assert_eq!(row_text(&buffer, 1).trim_end(), "");
    assert_eq!(
        row_text(&buffer, 2).trim_end(),
        "第二段",
        "the one stood in"
    );
    assert_eq!(row_text(&buffer, 3).trim_end(), "  第三段");

    // …and Insert changes nothing: it is the same page, being typed into.
    editor.on_key(Key::Char('i'));
    let typing = render(&editor, &config, 40, 8);
    for row in 0..4 {
        assert_eq!(row_text(&typing, row), row_text(&buffer, row), "row {row}");
    }
}

#[test]
fn a_vertical_page_colours_its_markup_the_way_a_horizontal_one_does() {
    // `**那**` — a bold word between markers, and a heading above it.
    let mut editor = editor_with("# 卷一\n那年**冬天**，山下起了大雪。");
    let config = vertical_config();
    editor.set_render(yumete_core::editor::Render::Basic);
    let buffer = render_vertical(&mut editor, &config, 30, 16);

    // Find the 縱 the sentence is set in — the second, since the heading
    // takes the first, and 縱 fill from the right edge.
    let bold = (0..30u16)
        .flat_map(|x| (0..16u16).map(move |y| (x, y)))
        .find(|&(x, y)| at(&buffer, x, y) == "冬")
        .expect("冬 is on the page");
    assert!(
        buffer[bold].style().add_modifier.contains(Modifier::BOLD),
        "the word between the markers is set bold"
    );
    let marker = (0..30u16)
        .flat_map(|x| (0..16u16).map(move |y| (x, y)))
        .find(|&(x, y)| at(&buffer, x, y) == "*")
        .expect("the markers stay on the page");
    assert_eq!(
        buffer[marker].style().fg,
        Some(ink(&config).marker()),
        "and the markers themselves are set back"
    );
    let plain = (0..30u16)
        .flat_map(|x| (0..16u16).map(move |y| (x, y)))
        .find(|&(x, y)| at(&buffer, x, y) == "那")
        .expect("那 is on the page");
    assert!(
        !buffer[plain].style().add_modifier.contains(Modifier::BOLD),
        "the prose around it is not"
    );

    // The heading is a block, and a block colours the whole 縱 it runs in.
    let heading = (0..30u16)
        .flat_map(|x| (0..16u16).map(move |y| (x, y)))
        .find(|&(x, y)| at(&buffer, x, y) == "卷")
        .expect("the heading is on the page");
    assert!(
        buffer[heading]
            .style()
            .add_modifier
            .contains(Modifier::BOLD),
        "a heading is set bold vertically too"
    );
}

#[test]
fn markdown_is_coloured_without_being_hidden() {
    let mut editor = editor_with("# 第一章\n那**年**冬天");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    // Warning: **Stand somewhere the assertions are not.** The caret's block is
    // painted into the page, and this test reads the ink of
    // five named cells — one of which is where a fresh editor starts.
    // 文末 is past all of them.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('e'));
    let buffer = render(&editor, &config, 40, 8);

    // The markup is still on the page — this is a manuscript, not a preview.
    assert_eq!(row_text(&buffer, 0).trim_end(), "# 第一章");
    assert_eq!(row_text(&buffer, 1).trim_end(), "那**年**冬天");

    // The hashes are set back and the title is set forward. Set back is a
    // *rung*, not `DIM`: several terminals drop the attribute, and a
    // manuscript whose markup is only told apart by one is not told apart.
    let marker = Some(ink(&config).marker());
    assert_eq!(buffer[(0, 0)].style().fg, marker);
    assert!(buffer[(2, 0)].style().add_modifier.contains(Modifier::BOLD));
    // 那 is prose, 年 is bold, and the asterisks are quiet but present.
    assert!(!buffer[(0, 1)].style().add_modifier.contains(Modifier::BOLD));
    assert_eq!(buffer[(2, 1)].style().fg, marker);
    assert!(buffer[(4, 1)].style().add_modifier.contains(Modifier::BOLD));

    // Turning it off leaves the text alone.
    editor.set_render(yumete_core::editor::Render::Off);
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(buffer[(0, 0)].style().fg, ink(&config).page().fg);
}

#[test]
fn 所見即所得_takes_the_markup_off_except_under_the_cursor() {
    let mut editor = editor_with("那**年**冬**天**");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;

    // Source mode: the file is what is on the page.
    let buffer = render(&editor, &config, 40, 6);
    assert_eq!(row_text(&buffer, 0).trim_end(), "那**年**冬**天**");

    // 所見即所得 with the cursor at the start: all of it comes off.
    editor.execute(":render full").unwrap();
    for c in "gg".chars() {
        editor.on_key(Key::Char(c));
    }
    let buffer = render(&editor, &config, 40, 6);
    assert_eq!(row_text(&buffer, 0).trim_end(), "那年冬天");

    // Move into the first construct and it — and only it — is shown whole,
    // which is what lets it be edited at all.
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Char('l'));
    let buffer = render(&editor, &config, 40, 6);
    assert_eq!(row_text(&buffer, 0).trim_end(), "那**年**冬天");

    // …and back to source on demand.
    editor.execute(":render basic").unwrap();
    let buffer = render(&editor, &config, 40, 6);
    assert_eq!(row_text(&buffer, 0).trim_end(), "那**年**冬**天**");
}

#[test]
fn a_row_holds_what_fits_on_the_screen_not_what_fits_in_the_source() {
    // A row's worth of hidden markup does not take a row of its own: that
    // would draw as a blank line in the middle of a paragraph — and the
    // page would repaint completely as the cursor moved onto it.
    let mut editor =
        editor_with("見[附錄](https://example.com/a/very/long/target/path/goes/on)後天冬");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    editor.execute(":render full").unwrap();
    for c in "gg".chars() {
        editor.on_key(Key::Char(c));
    }

    let buffer = render_wrapped(&mut editor, &config, 30, 8);
    // What the reader sees is one short line, and nothing after it.
    assert_eq!(row_text(&buffer, 0).trim_end(), "見附錄後天冬");
    assert_eq!(
        row_text(&buffer, 1).trim_end(),
        "",
        "no blank row in between"
    );
}

#[test]
fn the_caret_sits_where_the_writing_is_not_where_the_source_is() {
    let mut editor = editor_with("那**年**冬天");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    editor.execute(":render full").unwrap();
    // Onto 天, clear of the construct whose markup has come off. (Standing
    // *on* the construct's own boundary keeps it open, which is what stops
    // the line flickering as the cursor leaves it.)
    for c in "gg".chars() {
        editor.on_key(Key::Char(c));
    }
    for _ in 0..7 {
        editor.on_key(Key::Char('l'));
    }
    editor.on_key(Key::Char('i'));

    let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut viewport, None))
        .unwrap();
    let at = caret_of(&mut terminal, &config);
    // 那年冬 is six cells; the four asterisks took their columns with them.
    assert_eq!(at.x, 6, "the caret followed the markup off the page");
}

#[test]
fn nothing_is_markup_inside_a_fence() {
    // What is written in a code block is written verbatim. Colouring `**`
    // there — let alone taking it off the page — misreports the file.
    let mut editor = editor_with("那年\n```\nlet a = **b**;\n```\n冬天");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;

    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(row_text(&buffer, 2).trim_end(), "let a = **b**;");
    let bold = (0..40).any(|x| buffer[(x, 2)].style().add_modifier.contains(Modifier::BOLD));
    assert!(!bold, "code is not emphasis");

    // …and 所見即所得 leaves it alone too.
    editor.execute(":render full").unwrap();
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(row_text(&buffer, 2).trim_end(), "let a = **b**;");
}

#[test]
fn the_word_overlay_is_the_quietest_layer() {
    // A `==highlight==` exists *to be* a ground; the word tint must not rub
    // it out, nor a container's colour.
    let mut editor = editor_with("那==年==冬");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = true;
    let buffer = render(&editor, &config, 40, 6);

    // 年 is at cell 6 (那 + the two `=`), and keeps the highlight's ground.
    let highlight = (0..40)
        .map(|x| buffer[(x, 0)].style().bg)
        .find(|bg| *bg == Some(ink(&config).wash()));
    assert!(highlight.is_some(), "the word tint erased the highlight");
}

/// Feature #249. Two sides, told apart by the ground under them — and the
/// markers in 朱, because an unresolved conflict is 這裏不對.
#[test]
fn the_two_sides_of_a_merge_are_two_grounds() {
    let mut editor =
        editor_with("第一段\n<<<<<<< HEAD\n我方寫的\n=======\n他方寫的\n>>>>>>> 枝\n最後一段");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    let buffer = render(&editor, &config, 40, 10);

    // Warning: **Past the caret** — see `ground_at`.
    let prose = ground_at(&buffer, &config, 0, 0);
    let ours = ground_at(&buffer, &config, 0, 2);
    let theirs = ground_at(&buffer, &config, 0, 4);
    assert_ne!(ours, prose, "our side sits on a ground of its own");
    assert_ne!(theirs, prose, "and so does theirs");
    assert_ne!(ours, theirs, "which is the whole point of drawing them");
    assert_eq!(
        ground_at(&buffer, &config, 38, 4),
        theirs,
        "all the way across"
    );
    assert_eq!(
        buffer[(0, 6)].style().bg,
        prose,
        "and it ends where it says"
    );

    // The markers are 朱 — the one thing on the page that says 這裏不對.
    assert_eq!(buffer[(0, 1)].style().fg, Some(ink(&config).mark()));
    assert_eq!(buffer[(0, 5)].style().fg, Some(ink(&config).mark()));

    // Under 所見即所得 the seven brackets come off and the branch stays,
    // the way a heading keeps its words and loses its hashes.
    editor.execute(":render full").unwrap();
    let buffer = render(&editor, &config, 40, 10);
    assert_eq!(row_text(&buffer, 1).trim_end(), "HEAD");
    assert_eq!(row_text(&buffer, 3).trim_end(), "");
    assert_eq!(row_text(&buffer, 5).trim_end(), "枝");
    assert_eq!(row_text(&buffer, 2).trim_end(), "我方寫的");
}

#[test]
fn a_block_grounds_the_whole_row_and_the_runs_keep_their_weight() {
    let mut editor = editor_with("那年\n::: warning 小心\n這裏有**伏筆**\n:::\n冬天");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    let buffer = render(&editor, &config, 40, 8);

    // Prose is on the page's own ground; the container is on its own, and
    // that ground runs the width of the row, not just under the words.
    // Warning: **Read the grounds past the caret** — its block is painted into
    // the page, so the cell it stands on carries the block's ground and not
    // the row's.
    let prose = ground_at(&buffer, &config, 0, 0);
    let aside = ground_at(&buffer, &config, 0, 2);
    assert_ne!(aside, prose, "the container has a ground of its own");
    assert_eq!(
        ground_at(&buffer, &config, 38, 2),
        aside,
        "all the way across"
    );
    assert_eq!(
        ground_at(&buffer, &config, 0, 4),
        prose,
        "and it ends where it says"
    );

    // A bold word inside it keeps its bold *and* takes the ground.
    let bold = (0..40)
        .map(|x| buffer[(x, 2)].style())
        .find(|s| s.add_modifier.contains(Modifier::BOLD));
    assert_eq!(
        bold.map(|s| s.bg),
        Some(aside),
        "both, not one or the other"
    );

    // And with the colouring off, none of it applies.
    editor.set_render(yumete_core::editor::Render::Off);
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(buffer[(0, 2)].style().bg, prose);
}

/// **A table is a block, and blocks have a ground** (#270).
#[test]
fn a_table_in_a_chapter_has_a_ground_of_its_own() {
    let mut editor = editor_with("那年冬天\n| 字 | 碼 |\n| --- | --- |\n| 天 | ab |\n山下起了雪");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    let buffer = render(&editor, &config, 40, 8);

    // Warning: **Past the caret** — see `ground_at`.
    let prose = ground_at(&buffer, &config, 0, 0);
    // **Two grounds, and one of them is the page** (#480, #486). The body
    // alternates so one row's cells can be told from the next's when a cell
    // wraps; the header and the `---` under it are one thing and take the
    // page, because the header is told apart by its **ink**.
    assert_eq!(
        ground_at(&buffer, &config, 0, 1),
        prose,
        "the header is not banded"
    );
    assert_eq!(buffer[(0, 2)].style().bg, prose, "…nor the rule under it");
    assert_ne!(buffer[(0, 3)].style().bg, prose, "the body is");
    let ink = ink(&config);
    assert_eq!(
        buffer[(2, 1)].style().fg,
        Some(ink.gold()),
        "the header is 金"
    );
    assert_ne!(
        buffer[(2, 3)].style().fg,
        Some(ink.gold()),
        "a body row is not"
    );
    // **And the ground stops where the table does** (#460): a table is a
    // shape *on* the page with a width of its own, not a block *of* the
    // page taking the window's.
    assert_eq!(
        buffer[(38, 1)].style().bg,
        prose,
        "the band must not run past the last `|`"
    );
    assert_eq!(
        buffer[(0, 4)].style().bg,
        prose,
        "and it ends where it ends"
    );

    // With the colouring off it is prose again, like every other block.
    editor.set_render(yumete_core::editor::Render::Off);
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(buffer[(0, 1)].style().bg, prose);
}

#[test]
fn a_note_to_oneself_is_set_back_but_never_hidden() {
    let mut editor = editor_with("寫到這裏 %%這句再想想%%");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    let buffer = render(&editor, &config, 40, 8);
    // Still on the page — a note you cannot see is a note you will not act
    // on — and set apart from the writing around it.
    assert!(row_text(&buffer, 0).contains("這句再想想"));
    let prose = buffer[(0, 0)].style().fg;
    let aside = (0..40)
        .map(|x| buffer[(x, 0)].style().fg)
        .find(|fg| *fg != prose);
    assert!(
        aside.is_some(),
        "a note reads as a note, not as the writing"
    );
}

#[test]
fn a_selection_keeps_the_weight_of_what_it_covers() {
    // Three layers that compose: Markdown sets the ink and the weight, the
    // selection sets the ground. Not an if/else where one wins, or a bold
    // word inside a selection would lose its bold.
    let mut editor = editor_with("那**年**冬天");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    editor.on_key(Key::Char('%'));
    let buffer = render(&editor, &config, 40, 8);

    let cell = buffer[(4, 0)].style();
    assert_eq!(cell.bg, Some(ink(&config).selection()), "selected");
    assert!(cell.add_modifier.contains(Modifier::BOLD), "and still bold");
}

#[test]
fn a_word_split_by_a_wrap_keeps_one_colour() {
    let mut editor = Editor::new();
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_segmenter(Box::new(DictionarySegmenter::from_text(
        "那年 10\n冬天 10\n下雪 10\n以後 10\n",
        0,
    )));
    editor
        .current_buffer_mut()
        .insert(0, "那年冬天下雪以後")
        .expect("the fixture buffer is writable");
    editor.set_segmentation_visible(true);
    let mut config = wrap_config();
    config.editor.show_segmentation = true;
    // 出廠是 ink 了（#456）；這一條驗的是 tint，所以明說。
    editor.set_word_mark(yumete_cjk::WordMark::Tint);
    // Width 8 puts the wrap inside 冬天 — er, between 年 and 冬.
    let buf = render_wrapped(&mut editor, &config, 8, 5);

    // Whatever the words are, the alternation must not restart on the
    // second row: the first word of row two carries on from row one.
    let colour_at = |x: u16, y: u16| buf[(x, y)].style().bg;
    assert_ne!(colour_at(0, 0), colour_at(4, 0), "两个相邻的词应当颜色不同");
    assert_eq!(colour_at(4, 0), colour_at(4, 1), "颜色在折行处重新开始了");
}

// ---- 配對的那一半 --------------------------------------------------

/// **正文那幾行**上有幾格是金的，連它們畫的是什麼字一起報。
///
/// Warning: **只數 `rows` 那幾行。** 狀態欄那個 `NOR` 本來就是金的（模式那一格），
/// 整頁一起數的話「只有一格」永遠是假的。
fn gold_cells(
    buffer: &ratatui::buffer::Buffer,
    ink: crate::theme::Palette,
    rows: u16,
) -> Vec<(u16, u16, String)> {
    let gold = ink.gold();
    let mut found = Vec::new();
    for y in 0..rows.min(buffer.area.height) {
        for x in 0..buffer.area.width {
            if buffer[(x, y)].style().fg == Some(gold) {
                found.push((x, y, at(buffer, x, y)));
            }
        }
    }
    found
}

/// 一份只有括號、沒有別的記號的稿子，光標坐在第 `steps` 格上。
fn on_a_bracket(text: &str, steps: usize) -> (Editor, Config) {
    let mut editor = editor_with(text);
    for _ in 0..steps {
        editor.on_key(Key::Char('l'));
    }
    let mut config = Config::default();
    // 號碼欄、分詞、折疊標誌都會自己拿金的那一格或者佔掉座標——這一條只驗
    // 括號那一格。
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    (editor, config)
}

/// **光標停在括號上，另一半那一格是金的——而且只有那一格。**
///
/// 照 helix（`highlight_focused_view_elements`，主題鍵 `ui.cursor.match`）：
/// **只點遠那一半**。近那一半底下坐着光標自己那個反白塊，兩塊反白讀起來是兩
/// 個光標。vim 的 matchparen 與 VS Code 都點兩半，我們不。
#[test]
fn the_far_half_of_the_pair_is_the_only_gold_cell() {
    // 他說（不）了——`（` 在第 2 格，`）` 在第 4 格，一個漢字兩欄。
    let (editor, config) = on_a_bracket("他說（不）了", 2);
    let ink = ink(&config);
    let buffer = render(&editor, &config, 40, 6);
    let gold = gold_cells(&buffer, ink, 4);
    assert_eq!(gold.len(), 1, "一格，不是兩格也不是零格：{gold:?}");
    assert_eq!(gold[0].2, "）", "金的那一格畫的是閉的那一半：{gold:?}");
    // 遠那一半纔是金的：近那一半（光標底下那個 `（`）照舊。
    assert_ne!(gold[0].0, 4, "不是光標底下那一格：{gold:?}");

    // 從閉的那一半往回數，答的是開的那一半。
    let (editor, config) = on_a_bracket("他說（不）了", 4);
    let buffer = render(&editor, &config, 40, 6);
    let gold = gold_cells(&buffer, ink, 4);
    assert_eq!(gold.len(), 1, "還是一格：{gold:?}");
    assert_eq!(gold[0].2, "（", "金的那一格畫的是開的那一半：{gold:?}");
}

/// **光標不在括號上，整頁一格金的都沒有。** 這一條是上面那一條的另一半：
/// 沒有這一句，一頁上本來就有的金（折疊標誌、格子兩道豎線）會讓上面那條恆真。
#[test]
fn an_ordinary_character_lights_nothing_up() {
    // 光標坐在「不」上——括號裏面，不是括號本身。
    let (editor, config) = on_a_bracket("他說（不）了", 3);
    let buffer = render(&editor, &config, 40, 6);
    let gold = gold_cells(&buffer, ink(&config), 4);
    assert!(gold.is_empty(), "一格都不該有：{gold:?}");
}

/// **竪排那一頁同形。** 同一份稿子換個版面不該少一個記號。
#[test]
fn the_vertical_page_lights_the_far_half_too() {
    let (mut editor, _) = on_a_bracket("他說（不）了", 2);
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 40, 12);
    let gold = gold_cells(&buffer, ink(&config), 10);
    assert_eq!(gold.len(), 1, "一格，不是兩格也不是零格：{gold:?}");
    // 竪排把括號換成竪着的那一式（`）` → `︶`，U+FE36），所以對的是那一個。
    assert_eq!(
        gold[0].2, "\u{fe36}",
        "金的那一格畫的是閉的那一半：{gold:?}"
    );
}

/// **One Dark's code and Markdown are One Dark Pro's, value for value**,
/// and a mark takes the colour of what it marks.
#[test]
fn one_dark_paints_code_and_markdown_as_one_dark_pro_does() {
    use yumete_core::code::Token;
    use yumete_core::markdown::{spans, Kind};
    let theme = yumete_config::ThemeConfig::named("one-dark").expect("one-dark");
    let ink = crate::theme::Palette::of_theme(&theme, true);
    let rgb = |hex: u32| Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let token = |t| markup_style(Kind::Token(t), ink).fg;
    assert_eq!(token(Token::Keyword), Some(rgb(0xC6_78_DD)));
    assert_eq!(token(Token::BuiltinFunction), Some(rgb(0x56_B6_C2)));
    assert_eq!(token(Token::Function), Some(rgb(0x61_AF_EF)));
    assert_eq!(token(Token::Plain), Some(rgb(0xAB_B2_BF)));
    assert_eq!(token(Token::Property), Some(rgb(0xE0_6C_75)));

    let line = "**b** [t](u)";
    let all = spans(line);
    let at = |i: usize| {
        let span = all
            .iter()
            .filter(|s| s.start <= i && i < s.end)
            .max_by_key(|s| s.start)
            .unwrap();
        markup_style_in(span, &all, line.chars().nth(i), ink).fg
    };
    assert_eq!(at(0), Some(rgb(0xD1_9A_66)), "`**` is bold's colour");
    assert_eq!(at(2), Some(rgb(0xD1_9A_66)));
    assert_eq!(at(6), Some(rgb(0xE0_6C_75)), "`[` is red");
    assert_eq!(at(7), Some(rgb(0x61_AF_EF)), "the link's text is blue");
    assert_eq!(at(10), Some(rgb(0xC6_78_DD)), "the address is purple");
    assert_eq!(at(11), Some(rgb(0xE0_6C_75)), "`)` is red");
    // This editor's own theme sets every mark back in one grey.
    let own = crate::theme::Palette::of_theme(&yumete_config::ThemeConfig::default(), true);
    let mark = all.iter().find(|s| s.kind == Kind::Marker).unwrap();
    assert_eq!(
        markup_style_in(mark, &all, Some('*'), own),
        markup_style(Kind::Marker, own)
    );
}

/// The colour the innermost run gives character `i` of `line`, as the page
/// draws it.
fn prose_fg(line: &str, i: usize, ink: crate::theme::Palette) -> Option<Color> {
    let all = yumete_core::markdown::spans(line);
    let span = all
        .iter()
        .filter(|s| s.start <= i && i < s.end)
        .max_by_key(|s| s.start)?;
    markup_style_at(span, &all, i, line.chars().nth(i), ink).fg
}

/// **A 雙行夾注 reads as a note**: its words in the aside's ink, a step
/// back from the text and forward of the markup round them, and upright.
#[test]
fn a_note_in_the_line_is_in_the_ink_of_an_aside() {
    let ink = crate::theme::Palette::of_theme(&yumete_config::ThemeConfig::default(), true);
    let line = "習之[時者]{.jiazhu}不亦";
    assert_eq!(prose_fg(line, 0, ink), None, "the text is the page's ink");
    assert_eq!(prose_fg(line, 3, ink), Some(ink.quiet()));
    assert_eq!(prose_fg(line, 2, ink), Some(ink.marker()));
    assert_eq!(prose_fg(line, 6, ink), Some(ink.marker()));
    assert_ne!(ink.quiet(), ink.marker());
    assert_ne!(ink.quiet(), ink.text());
    assert!(!markup_style(yumete_core::markdown::Kind::Jiazhu, ink)
        .add_modifier
        .contains(Modifier::ITALIC));
}

/// OKLab, for asking how far apart two colours look.
fn oklab(c: Color) -> (f64, f64, f64) {
    let Color::Rgb(r, g, b) = c else {
        panic!("not rgb")
    };
    let lin = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    (
        0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    )
}

/// **墨香 colours bold and italic**: a deep rose and a pale
/// one, bold-italic the bold's, in both moods — and none of them may be
/// mistaken for 朱, which only ever means wrong.
#[test]
fn ink_colours_bold_and_italic_apart_from_its_red() {
    let rgb = |(r, g, b): (u8, u8, u8)| Color::Rgb(r, g, b);
    let theme = yumete_config::ThemeConfig::default();
    for (dark, prose) in [
        (true, yumete_config::INK_PROSE_DARK),
        (false, yumete_config::INK_PROSE_LIGHT),
    ] {
        let ink = crate::theme::Palette::of_theme(&theme, dark);
        let line = "**b** *i* ***x*** **a *y* c**";
        assert_eq!(
            prose_fg(line, 2, ink),
            Some(rgb(prose.bold)),
            "bold, dark={dark}"
        );
        assert_eq!(
            prose_fg(line, 7, ink),
            Some(rgb(prose.italic)),
            "italic, dark={dark}"
        );
        assert_eq!(
            prose_fg(line, 13, ink),
            Some(rgb(prose.bold_italic)),
            "***x***, dark={dark}"
        );
        assert_eq!(
            prose_fg(line, 23, ink),
            Some(rgb(prose.bold_italic)),
            "*y* in bold, dark={dark}"
        );
        assert_eq!(
            prose_fg(line, 20, ink),
            Some(rgb(prose.bold)),
            "the bold around it, dark={dark}"
        );
        assert_eq!(
            prose_fg(line, 0, ink),
            Some(ink.marker()),
            "`**` stays grey, dark={dark}"
        );
        assert_ne!(prose.bold, prose.italic, "two pinks, dark={dark}");
        // Hue and distance from 朱: the measured floor is 22° and ΔE 0.10.
        let red = oklab(ink.mark());
        for pink in [prose.bold, prose.italic, prose.bold_italic] {
            let p = oklab(rgb(pink));
            let de = ((p.0 - red.0).powi(2) + (p.1 - red.1).powi(2) + (p.2 - red.2).powi(2)).sqrt();
            let hue = |c: (f64, f64, f64)| c.2.atan2(c.1).to_degrees().rem_euclid(360.0);
            let apart = (hue(p) - hue(red)).abs();
            let apart = apart.min(360.0 - apart);
            assert!(de >= 0.10, "{pink:?} is ΔE {de:.3} from 朱, dark={dark}");
            assert!(
                apart >= 20.0,
                "{pink:?} is {apart:.0}° from 朱, dark={dark}"
            );
        }
    }
}

/// **Each heading level has its own colour in 墨香**, and the
/// `#`s stay grey: their count already says the level.
#[test]
fn ink_colours_each_heading_level() {
    use yumete_core::markdown::{spans, Kind};
    let rgb = |(r, g, b): (u8, u8, u8)| Color::Rgb(r, g, b);
    for (dark, prose) in [
        (true, yumete_config::INK_PROSE_DARK),
        (false, yumete_config::INK_PROSE_LIGHT),
    ] {
        let ink = crate::theme::Palette::of_theme(&yumete_config::ThemeConfig::default(), dark);
        for level in 1..=6 {
            let line = format!("{} 標題", "#".repeat(level));
            let all = spans(&line);
            let text = all
                .iter()
                .find(|s| s.kind == Kind::Heading)
                .expect("a heading");
            let mark = all
                .iter()
                .find(|s| s.kind == Kind::HeadingMark)
                .expect("its #s");
            let style = markup_style_in(text, &all, Some('標'), ink);
            assert_eq!(
                style.fg,
                Some(rgb(prose.headings[level - 1])),
                "level {level}, dark={dark}"
            );
            assert!(style.add_modifier.contains(Modifier::BOLD));
            assert_eq!(
                markup_style_in(mark, &all, Some('#'), ink).fg,
                Some(ink.marker())
            );
        }
        assert_ne!(prose.headings[0], prose.headings[1]);
        assert_ne!(prose.headings[1], prose.headings[2]);
    }
}

/// A Typst manuscript with `text` in it, for its colours.
fn typst_editor(text: &str) -> Editor {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, text)
        .expect("the fixture buffer is writable");
    editor.set_syntax(yumete_core::syntax::Syntax::Typst);
    editor
}

/// The ink of char `at` when `runs` are laid on in order, as the page does.
fn laid_ink(
    runs: &[yumete_core::markdown::Span],
    at: usize,
    ink: crate::theme::Palette,
) -> Option<Color> {
    runs.iter()
        .filter(|r| r.start <= at && at < r.end)
        .fold(Style::default(), |style, r| {
            style.patch(markup_style_at(r, runs, at, None, ink))
        })
        .fg
}

/// **Typst's code is read as code, by its grammar tree**: a keyword, a
/// call, a string, a number with its unit, a comment — not one purple.
#[test]
fn typst_code_is_coloured_by_its_tree() {
    use yumete_core::code::Token;
    use yumete_core::markdown::Kind;
    let editor = typst_editor("#let price = 42 // 每斤\n#set page(paper: \"a5\", margin: 2cm)\n");
    let ink = crate::theme::Palette::of_theme(&yumete_config::ThemeConfig::default(), true);
    let runs = tree_colours(&editor, 0, ink).expect("墨香 reads the tree");
    assert_eq!(
        laid_ink(&runs, 0, ink),
        Some(ink.purple()),
        "#let is a keyword"
    );
    assert_eq!(
        laid_ink(&runs, 13, ink),
        Some(ink.orange()),
        "42 is a number"
    );
    assert_eq!(
        laid_ink(&runs, 16, ink),
        markup_style(Kind::Token(Token::Comment), ink).fg,
        "the comment is grey"
    );
    let runs = tree_colours(&editor, 1, ink).expect("墨香 reads the tree");
    assert_eq!(laid_ink(&runs, 5, ink), Some(ink.azure()), "page is called");
    assert_eq!(
        laid_ink(&runs, 10, ink),
        Some(ink.text()),
        "paper names an argument"
    );
    assert_eq!(laid_ink(&runs, 17, ink), Some(ink.green()), "the string");
    assert_eq!(
        laid_ink(&runs, 31, ink),
        Some(ink.orange()),
        "2cm, with its unit"
    );
}

/// **A theme that sets no prose colours is left alone**: the
/// borrowed ones keep their tables, `bw` and `morandi` their weight alone,
/// and none of them reads Typst code as tokens.
#[test]
fn themes_without_prose_colours_are_unchanged() {
    use yumete_core::markdown::Kind;
    let names = [
        "one-dark",
        "github",
        "monokai",
        "dracula",
        "tokyo-night",
        "catppuccin",
        "gruvbox",
        "bw",
        "morandi",
    ];
    for name in names {
        let theme = yumete_config::ThemeConfig::named(name).expect(name);
        assert_eq!(
            (theme.prose_dark, theme.prose_light),
            (None, None),
            "{name}"
        );
        let typst = typst_editor("#let x = 1\n");
        for dark in [true, false] {
            let ink = crate::theme::Palette::of_theme(&theme, dark);
            let line = "**b** *i* ***x***";
            let all = yumete_core::markdown::spans(line);
            for i in [2, 7, 13] {
                let span = all
                    .iter()
                    .filter(|s| s.start <= i && i < s.end)
                    .max_by_key(|s| s.start)
                    .unwrap();
                assert_eq!(
                    markup_style_at(span, &all, i, line.chars().nth(i), ink),
                    markup_style_in(span, &all, line.chars().nth(i), ink),
                    "{name}, dark={dark}, char {i}"
                );
            }
            assert!(tree_colours(&typst, 0, ink).is_none(), "{name}");
        }
    }
    // bw and morandi still mark bold by weight alone.
    for name in ["bw", "morandi"] {
        let ink = crate::theme::Palette::of_theme(
            &yumete_config::ThemeConfig::named(name).unwrap(),
            true,
        );
        assert_eq!(markup_style(Kind::Strong, ink).fg, None, "{name}");
        assert_eq!(markup_style(Kind::Emphasis, ink).fg, None, "{name}");
    }
}

/// **GitHub has a table for each mood**: the same keyword,
/// GitHub's dark red on the dark page and its light red on the light one.
#[test]
fn github_paints_each_mood_with_its_own_table() {
    use yumete_core::code::Token;
    use yumete_core::markdown::Kind;
    let theme = yumete_config::ThemeConfig::named("github").expect("github");
    let rgb = |hex: u32| Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let dark = crate::theme::Palette::of_theme(&theme, true);
    let light = crate::theme::Palette::of_theme(&theme, false);
    let token = |ink, t| markup_style(Kind::Token(t), ink).fg;
    assert_eq!(token(dark, Token::Keyword), Some(rgb(0xFF_7B_72)));
    assert_eq!(token(light, Token::Keyword), Some(rgb(0xCF_22_2E)));
    assert_eq!(token(light, Token::Function), Some(rgb(0x82_50_DF)));
    assert_eq!(
        token(light, Token::Plain),
        Some(rgb(0x1F_23_28)),
        "a name stays the text"
    );
    assert_eq!(light.paper(), Color::Rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(markup_style(Kind::Heading, dark).fg, Some(rgb(0x79_C0_FF)));
}

/// **Monokai is VS Code's**: pink keywords and operators,
/// cyan italic types, purple numbers, and a list item yellow as a whole.
#[test]
fn monokai_paints_what_vs_code_paints() {
    use yumete_core::code::Token;
    use yumete_core::markdown::{Block, Kind};
    let theme = yumete_config::ThemeConfig::named("monokai").expect("monokai");
    let ink = crate::theme::Palette::of_theme(&theme, true);
    let rgb = |hex: u32| Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let token = |t| markup_style(Kind::Token(t), ink);
    assert_eq!(token(Token::Keyword).fg, Some(rgb(0xF9_26_72)));
    assert_eq!(token(Token::Operator).fg, Some(rgb(0xF9_26_72)));
    assert_eq!(token(Token::Number).fg, Some(rgb(0xAE_81_FF)));
    assert_eq!(token(Token::Type).fg, Some(rgb(0x66_D9_EF)));
    assert!(token(Token::Type).add_modifier.contains(Modifier::ITALIC));
    assert!(!token(Token::Comment)
        .add_modifier
        .contains(Modifier::ITALIC));
    let item = block_style(Block::Item { task: None }, ink).and_then(|s| s.fg);
    assert_eq!(item, Some(rgb(0xE6_DB_74)));
}

/// **Dracula is Dracula's**: italic `self`, attributes and
/// quotations, a cyan `>` over yellow words.
#[test]
fn dracula_paints_what_dracula_paints() {
    use yumete_core::code::Token;
    use yumete_core::markdown::{Block, Kind};
    let theme = yumete_config::ThemeConfig::named("dracula").expect("dracula");
    let ink = crate::theme::Palette::of_theme(&theme, true);
    let rgb = |hex: u32| Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let token = |t| markup_style(Kind::Token(t), ink);
    assert_eq!(token(Token::Function).fg, Some(rgb(0x50_FA_7B)));
    assert_eq!(token(Token::Builtin).fg, Some(rgb(0xBD_93_F9)));
    assert!(token(Token::Builtin)
        .add_modifier
        .contains(Modifier::ITALIC));
    assert!(token(Token::Attribute)
        .add_modifier
        .contains(Modifier::ITALIC));
    assert!(!token(Token::BuiltinFunction)
        .add_modifier
        .contains(Modifier::ITALIC));
    let quote = block_style(Block::Quote { inside: None }, ink).unwrap();
    assert_eq!(quote.fg, Some(rgb(0xF1_FA_8C)));
    assert!(quote.add_modifier.contains(Modifier::ITALIC));
}

/// **Tokyo Night colours each heading level**: `#` cyan,
/// `###` blue, `######` grey, the marks with their titles. Names in code
/// are `#C0CAF5`, a step brighter than the text, and a backtick is the
/// punctuation cyan.
#[test]
fn tokyo_night_fades_its_headings_by_level() {
    use yumete_core::code::Token;
    use yumete_core::markdown::{spans, Kind};
    let theme = yumete_config::ThemeConfig::named("tokyo-night").expect("tokyo-night");
    let rgb = |hex: u32| Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let dark = crate::theme::Palette::of_theme(&theme, true);
    let at = |ink, line: &str, i: usize| {
        let all = spans(line);
        let span = all
            .iter()
            .filter(|s| s.start <= i && i < s.end)
            .max_by_key(|s| s.start)
            .unwrap();
        markup_style_in(span, &all, line.chars().nth(i), ink)
    };
    assert_eq!(at(dark, "# a", 0).fg, Some(rgb(0x89_DD_FF)));
    assert_eq!(at(dark, "# a", 2).fg, Some(rgb(0x89_DD_FF)));
    assert!(at(dark, "# a", 2).add_modifier.contains(Modifier::BOLD));
    assert_eq!(at(dark, "### a", 4).fg, Some(rgb(0x7A_A2_F7)));
    assert_eq!(at(dark, "###### a", 0).fg, Some(rgb(0x74_7C_A1)));
    assert_eq!(at(dark, "## a", 3).fg, Some(rgb(0x61_BD_F2)));
    assert_eq!(
        at(dark, "`c`", 0).fg,
        Some(rgb(0x89_DD_FF)),
        "a backtick is punctuation"
    );
    let token = |ink, t| markup_style(Kind::Token(t), ink).fg;
    assert_eq!(
        token(dark, Token::Plain),
        Some(rgb(0xC0_CA_F5)),
        "a name is `variable`'s"
    );
    assert_eq!(token(dark, Token::Keyword), Some(rgb(0xBB_9A_F7)));
    assert_eq!(dark.text(), Color::Rgb(0xA9, 0xB1, 0xD6));
}

/// **Catppuccin draws its functions italic, and each flavour is its own
/// table**: Mocha in a dark mood, Latte in a light one.
#[test]
fn catppuccin_leans_its_functions_in_both_flavours() {
    use yumete_core::code::Token;
    use yumete_core::markdown::{spans, Kind};
    let theme = yumete_config::ThemeConfig::named("catppuccin").expect("catppuccin");
    let rgb = |hex: u32| Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let mocha = crate::theme::Palette::of_theme(&theme, true);
    let latte = crate::theme::Palette::of_theme(&theme, false);
    let token = |ink, t| markup_style(Kind::Token(t), ink);
    let function = token(mocha, Token::Function);
    assert_eq!(function.fg, Some(rgb(0x89_B4_FA)));
    assert!(function.add_modifier.contains(Modifier::ITALIC));
    assert!(token(mocha, Token::BuiltinFunction)
        .add_modifier
        .contains(Modifier::ITALIC));
    assert!(!token(mocha, Token::Keyword)
        .add_modifier
        .contains(Modifier::ITALIC));
    assert_eq!(token(latte, Token::Function).fg, Some(rgb(0x1E_66_F5)));
    assert_eq!(token(latte, Token::Keyword).fg, Some(rgb(0x88_39_EF)));
    let at = |ink, line: &str, i: usize| {
        let all = spans(line);
        let span = all
            .iter()
            .filter(|s| s.start <= i && i < s.end)
            .max_by_key(|s| s.start)
            .unwrap();
        markup_style_in(span, &all, line.chars().nth(i), ink)
    };
    assert_eq!(at(mocha, "# a", 2).fg, Some(rgb(0xF3_8B_A8)));
    assert_eq!(at(mocha, "#### a", 5).fg, Some(rgb(0xA6_E3_A1)));
    assert_eq!(at(latte, "###### a", 7).fg, Some(rgb(0x72_87_FD)));
    assert_eq!(latte.text(), Color::Rgb(0x4C, 0x4F, 0x69));
    // One Dark's functions stay upright: the flag is per theme.
    let one_dark = yumete_config::ThemeConfig::named("one-dark").expect("one-dark");
    let one_dark = crate::theme::Palette::of_theme(&one_dark, true);
    assert!(!token(one_dark, Token::Function)
        .add_modifier
        .contains(Modifier::ITALIC));
}

/// **Gruvbox's `#`s are punctuation grey at every level**,
/// while the title takes the level's colour.
#[test]
fn gruvbox_greys_its_heading_marks() {
    use yumete_core::markdown::{spans, Kind};
    let theme = yumete_config::ThemeConfig::named("gruvbox").expect("gruvbox");
    let rgb = |hex: u32| Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let dark = crate::theme::Palette::of_theme(&theme, true);
    let light = crate::theme::Palette::of_theme(&theme, false);
    let at = |ink, line: &str, i: usize| {
        let all = spans(line);
        let span = all
            .iter()
            .filter(|s| s.start <= i && i < s.end)
            .max_by_key(|s| s.start)
            .unwrap();
        markup_style_in(span, &all, line.chars().nth(i), ink)
    };
    assert_eq!(at(dark, "# a", 0).fg, Some(rgb(0xA8_99_84)));
    assert_eq!(at(dark, "# a", 2).fg, Some(rgb(0xFB_49_34)));
    assert_eq!(at(dark, "### a", 0).fg, Some(rgb(0xA8_99_84)));
    assert_eq!(at(dark, "### a", 4).fg, Some(rgb(0xFA_BD_2F)));
    assert_eq!(at(light, "## a", 0).fg, Some(rgb(0x7C6F64)));
    assert_eq!(at(light, "## a", 3).fg, Some(rgb(0xAF_3A_03)));
    assert_eq!(
        markup_style(Kind::HeadingMark, dark).fg,
        Some(rgb(0xA8_99_84))
    );
    // Tokyo Night still colours its `#`s with the level.
    let tokyo = yumete_config::ThemeConfig::named("tokyo-night").expect("tokyo-night");
    let tokyo = crate::theme::Palette::of_theme(&tokyo, true);
    assert_eq!(at(tokyo, "## a", 0).fg, Some(rgb(0x61_BD_F2)));
}

#[test]
fn a_list_mark_is_found_where_markdown_puts_one() {
    assert_eq!(list_mark("- a"), Some(0..1));
    assert_eq!(list_mark("  12. a"), Some(2..5));
    assert_eq!(list_mark("3) a"), Some(0..2));
    assert_eq!(list_mark("-a"), None);
    assert_eq!(list_mark("1999 was"), None);
}

/// **Inline code's backticks take the code's colour**, in
/// Markdown as Typst's highlighter draws a raw span; bold's stars stay
/// markers, and a borrowed theme keeps its own colour for backticks.
#[test]
fn inline_code_s_backticks_are_the_code_s_colour() {
    use yumete_core::markdown::Kind;
    let line = "那 `x` 與 **重**";
    let all = yumete_core::markdown::spans(line);
    let fg = |ink: crate::theme::Palette, at: usize| {
        let span = all
            .iter()
            .filter(|s| s.start <= at && at < s.end)
            .max_by_key(|s| s.start)
            .unwrap();
        markup_style_at(span, &all, at, line.chars().nth(at), ink).fg
    };
    for dark in [true, false] {
        let ink = crate::theme::Palette::of_theme(&yumete_config::ThemeConfig::default(), dark);
        assert_eq!(
            fg(ink, 2),
            markup_style(Kind::Code, ink).fg,
            "the opening backtick"
        );
        assert_eq!(
            fg(ink, 4),
            markup_style(Kind::Code, ink).fg,
            "the closing one"
        );
        assert_eq!(fg(ink, 3), markup_style(Kind::Code, ink).fg, "and the code");
        assert_eq!(fg(ink, 8), Some(ink.marker()), "a star is still a marker");
    }
    let theme = yumete_config::ThemeConfig::named("one-dark").expect("one-dark");
    let ink = crate::theme::Palette::of_theme(&theme, true);
    assert_eq!(
        fg(ink, 2),
        ink.pinned(|p| p.code_mark),
        "a borrowed theme's own colour"
    );
}

/// `#(1 + 2)` reads as code and a `/* note */` inside a call as a comment,
/// read from the grammar tree.
#[test]
fn typst_tokens_take_an_expression_and_a_block_comment() {
    use yumete_core::code::Token;
    use yumete_core::markdown::Kind;
    let editor = typst_editor("#(1 + 2)\n#let x = 1 /* 註 */ + 2\n");
    let innermost = |line: usize, at: usize| {
        editor
            .typst_colours(line)
            .unwrap()
            .into_iter()
            .rfind(|r| r.start <= at && at < r.end)
            .map(|r| r.kind)
    };
    assert_eq!(
        innermost(0, 0),
        Some(Kind::Token(Token::Punctuation)),
        "the `#` alone"
    );
    assert_eq!(innermost(0, 2), Some(Kind::Token(Token::Number)));
    assert_eq!(innermost(1, 11), Some(Kind::Token(Token::Comment)));
    assert_eq!(
        innermost(1, 17),
        Some(Kind::Token(Token::Comment)),
        "to its `*/`"
    );
    assert_eq!(
        innermost(1, 21),
        Some(Kind::Token(Token::Number)),
        "and code after it"
    );
}
