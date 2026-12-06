//! The input method (what it commits, under one cursor or many) and ruby: the
//! reading prompt, `:ruby`, auto-ruby and the dialects.

use super::*;

/// The point of #210: **one page**. A candidate the renderer alone knew
/// about would put the caret, `j` and the mouse on three different ones.
#[test]
fn the_caret_and_the_grid_agree_about_a_candidate() {
    let mut ed = typed("春夏秋冬\n");
    ed.set_candidate(vec![(0, 2, "候補".to_string())]);
    // Down the column: two rows of candidate between 夏 and 秋.
    ed.execute(":vertical").unwrap();
    assert_eq!(ed.zong_position().slot, 0);
    // Warning: **往下一個字用方向鍵**：`Down` 在竪排下永遠是下一個字，而哪個字母
    // 走字歸 `vertical_keys` 管（出廠的視覺那一套是 `j`，行文那一套是 `l`）。這一
    // 條驗的是格與光標對不對得上，不是鍵。
    ed.on_key(Key::Down);
    ed.on_key(Key::Down);
    assert_eq!(ed.cursor(), 2, "two 字 along");
    assert_eq!(
        ed.zong_position().slot,
        4,
        "…and four rows down, the candidate being two of them"
    );
}

/// Type `reading` into an open Ruby prompt and submit it.
fn submit_reading(ed: &mut Editor, reading: &str) {
    for c in reading.chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
}

#[test]
fn r_replaces_with_what_the_ime_committed() {
    // §5.2.3 ②: `r` keeps its top-level place and learns 中文 instead —
    // the panel opens on `r`, and the choice is the replacement.
    let mut ed = typed("錢塘江上\n");
    ed.on_key(Key::Char('r'));
    assert!(ed.wants_the_ime(), "the front end must know to run the IME");
    ed.insert_committed("銀");
    assert_eq!(ed.current_buffer().text(), "銀塘江上\n");
    assert!(!ed.wants_the_ime(), "and the pending state is spent");

    // One character still fills the selection, the way `r` always has…
    let mut ed = typed("錢塘江上\n");
    press(&mut ed, "x");
    ed.on_key(Key::Char('r'));
    ed.insert_committed("■");
    assert_eq!(
        ed.current_buffer().text(),
        "■■■■\n",
        "one 字 writes over every character, and not over the line ending"
    );

    // …and a word cannot fill anything, so it replaces once.
    let mut ed = typed("錢塘江上\n");
    press(&mut ed, "x");
    ed.on_key(Key::Char('r'));
    ed.insert_committed("春天");
    assert_eq!(ed.current_buffer().text(), "春天\n");
}

#[test]
fn f_and_the_pair_keys_take_what_the_ime_committed() {
    // #414: all six take 中文, not only `r` — otherwise in a Chinese
    // manuscript `f` could look for `,` but not for 「，」, and every
    // full-width pair in `PAIRS` would be a delimiter nothing could type.
    let mut ed = typed("春風又綠江南岸，明月何時照我還\n");
    ed.on_key(Key::Char('f'));
    assert!(ed.wants_the_ime(), "the front end must run the IME for `f`");
    ed.insert_committed("，");
    assert_eq!(
        ed.current_buffer().rope().char(ed.cursor()),
        '，',
        "`f` stops on the 逗號 it was given"
    );
    assert!(!ed.wants_the_ime(), "and the pending state is spent");

    // `Alt-.` repeats it, so the character has to have been remembered.
    let mut ed = typed("一，二，三\n");
    ed.on_key(Key::Char('f'));
    ed.insert_committed("，");
    ed.on_key(Key::Alt('.'));
    assert_eq!(ed.cursor(), 3, "`Alt-.` looks for the same 逗號 again");

    // A count typed before `f` is spent by it, not left for the next key.
    let mut ed = typed("一，二，三，四\n");
    press(&mut ed, "2");
    ed.on_key(Key::Char('f'));
    ed.insert_committed("，");
    assert_eq!(ed.cursor(), 3, "`2f，` is the second one");

    // `ms` 圍上 a pair that only an IME can type.
    let mut ed = typed("錢塘江上\n");
    press(&mut ed, "v3lms");
    assert!(
        ed.wants_the_ime(),
        "the front end must run the IME for `ms`"
    );
    ed.insert_committed("「");
    assert_eq!(ed.current_buffer().text(), "「錢塘江上」\n");

    // `mi` 選中 what a pair holds, `mr` 換 the pair itself.
    let mut ed = typed("「錢塘江上」\n");
    press(&mut ed, "lmi");
    ed.insert_committed("「");
    assert_eq!(ed.selection(), (1, 5), "`mi「` takes what the pair holds");
    press(&mut ed, "mr");
    ed.insert_committed("「");
    ed.insert_committed("『");
    assert_eq!(ed.current_buffer().text(), "『錢塘江上』\n");
}

#[test]
fn a_dot_repeats_an_ime_replace() {
    // The code letters never reach `on_key`, so replaying the keys of an
    // IME `r` replays `r` alone — which would arm the pending state and
    // eat the reader's next key.
    //
    // vim's `.` (the vim keymap): nvim gives 銀銀銀 for `r銀l.l.`.
    let mut ed = typed("錢錢錢\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.on_key(Key::Char('r'));
    ed.insert_committed("銀");
    press(&mut ed, "l.");
    assert_eq!(ed.current_buffer().text(), "銀銀錢\n");
    assert!(!ed.wants_the_ime(), "`.` must not leave `r` waiting");
    // The next key is a key, not the answer to a question nobody asked.
    press(&mut ed, "l.");
    assert_eq!(ed.current_buffer().text(), "銀銀銀\n");

    // helix's `.` repeats inserts only (#413): after `iX`, an `r` and a
    // step, it writes the `X` again rather than the 銀.
    let mut ed = typed("錢錢錢\n");
    ed.goto_line(1);
    press(&mut ed, "iX");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('r'));
    ed.insert_committed("銀");
    press(&mut ed, "l.");
    assert_eq!(ed.current_buffer().text(), "X銀X錢錢\n");
    assert!(!ed.wants_the_ime());
}

/// **注音走 `:ruby`**：一條命令，不是一個空格快捷鍵——它用得不多。
///
/// Warning: **`空格 r` 空着留給 rename-symbol**——helix 的 `space r` 就是那個，而
/// 這一頭還没有 rename，所以先空着，真有了再綁。
#[test]
fn the_ruby_command_opens_the_reading_prompt() {
    let mut ed = typed("那年冬天。\n");
    ed.execute(":ruby").unwrap();
    assert_eq!(ed.mode(), Mode::Ruby, "{}", ed.status());

    // `空格 r` 現在什麽都不做——不是一個綁錯的鍵，是一個還没綁的鍵。
    let mut free = typed("那年冬天。\n");
    press(&mut free, " r");
    assert_eq!(free.mode(), Mode::Normal, "空着的鍵不許做別的事");
}

#[test]
fn ruby_rendering_is_set_per_dialect() {
    let mut ed = Editor::new();
    assert!(
        ed.ruby().contains(Dialect::Html),
        "HTML readings are laid out by default"
    );
    ed.execute(":ruby-render off").unwrap();
    assert!(ed.ruby().is_empty());
    // 中階 knows the reading and does not draw it, so the drawn set is
    // empty there too — and naming a dialect is what asks to see one.
    ed.execute(":ruby-render basic").unwrap();
    assert!(ed.ruby().is_empty());
    assert_eq!(ed.ruby_level(), Render::Basic);
    ed.execute(":ruby-render full").unwrap();
    assert!(ed.ruby().contains(Dialect::Html));
    ed.execute(":ruby-render basic").unwrap();
    // A plain toggle of whether HTML is read: here it is, though nothing is
    // drawn, so the bare word turns it off, and the next on and drawn.
    ed.execute(":ruby-html").unwrap();
    assert!(
        !ed.ruby_configured().contains(Dialect::Html),
        "{}",
        ed.status()
    );
    ed.execute(":ruby-html").unwrap();
    assert!(ed.ruby().contains(Dialect::Html), "{}", ed.status());

    // Dialects add up rather than replacing one another: a document may mix
    // them, so `:ruby-typst` turns only Typst round.
    let typst = ed.ruby().contains(Dialect::Typst);
    ed.execute(":ruby-typst").unwrap();
    assert_eq!(ed.ruby().contains(Dialect::Typst), !typst);
    assert!(ed.ruby().contains(Dialect::Html));
    if typst {
        ed.execute(":ruby-typst").unwrap();
    }
    assert!(ed.ruby().contains(Dialect::Typst));
    ed.execute(":ruby-html").unwrap();
    assert!(!ed.ruby().contains(Dialect::Html));
    assert!(ed.ruby().contains(Dialect::Typst));
}

#[test]
fn format_ruby_rewrites_every_reading_into_one_dialect() {
    let mut ed = typed("讀<ruby>漢<rt>hàn</rt></ruby>和#ruby(\"字\", \"zì\")");
    ed.execute(":ruby-format typst").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "讀#ruby(\"漢\", \"hàn\")和#ruby(\"字\", \"zì\")"
    );
    // Already uniform: nothing to do, and no undo step spent on it.
    ed.execute(":ruby-format typst").unwrap();
    assert!(ed.status().contains("已經是"), "{}", ed.status());

    ed.execute(":ruby-format html").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "讀<ruby>漢<rt>hàn</rt></ruby>和<ruby>字<rt>zì</rt></ruby>"
    );
}

/// #333: 一本講 ruby 標記的書，`:ruby-format` 不許動它自己的例子。
#[test]
fn format_ruby_leaves_the_examples_in_the_fence_alone() {
    let mut ed = typed(
        "讀<ruby>漢<rt>hàn</rt></ruby>\n\n```html\n<ruby>桜<rt>さくら</rt></ruby>\n```\n\n又一個<ruby>字<rt>zì</rt></ruby>\n",
    );
    ed.execute(":ruby-format typst").unwrap();
    let text = ed.current_buffer().text();
    assert!(text.contains("讀#ruby(\"漢\", \"hàn\")"), "{text}");
    assert!(text.contains("又一個#ruby(\"字\", \"zì\")"), "{text}");
    assert!(text.contains("<ruby>桜<rt>さくら</rt></ruby>"), "{text}");
    // 圍欄裏那一個既没被改寫，也不算「讀不出來」——說它剩下就是叫人去查一個
    // 不存在的毛病。
    assert!(!ed.status().contains("讀不出來"), "{}", ed.status());
}

#[test]
fn a_typst_reading_is_read_too() {
    let mut ed = typed("讀#ruby(\"漢字\", \"hàn zì\")");
    ed.set_ruby(crate::ruby::Dialects::only(crate::ruby::Dialect::Typst));
    press(&mut ed, "gg3l");
    ed.execute(":ruby").unwrap();
    assert_eq!(ed.prompt(), Some(("注", "hàn zì")));
}

#[test]
fn ruby_mode_annotates_a_selection() {
    let mut ed = typed("他說口很難");
    press(&mut ed, "gg2lv"); // select 口
    ed.execute(":ruby").unwrap();
    assert_eq!(ed.mode(), Mode::Ruby);
    assert_eq!(ed.prompt(), Some(("注", "")), "a fresh reading");
    submit_reading(&mut ed, "kǒu");
    assert_eq!(
        ed.current_buffer().text(),
        "他說<ruby>口<rt>kǒu</rt></ruby>很難"
    );
    assert_eq!(ed.mode(), Mode::Normal);
}

#[test]
fn ruby_mode_loads_an_existing_reading_to_correct_it() {
    let mut ed = typed("他說<ruby>口<rt>kou</rt></ruby>很難");
    // Anywhere in the group opens it, markup included.
    press(&mut ed, "gg5l");
    ed.execute(":ruby").unwrap();
    assert_eq!(ed.prompt(), Some(("注", "kou")), "prefilled, not blank");
    // Correct it: backspace the tone-less vowel and retype.
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Backspace);
    submit_reading(&mut ed, "ǒu");
    assert_eq!(
        ed.current_buffer().text(),
        "他說<ruby>口<rt>kǒu</rt></ruby>很難"
    );
}

#[test]
fn an_empty_reading_takes_the_annotation_off() {
    let mut ed = typed("他說<ruby>口<rt>kǒu</rt></ruby>很難");
    press(&mut ed, "gg5l");
    ed.execute(":ruby").unwrap();
    for _ in 0..8 {
        ed.on_key(Key::Backspace);
    }
    assert_eq!(
        ed.mode(),
        Mode::Ruby,
        "backspacing the reading, not leaving"
    );
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "他說口很難", "markup gone too");
}

#[test]
fn a_bar_annotates_each_character_separately() {
    let mut ed = typed("讀漢字");
    press(&mut ed, "gglvll"); // select 漢字
    ed.execute(":ruby").unwrap();
    submit_reading(&mut ed, "hàn|zì");
    assert_eq!(
        ed.current_buffer().text(),
        "讀<ruby>漢<rt>hàn</rt></ruby><ruby>字<rt>zì</rt></ruby>"
    );
}

#[test]
fn ruby_mode_annotates_the_character_under_the_cursor() {
    // There is no such thing as "nothing selected": the cursor's own 字 is in
    // the selection, and annotating one 字 is the common case.
    let mut ed = typed("他說口很難");
    press(&mut ed, "gg2l");
    ed.execute(":ruby").unwrap();
    assert_eq!(ed.mode(), Mode::Ruby);
    submit_reading(&mut ed, "kǒu");
    assert_eq!(
        ed.current_buffer().text(),
        "他說<ruby>口<rt>kǒu</rt></ruby>很難"
    );
}

#[test]
fn ruby_mode_needs_something_to_annotate() {
    // An empty buffer really does have nothing.
    let mut ed = Editor::new();
    ed.execute(":ruby").unwrap();
    assert_eq!(ed.mode(), Mode::Normal, "nothing to annotate");
    assert!(!ed.status().is_empty(), "and it says so");
}

#[test]
fn escape_leaves_ruby_mode_without_writing() {
    let mut ed = typed("他說口很難");
    press(&mut ed, "gg2lvl");
    ed.execute(":ruby").unwrap();
    submit_reading_cancelled(&mut ed, "kǒu");
    assert_eq!(ed.current_buffer().text(), "他說口很難");
    assert_eq!(ed.mode(), Mode::Normal);
}

fn submit_reading_cancelled(ed: &mut Editor, reading: &str) {
    for c in reading.chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
}

/// **`空格 z` ——輸入法那一組，字母跟 Yume 的 ⌃⇧ 對齊**。
///
/// Yume 的快捷鍵多是 ⌃⇧ 加一個字母，這一組盡量與它對齊：`m` 是上屏方式（Yume
/// 的 ⌃⇧M）、`y` 輸入預測（⌃⇧Y）、`i` 選方案（⌃⇧I）、`n` 下一個方案
/// （⌃⇧N）、`/` 注解（⌃⇧/）、`3`–`9` 一頁幾條（⌃⇧3–9）。
#[test]
fn the_yume_group_asks_the_front_end_what_each_key_means() {
    // With a 碼表 loaded: the keys run the `:yume-…` commands, and some of
    // those need one.
    let ask = |keys: &str| {
        let mut ed = typed("那年冬天。\n");
        ed.set_ime_available(true);
        press(&mut ed, keys);
        ed.take_scheme_request()
    };
    // Without one, they are refused the way their commands are.
    let mut bare = typed("那年冬天。\n");
    press(&mut bare, " zmu");
    assert_eq!(bare.take_scheme_request(), None, "{}", bare.status());
    assert!(!bare.status().is_empty(), "and it says why");
    for (keys, want) in [
        (" zz", "lang:toggle"),
        (" zm0", "commit:default"),
        (" zmd", "commit:delayed"),
        (" zmu", "commit:unique"),
        (" zmf", "commit:fluency"),
        (" zpb", "panel:box"),
        (" zpm", "panel:bottom"),
        (" zpi", "panel:inline"),
        (" zeo", "inline-preedit:off"),
        (" zec", "inline-preedit:composition"),
        (" zep", "inline-preedit:preview"),
        (" zy", "predict:toggle"),
        (" zn", "scheme:next"),
        (" zt", "~"),
        (" zw", "?"),
        (" zW", "where"),
        (" z3", "menu:3"),
        (" z9", "menu:9"),
        // 字集: `0` is Yume's ⌃⇧0; `s` sort and `g` lanes are ours. Each
        // opens its values, as `m` does.
        (" z0a", "charset:all"),
        (" z0c", "charset:common"),
        (" z0s", "charset:tonggui"),
        (" z0t", "charset:harmonic"),
        (" zso", "charset-sort:original"),
        (" zsc", "charset-sort:common"),
        (" zss", "charset-sort:tonggui"),
        (" zst", "charset-sort:harmonic"),
        (" zgj", "lanes:tonggui"),
        (" zgf", "lanes:tongfan"),
        (" zgt", "lanes:tai"),
        // 單字派: `d` is Yume's ⌃⇧D, opening the three values.
        (" zdb", "single-char:both"),
        (" zdp", "single-char:primary"),
        (" zds", "single-char:strict"),
        // `b`: the scheme carried in the binary, whatever is installed.
        (" zbp", "! pinyin"),
        (" zbl", "! lingming"),
        (" zbx", "! xingchen"),
    ] {
        assert_eq!(ask(keys).as_deref(), Some(want), "`{keys}`");
    }

    // `Space z i` picks from the command line; `Space z /` moves to the next
    // annotation mode the way `:yume-annotation next` does — neither sends a
    // request nobody answers.
    let mut ed = typed("那年冬天。\n");
    ed.set_ime_available(true);
    press(&mut ed, " zi");
    assert_eq!(ed.command_line(), "yume-scheme ");
    let mut ed = typed("那年冬天。\n");
    ed.set_ime_available(true);
    press(&mut ed, " z/");
    assert_eq!(
        ed.take_annotation_request(),
        Some(Some("next".into())),
        "{}",
        ed.status()
    );

    // **`空格 空格` 不綁**，也没有別名。
    assert_eq!(ask("  "), None, "`空格 空格` 不再是開關");

    // 按錯的那一下說得出後面可以按什麽，而不是默默吞掉。
    let mut ed = typed("那年冬天。\n");
    press(&mut ed, " zQ");
    assert!(ed.status().contains("\u{2423}z"), "{}", ed.status());
    let mut ed = typed("那年冬天。\n");
    press(&mut ed, " zpQ");
    assert!(
        ed.status().contains('b') && ed.status().contains('i'),
        "{}",
        ed.status()
    );
}

#[test]
fn auto_ruby_annotates_a_word_per_character() {
    let mut ed = with_toy_reader("漢字");
    ed.execute(":ruby-auto").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "<ruby>漢<rt>hàn</rt></ruby><ruby>字<rt>zì</rt></ruby>"
    );
    // One step back, however many words it wrote.
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "漢字");
}

#[test]
fn auto_ruby_leaves_a_reading_the_writer_already_corrected() {
    let mut ed = with_toy_reader("<ruby>漢<rt>hon</rt></ruby>字");
    ed.execute(":ruby-auto").unwrap();
    assert!(
        ed.current_buffer().text().contains("<rt>hon</rt>"),
        "{}",
        ed.current_buffer().text()
    );
    assert!(ed.current_buffer().text().contains("<rt>zì</rt>"));
}

#[test]
fn auto_ruby_says_so_when_there_is_nothing_to_annotate() {
    let mut ed = with_toy_reader("abc、。");
    ed.execute(":ruby-auto").unwrap();
    assert_eq!(ed.current_buffer().text(), "abc、。");
    assert!(ed.status().contains("没有"), "{}", ed.status());
}

#[test]
fn auto_ruby_without_a_reader_says_where_readings_come_from() {
    let mut ed = typed("漢字");
    ed.execute(":ruby-auto").unwrap();
    assert_eq!(ed.current_buffer().text(), "漢字");
    assert!(ed.status().contains("拆分表"), "{}", ed.status());
}

#[test]
fn auto_ruby_rare_annotates_only_what_a_reader_would_stumble_on() {
    let mut ed = with_toy_reader("漢龘字");
    ed.execute(":ruby-auto-rare").unwrap();
    assert_eq!(ed.current_buffer().text(), "漢<ruby>龘<rt>dá</rt></ruby>字");
}

#[test]
fn auto_ruby_annotates_the_selection_and_nothing_outside_it() {
    let mut ed = with_toy_reader("漢字很難");
    press(&mut ed, "ggvl"); // 漢字
    ed.execute(":ruby-auto").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "<ruby>漢<rt>hàn</rt></ruby><ruby>字<rt>zì</rt></ruby>很難"
    );
}

#[test]
fn auto_ruby_writes_the_dialect_the_file_is_written_in() {
    let dir = tmp().join(format!("yumete-auto-ruby-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ch01.typ");
    std::fs::write(&file, "#ruby(\"漢\", \"hàn\")字\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.set_reader(Box::new(Toy));
    ed.set_segmenter(Box::new(CategorySegmenter));
    ed.execute(":ruby-auto").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "#ruby(\"漢\", \"hàn\")#ruby(\"字\", \"zì\")\n"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_command_says_what_it_is_waiting_for() {
    // 標點旁置 needs a 縱書 page that is not packed. The setting has to reach
    // the page: a flag nobody reads would say 「開」 while the page did not
    // change, with nowhere to find out why.
    let mut ed = Editor::new();
    ed.set_margin(yumete_cjk::Margin::Never);
    ed.execute(":view-hanging").unwrap();
    assert!(!ed.hanging_punctuation(), "{}", ed.status());
    let said = ed.status().to_string();
    assert!(said.contains("never"), "{said}");
    assert!(said.contains('!'), "{said}");

    // …and the bang brings the prerequisites about, in one line.
    ed.execute(":view-hanging!").unwrap();
    assert_eq!(ed.layout(), crate::zong::Layout::Vertical);
    assert!(ed.margin().shown());
    assert!(ed.hanging_punctuation(), "{}", ed.status());

    // A command whose needs are met says nothing about them.
    ed.execute(":view-hanging").unwrap();
    assert!(!ed.hanging_punctuation());
    assert!(!ed.status().contains("需要"), "{}", ed.status());
}

/// `:yume-single-char` rides it too; bare is the step to the next value,
/// and with no 碼表 it is a setting kept for later, as `:yume-charset` is.
#[test]
fn single_char_rides_the_same_channel() {
    let mut ed = Editor::new();
    ed.execute(":yume-single-char").unwrap();
    assert_eq!(
        ed.take_scheme_request().as_deref(),
        Some("single-char:next")
    );
    ed.execute(":yume-single-char strict").unwrap();
    assert_eq!(
        ed.take_scheme_request().as_deref(),
        Some("single-char:strict")
    );
}

#[test]
fn the_commit_method_rides_the_same_channel_as_the_scheme() {
    // 上屏方式 belongs to the engine, which the core does not hold, so
    // `:yume-commit` leaves a request the front end answers (Feature #209).
    let mut ed = Editor::new();
    ed.set_ime_available(true);
    ed.execute(":yume-commit").unwrap();
    assert_eq!(ed.take_scheme_request().as_deref(), Some("commit:"));
    ed.execute(":yume-commit auto").unwrap();
    assert_eq!(ed.take_scheme_request().as_deref(), Some("commit:unique"));
    assert_eq!(ed.take_scheme_request(), None, "taken once only");
    // It is about typing 漢字, so with no 碼表 it says so rather than
    // leaving a request nobody can answer.
    let mut cold = Editor::new();
    cold.execute(":yume-commit fluency").unwrap();
    assert_eq!(cold.take_scheme_request(), None, "{}", cold.status());
    assert!(
        cold.status()
            .contains(&crate::messages::say("need.scheme", &[])),
        "{}",
        cold.status()
    );
}

/// **候選擺在哪不要碼表**。
///
/// `yume-panel` 不必載入碼表：`:yume-…` 家族並不都掛 `Need::Scheme`，這三條動
/// 的是畫面上的一格，碼表在不在都有，所以没載碼表時也不答「還不行，需要：載入碼
/// 表」。`annotation`/`commit`/`autocompletion` 還掛着，那三個動的是引擎那一頭。
#[test]
fn where_the_candidates_are_drawn_needs_no_table() {
    for line in [
        ":yume-panel bottom",
        ":yume-inline-preedit preview",
        ":yume-menu-size 4",
    ] {
        let mut cold = Editor::new();
        cold.execute(line).unwrap();
        assert!(!cold.status().contains("碼表"), "{line}: {}", cold.status());
        assert!(cold.take_scheme_request().is_some(), "{line}: 請求照樣留下");
    }
}

#[test]
fn annotation_command_leaves_a_request_for_the_ime() {
    let mut ed = Editor::new();
    assert_eq!(ed.take_annotation_request(), None);
    // An annotation annotates *candidates*, so it needs a 碼表 — and says
    // so, with nothing loaded, instead of leaving a request nobody can answer.
    ed.execute(":yume-annotation").unwrap();
    assert_eq!(ed.take_annotation_request(), None, "{}", ed.status());
    assert!(
        ed.status()
            .contains(&crate::messages::say("need.scheme", &[])),
        "{}",
        ed.status()
    );
    ed.set_ime_available(true);
    // The bare word asks; a word moves. The modes' names are the front
    // end's, so the word goes over as written.
    ed.execute(":yume-annotation").unwrap();
    assert_eq!(ed.take_annotation_request(), Some(None), "{}", ed.status());
    ed.execute(":yume-annotation double").unwrap();
    assert_eq!(ed.take_annotation_request(), Some(Some("double".into())));
    assert_eq!(ed.take_annotation_request(), None, "taken once only");
}

#[test]
fn committed_text_goes_to_the_prompt_while_searching() {
    let mut ed = typed("春江潮水連海平");
    ed.on_key(Key::Char('/'));
    // What the IME commits belongs in the search pattern, not the buffer.
    ed.insert_committed("潮水");
    assert_eq!(ed.prompt(), Some(("/", "潮水")));
    assert_eq!(ed.current_buffer().text(), "春江潮水連海平");
    ed.on_key(Key::Enter);
    // The match becomes the selection, so the head sits past its last
    // character and 潮水 is what an edit would act on.
    assert_eq!(ed.selection(), (2, 4), "search selected 潮水");
}

/// The prompt has ← → Home End, so what the IME commits goes **at the
/// caret**, not appended — 中文 typed into the middle of a pattern stays in
/// the middle of it.
#[test]
fn committed_text_lands_at_the_prompt_caret() {
    let mut ed = typed("春江潮水連海平");
    ed.on_key(Key::Char('/'));
    ed.insert_committed("海平");
    ed.on_key(Key::Home);
    ed.insert_committed("潮水");
    assert_eq!(ed.prompt(), Some(("/", "潮水海平")));
    // …and the caret came with it, so the next commit follows on.
    ed.insert_committed("連");
    assert_eq!(ed.prompt(), Some(("/", "潮水連海平")));
}

/// **上屏也要落在每一段選區上——`r` 和 `f` 那兩支也是**。
///
/// #405 Phase 4 把插入接進了 `edit_each`，`insert_committed` 裏兩個早退的分支也
/// 要接：三個光標按 `r` 再打一個「好」，三段全換，與按 `r` 再敲一個字母一樣。
/// **同一個鍵，中文和西文一個答案。**
#[test]
fn a_commit_under_many_cursors_reaches_every_one_of_them() {
    // ① `r` ＋ 上屏：三段全換，和 `r` ＋ 敲一個字母同一個結果形狀。
    let mut ed = typed("aa\nbb\ncc\n");
    press(&mut ed, "CCr");
    ed.insert_committed("好友");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "好友a\n好友b\n好友c\n"
    );

    let mut ed = typed("aa\nbb\ncc\n");
    press(&mut ed, "CCrZ");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "Za\nZb\nZc\n",
        "西文那一路的對照"
    );

    // ② 一段選區的時候照舊。
    let mut ed = typed("aa\n");
    press(&mut ed, "r");
    ed.insert_committed("好");
    assert_eq!(ed.current_buffer().rope().to_string(), "好a\n");

    // ③ `f` ＋ 上屏：每一段各找各的，和 `f` ＋ 敲一個字母一樣。
    let mut ed = typed("甲乙\n丙乙\n");
    press(&mut ed, "CCf");
    ed.insert_committed("乙");
    let keyed = {
        let mut ed = typed("甲乙\n丙乙\n");
        press(&mut ed, "CCfZ");
        ed.secondary_selections().len()
    };
    assert_eq!(ed.secondary_selections().len(), keyed, "兩條路同樣多段動了");
}

/// **多光標下，一句話上屏八次只算一下 `u`**。
///
/// 插入模式下上屏不記撤回點（進插入那一下記過了），`edit_each` 在選區是複數的時
/// 候也不許自己再記一個——否則同一句話在一個光標下是一下 `u`，在四個光標下是八
/// 下。敲鍵那一路同樣不記。
#[test]
fn an_ime_commit_under_many_cursors_is_still_one_undo() {
    let mut ed = typed("甲\n乙\n");
    // 兩段選區：第一行、第二行。
    press(&mut ed, "ggC");
    assert!(!ed.secondary_selections().is_empty(), "兩個光標");
    press(&mut ed, "i");
    assert_eq!(ed.mode(), Mode::Insert);
    let before = ed.current_buffer().rope().to_string();
    ed.insert_committed("那");
    ed.insert_committed("年");
    ed.insert_committed("冬天");
    assert_ne!(ed.current_buffer().rope().to_string(), before);
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('u'));
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        before,
        "一次插入是一次撤銷，上屏幾次都一樣"
    );
}

/// **一次插入是一次撤銷，上屏也算在裏面**。
///
/// 撤銷以「一次編輯」為單位，不是每字回撤：一段 ASCII 只記一個點（進 Insert 時記
/// 的那一個，打字本身不記），上屏也不各自成段。
///
/// Warning: **兩家上游都是「從 insert 到 normal 算一次」**：helix 把插入期間的改動攢
/// 着、離開 Insert 時並成一條（`helix-term/src/ui/editor.rs` 上的註釋：
/// 「Store a history state if not in insert mode. This also takes care of
/// committing changes when leaving insert mode.」）；vim 的一個 undo block 同樣
/// 是一次 Insert。而中文是**打出來的**——一句話要上屏七八次，按上屏分段等於把一
/// 句話切成八次撤銷，而那一句在寫的人心裏是一次編輯。
#[test]
fn one_insert_is_one_undo_however_many_times_the_ime_committed() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    ed.insert_committed("那年冬天");
    ed.insert_committed("，雪下得很大");
    ed.insert_committed("。");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "那年冬天，雪下得很大。");
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "", "三次上屏是一次編輯");

    // 上屏和敲鍵混着打，也還是一次。
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    ed.insert_committed("第");
    for c in "1".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.insert_committed("章");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "第1章");
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "");

    // Warning: **兩次插入還是兩次撤銷**——合的是一次插入裏的上屏，不是所有的插入。
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    ed.insert_committed("上");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('a'));
    ed.insert_committed("下");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "上下");
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "上", "第二次插入自己一段");
}

/// **光標在 ruby 裏，源碼要露出來**。
///
/// 一行上只有一個 ruby 詞，從上一行 `j` 走下來——光標落在**第一個看得見的字**
/// 上，而標籤是藏起來的，所以那不是行首而是 `<ruby>` 後面。Warning: **兩種情形畫出來
/// 一模一樣**，不露的話 `i` 打進去的字悄悄跑進了標籤裏。露出源碼，位置就說得清
/// 了；這也正是 `**粗**` 的規矩（[`crate::markdown::hidden`]）。
#[test]
fn the_caret_inside_a_reading_shows_its_source() {
    let mut ed = typed("前面\n<ruby>immerhin<rt>這是一個單詞</rt></ruby>\n");
    // `:ruby-render full` 同時做兩件事：認得讀音，並且把它排出來。
    ed.execute(":ruby-render full").unwrap();

    // 光標不在那一行：標籤藏起來，注音排在旁邊。
    ed.goto_line(1);
    assert!(
        !ed.hidden_on_line(1).is_empty(),
        "別的行上，那一組的標籤是藏着的"
    );

    // 光標走到那一行：整組露出來。
    ed.goto_line(2);
    assert_eq!(
        ed.hidden_on_line(1),
        Vec::new(),
        "光標在裏面的那一組，源碼要看得見"
    );
}

/// **輸入法上屏也落在每一段選區上**（#405 Phase 4）。
///
/// Warning: `insert_committed` 是**前端直接叫的**，不走 `on_key`，所以 `edit_each` 那一層路由
/// 碰不到它——它自己要走每一段，否則四個光標打 `wo` 空格，「和」只落在最後一段上。
/// 中文是打出來的，多選區下不能上屏纔是真的不能用。
#[test]
fn a_committed_phrase_lands_at_every_selection() {
    let mut ed = typed("- 一\n- 二\n- 三\n- 四\n");
    press(&mut ed, "gg");
    press(&mut ed, "CCC");
    assert_eq!(ed.sel.len(), 4);
    press(&mut ed, "i");
    assert_eq!(ed.mode(), Mode::Insert);
    ed.insert_committed("和");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "和- 一\n和- 二\n和- 三\n和- 四\n",
        "{:?}",
        ed.current_buffer().text()
    );

    // Warning: 一次插入是一次撤銷，四段也是一次。
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "- 一\n- 二\n- 三\n- 四\n");
}

/// **`di`/`da` 之後輸入法不開，`df`/`dt` 之後開**。
///
/// 「`di（` 要的是一個全角括號」不是開的理由：**它等的那一個鍵多半根本不是要寫進
/// 去的字**——`diw` 的 `w` 是「詞」，`dip` 的 `p` 是「段」。開着輸入法的話 `w` 被
/// 當成碼上了屏，`diw` 往稿子裏插進一個「中」；關着而吃掉那一鍵的話，`diw` 什麽也
/// 不做。
///
/// 全角括號不靠這一條：`pair_family` 讓 `di(` 自己就認得（）〔〕「」。
#[test]
fn a_vim_operator_never_opens_the_input_method() {
    let waiting = |steps: &str| {
        let mut ed = typed("他說（不要走）然後走了。\n");
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed.wants_the_ime_for_test()
    };
    assert!(
        !waiting("di"),
        "di 等的是「詞」「段」「句」這種名字，不是一個字"
    );
    assert!(!waiting("da"), "da 也是");
    assert!(!waiting("ci"), "ci 也是");
    assert!(!waiting("d"), "光一個 d 在等動作，不是字符");
    assert!(!waiting("dg"), "dg 等的是 g 的下一鍵");
    // `f` 單獨找得到的字，帶算符也要找得到：`df`/`dt`/`cF`/`yT` 請輸入法來。
    for steps in ["df", "dt", "cF", "yT"] {
        assert!(waiting(steps), "{steps} 等的是稿子裏的字");
    }

    // 上屏的字走按鍵那一路：刪到「然」之前，`.` 再做一遍也一樣。
    let mut ed = typed("他說要走然後走了然後\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggdt");
    ed.insert_committed("然後");
    assert_eq!(
        ed.current_buffer().text(),
        "然後走了然後\n",
        "dt 然 刪到「然」之前"
    );
    assert!(ed.pending == Pending::None, "多出來的「後」不留下");
    press(&mut ed, "ldf");
    ed.insert_committed("然");
    assert_eq!(ed.current_buffer().text(), "然後\n", "df 然 連「然」一起刪");

    // 中文狀態下 `)` 上屏成 `）`，照樣找得到代碼裏的半角括號。
    let mut ed = typed("call(x, y);\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggfxdt");
    ed.insert_committed("）");
    assert_eq!(
        ed.current_buffer().text(),
        "call();\n",
        "dt） 刪到半角 ) 之前"
    );

    // 半角鍵就認得全角括號，所以那一族從頭到尾用不着輸入法。
    let mut ed = typed("他說（不要走）然後走了。\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    // 他0 說1 （2 不3 要4 走5 ）6 —— 停在「要」上，括號裏面。
    press(&mut ed, "4ldi(");
    assert_eq!(
        ed.current_buffer().text(),
        "他說（）然後走了。\n",
        "半角鍵刪全角括號裏的話"
    );
}

/// **`mi`/`ma` 之後也不開輸入法**。
///
/// 和上面那一支是同一個理由：這裏不解掛系統輸入法，也不讓 yume 輸入中文，那一鍵
/// 必須是一個 ASCII 字母——否則 `mam` 最後那個 `m` 會變成輸入法候選框。
///
/// 它等的是**物件的名字**：`mik` 的 `k` 是「標記」、`mis` 的 `s` 是「句」、`mip`
/// 的 `p` 是「段」。開着輸入法，那一鍵被當成碼吃掉，`mam` 就按不出來。
#[test]
fn an_object_prefix_never_opens_the_input_method() {
    let waiting = |preset: &str, steps: &str| {
        let mut ed = typed("他說（不要走）然後走了。\n");
        ed.execute(&format!(":keymap {preset}")).unwrap();
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed.wants_the_ime_for_test()
    };
    assert!(
        !waiting("helix", "mi"),
        "mi 等的是「詞」「段」「句」這種名字"
    );
    assert!(!waiting("helix", "ma"), "ma 也是");
    // vim 可視模式的 `vi`/`va` 是同一個 `Pending`，所以一起好了。
    assert!(!waiting("vim", "vi"), "vim 的 vi 同族");
    assert!(!waiting("vim", "va"), "vim 的 va 同族");

    // Warning: **要寫進稿子的那幾個照舊開。** 這一修只摘掉「等名字」的那一族，
    // 別把 `f`/`r`/`ms`/`mr` 一起摘了——那幾個等的真是一個字（`f，`、`ms「`）。
    assert!(waiting("helix", "f"), "f 找的是稿子裏的一個字");
    assert!(waiting("helix", "r"), "r 換上去的是一個字");
    assert!(waiting("helix", "ms"), "ms 圍上去的是一對真標點");
    assert!(waiting("helix", "mr"), "mr 換的也是");

    // Warning: **摘掉的只是「請輸入法來」，不是「拒收非 ASCII」。** 挂不起系統輸入
    // 法的平臺上 `ma「` 照樣要管用，所以上屏那一路仍然收它。
    let mut ed = typed("他說（不要走）然後走了。\n");
    press(&mut ed, "gg");
    press(&mut ed, "ma");
    ed.insert_committed("（");
    assert!(
        ed.selection().1 > ed.selection().0,
        "輸入法真的送來一個全角括號，照樣選得中那一對"
    );
}

/// **中文改完按 `.`，要和西文一樣再改一處**。
///
/// `.` 重放的是鍵，而上屏是前端遞進來的字串，不走 `on_key`——所以上屏也要記進重放
/// 裏，否則只重放 `c` 和 `Esc`：目標被刪掉，什麽都不補回去，兩下 `u` 纔救得回來。
/// 而一句中文要上屏七八次，`n.n.n.` 正是校稿的那個迴圈。
#[test]
fn a_dot_after_a_chinese_change_puts_the_chinese_back() {
    let mut ed = typed("甲：乙\n甲：乙\n");
    press(&mut ed, "gg");
    // 西文那一路先立個標杆：`c` 打一個字，`.` 到下一處再來一次。
    press(&mut ed, "cX");
    ed.on_key(Key::Esc);
    press(&mut ed, "j");
    press(&mut ed, "gh.");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "X：乙\nX：乙\n",
        "西文：兩處都改了"
    );

    // 中文那一路要給出同一個答案。
    let mut ed = typed("甲：乙\n甲：乙\n");
    press(&mut ed, "gg");
    press(&mut ed, "c");
    ed.insert_committed("紅");
    ed.on_key(Key::Esc);
    press(&mut ed, "j");
    press(&mut ed, "gh.");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "紅：乙\n紅：乙\n",
        "中文：兩處都改了"
    );
}

/// **A counted IME `r` keeps its count for `.`**: `2r銀` then `l.` writes two
/// more, as `2rX` then `l.` does in nvim.
#[test]
fn a_counted_ime_replace_repeats_with_its_count() {
    let mut ed = typed_vim("錢錢錢錢錢錢\n");
    press(&mut ed, "2r");
    ed.insert_committed("銀");
    press(&mut ed, "l.");
    assert_eq!(ed.current_buffer().text(), "銀銀銀銀錢錢\n");
}

/// **A Visual `r` answered by the input method leaves `gv` on what it
/// wrote over**, as the key does: the commit ends Visual mode, and the
/// selection it ended is the one `gv` and `` `> `` find.
#[test]
fn a_visual_r_answered_by_the_ime_keeps_the_last_selection() {
    let mut ed = typed_vim("天地玄黄\n宇宙洪荒\n日月盈昃\n");
    keyed(&mut ed, "jvlr");
    ed.insert_committed("好");
    assert_eq!(ed.current_buffer().text(), "天地玄黄\n好好洪荒\n日月盈昃\n");
    keyed(&mut ed, "gvd");
    assert_eq!(ed.current_buffer().text(), "天地玄黄\n洪荒\n日月盈昃\n");
}
