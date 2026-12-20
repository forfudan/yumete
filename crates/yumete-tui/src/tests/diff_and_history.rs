//! Comparing versions: diff listings, the side-by-side diff, the history list
//! and its preview, the hue and line marks, and blame.

use super::*;

/// `:diff` 的改動段是**紅刪綠增**，而四個記號不在頁面上（#499）。
///
/// 和 git 模式一樣，紅色表示刪除、綠色表示新增，修改的字加紅/綠底色表示區別
/// ——所以驗三件事：記號撤了、兩段各有自己的底、兩段的底彼此不同也都不同於紙。
#[test]
fn a_diff_listing_paints_what_changed_and_shows_no_markers() {
    let dir = std::env::temp_dir().join(format!("yumete-diff-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("old.md");
    std::fs::write(&old, "那年冬天，雪下得很早。\n").unwrap();
    let new = dir.join("new.md");
    std::fs::write(&new, "那年冬天，雪下得極早。\n").unwrap();

    let mut editor = Editor::new();
    editor.open_file(&new).unwrap();
    editor
        .execute(&format!(":diff-report {}", old.display()))
        .unwrap();

    let config = Config::default();
    let buf = render(&editor, &config, 60, 8);
    let rows: Vec<String> = (0..8).map(|y| row_text(&buf, y)).collect();
    // **兩稿各一行**：舊的在上，新的在下。
    let was = rows
        .iter()
        .position(|r| r.contains('很'))
        .expect("舊稿那一行");
    let now = rows
        .iter()
        .position(|r| r.contains('極'))
        .expect("新稿那一行");
    assert_eq!(now, was + 1, "{rows:#?}");
    // 記號一個都不在頁面上，行頭那個 `-`/`+` 也不在。
    for marker in ["[-", "-]", "{+", "+}"] {
        for row in [&rows[was], &rows[now]] {
            assert!(!row.contains(marker), "記號撤下頁面了：{row:?}");
        }
    }
    assert!(!rows[was].trim_start().starts_with('-'), "{:?}", rows[was]);
    assert!(!rows[now].trim_start().starts_with('+'), "{:?}", rows[now]);

    // **四層底色**：改過的那個字最響，整行淡一層，頁面什麽都沒有。
    let (wy, ny) = (was as u16, now as u16);
    let gone = buf[(column_of(&rows[was], "很"), wy)].style().bg;
    let added = buf[(column_of(&rows[now], "極"), ny)].style().bg;
    let gone_row = buf[(column_of(&rows[was], "年"), wy)].style().bg;
    let added_row = buf[(column_of(&rows[now], "年"), ny)].style().bg;
    let page = buf[(0, 0)].style().bg;
    assert_ne!(gone, page, "刪掉的那個字有自己的底");
    assert_ne!(added, page, "新增的那個字也有");
    assert_ne!(gone, added, "而且兩種底分得開");
    assert_ne!(gone_row, page, "舊稿那一整行有一層淡底");
    assert_ne!(added_row, page, "新稿那一行也有");
    assert_ne!(gone_row, added_row, "兩行的底分得開");
    assert_ne!(gone_row, gone, "行是淡的那一層，詞是響的那一層");
    assert_ne!(added_row, added);

    std::fs::remove_dir_all(&dir).ok();
}

/// **The side-by-side diff** (#518): the two texts in two columns, a line
/// only one has beside a filler row (a faint ground, no number, no text),
/// changed lines washed and the changed words a step louder, a dim title
/// over each column.
#[test]
fn a_side_by_side_diff_lines_the_two_texts_up() {
    let dir = std::env::temp_dir().join(format!("yumete-beside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.md");
    std::fs::write(&file, "the morning was grey\nlunch was soup\nbed at ten\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&file).unwrap();
    editor.execute(":s/grey/bright/").unwrap();
    editor.execute(":2").unwrap();
    for key in "oa walk by the river".chars() {
        editor.on_key(Key::Char(key));
    }
    editor.on_key(Key::Esc);
    editor.execute(":diff").unwrap();

    let config = Config::default();
    let (w, h) = (100, 12);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let page = areas.panes[editor.live_pane()];
    settle_the_pages(&mut editor, &config, page);
    let buf = render(&editor, &config, w, h);
    let rows: Vec<String> = (0..h).map(|y| row_text(&buf, y)).collect();
    let ink = crate::theme::Palette::of(&config);

    let morning = rows
        .iter()
        .position(|r| r.contains("grey") && r.contains("bright"))
        .expect("the edited pair on one row");
    let title = &rows[morning - 1];
    assert!(
        title
            .trim_start()
            .starts_with(&say!("diff.title-saved", "notes.md"))
            && title.trim_end().ends_with("notes.md"),
        "{rows:#?}"
    );
    let river = rows
        .iter()
        .position(|r| r.contains("river"))
        .expect("the added line");
    let bed = rows
        .iter()
        .position(|r| r.matches("bed at ten").count() == 2)
        .expect("the last pair on one row");
    assert_eq!(bed, river + 1, "the pair below stays level: {rows:#?}");

    // Beside the added line, the left column is a filler row.
    let (gy, ry) = (morning as u16, river as u16);
    let grey = column_of(&rows[morning], "grey");
    let filler = buf[(grey, ry)].style().bg;
    assert_eq!(filler, Some(ink.at(yumete_config::rung::BAND)), "{rows:#?}");
    assert!(
        rows[river][..grey as usize].trim().is_empty(),
        "no number on a filler row: {rows:#?}"
    );
    // The changed words a step louder than their line.
    let gone = buf[(grey, gy)].style().bg;
    let gone_row = buf[(column_of(&rows[morning], "morning"), gy)].style().bg;
    let added = buf[(column_of(&rows[morning], "bright"), gy)].style().bg;
    assert_eq!(gone, Some(ink.vcs(crate::theme::Accent::Mark)));
    assert_eq!(gone_row, Some(ink.washed(crate::theme::Accent::Mark)));
    assert_eq!(added, Some(ink.vcs(crate::theme::Accent::Green)));
    // An unchanged line is on the page.
    let soup = buf[(column_of(&rows[morning + 1], "soup"), gy + 1)]
        .style()
        .bg;
    assert_eq!(
        soup,
        buf[(column_of(&rows[morning + 1], "lunch"), gy + 1)]
            .style()
            .bg
    );
    assert_ne!(soup, gone_row);

    std::fs::remove_dir_all(&dir).ok();
}

/// **A folded side-by-side diff** (`:diff-fold`): each long unchanged run
/// is one row in both columns saying how many lines it hides, level on
/// both sides; a line moved unchanged is washed in its own quieter tint;
/// `:diff-swap` puts the old text's title over the right column.
#[test]
fn a_folded_side_by_side_diff_draws_one_row_a_run() {
    let dir = std::env::temp_dir().join(format!("yumete-beside-fold-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.md");
    let old: Vec<String> = (1..=30).map(|i| format!("entry {i} of the list")).collect();
    std::fs::write(&file, old.join("\n") + "\nthe moved line stays whole\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&file).unwrap();
    let mut new = old.clone();
    new[14] = "entry fifteen, reworded".to_string();
    new.insert(2, "the moved line stays whole".to_string());
    let len = editor.current_buffer().char_count();
    let _ = editor
        .current_buffer_mut()
        .replace(0..len, &(new.join("\n") + "\n"));
    editor.execute(":diff").unwrap();
    editor.execute(":diff-fold on").unwrap();
    editor.execute(":15").unwrap();

    let config = Config::default();
    let (w, h) = (100, 24);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let page = areas.panes[editor.live_pane()];
    settle_the_pages(&mut editor, &config, page);
    let buf = render(&editor, &config, w, h);
    let rows: Vec<String> = (0..h).map(|y| row_text(&buf, y)).collect();
    let ink = crate::theme::Palette::of(&config);

    // Below the change, lines 20 to 28 of the new text are one row, and
    // the same run of the old text beside it, a line higher.
    let folded = say!("diff.folded", 9);
    let run = rows
        .iter()
        .position(|r| r.matches(folded.as_str()).count() == 2)
        .unwrap_or_else(|| panic!("one row a run, in both columns: {rows:#?}"));
    assert_eq!(
        rows[run - 1].matches("entry 18 of the list").count(),
        2,
        "{rows:#?}"
    );
    assert!(
        !rows.iter().any(|r| r.contains("entry 20 of the list")),
        "the run is off the page: {rows:#?}"
    );
    let moved = rows
        .iter()
        .position(|r| r.contains("the moved line"))
        .expect("the moved line");
    let wash = buf[(column_of(&rows[moved], "moved"), moved as u16)]
        .style()
        .bg;
    assert_eq!(
        wash,
        Some(ink.washed(crate::theme::Accent::Azure)),
        "{rows:#?}"
    );

    editor.execute(":diff-swap").unwrap();
    let buf = render(&editor, &config, w, h);
    let title = row_text(&buf, page.y);
    assert!(
        title.trim_start().starts_with("notes.md")
            && title
                .trim_end()
                .ends_with(&say!("diff.title-saved", "notes.md")),
        "{title:?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **`:history-diff`'s preview is the word diff, painted as `:diff-report` paints it**:
/// the two drafts on their own rows, the markers off the page, the changed
/// word on a ground of its own.
#[test]
fn the_history_preview_paints_the_word_diff() {
    let dir = std::env::temp_dir().join(format!("yumete-history-preview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    let file = dir.join("a.md");
    std::fs::write(&file, "今天天气很好。\n").unwrap();

    let mut editor = Editor::new();
    editor.open_file(&file).unwrap();
    // A save keeps the version; then one word changes, unsaved.
    editor.execute(":w").unwrap();
    editor.execute(":s/很/不/").unwrap();
    assert_eq!(editor.current_buffer().text(), "今天天气不好。\n");
    editor.execute(":history-diff").unwrap();
    // The top row is the state the buffer is in; the one below it is the
    // text the save left, the same as the version.
    editor.on_key(Key::Down);
    assert!(editor.picker_preview_is_diff());

    let buf = render_with(&editor, &Config::default(), no_ime(), 100, 24);
    let rows: Vec<String> = (0..24).map(|y| row_text(&buf, y)).collect();
    // In the panel, not on the page behind it.
    let boxed = |r: &String, s: &str| r.contains('│') && r.contains(s);
    let was = rows
        .iter()
        .position(|r| boxed(r, "很好"))
        .expect("the version's row");
    let now = rows
        .iter()
        .position(|r| boxed(r, "不好"))
        .expect("the buffer's row");
    assert_eq!(now, was + 1, "{rows:#?}");
    for marker in ["[-", "-]", "{+", "+}"] {
        assert!(
            !rows[was].contains(marker) && !rows[now].contains(marker),
            "{rows:#?}"
        );
    }
    let gone = buf[(column_of(&rows[was], "很"), was as u16)].style().bg;
    let plain = buf[(column_of(&rows[was], "今"), was as u16)].style().bg;
    assert_ne!(gone, plain, "the changed word is louder than its row");

    std::fs::remove_dir_all(&dir).ok();
}

/// **`:history` with commits**: a rule under each of the first two
/// blocks, the commit's hash in the quiet ink at the end of its row, and
/// above its preview who wrote it and what they said, the text under
/// them coloured as the file.
#[test]
fn the_history_list_rules_its_blocks_and_heads_a_commit() {
    let dir = std::env::temp_dir().join(format!("yumete-history-blocks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&dir)
            .env("GIT_AUTHOR_NAME", "Ann Writer")
            .env("GIT_AUTHOR_EMAIL", "ann@example.org")
            .env("GIT_COMMITTER_NAME", "Ann Writer")
            .env("GIT_COMMITTER_EMAIL", "ann@example.org")
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    git(&["init", "-q", "-b", "main", "."]);
    let file = dir.join("a.md");
    std::fs::write(&file, "# A title\n\nThe first line.\n").unwrap();
    git(&["add", "a.md"]);
    git(&["commit", "-qm", "add the page"]);
    // The short hash as the list writes it: how far git abbreviates is
    // the machine's to say.
    let short = yumete_core::vcs::log_of(&file).unwrap().remove(0).short;

    let mut editor = Editor::new();
    editor.open_file(&file).unwrap();
    editor.execute(":%s/first/1st/").unwrap();
    editor.execute(":w").unwrap();
    editor.execute(":%s/1st/one/").unwrap();
    editor.execute(":history").unwrap();
    let config = Config::default();
    let ink = ink(&config);
    // Onto the commit: two unsaved rows, one saved, then it.
    for _ in 0..3 {
        editor.on_key(Key::Down);
    }
    let buf = render_with(&editor, &config, no_ime(), 120, 30);
    let rows: Vec<String> = (0..30).map(|y| row_text(&buf, y)).collect();
    // The list's rules, in its left part; the preview has a rule of its own.
    let rules = rows
        .iter()
        .filter(|r| r.chars().take(40).collect::<String>().contains("┄┄┄"))
        .count();
    assert_eq!(rules, 2, "{rows:#?}");
    let listed = rows
        .iter()
        .position(|r| r.contains("add the page") && r.contains(&short))
        .expect("the commit's row");
    let hash_at = column_of(&rows[listed], &short);
    // The highlighted row keeps its own two colours; one row up is a
    // rule, so the quiet ink is read off a list without the highlight.
    editor.on_key(Key::Up);
    let buf = render_with(&editor, &config, no_ime(), 120, 30);
    assert_eq!(
        buf[(hash_at, listed as u16)].style().fg,
        Some(ink.quiet()),
        "{rows:#?}"
    );
    assert_ne!(
        buf[(column_of(&rows[listed], "add"), listed as u16)]
            .style()
            .fg,
        Some(ink.quiet())
    );
    // The preview, back on the commit: its heading rows, then its text.
    editor.on_key(Key::Down);
    let buf = render_with(&editor, &config, no_ime(), 120, 30);
    let rows: Vec<String> = (0..30).map(|y| row_text(&buf, y)).collect();
    let who = rows
        .iter()
        .position(|r| r.contains(&format!("{short}  Ann Writer")))
        .expect("the hash and the author");
    assert!(
        rows[who + 1].matches("add the page").count() >= 1,
        "the message under them: {rows:#?}"
    );
    let text = rows
        .iter()
        .position(|r| r.contains('│') && r.contains("A title"))
        .expect("the commit's text");
    assert!(
        text > who + 2 && rows[text - 1].contains("├────") && rows[text - 1].contains("────┤"),
        "a rule between the heading and the text: {rows:#?}"
    );
    let title = buf[(column_of(&rows[text], "A title"), text as u16)]
        .style()
        .fg;
    assert_ne!(
        title,
        Some(ink.text()),
        "a Markdown heading in a heading's ink: {rows:#?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **A sentence in a preview's place is wrapped to the pane**, not cut at
/// its edge: a `:history` list brought back in another file says so in
/// every row's preview, and at the narrowest window that has a preview
/// pane the sentence takes two rows.
#[test]
fn a_notice_in_the_history_preview_is_wrapped_to_the_pane() {
    let dir = std::env::temp_dir().join(format!("yumete-history-notice-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, other) = (dir.join("a.md"), dir.join("b.md"));
    std::fs::write(&file, "one\n").unwrap();
    std::fs::write(&other, "other\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&file).unwrap();
    editor.execute(":%s/one/two/").unwrap();
    editor.execute(":history").unwrap();
    assert!(editor.picker().is_some(), "{}", editor.status());
    editor.on_key(Key::Esc);
    editor.open_file(&other).unwrap();
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('\''));
    assert!(editor.picker_preview_is_a_notice());
    let config = Config::default();
    let said = say!("history.another-file");
    let squeezed = |text: &str| -> String { text.chars().filter(|c| !c.is_whitespace()).collect() };
    let preview_of = |width: u16| -> Vec<String> {
        let buf = render_with(&editor, &config, no_ime(), width, 14);
        // The preview pane is the right-hand ring: what stands between
        // its two borders, on the rows that have them.
        (0..14)
            .map(|y| row_text(&buf, y))
            .filter_map(|row| {
                let cells: Vec<&str> = row.split('│').collect();
                (cells.len() >= 3).then(|| cells[cells.len() - 2].trim().to_string())
            })
            .filter(|cell| !cell.is_empty())
            .collect()
    };
    // Wide enough for the sentence: one row holds it.
    let wide = preview_of(140);
    assert!(
        wide.iter().any(|row| squeezed(row) == squeezed(&said)),
        "{wide:#?}"
    );
    // Too narrow for it: it runs on to the next row, and no part is lost.
    let narrow = preview_of(82);
    assert!(
        !narrow.iter().any(|row| squeezed(row) == squeezed(&said)),
        "it does not fit one row here: {narrow:#?}"
    );
    assert_eq!(squeezed(&narrow.concat()), squeezed(&said), "{narrow:#?}");
    std::fs::remove_dir_all(&dir).ok();
}

/// 色相：一半原墨，一半藍，**兩者一樣亮**（#501/#507）。
///
/// 有些字亮有些字暗，亮的就像強調——所以這一支的整個價值就在那個亮度差要小。
/// `ink` 量出來是 1.38:1；這裏要求 1.05:1 以內。
///
/// Warning: **只換一半。** 兩半都上色（暖配冷）的代價是整頁沒有一處是原墨；
/// 用 ink 色，只有藍色的那些詞才變色。
///
/// Warning: **本來有顏色的段落一點不碰**——標題的金、連結的藍照舊：色相轉過去就把
/// 人家的本色扔了（標題的金會變成藍黃）。
#[test]
fn the_hue_mark_keeps_one_half_in_plain_ink_at_one_brightness() {
    let mut editor = editor_with("## 第一章\n\n那年冬天，山下起了大雪。\n");
    editor.set_word_mark(yumete_cjk::WordMark::Color);
    editor.set_segmentation_visible(true);
    let config = Config::default();
    let buffer = render(&editor, &config, 60, 8);

    let y = (0..8u16)
        .position(|y| row_text(&buffer, y).contains('那'))
        .expect("那 is on the page") as u16;
    let text = row_text(&buffer, y);
    let ink_at = |ch: &str| -> (u8, u8, u8) {
        match buffer[(column_of(&text, ch), y)].style().fg {
            Some(ratatui::style::Color::Rgb(r, g, b)) => (r, g, b),
            other => panic!("{ch} 的墨不是 RGB：{other:?}"),
        }
    };
    let mut seen: Vec<(u8, u8, u8)> = Vec::new();
    for ch in ["那", "年", "冬", "天", "山", "下", "起", "了", "大", "雪"] {
        let ink = ink_at(ch);
        if !seen.contains(&ink) {
            seen.push(ink);
        }
    }
    assert_eq!(seen.len(), 2, "整段漢字只有兩種墨：{seen:?}");

    let plain = match ink(&config).text() {
        ratatui::style::Color::Rgb(r, g, b) => (r, g, b),
        other => panic!("原墨不是 RGB：{other:?}"),
    };
    assert!(seen.contains(&plain), "一半就是原墨：{seen:?} vs {plain:?}");

    let lum = |(r, g, b): (u8, u8, u8)| -> f64 {
        let f = |v: u8| {
            let v = f64::from(v) / 255.0;
            match v <= 0.03928 {
                true => v / 12.92,
                false => ((v + 0.055) / 1.055).powf(2.4),
            }
        };
        0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
    };
    let (hi, lo) = (
        lum(seen[0]).max(lum(seen[1])),
        lum(seen[0]).min(lum(seen[1])),
    );
    let apart = (hi + 0.05) / (lo + 0.05);
    assert!(apart < 1.05, "明度幾乎不動，量到 {apart:.3}:1：{seen:?}");

    // 標題是金的，而且**整行一種墨**——色相沒有插手。
    let hy = (0..8u16)
        .position(|y| row_text(&buffer, y).contains('章'))
        .expect("the heading is on the page") as u16;
    let head = row_text(&buffer, hy);
    let gold = buffer[(column_of(&head, "第"), hy)].style().fg;
    assert_eq!(
        buffer[(column_of(&head, "章"), hy)].style().fg,
        gold,
        "標題一種墨，沒有詞界：{head:?}"
    );
    // Its level's own colour (`##` is 墨香's second, not 金).
    assert_eq!(
        gold,
        ink(&config).prose(|p| p.headings[1]),
        "and still the heading's own colour"
    );
}

/// 線：字本身一點不動，只在詞下畫一條（#501）。
#[test]
fn the_line_mark_touches_the_writing_not_at_all() {
    let plain = {
        let mut editor = editor_with("那年冬天，山下起了大雪。\n");
        editor.set_segmentation_visible(false);
        render(&editor, &Config::default(), 60, 6)
    };
    let mut editor = editor_with("那年冬天，山下起了大雪。\n");
    editor.set_word_mark(yumete_cjk::WordMark::Line);
    editor.set_segmentation_visible(true);
    let marked = render(&editor, &Config::default(), 60, 6);

    let mut ruled = 0;
    for x in 0..24u16 {
        let (a, b) = (plain[(x, 0)].style(), marked[(x, 0)].style());
        assert_eq!(a.fg, b.fg, "第 {x} 格的字色沒動");
        assert_eq!(a.bg, b.bg, "第 {x} 格的底色沒動");
        if b.add_modifier.contains(Modifier::UNDERLINED) {
            ruled += 1;
            assert!(b.underline_color.is_some(), "線有自己的顏色");
        }
    }
    assert!(ruled > 0, "有詞被畫了線");
    assert!(ruled < 24, "不是整行都畫——那就沒有分界了");
}

/// **`:view-blame`** writes who committed the cursor's line after it, on
/// that line only; cuts the summary at the edge, and draws nothing when
/// even the name and the date have no room.
#[test]
fn the_cursor_line_says_who_committed_it() {
    let dir = std::env::temp_dir().join(format!("yumete-blame-draw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&dir)
            .env("GIT_AUTHOR_NAME", "Lin Qiu")
            .env("GIT_AUTHOR_EMAIL", "qiu@example.org")
            .env("GIT_COMMITTER_NAME", "Lin Qiu")
            .env("GIT_COMMITTER_EMAIL", "qiu@example.org")
            .output()
            .expect("git")
    };
    git(&["init", "-q", "."]);
    std::fs::write(dir.join("orchard.md"), "apples\npears\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "Plant the orchard by the old stone wall"]);
    let mut editor = Editor::new();
    editor.open_file(dir.join("orchard.md")).unwrap();
    editor.execute("view-blame on").unwrap();
    let config = Config::default();
    let buffer = render(&editor, &config, 80, 6);
    let first = row_text(&buffer, 0);
    assert!(first.contains("apples  Lin Qiu"), "{first:?}");
    assert!(
        first.contains("Plant the orchard by the old stone wall"),
        "{first:?}"
    );
    assert!(
        !row_text(&buffer, 1).contains("Lin Qiu"),
        "only the cursor's line"
    );
    let narrow = row_text(&render(&editor, &config, 40, 6), 0);
    assert!(
        narrow.contains("Lin Qiu") && narrow.trim_end().ends_with('…'),
        "{narrow:?}"
    );
    let tight = row_text(&render(&editor, &config, 20, 6), 0);
    assert!(
        !tight.contains("Lin"),
        "no room for the name and the date: {tight:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`Space g`, 存在改動文件**: every file git reports, staged
/// ones too, with VS Code's letter — green all staged, gold some not —
/// and the unsaved buffers with a `+`, a clean file among them.
#[test]
fn the_changed_files_picker_letters_what_git_says_and_marks_what_is_unsaved() {
    let dir = std::env::temp_dir().join(format!("yumete-changed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(ok, "git {args:?}");
    };
    for f in ["clean", "edited", "staged"] {
        std::fs::write(dir.join(format!("{f}.md")), format!("{f}\n")).unwrap();
    }
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "init"]);
    std::fs::write(dir.join("edited.md"), "edited\nmore\n").unwrap();
    std::fs::write(dir.join("staged.md"), "staged\nmore\n").unwrap();
    git(&["add", "staged.md"]);

    let mut editor = Editor::new();
    assert!(editor.set_working_dir(&dir));
    editor.open_file(dir.join("clean.md")).unwrap();
    editor.on_key(Key::Char('i'));
    editor.on_key(Key::Char('x'));
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('g'));
    let picker = editor.picker().expect("Space g opens it");
    let labels: Vec<&str> = picker.items().iter().map(|i| i.label()).collect();
    assert_eq!(
        labels,
        ["edited.md", "staged.md", "clean.md"],
        "git's, then the unsaved"
    );

    let config = Config::default();
    let buf = render_with(&editor, &config, no_ime(), 100, 24);
    let ink = ink(&config);
    // The leftmost: the list stands left of the preview, whose title
    // names the file too. Above the status line, which names the open
    // file as well.
    let find = |name: &str| -> (u16, u16) {
        (0..22u16)
            .filter_map(|y| {
                let row: String = (0..100u16)
                    .map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol()))
                    .collect();
                row.find(name)
                    .map(|at| (row[..at].chars().count() as u16, y))
            })
            .min()
            .unwrap_or_else(|| panic!("{name} not drawn"))
    };
    let (x, y) = find("staged.md");
    let letter = buf.cell((x - 2, y)).unwrap();
    assert_eq!(
        (letter.symbol(), letter.fg),
        ("M", ink.green()),
        "all staged: green"
    );
    let (x, y) = find("edited.md");
    let letter = buf.cell((x - 2, y)).unwrap();
    assert_eq!(
        (letter.symbol(), letter.fg),
        ("M", ink.gold()),
        "not staged: gold"
    );
    let (x, y) = find("clean.md");
    assert_eq!(
        buf.cell((x - 3, y)).unwrap().symbol(),
        "+",
        "unsaved, git sees nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A side-by-side diff of a working copy that lost a block its saved file
/// has: twenty lines kept, fifty-five gone, forty after. The working copy
/// has the keys, so the gone block is filler in its column right after
/// line 20, taller than the page.
fn a_diff_with_a_tall_gap(keymap: &str, scrolloff: usize) -> (Editor, Config) {
    let same = (1..=20).map(|i| format!("same {i:02}\n"));
    let gone = (1..=55).map(|i| format!("gone {i:02}\n"));
    let after = (1..=40).map(|i| format!("after {i:02}\n"));
    let text: String = same.chain(gone).chain(after).collect();
    let (mut editor, path) = editor_on_disk("gap.md", &text);
    editor.execute(&format!(":keymap {keymap}")).unwrap();
    editor.execute(":21,75d").unwrap();
    editor.execute(":diff").unwrap();
    let mut config = bare();
    config.editor.command_line = false;
    config.editor.scrolloff = scrolloff;
    ink(&config);
    std::fs::remove_file(path).ok();
    (editor, config)
}

/// One frame of the diff, told back to the editor as the loop tells it.
fn diff_frame(editor: &mut Editor, config: &Config, seats: &mut Seats) -> ratatui::buffer::Buffer {
    let (w, h) = (100, 22);
    let page = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[editor.live_pane()];
    settle_the_pages(editor, config, page);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
        .unwrap();
    if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
        editor.set_page_span(a, b);
        editor.set_page_top_row(seats[editor.live_pane()].top);
    }
    terminal.backend().buffer().clone()
}

/// The cursor's line, the first line of text in the working copy's
/// column and the filler rows above it, as nvim's `line('.')`, `w0` and
/// `topfill` count them in the same diff.
fn diff_view_state(editor: &Editor, buffer: &ratatui::buffer::Buffer) -> (usize, usize, usize) {
    let half = (buffer.area.width / 2) as usize;
    let column = |y: u16| -> String { row_text(buffer, y).chars().skip(half).collect() };
    let rows: Vec<String> = (1..buffer.area.height - 1).map(column).collect();
    let first = rows
        .iter()
        .position(|r| r.contains("same") || r.contains("after"))
        .expect("a line of text on the page");
    let words: Vec<&str> = rows[first].split_whitespace().collect();
    let n: usize = words[1].parse().unwrap();
    let line = match words[0] {
        "same" => n,
        _ => 20 + n,
    };
    (editor.cursor_line() + 1, line, first)
}

/// The diff with the page's top on line `top`, as `zt` puts it, and the
/// cursor on line `line`, each frame told back.
fn the_tall_gap_at(
    keymap: &str,
    scrolloff: usize,
    top: usize,
    line: usize,
) -> (Editor, Config, Seats) {
    let (mut editor, config) = a_diff_with_a_tall_gap(keymap, scrolloff);
    let mut seats = Seats::default();
    diff_frame(&mut editor, &config, &mut seats);
    editor.execute(&format!(":{top}")).unwrap();
    diff_frame(&mut editor, &config, &mut seats);
    for key in [Key::Char('z'), Key::Char('t')]
        .into_iter()
        .chain(std::iter::repeat_n(Key::Char('j'), line - top))
    {
        editor.on_key(key);
        diff_frame(&mut editor, &config, &mut seats);
    }
    (editor, config, seats)
}

/// [`diff_view_state`] after each of `keys`, a frame drawn after each.
fn the_tall_gap_after(
    keymap: &str,
    scrolloff: usize,
    (top, line): (usize, usize),
    keys: &[Key],
) -> Vec<(usize, usize, usize)> {
    let (mut editor, config, mut seats) = the_tall_gap_at(keymap, scrolloff, top, line);
    keys.iter()
        .map(|&key| {
            editor.on_key(key);
            let frame = diff_frame(&mut editor, &config, &mut seats);
            diff_view_state(&editor, &frame)
        })
        .collect()
}

/// **A page turned in a side-by-side diff counts the filler rows and goes
/// past a run taller than the page** (vim's `C-f` `C-b`, measured in nvim
/// 0.12 and vim 9.1 on the same diff and window): the page never shows
/// filler alone — at most one row less than the window above the next line
/// — and the cursor goes to the first line of text, after the filler.
/// It used to stand still: the page was read back from the span drawn,
/// whose first character is the end of the line the filler follows.
#[test]
fn a_page_turned_in_a_diff_goes_past_filler_taller_than_the_page() {
    let (f, b) = (Key::Ctrl('f'), Key::Ctrl('b'));
    // (cursor line, first line of text on the page, filler rows above it)
    assert_eq!(
        the_tall_gap_after("vim", 0, (20, 20), &[f, f, f, f, b, b, b, b]),
        [
            (21, 21, 19),
            (21, 21, 1),
            (38, 38, 0),
            (56, 56, 0),
            (57, 38, 0),
            (39, 21, 1),
            (21, 21, 19),
            (20, 3, 0)
        ]
    );
    assert_eq!(
        the_tall_gap_after("vim", 5, (15, 20), &[f, f, f, b, b, b]),
        [
            (21, 21, 19),
            (25, 21, 1),
            (43, 38, 0),
            (34, 21, 1),
            (21, 21, 19),
            (17, 3, 0)
        ]
    );
    // helix's page is the window's height, its cursor kept scrolloff in;
    // `空格 空格` is the same turn.
    let (down, up) = (Key::PageDown, Key::PageUp);
    let helix = [
        (21, 21, 14),
        (32, 27, 0),
        (52, 47, 0),
        (41, 27, 0),
        (21, 21, 14),
        (15, 1, 0),
    ];
    assert_eq!(
        the_tall_gap_after("helix", 5, (15, 20), &[down, down, down, up, up, up]),
        helix
    );
    let space = the_tall_gap_after("helix", 5, (15, 20), &[Key::Char(' '); 4]);
    assert_eq!([space[1], space[3]], [helix[0], helix[1]]);
}

/// **Half a page in a diff passes the filler as vim's does** (`C-d` `C-u`,
/// measured in nvim): the cursor moves that many lines of text, and the
/// view as many rows, the pages of filler alone passed as one.
#[test]
fn half_a_page_in_a_diff_goes_past_filler_taller_than_the_page() {
    let (d, u) = (Key::Ctrl('d'), Key::Ctrl('u'));
    assert_eq!(
        the_tall_gap_after("vim", 0, (20, 20), &[d, d, d, u, u, u]),
        [
            (30, 21, 10),
            (40, 21, 0),
            (50, 31, 0),
            (40, 21, 0),
            (30, 21, 10),
            (20, 20, 0)
        ]
    );
    assert_eq!(
        the_tall_gap_after("vim", 0, (11, 15), &[d, d]),
        [(25, 21, 15), (35, 21, 5)]
    );
    let helix = the_tall_gap_after("helix", 5, (15, 20), &[d, d, u, u]);
    assert_eq!(helix, [(30, 21, 1), (40, 30, 0), (30, 21, 1), (20, 10, 0)]);
}

/// **A line at a time, the view goes into the filler and past it**
/// (vim's `C-e` `C-y`, measured in nvim): the cursor stays on the line
/// the filler follows while that is on the page, scrolloff or not, then
/// goes to the line after it, the most filler above that line the page
/// can show.
#[test]
fn a_diff_scrolled_a_line_at_a_time_goes_past_filler() {
    let (e, y) = (Key::Ctrl('e'), Key::Ctrl('y'));
    let mut keys = vec![e; 6];
    keys.extend([y; 6]);
    assert_eq!(
        the_tall_gap_after("vim", 0, (18, 20), &keys),
        [
            (20, 19, 0),
            (20, 20, 0),
            (21, 21, 19),
            (21, 21, 18),
            (21, 21, 17),
            (21, 21, 16),
            (21, 21, 17),
            (21, 21, 18),
            (21, 21, 19),
            (20, 20, 0),
            (20, 19, 0),
            (20, 18, 0)
        ]
    );
    let mut keys = vec![e; 12];
    keys.push(y);
    let mut tops: Vec<(usize, usize, usize)> = (11..=20).map(|top| (20, top, 0)).collect();
    tops.extend([(21, 21, 19), (21, 21, 18), (21, 21, 19)]);
    assert_eq!(the_tall_gap_after("vim", 5, (15, 20), &keys), tops);
}

/// **The wheel scrolls a diff through its filler and past it**, under
/// either set of keys; helix's cursor, kept scrolloff in, goes to the line
/// after the filler as soon as only filler is left where it may stand.
#[test]
fn the_wheel_scrolls_a_diff_past_filler() {
    let size = Some(ratatui::layout::Size::new(100, 22));
    // Both pages start on line 15 or so with the cursor on line 20.
    for (keymap, top, states) in [
        (
            "vim",
            16,
            [
                (20, 14, 0),
                (20, 17, 0),
                (20, 20, 0),
                (21, 21, 19),
                (20, 18, 0),
                (20, 15, 0),
            ],
        ),
        (
            "helix",
            20,
            [
                (21, 21, 14),
                (21, 21, 11),
                (21, 21, 8),
                (21, 21, 5),
                (21, 21, 8),
                (21, 21, 11),
            ],
        ),
    ] {
        let (mut editor, config, mut seats) = the_tall_gap_at(keymap, 5, top, 20);
        let seen: Vec<_> = [false, false, false, false, true, true]
            .into_iter()
            .map(|back| {
                wheel_scroll(
                    &mut editor,
                    &config,
                    size,
                    &mut seats,
                    notch(back, 70, 10),
                    1,
                    false,
                );
                let frame = diff_frame(&mut editor, &config, &mut seats);
                diff_view_state(&editor, &frame)
            })
            .collect();
        assert_eq!(seen, states, "{keymap}");
    }
}

/// **The thumb dragged down a diff's bar moves the page through the filler
/// and past it**, never back up while the thumb goes down. The filler is
/// shown on the way, as much as the page can show above the line after it;
/// the page used to stay on the line the filler follows while the thumb
/// crossed it.
#[test]
fn the_thumb_dragged_over_a_diffs_filler_moves_one_way() {
    let size = Some(ratatui::layout::Size::new(100, 22));
    for keymap in ["vim", "helix"] {
        let (mut editor, config, mut seats) = the_tall_gap_at(keymap, 5, 1, 1);
        let bar =
            page_areas(&editor, &config, Rect::new(0, 0, 100, 22), 0).bars[editor.live_pane()];
        let mut pointer = Pointer::default();
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y),
        );
        let mut seen = Vec::new();
        for y in 1..bar.height {
            left_button(
                &mut editor,
                &config,
                size,
                &mut seats,
                &mut pointer,
                button("drag", bar.x, bar.y + y),
            );
            let frame = diff_frame(&mut editor, &config, &mut seats);
            let (_, line, filler) = diff_view_state(&editor, &frame);
            seen.push((line, filler));
        }
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", bar.x, bar.y),
        );
        // Further down is a later line, or more of the line after the filler.
        let rows: Vec<_> = seen
            .iter()
            .map(|&(line, f)| (line, usize::MAX - f))
            .collect();
        assert!(rows.is_sorted(), "{keymap}: {seen:?}");
        let most = if keymap == "vim" { 19 } else { 14 };
        assert!(seen.contains(&(21, most)), "{keymap}: {seen:?}");
        assert!(
            seen.iter().any(|&(line, _)| line > 21),
            "{keymap}: {seen:?}"
        );
    }
}
