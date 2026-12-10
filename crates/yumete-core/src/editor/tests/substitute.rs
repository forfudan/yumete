//! `:substitute` and its flags, ranges, the confirm walk, and the other ex
//! line commands.

use super::*;

#[test]
fn a_substitution_names_a_line_the_writer_can_find() {
    // The refusal counted rows and printed the number as a *line*, so in a
    // Markdown table 「第 3 行」 named a line the writer could not find —
    // and it counted raw `|`, so it refused a substitution that inserted
    // the escape the manual tells you to use.
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    // `\|` is a pipe inside a cell, so this does not change any row's shape.
    assert!(ed.execute(r"%s/mu/a\|b/").is_ok(), "{}", ed.status());
    assert!(
        ed.current_buffer().text().contains(r"a\|b"),
        "{}",
        ed.status()
    );
    // A bare one does, and the line it names is the document's.
    let before = ed.current_buffer().text();
    assert!(ed.execute("%s/木/木|/").is_ok());
    assert_eq!(ed.current_buffer().text(), before);
    assert!(ed.status().contains("第 4 行"), "{}", ed.status());
}

#[test]
fn substitute_replaces_on_the_current_line_and_whole_file() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "aaa\naaa");
    ed.on_key(Key::Esc);

    // :s/a/b/ replaces the first "a" on the cursor's (last) line only.
    ed.on_key(Key::Char(':'));
    type_keys(&mut ed, "s/a/b/");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "aaa\nbaa");

    // :%s/a/b/g replaces every "a" across all lines.
    ed.on_key(Key::Char(':'));
    type_keys(&mut ed, "%s/a/b/g");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "bbb\nbbb");

    // The substitution is undoable.
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "aaa\nbaa");
}

/// **`f` — 照字面**: the pattern is the characters typed, not a regex.
///
/// A manuscript is full of characters the regex engine reads as instructions.
/// Without `f` the writer had to know which of them to backslash, and getting
/// it wrong is silent: `(注)` finds 注 and changes the wrong thing.
#[test]
fn the_f_flag_takes_the_pattern_as_the_characters_it_is() {
    // `.` as a wildcard changes both lines; `.` as itself changes one.
    let mut ed = typed("A.B\nAxB\n");
    assert!(ed.execute("%s/A.B/甲/g").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "甲\n甲\n");
    let mut ed = typed("A.B\nAxB\n");
    assert!(ed.execute("%s/A.B/甲/gf").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "甲\nAxB\n");

    // Brackets are brackets, not a group — and without `f` this is not even
    // an error, it just quietly matches 注 on its own.
    let mut ed = typed("(注)一\n注二\n");
    assert!(ed.execute("%s/(注)/（注）/gf").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "（注）一\n注二\n");

    // A pattern the regex engine would refuse outright compiles under `f`.
    let mut ed = typed("第1章*\n");
    assert!(ed.execute("%s/第1章*/第一章/f").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "第一章\n");

    // **Both sides.** With no groups to name, a `$` in the replacement can
    // only be the writer's own — a price, a shell line, a formula.
    let mut ed = typed("花了 $5.00\n");
    assert!(ed.execute("%s/$5.00/$6.00/f").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "花了 $6.00\n");

    // …but `\r` still opens a line: Enter submits the prompt, so there is no
    // other way to type one.
    let mut ed = typed("甲。乙。\n");
    assert!(ed.execute("%s/。/。\\r/gf").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "甲。\n乙。\n\n");

    // `f` and `i` are two questions, and both are answerable at once.
    let mut ed = typed("A.b\n");
    assert!(ed.execute("%s/a.B/甲/fi").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "甲\n");
}

/// **In a `:s` replacement `\r` breaks the line and `\n` puts a NUL**, as
/// in vim (`:h sub-replace-special`).
#[test]
fn a_substitution_breaks_the_line_at_backslash_r() {
    let mut ed = typed("red,green,blue\n");
    assert!(ed.execute("s/,/\\r/g").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "red\ngreen\nblue\n");
    let mut ed = typed("red,green\n");
    assert!(ed.execute("s/,/\\n/").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "red\0green\n");
    // A CRLF file gets its own line break.
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text("red,green\r\nblue\r\n"));
    assert!(ed.execute("s/,/\\r/").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "red\r\ngreen\r\nblue\r\n");
}

/// **`\n` in a `:s` pattern matches a line break** (measured in nvim): the
/// lines are searched as one text, a match starts on a line of the range and
/// may run on past it, the last line keeps its break, and `:s/\n//` leaves
/// the cursor where the last line was joined on, as vim's join does.
#[test]
fn a_substitution_pattern_matches_a_line_break() {
    let text = "red,\ngreen,\nblue\n\nend\n";
    let run = |command: &str| {
        let mut ed = typed(text);
        assert!(ed.execute(command).is_ok(), "{}", ed.status());
        (ed.current_buffer().text(), vim_at(&ed))
    };
    let want = |text: &str, at| (text.to_string(), at);
    assert_eq!(
        run("%s/,\\n/, /"),
        want("red, green, blue\n\nend\n", (1, 1))
    );
    assert_eq!(run("%s/\\n//"), want("red,green,blueend\n", (1, 15)));
    assert_eq!(
        run("2,3s/\\n/+/"),
        want("red,\ngreen,+blue+\nend\n", (2, 1))
    );
    assert_eq!(
        run("%s/\\n\\n/\\r/"),
        want("red,\ngreen,\nblue\nend\n", (4, 1))
    );
    assert_eq!(
        run("%s/(\\w+),\\n/$1 /g"),
        want("red green blue\n\nend\n", (1, 1))
    );
    // `c` walks the same matches, and one `u` undoes them all.
    let mut ed = typed(text);
    assert!(ed.execute("%s/,\\n/ /gc").is_ok(), "{}", ed.status());
    ed.on_key(Key::Char('n'));
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.current_buffer().text(), "red,\ngreen blue\n\nend\n");
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), text);
    // The last line ends in a break even where the file does not, and a
    // CRLF break is one break.
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text("one\ntwo"));
    assert!(ed.execute("%s/\\n/+/").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "one+two+");
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text("one,\r\ntwo\r\n"));
    assert!(ed.execute("%s/,\\n/ /").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "one two\r\n");
}

/// **`c` — 逐處確認**: 「防止一下子全部都替换了」 (#415).
///
/// The flag exists so that a substitution across a whole book is judged one
/// match at a time. Everything about it is in service of that: the match is
/// the selection so the writer sees what is being asked about, a key that is
/// not one of the five answers leaves the question standing, and the whole
/// walk is **one** undo step.
#[test]
fn the_c_flag_asks_at_each_match_before_writing() {
    let mut ed = typed("甲甲\n甲甲\n");
    assert!(ed.execute("%s/甲/乙/gc").is_ok(), "{}", ed.status());
    assert!(ed.pending_menu().is_some(), "it is asking");

    // A key that is not one of the five is not an answer.
    ed.on_key(Key::Char('z'));
    assert_eq!(ed.current_buffer().text(), "甲甲\n甲甲\n");
    assert!(ed.pending_menu().is_some(), "the question still stands");

    ed.on_key(Key::Char('y'));
    assert_eq!(ed.current_buffer().text(), "乙甲\n甲甲\n");
    ed.on_key(Key::Char('n'));
    assert_eq!(
        ed.current_buffer().text(),
        "乙甲\n甲甲\n",
        "n writes nothing"
    );
    ed.on_key(Key::Char('a'));
    assert_eq!(
        ed.current_buffer().text(),
        "乙甲\n乙乙\n",
        "a takes the rest"
    );
    assert!(ed.pending_menu().is_none(), "the walk is over");

    // **One `u` undoes the whole walk**, not the last match of it.
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "甲甲\n甲甲\n");

    // `q` stops and keeps what is already done; `Esc` is the same answer.
    let mut ed = typed("甲甲甲\n");
    assert!(ed.execute("%s/甲/乙/gc").is_ok(), "{}", ed.status());
    ed.on_key(Key::Char('y'));
    ed.on_key(Key::Char('q'));
    assert_eq!(ed.current_buffer().text(), "乙甲甲\n");
    assert!(ed.pending_menu().is_none());

    // `l` — this one, then stop.
    let mut ed = typed("甲甲甲\n");
    assert!(ed.execute("%s/甲/乙/gc").is_ok(), "{}", ed.status());
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.current_buffer().text(), "乙甲甲\n");
    assert!(ed.pending_menu().is_none());

    // **Refusing everything leaves no undo step**, so `u` still means the
    // edit before the walk — a document nothing happened to must not eat one.
    let mut ed = typed("甲甲\n");
    assert!(ed.execute("%s/甲/丙/").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "丙甲\n");
    assert!(ed.execute("%s/甲/乙/gc").is_ok(), "{}", ed.status());
    ed.on_key(Key::Char('n'));
    assert!(ed.pending_menu().is_none());
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "甲甲\n");

    // A range still means what it means, and `n` — count only — wins over
    // `c`: it is the answer that changes nothing.
    let mut ed = typed("甲\n甲\n甲\n");
    assert!(ed.execute("1,3s/甲/乙/cn").is_ok(), "{}", ed.status());
    assert!(ed.pending_menu().is_none(), "n asks nothing");
    assert_eq!(ed.current_buffer().text(), "甲\n甲\n甲\n");
}

/// `a` in a `:s …c` walk is one pass, not one pass per match.
///
/// The walk asks `next_hit`, which serialises the whole document and rescans
/// it from the top; `write_one` then copies it again for the grid guard. That
/// is one keystroke's work per `y` and fine. Under `a`, running it N times
/// with no key in between is quadratic: measured, 680 KB with 20,000 matches
/// took **28.5 s** and 2 MB **4m35s**, both on the main thread with no
/// progress and no key that could stop it, against 0.02 s for the same `:s`
/// without `c`.
///
/// The bound below is generous on purpose — this is not a benchmark, it is a
/// tripwire for the shape coming back. One pass finishes in milliseconds; the
/// quadratic one cannot come near ten seconds on any machine.
#[test]
fn answering_a_replaces_the_rest_in_one_pass() {
    let line = "那年冬天，山路已經看不見了。\n";
    let mut ed = loaded(&line.repeat(4_000));
    let was = ed.current_buffer().text().matches('雪').count();
    assert_eq!(was, 0);
    assert!(ed.execute("%s/看不見/看不到/gc").is_ok(), "{}", ed.status());
    assert!(ed.pending_menu().is_some(), "it is asking");

    let started = std::time::Instant::now();
    ed.on_key(Key::Char('a'));
    let took = started.elapsed();
    assert!(ed.pending_menu().is_none(), "the walk is over");
    assert_eq!(ed.current_buffer().text().matches("看不到").count(), 4_000);
    assert_eq!(ed.current_buffer().text().matches("看不見").count(), 0);
    assert!(
        took < std::time::Duration::from_secs(10),
        "a rescanned the document per match again: {took:?}"
    );
    // Warning: 4,000 rather than the 20,000 that was measured: this runs in a debug
    // build on every `cargo test`, and the quadratic shape is already 4,000×
    // here. Ten seconds is a tripwire, not a benchmark.

    // And it is still **one** undo step for the whole walk.
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text().matches("看不見").count(), 4_000);
}

/// **`,` is a span in `:s` and `-N` counts back, as in vim.**
#[test]
fn a_substitution_reads_a_comma_as_a_span_and_minus_as_a_count_back() {
    let five = || typed("a\na\na\na\na\n");

    // `1,3` is three lines: the two ends and the one between them.
    for range in ["1,3", "4-3,3"] {
        let mut ed = five();
        assert!(
            ed.execute(&format!("{range}s/a/b/")).is_ok(),
            "{}",
            ed.status()
        );
        assert_eq!(ed.current_buffer().text(), "b\nb\nb\na\na\n", "{range}");
    }

    // `.` and `$` are bounds like any other, with offsets or without.
    for range in [".,$", "+1-1,$-0"] {
        let mut ed = five();
        ed.goto_line(2);
        assert!(
            ed.execute(&format!("{range}s/a/b/")).is_ok(),
            "{}",
            ed.status()
        );
        assert_eq!(ed.current_buffer().text(), "a\nb\nb\nb\nb\n", "{range}");
    }

    // Of more than two ends the last two count, as in vim.
    for range in ["5,1,3", "9,2-1,3"] {
        let mut ed = five();
        assert!(ed.execute(&format!("{range}s/a/b/")).is_ok(), "{range}");
        assert_eq!(ed.current_buffer().text(), "b\nb\nb\na\na\n", "{range}");
    }
}

/// **行末那個換行符不進正則**（三條毀檔缺陷一個根）。
///
/// 每一格的「對的答案」都是拿 vim／nvim 量出來的。見 `crate::editor::line_body`。
#[test]
fn a_substitution_never_reaches_the_line_break() {
    let after = |text: &str, cmd: &str| -> String {
        let mut ed = typed(text);
        ed.execute(cmd).unwrap();
        ed.current_buffer().rope().to_string()
    };
    // ① 最常見的那一條清理式子，不許把三行併成一行、把末尾的換行符弄丟。
    assert_eq!(
        after("alpha  \nbeta  \ngamma\n", ":%s/\\s+$//g"),
        "alpha\nbeta\ngamma\n"
    );
    assert_eq!(
        after("a\nb\nc\n", ":%s/\\s/-/g"),
        "a\nb\nc\n",
        "行裏没有空白就不動"
    );
    assert_eq!(
        after("ab\ncd\n", ":%s/[^a]/-/g"),
        "a-\n--\n",
        "取反的字類也夠不着"
    );
    // ② `$` 要配得中行末（正則的 `$` 是整段的末尾，而那一段若以換行符收尾就配不中）。
    assert_eq!(
        after("he said\nshe said\n", ":%s/said$/SAID/g"),
        "he SAID\nshe SAID\n"
    );
    // ③ 零寬的匹配不許落在換行符**後面**——那樣檔尾多一行、而且不以換行符收尾。
    assert_eq!(after("aaa\nbbb\n", ":%s/$/</g"), "aaa<\nbbb<\n");
    assert_eq!(after("abc\nxabc\n", ":%s/x*/-/g"), "-a-b-c-\n-a-b-c-\n");
    // 行首那一半也要對，別碰壞。
    assert_eq!(after("ba\nbb\n", ":%s/^b/Y/g"), "Ya\nYb\n");
}

/// **替換默認分大小寫，搜索照舊智能**。
///
/// 替換本質上是個正則，既然是正則就應該默認嚴格；`/` 放寬成了智能大小寫，這一點要
/// 說明。
///
/// 量過三家：helix 的 `/` 是智能大小寫而 **helix 没有 `:s`**；vim 的 `/` 與 `:s` 兩
/// 個都分。所以 `:s` 這一格只有 vim 的答案，而 `/` 這一格照 helix。
#[test]
fn a_substitution_is_case_sensitive_and_a_search_is_not() {
    let after = |cmd: &str| -> String {
        let mut ed = typed("the The THE\n");
        ed.execute(cmd).unwrap();
        ed.current_buffer().rope().to_string()
    };
    assert_eq!(after(":%s/the/X/g"), "X The THE\n", "`:s` 分大小寫，同 vim");
    assert_eq!(
        after(":%s/the/X/gi"),
        "X X X\n",
        "`i` 旗標是放寬那一次的辦法"
    );
    assert_eq!(after(":%s/The/X/g"), "the X THE\n");
    // `/` 那一邊照舊智能：全小寫不分大小寫，大寫一出現就分。
    let found = |pattern: &str| -> usize {
        let mut ed = typed("ABC the The\n");
        press(&mut ed, "gg");
        ed.on_key(Key::Char('/'));
        press(&mut ed, pattern);
        ed.on_key(Key::Enter);
        ed.caret() - ed.current_buffer().rope().line_to_char(0) + 1
    };
    assert_eq!(found("the"), 7, "`/the` 停在第一處 `the` 的末字上");
    assert_eq!(found("The"), 11, "`/The` 跳過小寫那一處");
}

/// **範圍寫反了先問一句**（照 vim）。
///
/// `:3,1s` 不默默對調成 1–3 就改：「我寫反了」和「我故意寫反」在屏幕上長得一樣。
/// vim 問「Backwards range given, OK to swap (y/n)?」。
#[test]
fn a_backwards_range_is_asked_about_before_it_is_swapped() {
    let run = |keys: &str| -> String {
        let mut ed = typed("a1\na2\na3\n");
        ed.execute(":3,1s/a/X/").unwrap();
        for c in keys.chars() {
            let _ = match c {
                '^' => ed.on_key(Key::Esc),
                c => ed.on_key(Key::Char(c)),
            };
        }
        ed.current_buffer().rope().to_string()
    };
    // 問的時候一個字都不動。
    assert_eq!(run(""), "a1\na2\na3\n", "問着的時候不動");
    assert_eq!(
        run("y"),
        "X1\nX2\nX3\n",
        "`y` 對調着改——`-` 是跨段，1 到 3 三行都改"
    );
    assert_eq!(run("n"), "a1\na2\na3\n", "`n` 不動");
    assert_eq!(run("^"), "a1\na2\na3\n", "Esc 也是不動");
    // 正向的不問。
    let mut ed = typed("a1\na2\na3\n");
    ed.execute(":1,3s/a/X/").unwrap();
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "X1\nX2\nX3\n",
        "正向直接做"
    );
}

/// **A range written backwards asks before it runs**, as `:s` does:
/// `:sort`, `:normal` and `:read`; `y` swaps, any other key runs nothing.
/// Under vim a bare one asks nothing and goes to its last end as written,
/// and one before a `|` is refused and nothing after it runs, as in vim.
#[test]
fn a_backwards_range_asks_unless_it_is_bare() {
    let text = "e\nd\nc\nb\na\nf\ng\n";
    let run = |keys: &str, line: &str, answer: Option<char>| {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        ed.execute(line).unwrap();
        let asked = ed.pending == Pending::SwapRange;
        if let Some(c) = answer {
            ed.on_key(Key::Char(c));
        }
        (asked, ed.current_buffer().text(), vim_at(&ed))
    };
    let same = text.to_string();
    assert_eq!(
        run("", ":3,6", None),
        (false, same.clone(), (6, 1)),
        "forwards: no question"
    );
    assert_eq!(
        run("", ":6,3", None),
        (false, same.clone(), (3, 1)),
        "bare: to its last end, unasked"
    );
    assert_eq!(
        run("", ":3,99", None),
        (false, same.clone(), (7, 1)),
        "past the end is the last line"
    );
    assert_eq!(run("", ":99,3", None), (false, same.clone(), (3, 1)));
    assert_eq!(run("4Gmagg", ":'a,2", None), (false, same.clone(), (2, 1)));
    assert_eq!(
        run("", ":6,3|s/$/X/", None),
        (false, same.clone(), (1, 1)),
        "before a `|`: refused"
    );
    assert_eq!(
        run("", ":3,99|s/$/X/", None),
        (false, same.clone(), (1, 1)),
        "past the end before a `|` runs nothing"
    );
    assert_eq!(
        run("4Gmagg", ":'a,2|s/$/X/", None),
        (false, same.clone(), (1, 1))
    );
    assert_eq!(run("", ":4,2sort", Some('y')).1, "e\nb\nc\nd\na\nf\ng\n");
    assert_eq!(run("", ":4,2sort", Some('n')).1, same);
    assert_eq!(
        run("", ":3,1norm Ax", Some('y')).1,
        "ex\ndx\ncx\nb\na\nf\ng\n"
    );
    assert_eq!(
        run("", ":3,1s/$/X/", Some('y')).1,
        "eX\ndX\ncX\nb\na\nf\ng\n",
        "`,` is a span"
    );
    let dir = std::env::temp_dir().join(format!("yumete-read-backwards-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("r.txt");
    std::fs::write(&file, "r\n").unwrap();
    let read = format!(":4,2read {}", file.to_string_lossy());
    assert_eq!(
        run("", &read, Some('y')).1,
        "e\nd\nc\nb\nr\na\nf\ng\n",
        "below the larger end"
    );
    assert_eq!(run("", &read, Some('n')).1, same);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The key that answers 「范围是反向的」 is the answer and nothing else**,
/// through the real key path, as nvim takes it: `y` sorts and waits for no
/// motion, `n` cancels and does not search, `x` deletes nothing, and from
/// Insert `C-o` the key after `y` is typed.
#[test]
fn the_answer_to_a_backwards_range_is_not_also_a_normal_key() {
    let text = "b\na\nc\nab\n";
    let run = |keys: &str| {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        (ed.current_buffer().text(), vim_at(&ed), ed.mode)
    };
    assert_eq!(
        run(":3,1sort⏎yj"),
        ("a\nb\nc\nab\n".into(), (2, 1), Mode::Normal),
        "`y` is no operator"
    );
    assert_eq!(
        run("/ab⏎gg:3,1sort⏎n"),
        (text.into(), (1, 1), Mode::Normal),
        "`n` does not search"
    );
    assert_eq!(run(":3,1sort⏎x"), (text.into(), (1, 1), Mode::Normal));
    assert_eq!(run("Aᵒ:3,1s/a/X/⏎yQ⎋").0, "b\nQX\nc\nab\n");
}

/// **A range reads as vim reads it**, each row measured in nvim 0.12
/// `--clean`: marks on both ends (`:'a,'bs`, `:'a,'bsort`), blanks around
/// the `,`, an end left out being the cursor's line, line 0 the first, and
/// of more than two ends the last two.
#[test]
fn a_range_reads_marks_blanks_and_a_missing_end_as_vim_does() {
    let text = "a\nb\na\nb\n";
    let run = |keys: &str, line: &str| {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        let _ = ed.execute(line);
        ed.current_buffer().text()
    };
    assert_eq!(run("3Gmajmbgg", ":'a,'bs/^/X/"), "a\nb\nXa\nXb\n");
    assert_eq!(run("4Gmagg", ":'a,2sort"), text, "backwards, it asks");
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "4Gmagg:'a,2sort⏎y");
    assert_eq!(ed.current_buffer().text(), "a\na\nb\nb\n");
    assert_eq!(run("", ":1, 2s/^/X/"), "Xa\nXb\na\nb\n");
    assert_eq!(run("", ":1 , 2 s/^/X/"), "Xa\nXb\na\nb\n");
    assert_eq!(run("G", ":2,s/^/X/"), "a\nXb\nXa\nXb\n", "`2,` is `2,.`");
    assert_eq!(run("", ":,3s/^/X/"), "Xa\nXb\nXa\nb\n", "`,3` is `.,3`");
    assert_eq!(run("", ":0,2s/^/X/"), "Xa\nXb\na\nb\n");
    assert_eq!(
        run("", ":1,3,4s/^/X/"),
        "a\nb\nXa\nXb\n",
        "the last two ends"
    );
    assert_eq!(run("", ":1,2,3d"), "a\nb\n");
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "j:3,⏎");
    assert_eq!(vim_at(&ed), (2, 1), "bare `3,` goes to the cursor's line");
    let mut ed = typed_vim(text);
    ed.execute(":,3").unwrap();
    assert_eq!(vim_at(&ed), (3, 1));
    let mut ed = typed_vim(text);
    ed.execute(":3,7").unwrap();
    assert_eq!(
        vim_at(&ed),
        (4, 1),
        "past the end alone is the last line, as nvim goes"
    );
}

/// **vim's `:delete [x] [count]`**, every row measured in nvim 0.12
/// `--clean`: the lines into the register as `dd` takes them, `"1` moving
/// down, a count from the range's last line, the cursor on the first
/// non-blank of the line that comes up, and `u` back where it was.
#[test]
fn ex_delete_takes_lines_into_a_register() {
    let text = "a1\nb2\nc3\nd4\ne5\n";
    let run = |keys: &str, line: &str| {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        let _ = ed.execute(line);
        (
            ed.current_buffer().text(),
            vim_at(&ed),
            ed.register_text(None),
        )
    };
    assert_eq!(
        run("jll", ":d"),
        ("a1\nc3\nd4\ne5\n".into(), (2, 1), "b2\n".into())
    );
    assert_eq!(
        run("", ":d 3"),
        ("d4\ne5\n".into(), (1, 1), "a1\nb2\nc3\n".into())
    );
    assert_eq!(
        run("", ":2d 2"),
        ("a1\nd4\ne5\n".into(), (2, 1), "b2\nc3\n".into())
    );
    assert_eq!(
        run("", ":2,3d 2"),
        ("a1\nb2\ne5\n".into(), (3, 1), "c3\nd4\n".into()),
        "counted from the range's last line"
    );
    assert_eq!(
        run("", ":5d"),
        ("a1\nb2\nc3\nd4\n".into(), (4, 1), "e5\n".into())
    );
    assert_eq!(
        run("", ":4d 9"),
        ("a1\nb2\nc3\n".into(), (3, 1), "d4\ne5\n".into())
    );
    assert_eq!(run("", ":%d").1, (1, 1));
    assert_eq!(run("", ":%d").2, text);
    assert_eq!(
        run("yl", ":d 0"),
        (text.into(), (1, 1), "a".into()),
        "a count of 0 is refused"
    );
    let mut ed = typed_vim(text);
    ed.execute(":3,5d a").unwrap();
    assert_eq!(
        (ed.current_buffer().text(), vim_at(&ed)),
        ("a1\nb2\n".into(), (2, 1))
    );
    assert_eq!(
        (
            ed.register_text(Some('a')),
            ed.register_text(None),
            ed.register_text(Some('1'))
        ),
        (
            "c3\nd4\ne5\n".into(),
            "c3\nd4\ne5\n".into(),
            "c3\nd4\ne5\n".into()
        )
    );
    let mut ed = typed_vim(text);
    ed.execute(":2d a 2").unwrap();
    assert_eq!(
        (ed.current_buffer().text(), ed.register_text(Some('a'))),
        ("a1\nd4\ne5\n".into(), "b2\nc3\n".into())
    );
    let mut ed = typed_vim(text);
    press(&mut ed, "yl");
    ed.execute(":2,3d _").unwrap();
    assert_eq!(
        (ed.current_buffer().text(), ed.register_text(None)),
        ("a1\nd4\ne5\n".into(), "a".into()),
        "`_` keeps nothing"
    );
    // The first non-blank, and the numbered registers moving down.
    let mut ed = typed_vim("abcdef\nb2\n   c3x\nd4\n");
    press(&mut ed, "jll");
    ed.execute(":d").unwrap();
    assert_eq!(vim_at(&ed), (2, 4));
    let mut ed = typed_vim("abcdef\nb2\n   c3x\nd4\n");
    ed.execute(":1,2d").unwrap();
    ed.execute(":d").unwrap();
    assert_eq!(
        (ed.register_text(Some('1')), ed.register_text(Some('2'))),
        ("   c3x\n".into(), "abcdef\nb2\n".into())
    );
    // One step back, to where the cursor was.
    let mut ed = typed_vim(text);
    press(&mut ed, "jl");
    ed.execute(":d").unwrap();
    press(&mut ed, "u");
    assert_eq!(
        (ed.current_buffer().text(), vim_at(&ed)),
        (text.into(), (2, 2))
    );
    // Backwards, it asks, as `:s` does.
    let mut ed = typed_vim(text);
    ed.execute(":4,2d").unwrap();
    assert!(ed.pending == Pending::SwapRange);
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.current_buffer().text(), "a1\ne5\n");
    // helix's keymap takes the selection's lines.
    let mut ed = typed(text);
    press(&mut ed, "jx");
    ed.execute(":d").unwrap();
    assert_eq!(ed.current_buffer().text(), "a1\nc3\nd4\ne5\n");
}

/// **vim's `:put [x]` and `:put! [x]`**, measured in nvim 0.12 `--clean`:
/// whatever the register holds goes in as whole lines below the line (`:0put`
/// above the first, `:put!` above), the cursor on the first non-blank of the
/// last line put; `"_` puts an empty line and an empty register nothing.
#[test]
fn ex_put_puts_a_register_on_lines_of_its_own() {
    let text = "abc\n  def\nghi\n";
    let run = |keys: &str, line: &str| {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        let _ = ed.execute(line);
        (ed.current_buffer().text(), vim_at(&ed))
    };
    assert_eq!(run("yl", ":put"), ("abc\na\n  def\nghi\n".into(), (2, 1)));
    assert_eq!(
        run("jyy", ":put"),
        ("abc\n  def\n  def\nghi\n".into(), (3, 3))
    );
    assert_eq!(
        run("yiw", ":put!"),
        ("abc\nabc\n  def\nghi\n".into(), (1, 1))
    );
    assert_eq!(
        run("\"ayiw", ":3put a"),
        ("abc\n  def\nghi\nabc\n".into(), (4, 1))
    );
    assert_eq!(
        run("\"ayiw", ":0put a"),
        ("abc\nabc\n  def\nghi\n".into(), (1, 1))
    );
    assert_eq!(
        run("\"ayiw", ":$put a"),
        ("abc\n  def\nghi\nabc\n".into(), (4, 1))
    );
    assert_eq!(
        run("yiwj", ":2pu"),
        ("abc\n  def\nabc\nghi\n".into(), (3, 1))
    );
    assert_eq!(
        run("yl", ":2,3put"),
        ("abc\n  def\nghi\na\n".into(), (4, 1)),
        "below the range's last line"
    );
    assert_eq!(
        run("yj", ":$put"),
        ("abc\n  def\nghi\nabc\n  def\n".into(), (5, 3))
    );
    assert_eq!(
        run("yj", ":0put"),
        ("abc\n  def\nabc\n  def\nghi\n".into(), (2, 3))
    );
    assert_eq!(
        run("jyj", ":1put!"),
        ("  def\nghi\nabc\n  def\nghi\n".into(), (2, 1))
    );
    assert_eq!(run("", ":pu _"), ("abc\n\n  def\nghi\n".into(), (2, 1)));
    assert_eq!(run("", ":pu z"), (text.into(), (1, 1)));
    let mut ed = typed_vim(text);
    press(&mut ed, "\"ayiw");
    ed.execute(":pu a").unwrap();
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text, "one step");
}

/// **没有的那一行不許悄悄夾到末行**。
///
/// 三行的檔上 `:99s/a/X/` 不許改**第三行**還報「換了 1 處」——`:9s` 打成 `:91s`
/// 就會改掉一章的結尾。vim 兩種都報 `E16: Invalid range`。
#[test]
fn a_substitution_refuses_a_line_the_file_does_not_have() {
    let after = |cmd: &str| -> String {
        let mut ed = typed("a1\na2\na3\n");
        ed.execute(cmd).unwrap();
        ed.current_buffer().rope().to_string()
    };
    assert_eq!(after(":99s/a/X/"), "a1\na2\na3\n", "第 99 行不存在");
    assert_eq!(
        after(":0s/a/X/"),
        "X1\na2\na3\n",
        "line 0 is the first, as in vim"
    );
    assert_eq!(after(":0,2s/a/X/"), "X1\nX2\na3\n");
    assert_eq!(after(":1,5s/a/X/"), "a1\na2\na3\n", "一頭不存在就整個不做");
    // 存在的照舊。
    assert_eq!(after(":3s/a/X/"), "a1\na2\nX3\n");
    assert_eq!(
        after(":1,3s/a/X/"),
        "X1\nX2\nX3\n",
        "`,` is a span, as in vim"
    );
    assert_eq!(after(":1,3s/a/X/"), "X1\nX2\nX3\n");
}

/// **`:s` 的 `y`（拼音）與 `j`（繁簡）**（字母取音、簡）。
///
/// 兩個各自管各自，也疊得到正則之上——`/` 那一行只有一個鍵所以兩樣一起翻，這裏
/// 有旗標，分得開就分開。
#[test]
fn substitute_takes_a_pinyin_flag_and_a_glyph_flag() {
    let text = "這一行有书字。\n第三行有書齋。\n";
    let after = |cmd: &str| -> String {
        let mut ed = typed(text);
        ed.execute(cmd).unwrap();
        ed.current_buffer().text()
    };
    // 不帶旗標：繁體只換繁體，拼音一條都不配。
    assert_eq!(after(":%s/書/X/g"), "這一行有书字。\n第三行有X齋。\n");
    assert_eq!(after(":%s/shuzhai/書屋/g"), text, "没有 y，拼音不配");

    // `j`：簡體也換得動。
    assert_eq!(after(":%s/書/X/gj"), "這一行有X字。\n第三行有X齋。\n");
    // `y`：讀音也換得動。
    assert_eq!(
        after(":%s/shuzhai/書屋/gy"),
        "這一行有书字。\n第三行有書屋。\n"
    );

    // Warning: **讀音那一路把非字母照字面配**（量出來的，不是推的）。於是一條帶
    // 着正則語法的式子在 `y` 底下**配不上任何讀音**——`(shu)zhai` 裏那兩個括號是
    // 真的括號，而「書齋」裏没有括號。正則那一半照舊管用，兩路各配各的。
    assert_eq!(
        after(":%s/(shu)zhai/[$1]/gy"),
        text,
        "式子裏有括號，讀音那一路就配不上了"
    );
    // 而正則那一半在同一條命令裏照樣管用——拿一條配得上的式子驗。
    assert_eq!(
        after(":%s/(書)齋/[$1]/gy"),
        "這一行有书字。\n第三行有[書]。\n",
        "正則那一路的分組照樣展得開"
    );

    // 認不得的旗標照舊說一句，而 y 與 j 現在認得了。
    let mut ed = typed(text);
    assert!(ed.execute(":%s/a/b/z").is_err(), "z 不是旗標");
    assert!(ed.execute(":%s/a/b/yj").is_ok(), "y 與 j 是");
}

/// **`:s` leaves the cursor on the last line substituted**, on its first
/// non-blank (vim's `:h :s`, measured in nvim), under either keymap; with
/// nothing found it stays.
#[test]
fn substitute_leaves_the_cursor_on_the_last_line_changed() {
    let text = "  a1\n    a2\nb3\n  a4\nb5\n";
    let mut ed = typed_vim(text);
    ed.execute(":%s/a/X/").unwrap();
    assert_eq!((ed.cursor_line(), ed.cursor_column()), (3, 2));
    let mut ed = typed_vim(text);
    press(&mut ed, "4Gll");
    ed.execute(":%s/zzz/X/").unwrap();
    assert_eq!(
        (ed.cursor_line(), ed.cursor_column()),
        (3, 2),
        "nothing found: it stays"
    );
    let mut ed = typed_vim(text);
    ed.execute(":1,2s/a/a/").unwrap();
    assert_eq!(
        (ed.cursor_line(), ed.cursor_column()),
        (1, 4),
        "found, even if the text came out the same"
    );
    let mut ed = typed(text);
    ed.execute(":%s/a/X/").unwrap();
    assert_eq!(ed.cursor_line(), 3, "the same under helix's keys");
}

/// **vim's `:&`, `:&&`, `:s` alone, `:s//`, nvim's `&` and `g&`**, every
/// row measured in nvim 0.12 `--clean`: `:&` and `:s` run the last `:s`
/// without its flags, `:&&` and `&` (nvim's `:&&`) with them, a count on
/// `&` taking that many lines; `g&` is the last search's pattern over every
/// line with the flags; an empty pattern is the last one searched for.
#[test]
fn vims_substitute_again_takes_the_last_one() {
    let text = "a a\nb a\na b a\nc\n";
    let run = |keys: &str| {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        (ed.current_buffer().text(), vim_at(&ed))
    };
    assert_eq!(run(":s/a/X/⏎j&"), ("X a\nb X\na b a\nc\n".into(), (2, 1)));
    assert_eq!(
        run(":s/a/X/g⏎jj&"),
        ("X X\nb a\nX b X\nc\n".into(), (3, 1)),
        "nvim's `&` keeps the flags"
    );
    assert_eq!(run(":s/a/X/g⏎jj:&&⏎").0, "X X\nb a\nX b X\nc\n");
    assert_eq!(
        run(":s/a/X/g⏎jj:&⏎").0,
        "X X\nb a\nX b a\nc\n",
        "`:&` drops them"
    );
    assert_eq!(run(":s/a/X/g⏎jj:s⏎").0, "X X\nb a\nX b a\nc\n");
    assert_eq!(run(":s/a/X/g⏎jj:&g⏎").0, "X X\nb a\nX b X\nc\n");
    assert_eq!(run(":s/a/X/⏎g&"), ("X X\nb X\nX b a\nc\n".into(), (3, 1)));
    assert_eq!(
        run(":s/a/X/⏎/b⏎g&"),
        ("X a\nX a\na X a\nc\n".into(), (3, 1)),
        "`g&` takes the last search"
    );
    assert_eq!(
        run(":s/a/X/⏎/b⏎:s⏎"),
        ("X a\nb X\na b a\nc\n".into(), (2, 1)),
        "`:s` the last substitute's"
    );
    assert_eq!(run("/b⏎:s//Y/⏎"), ("a a\nY a\na b a\nc\n".into(), (2, 1)));
    assert_eq!(run(":s/a/X/⏎j2&"), ("X a\nb X\nX b a\nc\n".into(), (3, 1)));
    assert_eq!(
        run(":s/a/X/⏎:%&&⏎"),
        ("X X\nb X\nX b a\nc\n".into(), (3, 1))
    );
    assert_eq!(run(":s/a/X/⏎j&u").0, "X a\nb a\na b a\nc\n");
    assert_eq!(run("&").0, text);
    assert_eq!(run(":s/a/X/⏎n").1, (1, 3), "`:s` sets what `n` looks for");
    assert_eq!(run(":s/b/X/⏎n").1, (2, 1), "even when it finds nothing");
    // helix's `:s` alone still opens the search panel.
    let mut ed = typed(text);
    assert!(ed.execute(":s").is_ok());
    assert_eq!(ed.current_buffer().text(), text);
}

/// **`'<,'>`, `'<` and `'>` typed outside Visual mode name the last Visual
/// selection's lines** (measured in nvim 0.12), for `:s` and `:normal`
/// alike, not the cursor's line; with no selection made, nothing changes.
#[test]
fn the_vim_selection_marks_in_a_range_name_the_last_selection() {
    let text = "red fox\nblue jay\ngreen eel\ngrey owl\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "Vj⎋G:'<,'>s/e/E/g⏎",
            "rEd fox\nbluE jay\ngreen eel\ngrey owl\n",
            (2, 1),
        ),
        (
            "jVj⎋G:'<s/e/E/g⏎",
            "red fox\nbluE jay\ngreen eel\ngrey owl\n",
            (2, 1),
        ),
        (
            "jVj⎋gg:'>norm Ax⏎",
            "red fox\nblue jay\ngreen eelx\ngrey owl\n",
            (3, 10),
        ),
        ("G:'<,'>s/e/E/⏎", text, (4, 1)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        keyed(&mut ed, keys);
        let rope = ed.current_buffer().rope().clone();
        let line = rope.char_to_line(ed.sel.head());
        let cursor = (line + 1, ed.sel.head() - rope.line_to_char(line) + 1);
        assert_eq!(
            (ed.current_buffer().text().as_str(), cursor),
            (want, at),
            "{keys:?}"
        );
    }
}

/// **`:s` over a long line with many matches writes each one where it
/// stands**, the groups of a pattern with `\zs` read for each match, and
/// so does a `c` walk answered with `a`; the line is written out once.
#[test]
fn a_substitution_over_many_matches_on_one_line_writes_each() {
    let line = "天ab地 ".repeat(3000);
    let want = format!("{}\n", "天a[a]地 ".repeat(3000));
    let mut ed = typed_vim(&format!("{line}\n"));
    keyed(&mut ed, ":s/(a)\\zsb/[$1]/g⏎");
    assert_eq!(ed.current_buffer().text(), want);
    let mut ed = typed_vim(&format!("{line}\n"));
    keyed(&mut ed, ":s/(a)\\zsb/[$1]/gc⏎a");
    assert_eq!(ed.current_buffer().text(), want);
}

/// **Under helix, `'<,'>` names the lines of the selection**, which stands
/// without a Visual mode to have ended.
#[test]
fn helix_range_marks_name_the_current_selection() {
    let mut ed = typed("sun\nmoon\nstar\nsoon\n");
    press(&mut ed, "xx");
    ed.execute(":'<,'>s/o/0/g").unwrap();
    assert_eq!(ed.current_buffer().text(), "sun\nm00n\nstar\nsoon\n");
}

/// **A CRLF break is one unit to a multi-line `:s`** (nvim reads such a
/// file as `dos`, the `\r` no part of its text): no match starts or ends
/// between the two, `[\r\n]` takes the break once, and the last line keeps
/// its break.
#[test]
fn a_multi_line_substitution_takes_a_crlf_break_whole() {
    assert_eq!(substituted("pen ink\r\n", "s/\\s|\\n//g"), "penink\r\n");
    assert_eq!(substituted("pen ink\r\n", "s/[\\r\\n]/X/g"), "pen inkX\r\n");
    assert_eq!(substituted("pen ink\r\n", "s/\\r|\\n/X/"), "pen inkX\r\n");
    assert_eq!(
        substituted("pen ink\r\ncup tea\r\n", "%s/\\s|\\n//g"),
        "peninkcuptea\r\n"
    );
    assert_eq!(
        substituted("pen\r\ncup\r\n", "%s/[\\r\\n]/X/g"),
        "penXcupX\r\n"
    );
    // Nor does an empty match land between the two, `t` or not.
    assert_eq!(substituted("pe\r\ncu\r\n", "%s/\\n*/X/gt"), "XpXeXcXuX\r\n");
}

/// **A multi-line `:s` searches each line of its range from that line's
/// start**, as vim does (measured in nvim): a match that is not taken — on
/// a line outside the range, or a second one without `g` — hides nothing on
/// the next line, and `\zs` may start a match on the line after the one it
/// was tried from.
#[test]
fn a_multi_line_substitution_searches_each_line_from_its_start() {
    let run = |text: &str, command: &str| {
        let mut ed = typed(text);
        assert!(ed.execute(command).is_ok(), "{command}: {}", ed.status());
        ed.current_buffer().text()
    };
    assert_eq!(run("top\n\n\n\nend\n", "2s/\\n\\n/\\r/"), "top\n\n\nend\n");
    assert_eq!(run("p,\nq,\nr\n", "2s/,\\nq|q/X/"), "p,\nX,\nr\n");
    assert_eq!(run("kp\npq\n", "%s/k|p\\np|p/X/"), "Xp\nXq\n");
    assert_eq!(run("mn\nop\nqr\n", "%s/\\n*/X/"), "Xmn\nXop\nXqr\n");
    assert_eq!(run("mn\nop\nqr\n", "3s/\\n*/X/g"), "mn\nop\nXqXrX\n");
    assert_eq!(run("p,\nq,\nr\n", "%s/\\n\\zs/>/"), "p,\n>q,\n>r\n");
}

/// **`:s …c` asks about the matches the same `:s` without `c` replaces**,
/// found once when it starts: `y` to each gives the same text, the walk
/// ends after the last one — the last line's break too, so the key after it
/// is a key again — and an empty match is asked about once.
#[test]
fn the_c_walk_asks_about_what_the_substitution_replaces() {
    let walk = |text: &'static str, command: &'static str, keys: &'static str| {
        in_time(command, move || {
            let mut ed = Editor::new();
            ed.add_buffer(crate::Buffer::from_text(text));
            ed.execute(":keymap vim").unwrap();
            assert!(ed.execute(command).is_ok(), "{command}: {}", ed.status());
            press(&mut ed, keys);
            (ed.current_buffer().text(), ed.pending_menu().is_some())
        })
    };
    // Each of these two crashed on its last `y`.
    assert_eq!(
        walk("pen\r\ncup\r\n", "%s/[\\n]/X/gc", "yy"),
        ("penXcupX\r\n".to_string(), false)
    );
    assert_eq!(
        walk("pq\nrs\n", "%s/q\\n|\\z/X/gc", "y"),
        ("pXrs\n".to_string(), false)
    );
    let text = "red,\ngreen,\nblue\n\nend,\nlast\n";
    assert_eq!(
        walk(text, "%s/\\n/ /gc", "yyyyyy"),
        ("red, green, blue  end, last \n".to_string(), false)
    );
    assert_eq!(walk(text, "%s/\\n/ /gc", "yyyyyyu").0, text);
    assert_eq!(
        walk(text, "3,6s/\\n/_/gc", "yyyy"),
        ("red,\ngreen,\nblue__end,_last_\n".to_string(), false)
    );
    let all = walk("pq\n", "%s/z*/X/g", "").0;
    assert_eq!(all, "XpXq\n");
    assert_eq!(walk("pq\n", "%s/z*/X/gc", "yy"), (all, false));
}

/// **A multi-line `:s` deletes the marks on the lines it joins**, as vim's
/// `:s` deletes those lines (`'a` after it is E20 in nvim); the marks below
/// move up with their lines.
#[test]
fn a_multi_line_substitution_takes_the_marks_of_the_lines_it_joins() {
    let mut ed = typed_vim("red,\ngreen,\nblue\n\nend\n");
    feed_vim(&mut ed, "jma4jmb");
    assert!(ed.execute("%s/,\\n/ /").is_ok(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "red green blue\n\nend\n");
    assert!(
        ed.current_buffer().named_mark('a').is_none(),
        "the joined line's mark went with it"
    );
    feed_vim(&mut ed, "gg'b");
    assert_eq!(vim_at(&ed), (3, 1));
}

/// **`|` in a `:s` line is read as vim reads it** (measured in nvim): in the
/// replacement it is a `|`; after the flags it ends the substitution, the
/// rest run as the next command, the two one undo step.
#[test]
fn a_bar_in_a_substitution_line_is_read_as_vim_reads_it() {
    let run = |command: &str| {
        let mut ed = typed_vim("abc\nabc\n");
        assert!(ed.execute(command).is_ok(), "{command}: {}", ed.status());
        ed.current_buffer().text()
    };
    assert_eq!(run("s/a/x|y/"), "x|ybc\nabc\n");
    assert_eq!(run("s/a/x/ | s/c/z/"), "xbz\nabc\n");
    assert_eq!(run("s#a#x#g|s#b#y#"), "xyc\nabc\n");
    let mut ed = typed_vim("abc\nabc\n");
    assert!(ed.execute("s/a/x/|s/c/z/").is_ok(), "{}", ed.status());
    feed_vim(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "abc\nabc\n");
}

/// **A `c` walk holds the rest of its `|` line until it ends** (measured in
/// nvim): the commands after it run on the text the answers left, and one
/// `u` takes back the walk and them together.
#[test]
fn a_confirm_walk_runs_the_rest_of_its_line_when_it_ends() {
    let run = |keys: &str| {
        let mut ed = typed_vim("pq\npq\n");
        feed_vim(&mut ed, keys);
        ed
    };
    let mut ed = run(":%s/p/K/gc|%s/q/ZZ/g⏎yy");
    assert_eq!(ed.current_buffer().text(), "KZZ\nKZZ\n");
    feed_vim(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "pq\npq\n");
    assert_eq!(
        run(":%s/p/K/gc|%s/q/ZZ/g⏎nn").current_buffer().text(),
        "pZZ\npZZ\n"
    );
    assert_eq!(
        run(":%s/p/K/gc|%s/q/ZZ/g⏎yq").current_buffer().text(),
        "KZZ\npZZ\n"
    );
    assert_eq!(
        run(":%s/p/K/gc|%s/q/ZZ/g⏎a").current_buffer().text(),
        "KZZ\nKZZ\n"
    );
    let mut ed = run(":%s/p/P/c|s/P/W/⏎yy");
    assert_eq!(ed.current_buffer().text(), "Pq\nWq\n");
    feed_vim(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "pq\npq\n");
    let mut ed = run(":s/q/D/|%s/p/K/gc|%s/K/M/c⏎yyyy");
    assert_eq!(ed.current_buffer().text(), "MD\nMq\n");
    feed_vim(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "pq\npq\n");
}

/// **A `:s` that finds nothing ends its `|` line** (measured in nvim, E486):
/// the commands after it do not run, with or without `c` or `n`, nor after
/// a range past the end; a `:s` that finds its pattern lets the line go on.
#[test]
fn a_substitution_that_finds_nothing_ends_its_line() {
    for line in [
        "s/z/K/|s/q/W/",
        "s/z/K/c|s/q/W/",
        "s/z/K/n|s/q/W/",
        "%s/z/K/g|s/q/W/",
        "7s/p/K/|s/q/W/",
    ] {
        let mut ed = typed_vim("pq\npq\n");
        let _ = ed.execute(line);
        assert_eq!(ed.current_buffer().text(), "pq\npq\n", "{line}");
    }
    let mut ed = typed_vim("pq\npq\n");
    assert!(ed.execute("s/p/K/n|s/q/W/").is_ok());
    assert_eq!(ed.current_buffer().text(), "pW\npq\n");
}

/// **Under helix a `:s` over the selection takes every selection's lines**,
/// with no range or with `'<,'>`, as the commands that act on each
/// selection do.
#[test]
fn a_helix_substitution_takes_the_lines_of_every_selection() {
    for command in ["'<,'>s/a/X/g", "s/a/X/g"] {
        let mut ed = typed("a1 a\na2 a\na3 a\na4 a\na5 a\n");
        ed.execute(":keymap helix").unwrap();
        press(&mut ed, "ggjxCjC");
        assert!(ed.execute(command).is_ok(), "{command}: {}", ed.status());
        assert_eq!(
            ed.current_buffer().text(),
            "a1 a\na2 a\nX3 X\nX4 X\nX5 X\n",
            "{command}"
        );
    }
}

/// **vim's `:s/\n//` joins as `J` does** (measured in nvim): the marks on
/// the lines it joins move onto the line above, right by the length of
/// what they now follow, where a real replacement of the break deletes them.
#[test]
fn a_bare_line_break_substitution_keeps_the_marks_on_the_lines_it_joins() {
    let text = "ox,\npig,\nhen,\nyak\n";
    for (keys, at) in [
        ("jmagg:s/\\n//⏎'a", (1, 1)),
        ("jma:%s/\\n//g⏎`a", (1, 4)),
        ("jjlmb:%s/\\n//g⏎`b", (1, 9)),
        ("jjlmb:%s/\\n//g⏎u`b", (3, 2)),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "jjlmb:%s/,\\n/ /g⏎`b");
    assert_eq!(ed.current_buffer().text(), "ox pig hen yak\n");
    assert_eq!(vim_at(&ed), (1, 1), "the mark went with its line");
}

/// **vim's `:s` stops at a line's end once it steps onto it** (measured in
/// nvim): an empty match after the last character is not replaced, unless
/// it is the first on its line, and `c` answered `y` throughout writes the
/// same; under helix's keys `:s` keeps its own reading.
#[test]
fn vim_substitute_skips_the_empty_match_at_a_line_end() {
    let mut ed = typed_vim("cat\nmoss\nsip\n");
    ed.execute(":%s/s*/-/g").unwrap();
    assert_eq!(ed.current_buffer().text(), "-c-a-t\n-m-o-\n-i-p\n");
    let mut ed = typed_vim("cat\nmoss\n\n");
    ed.execute(":%s/s*/-/gc").unwrap();
    feed_vim(&mut ed, "yyyyyyy");
    assert_eq!(ed.current_buffer().text(), "-c-a-t\n-m-o-\n-\n");
    let mut ed = typed("cat\n");
    ed.execute(":%s/s*/-/g").unwrap();
    assert_eq!(ed.current_buffer().text(), "-c-a-t-\n");
}

/// **Where vim's cursor stands after a `:s …c` walk** (measured in nvim):
/// at the start of the line of the last match written by `y`, on the first
/// non-blank of it after `a`, and on the first character of the match
/// answered `n` last, or asked about when `q` ended the walk.
#[test]
fn the_cursor_after_a_confirm_walk_is_where_vim_leaves_it() {
    let cases: &[(&str, (usize, usize))] =
        &[("yy", (2, 1)), ("yn", (2, 3)), ("a", (2, 3)), ("q", (1, 5))];
    for &(keys, at) in cases {
        let mut ed = typed_vim("big dog\n  dog bark\nend\n");
        ed.execute(":%s/dog/cat/gc").unwrap();
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **vim's `&`, `\0`, `\&` and `~` in a `:s` replacement** (measured in
/// nvim): the whole match, the whole match, a plain `&`, and the previous
/// replacement.
#[test]
fn vims_substitute_reads_ampersand_and_tilde() {
    let mut ed = typed_vim("red fox red\n");
    ed.execute(":s/red/<&>/").unwrap();
    assert_eq!(ed.current_buffer().text(), "<red> fox red\n");
    ed.execute(":s/red/~\\&/").unwrap();
    assert_eq!(ed.current_buffer().text(), "<<red>&> fox red\n");
    ed.execute(":s/fox/\\0\\0/").unwrap();
    assert_eq!(ed.current_buffer().text(), "<<red>&> foxfox red\n");
}

/// **vim's bare range before a `|` goes to its line** (measured in nvim),
/// and the command after the `|` runs there; past the last line the range
/// is an error and nothing after it runs.
#[test]
fn vims_bare_range_before_a_bar_goes_to_the_line() {
    let mut ed = typed_vim("a\na\na\na\n");
    ed.execute(":3|s/a/b/").unwrap();
    assert_eq!(ed.current_buffer().text(), "a\na\nb\na\n");
    ed.execute(":9|s/a/c/").unwrap();
    assert_eq!(ed.current_buffer().text(), "a\na\nb\na\n");
    ed.execute(":1,2|s/a/d/").unwrap();
    assert_eq!(ed.current_buffer().text(), "a\nd\nb\na\n");
    assert_eq!(vim_at(&ed), (2, 1));
}

/// **Either end of vim's range before a `|` past the last line is an
/// error** (vim's `E16`), and nothing after it runs.
#[test]
fn vims_range_before_a_bar_checks_both_ends() {
    let mut ed = typed_vim("a\na\na\na\n");
    ed.execute(":99,3|s/a/b/").unwrap();
    assert_eq!(ed.current_buffer().text(), "a\na\na\na\n");
    assert_eq!(vim_at(&ed), (1, 1));
    ed.execute(":2,3|s/a/b/").unwrap();
    assert_eq!(ed.current_buffer().text(), "a\na\nb\na\n");
}

/// **vim's `%` and marks before a `|`** (measured in nvim): `:%|…` goes
/// to the last line and runs the rest there, `:'m,3|…` to line 3, `:'m+2|…`
/// two lines below the mark, and a mark not set runs nothing.
#[test]
fn vims_percent_and_marks_before_a_bar() {
    let mut ed = typed_vim("o\no\no\no\n");
    ed.execute(":%|s/o/e/").unwrap();
    assert_eq!(ed.current_buffer().text(), "o\no\no\ne\n");
    let mut ed = typed_vim("o\no\no\no\n");
    feed_vim(&mut ed, "2Gmmgg");
    ed.execute(":'m,3|s/o/e/").unwrap();
    assert_eq!(ed.current_buffer().text(), "o\no\ne\no\n");
    ed.execute(":'m+2|s/o/u/").unwrap();
    assert_eq!(ed.current_buffer().text(), "o\no\ne\nu\n");
    feed_vim(&mut ed, "gg");
    ed.execute(":'q|s/o/u/").unwrap();
    assert_eq!(ed.current_buffer().text(), "o\no\ne\nu\n");
    assert_eq!(vim_at(&ed), (1, 1));
}

/// **`+N` after an address, and a bare `+N`**, as vim's ranges read them
/// (measured in nvim): `:.,+2s` is the cursor's line and the two below,
/// `:+1,+3d` three lines starting below it, `:'a+1d` the line under the
/// mark, `:3+1d` line 4, a bare `+` one line and `++` two.
#[test]
fn a_range_reads_plus_offsets_as_vim_does() {
    let text = "a1\na2\na3\na4\na5\na6\na7\n";
    let run = |keys: &str, line: &str| {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        let result = ed.execute(line);
        assert!(result.is_ok(), "{line}: {result:?}");
        ed.current_buffer().text().to_string()
    };
    assert_eq!(run("jj", ":.,+2s/a/b/"), "a1\na2\nb3\nb4\nb5\na6\na7\n");
    assert_eq!(run("jj", ":.+1d"), "a1\na2\na3\na5\na6\na7\n");
    assert_eq!(run("jj", ":+1,+3d"), "a1\na2\na3\na7\n");
    assert_eq!(run("jjmakk", ":'a+1d"), "a1\na2\na3\na5\na6\na7\n");
    assert_eq!(run("jj", ":3+1d"), "a1\na2\na3\na5\na6\na7\n");
    assert_eq!(run("jj", ":+d"), "a1\na2\na3\na5\na6\na7\n");
    assert_eq!(run("jj", ":.++d"), "a1\na2\na3\na4\na6\na7\n");
    assert_eq!(run("jj", ":+2s/a/b/"), "a1\na2\na3\na4\nb5\na6\na7\n");
    assert_eq!(run("jj", ":$+0d"), "a1\na2\na3\na4\na5\na6\n");
    assert_eq!(run("jj", ":.+1,$s/a/b/"), "a1\na2\na3\nb4\nb5\nb6\nb7\n");
    // Past the last line is no line, and nothing changes.
    assert_eq!(run("jj", ":.+9d"), text);
    // `3-6` is still the third line to the sixth.
    assert_eq!(run("", ":3,6d"), "a1\na2\na7\n");
}

/// **vim's `:yank [x] [count]`** copies the lines `:delete` would take
/// into the register, as `yy` does (`"0` too), and leaves the cursor and
/// the text where they are; `:y` and `:ya` are its short names under either
/// keymap.
#[test]
fn vims_yank_copies_lines_into_a_register() {
    let text = "a1\nb2\nc3\nd4\ne5\n";
    for line in [":2,3y a", ":2y a 2", ":ya a 2"] {
        let mut ed = typed_vim(text);
        press(&mut ed, "jl");
        let at = vim_at(&ed);
        ed.execute(line).unwrap();
        assert_eq!(ed.current_buffer().text(), text, "{line}");
        assert_eq!(vim_at(&ed), at, "{line}");
        assert_eq!(ed.register_text(Some('a')), "b2\nc3\n", "{line}");
        assert_eq!(ed.register_text(None), "b2\nc3\n", "{line}");
    }
    let mut ed = typed_vim(text);
    ed.execute(":$-1,$yank").unwrap();
    assert_eq!(ed.register_text(Some('0')), "d4\ne5\n");
    let mut ed = typed(text);
    ed.execute(":y").unwrap();
    assert_eq!(ed.register_text(None), "a1\n", "helix's keymap too");
    assert_eq!(ed.current_buffer().text(), text);
}
