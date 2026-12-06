//! Readings set beside or over their base, and the meter in the margin.

use super::*;

#[test]
fn a_reading_runs_beside_the_base_it_annotates() {
    let mut editor = editor_with("他<ruby>口<rt>kǒu</rt></ruby>很");
    let config = vertical_config();
    let buffer = render_vertical_ruby(&mut editor, &config, 20, 12);

    // The page steps in one cell so the rightmost 縱 has a reading column.
    assert_eq!(at(&buffer, 17, 0), "他");
    // 口 is centred against its three-character reading, and the markup
    // itself is gone from the page.
    assert_eq!(at(&buffer, 17, 1), " ", "spacing above the base");
    assert_eq!(at(&buffer, 17, 2), "口");
    assert_eq!(at(&buffer, 17, 4), "很");
    // …and the reading runs down the cell to its right.
    let reading: String = (1..4).map(|y| at(&buffer, 19, y)).collect();
    assert_eq!(reading, "kǒu");
    assert!(
        !buffer_text(&buffer).contains("<rt>"),
        "markup must not show"
    );
}

/// With the gap set to zero, only a 縱 that carries a reading pays for the
/// column beside it; the rest sit flush.
#[test]
fn a_zero_gap_reserves_a_column_only_where_a_reading_needs_one() {
    let mut editor = editor_with("甲乙\n<ruby>丙<rt>bǐng</rt></ruby>\n丁戊");
    let mut config = vertical_config();
    config.editor.zong_gap = 0;
    let buffer = render_vertical_ruby(&mut editor, &config, 20, 12);

    // 甲 has no reading, so it sits flush against the right edge.
    assert_eq!(at(&buffer, 18, 0), "甲");
    // 丙 does, so it takes the cell to its right — three cells on, not two.
    // It is centred against its four-character reading, so it sits a row in.
    assert_eq!(at(&buffer, 15, 1), "丙");
    let reading: String = (0..4).map(|y| at(&buffer, 17, y)).collect();
    assert_eq!(reading, "bǐng");
    // 丁 has none, so it follows flush: two cells on from 丙, not three.
    assert_eq!(at(&buffer, 13, 0), "丁");
}

#[test]
fn a_one_cell_gap_is_shared_with_the_reading() {
    // With a gap of one, a reading costs nothing extra: it uses the gap.
    let mut editor = editor_with("甲乙\n<ruby>丙<rt>bǐng</rt></ruby>\n丁戊");
    let mut config = vertical_config();
    // A one-cell gap, which the factory page does not have (`:view-margin`).
    config.editor.zong_gap = 1;
    let buffer = render_vertical_ruby(&mut editor, &config, 20, 12);
    assert_eq!(at(&buffer, 18, 0), "甲");
    // 丙 is centred against its four-character reading, so it sits a row in.
    assert_eq!(at(&buffer, 15, 1), "丙");
    let reading: String = (0..4).map(|y| at(&buffer, 17, y)).collect();
    assert_eq!(reading, "bǐng", "the reading uses the gap, costing nothing");
    // Evenly spaced three cells apart, annotated or not.
    assert_eq!(at(&buffer, 12, 0), "丁");
}

#[test]
fn a_full_width_reading_keeps_the_page_square() {
    // 注音符號 and kana are full-width. Squeezed into the one cell pinyin
    // needs, every 縱 after them walks a column left and the page comes
    // apart into a staircase — and this feature is called 振假名.
    let mut editor =
        editor_with("<ruby>永<rt>ㄩㄥˇ</rt></ruby>和\n<ruby>山<rt>ㄕㄢ</rt></ruby>川\n天地");
    let config = vertical_config();
    let buffer = render_vertical_ruby(&mut editor, &config, 24, 12);

    // Each reading sits in the two cells to the right of its own 縱, and
    // the 縱 that carries one is four cells from the next — two for the
    // text, two for the reading — instead of being walked a column left by
    // a reading that did not fit.
    // A base is centred against its reading, so it may sit a row or two in.
    let cell_of = |c: &str| {
        (0..12)
            .flat_map(|y| (0..24).map(move |x| (x, y)))
            .find(|&(x, y)| at(&buffer, x, y) == c)
    };
    let (first, fy) = cell_of("永").expect("永 is on the page");
    let (second, sy) = cell_of("山").expect("山 is on the page");
    assert_eq!(first - second, 4, "a full-width reading needs two cells");
    // The reading runs down the margin beside its base, one 注音符號 to a
    // row; the base sits against the middle of it.
    assert_eq!(at(&buffer, first + 2, fy), "ㄥ");
    assert_eq!(at(&buffer, second + 2, sy), "ㄕ");
    // …and does not paint over the 縱 to its right.
    assert_eq!(at(&buffer, second, sy), "山");
}

#[test]
fn ruby_off_shows_the_markup_in_the_page() {
    let mut editor = editor_with("<ruby>口<rt>kǒu</rt></ruby>");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 24);
    // The tags take rows of their own, one character each and hung right, so
    // `<ruby>` reads down the 縱 rather than across it.
    let tags: Vec<String> = (0..6).map(|y| at(&buffer, 19, y)).collect();
    assert_eq!(tags, ["<", "r", "u", "b", "y", ">"]);
    // The base is full-width and fills the slot, so it starts at the left.
    assert_eq!(at(&buffer, 18, 6), "口");
}

/// A reader that knows five characters of 春曉 and nothing else.
struct Tones;

impl yumete_cjk::Reader for Tones {
    fn read(&self, word: &str) -> Option<Vec<String>> {
        let mut out = Vec::new();
        for ch in word.chars() {
            out.push(
                match ch {
                    '春' => "chūn",
                    '眠' => "mián",
                    '不' => "bù",
                    '覺' => "jué",
                    '曉' => "xiǎo",
                    _ => return None,
                }
                .to_string(),
            );
        }
        Some(out)
    }

    fn available(&self) -> bool {
        true
    }
}

fn metered(text: &str) -> yumete_core::Editor {
    let mut editor = editor_with(text);
    editor.set_reader(Box::new(Tones));
    editor.execute(":view-meter").unwrap();
    editor
}

/// 平仄 in the 縱書 margin (#247): ○ 平, ● 仄, and a triangle at the 韻腳.
#[test]
fn the_meter_is_written_in_the_margin_beside_the_characters() {
    let mut editor = metered("春眠不覺曉。\n");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 10);
    // Wherever the 縱 landed, the marks are in the cell to its right.
    let x = (0..20u16)
        .find(|&x| at(&buffer, x, 0) == "春")
        .expect("the 縱 is on the page");
    let margin: String = (0..5).map(|y| at(&buffer, x + 2, y)).collect();
    // 春 chūn 平, 眠 mián 平, 不 bù 仄, 覺 jué 平 (入聲 in the rule — see
    // `meter`'s own doc), 曉 xiǎo 仄 and last before 。, so a 韻腳.
    assert_eq!(margin, "○○●○▲");
}

/// The same marks, set horizontally, in the row a reading would have had.
#[test]
fn set_horizontally_the_meter_goes_in_the_row_above_the_line() {
    let mut editor = metered("春眠不覺曉。\n");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    config.editor.show_segmentation = false;
    let buffer = render_wrapped(&mut editor, &config, 30, 8);
    assert!(
        row_text(&buffer, 1).starts_with("春眠不覺曉。"),
        "{:?}",
        row_text(&buffer, 1)
    );
    // One mark per character, each over the character it belongs to — so
    // the marks sit in the odd columns a full-width 漢字 begins at.
    let above = row_text(&buffer, 0);
    let marks: String = above.chars().filter(|c| !c.is_whitespace()).collect();
    assert_eq!(marks, "○○●○▲");
    assert_eq!(at(&buffer, 0, 0), "○", "{above:?}");
}

/// Turned off, the row is not bought at all — a manuscript that is not a
/// poem pays nothing for the mode existing.
#[test]
fn with_the_meter_off_the_page_is_the_page() {
    let mut editor = metered("春眠不覺曉。\n");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    config.editor.show_segmentation = false;
    editor.execute(":view-meter").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 30, 8);
    assert!(row_text(&buffer, 0).starts_with("春眠不覺曉。"));
}

/// With no reader installed there are no tones to draw, and the mode says
/// so rather than drawing an empty margin.
#[test]
fn without_a_reader_the_meter_has_nothing_to_say() {
    let mut editor = editor_with("春眠不覺曉。\n");
    editor.execute(":view-meter").unwrap();
    assert!(editor.status().contains("讀音") || editor.status().contains("reading"));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    config.editor.show_segmentation = false;
    let buffer = render_wrapped(&mut editor, &config, 30, 8);
    assert!(row_text(&buffer, 0).starts_with("春眠不覺曉。"));
}

/// Set vertically the margin is a **cell off every 縱**, and it is bought
/// before a line is asked for its marks. With nothing to fill it the page
/// must not reflow anyway — every 縱 paying for a column that can never
/// hold anything, while the status line says there is no reading table.
#[test]
fn without_a_reader_the_page_does_not_pay_for_the_margin() {
    let config = vertical_config();
    let mut off = editor_with("春眠不覺曉。\n");
    let quiet = render_vertical(&mut off, &config, 20, 10);
    let plain = (0..20u16).find(|&x| at(&quiet, x, 0) == "春");

    let mut on = editor_with("春眠不覺曉。\n");
    on.execute(":view-meter").unwrap();
    assert!(!on.meter_drawn(), "asked for, and not drawable");
    let buffer = render_vertical(&mut on, &config, 20, 10);
    assert_eq!(
        (0..20u16).find(|&x| at(&buffer, x, 0) == "春"),
        plain,
        "the 縱 is where it was"
    );
}

/// 平仄 are read off a **word**, so the segmenter is an input to them —
/// and the answers are kept against a hash of the line's *text*, which
/// does not change when the dictionary does.
///
/// The trigger in the field is the ordinary one: `:view-meter` (on) before the
/// IME has finished loading its dictionary. Without this, the 了 in 為了
/// would stay marked 仄 for the rest of the session — the exact mistake
/// the feature exists to catch.
#[test]
fn a_new_dictionary_takes_the_meter_marks_with_it() {
    let mut editor = editor_with("為了他。\n");
    editor.set_reader(Box::new(Both));
    editor.execute(":view-meter").unwrap();
    // One character at a time: 為 仄, 了 liǎo 仄, 他 平 and the 韻腳.
    let apart = editor.meter_on_line(0);
    assert_eq!(apart.len(), 3, "{apart:?}");

    editor.set_segmenter(Box::new(yumete_cjk::DictionarySegmenter::new(
        [("為了".to_string(), 100i64)],
        1,
    )));
    // 為了 is one word now, and its 了 is 輕聲: no mark at all.
    let joined = editor.meter_on_line(0);
    assert_eq!(joined.len(), 2, "{joined:?}");
}

#[test]
fn a_reading_is_set_over_the_字_it_reads() {
    // 橫排 laid out no readings at all: the markup sat on the page as the
    // characters it is, and `<ruby>韋<rt>wéi</rt></ruby>` is not a word
    // anybody wrote. The 縱書 page has always put it in the margin; here
    // it goes in the row above, over its own base.
    let mut editor = editor_with("那<ruby>韋<rt>wéi</rt></ruby>字。");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let buffer = render_with_ruby(&mut editor, &config, 40, 8);

    // The tags are off the page and the base is not.
    assert_eq!(row_text(&buffer, 1).trim_end(), "那韋字。");
    // …and the reading is above the 字 it reads: 那 is two cells, so 韋
    // begins at cell 2 and so does its reading.
    let reading = row_text(&buffer, 0);
    assert_eq!(reading.trim_end(), "  wéi", "{reading:?}");

    // With no dialect laid out the file is the page again.
    editor.set_ruby(yumete_core::ruby::Dialects::NONE);
    let buffer = render_wrapped(&mut editor, &config, 40, 8);
    assert_eq!(
        row_text(&buffer, 0).trim_end(),
        "那<ruby>韋<rt>wéi</rt></ruby>字。"
    );
}

/// **一個 `Warning: ` 站在前面，注音照樣落在它自己那個字頭上**（#422）。
///
/// `drawn_columns` 是「這個字在第幾格」的唯一答案——注音、列號、一切畫在行**上
/// 面**的東西都問它。它按 `char` 建表（一個字一個欄號），而寬度不許逐字加：
/// `Warning: ` 兩個 `char` 加出來一格，於是它後面每一個注音都往左錯一格。
#[test]
fn a_reading_keeps_its_column_after_a_two_char_glyph() {
    let mut editor = editor_with("\u{26a0}\u{fe0f}<ruby>韋<rt>wéi</rt></ruby>字。");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let buffer = render_with_ruby(&mut editor, &config, 40, 8);

    assert_eq!(
        row_text(&buffer, 1).trim_end(),
        "\u{26a0}\u{fe0f}韋字。",
        "正文"
    );
    // Warning: 佔兩格，所以 韋 從第 2 格起，它的注音也從第 2 格起——和上面那一條
    // 「那韋字。」完全同一個算法，只是把 那 換成了一個兩個 `char` 的字簇。
    let reading = row_text(&buffer, 0);
    assert_eq!(reading.trim_end(), "  wéi", "逐字加會少一格：{reading:?}");
}

#[test]
fn two_readings_in_a_row_both_get_drawn() {
    // 注音 is wider than the 字 it reads, so the second reading wanted to
    // start before the first had finished — and was dropped. On 注音-annotated
    // prose, which is what this feature is *for*, that is most of them.
    let mut editor = editor_with("<ruby>永<rt>ㄩㄥˇ</rt></ruby><ruby>和<rt>ㄏㄜˊ</rt></ruby>九年");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let buffer = render_with_ruby(&mut editor, &config, 40, 8);
    let reading = row_text(&buffer, 0);
    assert!(reading.contains("ㄩㄥˇ"), "{reading:?}");
    assert!(
        reading.contains("ㄏㄜˊ"),
        "the second reading too: {reading:?}"
    );
    assert_eq!(row_text(&buffer, 1).trim_end(), "永和九年");
}

#[test]
fn a_reading_is_not_written_twice_when_the_wrap_cuts_its_word() {
    // 橫排 has no ruby-aware wrap yet, so a group's base can be split
    // across two rows. What must not happen is the *reading* being drawn
    // in full over both halves — two readings of one word, and the second
    // one over characters it does not read.
    let mut editor = editor_with("一二三<ruby>上海<rt>zaonhe</rt></ruby>四五");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let buffer = render_with_ruby(&mut editor, &config, 10, 8);
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| row_text(&buffer, y).trim_end().to_string())
        .collect();
    let times = rows.iter().filter(|r| r.contains("za")).count();
    assert_eq!(times, 1, "one reading, not one per row: {rows:?}");
}

#[test]
fn a_group_reading_is_centred_over_its_word() {
    // JLREQ §3.3.6: a reading of a *word* is centred over the word. Set
    // flush left over a four-square base it points at the first character
    // and reads as a reading of that one 字.
    let mut editor = editor_with("<ruby>上海話<rt>zaonhe</rt></ruby>很好聽");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let buffer = render_with_ruby(&mut editor, &config, 40, 8);
    // The base is six cells wide, the reading six — nothing to centre.
    assert_eq!(row_text(&buffer, 1).trim_end(), "上海話很好聽");
    assert_eq!(
        row_text(&buffer, 0).trim_end(),
        "zaonhe",
        "{:?}",
        row_text(&buffer, 0)
    );

    // A short reading over a wide base is centred: 「zon」 is three cells
    // over six, so it starts one cell in — the half cell an exact centre
    // would want is not a thing a terminal has.
    let mut editor = editor_with("<ruby>上海話<rt>zon</rt></ruby>很好聽");
    let buffer = render_with_ruby(&mut editor, &config, 40, 8);
    assert_eq!(
        row_text(&buffer, 0).trim_end(),
        " zon",
        "{:?}",
        row_text(&buffer, 0)
    );
}

#[test]
fn a_row_with_no_reading_costs_no_row() {
    // The reading row is *per row*, not per page: a paragraph with one
    // annotated 字 in it does not double-space the whole book.
    let mut editor = editor_with("第一行\n第二行<ruby>甲<rt>jiǎ</rt></ruby>\n第三行");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let buffer = render_with_ruby(&mut editor, &config, 40, 8);
    assert_eq!(row_text(&buffer, 0).trim_end(), "第一行");
    assert_eq!(
        row_text(&buffer, 1).trim_end(),
        "      jiǎ",
        "over 甲, six cells in"
    );
    assert_eq!(row_text(&buffer, 2).trim_end(), "第二行甲");
    assert_eq!(row_text(&buffer, 3).trim_end(), "第三行");
}

/// A reading wins the row it is drawn in — **that** row, not the whole
/// paragraph.
///
/// 平仄 and ruby share one screen row and a reading takes it outright
/// (interleaving them per character would leave a 詞譜 column with holes,
/// and a hole reads as 輕聲 rather than as 「something else is written
/// here」). But the question was asked of the *line*: one `<ruby>` at the
/// end of a paragraph deleted the 平仄 from every row of it, including the
/// rows the reading is nowhere near.
#[test]
fn a_reading_takes_its_own_row_from_the_meter_and_no_other() {
    let mut editor = metered("春眠不覺曉春眠不覺曉<ruby>春<rt>ㄔㄨㄣ</rt></ruby>\n");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    config.editor.show_segmentation = false;
    let buffer = render_with_ruby(&mut editor, &config, 12, 10);
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| row_text(&buffer, y).trim_end().to_string())
        .collect();
    assert_eq!(
        rows[0], "○ ○ ● ○ ● ○",
        "the first row keeps its 平仄: {rows:#?}"
    );
    assert_eq!(rows[1], "春眠不覺曉春", "{rows:#?}");
    assert!(
        rows[2].contains('ㄔ'),
        "and the second row its reading: {rows:#?}"
    );
    assert_eq!(rows[3], "眠不覺曉春", "{rows:#?}");
}
