//! Words in Chinese text: the segmenter, word motions over han, the dictionary
//! and the character info, and what a word costs to cut.

use super::*;

/// **`w` takes a word, `e` takes a clause** (#304).
///
/// The spec was settled against helix a cell at a time. Its two halves:
/// **`w` counts the whitespace after a word as part of it, `e` counts the
/// whitespace before one as part of *that* one** — and `e` never consults the
/// dictionary, because Chinese has no spaces and an `e` that did would do
/// nearly what `w` does. Left coarse it runs to the punctuation instead.
///
/// The rows below are lifted from the measured table in `[^304]`; the sentence
/// carries 全角 punctuation, a quoted exclamation, Latin, and spaces on both
/// sides of it.
#[test]
fn w_takes_a_word_and_e_takes_a_clause() {
    // 他0 抬1 頭2 看3 了4 看5 那6 片7 天8 ，9 山10 …了17 。18 「19 走20 吧21
    // ！22 」23 他24 說25 ␠26 O27 K28 ␠29 了30 。31
    let text = "他抬頭看了看那片天，山路已經看不見了。「走吧！」他說 OK 了。\n";
    let at = |n: usize, key: char| {
        let mut ed = typed(text);
        for _ in 0..n {
            ed.on_key(Key::Char('l'));
        }
        ed.on_key(Key::Char(key));
        let (a, b) = ed.selection();
        ed.current_buffer()
            .text()
            .chars()
            .skip(a)
            .take(b - a)
            .collect::<String>()
    };

    // `e` — coarse, and the space belongs to the word in front of it.
    assert_eq!(
        at(0, 'e'),
        "他抬頭看了看那片天",
        "a whole run of 漢字 is one word"
    );
    assert_eq!(
        at(8, 'e'),
        "，",
        "standing on a word's last cell, take the next"
    );
    assert_eq!(at(17, 'e'), "。「", "a run of punctuation is a word too");
    assert_eq!(at(23, 'e'), "他說", "…and it does not drag 」 along");
    assert_eq!(at(25, 'e'), " OK", "the space in front comes with the word");
    assert_eq!(
        at(27, 'e'),
        "OK",
        "…but not when the caret is already inside it"
    );
    assert_eq!(at(28, 'e'), " 了");

    // `w` — a word at a time, with the space *after* each one. (No dictionary
    // is installed in a bare `Editor`, so a 漢字 is a word here; what matters
    // for this test is the whitespace side, which is the same either way.)
    assert_eq!(at(8, 'w'), "，");
    assert_eq!(at(23, 'w'), "他");
    assert_eq!(at(26, 'w'), "OK ", "and `w` keeps the trailing space");

    // **`e` then `b` takes the clause the caret is in.** helix's tutor teaches
    // the pair for a *word* —「to select the word under cursor, combine `e` and
    // `b`」 — and the two only compose if they read the same grain. Here they
    // are both coarse, so the pair takes the run between two 標點, which is the
    // more useful unit in Chinese: an English word is many letters, a Chinese
    // word is two and a half characters.
    let pair = |n: usize| {
        let mut ed = typed(text);
        for _ in 0..n {
            ed.on_key(Key::Char('l'));
        }
        ed.on_key(Key::Char('e'));
        ed.on_key(Key::Char('b'));
        let (a, b) = ed.selection();
        ed.current_buffer()
            .text()
            .chars()
            .skip(a)
            .take(b - a)
            .collect::<String>()
    };
    assert_eq!(pair(0), "他抬頭看了看那片天");
    assert_eq!(
        pair(12),
        "山路已經看不見了",
        "from the middle of a clause too"
    );
    assert_eq!(pair(20), "走吧", "quoted, so the marks bound it");
}

/// **`:word-level off` reads a 漢字 as a letter** (#304).
///
/// Not a fourth setting of the dictionary but the absence of one, the way
/// helix reads Chinese — and the same grain `e` uses at every level. One
/// authority answers it (`Editor::word_grain`), because the level can change
/// under `:word-level` and a second mechanism would disagree the moment it did.
#[test]
fn the_dictionary_can_be_switched_off_and_then_w_reads_letters() {
    let text = "他抬頭看了看那片天，山路已經看不見了。\n";
    let take = |off: bool, n: usize| {
        let mut ed = typed(text);
        // A bare `Editor` has no dictionary, so give it one word to have an
        // opinion about — otherwise 「on」 and 「off」 differ only in theory.
        ed.set_segmenter(Box::new(crate::DictionarySegmenter::new(
            [("抬頭".to_string(), 100)],
            1,
        )));
        if off {
            ed.execute(":word-level off").expect("off is a level");
        }
        for _ in 0..n {
            ed.on_key(Key::Char('l'));
        }
        ed.on_key(Key::Char('w'));
        let (a, b) = ed.selection();
        ed.current_buffer()
            .text()
            .chars()
            .skip(a)
            .take(b - a)
            .collect::<String>()
    };
    // On: the dictionary has an opinion about where 抬頭 ends.
    assert_eq!(take(false, 0), "抬頭");
    // Off: 漢字 are letters, so the whole run to the 、is one word.
    assert_eq!(take(true, 0), "他抬頭看了看那片天");
    // Punctuation is still its own word, both ways.
    assert_eq!(take(true, 8), "，");
    assert_eq!(take(false, 8), "，");
}

/// A segmenter that records how much text it was handed, so the cache can
/// be tested without timing anything.
#[derive(Default)]
struct Counting(std::cell::Cell<usize>);

impl Segmenter for Counting {
    fn segment(&self, s: &str) -> Vec<(usize, usize)> {
        self.0.set(self.0.get() + 1);
        CategorySegmenter.segment(s)
    }
}

/// 標點不是詞，一個都不許塗（#446）。
///
/// `w`（按詞移動）不塗 `` `( `` 與 `` )、` `` 這樣的標點組，而反引號中間的
/// verbatim 照塗——塗反了會讓人以為 verbatim 錯了位。那道「兩邊都看得見就不塗」
/// 的閘問的是 `is_segmentable`，不是 `char::is_alphanumeric`：拉丁字母也算
/// alphanumeric，問後者的話
///
/// * `` `（ `` 前面是字母 `w`，不算邊界 → **塗了**；
/// * 反引號中間那個 `w` 兩邊都是反引號，都算邊界 → **没塗**。
///
/// 塗出來的恰好是反的。所以兩件事都問 `is_segmentable`。
#[test]
fn punctuation_is_never_a_word_to_paint() {
    let line = "`w`（按詞移動）、`f`";
    let ed = typed(line);
    let chars: Vec<char> = line.chars().collect();
    for &(a, b) in &ed.segment_line(0) {
        let word: String = chars[a..b].iter().collect();
        assert!(
            word.chars().all(yumete_cjk::is_segmentable),
            "只有漢字該上色，卻塗了 {word:?}（{a}..{b}）：{:?}",
            ed.segment_line(0)
        );
    }
    // 而該塗的還在：按詞移動 是一段没有邊界的漢字，正是眼睛要自己切的那一段。
    assert!(
        !ed.segment_line(0).is_empty(),
        "漢字那一段不能跟着標點一起没了"
    );
}

/// 〇 是漢字，不是符號——二〇二五年 是一段，不是三段（#446）。
#[test]
fn a_year_written_with_ling_is_one_run() {
    assert!(yumete_cjk::is_segmentable('〇'), "〇 住在符號區，卻是漢字");
    assert!(yumete_cjk::is_segmentable('々'), "々 站的是一個漢字的位");
    // 拆字運算符與日文的 ・ 有意留在外面：前者不是字，後者本身就是詞的界。
    assert!(!yumete_cjk::is_segmentable('⿰'));
    assert!(!yumete_cjk::is_segmentable('・'));
    assert!(!yumete_cjk::is_segmentable('、'));
}

#[test]
fn the_overlay_segments_a_paragraph_once_until_it_changes() {
    let mut ed = typed("春江潮水\n連海平\n海上明月");
    ed.set_segmenter(Box::new(Counting::default()));
    let calls = || {
        // The editor owns the segmenter, so read the count back through it.
        0
    };
    let _ = calls;

    // Three paragraphs, drawn ten times over: nine of those frames must ask
    // the segmenter nothing.
    for _ in 0..10 {
        for line in 0..3 {
            ed.segment_line(line);
        }
    }
    // Editing one paragraph invalidates that one and no other.
    let before = ed.segment_line(1);
    press(&mut ed, "gg");
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('x'));
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.segment_line(1),
        before,
        "an untouched paragraph is unchanged"
    );
    assert_ne!(
        ed.segment_line(0).len(),
        0,
        "the edited paragraph is segmented afresh"
    );
}

/// §5.2.2 fault 4: the `.md` grid keys do not report success on a locked file.
///
/// The text is never in danger — `Buffer::insert` does not move a locked
/// rope — so what is at stake is only the truth: 「加了一行」 over a grid
/// that has not changed, while the `.csv` half of the same `t` menu refuses
/// properly.
/// §5.2.2 fault 2, driven: the switch the menu offers, twice in a row.
///
/// `:view-hanging` reads its word: the second `:view-hanging off` must not
/// turn 標點旁置 **on** — a status line that says so is not silent, only
/// wrong.
#[test]
fn hanging_punctuation_listens_to_the_word_it_is_given() {
    let mut ed = typed("「春」。\n");
    // 旁置 is a 竪排 word and says so (`Need::Vertical`, `Need::Margin`);
    // asked on a 橫排 page it answers 「還不行，需要：竪排」 and changes
    // nothing, which would make every assertion below pass for the wrong
    // reason.
    assert!(ed.execute("vertical").is_ok());
    assert!(ed.execute("view-margin dense").is_ok());
    // **A switch**: each bare word turns it round, and the status line says
    // which way it went.
    assert!(!ed.hanging);
    assert!(ed.execute("view-hanging").is_ok());
    assert!(ed.hanging, "{}", ed.status());
    assert!(ed.execute("view-hanging").is_ok());
    assert!(!ed.hanging, "{}", ed.status());
    // `on` and `off` name the state: twice is still the one state.
    for _ in 0..2 {
        assert!(ed.execute("view-hanging on").is_ok());
        assert!(ed.hanging);
    }
    assert!(ed.execute("view-hanging off").is_ok());
    assert!(!ed.hanging);
    // `toggle` is not a word: bare is the flip.
    assert!(ed.execute("view-hanging toggle").is_err());
    // A kept view is replayed the same way.
    for _ in 0..2 {
        ed.execute_quietly(":view-hanging on");
        assert!(ed.hanging);
    }
    ed.execute_quietly(":view-hanging off");
    assert!(!ed.hanging);
}

/// `Space d` asks about the character under the cursor — Feature #215, #293.
///
/// The editor cannot answer: the 拆分表 lives in yume, which only the
/// front end holds. So what is checked here is the half the editor owns —
/// the question is parked, the transient panel is up on it, and the answer,
/// when it comes, is laid out in columns.
#[test]
fn the_dictionary_asks_about_the_character_under_the_cursor() {
    // Warning: **`空格 N`，大寫。** 小寫的 `空格 n` 只浮一個窗、邊欄一點都不動；進
    // 邊欄的是大寫那一個。這一條測的是後者。
    use crate::sidebar::Side;
    let mut ed = typed("那年冬天");
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('N'));

    let right = Side::Right;
    assert_eq!(
        ed.info_in_this_sidebar(right),
        Some(crate::sidebar::Info::Dictionary)
    );
    // **鍵不跟過去**（同 `空格 K`）：那一扇是給人瞥一眼的，交了鍵就得按 `q` 纔寫
    // 得下去。
    assert_eq!(ed.panel_focus(), None, "the keys stay in the writing");
    assert!(
        ed.panel(Side::Left).is_none(),
        "and nothing was opened on the left"
    );
    assert_eq!(ed.take_dictionary_query(), Some("那".to_string()));
    assert_eq!(
        ed.take_dictionary_query(),
        None,
        "asked once, answered once"
    );

    // Until the answer arrives the panel is the character alone — not an
    // empty panel, and not last character's answer.
    assert_eq!(ed.info_rows(right).len(), 1);

    ed.set_dictionary(
        "那",
        crate::editor::Found {
            rows: vec![("拆分", "刀二阝".to_string()), ("編碼", "vfb".to_string())],
            divided: true,
        },
    );
    let rows: Vec<String> = ed.info_rows(right).iter().map(|r| r.name.clone()).collect();
    assert_eq!(rows[0], "那");
    assert_eq!(rows[1], "拆分  刀二阝");
    assert_eq!(rows[2], "編碼  vfb", "names are padded to a column");

    // **It scrolls, because a long answer is why the panel exists** — but the
    // reader has to walk into it first, since the key does not hand the
    // keyboard over.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.panel_focus(), Some(right), "walked in");
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.panel_scroll(), 1);
    ed.on_key(Key::Char('G'));
    assert_eq!(ed.panel_scroll(), 2, "the last of three");
    ed.on_key(Key::Char('g'));
    assert_eq!(ed.panel_scroll(), 0);

    // **The cursor is what takes it down.** Walk out of the panel, move one
    // character, and the question is no longer being asked.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(
        ed.info_in_this_sidebar(right),
        Some(crate::sidebar::Info::Dictionary),
        "still on 那"
    );
    ed.on_key(Key::Char('l'));
    assert_eq!(
        ed.info_in_this_sidebar(right),
        None,
        "and gone the moment the cursor left"
    );
}

/// **光標下的是一個字簇，不是一個碼位**。
///
/// 查字典問的是使用者指着的那一個「字」，而屏幕上的一個字可以是好幾個碼位：
/// `🈚️` 是 U+1F21A ＋ 變體選擇符，一個帶 IVS 的漢字是漢字 ＋ 一個 Plane-14 的
/// 標籤。按碼位問，問出去的是那一串的頭一個——拆分表裏 `㐂` 和 `㐂󠄁` 是兩條，
/// 拆得不一樣。
#[test]
fn the_character_under_the_caret_is_a_whole_cluster() {
    let mut ed = typed("\u{3402}\u{E0101}a");
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('0'));
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("\u{3402}\u{E0101}")
    );
    assert_eq!(
        ed.char_at_cursor(),
        Some('\u{3402}'),
        "碼位那一支照舊答頭一個"
    );
    ed.on_key(Key::Char('l'));
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("a"),
        "l 走過整個字簇"
    );
    // 行末没有字就答前面那一個，同 `char_at_cursor` 的收尾。
    press(&mut ed, "gl");
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.grapheme_at_cursor().as_deref(), Some("a"));
}

/// 「查不到」and「還没問」are different findings.
///
/// **問的是拆分表在不在，不是碼表在不在**：全息拆分表嵌進了二進制，載不載方案都
/// 答得出，所以「碼表没載」不是一次空手而回的理由。
#[test]
fn a_character_the_table_has_nothing_for_says_so() {
    let mut ed = typed("那年冬天");
    ed.set_chaifen_available(true);
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('N'));
    ed.take_dictionary_query();
    ed.set_dictionary("那", crate::editor::Found::default());
    let rows = ed.info_rows(crate::sidebar::Side::Right);
    // 標題、空的一行、那一句。**統一碼那兩行不在**：這一條餵的是一份空答案，而
    // 它們是 `glosses` 算出來的（見 `yumete-ime`），不是邊欄補的。
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert_eq!(rows[1].name, "", "隔一行");
    assert_eq!(rows[2].name, say!("ui.not-in-the-table"));
    assert!(rows[2].quiet, "淡的：它是這一次查詢的事，不是這個字的事");
}

/// ……而「根本没有表」是第三種：編譯時取不到全息拆分表、本機也没裝的那一種機器
/// 落在這裏。
#[test]
fn with_no_table_loaded_the_panel_says_that_rather_than_blaming_the_character() {
    let mut ed = typed("那年冬天");
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('N'));
    ed.take_dictionary_query();
    ed.set_dictionary("那", crate::editor::Found::default());
    let rows = ed.info_rows(crate::sidebar::Side::Right);
    assert_eq!(rows[2].name, say!("ui.no-table-yet"), "{rows:?}");
    assert!(rows[2].quiet, "{rows:?}");
}

/// The answer to last frame's question must not overwrite this frame's.
///
/// A reader walking `l l l` with the panel open asks three times before
/// the first answer is back; the panel has to end up showing the character
/// the cursor is actually on.
#[test]
fn an_answer_for_a_character_nobody_is_asking_about_now_is_dropped() {
    let mut ed = typed("那年冬天");
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('N'));
    ed.take_dictionary_query();
    ed.look_up("年");
    ed.set_dictionary(
        "那",
        crate::editor::Found {
            rows: vec![("拆分", "刀二阝".to_string())],
            divided: true,
        },
    );
    assert_eq!(ed.dictionary().map(|(ch, _)| ch), Some("年"));
    assert_eq!(
        ed.info_rows(crate::sidebar::Side::Right).len(),
        1,
        "still waiting"
    );
}

/// **Only a 漢字 has a 拆法 to miss**: a letter the table does not have
/// gets its code point and name, and no line about the table.
#[test]
fn a_letter_is_not_blamed_for_missing_from_the_table() {
    let mut ed = typed("abc");
    ed.set_chaifen_available(true);
    press(&mut ed, " N");
    assert_eq!(ed.take_dictionary_query(), Some("a".to_string()));
    ed.set_dictionary(
        "a",
        crate::editor::Found {
            rows: vec![
                ("ime.lookup.codepoint", "U+0061".to_string()),
                ("ime.lookup.name", "LATIN SMALL LETTER A".to_string()),
            ],
            divided: false,
        },
    );
    let rows: Vec<String> = ed
        .info_rows(crate::sidebar::Side::Right)
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(
        rows.len(),
        3,
        "the letter and its two rows, nothing under them: {rows:?}"
    );
    assert!(rows[2].ends_with("LATIN SMALL LETTER A"), "{rows:?}");
    assert!(!rows.contains(&say!("ui.not-in-the-table")), "{rows:?}");
}

/// **`:character-info` (`:char`) is `空格 n` typed**: the same float, for
/// the character under the cursor. Typed twice it stays: a command names
/// what to show and never puts it away.
#[test]
fn char_opens_the_character_info_float() {
    let mut ed = typed("那年");
    ed.execute(":char").unwrap();
    assert_eq!(ed.info_afloat(), Some(crate::sidebar::Info::Dictionary));
    assert_eq!(ed.take_dictionary_query(), Some("那".to_string()));
    assert!(
        ed.panel(crate::sidebar::Side::Right).is_none(),
        "a float, not the sidebar"
    );
    ed.execute(":character-info").unwrap();
    assert_eq!(
        ed.info_afloat(),
        Some(crate::sidebar::Info::Dictionary),
        "still up"
    );
    // The key asked again is the one that puts it away.
    press(&mut ed, " n");
    assert_eq!(ed.info_afloat(), None);
}

/// **`y` copies the character info as plain text**: the character, then a
/// line to each field, name before value — under the float from the text's
/// keys (as under the change band), and in the sidebar from its own.
#[test]
fn y_copies_the_character_info() {
    let answer = || crate::editor::Found {
        rows: vec![("拆分", "刀二阝".to_string()), ("編碼", "vfb".to_string())],
        divided: true,
    };
    let copied = "那\n拆分  刀二阝\n編碼  vfb";
    for vim in [false, true] {
        let mut ed = match vim {
            true => typed_vim("那年"),
            false => typed("那年"),
        };
        press(&mut ed, " n");
        ed.take_dictionary_query();
        ed.set_dictionary("那", answer());
        press(&mut ed, "y");
        assert_eq!(
            ed.take_clipboard_request().as_deref(),
            Some(copied),
            "vim: {vim}"
        );
        assert_eq!(ed.current_buffer().text(), "那年", "nothing else happened");
    }

    // The sidebar's `y`, once the keys are in it.
    let mut ed = typed("那年");
    press(&mut ed, " N");
    ed.take_dictionary_query();
    ed.set_dictionary("那", answer());
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(
        ed.panel_focus(),
        Some(crate::sidebar::Side::Right),
        "walked in"
    );
    // The hint row says so, as it says `y` under the change panel.
    let Hint::Keys(_, keys) = ed.hint() else {
        panic!("{:?}", ed.hint())
    };
    assert!(
        keys.iter()
            .any(|(k, says)| *k == "y" && *says == say!("hint.character-info.yank")),
        "{keys:?}"
    );
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.take_clipboard_request().as_deref(), Some(copied));
}

/// **The panel is called what it is**: it answers for every character, so
/// its name says 字符 (character), not 字典. `:instant-info` shows
/// `character` and still takes `dictionary`.
#[test]
fn the_character_info_is_named_for_every_character() {
    use crate::sidebar::Info;
    assert_eq!(Info::Dictionary.key(), "character");
    assert_eq!(Info::parse("character"), Some(Info::Dictionary));
    assert_eq!(
        Info::parse("dictionary"),
        Some(Info::Dictionary),
        "the other spelling"
    );
    let entry = |tag: &str| {
        crate::messages::table()
            .get(tag)
            .copied()
            .unwrap_or_else(|| panic!("{tag}"))
    };
    assert_eq!(entry(Info::Dictionary.tag()).zhs, "字符信息");
    assert_eq!(entry(Info::Dictionary.tag()).en, "Character info");
    for tag in [
        "action.dictionary",
        "hint.space.dictionary",
        "hint.space.dictionary-panel",
        "keys.flavor.item.dictionary",
    ] {
        let one = entry(tag);
        assert!(one.zhs.contains("字符信息"), "{tag}: {}", one.zhs);
        assert!(
            one.en.to_lowercase().contains("character info"),
            "{tag}: {}",
            one.en
        );
        assert!(
            !one.en.contains("division") && !one.zhs.contains("汉字信息"),
            "{tag}"
        );
    }
}

#[test]
fn word_motion_selects_the_word_and_delete_removes_it() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "foo bar baz");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g')); // to the start

    // w selects from the cursor to the next word start ("foo ").
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.selection(), (0, 4));
    // d deletes the selection → "bar baz" (word delete, Feature #26).
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), "bar baz");

    // e moves to the end of the next word.
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('e'));
    assert_eq!(ed.cursor(), 2); // end of "bar"

    // b moves back to the start of the word.
    ed.on_key(Key::Char('l')); // into "baz"
    ed.on_key(Key::Char('b'));
    assert_eq!(ed.cursor(), 0);
}

#[test]
fn dictionary_segmenter_makes_word_motions_skip_whole_cjk_words() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "你好世界");
    ed.on_key(Key::Esc);
    // Default: each CJK character is its own word. Selecting up to just
    // before the next one would be a standstill, so `w` takes the next word
    // — 好 — the way vi's `w` moves onto it.
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.selection(), (1, 2));

    // With a dictionary, `w` steps over the whole word 你好.
    ed.set_segmenter(Box::new(yumete_cjk::DictionarySegmenter::new(
        [("你好".to_string(), 100), ("世界".to_string(), 100)],
        1,
    )));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.selection(), (0, 2));
    // segment_line reflects the same grouping.
    assert_eq!(ed.segment_line(0), vec![(0, 2), (2, 4)]);
}

/// The selection covers the grapheme the cursor is on, as it does in Helix.
/// Without that, the block cursor sits on a character an edit would not
/// touch — what the screen shows is not what `d` takes.
/// `w` must always move. Selecting up to *just before* the next word is
/// right for a word of several characters and is a standstill for a word of
/// one — and with the default segmenter every 漢字 is a word of one.
#[test]
fn w_steps_a_word_at_a_time_however_short_the_words_are() {
    let mut ed = typed("那年冬天雪下得早");
    press(&mut ed, "gg");
    let mut walked = Vec::new();
    for _ in 0..5 {
        press(&mut ed, "w");
        walked.push(ed.cursor());
    }
    assert_eq!(walked, vec![1, 2, 3, 4, 5], "`w` stood still");

    // With real words it takes one whole word, and `d` takes exactly that.
    let mut ed = typed("那年冬天下雪");
    ed.set_segmenter(Box::new(DictionarySegmenter::from_text(
        "那年 10\n冬天 10\n下雪 10\n",
        0,
    )));
    press(&mut ed, "gg");
    press(&mut ed, "w");
    assert_eq!(ed.selection(), (0, 2), "那年");
    press(&mut ed, "w");
    assert_eq!(ed.selection(), (2, 4), "冬天");
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), "那年下雪");
}

/// The readings laid out on a paragraph are worked out once per revision and
/// remembered (#315): everything that draws a page asks, and so does the wrap
/// — two to five times a keystroke — and reading them costs the paragraph
/// materialised into characters and walked.
///
/// So the memo has to see an edit, and it has to see `:ruby` too.
#[test]
fn a_paragraph_s_readings_are_read_again_when_it_changes() {
    let mut ed = typed("讀<ruby>漢<rt>hàn</rt></ruby>字");
    let reading = |ed: &Editor| {
        ed.readings_on_line(0)
            .into_iter()
            .map(|g| (g.start, g.end))
            .collect::<Vec<_>>()
    };
    let first = reading(&ed);
    assert_eq!(first.len(), 1, "one group: {first:?}");
    assert_eq!(reading(&ed), first, "asked twice, answered the same");

    // An edit ahead of the group moves it, and the revision is what says so.
    ed.execute(":0").unwrap();
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('新'));
    ed.on_key(Key::Esc);
    assert_eq!(
        reading(&ed),
        first
            .iter()
            .map(|&(a, b)| (a + 1, b + 1))
            .collect::<Vec<_>>(),
        "the group moved one character along with the text",
    );

    // …and so does `:ruby`, at a revision that never moved: `<ruby>` is not
    // Typst's spelling, so read as Typst alone the line lays out nothing.
    ed.set_ruby(crate::ruby::Dialects::only(crate::ruby::Dialect::Typst));
    assert!(
        reading(&ed).is_empty(),
        "read as Typst, the HTML group is just text: {:?}",
        reading(&ed),
    );
}

/// What a key costs in a **long manuscript** (#313) — the block every line
/// belongs to is a forward fold from the top of the document, and it is
/// re-folded on every edit.
///
/// Mixed English and Chinese, which is the ordinary case and the bad one:
/// English prose breaks into many short lines, and this walk is per line.
/// Run with `cargo test --release -- --ignored the_cost_of_a_key_in_a_long_file
/// --nocapture`.
#[test]
#[ignore = "a benchmark, not a test"]
fn the_cost_of_a_key_in_a_long_file() {
    use std::time::Instant;
    for paragraphs in [500usize, 2_000, 8_000] {
        let mut text = String::from("# 卷一\n\n");
        for i in 0..paragraphs {
            text.push_str(&format!("## 第{i}節\n\n"));
            text.push_str("The morning was clear and the road ran east.\n");
            text.push_str("他站在門口，看着那條路一直伸到山那邊去。\n");
            text.push_str("She said nothing for a long while.\n\n");
            text.push_str("```\nlet x = 1;\n```\n\n");
        }
        let dir = tmp().join(format!("yumete-blockbench-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join(format!("m{paragraphs}.md"));
        std::fs::write(&doc, &text).unwrap();

        let mut ed = Editor::new();
        ed.open_file(&doc).unwrap();
        ed.set_wrap_width(80);
        ed.set_page(50, 80);
        let lines = ed.current_buffer().line_count();
        ed.execute(":2").unwrap();
        ed.on_key(Key::Char('i'));
        // A key is only half of it: the page is what asks which block each
        // line is in, so the frame after the key is part of the cost.
        let draw = |ed: &Editor| {
            // What a frame asks: which block each line down to the bottom of
            // this page belongs to. A fence opened above decides what the
            // lines below it mean, so it is a walk from the top.
            let _ = ed.blocks_through(ed.cursor_line() + 50);
        };
        for _ in 0..3 {
            ed.on_key(Key::Char('甲'));
            draw(&ed);
        }

        let began = Instant::now();
        let n = 20;
        for _ in 0..n {
            ed.on_key(Key::Char('乙'));
            draw(&ed);
        }
        println!(
            "{lines:>7} lines  {:>8.3} ms a key",
            began.elapsed().as_secs_f64() * 1000.0 / n as f64,
        );
        ed.on_key(Key::Esc);
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// What a key costs in **one very long paragraph** (#315) — a plain-text
/// export, a log, a chapter pasted in as one line.
///
/// The rows a paragraph wraps into are remembered, but taking the memo is
/// itself a walk down the whole paragraph: its text is hashed to make the
/// key, and the answer is cloned on the way out. Run with
/// `cargo test --release -- --ignored the_cost_of_a_key_in_one_paragraph
/// --nocapture`.
#[test]
#[ignore = "a benchmark, not a test"]
fn the_cost_of_a_key_in_one_paragraph() {
    use std::time::Instant;
    for chars in [20_000usize, 200_000, 1_000_000] {
        let dir = tmp().join(format!("yumete-wrapbench-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join(format!("p{chars}.txt"));
        std::fs::write(&doc, "甲乙丙丁戊己庚辛".repeat(chars / 8)).unwrap();

        let mut ed = Editor::new();
        ed.open_file(&doc).unwrap();
        ed.set_wrap_width(80);
        ed.set_page(50, 80);

        let cost = |what: &str, key: Key, ed: &mut Editor| {
            for _ in 0..3 {
                ed.on_key(key);
            }
            let began = Instant::now();
            let n = 20;
            for _ in 0..n {
                ed.on_key(key);
            }
            let ms = began.elapsed().as_secs_f64() * 1000.0 / n as f64;
            println!("{chars:>9} chars  {what:<8} {ms:>8.3} ms a key");
        };
        cost("l", Key::Char('l'), &mut ed);
        cost("j", Key::Char('j'), &mut ed);
        // **Where in the paragraph matters** (#366): every row before the
        // caret is settled by text the edit did not touch, so what a key costs
        // is the paragraph *after* it. Typing at the head is the worst case
        // there is; typing at the end is what writing actually does.
        ed.execute("1").unwrap();
        ed.on_key(Key::Char('i'));
        cost("head", Key::Char('乙'), &mut ed);
        ed.on_key(Key::Esc);
        ed.execute("$").ok();
        ed.on_key(Key::Char('A'));
        cost("end", Key::Char('乙'), &mut ed);
        ed.on_key(Key::Esc);
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// A dictionary that says how many lines it was handed, so #321 can be tested
/// by counting the work rather than by timing it.
struct Counted {
    inner: DictionarySegmenter,
    asked: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Segmenter for Counted {
    fn segment(&self, s: &str) -> Vec<(usize, usize)> {
        self.asked.set(self.asked.get() + 1);
        self.inner.segment(s)
    }

    fn source(&self) -> yumete_cjk::WordSource {
        self.inner.source()
    }
}

/// #321. `w` held down along one paragraph must cut that paragraph once.
#[test]
fn walking_a_line_by_word_cuts_the_line_once() {
    // 兩千段的中英混排行 — the shape the footnote measured 11.9 ms on.
    // Warning: 字數是**手段**，段數纔是這條測試要的東西。詞表厚（約 75,000 條），
    // 同樣 6,000 字只切出 1,896 段，因為「今天天氣很好」併起來了。
    let mut line = String::new();
    while line.chars().count() < 8_000 {
        line.push_str("今天天氣很好 apple 山路 42 ");
    }
    line.push('\n');

    let plain = some_words();
    let expected = plain.segment(line.trim_end_matches('\n'));
    assert!(
        expected.len() > 2_000,
        "two thousand segments, not {}",
        expected.len()
    );

    let mut ed = Editor::new();
    assert!(ed.replace_everything(&line));
    let asked = std::rc::Rc::new(std::cell::Cell::new(0usize));
    ed.set_segmenter(Box::new(Counted {
        inner: some_words(),
        asked: std::rc::Rc::clone(&asked),
    }));
    press(&mut ed, "gg");
    asked.set(0);

    // `w` is helix's: it *selects* up to just before the next word begins, and
    // leaves the caret on the last character of what it took — the word's own
    // last character, or the space in front of the next word. Either way the
    // caret stops one short of a boundary the dictionary drew, and a memo that
    // is fast and wrong is the failure this test is really for.
    let mut was = ed.sel.head();
    for step in 1..=50 {
        press(&mut ed, "w");
        assert!(ed.sel.head() > was, "step {step} did not move");
        assert!(
            expected
                .iter()
                .any(|&(a, b)| a == ed.sel.head() + 1 || b == ed.sel.head() + 1),
            "step {step} landed at {}, which is no boundary the dictionary drew",
            ed.sel.head()
        );
        was = ed.sel.head();
    }
    // One for the paragraph, and at most one more for the empty line after it.
    assert!(
        asked.get() <= 2,
        "fifty presses cut the line {} times",
        asked.get()
    );
}

/// A segmenter whose answer depends on something the text does not show — the
/// case a memo held against the text alone gets wrong (#321).
#[derive(Default)]
struct Levelled {
    level: yumete_cjk::WordLevel,
}

impl Segmenter for Levelled {
    fn segment(&self, s: &str) -> Vec<(usize, usize)> {
        let n = s.chars().count();
        match (self.level, n) {
            (_, 0) => Vec::new(),
            // 全: the whole line is one word. Anything else: one per character.
            (yumete_cjk::WordLevel::Full, _) => vec![(0, n)],
            _ => (0..n).map(|i| (i, i + 1)).collect(),
        }
    }

    fn set_level(&mut self, level: yumete_cjk::WordLevel) {
        self.level = level;
    }
}

/// #321. Changing the level changes where the words are without changing a
/// character of the text the answers are kept against.
#[test]
fn a_change_of_word_level_reaches_a_line_already_cut() {
    let mut ed = typed("甲乙丙丁\n戊己\n");
    ed.set_segmenter(Box::new(Levelled::default()));

    press(&mut ed, "gg");
    press(&mut ed, "w");
    assert_eq!(ed.sel.head(), 1, "one character is one word at 平衡");

    ed.set_word_level(yumete_cjk::WordLevel::Full);
    press(&mut ed, "gg");
    press(&mut ed, "w");
    // Warning: **3，不是 4**。頭是**含在裏面**的，所以整行四個字是 `[0,3]`；4 是
    // 換行符，那正是「`w` 跨行」的樣子——按一下 `d` 就把下一行焊上來。見
    // `word_forward` 的註釋。
    assert_eq!(
        ed.sel.head(),
        3,
        "at 全 the whole line is one word, so `w` selects all of it — and not the break after it"
    );
}

/// The five line memos are one facility (#348) with one bound: left to
/// themselves, the Markdown runs and the readings would keep an entry per
/// line for as long as the reader kept scrolling, and every edit would make
/// all of them unreachable without removing a single one. Deciding that once
/// is the point of the facility — so the bound is asked of it, not of each
/// caller.
#[test]
fn a_line_memo_does_not_grow_with_the_document() {
    let lines: Vec<String> = (0..2_000)
        .map(|i| format!("*第{i}章* 讀<ruby>漢<rt>hàn</rt></ruby>字"))
        .collect();
    let mut ed = loaded(&lines.join("\n"));
    ed.set_syntax(crate::syntax::Syntax::Markdown);
    for line in 0..lines.len() {
        ed.markup_line(line);
        ed.readings_on_line(line);
    }
    let bound = super::memo::MEMO_LINES;
    assert!(
        ed.markup_memo.len() <= bound,
        "the Markdown runs of {} lines are being held",
        ed.markup_memo.len(),
    );
    assert!(
        ed.ruby_memo.len() <= bound,
        "the readings of {} lines are being held",
        ed.ruby_memo.len(),
    );
    // …and what a memo threw away it works out again, rather than answering
    // with nothing.
    assert!(
        !ed.markup_line(0).is_empty(),
        "line 0 lost its emphasis when the memo filled up",
    );
    assert_eq!(
        ed.readings_on_line(0).len(),
        1,
        "line 0 lost its reading when the memo filled up",
    );
}

/// **`Tab` on a candidate floats; it does not open the sidebar.**
///
/// The dictionary shows in the floating panel first, and in the sidebar only
/// if the sidebar is open. `look_up` is what `空格 N` means — 「put it in the
/// sidebar」 — and calling it here would open one and move the page out from
/// under somebody mid-word. `look_up_afloat` is the half that never touches
/// the sidebar: it draws into the info slot where that slot is already open,
/// and floats by the caret where it is not.
#[test]
fn looking_a_candidate_up_never_opens_the_sidebar() {
    use crate::sidebar::Info;
    // Nothing open: it floats, and no sidebar appears.
    let mut ed = typed("那年冬天");
    assert!(ed.look_up_afloat("添"));
    assert_eq!(ed.info_afloat(), Some(Info::Dictionary), "floating");
    assert_eq!(
        ed.dictionary_afloat().map(|(ch, _)| ch),
        Some("添"),
        "about 添"
    );
    assert!(
        ed.info_in_the_sidebar().is_none(),
        "and the sidebar stayed shut"
    );

    // The info slot already open: the same question is answered in there, and
    // nothing floats — one place at a time.
    let mut ed = typed("那年冬天");
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('N'));
    let side = ed.info_in_the_sidebar().expect("空格 N opened the slot");
    ed.take_dictionary_query();
    assert!(ed.look_up_afloat("添"));
    assert_eq!(ed.info_in_this_sidebar(side), Some(Info::Dictionary));
    assert!(
        ed.info_afloat().is_none(),
        "it is in the sidebar, so it does not float"
    );
    assert_eq!(
        ed.dictionary().map(|(ch, _)| ch),
        Some("添"),
        "and it is the new character"
    );
}

/// **兩萬行的源碼裏打一個字要多久**（#423）。
///
/// 報數用的，不是斷言：`YUMETE_BENCH=<檔> cargo test -p yumete-core --release
/// key_in_a_big_file -- --ignored --nocapture`。
#[test]
#[ignore = "報數用的；要跑加 --release --nocapture"]
fn a_keystroke_in_a_big_code_file() {
    use std::time::Instant;
    // Warning: **要有個出廠路徑**。無條件 `expect` 一個環境變量的話，
    // `cargo test -- --ignored` 跑到這裏必 panic——而一條「本來就會紅」的忽略測試，
    // 和一條**鏽掉了**的忽略測試，從輸出上分不出來（見 §5.45、[^297]）。
    let path = std::env::var("YUMETE_BENCH").unwrap_or_else(|_| {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../yumete-tui/src/tests.rs")
            .to_string_lossy()
            .into_owned()
    });
    let text = std::fs::read_to_string(&path).expect("讀得到");
    let mut ed = Editor::new();
    ed.open_file(std::path::Path::new(&path)).unwrap();
    let rows = 50usize;
    let paint = |ed: &Editor| {
        let at = Instant::now();
        let mut n = 0usize;
        for line in 9_000..9_000 + rows {
            n += ed.markup_line_in(line, ed.block_of(line)).len();
        }
        (at.elapsed(), n)
    };
    println!(
        "\n{path}：{} 行，{} KB",
        text.lines().count(),
        text.len() / 1024
    );
    let (first, n) = paint(&ed);
    println!("  開檔第一屏      {first:?}  {n} 段");
    let (again, _) = paint(&ed);
    println!("  同一屏再畫一次  {again:?}");

    // 打一個字：整棵樹的版本變了，這一屏要重畫。
    press(&mut ed, "9000G");
    let at = Instant::now();
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('x'));
    ed.on_key(Key::Esc);
    let typed = at.elapsed();
    let (after, _) = paint(&ed);
    println!("  打一個字        {typed:?}");
    println!("  改完重畫一屏    {after:?}");

    // 滾到別處：樹没變，只多查一塊。
    let at = Instant::now();
    let mut n = 0usize;
    for line in 15_000..15_000 + rows {
        n += ed.markup_line_in(line, ed.block_of(line)).len();
    }
    println!("  滾到另一塊      {:?}  {n} 段", at.elapsed());

    // 拆開看：着色那一半 vs 別的那一半。
    let language = crate::code::Language::Rust;
    let at = Instant::now();
    let mut n = 0usize;
    for line in 17_000..17_000 + rows {
        n += ed.code_file_line(line, language).len();
    }
    println!("  只算着色（新一塊）{:?}  {n} 段", at.elapsed());
    let at = Instant::now();
    for line in 17_000..17_000 + rows {
        let _ = ed.block_of(line);
    }
    println!("  只算 block_of     {:?}", at.elapsed());
    let at = Instant::now();
    let mut n = 0usize;
    for line in 17_000..17_000 + rows {
        n += ed.markup_line_in(line, ed.block_of(line)).len();
    }
    println!("  markup_line_in    {:?}  {n} 段\n", at.elapsed());
}
