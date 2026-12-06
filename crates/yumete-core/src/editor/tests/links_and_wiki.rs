//! Links, footnotes, notes and citations, `gf`, and the wiki: names marked,
//! entries shown, and links finished as they are typed.

use super::*;

/// Feature #248. The general form: the editor's own notes on the page,
/// beside the mark they are about.
#[test]
fn the_mark_that_is_wrong_is_named_on_the_page() {
    let mut ed = typed("他說,好\n");
    // Off until it is asked for: a manuscript is not a proof sheet.
    assert!(!ed.notes());
    assert!(ed.drawn_on_line(0).is_empty());

    ed.execute(":view-punct").unwrap();
    assert!(ed.notes());
    // 他說 , 好 — the note stands *after* the comma, at the character it
    // should have been written as.
    assert_eq!(ed.drawn_on_line(0), vec![(3, "，".to_string())]);

    ed.execute(":view-punct").unwrap();
    assert!(ed.drawn_on_line(0).is_empty());
}

#[test]
fn a_page_that_got_its_marks_right_carries_no_notes() {
    let mut ed = typed("他說：「好。」\n");
    ed.execute(":view-punct").unwrap();
    assert!(ed.drawn_on_line(0).is_empty(), "{:?}", ed.drawn_on_line(0));
}

#[test]
fn a_note_is_a_note_and_not_a_character() {
    // The mirror invariant (#248): the cursor may never sit on a character
    // that is not in the file. Walking right past the mark the note is
    // about lands on the file's own next character, and `x` deletes that.
    let mut ed = typed("他說,好\n");
    ed.execute(":view-punct").unwrap();
    assert_eq!(ed.drawn_on_line(0), vec![(3, "，".to_string())]);
    for _ in 0..3 {
        ed.on_key(Key::Char('l'));
    }
    // Three characters right of 他 is 好 — the file's own fourth
    // character, not the 「，」 drawn between it and the comma.
    assert_eq!(ed.cursor_column(), 3);
    assert_eq!(ed.current_buffer().rope().char(ed.cursor()), '好');
}

#[test]
fn a_note_follows_the_line_as_it_is_written() {
    // The cache is a hash of the line, so an edit that fixes the mark
    // takes the note off the page without anybody clearing anything.
    let mut ed = typed("他說,好\n");
    ed.execute(":view-punct").unwrap();
    assert_eq!(ed.drawn_on_line(0).len(), 1);
    // Put the cursor on the comma and write the right mark over it.
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('r'));
    ed.on_key(Key::Char('，'));
    assert_eq!(ed.line_text(0).unwrap().trim_end(), "他說，好");
    assert!(ed.drawn_on_line(0).is_empty(), "{:?}", ed.drawn_on_line(0));
}

#[test]
fn a_link_to_the_web_is_handed_over_and_nothing_else_is() {
    // Feature #285. The cursor starts on the `[`, which is markup the
    // reader can see; the destination it opens is the half 所見即所得 does
    // not draw at all.
    let mut ed = markdown("[雪](https://example.com/一)\n");
    press(&mut ed, "gL");
    assert_eq!(
        ed.take_open_request().as_deref(),
        Some("https://example.com/一")
    );
    // Asked for once, not once per frame.
    assert_eq!(ed.take_open_request(), None);
}

#[test]
fn a_scheme_the_editor_does_not_know_is_named_and_refused() {
    // **The security decision, in one test.** A manuscript is a file that
    // arrives by email, and `open` will start whatever program claims a
    // scheme. So the list is two long, and everything else is said out
    // loud rather than run.
    for line in ["[寫信](mailto:a@b.c)\n", "[開](x-anything:do-it)\n"] {
        let mut ed = markdown(line);
        press(&mut ed, "gL");
        assert_eq!(ed.take_open_request(), None, "{line}");
        assert!(
            ed.status().contains("http"),
            "it says which two are followed: {}",
            ed.status()
        );
    }
}

#[test]
fn a_link_into_this_same_file_is_a_heading_not_a_file() {
    let mut ed = markdown("[雪](#雪)\n\n## 雪\n那一夜。\n");
    press(&mut ed, "gL");
    assert_eq!(ed.take_open_request(), None);
    // `## 雪` is the third line, and its first non-blank is the `#`.
    assert_eq!(ed.cursor(), 9, "{}", ed.status());
    // A heading that is not there is said, not guessed at.
    let mut ed = markdown("[夏](#夏)\n\n## 雪\n");
    press(&mut ed, "gL");
    assert!(ed.status().contains('夏'), "{}", ed.status());
}

#[test]
fn a_link_to_another_chapter_opens_it_where_it_sits() {
    let dir = tmp().join(format!("yumete-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("二.md"), "## 雪\n那一夜。\n").unwrap();
    let one = dir.join("一.md");
    std::fs::write(&one, "見[下一章](二.md)。\n見[[二#雪]]。\n").unwrap();

    // Spelled out, with the suffix.
    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    press(&mut ed, "lgL");
    assert_eq!(
        ed.current_buffer().display_name(),
        "二.md",
        "{}",
        ed.status()
    );

    // And named, without one — `[[二]]` is a page of this manuscript, and
    // the suffix is the manuscript's to know. The `#雪` goes to the
    // heading once the file is open.
    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    press(&mut ed, "jlgL");
    assert_eq!(
        ed.current_buffer().display_name(),
        "二.md",
        "{}",
        ed.status()
    );
    assert_eq!(ed.cursor(), 0, "the heading is the first line");

    // An absolute path is followed, as helix's `gf` follows it: a file
    // outside the project is opened, not refused.
    let far = tmp().join(format!("yumete-link-far-{}", std::process::id()));
    std::fs::create_dir_all(&far).unwrap();
    std::fs::write(far.join("三.md"), "遠處。\n").unwrap();
    std::fs::write(
        &one,
        format!("見[遠](<{}>)。\n", far.join("三.md").display()),
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    press(&mut ed, "lgL");
    assert_eq!(
        ed.current_buffer().display_name(),
        "三.md",
        "{}",
        ed.status()
    );

    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&far).ok();
}

#[test]
fn gf_opens_a_path_written_in_the_text() {
    // helix's `gf`: the path around the cursor, absolute or relative to this
    // file's folder, with `:N` for the line. Prose runs into it on both sides
    // and the sentence's stop is not part of it.
    let dir = tmp().join(format!("yumete-gf-path-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("注")).unwrap();
    std::fs::write(dir.join("注/四.md"), "一\n二\n三\n").unwrap();
    let one = dir.join("一.md");
    let far = dir.join("注/四.md");
    // As a person writes it: Windows' canonical form has a `\\?\` in front.
    let written = far.display().to_string();
    let written = written
        .strip_prefix(r"\\?\")
        .unwrap_or(&written)
        .to_string();
    std::fs::write(
        &one,
        format!("見 注/四.md:2 那一行。\n又見 {written}。\n那年冬天。\n"),
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    press(&mut ed, "f注gf");
    assert_eq!(
        ed.current_buffer().display_name(),
        "四.md",
        "{}",
        ed.status()
    );
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.cursor()),
        1,
        "`:2` is the second line: {}",
        ed.status()
    );

    // An absolute path as the platform writes it (`C:\…` on Windows).
    let first = written.chars().next().expect("a path");
    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    press(&mut ed, &format!("jf{first}gf"));
    assert_eq!(
        ed.current_buffer().display_name(),
        "四.md",
        "{}",
        ed.status()
    );

    // A word that names no file is not a file to make.
    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    press(&mut ed, "jjgf");
    assert_eq!(ed.buffer_count(), 1, "{}", ed.status());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn gd_goes_gw_shows_and_a_missing_note_gets_written() {
    // The pair every editor has: `Enter` is 「還在哪裏」 (references), `gd`
    // is 「它在哪裏定義的」. Keeping both on `Enter` meant a word inside a
    // footnote could not be searched for at all.
    let mut ed = typed("那年冬天[^1]，山下起了大雪。\n那年夏天。\n");
    ed.set_render(Render::Basic);
    ed.goto_line(1);
    for _ in 0..4 {
        ed.on_key(Key::Char('l'));
    }
    // No note for it yet: the stub is written at the foot — and `gd`
    // *goes* there, landing at its end with Insert one keystroke away,
    // which is how a note gets written.
    let was = ed.cursor();
    press(&mut ed, "gd");
    let text = ed.current_buffer().text();
    assert!(text.ends_with("[^1]: "), "{text:?}");
    assert!(
        ed.status()
            .contains(&say!("note.written-same-pane", "[^1]")),
        "{}",
        ed.status()
    );
    assert_eq!(
        ed.cursor(),
        ed.current_buffer().rope().len_chars(),
        "at its end"
    );
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor(), was, "C-o comes back to the sentence");
    // …and it is one edit, so one `u` takes it back.
    ed.on_key(Key::Char('u'));
    assert!(!ed.current_buffer().text().contains("[^1]: "));

    // ---- gd 只跟腳注與鏈接走（#454） -----------------------------------
    //
    // 「gd 现在他似乎对于普通文本就是个搜索。我希望它对于普通文本不适用
    // （按下去没有效果），对于脚注、链接、章节链接等方才实现跳转。」
    {
        let mut ed = typed(
            "# 雪夜\n\n那年冬天下了雪，雪很大。\n見 [手冊](docs/manual.md) 與 [雪](#雪夜)。\n",
        );
        ed.set_render(Render::Basic);
        // ① 站在普通正文的「雪」上：一動不動，也不留下任何搜索結果。
        ed.goto_line(3);
        for _ in 0..7 {
            ed.on_key(Key::Char('l'));
        }
        let was = ed.cursor();
        press(&mut ed, "gd");
        assert_eq!(ed.cursor(), was, "普通正文上 gd 不該動：{}", ed.status());
        assert!(ed.current_hit().is_none(), "也不該留下一串搜索命中");
        assert!(
            ed.status().contains("g/"),
            "要說一句去哪找：{}",
            ed.status()
        );

        // ② 站在章節鏈接 `[雪](#雪夜)` 上：跳到那個標題。
        ed.goto_line(4);
        let line = ed.current_buffer().rope().line_to_char(3);
        let at = ed
            .current_buffer()
            .text()
            .find("#雪夜")
            .expect("the anchor");
        let at = ed.current_buffer().text()[..at].chars().count();
        ed.set_cursor(at.max(line));
        press(&mut ed, "gd");
        assert_eq!(ed.cursor_line(), 0, "該跳到那個標題：{}", ed.status());
    }

    // `g/` is the other question entirely — asked from a word, since
    // 「還在哪裏」 needs something to be about.
    press(&mut ed, "gg");
    press(&mut ed, "ll");
    press(&mut ed, "g/");
    assert!(
        ed.status().contains("處") || ed.status().contains("只有"),
        "{}",
        ed.status()
    );
}

/// **`g` is the document's group and `t` is the table's.**
///
/// `gd` means the same inside a grid as outside it: a `[^1]` written into a
/// table cell goes to its note, which is the one thing `gd` is named for,
/// rather than searching the grid for 「which row has this in the key
/// column」. A key whose meaning turns over depending on what the cursor
/// happens to be standing in cannot be relied on.
#[test]
fn a_note_written_into_a_table_still_goes_to_its_note() {
    // ⚠ Counted, not 「press until」: at the top layer `l` walks cells, so a
    // loop waiting for a character would never end — it would hang the whole
    // suite instead of failing one test.
    let to_the_caret = |ed: &mut Editor| {
        for i in 0.. {
            if ed.char_at_cursor() == Some('^') {
                return;
            }
            assert!(i < 40, "`l` 走不到那個 `^` 上");
            press(ed, "l");
        }
    };
    let mut ed = typed("| 字 | 註 |\n| -- | -- |\n| 木 | 甲[^1] |\n\n[^1]: 說明。\n");
    ed.set_render(Render::Basic);
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    // On the reference, inside a cell of the grid — which is the middle layer,
    // one `Enter` down.
    ed.on_key(Key::Enter);
    to_the_caret(&mut ed);
    press(&mut ed, "gd");
    assert_eq!(ed.cursor_line(), 4, "the note at the foot: {}", ed.status());
}

#[test]
fn a_footnote_reads_beside_the_sentence_it_belongs_to() {
    let mut ed = typed("那年冬天[^1]，山下起了大雪。\n\n[^1]: 據縣志，那是丁丑年。\n");
    ed.set_render(Render::Basic);
    // On the reference: the panel is the note itself, which is the whole
    // point of a footnote — it is meant to be read beside the sentence.
    ed.goto_line(1);
    for _ in 0..4 {
        ed.on_key(Key::Char('l'));
    }
    let d = ed.detail().expect("standing on the reference");
    assert_eq!(d.title, "[^1]");
    assert_eq!(d.rows[0].1.as_deref(), Some("據縣志，那是丁丑年。"));
    assert_eq!(d.links, vec![('↩', Some(2))], "and where it is written");

    // A step off it and the panel is gone: it answers about *here*.
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('h'));
    assert!(ed.detail().is_none());

    // A comment is the other kind of note: still on the page, but a long
    // one is easier read in a panel than in the middle of a paragraph.
    let mut ed = typed("那年冬天%%這裏要改，冬天太早了%%。\n");
    ed.set_render(Render::Basic);
    ed.goto_line(1);
    for _ in 0..5 {
        ed.on_key(Key::Char('l'));
    }
    let d = ed.detail().expect("standing on the comment");
    assert_eq!(d.title, crate::messages::say("detail.comment", &[]));
    assert_eq!(d.rows[0].1.as_deref(), Some("這裏要改，冬天太早了"));

    // Enter goes to the note and Enter comes back — one key, because from
    // the note there is only one place you can mean.
    let mut ed = typed("那年冬天[^1]，山下起了大雪。\n\n[^1]: 據縣志，那是丁丑年。\n");
    ed.set_render(Render::Basic);
    ed.goto_line(1);
    for _ in 0..4 {
        ed.on_key(Key::Char('l'));
    }
    let was = ed.cursor();
    // **`gd`**, not `Enter`: 「它指着哪裏」 and 「還在哪裏」 are two
    // questions, and `Enter` is the second one everywhere — otherwise a
    // word *inside* a note could never be asked about.
    // `gd` goes to it, and `C-o` comes back — the pair every editor has.
    press(&mut ed, "gd");
    assert_eq!(ed.cursor_line(), 2, "…and this one goes there");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor(), was, "C-o comes back");
    ed.goto_line(1);
    press(&mut ed, "g/");
    // Not on a note: 「這個詞還在哪裏」.
    assert!(
        ed.status().contains("處") || ed.status().contains("只有"),
        "{}",
        ed.status()
    );

    // A footnote nobody defined has nothing to show, and does not pretend.
    let mut ed = typed("那年冬天[^9]。\n");
    ed.set_render(Render::Basic);
    ed.goto_line(1);
    for _ in 0..4 {
        ed.on_key(Key::Char('l'));
    }
    assert!(ed.detail().is_none());
}

/// **開一次挑選器不許把列表的根蓋掉**。
///
/// `listing_root` 不許一個槽裝兩件事：`檔名:行號:` 那種列表的根（`gf` 要它）和挑
/// 選器的根（預覽要它）。否則 `:check` 出一張單子、中間按一下 `空格 f`、再回去
/// `gf`，解到的是挑選器那個根底下。
#[test]
fn opening_the_picker_does_not_move_where_gf_looks() {
    let dir = a_little_book("listingroot");
    let deep = dir.join("卷一");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(deep.join("a.md")).unwrap();

    // 一張列表，根是那個檔所在的目錄。
    ed.show_listing("b.md:1: 霜\n".to_string(), "單子".to_string());
    let was = ed.listing_root.clone();
    assert_eq!(was.as_deref(), Some(deep.as_path()), "{was:?}");

    // 開一次挑選器，再關掉。
    ed.open_file_picker();
    assert!(ed.picker().is_some());
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.listing_root.as_deref(),
        Some(deep.as_path()),
        "根不許被蓋掉"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_book_can_teach_the_editor_its_own_names() {
    // 阿寧 — the name on every page — is the one word no dictionary has,
    // so `w` stepped through it a character at a time and the overlay
    // tinted it as two words.
    let dir = tmp().join(format!("yumete-words-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    let file = dir.join("ch01.md");
    std::fs::write(&file, "阿寧走了。\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.set_segmenter(Box::new(some_words()));
    ed.open_file(&file).unwrap();
    let before = ed.segment_line(0);
    assert!(before.len() >= 2, "two characters, two words: {before:?}");

    std::fs::write(dir.join(".yumete").join("words.txt"), "# 人物\n阿寧\n").unwrap();
    // Warning: **讀一遍一聲不吭**：打開任何非程序文檔或新建一個 buffer，命令欄都不
    // 該有這個消息。七個呼叫方裏六個是編輯器自己讀的，人什麽都没做。要報結果有前端
    // 那一句 `word.lists-reread`，它兩半一起說（`words_in_force`）。
    // `set_root` canonicalises（macOS 的 `/var` 是 `/private/var` 的符號鏈接）。
    assert_eq!(
        ed.reload_project_words()
            .map(|p| std::fs::canonicalize(p).unwrap()),
        Some(std::fs::canonicalize(dir.join(".yumete").join("words.txt")).unwrap())
    );
    assert!(ed.status().is_empty(), "讀一遍不出聲：{}", ed.status());
    assert_eq!(ed.project_word_count(), 1);
    let after = ed.segment_line(0);
    assert_eq!(after[0], (0, 2), "one word now: {after:?}");
    // 那一句說得出兩半：底下那本詞典，加上這本書自己的。
    assert!(ed.words_in_force().contains('1'), "{}", ed.words_in_force());
    std::fs::remove_dir_all(&dir).ok();
}

/// 自動認詞：三件事各歸各位（#448）。
///
/// 分工：**autodetect 只在内存**（開文件觸發，後台算，分詞用它）；
/// **`:word-discover`** 手動跑，把那份名單寫成 `.yumete/discovered_words.txt`
/// 給人看，每次覆蓋；**`.yumete/words.txt` 是使用者的**，yumete 只讀不寫。
///
/// 三件事不擠在一個檔裏：discover 若把候選插進 `words.txt`，靠 `:w` 表示「我認
/// 了」、劃掉一行表示拒絕，**拒絕就留不住**——那個詞在文稿裏還在，下一輪照樣找
/// 得出來，又寫回去。
#[test]
fn the_book_hands_the_editor_its_own_names_without_being_asked() {
    // The same 阿寧, found rather than typed in (Feature #239). Six
    // sightings spread over three chapters, in different company each
    // time, and nowhere else in the language.
    let dir = tmp().join(format!("yumete-discover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Prose for the name to stand out against. Repeated four times, which
    // is one short of `MIN_COUNT`, so the filler itself yields nothing.
    let prose = "天地玄黃宇宙洪荒日月盈昃辰宿列張寒來暑往秋收冬藏閏餘成歲律呂調陽雲騰致雨露結爲霜金生麗水\n"
        .repeat(4);
    std::fs::write(
        dir.join("ch01.md"),
        format!("{prose}甲阿寧乙。\n丙阿寧丁。\n"),
    )
    .unwrap();
    std::fs::write(dir.join("ch02.md"), "戊阿寧己。\n庚阿寧辛。\n").unwrap();
    std::fs::write(dir.join("ch03.md"), "壬阿寧癸。\n子阿寧丑。\n").unwrap();

    // ---- ① 開文件只**留下一個請求**，一個字都不說 ---------------------
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.set_segmenter(Box::new(some_words()));
    ed.open_file(dir.join("ch02.md")).unwrap();
    let ask = ed.take_detect_request().expect("開文件要請前端讀一遍");
    // Warning: **請求裏帶的是一棵 `Rope`，不是一份 `String`**：那一份副本開一個檔
    // 付一次，而前端常常決定不跑。`to_string()` 只在這裏驗內容用。
    assert!(ask.text.to_string().contains("阿寧"), "讀的是這一篇的正文");
    assert_eq!(
        ask.folder.as_deref(),
        Some(dir.as_path()),
        "外加它所在的文件夾"
    );
    assert!(ed.take_detect_request().is_none(), "只請一次");

    // ---- ② 前端算完交回來，只在内存，分詞立刻跟上 ---------------------
    let seg = some_words();
    let joins = |w: &str| yumete_cjk::Segmenter::segment(&seg, w).len() == 1;
    let (found, files, _han) = crate::editor::detect_words_in(&dir, &joins);
    assert_eq!(files, 3, "三個章節都讀了");
    // 而光看眼前這一篇是看不出阿寧的：一章只有兩次。這正是範圍要能選的理由。
    assert!(
        !crate::editor::detect_words_in(&dir.join("ch02.md"), &joins)
            .0
            .iter()
            .any(|f| f.word == "阿寧"),
        "一章兩次，夠不上"
    );
    assert!(found.iter().any(|f| f.word == "阿寧"), "{found:?}");

    let before = ed.segment_line(0);
    assert!(before.len() >= 3, "戊[阿][寧]己：{before:?}");
    let mut list = yumete_cjk::WordList::default();
    for word in &found {
        list.add(&word.word);
    }
    ed.set_detected_words(list);
    assert_eq!(
        ed.segment_line(0)[1],
        (1, 3),
        "戊[阿寧]己：{:?}",
        ed.segment_line(0)
    );
    assert!(ed.detected_word_count() >= 1);

    // **紙面上什麼都没發生**：没開檔、没換 buffer、没寫盤。
    assert_eq!(
        ed.current_buffer().path(),
        Some(dir.join("ch02.md").as_path())
    );
    assert!(!dir.join(".yumete").join("discovered_words.txt").exists());
    assert!(!dir.join(".yumete").join("words.txt").exists());

    // ---- ③ 手動那一支：寫檔、開檔、說一句 -----------------------------
    //
    // Warning: **`-cd`, not bare** (#452). 光 `:word-discover` 只讀眼前這一篇，而
    // 阿寧 分散在三章裏 —— 一章兩次夠不上 `MIN_COUNT`。範圍是這族命令的參數，
    // 不是它的背景設定。
    ed.open_file(dir.join("ch01.md")).unwrap();
    assert!(
        ed.execute("word-discover-working").is_ok(),
        "{}",
        ed.status()
    );
    let listing = dir.join(".yumete").join("discovered_words.txt");
    assert!(listing.is_file(), "名單要寫出來：{}", ed.status());
    // `set_root` canonicalises（macOS 的 `/var` 是 `/private/var` 的符號鏈接）。
    assert_eq!(
        ed.current_buffer()
            .path()
            .map(|p| std::fs::canonicalize(p).unwrap()),
        Some(std::fs::canonicalize(&listing).unwrap()),
        "這條命令的產物就是那份名單，開它是它的全部用處"
    );
    let text = std::fs::read_to_string(&listing).unwrap();
    assert!(text.contains("阿寧"), "{text:?}");
    assert!(text.contains("words.txt"), "抬頭要指路：{text:?}");

    // **整份覆蓋，不追加。** 跑兩次不會變兩份。
    let again = {
        ed.open_file(dir.join("ch01.md")).unwrap();
        assert!(
            ed.execute("word-discover-working").is_ok(),
            "{}",
            ed.status()
        );
        std::fs::read_to_string(&listing).unwrap()
    };
    assert_eq!(again, text, "第二次跑出來的該一模一樣");
    assert_eq!(again.matches("阿寧").count(), text.matches("阿寧").count());

    // ---- ④ 那份檔**不讀回來**：在裏面刪一行什麼也不會發生 -------------
    std::fs::write(&listing, "# 清空了\n").unwrap();
    ed.open_file(dir.join("ch02.md")).unwrap();
    assert_eq!(
        ed.segment_line(0)[1],
        (1, 3),
        "分詞靠的是内存那一份，不是那個檔：{:?}",
        ed.segment_line(0)
    );

    // ---- ⑤ 一次什麼都没找到的掃描，不許把上一次的答案抹掉（#466） -----
    //
    // 觸發它的正是 `:word-discover` 自己：那條命令末尾**打開**它寫出的名單，
    // 而開文件會請一次自動認詞——請的是那份名單，在 `.yumete/` 裏，每個詞只
    // 出現一次而 `MIN_COUNT` 是五。於是剛裝上的兩百個詞下一次按鍵就没了。
    {
        let mut list = yumete_cjk::WordList::default();
        list.add("阿寧");
        ed.set_detected_words(list);
        assert_eq!(ed.detected_word_count(), 1);
        ed.open_file(dir.join("ch01.md")).unwrap();
        // 手動那一支掃這一篇（阿寧在這一章只有兩次，夠不上），名單該原封不動。
        assert!(ed.execute("word-discover").is_ok(), "{}", ed.status());
        assert_eq!(
            ed.detected_word_count(),
            1,
            "找不到新詞不等於把舊的忘掉：{}",
            ed.status()
        );
    }

    // ---- ⑥ 使用者自己那一份是另一件事，兩份一起生效 -------------------
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(dir.join(".yumete").join("words.txt"), "# 人物\n庚阿\n").unwrap();
    ed.reload_project_words();
    assert!(ed.project_word_count() >= 2, "兩份合起來：{}", ed.status());
    assert!(
        ed.detected_word_count() >= 1,
        "重讀使用者那一份，不該把認到的丟掉"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// #418 二. `[^` offers the tags the file already uses and, last, the next
/// free number; Tab writes one and closes the bracket.
#[test]
fn a_footnote_tag_is_finished_from_what_the_file_already_holds() {
    let mut ed = typed("正文[^舊註]和[^7]。\n\n[^舊註]: 從前的話\n[^7]: 第七條\n");
    // Typed by hand, a `[` alone: auto-pairs would close it.
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    // At the end of the first line, before the 。
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Char('['));
    ed.on_key(Key::Char('^'));

    let panel = ed.completion_panel().expect("the panel opens by itself");
    assert_eq!(
        panel.chosen, None,
        "nothing is written until Tab, so nothing is chosen"
    );
    let labels: Vec<&str> = panel.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        ["舊註", "7", "1"],
        "what is in the file, then the next free number"
    );
    assert_eq!(
        panel.rows[0].note.as_deref(),
        Some("從前的話"),
        "the note it points at"
    );
    assert_eq!(
        panel.rows[2].note.as_deref(),
        Some(say!("complete.a-new-one").as_str())
    );
    assert_eq!(
        ed.current_buffer().text().lines().next(),
        Some("正文[^舊註]和[^7]。[^")
    );

    ed.on_key(Key::Tab);
    assert_eq!(
        ed.current_buffer().text().lines().next(),
        Some("正文[^舊註]和[^7]。[^舊註]")
    );
    ed.on_key(Key::Tab);
    assert_eq!(
        ed.current_buffer().text().lines().next(),
        Some("正文[^舊註]和[^7]。[^7]"),
        "the second Tab replaces the first one's pick, it does not add to it"
    );
    // …and round the back: Shift-Tab from the second is the first again.
    ed.on_key(Key::BackTab);
    assert_eq!(
        ed.current_buffer().text().lines().next(),
        Some("正文[^舊註]和[^7]。[^舊註]")
    );

    // A letter after the pick is a letter: the walk is over and Tab starts
    // again from what is in the buffer.
    ed.on_key(Key::Char('。'));
    assert!(
        ed.completion_panel().is_none(),
        "a finished reference offers nothing"
    );
}

/// #418 二. What has been typed narrows the list, and a tag that no longer
/// matches is not offered.
#[test]
fn what_is_typed_after_the_caret_narrows_the_tags() {
    let mut ed = typed("[^甲]和[^乙]\n\n[^甲]: 一\n[^乙]: 二\n");
    // Typed by hand, a `[` alone: auto-pairs would close it.
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    press(&mut ed, "ge");
    ed.on_key(Key::Char('A'));
    for c in "\n見[^甲".chars() {
        ed.on_key(match c {
            '\n' => Key::Enter,
            c => Key::Char(c),
        });
    }
    let panel = ed.completion_panel().expect("`[^甲` still stands open");
    let labels: Vec<&str> = panel.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        ["甲"],
        "乙 does not start with 甲, and neither does 1"
    );
    ed.on_key(Key::Tab);
    assert!(
        ed.current_buffer().text().ends_with("見[^甲]\n"),
        "closed, and not twice"
    );
}

/// #418 二. `](#` offers this file's headings by the anchor a Markdown reader
/// gives them, each with its level beside it.
#[test]
fn a_link_is_finished_with_a_heading_of_this_file() {
    let mut ed = typed("# 卷一 開端\n\n## 第三節：雨\n\n見\n");
    // Typed by hand, a `[` alone: auto-pairs would close it.
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    press(&mut ed, "ge");
    ed.on_key(Key::Char('A'));
    for c in "[那裏](#".chars() {
        ed.on_key(Key::Char(c));
    }
    let panel = ed.completion_panel().expect("the headings are offered");
    let labels: Vec<&str> = panel.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        ["卷一-開端", "第三節雨"],
        "the space becomes a hyphen, the colon is dropped"
    );
    assert_eq!(panel.rows[0].note.as_deref(), Some("#"));
    assert_eq!(
        panel.rows[1].note.as_deref(),
        Some("##"),
        "the file's one top heading is not repeated as a parent"
    );
    ed.on_key(Key::Tab);
    assert!(ed
        .current_buffer()
        .text()
        .ends_with("見[那裏](#卷一-開端)\n"));
}

/// #418 三. `[[` offers the files near this one — the folder it is in and
/// what is under that, **not** the book.
#[test]
fn a_wiki_link_offers_the_files_near_this_one() {
    let dir = tmp().join(format!("yumete-wiki-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一/卷二")).unwrap();
    std::fs::write(dir.join("卷一/一.md"), "# 卷一\n").unwrap();
    std::fs::write(dir.join("卷一/卷二/雨夜.md"), "# 雨夜\n").unwrap();
    std::fs::write(dir.join("卷一/舊稿.md"), "舊\n").unwrap();
    // Warning: One level **above** the file's folder: `[[` must not reach it, or a
    // book's whole tree lands in a panel meant for what is to hand.
    std::fs::write(dir.join("別處.md"), "別\n").unwrap();

    let mut ed = Editor::new();
    // Typed by hand, a `[` alone: auto-pairs would close it.
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.open_file(dir.join("卷一/一.md")).unwrap();
    ed.execute(":syntax markdown").unwrap();
    ed.on_key(Key::Char('G'));
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Char('['));
    ed.on_key(Key::Char('['));

    let panel = ed.completion_panel().expect("a panel");
    let names: Vec<&str> = panel.rows.iter().map(|r| r.label.as_str()).collect();
    assert!(
        names.contains(&"卷二/雨夜"),
        "a page, not a file: {names:?}"
    );
    assert!(names.contains(&"舊稿"), "{names:?}");
    assert!(
        !names.iter().any(|n| n.contains("別處")),
        "not above the folder: {names:?}"
    );
    assert!(
        !names.iter().any(|n| n.contains("一.md")),
        "not this file: {names:?}"
    );
    // The folder beside the name, when there is one worth saying.
    let deep = panel
        .rows
        .iter()
        .find(|r| r.label.starts_with("卷二/"))
        .expect("the deep one");
    assert_eq!(deep.note.as_deref(), Some("卷二/"));

    // **Typing narrows on the name as well as the path**, so 雨 finds
    // 卷二/雨夜.md without anybody typing the folder first.
    ed.on_key(Key::Char('雨'));
    let panel = ed.completion_panel().expect("still a panel");
    assert_eq!(panel.rows.len(), 1, "{panel:?}");
    ed.on_key(Key::Tab);
    assert!(
        ed.current_buffer().text().ends_with("[[卷二/雨夜]]\n")
            || ed.current_buffer().text().ends_with("[[卷二/雨夜]]"),
        "{:?}",
        ed.current_buffer().text()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// `[[雨夜#` offers the headings of the page `[[雨夜` names — the one `gd`
/// opens — in their own words, each once; typing narrows them, Tab writes one
/// and closes the brackets, and `gd` lands on it.
#[test]
fn a_wiki_link_offers_the_headings_of_its_page() {
    let dir = tmp().join(format!("yumete-wiki-heading-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["卷一", "卷二"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(dir.join("卷一/第一章.md"), "# 第一章\n\n她去了\n").unwrap();
    std::fs::write(
        dir.join("卷一/雨夜.md"),
        "# 雨夜\n\n## 雪\n落了。\n\n## 歸途\n走了。\n\n## 雪\n又落。\n\n```\n# 不是標題\n```\n",
    )
    .unwrap();
    std::fs::write(dir.join("卷二/雨夜.md"), "# 雨夜\n\n## 晴\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    // Typed by hand, a `[` alone: auto-pairs would close it.
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.open_file(dir.join("卷一/第一章.md")).unwrap();
    ed.goto_line(3);
    press(&mut ed, "A[[雨夜#");
    let panel = ed.completion_panel().expect("the headings are offered");
    let labels: Vec<&str> = panel.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        ["雨夜", "雪", "歸途"],
        "this volume's 雨夜, the second 雪 once (gd reaches the first), not the fenced line"
    );

    ed.on_key(Key::Char('歸'));
    let panel = ed.completion_panel().expect("still a panel");
    let labels: Vec<&str> = panel.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["歸途"]);
    ed.on_key(Key::Tab);
    assert!(
        ed.current_buffer()
            .text()
            .ends_with("她去了[[雨夜#歸途]]\n"),
        "{:?}",
        ed.current_buffer().text()
    );

    // What Tab writes is what `gd` follows.
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('h'));
    press(&mut ed, "gd");
    assert!(
        ed.current_buffer()
            .path()
            .is_some_and(|p| p.ends_with("卷一/雨夜.md")),
        "{}",
        ed.status()
    );
    let rope = ed.current_buffer().rope();
    assert_eq!(
        rope.char_to_line(ed.sel.head()),
        5,
        "on 歸途: {}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// The page of a `[[page#` is found where `gd` finds it — across the project
/// nearest first, and by a path's tail — and `[[#` is this file. A page no
/// file answers to opens no panel.
#[test]
fn a_wiki_heading_is_looked_for_where_gd_looks() {
    let dir = tmp().join(format!("yumete-wiki-heading-far-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["卷一", "百科/人物"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(
        dir.join("卷一/第一章.md"),
        "# 第一章\n\n## 開頭\n\n她見了\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("百科/人物/安寧.md"),
        "# 安寧\n\n## 生平\n\n## 性情\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.open_file(dir.join("卷一/第一章.md")).unwrap();
    ed.links_index();
    let offered = |ed: &Editor| -> Option<Vec<String>> {
        ed.completion_panel()
            .map(|panel| panel.rows.into_iter().map(|r| r.label).collect())
    };

    ed.goto_line(5);
    press(&mut ed, "A[[安寧#");
    assert_eq!(
        offered(&ed).unwrap(),
        ["安寧", "生平", "性情"],
        "in another folder, by name"
    );
    ed.on_key(Key::Esc);

    press(&mut ed, "o[[人物/安寧#性");
    assert_eq!(
        offered(&ed).unwrap(),
        ["性情"],
        "by a path's tail, narrowed"
    );
    ed.on_key(Key::Esc);

    press(&mut ed, "o[[#");
    assert_eq!(
        offered(&ed).unwrap(),
        ["第一章", "開頭"],
        "no page is this file"
    );
    ed.on_key(Key::Esc);

    press(&mut ed, "o[[無此頁#");
    assert_eq!(offered(&ed), None, "no file, no panel");
    std::fs::remove_dir_all(&dir).ok();
}

/// A wiki name inside a link is not marked — not the page of an aliased
/// `[[ ]]`, not the target of a `[text](url)` — and the same name in prose is.
#[test]
fn a_wiki_name_inside_a_link_is_not_marked() {
    let dir = tmp().join(format!("yumete-wiki-in-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(dir.join(".yumete/wiki.md"), "## 辭典\n一部書。\n").unwrap();
    std::fs::write(
        dir.join("雨夜.md"),
        "他翻開辭典。見[[辭典上卷|宗門]]，[宗門](辭典上卷.md)。\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("雨夜.md")).unwrap();
    ed.reload_project_words();
    assert_eq!(ed.wiki_marks_on_line(0), [(3, 5)], "only the one in prose");
    std::fs::remove_dir_all(&dir).ok();
}

/// #418 三. **A file name may hold a space** — 「卷一 開端.md」 is a name a
/// novelist writes — so a space does not break this trigger the way it breaks
/// a tag or an anchor.
#[test]
fn a_wiki_link_survives_a_space_in_the_name() {
    let dir = tmp().join(format!("yumete-wikispace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("此章.md"), "本\n").unwrap();
    std::fs::write(dir.join("卷一 開端.md"), "# 卷一\n").unwrap();

    let mut ed = Editor::new();
    // Typed by hand, a `[` alone: auto-pairs would close it.
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.open_file(dir.join("此章.md")).unwrap();
    ed.execute(":syntax markdown").unwrap();
    ed.on_key(Key::Char('G'));
    ed.on_key(Key::Char('A'));
    for c in "[[卷一 開".chars() {
        ed.on_key(Key::Char(c));
    }
    let panel = ed.completion_panel().expect("a space is part of the name");
    assert_eq!(panel.rows.len(), 1, "{panel:?}");
    assert_eq!(panel.rows[0].label, "卷一 開端");

    // …while a tag still breaks on one.
    ed.on_key(Key::Esc);
    assert!(ed.completion_panel().is_none());
    std::fs::remove_dir_all(&dir).ok();
}

/// #418 三. Two brackets are wanted, however many are already there.
#[test]
fn a_wiki_link_closes_with_as_many_brackets_as_are_missing() {
    let dir = tmp().join(format!("yumete-wikiclose-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("此章.md"), "本\n").unwrap();
    std::fs::write(dir.join("雨夜.md"), "雨\n").unwrap();

    for already in ["", "]", "]]"] {
        let mut ed = Editor::new();
        // Typed by hand, a `[` alone: auto-pairs would close it.
        ed.set_auto_pairs(crate::editor::AutoPairs::Off);
        ed.open_file(dir.join("此章.md")).unwrap();
        ed.execute(":syntax markdown").unwrap();
        ed.on_key(Key::Char('G'));
        ed.on_key(Key::Char('A'));
        for c in already.chars() {
            ed.on_key(Key::Char(c));
        }
        for _ in 0..already.chars().count() {
            ed.on_key(Key::Left);
        }
        for c in "[[雨".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Tab);
        let text = ed.current_buffer().text();
        assert!(
            text.contains("[[雨夜]]") && !text.contains("]]]"),
            "already {already:?}: {text:?}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// #418 二. Outside Markdown, and inside a grid, Tab is the key it was.
#[test]
fn tab_is_still_a_tab_where_there_is_no_reference() {
    let mut ed = typed("正文\n");
    // Typed by hand, a `[` alone: auto-pairs would close it.
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Text);
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Char('['));
    ed.on_key(Key::Char('^'));
    assert!(
        ed.completion_panel().is_none(),
        "a plain manuscript has no footnotes"
    );
    ed.on_key(Key::Tab);
    // Indentation to the next stop — 正文[^ is six columns — not a reference.
    assert!(
        ed.current_buffer().text().starts_with("正文[^  \n"),
        "{:?}",
        ed.current_buffer().text()
    );
}

/// #418 二. A `[^` quoted in a fence is somebody's example, not a reference.
#[test]
fn a_reference_in_a_fence_is_offered_nothing() {
    let mut ed = typed("# 甲\n\n```\n\n```\n\n正文\n\n[^1]: 一\n");
    ed.on_key(Key::Char('3'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Char('['));
    ed.on_key(Key::Char('^'));
    assert!(ed.completion_panel().is_none(), "inside the fence, nothing");
    ed.on_key(Key::Tab);
    assert!(
        ed.current_buffer().text().contains("[^  "),
        "Tab indents in here: {:?}",
        ed.current_buffer().text()
    );

    // …and the same two keys in the prose below it do open the panel, so the
    // gate is the fence and not the file.
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('7'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Char('['));
    ed.on_key(Key::Char('^'));
    assert!(ed.completion_panel().is_some());
}

/// A note that runs over several lines is a note on every one of them — drawn
/// as one, not in the outline, not in the export (#288).
#[test]
fn a_note_over_several_lines_is_a_note_on_all_of_them() {
    use crate::markdown::{Block, Kind};
    let ed = markdown("正文<!-- 想想\n# 不是一章\n**不粗**\n再想想 -->之後**粗**\n\n# 第一章\n```\n<!-- 代碼\n```\n尾巴");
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
        "the # inside the note is the note's"
    );
    assert_eq!(kinds(2), [Kind::Comment], "and so is the **");
    assert_eq!(ed.block_of(3), Block::Comment { close: Some(4) });
    assert!(
        kinds(3).contains(&Kind::Strong),
        "after the closer the line is itself: {:?}",
        kinds(3)
    );
    assert_eq!(ed.block_of(4), Block::Prose, "closed");
    assert!(
        matches!(ed.block_of(7), Block::Code { .. }),
        "a <!-- in a fence opens nothing"
    );
    assert_eq!(
        ed.block_of(9),
        Block::Prose,
        "…so the line after the fence is prose"
    );
    let chapters: Vec<String> = ed.outline().into_iter().map(|(_, _, t)| t).collect();
    assert_eq!(chapters, ["第一章"], "a # in a note is not a chapter");
}

#[test]
fn a_note_over_several_lines_leaves_the_export() {
    let out = crate::markdown::strip_comments(
        "甲<!-- 一\n二\n三 -->乙\n\n<!--\n整段\n-->\n丙\n```\n<!-- 留着\n```\n",
    );
    // The note's own lines go; the lines it began and ended on keep their break.
    assert_eq!(out, "甲\n乙\n\n丙\n```\n<!-- 留着\n```\n");
}

/// **A note nobody closed does not take the rest of the book with it.** The
/// carry-across is right for a real multi-line note and catastrophic for a
/// `<!--` the writer left open mid-thought: `:export html` would hand over
/// the paragraph above it and stop, while the page on screen still showed the
/// whole chapter. `comment`'s own rule is 「an unclosed one runs to the end of
/// the line」, and the stripper falls back to it.
#[test]
fn a_note_nobody_closed_stops_at_its_own_line() {
    let out = crate::markdown::strip_comments("第一段。\n\n<!-- 待改\n\n第二段。\n第三段。\n");
    assert_eq!(out, "第一段。\n\n\n第二段。\n第三段。\n", "{out:?}");

    // The same for `%%`, and for a note opened on a line that also has writing
    // on it: what stands before the mark is kept, the mark's own line goes.
    let out = crate::markdown::strip_comments("甲%% 待改\n乙\n");
    assert_eq!(out, "甲\n乙\n", "{out:?}");

    // …and a note that *is* closed still takes its own lines with it.
    let out = crate::markdown::strip_comments("甲\n<!-- 一\n二 -->\n乙\n");
    assert_eq!(out, "甲\n乙\n", "{out:?}");
}

/// **兩個挨在一起的反引號不是一對空代碼段。** 是的話，``` ``%%`` ``` 裏的 `%%`
/// 落在代碼段外面、開了一條註釋，而這一支把註釋底下的段落整個從導出的檔裏刪掉
/// ——屏幕上還在，交出去的没了。
#[test]
fn a_code_span_in_double_backticks_is_not_a_note() {
    let out = crate::markdown::strip_comments("甲 ``%%`` 乙\n丙\n丁\n");
    assert_eq!(out, "甲 ``%%`` 乙\n丙\n丁\n", "{out:?}");
    // 反引號裏的 `<!--` 同樣不是註釋。
    let out = crate::markdown::strip_comments("甲 ``<!--`` 乙\n丙\n");
    assert_eq!(out, "甲 ``<!--`` 乙\n丙\n", "{out:?}");
}

/// 作品百科, first part (#287): the wiki's names walk as one word, `:wiki`
/// says what was read, and saving a wiki file reads it again.
#[test]
fn a_wiki_name_is_one_word_and_the_report_says_where_it_came_from() {
    let dir = tmp().join(format!("yumete-wiki-editor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(
        dir.join(".yumete/wiki.md"),
        "# 地理\n<!-- [yumete] 地理.md -->\n",
    )
    .unwrap();
    std::fs::write(dir.join(".yumete/地理.md"), "## 落霞鎮\n小鎮。\n").unwrap();
    std::fs::write(dir.join("第一章.md"), "他走進落霞鎮\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第一章.md")).unwrap();
    ed.reload_project_words();
    let line = "他走進落霞鎮";
    let words: Vec<String> = ed
        .segment_line(0)
        .iter()
        .map(|&(a, b)| line.chars().skip(a).take(b - a).collect())
        .collect();
    assert!(words.iter().any(|w| w == "落霞鎮"), "{words:?}");

    ed.execute(":wiki-where").unwrap();
    let report = ed.current_buffer().text();
    assert!(
        report.contains("地理.md") && report.contains('1'),
        "{report}"
    );

    // A new entry in the included file, saved: in force without a command.
    ed.open_file(dir.join(".yumete/地理.md")).unwrap();
    ed.current_buffer_mut()
        .replace(0..0, "## 雁門關\n關口。\n")
        .unwrap();
    ed.execute(":w").unwrap();
    ed.open_file(dir.join("第一章.md")).unwrap();
    assert!(ed.wiki.by_name.contains_key("雁門關"), "{:?}", ed.status());
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:wiki <詞條名>` 挑一條，挑完釘在眼前，光標一動就鬆開**。
///
/// 一條專門查某個詞條的命令，用模糊匹配，防止打錯字或順序錯了——比如 朱宇浩 打成
/// 了 朱浩宇。
#[test]
fn a_named_entry_opens_a_picker_and_stays_put_until_the_cursor_moves() {
    let dir = tmp().join(format!("yumete-wiki-find-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(
        dir.join(".yumete/wiki.md"),
        "# 設定

## 朱宇浩
宇浩輸入法的作者。

## 洞庭湖
極北的一座山。
",
    )
    .unwrap();
    std::fs::write(
        dir.join("第一章.md"),
        "那年冬天很冷。
",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第一章.md")).unwrap();
    // Warning: 開檔不讀百科（存一個百科檔纔會重讀），測試裏要自己叫一次。
    ed.reload_project_words();

    // ① 名字打反了照樣找得到——這一條就是那個請求本身。
    ed.execute(":wiki 朱浩宇").unwrap();
    assert_eq!(ed.mode(), Mode::Picker, "彈的是一扇面板：{}", ed.status());
    let picker = ed.picker().expect("面板開着");
    assert_eq!(
        picker.chosen().as_ref().map(|i| i.label()),
        Some("朱宇浩"),
        "顛倒的名字挑中了那一條"
    );
    // 行裏是「詞條名 ＋ 正文開頭」，而那一小段只畫不比。
    assert_eq!(
        picker.chosen().as_ref().map(|i| i.blurb().to_string()),
        Some("宇浩輸入法的作者。".to_string())
    );

    // ② `Enter` 關面板、釘住那一條。
    ed.on_key(Key::Enter);
    assert_eq!(ed.mode(), Mode::Normal, "面板關了，鍵回正文");
    assert!(ed.picker().is_none());
    let view = ed.wiki_here().expect("釘住的那一條在眼前");
    assert_eq!(view.name, "朱宇浩");

    // ③ 光標一動就鬆開——眼前這一行裏一個詞條都没有，所以什麼都不剩。
    ed.on_key(Key::Char('l'));
    assert!(ed.wiki_here().is_none(), "光標走了，釘住的那一條跟着走");

    // ④ 百科裏没有的名字，明說——而且**面板留着**：打錯一個字按了 `Enter`，窗不
    // 關、打過的字也還在，不用重開重打。
    ed.execute(":wiki 没有這一條").unwrap();
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.status(),
        say!("picker.nothing-matched"),
        "{}",
        ed.status()
    );
    assert!(ed.picker().is_some(), "篩不出東西，窗不許關");
    assert_eq!(
        ed.picker().map(|p| p.query()),
        Some("没有這一條"),
        "打過的字留着"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// 作品百科, second part (#287): the entry under the cursor, re-levelled; one
/// place at a time; `gd` goes to where it is written.
#[test]
fn a_wiki_entry_floats_until_its_sidebar_page_is_open_and_gd_goes_to_it() {
    use crate::editor::WikiLine;
    let dir = tmp().join(format!("yumete-wiki-panel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(
        dir.join(".yumete/wiki.md"),
        "# 人物\n## 阿寧\n主角。\n### 小時候\n江邊。\n",
    )
    .unwrap();
    std::fs::write(dir.join("第一章.md"), "阿寧回來了\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第一章.md")).unwrap();
    ed.reload_project_words();

    let view = ed.wiki_floating().expect("standing on 阿寧");
    assert_eq!(view.name, "阿寧");
    assert_eq!(view.parts[0].trail, ["人物"]);
    assert_eq!(
        view.parts[0].lines,
        [
            WikiLine::Text("主角。"),
            WikiLine::Heading(2, "小時候"),
            WikiLine::Text("江邊。")
        ],
        "### under ## reads as ## under the entry"
    );

    ed.execute(":sidebar-info").unwrap();
    assert!(ed.wiki_here().is_some());
    assert!(
        ed.wiki_floating().is_none(),
        "the sidebar page has it: it does not float too"
    );

    ed.execute(":sidebar-info").unwrap();
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('d'));
    assert!(ed
        .current_buffer()
        .path()
        .is_some_and(|p| p.ends_with("wiki.md")));
    assert_eq!(ed.cursor_line(), 1, "on the heading");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A long entry costs what the panel draws, not what the entry is.**
/// `wiki_here` runs every frame the cursor stands on a name, and an entry may
/// be a chapter: building the whole of it — and handing the whole of it to a
/// panel that then wraps it all and keeps a dozen rows — measures 10 ms a
/// frame at 5000 lines and 30 ms at 20000.
#[test]
fn a_long_wiki_entry_is_only_read_as_far_as_the_panel_can_draw() {
    let dir = tmp().join(format!("yumete-wiki-long-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    let body: String = (0..5000).map(|i| format!("第{i}句。\n")).collect();
    std::fs::write(
        dir.join(".yumete/wiki.md"),
        format!("# 地理\n## 君山\n{body}"),
    )
    .unwrap();
    std::fs::write(dir.join("第一章.md"), "君山在那裏。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第一章.md")).unwrap();
    ed.reload_project_words();

    let view = ed.wiki_floating().expect("standing on 君山");
    let some = view.body_prose(30);
    assert_eq!(some.lines().count(), 30, "asked for 30 lines of it");
    assert!(
        some.starts_with("第0句。"),
        "from the top: {:?}",
        &some[..12.min(some.len())]
    );
    assert!(!some.contains("第30句。"), "and no further");
    // The whole of it is still there for anything that really wants it — and
    // the cap is a cap, not a floor: a short entry is not padded out to it.
    assert_eq!(
        view.as_prose().lines().count(),
        5001,
        "地理 › 君山 and 5000 lines"
    );
    assert_eq!(view.body_prose(30_000).lines().count(), 5000);
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:wiki` says which names this chapter does not show.**
///
/// A name is marked where the segmenter *cut*, which is the right rule and
/// also means a name can be in the wiki, be right there in the sentence, and
/// never light up — 「有身體」 loses to 這裏有/身體. Silent, that would read as
/// an entry written, nothing happening, and a report saying all was well.
#[test]
fn the_wiki_report_names_what_this_chapter_could_not_mark() {
    let dir = tmp().join(format!("yumete-wiki-missed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    // 「A 計劃」 has a space and a Latin letter, so it can never be one token —
    // the kind of name that cannot be marked whatever the dictionary says.
    std::fs::write(
        dir.join(".yumete/wiki.md"),
        "## A 計劃\n一個怪名字。\n## 落霞鎮\n小鎮。\n",
    )
    .unwrap();
    std::fs::write(dir.join("第一章.md"), "他到落霞鎮。\nA 計劃還在。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第一章.md")).unwrap();
    ed.reload_project_words();
    assert_eq!(ed.wiki_marks_on_line(0), [(2, 5)], "落霞鎮 is marked");
    assert!(ed.wiki_marks_on_line(1).is_empty(), "A 計劃 is not");

    ed.execute(":wiki-where").unwrap();
    let report = ed.current_buffer().text();
    assert!(report.contains("A 計劃：第 2 行"), "{report}");
    assert!(
        !report.contains("落霞鎮"),
        "a name that marks is not a complaint: {report}"
    );

    // Warning: And the report is never about itself: `:wiki` twice in a row must
    // not read the first report back and complain about the line numbers it
    // had just printed. A listing is not a chapter, so the chapter's own
    // section is simply not in it…
    ed.execute(":wiki-where").unwrap();
    let again = ed.current_buffer().text();
    assert!(
        !again.contains("A 計劃"),
        "the report read itself back: {again}"
    );
    // …and it is there again the moment there is a chapter to be about.
    ed.open_file(dir.join("第一章.md")).unwrap();
    ed.execute(":wiki-where").unwrap();
    assert_eq!(ed.current_buffer().text(), report);
    std::fs::remove_dir_all(&dir).ok();
}

/// 作品百科, third part (#287): the names are marked where the segmenter cut
/// them, in three modes, and never inside a fence.
#[test]
fn a_wiki_name_is_marked_where_the_segmenter_cut_it() {
    let dir = tmp().join(format!("yumete-wiki-mark-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(
        dir.join(".yumete/wiki.md"),
        "## 落霞鎮\n小鎮。\n## 墨\n一個字。\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("第一章.md"),
        "他到落霞鎮，墨還在。\n```\n落霞鎮\n```\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第一章.md")).unwrap();
    ed.reload_project_words();

    assert_eq!(
        ed.wiki_marks_on_line(0),
        [(2, 5)],
        "落霞鎮, and 墨 is one character"
    );
    assert!(
        ed.wiki_marks_on_line(2).is_empty(),
        "a name quoted in a fence is code"
    );

    ed.execute(":wiki-mark off").unwrap();
    assert!(!ed.wiki_marks_visible());
    assert!(ed.wiki_marks_on_line(0).is_empty());
    ed.execute(":wiki-mark color").unwrap();
    assert_eq!(ed.wiki_mark(), crate::wiki::Mark::Color);
    assert_eq!(ed.wiki_marks_on_line(0), [(2, 5)]);
    ed.execute(":wiki-mark line").unwrap();
    assert_eq!(ed.wiki_mark(), crate::wiki::Mark::Line);
    std::fs::remove_dir_all(&dir).ok();
}

/// **站在一格表格裏的腳注上，浮窗照樣要出來**。
///
/// 兩條規矩夾出來的一個洞：`detail()` 在表格行裏若無條件先給**行**，而行在散文頁
/// 上又不主動打開（#495）——站在 `[^1]` 上就什麽都没有，狀態欄卻還寫着「腳註」。
/// 光標**壓着**的那一個比它待的那一行精確，所以註先。
#[test]
fn a_footnote_inside_a_table_cell_still_answers() {
    let mut ed = typed(
        "| 號 | 說明 |\n| --- | --- |\n| 37 | 摺得起來 [^37] |\n\n那年很冷[^37]。\n\n[^37]: 二十章只是牆。\n",
    );

    // 第 3 行（1 起算）那一格裏的 `[^37]` 上。
    let rope = ed.current_buffer().rope();
    let line = rope.line_to_char(2);
    // Warning: `find` 給的是**字節**偏移，而光標數的是字符——前面有漢字，兩者不等。
    let text3 = rope.line(2).to_string();
    let bytes = text3.find("[^37]").expect("那一格裏有這個記號");
    let at = line + text3[..bytes].chars().count();
    ed.set_cursor(at);

    let panel = ed.detail().expect("站在註上就該答得出來");
    assert!(
        panel.title.contains("37"),
        "答的是那條註，不是那一行：{}",
        panel.title
    );
    assert!(
        !ed.detail_shows_a_row(),
        "Warning: 這兩句要同一個次序——不然註贏了卻仍被當成「這是一行」，照樣被擋住"
    );
    assert!(ed.detail_visible(), "而且是自己浮出來的，不用按 t i");

    // 同一行上不壓着記號的地方，照舊是那一行的事（#283 不變）。
    // Warning: **兩句都要說死。** 別寫 `detail_shows_a_row() || detail()
    // .is_none()`——第二個析取項是「什麽面板都没有」，`detail()` 在這一行上全面回
    // `None` 的回歸照樣過（同「文本不含 nowhere」是一族）。說死了看得清楚：散文頁
    // 上的行**不主動打開**（#495），所以這裏没有面板，要按 `空格 t i` 纔有——而那
    // 時候給的確實是「這一行」。
    ed.set_cursor(line + 2);
    assert!(!ed.detail_visible(), "散文頁上的行不自己浮出來");
    press(&mut ed, " ti");
    let panel = ed.detail().expect("按過 空格 t i 就有了");
    assert!(
        ed.detail_shows_a_row(),
        "而且是那一行，不是那條註：{}",
        panel.title
    );
}

/// **A 雙行夾注 on the page**: under 所見即所得 its markup comes off both
/// the horizontal page and the vertical one and comes back under the cursor;
/// its words are the note's own run, in every `:render` that draws markup;
/// and the HTML spelling is a note in a file that is not Markdown, where the
/// brackets are brackets.
#[test]
fn a_note_in_the_line_hides_its_markup_and_shows_it_under_the_cursor() {
    use crate::markdown::Kind;
    let mut ed = typed("學而[時者]{.jiazhu}不亦\n習之<small class=\"jiazhu\">誦習</small>乎\n末\n");
    ed.execute(":render full").unwrap();
    ed.goto_line(3);
    let notes = |ed: &Editor, line: usize| -> Vec<(usize, usize)> {
        ed.markup_line(line)
            .iter()
            .filter(|s| s.kind == Kind::Jiazhu)
            .map(|s| (s.start, s.end))
            .collect()
    };
    assert_eq!(ed.hidden_on_line(0), vec![(2, 3), (5, 15)]);
    assert_eq!(ed.markup_hidden_on_line(0), vec![(2, 3), (5, 15)]);
    assert_eq!(ed.hidden_on_line(1), vec![(2, 24), (26, 34)]);
    assert_eq!(ed.markup_hidden_on_line(1), vec![(2, 24), (26, 34)]);
    assert_eq!(notes(&ed, 0), vec![(3, 5)]);
    assert_eq!(notes(&ed, 1), vec![(24, 26)]);

    // The cursor in the note: its markup is on the page, the other's is not.
    ed.goto_line(1);
    for _ in 0..3 {
        ed.on_key(Key::Char('l'));
    }
    assert_eq!(ed.hidden_on_line(0), Vec::new());
    assert_eq!(ed.markup_hidden_on_line(0), Vec::new());
    assert_eq!(ed.hidden_on_line(1), vec![(2, 24), (26, 34)]);

    // Markup drawn and not hidden: the words are still the note's.
    ed.goto_line(3);
    ed.execute(":render basic").unwrap();
    assert_eq!(ed.hidden_on_line(1), Vec::new());
    assert_eq!(notes(&ed, 1), vec![(24, 26)]);

    // A plain file: the HTML spelling is read, the brackets are text.
    ed.execute(":render full").unwrap();
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Text);
    assert_eq!(notes(&ed, 0), Vec::new());
    assert_eq!(ed.hidden_on_line(0), Vec::new());
    assert_eq!(notes(&ed, 1), vec![(24, 26)]);
    assert_eq!(ed.hidden_on_line(1), vec![(2, 24), (26, 34)]);
    assert_eq!(ed.markup_hidden_on_line(1), vec![(2, 24), (26, 34)]);
}

/// **`[^1]` 在 render full 下畫成 `⁽¹⁾`**：源碼形態不好看，像源代碼。
///
/// 量過纔選的字形：霞鶩文楷等寬裏一格 7.50px，`⁽ ⁾` 與上標數字各 7.50，所以整個
/// 註號正好三格；`⁅ ⁆` 是 9.03（不成格），`〔〕［］` 是兩格——都會把整行推歪。
#[test]
fn a_footnote_mark_is_set_the_way_print_sets_one() {
    let mut ed = typed("冷[^1]，書[^12]。\n[^1]: 註。\n名[^note]。\n");
    ed.execute(":render full").unwrap();
    ed.goto_line(3); // 光標不在前兩行的任何一個註號上

    let drawn = |ed: &Editor, line: usize| -> Vec<(usize, String)> { ed.drawn_on_line(line) };
    assert_eq!(
        drawn(&ed, 0),
        vec![(1, "⁽¹⁾".to_string()), (7, "⁽¹²⁾".to_string())],
        "一行上兩個，各畫在自己那一段的頭上"
    );
    assert!(!ed.hidden_on_line(0).is_empty(), "源碼那幾個字符下了頁面");
    // 註文那一行連 `:` 一起換掉，剩下的空格把它和正文隔開。
    assert_eq!(drawn(&ed, 1), vec![(0, "⁽¹⁾".to_string())]);

    // Warning: 上標字母 Unicode 不齊，畫不出來的原樣留着。
    assert_eq!(drawn(&ed, 2), Vec::new(), "[^note] 不換");
    assert_eq!(ed.hidden_on_line(2), Vec::new(), "也不藏");

    // 光標壓上去，源碼回來——和 `**粗**` 一樣。
    ed.goto_line(1);
    ed.on_key(Key::Char('l')); // 「冷」之後就是那個 `[`
    assert_eq!(
        drawn(&ed, 0),
        vec![(7, "⁽¹²⁾".to_string())],
        "只露出光標那一個"
    );
}

/// **The sidebar's 百科 page turns with the four keys from the text**: it
/// keeps its own scroll (`wiki_scroll`), and the keys move that one.
#[test]
fn the_four_keys_page_the_sidebars_wiki_from_the_text() {
    let dir = tmp().join(format!("yumete-wiki-sidebar-paging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    let entry: String = (1..=40).map(|i| format!("第{i}行。\n")).collect();
    std::fs::write(dir.join(".yumete/wiki.md"), format!("## 辭典\n{entry}")).unwrap();
    std::fs::write(dir.join("雨夜.md"), "他翻開辭典。\n".repeat(100)).unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("雨夜.md")).unwrap();
    ed.reload_project_words();
    ed.set_page(20, 80);
    ed.execute(":sidebar-info").unwrap();
    press(&mut ed, "gg3l");
    ed.status.clear();
    assert_eq!(ed.info_now(), Some(crate::sidebar::Info::Wiki));
    assert!(ed.info_in_the_sidebar().is_some());

    ed.note_sidebar_room(Some(30));
    assert_eq!(
        info_row(&ed),
        Some(say!("info.page-it", "C-d/C-u PgDn/PgUp"))
    );
    ed.on_key(Key::PageDown);
    assert_eq!(ed.wiki_scroll_now().0, 8, "the entry turned");
    assert_eq!(ed.cursor_line(), 0, "and the text did not");
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.wiki_scroll_now().0, 4);

    std::fs::remove_dir_all(&dir).ok();
}

/// **`[@` and Typst's `@` finish from the bibliography beside the file**:
/// BibTeX keys with their titles, the hayagriva file a Typst document names,
/// and the labels it sets.
#[test]
fn citations_complete_from_the_bibliography_and_the_labels() {
    let dir = tmp().join(format!("yumete-cite-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("refs.bib"), "@book{knuth84,\n  title = {Literate Programming},\n}\n@article{lamport94, title={LaTeX}}\n").unwrap();
    std::fs::write(
        dir.join("works.yml"),
        "harry:\n  type: Book\n  title: Phoenix\n",
    )
    .unwrap();
    let md = dir.join("chapter.md");
    std::fs::write(&md, "Text\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&md).unwrap();
    ed.goto_line(1);
    press(&mut ed, "A as shown [@kn");
    let offer = ed.reference_offer().expect("a citation is open");
    assert_eq!(offer.refers, crate::editor::complete::Refers::Cite);
    assert_eq!(offer.choices.len(), 1);
    assert_eq!(
        offer.choices[0].note.as_deref(),
        Some("Literate Programming")
    );
    ed.on_key(Key::Tab);
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "Text as shown [@knuth84]\n",
        "one closing bracket, not two"
    );

    let typ = dir.join("paper.typ");
    std::fs::write(&typ, "= Intro <intro>\n#bibliography(\"works.yml\")\n").unwrap();
    ed.open_file(&typ).unwrap();
    ed.goto_line(1);
    press(&mut ed, "A see @");
    let offer = ed.reference_offer().expect("a reference is open");
    assert_eq!(offer.refers, crate::editor::complete::Refers::Label);
    let keys: Vec<&str> = offer.choices.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(
        keys,
        vec!["intro", "harry", "knuth84", "lamport94"],
        "labels first, then the named file, then the .bib beside it"
    );
    ed.on_key(Key::Esc);
    press(&mut ed, "A mail a@b");
    assert!(
        ed.reference_offer().is_none(),
        "an address is not a reference"
    );
    ed.on_key(Key::Esc);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 雙鏈: `[[name]]` is found across the project nearest first, the links
/// panel lists what links here and what this links to, `v` turns it into the
/// fan of neighbours, `gr` offers the backlinks, and `[[` completes from the
/// whole project.
#[test]
fn links_are_found_across_the_project_and_the_panel_lists_them_both_ways() {
    use crate::sidebar::{Side, View};
    let dir = tmp().join(format!("yumete-links-editor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in [".yumete", "卷一", "卷二", "百科/人物"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(
        dir.join("卷一/第一章.md"),
        "# 第一章\n\n她去了[[雨夜]]，見[[安寧]]。安寧笑了。\n",
    )
    .unwrap();
    std::fs::write(dir.join("卷一/雨夜.md"), "一\n").unwrap();
    std::fs::write(dir.join("卷二/第四章.md"), "再到[[雨夜]]，再見[[安寧]]。\n").unwrap();
    std::fs::write(dir.join("卷二/雨夜.md"), "二\n").unwrap();
    std::fs::write(dir.join("百科/人物/安寧.md"), "主角，見[[第一章]]。\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/第一章.md")).unwrap();

    // `gd` on `[[雨夜]]`: the one in this volume, not 卷二's.
    ed.goto_line(3);
    let col = "她去了[[雨".chars().count();
    for _ in 0..col {
        ed.on_key(Key::Char('l'));
    }
    press(&mut ed, "gd");
    assert!(
        ed.current_buffer()
            .path()
            .is_some_and(|p| p.ends_with("卷一/雨夜.md")),
        "{:?} {}",
        ed.current_buffer().path(),
        ed.status()
    );

    // The panel, in the list look: 雨夜 is linked from 第一章 only.
    ed.execute(":links").unwrap();
    assert_eq!(ed.showing(View::Links), Some(Side::Left));
    for _ in 0..200 {
        ed.collect_links_index();
    }
    let rows = ed.panel(Side::Left).unwrap().rows().to_vec();
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert!(names[0].contains(&say!("links.in")), "{names:?}");
    assert_eq!(rows[0].aside.as_deref(), Some("1"), "{names:?}");
    assert!(names[1].contains("卷一/第一章:3"), "{names:?}");
    assert!(
        !rows[1].marks.is_empty(),
        "the brackets are marked: {:?}",
        rows[1]
    );
    let mentions = rows
        .iter()
        .find(|r| r.name.contains(&say!("links.mentions")))
        .expect("a mentions header");
    assert!(!mentions.expanded, "mentions start folded");

    // `v`: the fan. 第一章 above the centre as an in-link.
    ed.on_key(Key::Char('v'));
    let rows = ed.panel(Side::Left).unwrap().rows().to_vec();
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert!(
        names
            .iter()
            .any(|n| n.contains("卷一/第一章") && n.contains('←')),
        "{names:?}"
    );
    assert!(
        names.iter().any(|n| n.starts_with("▣ 卷一/雨夜")),
        "{names:?}"
    );
    ed.on_key(Key::Char('v'));

    // Back in 第一章: `gr` away from a link offers what links to this file.
    ed.on_key(Key::Char('q'));
    ed.open_file(dir.join("卷一/第一章.md")).unwrap();
    ed.goto_line(1);
    press(&mut ed, "gr");
    assert_eq!(ed.picker().map(|p| p.total()), Some(1), "{}", ed.status());
    ed.on_key(Key::Esc);

    // `[[` completes from the whole project, this folder first; a name two
    // files share is spelt with its path.
    ed.goto_line(3);
    press(&mut ed, "A[[");
    let offer = ed.reference_offer().expect("a link is open");
    // (Auto-pairs already closed the brackets, so the texts carry none.)
    let texts: Vec<&str> = offer
        .choices
        .iter()
        .map(|c| c.text.trim_end_matches(']'))
        .collect();
    assert_eq!(texts[0], "卷一/雨夜", "{texts:?}");
    assert!(texts.contains(&"安寧"), "{texts:?}");
    assert!(texts.contains(&"卷二/雨夜"), "{texts:?}");
    ed.on_key(Key::Esc);

    // The mentions, once unfolded: 「安寧笑了」 in 第一章 names 安寧 without brackets.
    ed.open_file(dir.join("百科/人物/安寧.md")).unwrap();
    ed.execute(":links list").unwrap();
    let side = ed.showing(View::Links).unwrap();
    let at = ed
        .panel(side)
        .unwrap()
        .rows()
        .iter()
        .position(|r| r.name.contains(&say!("links.mentions")))
        .unwrap();
    for _ in 0..at {
        ed.on_key(Key::Char('j'));
    }
    ed.on_key(Key::Char('l'));
    let rows = ed.panel(side).unwrap().rows().to_vec();
    let mention = rows
        .iter()
        .find(|r| r.name.contains("卷一/第一章:3") && r.name.contains("安寧笑了"));
    assert!(
        mention.is_some(),
        "{:?}",
        rows.iter().map(|r| &r.name).collect::<Vec<_>>()
    );

    // The graph page.
    ed.execute(":links-export").unwrap();
    let page = std::fs::read_to_string(dir.join(".yumete/graph.html")).unwrap();
    assert!(page.contains("\"name\":\"卷一/第一章\""));
    assert!(ed
        .take_open_request()
        .is_some_and(|p| p.ends_with("graph.html")));
    std::fs::remove_dir_all(&dir).ok();
}

/// **The `g` group's jumps and links**: `gz` by first letters, `gZ` by
/// pinyin, `gx` a web address to the browser (vim's), `gf` a file link or an
/// address (helix's), and `gL` whichever of them the link is.
#[test]
fn the_g_jumps_and_the_link_keys() {
    let mut ed = typed("那年冬天。\n");
    press(&mut ed, "gz");
    assert_eq!(ed.take_owed_seek(), Some(false), "gz: by letters");
    press(&mut ed, "gZ");
    assert_eq!(ed.take_owed_seek(), Some(true), "gZ: by pinyin");

    // A bare address, in any file: `gx`, `gf` and `gL` all send it out.
    for keys in ["gx", "gf", "gL"] {
        let mut ed = typed("see https://shurufa.app/, then.\n");
        ed.goto_line(1);
        press(&mut ed, "wl");
        press(&mut ed, keys);
        assert_eq!(
            ed.take_open_request().as_deref(),
            Some("https://shurufa.app/"),
            "{keys}"
        );
    }
    // A link to a heading is not a web address: `gx` says so and stays.
    let mut ed = typed("# 雪\n\n[去](#雪)\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Markdown);
    ed.goto_line(3);
    press(&mut ed, "l");
    press(&mut ed, "gx");
    assert_eq!(ed.cursor_line(), 2);
    assert_eq!(ed.status(), say!("link.not-a-web-address"));
    // …and `gL` follows it, as `gd` does.
    press(&mut ed, "gL");
    assert_eq!(ed.cursor_line(), 0, "{}", ed.status());
}

/// A bare URL keeps the brackets it opened, and drops a `)` the text
/// around it closed.
#[test]
fn a_bare_url_keeps_its_own_brackets() {
    for (line, want) in [
        (
            "see https://en.wikipedia.org/wiki/Rust_(language) now\n",
            "https://en.wikipedia.org/wiki/Rust_(language)",
        ),
        ("(see https://example.com/a)\n", "https://example.com/a"),
        (
            "(https://en.wikipedia.org/wiki/Rust_(language)).\n",
            "https://en.wikipedia.org/wiki/Rust_(language)",
        ),
    ] {
        let mut ed = typed(line);
        let at = line.find("https").unwrap() + 10;
        ed.set_cursor(line[..at].chars().count());
        assert_eq!(ed.url_under_cursor().as_deref(), Some(want), "{line:?}");
    }
}

/// **What the bare Markdown form would misread goes in angle brackets**,
/// with `<`, `>` and `\` escaped there; Typst escapes its string's own two.
#[test]
fn a_picture_reference_escapes_what_its_markup_would_read() {
    use super::shell::picture_reference as reference;
    use crate::syntax::Syntax;
    assert_eq!(reference(Syntax::Markdown, "a(1).png"), "![](<a(1).png>)");
    assert_eq!(
        reference(Syntax::Markdown, "a<b>.png"),
        "![](<a\\<b\\>.png>)"
    );
    assert_eq!(reference(Syntax::Markdown, "图/甲.png"), "![](图/甲.png)");
    assert_eq!(
        reference(Syntax::Typst, "a \"b\".png"),
        "#image(\"a \\\"b\\\".png\")"
    );
    assert_eq!(
        reference(Syntax::Code(crate::code::Language::Python), "a b.png"),
        "a b.png"
    );
}
