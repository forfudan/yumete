//! Completion: of commands and arguments on the command line, of words while
//! typing, and the word and reference panels.

use super::*;

/// `::` is a second mode, not a longer `:` line (Feature #224).
#[test]
fn a_second_colon_opens_the_search_over_what_the_commands_do() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.mode(), Mode::Command);
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.mode(), Mode::Lookfor);
    assert_eq!(
        ed.prompt(),
        Some(("::", "")),
        "and it says which line it is"
    );
    // Backspacing it empty goes back to `:` — the second colon is the last
    // thing there was to take back — and again from there to the page.
    ed.on_key(Key::Backspace);
    assert_eq!(ed.mode(), Mode::Command);
    ed.on_key(Key::Backspace);
    assert_eq!(ed.mode(), Mode::Normal);
}

/// Only on an **empty** line: `:s/:/：/` is a substitution with two colons
/// in it, and must not be typed in another mode.
#[test]
fn a_colon_further_along_the_line_is_only_a_colon() {
    let mut ed = Editor::new();
    for c in ":s/".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.mode(), Mode::Command);
    assert_eq!(ed.prompt(), Some((":", "s/:")));
}

/// The whole point of the mode: the reader is thinking 「竖排」 and the
/// command is called `vertical`.
#[test]
fn a_chinese_word_on_that_line_finds_the_english_command() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Char(':'));
    ed.insert_committed("竖排");
    assert_eq!(ed.prompt(), Some(("::", "竖排")), "committed onto the line");
    let (found, focus) = ed.lookfor_menu();
    let names: Vec<String> = found.iter().map(|h| h.written()).collect();
    assert_eq!(
        names.first().map(String::as_str),
        Some("vertical"),
        "{names:?}"
    );
    assert_eq!(focus, 0);
    // **⇥ 走一格，繞回去**：這是挑第二條、第三條的辦法，腳注寫的就是 ⇥，不只是
    // 方向鍵。
    ed.on_key(Key::Tab);
    assert_eq!(ed.lookfor_menu().1, 1, "⇥ 走到第二條");
    ed.on_key(Key::BackTab);
    assert_eq!(ed.lookfor_menu().1, 0, "⇤ 走回來");
    // **Enter 做掉挑中的那一條**：單子上那一行本來就看得見，不必先寫到 `:` 上再
    // 按一次 Enter。
    ed.on_key(Key::Enter);
    assert_eq!(ed.mode(), Mode::Normal, "做完就回正文");
    assert_eq!(ed.layout(), crate::zong::Layout::Vertical, "真的轉成竖排了");
}

/// A typed abbreviation is a subsequence, and the answer is a **subcommand**
/// — the flat list is the whole tree, not the two dozen top-level words.
#[test]
fn an_abbreviation_reaches_a_word_a_command_takes() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Char(':'));
    for c in "tbsort".chars() {
        ed.on_key(Key::Char(c));
    }
    let (found, _) = ed.lookfor_menu();
    let names: Vec<String> = found.iter().map(|h| h.written()).collect();
    assert!(names.iter().any(|n| n == "table-sort"), "{names:?}");
    // Down walks the list, and the next keystroke of the query puts the
    // highlight back on top — the third row for `竖` is not the third row
    // for `竖排`.
    ed.on_key(Key::Down);
    assert_eq!(ed.lookfor_menu().1, 1);
    ed.on_key(Key::Char('x'));
    assert_eq!(ed.lookfor_menu().1, 0);
}

#[test]
fn tab_cycles_the_command_completion() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    for c in "ru".chars() {
        ed.on_key(Key::Char(c));
    }
    // Tab walks the matches, writing each onto the line — `ruby`, `rulers`
    // and `run` all start with `ru`, in the menu's alphabetical order.
    ed.on_key(Key::Tab);
    assert_eq!(
        ed.prompt(),
        Some((":", "ruby")),
        "one `ruby` family now, folded (#369)"
    );
    ed.on_key(Key::Tab);
    assert_eq!(ed.prompt(), Some((":", "rulers")));
    ed.on_key(Key::Tab);
    assert_eq!(ed.prompt(), Some((":", "run")));
    // …and the prefix is remembered rather than re-read from the line, so
    // walking back returns to the same one instead of starting over from
    // what Tab just wrote.
    ed.on_key(Key::BackTab);
    assert_eq!(ed.prompt(), Some((":", "rulers")));

    // Typing abandons the completion, so the next Tab starts from the line.
    ed.on_key(Key::Char('x'));
    assert_eq!(ed.command_menu().1, None);
}

/// **`C-p`/`C-n` 走歷史，`Tab`/`S-Tab` 走單子**（照 helix）。
///
/// vim 裏 `C-n`/`C-p` 上下翻命令歷史；一按冒號就彈出補全窗口時，它們仍翻歷史，
/// 不翻補全。helix 的 `ui/prompt.rs` 把 `ctrl!('p') | key!(Up)` 擺在同一個 arm
/// 裏走歷史，`Tab` 走補全。
#[test]
fn ctrl_p_and_ctrl_n_walk_the_history_while_tab_walks_the_menu() {
    let mut ed = Editor::new();
    // 兩條歷史：翻的時候新的在前。
    for line in ["rulers", "run"] {
        ed.on_key(Key::Char(':'));
        for c in line.chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
    }
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.prompt(), Some((":", "")), "空行");
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(ed.prompt(), Some((":", "run")), "最近那一條");
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(ed.prompt(), Some((":", "rulers")), "再往回一條");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(ed.prompt(), Some((":", "run")), "往回走得了");
    // **兩個方向各從一頭起**（照 helix）：空行上 `C-n` 去最舊那一條，於是一個鍵
    // 往一個方向就能走完整張單子。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(
        ed.prompt(),
        Some((":", "rulers")),
        "空行上 C-n 是最舊那一條"
    );
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(ed.prompt(), Some((":", "run")));
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(ed.prompt(), Some((":", "run")), "停在最新，不繞回去");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Ctrl('p'));
    // **`Up`/`Down` 是同一件事**，同 helix 那個 arm。
    ed.on_key(Key::Up);
    assert_eq!(ed.prompt(), Some((":", "rulers")));
    ed.on_key(Key::Down);
    assert_eq!(ed.prompt(), Some((":", "run")));

    // **歷史不按前綴過濾**（helix 的 `change_history` 一個字符都不比）：打了 `c`
    // 再翻，翻出來的還是上一條命令，不是「以 c 開頭的上一條」。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Char('c'));
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(ed.prompt(), Some((":", "run")));

    // ⇥ 走的是看得見那張單子，和歷史各走各的。
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    for c in "ru".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Tab);
    assert_eq!(ed.prompt(), Some((":", "ruby")));
    ed.on_key(Key::Tab);
    assert_eq!(ed.prompt(), Some((":", "rulers")));
    ed.on_key(Key::BackTab);
    assert_eq!(ed.prompt(), Some((":", "ruby")));
}

/// 同一對鍵在 `::` 那張單子上。
#[test]
fn ctrl_n_and_ctrl_p_walk_the_lookfor_list_like_tab() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Char(':'));
    for c in "keymap".chars() {
        ed.on_key(Key::Char(c));
    }
    let rows = ed.lookfor_menu().0.len();
    assert!(rows >= 3, "這一式要一張有幾行的單子，拿到 {rows} 行");
    assert_eq!(ed.lookfor_menu().1, 0);
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(ed.lookfor_menu().1, 1);
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(ed.lookfor_menu().1, 2);
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(ed.lookfor_menu().1, 1);
    // ⇥ 和它們是同一格光標。
    ed.on_key(Key::Tab);
    assert_eq!(ed.lookfor_menu().1, 2);
}

#[test]
fn the_command_line_guesses_the_rest_of_the_name() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    for c in "reco".chars() {
        ed.on_key(Key::Char(c));
    }
    assert_eq!(ed.prompt_ghost(), "ver", "the rest of `recover`");

    // Tab takes the guess, and then there is nothing left to guess.
    ed.on_key(Key::Tab);
    assert_eq!(ed.prompt(), Some((":", "recover")));
    assert_eq!(ed.prompt_ghost(), "", "the line is the completion now");

    // Nothing is guessed before anything is typed, or once arguments start.
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.prompt_ghost(), "");
    for c in "w draf".chars() {
        ed.on_key(Key::Char(c));
    }
    assert_eq!(ed.prompt_ghost(), "", "a file name is not a command name");
}

/// The guess and Tab are two spellings of one answer, so they have to
/// spell it the same way. A deep name (#223) is answered with its whole
/// path — `:xing` is `yume scheme xingchen` — never with the leaf alone,
/// which as a line parses as nothing.
///
/// Not `:sch`: `:table schema` (#218) answers to it as well. A prefix two
/// commands answer to is a fine thing for the menu and a poor thing to
/// assert about; a leaf only one word in the tree carries is the case this
/// test is here for.
#[test]
fn the_guess_and_tab_agree_on_a_deep_name() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    for c in "xing".chars() {
        ed.on_key(Key::Char(c));
    }
    let (_, before) = ed.prompt().expect("a command line");
    let before = before.to_string();
    let guessed = format!("{before}{}", ed.prompt_ghost());
    ed.on_key(Key::Tab);
    let (_, tabbed) = ed.prompt().expect("a command line");
    assert_eq!(
        tabbed, "yume-scheme xingchen",
        "the deep answer is the whole path",
    );
    assert!(
        guessed == before || guessed == tabbed,
        "the guess says {guessed:?} and Tab says {tabbed:?}",
    );
}

#[test]
fn a_search_guesses_the_last_pattern() {
    let mut ed = typed("春江潮水連海平，海上明月共潮生");
    // Search once…
    ed.on_key(Key::Char('/'));
    for c in "潮水".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);

    // …and the next search offers the whole of it back before a single
    // key is typed (#274): `/⏎` is 「再找一次這個」, and the prompt says so
    // instead of leaving the writer to remember what it was.
    ed.on_key(Key::Char('/'));
    assert_eq!(ed.prompt_ghost(), "潮水", "the whole of the last pattern");
    ed.on_key(Key::Esc);

    // …and the rest of it once a prefix has been typed.
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Char('潮'));
    assert_eq!(ed.prompt_ghost(), "水");
    ed.on_key(Key::Tab);
    assert_eq!(ed.prompt(), Some(("/", "潮水")));
    ed.on_key(Key::Enter);
    assert_eq!(ed.selection(), (2, 4), "and it runs");
    // The key that goes forward takes it too, as on every line with a guess.
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Char('潮'));
    ed.on_key(Key::Right);
    assert_eq!(ed.prompt(), Some(("/", "潮水")));
    ed.on_key(Key::Esc);

    // A pattern that is not a prefix of the last one is not guessed at.
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Char('海'));
    assert_eq!(ed.prompt_ghost(), "");
    // Rubbed out again, the guess comes back — an empty line is an empty
    // line however it got that way.
    ed.on_key(Key::Backspace);
    assert_eq!(ed.prompt_ghost(), "潮水");
    // And `Enter` on it runs the guess, which is what it always did.
    ed.on_key(Key::Enter);
    assert_eq!(ed.selection(), (2, 4), "round to the only 潮水 there is");
}

/// A command line with nothing on it guesses nothing: the `:` menu below
/// is already showing every command there is, and a whole command name in
/// grey where the writer has typed nothing reads as a line already begun.
#[test]
fn an_empty_command_line_guesses_nothing() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.prompt_ghost(), "");
}

#[test]
fn tab_leaves_arguments_alone() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(':'));
    for c in "w draft".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Tab);
    assert_eq!(
        ed.prompt(),
        Some((":", "w draft")),
        "a file name is not a command name"
    );
}

#[test]
fn the_completed_command_runs() {
    let mut ed = typed("春江潮水");
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Char('w'));
    ed.on_key(Key::Char('o'));
    ed.on_key(Key::Tab);
    assert_eq!(ed.prompt(), Some((":", "word")));
    ed.on_key(Key::Enter);
    assert!(ed.status().contains("分詞"), "{}", ed.status());
}

/// **一個詞配上命令名的哪一段都算**。
///
/// 搜 `:panel` 要看得到 `:yume-panel`。`:` 那一行比的是前綴，而命令名是連字符分
/// 段的路徑；猜的那一層是打分的，而 `panel` 在這張表裏信息量太低，`yume-panel`
/// 過不了那道門檻，所以段匹配要另算。
///
/// Warning: **靶是 `table`**：`panel` 一條前綴都配不上，測不出「前綴的排在段匹配
/// 前面」。
#[test]
fn a_word_anywhere_in_a_command_name_finds_it() {
    let mut ed = Editor::new();
    press(&mut ed, ":table");
    let (rows, _) = ed.command_menu();
    let names: Vec<&str> = rows.iter().map(|c| c.name).collect();
    // 前綴那幾條照舊在，而且在前面。
    assert_eq!(names.first(), Some(&"table"), "{names:?}");
    assert!(names.contains(&"table-render"), "{names:?}");
    // …而名字裏帶 `table` 的那幾條也撈到了。
    assert!(names.contains(&"yume-table"), "{names:?}");
    assert!(names.contains(&"convert-table"), "{names:?}");
    // 前綴的排在段匹配的前面：畫出來前者亮、後者淡。
    let prefix_last = names
        .iter()
        .rposition(|n| n.starts_with("table"))
        .expect("{names:?}");
    let segment_first = names
        .iter()
        .position(|n| *n == "yume-table")
        .expect("{names:?}");
    assert!(
        prefix_last < segment_first || names[..segment_first].contains(&"table"),
        "the prefix rows come first: {names:?}"
    );

    // **第一段不重複列**：`table-render` 是前綴配中的，不該再從段匹配進來一次。
    let twice = names.iter().filter(|n| **n == "table-render").count();
    assert_eq!(twice, 1, "{names:?}");

    // 打了參數就不是在打名字了，段匹配不插話。
    let mut ed = Editor::new();
    press(&mut ed, ":yume-panel ");
    let (rows, _) = ed.command_menu();
    assert!(
        rows.iter().all(|c| c.name != "wiki-panel"),
        "{:?}",
        rows.iter().map(|c| c.name).collect::<Vec<_>>()
    );
}

/// #418 二. The bracket already there is not written twice — a hand that
/// closes its brackets first is a hand this must not fight.
#[test]
fn a_closing_bracket_already_typed_is_left_alone() {
    let mut ed = typed("[^甲]\n\n[^甲]: 一\n");
    press(&mut ed, "ge");
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    for c in "[^]".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Left);
    ed.on_key(Key::Tab);
    assert!(
        ed.current_buffer().text().ends_with("[^甲]\n"),
        "one bracket, not two"
    );
}

/// **The words are read once per stay in Insert mode**: a word typed in
/// this stay is offered from the next one, and no key reads the book again.
#[test]
fn words_typed_now_are_offered_from_the_next_insert() {
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    let mut ed = typed("Donaudampfschiff\n");
    press(&mut ed, "Go");
    press(&mut ed, "Straßenbahn Straßen");
    assert!(
        labels(&ed).is_empty(),
        "typed in this stay: {:?}",
        labels(&ed)
    );
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);
    press(&mut ed, "o");
    press(&mut ed, "Straßen");
    assert_eq!(labels(&ed), ["Straßenbahn"]);
}

/// **A line past `:view-long-line` gives no words**: it is not cut into
/// words for `w`, and reading it on every key was the whole cost of typing
/// into a one-line minified file.
#[test]
fn a_line_past_the_limit_gives_no_words() {
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    let mut ed = typed("Donaudampfschiff und Straßenbahnhaltestelle\nDonaukanal\n");
    ed.set_long_line(Some(20));
    press(&mut ed, "Go");
    press(&mut ed, "Do");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(
        labels(&ed),
        ["Donaukanal"],
        "a short line still gives its words"
    );
}

/// Words of the open buffers are offered as you write: after
/// `word_completion` Latin letters (7, helix's `trigger-length`), matched
/// fuzzily; 漢字 after ⌈N/2⌉, only words longer than that; `C-n` at any length; Tab takes one.
#[test]
fn words_of_the_open_buffers_are_offered_as_you_write() {
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    let mut ed = typed("Straßenbahnhaltestelle und Donaudampfschiff\n");
    assert_eq!(ed.word_completion(), 7, "helix's trigger-length");
    press(&mut ed, "Go");
    press(&mut ed, "Straße");
    assert!(labels(&ed).is_empty(), "six letters are not seven");
    press(&mut ed, "n");
    assert_eq!(labels(&ed), ["Straßenbahnhaltestelle"]);
    ed.on_key(Key::Tab);
    assert_eq!(
        ed.current_buffer().text(),
        "Straßenbahnhaltestelle und Donaudampfschiff\nStraßenbahnhaltestelle\n"
    );
    // Fuzzily, as helix: `Ddampfs` is Donaudampfschiff.
    press(&mut ed, " Ddampfs");
    assert_eq!(labels(&ed), ["Donaudampfschiff"]);
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);
    // `C-n` asks at any length.
    press(&mut ed, "o");
    press(&mut ed, "Do");
    assert!(labels(&ed).is_empty());
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(labels(&ed), ["Donaudampfschiff"]);
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);
    // `0` turns it off.
    ed.set_word_completion(0);
    press(&mut ed, "o");
    press(&mut ed, "Donau");
    assert!(labels(&ed).is_empty());
    ed.on_key(Key::Esc);

    // 漢字: ⌈N/2⌉ of them, and only the longer words.
    let mut ed = typed("阿寧師兄走進書齋，阿寧也來了。\n");
    ed.set_segmenter(Box::new(crate::DictionarySegmenter::new(
        [
            ("阿寧師兄".to_string(), 100),
            ("阿寧".to_string(), 100),
            ("書齋".to_string(), 100),
        ],
        1,
    )));
    ed.set_word_completion(5);
    press(&mut ed, "Go");
    ed.insert_committed("阿");
    ed.insert_committed("寧");
    assert!(labels(&ed).is_empty(), "two are not ⌈5/2⌉ = 3");
    ed.insert_committed("師");
    assert_eq!(
        labels(&ed),
        ["阿寧師兄"],
        "only what is longer than the three typed"
    );
    ed.on_key(Key::Tab);
    assert!(ed.current_buffer().text().ends_with("\n阿寧師兄\n"));
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);
    // At 7, four 漢字: three open nothing.
    ed.set_word_completion(7);
    press(&mut ed, "o");
    ed.insert_committed("阿寧師");
    assert!(labels(&ed).is_empty(), "three are not ⌈7/2⌉ = 4");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(labels(&ed), ["阿寧師兄"], "C-n asks at any length");
}

/// Neutral prose that writes 长江三角洲, 中华人民共和国 and 图书馆 twice each,
/// with a dictionary that cuts all three, as a real one does.
fn place_names() -> Editor {
    let mut ed = typed(concat!(
        "上海位于长江三角洲东端，是中华人民共和国的直辖市。\n",
        "长江流域气候温和，长江三角洲人口密集。\n",
        "他在图书馆看书，图书馆旁边有书店，图书室很小。\n",
        "中华人民共和国成立以后，城市发展很快。\n",
    ));
    let words = "上海 长江 三角洲 东端 中华 人民 共和国 直辖市 流域 气候 温和 人口 密集 \
                 图书馆 图书室 图书 看书 旁边 书店 成立 以后 城市 发展 很快";
    ed.set_segmenter(Box::new(crate::DictionarySegmenter::new(
        words.split_whitespace().map(|w| (w.to_string(), 100)),
        1,
    )));
    ed
}

/// **What the open buffers write twice after the 漢字 typed is offered**,
/// though the segmenter cuts it: `长江` and `C-n` offer `长江三角洲`, never
/// the `长江三角` that always goes on to `洲`.
#[test]
fn a_repeated_run_of_han_is_offered_where_the_segmenter_cuts_it() {
    let mut ed = place_names();
    press(&mut ed, "Go");
    ed.insert_committed("长江");
    assert!(offered(&ed).is_empty(), "two are not ⌈7/2⌉ = 4");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(
        offered(&ed),
        ["长江三角洲"],
        "长江流域 is written once, 长江三角 always goes on"
    );
    ed.on_key(Key::Tab);
    assert!(ed.current_buffer().text().ends_with("\n长江三角洲\n"));

    let mut ed = place_names();
    press(&mut ed, "Go");
    ed.insert_committed("中华");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(
        offered(&ed),
        ["中华人民共和国"],
        "cut 中华 / 人民 / 共和国, written whole"
    );

    // Typed in the middle of a sentence: the tail that goes on somewhere is
    // the one completed, and the offer replaces only that tail.
    let mut ed = place_names();
    press(&mut ed, "Go");
    ed.insert_committed("那座城市位于长江");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(offered(&ed), ["长江三角洲"]);
    ed.on_key(Key::Tab);
    assert!(ed
        .current_buffer()
        .text()
        .ends_with("\n那座城市位于长江三角洲\n"));

    // Both copies go on with the same character: `长江三角洲的` ends on 的,
    // so it is not offered, and 长江三角洲 still is.
    let mut ed = typed("长江三角洲的人口很多。\n长江三角洲的城市很多。\n");
    ed.set_segmenter(Box::new(crate::DictionarySegmenter::new(
        "长江 三角洲 人口 城市 很多"
            .split_whitespace()
            .map(|w| (w.to_string(), 100)),
        1,
    )));
    press(&mut ed, "Go");
    ed.insert_committed("长江三角");
    assert_eq!(
        offered(&ed),
        ["长江三角洲"],
        "four open the list, and the 的 after both copies hides nothing"
    );
}

/// **A word of the index and a repeated run are one row**, the most written
/// first: `图书` offers `图书馆` (one character longer is a completion, as in
/// helix) once though both sources have it, then `图书室`, written once.
#[test]
fn repeated_runs_and_indexed_words_are_one_list_most_written_first() {
    let mut ed = place_names();
    press(&mut ed, "Go");
    ed.insert_committed("图书");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(offered(&ed), ["图书馆", "图书室"]);
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);
    // What was typed is never offered back.
    press(&mut ed, "o");
    ed.insert_committed("图书馆");
    ed.on_key(Key::Ctrl('n'));
    assert!(!offered(&ed).contains(&"图书馆".to_string()));
}

/// **Never from one 漢字**: `长` offers the word `长江` from the index and no
/// run, whether typed or asked for.
#[test]
fn a_single_han_never_offers_a_repeated_run() {
    let mut ed = place_names();
    ed.set_word_completion(1);
    press(&mut ed, "Go");
    ed.insert_committed("长");
    assert_eq!(offered(&ed), ["长江"]);
    ed.on_key(Key::Ctrl('x'));
    assert_eq!(offered(&ed), ["长江"]);
}

/// **While typing, the tail is ⌈N/2⌉ 漢字 at least**; `C-n` takes any.
#[test]
fn typing_completes_a_run_only_from_as_many_han_as_word_completion_says() {
    let mut ed = place_names();
    press(&mut ed, "Go");
    ed.insert_committed("位于长江");
    assert!(
        offered(&ed).is_empty(),
        "位于长江 is written once; 长江 is two, not four"
    );
    ed.insert_committed("三角");
    assert_eq!(offered(&ed), ["长江三角洲"], "长江三角 is four");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);
    ed.set_word_completion(3);
    press(&mut ed, "o");
    ed.insert_committed("长江");
    assert_eq!(offered(&ed), ["长江三角洲"], "⌈3/2⌉ = 2");
}

/// **A run that does not end on a word is not offered**: one that stops on
/// a particle, or on a 漢字 the segmenter leaves alone.
#[test]
fn a_repeated_run_ends_on_a_word_of_two_han_or_more() {
    let mut ed = typed("他说图书馆的书多。\n她说图书馆的人少。\n");
    ed.set_segmenter(Box::new(crate::DictionarySegmenter::new(
        ["图书馆", "图书"].map(|w| (w.to_string(), 100)),
        1,
    )));
    press(&mut ed, "Go");
    ed.insert_committed("说图");
    ed.on_key(Key::Ctrl('n'));
    // 说图书馆 is written twice and goes on to 的 every time; 说图书馆的
    // ends on 的, so it is 说图书馆 that is offered.
    assert_eq!(offered(&ed), ["说图书馆"]);
    ed.on_key(Key::Esc);
    press(&mut ed, "o");
    ed.insert_committed("图");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(offered(&ed), ["图书馆"], "one typed, one tried");
    // With no dictionary every 漢字 is a word, and no run ends on one.
    let mut ed = place_names();
    ed.set_segmenter(Box::new(CategorySegmenter));
    press(&mut ed, "Go");
    ed.insert_committed("长江");
    ed.on_key(Key::Ctrl('n'));
    assert!(offered(&ed).is_empty());
}

/// A simplified character finds the traditional words and the other way
/// round, and on `C-n` full pinyin spells 漢字 words.
#[test]
fn chinese_words_are_found_by_either_form_and_by_pinyin() {
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    let mut ed = typed("在書齋读书，书房也好。\n");
    ed.set_segmenter(Box::new(crate::DictionarySegmenter::new(
        [
            ("書齋".to_string(), 100),
            ("书房".to_string(), 100),
            ("读书".to_string(), 100),
        ],
        1,
    )));
    ed.set_word_completion(1);
    press(&mut ed, "Go");
    ed.insert_committed("书");
    assert_eq!(labels(&ed), ["书房", "書齋"], "written as in the file");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);
    press(&mut ed, "o");
    press(&mut ed, "shuzhai");
    assert!(labels(&ed).is_empty(), "pinyin waits for C-n");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(labels(&ed), ["書齋"]);
    ed.on_key(Key::Tab);
    assert!(
        ed.current_buffer().text().ends_with("\n書齋\n"),
        "the letters are replaced"
    );
    ed.on_key(Key::Esc);
    press(&mut ed, "o");
    press(&mut ed, "shu");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(
        labels(&ed),
        ["書齋", "书房"],
        "書齋 is in the file twice now"
    );
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);
    press(&mut ed, "o");
    press(&mut ed, "shuzh");
    ed.on_key(Key::Ctrl('n'));
    assert!(labels(&ed).is_empty(), "whole syllables only, as search");
}

/// A word that starts with what was typed comes first, in the case typed:
/// `when` gets `whenever` and not `When` (that is what was typed), `When`
/// gets `Whenever`, `WHEN` gets `WHENEVER`; a name with a capital inside
/// stays as written; words that only hold the letters in order come after.
#[test]
fn a_word_is_completed_in_the_case_typed_before_fuzzy_matches() {
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    let mut ed = typed("When it rains, whenever. JavaScript and HTML. A worth.\n");
    ed.set_word_completion(4);
    let ask = |ed: &mut Editor, word: &str| {
        press(ed, "Go");
        press(ed, word);
        let got = labels(ed);
        ed.on_key(Key::Esc);
        ed.on_key(Key::Esc);
        got
    };
    assert_eq!(ask(&mut ed, "when"), ["whenever"]);
    assert_eq!(ask(&mut ed, "When"), ["Whenever"]);
    assert_eq!(ask(&mut ed, "WHEN"), ["WHENEVER"]);
    assert_eq!(ask(&mut ed, "java"), ["JavaScript"]);
    assert_eq!(ask(&mut ed, "html"), ["HTML"]);
    // By hand, at two letters: the completions, then the fuzzy one. A fresh
    // buffer, since the lines above are words now too (`WHEN` among them).
    let mut ed = typed("When it rains, whenever. A worth.\n");
    press(&mut ed, "Go");
    press(&mut ed, "wh");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(labels(&ed), ["when", "whenever", "worth"]);
}

/// A path is completed where it is typed: any word with a `/` in it, or
/// anything right after `](`, relative to the file's folder.
#[test]
fn a_path_is_completed_where_it_is_typed() {
    let dir = tmp().join(format!("yumete-path-offers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    std::fs::write(dir.join("chapter1.md"), "").unwrap();
    std::fs::write(dir.join("drafts").join("note.md"), "").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("chapter1.md")).unwrap();
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    press(&mut ed, "i");
    press(&mut ed, "see [it](ch");
    assert_eq!(labels(&ed), ["chapter1.md"]);
    press(&mut ed, ") and ./dr");
    assert_eq!(labels(&ed), ["drafts/"]);
    ed.on_key(Key::Tab);
    press(&mut ed, "n");
    assert_eq!(labels(&ed), ["note.md"]);
    ed.on_key(Key::Tab);
    assert_eq!(
        ed.current_buffer().text(),
        "see [it](ch) and ./drafts/note.md"
    );

    // In a link a space is written `%20` and a `%` `%25`, as VS Code writes
    // them, and what was typed so is read back; `gL` opens the file.
    std::fs::write(dir.join("my notes 50%.md"), "").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("chapter1.md")).unwrap();
    press(&mut ed, "i");
    press(&mut ed, "[a](my");
    assert_eq!(labels(&ed), ["my%20notes%2050%25.md"]);
    press(&mut ed, "%20no");
    assert_eq!(labels(&ed), ["my%20notes%2050%25.md"]);
    ed.on_key(Key::Tab);
    press(&mut ed, ")");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "[a](my%20notes%2050%25.md)");
    press(&mut ed, "gglgL");
    assert_eq!(
        ed.current_buffer().display_name(),
        "my notes 50%.md",
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// A shell line completes file names after its first word, from the working
/// directory, folders with a `/`, hidden ones only after a `.`; Tab and S-Tab
/// walk them over the word.
#[test]
fn a_shell_line_completes_file_names() {
    let dir = tmp().join(format!("yumete-shell-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    for name in ["chapter1.md", "chapter2.md", ".hidden"] {
        std::fs::write(dir.join(name), "").unwrap();
    }
    let mut ed = typed("x\n");
    assert!(ed.set_working_dir(&dir));
    let line = |ed: &Editor| ed.prompt().map(|(_, t)| t.to_string()).unwrap_or_default();
    let offers = |ed: &Editor| {
        ed.shell_offers()
            .map(|(list, _, _)| list)
            .unwrap_or_default()
    };

    press(&mut ed, ":!wc ch");
    assert_eq!(offers(&ed), ["chapter1.md", "chapter2.md"]);
    assert_eq!(
        ed.shell_offers().map(|(_, _, lead)| lead).as_deref(),
        Some("wc ")
    );
    ed.on_key(Key::Tab);
    assert_eq!(line(&ed), "!wc chapter1.md");
    ed.on_key(Key::Tab);
    assert_eq!(line(&ed), "!wc chapter2.md");
    ed.on_key(Key::BackTab);
    assert_eq!(line(&ed), "!wc chapter1.md");
    ed.on_key(Key::Esc);

    press(&mut ed, ":sh ls d");
    assert_eq!(offers(&ed), ["drafts/"]);
    ed.on_key(Key::Esc);
    press(&mut ed, ":!ls .h");
    assert_eq!(offers(&ed), [".hidden"]);
    ed.on_key(Key::Esc);
    // A first word with nothing typed offers no programs: all of `$PATH` is
    // no list.
    press(&mut ed, ":!");
    assert!(ed.shell_offers().is_none());
    std::fs::remove_dir_all(&dir).ok();
}

/// **`::` 找的是命令**和**快捷鍵**。
///
/// 現有的查找命令同時找命令和快捷鍵，而不是另開一條。
#[test]
fn lookfor_finds_shortcuts_as_well_as_commands() {
    use crate::lookfor::{self, What};

    // 打一個鍵的說明，找得到那個鍵。
    let found = lookfor::look("合併行");
    assert!(
        found.iter().any(|h| matches!(h.what, What::Keys(_))),
        "快捷鍵也進單子了：{:?}",
        found.iter().map(|h| h.written()).collect::<Vec<_>>()
    );

    // 命令還在，兩種混在同一張單子上按分數排。
    let found = lookfor::look("竖排");
    assert!(
        found.iter().any(|h| matches!(h.what, What::Command(_))),
        "命令還在"
    );

    // **很不像的那些不列出來**，而門檻是一個絕對分：按比例砍會在有一行原樣配中
    // 的時候把整張單子清空（`排序` 二十三條只剩三條），而那是「多給幾條讓人挑」
    // 的反面。
    let found = lookfor::look("竖排");
    assert!(
        found.iter().all(|h| h.score >= lookfor::FAR_ENOUGH),
        "尾巴上的噪音砍掉了"
    );
    assert!(found.len() > 5, "配得上的那些都列出來了：{}", found.len());

    // **一個字的查詢也配得到**：正文切成二字組，而查詢只有一個字的時候兩邊
    // 永遠不相等——「行」不能整張表一條都配不到。
    assert!(lookfor::look("行").len() > 10, "一個字也找得出一張單子");

    // 挑中一個鍵，`⇥` 按下去就是那個鍵——不是把它的名字寫進 `:` 裏。
    let mut ed = typed("上山\n下海\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Char(':'));
    for c in "合併行".chars() {
        ed.on_key(Key::Char(c));
    }
    let (found, _) = ed.lookfor_menu();
    let at = found.iter().position(|h| matches!(h.what, What::Keys(_)));
    if let Some(at) = at {
        for _ in 0..at {
            ed.on_key(Key::Down);
        }
        ed.on_key(Key::Enter);
        assert_eq!(ed.current_buffer().text(), "上山下海\n", "按下去的是那個鍵");
        assert_eq!(ed.mode, Mode::Normal, "按完就回正文，不是停在 : 上");
    }
}

/// **`:` 那一張單子按一次 ⇥ 不許換一套**。
///
/// 按 ⇥ 移到第二條，模糊匹配的命令不許不見——結果列表要穩定。猜出來的那幾條不能
/// 問**命令行現在那一行**，因為 ⇥ 剛把挑中的那一條寫了進去。
///
/// helix 同一個辦法：它的 ⇥（`change_completion_selection`）改命令行而**不叫**
/// `recalculate_completion`。
#[test]
fn tab_walks_the_command_list_without_reshuffling_it() {
    let mut ed = typed("那年冬天\n");
    ed.on_key(Key::Char(':'));
    for c in "buffer".chars() {
        ed.on_key(Key::Char(c));
    }
    let (rows, exact) = ed.command_rows();
    let before: Vec<&str> = rows.iter().map(|c| c.name).collect();
    assert!(exact >= 4, "前綴配中的有幾條：{exact}");
    assert!(rows.len() > exact, "後面還跟着猜出來的：{before:?}");

    // 一路 ⇥ 到底，每一步那張單子一字不變。
    for step in 1..=rows.len() {
        ed.on_key(Key::Tab);
        let (now, _) = ed.command_rows();
        let names: Vec<&str> = now.iter().map(|c| c.name).collect();
        assert_eq!(names, before, "第 {step} 下 ⇥ 之後單子換了");
    }

    // **猜出來的那幾條也走得到**：⇥ 走得到上面那幾條。
    let mut ed = typed("那年冬天\n");
    ed.on_key(Key::Char(':'));
    for c in "buffer".chars() {
        ed.on_key(Key::Char(c));
    }
    let (rows, exact) = ed.command_rows();
    let last = rows[rows.len() - 1].written();
    for _ in 0..rows.len() {
        ed.on_key(Key::Tab);
    }
    assert_eq!(
        ed.prompt(),
        Some((":", last.as_str())),
        "最後一下走到猜的那一條"
    );
    assert!(rows.len() > exact, "確實有猜出來的可走");

    // **空格之後不猜**：參數是檔名，不是命令名。`:w draft` 按 ⇥ 要留着 draft。
    let mut ed = typed("那年冬天\n");
    ed.on_key(Key::Char(':'));
    for c in "w draft".chars() {
        ed.on_key(Key::Char(c));
    }
    let (rows, exact) = ed.command_rows();
    assert_eq!(
        rows.len(),
        exact,
        "參數位置上一條都不猜：{:?}",
        rows.iter().map(|c| c.name).collect::<Vec<_>>()
    );
}

/// **一條補全只蓋得了它自己說的那一行，而且蓋不過行末**。
///
/// 兩件事都在 `offer_span` 裏守：
///
/// - `Offer::replacing` 讀 `character` 也讀兩個 `line`——丟掉 `line` 的話，服務器指
///   着別的行說的範圍被當成**光標這一行**的列號，正文裏憑空少一截。
/// - `Rope::line` 把行末那個換行符一起交出來，而 `char_column` 對「超出行尾」的
///   答覆是「行尾」——一個數過了頭的 `end` 會指到下一行的頭上，`overwrite` 把換
///   行符吃掉，兩行併成一行。
#[test]
fn a_completion_covers_only_the_line_it_names_and_never_the_break() {
    use crate::lsp::{Offer, Replacing};
    let offer = |line: usize, from: usize, to: usize| Offer {
        label: "counted".into(),
        insert: "counted".into(),
        kind: 0,
        detail: None,
        filter: None,
        replacing: Some(Replacing { line, from, to }),
        deprecated: false,
    };

    // 擺好一條待選的，光標停在那一行的行尾。
    let stand = |text: &str, line: usize, one: crate::lsp::Offer| -> Editor {
        let mut ed = typed(text);
        ed.goto_line(line);
        let rope = ed.current_buffer().rope().clone();
        let at = crate::motion::line_end(&rope, rope.line_to_char(line - 1));
        ed.set_cursor(at);
        ed.offering = Some(crate::editor::Offering {
            buffer: ed.current_buffer().id(),
            at,
            items: vec![one],
            chosen: None,
            prefill: None,
            server: None,
        });
        ed
    };

    // 範圍指着**別的行**：什麼都不蓋，只在光標處插入。
    let mut ed = stand("第一行。\n第二行 cou\n", 2, offer(0, 0, 3));
    assert!(ed.choose_offer(true), "{}", ed.status());
    assert_eq!(
        ed.current_buffer().text(),
        "第一行。\n第二行 coucounted\n",
        "第一行一個字都没動"
    );

    // 數過了頭的 `end`：蓋到行尾為止，換行符留着。
    let mut ed = stand("第二行 cou\n後面一行。\n", 1, offer(0, 4, 999));
    assert!(ed.choose_offer(true), "{}", ed.status());
    assert_eq!(
        ed.current_buffer().text(),
        "第二行 counted\n後面一行。\n",
        "兩行没有併成一行"
    );
}

/// **一張補全單子只對問它的那一份稿子作數**。
///
/// 每一道閘不只問「光標還在原來那一格嗎」：光標的位置單獨認不出一份稿子——換一個
/// 緩衝區、光標恰好也在那一格上，`Tab` 就把**另一份檔算出來的那一段**蓋進眼前這一
/// 份。`gd` 那一支守的是同一個形狀的洞。
#[test]
fn a_completion_list_belongs_to_the_buffer_it_was_asked_about() {
    let offer = crate::lsp::Offer {
        label: "counted".into(),
        insert: "counted".into(),
        kind: 0,
        detail: None,
        filter: None,
        replacing: None,
        deprecated: false,
    };
    let mut ed = typed("甲\n");
    // 光標在第 0 格——「還在那一格嗎」答是，不足以讓單子認門。
    ed.set_cursor(0);
    let other = ed.current_buffer().id();
    ed.offering = Some(crate::editor::Offering {
        buffer: other.wrapping_add(1),
        at: 0,
        items: vec![offer],
        chosen: None,
        prefill: None,
        server: None,
    });
    assert!(
        ed.offers_here().is_none(),
        "別的稿子問出來的單子，這裏不算數"
    );
    assert!(!ed.choose_offer(true), "更不許蓋進來");
    assert_eq!(ed.current_buffer().text(), "甲\n", "一個字都没進來");
}

/// **`:/` 和 `:?` 什麼都不做**。
///
/// 它們不是 `/` 和 `?` 的別名：那樣**像 vim 而不是 vim**——vim 的 `:/式子` 是一個
/// 行地址（`:/foo/d` ＝ 跳到配得上的那一行再刪掉它），而別名跳的是匹配那一格。vim
/// 有的話就對齊它，不讓使用者意外：寧可没有，也不能讓人有錯誤的預期；行地址另做。
#[test]
fn a_colon_slash_is_not_a_command_at_all() {
    let mut ed = typed("那年冬天。\n冬天很冷。\n");
    ed.goto_line(1);
    let was = ed.caret_in_line();
    for line in [":/冬天", ":?冬天", ":/"] {
        assert!(ed.execute(line).is_err(), "{line} 不是一條命令");
        assert_eq!(ed.caret_in_line(), was, "{line} 也不許挪光標");
    }
    // 真的那個搜索照舊。
    press(&mut ed, "/冬天");
    ed.on_key(Key::Enter);
    assert_ne!(ed.caret_in_line(), was, "`/` 自己走得動");
}

/// **打了半個詞，單子就按那半個詞重排**：打完 `unwrap`，函數提示不許還照原來的
/// 次序。
///
/// 服務器給的是「這個點後面能接什麼」的全單（`isIncomplete: false` 的意思就是「接着
/// 打字自己篩」），所以這一頭不排就是不排——打完 `.unwrap` 頭三條還會是
/// `is_some_and`／`is_none_or`／`expect`。
#[test]
fn the_offer_list_is_ranked_by_what_has_been_typed() {
    let offer = |label: &str| crate::lsp::Offer {
        label: label.into(),
        insert: label.into(),
        kind: 2,
        detail: None,
        filter: None,
        replacing: None,
        deprecated: false,
    };
    // 服務器給的次序，照截圖。
    let from_the_server = || {
        vec![
            offer("is_some_and"),
            offer("is_none_or"),
            offer("expect"),
            offer("unwrap"),
            offer("unwrap_or"),
            offer("unwrap_or_else"),
            offer("UNWRAP_LOUD"),
            offer("map"),
        ]
    };

    let mut ed = typed("x\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Code(crate::code::Language::Rust));
    // 打出 `x.unwrap` 來，光標停在 `unwrap` 後面——`.` 之後那一段纔是要配的那
    // 半個詞（服務器給的 `label` 也只是方法名）。
    press(&mut ed, "A");
    for c in ".unwrap".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.completion_at = Some(ed.caret());
    ed.show_offers(from_the_server(), false);
    let (items, _) = ed.offers_here().expect("單子擺出來了");
    let order: Vec<&str> = items.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(
        order,
        [
            // 整個就是它
            "unwrap",
            // 前綴，大小寫也對——服務器給的次序在這一檔裏原樣保留
            "unwrap_or",
            "unwrap_or_else",
            // 前綴，不計大小寫
            "UNWRAP_LOUD",
            // What does not match leaves the list, as in helix.
        ],
        "{order:?}"
    );

    // 什麼都還没打（剛打完一個 `.`）就不動服務器的次序——那時它的相關度是唯一
    // 的答案。
    let mut ed = typed("x\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Code(crate::code::Language::Rust));
    press(&mut ed, "A");
    ed.on_key(Key::Char('.'));
    ed.completion_at = Some(ed.caret());
    ed.show_offers(from_the_server(), false);
    let (items, _) = ed.offers_here().expect("單子擺出來了");
    assert_eq!(items[0].label, "is_some_and", "没打字就不重排");
}

/// **認詞不許把一個巨檔吐進內存**。
///
/// 「讀到一共 16 MB 就停」是在每一個檔**之前**問的，所以擋不住單一一個大檔：一個
/// 2 GB 的純文本會讓 `:word-discover-project` 跑 99 秒、峰值 8.2 GB，而它跑在畫面
/// 線程上。搜索按行流著讀，不設 4 MB 那道闸；這裏的保護在讀的那一步上。
#[test]
fn word_discovery_reads_a_budget_not_a_whole_file() {
    let dir = tmp().join(format!("yumete-discover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 預算是個參數：同一條「讀滿預算就停」的路，拿一個小預算和一個比它大一半的
    // 檔就走得到，不必真寫一個比 `DISCOVER_MAX_BYTES` 還大的檔。
    let budget = 64 * 1024;
    // 比預算大得多的一個檔：只讀預算那么多。
    let line = "春天裏的風很暖。\n";
    let big = line.repeat(budget * 3 / 2 / line.len());
    assert!(big.len() > budget, "靶子要比預算大");
    std::fs::write(dir.join("大.md"), &big).unwrap();
    // 一個二進制：連讀都不該讀。
    std::fs::write(dir.join("b.bin"), [0u8; 4096]).unwrap();

    let (_, files, han) = crate::editor::detect_words_within(&dir, &|_| false, budget);
    assert_eq!(files, 1, "二進制那個不算");
    // 讀進來的漢字數要對得上預算，而不是整個檔。
    let whole = crate::discover::han_count(&big);
    assert!(han < whole, "讀了 {han} 個漢字，整個檔有 {whole} 個——没停");
    assert!(han > 0, "也不該一個都没讀");
    // 每個漢字三個字節，所以讀進來的字節數不該超過預算。
    assert!(han * 3 <= budget + 64, "讀了 {han} 個漢字，比預算還多");

    std::fs::remove_dir_all(&dir).ok();
}

/// **Completion's edges.**
#[test]
fn completion_after_the_review() {
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    let offer = |label: &str| crate::lsp::Offer {
        label: label.into(),
        insert: label.into(),
        kind: 3,
        detail: None,
        filter: None,
        replacing: None,
        deprecated: false,
    };
    let dir = tmp().join(format!("yumete-complete-review-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let rs = dir.join("a.rs");
    std::fs::write(&rs, "\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&rs).unwrap();

    // A slash alone is not a path; a name or `./` is.
    press(&mut ed, "i");
    press(&mut ed, "x //");
    assert!(labels(&ed).is_empty(), "`//` lists nothing");
    press(&mut ed, " ./s");
    assert_eq!(labels(&ed), ["src/"]);
    press(&mut ed, "rc");
    assert_eq!(
        labels(&ed),
        ["src/"],
        "a folder typed in full still offers its slash"
    );
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);

    // No range from the server: the typed word is replaced, not doubled.
    press(&mut ed, "o");
    press(&mut ed, "pri");
    ed.take_completion_query();
    ed.show_offers(vec![offer("print")], false);
    ed.on_key(Key::Tab);
    assert!(
        ed.current_buffer().text().contains("\nprint"),
        "{:?}",
        ed.current_buffer().text()
    );
    ed.on_key(Key::Esc);

    // The answer belongs to the question sent, not to a newer one still waiting.
    press(&mut ed, "o");
    press(&mut ed, "s");
    assert!(ed.take_completion_query().is_some(), "sent at `s`");
    press(&mut ed, "e");
    ed.show_offers(
        vec![crate::lsp::Offer {
            label: "self".into(),
            insert: "self".into(),
            kind: 14,
            detail: None,
            filter: None,
            replacing: Some(crate::lsp::Replacing {
                line: 2,
                from: 0,
                to: 1,
            }),
            deprecated: false,
        }],
        false,
    );
    ed.on_key(Key::Tab);
    assert!(
        ed.current_buffer().text().ends_with("\nself\n"),
        "{:?}",
        ed.current_buffer().text()
    );

    // After Esc, an answer still on its way draws nothing.
    press(&mut ed, "o");
    press(&mut ed, "pr");
    ed.take_completion_query();
    ed.on_key(Key::Esc);
    ed.show_offers(vec![offer("print")], false);
    assert!(ed.offers_here().is_none(), "nothing over Normal mode");

    // `<` asks for a signature, but an empty answer does not float `len`'s docs.
    ed.set_signature_triggers(
        crate::code::Language::Rust.name(),
        vec!["(".into(), "<".into()],
    );
    press(&mut ed, "o");
    for c in "if v.len() <".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(ed.take_signature_query().is_some());
    ed.show_signature(None);
    assert!(
        ed.take_signature_doc_query().is_none(),
        "no hover fallback after `<`"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **vim's `.` after a word was completed writes the word**, not the
/// letters typed and the keys that walked the list (nvim: `quix C-n Esc`
/// then `.` writes `quixotical`), and the `C-y` that kept it is not played
/// as vim's `C-y` (the character above).
#[test]
fn dot_after_a_completed_word_writes_the_word() {
    for keep in [None, Some(Key::Ctrl('y'))] {
        let mut ed = typed_vim("quixotical\nfoo\nend\n");
        press(&mut ed, "jA quix");
        for _ in 0..3 {
            if ed.current_buffer().text().contains("foo quixotical") {
                break;
            }
            ed.on_key(Key::Ctrl('n'));
        }
        assert_eq!(
            ed.current_buffer().text(),
            "quixotical\nfoo quixotical\nend\n"
        );
        if let Some(key) = keep {
            ed.on_key(key);
        }
        press_keys(&mut ed, "\u{1b}G.");
        assert_eq!(
            ed.current_buffer().text(),
            "quixotical\nfoo quixotical\nend quixotical\n",
            "{keep:?}"
        );
    }
}

/// The line the caret is on, as the completion panel's tests read it.
fn caret_line(ed: &Editor) -> String {
    let rope = ed.current_buffer().rope();
    crate::motion::line_text(rope, rope.char_to_line(ed.sel.head())).to_string()
}

/// `harb` typed on a fresh line under `keymap`, the word list opened by hand:
/// `harbourside`, then `harbourmaster` (shorter first).
fn harbour_list(keymap: &str) -> Editor {
    let mut ed = typed("harbourmaster and harbourside walk\n");
    ed.execute(&format!(":keymap {keymap}")).unwrap();
    press(&mut ed, "Go");
    press(&mut ed, "harb");
    ed.on_key(Key::Ctrl('x'));
    let labels: Vec<String> = ed
        .completion_panel()
        .map(|p| p.rows.into_iter().map(|r| r.label).collect())
        .unwrap_or_default();
    assert_eq!(labels, ["harbourside", "harbourmaster"], "{keymap}");
    ed
}

/// **The completion panel's keys are helix's menu's**, measured against helix
/// 25.07.1 (its path completion: `Tab Tab Enter`, `C-n` then typing, `Tab Esc`,
/// `Tab C-c`, `S-Tab`, `Tab C-p`, `Tab Tab Tab`, `Tab Backspace`, Enter with
/// nothing chosen), under both keymaps; and vim's `C-y` / `C-e` while it is open.
#[test]
fn the_word_panel_takes_helix_menu_keys_under_both_keymaps() {
    for keymap in ["helix", "vim"] {
        let chosen = |ed: &Editor| ed.completion_panel().and_then(|p| p.chosen);
        // Each Tab writes the next one in; the ends meet; Enter keeps it,
        // closes the panel and breaks the line, as it does with no panel.
        let mut ed = harbour_list(keymap);
        assert_eq!(chosen(&ed), None, "{keymap}: nothing chosen until Tab");
        ed.on_key(Key::Tab);
        assert_eq!(caret_line(&ed), "harbourside", "{keymap}");
        assert_eq!(chosen(&ed), Some(0), "{keymap}");
        ed.on_key(Key::Tab);
        assert_eq!(caret_line(&ed), "harbourmaster", "{keymap}");
        ed.on_key(Key::Tab);
        assert_eq!(caret_line(&ed), "harbourside", "{keymap}: round the end");
        ed.on_key(Key::Tab);
        let lines = ed.current_buffer().rope().len_lines();
        ed.on_key(Key::Enter);
        assert_eq!(
            ed.current_buffer().rope().len_lines(),
            lines + 1,
            "{keymap}: Enter breaks the line"
        );
        let above = ed
            .current_buffer()
            .rope()
            .line(ed.current_buffer().rope().char_to_line(ed.sel.head()) - 1)
            .to_string();
        assert_eq!(
            above.trim_end(),
            "harbourmaster",
            "{keymap}: the choice kept on the line above"
        );
        assert_eq!(ed.mode(), Mode::Insert, "{keymap}");
        assert!(ed.completion_panel().is_none(), "{keymap}: closed");

        // `C-y` keeps it without the line break.
        let mut ed = harbour_list(keymap);
        ed.on_key(Key::Tab);
        let lines = ed.current_buffer().rope().len_lines();
        ed.on_key(Key::Ctrl('y'));
        assert_eq!(caret_line(&ed), "harbourside", "{keymap}");
        assert_eq!(
            ed.current_buffer().rope().len_lines(),
            lines,
            "{keymap}: C-y, no line break"
        );
        assert!(ed.completion_panel().is_none(), "{keymap}: closed");

        // `C-n` writes the first in, and typing on keeps it.
        let mut ed = harbour_list(keymap);
        ed.on_key(Key::Ctrl('n'));
        ed.on_key(Key::Char('x'));
        assert_eq!(caret_line(&ed), "harboursidex", "{keymap}");

        // `S-Tab` from nothing is the last; `C-p` and `Up` go back, `Down` on.
        let mut ed = harbour_list(keymap);
        ed.on_key(Key::BackTab);
        assert_eq!(caret_line(&ed), "harbourmaster", "{keymap}");
        ed.on_key(Key::Ctrl('p'));
        assert_eq!(caret_line(&ed), "harbourside", "{keymap}");
        ed.on_key(Key::Up);
        assert_eq!(caret_line(&ed), "harbourmaster", "{keymap}: round the top");
        ed.on_key(Key::Down);
        assert_eq!(caret_line(&ed), "harbourside", "{keymap}");

        // `Esc` keeps it, closes the panel and leaves Insert: one press.
        let mut ed = harbour_list(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode(), Mode::Normal, "{keymap}");
        assert!(
            ed.current_buffer().text().ends_with("harbourside\n"),
            "{keymap}"
        );

        // `C-c` takes the written one back out; Insert stays, typing goes on.
        let mut ed = harbour_list(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Ctrl('c'));
        assert_eq!(caret_line(&ed), "harb", "{keymap}");
        assert_eq!(ed.mode(), Mode::Insert, "{keymap}");
        assert!(ed.completion_panel().is_none(), "{keymap}: closed");
        ed.on_key(Key::Char('y'));
        assert_eq!(caret_line(&ed), "harby", "{keymap}");

        // vim's `C-y` is Enter and `C-e` is `C-c` while the panel is open.
        let mut ed = harbour_list(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Ctrl('y'));
        assert_eq!(caret_line(&ed), "harbourside", "{keymap}: C-y keeps");
        assert_eq!(ed.mode(), Mode::Insert, "{keymap}");
        assert!(ed.completion_panel().is_none(), "{keymap}");
        let mut ed = harbour_list(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Ctrl('e'));
        assert_eq!(caret_line(&ed), "harb", "{keymap}: C-e takes it back");
        assert_eq!(ed.mode(), Mode::Insert, "{keymap}");

        // `Backspace` keeps the choice and then takes its last letter.
        let mut ed = harbour_list(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Backspace);
        assert_eq!(caret_line(&ed), "harboursid", "{keymap}");

        // Nothing chosen: Enter is a line break, `C-c` only closes the panel.
        let mut ed = harbour_list(keymap);
        let lines = ed.current_buffer().rope().len_lines();
        ed.on_key(Key::Enter);
        assert_eq!(
            ed.current_buffer().rope().len_lines(),
            lines + 1,
            "{keymap}"
        );
        let mut ed = harbour_list(keymap);
        ed.on_key(Key::Ctrl('c'));
        assert_eq!(caret_line(&ed), "harb", "{keymap}");
        assert_eq!(ed.mode(), Mode::Insert, "{keymap}");
        assert!(ed.completion_panel().is_none(), "{keymap}");
    }
}

/// **`.` replays the word chosen**, not the letters typed before it.
#[test]
fn a_chosen_word_is_what_dot_repeats() {
    let mut ed = harbour_list("vim");
    ed.on_key(Key::Tab);
    ed.on_key(Key::Esc);
    press(&mut ed, ".");
    assert!(
        ed.current_buffer()
            .text()
            .ends_with("harbourside\nharbourside\n"),
        "{:?}",
        ed.current_buffer().text()
    );
    let mut ed = harbour_list("vim");
    ed.on_key(Key::Tab);
    ed.on_key(Key::Tab);
    ed.on_key(Key::Ctrl('c'));
    ed.on_key(Key::Esc);
    press(&mut ed, ".");
    assert!(
        ed.current_buffer().text().ends_with("harb\nharb\n"),
        "{:?}",
        ed.current_buffer().text()
    );
}

/// `[^` in the footnote fixture, under `keymap`, the panel open by itself.
fn footnote_panel(keymap: &str) -> Editor {
    let mut ed = typed("正文[^舊註]和[^7]。\n\n[^舊註]: 從前的話\n[^7]: 第七條\n");
    ed.execute(&format!(":keymap {keymap}")).unwrap();
    press(&mut ed, "gg");
    // Typed by hand, a `[` alone: auto-pairs would close it.
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    press(&mut ed, "A[^");
    assert!(
        ed.completion_panel().is_some(),
        "{keymap}: the panel opens by itself"
    );
    ed
}

/// **References take the same keys**: `Tab` writes the next one in, closing
/// bracket and all, `Enter` keeps it and breaks the line, `C-c` puts back
/// what was typed and the panel stays shut until the text moves on.
#[test]
fn the_reference_panel_takes_the_same_keys() {
    let first = |ed: &Editor| {
        ed.current_buffer()
            .text()
            .lines()
            .next()
            .unwrap_or_default()
            .to_string()
    };
    for keymap in ["helix", "vim"] {
        let mut ed = footnote_panel(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Tab);
        assert_eq!(
            ed.completion_panel().and_then(|p| p.chosen),
            Some(1),
            "{keymap}"
        );
        let lines = ed.current_buffer().rope().len_lines();
        ed.on_key(Key::Enter);
        assert_eq!(first(&ed), "正文[^舊註]和[^7]。[^7]", "{keymap}");
        assert_eq!(
            ed.current_buffer().rope().len_lines(),
            lines + 1,
            "{keymap}: Enter breaks the line"
        );
        assert_eq!(ed.mode(), Mode::Insert, "{keymap}");
        assert!(ed.completion_panel().is_none(), "{keymap}");

        let mut ed = footnote_panel(keymap);
        ed.on_key(Key::Down);
        ed.on_key(Key::Char('，'));
        assert_eq!(
            first(&ed),
            "正文[^舊註]和[^7]。[^舊註]，",
            "{keymap}: typing on keeps it"
        );

        let mut ed = footnote_panel(keymap);
        ed.on_key(Key::Up);
        assert_eq!(
            first(&ed),
            "正文[^舊註]和[^7]。[^1]",
            "{keymap}: Up from nothing is the last"
        );

        let mut ed = footnote_panel(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Ctrl('c'));
        assert_eq!(
            first(&ed),
            "正文[^舊註]和[^7]。[^",
            "{keymap}: C-c puts back what was typed"
        );
        assert_eq!(ed.mode(), Mode::Insert, "{keymap}");
        assert!(
            ed.completion_panel().is_none(),
            "{keymap}: and the panel stays shut"
        );
        ed.on_key(Key::Char('舊'));
        assert!(
            ed.completion_panel().is_some(),
            "{keymap}: typing on opens it again"
        );

        let mut ed = footnote_panel(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Ctrl('e'));
        assert_eq!(first(&ed), "正文[^舊註]和[^7]。[^", "{keymap}: C-e is C-c");

        let mut ed = footnote_panel(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Ctrl('y'));
        assert_eq!(
            first(&ed),
            "正文[^舊註]和[^7]。[^舊註]",
            "{keymap}: C-y is Enter"
        );
        assert!(ed.completion_panel().is_none(), "{keymap}");

        let mut ed = footnote_panel(keymap);
        ed.on_key(Key::Tab);
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode(), Mode::Normal, "{keymap}");
        assert_eq!(
            first(&ed),
            "正文[^舊註]和[^7]。[^舊註]",
            "{keymap}: Esc keeps it"
        );

        // Nothing chosen: `C-c` shuts the panel and writes nothing.
        let mut ed = footnote_panel(keymap);
        ed.on_key(Key::Ctrl('c'));
        assert!(ed.completion_panel().is_none(), "{keymap}");
        assert_eq!(ed.mode(), Mode::Insert, "{keymap}");
        assert_eq!(first(&ed), "正文[^舊註]和[^7]。[^", "{keymap}");
    }
}

/// **The brackets a reference closes with come and go with it**: written by
/// the pre-fill, stepped over when auto-pairs wrote them, and `C-c` leaves the
/// pair as it found it.
#[test]
fn a_reference_brings_its_brackets_and_takes_them_back() {
    // Auto-pairs on: `[` wrote its `]`, and the caret is inside `[^]`.
    let mut ed = typed("[^甲]\n\n[^甲]: 一\n");
    press(&mut ed, "ge");
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Enter);
    press(&mut ed, "[^");
    assert_eq!(caret_line(&ed), "[^]", "auto-pairs closed the bracket");
    ed.on_key(Key::Tab);
    assert_eq!(caret_line(&ed), "[^甲]", "one bracket, not two");
    ed.on_key(Key::Ctrl('c'));
    assert_eq!(caret_line(&ed), "[^]", "the pair as it was");
    ed.on_key(Key::Char('乙'));
    assert_eq!(caret_line(&ed), "[^乙]", "and the caret inside it");

    // `[[`: two brackets written, and gone again with `C-c`.
    let dir = tmp().join(format!("yumete-panel-brackets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("雨夜.md"), "# 雨夜\n").unwrap();
    std::fs::write(dir.join("here.md"), "見\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.open_file(dir.join("here.md")).unwrap();
    press(&mut ed, "A[[");
    ed.on_key(Key::Tab);
    assert_eq!(caret_line(&ed), "見[[雨夜]]");
    ed.on_key(Key::Ctrl('c'));
    assert_eq!(caret_line(&ed), "見[[");
    ed.on_key(Key::Char('雨'));
    ed.on_key(Key::Tab);
    ed.on_key(Key::Ctrl('y'));
    assert_eq!(caret_line(&ed), "見[[雨夜]]");
    std::fs::remove_dir_all(&dir).ok();
}

/// **The quiet column says what each row is**: nothing for a word; file,
/// folder or link for a path, a folder in the folder style; a server item's
/// kind as helix names it, a deprecated one crossed out.
#[test]
fn the_panel_says_what_each_word_path_and_server_item_is() {
    type Seen = Vec<(String, Option<String>, bool, bool)>;
    let notes = |ed: &Editor| -> Seen {
        ed.completion_panel()
            .map(|p| {
                p.rows
                    .into_iter()
                    .map(|r| (r.label, r.note, r.folder, r.deprecated))
                    .collect()
            })
            .unwrap_or_default()
    };
    let ed = harbour_list("helix");
    assert!(
        notes(&ed)
            .iter()
            .all(|(_, note, folder, _)| note.is_none() && !folder),
        "a word has no note"
    );

    let dir = tmp().join(format!("yumete-panel-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("harbours")).unwrap();
    std::fs::write(dir.join("harbour.md"), "").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("harbour.md"), dir.join("harbourlink")).unwrap();
    std::fs::write(dir.join("notes.md"), "\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("notes.md")).unwrap();
    press(&mut ed, "i./harb");
    let rows = notes(&ed);
    let row = |name: &str| {
        rows.iter()
            .find(|r| r.0 == name)
            .cloned()
            .unwrap_or_else(|| panic!("{name}: {rows:?}"))
    };
    assert_eq!(row("harbour.md").1, Some(say!("complete.kind.file")));
    assert!(!row("harbour.md").2);
    assert_eq!(row("harbours/").1, Some(say!("complete.kind.folder")));
    assert!(row("harbours/").2, "a folder is drawn as one");
    #[cfg(unix)]
    assert_eq!(row("harbourlink").1, Some(say!("complete.kind.link")));
    std::fs::remove_dir_all(&dir).ok();

    let dir = tmp().join(format!("yumete-panel-kinds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.rs"), "\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("a.rs")).unwrap();
    press(&mut ed, "ico");
    ed.take_completion_query();
    let offer = |label: &str, kind: i64, deprecated: bool| crate::lsp::Offer {
        label: label.into(),
        insert: label.into(),
        kind,
        detail: Some("fn() -> usize".into()),
        filter: None,
        replacing: None,
        deprecated,
    };
    ed.show_offers(
        vec![
            offer("count", 3, false),
            offer("Counter", 22, false),
            offer("cold", 0, true),
        ],
        false,
    );
    let rows = notes(&ed);
    assert_eq!(rows.len(), 3, "{rows:?}");
    let row = |name: &str| {
        rows.iter()
            .find(|r| r.0 == name)
            .cloned()
            .unwrap_or_else(|| panic!("{name}: {rows:?}"))
    };
    assert_eq!(
        row("count").1,
        Some(say!("complete.kind.function")),
        "the kind, not the detail"
    );
    assert_eq!(row("Counter").1, Some(say!("complete.kind.struct")));
    assert_eq!(row("cold").1, None, "no kind, no note");
    assert!(
        row("cold").3 && !row("count").3,
        "only the deprecated one is crossed out"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **References' notes**: the folder a page is in (the project's top in a
/// word), a heading's level and the heading it stands under, a footnote's
/// first words.
#[test]
fn the_panel_says_where_a_page_and_a_heading_are() {
    let dir = tmp().join(format!("yumete-panel-refs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["卷一", "人物"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(dir.join("卷一/第四章.md"), "# 第四章\n\n那一夜，見\n").unwrap();
    std::fs::write(
        dir.join("卷一/雨夜.md"),
        "# 雨夜\n\n## 雪落之前\n\n## 渡口\n\n### 船家的話\n\n## 天明\n",
    )
    .unwrap();
    std::fs::write(dir.join("人物/安寧.md"), "# 安寧\n").unwrap();
    std::fs::write(dir.join("地名辭典.md"), "地名\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.open_file(dir.join("卷一/第四章.md")).unwrap();
    ed.links_index();
    ed.goto_line(3);
    press(&mut ed, "A[[");
    let rows = ed.completion_panel().expect("the pages").rows;
    let note = |label: &str| {
        rows.iter()
            .find(|r| r.label.ends_with(label))
            .and_then(|r| r.note.clone())
    };
    assert_eq!(note("雨夜").as_deref(), Some("卷一/"), "{rows:?}");
    assert_eq!(note("安寧").as_deref(), Some("人物/"), "{rows:?}");
    assert_eq!(
        note("地名辭典"),
        Some(say!("complete.project-root")),
        "{rows:?}"
    );

    press(&mut ed, "雨夜#");
    let rows = ed.completion_panel().expect("the headings").rows;
    let notes: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r.label.as_str(), r.note.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(
        notes,
        [
            ("雨夜", "#"),
            ("雪落之前", "##"),
            ("渡口", "##"),
            ("船家的話", "### 渡口 ›"),
            ("天明", "##")
        ],
        "the one top heading is not repeated as every row's parent"
    );
    std::fs::remove_dir_all(&dir).ok();

    let ed = footnote_panel("helix");
    let rows = ed.completion_panel().expect("the notes").rows;
    assert_eq!(rows[0].label, "舊註", "the bracket it closes is not shown");
    assert_eq!(rows[0].note.as_deref(), Some("從前的話"));
}

/// **`Tab 补全 · 1/2` on the command row while the panel is open**, under
/// any message that row has to say.
#[test]
fn the_command_row_says_the_panel_keys_below_any_message() {
    let keys = |ed: &Editor| match ed.hint() {
        Hint::Keys(name, keys) => Some((
            name,
            keys.into_iter()
                .map(|(k, d)| (k.to_string(), d))
                .collect::<Vec<_>>(),
        )),
        _ => None,
    };
    let mut ed = harbour_list("helix");
    assert_eq!(
        keys(&ed),
        Some((
            String::new(),
            vec![("Tab".into(), say!("hint.complete-count", 2))]
        ))
    );
    ed.on_key(Key::Tab);
    assert_eq!(
        keys(&ed),
        Some((
            String::new(),
            vec![("Tab".into(), say!("hint.complete", 1, 2))]
        ))
    );
    ed.set_status("保存了".into());
    assert!(
        matches!(ed.hint(), Hint::Says(said) if said == "保存了"),
        "a message wins the row"
    );

    let mut ed = footnote_panel("vim");
    ed.on_key(Key::Tab);
    assert_eq!(
        keys(&ed),
        Some((
            String::new(),
            vec![("Tab".into(), say!("hint.complete", 1, 3))]
        ))
    );
}

/// **The word the caret stands inside is not offered to itself** (vim's
/// `C-n` skips the match where it started, measured in nvim 0.12): `quix`
/// typed in front of `end` offers `quixotical`, never `quixend`, and the
/// offer replaces only what is before the caret, under either keymap.
#[test]
fn completing_in_front_of_a_word_does_not_offer_the_word_across_the_caret() {
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    for vim in [true, false] {
        let mut ed = typed("a quixotical plan\nend\n");
        if vim {
            ed.execute(":keymap vim").unwrap();
            press(&mut ed, "ggji");
        } else {
            press(&mut ed, "ggjgsi");
        }
        press(&mut ed, "quix");
        ed.on_key(Key::Ctrl('n'));
        assert_eq!(labels(&ed), ["quixotical"], "vim keymap: {vim}");
        ed.on_key(Key::Ctrl('n'));
        ed.on_key(Key::Esc);
        assert_eq!(
            ed.current_buffer().text(),
            "a quixotical plan\nquixoticalend\n",
            "vim keymap: {vim}"
        );
    }
    // The same word written elsewhere is still a word of the text.
    let mut ed = typed("a quixend plan\nend\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggjiquix");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(labels(&ed), ["quixend"]);
}

/// **`C-n` and `C-p` with no list open are vim's** (`i_CTRL-N`, `i_CTRL-P`),
/// under both keymaps: one press opens the list with the first entry, or the
/// last, already written in. `C-x` opens it with nothing chosen.
#[test]
fn control_n_and_p_open_the_list_with_an_entry_written_in() {
    for keymap in ["helix", "vim"] {
        let open = |keys: Key| {
            let mut ed = typed("harbourmaster and harbourside walk\n");
            ed.execute(&format!(":keymap {keymap}")).unwrap();
            ed.execute(":flavor basic").ok();
            press(&mut ed, "Go");
            press(&mut ed, "harb");
            ed.on_key(keys);
            ed
        };
        let ed = open(Key::Ctrl('n'));
        assert_eq!(
            caret_line(&ed),
            "harbourside",
            "{keymap}: C-n writes the first in"
        );
        assert_eq!(
            ed.completion_panel().and_then(|p| p.chosen),
            Some(0),
            "{keymap}"
        );
        let ed = open(Key::Ctrl('p'));
        assert_eq!(
            caret_line(&ed),
            "harbourmaster",
            "{keymap}: C-p writes the last in"
        );
        assert_eq!(
            ed.completion_panel().and_then(|p| p.chosen),
            Some(1),
            "{keymap}"
        );
        let ed = open(Key::Ctrl('x'));
        assert_eq!(caret_line(&ed), "harb", "{keymap}: C-x only opens it");
        assert_eq!(
            ed.completion_panel().and_then(|p| p.chosen),
            None,
            "{keymap}"
        );
    }
}

/// **helix's `.` after a completion writes what was chosen** (helix
/// 25.07.1, path completion: `A ./qu Tab Tab Esc` then `j.` writes the same
/// file name again; `C-c` before `Esc` leaves `./qu` for both), not what
/// the list offers first at the new place, where a nearer word now stands.
#[test]
fn helix_dot_after_a_completion_writes_the_choice() {
    for (walk, end) in [
        (&[Key::Tab, Key::Tab][..], "quixotical"),
        (&[Key::Tab, Key::Tab, Key::Ctrl('c')][..], "quix"),
    ] {
        let mut ed = typed("quixotical quixotic\nfoo\nend\n");
        press(&mut ed, "jA quix");
        ed.on_key(Key::Ctrl('x'));
        for &key in walk {
            ed.on_key(key);
        }
        ed.on_key(Key::Esc);
        let line = |ed: &Editor, n: usize| {
            ed.current_buffer()
                .text()
                .lines()
                .nth(n)
                .unwrap_or_default()
                .to_string()
        };
        assert_eq!(line(&ed, 1), format!("foo {end}"), "{walk:?}");
        press(&mut ed, "j.");
        assert_eq!(line(&ed, 2), format!("end {end}"), "{walk:?}");
    }
}

/// **A run written once is never offered, and hides no shorter run**:
/// after `天地玄黄宇宙` twice and `天地玄黄日月` once, `天地` offers the two
/// runs written more than once, the more written first.
#[test]
fn a_run_written_once_is_not_offered_and_hides_nothing() {
    let mut ed = typed("天地玄黄宇宙。\n天地玄黄宇宙。\n天地玄黄日月。\n");
    ed.set_segmenter(Box::new(crate::DictionarySegmenter::new(
        "天地 玄黄 宇宙 日月"
            .split_whitespace()
            .map(|w| (w.to_string(), 100)),
        1,
    )));
    press(&mut ed, "Go");
    ed.insert_committed("天地");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(offered(&ed), ["天地玄黄", "天地玄黄宇宙"]);
}
