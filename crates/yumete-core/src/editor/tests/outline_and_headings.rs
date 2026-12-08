//! The outline and headings: chapters found in a book, sections moved and
//! sorted, heading levels and numbering.

use super::*;

#[test]
fn a_main_file_that_imports_its_chapters_is_a_table_of_contents() {
    let dir = tmp().join(format!("yumete-imp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ch01.typ"), "= 初雪\n那年冬天。\n").unwrap();
    std::fs::write(
        dir.join("book.typ"),
        "#import \"lib.typ\": chapter\n\n#include \"ch01.typ\"\n#include \"ch02.typ\"\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", dir.join("book.typ").display()))
        .unwrap();
    // The outline is what the file pulls in.
    let names: Vec<String> = ed.outline().into_iter().map(|(_, _, n)| n).collect();
    // `#import` borrows a template; it does not add a chapter.
    assert_eq!(names, ["ch01.typ", "ch02.typ"]);

    // …and `gf` opens one, resolved beside the file that names it rather
    // than beside wherever the editor was started.
    ed.execute(":3").unwrap();
    press(&mut ed, "gf");
    assert_eq!(ed.current_buffer().display_name(), "ch01.typ");
    assert_eq!(ed.current_buffer().text(), "= 初雪\n那年冬天。\n");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_outline_is_the_hashes_a_writer_already_types() {
    let mut ed = typed("# 第一章\n那年冬天。\n## 一\n雪下得早。\n## 二\n### 附記\n");
    let headings = ed.outline();
    assert_eq!(headings.len(), 4);
    assert_eq!(headings[0], (0, 1, "第一章".to_string()));
    assert_eq!(headings[2], (4, 2, "二".to_string()));

    // `:sidebar-outline-level 2` opens the outline down to level 2: 附記 is
    // left out.
    ed.execute(":sidebar-outline-level 2").unwrap();
    let rows = ed
        .panel(crate::sidebar::Side::Left)
        .unwrap()
        .rows()
        .to_vec();
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(
        !rows.last().unwrap().is_dir,
        "二 has nothing under it at this depth"
    );
    assert_eq!(
        ed.status(),
        say!("outline.open", say!("outline.down-to", 2), 3)
    );
    // `0` closes it, and the bare command only reports.
    ed.execute(":sidebar-outline-level 0").unwrap();
    assert!(ed.panel(crate::sidebar::Side::Left).is_none());
    ed.execute(":sidebar-outline-level").unwrap();
    assert!(
        ed.panel(crate::sidebar::Side::Left).is_none(),
        "bare opens nothing"
    );
    assert_eq!(
        ed.status(),
        say!("outline.closed", say!("outline.down-to", 2), 3)
    );
    // The panel's own switch keeps the depth it was given.
    ed.execute(":sidebar-outline").unwrap();
    assert_eq!(
        ed.panel(crate::sidebar::Side::Left).unwrap().rows().len(),
        3
    );
    // **`:outline` is the switch**, under each of its spellings: each one
    // flips the outline sidebar, the same as `:sidebar-outline`.
    for word in [":outline", ":out", ":ou"] {
        ed.execute(word).unwrap();
        assert!(
            ed.showing(crate::sidebar::View::Outline).is_none(),
            "{word} closes it"
        );
        ed.execute(word).unwrap();
        assert!(
            ed.showing(crate::sidebar::View::Outline).is_some(),
            "{word} opens it"
        );
    }
    // A number is the level command's, not the switch's.
    assert!(ed.execute(":outline 2").is_err());
}

#[test]
fn a_novel_with_no_markup_still_has_chapters() {
    // 資治通鑑 is a `.txt` with 700 chapters in it and not one `#`. This is
    // exactly the file where 「go to chapter 412」 is worth a key, so the
    // outline must not be empty.
    let dir = tmp().join(format!("yumete-toc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let novel = dir.join("novel.txt");
    // Three lines of writing under each: a heading with nothing under it
    // is a 目錄 line, and this file is not a 目錄.
    std::fs::write(
        &novel,
        "楔子\n那年冬天。\n雪下得早。\n山路斷了。\n\
         第一卷\n他抬頭看了看那片天。\n雪還在下。\n山路已經看不見了。\n\
         第一章　風雪\n風從北面來。\n院子裏那棵老槐樹壓斷了一根枝。\n他站了很久。\n\
         第二章\n第二天雪停了。\n路上没有人。\n他一個人走。\n\
         第三章魚是一句話的開頭，不是標題。\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&novel).unwrap();
    let headings = ed.outline();
    let titles: Vec<&str> = headings.iter().map(|(_, _, t)| t.as_str()).collect();
    assert_eq!(titles, ["楔子", "第一卷", "第一章　風雪", "第二章"]);
    assert_eq!(headings[1].1, 1, "a 卷 holds 章, so it sits above them");
    assert_eq!(headings[2].1, 2);

    // **資治通鑑 writes all 294 of its 卷 as 卷002** — the unit first and no
    // 第 at all, which is the book this is for — read as 第…卷 only, twelve
    // chapters would be found in it. 史記 writes 卷一　五帝本紀第一.
    let history = dir.join("history.txt");
    std::fs::write(
        &history,
        "卷002\n漢紀一。\n威烈王二十三年。\n初命晉大夫。\n\
         卷003　夏本紀第二\n周紀二。\n臣光曰。\n夫禮，辨貴賤。\n\
         話說天下大勢，分久必合。\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&history).unwrap();
    let titles: Vec<String> = ed.outline().into_iter().map(|(_, _, t)| t).collect();
    assert_eq!(
        titles,
        ["卷002", "卷003　夏本紀第二"],
        "話說 is prose, not a 話"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_line_of_a_table_of_contents_is_not_the_first_chapter() {
    // 紅樓夢's 目錄 ends 「第百二十回　甄士隱詳說太虛情」, and then the 校閱
    // 參考 notes begin. Three lines of writing under it, and it must not be
    // read as a chapter — being early in the file, it would sit above 第一回
    // (#390).
    let dir = tmp().join(format!("yumete-toc-listing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let novel = dir.join("novel.txt");
    std::fs::write(
        &novel,
        "第一回　甄士隱夢幻識通靈

第二回　賈夫人仙逝揚州城

第三回　金陵城起復賈雨村

         校閱參考
蒙古王府本石頭記。
脂硯齋重評石頭記。
列藏本石頭記。
         第一回　甄士隱夢幻識通靈
那年冬天。
雪下得早。
山路斷了。
         第二回　賈夫人仙逝揚州城
第二天雪停了。
路上没有人。
他一個人走。
",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&novel).unwrap();
    let rows: Vec<(usize, String)> = ed.outline().into_iter().map(|(l, _, t)| (l, t)).collect();
    assert_eq!(
        rows,
        [
            (10, "第一回　甄士隱夢幻識通靈".to_string()),
            (14, "第二回　賈夫人仙逝揚州城".to_string()),
        ],
        "the listing is a run of three, and the chapters stand alone"
    );

    // Warning: **Two in a row is not a run.** 資治通鑑 ends every 卷 with
    // 「卷二 ◄ 資治通鑑」 and opens the next with 「第三卷 ► 卷四」, back to
    // back — the first try at #390 called that a listing and cut a 294-卷
    // book down to one row.
    let history = dir.join("history.txt");
    std::fs::write(
        &history,
        "第一卷　周紀一 ► 卷二
威烈王二十三年。
初命晉大夫。
臣光曰。
         卷一 ◄ 資治通鑑

第二卷 ► 卷三
安王元年。
魏文侯薨。
子擊立。
         卷二 ◄ 資治通鑑

第三卷 ► 卷四
烈王元年。
齊田和卒。
子桓公午立。
",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&history).unwrap();
    let titles: Vec<String> = ed.outline().into_iter().map(|(_, _, t)| t).collect();
    assert_eq!(titles, ["第一卷　周紀一", "第二卷", "第三卷"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_chapter_wearing_a_navigation_bar_is_still_a_chapter() {
    // 三國演義's 120 回 are all written 「◀上一回 第二回　… 下一回▶」 — the
    // export kept the arrows the web page walked on, and the outline of a
    // 120-chapter book was one row long (#402).
    let dir = tmp().join(format!("yumete-toc-nav-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let novel = dir.join("novel.txt");
    std::fs::write(
        &novel,
        "全書始 第一回　宴桃園豪傑三結義 下一回▶
話說天下大勢。
分久必合。
合久必分。
         ◀上一回 下一回▶
         ◀上一回 第二回　張翼德怒鞭督郵 下一回▶
且說那日。
雪未曾停。
馬也乏了。
         ◀上一回 第三回　議溫明董卓叱丁原 全書終
董卓入京。
百官失色。
天下自此亂。
",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&novel).unwrap();
    let titles: Vec<String> = ed.outline().into_iter().map(|(_, _, t)| t).collect();
    assert_eq!(
        titles,
        [
            "第一回　宴桃園豪傑三結義",
            "第二回　張翼德怒鞭督郵",
            "第三回　議溫明董卓叱丁原"
        ],
        "the arrows are the frame, not the title"
    );
    // The bar with nothing in it is the foot of a chapter, not a chapter.
    assert_eq!(super::without_navigation("◀上一回 下一回▶"), "");
    // A line that never wore one comes back whole.
    assert_eq!(
        super::without_navigation("第一回　宴桃園"),
        "第一回　宴桃園"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_book_that_only_numbers_its_chapters_is_counted() {
    // 天龍八部 writes all fifty of its chapters 「一 青衫磊落險峰行」: no 第,
    // no 章, nothing but the count. Its outline was one row — 「后记」 (#402).
    let dir = tmp().join(format!("yumete-toc-count-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let novel = dir.join("novel.txt");
    let mut text = String::from(
        "釋名
一九九四年一月
書名：天龍八部
作者：金庸
",
    );
    // A 目錄 counts 1, 2, 3 too, and must not take the run.
    for n in ["一 青衫磊落險峰行", "二 玉璧月華明", "三 馬疾香幽"] {
        text.push_str(n);
        text.push('\n');
    }
    for (n, title) in [
        ("一", "青衫磊落險峰行"),
        ("二", "玉璧月華明"),
        ("三", "馬疾香幽"),
        ("四", "崖高人遠"),
        ("五", "微步縠紋生"),
        ("六", "誰家子弟誰家院"),
    ] {
        text.push_str(&format!(
            "{n} {title}\n他抬頭。\n雪還在下。\n山路看不見了。\n"
        ));
    }
    text.push_str(
        "后记
這部書寫了四年。
改了三遍。
就這樣罷。
",
    );
    std::fs::write(&novel, &text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&novel).unwrap();
    let titles: Vec<String> = ed.outline().into_iter().map(|(_, _, t)| t).collect();
    assert_eq!(
        titles,
        [
            "一 青衫磊落險峰行",
            "二 玉璧月華明",
            "三 馬疾香幽",
            "四 崖高人遠",
            "五 微步縠紋生",
            "六 誰家子弟誰家院",
            "后记",
        ],
        "the 目錄 has no writing under it and 一九九四年一月 is a date"
    );

    // **Five is not a book.** Four numbered lines with writing under them are
    // a numbered list, and the outline says nothing rather than guess.
    let short = dir.join("short.txt");
    std::fs::write(
        &short,
        "一 買米
先去糧店。
再去菜場。
然後回家。
         二 掃地
先掃客廳。
再掃廚房。
最後拖一遍。
         三 洗衣
白的一堆。
黑的一堆。
分開洗。
         四 做飯
淘米。
切菜。
下鍋。
",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&short).unwrap();
    assert!(ed.outline().is_empty(), "{:?}", ed.outline());

    // …and a book that writes 章 has said how it marks a chapter, so a bare
    // 「三 忽然」 in its prose is not a second opinion.
    let both = dir.join("both.txt");
    std::fs::write(
        &both,
        "第一章　風雪
風從北面來。
院子裏那棵老槐樹斷了一枝。
他站了很久。
         一 忽然
那天他想起一件事。
很久以前的事。
他没有說出來。
         二 後來
後來雪停了。
路上没有人。
他一個人走。
",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&both).unwrap();
    let titles: Vec<String> = ed.outline().into_iter().map(|(_, _, t)| t).collect();
    assert_eq!(titles, ["第一章　風雪"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_chapters_a_book_includes_are_read_out_of_the_files_themselves() {
    let dir = tmp().join(format!("yumete-inc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ch01.txt"), "== 舊硯臺\n那年冬天。\n").unwrap();
    std::fs::write(dir.join("ch02.txt"), "== 山中曲\n又一年。\n").unwrap();
    // A chapter with no heading of its own has only its file name.
    std::fs::write(dir.join("ch03.txt"), "雪一直下到開春。\n").unwrap();
    std::fs::write(
        dir.join("book.typ"),
        "#import \"template.typ\": ruby\n= 洞庭湖\n#include \"ch01.txt\"\n\
         #include \"ch02.txt\"\n#include \"ch03.txt\"\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.open_file(dir.join("book.typ")).unwrap();
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);

    // Nothing was compiled: the titles are written in the files, in plain
    // `= 標題`, and reading them is enough.
    let rows = ed
        .panel(crate::sidebar::Side::Left)
        .unwrap()
        .rows()
        .to_vec();
    assert_eq!(
        rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        vec!["洞庭湖", "  舊硯臺", "  山中曲", "  ch03.txt"],
        "chapter names, indented by their own level; `#import` is not one"
    );
    // Each one knows the file and the line it is written on.
    assert_eq!(rows[0].path, PathBuf::new());
    assert_eq!(rows[1].path, dir.join("ch01.txt"));
    assert_eq!(rows[1].depth, 0);

    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.current_buffer().path(),
        Some(dir.join("ch01.txt").as_path())
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **The outline is rebuilt back in Normal mode**: a heading typed in
/// Insert mode joins the folds once Insert mode is left.
#[test]
fn the_outline_waits_for_normal_mode() {
    let mut ed = typed("# 一\n\n那年冬天\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Markdown);
    let headings = |ed: &Editor| {
        ed.fold_view()
            .spans
            .iter()
            .filter(|s| matches!(s.of, super::folds::FoldOf::Heading(_)))
            .count()
    };
    assert_eq!(headings(&ed), 1);
    press(&mut ed, "Go");
    press(&mut ed, "# 二");
    assert_eq!(headings(&ed), 1, "not while typing");
    ed.on_key(Key::Esc);
    assert_eq!(headings(&ed), 2, "back in Normal mode");
}

/// **`第一章` ＋ 一行 `====` 也是一章**（setext 標題）。
///
/// CommonMark 認它，`outline` 也認，不只找行首的 `#`——否則用下劃線寫章名的稿子，
/// 大綱是空的，`空格 o` 和 `:toc` 一章都跳不到。
#[test]
fn a_chapter_underlined_with_equals_is_a_heading_too() {
    let ed = typed("第一章\n====\n\n一段。\n\n小節\n----\n\n# 井號標題\n");
    assert_eq!(
        ed.outline(),
        vec![
            (0, 1, "第一章".to_string()),
            (5, 2, "小節".to_string()),
            (8, 1, "井號標題".to_string()),
        ],
        "下劃線那兩章要在大綱裏，而且 `=` 是一級、`-` 是二級"
    );

    // Warning: **上一行必須是 `Prose`**——這一句擋掉四種假陽性。
    let ed = typed(
        "---\ntitle: 我的書\n---\n\n# 真標題\n\n- 一條\n- 兩條\n\n---\n\n| a | b |\n| --- | --- |\n",
    );
    let titles: Vec<String> = ed.outline().into_iter().map(|(_, _, t)| t).collect();
    assert_eq!(
        titles,
        vec!["真標題".to_string()],
        "卷首元數據、清單、表格的 `---` 一個都不是標題"
    );
}

/// **大綱重建之後高亮留在它站着的那一條上**。
///
/// 大綱的行是「改一個字就重建一次」的，所以 `set_rows` 不能只把序號夾一下——上面
/// 多出一個標題，高亮就滑到了另一條上，而大綱上 `Enter` 跳的就是高亮那一條。和文
/// 件樹那一支一樣，按條目認。
#[test]
fn the_outline_keeps_the_heading_it_was_standing_on() {
    use crate::sidebar::Side;
    let mut ed = typed("# 一\n\n# 二\n\n# 三\n");
    ed.execute(":sidebar-outline").unwrap();
    let standing = |ed: &Editor| -> String {
        let panel = ed.panel(Side::Left).expect("那一扇開着");
        panel.rows()[panel.selected()].name.clone()
    };
    if let Some(panel) = ed.panel_mut(Side::Left) {
        panel.select(2);
    }
    assert_eq!(standing(&ed), "三");
    // 在最上面再加一個標題：三條變四條，「三」從第三條挪到第四條。
    ed.set_cursor(0);
    ed.insert_str("# 零\n\n");
    ed.refresh_sidebar();
    assert_eq!(ed.panel(Side::Left).unwrap().rows().len(), 4);
    assert_eq!(standing(&ed), "三", "高亮跟着那一條走，不是停在第三行");
}

/// **The 大綱 follows the text, not the save or the focus.** A heading
/// renamed in the text is renamed in the panel on the same key, with the keys
/// still in the text and nothing saved; so are one added, one taken away, and
/// an undo.
#[test]
fn the_outline_follows_an_edited_heading_without_being_focused() {
    let mut ed = markdown("# Alpha\n\nbody\n\n## Beta\n\nmore\n");
    ed.execute(":sidebar-outline").unwrap();
    // `Enter` on 「Alpha」: into the text, the keys with it.
    ed.on_key(Key::Enter);
    assert_eq!(ed.panel_focus(), None, "the keys are back in the text");
    assert_eq!(outline_titles(&ed), ["Alpha", "Beta"]);
    // The fast path, however long this machine took for the first build.
    ed.outline_never_waits = true;
    press(&mut ed, "A changed");
    assert_eq!(
        outline_titles(&ed),
        ["Alpha changed", "Beta"],
        "typing in Insert renames the row"
    );
    ed.on_key(Key::Esc);
    // A heading added below the last line, one level deeper.
    press(&mut ed, "Go");
    press(&mut ed, "### Gamma");
    ed.on_key(Key::Esc);
    assert_eq!(outline_titles(&ed), ["Alpha changed", "Beta", "Gamma"]);
    // Undone, it goes again.
    press(&mut ed, "u");
    assert_eq!(outline_titles(&ed), ["Alpha changed", "Beta"]);
    // A heading taken away: its hash deleted, it is prose.
    press(&mut ed, "ggd");
    assert_eq!(
        outline_titles(&ed),
        ["Beta"],
        "{:?}",
        ed.current_buffer().rope().line(0).to_string()
    );
    assert_eq!(
        ed.panel_focus(),
        None,
        "nothing moved the keys into the panel"
    );
}

/// **A list nothing moved under is not built again.** Cursor motions and
/// frames leave the revision alone, so the stamp is compared and the rows are
/// left as they are.
#[test]
fn an_unchanged_outline_is_not_rebuilt() {
    let mut text = String::new();
    for i in 0..300 {
        text.push_str(&format!("## Part {i}\n\nA line of prose.\n\n"));
    }
    let mut ed = markdown(&text);
    ed.execute(":sidebar-outline").unwrap();
    ed.on_key(Key::Enter);
    let built = ed.panel_builds();
    for _ in 0..50 {
        press(&mut ed, "j");
        ed.keep_the_lists_current();
    }
    press(&mut ed, "G");
    assert_eq!(ed.panel_builds(), built, "motions and frames build nothing");
    // A debug build is slow enough to be debounced; this asks the other half.
    ed.outline_never_waits = true;
    press(&mut ed, "o");
    ed.on_key(Key::Esc);
    assert!(ed.panel_builds() > built, "an edit does");
}

/// **A long 大綱 waits for the typing to stop** — and is built once it has.
#[test]
fn a_long_outline_is_rebuilt_once_the_typing_stops() {
    let mut ed = markdown("# Alpha\n\nbody\n");
    ed.execute(":sidebar-outline").unwrap();
    ed.on_key(Key::Enter);
    // As if the last build had been slow.
    ed.outline_cost = Editor::OUTLINE_EVERY_KEY * 4;
    press(&mut ed, "A x");
    assert_eq!(
        outline_titles(&ed),
        ["Alpha"],
        "not on every key while it is slow"
    );
    let wait = ed.lists_due_in().expect("a rebuild is owed");
    assert!(wait <= Editor::OUTLINE_IDLE);
    ed.keep_the_lists_current();
    assert_eq!(
        outline_titles(&ed),
        ["Alpha"],
        "a frame before the pause builds nothing"
    );
    std::thread::sleep(Editor::OUTLINE_IDLE + std::time::Duration::from_millis(20));
    ed.keep_the_lists_current();
    assert_eq!(outline_titles(&ed), ["Alpha x"]);
    assert_eq!(ed.lists_due_in(), None, "nothing more is owed");
}

/// **A file read again from the disk** is a new revision, so the 大綱 follows
/// it as it follows an edit.
#[test]
fn the_outline_follows_a_reload() {
    let dir = tmp().join(format!("yumete-outline-reload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("one.md");
    std::fs::write(&file, "# Old\n\ntext\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute(":sidebar-outline").unwrap();
    ed.on_key(Key::Enter);
    assert_eq!(outline_titles(&ed), ["Old"]);
    std::fs::write(&file, "# New\n\ntext\n\n## More\n").unwrap();
    // The fast path, whatever this machine took for the first build: a slow
    // runner would otherwise wait for the pause, which a test does not take.
    ed.outline_never_waits = true;
    press(&mut ed, ":reload");
    ed.on_key(Key::Enter);
    assert_eq!(outline_titles(&ed), ["New", "More"], "{}", ed.status());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`A-j`/`A-k` on a heading move its section** (org-mode's `M-down`/`M-up`):
/// the heading and everything under it, past the sibling below or above;
/// the text above the first heading stays; the cursor stays on the heading;
/// one `u` takes it back.
#[test]
fn a_bare_cursor_on_a_heading_moves_its_section() {
    let text = "前言\n# 甲\n甲文\n# 乙\n乙文\n# 丙\n丙文\n";
    let mut ed = typed(text);
    ed.goto_line(2);
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "前言\n# 乙\n乙文\n# 甲\n甲文\n# 丙\n丙文\n"
    );
    assert_eq!(ed.cursor_line(), 3, "the cursor stays on the heading");
    ed.on_key(Key::Alt('k'));
    assert_eq!(ed.current_buffer().text(), text);
    assert_eq!(ed.cursor_line(), 1);
    // At the first sibling it stops and says so; the preface never moves.
    ed.on_key(Key::Alt('k'));
    assert_eq!(ed.current_buffer().text(), text);
    assert_eq!(ed.status(), say!("edit.section-first"));
    // A count passes that many; more than there are goes as far as they go.
    press(&mut ed, "2");
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "前言\n# 乙\n乙文\n# 丙\n丙文\n# 甲\n甲文\n"
    );
    assert_eq!(ed.cursor_line(), 5);
    ed.on_key(Key::Alt('j'));
    assert_eq!(ed.status(), say!("edit.section-last"));
    press(&mut ed, "9");
    ed.on_key(Key::Alt('k'));
    assert_eq!(ed.current_buffer().text(), text);
    // One undo step a move.
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "前言\n# 乙\n乙文\n# 丙\n丙文\n# 甲\n甲文\n"
    );

    // Under vim the same.
    let mut ed = typed_vim(text);
    press(&mut ed, "j");
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "前言\n# 乙\n乙文\n# 甲\n甲文\n# 丙\n丙文\n"
    );
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        text,
        "one undo step under vim too"
    );
}

/// Sub-sections travel with their heading, and a section never leaves its
/// parent.
#[test]
fn a_section_moves_with_its_subsections_and_stays_under_its_parent() {
    let text = "# 甲\n## 子一\n一\n## 子二\n二\n# 乙\n乙\n";
    let mut ed = typed(text);
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "# 乙\n乙\n# 甲\n## 子一\n一\n## 子二\n二\n"
    );
    assert_eq!(ed.cursor_line(), 2);
    let mut ed = typed(text);
    ed.goto_line(4);
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        text,
        "the last child stays under its parent"
    );
    assert_eq!(ed.status(), say!("edit.section-last"));
    ed.on_key(Key::Alt('k'));
    assert_eq!(
        ed.current_buffer().text(),
        "# 甲\n## 子二\n二\n## 子一\n一\n# 乙\n乙\n"
    );
    assert_eq!(ed.cursor_line(), 1);
    ed.on_key(Key::Alt('k'));
    assert_eq!(
        ed.status(),
        say!("edit.section-first"),
        "the parent is not a sibling"
    );
}

/// With a selection, or off a heading, `A-j`/`A-k` move lines.
#[test]
fn a_selection_on_a_heading_still_moves_lines() {
    let text = "# 甲\n甲文\n# 乙\n乙文\n";
    let mut ed = typed(text);
    press(&mut ed, "x");
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "甲文\n# 甲\n# 乙\n乙文\n",
        "helix x: the line"
    );
    let mut ed = typed_vim(text);
    press(&mut ed, "V");
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "甲文\n# 甲\n# 乙\n乙文\n",
        "vim V: the line"
    );
    let mut ed = typed(text);
    ed.goto_line(2);
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "# 甲\n# 乙\n甲文\n乙文\n",
        "off a heading: the line"
    );
}

/// The last section without a line break takes one, so the two do not run
/// together, and the file still ends without one.
#[test]
fn the_last_section_without_a_line_break_does_not_run_into_the_next() {
    let text = "# 甲\n甲文\n# 乙\n乙文";
    let mut ed = typed(text);
    ed.on_key(Key::Alt('j'));
    assert_eq!(ed.current_buffer().text(), "# 乙\n乙文\n# 甲\n甲文");
    assert_eq!(ed.cursor_line(), 2);
    ed.on_key(Key::Alt('k'));
    assert_eq!(ed.current_buffer().text(), text);
    assert_eq!(ed.cursor_line(), 0);
}

/// Setext headings, Typst's `=` and a plain text's chapters move the same.
#[test]
fn every_heading_the_outline_reads_moves_its_section() {
    let mut ed = typed("甲\n===\n文\n\n乙\n===\n字\n\n");
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "乙\n===\n字\n\n甲\n===\n文\n\n",
        "setext"
    );
    let mut ed = typed("= 甲\n文\n= 乙\n字\n");
    ed.execute(":syntax typst").unwrap();
    ed.on_key(Key::Alt('j'));
    assert_eq!(ed.current_buffer().text(), "= 乙\n字\n= 甲\n文\n", "typst");
    let mut ed = typed("第一章\n一\n二\n三\n第二章\n四\n五\n六\n");
    ed.current_buffer_mut()
        .set_syntax_by_hand(crate::syntax::Syntax::Text);
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "第二章\n四\n五\n六\n第一章\n一\n二\n三\n",
        "plain text"
    );
}

/// A closed fold goes with its section.
#[test]
fn a_moved_section_keeps_its_fold() {
    let mut ed = typed_vim("# 甲\n一\n二\n# 乙\n三\n");
    press(&mut ed, "zc");
    assert!(ed.fold_head(0), "{}", ed.status());
    ed.on_key(Key::Alt('j'));
    assert_eq!(ed.current_buffer().text(), "# 乙\n三\n# 甲\n一\n二\n");
    assert!(ed.fold_head(2), "the heading's fold moved with it");
    assert!(!ed.fold_head(0));
    // A manual fold inside the section too.
    let mut ed = typed_vim("# 甲\n一\n二\n# 乙\n三\n");
    press(&mut ed, "jzfj");
    press(&mut ed, "gg");
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "# 乙\n三\n# 甲\n一\n二\n",
        "{}",
        ed.status()
    );
    assert!(
        ed.fold_head(3) && ed.line_is_folded(4),
        "the manual fold moved with it"
    );
}

/// In the outline sidebar `A-j`/`A-k` move the highlighted row's section
/// and keep the row highlighted; a row from an included chapter is
/// refused.
#[test]
fn the_outline_sidebar_moves_the_highlighted_section() {
    let dir = tmp().join(format!("yumete-secmove-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut ed = typed("# 甲\n甲文\n# 乙\n乙文\n## 丁\n丁文\n");
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    assert!(ed.sidebar_focused());
    let names = |ed: &Editor| -> Vec<String> {
        ed.panel(crate::sidebar::Side::Left)
            .unwrap()
            .rows()
            .iter()
            .map(|r| r.name.trim().to_string())
            .collect()
    };
    let chosen = |ed: &Editor| {
        let panel = ed.panel(crate::sidebar::Side::Left).unwrap();
        panel.rows()[panel.selected()].name.trim().to_string()
    };
    assert_eq!(names(&ed), ["甲", "乙", "丁"]);
    ed.on_key(Key::Alt('j'));
    assert_eq!(
        ed.current_buffer().text(),
        "# 乙\n乙文\n## 丁\n丁文\n# 甲\n甲文\n"
    );
    assert_eq!(names(&ed), ["乙", "丁", "甲"]);
    assert_eq!(chosen(&ed), "甲", "the row stays highlighted");
    assert!(ed.sidebar_focused());
    ed.on_key(Key::Alt('k'));
    assert_eq!(
        ed.current_buffer().text(),
        "# 甲\n甲文\n# 乙\n乙文\n## 丁\n丁文\n"
    );
    assert_eq!(chosen(&ed), "甲");

    // An included chapter's row is another file's: refused.
    std::fs::write(dir.join("ch01.typ"), "= 舊章\n文\n").unwrap();
    std::fs::write(dir.join("book.typ"), "= 卷\n#include \"ch01.typ\"\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("book.typ")).unwrap();
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    ed.on_key(Key::Char('j'));
    assert_eq!(chosen(&ed), "舊章");
    ed.on_key(Key::Alt('k'));
    assert_eq!(ed.status(), say!("edit.section-included"));
    assert_eq!(ed.current_buffer().text(), "= 卷\n#include \"ch01.typ\"\n");
    assert_eq!(
        std::fs::read_to_string(dir.join("ch01.typ")).unwrap(),
        "= 舊章\n文\n"
    );
}

/// A reader that knows a word's reading as a whole: 行 is xíng in 行走,
/// where the per-character table would say háng.
struct Spoken;

impl yumete_cjk::Reader for Spoken {
    fn read(&self, word: &str) -> Option<Vec<String>> {
        let readings: &[&str] = match word {
            "行走" => &["xíng", "zǒu"],
            "火" => &["huǒ"],
            "天" => &["tiān"],
            "田" => &["tián"],
            _ => return None,
        };
        Some(readings.iter().map(|r| r.to_string()).collect())
    }

    fn available(&self) -> bool {
        true
    }
}

/// Every title one word, so the reading is the reader's for the whole.
struct WholeTitle;

impl yumete_cjk::Segmenter for WholeTitle {
    fn segment(&self, s: &str) -> Vec<(usize, usize)> {
        vec![(0, s.chars().count())]
    }
}

fn spoken_markdown(text: &str) -> Editor {
    let mut ed = markdown(text);
    ed.set_reader(Box::new(Spoken));
    ed.set_segmenter(Box::new(WholeTitle));
    ed
}

#[test]
fn sort_sections_reads_titles_by_word_with_tones_and_moves_whole_sections() {
    let text = "前言\n# 田\n田的正文\n# 行走\n# 天\n## 乙\n# 火\n";
    let mut ed = spoken_markdown(text);
    ed.execute(":3").unwrap();
    ed.execute(":sort-sections").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "前言\n# 火\n# 天\n## 乙\n# 田\n田的正文\n# 行走\n"
    );
    assert_eq!(ed.status(), say!("sections.sorted", 5, 4));
    // The cursor went with its section's body.
    let rope = ed.current_buffer().rope().clone();
    assert_eq!(
        rope.line(rope.char_to_line(ed.cursor())).to_string(),
        "田的正文\n"
    );
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text);
}

#[test]
fn sort_sections_without_readings_uses_the_built_in_table() {
    let mut ed = markdown("# 天\n# 山\n# 日");
    ed.execute(":sort-sections").unwrap();
    assert_eq!(ed.current_buffer().text(), "# 日\n# 山\n# 天");
    ed.execute(":sort-sections").unwrap();
    assert_eq!(ed.status(), say!("sections.sort-already", 3));
}

#[test]
fn sort_sections_leaves_a_fence_alone_even_under_render_off() {
    for render in [":render full", ":render off"] {
        let mut ed = markdown("# b\n```\n# 不是標題\n```\n# a\n");
        ed.execute(render).unwrap();
        ed.execute(":sort-sections -k unicode").unwrap();
        assert_eq!(
            ed.current_buffer().text(),
            "# a\n# b\n```\n# 不是標題\n```\n",
            "{render}"
        );
    }
}

#[test]
fn sort_sections_flags() {
    let mut ed = markdown("# 第十章\n# 第二章\n# 序\n");
    ed.execute(":sort-sections --key number").unwrap();
    assert_eq!(ed.current_buffer().text(), "# 第二章\n# 第十章\n# 序\n");

    let mut ed = markdown("# a\n## x\n## y\n# b\n");
    ed.execute(":sort-sections -k unicode -l 2 -r").unwrap();
    assert_eq!(ed.current_buffer().text(), "# a\n## y\n## x\n# b\n");

    let mut ed = markdown("# z\n## b\n## a\n# y\n## d\n## c\n");
    ed.execute(":5").unwrap();
    ed.execute(":sort-sections -k unicode --under").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "# z\n## b\n## a\n# y\n## c\n## d\n"
    );

    let mut ed = markdown("# b\n# a\n# d\n# c\n");
    ed.execute(":3,4sort-sections -k unicode").unwrap();
    assert_eq!(ed.current_buffer().text(), "# b\n# a\n# c\n# d\n");

    for wrong in [
        ":sort-sections -k strokes",
        ":sort-sections -l 7",
        ":sort-sections -u",
    ] {
        assert!(ed.execute(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn heading_numbering_numbers_updates_and_takes_off() {
    let text = "# 甲\n## 乙\n```\n# 碼\n```\n# 丙\n";
    let mut ed = markdown(text);
    ed.execute(":heading-numbering").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "# 1. 甲\n## 1.1. 乙\n```\n# 碼\n```\n# 2. 丙\n"
    );
    assert_eq!(ed.status(), say!("sections.numbered", 3));
    ed.execute(":heading-numbering").unwrap();
    assert_eq!(ed.status(), say!("sections.numbering-current"));
    ed.execute(":heading-numbering-off").unwrap();
    assert_eq!(ed.current_buffer().text(), text);
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "# 1. 甲\n## 1.1. 乙\n```\n# 碼\n```\n# 2. 丙\n"
    );
}

#[test]
fn heading_numbering_follows_the_files_list_and_skips_what_it_omits() {
    let mut ed = markdown("<!-- heading-numbering: [\"-\", \"第一章 \"] -->\n# 書\n## 山\n## 目錄 <!-- omit from toc -->\n## 城\n");
    ed.execute(":heading-numbering").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "<!-- heading-numbering: [\"-\", \"第一章 \"] -->\n# 書\n## 第一章 山\n## 目錄 <!-- omit from toc -->\n## 第二章 城\n"
    );
}

#[test]
fn sort_sections_takes_a_section_a_range_cuts_into_whole() {
    let mut ed = markdown("# b\nB1\nB2\n# a\nA1\nA2\n");
    ed.execute(":1,5sort-sections -k unicode").unwrap();
    assert_eq!(ed.current_buffer().text(), "# a\nA1\nA2\n# b\nB1\nB2\n");
}

#[test]
fn sort_sections_by_number_reads_dotted_numbers_and_keeps_unnumbered_last() {
    let mut ed = markdown("## 1.10. j\n## 序\n## 1.2. b\n## 1.3. c\n");
    ed.execute(":sort-sections -k number").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "## 1.2. b\n## 1.3. c\n## 1.10. j\n## 序\n"
    );
    ed.execute(":sort-sections -k number -r").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "## 1.10. j\n## 1.3. c\n## 1.2. b\n## 序\n"
    );
}

#[test]
fn heading_level_moves_the_cursors_heading_with_its_subheadings() {
    let text = "# 书\n## 第一章\n正文\n### 一\n## 第二章\n";
    let mut ed = markdown(text);
    ed.execute(":2").unwrap();
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "# 书\n### 第一章\n正文\n#### 一\n## 第二章\n"
    );
    assert_eq!(ed.status(), say!("sections.leveled", 2));
    let rope = ed.current_buffer().rope().clone();
    assert_eq!(
        rope.char_to_line(ed.cursor()),
        1,
        "the cursor stays on its heading"
    );
    // From the body, the heading above it is the cursor's.
    ed.execute(":3").unwrap();
    ed.execute(":heading-level-up").unwrap();
    assert_eq!(ed.current_buffer().text(), text);
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "# 书\n### 第一章\n正文\n#### 一\n## 第二章\n"
    );
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text);
}

#[test]
fn heading_level_n_takes_the_subheadings_along_and_stops_at_six() {
    let text = "# 书\n## 第一章\n### 一\n## 第二章\n";
    let mut ed = markdown(text);
    ed.execute(":2").unwrap();
    ed.execute(":heading-level 4").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "# 书\n#### 第一章\n##### 一\n## 第二章\n"
    );
    ed.execute(":heading-level 4").unwrap();
    assert_eq!(ed.status(), say!("sections.level-already", 4));
    ed.execute(":heading-level 6").unwrap();
    assert_eq!(ed.status(), say!("sections.level-past-six", 3, 7));
    assert_eq!(
        ed.current_buffer().text(),
        "# 书\n#### 第一章\n##### 一\n## 第二章\n"
    );
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text);
}

#[test]
fn heading_level_refuses_past_one_and_six_and_changes_nothing() {
    let mut ed = markdown("# 一\n## 二\n");
    ed.execute(":heading-level-up").unwrap();
    assert_eq!(ed.status(), say!("sections.level-above-one", 1));
    assert_eq!(ed.current_buffer().text(), "# 一\n## 二\n");

    let mut ed = markdown("##### 五\n###### 六\n");
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(ed.status(), say!("sections.level-past-six", 2, 7));
    assert_eq!(ed.current_buffer().text(), "##### 五\n###### 六\n");

    for wrong in [
        ":heading-level 7",
        ":heading-level 0",
        ":heading-level",
        ":heading-level 二",
    ] {
        assert!(ed.execute(wrong).is_err(), "{wrong}");
        assert_eq!(ed.current_buffer().text(), "##### 五\n###### 六\n");
    }

    let mut ed = markdown("正文\n# 一\n");
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(ed.status(), say!("sections.level-no-heading"));
    assert_eq!(ed.current_buffer().text(), "正文\n# 一\n");
}

#[test]
fn heading_level_on_a_selection_moves_each_heading_one_level() {
    let text = "# 一\n## 二\n正文\n### 三\n#### 四\n";
    let mut ed = markdown(text);
    ed.execute(":2").unwrap();
    press(&mut ed, "xxx");
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "# 一\n### 二\n正文\n#### 三\n#### 四\n"
    );
    assert_eq!(ed.status(), say!("sections.leveled", 2));
    ed.execute(":heading-level 1").unwrap();
    assert_eq!(ed.status(), say!("sections.level-n-with-selection"));
    assert_eq!(
        ed.current_buffer().text(),
        "# 一\n### 二\n正文\n#### 三\n#### 四\n"
    );
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text);

    // One heading that cannot go stops all of them.
    let mut ed = markdown("## 一\n# 二\n");
    press(&mut ed, "xx");
    ed.execute(":heading-level-up").unwrap();
    assert_eq!(ed.status(), say!("sections.level-above-one", 2));
    assert_eq!(ed.current_buffer().text(), "## 一\n# 二\n");

    let mut ed = markdown("# 一\n正文\n");
    ed.execute(":2").unwrap();
    press(&mut ed, "x");
    ed.execute(":heading-level-up").unwrap();
    assert_eq!(ed.status(), say!("sections.level-none-selected"));
}

#[test]
fn heading_level_leaves_code_and_front_matter_alone() {
    let mut ed = markdown("# 一\n```\n# 不是标题\n```\n## 二\n");
    ed.execute(":3").unwrap();
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "## 一\n```\n# 不是标题\n```\n### 二\n"
    );

    let mut ed = markdown("---\ntitle: 书\n# 注\n---\n正文\n# 一\n");
    ed.execute(":3").unwrap();
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(ed.status(), say!("sections.level-no-heading"));
    ed.execute(":6").unwrap();
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "---\ntitle: 书\n# 注\n---\n正文\n## 一\n"
    );
}

#[test]
fn heading_level_turns_an_underlined_title_into_marks_below_two() {
    let text = "一\n===\n正文\n\n二\n---\n正文\n";
    let mut ed = markdown(text);
    ed.execute(":heading-level-down").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "一\n---\n正文\n\n### 二\n正文\n"
    );
    ed.execute(":heading-level-up").unwrap();
    assert_eq!(ed.current_buffer().text(), "一\n===\n正文\n\n## 二\n正文\n");
    press(&mut ed, "uu");
    assert_eq!(ed.current_buffer().text(), text);
    // On the underline, the title is the cursor's.
    ed.execute(":6").unwrap();
    ed.execute(":heading-level 1").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "一\n===\n正文\n\n二\n===\n正文\n"
    );
}

/// The titles of the path of line `line`, outermost first.
fn path_titles(ed: &Editor, line: usize) -> Vec<String> {
    ed.heading_path_at(line)
        .into_iter()
        .map(|h| h.title)
        .collect()
}

/// **The path of a line is the headings it stands under**, outermost
/// first: nothing before the first heading, a heading's own line under
/// itself, a heading of the same level or a lesser one closing what was
/// open, and each with the line it is written on and its level.
#[test]
fn the_heading_path_is_the_headings_a_line_stands_under() {
    let ed = markdown(
        "序言一行\n\n# 上卷 渡口\n\n霧起。\n\n## 第一章 守燈人\n\n燈亮。\n\n### 第1節 潮\n\n潮退。\n\n## 第二章 船\n\n船來。\n\n# 下卷 歸途\n\n歸。\n",
    );
    assert_eq!(path_titles(&ed, 0), [] as [&str; 0], "before the first");
    assert_eq!(path_titles(&ed, 2), ["上卷 渡口"], "the heading's own line");
    assert_eq!(path_titles(&ed, 4), ["上卷 渡口"]);
    assert_eq!(path_titles(&ed, 8), ["上卷 渡口", "第一章 守燈人"]);
    assert_eq!(
        path_titles(&ed, 12),
        ["上卷 渡口", "第一章 守燈人", "第1節 潮"]
    );
    assert_eq!(
        path_titles(&ed, 16),
        ["上卷 渡口", "第二章 船"],
        "a heading of the same level closes the one before it"
    );
    assert_eq!(path_titles(&ed, 20), ["下卷 歸途"]);
    assert_eq!(path_titles(&ed, 999), ["下卷 歸途"], "past the end");
    let path = ed.heading_path_at(12);
    assert_eq!(
        path.iter().map(|h| (h.line, h.level)).collect::<Vec<_>>(),
        [(2, 1), (6, 2), (10, 3)]
    );
}

/// **A level skipped is not made up**: a `###` straight under a `#` stands
/// under it, and a `##` after it closes the `###`.
#[test]
fn a_heading_path_skips_no_level_it_was_not_given() {
    let ed = markdown("# 卷\n\n### 節\n\n字。\n\n## 章\n\n字。\n");
    assert_eq!(path_titles(&ed, 4), ["卷", "節"]);
    assert_eq!(path_titles(&ed, 8), ["卷", "章"]);
}

/// **The path reads what the outline reads, by its words**: a heading
/// underlined with `===` or `---`, a closing run of `#`s and emphasis left
/// off the title, a `#` inside a fence no heading at all, and a note's `#`
/// none either.
#[test]
fn the_heading_path_reads_setext_headings_and_no_hash_in_a_fence() {
    let ed = markdown(
        "海邊的集子\n=========\n\n開頭。\n\n夜航 **第二稿**\n---------\n\n字。\n\n```sh\n# not a heading\necho tide\n```\n\n末尾。\n\n### 燈塔 ###\n\n光。\n",
    );
    assert_eq!(path_titles(&ed, 3), ["海邊的集子"]);
    assert_eq!(path_titles(&ed, 8), ["海邊的集子", "夜航 第二稿"]);
    assert_eq!(
        path_titles(&ed, 12),
        ["海邊的集子", "夜航 第二稿"],
        "inside the fence"
    );
    assert_eq!(
        path_titles(&ed, 15),
        ["海邊的集子", "夜航 第二稿"],
        "after the fence: its `#` opened nothing"
    );
    assert_eq!(
        path_titles(&ed, 19),
        ["海邊的集子", "夜航 第二稿", "燈塔"],
        "the closing hashes are not the title"
    );
}

/// **Typst's `=` headings make a path too**, a label left off the title;
/// a `#import` is code and a `#include` names a file, neither a heading.
#[test]
fn the_heading_path_reads_typst_headings() {
    let mut ed = markdown(
        "#import \"style.typ\": *\n\n= 潮汐表 <tides>\n\n說明。\n\n== 春季\n\n數字。\n\n#include \"summer.typ\"\n\n夏季另見。\n",
    );
    ed.execute(":syntax typst").unwrap();
    assert_eq!(path_titles(&ed, 0), [] as [&str; 0]);
    assert_eq!(path_titles(&ed, 4), ["潮汐表"]);
    assert_eq!(path_titles(&ed, 8), ["潮汐表", "春季"]);
    assert_eq!(
        path_titles(&ed, 12),
        ["潮汐表", "春季"],
        "the line that pulls a file in opens nothing"
    );
}

/// **A text that marks no headings has no path**: plain text and a
/// program are asked nothing.
#[test]
fn a_text_without_markup_has_no_heading_path() {
    let mut ed = markdown("# 卷\n\n字。\n");
    assert_eq!(path_titles(&ed, 2), ["卷"]);
    let built = ed.heading_path_builds();
    ed.execute(":syntax text").unwrap();
    assert_eq!(path_titles(&ed, 2), [] as [&str; 0]);
    assert_eq!(
        ed.heading_path_builds(),
        built,
        "and nothing is read for it"
    );
}

/// **The headings are read once for a text**: a caret that moves, a frame
/// drawn again and a path asked for another line read nothing; an edit is
/// a new text and is read once more, and so is an undo.
#[test]
fn the_heading_path_reads_a_text_once_for_each_revision() {
    let mut text = String::new();
    for i in 0..200 {
        text.push_str(&format!("## 第{i}章\n\n一行字。\n\n"));
    }
    let mut ed = markdown(&text);
    ed.outline_never_waits = true;
    assert_eq!(ed.heading_path_builds(), 0, "nothing until it is asked");
    assert_eq!(path_titles(&ed, 2), ["第0章"]);
    assert_eq!(ed.heading_path_builds(), 1);
    for line in (0..800).step_by(7) {
        assert_eq!(path_titles(&ed, line), [format!("第{}章", line / 4)]);
    }
    for _ in 0..40 {
        press(&mut ed, "j");
        ed.heading_path_at(ed.cursor_line());
    }
    assert_eq!(
        ed.heading_path_builds(),
        1,
        "motions and frames read nothing"
    );
    press(&mut ed, "ggA 改");
    ed.on_key(Key::Esc);
    assert_eq!(path_titles(&ed, 2), ["第0章 改"]);
    assert_eq!(path_titles(&ed, 6), ["第1章"]);
    assert_eq!(ed.heading_path_builds(), 2, "once for the edit");
    press(&mut ed, "u");
    assert_eq!(path_titles(&ed, 2), ["第0章"]);
    assert_eq!(ed.heading_path_builds(), 3, "and once for the undo");
}

/// **A long text's headings wait for the typing to stop**, as its outline
/// does: the path stands on the text as it was, the loop is owed a wake,
/// and the first asking after the pause reads the text again.
#[test]
fn a_long_texts_heading_path_waits_for_the_typing_to_stop() {
    let mut ed = markdown("# 渡口\n\n字。\n");
    assert_eq!(path_titles(&ed, 2), ["渡口"]);
    // As if that reading had been slow.
    ed.heading_paths
        .borrow_mut()
        .values_mut()
        .for_each(|read| read.slow_for_a_test());
    press(&mut ed, "A 夜");
    assert_eq!(path_titles(&ed, 2), ["渡口"], "not on every key");
    assert_eq!(ed.heading_path_builds(), 1);
    let wait = ed.lists_due_in().expect("a reading is owed");
    assert!(wait <= Editor::OUTLINE_IDLE);
    std::thread::sleep(Editor::OUTLINE_IDLE + std::time::Duration::from_millis(20));
    ed.keep_the_lists_current();
    assert_eq!(path_titles(&ed, 2), ["渡口 夜"]);
    assert_eq!(ed.heading_path_builds(), 2);
    assert_eq!(ed.lists_due_in(), None, "nothing more is owed");
}

/// **Each window's path is of its own text**: asked while another window
/// is being drawn, it reads that window's file.
#[test]
fn a_heading_path_is_of_the_window_being_drawn() {
    let dir = tmp().join(format!("yumete-heading-path-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (north, south) = (dir.join("north.md"), dir.join("south.md"));
    std::fs::write(&north, "# 北岸\n\n霜。\n").unwrap();
    std::fs::write(&south, "# 南岸\n\n## 稻田\n\n雨。\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&north).unwrap();
    ed.execute(":vsplit").unwrap();
    ed.open_file(&south).unwrap();
    press(&mut ed, "G");
    assert_eq!(path_titles(&ed, ed.cursor_line()), ["南岸", "稻田"]);
    let other = ed
        .windows()
        .leaves()
        .into_iter()
        .find(|&w| w != ed.live_window())
        .unwrap();
    let pane = ed.pane_of(other).unwrap();
    {
        let _viewing = ed.view_pane(pane);
        assert_eq!(path_titles(&ed, ed.cursor_line()), ["北岸"]);
    }
    assert_eq!(path_titles(&ed, ed.cursor_line()), ["南岸", "稻田"]);
    assert_eq!(ed.heading_path_builds(), 2, "one reading a text");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A click on a heading of the path goes to it and is a jump**: `C-o`
/// comes back to where the caret was.
#[test]
fn going_to_a_heading_of_the_path_is_a_jump() {
    let mut ed = markdown("# 渡口\n\n霧。\n\n## 守燈人\n\n燈。\n\n末行。\n");
    press(&mut ed, "G");
    let was = ed.cursor_line();
    let path = ed.heading_path_at(was);
    assert_eq!(path.len(), 2);
    ed.go_to_heading(path[0].line);
    assert_eq!(ed.cursor_line(), 0);
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor_line(), was, "{}", ed.status());
}
