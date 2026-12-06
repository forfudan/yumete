//! Every test of the terminal interface that has not moved beside its code.
//!
//! It is a child module of the crate root, so it sees the same private items
//! the code it tests does; it is a file of its own because none of it is
//! something you read while looking for how the interface works.

use super::*;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use yumete_cjk::grapheme_width;
use yumete_core::{DictionarySegmenter, Key};
use yumete_ime::Scheme;

/// **The pointer passing over the screen neither ends a half-typed word
/// nor costs a frame**; a click still ends the word, and the wheel still
/// leaves it.
#[test]
fn a_passing_pointer_keeps_the_composition_and_draws_nothing() {
    use ratatui::crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mouse = |kind| {
        Event::Mouse(MouseEvent {
            kind,
            column: 3,
            row: 4,
            modifiers: KeyModifiers::NONE,
        })
    };
    let moved = mouse(MouseEventKind::Moved);
    let click = mouse(MouseEventKind::Down(MouseButton::Left));
    let wheel = mouse(MouseEventKind::ScrollDown);
    assert!(!super::moves_the_caret(&moved, false));
    assert!(super::moves_the_caret(&click, false));
    assert!(!super::moves_the_caret(&click, true));
    assert!(!super::moves_the_caret(&wheel, false));
    let mut last = None;
    assert!(!super::worth_a_pass(&moved, false, &mut last));
    assert!(super::worth_a_pass(&click, false, &mut last));
    assert!(super::worth_a_pass(&wheel, false, &mut last));
}

/// **With hover wanted, the pointer coming to a new cell is passed on;
/// motion inside one cell is not, and with hover off none is.** A
/// click's cell counts as the last one seen, so the motion a terminal
/// reports on the cell it was clicked in is not news either.
#[test]
fn the_reader_passes_the_pointer_only_into_a_new_cell_and_only_for_hover() {
    use ratatui::crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let at = |kind, column, row| {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    let moved = |column, row| at(MouseEventKind::Moved, column, row);
    let mut last = None;
    assert!(
        super::worth_a_pass(&moved(3, 4), true, &mut last),
        "a new cell"
    );
    assert!(
        !super::worth_a_pass(&moved(3, 4), true, &mut last),
        "the same cell"
    );
    assert!(
        super::worth_a_pass(&moved(4, 4), true, &mut last),
        "the next cell"
    );
    assert!(super::worth_a_pass(
        &at(MouseEventKind::Down(MouseButton::Left), 6, 4),
        true,
        &mut last
    ));
    assert!(
        !super::worth_a_pass(&moved(6, 4), true, &mut last),
        "where it was clicked"
    );
    assert!(
        !super::worth_a_pass(&moved(9, 9), false, &mut last),
        "hover off: a new cell is nothing"
    );
    assert!(!super::worth_a_pass(&moved(9, 8), false, &mut last));
}

/// **A command's coloured complaint reaches the status line plain**:
/// decimo writes `Error:` in bold red even into a pipe.
#[test]
fn a_complaint_loses_its_terminal_colours() {
    let said =
        "\u{1b}[1m\u{1b}[91mError\u{1b}[0m\u{1b}[1m: \u{1b}[0msqrt() is undefined\n  sqrt(-1)\n";
    assert_eq!(
        super::without_escapes(said),
        "Error: sqrt() is undefined\n  sqrt(-1)\n"
    );
    let ran = super::Ran {
        said: String::new(),
        complained: said.to_string(),
        ok: false,
    };
    assert_eq!(ran.why(), "Error: sqrt() is undefined");
}

/// **A program that is not there is named, whichever route ran it**:
/// `:!` and `:run-in-terminal` read one rule, so neither says
/// "finished" for a shell's 127.
#[cfg(unix)]
#[test]
fn a_missing_program_is_named_on_every_route() {
    use std::os::unix::process::ExitStatusExt;
    use yumete_core::say;
    let ended = |code: i32| std::process::ExitStatus::from_raw(code << 8);
    assert_eq!(super::failed_run("sample-tool --flag", &ended(0)), None);
    assert_eq!(
        super::failed_run("sample-tool --flag", &ended(127)),
        Some(say!("shell.program-not-found", "sample-tool"))
    );
    assert_eq!(
        super::failed_run("sample-tool", &ended(126)),
        Some(say!("shell.program-not-runnable", "sample-tool"))
    );
    let other = super::failed_run("sample-tool", &ended(3)).unwrap();
    assert!(
        other.contains("sample-tool") && other.contains('3'),
        "{other}"
    );
}

/// **A program run without a shell is named the same way** when it is not
/// there: a language's `:format`, and a preview server, say what `:!` says
/// rather than the system's `No such file or directory`.
#[test]
fn a_missing_program_run_without_a_shell_is_named_as_by_the_shell() {
    use yumete_core::say;
    let absent = "yumete-sample-tool-that-is-not-installed";
    let want = say!("shell.program-not-found", absent);
    let dir = std::env::temp_dir().join(format!("yumete-absent-program-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.md");
    std::fs::write(&file, "一行。\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&file).unwrap();
    let mut config = Config::default();
    for kind in [yumete_config::RunKind::Filter, yumete_config::RunKind::Once] {
        config
            .language
            .entry("markdown".to_string())
            .or_default()
            .insert(
                "format".to_string(),
                yumete_config::Runner {
                    run: format!("{absent} {{file}}"),
                    kind,
                },
            );
        let run = yumete_core::editor::LanguageRun {
            verb: "format".to_string(),
            language: "markdown".to_string(),
            path: file.clone(),
        };
        assert_eq!(
            super::run_for_language(&mut editor, &config, &run),
            want,
            "{kind:?}"
        );
    }
    let server = super::Job::server(absent, &[], &file)
        .err()
        .expect("nothing to start");
    assert_eq!(server, want);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 把一行畫出來的字裏「寬字後面那個空格」擠掉，好照字面對句子（#497）。
///
/// `row_text` 逐格取符號，而一個漢字佔兩格——第二格是空的，所以「行 1, 列 1」裏
/// 每個漢字後面都多一個空格。擠掉連續空格再比，就不必把畫面上的間距寫進斷言裏。
fn squeezed(text: &str) -> String {
    let mut out = String::new();
    let mut blank = false;
    for c in text.chars() {
        match c == ' ' {
            true if blank => {}
            true => {
                blank = true;
                out.push(c);
            }
            false => {
                blank = false;
                out.push(c);
            }
        }
    }
    out
}

/// A whole novel goes through `!` without deadlocking.
///
/// The old `run_capturing` wrote all of stdin before reading any of
/// stdout, so any filter that answers as it reads — `cat` included —
/// blocked on its own full stdout while this side blocked filling its
/// stdin. It hung **on the main thread**: frozen screen, no keys, no `:w`,
/// and `kill -9` (which writes no recovery copy) as the only way out.
///
/// One megabyte, which is a long chapter and well past every pipe buffer
/// there is. The watchdog is the point of the test: without the fix this
/// never returns, and a test that hangs a CI runner for six hours is a
/// worse report than one that fails.
#[test]
fn a_long_manuscript_survives_the_pipe() {
    let text = "那年冬天，山路已經看不見了。\n".repeat(30_000);
    assert!(text.len() > 1_000_000, "{} bytes", text.len());
    let (tell, hear) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let ran = super::run_capturing("cat", Some(&text), std::path::Path::new("."));
        let _ = tell.send(ran.map(|r| (r.ok, r.said.len(), text.len())));
    });
    match hear.recv_timeout(std::time::Duration::from_secs(60)) {
        Ok(Ok((ok, said, sent))) => {
            assert!(ok, "cat should succeed");
            assert_eq!(said, sent, "everything that went in came back");
        }
        Ok(Err(err)) => panic!("the run failed: {err}"),
        Err(_) => panic!("deadlocked: stdin was written before stdout was read"),
    }
}

/// A filter that stops reading early is not a failed run.
///
/// `head -1` closes its stdin after the first line; the write that was
/// still going then fails with `BrokenPipe`. That is the filter's choice,
/// not an error to report — the exit status is what says whether the run
/// worked.
#[test]
fn a_filter_that_reads_only_the_first_line_is_not_an_error() {
    let text = "第一行\n".to_string() + &"後面的\n".repeat(200_000);
    let ran =
        super::run_capturing("head -1", Some(&text), std::path::Path::new(".")).expect("no error");
    assert!(ran.ok);
    assert_eq!(ran.said, "第一行\n");
}

/// 自動認詞裝上的詞要活過下一個按鍵（#491）。
///
/// 每個 worker 送**兩次**：答案，以及線程結束時 `Unlatch` 補的那條空的。
/// 收到空的那一輪不許無條件清空，不然剛裝進去的兩百個詞在下一個按鍵就
/// 沒了——`yume.md` 裏的「宇夢」掃多少遍都不著色。
/// **The browser's preview is said only when it starts**: where the
/// typesetter cannot be started, the status line says why, not that the
/// page is in the browser; the browser shows nothing, and the preview
/// opened only to be shown there goes.
#[test]
fn a_browser_preview_that_cannot_start_is_not_said_to_be_open() {
    let mut config = Config::default();
    let runner = yumete_config::Runner {
        run: "/nonexistent/yumete-no-typesetter {file}".to_string(),
        kind: yumete_config::RunKind::Server,
    };
    config.language.insert(
        "typst".to_string(),
        [("preview".to_string(), runner)].into_iter().collect(),
    );
    let mut editor = yumete_core::Editor::new();
    editor.show_in_the_browser(
        std::path::PathBuf::from("/nowhere/book.typ"),
        yumete_core::buffer::PreviewKind::Typst,
        false,
    );
    let (mut job, mut md_page) = (None, None);
    let why = "the terminal draws no pictures".to_string();
    let mut owed = Some(why.clone());
    follow_in_the_browser(&mut editor, &config, &mut job, &mut md_page, &mut owed);
    assert!(job.is_none());
    assert_ne!(editor.status(), say!("preview.in-the-browser", why));
    assert!(
        editor.status().contains("yumete-no-typesetter"),
        "{}",
        editor.status()
    );
    assert_eq!(editor.browser_preview(), None, "the browser shows nothing");
    assert!(
        editor.previews().is_empty(),
        "the preview opened for it went with it"
    );
}

/// **The browser's Markdown page is written again as the document
/// changes**: once the typing has been still, with a new stamp the
/// script in the open page sees and reloads for; taken away with the
/// preview.
#[test]
fn the_browser_s_markdown_page_is_written_again() {
    let dir = std::env::temp_dir().join(format!("yumete-md-page-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "# 甲\n").unwrap();
    let mut editor = yumete_core::Editor::new();
    editor.open_file(&note).unwrap();
    let id = editor.show_in_the_browser(
        note.clone(),
        yumete_core::buffer::PreviewKind::Markdown,
        false,
    );
    let mut page = MdPage::start(&editor, id, &note).unwrap();
    let html = std::fs::read_to_string(&page.page).unwrap();
    let first = format!("{}-1", std::process::id());
    assert!(
        html.contains("甲") && html.contains(&format!("var seen = \"{first}\"")),
        "{html}"
    );
    assert!(html.contains("location.reload()"));
    assert!(std::fs::read_to_string(&page.stamp)
        .unwrap()
        .contains(&first));
    // An edit: written once the typing has been still.
    editor.on_key(yumete_core::input::Key::Char('i'));
    editor.on_key(yumete_core::input::Key::Char('乙'));
    page.follow(&mut editor);
    assert!(page.due_in().is_some(), "waiting for the typing to settle");
    assert!(!std::fs::read_to_string(&page.page).unwrap().contains("乙"));
    page.changed = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
    page.follow(&mut editor);
    let second = format!("{}-2", std::process::id());
    assert!(std::fs::read_to_string(&page.page).unwrap().contains("乙"));
    assert!(std::fs::read_to_string(&page.stamp)
        .unwrap()
        .contains(&second));
    assert_eq!(page.due_in(), None);
    let (html, stamp) = (page.page.clone(), page.stamp.clone());
    page.remove();
    assert!(!html.exists() && !stamp.exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_empty_second_answer_does_not_undo_the_first() {
    use yumete_core::discover::Found;
    let mut editor = yumete_core::Editor::new();
    let found = vec![Found {
        word: "宇夢".to_string(),
        count: 24,
        cohesion: 1.0,
        entropy: 1.0,
    }];
    super::install_detected(&mut editor, &found);
    assert_eq!(editor.detected_word_count(), 1, "第一條答案裝上了");
    assert!(editor.joins_as_one("宇夢"), "裝上了就併得起來");
    // 守衛那條空的，下一輪到。
    super::install_detected(&mut editor, &[]);
    assert_eq!(editor.detected_word_count(), 1, "空的一條不許抹掉上一條");
    assert!(editor.joins_as_one("宇夢"), "下一個按鍵之後還在");
}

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
    let rules = rows.iter().filter(|r| r.contains("┄┄┄")).count();
    assert_eq!(rules, 2, "{rows:#?}");
    let listed = rows
        .iter()
        .position(|r| r.contains("add the page") && r.contains(&say!("history.commit")))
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
        text > who + 2,
        "a blank row between the heading and the text: {rows:#?}"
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

/// **A change of the layout draws the whole screen once; typing and
/// scrolling never do.** A split, a swap, a close, a sidebar and the
/// terminal's size each move a window; `:redraw` asks on its own.
#[test]
fn the_layout_moving_redraws_once_and_typing_never() {
    let mut editor = editor_with(&"一行字\n".repeat(80));
    let config = Config::default();
    let mut repaint = Repaint::default();
    let size = ratatui::layout::Size::new(80, 24);
    let mut turn = |editor: &mut Editor, size| {
        repaint.due(layout_of(editor, &config, size), editor.take_redraw())
    };
    assert!(
        !turn(&mut editor, size),
        "the first frame only notes the layout"
    );
    assert!(!turn(&mut editor, size), "nothing moved");
    for c in "ihello".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Esc);
    assert!(!turn(&mut editor, size), "typing");
    for key in [Key::Ctrl('d'), Key::Ctrl('e'), Key::Char('G')] {
        editor.on_key(key);
        assert!(!turn(&mut editor, size), "scrolling: {key:?}");
    }
    editor.execute(":vsplit").unwrap();
    assert!(turn(&mut editor, size), "a split");
    assert!(!turn(&mut editor, size), "once");
    for key in [Key::Ctrl('w'), Key::Char('H')] {
        editor.on_key(key);
    }
    assert!(turn(&mut editor, size), "a swap");
    for key in [Key::Ctrl('w'), Key::Char('q')] {
        editor.on_key(key);
    }
    assert!(turn(&mut editor, size), "a close");
    editor.execute(":sidebar-outline").unwrap();
    assert!(turn(&mut editor, size), "a sidebar");
    assert!(!turn(&mut editor, size), "once");
    let bigger = ratatui::layout::Size::new(100, 30);
    assert!(turn(&mut editor, bigger), "the terminal resized");
    assert!(!turn(&mut editor, bigger), "once");
    editor.execute(":redraw").unwrap();
    assert!(turn(&mut editor, bigger), "asked for");
    assert!(!turn(&mut editor, bigger), "asked once");
}

/// **A click gives the window under it the keys**: `window_at` names
/// the window by the rectangles the frame drew, and the editor hands it
/// the keys.
#[test]
fn a_click_finds_the_window_under_it() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mut editor = editor_with("那年冬天。\n");
    let config = Config::default();
    let one = editor.live_window();
    editor.execute(":vsplit").unwrap();
    let two = editor.live_window();
    assert_ne!(one, two);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 100, 20), 0);
    let click = |r: Rect| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: r.x + r.width / 2,
        row: r.y + r.height / 2,
        modifiers: KeyModifiers::NONE,
    };
    let size = Some(ratatui::layout::Size::new(100, 20));
    let seats = Seats::default();
    let leaves = editor.windows().leaves();
    let other = leaves.iter().position(|&w| w == one).unwrap();
    assert_eq!(
        window_at(&editor, &config, size, &seats, click(areas.panes[other])),
        Some(one)
    );
    editor.focus_window(one);
    assert_eq!(editor.live_window(), one, "the clicked window has the keys");
}

/// **A block is one cell drawn and two clicked**: the outer cell holds
/// an arrow saying what a click does — `>` opens the left side and `<`
/// closes it, the right side the other way round — in the paper's
/// colour on the block's; the cell beside it is the tab line's air and
/// still answers a click. The left block stands over the first window's
/// first column and the right one over the last window's scrollbar, in
/// a split too.
#[test]
fn a_block_is_an_arrow_in_one_cell_over_the_windows_edge() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mut editor = editor_with("那年冬天。\n");
    editor.execute(":new").unwrap();
    let config = Config::default();
    let (w, h) = (100u16, 20u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let click = |x: u16, y: u16| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    };
    let arrows = |editor: &Editor| {
        let areas = page_areas(editor, &config, Rect::new(0, 0, w, h), 0);
        let buffer = render(editor, &config, w, h);
        let [l, r] = areas.blocks;
        (
            buffer[(l.x, l.y)].symbol().to_string(),
            buffer[(r.x + r.width - 1, r.y)].symbol().to_string(),
        )
    };
    assert_eq!(
        arrows(&editor),
        (">".to_string(), "<".to_string()),
        "both closed: each opens toward the page"
    );
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let [left, right] = areas.blocks;
    assert_eq!(left.x, areas.panes[0].x, "over the window's first column");
    assert_eq!(
        right.x + right.width - 1,
        areas.bars[0].x,
        "over the window's scrollbar"
    );
    assert_eq!(areas.tabs.x, left.x + BLOCK, "the first tab after the air");
    let buffer = render(&editor, &config, w, h);
    let palette = ink(&config);
    assert_eq!(
        buffer[(left.x, left.y)].fg,
        palette.paper(),
        "the arrow knocked out in the paper's colour"
    );
    assert_eq!(
        buffer[(left.x, left.y)].bg,
        palette.at(yumete_config::rung::RULE),
        "on the closed block's grey"
    );
    assert_eq!(
        buffer[(left.x + 1, left.y)].symbol(),
        " ",
        "the air cell is blank"
    );
    assert_eq!(
        buffer[(left.x + 1, left.y)].bg,
        palette.at(yumete_config::rung::CHROME),
        "on the tab line's ground"
    );
    assert_eq!(
        sidebar_block_at(&editor, &config, size, click(left.x + 1, left.y)),
        Some(Side::Left),
        "the air answers a click"
    );
    assert_eq!(
        sidebar_block_at(&editor, &config, size, click(right.x, right.y)),
        Some(Side::Right)
    );
    assert_eq!(
        sidebar_block_at(&editor, &config, size, click(left.x + 2, left.y)),
        None,
        "the first tab is not the block"
    );
    editor.toggle_sidebar(Side::Left);
    editor.toggle_sidebar(Side::Right);
    assert_eq!(
        arrows(&editor),
        ("<".to_string(), ">".to_string()),
        "both open: each closes back to the edge"
    );
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(
        areas.blocks[0].x, areas.panes[0].x,
        "beside the open sidebar, over the window's first column"
    );
    assert_eq!(areas.blocks[1].x + 1, areas.bars[0].x, "over the scrollbar");
    editor.toggle_sidebar(Side::Left);
    editor.toggle_sidebar(Side::Right);
    editor.execute(":vsplit").unwrap();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(areas.panes.len(), 2, "two windows side by side");
    let first = areas.panes.iter().map(|p| p.x).min().unwrap();
    let last_bar = areas.bars.iter().map(|b| b.x).max().unwrap();
    assert_eq!(
        (areas.blocks[0].x, areas.blocks[1].x + 1),
        (first, last_bar),
        "a split: the outer window's edges"
    );
}

/// **A dragged border lands on the step whose real columns are nearest**,
/// judged after the text's keep and the other side's share; of steps
/// that come to the same columns the one set is kept, and past the
/// narrowest step it stays there: a drag never closes the side.
#[test]
fn a_dragged_border_snaps_to_the_nearest_step_it_would_really_get() {
    use yumete_core::sidebar::Width;
    let step = |n: usize| Width::every().find(|w| w.fraction().0 == n).unwrap();
    let one = |side: Side| {
        let mut asked = [None; 2];
        asked[side as usize] = Some(step(3));
        asked
    };
    // Two hundred columns, one side: 20, 40, 60, 80 and 100.
    for side in Side::BOTH {
        assert_eq!(snap_width(200, side, one(side), step(3), 58), step(3));
        assert_eq!(
            snap_width(200, side, one(side), step(3), 75),
            step(4),
            "80 is nearer than 60"
        );
        assert_eq!(
            snap_width(200, side, one(side), step(3), 300),
            step(5),
            "past the widest, the widest"
        );
        assert_eq!(snap_width(200, side, one(side), step(3), 19), step(1));
        assert_eq!(
            snap_width(200, side, one(side), step(3), 0),
            step(1),
            "at the window's edge, the narrowest"
        );
    }
    // Forty columns keep twenty-four for the text: 4/10 and 5/10 both
    // come to sixteen, and the one set stays.
    assert_eq!(
        columns_for(40, [Some(step(4)), None]),
        columns_for(40, [Some(step(5)), None])
    );
    assert_eq!(
        snap_width(40, Side::Left, [Some(step(5)), None], step(5), 40),
        step(5),
        "the same columns: kept"
    );
    assert_eq!(
        snap_width(40, Side::Left, [Some(step(4)), None], step(4), 40),
        step(4)
    );
    assert_eq!(
        snap_width(40, Side::Left, [Some(step(2)), None], step(2), 40),
        step(4),
        "the nearer of two alike"
    );
    // The other side's share counts: with the right at 5/10 in a hundred
    // columns the left's steps are squeezed, and the drag is judged by
    // what it would get.
    let both = |left: usize| [Some(step(left)), Some(step(5))];
    let gets: Vec<u16> = [1, 2, 3, 4, 5]
        .iter()
        .map(|&n| columns_for(100, both(n))[0])
        .collect();
    assert_eq!(
        gets,
        vec![10, 19, 25, 29, 33],
        "squeezed beside the other side"
    );
    assert_eq!(
        snap_width(100, Side::Left, both(2), step(2), 28),
        step(4),
        "29, not the 40 that 4/10 is of a hundred"
    );
    assert_eq!(
        snap_width(100, Side::Left, both(2), step(2), 22),
        step(2),
        "as near 19 as 25: the step set"
    );
    assert_eq!(
        snap_width(100, Side::Left, both(2), step(2), 2),
        step(1),
        "the narrowest, never closed"
    );
}

/// **No step squeezes an open side out of sight**: 1/10 beside 5/10 in a
/// forty-column window would come to two columns, which draws nothing;
/// it keeps three, taken from the other side. In every window with room
/// for a panel, every pair of steps leaves each open side a frame.
#[test]
fn no_step_squeezes_an_open_side_out_of_sight() {
    use yumete_core::sidebar::Width;
    let step = |n: usize| Width::every().find(|w| w.fraction().0 == n).unwrap();
    assert_eq!(columns_for(40, [Some(step(1)), Some(step(5))]), [3, 12]);
    assert_eq!(
        columns_for(40, [Some(step(5)), Some(step(1))]),
        [12, 3],
        "mirrored"
    );
    for total in 36..=240u16 {
        for left in Width::every() {
            for right in Width::every() {
                for asked in [
                    [Some(left), Some(right)],
                    [Some(left), None],
                    [None, Some(right)],
                ] {
                    let got = columns_for(total, asked);
                    for side in [0, 1] {
                        if asked[side].is_some() {
                            assert!(
                                got[side] as usize >= LEAST_PANEL,
                                "{total} {asked:?}: {got:?}"
                            );
                        }
                    }
                    let keep = (total / 3).max(24);
                    assert!(
                        got[0] + got[1] + keep <= total,
                        "{total} {asked:?}: {got:?} leaves the text its keep"
                    );
                }
            }
        }
    }
}

/// **A click inside a sidebar gives it the keys**, as a click on another
/// window does, on either side and whatever it shows: on a list's row it
/// moves the highlight there and opens nothing; on the title, the info
/// panel or the search panel's box it only takes the keys. Its frame
/// lights gold. A press on its inner wall takes the border instead, the
/// tab line's block still toggles, and a click back in the text gives
/// the keys back.
#[test]
fn a_click_inside_a_sidebar_gives_it_the_keys() {
    let config = Config::default();
    let (w, h) = (120u16, 20u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let dir = std::env::temp_dir().join(format!("yumete-click-side-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["alpha.md", "beta.md", "gamma.md"] {
        std::fs::write(dir.join(name), "# one\n").unwrap();
    }
    let mut editor = editor_with("first line\nsecond line\n");
    editor.execute(":new").unwrap();
    editor.note_window(w, h);
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    let click = |editor: &mut Editor, x: u16, y: u16| {
        let (mut seats, mut pointer) = (Seats::default(), Pointer::default());
        left_button(
            editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", x, y),
        );
        left_button(
            editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", x, y),
        );
    };
    let panels = |editor: &Editor| page_areas(editor, &config, Rect::new(0, 0, w, h), 0).panels;
    let pane = |editor: &Editor| page_areas(editor, &config, Rect::new(0, 0, w, h), 0).panes[0];

    // The tree, on the left: the third row is highlighted, nothing opened.
    editor.open_sidebar_at(&dir);
    let buffers = editor.buffer_count();
    let text = pane(&editor);
    click(&mut editor, text.x + 2, text.y + 1);
    assert_eq!(editor.panel_focus(), None, "the text has the keys back");
    let left = panels(&editor)[Side::Left as usize];
    let rows = editor.panel(Side::Left).unwrap().rows().len();
    assert!(rows >= 3, "three files listed");
    click(&mut editor, left.x + 3, left.y + 3);
    assert_eq!(
        editor.panel_focus(),
        Some(Side::Left),
        "the click gives the tree the keys"
    );
    assert_eq!(
        editor.panel(Side::Left).unwrap().selected(),
        2,
        "on the row clicked"
    );
    assert_eq!(editor.buffer_count(), buffers, "nothing opened");
    let buffer = render(&editor, &config, w, h);
    assert_eq!(
        buffer[(left.x, left.y + 1)].fg,
        ink(&config).gold(),
        "the frame lights gold"
    );
    // The title takes the keys and moves nothing.
    click(&mut editor, text.x + 2, text.y + 1);
    click(&mut editor, left.x + 3, left.y);
    assert_eq!(
        (
            editor.panel_focus(),
            editor.panel(Side::Left).unwrap().selected()
        ),
        (Some(Side::Left), 2),
        "the title"
    );
    // Past the last row: the keys, the highlight where it was.
    click(&mut editor, left.x + 3, left.y + left.height - 3);
    assert_eq!(
        editor.panel(Side::Left).unwrap().selected(),
        2,
        "below the rows"
    );

    // The wall facing the page holds the border, and focuses nothing.
    click(&mut editor, text.x + 2, text.y + 1);
    let wall = left.x + left.width - 1;
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", wall, left.y + 4),
    );
    assert_eq!(
        (pointer.border, editor.panel_focus()),
        (Some(Side::Left), None),
        "the border, not the keys"
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", wall, left.y + 4),
    );

    // The info panel on the right, opened without the keys: a click
    // gives them to it.
    editor.toggle_sidebar(Side::Right);
    let right = panels(&editor)[Side::Right as usize];
    assert_eq!(editor.panel_focus(), None);
    click(&mut editor, right.x + 4, right.y + 3);
    assert_eq!(
        editor.panel_focus(),
        Some(Side::Right),
        "the info panel takes the keys"
    );
    let text = pane(&editor);
    click(&mut editor, text.x + 2, text.y + 1);
    assert_eq!(editor.panel_focus(), None, "and gives them back");

    // The search panel, its box on the row under the title.
    editor.execute(":sidebar-search").unwrap();
    let text = pane(&editor);
    click(&mut editor, text.x + 2, text.y + 1);
    assert_eq!(editor.panel_focus(), None);
    let left = panels(&editor)[Side::Left as usize];
    click(&mut editor, left.x + 4, left.y + 1);
    assert_eq!(
        editor.panel_focus(),
        Some(Side::Left),
        "the search panel's box takes the keys"
    );

    // The block at the end of the tab line still opens and closes.
    let block = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).blocks[Side::Right as usize];
    click(&mut editor, block.x, block.y);
    assert!(
        editor.panel(Side::Right).is_none(),
        "the block closes the right side"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **The inner border drags the side through its steps, both sides
/// mirrored**: a press on any row of it holds it, a drag sets the step
/// live, the release lets go, a press let go where it was changes
/// nothing, and dragged back to the window's edge the side stays open at
/// its narrowest step. The border wears two `⣿` at its middle rows.
#[test]
fn dragging_a_sidebars_border_sets_its_step_or_closes_it() {
    use yumete_core::sidebar::Width;
    let config = Config::default();
    let (w, h) = (200u16, 20u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let step = |n: usize| Width::every().find(|s| s.fraction().0 == n).unwrap();
    let mut seats = Seats::default();
    for side in Side::BOTH {
        let mut editor = editor_with("那年冬天。\n");
        editor.note_window(w, h);
        editor.toggle_sidebar(side);
        let mut pointer = Pointer::default();
        let border = |editor: &Editor| {
            let p = page_areas(editor, &config, Rect::new(0, 0, w, h), 0).panels[side as usize];
            (
                match side {
                    Side::Left => p.x + p.width - 1,
                    Side::Right => p.x,
                },
                p,
            )
        };
        // The column a width of `n` columns puts the border in.
        let at = |n: u16| match side {
            Side::Left => n - 1,
            Side::Right => w - n,
        };
        let (x, panel) = border(&editor);
        assert_eq!(panel.width, 60, "3/10 out of the box");
        let buffer = render(&editor, &config, w, h);
        let gripped: Vec<u16> = (panel.y..panel.y + panel.height)
            .filter(|&y| buffer[(x, y)].symbol() == BORDER_GRIP)
            .collect();
        let middle = panel.y + (panel.height - 2) / 2;
        assert_eq!(
            gripped,
            vec![middle, middle + 1],
            "{side:?}: two rows at the middle"
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", x, panel.y + 3),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", x, panel.y + 3),
        );
        assert_eq!(
            editor.width_of(side),
            step(3),
            "{side:?}: a press let go changes nothing"
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", x, panel.y + 7),
        );
        assert_eq!(pointer.border, Some(side), "any row of the wall holds it");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", at(78), 0),
        );
        assert_eq!(editor.width_of(side), step(4), "{side:?}: nearest 80");
        assert_eq!(border(&editor).1.width, 80);
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", at(97), 15),
        );
        assert_eq!(editor.width_of(side), step(5), "live, as the pointer moves");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", at(45), 15),
        );
        assert_eq!(editor.width_of(side), step(2));
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", at(45), 15),
        );
        assert_eq!(pointer.border, None, "the release lets go");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", at(100), 15),
        );
        assert_eq!(
            editor.width_of(side),
            step(2),
            "{side:?}: a drag after the release moves nothing"
        );
        // Back to the window's edge: the narrowest step, still open.
        let (x, panel) = border(&editor);
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", x, panel.y + 2),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", at(1), 2),
        );
        assert!(
            editor.panel(side).is_some(),
            "{side:?}: a drag never closes the side"
        );
        assert_eq!(editor.width_of(side), step(1));
        assert_eq!(border(&editor).1.width, 20);
        assert_eq!(pointer.border, Some(side), "still held");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", at(1), 2),
        );
        // A closed side has no border to take.
        editor.toggle_sidebar(side);
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", x, panel.y + 2),
        );
        assert_eq!(
            pointer.border, None,
            "{side:?}: nothing to hold on a closed side"
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", at(100), 2),
        );
        assert!(
            editor.panel(side).is_none(),
            "{side:?}: a drag never opens a side"
        );
    }
}

/// **A few words, written here**, for the tests that need a line to cut
/// into more than single 漢字. The binary carries no bundled list, and an
/// installed 宇浩 is on some machines only, so without these CI would cut
/// one 漢字 at a time.
fn some_words() -> DictionarySegmenter {
    DictionarySegmenter::from_text("今天\n天氣\n很好\n山路\n你好\n世界\n那年\n冬天\n", 0)
}

/// An unavailable IME (no data), for tests that don't exercise composing.
///
/// Warning: **一份，不是一幀一份**。名字裏的「no data」是錯的，
/// 而且貴：沒有數據目錄的時候 `ImeSession::new` 退到二進制帶着的表
/// （`build_engine`），把編進去的靈明碼表（3.9 MB ＋ 符號表 0.12 MB）整個抄一
/// 份再建一遍索引。這
/// 一支在 `render`/`render_wrapped`/`render_vertical`/`render_caret`/
/// `keep_drawing` 裏頭，一幀一份的話 `"j".repeat(30)` 那幾條一條就是
/// 三十份，而量的是碼表，不是畫面（同 `what_a_frame_costs` 那一條的註釋）。
/// Warning: **一條執行緒一份，不是全進程一份**：`ImeSession` 不是 `Sync`
/// （引擎裏有 `RefCell` 與 `OnceCell`），所以 `LazyLock` 放不下它。測試跑
/// 在八條左右的執行緒上，於是八份，不是兩百五十份。漏掉的那一份留到進程
/// 結束——一個測試進程的事。
fn no_ime() -> &'static ImeSession {
    thread_local! {
        static ONE: &'static ImeSession =
            Box::leak(Box::new(ImeSession::new(Scheme::LINGMING, vec![])));
    }
    ONE.with(|one| *one)
}

/// Render `editor` with `config` and `ime` to an in-memory terminal buffer.
fn render_with(
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    // **The mood, before the first cell is painted** — the same omission
    // `:shot` once had, one floor down. `run` settles it at startup and
    // nothing else in a test does, so `MOOD` began light and turned dark
    // the first time a `:shot` test settled it: every other test that
    // compared a rendered colour against `Palette::of` was racing that one
    // flip, and about one run in four lost.
    crate::theme::settle(config, None);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, editor, config, ime, &mut viewport, None))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// **Which buffer a `:shot` is a picture of.** `Terminal::draw` swaps
/// ratatui's two buffers on its way out and resets the one it swaps in, so
/// `current_buffer_mut()` afterwards is blank paper, not the frame that was
/// just painted. Warning: `:shot html` and `:shot txt` (#189) must not read
/// from there, or they write a page of empty rows with the version footer
/// under it — a file that looks written and says nothing. `--shot` cannot
/// show it: that path asks the backend.
#[test]
fn a_picture_is_of_the_frame_draw_hands_back_not_the_one_it_reset() {
    let mut terminal = Terminal::new(TestBackend::new(16, 2)).unwrap();
    let drawn = terminal
        .draw(|frame| {
            frame.render_widget(ratatui::widgets::Paragraph::new("有字"), frame.area());
        })
        .map(|completed| completed.buffer.clone())
        .expect("draw one frame");
    assert!(buffer_to_text(&drawn).contains("有字"));
    let next = buffer_to_text(terminal.current_buffer_mut());
    let page: String = next.lines().take(2).collect();
    assert!(
        page.trim().is_empty(),
        "the next frame's paper is blank: {page:?}"
    );
}

/// Render with an unavailable IME (the common case for non-IME tests).
fn render(editor: &Editor, config: &Config, w: u16, h: u16) -> ratatui::buffer::Buffer {
    render_with(editor, config, no_ime(), w, h)
}

/// Render horizontally, settling the wrap width from the terminal width
/// first exactly as the event loop does, so `j` and the page agree on where
/// a row begins.
fn render_wrapped(editor: &mut Editor, config: &Config, w: u16, h: u16) -> ratatui::buffer::Buffer {
    // The window's writing, less the scrollbar's column when it keeps one.
    let w_text = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[0].width;
    let gutter = gutter_in(
        w_text as usize,
        editor.current_buffer().line_count(),
        config.editor.line_numbers,
        editor.has_a_problem_lane(),
    );
    editor.set_wrap_width((w_text as usize).saturating_sub(gutter));
    render(editor, config, w, h)
}

/// Render vertically, settling the 縱 length from the terminal height first
/// exactly as the event loop does, so motion and drawing agree.
fn render_vertical(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    // Ruby off: these read the slot grid itself, and the reading column
    // would step every coordinate in by a cell. `render_vertical_ruby`
    // covers the other side.
    editor.set_ruby(yumete_core::ruby::Dialects::NONE);
    render_vertical_with(editor, config, no_ime(), w, h)
}

/// Render, returning where the terminal's cursor was left.
fn render_caret(
    editor: &Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> (ratatui::buffer::Buffer, Option<Position>) {
    // **明暗要先定下來**，同 `render_with` 那一行（見那裏的說明）。Warning: 這一支
    // 漏了它，用它的測試就只有在**別的測試先定過**的時候纔綠，而紅的地方是
    // `Palette::of`，一個字都不提真正改動的東西。
    crate::theme::settle(config, None);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), &mut viewport, None))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    // **The block is painted into the page**, so the terminal is never
    // told where it is (on the vertical page as on the horizontal). Ask
    // the buffer first and fall back to the terminal, which is still where
    // a bar and an underscore live.
    let at = painted_caret(&buffer, config).or_else(|| terminal.get_cursor_position().ok());
    (buffer, at)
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

/// The whole style of the cell at `x, y`, stepping past the caret's block.
/// See [`ground_at`] — the ink is covered by it as much as the ground is.
fn style_at(buffer: &ratatui::buffer::Buffer, config: &Config, x: u16, y: u16) -> Style {
    let mut at = x;
    while under_the_caret(buffer, config, at, y) && at + 1 < buffer.area.width {
        at += 1;
    }
    buffer[(at, y)].style()
}

/// Whether the caret's block is painted over the cell at `x, y`.
///
/// Two cells wide at most, and reading one cell too many is harmless to
/// every caller: they are all asking about a run whose colour is the same
/// all the way along.
fn under_the_caret(buffer: &ratatui::buffer::Buffer, config: &Config, x: u16, y: u16) -> bool {
    painted_caret(buffer, config).is_some_and(|b| b.y == y && x >= b.x && x < b.x + 2)
}

/// Where the caret is, painted block first and the terminal's own after.
///
/// Every test that asks 「where is the caret」 goes through this: the block
/// is not the terminal's, so asking the terminal alone answers 「wherever
/// it was last left」, which is 0,0 and looks like a caret that never
/// moved.
fn caret_of(terminal: &mut Terminal<TestBackend>, config: &Config) -> Position {
    if let Some(at) = painted_caret(terminal.backend().buffer(), config) {
        return at;
    }
    terminal.get_cursor_position().expect("a caret somewhere")
}

/// Where the block cursor was painted, if it was.
///
/// The horizontal page does not hand its block to the terminal — it is
/// drawn by the editor, as on the vertical page — so a test asking
/// 「where is the caret」 reads the page, exactly as the reader does.
/// Insert's bar and 延伸's underscore are still the terminal's and paint
/// nothing, so this answers `None` for them.
fn painted_caret(buffer: &ratatui::buffer::Buffer, config: &Config) -> Option<Position> {
    // Warning: **Match the ground, not the whole style.** `Cell::set_style` patches
    // — a field the block leaves unset keeps whatever the cell had — so the
    // cell never compares equal to the style it was painted with.
    let block = crate::theme::Palette::of(config).reversed(Style::default());
    (0..buffer.area.height).find_map(|y| {
        (0..buffer.area.width)
            .find(|&x| {
                let cell = &buffer[(x, y)];
                cell.bg == block.bg.expect("the block has a ground") && Some(cell.fg) == block.fg
            })
            .map(|x| Position::new(x, y))
    })
}

/// Render vertically, returning where the terminal's cursor was left — the
/// caret, in Insert mode.
fn render_vertical_caret(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> (ratatui::buffer::Buffer, Option<Position>) {
    // **明暗要先定下來**，同 `render_caret`（見那裏的說明）：`painted_caret`
    // 問調色板，而調色板在明暗定下來之前問不得。
    crate::theme::settle(config, None);
    editor.set_layout(WritingLayout::Vertical);
    editor.set_ruby(yumete_core::ruby::Dialects::NONE);
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(editor, config);
    editor.set_zong_length(vertical::zong_length_for(config, h, lines, look));
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), &mut viewport, None))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    // **The block is painted into the page**, so the terminal is never
    // told where it is (on the vertical page as on the horizontal). Ask
    // the buffer first and fall back to the terminal, which is still where
    // a bar and an underscore live.
    let at = painted_caret(&buffer, config).or_else(|| terminal.get_cursor_position().ok());
    (buffer, at)
}

/// Render vertically with ruby layout on.
fn render_vertical_ruby(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    editor.set_ruby(yumete_core::ruby::Dialects::only(
        yumete_core::ruby::Dialect::Html,
    ));
    render_vertical_with(editor, config, no_ime(), w, h)
}

/// As [`render_vertical`], with a live IME session for the panel tests.
fn render_vertical_with(
    editor: &mut Editor,
    config: &Config,
    ime: &ImeSession,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    editor.set_layout(WritingLayout::Vertical);
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(editor, config);
    // From the page's own rectangle, exactly as the event loop does it —
    // otherwise these tests would be asking about a page nobody draws.
    let page = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[0];
    editor.set_zong_length(vertical::zong_length_for(config, page.height, lines, look));
    render_with(editor, config, ime, w, h)
}

/// A vertical-layout config with the decorations off, so tests read the
/// text grid itself.
/// The palette a test's config resolves to.
/// The palette a rendered frame will actually be painted in.
///
/// Warning: **Settles the mood first, exactly as every render helper does.**
/// `Palette::of` reads the global `MOOD`, and `render_with` sets it —
/// `settle(config, None)` with no terminal to ask means **dark**. A test
/// that took its palette *before* its first render would hold the
/// light one and compare it against a dark frame, and the failure reads
/// as「the ground is wrong」rather than「you asked two different
/// questions」— or a check like
/// `the_vertical_page_grounds_nothing_but_a_highlight` silently checks
/// nothing. Same family as `render_with`'s own Warning: , one floor
/// up: the mood is a global, so everybody who reads it has to settle it.
fn ink(config: &Config) -> crate::theme::Palette {
    crate::theme::settle(config, None);
    crate::theme::Palette::of(config)
}

/// **光標那一塊畫出來了嗎**——問底色，不問 `Modifier::REVERSED`。
///
/// 竪排的光標是**自己算出來的顏色**（`Palette::reversed`），不是交給終端的
/// 反顯屬性：一個漢字兩格，而第二格 ratatui 從來不發，顏色終端跟着頭一格走
/// 而屬性不跟，反顯在 Windows Terminal 上那一塊只亮左半格。頁面的底
/// 色是紙，光標那一塊不是，問這個就夠。
fn blocked(buffer: &ratatui::buffer::Buffer, x: u16, y: u16, ink: crate::theme::Palette) -> bool {
    buffer[(x, y)].style().bg == Some(ink.text())
}

fn vertical_config() -> Config {
    let mut config = Config::default();
    config.editor.layout = WritingLayout::Vertical;
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    config
}

/// **Every cursor is drawn, in every mode, on a line end too**
/// (as helix draws them): a second cursor stays when insert mode begins
/// (a caret has no width), and one standing on a line break is not cut
/// off at the row's last character.
#[test]
fn every_cursor_is_drawn_in_insert_mode_and_on_a_line_end() {
    let config = Config::default();
    let ink = ink(&config);
    let (w, h) = (40u16, 8u16);
    // Whether the cell just after `word` on its row wears the selection's
    // ground, and the same for the cell under `word`'s first letter.
    let lit_after = |editor: &Editor, word: &str, offset: usize| -> bool {
        let mut seats = Seats::default();
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        for y in 0..h {
            let row: String = (0..w).map(|x| buffer[(x, y)].symbol()).collect();
            if let Some(at) = row.find(&format!("  {word} ")) {
                let x = (at + 2 + offset) as u16;
                return buffer[(x, y)].style().bg == Some(ink.selection());
            }
        }
        panic!("no row holds {word:?}");
    };
    let press = |editor: &mut Editor, keys: &[Key]| {
        for &key in keys {
            editor.on_key(key);
        }
    };

    // `A` on three lines: the two secondaries sit on line breaks.
    let mut editor = editor_with("ab\nabcd\nabc\n");
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    press(
        &mut editor,
        &[Key::Char('%'), Key::Alt('s'), Key::Char('A')],
    );
    assert!(lit_after(&editor, "abcd", 4), "insert mode, on the break");
    assert!(lit_after(&editor, "abc", 3), "insert mode, on the break");

    // `i` on cursors: the cell after each caret.
    let mut editor = editor_with("ab\nabcd\nabc\n");
    press(
        &mut editor,
        &[Key::Char('j'), Key::Char('C'), Key::Char('i')],
    );
    assert!(lit_after(&editor, "abcd", 0), "insert mode, on a character");
    assert!(!lit_after(&editor, "abcd", 1), "one cell, not two");
    // `i` on selections keeps them, drawn whole while typing, as helix.
    let mut editor = editor_with("ab\nabcd\nabc\n");
    press(
        &mut editor,
        &[Key::Char('%'), Key::Alt('s'), Key::Char('i')],
    );
    assert!(lit_after(&editor, "abcd", 0) && lit_after(&editor, "abcd", 3));

    // Normal mode: `C` from a line's break puts the first cursor there.
    let mut editor = editor_with("ab\nabcd\nabc\n");
    press(
        &mut editor,
        &[Key::Char('l'), Key::Char('l'), Key::Char('C')],
    );
    assert!(lit_after(&editor, "ab", 2), "normal mode, on the break");
}

/// **While `v` is on, the primary cursor keeps its block**: after `v`
/// `jjjj` `s2` the first `2` has a block as the four others do, not only
/// the terminal's underline; helix paints it too.
#[test]
fn the_primary_keeps_its_block_in_select_mode() {
    let config = Config::default();
    let ink = ink(&config);
    let mut editor = editor_with("a2\nb2\nc2\n");
    for key in [
        Key::Char('v'),
        Key::Char('j'),
        Key::Char('j'),
        Key::Char('l'),
        Key::Char('s'),
        Key::Char('2'),
        Key::Enter,
    ] {
        editor.on_key(key);
    }
    assert!(editor.is_extending());
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(30, 6)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let at = caret_of(&mut terminal, &config);
    let buffer = terminal.backend().buffer().clone();
    let cell = &buffer[(at.x, at.y)];
    assert_eq!(cell.symbol(), "2");
    assert_eq!(
        cell.style().bg,
        ink.reversed(Style::default()).bg,
        "the primary's block"
    );
}

/// **全窗裏一行記錄選起來是一條，不是幾段**。
///
/// 兩件一起：底色不只上在**光標那一格**上，不然 `x` 選一整行，亮的只有最
/// 後一格；而光標落在行尾那道牆上（`x` 把頭放在那裏），按格子的起點去數就
/// 數過了格子的內容，`window_at` 不許當成「光標被帶出欄外」把那一格捲了——
/// 不然 `dog` 畫成 `<g`，而那一行根本沒人在打字。
#[test]
fn a_record_selected_in_the_pane_lights_as_one_band() {
    let config = Config::default();
    let ink = ink(&config);
    // **ASCII only.** `TestBackend` leaves the second cell of a wide
    // glyph `Reset`, so a 漢字 row reads as 「第 二 條」 and every other
    // cell of the band looks unlit.
    let mut editor =
        editor_with("| who | verb |\n| --- | --- |\n| ann | sings |\n| bob | reads |\n");
    let mut seats = Seats::default();
    let (w, h) = (40u16, 8u16);
    let row_of = |editor: &Editor, seats: &mut Seats| -> (String, Vec<bool>) {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), seats, None))
            .unwrap();
        let y = caret_of(&mut terminal, &config).y;
        let buffer = terminal.backend().buffer().clone();
        let text: String = (0..w).map(|x| buffer[(x, y)].symbol()).collect();
        let lit = (0..w)
            .map(|x| buffer[(x, y)].style().bg == Some(ink.selection()))
            .collect();
        (text, lit)
    };

    for key in [' ', 't', 't', 'j'] {
        editor.on_key(Key::Char(key));
    }
    // 下到中層：這一條按光標那一行取色，而頂層没有光標。
    editor.on_key(Key::Enter);
    editor.on_key(Key::Char('x'));
    let (text, lit) = row_of(&editor, &mut seats);
    // **沒有被捲。** 那一格原樣畫着，`<` 不在這一行上。
    assert!(text.contains("reads"), "那一格原樣畫着：{text}");
    assert!(!text.contains('<'), "沒有被捲：{text}");
    // **亮的是一條，中間不斷。** 取頭尾之間每一格，一格不亮就是斷了。
    let first = lit.iter().position(|&on| on).expect("總得亮一段");
    let last = lit.iter().rposition(|&on| on).expect("總得亮一段");
    assert!(last > first + 4, "一整行記錄，不是一格：{text}");
    assert!(
        lit[first..=last].iter().all(|&on| on),
        "中間斷了：\n{text}\n{}",
        lit.iter()
            .map(|&on| if on { '#' } else { '.' })
            .collect::<String>()
    );
    // 兩格都在裏面——牆兩邊的字都亮着。
    let band: String = (first..=last)
        .map(|x| text[..].chars().nth(x).unwrap_or(' '))
        .collect();
    // 光標那一格畫的是光標,不是選中的底,所以帶子停在它前面一格。
    assert!(
        band.contains("bob") && band.contains("rea"),
        "兩格都在帶子裏：{band}"
    );
}

/// **隔行底色數的是記錄，不是寫出來的行**。
///
/// 一條跨三行的記錄把它後面每一行往下推三行而只往下推一行記錄，按寫出來的行
/// 數（`line - base + 2`）的話，從那裏到檔尾條紋整個錯開，連着兩行同色。
#[test]
fn the_stripes_count_records_not_lines() {
    let config = Config::default();
    let _ = ink(&config); // 先定下明暗，再讀底色（§5.12.58）。
    let dir = std::env::temp_dir().join(format!("yumete-stripes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 第 3 條跨兩行，第 4 條跨三行——兩種高度，一種偶一種奇。
    let mut text = String::from("c1,c2,c3\n");
    for i in 1..=8 {
        match i {
            3 => text.push_str("r3a,\"one\ntwo\",r3c\n"),
            4 => text.push_str("r4a,\"one\ntwo\nthree\",r4c\n"),
            _ => text.push_str(&format!("r{i}a,r{i}b,r{i}c\n")),
        }
    }
    let csv = dir.join("stripes.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    assert!(editor.enter_table(), "{}", editor.status());
    let mut seats = Seats::default();
    let (w, h) = (40u16, 20u16);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    // 每一條記錄畫在哪一行上——按它第一行的畫面行找，用行號欄認。
    let rows: Vec<(usize, u16)> = (0..h)
        .filter_map(|y| {
            let text: String = (0..w).map(|x| buffer[(x, y)].symbol()).collect();
            let n: String = text
                .chars()
                .take_while(|c| *c == ' ' || c.is_ascii_digit())
                .collect();
            n.trim().parse::<usize>().ok().map(|n| (n, y))
        })
        .collect();
    assert!(rows.len() >= 8, "八條記錄都在畫面上：{rows:?}");
    // 相鄰兩條記錄的底色必須不同，一條之內必須相同。
    let ground = |y: u16| buffer[(w - 2, y)].style().bg;
    for pair in rows.windows(2) {
        let (n, y) = pair[0];
        let (m, next) = pair[1];
        assert_ne!(ground(y), ground(next), "記錄 {n} 和 {m} 同色");
        for inner in (y + 1)..next {
            assert_eq!(
                ground(inner),
                ground(y),
                "記錄 {n} 自己的第 {inner} 行變了色"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **一個光標不給自己以外的格子上底色，不管那一格是不是空的**——空格子上的
/// 光標也不許亮兩格。
///
/// 空格子是一個位置，寬度是零，而這個編輯器的光標**蓋住它站的那個字**，所以
/// 「站着不動」在空格子上是一片一字符寬的選區，而那一個字符是**牆**。三處各
/// 自會上當：牆那一邊的格子也算被選到、「整格被選到」又讓它亮滿換行那一行的
/// 每一行、而 `b > to` 把光標讀成「選區越過了這一格」於是亮滿整格的寬。
///
/// 站着的那一格由**光標塊**畫（`blocked`），選中的底一格都不該有。真的選區
/// 一點不變，空格子照樣在帶子裏——上一條測的就是那個。
#[test]
fn a_caret_on_an_empty_cell_lights_no_cell_at_all() {
    let config = Config::default();
    let ink = ink(&config);
    // **ASCII only** — 同上一條：寬字的第二格 `TestBackend` 不發。
    // **逗號，不是豎線**：豎線表格的空格子裏有個空格，寬度是一；逗號表格的
    // 空格子寬度是零，而零寬正是這一條要測的那件事。
    let mut editor = editor_with("who,note,tag\nann,,\nbob,,\n");
    let mut seats = Seats::default();
    let (w, h) = (40u16, 8u16);
    // 光標那一行上，上了選中底色的格子；外加光標塊在不在它該在的地方。
    let look = |editor: &Editor, seats: &mut Seats| -> (Vec<bool>, bool) {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), seats, None))
            .unwrap();
        let at = caret_of(&mut terminal, &config);
        let buffer = terminal.backend().buffer().clone();
        let lit = (0..w)
            .map(|x| buffer[(x, at.y)].style().bg == Some(ink.selection()))
            .collect();
        (lit, blocked(&buffer, at.x, at.y, ink))
    };

    // 全窗，走進那個空格子。`Tab` 走一格，`l` 走一個字。
    for key in [' ', 't', 't', 'j'] {
        editor.on_key(Key::Char(key));
    }
    editor.on_key(Key::Tab);
    // **這一條問的是光標塊**，而頂層没有光標——整格是單位，記號是縫裏那兩
    // 道金邊。所以先下到中層。
    editor.on_key(Key::Enter);
    assert_eq!(
        editor.cell_position().map(|(_, c)| c),
        Some(1),
        "{}",
        editor.status()
    );
    let (lit, cursor) = look(&editor, &mut seats);
    let band = |lit: &[bool]| {
        lit.iter()
            .map(|&on| if on { '#' } else { '.' })
            .collect::<String>()
    };
    assert!(cursor, "站着的那一格看得見");
    assert_eq!(
        lit.iter().filter(|&&on| on).count(),
        0,
        "一格都没上底：{}",
        band(&lit)
    );

    // 隔壁那一格也是空的——牆兩邊不許一起亮。
    editor.on_key(Key::Tab);
    assert_eq!(
        editor.cell_position().map(|(_, c)| c),
        Some(2),
        "{}",
        editor.status()
    );
    let (lit, cursor) = look(&editor, &mut seats);
    assert!(cursor, "站着的那一格看得見");
    assert_eq!(
        lit.iter().filter(|&&on| on).count(),
        0,
        "一格都没上底：{}",
        band(&lit)
    );
}

/// #726: the cursor location in a table in insert mode.
///
/// A cell longer than the column it sits in, drawn from its first
/// character, would let the tail — which is where the typing is — fall off
/// the right edge, and the caret would stop at the column's last cell:
/// every further keystroke would change the file and nothing on the page.
/// The cell scrolls inside itself, the way the query boxes do.
#[test]
fn a_cell_scrolls_inside_itself_so_the_caret_cannot_be_typed_off_the_page() {
    let config = Config::default();
    let _ = ink(&config);
    let mut editor = editor_with("| 名 | 說明 |\n| --- | --- |\n| 甲 | 第一條 |\n");
    let mut seats = Seats::default();
    let (w, h) = (36u16, 8u16);
    // The caret's row as drawn, and the character the cursor stands on.
    let look = |editor: &Editor, seats: &mut Seats| -> (String, String) {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), seats, None))
            .unwrap();
        let at = caret_of(&mut terminal, &config);
        let row: String = (0..w)
            .map(|x| terminal.backend().buffer()[(x, at.y)].symbol())
            .collect();
        (
            row,
            terminal.backend().buffer()[(at.x, at.y)]
                .symbol()
                .to_string(),
        )
    };
    // 全窗, into the second column, and type far past its width.
    //
    // **摺起, asked for.** Scrolling a cell inside itself is
    // what the cap does when the tail has nowhere else to go; 軟折行 — what
    // the pane opens with — gives it somewhere, draws it underneath and
    // never scrolls. So this is the ring's second stop, which is the state
    // #726 is about.
    for key in [' ', 't', 't', ' ', 't', 'w', 'l', 'i'] {
        editor.on_key(Key::Char(key));
    }
    for key in "一二三四五六七八九十甲乙丙丁戊己庚辛壬癸".chars() {
        editor.on_key(Key::Char(key));
        let (row, under) = look(&editor, &mut seats);
        // **What was just typed is on the page**, past the fifteenth
        // character too.
        assert!(
            row.contains(key),
            "typing {key} left nothing on the page:\n{row}"
        );
        // **And the cursor is not standing on a mark.** A cell is reserved
        // at each end for them, so the caret has its own.
        assert!(
            under != yumete_core::mdtable::FOLD_MARK && under != yumete_core::mdtable::HEAD_MARK,
            "the caret is sitting on the {under} that says the cell is cut:\n{row}"
        );
    }
    // Once it has scrolled, the cell says so at the front — the one thing
    // `>` cannot say, because at the end of a long cell there is no tail
    // left for it to mark (see `mdtable::HEAD_MARK`).
    let (row, _) = look(&editor, &mut seats);
    assert!(!row.contains('一'), "the head has scrolled away:\n{row}");
    assert!(row.contains('癸'), "and the tail is on the page:\n{row}");
    assert!(
        row.contains(yumete_core::mdtable::HEAD_MARK),
        "a scrolled cell says its head is behind it:\n{row}"
    );
}

/// The same cell under **軟折行**, which is what the pane opens with:
/// the tail is drawn underneath instead of scrolled away, so
/// nothing typed ever leaves the page and no head is left behind.
///
/// It also covers [`table::char_at`]'s own bottom row: the hit test must
/// walk the rows `while line <= bottom`-style, including the last one, or
/// a click anywhere in it answers 「the first of its drawn lines」 — and
/// `the_caret_reads_back` says so the moment a cell of that row has two
/// of them.
#[test]
fn a_wrapped_cell_keeps_everything_typed_on_the_page() {
    let config = Config::default();
    let _ = ink(&config);
    let mut editor = editor_with("| 名 | 說明 |\n| --- | --- |\n| 甲 | 第一條 |\n");
    let mut seats = Seats::default();
    let (w, h) = (36u16, 8u16);
    for key in [' ', 't', 't', 'l', 'i'] {
        editor.on_key(Key::Char(key));
    }
    assert!(
        editor.cell_wrap(),
        "the pane opens on 軟折行: {}",
        editor.status()
    );
    let typed = "一二三四五六七八九十甲乙丙丁戊己庚辛壬癸";
    for key in typed.chars() {
        editor.on_key(Key::Char(key));
    }
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let page: String = (0..h)
        .map(|y| {
            (0..w)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    for c in typed.chars() {
        assert!(page.contains(c), "{c} is on the page:\n{page}");
    }
    assert!(
        !page.contains(yumete_core::mdtable::HEAD_MARK),
        "and nothing has scrolled off the front:\n{page}"
    );
}

/// **The column the right edge cuts wraps at the edge** under 折行: with
/// the caret in the first column, a long second column wider than what
/// is left of the window still has every character on the page.
#[test]
fn a_wrapped_column_the_edge_cuts_keeps_every_character_on_the_page() {
    let config = Config::default();
    let _ = ink(&config);
    let long = "子丑寅卯辰巳午未申酉戌亥".repeat(3) + "金木水火土";
    let mut editor = editor_with(&format!(
        "| 名 | 說明 |\n| --- | --- |\n| A | 短 |\n| B | {long} |\n"
    ));
    let mut seats = Seats::default();
    let (w, h) = (36u16, 12u16);
    for key in [' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    assert!(
        editor.cell_wrap(),
        "the pane opens on 軟折行: {}",
        editor.status()
    );
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let page: String = (0..h - 2)
        .map(|y| {
            (0..w)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    // Read back in order: a character the edge swallowed leaves a gap
    // that a per-character search would not see, since each one recurs.
    let read: String = page.chars().filter(|c| long.contains(*c)).collect();
    assert_eq!(read, long, "the cell reads back whole:\n{page}");
}

/// **`table_row_lines` cuts a tall row and opens the cursor's.** A row
/// past the cap keeps that many lines, the last ending in `…`; the row
/// under the cursor is drawn whole; and the row after the cut one is
/// still on the page.
#[test]
fn a_row_past_the_cap_is_cut_and_the_cursors_row_opens_whole() {
    let config = Config::default();
    let _ = ink(&config);
    let long = "子丑寅卯辰巳午未申酉戌亥".repeat(6) + "金木水火土";
    let mut editor = editor_with(&format!(
        "| 名 | 說明 |\n| --- | --- |\n| A | 短 |\n| B | {long} |\n| C | 尾 |\n"
    ));
    editor.set_table_row_lines(2);
    let mut seats = Seats::default();
    let (w, h) = (60u16, 12u16);
    for key in [' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    assert!(
        editor.cell_wrap(),
        "the pane opens on 軟折行: {}",
        editor.status()
    );
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut page = |editor: &Editor| -> String {
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        // The grid only: the status line cuts a long file name with `…`.
        (0..h - 2)
            .map(|y| {
                (0..w)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let cut = page(&editor);
    assert_eq!(
        editor
            .cell_position()
            .map(|(row, _)| editor.table_row_start(row)),
        Some(2),
        "on A:\n{cut}"
    );
    assert!(cut.contains('…'), "B is cut:\n{cut}");
    assert!(!cut.contains('土'), "B's last line is not drawn:\n{cut}");
    assert!(cut.contains('尾'), "C is still on the page:\n{cut}");
    editor.on_key(Key::Char('j'));
    let open = page(&editor);
    assert!(!open.contains('…'), "the cursor's row is not cut:\n{open}");
    for c in long.chars() {
        assert!(open.contains(c), "{c} is on the page:\n{open}");
    }
    assert!(open.contains('尾'), "C follows it:\n{open}");
    editor.set_table_row_lines(0);
    editor.on_key(Key::Char('k'));
    let whole = page(&editor);
    assert!(
        whole.contains('土') && !whole.contains('…'),
        "no cap, nothing cut:\n{whole}"
    );
}

/// Type `text` into a fresh editor and return to Normal mode.
///
/// As Markdown, said up front: a scratch is plain text until its writing
/// says otherwise, and these fixtures are Markdown however little of it
/// they hold.
fn editor_with(text: &str) -> Editor {
    let mut editor = Editor::new();
    editor.execute(":syntax markdown").unwrap();
    editor.on_key(Key::Char('i'));
    for c in text.chars() {
        editor.on_key(if c == '\n' { Key::Enter } else { Key::Char(c) });
    }
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    editor
}

/// **The net itself is not cut.** [`the_caret_reads_back`] runs on every
/// frame this crate draws, so all of these tests are its net — and a net
/// that stopped catching anything would look exactly like a green run.
/// This hands it a cell the caret is not in and expects it to say so.
#[test]
#[should_panic(expected = "reads back as")]
fn the_frame_says_so_when_the_caret_is_drawn_off_its_character() {
    let config = Config::default();
    let mut editor = editor_with("一行\n二行\n三行\n");
    editor.set_wrap_width(20);
    let area = Rect::new(0, 0, 24, 8);
    let seats = Seats::default();
    // The caret is on line 1; row 0 of the page is where it is drawn. Row
    // 1 holds a different character, which is the whole complaint.
    let at = (
        gutter_width(
            editor.current_buffer().line_count(),
            config.editor.line_numbers,
            false,
        ) as u16,
        1,
    );
    the_caret_reads_back(&editor, &config, area, &seats, at, None);
}

/// The rule: a tab renders unstably, so apart from the text area there
/// must be no tab anywhere on the screen.
///
/// Not one guard per drawing path — about thirty of them draw spans that
/// never see [`drawable`] — but one sweep at the end, because every path
/// ends in a cell. So this test does not ask a particular path to behave;
/// it asks the *frame* whether anything got through, which is the only
/// question that stays answered when a thirty-first path is written.
///
/// **It passes with the sweep taken out**, and that is worth writing down
/// rather than hiding: every path a control character can reach is
/// already stopped upstream, so the sweep closes no hole that is open.
/// What it buys is that the next span cannot open one, and that the rule
/// has an address instead of thirty.
#[test]
fn no_cell_of_a_frame_holds_a_character_the_terminal_obeys() {
    // **A file whose name holds a tab**, which is the case no guard
    // upstream covers: the tab bar and the pane title take the name and
    // hand it straight to a span. One `curl` of a badly-made archive puts
    // one on disk.
    //
    // Warning: **not on Windows**. A control character is no
    // legal part of a filename there — `fs::write` answers
    // `InvalidFilename` — so that row takes a plain name and the rest of
    // this test carries it: a tab in the text, under the cursor, in the
    // status line and in a message.
    let dir = std::env::temp_dir().join(format!("yumete-tab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory to write in");
    let path = dir.join(match cfg!(windows) {
        true => "tab.txt",
        false => "ta\tb.txt",
    });
    std::fs::write(&path, "ch\t錐\n").expect("a file to open");

    // …and a status line with a tab under the cursor, a message quoting
    // one, and a buffer whose text is full of them.
    let mut editor = Editor::new();
    editor.open_file(&path).expect("open it");
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Char('l'));
    editor.set_status("a\tb\u{1b}[31m".to_string());
    for (w, h) in [(40u16, 10u16), (80, 24), (120, 40)] {
        let buffer = render_with(&editor, &Config::default(), no_ime(), w, h);
        for y in 0..h {
            for x in 0..w {
                let symbol = buffer[(x, y)].symbol();
                assert!(
                    !symbol.bytes().any(|b| b < 0x20 || b == 0x7f),
                    "{w}x{h} at ({x},{y}): {symbol:?}"
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #379, the design: 「在顶部预留一个信息栏（两行：列号+列名）。
/// 这个平常不显示，只是在下方是表格中间部分的时候显示。这样它是独立的，
/// 也就不会侵扰文本的区域了。」
///
/// The assertion that matters is not that the bar is *there* — it is that
/// the names and numbers stand over the columns **as the row below them is
/// drawn**, which is why they are placed by that row's own `Drawn` and not
/// worked out again. A bar that names one column while pointing at another
/// is worse than no bar.
#[test]
fn a_table_scrolled_past_its_head_is_given_a_bar_over_its_columns() {
    let mut source = String::from("| 地名 | 小傳 | 年代 |\n| --- | --- | --- |\n");
    for i in 0..40 {
        source.push_str(&format!("| 城{i} | 記事{i} | 年{i} |\n"));
    }
    let mut editor = editor_with(&source);
    for c in "tb".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.execute("30").unwrap();
    let buffer = render_with(&editor, &Config::default(), no_ime(), 44, 12);
    let numbers = row_text(&buffer, 0);
    let names = row_text(&buffer, 1);
    let row = row_text(&buffer, 2);
    assert!(
        names.contains("地名") && names.contains("年代"),
        "{names:?}"
    );
    assert!(
        numbers.contains('1') && numbers.contains('3'),
        "{numbers:?}"
    );

    // Each label ends where its column does, on the row under the bar.
    // The row opens with a wall of its own, so column 1 ends at the
    // *second* pipe — counted in screen cells, not in bytes.
    let mut walls = Vec::new();
    let mut at = 0u16;
    for g in yumete_cjk::graphemes(&row) {
        if g == "|" {
            walls.push(at);
        }
        at += yumete_cjk::grapheme_width(g) as u16;
    }
    assert!(walls.len() >= 2, "the row has its walls: {row:?}");
    assert_eq!(
        column_of(&numbers, "1") + 1,
        walls[1],
        "the number stands against its own wall: {numbers:?} over {row:?}"
    );
    assert_eq!(
        column_of(&names, "地名") + yumete_cjk::str_width("地名") as u16,
        walls[1],
        "and so does the name: {names:?} over {row:?}"
    );
}

/// The bar is the table's own top two rows brought up the page: the ruler
/// above, the names under it, exactly as they stand when the head is in
/// view — not the other way round.
#[test]
fn the_bar_is_ordered_the_way_the_table_top_is() {
    let mut source = String::from("| 地名 | 年代 |\n| --- | --- |\n");
    for i in 0..40 {
        source.push_str(&format!("| 城{i} | 年{i} |\n"));
    }
    let mut editor = editor_with(&source);
    for c in "tf".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.execute("36").unwrap();
    let buffer = render_with(&editor, &Config::default(), no_ime(), 44, 12);
    let (upper, lower) = (row_text(&buffer, 0), row_text(&buffer, 1));
    assert!(
        upper.contains('1') && !upper.contains("地名"),
        "numbers above: {upper:?}"
    );
    assert!(lower.contains("地名"), "names under them: {lower:?}");
}

/// **Not while the head is in view.** Entering a long table puts the
/// cursor a few rows below its head, and a bar naming columns that are
/// named two rows above it is two rows spent saying nothing.
#[test]
fn a_table_whose_head_is_still_in_view_is_given_no_bar() {
    let mut source = String::from("| 地名 | 小傳 | 年代 |\n| --- | --- | --- |\n");
    for i in 0..40 {
        source.push_str(&format!("| 城{i} | 記事{i} | 年{i} |\n"));
    }
    let mut editor = editor_with(&source);
    for c in "tb".chars() {
        editor.on_key(Key::Char(c));
    }
    // Three rows into a forty-row table, with the page thirty tall: the
    // head is right there.
    editor.set_page(30, 100);
    editor.execute("5").unwrap();
    assert!(
        !editor.table_head_is_off_the_page(0),
        "the head is on the page, so no bar"
    );
    // …and once the cursor is further down than the page is tall, it
    // cannot be, whatever the scroll did.
    editor.execute("36").unwrap();
    assert!(editor.table_head_is_off_the_page(0), "now it cannot be");
}

/// 平常不显示: a table the page can show whole has its own head in view, so
/// two rows spent repeating it would be two rows wasted.
#[test]
fn a_table_that_fits_is_given_no_bar() {
    let mut editor = editor_with("前文\n\n| 地名 | 年代 |\n| --- | --- |\n| 洛陽 | 春秋 |\n");
    for c in "tb".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.execute("5").unwrap();
    assert!(!editor.table_head_is_off_the_page(0), "its head is in view");
    let buffer = render_with(&editor, &Config::default(), no_ime(), 44, 12);
    assert!(
        row_text(&buffer, 0).contains("前文"),
        "the page starts at the file: {:?}",
        row_text(&buffer, 0)
    );
}

/// **A row never opens the panel unasked** — at any level, `tt` included,
/// and `tf` and `tb` behave alike: a floating panel nobody asked for is in
/// the way wherever it is.
///
/// Not even `tt`, though the panel is how a folded cell is read whole and
/// there is no prose to disturb: `␣i` asks for it, and
/// `:instant-info record` is how to have it always.
///
/// Warning: on a prose page the **cost** is the reason: the panel takes a
/// fifth of the width, so the paragraphs above and below would rewrap the
/// moment it appears, and scrolling past a table would make the page jump.
///
/// And `t i` outranks all of it either way: what the reader asked for is
/// not something a change of level may quietly undo.
#[test]
fn the_panel_opens_only_in_the_pane_and_never_unasked_on_a_page() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃";
    let source = format!("| 地名 | 備註 |\n| --- | --- |\n| 洛陽 | {long} |");
    // Warning: 表格組是 `空格 t`（`t` 是 till）。
    let at = |level: &str| {
        let mut editor = editor_with(&source);
        for key in ['j', 'j', ' '] {
            editor.on_key(Key::Char(key));
        }
        for c in level.chars() {
            editor.on_key(Key::Char(c));
        }
        editor
    };
    assert!(!at("to").detail_visible(), "源碼 leaves it shut");
    assert!(!at("tb").detail_visible(), "基本 leaves it shut");
    assert!(
        !at("tf").detail_visible(),
        "全 too — it is still a page of prose"
    );
    assert!(
        !at("tt").detail_visible(),
        "and the window, since 2026-10-20"
    );

    // Asked for, it opens at 基本 too…
    let mut editor = at("tb");
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('t'));
    editor.on_key(Key::Char('i'));
    assert!(editor.detail_visible(), "{}", editor.status());
    // …and the answer travels: walking up to 全 and back does not undo it.
    for c in "tftb".chars() {
        editor.on_key(Key::Char(c));
    }
    assert!(
        editor.detail_visible(),
        "the reader's answer outlives the level"
    );

    // The other way round: asked for at 全 and it opens there, which is
    // the whole of what 「按 ti 自己打开」 buys.
    let mut editor = at("tf");
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('t'));
    editor.on_key(Key::Char('i'));
    assert!(editor.detail_visible(), "{}", editor.status());
    // …and in the window it is the reader's to **open**, since the window
    // does not open it for them.
    let mut editor = at("tt");
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('t'));
    editor.on_key(Key::Char('i'));
    assert!(editor.detail_visible(), "{}", editor.status());
}

/// #379: 基本 numbers the columns too.    /// #379: 基本 numbers the columns too.
///
/// 基本's own law — it may add marks but never hide a character — allows
/// it, because a strip above the table adds a row and hides nothing. 源碼
/// gets none: there the file is drawn as it is written.
#[test]
fn 基本_numbers_the_columns_and_源碼_does_not() {
    let strip = |level: &str| -> String {
        let mut editor = editor_with("ch\t錐\nlongcode\t蜘\n");
        editor.on_key(Key::Char(' '));
        for c in level.chars() {
            editor.on_key(Key::Char(c));
        }
        let buffer = render_with(&editor, &Config::default(), no_ime(), 40, 8);
        row_text(&buffer, 0).trim_end().to_string()
    };
    // The numbers stand over their columns, so they are the row's whole
    // content — nothing of the file is on it.
    let basic = strip("tb");
    assert!(
        basic.contains('1') && basic.contains('2'),
        "基本: {basic:?}"
    );
    assert!(
        !basic.contains("ch"),
        "and it is not the table's first row: {basic:?}"
    );
    // **`t f` 併進了 `t b`**，所以「基本數得和全一樣」這句沒有第二邊可比。
    // 剩下的那一句纔是這一條的名字：源碼不數。
    let source = strip("to");
    assert!(source.contains("ch"), "源碼 starts at the file: {source:?}");
}

/// #378 on the drawn frame: a TSV read as a table squares its columns up
/// the way a Markdown table does, and the tab in it is a wall — one cell,
/// like a pipe — rather than a stop.
///
/// On the frame because the run list has lied once already (#374): it said
/// the columns lined up while ratatui was giving the tab no cell at all.
#[test]
fn a_delimited_table_squares_its_columns_up_like_a_pipe_one() {
    let mut editor = editor_with("ch\t錐\nlongcode\t蜘\nbk\t裘\n");
    for c in " tb".chars() {
        editor.on_key(Key::Char(c));
    }
    let buffer = render_with(&editor, &Config::default(), no_ime(), 40, 6);
    // Row 0 is the strip that numbers the columns; the rows follow it.
    let at: Vec<u16> = ["錐", "蜘", "裘"]
        .iter()
        .enumerate()
        .map(|(y, ch)| column_of(&row_text(&buffer, y as u16 + 1), ch))
        .collect();
    assert_eq!(at[0], at[1], "ch and longcode reach one column: {at:?}");
    assert_eq!(at[1], at[2], "and bk with them: {at:?}");
    // The wall is one cell, so the widest code is followed by exactly one
    // before its character — a tab advanced to a stop would be more.
    let row = row_text(&buffer, 2);
    let gutter = column_of(&row, "l");
    assert_eq!(at[1] - gutter, "longcode".len() as u16 + 1, "{row:?}");
}

/// #374, on the **drawn frame** rather than on the run list: a 碼表 lines
/// its characters up in one column whatever the code before them is.
///
/// The run list said so all along and the page still did not, because the
/// tab kept its cell in every width the editor asks and lost it in
/// ratatui: `unicode-width` answers `None` for a control character, so the
/// row came out one cell short of the column the caret was told it stood
/// in. Only a rendered frame catches that.
#[test]
fn a_code_table_puts_every_character_in_the_same_column() {
    let editor = editor_with("ch\t錐\nbkd\t蜘\nfvtf\t裘\n");
    let buffer = render_with(&editor, &Config::default(), no_ime(), 40, 6);
    let at: Vec<u16> = ["錐", "蜘", "裘"]
        .iter()
        .enumerate()
        .map(|(y, ch)| column_of(&row_text(&buffer, y as u16), ch))
        .collect();
    assert_eq!(at[0], at[1], "two letters and three reach the same stop");
    assert_eq!(
        at[1], at[2],
        "and four, which needs a whole stop of its own"
    );
    // The stop is eight, and the gutter is furniture in front of it.
    let gutter = column_of(&row_text(&buffer, 0), "c");
    assert_eq!(at[0] - gutter, 8, "{:?}", row_text(&buffer, 0));
}

/// **A stopwatch on the grid**, not a test — it is `#[ignore]`d because it
/// asserts nothing about time; it prints what the clock said.
///
/// ```text
/// cargo test -p yumete-tui --release the_cost_of_drawing_a_grid \
///     -- --ignored --nocapture
/// ```
///
/// It walks the roadmap table in `local/development.md` and a synthetic one
/// whose 備註 column is 7,000 characters wide — the shape the roadmap had
/// before #296's footnotes — twice each: one row at a time, and in jumps of
/// a hundred. Keys and drawing are timed apart, because they answer
/// different questions: the draw is what #289 is about, the keys are what a
/// counted motion costs.
#[test]
#[ignore]
fn the_cost_of_drawing_a_grid() {
    use std::time::Instant;
    let ime = no_ime();
    let config = Config::default();
    let (w, h) = (200u16, 50u16);

    let fat = std::env::temp_dir().join("yumete-bench-fat-cells.md");
    {
        let mut text = String::from("| # | 名 | 備註 |\n| --- | --- | --- |\n");
        let para =
            "這一格是一整段話，長到沒有任何視窗裝得下它，所以折行會把它攤成很多行。".repeat(200);
        for i in 0..300 {
            text.push_str(&format!("| {i} | 第 {i} 條 | {para} |\n"));
        }
        std::fs::write(&fat, text).unwrap();
    }

    let run = |file: &str, wrap: bool, jump: bool| -> (f64, f64) {
        let mut editor = Editor::new();
        editor.open_file(file).expect("a table to walk");
        for c in ":20".chars() {
            editor.on_key(Key::Char(c));
        }
        editor.on_key(Key::Enter);
        // Warning: **`␣` `t` `t`，不是 `␣t` 兩遍**：`␣t␣t` 的第二個空格落進剛開
        // 的那一組，掉到兜底。這一條帶 `#[ignore]`，量錯了也沒人看得見。
        for key in [' ', 't', 't'] {
            editor.on_key(Key::Char(key));
        }
        assert!(
            editor.grid_has_the_pane(),
            "t t did not hand the grid the pane"
        );
        // **折行 is what the pane opens on**, so this is the other case
        // that needs a key: one `␣t w` takes the ring from 軟折行 to 摺起.
        if wrap {
            assert!(editor.cell_wrap(), "the pane no longer opens on 折行");
        } else {
            for key in [' ', 't', 'w'] {
                editor.on_key(Key::Char(key));
            }
            assert!(!editor.cell_wrap(), "␣t w did not take 折行 off");
            assert!(editor.cell_folds(), "and it is 摺起 that it landed on");
        }
        let _ = render_with(&editor, &config, ime, w, h);
        let steps = 100;
        let (mut keys, mut drawn) = (0u128, 0u128);
        for i in 0..steps {
            let began = Instant::now();
            if jump {
                // Off the page every time, so the scroll rule drops the top
                // to cursor − half a window and the 折行 loop pushes from
                // there — the case #289 is about.
                for c in "100".chars() {
                    editor.on_key(Key::Char(c));
                }
                editor.on_key(Key::Char(if i % 2 == 0 { 'j' } else { 'k' }));
            } else {
                editor.on_key(Key::Char('j'));
            }
            keys += began.elapsed().as_micros();
            let began = Instant::now();
            let _ = render_with(&editor, &config, ime, w, h);
            drawn += began.elapsed().as_micros();
        }
        let per = |t: u128| t as f64 / steps as f64 / 1000.0;
        (per(keys), per(drawn))
    };

    let fat = fat.to_string_lossy().to_string();
    println!(
        "\n{:<20}{:>12}{:>12}{:>12}",
        "", "keys", "draw 摺", "draw 折行"
    );
    for (name, file) in [
        ("roadmap", "../../local/development.md"),
        ("7,000 字一格", fat.as_str()),
    ] {
        for jump in [false, true] {
            let off = run(file, false, jump);
            let on = run(file, true, jump);
            println!(
                "{:<20}{:>9.3} ms{:>9.3} ms{:>9.3} ms",
                format!("{name}  {}", if jump { "100j" } else { "j" }),
                off.0,
                off.1,
                on.1
            );
        }
    }
}

/// `cargo test -p yumete-tui --release the_cost_of_a_flick -- --ignored --nocapture`
///
/// Warning: **This measures the page being computed, not the page being shown.**
/// `render_with` draws into a `TestBackend`, which is memory: no diff into
/// escape sequences, no write, no terminal. The numbers here came out at
/// one to three milliseconds and were read as 「scrolling is cheap」, while
/// the thing that actually stalled — `terminal.draw` blocking on a tty that
/// had fallen behind — is not in them at all (#360). Trust it about the
/// layout and about nothing else.
#[test]
#[ignore]
fn the_cost_of_a_flick() {
    use std::time::Instant;
    let doc = concat!(env!("CARGO_MANIFEST_DIR"), "/../../local/development.md");
    let ime = no_ime();
    let config = Config::default();
    let (w, h) = (200u16, 50u16);
    for target in [500usize, 3000, 6000] {
        for notches in [64usize, 256, 1024] {
            for back in [false, true] {
                let mut ed = Editor::new();
                ed.open_file(doc).unwrap();
                ed.set_wrap_width(w as usize);
                ed.set_page(h as usize, w as usize);
                ed.execute(&format!(":{target}")).unwrap();
                let _ = render_with(&ed, &config, ime, w, h);
                let began = Instant::now();
                ed.scroll(3 * notches, back);
                let flick = began.elapsed().as_secs_f64() * 1000.0;
                let began = Instant::now();
                let _ = render_with(&ed, &config, ime, w, h);
                println!(
                    "line {target:>5}  {:>4} notches {}  scroll {flick:>9.1}  draw {:>7.1}  (ms)",
                    notches,
                    if back { "up  " } else { "down" },
                    began.elapsed().as_secs_f64() * 1000.0
                );
            }
        }
    }
}

/// **What colouring a long Typst file costs**: opening it
/// and drawing the first page, then a keystroke and the page after it, in
/// the middle of the file. A stopwatch, not a test.
///
/// ```text
/// YUMETE_TYPST_BENCH=book.typ cargo test -p yumete-tui --release \
///     the_cost_of_typst_colours -- --ignored --nocapture
/// ```
#[test]
#[ignore]
fn the_cost_of_typst_colours() {
    use std::time::Instant;
    let Ok(file) = std::env::var("YUMETE_TYPST_BENCH") else {
        return;
    };
    let ime = no_ime();
    let config = Config::default();
    let (w, h) = (120u16, 50u16);
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    let began = Instant::now();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.set_wrap_width(w as usize);
    ed.set_page(h as usize, w as usize);
    let opened = began.elapsed();
    let _ = render_with(&ed, &config, ime, w, h);
    let first = began.elapsed();
    let lines = ed.current_buffer().line_count();
    ed.execute(&format!(":{}", lines / 2)).unwrap();
    let began = Instant::now();
    let _ = render_with(&ed, &config, ime, w, h);
    let jumped = began.elapsed();
    ed.on_key(Key::Char('A'));
    let mut typed = Vec::new();
    for c in "宇夢#emph[字]".chars().cycle().take(60) {
        let began = Instant::now();
        ed.on_key(Key::Char(c));
        let _ = render_with(&ed, &config, ime, w, h);
        typed.push(ms(began.elapsed()));
    }
    ed.on_key(Key::Esc);
    let mut sorted = typed.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "\nopen {:.1} ms  first page {:.1} ms  jump+draw {:.1} ms  key+draw median {:.2} ms  p90 {:.2} ms  max {:.2} ms  ({lines} lines)",
        ms(opened),
        ms(first),
        ms(jumped),
        sorted[sorted.len() / 2],
        sorted[sorted.len() * 9 / 10],
        sorted[sorted.len() - 1],
    );
}

/// The symbol at a cell, for grid assertions.
fn at(buffer: &ratatui::buffer::Buffer, x: u16, y: u16) -> String {
    buffer[(x, y)].symbol().to_string()
}

/// #283. The fold mark stands out so it is not taken for a plain `>`.
/// The glyph itself cannot change — every
/// ellipsis Unicode has is East Asian *Ambiguous*, and a table is where the
/// two width tables must agree to the cell — so the ink carries it: 金, and
/// bold, on a page that is otherwise a run of greys.
#[test]
fn the_fold_mark_is_not_in_the_ink_of_the_writing_it_stands_after() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃宇宙洪荒日月盈昃";
    let source = format!("| 地名 | 小傳 |\n| --- | --- |\n| 洛陽 | {long} |");
    let config = Config::default();
    // **The pane is the only surface the mark is drawn on**: in `tb`
    // mode no letter or symbol of the source is hidden on the prose page,
    // and the pane opens on 軟折行 — so the cap has to be asked for with
    // one `␣t w`, which is the ring's second stop.
    for keys in [vec!['j', 'j', ' ', 't', 't', ' ', 't', 'w']] {
        let mut editor = editor_with(&source);
        for key in keys.iter().copied() {
            editor.on_key(Key::Char(key));
        }
        let how: String = keys.iter().collect();
        // Narrower than the cell, so the cut column cannot be given all
        // of it back out of the spare width (`table::share_spare`).
        let frame = render(&editor, &config, 60, 10);
        // The grid alone: the pane's panel prints the whole cell down the
        // right, and the mark is never drawn in it.
        let rows: Vec<String> = (0..10).map(|y| grid_half(&frame, y)).collect();
        let y = rows
            .iter()
            // **The row this test is about**: the one that has the name
            // *and* a fold mark on it. A bare `洛陽` is on the page twice
            // — the panel beside the prose page lists the cells too — and
            // it matched the rule row's half of it. Asking for both is
            // also the only needle that works in either drawing, since the
            // pane re-glyphs the pipes away. (#379 moved the column strip
            // down a level, which is what turned this up.)
            .position(|row| row.contains("洛陽") && row.contains('>'))
            .unwrap_or_else(|| panic!("the row is on the page ({how}):\n{}", rows.join("\n")))
            as u16;
        let text = &rows[y as usize];
        let mark = frame[(column_of(text, ">"), y)].style();
        let word = frame[(column_of(text, "甲"), y)].style();
        assert!(
            mark.add_modifier.contains(Modifier::BOLD),
            "the mark is bold ({how}): {mark:?}"
        );
        assert!(
            !word.add_modifier.contains(Modifier::BOLD),
            "and the writing beside it is not ({how}): {word:?}"
        );
        assert_ne!(
            mark.fg, word.fg,
            "and it is not in the writing's ink ({how})"
        );
    }
}

/// One rendered row, as the reader sees it.
///
/// A wide glyph occupies two cells and ratatui blanks the second, so the
/// row is walked by display width rather than by cell.
/// #283. The panel's shape follows what it **holds**, not whether the
/// table has taken the window — a note's four-line strip along the bottom
/// would show a five-column row's two fields with no sign there are more.
#[test]
fn a_row_panel_goes_down_the_right_in_prose_too() {
    let mut editor = editor_with(
        "一段話。\n\n| A | B | C | D | E |\n| --- | --- | --- | --- | --- |\n| 1 | 2 | 3 | 4 | 5 |",
    );
    // `t i`, because a table on a page of prose does not open the panel
    // by itself any more (#495) — what is under test here is its *shape*
    // once it is open.
    for key in ['4', 'j', ' ', 't', 'b', ' ', 't', 'i'] {
        editor.on_key(Key::Char(key));
    }
    let config = Config::default();
    let frame = render(&editor, &config, 76, 24);
    let page: String = (0..24)
        .map(|y| row_text(&frame, y))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(page.contains(" 5 E"), "every field is there:\n{page}");
}

/// #283: in the window an over-wide cell is cut at 32 cells, and the
/// folded part must still be readable.
///
/// Three answers, and this is all three: the cut is marked, `t w` lifts
/// the cap, and the cell **being typed in** is drawn whole.
///
/// Not the caret's cell in Normal: that would make the column widths
/// jump, unlike the prose page. Normal has three ways to read a cut cell
/// and no moving columns: the panel down the right has it whole, `i`
/// opens it in place, and `t w` opens every one.
#[test]
fn the_grid_marks_a_cut_cell_t_w_lifts_the_cap_and_the_caret_reads_whole() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃";
    let mut editor = editor_with(&format!(
        "| 地名 | 備註 |\n| --- | --- |\n| 洛陽 | {long} |"
    ));
    for key in ['j', 'j', ' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    assert!(editor.grid_has_the_pane(), "{}", editor.status());
    // **One turn of the ring to the cap**: the pane opens on
    // 軟折行, and 摺起 is the stop after it.
    let ring = |editor: &mut Editor| {
        for key in [' ', 't', 'w'] {
            editor.on_key(Key::Char(key));
        }
    };
    ring(&mut editor);
    let config = Config::default();
    // **The grid, not the window**: the panel down the right is showing
    // the same cell whole, which is its job, and reading the two together
    // would let the panel answer for the grid.
    let page_at = |editor: &Editor, wide: u16| -> String {
        let frame = render(editor, &config, wide, 10);
        (0..10)
            .map(|y| grid_half(&frame, y))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let page = |editor: &Editor| page_at(editor, 120);
    // **A window the capped table just fills**, so there is no spare width
    // for the cut column to be given back (`table::share_spare`): the two
    // columns and their walls are 38 cells, and the gutter is three.
    let tight = |editor: &Editor| page_at(editor, 41);

    // The caret is in 地名, so 備註 is cut — and says so.
    let folded = tight(&editor);
    assert!(
        !folded.contains("玄黃"),
        "the tail is off the grid:\n{folded}"
    );
    assert!(
        folded.contains(&format!("{} >", "甲乙丙丁戊己庚辛壬癸子丑寅卯辰")),
        "and a mark stands where it stopped:\n{folded}"
    );

    // One more turn — 全文, every character of it on the grid.
    ring(&mut editor);
    let whole = page(&editor);
    assert!(whole.contains(long), "every character of it:\n{whole}");
    assert!(!whole.contains('>'), "and nothing left to unfold:\n{whole}");

    // Folded again, and walked into: in Normal the grid does not move.
    // **A column that rewrote itself on every `l`** is what this costs
    // otherwise — the key means「next cell」and the whole table shifted
    // sideways to answer it.
    // Round to 軟折行 and on to 摺起 again, then walk into the cut cell.
    ring(&mut editor);
    ring(&mut editor);
    editor.on_key(Key::Char('l'));
    assert_eq!(editor.cell_position().map(|(_, c)| c), Some(1));
    let stood_in = tight(&editor);
    assert!(
        !stood_in.contains("玄黃"),
        "standing in it does not open it:\n{stood_in}"
    );
    // The grid itself, not the two rows at the foot: the hint and the
    // position readout name the cell the caret is in, and it moved.
    //
    // **The seams come off both pages first.** The cell mark lives in them
    // and moves with the caret — that is what it is for — so comparing
    // them byte for byte would assert the opposite of #407. What is being
    // asserted is that the **columns** did not move: a folded column that
    // re-laid itself out on every `l` is the thing this test is for.
    let grid = |page: &str| {
        page.lines()
            .take(8)
            .map(|l| {
                l.chars()
                    .map(|c| match ('\u{2500}'..='\u{259f}').contains(&c) {
                        true => ' ',
                        false => c,
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(
        grid(&stood_in),
        grid(&folded),
        "and the grid is exactly as it was"
    );

    // …and it is still readable, three ways. The panel down the right has
    // it whole — asked for with `␣i`.
    for key in [' ', 'i'] {
        editor.on_key(Key::Char(key));
    }
    let frame = render(&editor, &config, 120, 10);
    let whole_page: String = (0..10)
        .map(|y| row_text(&frame, y))
        .collect::<Vec<_>>()
        .join("");
    assert!(
        long.chars().all(|c| whole_page.contains(c)),
        "the panel is showing it:\n{whole_page}"
    );
    // Typing in it opens it in place, the way it does in prose.
    editor.on_key(Key::Char('i'));
    let typing = page(&editor);
    assert!(
        typing.contains(long),
        "the cell being typed in is whole:\n{typing}"
    );
}

/// **Under 摺起 and 折行 the cap rises with the window**: a table that fits
/// the window at its capped widths gives the spare width back to the
/// columns the cap cut, never past a column's widest cell; a window too
/// narrow for the capped table is drawn exactly as the cap alone draws it.
#[test]
fn the_capped_grid_gives_a_wide_windows_spare_width_to_the_cut_columns() {
    let note = "A harbour town on seven hills with yellow trams and tiled walls";
    let place = "Rua Augusta 100 near the river and the square";
    let mut editor = editor_with(&format!(
        "| id | note | place |\n| --- | --- | --- |\n| 1 | {note} | {place} |\n| 2 | short | near |"
    ));
    for key in ['j', 'j', ' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    assert!(editor.grid_has_the_pane(), "{}", editor.status());
    let config = Config::default();
    let row = |editor: &Editor, wide: u16| -> String {
        let frame = render(editor, &config, wide, 10);
        (0..10)
            .map(|y| grid_half(&frame, y))
            .find(|line| line.contains("A harbour"))
            .unwrap_or_else(|| panic!("the row is on the page at {wide}"))
    };
    // 折行: too narrow for the capped table, the note wraps at the cap;
    // room for everything, it is one row and the record one line tall.
    let lines = |editor: &Editor, wide: u16| -> Vec<String> {
        let frame = render(editor, &config, wide, 10);
        (0..10).map(|y| grid_half(&frame, y)).collect()
    };
    let narrow = lines(&editor, 60);
    let first = narrow
        .iter()
        .find(|l| l.contains("A harbour"))
        .expect("the row is on the page");
    assert!(
        first.contains("A harbour town on seven hills "),
        "wrapped at the cap:\n{}",
        narrow.join("\n")
    );
    assert!(
        !first.contains("with"),
        "and no wider:\n{}",
        narrow.join("\n")
    );
    let wide = lines(&editor, 200);
    let at = wide
        .iter()
        .position(|l| l.contains("A harbour"))
        .expect("the row is on the page");
    assert!(
        wide[at].contains(&format!("{note}┆{place}┆")),
        "whole on one row:\n{}",
        wide.join("\n")
    );
    assert!(
        wide[at + 1].contains("short"),
        "the next record right under it:\n{}",
        wide.join("\n")
    );
    for key in [' ', 't', 'w'] {
        editor.on_key(Key::Char(key));
    }
    let cut_at = |text: &str, n: usize| format!("{}>", text.chars().take(n).collect::<String>());

    // Too narrow for the capped table: the cap alone.
    let narrow = row(&editor, 60);
    assert!(
        narrow.contains(&cut_at(note, 31)),
        "cut at the cap:\n{narrow}"
    );

    // Room for everything: every column at its widest cell and no wider.
    let wide = row(&editor, 200);
    assert!(
        wide.contains(&format!("{note}┆{place}┆")),
        "whole, and no wider:\n{wide}"
    );
    assert!(!wide.contains('>'), "nothing left cut:\n{wide}");

    // Between the two: 100 cells less a gutter of three leave 97, and the
    // capped table takes 70 of them (`id` 3, two cut columns at 32, three
    // walls). Of the 27 over, the place needs 13 and is given all 13, and
    // the note has the other 14 — so the table reaches the right edge.
    let between = row(&editor, 100);
    assert!(
        between.contains(&cut_at(note, 45)),
        "the note is given the rest:\n{between}"
    );
    assert!(
        between.contains(&format!("{place}┆")),
        "the place needs less and has it all:\n{between}"
    );
    assert_eq!(
        yumete_cjk::str_width(between.trim_end()),
        100,
        "the table fills the window:\n{between}"
    );
}

/// **`j` in a wrapped cell lands where the next drawn row starts**, at
/// every window width: the grid tells the editor how wide it drew each
/// column, and both cut the cell's rows with one breaker, between words.
#[test]
fn j_in_a_wrapped_cell_lands_where_the_grid_drew_the_next_row() {
    let note = "A harbour town on seven hills with yellow trams and tiled walls along the river";
    let source = format!("| id | note |\n| --- | --- |\n| 1 | {note} |\n| 2 | short |");
    let config = Config::default();
    for wide in [40u16, 60, 100] {
        let mut editor = editor_with(&source);
        for key in ['j', 'j', ' ', 't', 't', 'l'] {
            editor.on_key(Key::Char(key));
        }
        assert!(editor.grid_has_the_pane(), "{}", editor.status());
        assert_eq!(
            editor.cell_position().map(|(_, c)| c),
            Some(1),
            "in the note"
        );
        editor.on_key(Key::Enter);
        // The note's drawn rows, read off the frame: its column of every
        // line from the record's first down to the next record.
        let frame = render(&editor, &config, wide, 14);
        let page: Vec<String> = (0..14).map(|y| grid_half(&frame, y)).collect();
        let first = page
            .iter()
            .position(|l| l.contains("A harbour"))
            .expect("on the page");
        let drawn: Vec<String> = page[first..]
            .iter()
            .take_while(|l| !l.contains("short"))
            .filter_map(|l| l.rsplit('┆').nth(1).map(|c| c.trim().to_string()))
            .filter(|c| !c.is_empty())
            .collect();
        let whole = page.join("\n");
        // Wrapped only while the window cannot hold it: the spare width goes
        // to the wrapped column.
        assert_eq!(
            drawn.len() > 1,
            wide < 100,
            "{wide}: {} rows:\n{whole}",
            drawn.len()
        );
        let into = |editor: &Editor| -> String {
            let (line, cell) = editor.cell_position().expect("in a cell");
            let (a, b) = editor.cell_span(line, cell).expect("a cell");
            let start = editor.value_span(a, b).0;
            note.chars().skip(editor.cursor() - start).collect()
        };
        for row in &drawn[1..] {
            editor.on_key(Key::Char('j'));
            assert!(
                into(&editor).starts_with(row.as_str()),
                "{wide}: `j` onto 「{row}」:\n{whole}"
            );
        }
        editor.on_key(Key::Char('j'));
        assert_eq!(editor.cell_position().map(|(_, c)| c), Some(1), "{wide}");
        assert!(
            editor.grapheme_at_cursor().is_some_and(|g| g == "s"),
            "{wide}: out of the cell after its last drawn row ({} rows):\n{whole}",
            drawn.len()
        );
    }
}

/// 格內軟折行: every over-long cell soft-wraps into the empty rows under
/// it. The grid can do this and the prose page cannot: it owns its own
/// layout, so a row is as tall as its tallest cell and the rows under it
/// move down.
///
/// **It is what the pane opens with** (wrap, then folded, then full), and
/// `␣t w` turns the ring on from there — so this test walks wrapped
/// first, cut second.
#[test]
fn the_grid_opens_wrapped_and_one_turn_of_the_ring_cuts_the_rows_back() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃";
    let mut editor = editor_with(&format!(
        "| 地名 | 備註 |\n| --- | --- |\n| 洛陽 | {long} |\n| 長安 | 短 |"
    ));
    for key in ['j', 'j', ' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    let config = Config::default();
    // **A window the capped table just fills** (two columns and their
    // walls are 38 cells, the gutter three), so no spare width is there to
    // widen the cut column out of wrapping or folding (`table::share_spare`).
    let page = |editor: &Editor| -> Vec<String> {
        let frame = render(editor, &config, 41, 12);
        (0..12).map(|y| grid_half(&frame, y)).collect()
    };

    let row_of = |page: &[String], needle: &str| {
        page.iter()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle} is on the page: {page:?}"))
    };

    // As it opens: the tail is drawn underneath, in its own column.
    let wrapped = page(&editor);
    assert!(
        !wrapped.iter().any(|line| line.contains('>')),
        "nothing is cut any more:\n{}",
        wrapped.join("\n")
    );
    assert!(
        wrapped.iter().any(|line| line.contains("玄黃")),
        "every character of the cell is on the page:\n{}",
        wrapped.join("\n")
    );
    let below = row_of(&wrapped, "長安");
    assert!(
        below > row_of(&wrapped, "洛陽") + 1,
        "and the row under it has moved down:\n{}",
        wrapped.join("\n")
    );
    // The row is numbered once: the lines under it are the same row.
    let carried = &wrapped[row_of(&wrapped, "洛陽") + 1];
    assert!(
        carried
            .trim_start()
            .starts_with(|c: char| !c.is_ascii_digit()),
        "no second row number on the wrapped line: {carried:?}"
    );

    // One `␣t w`: 摺起 — one row each again, and the tail behind a `>`.
    for key in [' ', 't', 'w'] {
        editor.on_key(Key::Char(key));
    }
    let folded = page(&editor);
    assert_eq!(
        row_of(&folded, "長安"),
        row_of(&folded, "洛陽") + 1,
        "one row each:\n{}",
        folded.join("\n")
    );
    assert!(
        folded.iter().any(|line| line.contains('>')),
        "and the tail is off the grid behind a mark:\n{}",
        folded.join("\n")
    );
}

/// The other half of the same complaint: 「信息面板也没有换行功能来显示这个
/// 单元格的全部信息」. The panel is what the grid's cap points *at*, so a
/// panel that cuts the value at its own edge leaves the reader nowhere to
/// go at all.
#[test]
fn the_detail_panel_wraps_a_value_too_long_for_its_width() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃";
    let mut editor = editor_with(&format!(
        "| 地名 | 備註 |\n| --- | --- |\n| 洛陽 | {long} |"
    ));
    for key in ['j', 'j', ' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    // **Asked for.** Nobody's panel opens unasked, so the reader presses
    // `␣i` — the key for reading a cell whole.
    for key in [' ', 'i'] {
        editor.on_key(Key::Char(key));
    }
    let config = Config::default();
    let frame = render(&editor, &config, 120, 12);
    let page: String = (0..12)
        .map(|y| row_text(&frame, y))
        .collect::<Vec<_>>()
        .join("\n");
    // The caret is in 地名, so the grid has cut 備註 — the last character
    // of it can only be on the page because the panel wrapped to it.
    assert!(
        page.contains('黃'),
        "the tail is readable in the panel:\n{page}"
    );
}

/// #283. The ruler and the names stop at the same column the rows do:
/// all break on 「does this column start inside the window」, not 「does
/// the whole column fit」. The 32-cell cap keeps most columns well inside
/// the window; `t w` makes a column wider than the room left over the
/// ordinary case — and the column a mismatch would behead is the one the
/// reader has just asked to see whole.
#[test]
fn the_ruler_and_the_names_stop_where_the_rows_stop() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃宇宙洪荒日月盈昃";
    let mut editor = editor_with(&format!(
        "| 地名 | 小傳 |\n| --- | --- |\n| 洛陽 | {long} |"
    ));
    for key in ['j', 'j', 't', 't', 't', 'w'] {
        editor.on_key(Key::Char(key));
    }
    let config = Config::default();
    // The grid alone: the panel down the right names every field, so
    // reading the two together would let the panel answer for the ruler.
    let frame = render(&editor, &config, 96, 10);
    let grid: Vec<String> = (0..10).map(|y| grid_half(&frame, y)).collect();
    let heading = grid
        .iter()
        .position(|row| row.contains("地名"))
        .unwrap_or_else(|| panic!("a heading row:\n{}", grid.join("\n")));
    assert!(
        grid[heading].contains("小傳"),
        "the second column keeps its name:\n{}",
        grid.join("\n")
    );
    assert!(
        grid[heading - 1].contains('2'),
        "and its number:\n{}",
        grid.join("\n")
    );
}

/// The status line — **second from the bottom**, because the command row
/// is below it (#302).
fn status_line(buffer: &ratatui::buffer::Buffer) -> String {
    row_text(buffer, buffer.area.height - 2)
}

fn command_line(buffer: &ratatui::buffer::Buffer) -> String {
    row_text(buffer, buffer.area.height - 1)
}

/// A row of a drawn grid with **the detail pane cut off** — what the grid
/// itself says on that line.
///
/// Warning: **cut at the pane's own column, not at the first `│`.** The
/// pane down the right repeats the row's text, and the active cell's two
/// edges are drawn in that same glyph, so `split('│')` would cut the
/// cursor's row in half at its own left edge and read it as an empty row.
///
/// The pane's separator is the one that stands in the **same column on
/// every line**; a cell's edge is on one line only.
fn grid_half(frame: &ratatui::buffer::Buffer, y: u16) -> String {
    let column = (0..frame.area.width)
        .find(|&x| (0..frame.area.height).all(|row| frame[(x, row)].symbol() == "\u{2502}"));
    let row = row_text(frame, y);
    match column {
        Some(at) => row.chars().take(at as usize).collect(),
        None => row,
    }
}

fn row_text(buffer: &ratatui::buffer::Buffer, y: u16) -> String {
    let mut out = String::new();
    let mut x = 0;
    while x < buffer.area.width {
        let symbol = buffer[(x, y)].symbol();
        out.push_str(symbol);
        x += grapheme_width(symbol).max(1) as u16;
    }
    out
}

/// Which screen row holds `needle`.
///
/// **Not a number written down.** How many screen rows a file line is
/// drawn at depends on what else the page puts above it — a reading, a row
/// of air, and (#379) the strip that numbers a table's columns at 基本
/// as well as at 全. A test that says 「row 3 is the fourth line of the
/// file」 breaks whenever the strip moves a level, which is a test failing
/// for something it is not about.
fn row_holding(buffer: &ratatui::buffer::Buffer, needle: &str) -> u16 {
    (0..buffer.area.height)
        .find(|&y| row_text(buffer, y).contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} is on the page"))
}

/// Which **screen column** a row's text holds `needle` at.
///
/// Not `str::find`. [`row_text`] walks the buffer by display width, so its
/// byte offsets and the buffer's columns part company at the first 漢字 on
/// the row — aiming an assertion by one lands it a cell or two to the
/// right of the character it names, which is how `assert_ne!` on a closing
/// pipe came to be inspecting the blank past the end of the row.
fn column_of(text: &str, needle: &str) -> u16 {
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is on the page: {text:?}"));
    // Warning: **`str_width`，不是逐字加**（#422）：`Warning: ` 是兩個 `char`，逐字加算
    // 出來一格而終端給兩格，於是斷言瞄的欄號比它要說的那個字少一格。這是量
    // 「一段有多寬」，而那正是 `str_width` 回答的問題。
    yumete_cjk::str_width(&text[..at]) as u16
}

/// The same, for the **last** time `needle` appears.
fn last_column_of(text: &str, needle: &str) -> u16 {
    let at = text
        .rfind(needle)
        .unwrap_or_else(|| panic!("{needle:?} is on the page: {text:?}"));
    yumete_cjk::str_width(&text[..at]) as u16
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

/// The same page set vertically, where these pages are actually read.
///
/// 縱書 draws every slot off the line's own style, so a note would be set
/// in the manuscript's ink unless the ink is carried down into the grid —
/// which is why [`yumete_core::drawn::Ink`] reaches `zong::Slot` at all.
#[test]
fn a_note_set_vertically_is_not_read_as_the_manuscript() {
    let mut editor = editor_with("他說,好");
    editor.execute(":view-punct").unwrap();
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 30, 12);
    // Down the rightmost 縱: 他 說 ␣ ︐ 好 — the half-width comma is hung
    // in the margin (its slot is blank) and the note is rotated like any
    // other 句讀 the 縱 carries.
    let column: Vec<String> = (0..5).map(|y| at(&buffer, 28, y)).collect();
    assert_eq!(column, ["他", "說", " ", "︐", "好"]);
    let ink = ink(&config);
    assert_eq!(buffer[(28, 3)].fg, ink.marker(), "the note");
    assert_ne!(buffer[(28, 0)].fg, ink.marker(), "…but not 他");
}

/// A configuration for reading one bare row: no gutter, no word tint, no
/// measure — only the writing, so a column in the assertions is a column
/// on the page.
fn bare() -> Config {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    config.editor.tint_past = 0;
    config
}

/// With `:view-wrap` (off) the page follows the caret off the right edge
/// (Feature #221).
///
/// A paragraph is then one row of whatever length it happens to be, and
/// a window showing its first screenful and nothing else would let `gl`
/// walk the cursor to the end of the line into writing that is never drawn.
#[test]
fn the_page_scrolls_sideways_to_keep_the_caret_on_it() {
    let mut editor = editor_with("abcdefghijklmnopqrstuvwxyz");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor.set_soft_wrap(false);
    let config = bare();

    // At the head of the line the page is not scrolled at all.
    let (buffer, at) = render_caret(&editor, &config, 10, 4);
    assert!(row_text(&buffer, 0).starts_with("abcdefghij"));
    assert_eq!(at.map(|p| p.x), Some(0));

    // `gl` — the end of the line, twenty-six columns along a ten-column
    // window.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('l'));
    // On the `z`, which is 25 — not `26, "past the last character"`,
    // which would be writing #382 down rather than catching it.
    assert_eq!(editor.cursor(), 25, "on the last character");
    let (buffer, at) = render_caret(&editor, &config, 10, 4);
    assert_eq!(
        row_text(&buffer, 0).trim_end(),
        // Ten columns of writing, `q` through `z`: the caret stands *on*
        // the `z`, not one past it (#382), so the window ends on a
        // character instead of on nothing.
        "qrstuvwxyz",
        "the tail of the line, not its head"
    );
    assert_eq!(at.map(|p| p.x), Some(9), "the caret is on the page");

    // …and back: `gh` is the head of the line, and the page comes with it.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('h'));
    let (buffer, at) = render_caret(&editor, &config, 10, 4);
    assert!(row_text(&buffer, 0).starts_with("abcdefghij"));
    assert_eq!(at.map(|p| p.x), Some(0));
}

/// One column at a time, not a screenful.
///
/// A caret walking along a long line should not make the whole page slide
/// out from under the reader every tenth character.
#[test]
fn the_page_slides_by_the_one_column_it_needs() {
    let mut editor = editor_with("abcdefghijklmnopqrstuvwxyz");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_soft_wrap(false);
    let config = bare();
    for _ in 0..10 {
        editor.on_key(Key::Char('l'));
    }
    let (buffer, at) = render_caret(&editor, &config, 10, 4);
    assert_eq!(row_text(&buffer, 0).trim_end(), "bcdefghijk");
    assert_eq!(at.map(|p| p.x), Some(9));
}

/// The gutter is furniture: it does not scroll with the writing.
///
/// Line numbers that slid away with the text would leave the reader with
/// no way to say where they are.
/// Relative numbers count from the head of a selection and from the
/// primary cursor, as vim and helix were measured to.
#[test]
fn relative_numbers_count_from_the_head_and_the_primary_cursor() {
    let text: String = (1..=12).map(|i| format!("line {i}\n")).collect();
    let mut editor = editor_with(&text);
    let mut config = bare();
    config.editor.line_numbers = LineNumbers::Relative;
    // The rows below are counted at the old default of three.
    config.editor.scrolloff = 3;
    let gutter = |buffer: &ratatui::buffer::Buffer, row: u16| -> String {
        row_text(buffer, row)
            .chars()
            .take(3)
            .collect::<String>()
            .trim()
            .to_string()
    };
    // Cursor on line 5: its own number, the others their distance.
    for _ in 0..4 {
        editor.on_key(Key::Char('j'));
    }
    let buffer = render(&editor, &config, 30, 13);
    assert_eq!(gutter(&buffer, 4), "5");
    assert_eq!(
        (gutter(&buffer, 3), gutter(&buffer, 5)),
        ("1".into(), "1".into())
    );
    assert_eq!(gutter(&buffer, 0), "4");
    // Lines 5 to 8 selected downward: the count runs from the head, 8.
    for _ in 0..4 {
        editor.on_key(Key::Char('x'));
    }
    let buffer = render(&editor, &config, 30, 13);
    assert_eq!(gutter(&buffer, 7), "8");
    assert_eq!(gutter(&buffer, 4), "3", "line 5 is three above the head");
    assert_eq!(gutter(&buffer, 8), "1");
    // Cursors on 5, 6, 7 and 8 (`C` adds one below, and the newest is
    // the primary): the count runs from 8, as helix counts.
    let mut editor = editor_with(&text);
    for _ in 0..4 {
        editor.on_key(Key::Char('j'));
    }
    for _ in 0..3 {
        editor.on_key(Key::Char('C'));
    }
    let buffer = render(&editor, &config, 30, 13);
    assert_eq!(gutter(&buffer, 7), "8");
    assert_eq!(
        gutter(&buffer, 4),
        "3",
        "line 5, the first cursor, is three above the primary"
    );
    assert_eq!(gutter(&buffer, 8), "1");
}

#[test]
fn the_gutter_stays_where_it_is_while_the_writing_slides() {
    let mut editor = editor_with("abcdefghijklmnopqrstuvwxyz");
    editor.set_soft_wrap(false);
    let mut config = bare();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('l'));
    let buffer = render(&editor, &config, 14, 4);
    let row = row_text(&buffer, 0);
    assert!(
        row.trim_start().starts_with('1'),
        "the number is still there: {row:?}"
    );
    assert!(
        row.trim_end().ends_with("xyz"),
        "and the tail of the line beside it: {row:?}"
    );
}

/// A click lands on the 字 under the pointer, not on one a screenful back.
/// **A double click is two presses on one cell, close together** — and
/// nothing else: another cell, or too long a wait, is a new first press.
#[test]
fn two_presses_on_one_cell_close_together_are_a_double_click() {
    let t0 = std::time::Instant::now();
    let soon = t0 + std::time::Duration::from_millis(150);
    let late = t0 + DOUBLE_CLICK + std::time::Duration::from_millis(1);
    assert!(is_double_click(Some((t0, 10, 4)), soon, 10, 4));
    assert!(
        !is_double_click(Some((t0, 10, 4)), soon, 11, 4),
        "another column"
    );
    assert!(
        !is_double_click(Some((t0, 10, 4)), soon, 10, 5),
        "another row"
    );
    assert!(!is_double_click(Some((t0, 10, 4)), late, 10, 4), "too slow");
    assert!(!is_double_click(None, soon, 10, 4), "no first press");
}

/// **`:view-pages-horizontal 2`: two pages, one text running through
/// them**. The right page starts where the left one ends,
/// the cursor walks on into it, a click there lands in its text, and a
/// window too narrow for two pages of thirty cells gets one.
/// **With a row of air above every row, the caret stays on a page**:
/// with readings and two pages the scroll must not count one tall page,
/// since each page drops a row whose reading does not fit — or the caret
/// ends on neither page. An odd page height leaves each page one spare
/// screen row.
#[test]
fn the_caret_stays_on_a_page_when_rows_take_two() {
    let text: String = (1..=40).map(|n| format!("line{n:02}\n")).collect();
    let config = Config::default();
    let _ = ink(&config);
    let w = 90u16;
    let (h, page) = (10u16..20)
        .map(|h| {
            let mut editor = editor_with(&text);
            editor.set_pages_horizontal(2);
            (
                h,
                page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).panes[0],
            )
        })
        .find(|(_, page)| page.height % 2 == 1)
        .expect("an odd page height");
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    editor.execute(":view-margin always").unwrap();
    settle_the_pages(&mut editor, &config, page);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let per_page = page.height as usize / 2;
    for _ in 0..2 * per_page {
        editor.on_key(Key::Char('j'));
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
    }
    let caret = caret_of(&mut terminal, &config);
    let buffer = terminal.backend().buffer().clone();
    let line: String = (0..w)
        .map(|x| buffer[(x, caret.y)].symbol().to_string())
        .collect();
    let want = format!("line{:02}", 2 * per_page + 1);
    assert!(
        line.contains(&want),
        "the caret's row shows {want}: {line:?}"
    );
}

/// **Only the page the caret is on slides sideways**: with the caret at
/// the end of a long unwrapped line on the right page, the left page
/// keeps its text and the right page, where the caret is, moves.
#[test]
fn only_the_caret_page_slides_sideways() {
    // A table row is never wrapped, pages or not: what runs past the edge
    // is reached sideways.
    let mut text: String = (1..=12).map(|n| format!("line{n:02}\n")).collect();
    text.push_str("| a | b |\n|---|---|\n");
    for _ in 0..12 {
        text.push_str(&format!("| {} | end |\n", "x".repeat(150)));
    }
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    let config = Config::default();
    let _ = ink(&config);
    let (w, h) = (90u16, 10u16);
    let page = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).panes[0];
    settle_the_pages(&mut editor, &config, page);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    // Walked, not jumped, to line 15, a table row past the left page's
    // rows (a jump lands mid-chain, on the left page's last row).
    assert!(page.height < 14, "line 15 is on the right page");
    for _ in 0..14 {
        editor.on_key(Key::Char('j'));
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
    }
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('l'));
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let caret = caret_of(&mut terminal, &config);
    let buffer = terminal.backend().buffer().clone();
    let [left, right] = horizontal_pages(&editor, &config, page)[..] else {
        panic!("two pages")
    };
    let row = |r: Rect, y: u16| -> String {
        (r.x..r.x + r.width)
            .map(|x| buffer[(x, y)].symbol().to_string())
            .collect()
    };
    assert!(
        row(left, left.y).contains("line"),
        "the left page keeps its text: {:?}",
        row(left, left.y)
    );
    assert!(
        caret.x >= right.x && caret.x < right.x + right.width,
        "the caret is drawn on the right page: {caret:?}"
    );
    let shown: String = (left.y..left.y + left.height)
        .map(|y| row(right, y))
        .collect();
    assert!(
        shown.contains("end"),
        "the right page slid to the line's end"
    );
}

#[test]
fn two_horizontal_pages_carry_one_text_left_to_right() {
    let text: String = (1..=40).map(|n| format!("line{n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    let config = Config::default();
    let _ = ink(&config);
    let (w, h) = (90u16, 10u16);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let page = areas.panes[0];
    assert_eq!(horizontal_pages(&editor, &config, page).len(), 2);
    settle_the_pages(&mut editor, &config, page);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut frame_of = |editor: &Editor, seats: &mut Seats| {
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), seats, None))
            .unwrap();
        let caret = caret_of(&mut terminal, &config);
        (terminal.backend().buffer().clone(), caret)
    };
    let (buffer, _) = frame_of(&editor, &mut seats);
    let right = horizontal_pages(&editor, &config, page)[1];
    let first_right: String = (right.x..right.x + right.width)
        .map(|x| buffer[(x, right.y)].symbol().to_string())
        .collect();
    let rows = page.height as usize;
    assert!(
        first_right.contains(&format!("line{:02}", rows + 1)),
        "the right page goes on from the left one: {first_right:?}"
    );
    // The cursor walks on into the right page, one frame a key.
    let mut furthest = 0;
    let mut last = buffer;
    for _ in 0..rows + 2 {
        editor.on_key(Key::Char('j'));
        let (buffer, caret) = frame_of(&editor, &mut seats);
        furthest = furthest.max(caret.x);
        last = buffer;
    }
    assert!(
        furthest >= right.x,
        "the caret reached the right page: x {furthest}"
    );
    let shown: String = (right.x..right.x + right.width)
        .map(|x| last[(x, right.y)].symbol().to_string())
        .collect();
    let shown_line = shown
        .split("line")
        .nth(1)
        .and_then(|tail| tail.get(..2))
        .and_then(|n| n.parse::<usize>().ok())
        .expect("a line on the right page's first row")
        - 1;
    // A click on the right page's first row is that row's line.
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: right.x + right.width - 4,
        row: right.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    let at = text_at(&editor, &config, Some((w, h).into()), &seats, mouse).expect("a character");
    let line = editor.current_buffer().rope().char_to_line(at);
    assert_eq!(
        line, shown_line,
        "the click lands on the line drawn there: {shown:?}"
    );
    // Too narrow for two pages of thirty cells: one.
    let narrow = Rect::new(0, 0, 50, 8);
    assert_eq!(horizontal_pages(&editor, &config, narrow).len(), 1);
}

/// **The margins split the spare width, the odd cell to the right**, and
/// a block wider than the room has none.
#[test]
fn a_centred_block_splits_the_spare_width_odd_cell_right() {
    assert_eq!(centred_margin(60, 20), 20, "even spare: equal margins");
    assert_eq!(
        centred_margin(61, 20),
        20,
        "odd spare: the right margin takes the odd cell"
    );
    assert_eq!(centred_margin(20, 20), 0, "no spare");
    assert_eq!(
        centred_margin(15, 20),
        0,
        "narrower than the block: no margin"
    );
}

/// One frame of `editor` at `w`×`h`, settled as the loop settles it,
/// with the caret where the frame put it.
fn centred_frame(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
    seats: &mut Seats,
) -> (ratatui::buffer::Buffer, Position) {
    let page = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[editor.live_pane()];
    settle_the_pages(editor, config, page);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
        .unwrap();
    let caret = caret_of(&mut terminal, config);
    (terminal.backend().buffer().clone(), caret)
}

/// The first column of row `y` with a character on it.
fn first_ink(buffer: &ratatui::buffer::Buffer, y: u16) -> Option<u16> {
    (0..buffer.area.width).find(|&x| !buffer[(x, y)].symbol().trim().is_empty())
}

/// **`:view-wrap-width 20` stands the text in the middle of the window**,
/// its line numbers with it; the status line keeps the whole width;
/// `:view-centre` off puts it back against the left edge, and with no
/// width set nothing moves.
#[test]
fn a_page_at_a_measure_stands_centred_with_its_numbers() {
    let text = "one two three four five six seven eight nine ten\nshort\n";
    let mut config = bare();
    // Sixty for the page once the scrollbar has the last column.
    let (w, h) = (61u16, 8u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(text);
    editor.execute(":view-wrap-width 20").unwrap();
    assert!(editor.centre(), "on out of the box");
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(20),
        "no gutter: (60 - 20) / 2:\n{}",
        buffer_to_text(&buffer)
    );
    let status = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).status;
    assert_eq!(
        (status.x, status.width),
        (0, w),
        "the status line is the window's width"
    );
    // Numbers on: a gutter of three goes with the text, and the block of
    // 23 leaves 37, eighteen on the left and the odd cell on the right.
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(18),
        "the number leads the block:\n{}",
        buffer_to_text(&buffer)
    );
    assert_eq!(buffer[(18, 0)].symbol(), "1");
    assert_eq!(
        first_ink(&buffer, 1),
        Some(21),
        "a wrapped row starts past the gutter"
    );
    // Off: back to the left edge.
    editor.execute(":view-centre").unwrap();
    assert!(!editor.centre());
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(0),
        "left aligned:\n{}",
        buffer_to_text(&buffer)
    );
    // On again, and no width: nothing to centre.
    editor.execute(":view-centre on").unwrap();
    editor.execute(":view-wrap-width 0").unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(0),
        "the window's width:\n{}",
        buffer_to_text(&buffer)
    );
    // Narrower than the width: no margin.
    editor.execute(":view-wrap-width 80").unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(0),
        "no room for a margin:\n{}",
        buffer_to_text(&buffer)
    );
}

fn left_click(x: u16, y: u16) -> ratatui::crossterm::event::MouseEvent {
    ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: x,
        row: y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    }
}

/// **The caret is drawn on its character and a click lands on the
/// character under it**, margins and all: a click in the left margin is
/// the row's first character, one in the right margin is on the row, and
/// `j` walks the rows the page drew.
#[test]
fn a_centred_page_maps_the_caret_and_clicks_through_its_margins() {
    let text = "one two three four five six seven eight nine ten\nshort\n";
    let config = bare();
    let (w, h) = (61u16, 8u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(text);
    editor.execute(":view-wrap-width 20").unwrap();
    // 61 - 20 = 41: twenty on the left, twenty-one on the right.
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(first_ink(&buffer, 0), Some(20));
    assert_eq!(
        caret,
        Position::new(20, 0),
        "the caret on the first character"
    );
    for _ in 0..8 {
        editor.on_key(Key::Char('l'));
    }
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(editor.cursor(), 8, "on `three`");
    assert_eq!(
        (caret.x, caret.y),
        (28, 0),
        "drawn on it:\n{}",
        buffer_to_text(&buffer)
    );
    editor.on_key(Key::Char('j'));
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let row: String = (0..w)
        .map(|x| buffer[(x, 1)].symbol().to_string())
        .collect();
    assert_eq!(caret.y, 1, "`j` goes down one drawn row");
    assert!(
        caret.x >= 20 && caret.x < 40,
        "inside the column: {caret:?} {row:?}"
    );
    let rope = editor.current_buffer().rope().clone();
    let under = |x: u16, y: u16| {
        text_at(
            &editor,
            &config,
            Some((w, h).into()),
            &seats,
            left_click(x, y),
        )
    };
    let at = under(28, 0).expect("a character");
    assert_eq!(rope.char(at), 't', "a click on `three` lands on it");
    assert_eq!(
        under(3, 0),
        Some(0),
        "the left margin is the row's first character"
    );
    let end = under(w - 2, 0).expect("the right margin is on the row");
    assert_eq!(rope.char_to_line(end), 0);
    assert!(end > at, "past the click inside the row: {end}");
    let word = row.trim_start().split(' ').next().unwrap().to_string();
    let first_of_row = rope.to_string().find(&word).unwrap();
    assert_eq!(
        under(5, 1),
        Some(first_of_row),
        "the left margin of a wrapped row is that row's start: {row:?}"
    );
}

/// **Each window centres in its own width**: two side by side, the same
/// text, each with its own two margins.
#[test]
fn windows_side_by_side_each_centre_in_their_own_width() {
    let config = bare();
    let mut editor = editor_with("one two three four five six seven eight nine ten\n");
    editor.execute(":view-wrap-width 20").unwrap();
    editor.execute(":vsplit").unwrap();
    let (w, h) = (101u16, 8u16);
    let mut seats = Seats::default();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(areas.panes.len(), 2, "side by side");
    for pane in &areas.panes {
        let from = (pane.x..pane.x + pane.width)
            .find(|&x| !buffer[(x, pane.y)].symbol().trim().is_empty());
        assert_eq!(
            from,
            Some(pane.x + centred_margin(pane.width, 20)),
            "a window {} wide at {}:\n{}",
            pane.width,
            pane.x,
            buffer_to_text(&buffer)
        );
    }
}

/// **Two pages at a measure are one spread, centred as one**: each page
/// its gutter and the measure wide, the gap between them, the margins
/// either side.
#[test]
fn two_pages_at_a_measure_are_centred_as_one_spread() {
    let text: String = (1..=40).map(|n| format!("line{n:02}\n")).collect();
    let config = bare();
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    editor.execute(":view-wrap-width 30").unwrap();
    let page = Rect::new(0, 0, 100, 8);
    let [left, right] = horizontal_pages(&editor, &config, page)[..] else {
        panic!("two pages")
    };
    // 30 + 2 + 30 = 62 of 100: nineteen cells either side.
    assert_eq!(left, Rect::new(19, 0, 30, 8));
    assert_eq!(right.x, 19 + 30 + PAGE_GAP, "the gap between them");
    assert_eq!(
        right.x + right.width,
        100,
        "the last page keeps the window's right edge"
    );
    editor.execute(":view-centre off").unwrap();
    assert_eq!(
        horizontal_pages(&editor, &config, page)[0].x,
        0,
        "off: from the left edge"
    );
}

/// **The thumb's maths**: as long as the view is of the whole, at least
/// a cell, at the top only at the start and at the bottom only at the
/// end; nothing at all while everything is in view.
#[test]
fn the_thumb_is_as_long_as_the_view_and_where_it_is() {
    // Ten cells over a hundred units, twenty in view: two cells.
    assert_eq!(span_thumb(10, (0, 20), 100), Some((0, 2)), "at the top");
    assert_eq!(span_thumb(10, (40, 60), 100), Some((4, 2)), "in the middle");
    assert_eq!(span_thumb(10, (80, 100), 100), Some((8, 2)), "at the end");
    assert_eq!(
        span_thumb(10, (1, 21), 100),
        Some((0, 2)),
        "one unit down is not yet a cell"
    );
    assert_eq!(
        span_thumb(10, (79, 99), 100),
        Some((8, 2)),
        "the last cell only at the very end, rounded"
    );
    assert_eq!(
        span_thumb(10, (0, 1), 10_000),
        Some((0, 1)),
        "never less than a cell"
    );
    assert_eq!(
        span_thumb(10, (5, 99), 100),
        Some((0, 10)),
        "never more than the bar"
    );
    assert_eq!(
        span_thumb(10, (0, 100), 100),
        None,
        "the whole in view: no thumb"
    );
    assert_eq!(span_thumb(10, (0, 120), 100), None, "past the end too");
    assert_eq!(span_thumb(0, (0, 20), 100), None, "no bar to put it in");
    assert_eq!(span_thumb(10, (0, 0), 0), None, "nothing to scroll");
}

/// Where the scrollbar of a frame's window `which` is, and which of its
/// cells carry the thumb's tint.
fn thumb_cells(buffer: &ratatui::buffer::Buffer, config: &Config, bar: Rect) -> String {
    let tint = ink(config).scrollbar();
    (bar.y..bar.y + bar.height)
        .map(|y| {
            if buffer[(bar.x, y)].bg == tint {
                '#'
            } else {
                '.'
            }
        })
        .collect()
}

/// **Every text window keeps its last column for the scrollbar**: the
/// rows fold one cell short of the window, the column is the window's
/// for a click that picks a window, and `:view-scrollbar off` gives it
/// back to the text.
#[test]
fn the_scrollbar_keeps_a_column_and_the_rows_fold_short_of_it() {
    let config = bare();
    let (w, h) = (30u16, 8u16);
    let mut editor = editor_with(&"word ".repeat(40));
    assert!(editor.scrollbar(), "on out of the box");
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(
        (areas.panes[0].width, areas.bars[0]),
        (29, Rect::new(29, 0, 1, areas.panes[0].height))
    );
    settle_the_pages(&mut editor, &config, areas.panes[0]);
    assert_eq!(
        editor.wrap_width(),
        Some(29),
        "folded at the window less the column"
    );
    let seats = Seats::default();
    let click = left_click(29, 1);
    assert_eq!(
        window_at(&editor, &config, Some((w, h).into()), &seats, click),
        Some(editor.live_window()),
        "the column is the window's"
    );
    assert_eq!(
        text_at(&editor, &config, Some((w, h).into()), &seats, click),
        None,
        "a click in it does nothing"
    );
    editor.execute(":view-scrollbar off").unwrap();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(
        (areas.panes[0].width, areas.bars[0].width),
        (30, 0),
        "off: the whole width"
    );
    settle_the_pages(&mut editor, &config, areas.panes[0]);
    assert_eq!(editor.wrap_width(), Some(30));
    // 竪排 keeps no column: its bar lies along the page's foot.
    editor.execute(":view-scrollbar on").unwrap();
    editor.execute(":vertical").unwrap();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let pane = areas.panes[0];
    assert_eq!(pane.width, 30, "vertical: the whole width");
    assert_eq!(
        areas.bars[0],
        Rect::new(0, pane.y + pane.height - 1, 30, 1),
        "vertical: the foot row"
    );
}

/// **The thumb says where the page is in the file**, by rows: at
/// the top on the first page, at the bottom on the last, and the column
/// blank — a margin — while the whole file fits.
#[test]
fn the_thumb_follows_the_page_down_the_file() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 11u16);
    let mut seats = Seats::default();
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    assert_eq!(bar.height, 9, "nine rows of writing");
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        "##.......",
        "nine of forty rows, at the top:\n{}",
        buffer_to_text(&buffer)
    );
    assert!(
        (0..bar.height).all(|y| buffer[(bar.x, bar.y + y)].symbol() == " "),
        "a tint, not a glyph"
    );
    editor.on_key(Key::Char('G'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        ".......##",
        "at the end, at the bottom:\n{}",
        buffer_to_text(&buffer)
    );
    let mut short = editor_with("one\ntwo\n");
    let (buffer, _) = centred_frame(&mut short, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        ".........",
        "the whole file in view: no thumb"
    );
    let track = ink(&config).scrollbar_track();
    assert!(
        (0..bar.height).all(|y| buffer[(bar.x, bar.y + y)].bg == track),
        "the track all the way down"
    );
    assert_ne!(
        buffer[(bar.x - 1, 0)].bg,
        track,
        "the page beside it keeps its own ground"
    );
}

/// **The track fills the column, the thumb stands on it, and a mark
/// keeps the track as its ground**: every cell of the bar off the thumb
/// is the track, and the `▐` of a search hit drawn there has the
/// track's ground and the mark's ink.
#[test]
fn the_track_fills_the_column_under_the_thumb_and_the_marks() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&harbour_lines());
    search_for(&mut editor, "harbour");
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let palette = ink(&config);
    let grounds: String = (bar.y..bar.y + bar.height)
        .map(|y| match buffer[(bar.x, y)].bg {
            bg if bg == palette.scrollbar() => '#',
            bg if bg == palette.scrollbar_track() => '.',
            _ => '?',
        })
        .collect();
    assert!(
        !grounds.contains('?') && grounds.contains('#') && grounds.contains('.'),
        "{grounds}\n{}",
        buffer_to_text(&buffer)
    );
    let off_the_thumb: Vec<u16> = (bar.y..bar.y + bar.height)
        .filter(|&y| {
            buffer[(bar.x, y)].symbol() == scrollbar::MARK
                && buffer[(bar.x, y)].bg != palette.scrollbar()
        })
        .collect();
    assert!(
        !off_the_thumb.is_empty(),
        "hits off the thumb: {}",
        mark_cells(&buffer, &config, bar)
    );
    for y in off_the_thumb {
        let cell = &buffer[(bar.x, y)];
        assert_eq!(
            cell.bg,
            palette.scrollbar_track(),
            "a mark on the track keeps the track's ground"
        );
        assert_eq!(
            cell.fg,
            scrollbar::colour(scrollbar::Mark::Search, palette),
            "in the mark's ink"
        );
    }
}

/// **A centred page's scrollbar stands at the window's right edge**,
/// in the margin past the measure: the column is kept before the page
/// is centred, so the margins are equal in what is left, and the column
/// is the track outside the thumb, beside the margin's tint.
#[test]
fn a_centred_pages_scrollbar_stands_in_its_right_margin() {
    let config = bare();
    ink(&config);
    let (w, h) = (61u16, 6u16);
    let mut seats = Seats::default();
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.execute(":view-wrap-width 20").unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        first_ink(&buffer, 0),
        Some(20),
        "(60 - 20) / 2:\n{}",
        buffer_to_text(&buffer)
    );
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    assert_eq!(bar.x, 60, "the window's last column");
    assert_eq!(
        thumb_cells(&buffer, &config, bar).chars().next(),
        Some('#'),
        "the thumb at the top"
    );
    let band = ink(&config).at(yumete_config::rung::BAND);
    assert_eq!(
        buffer[(bar.x, bar.y + bar.height - 1)].bg,
        ink(&config).scrollbar_track(),
        "outside the thumb, the track"
    );
    assert_eq!(
        buffer[(59, bar.y + bar.height - 1)].bg,
        band,
        "the margin beside it keeps its tint"
    );
}

/// **Two pages side by side have one bar, for the spread**, at the
/// window's right edge: the view runs from the first page's top to the
/// second page's foot.
#[test]
fn two_pages_have_one_bar_for_the_spread() {
    let config = bare();
    ink(&config);
    let (w, h) = (101u16, 7u16);
    let mut seats = Seats::default();
    let text: String = (1..=50).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let strips = horizontal_pages(&editor, &config, areas.panes[0]);
    assert_eq!(strips.len(), 2, "two pages");
    assert_eq!(areas.bars[0].x, 100, "one bar, at the window's edge");
    // Ten of fifty rows on the spread, five rows tall: a single cell.
    assert_eq!(
        thumb_cells(&buffer, &config, areas.bars[0]),
        "#....",
        "{}",
        buffer_to_text(&buffer)
    );
    let gap = strips[0].x + strips[0].width;
    assert!(
        (0..areas.bars[0].height).all(|y| buffer[(gap, y)].bg != ink(&config).scrollbar()),
        "none in the gap"
    );
}

/// A document whose screens hold very different amounts of text: a
/// heading, a run of blank lines, a paragraph that wraps to several rows.
fn uneven_document() -> String {
    (1..=12)
        .map(|n| {
            format!(
                "# Part {n}\n\n\n\n{}\n\n",
                "words in a long paragraph ".repeat(5)
            )
        })
        .collect()
}

/// **The thumb keeps its length while the page scrolls**: as long as the
/// window is of the document's rows, whichever rows are on screen — a
/// screen of blank lines holds fewer characters than one of prose, and
/// the thumb does not grow and shrink with that. It only ever moves down
/// as the page does.
#[test]
fn the_thumb_keeps_its_length_down_an_uneven_file() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&uneven_document());
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let mut seen = Vec::new();
    for key in
        std::iter::repeat_n(Key::Char('j'), 80).chain(std::iter::repeat_n(Key::Char('k'), 30))
    {
        editor.on_key(key);
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let cells = thumb_cells(&buffer, &config, bar);
        seen.push((
            cells.find('#').expect("a thumb"),
            cells.matches('#').count(),
            cells,
        ));
    }
    let length = seen[0].1;
    assert!(
        seen.iter().all(|(_, n, _)| *n == length),
        "one length all the way: {seen:?}"
    );
    let downs: Vec<usize> = seen[..80].iter().map(|(at, _, _)| *at).collect();
    assert!(
        downs.windows(2).all(|p| p[0] <= p[1]),
        "only ever down on the way down: {downs:?}"
    );
    assert!(downs[79] > downs[0], "and it does go down");
}

/// **`gg` puts the thumb at the top and `G` at the bottom**, whatever the
/// estimate made of the rows between.
#[test]
fn gg_and_g_put_the_thumb_at_the_ends() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&uneven_document());
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    editor.on_key(Key::Char('G'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert!(
        thumb_cells(&buffer, &config, bar).ends_with('#'),
        "G: at the bottom:\n{}",
        buffer_to_text(&buffer)
    );
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let cells = thumb_cells(&buffer, &config, bar);
    assert!(
        cells.starts_with('#') && !cells.ends_with('#'),
        "gg: at the top: {cells}"
    );
}

/// **The rows are counted once for a text and a width**: scrolling the
/// page asks the same table, an edit or a new width builds it again.
#[test]
fn the_rows_are_counted_again_only_for_a_new_text_or_width() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&uneven_document());
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let built = seats.rows.builds;
    assert!(built >= 1, "counted for the first frame");
    for _ in 0..40 {
        editor.on_key(Key::Char('j'));
        centred_frame(&mut editor, &config, w, h, &mut seats);
    }
    assert_eq!(seats.rows.builds, built, "a scroll counts nothing");
    for key in [Key::Char('i'), Key::Char('z'), Key::Esc] {
        editor.on_key(key);
    }
    centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(seats.rows.builds, built + 1, "an edit counts once");
    centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(seats.rows.builds, built + 1, "and once only");
    centred_frame(&mut editor, &config, w + 10, h, &mut seats);
    assert_eq!(seats.rows.builds, built + 2, "a new width counts once");
    // One file in two windows of different widths: both tables kept.
    for _ in 0..3 {
        centred_frame(&mut editor, &config, w, h, &mut seats);
        centred_frame(&mut editor, &config, w + 10, h, &mut seats);
    }
    assert_eq!(
        seats.rows.builds,
        built + 2,
        "two widths of one text are both kept"
    );
}

/// **A table slow to count waits for the typing to stop**: typed into,
/// the thumb stands on the text as it was, the loop is owed a wake, and
/// the first frame after the pause counts it again.
#[test]
fn a_slow_table_waits_for_the_typing_to_stop() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&uneven_document());
    editor.on_key(Key::Esc);
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let built = seats.rows.builds;
    assert_eq!(seats.rows.due_in(), None, "nothing owed");
    seats.rows.as_if(true, false);
    for key in [Key::Char('i'), Key::Char('z'), Key::Char('z')] {
        editor.on_key(key);
        centred_frame(&mut editor, &config, w, h, &mut seats);
    }
    assert_eq!(seats.rows.builds, built, "typed into: the table as it was");
    assert!(seats.rows.due_in().is_some(), "and a wake owed");
    seats.rows.as_if(false, true);
    centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        seats.rows.builds,
        built + 1,
        "counted once the typing is still"
    );
    assert_eq!(seats.rows.due_in(), None, "nothing owed after");
    // A new width is not typing: counted at once, slow or not.
    seats.rows.as_if(true, false);
    centred_frame(&mut editor, &config, w + 10, h, &mut seats);
    assert_eq!(seats.rows.builds, built + 2);
    // Typed into and no frame since: once the pause is over, a table no
    // window asks for owes the loop no wake.
    seats.rows.as_if(true, false);
    editor.on_key(Key::Char('z'));
    centred_frame(&mut editor, &config, w + 10, h, &mut seats);
    assert!(
        seats.rows.due_in().is_some(),
        "a wake owed while the pause runs"
    );
    seats.rows.as_if(false, true);
    assert_eq!(seats.rows.due_in(), None, "and none once it is over");
}

/// The marks on a frame's scrollbar, a letter a cell: `s` a search hit,
/// `l` a listing's row, `e` an error, `w` a warning, `a` and `c` an added
/// and a changed line, `.` none.
fn mark_cells(buffer: &ratatui::buffer::Buffer, config: &Config, bar: Rect) -> String {
    use crate::scrollbar::{colour, Mark, MARK};
    let ink = ink(config);
    let letters = [
        (Mark::Search, 's'),
        (Mark::Listing, 'l'),
        (Mark::Error, 'e'),
        (Mark::Warning, 'w'),
        (Mark::Added, 'a'),
        (Mark::Changed, 'c'),
    ];
    (bar.y..bar.y + bar.height)
        .map(|y| {
            let cell = &buffer[(bar.x, y)];
            match cell.symbol() == MARK {
                true => letters
                    .iter()
                    .find(|(m, _)| colour(*m, ink) == cell.fg)
                    .map(|(_, c)| *c)
                    .unwrap_or('?'),
                false => '.',
            }
        })
        .collect()
}

/// A frame, and the marks on its live window's bar, the bar asked of
/// the layout as it stands after the frame.
fn frame_marks(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
    seats: &mut Seats,
) -> (String, String) {
    let (buffer, _) = centred_frame(editor, config, w, h, seats);
    let bar = page_areas(editor, config, Rect::new(0, 0, w, h), 0).bars[editor.live_pane()];
    (mark_cells(&buffer, config, bar), buffer_to_text(&buffer))
}

/// A hundred and twenty lines with `harbour` on every seventeenth.
fn harbour_lines() -> String {
    (1..=120)
        .map(|n| match n % 17 {
            0 => format!("line {n} with the harbour\n"),
            _ => format!("line {n} plain\n"),
        })
        .collect()
}

fn search_for(editor: &mut Editor, word: &str) {
    editor.on_key(Key::Char('/'));
    for c in word.chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Enter);
}

/// **A search marks its hits on the bar while the status line counts
/// them**: each hit's line in the cell its row falls in, gone once the
/// caret leaves the hit, back with `n`, gone at the first edit.
#[test]
fn search_hits_mark_the_bar_while_they_are_counted() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&harbour_lines());
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        ".".repeat(bar.height as usize),
        "nothing searched"
    );
    search_for(&mut editor, "harbour");
    assert!(editor.search_index().is_some());
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    let cells = mark_cells(&buffer, &config, bar);
    // Seven hits, lines 17, 34 … 119, in twelve cells of 121 rows.
    let want: String = (0..bar.height as usize)
        .map(|cell| {
            match [16usize, 33, 50, 67, 84, 101, 118]
                .iter()
                .any(|l| l * 12 / 121 == cell)
            {
                true => 's',
                false => '.',
            }
        })
        .collect();
    assert_eq!(cells, want, "{}", buffer_to_text(&buffer));
    editor.on_key(Key::Char('j'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert!(
        !mark_cells(&buffer, &config, bar).contains('s'),
        "the caret left the hit"
    );
    editor.on_key(Key::Char('n'));
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        want,
        "`n` counts them again"
    );
    for key in [Key::Char('i'), Key::Char('x'), Key::Esc] {
        editor.on_key(key);
    }
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert!(
        !mark_cells(&buffer, &config, bar).contains('s'),
        "an edit takes them away"
    );
}

/// **A visible line's mark lands on the thumb**: the bar places lines in
/// the rows the thumb is measured in.
#[test]
fn a_visible_hits_mark_lands_on_the_thumb() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&harbour_lines());
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    for hit in 1..=7 {
        search_for(&mut editor, "harbour");
        for _ in 1..hit {
            editor.on_key(Key::Char('n'));
        }
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let line = editor.cursor_line();
        let cell = line * bar.height as usize / 121;
        let thumb = thumb_cells(&buffer, &config, bar);
        let (first, last) = (thumb.find('#').unwrap(), thumb.rfind('#').unwrap());
        assert!(
            first.saturating_sub(1) <= cell && cell <= last + 1,
            "line {line}: cell {cell}, thumb {thumb}"
        );
        assert_eq!(
            mark_cells(&buffer, &config, bar).chars().nth(cell),
            Some('s'),
            "line {line}"
        );
    }
}

/// **The rows of the last listing mark the file they point into**, and
/// no other; closing the listing takes them away.
#[test]
fn a_listings_rows_mark_their_own_file_until_it_is_closed() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let text: String = (1..=120)
        .map(|n| match n {
            10 | 90 => "他说,好的。\n".to_string(),
            _ => format!("第{n}行。\n"),
        })
        .collect();
    let (mut editor, _) = editor_on_disk("listing-marks.md", &text);
    editor.execute(":check-punct").unwrap();
    let listing = editor.current_buffer().id();
    editor.execute(":buffer-previous").unwrap();
    assert_ne!(editor.current_buffer().id(), listing);
    let (cells, shown) = frame_marks(&mut editor, &config, w, h, &mut seats);
    let want: String = (0..cells.len())
        .map(
            |cell| match [9usize, 89].iter().any(|l| l * cells.len() / 121 == cell) {
                true => 'l',
                false => '.',
            },
        )
        .collect();
    assert_eq!(cells, want, "{shown}");
    // Another file: nothing of the listing's.
    let other = std::env::temp_dir()
        .join(format!("yumete-problem-{}", std::process::id()))
        .join("listing-other.md");
    std::fs::write(&other, &text).unwrap();
    editor.open_file(&other).unwrap();
    assert!(
        !frame_marks(&mut editor, &config, w, h, &mut seats)
            .0
            .contains('l'),
        "not this file's listing"
    );
    editor.execute(":buffer-close").unwrap();
    // Close the listing, and the marks go with it.
    while editor.current_buffer().id() != listing {
        editor.execute(":buffer-next").unwrap();
    }
    editor.execute(":buffer-close").unwrap();
    assert_ne!(editor.current_buffer().id(), listing);
    let (cells, shown) = frame_marks(&mut editor, &config, w, h, &mut seats);
    assert!(
        cells.chars().all(|c| c == '.'),
        "the listing is closed: {shown}"
    );
}

/// **Changes and the servers' complaints are off out of the box**, and
/// one word each turns them on: added lines fill the cells they span,
/// errors and warnings their own, a note nothing.
#[test]
fn changes_and_problems_wait_to_be_asked_for() {
    use yumete_core::problem::Severity;
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let text: String = (1..=120).map(|n| format!("line {n}\n")).collect();
    let (mut editor, path) = editor_on_disk("change-marks.md", &text);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    editor.set_diff_gutter(true);
    let lines = editor.current_buffer().rope().len_lines();
    editor.set_vcs(yumete_core::vcs::Changes::from_diff(
        "@@ -0,0 +1,20 @@\n",
        lines,
    ));
    editor.set_problems(
        path,
        "test".into(),
        vec![
            said(60, Severity::Error),
            said(100, Severity::Warn),
            said(80, Severity::Note),
        ],
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        ".".repeat(bar.height as usize),
        "off out of the box"
    );
    editor.execute(":view-scrollbar-marks changes on").unwrap();
    editor.execute(":view-scrollbar-marks problems").unwrap();
    assert_eq!(
        editor.scrollbar_marks().words(),
        ["search", "listing", "changes", "problems"]
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    // Twenty added lines of 121 rows in twelve cells: the first two.
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        "aa...e...w..",
        "{}",
        buffer_to_text(&buffer)
    );
    editor.execute(":view-scrollbar-marks changes off").unwrap();
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(mark_cells(&buffer, &config, bar), ".....e...w..");
}

/// **One cell, the loudest mark**: an error over a search hit, a hit
/// over a listing's row, a listing's row over a warning, a warning over
/// a change.
#[test]
fn the_loudest_mark_takes_a_shared_cell() {
    use crate::scrollbar::Mark;
    use yumete_core::problem::Severity;
    assert!(Mark::Error > Mark::Search && Mark::Search > Mark::Listing);
    assert!(
        Mark::Listing > Mark::Warning
            && Mark::Warning > Mark::Changed
            && Mark::Changed > Mark::Added
    );
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let text: String = (1..=120)
        .map(|n| match n {
            50 => "他说,好的。\n".to_string(),
            _ => format!("line {n}\n"),
        })
        .collect();
    let (mut editor, path) = editor_on_disk("loudest-marks.md", &text);
    editor.execute(":check-punct").unwrap();
    editor.execute(":buffer-previous").unwrap();
    let at = |editor: &mut Editor, seats: &mut Seats| {
        let (cells, _) = frame_marks(editor, &config, w, h, seats);
        cells.chars().nth(49 * cells.len() / 121)
    };
    assert_eq!(at(&mut editor, &mut seats), Some('l'), "the listing's row");
    editor.execute(":view-scrollbar-marks problems on").unwrap();
    editor.set_problems(path.clone(), "test".into(), vec![said(49, Severity::Warn)]);
    assert_eq!(
        at(&mut editor, &mut seats),
        Some('l'),
        "a listing's row over a warning"
    );
    search_for(&mut editor, "他说");
    assert_eq!(
        at(&mut editor, &mut seats),
        Some('s'),
        "a hit over a listing's row"
    );
    editor.set_problems(path, "test".into(), vec![said(49, Severity::Error)]);
    assert_eq!(
        at(&mut editor, &mut seats),
        Some('e'),
        "an error over a hit"
    );
}

/// **No marks while the file fits**: no thumb, and nowhere else for a
/// line to be.
#[test]
fn a_file_that_fits_has_no_marks() {
    let config = bare();
    let (w, h) = (30u16, 14u16);
    let mut seats = Seats::default();
    let mut editor = editor_with("one harbour\ntwo\nthree harbour\n");
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    search_for(&mut editor, "harbour");
    assert!(editor.search_index().is_some());
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        mark_cells(&buffer, &config, bar),
        ".".repeat(bar.height as usize)
    );
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        ".".repeat(bar.height as usize)
    );
}

/// **A window each, a bar each**: side by side, each bar at its own
/// window's right edge; one above the other, the same.
#[test]
fn each_window_of_a_split_has_its_own_bar() {
    let config = bare();
    ink(&config);
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    for split in [":vsplit", ":hsplit"] {
        let mut editor = editor_with(&text);
        editor.execute(split).unwrap();
        let (w, h) = (61u16, 16u16);
        let mut seats = Seats::default();
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
        assert_eq!(areas.bars.len(), 2, "{split}");
        for (pane, bar) in areas.panes.iter().zip(&areas.bars) {
            assert_eq!(
                (bar.x, bar.y, bar.width, bar.height),
                (pane.x + pane.width, pane.y, 1, pane.height),
                "{split}"
            );
            assert!(
                thumb_cells(&buffer, &config, *bar).starts_with('#'),
                "{split}: {}",
                buffer_to_text(&buffer)
            );
        }
    }
}

/// The left button at a cell: pressed, dragged there, or let go.
fn button(kind: &str, x: u16, y: u16) -> ratatui::crossterm::event::MouseEvent {
    use ratatui::crossterm::event::{MouseButton, MouseEventKind};
    let kind = match kind {
        "down" => MouseEventKind::Down(MouseButton::Left),
        "drag" => MouseEventKind::Drag(MouseButton::Left),
        _ => MouseEventKind::Up(MouseButton::Left),
    };
    ratatui::crossterm::event::MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    }
}

/// The lines the live window's last frame drew, first and last.
fn lines_shown(editor: &Editor, seats: &Seats) -> (usize, usize) {
    let (a, b) = seats[editor.live_pane()].drawn_span.expect("a frame");
    let rope = editor.current_buffer().rope();
    (
        rope.char_to_line(a),
        rope.char_to_line(b.min(rope.len_chars())),
    )
}

/// Whether the caret's line is among the lines drawn.
fn caret_shown(editor: &Editor, seats: &Seats) -> bool {
    let (first, last) = lines_shown(editor, seats);
    (first..=last).contains(&editor.cursor_line())
}

/// Two windows side by side over forty-line texts, framed: the same
/// buffer in both or a second buffer in one, the window without the keys
/// scrolled down to line 25 and the live one at the top — so a page
/// pulled along by the other's scroll has somewhere to go.
fn two_windows_framed(
    same_buffer: bool,
    config: &Config,
    (w, h): (u16, u16),
    seats: &mut Seats,
) -> Editor {
    let mut editor = two_windows(same_buffer);
    centred_frame(&mut editor, config, w, h, seats);
    let first = editor.live_window();
    editor.execute(":25").unwrap();
    centred_frame(&mut editor, config, w, h, seats);
    let second = editor
        .windows()
        .leaves()
        .into_iter()
        .find(|&id| id != first)
        .expect("two windows");
    editor.focus_window(second);
    centred_frame(&mut editor, config, w, h, seats);
    centred_frame(&mut editor, config, w, h, seats);
    editor
}

/// Two windows side by side over forty-line texts: the same buffer in
/// both, or a second buffer in the live one.
fn two_windows(same_buffer: bool) -> Editor {
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.execute(":vsplit").unwrap();
    if !same_buffer {
        editor.execute(":new").unwrap();
        editor.on_key(Key::Char('i'));
        for n in 1..=40 {
            for c in format!("row {n:02}").chars() {
                editor.on_key(Key::Char(c));
            }
            editor.on_key(Key::Enter);
        }
        editor.on_key(Key::Esc);
        editor.on_key(Key::Char('g'));
        editor.on_key(Key::Char('g'));
    }
    editor
}

/// What every window's last frame drew, in the tree's order.
fn spans(seats: &Seats, windows: usize) -> Vec<Option<(usize, usize)>> {
    (0..windows).map(|i| seats[i].drawn_span).collect()
}

/// **Dragging one window's thumb scrolls that window and no other**, the
/// same buffer in both or not: the scroll's row aim belongs to the
/// window that scrolled, and a window drawn beside it keeps its page.
#[test]
fn dragging_one_windows_thumb_leaves_the_other_window_where_it_was() {
    let config = bare();
    ink(&config);
    let (w, h) = (81u16, 12u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    for same in [true, false] {
        let mut seats = Seats::default();
        let mut editor = two_windows_framed(same, &config, (w, h), &mut seats);
        let mut pointer = Pointer::default();
        let live = editor.live_pane();
        let other = 1 - live;
        let before = spans(&seats, 2);
        let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[live];
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", bar.x, bar.y + bar.height / 2),
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        centred_frame(&mut editor, &config, w, h, &mut seats);
        let after = spans(&seats, 2);
        assert_ne!(
            after[live], before[live],
            "same buffer {same}: the dragged window scrolls"
        );
        assert_eq!(
            after[other], before[other],
            "same buffer {same}: the other window keeps its page"
        );
    }
}

/// **The wheel scrolls the window under the pointer**, as helix's and
/// vim's do, and only that one: over the other window it scrolls that
/// window and leaves the keys and the live window's page where they were;
/// over the live window, the other one keeps its page.
#[test]
fn the_wheel_scrolls_the_window_under_the_pointer_and_no_other() {
    let config = bare();
    ink(&config);
    let (w, h) = (81u16, 12u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let wheel = |x: u16, y: u16| ratatui::crossterm::event::MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    };
    for same in [true, false] {
        let mut seats = Seats::default();
        let mut editor = two_windows_framed(same, &config, (w, h), &mut seats);
        let live = editor.live_pane();
        let window = editor.live_window();
        let other = 1 - live;
        let panes = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).panes;
        let before = spans(&seats, 2);
        wheel_scroll(
            &mut editor,
            &config,
            size,
            &mut seats,
            wheel(panes[live].x + 2, panes[live].y + 2),
            4,
            false,
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        centred_frame(&mut editor, &config, w, h, &mut seats);
        let after = spans(&seats, 2);
        assert_ne!(
            after[live], before[live],
            "same buffer {same}: the live window scrolls"
        );
        assert_eq!(
            after[other], before[other],
            "same buffer {same}: the other keeps its page"
        );
        let before = after;
        let line = editor.cursor_line();
        wheel_scroll(
            &mut editor,
            &config,
            size,
            &mut seats,
            wheel(panes[other].x + 2, panes[other].y + 2),
            4,
            false,
        );
        assert_eq!(
            editor.cursor_line(),
            line,
            "same buffer {same}: the live caret stays"
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        centred_frame(&mut editor, &config, w, h, &mut seats);
        let after = spans(&seats, 2);
        assert_eq!(
            editor.live_window(),
            window,
            "same buffer {same}: the keys stay where they were"
        );
        assert_ne!(
            after[other], before[other],
            "same buffer {same}: the window under the pointer scrolls"
        );
        assert_eq!(
            after[live], before[live],
            "same buffer {same}: the live window keeps its page"
        );
    }
}

/// **While a code is half-typed the wheel leaves the live window alone**,
/// its page and the caret the preedit is drawn and committed at; the
/// window beside it scrolls as ever. With the code done, the same flick
/// scrolls the live page and pushes the caret in.
#[test]
fn the_wheel_holds_the_live_window_while_a_code_is_half_typed() {
    let config = bare();
    ink(&config);
    let (w, h) = (81u16, 12u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let mut seats = Seats::default();
    let mut editor = two_windows_framed(true, &config, (w, h), &mut seats);
    let (live, other) = (editor.live_pane(), 1 - editor.live_pane());
    let panes = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).panes;
    let over = |i: usize| (panes[i].x + 2, panes[i].y + 2);
    let before = (spans(&seats, 2), editor.selection());
    for at in [Some(over(live)), None] {
        let (x, y) = at.unwrap_or((w - 1, h - 1));
        wheel_scroll(
            &mut editor,
            &config,
            size,
            &mut seats,
            notch(false, x, y),
            4,
            true,
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(
            (spans(&seats, 2), editor.selection()),
            before,
            "over {at:?}: nothing moves"
        );
    }
    let (x, y) = over(other);
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, x, y),
        1,
        true,
    );
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let after = spans(&seats, 2);
    assert_ne!(after[other], before.0[other], "the other window scrolls");
    assert_eq!(
        (after[live], editor.selection()),
        (before.0[live], before.1),
        "the live window stays"
    );
    let (x, y) = over(live);
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, x, y),
        4,
        false,
    );
    centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_ne!(
        spans(&seats, 2)[live],
        before.0[live],
        "done composing: the live page scrolls"
    );
    assert_ne!(editor.selection(), before.1, "…and pushes the caret in");
}

/// Two hundred `line N` lines in a window of 22 rows with scrolloff 5,
/// under helix's keys or vim's, and a frame drawn.
fn two_hundred_lines(vim: bool) -> (Editor, Config, Seats) {
    let mut editor = Editor::new();
    editor.execute(":syntax text").unwrap();
    editor.replace_everything(&(1..=200).map(|n| format!("line {n}\n")).collect::<String>());
    if vim {
        editor.execute(":keymap vim").unwrap();
    }
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.command_line = false;
    config.editor.scrolloff = 5;
    crate::theme::settle(&config, None);
    editor.set_page(22, 58);
    editor.set_wrap_width(60);
    let mut seats = Seats::default();
    loop_frame(&mut editor, &config, &mut seats);
    (editor, config, seats)
}

/// A frame of the window, its page then told to the editor, as the
/// loop tells it after every frame.
fn loop_frame(editor: &mut Editor, config: &Config, seats: &mut Seats) {
    caret_over_time(editor, config, seats, 60, 23);
    if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
        editor.set_page_span(a, b);
    }
}

/// The live window's top line and the cursor's, counted from one.
fn top_and_cursor(editor: &Editor, seats: &Seats) -> (Option<usize>, usize) {
    let top = seats[editor.live_pane()]
        .drawn_span
        .map(|(a, _)| editor.current_buffer().rope().char_to_line(a) + 1);
    (top, editor.cursor_line() + 1)
}

/// **The wheel moves the page and leaves the cursor**, pushed in only as
/// far as scrolloff, under either keymap — helix 25.07.1 in a pty,
/// 200 lines, 22 rows, scrolloff 5: three notches from the top leave
/// line 10 at the top and the cursor on line 15, and a notch back
/// leaves line 7 at the top and the cursor where it was. Notches
/// faster than the frames still add up; the wheel up at the top moves
/// nothing.
#[test]
fn the_wheel_moves_the_page_and_the_cursor_only_at_scrolloff() {
    for vim in [false, true] {
        let (mut editor, config, mut seats) = two_hundred_lines(vim);
        editor.scroll(3, true);
        loop_frame(&mut editor, &config, &mut seats);
        assert_eq!(
            top_and_cursor(&editor, &seats),
            (Some(1), 1),
            "vim {vim}: the wheel up at the top"
        );
        for _ in 0..3 {
            editor.scroll(3, false);
        }
        loop_frame(&mut editor, &config, &mut seats);
        assert_eq!(
            top_and_cursor(&editor, &seats),
            (Some(10), 15),
            "vim {vim}: three notches down"
        );
        editor.scroll(3, true);
        loop_frame(&mut editor, &config, &mut seats);
        assert_eq!(
            top_and_cursor(&editor, &seats),
            (Some(7), 15),
            "vim {vim}: a notch back"
        );
        loop_frame(&mut editor, &config, &mut seats);
        assert_eq!(
            top_and_cursor(&editor, &seats),
            (Some(7), 15),
            "vim {vim}: the page stays"
        );
    }
}

/// **A notch steps screen rows**, as `C-e` does: a line folded to three
/// rows takes three steps to pass.
#[test]
fn the_wheel_steps_the_rows_a_folded_line_is_drawn_in() {
    let (mut editor, config, mut seats) = two_hundred_lines(false);
    let long = format!("line 1 {}\n", "word ".repeat(30));
    let text = editor
        .current_buffer()
        .rope()
        .to_string()
        .replacen("line 1\n", &long, 1);
    editor.replace_everything(&text);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    loop_frame(&mut editor, &config, &mut seats);
    editor.scroll(3, false);
    loop_frame(&mut editor, &config, &mut seats);
    assert_eq!(
        top_and_cursor(&editor, &seats).0,
        Some(2),
        "three rows of line 1, then line 2 at the top"
    );
}

/// **The window under the pointer moves its own page**: a notch over the
/// window without the keys scrolls its page three lines and pushes its
/// caret in to its scrolloff, two notches back before a frame scroll it
/// six and push the caret in from the foot, and the live window's page,
/// its caret and the keys are left
/// where they were.
#[test]
fn the_wheel_moves_the_page_of_the_window_under_the_pointer_in_place() {
    let config = bare();
    ink(&config);
    let (w, h) = (81u16, 12u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    for same in [true, false] {
        let mut seats = Seats::default();
        let mut editor = two_windows_framed(same, &config, (w, h), &mut seats);
        let (live, window) = (editor.live_pane(), editor.live_window());
        let other = 1 - live;
        let id = editor.windows().leaves()[other];
        let panes = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).panes;
        let rows = panes[other].height as usize;
        let so = config.editor.scrolloff.min((rows - 1) / 2);
        let shown = |editor: &Editor, seats: &Seats| {
            let pane = editor.pane_of(id).expect("the other window");
            let _viewing = editor.view_pane(pane);
            let rope = editor.current_buffer().rope();
            (
                rope.char_to_line(seats[other].drawn_span.expect("a frame").0),
                rope.char_to_line(pane.cursor()),
            )
        };
        let (top, _) = shown(&editor, &seats);
        let before = (spans(&seats, 2)[live], editor.selection());
        let (x, y) = (panes[other].x + 2, panes[other].y + 2);
        wheel_scroll(
            &mut editor,
            &config,
            size,
            &mut seats,
            notch(false, x, y),
            1,
            false,
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        let (now, caret) = shown(&editor, &seats);
        assert_eq!(now, top + 3, "same buffer {same}: a notch is three lines");
        assert!(
            caret >= now + so && caret + so < now + rows,
            "same buffer {same}: the caret inside scrolloff"
        );
        for _ in 0..2 {
            wheel_scroll(
                &mut editor,
                &config,
                size,
                &mut seats,
                notch(true, x, y),
                1,
                false,
            );
        }
        centred_frame(&mut editor, &config, w, h, &mut seats);
        centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(
            shown(&editor, &seats),
            (top - 3, top - 3 + rows - 1 - so),
            "same buffer {same}: two notches back, the caret pushed up from the foot"
        );
        assert_eq!(
            (spans(&seats, 2)[live], editor.selection()),
            before,
            "same buffer {same}: the live window as it was"
        );
        assert_eq!(
            editor.live_window(),
            window,
            "same buffer {same}: the keys stay"
        );
    }
}

/// **On a 縱書 page the wheel turns the page sideways**, a 縱 a step,
/// and the cursor stays until scrolloff pushes it, as on a horizontal
/// page: three notches from the first 縱 leave the tenth first and the
/// cursor on the fifteenth.
#[test]
fn the_wheel_turns_a_vertical_page_and_leaves_the_cursor() {
    let text: String = (0..80).map(|_| "甲乙丙\n").collect();
    let mut editor = editor_with(&text);
    editor.set_ruby(yumete_core::ruby::Dialects::NONE);
    editor.set_layout(WritingLayout::Vertical);
    let mut config = vertical_config();
    config.editor.scrolloff = 5;
    let (w, h) = (80u16, 12u16);
    let mut seats = Seats::default();
    let frame = |editor: &mut Editor, seats: &mut Seats| {
        let lines = editor.current_buffer().line_count();
        let look = vertical::Look::of(editor, &config);
        let page = page_areas(editor, &config, Rect::new(0, 0, w, h), 0).panes[0];
        editor.set_zong_length(vertical::zong_length_for(&config, page.height, lines, look));
        editor.set_page(
            page.height as usize,
            vertical::Metrics::new(&config, page.height, lines, look).capacity(page.width),
        );
        caret_over_time(editor, &config, seats, w, h);
        if let Some((a, b)) = seats[0].drawn_span {
            editor.set_page_span(a, b);
        }
    };
    let first = |editor: &Editor, seats: &Seats| {
        let rope = editor.current_buffer().rope();
        (
            rope.char_to_line(seats[0].drawn_span.expect("a frame").0),
            editor.cursor_line(),
        )
    };
    frame(&mut editor, &mut seats);
    editor.scroll(3, true);
    frame(&mut editor, &mut seats);
    assert_eq!(
        first(&editor, &seats),
        (0, 0),
        "the wheel back at the start moves nothing"
    );
    for _ in 0..3 {
        editor.scroll(3, false);
    }
    frame(&mut editor, &mut seats);
    assert_eq!(first(&editor, &seats), (9, 14), "three notches on");
    editor.scroll(3, true);
    frame(&mut editor, &mut seats);
    assert_eq!(
        first(&editor, &seats),
        (6, 14),
        "a notch back leaves the cursor"
    );
}

/// The wheel, one notch down or up, at a cell.
fn notch(back: bool, x: u16, y: u16) -> ratatui::crossterm::event::MouseEvent {
    let kind = match back {
        true => MouseEventKind::ScrollUp,
        false => MouseEventKind::ScrollDown,
    };
    ratatui::crossterm::event::MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    }
}

/// Forty lines under three headings, the outline open on the left of a
/// frame with the keys back in the text, and one frame drawn.
fn headings_with_the_outline(config: &Config, (w, h): (u16, u16), seats: &mut Seats) -> Editor {
    let mut text = String::new();
    for heading in ["One", "Two", "Three"] {
        text.push_str(&format!("# {heading}\n\n"));
        for n in 1..=12 {
            text.push_str(&format!("{heading} line {n:02}\n"));
        }
        text.push('\n');
    }
    let mut editor = editor_with(&text);
    editor.execute(":sidebar-outline").unwrap();
    let live = editor.live_window();
    editor.focus_window(live);
    centred_frame(&mut editor, config, w, h, seats);
    editor
}

/// **An open picker takes the mouse from everything behind it**: a
/// press on the sidebar, its border, the scrollbar or the text, a drag
/// from any of them and the wheel all leave the page, the sidebar and
/// the keys as they were, the picker still open.
#[test]
fn an_open_picker_takes_the_mouse_from_everything_behind_it() {
    let config = bare();
    ink(&config);
    let (w, h) = (100u16, 24u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let mut seats = Seats::default();
    let mut editor = headings_with_the_outline(&config, (w, h), &mut seats);
    let side = Side::BOTH
        .into_iter()
        .find(|&s| editor.panel(s).is_some())
        .expect("the outline is open");
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('b'));
    assert!(editor.picker().is_some(), "the picker is open");
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let (panel, pane, bar) = (areas.panels[side as usize], areas.panes[0], areas.bars[0]);
    let border = match side {
        Side::Left => panel.x + panel.width - 1,
        Side::Right => panel.x,
    };
    let before = (
        editor.selection(),
        editor.panel_focus(),
        editor.width_of(side),
        editor.panel(side).map(|p| p.selected()),
    );
    let mut pointer = Pointer::default();
    let presses = [
        (panel.x + panel.width / 2, panel.y + 2),
        (border, panel.y + 3),
        (bar.x, bar.y + bar.height / 2),
        (pane.x + pane.width / 2, pane.y + 3),
    ];
    for (x, y) in presses {
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", x, y),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", pane.x + 4, pane.y + 6),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", 2, pane.y + 6),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", 2, pane.y + 6),
        );
        wheel_scroll(
            &mut editor,
            &config,
            size,
            &mut seats,
            notch(false, x, y),
            3,
            false,
        );
        let now = (
            editor.selection(),
            editor.panel_focus(),
            editor.width_of(side),
            editor.panel(side).map(|p| p.selected()),
        );
        assert_eq!(
            now, before,
            "a press at ({x}, {y}) reached behind the picker"
        );
        assert!(editor.picker().is_some(), "the picker stays open");
    }
    editor.on_key(Key::Esc);
    assert!(editor.picker().is_none());
    centred_frame(&mut editor, &config, w, h, &mut seats);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", pane.x + pane.width / 2, pane.y + 3),
    );
    assert_ne!(
        editor.selection(),
        before.0,
        "with the picker shut, a press in the text moves the caret"
    );
}

/// **The wheel over a sidebar scrolls no window**: a sidebar keeps its
/// place by its highlight, and the page beside it is not what the
/// pointer was on.
#[test]
fn the_wheel_over_a_sidebar_leaves_the_page_where_it_is() {
    let config = bare();
    ink(&config);
    let (w, h) = (100u16, 24u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let mut seats = Seats::default();
    let mut editor = headings_with_the_outline(&config, (w, h), &mut seats);
    let side = Side::BOTH
        .into_iter()
        .find(|&s| editor.panel(s).is_some())
        .expect("the outline is open");
    let panel = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).panels[side as usize];
    let before = (editor.selection(), editor.panel(side).map(|p| p.selected()));
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, panel.x + panel.width / 2, panel.y + 3),
        3,
        false,
    );
    assert_eq!(
        (editor.selection(), editor.panel(side).map(|p| p.selected())),
        before
    );
}

/// **A press or the wheel on the `:` menu stops there**: the menu takes
/// no mouse, and the text drawn under it is not what was pointed at.
#[test]
fn the_command_menu_keeps_the_mouse_off_the_text_under_it() {
    let config = bare();
    ink(&config);
    let (w, h) = (80u16, 20u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    let mut seats = Seats::default();
    centred_frame(&mut editor, &config, w, h, &mut seats);
    editor.on_key(Key::Char(':'));
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let menu = *seats.menus.first().expect("the menu was drawn");
    let at = (menu.x + menu.width / 2, menu.y + menu.height / 2);
    let before = editor.selection();
    let mut pointer = Pointer::default();
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", at.0, at.1),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", at.0, at.1),
    );
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, at.0, at.1),
        3,
        false,
    );
    assert_eq!(editor.selection(), before, "nothing under the menu moved");
    assert!(editor.prompt().is_some(), "the line is still open");
}

/// **Only a press in the text starts a range**: a drag on into the text
/// from a press on the scrollbar of a file that fits, from a press on a
/// sidebar's row, or from a press in a window that has since given the
/// keys away selects nothing.
#[test]
fn a_drag_selects_only_from_a_press_in_the_text() {
    let config = bare();
    ink(&config);
    let (w, h) = (100u16, 24u16);
    let size = Some(ratatui::layout::Size::new(w, h));

    let mut editor = editor_with("one\ntwo\nthree\n");
    let mut seats = Seats::default();
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let (pane, bar) = (areas.panes[0], areas.bars[0]);
    let mut pointer = Pointer::default();
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", bar.x, bar.y + 1),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", pane.x + pane.width / 2, pane.y + 2),
    );
    assert!(!editor.has_selection(), "from the bar of a file that fits");

    let mut seats = Seats::default();
    let mut editor = headings_with_the_outline(&config, (w, h), &mut seats);
    let side = Side::BOTH
        .into_iter()
        .find(|&s| editor.panel(s).is_some())
        .expect("the outline is open");
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let (panel, pane) = (areas.panels[side as usize], areas.panes[0]);
    let mut pointer = Pointer::default();
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", panel.x + panel.width / 2, panel.y + 2),
    );
    let live = editor.live_window();
    editor.focus_window(live);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", pane.x + pane.width / 2, pane.y + 5),
    );
    assert!(!editor.has_selection(), "from a sidebar's row");

    let mut seats = Seats::default();
    let mut editor = two_windows_framed(true, &config, (w, h), &mut seats);
    let panes = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).panes;
    let live = editor.live_pane();
    let mut pointer = Pointer::default();
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", panes[live].x + 6, panes[live].y + 1),
    );
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('w'));
    assert_ne!(
        editor.live_pane(),
        live,
        "the keys went to the other window"
    );
    let before = editor.selection();
    let into = panes[1 - live];
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", into.x + 6, into.y + 4),
    );
    assert_eq!(
        editor.selection(),
        before,
        "from a window that gave the keys away"
    );
}

/// **The thumb dragged to the foot of its bar shows the end** — the
/// page `G` shows, the thumb at the bottom — and dragged back up, the
/// top; the caret is kept on the page as `C-e` keeps it, and a drag
/// that started on the bar picks out nothing, the release ends it.
#[test]
fn dragging_the_thumb_scrolls_from_end_to_end() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 11u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(thumb_cells(&buffer, &config, bar), "##.......");
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", bar.x, bar.y),
    );
    assert_eq!(
        lines_shown(&editor, &seats).0,
        0,
        "a press on the thumb moves nothing"
    );
    // Down past the bar's foot, and across the text on the way.
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", 3, bar.y + 4),
    );
    centred_frame(&mut editor, &config, w, h, &mut seats);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, bar.y + bar.height + 3),
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        ".......##",
        "{}",
        buffer_to_text(&buffer)
    );
    let last = editor.current_buffer().rope().len_lines() - 1;
    assert_eq!(
        lines_shown(&editor, &seats),
        (last - 8, last),
        "a full page, ending on the last line"
    );
    assert!(caret_shown(&editor, &seats), "the caret on the page");
    let (from, to) = editor.selection();
    assert!(to - from <= 1, "nothing picked out: {from}..{to}");
    // Back up to the top.
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, 0),
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(thumb_cells(&buffer, &config, bar), "##.......");
    assert_eq!(lines_shown(&editor, &seats).0, 0);
    assert!(caret_shown(&editor, &seats));
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", bar.x, 0),
    );
    assert!(pointer.bar.is_none(), "let go");
    // A drag after the release is a drag in the text again.
    let before = lines_shown(&editor, &seats);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, bar.y + 8),
    );
    centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(lines_shown(&editor, &seats), before, "no thumb held");
}

/// **The thumb keeps the cell it was taken by under the pointer**, and
/// a press off the thumb jumps it to stand centred on the press, from
/// where the drag carries on.
#[test]
fn the_thumb_keeps_its_grab_and_a_press_off_it_jumps() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 11u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    for keymap in ["helix", "vim"] {
        let mut editor = editor_with(&text);
        editor.execute(&format!(":keymap {keymap}")).unwrap();
        let mut seats = Seats::default();
        let mut pointer = Pointer::default();
        let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
        centred_frame(&mut editor, &config, w, h, &mut seats);
        // Taken by its second cell and dragged four down.
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + 1),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", bar.x, bar.y + 5),
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(
            thumb_cells(&buffer, &config, bar),
            "....##...",
            "{keymap}: the second cell under the pointer:\n{}",
            buffer_to_text(&buffer)
        );
        assert!(caret_shown(&editor, &seats), "{keymap}");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", bar.x, bar.y + 5),
        );
        // A press on the thumb where it stands moves nothing.
        let shown = lines_shown(&editor, &seats);
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + 4),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", bar.x, bar.y + 4),
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(
            lines_shown(&editor, &seats),
            shown,
            "{keymap}: a press on the thumb"
        );
        // A press below it: centred on the press.
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + 7),
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(
            thumb_cells(&buffer, &config, bar),
            "......##.",
            "{keymap}: jumped:\n{}",
            buffer_to_text(&buffer)
        );
        // …and held there: one up takes it one up.
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("drag", bar.x, bar.y + 6),
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(thumb_cells(&buffer, &config, bar), ".....##..", "{keymap}");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", bar.x, bar.y + 6),
        );
        // A press above it, at the top cell: the top.
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y),
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(thumb_cells(&buffer, &config, bar), "##.......", "{keymap}");
        assert_eq!(lines_shown(&editor, &seats).0, 0, "{keymap}");
    }
}

/// **A click after the bar has scrolled moves the caret, not the
/// page**: the row the scroll left the caret on does not hold the
/// clicked line to it.
#[test]
fn a_click_after_the_bar_leaves_the_page() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 23u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=80).map(|n| format!("line {n:02}\n")).collect();
    for keymap in ["helix", "vim"] {
        let mut editor = editor_with(&text);
        editor.execute(&format!(":keymap {keymap}")).unwrap();
        let mut seats = Seats::default();
        let mut pointer = Pointer::default();
        let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
        centred_frame(&mut editor, &config, w, h, &mut seats);
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + 12),
        );
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("up", bar.x, bar.y + 12),
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        let shown = lines_shown(&editor, &seats);
        assert!(shown.0 > 0, "{keymap}: scrolled");
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", 2, 11),
        );
        centred_frame(&mut editor, &config, w, h, &mut seats);
        assert_eq!(lines_shown(&editor, &seats), shown, "{keymap}");
        assert_eq!(editor.cursor_line(), shown.0 + 11, "{keymap}");
    }
}

/// **A click on the text still puts the caret there**, and a drag from
/// the text still picks out a range; while the whole file fits the bar
/// has no thumb and a press on it does nothing.
#[test]
fn the_text_takes_clicks_beside_the_bar() {
    let config = bare();
    ink(&config);
    let (w, h) = (30u16, 11u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let at = text_at(&editor, &config, size, &seats, button("down", 2, 3)).expect("a character");
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", 2, 3),
    );
    assert_eq!(editor.cursor(), at);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", 5, 6),
    );
    let (from, to) = editor.selection();
    assert!(to - from > 1, "a range: {from}..{to}");
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", 5, 6),
    );
    let mut short = editor_with("one\ntwo\n");
    let mut seats = Seats::default();
    centred_frame(&mut short, &config, w, h, &mut seats);
    let bar = page_areas(&short, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let caret = short.cursor();
    left_button(
        &mut short,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", bar.x, bar.y + 5),
    );
    left_button(
        &mut short,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, bar.y + 7),
    );
    assert!(pointer.bar.is_none(), "no thumb to hold");
    assert_eq!(short.cursor(), caret);
}

/// **A press on another window's bar gives that window the keys**, as
/// a click on its text does, and scrolls that window only; side by side
/// and one above the other.
#[test]
fn a_press_on_another_windows_bar_scrolls_that_window() {
    let config = bare();
    ink(&config);
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    for split in [":vsplit", ":hsplit"] {
        let mut editor = editor_with(&text);
        editor.execute(split).unwrap();
        let (w, h) = (61u16, 16u16);
        let size = Some(ratatui::layout::Size::new(w, h));
        let mut seats = Seats::default();
        let mut pointer = Pointer::default();
        centred_frame(&mut editor, &config, w, h, &mut seats);
        let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
        let live = editor.live_pane();
        let other = 1 - live;
        let leaves = editor.windows().leaves();
        let bar = areas.bars[other];
        left_button(
            &mut editor,
            &config,
            size,
            &mut seats,
            &mut pointer,
            button("down", bar.x, bar.y + bar.height - 1),
        );
        assert_eq!(
            editor.live_window(),
            leaves[other],
            "{split}: the keys go to it"
        );
        let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
        let moved = thumb_cells(&buffer, &config, bar);
        assert!(
            moved.ends_with('#') && !moved.starts_with('#'),
            "{split}: {moved}\n{}",
            buffer_to_text(&buffer)
        );
        assert!(
            thumb_cells(&buffer, &config, areas.bars[live]).starts_with('#'),
            "{split}: the first window stays"
        );
        assert_eq!(seats[live].top.line, 0, "{split}");
        assert!(seats[other].top.line > 0, "{split}");
    }
}

/// **Two pages side by side scroll as one spread** by their one bar: at
/// its foot the second page ends on the document's last row.
#[test]
fn the_spreads_bar_scrolls_the_spread() {
    let config = bare();
    ink(&config);
    let (w, h) = (101u16, 7u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let text: String = (1..=50).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.set_pages_horizontal(2);
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    centred_frame(&mut editor, &config, w, h, &mut seats);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", bar.x, bar.y),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", bar.x, bar.y + bar.height - 1),
    );
    let (buffer, _) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        thumb_cells(&buffer, &config, bar),
        "....#",
        "{}",
        buffer_to_text(&buffer)
    );
    let rope = editor.current_buffer().rope();
    assert_eq!(
        seats[0].top.line,
        rope.len_lines() - 10,
        "ten rows to the spread, the last of them the last line"
    );
    assert!(caret_shown(&editor, &seats));
}

/// **The caret after a row that fills the page stands in the
/// scrollbar's column**: no empty row opens for it, and `A` on such a
/// row puts the caret in the window's last column, on the row's own row.
#[test]
fn the_caret_after_a_full_row_stands_in_the_scrollbars_column() {
    let config = bare();
    ink(&config);
    let (w, h) = (21u16, 6u16);
    let mut seats = Seats::default();
    let mut editor = editor_with(&format!("{}\nnext\n", "x".repeat(20)));
    editor.on_key(Key::Char('A'));
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        caret,
        Position::new(20, 0),
        "in the column, on the row:\n{}",
        buffer_to_text(&buffer)
    );
    assert_eq!(
        row_text(&buffer, 1).trim_end(),
        "next",
        "no row opened for it"
    );
    editor.on_key(Key::Esc);
    editor.execute(":view-scrollbar off").unwrap();
    // Without the column the row is one cell wider, so fill it again.
    let mut editor = editor_with(&format!("{}\nnext\n", "x".repeat(21)));
    editor.set_scrollbar(false);
    editor.on_key(Key::Char('A'));
    let (buffer, caret) = centred_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        caret,
        Position::new(0, 1),
        "off: a row of its own:\n{}",
        buffer_to_text(&buffer)
    );
}

#[test]
fn a_click_counts_from_what_is_on_the_page() {
    let mut editor = editor_with("abcdefghijklmnopqrstuvwxyz");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_soft_wrap(false);
    let config = bare();
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('l'));
    let (w, h) = (10u16, 4u16);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let click = |x: u16| {
        let mouse = ratatui::crossterm::event::MouseEvent {
            kind: ratatui::crossterm::event::MouseEventKind::Down(
                ratatui::crossterm::event::MouseButton::Left,
            ),
            column: x,
            row: 0,
            modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
        };
        text_at(&editor, &config, Some((w, h).into()), &seats, mouse)
    };
    // The leftmost cell is `q`, the seventeenth character counting from
    // zero. It was `r` while `gl` left the caret one past the `z` and the
    // window therefore ended on a blank column (#382).
    assert_eq!(click(0), Some(16));
    assert_eq!(click(8), Some(24));
}

/// A 漢字 the scroll cuts in half is drawn as air, not as half a 字.
#[test]
fn a_character_split_by_the_scroll_becomes_a_blank() {
    let mut editor = editor_with(&"字".repeat(20));
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_soft_wrap(false);
    let config = bare();
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('l'));
    // The caret rests on the twentieth 字, columns 38 and 39, and the whole
    // of it is brought into a window nine columns wide, its second half
    // too. The cut then falls at column 31, inside a 字.
    let (buffer, caret) = render_caret(&editor, &config, 9, 4);
    assert_eq!(caret.map(|p| p.x), Some(7), "the caret's 字 is on the page");
    assert_eq!(at(&buffer, 0, 0), " ", "the half 字 is air");
    assert_eq!(at(&buffer, 1, 0), "字", "and the whole ones follow it");
}

/// A click on drawn text means the character it stands before.
///
/// The cells are on the page but not in the file, so they are the one
/// thing a click cannot land *in* — and the candidate's own cells belong
/// to the character being typed, which is the character after them.
#[test]
fn a_click_on_a_candidate_means_the_character_it_stands_before() {
    let mut editor = editor_with("春夏秋冬");
    editor.set_candidate(vec![(0, 2, "候補".to_string())]);
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    editor.set_wrap_width(20);
    let (w, h) = (20u16, 4u16);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();

    let click = |x: u16| {
        let mouse = ratatui::crossterm::event::MouseEvent {
            kind: ratatui::crossterm::event::MouseEventKind::Down(
                ratatui::crossterm::event::MouseButton::Left,
            ),
            column: x,
            row: 0,
            modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
        };
        text_at(&editor, &config, Some((w, h).into()), &seats, mouse)
    };
    // 春夏候補秋冬 — the candidate is the four cells from 4.
    assert_eq!(click(0), Some(0), "春");
    assert_eq!(click(2), Some(1), "夏");
    for x in 4..8 {
        assert_eq!(click(x), Some(2), "the candidate at {x} means 秋");
    }
    assert_eq!(click(8), Some(2), "秋 itself");
    assert_eq!(click(10), Some(3), "冬");
}

#[test]
fn vertical_layout_stacks_characters_down_from_the_right_edge() {
    let mut editor = editor_with("春江潮水");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    // The first 縱 occupies the two rightmost cells, reading downward.
    for (row, expected) in ["春", "江", "潮", "水"].iter().enumerate() {
        assert_eq!(at(&buffer, 28, row as u16), *expected, "row {row}");
    }
}

#[test]
fn paragraphs_stack_leftward_one_gap_apart() {
    let mut editor = editor_with("上\n中\n下");
    let mut config = vertical_config();
    // A one-cell gap, which the factory page does not have (`:view-margin`).
    config.editor.zong_gap = 1;
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    // Two cells per 縱 plus a one-cell gap: 28, 25, 22, right to left.
    assert_eq!(at(&buffer, 28, 0), "上");
    assert_eq!(at(&buffer, 25, 0), "中");
    assert_eq!(at(&buffer, 22, 0), "下");
}

#[test]
fn a_long_paragraph_wraps_into_the_next_zong() {
    // Six rows of text area (8 minus the status line and the spare caret
    // row) means the 縱 wraps every six characters, however long the
    // configured 縱 is. The command row is off: this is about the 縱, and a
    // row spent on the footer would only move every coordinate below.
    let mut editor = editor_with(&"字".repeat(8));
    let mut config = vertical_config();
    config.editor.command_line = false;
    // A one-cell gap, which the factory page does not have (`:view-margin`).
    config.editor.zong_gap = 1;
    let buffer = render_vertical(&mut editor, &config, 20, 8);

    assert_eq!(at(&buffer, 18, 0), "字");
    assert_eq!(at(&buffer, 18, 5), "字");
    // The seventh character starts the next 縱, to the left.
    assert_eq!(at(&buffer, 15, 0), "字");
    assert_eq!(at(&buffer, 15, 1), "字");
    assert_eq!(at(&buffer, 15, 2), " ");
}

#[test]
fn hung_marks_sit_in_the_margin_tinted_apart_from_a_reading() {
    let mut editor = editor_with("曰：「學");
    editor.set_hanging_punctuation(true);
    let config = vertical_config();
    let buffer = render_vertical_ruby(&mut editor, &config, 20, 12);

    // The text column carries only text; the marks are beside it, in the
    // one-cell margin — half-width, which is what lets them fit in it.
    assert_eq!(at(&buffer, 17, 0), "曰");
    assert_eq!(at(&buffer, 17, 1), "學", "the bracket costs no row");
    assert_eq!(at(&buffer, 19, 0), ":");
    assert_eq!(at(&buffer, 19, 1), "｢", "beside 學, which it introduces");

    // A mark is tinted apart from a reading, which is set back instead.
    let mark = buffer[(19, 0)].style();
    assert!(mark.fg.is_some(), "a hung mark has a colour of its own");
    assert!(
        !mark.add_modifier.contains(Modifier::DIM),
        "it is punctuation, not an annotation"
    );
}

/// **光標蓋得住吊到旁邊的句讀**。
#[test]
fn the_caret_covers_a_mark_hung_into_the_margin() {
    let probe = |steps: usize| {
        let mut editor = editor_with("曰：「學");
        editor.set_hanging_punctuation(true);
        for _ in 0..steps {
            editor.on_key(Key::Char('l'));
        }
        let config = vertical_config();
        let buffer = render_vertical_ruby(&mut editor, &config, 20, 12);
        let block = |x: u16, y: u16| blocked(&buffer, x, y, ink(&config));
        (block(17, 0), block(19, 0), block(19, 1))
    };
    // 站在 曰 上：反白蓋的是正文那一格，旁邊兩個標記一個都不碰。
    assert_eq!(probe(0), (true, false, false), "站在 曰 上");
    // 站在 ： 上：它整個在旁邊那一欄，反白要跟過去。
    assert_eq!(probe(1), (false, true, false), "站在 ： 上");
    // 站在 「 上：同一欄，下面一行。
    assert_eq!(probe(2), (false, false, true), "站在 「 上");
}

/// 漢字 do not lean. The Chinese setting of `<em>` is a dot beside every
/// character of the run, and 縱書 puts it in the margin (Feature #236).
#[test]
fn an_emphasised_word_is_dotted_down_the_margin_beside_it() {
    let mut editor = editor_with("一*二三*四");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // The markers are still on the page (`:render basic` is the default), so
    // the 縱 reads 一 * 二 三 * 四 and the run is the two in the middle.
    let x = (0..20).find(|&x| at(&buffer, x, 0) == "一").unwrap();
    assert_eq!(at(&buffer, x, 2), "二");
    assert_eq!(at(&buffer, x, 3), "三");
    assert_eq!(at(&buffer, x + 2, 2), "·", "着重號 beside 二");
    assert_eq!(at(&buffer, x + 2, 3), "·", "着重號 beside 三");
    // …and beside nothing else, the markers included.
    for row in [0u16, 1, 4, 5] {
        assert_eq!(at(&buffer, x + 2, row), " ", "row {row} is not emphasised");
    }
}

/// `**` is a weight, not a 着重號; dotting both would put dots down half a
/// page. A line with no emphasis on it pays nothing for the feature — the
/// rightmost 縱 stays flush against the edge of the page.
#[test]
fn strong_is_a_weight_and_costs_the_page_no_margin() {
    let mut editor = editor_with("一**二三**四");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);
    let x = (0..20).find(|&x| at(&buffer, x, 0) == "一").unwrap();
    assert_eq!(x, 18, "flush right: nothing asked for a margin");
}

/// A 着重號 is bought the way a reading is: the layout pays a cell for the
/// 縱 that needs one. So on the factory page — `:view-margin dense`, no gap,
/// no 稿紙 rule — the dots are there, and they never land on the next 縱's
/// writing.
#[test]
fn a_dense_margin_buys_the_cell_a_dot_needs() {
    let mut editor = editor_with("甲乙丙丁\n一*二三*四");
    editor.set_margin(yumete_cjk::Margin::Dense);
    let mut config = vertical_config();
    config.editor.zong_gap = 0;
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // The first paragraph has no emphasis and pays nothing: flush right.
    let first = (0..20).find(|&x| at(&buffer, x, 0) == "甲").unwrap();
    assert_eq!(first, 18);
    // The second does, so the page opens a cell between the two — the only
    // thing that ever moves a 縱 on a dense page is a margin something
    // needs.
    let second = (0..20).find(|&x| at(&buffer, x, 0) == "一").unwrap();
    assert_eq!(first - second, 3, "two cells of writing and one of margin");
    assert_eq!(at(&buffer, second + 2, 2), "·", "着重號 beside 二");
    assert_eq!(at(&buffer, second + 2, 3), "·", "着重號 beside 三");
    // …and the 縱 to its right is untouched.
    for (row, ch) in ["甲", "乙", "丙", "丁"].iter().enumerate() {
        assert_eq!(at(&buffer, first, row as u16), *ch, "row {row}");
    }
}

/// `:view-margin`'s four answers, down the page: one paragraph folded into
/// two 縱 with a 着重號 **only in the first**, then a short paragraph.
///
/// Where each 縱 lands is the whole answer — a 縱 that buys the lane is a
/// cell wider, and everything to its left moves over.
#[test]
fn view_margin_decides_which_zong_buy_the_lane() {
    use yumete_cjk::Margin;
    let lefts = |margin: Margin| -> (Vec<u16>, bool) {
        let mut editor = editor_with("*甲*乙丙丁戊己庚辛\n末");
        editor.set_margin(margin);
        let mut config = vertical_config();
        config.editor.command_line = false;
        config.editor.zong_gap = 0;
        let buffer = render_vertical(&mut editor, &config, 20, 8);
        let find = |ch: &str, row: u16| (0..20).find(|&x| at(&buffer, x, row) == ch).unwrap();
        let dotted = (0..20).any(|x| (0..8).any(|y| at(&buffer, x, y) == "·"));
        (vec![find("甲", 1), find("戊", 0), find("末", 0)], dotted)
    };
    // Six to a 縱 here, and a half-width `*` is a square of its own:
    // 「*甲*乙丙丁」 then 「戊己庚辛」 — the emphasis is in the first alone.
    assert_eq!(
        lefts(Margin::Never),
        (vec![18, 16, 14], false),
        "nothing bought, no dots"
    );
    assert_eq!(
        lefts(Margin::Dense),
        (vec![17, 15, 13], true),
        "only the first 縱 carries the dot, so only it is a cell wider"
    );
    assert_eq!(
        lefts(Margin::Loose),
        (vec![17, 14, 12], true),
        "the paragraph carries one, so both its 縱 buy the lane; 末 does not"
    );
    assert_eq!(lefts(Margin::Always), (vec![17, 14, 11], true), "every 縱");
}

/// The cell a 縱 blanks is the one **it** bought, not the one the widest
/// 縱 on the page bought. A full-width reading covers the cell after it and
/// has to clear it; a 着重號 in a one-cell margin must not, or it rubs out
/// the 縱 to its right — which on this page is the one carrying the reading.
#[test]
fn a_dot_blanks_only_the_cell_its_own_zong_bought() {
    let mut editor = editor_with("<ruby>永<rt>ㄩㄥˇ</rt></ruby>和平\n一*二三*四");
    let config = vertical_config();
    let buffer = render_vertical_ruby(&mut editor, &config, 24, 12);

    let on_page = |c: &str| {
        (0..12)
            .flat_map(|y| (0..24).map(move |x| (x, y)))
            .any(|(x, y)| at(&buffer, x, y) == c)
    };
    for ch in ["永", "和", "平"] {
        assert!(on_page(ch), "{ch} was rubbed out by the dots beside it");
    }
    assert!(on_page("·"), "and the dots are drawn");
}

#[test]
fn a_hung_mark_does_not_paint_over_the_zong_beside_it() {
    // The margin is one cell. A full-width mark in it spills onto the 縱 to
    // the right and the character there is never drawn at all — which is
    // what a reader sees as "hanging hides my text".
    let mut editor = editor_with("一二三。四五\n甲乙丙丁戊己");
    editor.set_hanging_punctuation(true);
    editor.set_zong_length(6);
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // Two 縱: the first paragraph on the right, the second to its left.
    let first = (0..20).find(|&x| at(&buffer, x, 0) == "一").unwrap();
    let second = (0..20).find(|&x| at(&buffer, x, 0) == "甲").unwrap();
    assert!(second < first);
    // The mark hangs beside 三…
    assert_eq!(at(&buffer, first + 2, 2), "｡");
    // …and every character of the 縱 to its left is still on the page.
    for (row, ch) in ["甲", "乙", "丙", "丁", "戊", "己"].iter().enumerate() {
        assert_eq!(at(&buffer, second, row as u16), *ch, "row {row}");
    }
}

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

#[test]
fn digits_are_set_tatechuyoko_when_asked() {
    let mut editor = editor_with("第12章");
    editor.set_tatechuyoko(2);
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // Three rows, not four: the pair shares one slot and fills both cells.
    assert_eq!(at(&buffer, 18, 0), "第");
    assert_eq!(at(&buffer, 18, 1), "12");
    assert_eq!(at(&buffer, 18, 2), "章");
}

/// A group longer than the 字 is still **one row**, and hangs out of its
/// own 縱 into the 行間: short words and numbers are shown inline, and
/// widening the 縱距 for them is acceptable.
#[test]
fn a_long_tatechuyoko_group_hangs_into_the_gap() {
    let mut editor = editor_with("第1997章\n甲乙");
    editor.set_tatechuyoko(4);
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // One row of four cells, hung by its **right** edge against the 縱's
    // own, so the group's tail lines up with the 漢字 over it.
    assert_eq!(at(&buffer, 18, 0), "第");
    let group: Vec<String> = (16..20).map(|x| at(&buffer, x, 1)).collect();
    assert_eq!(group, ["1", "9", "9", "7"]);
    assert_eq!(at(&buffer, 18, 2), "章");

    // And the 縱 beside it stands two cells further off: the page bought
    // those cells for the group, the way it buys a reading its lane.
    assert_eq!(at(&buffer, 14, 0), "甲");
}

#[test]
fn punctuation_is_rotated_on_screen_but_not_in_the_buffer() {
    let mut editor = editor_with("「甲」。");
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    assert_eq!(at(&buffer, 18, 0), "﹁");
    assert_eq!(at(&buffer, 18, 1), "甲");
    assert_eq!(at(&buffer, 18, 2), "﹂");
    assert_eq!(at(&buffer, 18, 3), "︒");
    // What is saved to disk keeps the ordinary characters.
    assert_eq!(editor.current_buffer().text(), "「甲」。");
}

#[test]
fn hjkl_keep_their_screen_meaning_when_vertical() {
    let mut editor = editor_with("一二三\n四五六");
    editor.set_layout(WritingLayout::Vertical);
    // **這一條講的就是「跟着版面走」那一套**，而那是要撥的：出廠是行文那一套
    // （`h` `l` 走字、`j` `k` 走行，和橫排逐鍵相同）。
    editor.set_vertical_keys(yumete_cjk::VerticalKeys::Visual);
    editor.set_zong_length(32);

    // `j` reads onward down the 縱...
    editor.on_key(Key::Char('j'));
    assert_eq!(editor.cursor(), 1);
    editor.on_key(Key::Char('k'));
    assert_eq!(editor.cursor(), 0);
    // ...and `h` steps left, which is the next 縱 at the same depth.
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('h'));
    assert_eq!(editor.cursor_line(), 1);
    assert_eq!(editor.zong_position().slot, 1);
    // `l` steps back to the right.
    editor.on_key(Key::Char('l'));
    assert_eq!(editor.cursor_line(), 0);
    assert_eq!(editor.zong_position().slot, 1);
}

// ---- 改動條（#55/#298）------------------------------------------------

/// 把一份 `git diff -U0` 的輸出直接安進編輯器，不去問 git。
fn with_diff(editor: &mut Editor, diff: &str) {
    let lines = editor.current_buffer().line_count();
    editor.set_diff_gutter(true);
    editor.set_vcs(yumete_core::vcs::Changes::from_diff(diff, lines));
}

/// 改動條那一格在第幾欄：整條號碼帶的**末一格**，貼着正文。
fn bar_column(editor: &Editor, config: &Config) -> u16 {
    let gutter = gutter_width(
        editor.current_buffer().line_count(),
        config.editor.line_numbers,
        editor.has_a_problem_lane(),
    );
    gutter as u16 - 1
}

#[test]
fn the_change_bar_colours_the_cell_between_the_number_and_the_writing() {
    // 第 2 行新添、第 3 行改過，第 1、4 行没動過。
    let mut editor = editor_with("一\n二\n三\n四");
    with_diff(&mut editor, "@@ -1,0 +2,1 @@\n@@ -3 +3 @@\n");
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    let ink = ink(&config);
    let bar = bar_column(&editor, &config);
    let page = ink.page().bg;
    // **一個字，不是一塊底色**（同 helix：更細，而且和正文中間還有一些
    // 距離）。`▍` 只佔格子的八分之五又靠左，右邊那條縫
    // 是字形自己留的。所以驗的是**墨**和**那個字**，底色一路是紙。
    assert_eq!(buffer[(bar, 0)].symbol(), " ", "第 1 行没動過");
    assert_eq!(
        buffer[(bar, 1)].symbol(),
        super::CHANGE_BAR,
        "第 2 行是新添的"
    );
    assert_eq!(
        buffer[(bar, 1)].style().fg,
        Some(ink.vcs(crate::theme::Accent::Green)),
        "新添是綠的"
    );
    assert_eq!(buffer[(bar, 2)].symbol(), super::CHANGE_BAR, "第 3 行改過");
    assert_eq!(
        buffer[(bar, 2)].style().fg,
        Some(ink.vcs(crate::theme::Accent::Azure)),
        "改過是藍的"
    );
    assert_eq!(buffer[(bar, 3)].symbol(), " ", "第 4 行没動過");
    assert_eq!(buffer[(bar, 1)].style().bg, page, "底色一路是紙");
    // Warning: **號碼一個都没丟，正文一欄都没挪。** 這一條佔的是本來就空着的那
    // 一格（`GUTTER_AIR`），所以版心不動——功能落地那天頁面重排是這個設計
    // 從一開始要躲開的事。
    assert_eq!(row_text(&buffer, 1).trim_end(), "2 ▍二");
}

#[test]
fn a_deletion_is_an_edge_on_the_line_under_the_gap_not_a_filled_cell() {
    // 舊檔的第 3 行整個没了：`+2,0` 的 2 是缺口**上面**那一行。
    let mut editor = editor_with("一\n二\n三\n四");
    with_diff(&mut editor, "@@ -3,1 +2,0 @@\n");
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    let ink = ink(&config);
    let bar = bar_column(&editor, &config);
    assert_eq!(at(&buffer, bar, 2), "▔", "剪口畫在缺口下面那一行的頭上");
    assert_eq!(at(&buffer, bar, 1), " ", "缺口上面那一行自己没動過");
    // 一條邊，不是一格底色：那一行還在，塗滿會説成「這一行没了」。
    assert_eq!(buffer[(bar, 2)].style().bg, ink.page().bg);
    assert_eq!(buffer[(bar, 2)].style().fg, Some(ink.mark()));
}

#[test]
fn the_cut_falls_back_to_ascii_where_a_block_would_take_two_cells() {
    // U+2580–U+259F 整塊是 East Asian Ambiguous：CJK 字體的終端把它畫成兩
    // 格，而這一格只有一格寬——多出來的那一格會把整行推歪。
    assert_eq!(cut_glyph(true, true), "▔");
    assert_eq!(cut_glyph(false, true), "▁");
    assert_eq!(cut_glyph(true, false), "-");
    assert_eq!(cut_glyph(false, false), "_");
    for glyph in [cut_glyph(true, false), cut_glyph(false, false)] {
        assert!(
            glyph.is_ascii(),
            "退路要是任何字體都只佔一格的東西：{glyph}"
        );
    }
}

// ---- 語言服務器那一格（#53/#54）---------------------------------------

/// **邊欄那一圈框的一格，四樣寫法都算。** 下面幾條測試問的是「牆在第幾欄」
/// ——那件事與焦點無關，而畫法跟着焦點走（[`super::sidebar_shell`]）：沒焦點
/// 是細線 `│` 與四個角，有焦點是**雙線**（`║ ═ ╔╗╚╝`）。
///
/// 金底的空格也認：有焦點的一圈也可以是整圈刷成金底的空白格。
fn is_rule(b: &ratatui::buffer::Buffer, x: u16, y: u16) -> bool {
    let cell = &b[(x, y)];
    matches!(
        cell.symbol(),
        "│" | "┃" | "╭" | "╮" | "╰" | "╯" | "║" | "╔" | "╗" | "╚" | "╝" | BORDER_GRIP
    ) || (cell.symbol() == " " && cell.style().bg == Some(ink(&Config::default()).gold()))
}

/// 診斷那一格在第幾欄：**最左**，號碼前面——helix 的次序
/// （`GutterConfig::default`）。
///
/// Warning: **這是期望值，不是算出來的。** 寫成一支兩個參數都不看的
/// `fn(&Editor, &Config)`，`assert_eq!(cell, 0, "診斷在最左")` 就成了
/// `assert_eq!(0, 0)`。真正驗「在最左」的是下面拿它去索引畫面那幾句。
const PROBLEM_COLUMN: u16 = 0;

/// 開一個真的有路徑的檔——診斷是按**路徑**存的（服務器說的是一個檔），
/// 而 `editor_with` 造出來的是一本無名的草稿。
fn editor_on_disk(name: &str, text: &str) -> (Editor, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("yumete-problem-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(&path).unwrap();
    // **回緩衝區說的那個名字，不是我們拼的那個**。`Buffer::open`
    // 解析軟鏈接，而 `$TMPDIR` 在 macOS 上就是一條；拿我們拼的那個去
    // `set_problems`，診斷存在一個鍵上而畫的時候問的是另一個。
    let path = editor.current_buffer().path().unwrap().to_path_buf();
    (editor, path)
}

fn said(line: usize, severity: yumete_core::problem::Severity) -> yumete_core::problem::Problem {
    yumete_core::problem::Problem {
        line,
        utf16_column: 0,
        severity,
        message: "說不通".into(),
        source: Some("rust-analyzer".into()),
        code: None,
    }
}

/// 次序照 helix：**診斷｜空｜號碼｜空｜改動條**
/// （`GutterConfig::default`，25.07.1 的出廠值）。
#[test]
fn a_servers_complaint_takes_the_leftmost_column_the_way_helix_orders_them() {
    use yumete_core::problem::Severity;
    let (mut editor, path) = editor_on_disk("a.rs", "一\n二\n三\n四\n");
    editor.set_problems(
        path,
        "test".into(),
        vec![said(1, Severity::Error), said(2, Severity::Warn)],
    );
    // The lane is the subject: the message after the line is not.
    editor.set_end_of_line_diagnostics(None);
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    let ink = ink(&config);
    let cell = PROBLEM_COLUMN;
    assert_eq!(buffer[(cell, 0)].style().bg, ink.page().bg, "第 1 行没話說");
    assert_eq!(
        buffer[(cell, 1)].style().bg,
        Some(ink.mark()),
        "第 2 行有個錯：朱"
    );
    assert_eq!(
        buffer[(cell, 2)].style().bg,
        Some(ink.short_wash(crate::theme::Accent::Amber)),
        "第 3 行是個警告：淡琥珀"
    );
    // Warning: **錯那一格不寫字，另外三檔寫**：朱靠一塊滿的
    // 顏色說話，而淡底太淡，光靠它認不出是哪一檔。
    assert_eq!(at(&buffer, cell, 1), " ", "朱是一塊滿的顏色");
    assert_eq!(at(&buffer, cell, 2), "!", "警告有個字");
    // 診斷和號碼中間有一格空氣，那也是 helix 的（`Spacer`）。
    assert_eq!(row_text(&buffer, 1).trim_end(), "  2  二");
    assert_eq!(
        row_text(&buffer, 0).trim_end(),
        "  1  一",
        "没話說的那一行照舊"
    );
}

/// Warning: **散文稿一格都不多花。** 那兩欄是從正文身上要的，而中文裏兩格是一個
/// 整字——一本小説永遠不會有語言服務器，卻要為它讓出一個字的版心，是不划算
/// 的。判準是緩衝區的語法，不是「服務器起來了没有」：後者會讓版心隨一個子
/// 進程的生死伸縮。
#[test]
fn a_manuscript_does_not_pay_for_a_column_it_can_never_use() {
    let (prose, _) = editor_on_disk("第一章.md", "一\n二\n三\n四\n");
    let (code, _) = editor_on_disk("c.rs", "一\n二\n三\n四\n");
    let mode = LineNumbers::Absolute;
    assert_eq!(
        gutter_width(4, mode, prose.writes_code()),
        3,
        "號碼 ＋ 兩格空氣"
    );
    assert_eq!(
        gutter_width(4, mode, code.writes_code()),
        5,
        "再加診斷那一欄"
    );

    let config = Config::default();
    let buffer = render(&prose, &config, 20, 8);
    assert_eq!(row_text(&buffer, 0).trim_end(), "1  一");
}

/// **插入模式下不畫那個浮窗，格子照舊亮着**。
///
/// 正在打的那一行本來就是壞的，報它沒有意義，而浮窗一報就搶在補全前頭。
/// Neovim 的 `update_in_insert` 出廠就是 `false`。
/// **預覽開的是端着頁面的那個端口**，不然瀏覽器打開之後是空的。
///
/// Warning: **日誌是真的**——tinymist 0.13（`--no-open`）跑出來的原文，只刪掉了
/// 中間幾十行不相干的。自己編一份日誌來測，測的是自己的想像。
#[test]
fn the_preview_address_is_the_one_that_serves_the_page() {
    let real = "[INFO  tinymist_project::watch] NotifyActor: start watching files...
[INFO  tinymist_preview] Previewer: editor actor spawned
[INFO  tinymist::tool::preview::http] preview server listening on http://127.0.0.1:23626
[INFO  tinymist::tool::preview] Control panel server listening on: 127.0.0.1:23626
[INFO  tinymist::tool::preview::http] preview server listening on http://127.0.0.1:23625
[INFO  tinymist::tool::preview] Data plane server listening on: 127.0.0.1:23625
[INFO  tinymist::tool::preview] Static file server listening on: 127.0.0.1:23625";
    assert_eq!(
        super::server_addresses(real.lines().map(str::to_string))
            .page
            .as_deref(),
        Some("http://127.0.0.1:23625"),
        "Warning: 不是先印出來的 23626——那是控制面板，對 GET / 什麽都不回"
    );

    // 別的服務器不說這句話，那就還是第一個地址（舊行為）。
    let other = "serving on http://127.0.0.1:8080\nready";
    assert_eq!(
        super::server_addresses(other.lines().map(str::to_string))
            .page
            .as_deref(),
        Some("http://127.0.0.1:8080")
    );
    assert_eq!(
        super::server_addresses(std::iter::empty()).page,
        None,
        "一個字都没說"
    );

    // **同一趟也要認出控制面板那一個**：頁面給瀏覽器，控制面
    // 板是編輯器自己去連的 websocket，正文從那裏推過去而不必存盤。
    let both = super::server_addresses(real.lines().map(str::to_string));
    assert_eq!(both.page.as_deref(), Some("http://127.0.0.1:23625"));
    assert_eq!(
        both.control.as_deref(),
        Some("127.0.0.1:23626"),
        "Warning: 主機加端口，不帶 scheme——它是撥號用的，不是拿去 GET 的"
    );
    // 不說那句話的服務器沒有控制面板，那就沒有，功能缺席而不是壞掉。
    let plain = super::server_addresses(other.lines().map(str::to_string));
    assert_eq!(plain.control, None);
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

/// **End-of-line diagnostics**: off out of the factory; `basic` writes
/// errors and warnings after their line, `full` every level; the loudest
/// on a line wins, cut with `…` at the edge, not on the line being typed,
/// and moving with an inserted line.
#[test]
fn a_complaint_is_written_after_its_line() {
    use yumete_core::problem::{Problem, Severity};
    let (mut editor, path) = editor_on_disk("e.rs", "fn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n");
    let one = |line: usize, severity: Severity, message: &str| Problem {
        line,
        utf16_column: 0,
        severity,
        message: message.into(),
        source: None,
        code: None,
    };
    editor.set_problems(
        path,
        "test".into(),
        vec![
            one(0, Severity::Note, "only a note"),
            one(1, Severity::Hint, "just a hint"),
            one(1, Severity::Error, "unknown thing"),
            one(
                2,
                Severity::Warn,
                "a warning long enough that it cannot fit on a narrow page",
            ),
            one(3, Severity::Hint, "only a hint"),
        ],
    );
    let config = Config::default();
    let row = |b: &ratatui::buffer::Buffer, y: u16| row_text(b, y);
    // The gutter's lane and the cursor's hint say their own part either
    // way; the subject is the text written after each line.
    let after = |b: &ratatui::buffer::Buffer, y: u16, line: &str| {
        let row = row(b, y);
        row.split_once(line)
            .map(|(_, rest)| rest.trim_start().to_string())
            .unwrap_or_default()
    };
    let plain = ["fn a() {}", "fn b() {}", "fn c() {}", "fn d() {}"];
    let buffer = render(&editor, &config, 60, 8);
    for (y, line) in plain.iter().enumerate() {
        let rest = after(&buffer, y as u16, line);
        assert!(
            rest.is_empty() || rest.starts_with('╭') || rest.starts_with('│'),
            "off out of the factory: {:?}",
            row(&buffer, y as u16)
        );
    }

    editor.execute("view-diagnostics basic").unwrap();
    let buffer = render(&editor, &config, 60, 8);
    assert!(
        !row(&buffer, 0).contains("only a note"),
        "basic draws no note: {:?}",
        row(&buffer, 0)
    );
    assert!(
        row(&buffer, 1).contains("fn b() {}  unknown thing"),
        "the loudest: {:?}",
        row(&buffer, 1)
    );
    assert!(!row(&buffer, 1).contains("just a hint"));
    assert!(
        row(&buffer, 2).contains("a warning"),
        "basic draws a warning: {:?}",
        row(&buffer, 2)
    );
    assert!(
        !row(&buffer, 3).contains("only a hint"),
        "basic draws no hint: {:?}",
        row(&buffer, 3)
    );
    let narrow = render(&editor, &config, 40, 8);
    assert!(
        row(&narrow, 2).trim_end().ends_with('…'),
        "cut at the edge: {:?}",
        row(&narrow, 2)
    );

    editor.execute("view-diagnostics full").unwrap();
    let buffer = render(&editor, &config, 60, 8);
    assert!(
        row(&buffer, 0).contains("fn a() {}  only a note"),
        "{:?}",
        row(&buffer, 0)
    );
    assert!(
        row(&buffer, 1).contains("fn b() {}  unknown thing"),
        "still the loudest: {:?}",
        row(&buffer, 1)
    );
    assert!(row(&buffer, 2).contains("a warning"));
    assert!(
        row(&buffer, 3).contains("fn d() {}  only a hint"),
        "{:?}",
        row(&buffer, 3)
    );
    editor.execute("view-diagnostics off").unwrap();
    assert!(!row(&render(&editor, &config, 60, 8), 1).contains("unknown"));
    editor.execute("view-diagnostics").unwrap();
    assert!(
        !row(&render(&editor, &config, 60, 8), 1).contains("unknown"),
        "the bare word reports, it does not cycle"
    );
    editor.execute("view-diagnostics full").unwrap();

    // Typing on line 2: not there while it is typed; a line opened above
    // moves the message with its line.
    editor.execute(":2").unwrap();
    editor.on_key(yumete_core::input::Key::Char('i'));
    assert!(!row(&render(&editor, &config, 60, 8), 1).contains("unknown"));
    editor.on_key(yumete_core::input::Key::Esc);
    editor.on_key(yumete_core::input::Key::Char('O'));
    editor.on_key(yumete_core::input::Key::Esc);
    let buffer = render(&editor, &config, 60, 8);
    assert!(
        row(&buffer, 2).contains("fn b() {}  unknown thing"),
        "moved down: {:?}",
        row(&buffer, 2)
    );
}

/// **vim's `C-d` pages through a Markdown table**: it counts the grid's
/// rows, not the text's, so it does not bounce between two rows with the
/// view standing still. The bounce itself needs the live loop's settled
/// page and is measured in a pty (`:keymap-actions`, 80x24); this keeps
/// the path covered.
/// **helix's indent guides**: a rule at each level of the
/// leading blanks, a blank line taking the line above's, the cursor's
/// block a rung darker, and only in code, only with the setting on.
#[test]
fn indent_guides_stand_at_each_level_and_mark_the_cursor_s_block() {
    let text = "fn a() {\n    if x {\n        one();\n\n        two();\n    }\n}\n";
    let (mut editor, _path) = editor_on_disk("a.rs", text);
    editor.set_indent_width(4);
    for c in "jjj".chars() {
        editor.on_key(Key::Char(c));
    }
    let mut config = Config::default();
    config.editor.indent_guides = true;
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let palette = ink(&config);
    let buffer = render_with(&editor, &config, no_ime(), 40, 10);
    let row = |y: u16| row_text(&buffer, y);
    let x0 = row(0).find("fn").unwrap() as u16;
    let glyph = |x: u16, y: u16| buffer[(x, y)].symbol().to_string();
    assert_eq!(
        (glyph(x0, 1), glyph(x0 + 4, 1)),
        ("│".into(), "i".into()),
        "one level: a rule at 0\n{}",
        row(1)
    );
    assert_eq!(
        (glyph(x0, 2), glyph(x0 + 4, 2)),
        ("│".into(), "│".into()),
        "two levels\n{}",
        row(2)
    );
    assert_eq!(glyph(x0 + 4, 3), "│", "a blank line takes the line above's");
    assert_eq!(glyph(x0, 0), "f", "no indent, no rule");
    // The cursor is on the blank line inside `if`: that block's rule is darker.
    assert_eq!(
        buffer[(x0 + 4, 2)].fg,
        palette.furniture(),
        "the block's rule"
    );
    assert_eq!(buffer[(x0, 2)].fg, palette.rule(), "the outer one");

    config.editor.indent_guides = false;
    let buffer = render_with(&editor, &config, no_ime(), 40, 10);
    assert_eq!(buffer[(x0, 2)].symbol(), " ", "off");

    let mut prose = editor_with("    an indented paragraph\n");
    prose.execute(":syntax markdown").unwrap();
    config.editor.indent_guides = true;
    let buffer = render_with(&prose, &config, no_ime(), 40, 6);
    assert!(
        !row_text(&buffer, 0).contains('│'),
        "not in prose: {}",
        row_text(&buffer, 0)
    );
}

/// **A tag in a comment takes the diagnostics' colours** (as
/// helix's comment grammar): in code's comments and prose's, not in a
/// sentence.
#[test]
fn a_todo_in_a_comment_is_marked_and_a_note_in_a_sentence_is_not() {
    let config = Config::default();
    let palette = ink(&config);
    let at = |buffer: &ratatui::buffer::Buffer, word: &str| {
        let row = (0..buffer.area.height)
            .find(|&y| row_text(buffer, y).contains(word))
            .expect("drawn");
        let x = row_text(buffer, row).find(word).unwrap() as u16;
        buffer[(x, row)].style()
    };
    let (editor, _path) =
        editor_on_disk("a.rs", "fn one() {} // TODO: later\n// FIXME(ann): now\n");
    let buffer = render_with(&editor, &config, no_ime(), 60, 8);
    assert_eq!(at(&buffer, "TODO").fg, Some(palette.azure()), "info");
    assert!(at(&buffer, "TODO").add_modifier.contains(Modifier::BOLD));
    assert_eq!(at(&buffer, "FIXME").fg, Some(palette.mark()), "error");
    assert_ne!(
        at(&buffer, "later").fg,
        Some(palette.azure()),
        "only the tag"
    );

    let editor = editor_with("NOTE: a sentence.\n\nText %%TODO: check%% more.\n");
    let buffer = render_with(&editor, &config, no_ime(), 60, 8);
    assert_ne!(
        at(&buffer, "NOTE").fg,
        Some(palette.azure()),
        "a sentence's word"
    );
    assert_eq!(
        at(&buffer, "TODO").fg,
        Some(palette.azure()),
        "a note to oneself"
    );
}

/// **What a yank copied wears the selection's ground for a moment**, and
/// only with `[editor] yank_flash` on.
#[test]
fn a_yank_is_lit_only_when_the_setting_is_on() {
    let mut editor = editor_with("alpha beta\n");
    editor.execute(":keymap vim").unwrap();
    for c in "wyiw".chars() {
        editor.on_key(Key::Char(c));
    }
    let lit = |on: bool| {
        let mut config = Config::default();
        config.editor.yank_flash = on;
        let buffer = render_with(&editor, &config, no_ime(), 40, 6);
        let row = row_text(&buffer, 0);
        // `t`: in the word, off the cursor's own cell.
        let x = row.find("beta").expect("drawn") as u16 + 2;
        buffer[(x, 0)].style().bg == Some(ink(&config).selection())
    };
    assert!(lit(true), "lit with the setting on");
    assert!(!lit(false), "dark with it off");

    // Under helix's keys the copy stays selected, so the flash is drawn
    // reversed over it.
    let mut editor = editor_with("alpha beta\n");
    for c in "xy".chars() {
        editor.on_key(Key::Char(c));
    }
    let mut config = Config::default();
    let ground = |config: &Config| {
        let buffer = render_with(&editor, config, no_ime(), 40, 6);
        let x = row_text(&buffer, 0).find("beta").expect("drawn") as u16 + 2;
        buffer[(x, 0)].style().bg
    };
    let selected = ground(&config);
    assert_eq!(
        selected,
        Some(ink(&config).selection()),
        "selected, flash off"
    );
    config.editor.yank_flash = true;
    assert_ne!(
        ground(&config),
        selected,
        "the flash is seen over the selection"
    );
}

/// **The selection's other copies wear the search panel's faint ground**
/// (`[editor] selection_highlight`), under either keymap, and only with
/// the setting on; the selection keeps its own ground.
#[test]
fn a_selection_s_copies_are_lit_only_when_the_setting_is_on() {
    // Where each `word` starts on row `y`, by cell.
    let starts = |buffer: &ratatui::buffer::Buffer, y: u16, word: &str| -> Vec<u16> {
        let row: Vec<String> = (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol().to_string())
            .collect();
        let want: Vec<String> = word.chars().map(String::from).collect();
        (0..row.len().saturating_sub(want.len()))
            .filter(|&x| row[x..x + want.len()] == want[..])
            .map(|x| x as u16)
            .collect()
    };
    for keymap in [":keymap helix", ":keymap vim"] {
        let mut editor = editor_with("rain on the rain\ndrain\n");
        editor.execute(keymap).unwrap();
        for c in "vlll".chars() {
            editor.on_key(Key::Char(c));
        }
        assert_eq!(editor.selection(), (0, 4), "{keymap}: `rain` selected");
        let grounds = |on: bool| {
            let mut config = Config::default();
            config.editor.line_numbers = LineNumbers::None;
            config.editor.selection_highlight = on;
            let buffer = render_with(&editor, &config, no_ime(), 40, 6);
            let ink = ink(&config);
            let first = starts(&buffer, 0, "rain");
            let second = starts(&buffer, 1, "rain");
            assert_eq!((first.len(), second.len()), (2, 1), "{keymap}: drawn");
            let ground = |x: u16, y: u16| buffer[(x + 1, y)].style().bg;
            assert_eq!(
                ground(first[0], 0),
                Some(ink.selection()),
                "{keymap}: the selection's own"
            );
            [ground(first[1], 0), ground(second[0], 1)].map(|bg| bg == Some(ink.faint_wash()))
        };
        assert_eq!(
            grounds(true),
            [true, true],
            "{keymap}: lit with the setting on"
        );
        assert_eq!(grounds(false), [false, false], "{keymap}: dark with it off");
    }
}

/// **A vertical page lights the copies too**, on the same ground.
#[test]
fn a_vertical_page_lights_the_selection_s_copies() {
    let mut editor = editor_with("雨水和雨水\n");
    let mut config = vertical_config();
    render_vertical(&mut editor, &config, 30, 12);
    editor.on_key(Key::Char('v'));
    editor.on_key(Key::Char('j'));
    assert_eq!(editor.selection(), (0, 2), "雨水 selected down the 縱");
    let ink = ink(&config);
    let lit = |editor: &mut Editor, config: &Config| {
        let buffer = render_vertical(editor, config, 30, 12);
        assert_eq!(at(&buffer, 28, 3), "雨");
        [3u16, 4].map(|y| buffer[(28, y)].style().bg == Some(ink.faint_wash()))
    };
    assert_eq!(lit(&mut editor, &config), [false, false], "off");
    config.editor.selection_highlight = true;
    assert_eq!(lit(&mut editor, &config), [true, true], "on");
}

/// The text row `y` of a page drawn with `[editor] whitespace = word`,
/// trailing blanks off.
fn row_with_blanks(editor: &Editor, word: &str, y: u16) -> String {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.whitespace = word.to_string();
    let buffer = render_with(editor, &config, no_ime(), 40, 6);
    row_text(&buffer, y).trim_end().to_string()
}

/// **Whitespace marks follow their mode** (`[editor] whitespace`): a dot
/// in a space's cell, an arrow in the first cell of the room a tab
/// opens and the rest of it blank; the one space between two words is
/// left bare by `boundary`, and `selection` marks only inside it.
#[test]
fn whitespace_marks_follow_their_mode() {
    let mut editor = editor_with("ab\tc d  e \n");
    let room = editor.tab_stop() - 2 % editor.tab_stop();
    let tab = format!("\u{21e5}{}", " ".repeat(room - 1));
    assert_eq!(
        row_with_blanks(&editor, "off", 0),
        format!("ab{}c d  e", " ".repeat(room))
    );
    assert_eq!(
        row_with_blanks(&editor, "all", 0),
        format!("ab{tab}c\u{22c5}d\u{22c5}\u{22c5}e\u{22c5}")
    );
    assert_eq!(
        row_with_blanks(&editor, "boundary", 0),
        format!("ab{tab}c d\u{22c5}\u{22c5}e\u{22c5}")
    );
    assert_eq!(
        row_with_blanks(&editor, "trailing", 0),
        format!("ab{}c d  e\u{22c5}", " ".repeat(room))
    );
    assert_eq!(
        row_with_blanks(&editor, "selection", 0),
        format!("ab{}c d  e", " ".repeat(room)),
        "a bare cursor"
    );
    // `v` on one space: a selection of one character, marked.
    for keymap in ["helix", "vim"] {
        let mut one = editor_with("ab\tc d  e \n");
        one.execute(&format!(":keymap {keymap}")).unwrap();
        for c in "0llllv".chars() {
            one.on_key(Key::Char(c));
        }
        assert_eq!(
            row_with_blanks(&one, "selection", 0),
            format!("ab{}c\u{22c5}d  e", " ".repeat(room)),
            "{keymap}: v on a space"
        );
        one.on_key(Key::Esc);
        assert_eq!(
            row_with_blanks(&one, "selection", 0),
            format!("ab{}c d  e", " ".repeat(room)),
            "{keymap}: a bare cursor on a space"
        );
    }
    for c in "vllll".chars() {
        editor.on_key(Key::Char(c));
    }
    assert_eq!(
        editor.selection(),
        (0, 5),
        "ab, the tab, c and a space selected"
    );
    assert_eq!(
        row_with_blanks(&editor, "selection", 0),
        format!("ab{tab}c\u{22c5}d  e")
    );
    // A glyph the page could not draw in one cell is the factory's.
    let mut config = Config::default();
    config.editor.whitespace_space_character = "\u{6c34}".to_string();
    assert_eq!(BlankMarks::of(&config, false, Vec::new()).space, '\u{22c5}');
    assert_eq!(
        BlankMarks::of(&config, true, Vec::new()).show,
        yumete_core::whitespace::Show::Off,
        "a peek"
    );
}

/// **A mark changes a blank cell's glyph and ink and nothing else**: with
/// a selection and its copies lit on the faint ground the search panel's
/// hits share, every ground and the caret are where they were with the
/// marks off.
#[test]
fn whitespace_marks_leave_every_ground_and_the_caret_alone() {
    let mut editor = editor_with("ab  cd ab  cd\n\tab cd \n");
    for c in "vlll".chars() {
        editor.on_key(Key::Char(c));
    }
    assert_eq!(editor.selection(), (0, 4), "`ab` and two spaces selected");
    let drawn = |word: &str| {
        let mut config = Config::default();
        config.editor.line_numbers = LineNumbers::None;
        config.editor.selection_highlight = true;
        config.editor.whitespace = word.to_string();
        let (buffer, caret) = render_caret(&editor, &config, 40, 6);
        (buffer, caret, ink(&config))
    };
    let (bare, caret, ink) = drawn("off");
    let (marked, marked_caret, _) = drawn("all");
    assert_eq!(marked_caret, caret, "the caret");
    let mut changed = 0;
    for y in 0..6 {
        for x in 0..40 {
            let (a, b) = (&bare[(x, y)], &marked[(x, y)]);
            assert_eq!(a.bg, b.bg, "the ground at {x},{y}");
            if a.symbol() != b.symbol() {
                assert_eq!(a.symbol(), " ", "only a blank cell changes, at {x},{y}");
                assert!(
                    ["\u{22c5}", "\u{21e5}"].contains(&b.symbol()),
                    "{x},{y}: {:?}",
                    b.symbol()
                );
                assert_eq!(b.fg, ink.rule(), "the guide's ink at {x},{y}");
                changed += 1;
            }
        }
    }
    assert_eq!(
        changed, 8,
        "six spaces on the first line, a tab and two spaces on the second"
    );
    assert!(
        bare.content().iter().any(|c| c.bg == ink.selection()),
        "a selection drawn"
    );
    assert!(
        bare.content().iter().any(|c| c.bg == ink.faint_wash()),
        "copies drawn"
    );
}

/// **A vertical page marks its blanks too**, a slot each.
#[test]
fn a_vertical_page_marks_its_blanks() {
    let count = |buffer: &ratatui::buffer::Buffer, glyph: &str| {
        buffer
            .content()
            .iter()
            .filter(|c| c.symbol() == glyph)
            .count()
    };
    let mut editor = editor_with("\u{6c34} \u{706b}  \u{6728}\t\u{91d1} \n");
    let mut config = vertical_config();
    for (word, spaces, tabs) in [
        ("off", 0, 0),
        ("all", 4, 1),
        ("boundary", 3, 1),
        ("trailing", 1, 0),
    ] {
        config.editor.whitespace = word.to_string();
        let buffer = render_vertical(&mut editor, &config, 30, 12);
        assert_eq!(
            (count(&buffer, "\u{22c5}"), count(&buffer, "\u{21e5}")),
            (spaces, tabs),
            "{word}"
        );
    }
}

/// The cells of row `y` from `x`, as text, and the ink of the first cell
/// of `word` in it.
fn word_ink(buffer: &ratatui::buffer::Buffer, word: &str) -> Option<ratatui::style::Color> {
    let area = buffer.area;
    for y in 0..area.height {
        let row: Vec<&str> = (0..area.width).map(|x| buffer[(x, y)].symbol()).collect();
        let line: String = row.concat();
        if let Some(at) = line.find(word) {
            let x = line[..at].chars().count() as u16;
            return buffer[(x, y)].fg.into();
        }
    }
    None
}

#[test]
fn vims_half_page_walks_down_a_markdown_table() {
    let mut text = String::from("A line before the table, as on the keymap-actions page.\n\n| name | what |\n| --- | --- |\n");
    for i in 0..150 {
        // Wider than the window: as text each row wraps, while the grid
        // draws it as one.
        text.push_str(&format!(
            "| row{i} | {} |\n",
            "a long cell of text ".repeat(6)
        ));
    }
    let (mut editor, _path) = editor_on_disk("t.md", &text);
    editor.execute(":keymap vim").unwrap();
    // The table drawn as a grid, as the factory render level draws it.
    editor.set_render(yumete_core::editor::Render::Full);
    let config = Config::default();
    crate::theme::settle(&config, None);
    let (w, h) = (80u16, 24u16);
    editor.set_wrap_width((w as usize).saturating_sub(gutter_in(
        w as usize,
        editor.current_buffer().line_count(),
        config.editor.line_numbers,
        false,
    )));
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut seats = Seats::default();
    let mut seen = Vec::new();
    for _ in 0..7 {
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        editor.on_key(yumete_core::input::Key::Ctrl('d'));
        seen.push(editor.cursor_line());
    }
    assert!(
        seen.windows(2).all(|w| w[1] > w[0]),
        "each C-d goes further down: {seen:?}"
    );
}

/// **Prose too, after the paragraph's last row**, as
/// helix and nvim: a spelling checker's word seen without moving.
#[test]
fn a_complaint_follows_a_paragraphs_last_row() {
    use yumete_core::problem::{Problem, Severity};
    let text = "A paragraph long enough that it has to wrap onto a second row here.\n";
    let (mut editor, path) = editor_on_disk("p.md", text);
    editor.mark_served(path.clone());
    editor.set_problems(
        path,
        "test".into(),
        vec![Problem {
            line: 0,
            utf16_column: 2,
            severity: Severity::Warn,
            message: "spelling".into(),
            source: None,
            code: None,
        }],
    );
    editor.execute("view-diagnostics basic").unwrap();
    let buffer = render_wrapped(&mut editor, &Config::default(), 50, 8);
    assert!(
        !row_text(&buffer, 0).contains("spelling"),
        "{:?}",
        row_text(&buffer, 0)
    );
    assert!(
        row_text(&buffer, 1).contains("  spelling"),
        "{:?}",
        row_text(&buffer, 1)
    );
}

#[test]
fn a_complaint_and_a_change_sit_in_their_own_cells() {
    use yumete_core::problem::Severity;
    let (mut editor, path) = editor_on_disk("b.rs", "一\n二\n三\n四\n");
    editor.set_problems(path, "test".into(), vec![said(1, Severity::Error)]);
    // The lane is the subject: the message after the line is not.
    editor.set_end_of_line_diagnostics(None);
    with_diff(&mut editor, "@@ -1,0 +2,1 @@\n");
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    // 同一行上兩件事，各佔各的一格，誰也不蓋誰。
    let ink = ink(&config);
    assert_eq!(
        buffer[(PROBLEM_COLUMN, 1)].style().bg,
        Some(ink.mark()),
        "診斷是一塊朱"
    );
    assert_eq!(
        at(&buffer, bar_column(&editor, &config), 1),
        super::CHANGE_BAR
    );
    assert_eq!(row_text(&buffer, 1).trim_end(), "  2 ▍二");
}

/// Warning: **四檔分兩級，而那是唯一的第二條線索**。不用字形、只要鋪滿，分得出
/// 四檔的只剩顏色——而百個男人裏有八個分不出紅綠。所以朱是**原色**那一檔，
/// 另外三個是 1.5:1 的淡底：分不出顏色的人照樣分得出「亮的一塊」和「淡的一塊」，
/// 也就照樣看得見哪一行是錯。這個明暗差是要求，不是風格。
#[test]
fn the_error_block_is_louder_than_the_other_three() {
    use yumete_core::problem::Severity;
    let config = Config::default();
    let ink = ink(&config);
    let ground = |s: Severity| match super::problem_cell(s, ink, Style::default()).style.bg {
        Some(ratatui::style::Color::Rgb(r, g, b)) => (r, g, b),
        other => panic!("一塊鋪滿的顏色，不是 {other:?}"),
    };
    let paper = match ink.page().bg {
        Some(ratatui::style::Color::Rgb(r, g, b)) => (r, g, b),
        other => panic!("{other:?}"),
    };
    let away = |c: (u8, u8, u8)| {
        let d = |a: u8, b: u8| f64::from(a).max(f64::from(b)) - f64::from(a).min(f64::from(b));
        d(c.0, paper.0) + d(c.1, paper.1) + d(c.2, paper.2)
    };
    let error = away(ground(Severity::Error));
    for quiet in [Severity::Warn, Severity::Note, Severity::Hint] {
        assert!(
            away(ground(quiet)) < error,
            "{quiet:?} 不許和朱一樣響：{:?} vs {:?}",
            ground(quiet),
            ground(Severity::Error)
        );
    }
    // …而每一格都是一塊真的顏色，不是紙——四檔都要看得見。
    for any in [
        Severity::Error,
        Severity::Warn,
        Severity::Note,
        Severity::Hint,
    ] {
        assert_ne!(ground(any), paper, "{any:?} 畫在紙上等於没畫");
    }
    // Warning: **安靜的三檔靠字認，朱靠顏色認。** 底淡到分不出是哪一檔的時候，
    // 字是唯一還說得出話的東西。
    let glyph = |s: Severity| {
        super::problem_cell(s, ink, Style::default())
            .content
            .to_string()
    };
    assert_eq!(glyph(Severity::Error), " ", "朱不寫字");
    for quiet in [Severity::Warn, Severity::Note, Severity::Hint] {
        assert_ne!(glyph(quiet), " ", "{quiet:?} 要有個字");
        // 一格，不管終端把 `·` 算幾格——那個退路（`.`）就是為這件事寫的。
        assert_eq!(
            yumete_cjk::str_width(&glyph(quiet)),
            1,
            "{quiet:?} 只許佔一格"
        );
    }
    // Warning: **四檔要兩兩分得開。** 把 `Note` 與 `Hint` 改成和 `Warn` 逐字
    // 相同，別的測試照樣全綠——而這一節的整個立論正是「三檔彼此認得出」。
    let all = [
        Severity::Error,
        Severity::Warn,
        Severity::Note,
        Severity::Hint,
    ];
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            assert_ne!(
                (ground(*a), glyph(*a)),
                (ground(*b), glyph(*b)),
                "{a:?} 和 {b:?} 畫得一模一樣"
            );
        }
    }
}

#[test]
fn a_deletion_at_the_foot_is_an_edge_under_the_last_line() {
    let mut editor = editor_with("一\n二\n三\n四");
    with_diff(&mut editor, "@@ -5,2 +4,0 @@\n");
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 8);

    let bar = bar_column(&editor, &config);
    assert_eq!(at(&buffer, bar, 3), "▁", "下面没有行了，綫畫在最後一行腳下");
}

#[test]
fn a_wrapped_paragraph_carries_the_bar_the_whole_way_down() {
    // 一段折成好幾行，改動條是「條」——整段每一列都有。剪口反過來只在段首
    // 那一列：折行折出來的每一列並不是一段的開頭。
    let mut editor = editor_with("甲乙丙丁戊己庚辛壬癸子丑寅卯\n二\n三");
    let config = Config::default();
    let gutter = gutter_width(3, config.editor.line_numbers, editor.writes_code());
    editor.set_wrap_width(12usize.saturating_sub(gutter));
    with_diff(&mut editor, "@@ -1 +1 @@\n");
    let buffer = render(&editor, &config, 12, 8);

    let ink = ink(&config);
    let bar = bar_column(&editor, &config);
    let changed = Some(ink.vcs(crate::theme::Accent::Azure));
    let page = ink.page().bg;
    // 第 1 段折成四列，四列都是它。
    for y in 0..4 {
        assert_eq!(
            buffer[(bar, y)].symbol(),
            super::CHANGE_BAR,
            "折出來的第 {y} 列"
        );
        assert_eq!(buffer[(bar, y)].style().fg, changed, "折出來的第 {y} 列");
    }
    assert_eq!(buffer[(bar, 4)].symbol(), " ", "下一段不是它");
    assert_eq!(buffer[(bar, 4)].style().bg, page, "下一段不是它");

    // 剪口反過來：同一段折成四列，綫只畫在段首那一列。
    let mut editor = editor_with("甲乙丙丁戊己庚辛壬癸子丑寅卯\n二\n三");
    editor.set_wrap_width(12usize.saturating_sub(gutter));
    with_diff(&mut editor, "@@ -1,1 +0,0 @@\n");
    let buffer = render(&editor, &config, 12, 8);
    let rows: Vec<String> = (0..5).map(|y| at(&buffer, bar, y)).collect();
    assert_eq!(rows[0], "▔");
    assert_eq!(rows.iter().filter(|s| *s == "▔").count(), 1, "{rows:?}");
}

#[test]
fn the_change_bar_draws_nothing_until_it_is_asked_for() {
    // 出廠的 `Editor` 是關着的——開它的是配置與 `:view-diff`。關着的時候
    // 連一個子進程都不許生，更不許在紙上留一筆。
    let mut editor = editor_with("一\n二");
    assert!(!editor.diff_gutter());
    editor.set_vcs(yumete_core::vcs::Changes::from_diff("@@ -1,0 +1,2 @@\n", 2));
    let config = Config::default();
    let buffer = render(&editor, &config, 20, 6);

    let bar = bar_column(&editor, &config);
    let page = ink(&config).page().bg;
    assert_eq!(buffer[(bar, 0)].style().bg, page);
    assert_eq!(buffer[(bar, 1)].style().bg, page);
}

/// [`rested_on`] under `config`.
fn rested_on_with(
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    (w, h): (u16, u16),
    at: (u16, u16),
) -> (bool, String) {
    use ratatui::{backend::TestBackend, Terminal};
    ink(config);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut seats = Seats::default();
    let t = std::time::Instant::now();
    seats
        .hover
        .configure(true, std::time::Duration::from_millis(500));
    seats.hover.moved(Some(at), t);
    seats.hover.tick(t + std::time::Duration::from_millis(500));
    terminal
        .draw(|frame| draw(frame, editor, config, ime, &mut seats, None))
        .unwrap();
    (
        seats.hover.on_screen(),
        buffer_to_text(terminal.backend().buffer()),
    )
}

/// A vertical frame, the 縱 length and the page settled first and the
/// span drawn told after, as the loop does around a frame.
fn vertical_frame(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
    seats: &mut Seats,
) -> ratatui::buffer::Buffer {
    crate::theme::settle(config, None);
    editor.set_layout(WritingLayout::Vertical);
    editor.set_ruby(yumete_core::ruby::Dialects::NONE);
    let page = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[editor.live_pane()];
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(editor, config);
    editor.set_zong_length(vertical::zong_length_for(config, page.height, lines, look));
    editor.set_page(
        page.height as usize,
        vertical::Metrics::new(config, page.height, lines, look).capacity(page.width),
    );
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
        .unwrap();
    if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
        editor.set_page_span(a, b);
    }
    terminal.backend().buffer().clone()
}

/// A vertical page's bar read from its first cell, the right, to its
/// last: `#` the thumb, `.` the track, ` ` neither.
fn along_cells(buffer: &ratatui::buffer::Buffer, config: &Config, bar: Rect) -> String {
    let palette = ink(config);
    (0..bar.width as usize)
        .map(|n| match buffer[(vertical::along_x(bar, n), bar.y)].bg {
            bg if bg == palette.scrollbar() => '#',
            bg if bg == palette.scrollbar_track() => '.',
            _ => ' ',
        })
        .collect()
}

/// Paragraphs enough to fill several vertical pages.
fn long_vertical_text() -> String {
    (1..=60)
        .map(|n| format!("第{n}段寫在這裏，長短不一。\n"))
        .collect()
}

/// **A vertical page keeps its scrollbar along its foot**: the pane's
/// last row, the spare one below a full 縱, so no 縱 is shortened; the
/// thumb starts at the right, where the text begins, and stands at the
/// left once the page has reached the end; a document on one page has
/// the track alone; `:view-scrollbar off` gives the row back to nothing.
#[test]
fn a_vertical_page_keeps_its_scrollbar_along_its_foot() {
    let config = vertical_config();
    let (w, h) = (40u16, 14u16);
    let mut editor = editor_with(&long_vertical_text());
    editor.set_layout(WritingLayout::Vertical);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let (pane, bar) = (areas.panes[0], areas.bars[0]);
    assert_eq!(
        bar,
        Rect::new(pane.x, pane.y + pane.height - 1, pane.width, 1),
        "the foot row, inside the pane"
    );
    assert_eq!(areas.with_bar(0), pane, "nothing beside it");
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(&editor, &config);
    let rows = vertical::Metrics::new(&config, pane.height, lines, look).zong_len;
    assert_eq!(
        rows,
        pane.height as usize - 1,
        "the 縱 as long as before: the bar takes the spare row"
    );

    let mut seats = Seats::default();
    editor.on_key(Key::Esc);
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let at_start = along_cells(&buffer, &config, bar);
    assert!(
        at_start.starts_with('#') && at_start.ends_with('.'),
        "{at_start}\n{}",
        buffer_to_text(&buffer)
    );
    assert!(seats[0].held > 1, "the page says how many 縱 it held");
    editor.on_key(Key::Char('G'));
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let at_end = along_cells(&buffer, &config, bar);
    assert!(
        at_end.ends_with('#') && at_end.starts_with('.'),
        "{at_end}\n{}",
        buffer_to_text(&buffer)
    );

    let mut short = editor_with("短短一段。");
    let buffer = vertical_frame(&mut short, &config, w, h, &mut Seats::default());
    assert_eq!(
        along_cells(&buffer, &config, bar),
        ".".repeat(bar.width as usize),
        "fits: the track alone"
    );

    short.execute(":view-scrollbar off").unwrap();
    let areas = page_areas(&short, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(areas.bars[0].width, 0, "off: no bar");
}

/// **A search's hits mark a vertical page's bar**, placed as its thumb
/// is, and resting on a mark says what its cell holds.
#[test]
fn search_hits_mark_a_vertical_pages_bar_and_say_so() {
    let config = vertical_config();
    let (w, h) = (40u16, 14u16);
    let text: String = (1..=60)
        .map(|n| match n {
            45 => "這一段藏着燈塔兩個字。\n".to_string(),
            _ => format!("第{n}段寫在這裏，長短不一。\n"),
        })
        .collect();
    let mut editor = editor_with(&text);
    editor.on_key(Key::Esc);
    let mut seats = Seats::default();
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    search_for(&mut editor, "燈塔");
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    let marked: Vec<usize> = (0..bar.width as usize)
        .filter(|&n| buffer[(vertical::along_x(bar, n), bar.y)].symbol() == scrollbar::MARK)
        .collect();
    assert_eq!(
        marked.len(),
        1,
        "one hit, one mark\n{}",
        buffer_to_text(&buffer)
    );
    let n = marked[0];
    assert!(
        n > bar.width as usize / 2,
        "line 45 of 60, past the middle from the right: {n}"
    );
    let (shown, screen) = rested_on_with(
        &editor,
        &config,
        no_ime(),
        (w, h),
        (vertical::along_x(bar, n), bar.y),
    );
    assert!(shown, "a panel on the mark:\n{screen}");
    assert!(
        screen.contains(&yumete_core::say!("hover.scrollbar")),
        "{screen}"
    );
    let (shown, _) = rested_on_with(
        &editor,
        &config,
        no_ime(),
        (w, h),
        (vertical::along_x(bar, 0), bar.y),
    );
    assert!(!shown, "an unmarked cell says nothing");
}

/// **A press at the left end of a vertical page's bar turns the page to
/// the document's end**, the caret pushed onto the page, and dragging
/// the thumb back to the right turns it back to the start.
#[test]
fn a_vertical_pages_bar_turns_the_page() {
    let config = vertical_config();
    let (w, h) = (40u16, 14u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let mut editor = editor_with(&long_vertical_text());
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let bar = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0).bars[0];
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", bar.x, bar.y),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", bar.x, bar.y),
    );
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let len = editor.current_buffer().rope().len_chars();
    let (a, b) = seats[0].drawn_span.expect("a frame");
    assert!(
        a > 0 && b >= len,
        "the page shows the end: {a}..{b} of {len}\n{}",
        buffer_to_text(&buffer)
    );
    assert!(
        (a..=b).contains(&editor.cursor()),
        "the caret is on the page"
    );
    assert!(along_cells(&buffer, &config, bar).ends_with('#'));

    let right = bar.x + bar.width - 1;
    let (at, _) = held_bar(&mut editor, &config, size, &mut seats)
        .map(|held| held.thumb)
        .expect("a thumb");
    let x = vertical::along_x(bar, at);
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("down", x, bar.y),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("drag", right, bar.y),
    );
    left_button(
        &mut editor,
        &config,
        size,
        &mut seats,
        &mut pointer,
        button("up", right, bar.y),
    );
    vertical_frame(&mut editor, &config, w, h, &mut seats);
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    assert_eq!(
        seats[0].drawn_span.map(|(a, _)| a),
        Some(0),
        "back at the start\n{}",
        buffer_to_text(&buffer)
    );
    assert!(along_cells(&buffer, &config, bar).starts_with('#'));
}

/// **A vertical page opens its number band with a row for diagnostics**
/// when the gutter has a lane for them and the numbers are shown — the
/// row costs the 縱 a character — and the sign over a paragraph's first
/// 縱 has every diagnostic of the line in a hover panel.
#[test]
fn a_vertical_page_signs_its_diagnostics_above_the_numbers() {
    use yumete_core::problem::Severity;
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    let (mut editor, path) = editor_on_disk("vertical-signs.md", "第一段。\n第二段。\n第三段。\n");
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let look = vertical::Look::of(&editor, &config);
    let off = vertical::Metrics::new(&config, 12, 3, look);
    editor.mark_served(path.clone());
    assert!(editor.has_a_problem_lane());
    let look = vertical::Look::of(&editor, &config);
    let on = vertical::Metrics::new(&config, 12, 3, look);
    assert_eq!((off.problem_row, on.problem_row), (0, 1));
    assert_eq!(on.head_rows, off.head_rows + 1);
    assert_eq!(on.zong_len, off.zong_len - 1);

    editor.set_problems(path, "test".into(), vec![said(1, Severity::Error)]);
    let (w, h) = (30u16, 12u16);
    let mut seats = Seats::default();
    let buffer = vertical_frame(&mut editor, &config, w, h, &mut seats);
    let palette = ink(&config);
    // Right to left, two cells a 縱: the second paragraph's at 26.
    assert_eq!(
        buffer[(26, 0)].bg,
        palette.mark(),
        "the error's sign over the second 縱\n{}",
        buffer_to_text(&buffer)
    );
    assert_eq!(buffer[(27, 0)].bg, palette.mark());
    assert_ne!(
        buffer[(28, 0)].bg,
        palette.mark(),
        "the first paragraph has none"
    );
    assert_eq!(at(&buffer, 27, 1), "2", "the number under the sign");
    let (shown, screen) = rested_on_with(&editor, &config, no_ime(), (w, h), (27, 0));
    assert!(shown, "a panel on the sign:\n{screen}");
    assert!(screen.contains("說不通"), "{screen}");
    let (shown, _) = rested_on_with(&editor, &config, no_ime(), (w, h), (28, 0));
    assert!(!shown, "no sign, no panel");

    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let look = vertical::Look::of(&editor, &config);
    assert_eq!(
        vertical::Metrics::new(&config, 12, 3, look).problem_row,
        0,
        "gone with the numbers"
    );
}

#[test]
fn the_change_bar_goes_with_the_numbers() {
    // 它是行號那一條的一部分：`line_numbers = "none"` 連 gutter 都没有，
    // 那一格也就不在了——兩邊同一條規矩，竪排見下。
    let mut editor = editor_with("一\n二");
    with_diff(&mut editor, "@@ -1,0 +1,2 @@\n");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let buffer = render(&editor, &config, 20, 6);

    let ink = ink(&config);
    assert_eq!(gutter_width(2, LineNumbers::None, false), 0);
    assert_eq!(
        gutter_width(2, LineNumbers::None, true),
        0,
        "没有號碼帶就什麼都没有"
    );
    assert_ne!(
        buffer[(0, 0)].style().bg,
        Some(ink.vcs(crate::theme::Accent::Green)),
        "没有 gutter 就没有那一格，正文一欄都不讓"
    );
}

#[test]
fn the_change_bar_turns_ninety_degrees_into_a_row_of_its_own() {
    // 竪排：號碼帶底下自己多一列，貼着縱頭。**不是塗在號碼底下**——竪排的
    // 號碼坐在正文自己那兩格上，底下一上色，灰數字就壓在一塊 3:1 的綠上。
    let mut editor = editor_with("春江\n潮水");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    with_diff(&mut editor, "@@ -1,0 +2,1 @@\n");
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    let ink = ink(&config);
    let numbers = vertical::number_rows(LineNumbers::Absolute, 2);
    // 號碼一列，改動條一列。
    let lane = numbers;
    let green = Some(ink.vcs(crate::theme::Accent::Green));
    // 縱從右往左排：第 1 段在最右，第 2 段挨着它。
    assert_eq!(buffer[(26, lane)].style().bg, green, "第 2 段的左格");
    assert_eq!(buffer[(27, lane)].style().bg, green, "第 2 段的右格");
    assert_ne!(buffer[(28, lane)].style().bg, green, "第 1 段没動過");
    // 號碼還在它自己那一列上，一個都没被壓住。
    assert_eq!(at(&buffer, 27, numbers - 1), "2");
    assert_eq!(at(&buffer, 29, numbers - 1), "1");
    // …正文從改動條那一列的下面開始。
    assert_eq!(at(&buffer, 26, lane + 1), "潮");
}

#[test]
fn a_deletion_in_the_vertical_page_is_the_right_half_of_the_slot() {
    // 竪排從右往左讀，上一段在它**右邊**，那道縫就在那一側：兩格裏只上右
    // 邊那一格，半格的寬度本身説了「這不是一整段，是一道邊」。
    let mut editor = editor_with("春江\n潮水");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    with_diff(&mut editor, "@@ -2,1 +1,0 @@\n");
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    let ink = ink(&config);
    let lane = vertical::number_rows(LineNumbers::Absolute, 2);
    assert_eq!(buffer[(27, lane)].style().bg, Some(ink.mark()), "右半格");
    assert_ne!(
        buffer[(26, lane)].style().bg,
        Some(ink.mark()),
        "左半格不上"
    );
}

#[test]
fn the_vertical_change_bar_costs_its_row_only_when_it_is_on() {
    let mut editor = editor_with("春江\n潮水");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let look = vertical::Look::of(&editor, &config);
    let off = vertical::Metrics::new(&config, 12, 2, look);
    editor.set_diff_gutter(true);
    let look = vertical::Look::of(&editor, &config);
    let on = vertical::Metrics::new(&config, 12, 2, look);

    assert_eq!(off.diff_row, 0);
    assert_eq!(on.diff_row, 1);
    assert_eq!(on.head_rows, off.head_rows + 1);
    assert_eq!(on.zong_len, off.zong_len - 1, "一列的代價是縱短一個字");

    // 行號關掉，那一列也跟着没有——它是行號那一條的一部分。
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let look = vertical::Look::of(&editor, &config);
    assert_eq!(vertical::Metrics::new(&config, 12, 2, look).diff_row, 0);
}

/// **一隻秒錶，不是一條測試**（#55）——它對時間一句斷言都不下，只把錶上的
/// 數印出來。
///
/// ```text
/// cargo test -p yumete-tui --release the_cost_of_the_change_bar \
///     -- --ignored --nocapture
/// ```
///
/// 兩件事分開量，因為它們答的是兩個問題：**一趟 `git`** 是開檔與存檔各付
/// 一次的（這一條的全部代價都在這裏），**一幀**是每一次擊鍵都付的（這一條
/// 在那裏必須是零）。
#[test]
#[ignore]
fn the_cost_of_the_change_bar() {
    use std::time::Instant;
    let config = Config::default();
    let (w, h) = (120u16, 50u16);
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../local/development.md");

    let mut editor = Editor::new();
    editor.set_diff_gutter(true);
    editor.open_file(file).expect("the roadmap");
    let lines = editor.current_buffer().line_count();

    let mut spent = Vec::new();
    for _ in 0..20 {
        let began = Instant::now();
        editor.refresh_vcs(true);
        spent.push(began.elapsed().as_micros());
    }
    spent.sort_unstable();
    println!(
        "一趟 git（{lines} 行）  中位 {:.1} ms   最快 {:.1}  最慢 {:.1}",
        spent[spent.len() / 2] as f64 / 1000.0,
        spent[0] as f64 / 1000.0,
        spent[spent.len() - 1] as f64 / 1000.0,
    );

    let ime = no_ime();
    let frame = |editor: &Editor| -> f64 {
        let _ = render_with(editor, &config, ime, w, h);
        let began = Instant::now();
        for _ in 0..50 {
            let _ = render_with(editor, &config, ime, w, h);
        }
        began.elapsed().as_micros() as f64 / 50.0 / 1000.0
    };
    let on = frame(&editor);
    editor.set_diff_gutter(false);
    let off = frame(&editor);
    println!("一幀：開 {on:.2} ms，關 {off:.2} ms，差 {:.2} ms", on - off);
}

#[test]
fn the_number_band_is_a_gutter_of_its_own_colour() {
    // …when it is asked for. Off by default, and off in both layouts
    // alike.
    // Set vertically the numbers sit above the 縱, in the text's own
    // columns. Position separates nothing, so the band has to be told apart
    // by colour or it reads as digits somebody typed.
    let mut editor = editor_with("春江\n潮水");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    editor.set_number_fill(true);
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    let band = Some(ink(&config).at(yumete_config::rung::HEAD));
    let head = vertical::number_rows(LineNumbers::Absolute, 3);
    assert!(head > 0);
    for x in 0..30 {
        assert_eq!(buffer[(x, head - 1)].style().bg, band, "gutter at {x}");
    }
    // …and the text below it is not on the band.
    assert_ne!(buffer[(28, head)].style().bg, band);
}

/// The rows of a horizontal page as text, the gutter included.
fn page_rows(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| row_text(buffer, y).trim_end().to_string())
        .collect()
}

/// **`[editor] show_line_breaks`**: the table's `␊` after every line that
/// ends in a line break, in the gutter's ink, and nowhere while it is off.
#[test]
fn a_line_break_is_marked_with_the_tables_glyph_when_asked() {
    let mut config = Config::default();
    config.editor.show_segmentation = false;
    let text = "first\nsecond\n\nlast";
    let mark = yumete_cjk::LINE_FEED_PICTURE;

    let mut editor = editor_with(text);
    crate::settings::view_back_to_config(&mut editor, &config);
    assert!(!editor.line_breaks(), "off out of the box");
    let off = render_wrapped(&mut editor, &config, 30, 8);
    assert!(
        page_rows(&off).iter().all(|row| !row.contains(mark)),
        "{:#?}",
        page_rows(&off)
    );

    config.editor.show_line_breaks = true;
    crate::settings::view_back_to_config(&mut editor, &config);
    assert!(editor.line_breaks(), "the config turns it on");
    let on = render_wrapped(&mut editor, &config, 30, 8);
    let rows = page_rows(&on);
    let ends = |row: &str| row.ends_with(mark);
    assert!(ends(&rows[0]) && rows[0].contains("first"), "{rows:#?}");
    assert!(ends(&rows[1]) && rows[1].contains("second"), "{rows:#?}");
    assert!(ends(&rows[2]), "a blank line has its break too: {rows:#?}");
    // **No mark after a last line with no line break.**
    assert!(
        rows[3].contains("last") && !rows[3].contains(mark),
        "{rows:#?}"
    );
    // The rows are the same rows, mark aside.
    let stripped: Vec<String> = rows
        .iter()
        .map(|r| r.replace(mark, "").trim_end().to_string())
        .collect();
    assert_eq!(stripped, page_rows(&off));

    // Quiet: the gutter's ink, the way a line number is drawn.
    let y = 0;
    let x = (0..30)
        .find(|&x| on[(x, y)].symbol() == mark.to_string())
        .expect("the mark");
    assert_eq!(on[(x, y)].style().fg, Some(ink(&config).furniture()));

    // `:view-line-breaks` flips it, and the `:` line reads the switch.
    editor.execute(":view-line-breaks").unwrap();
    assert!(!editor.line_breaks());
    assert_eq!(editor.switch_state(":view-line-breaks"), Some(false));
    editor.execute(":view-line-breaks on").unwrap();
    assert!(editor.line_breaks());
}

/// **The mark never moves the writing.** A row that wraps keeps the
/// break where it falls without the mark, and a row that fills the width puts its mark in
/// the scrollbar's column past it, rather than covering its last
/// character or pushing it onto a row of its own; with no such column
/// (`:view-scrollbar off`) it goes without.
#[test]
fn the_line_break_mark_does_not_change_the_wrap() {
    let mut config = Config::default();
    config.editor.show_segmentation = false;
    let w = 24u16;
    for bar in [true, false] {
        let gutter = gutter_in(w as usize, 3, config.editor.line_numbers, false);
        let room = w as usize - usize::from(bar) - gutter;
        let full = format!("{}y", "x".repeat(room - 1));
        let wide = format!("{}漢", "x".repeat(room - 2));
        let long = "word ".repeat(10);
        let text = format!("{full}\n{wide}\n{long}\nend");
        let mark = yumete_cjk::LINE_FEED_PICTURE;

        let mut editor = editor_with(&text);
        editor.set_scrollbar(bar);
        let off = page_rows(&render_wrapped(&mut editor, &config, w, 12));
        editor.set_line_breaks(true);
        let buffer = render_wrapped(&mut editor, &config, w, 12);
        let on = page_rows(&buffer);

        assert_eq!(on.len(), off.len(), "no row added: {on:#?}");
        let stripped: Vec<String> = on
            .iter()
            .map(|r| r.replace(mark, "").trim_end().to_string())
            .collect();
        assert_eq!(stripped, off, "every row breaks where it did");
        assert!(
            stripped[0].ends_with(&full),
            "a full row keeps its last character: {on:#?}"
        );
        assert!(
            stripped[1].ends_with(&wide),
            "a wide last character too: {on:#?}"
        );
        match bar {
            true => {
                // In the scrollbar's column, the window's last.
                for y in [0, 1] {
                    assert_eq!(
                        buffer[(w - 1, y)].symbol(),
                        mark.to_string(),
                        "row {y} marks past the page: {on:#?}"
                    );
                }
                assert_eq!(
                    buffer[(w - 1, 0)].style().fg,
                    Some(ink(&config).furniture()),
                    "in the quiet ink"
                );
            }
            false => {
                assert!(
                    !on[0].contains(mark) && !on[1].contains(mark),
                    "no room for the mark: {on:#?}"
                );
            }
        }
        // The long line's own last row carries it, and only that one.
        let marked = on[2..].iter().filter(|row| row.contains(mark)).count();
        assert_eq!(marked, 1, "{on:#?}");
    }
}

/// A vertical page puts the mark in the slot under a 縱's last character —
/// the slot it keeps spare for the caret — and only where the line breaks.
#[test]
fn a_line_break_is_marked_under_the_zong_that_ends_it() {
    let config = vertical_config();
    let mut editor = editor_with("春江\n潮水連海");
    let off = render_vertical(&mut editor, &config, 30, 12);
    editor.set_line_breaks(true);
    let on = render_vertical(&mut editor, &config, 30, 12);
    let mark = yumete_cjk::LINE_FEED_PICTURE.to_string();
    let cells = |buffer: &ratatui::buffer::Buffer| -> Vec<(u16, u16)> {
        let area = buffer.area;
        (0..area.height)
            .flat_map(|y| (0..area.width).map(move |x| (x, y)))
            .filter(|&at| buffer[at].symbol() == mark)
            .collect()
    };
    assert!(cells(&off).is_empty());
    let marks = cells(&on);
    assert_eq!(
        marks.len(),
        1,
        "the first line breaks, the last does not: {marks:?}"
    );
    let (x, y) = marks[0];
    // Under 「江」, in the same 縱 (hung right, so one of its two cells).
    let above = |at: u16| on[(at, y - 1)].symbol().to_string();
    assert!(above(x) == "江" || above(x - 1) == "江", "{}", above(x));
}

#[test]
fn paragraph_numbers_label_only_the_zong_that_starts_a_paragraph() {
    let mut editor = editor_with("甲乙丙\n丁戊己");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    // A one-cell gap, which the factory page does not have (`:view-margin`).
    config.editor.zong_gap = 1;
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    // One header row for a two-paragraph buffer, the number right-aligned
    // in its 縱 and the text starting on the row below.
    // Half-width throughout, right-aligned, so a two-digit number lines up
    // with a one-digit one rather than mixing the two widths.
    assert_eq!(at(&buffer, 19, 0), "1");
    assert_eq!(at(&buffer, 18, 1), "甲");
    assert_eq!(at(&buffer, 16, 0), "2");
    assert_eq!(at(&buffer, 15, 1), "丁");
}

/// **Insert leaves the character alone.** The rule is drawn on the boundary
/// above it; the character itself keeps the page's own ink and no block.
#[test]
fn the_insert_caret_does_not_repaint_the_character() {
    let mut editor = editor_with("甲乙丙");
    editor.set_layout(WritingLayout::Vertical);
    editor.on_key(Key::Char('j')); // onto 乙, so the rule has a slot above
    editor.on_key(Key::Char('i'));
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    let style = buffer[(18, 1)].style();
    assert!(
        !style.add_modifier.contains(Modifier::REVERSED),
        "no block in Insert"
    );
    assert!(
        !style.add_modifier.contains(Modifier::UNDERLINED),
        "the rule is not on it"
    );
    assert_eq!(
        style.fg,
        ink(&config).page().fg,
        "the character keeps the page's own ink"
    );
}

/// Typing inserts *before* the character the cursor is on, so the boundary
/// the text arrives at is that character's **top** edge — drawn here as an
/// underline on the slot above it.
///
/// Warning: **The rule and the terminal's cursor are two different things.**
/// The terminal's underscore cursor put on the slot above, so that the line
/// it draws at the bottom of its cell lands on the boundary, would leave
/// the cursor *cell* on the wrong character, and a macOS input method
/// draws its inline preedit there — over the character above the one
/// being typed in front of. So the rule is painted into the page and the
/// cursor stays where the text will appear, hidden
/// (`backend::keep_the_cursor_hidden`).
#[test]
fn the_insert_caret_marks_the_boundary_text_arrives_at() {
    let mut editor = editor_with("甲乙丙");
    editor.set_layout(WritingLayout::Vertical);
    editor.on_key(Key::Char('j')); // onto 乙
    editor.on_key(Key::Char('i')); // insert before it
    let config = vertical_config();
    let (buffer, caret) = render_vertical_caret(&mut editor, &config, 20, 12);

    // 乙 is row 1, and the rule is the underline on 甲's slot above it.
    assert_eq!(at(&buffer, 18, 1), "乙");
    let underlined = |y: u16| {
        (0..20u16).any(|x| {
            buffer[(x, y)]
                .style()
                .add_modifier
                .contains(Modifier::UNDERLINED)
        })
    };
    assert!(underlined(0), "the rule is on the boundary above 乙");
    assert!(
        !underlined(1),
        "and not under 乙, which would read as 「after it」"
    );
    // The anchor is on 乙 — where what you type will appear.
    assert_eq!(
        caret.map(|p| p.y),
        Some(1),
        "on the character, not above it"
    );
    assert_eq!(caret.map(|p| p.x), Some(18));
}

/// The terminal sizes its cursor to the grapheme under it, so a blank slot
/// would give a caret half the width of the 縱.
#[test]
fn a_blank_caret_slot_is_filled_so_the_rule_spans_it() {
    let mut editor = Editor::new();
    editor.set_layout(WritingLayout::Vertical);
    editor.on_key(Key::Char('i')); // Insert on an empty buffer
    let config = vertical_config();
    let (buffer, caret) = render_vertical_caret(&mut editor, &config, 20, 12);

    let at_caret = caret.expect("a caret in Insert mode");
    assert_eq!(
        at(&buffer, at_caret.x, at_caret.y),
        "\u{3000}",
        "an ideographic space fills the slot so the rule spans it"
    );
}

#[test]
fn the_cursor_is_drawn_as_a_block_over_its_slot() {
    // A half-width character, so both cells of the slot are real cells in
    // the rendered buffer — behind a full-width glyph the second column is
    // the first one's continuation and never drawn separately.
    let mut editor = editor_with("甲a丙");
    editor.set_layout(WritingLayout::Vertical);
    // Warning: **走字用方向鍵**：`Down` 在竪排下永遠是下一個
    // 字，而哪個字母走字歸 `vertical_keys` 管。這幾條驗的是畫面，不是鍵。
    editor.on_key(Key::Down); // down the 縱, onto the `a`
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 20, 12);

    let reversed = |x: u16, y: u16| blocked(&buffer, x, y, ink(&config));
    // Half-width characters hang against the slot's right edge.
    assert_eq!(at(&buffer, 19, 1), "a");
    assert!(reversed(18, 1), "cursor cell not highlighted");
    assert!(reversed(19, 1), "cursor must cover both cells of the slot");
    assert!(!reversed(18, 0), "the character above must stay plain");
    assert!(!reversed(18, 2), "the character below must stay plain");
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

/// A pane too small to hold even one 縱 must not panic — ratatui hands out
/// tiny areas while a window is being resized.
#[test]
fn a_tiny_pane_renders_without_panicking() {
    let mut editor = editor_with("甲乙丙\n丁戊");
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');
    let config = vertical_config();
    for (w, h) in [(1, 1), (2, 2), (3, 1), (1, 8), (4, 3), (2, 40)] {
        let _ = render_vertical(&mut editor, &config, w, h);
    }
    // …including with the candidate panel open.
    editor.on_key(Key::Char('i'));
    for (w, h) in [(1, 1), (2, 2), (6, 4), (12, 6)] {
        let _ = render_vertical_with(&mut editor, &config, &ime, w, h);
    }
}

/// Where `symbol` is drawn, first row first.
fn cell_of(buffer: &ratatui::buffer::Buffer, symbol: &str) -> (u16, u16) {
    (0..buffer.area.height)
        .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
        .find(|&(x, y)| buffer[(x, y)].symbol() == symbol)
        .unwrap_or_else(|| panic!("{symbol:?} is not on the screen"))
}

/// An empty symbol is a wide glyph's *continuation* to the renderer, so it
/// emits nothing and slides the rest of the row a column left — which is how
/// the panel came to paint its ground over its own border.
#[test]
fn no_cell_is_ever_left_with_an_empty_symbol() {
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char('a'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');
    let config = Config::default();
    for (w, h) in [(40, 16), (24, 12), (60, 24)] {
        let buffer = render_vertical_with(&mut editor, &config, &ime, w, h);
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                let cell = &buffer[(x, y)];
                // Ratatui itself leaves continuation cells empty; what must
                // not happen is an empty cell carrying a *style*, which is
                // what a slot written with no text produced.
                assert!(
                    !cell.symbol().is_empty() || cell.style().bg.is_none(),
                    "styled empty cell at {x},{y}"
                );
            }
        }
    }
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

/// The whole page as the reader sees it, wide glyphs counted once.
fn page_text(buffer: &ratatui::buffer::Buffer) -> String {
    (0..buffer.area.height)
        .map(|y| row_text(buffer, y))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Concatenate all cell symbols of a rendered buffer (for content checks).
fn buffer_text(buffer: &ratatui::buffer::Buffer) -> String {
    let mut s = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            s.push_str(buffer[(x, y)].symbol());
        }
    }
    s
}

/// A control character in the file is a control character on the page
/// (#398).
///
/// A NUL handed straight to the terminal draws nothing, so the cell it was
/// charged for came up blank and the file looked like a file with nothing
/// there — the one failure a reader cannot report, because there is
/// nothing to point at. It gets its Control Picture instead, on both
/// pages, and the byte is untouched.
#[test]
fn a_control_character_is_drawn_as_its_picture() {
    let path = std::env::temp_dir().join(format!("yumete-nul-{}.txt", std::process::id()));
    std::fs::write(&path, "a\u{0}b\u{1}\u{7f}\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&path).unwrap();

    let page = page_text(&render_with(&editor, &Config::default(), no_ime(), 30, 8));
    assert!(page.contains("a␀b␁␡"), "{page:?}");

    // …and on the 縱書 page, where the same character had the same nothing.
    let config = vertical_config();
    let down = buffer_text(&render_vertical_with(
        &mut editor,
        &config,
        no_ime(),
        30,
        12,
    ));
    assert!(down.contains('␀'), "{down:?}");

    // The buffer is unchanged: this is a face, not an edit.
    assert_eq!(editor.current_buffer().text(), "a\u{0}b\u{1}\u{7f}\n");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn the_measure_is_tinted_and_never_ruled() {
    let mut editor = editor_with(&"字".repeat(30));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    config.editor.tint_past = 20;
    let tint = Some(ink(&config).at(yumete_config::rung::BAND));
    // The measure is twenty columns of *writing*; with the gutter off it is
    // also cell twenty, which is what makes the coordinates below readable.
    assert_eq!(config.editor.line_numbers, LineNumbers::None);

    // Soft wrap on: the text past the measure is tinted — which is what
    // somebody breaking long sentences by hand is looking for — and there
    // is no line, because the edge of the tint already is one.
    let buffer = render_wrapped(&mut editor, &config, 40, 8);
    assert_ne!(buffer[(18, 0)].style().bg, tint, "before the measure");
    assert_eq!(buffer[(20, 0)].style().bg, tint, "past it");
    assert_ne!(at(&buffer, 20, 0), "│", "no line while it wraps");

    // Wrap off: still the tint, and still no line — in the cells the text
    // does not fill as well as in those it does.
    editor.set_soft_wrap(false);
    let buffer = render_wrapped(&mut editor, &config, 40, 8);
    assert!(
        (0..8).all(|y| at(&buffer, 20, y) != "│"),
        "no line with wrap off either"
    );
    assert_eq!(
        buffer[(20, 4)].style().bg,
        tint,
        "the blank past it is tinted"
    );
    assert_ne!(
        buffer[(18, 4)].style().bg,
        tint,
        "the blank before it is not"
    );

    // The measure is counted in writing, not in cells: turning the gutter
    // on moves the tint over rather than eating twenty columns of text.
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let buffer = render_wrapped(&mut editor, &config, 40, 8);
    let gutter = gutter_width(
        editor.current_buffer().line_count(),
        LineNumbers::Absolute,
        false,
    );
    assert_eq!(buffer[(20 + gutter as u16, 4)].style().bg, tint);
    assert_ne!(buffer[(18 + gutter as u16, 4)].style().bg, tint);
}

/// **Every `j` and every `k`, checked against the frame it drew.**
///
/// A handful of steps is not enough: at row 40 the grid could still draw
/// record 7's text in the first cell, and `k` could walk 7 → 1 → 6 → 5 → ….
/// Neither is visible in a frame or two — they need the whole walk.
///
/// So this one presses every key of the walk and reads the page back after
/// each press, holding three invariants: the gutter's numbers are
/// consecutive from the top of the page down, every drawn record is the
/// record its number says, and one press moves exactly one row.
#[test]
fn every_step_of_a_grid_walk_draws_the_row_it_says() {
    let dir = std::env::temp_dir().join(format!("yumete-walk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Forty records, one of them written over two lines, with the break at
    // row 7 — the shape that goes wrong at row 40.
    let mut text = String::from("c1,c2,c3\n");
    for i in 1..=40 {
        match i {
            7 => text.push_str("r7a,\"line one\nline two\",r7c\n"),
            _ => text.push_str(&format!("r{i}a,r{i}b,r{i}c\n")),
        }
    }
    let csv = dir.join("walk.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    assert!(editor.enter_table(), "{}", editor.status());
    let config = Config::default();
    crate::theme::settle(&config, None);
    let mut terminal = Terminal::new(TestBackend::new(60, 10)).unwrap();
    let mut seats = Seats::default();
    let ime = no_ime();

    // What the page says: (row number, the first field drawn in it).
    let read = |terminal: &mut Terminal<TestBackend>,
                editor: &Editor,
                seats: &mut Seats|
     -> Vec<(usize, String)> {
        terminal
            .draw(|frame| draw(frame, editor, &config, ime, seats, None))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..buffer.area.height)
            .filter_map(|y| {
                let row = row_text(&buffer, y);
                // **A seam is `┆` or the cell mark standing in its place.**
                // The two 金 edges — thick golden left and right borders,
                // not dashed — replace whatever glyph the seam held (#407),
                // and the left one of the first column stands in
                // the gutter — so a reader that knows only `┆` loses
                // exactly the row the caret is on, every time.
                // Box drawing **and** the block elements: the grid's own
                // rule is `┆`, the active cell's is `│`, and
                // the hair that marks a cell from inside is an eighth
                // block. All three stand in a seam.
                let seam = |c: char| ('\u{2500}'..='\u{259f}').contains(&c);
                // A data row has seams in it. The column-number band above
                // the header has none, and must not be read as a row.
                if !row.contains(seam) {
                    return None;
                }
                let row = row.trim_start();
                let digits: String = row.chars().take_while(|c| c.is_ascii_digit()).collect();
                let n: usize = digits.parse().ok()?;
                let first = row[digits.len()..]
                    .trim_start_matches(|c: char| c == ' ' || seam(c))
                    .split(seam)
                    .next()?
                    .trim()
                    .to_string();
                Some((n, first))
            })
            .collect()
    };
    // Record *n*'s first field, which is what row *n* must draw.
    let expect = |n: usize| format!("r{n}a");

    let walk = |terminal: &mut Terminal<TestBackend>,
                editor: &mut Editor,
                seats: &mut Seats,
                key: char,
                steps: usize,
                way: &str| {
        let mut was = editor.table_row_number();
        for step in 0..steps {
            editor.on_key(Key::Char(key));
            let now = editor.table_row_number();
            // **One press, one row** — a broken `k` goes
            // 7 → 1 → 6.
            let moved = now.abs_diff(was);
            assert!(
                moved <= 1,
                "{way} step {step}: row {was} → {now}, which is {moved} rows for one press"
            );
            let page = read(terminal, editor, seats);
            for &(n, ref first) in &page {
                assert_eq!(
                    *first,
                    expect(n),
                    "{way} step {step}: row {n} drew {first:?}\\n{page:?}"
                );
            }
            // The numbers down the page are consecutive.
            for pair in page.windows(2) {
                assert_eq!(
                    pair[1].0,
                    pair[0].0 + 1,
                    "{way} step {step}: {} then {}\\n{page:?}",
                    pair[0].0,
                    pair[1].0
                );
            }
            was = now;
        }
    };

    for c in "gg".chars() {
        editor.on_key(Key::Char(c));
    }
    assert_eq!(editor.table_row_number(), 1);
    walk(&mut terminal, &mut editor, &mut seats, 'j', 45, "down");
    assert_eq!(editor.table_row_number(), 40, "`j` reached the last record");
    walk(&mut terminal, &mut editor, &mut seats, 'k', 45, "up");
    assert_eq!(editor.table_row_number(), 1, "`k` came back to the first");
}

/// **The page starts at a record, never inside one.**
///
/// A multi-line record on the **first** line never tests this:
/// `viewport.top` is 0 there and the scroll is never taken at all. Put one
/// at record 7 and press `j` until it reaches the top of the window —
/// `viewport.top` must not land on its continuation line, or every row
/// from there is read from the middle of a record, and `line two of
/// seven"` is drawn as **column 1**.
///
/// This test is in this crate because the viewport is: the core-side tests
/// for the same fix pass with the viewport's normalisation taken out.
#[test]
fn the_grid_never_starts_a_page_inside_a_record() {
    let dir = std::env::temp_dir().join(format!("yumete-grid-scroll-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("c1,c2,c3,c4,c5,c6\n");
    for i in 1..=10 {
        match i {
            7 => text.push_str("r7a,r7b,r7c,r7d,\"line one\nline two\",r7f\n"),
            _ => text.push_str(&format!("r{i}a,r{i}b,r{i}c,r{i}d,r{i}e,r{i}f\n")),
        }
    }
    let csv = dir.join("seven.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    assert!(editor.enter_table(), "{}", editor.status());
    let config = Config::default();

    // **One `Seats` across every frame, as the event loop has.** The
    // viewport is what carries the scroll, and a fresh one per frame starts
    // at the top — which is why a test built on `render` could not reach
    // this state and passed with the fix taken out.
    crate::theme::settle(&config, None);
    let mut terminal = Terminal::new(TestBackend::new(72, 8)).unwrap();
    let mut seats = Seats::default();
    let ime = no_ime();
    let frame_now = |terminal: &mut Terminal<TestBackend>, editor: &Editor, seats: &mut Seats| {
        terminal
            .draw(|frame| draw(frame, editor, &config, ime, seats, None))
            .unwrap();
        terminal.backend().buffer().clone()
    };

    // Walk down past the multi-line record in a window too short to hold
    // the whole table, so the page has to scroll over it.
    for nth in 0..12 {
        let buffer = frame_now(&mut terminal, &editor, &mut seats);
        // The caret's row has the two 金 edges where its seams were
        // (#407), so the grid's own spelling is put back before it is
        // read — otherwise every check below quietly skips that one row.
        let rows: Vec<String> = (0..buffer.area.height)
            .map(|y| {
                row_text(&buffer, y).replace(
                    ['\u{2502}', '\u{2590}', '\u{258c}', '\u{2595}', '\u{258f}'],
                    "┆",
                )
            })
            .collect();
        // Record 7 appears on the page once. Read from the middle of
        // itself it would be drawn a second time, as a row of its own.
        //
        // `r7a┆` is the grid's own spelling — the detail panel down the
        // right prints the same field with spaces around it, and counting
        // that would test the assertion rather than the code.
        let sevens = rows.iter().filter(|r| r.contains("r7a┆")).count();
        assert!(
            sevens <= 1,
            "step {nth}: record 7 drawn twice:\n{}",
            rows.join("\n")
        );
        for row in &rows {
            // A row read from the middle of a record puts the cell's second
            // written line where the record's first field belongs — so it
            // shows up with no `r_a` beside it and no `line one` above it.
            let continues = row.contains("line two") && !row.contains("line one");
            let in_place = row.trim_start().starts_with('┆') || row.trim_start().starts_with('r');
            assert!(
                !continues || in_place,
                "step {nth}: a page began inside a record:\n{}",
                rows.join("\n")
            );
        }
        editor.on_key(Key::Char('j'));
    }
}

/// **A combining mark with no base fills the cell it was charged for.**
///
/// The editor counts such a cluster one cell (`grapheme_width` `.max(1)`,
/// so a stranded 濁點 draws and `が` does not come out `か`), and
/// `ratatui` draws it in none — so without filling, the row comes out a
/// cell short and `abc` sits where a row with no mark in it would put it.
#[test]
fn a_mark_with_no_base_takes_the_cell_the_editor_charged_it() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    let mut editor = editor_with("\u{0301}abc\ne\u{0301}f\n");
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);

    let buffer = render_wrapped(&mut editor, &config, 20, 6);
    assert_eq!(row_text(&buffer, 0).trim_end(), "\u{25cc}abc");
    // A mark that has a base is drawn with it and gets no circle.
    assert_eq!(row_text(&buffer, 1).trim_end(), "e\u{0301}f");
}

/// **A one-cell text column draws no 漢字 at all.**
///
/// At a frame width of 4 a 3-cell gutter would leave 1; a two-cell
/// glyph does not go into one cell, so 春夏秋冬 would come out as blank
/// rows while Latin beside it stays readable. Helix 25.07.1 drops its
/// gutter below 8 columns and draws 春夏 at 4 (measured in a pty); the
/// gutter goes here too, whenever keeping it would leave the writing fewer
/// than two cells.
#[test]
fn a_frame_too_narrow_for_the_gutter_gives_the_writing_the_whole_width() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::Absolute;
    let mut editor = editor_with("春夏秋冬\nabcd\n");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);

    let buffer = render_wrapped(&mut editor, &config, 4, 6);
    assert_eq!(
        row_text(&buffer, 0),
        "春夏",
        "the gutter went, the 漢字 stayed"
    );
    assert_eq!(row_text(&buffer, 1), "秋冬");

    // One more cell and the gutter fits beside two cells of writing.
    let buffer = render_wrapped(&mut editor, &config, 5, 6);
    assert_eq!(row_text(&buffer, 0), "1  春");
    assert_eq!(row_text(&buffer, 1), "   夏");
}

/// `:view-wrap 50` then `:view-wrap off` must not leave a rule down the
/// middle of the page with the writing running straight through it.
///
/// The measure is kept on purpose — `:view-wrap` on its own has to be able to
/// put it back — but a measure nothing is folded at is not a margin, and
/// the furniture that says 「the paper ends here」 is not drawn.
#[test]
fn a_measure_wrapping_stopped_at_rules_nothing() {
    let mut editor = editor_with(&"字".repeat(30));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    // Nothing configured: every mark on this page comes from `:view-wrap-width 20`.
    assert_eq!(config.editor.tint_past, 0);
    let tint = Some(ink(&config).at(yumete_config::rung::BAND));

    // Centred, as out of the box: ten cells of margin either side of
    // the twenty, both in the tint — in the forty the window keeps once
    // its scrollbar has the last column.
    editor.execute("view-wrap-width 20").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 41, 8);
    assert_eq!(buffer[(30, 0)].style().bg, tint, "the measure is in force");
    assert_eq!(
        buffer[(5, 0)].style().bg,
        tint,
        "on the left of the centred page too"
    );
    assert_eq!(
        at(&buffer, 10, 0),
        "字",
        "which starts after the left margin"
    );

    // `:view-wrap` (off): the rows are not folded at twenty, so nothing on
    // the page may claim they are — no margin, and the page against the
    // left edge again.
    editor.execute("view-wrap").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 41, 8);
    assert_ne!(buffer[(20, 0)].style().bg, tint, "no margin past it");
    assert_ne!(buffer[(5, 0)].style().bg, tint, "nor before it");
    assert_eq!(at(&buffer, 0, 0), "字", "nothing to centre");
    assert!(
        (0..8).all(|y| at(&buffer, 20, y) != "│"),
        "and no rule at it"
    );

    // …and `:view-wrap` alone puts the measure — and its margin — back.
    editor.execute("view-wrap").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 41, 8);
    assert_eq!(buffer[(30, 0)].style().bg, tint, "the number was kept");
}

/// **窗口越窄，邊欄不許越寬。**
///
/// Warning: 這是**拖窗口的時候**纔看得見的東西，一張靜態截圖測不出來：
/// 「1/3 不夠下限就給 1/2」會讓 72 欄給 24、**71 欄給 35**——把終端拖窄一欄，
/// 邊欄猛地寬了十一欄、正文跟着塌一截。
///
/// 所以是一個夾子（`clamp(1/3, 下限, 1/2)`），三段行為都從它出來：72 以上按
/// 1/3，72→48 穩在下限，48 以下跟着 1/2 降——而 48 欄時 1/2 恰好等於下限，所以
/// 接得上。
#[test]
fn a_narrower_window_never_gives_the_sidebar_more() {
    let mut editor = editor_with("那年冬天");
    let config = Config::default();
    // Warning: **拿文件樹，不拿 `:toc`。** 一個沒有標題的草稿上 `:toc` 根本不開面板
    // （它會說「沒找到標題」），於是這條測試量到零個檔位——而那不是「單調」，
    // 是「什麽都沒量」。下面那句 `said.len() > 100` 就是為這件事留的。
    let dir = std::env::temp_dir().join(format!("yumete-mono-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("一.md"), "# 一\n").unwrap();
    editor.open_sidebar_at(&dir);
    // Warning: **從窄往寬走。** 反過來（`.rev()`，從寬往窄）配上「不許變大」的斷言
    // 就是把方向寫反了——那樣先量到的是**寬窗口**，而寬窗口的邊欄本來就該更
    // 大，報出來的 `窄了反而寬了` 恰恰證明公式是對的。
    let mut before = 0u16;
    let mut said = Vec::new();
    for width in 20..=140u16 {
        let buffer = render_with(&editor, &config, no_ime(), width, 10);
        let Some(rule) = (0..width).find(|&x| is_rule(&buffer, x, 1)) else {
            continue;
        };
        said.push((width, rule + 1));
        assert!(
            rule + 1 >= before,
            "{width} 欄的邊欄是 {}，而更**窄**的窗口給到 {before}——窄了反而寬了。\n\
             逐檔：{said:?}",
            rule + 1
        );
        before = rule + 1;
    }
    assert!(said.len() > 100, "量到的檔位太少：{}", said.len());
    std::fs::remove_dir_all(&dir).ok();
}

/// **`w` 走五檔：1/10 → 2/10 → 3/10 → 4/10 → 5/10**。
///
/// Warning: **寬度只看檔位，不是「攤開到剛好讀得下最長那一條」**：最長那一行通常比
/// 下限短，clamp 就落回下限，`w` 十次有九次沒反應。面板自身不能改變側欄的寬度，
/// 它只是借用了側欄這個容器。
#[test]
fn w_walks_the_five_widths_and_wraps() {
    let mut editor = editor_with("那年冬天");
    let config = Config::default();
    let dir = std::env::temp_dir().join(format!("yumete-wide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("洞庭湖之舊硯臺.md"), "# 一\n").unwrap();
    editor.open_sidebar_at(&dir);

    // 80 欄窗口：1/10 ＝ 8、2/10 ＝ 16、3/10 ＝ 24、4/10 ＝ 32、5/10 ＝ 40。裏面那一堵牆
    // 畫在最後一欄上，所以它的座標是寬度減一。
    let inner = |editor: &Editor| -> u16 {
        let buffer = render_with(editor, &config, no_ime(), 80, 12);
        (0..80u16)
            .rfind(|&x| is_rule(&buffer, x, 1))
            .expect("a rule somewhere")
    };
    assert_eq!(inner(&editor), 23, "出廠 3/10");
    for want in [31, 39, 7, 15, 23] {
        editor.on_key(Key::Char('w'));
        assert_eq!(inner(&editor), want, "下一檔");
    }

    // 攤到 5/10（40 欄）讀得下整個名字——這是寬檔存在的理由。
    for _ in 0..2 {
        editor.on_key(Key::Char('w'));
    }
    let buffer = render_with(&editor, &config, no_ime(), 80, 12);
    let rule = inner(&editor);
    let name: String = (1..rule)
        .map(|x| at(&buffer, x, 1))
        .collect::<String>()
        .replace(' ', "");
    assert!(
        name.contains("洞庭湖之舊硯臺"),
        "the whole name is readable: {name:?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_measure_set_by_hand_folds_the_rows_and_leaves_a_margin() {
    let mut editor = editor_with(&"字".repeat(30));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    let tint = Some(ink(&config).at(yumete_config::rung::BAND));
    // No configured tint: the measure is the only thing saying where the
    // page ends.
    assert_eq!(config.editor.tint_past, 0);

    // Against the left edge, so the margin is all on the right.
    editor.execute("view-centre off").unwrap();
    editor.execute("view-wrap-width 20").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 40, 8);

    // Twenty columns is ten 字, so the eleventh is on the second row.
    assert_eq!(at(&buffer, 0, 1), "字", "folded at the measure");
    assert_eq!(at(&buffer, 20, 0), " ", "and nothing written past it");

    // The margin is a region, not a scattering: every cell past the
    // measure is tinted, on rows that reach it and rows that do not.
    assert_ne!(buffer[(19, 0)].style().bg, tint, "inside the measure");
    assert_eq!(buffer[(20, 0)].style().bg, tint, "the first cell past it");
    assert_eq!(buffer[(38, 0)].style().bg, tint, "out to the scrollbar");
    assert_eq!(
        buffer[(39, 0)].style().bg,
        Some(ink(&config).scrollbar_track()),
        "the bar's column is its track"
    );
    assert_eq!(buffer[(20, 5)].style().bg, tint, "and down the empty rows");

    // Giving the window back takes the margin with it.
    editor.execute("view-wrap-width 0").unwrap();
    let buffer = render_wrapped(&mut editor, &config, 40, 8);
    assert_ne!(buffer[(20, 0)].style().bg, tint);
    assert_eq!(at(&buffer, 20, 0), "字", "the row runs the full width");
}

/// A directory holding a division table, its schema, and the CSV's path.
fn a_table_file(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("yumete-grid-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "division.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids_y"}, {"name": "note"}]}}]}"#,
    )
    .unwrap();
    let csv = dir.join("division.csv");
    std::fs::write(
        &csv,
        "char,ids_y,note\n一,⿰木目,x\n齾,⿰⿱⿰木目金,longer\n三,土,\n",
    )
    .unwrap();
    (dir, csv)
}

#[test]
fn the_caret_moves_inside_a_cell_not_only_between_cells() {
    let (dir, csv) = a_table_file("caret");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor.execute("2").unwrap();
    // One cell along at the top layer, then down into it: there is no
    // caret up there to measure.
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Enter);

    let caret = |e: &Editor, c: &Config| render_caret(e, c, 60, 10).1.unwrap().x;
    let at_start = caret(&editor, &config);

    // Inside the cell, the caret has to move with the cursor — pinned to
    // the cell's first 字 it would say the cursor had not moved at all.
    editor.on_key(Key::Char('l'));
    let one = caret(&editor, &config);
    assert_eq!(one, at_start + 2, "one 漢字 further along the cell");
    editor.on_key(Key::Char('l'));
    assert_eq!(caret(&editor, &config), at_start + 4);
    editor.on_key(Key::Char('h'));
    assert_eq!(caret(&editor, &config), one, "and back");

    // The same in Insert, where it decides where the next 字 lands. `Esc`
    // comes back up to the cells, where `i` is the cell's own door
    // (the layers are `Enter`/`Esc`).
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('i'));
    assert_eq!(caret(&editor, &config), at_start, "`i` is the cell's start");
    editor.on_key(Key::Right);
    assert_eq!(caret(&editor, &config), at_start + 2);

    std::fs::remove_dir_all(&dir).ok();
}

/// **A line break the writer typed inside a cell is a place to walk to**:
/// `l` in NOR goes past the LF symbol (hard wrap) in the cell.
///
/// Read off the page and not off the editor, because two answers have to
/// agree for the key to be worth pressing: the caret's file position, and
/// the glyph the page draws it on. A quoted field is the only kind that
/// can hold a break at all, and the quotes are off the page.
#[test]
fn the_caret_walks_a_cells_own_lines_and_is_drawn_on_the_character_it_is_on() {
    let (dir, csv) = a_table_file("break");
    std::fs::write(&csv, "char,ids_y,note\n一,\"頭一行\n第二行\",x\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor.execute("2").unwrap();
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Enter);

    let on = |e: &Editor, c: &Config| {
        let (buffer, at) = render_caret(e, c, 60, 10);
        let at = at.expect("a caret in the cell");
        (buffer[(at.x, at.y)].symbol().to_string(), at)
    };
    let (glyph, first) = on(&editor, &config);
    assert_eq!(
        glyph, "頭",
        "the caret is drawn on the cell's first character"
    );
    for want in ["一", "行"] {
        editor.on_key(Key::Char('l'));
        assert_eq!(on(&editor, &config).0, want);
    }
    // Onto the break itself, which these keys (helix's) stand on and the
    // page draws as `␊` — so the glyph under the caret is that mark.
    editor.on_key(Key::Char('l'));
    let (glyph, at) = on(&editor, &config);
    assert_eq!(glyph, yumete_cjk::LINE_FEED_PICTURE.to_string());
    assert_eq!(at.y, first.y, "still the cell's first drawn row");
    // And over it, onto the row the grid draws under it — the same cell,
    // so the same column.
    editor.on_key(Key::Char('l'));
    let (glyph, at) = on(&editor, &config);
    assert_eq!(glyph, "第", "`l` crosses the break the writer typed");
    assert_eq!((at.x, at.y), (first.x, first.y + 1));
    // And back up over it.
    editor.on_key(Key::Char('h'));
    editor.on_key(Key::Char('h'));
    assert_eq!(on(&editor, &config).0, "行");

    std::fs::remove_dir_all(&dir).ok();
}

/// **The cursor inside a cell covers the character it is on, and no more**,
/// in a line with LF too.
///
/// The page draws a quoted field without its `"`, so a band counted from
/// the source start would light the character after the caret's own block,
/// and the two together would read as a cursor two characters wide. Read
/// off the page, because that is the only place the two answers can be
/// seen to disagree.
#[test]
fn the_band_inside_a_cell_covers_what_the_selection_covers() {
    let (dir, csv) = a_table_file("band");
    std::fs::write(&csv, "char,ids_y,note\n一,\"頭一行\n第二段\",x\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor.execute("2").unwrap();
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Enter);

    // Which glyphs of the cell's row are painted over the row's own band.
    let lit = |editor: &Editor, config: &Config| -> Vec<String> {
        let (buffer, at) = render_caret(editor, config, 60, 10);
        let y = at.expect("a caret in the cell").y;
        let ground = buffer[(0, y)].bg;
        (0..40u16)
            .filter(|&x| buffer[(x, y)].bg != ground)
            .map(|x| buffer[(x, y)].symbol().to_string())
            .filter(|s| s.trim() != "")
            .collect()
    };
    assert_eq!(
        lit(&editor, &config),
        ["頭"],
        "a caret covers one character"
    );
    editor.on_key(Key::Char('v'));
    editor.on_key(Key::Char('l'));
    assert_eq!(
        lit(&editor, &config),
        ["頭", "一"],
        "and a selection covers two"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_grid_lines_its_columns_up_and_freezes_the_header() {
    let (dir, csv) = a_table_file("draw");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let buffer = render(&editor, &config, 60, 10);
    let row = |y: u16| (0..60u16).map(|x| at(&buffer, x, y)).collect::<String>();

    // **The column numbers** are the very top row: every numeric key in a
    // grid counts columns, and a 28-column 拆分表 gives no other way to
    // count to seventeen.
    let numbers = row(0);
    assert!(
        numbers.contains('1') && numbers.contains('2') && numbers.contains('3'),
        "{numbers:?}"
    );

    // The header is under them and names the columns; both are frozen.
    let head = row(1);
    assert!(
        head.starts_with("char"),
        "the header is frozen on top: {head:?}"
    );
    assert!(head.contains("ids_y") && head.contains("note"));

    // Every row's second column starts in the same terminal column — which
    // is the entire point of drawing a CSV as a grid.
    let column_of = |y: u16, want: &str| (0..60u16).find(|&x| at(&buffer, x, y) == want);
    let a = column_of(2, "⿰").expect("一's 拆分");
    let b = column_of(3, "⿰").expect("齾's 拆分");
    assert_eq!(a, b, "the same field of two rows starts in the same column");
    assert!(a > 4, "and after the first column, not at the edge");

    // The widest visible cell sets the column's width, so `longer` fits.
    assert!(row(3).contains("longer"), "{:?}", row(3));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_cell_the_cursor_is_in_is_a_box_not_a_word() {
    let (dir, csv) = a_table_file("cell");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    editor.execute("2").unwrap();
    // A grid opens at its top layer, so `l` is already a cell.
    editor.on_key(Key::Char('l'));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let buffer = render(&editor, &config, 60, 10);
    // Warning: **The box is a bracket, not a ground** (#407).
    // A cell filled with `ink.selection()` would leave a selection
    // *inside* it no colour to be drawn in; and the row it is on is
    // already lit with `HEAD`, so the cell cannot be told from its row by
    // a ground either. So the box is in the seam: two 金 rules in the gap
    // the page keeps between columns. It is still a box — the brackets
    // stand at the column's edges, past the end of the text — and the
    // ground is free for the selection alone.
    let gold = ink(&config).gold();
    let bracket: Vec<u16> = (0..60u16)
        .filter(|&x| buffer[(x, 2)].style().fg == Some(gold))
        .collect();
    assert_eq!(bracket.len(), 2, "one on each side: {bracket:?}");
    let (left, right) = (bracket[0], bracket[1]);
    // This grid draws its seams, so the mark is that same `┆` turned 金
    // — in either layer, see
    // `the_edges_round_the_cell_are_the_same_mark_in_either_layer`.
    assert_eq!(
        at(&buffer, left, 2),
        "\u{2506}",
        "the seam before it, in 金"
    );
    assert_eq!(at(&buffer, right, 2), "\u{2506}", "and the one after");
    assert_eq!(at(&buffer, left + 1, 2), "\u{2ff0}", "it is the 拆分 cell");
    // The brackets stand at the *column's* edges, not the text's — a cell
    // you are inside, not three highlighted characters. Counted, not
    // run-length: a wide glyph covers two terminal cells.
    assert!(
        right > left + 5,
        "the box is the column's width, not the text's: {left}..{right}"
    );
    let text_ends = (left..60).find(|&x| at(&buffer, x, 2) == " " && at(&buffer, x - 1, 2) == " ");
    assert!(
        text_ends.is_some_and(|e| right >= e),
        "the padding is inside it"
    );
    // …and no other **data** row is bracketed. The frozen rows above are
    // a different matter: the column's number and its heading are lit in
    // the same 金 up there, which is the second and third place the grid
    // says which cell you are in.
    // Only as far as the grid: the detail pane to the right of it names
    // the cell's own fields in the same 金, which is its job.
    let elsewhere: Vec<(u16, String)> = (0..=right)
        .filter(|&x| buffer[(x, 3)].style().fg == Some(gold))
        .map(|x| (x, at(&buffer, x, 3)))
        .collect();
    assert!(elsewhere.is_empty(), "not another row: {elsewhere:?}");

    std::fs::remove_dir_all(&dir).ok();
}

/// **At the top layer the cell wears a faint 金 ground and no caret**,
/// and the ground covers the border too.
///
/// A caret in this editor *covers* the character it stands on, so standing
/// still is a selection one grapheme wide — and up there the unit is the
/// cell, not a character in it. So the caret goes and the whole cell is
/// washed instead, its two seams included: a tint that stopped short of
/// its own edges reads as three things side by side rather than one cell.
///
/// **This is the whole of what separates the two layers**: the edges are
/// the same two 金 marks in either one, so if the ground stopped
/// answering, nothing on the page would say which layer the keys are in.
/// The other half of the pair is asserted in `yumete_core`'s
/// `the_caret_is_drawn_wherever_the_cell_is_not_the_unit`.
///
/// Not `selection()`, which stays free for a selection *inside* the cell
/// (#407): a cell on the selection's own ground would leave the word you
/// just took no colour to be drawn in.
#[test]
fn the_top_layer_washes_its_cell_and_draws_no_caret() {
    let (dir, csv) = a_table_file("noground");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    editor.execute("2").unwrap();
    editor.on_key(Key::Char('l'));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let ink = ink(&config);

    // Warning: **the second cell of a wide glyph reads back as `Reset`**
    // whatever was painted over it, so a row of 漢字 has a hole every
    // other column and only the first cell of each can be asserted on.
    let grounds = |editor: &Editor, config: &Config, bg| -> Vec<u16> {
        let buffer = render(editor, config, 60, 10);
        (0..60u16)
            .filter(|&x| buffer[(x, 2)].style().bg == Some(bg))
            .collect()
    };
    let edges = |editor: &Editor, config: &Config| -> Vec<u16> {
        let buffer = render(editor, config, 60, 10);
        (0..60u16)
            .filter(|&x| buffer[(x, 2)].style().fg == Some(ink.gold()))
            .collect()
    };

    let washed = grounds(&editor, &config, ink.faint_wash());
    let bracket = edges(&editor, &config);
    assert_eq!(bracket.len(), 2, "one 金 edge each side: {bracket:?}");
    let whole: Vec<u16> = {
        let buffer = render(&editor, &config, 60, 10);
        (bracket[0]..=bracket[1])
            .filter(|&x| {
                !matches!(
                    buffer[(x, 2)].style().bg,
                    None | Some(ratatui::style::Color::Reset)
                )
            })
            .collect()
    };
    assert_eq!(
        washed, whole,
        "one block, edges included, and nothing outside it"
    );
    assert!(washed.len() > 2, "not just the two edges: {washed:?}");
    assert_eq!(
        grounds(&editor, &config, ink.selection()),
        Vec::<u16>::new(),
        "the selection's own ground is left free"
    );
    // Warning: **the painted block, not `render_caret`** — that helper falls
    // back to the terminal's own cursor, which a `TestBackend` reports at
    // `(0, 0)` whether or not anybody set it, so it can never answer
    // 「nobody set one this frame」.
    let block =
        |editor: &Editor, config: &Config| painted_caret(&render(editor, config, 60, 10), config);
    assert_eq!(
        block(&editor, &config),
        None,
        "no caret where the whole cell is the unit"
    );

    // Inside the cell it is an ordinary page again: caret, and no wash.
    editor.on_key(Key::Enter);
    assert!(
        block(&editor, &config).is_some(),
        "and inside one, the caret is back"
    );
    assert_eq!(
        grounds(&editor, &config, ink.faint_wash()),
        Vec::<u16>::new(),
        "the cell is not what is selected once you are typing in it"
    );
    assert_eq!(
        edges(&editor, &config).len(),
        2,
        "and the edges have not moved"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **The two 金 edges are the same mark in either layer**: dashed and
/// golden, as in NOR, so the border style is consistent in all three
/// layers.
///
/// The 金 ground is what says 「the whole cell is the unit」
/// (`the_top_layer_washes_its_cell_and_draws_no_caret`), so the mark does
/// not have to say it alone — and a border that changed shape as the
/// caret went in and out of a cell would be a second answer to 「does
/// this grid draw rules」.
///
/// Read both ways round, because the two halves are different code: on a
/// grid whose seams are **blank** (`:table-rules off`) the mark is the
/// eighth-block the editor keeps for it, and on one that draws its own
/// rule the seam keeps that rule and is only recoloured.
#[test]
fn the_edges_round_the_cell_are_the_same_mark_in_either_layer() {
    let (dir, csv) = a_table_file("edges");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    editor.execute("table-rules off").unwrap();
    editor.execute("2").unwrap();
    // The second cell, so that there is a seam on **both** sides of it:
    // the first column starts at the page's edge and has nothing before
    // it to hug.
    editor.on_key(Key::Char('l'));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);

    let edges = |editor: &Editor, config: &Config| -> Vec<String> {
        let buffer = render(editor, config, 60, 10);
        let gold = ink(config).gold();
        (0..60u16)
            .filter(|&x| buffer[(x, 2)].style().fg == Some(gold))
            .map(|x| at(&buffer, x, 2))
            .collect()
    };
    let hair = || vec!["\u{2595}".to_string(), "\u{258f}".to_string()];

    // A grid opens at its top layer, where the cell is the unit.
    assert_eq!(
        editor.table_layer(),
        yumete_core::table::layer::Layer::Whole,
        "{}",
        editor.status()
    );
    assert_eq!(edges(&editor, &config), hair(), "one eighth each side");

    // …and one `Enter` down nothing about them changes. What changes is
    // the ground, and that is the other test's to say.
    editor.on_key(Key::Enter);
    assert_eq!(
        editor.table_layer(),
        yumete_core::table::layer::Layer::Inside
    );
    assert_eq!(
        edges(&editor, &config),
        hair(),
        "the same eighth, inside the cell"
    );

    // **With the grid drawing its own rule, both layers only recolour
    // it.** Read against a seam the cell does not touch, so this says
    // what the rule *is* rather than which glyph `:table-rules line`
    // happens to draw.
    editor.execute("table-rules line").unwrap();
    let plain = |editor: &Editor, config: &Config| -> String {
        let buffer = render(editor, config, 60, 10);
        let gold = ink(config).gold();
        (0..60u16)
            .map(|x| (x, at(&buffer, x, 2)))
            .find(|(x, g)| {
                buffer[(*x, 2)].style().fg != Some(gold)
                    && g.chars()
                        .next()
                        .is_some_and(|c| ('\u{2500}'..='\u{257f}').contains(&c))
            })
            .map(|(_, g)| g)
            .expect("an untouched seam on the row")
    };
    let rule = plain(&editor, &config);
    assert_eq!(
        edges(&editor, &config),
        vec![rule.clone(), rule.clone()],
        "inside a cell, the drawn rule is only recoloured"
    );
    editor.on_key(Key::Esc);
    assert_eq!(
        editor.table_layer(),
        yumete_core::table::layer::Layer::Whole
    );
    assert_eq!(
        edges(&editor, &config),
        vec![rule.clone(), rule.clone()],
        "and at the top layer it is only recoloured too"
    );
    std::fs::remove_dir_all(&dir).ok();
}

// ---- The cell you are standing on (#229) ------------------------------

/// A `|` table is drawn as part of its page, so without #229 the only
/// sign that Insert is confined to a cell would be the column name in the
/// status line. The cell carries a ground — **its whole box**, padding
/// included, because the padding is the column's width and an empty cell
/// has no content to tint.
#[test]
fn a_pipe_tables_cell_carries_a_ground_too() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        .insert(0, "前文\n| 字 | 讀音 |\n| --- | --- |\n| 木 | mu |\n")
        .expect("the fixture buffer is writable");
    // Onto the `木` row. By line number, not by counting `j`: which rows a
    // `j` steps over depends on the layer, and this test is about how a
    // cell is drawn.
    editor.execute("4").unwrap();
    // 表格操作 (#275): the pipes stay on the page, which is what the
    // assertions below read. `t t` re-glyphs them into a grid instead.
    assert!(editor.enter_table_as(false), "{}", editor.status());
    // 跨格是 `Tab` 的事：`t b` 是文檔，那裏 `l` 走的是字。
    editor.on_key(Key::Tab);
    let (line, at) = editor.cell_position().expect("in a cell");
    assert_eq!(at, 1, "the second cell");
    let buf = render(&editor, &config, 30, 8);
    let want = ink.at(yumete_config::rung::HEAD);
    // By the row's own text, not by a number: the pane on the right
    // lists the cells, so  appears twice on the page.
    let row = row_holding(&buf, "| 木");
    let text = row_text(&buf, row);
    let mu = column_of(&text, "mu");
    // Warning: **Not the cells the caret stands on.** This test stands *in* the
    // cell on purpose, and the caret's block is painted into the page
    // — so those cells carry the block's ground, not the
    // cell's. Every other column of the cell still answers.
    for x in (mu..mu + 2).filter(|&x| !under_the_caret(&buf, &config, x, row)) {
        assert_eq!(
            buf[(x, row)].bg,
            want,
            "column {x} of {text:?} is in the cell"
        );
    }
    // The pipe that closes the cell is not in it.
    let bar = last_column_of(&text, "|");
    assert_ne!(buf[(bar, row)].bg, want, "the pipe is furniture");
    // And the cell on the same row that the cursor is *not* in stays plain.
    let mu_cell = editor.cell_box(line, at).expect("a box");
    let other = editor.cell_box(line, 0).expect("a box");
    assert!(
        other.1 <= mu_cell.0,
        "the first cell ends before the second"
    );
    let wood = column_of(&text, "木");
    assert_ne!(buf[(wood, row)].bg, want, "the other cell is not tinted");
}

/// The cell ground survives a `::: danger`, and still gives way to a
/// `==highlight==`.
///
/// A guard written as「the ground here is already `wash`」 would be wrong:
/// three things paint `wash` — a highlight, a danger callout, and the
/// search hit — so a `|` table inside a callout would have every
/// character already washed and lose the ground entirely.
#[test]
fn the_cell_ground_survives_a_callout_but_not_a_highlight() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    let want = ink.at(yumete_config::rung::HEAD);
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        .insert(
            0,
            "::: danger\n| 字頭 | 讀音 |\n| --- | --- |\n| 木頭 | ==mu== |\n:::\n",
        )
        .expect("the fixture buffer is writable");
    // **The line, said out loud.** Since #283 the level builds the view
    // on its own, so `j` on a table row is a step down the *column*; this
    // setup means a line of the file.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('4'));
    editor.on_key(Key::Enter);
    assert!(editor.enter_table(), "{}", editor.status());
    // **The page, and only the page.** The detail panel would show the
    // same row down the right, and it *wraps* a value too long for its
    // width — so 「==mu==」 would land there in pieces, one of which is on
    // the rule row, and a search for `mu` across the whole window would
    // answer with a row of `┄` rather than with the cell. Since #495 it is
    // shut unless asked for, which is what this wants.
    assert!(!editor.detail_visible(), "{}", editor.status());
    let row_with = |buf: &ratatui::buffer::Buffer, needle: &str| {
        (0..8u16)
            .find(|&y| row_text(buf, y).contains(needle))
            .unwrap_or_else(|| {
                panic!(
                    "{needle:?}: {:?}",
                    (0..8).map(|y| row_text(buf, y)).collect::<Vec<_>>()
                )
            })
    };
    // **Inside the callout, and the cell has no ground of its own**:
    // the callout's wash is what the characters wear, and
    // the cell is said by its two walls. The character *beside* the
    // cursor, because the block cursor paints its own slot last.
    let buf = render(&editor, &config, 30, 8);
    let y = row_with(&buf, "木頭");
    let text = row_text(&buf, y);
    assert_ne!(
        buf[(column_of(&text, "頭"), y)].bg,
        want,
        "格子不該有自己的底：{text:?}"
    );

    // Now into the highlighted cell. A highlighter's ground is the answer
    // to「this is marked」and nothing may rub it out.
    editor.on_key(Key::Char('l'));
    let buf = render(&editor, &config, 30, 8);
    let y = row_with(&buf, "mu");
    let text = row_text(&buf, y);
    let at = column_of(&text, "mu");
    assert_eq!(buf[(at, y)].bg, ink.wash(), "{text:?}");
}

/// A ground that says「an edit lands here」has to be told the truth about
/// where the cursor is. `:table` staying on is not that truth: `gg`, `G`,
/// `:N` and a search all walk out of the table without putting it away,
/// and the rule row is the drawing of the alignments rather than a row
/// anything can be typed into.
#[test]
fn no_cell_is_drawn_off_the_rows() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    // **格子說的是兩道金牆，不是一層底**。底色讓給選中那一塊，所以這一條問的
    // 是「有沒有那兩道牆」。
    let want = ink.gold();
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        // **The prose line holds a `|`.** With a pipe-free line under the
        // table `mdtable::boxes` returns nothing and a renderer that drew
        // no ground there would pass the assertion below on the very bug
        // it is written to catch. A line that has a pipe but does not open
        // with one is a paragraph, and it must not be given a cell.
        .insert(
            0,
            "| 字 | 讀音 |\n| --- | --- |\n| 木 | mu |\n見上表 | 附註",
        )
        .expect("the fixture buffer is writable");
    // **The line, said out loud.** Since #283 the level builds the view
    // on its own, so `j` on a table row is a step down the *column*; this
    // setup means a line of the file.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('3'));
    editor.on_key(Key::Enter);
    // 表格操作 (#275): the pipes stay on the page, which is what the
    // assertions below read. `t t` re-glyphs them into a grid instead.
    assert!(editor.enter_table_as(false), "{}", editor.status());
    // Found, not counted: `G` scrolls the header off, so a hard-coded
    // screen row would be asserting about a different line of the file
    // after the motion than before it.
    let row_with = |buf: &ratatui::buffer::Buffer, needle: &str| {
        (0..8u16)
            .find(|&y| row_text(buf, y).contains(needle))
            .unwrap_or_else(|| {
                panic!(
                    "{needle:?}: {:?}",
                    (0..8).map(|y| row_text(buf, y)).collect::<Vec<_>>()
                )
            })
    };
    // 金牆數一數：這一行上有，別的行上一道都沒有。
    let walls = |buf: &ratatui::buffer::Buffer, y: u16| -> usize {
        (0..30u16).filter(|&x| buf[(x, y)].fg == want).count()
    };
    // Standing in the table, the walls are there — otherwise the two
    // assertions below would pass on a renderer that never draws them.
    let buf = render(&editor, &config, 30, 8);
    // With its pipe: the pane lists the cells, so a bare `木` is on the
    // page twice and the first one is not in the table.
    let y = row_with(&buf, "| 木");
    assert_eq!(walls(&buf, y), 2, "一格兩道牆：{:?}", row_text(&buf, y));

    // Out of the table altogether. `ge` is not a table motion, so this is
    // the ordinary prose under it — no cell of anything.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('e'));
    assert_eq!(editor.cursor_line(), 3, "on the prose: {}", editor.status());
    let buf = render(&editor, &config, 30, 8);
    let y = row_with(&buf, "見");
    assert_eq!(walls(&buf, y), 0, "散文那一行：{:?}", row_text(&buf, y));

    // …and onto the rule. `clear_cell` refuses it and `move_cell_row`
    // steps over it, so nothing may say an edit lands in it.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('2'));
    editor.on_key(Key::Enter);
    assert_eq!(editor.cursor_line(), 1, "on the rule: {}", editor.status());
    let buf = render(&editor, &config, 30, 8);
    let y = row_with(&buf, "---");
    assert_eq!(walls(&buf, y), 0, "對齊那一行：{:?}", row_text(&buf, y));
}

/// The cell is `HEAD` and a selection is `SELECTION`, one rung louder and
/// patched on afterwards — which is the whole reason the cell was allowed
/// to be a ground at all. Nothing asserted it, so a patch that reordered
/// the two would have passed the suite.
#[test]
fn a_selection_inside_the_cell_still_reads_first() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        .insert(0, "| 字 | 讀音 |\n| --- | --- |\n| 木 | mu |\n")
        .expect("the fixture buffer is writable");
    // Onto the `木` row by line number: which rows a `j` steps over depends
    // on the layer, and this test is about how a cell is drawn.
    editor.execute("3").unwrap();
    // 表格操作 (#275): the pipes stay on the page, which is what the
    // assertions below read. `t t` re-glyphs them into a grid instead.
    assert!(editor.enter_table_as(false), "{}", editor.status());
    // 跨格是 `Tab` 的事：`t b` 是文檔，那裏 `l` 走的是字。
    editor.on_key(Key::Tab);
    assert_eq!(editor.cell_position().map(|(_, c)| c), Some(1), "on `mu`");
    // Then down into the cell, where `l` walks characters and the
    // selection covers two of them. It has to: the block cursor is painted
    // over its own slot last of all, so the column that answers this
    // question is the one **beside** the cursor.
    editor.on_key(Key::Enter);
    editor.on_key(Key::Char('v'));
    editor.on_key(Key::Char('l'));
    let buf = render(&editor, &config, 30, 8);
    // By the row's own text: the pane beside it lists the cells, so `mu`
    // is on the page twice, and what stands above the table is the page's
    // to decide (#379).
    let row = row_holding(&buf, "| 木");
    let text = row_text(&buf, row);
    let mu = column_of(&text, "mu");
    assert_eq!(
        buf[(mu, row)].bg,
        ink.at(yumete_config::rung::SELECTION),
        "the selection, not the cell, at column {mu} of {text:?}",
    );
}

/// The padding that squares the page up (#212) is *inside* the cell, so
/// the wall on the right stands past it, at the pipe — not up against the
/// last character the file actually holds.
///
/// Warning: **牆，不是底**。格子不鋪底（底色讓給選中那一塊），所以「補白算不算
/// 格子裏面」問的是牆站在哪。
#[test]
fn the_padding_inside_the_cell_is_part_of_the_cell() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    // `miao` is the widest cell of the second column, so the `mu` row is
    // padded by two columns the file does not hold.
    editor
        .current_buffer_mut()
        .insert(
            0,
            "| 字 | 讀音 |\n| --- | --- |\n| 木 | mu |\n| 目 | miao |\n",
        )
        .expect("the fixture buffer is writable");
    // **The line, said out loud.** Since #283 the level builds the view
    // on its own, so `j` on a table row is a step down the *column*; this
    // setup means a line of the file.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('3'));
    editor.on_key(Key::Enter);
    // 表格操作 (#275): the pipes stay on the page, which is what the
    // assertions below read. `t t` re-glyphs them into a grid instead.
    assert!(editor.enter_table_as(false), "{}", editor.status());
    // 跨格是 `Tab` 的事：`t b` 是文檔，那裏 `l` 走的是字。
    editor.on_key(Key::Tab);
    assert_eq!(editor.cell_position().map(|(_, c)| c), Some(1));
    let buf = render(&editor, &config, 30, 8);
    let want = ink.gold();
    let row = row_holding(&buf, "| 木");
    let text = row_text(&buf, row);
    let mu = column_of(&text, "mu");
    // 兩道牆，一左一右。
    let walls: Vec<u16> = (0..30u16).filter(|&x| buf[(x, row)].fg == want).collect();
    assert_eq!(walls.len(), 2, "一格兩道牆：{text:?}");
    // 左邊那一道在 `mu` 前面，右邊那一道在**補白之後**——補白是格子的一
    // 部分，牆要站過它去，不然那一截就被說成不屬於這一格。
    assert!(walls[0] < mu, "左牆在字前面：{walls:?} / {text:?}");
    assert!(walls[1] >= mu + 4, "右牆站過補白：{walls:?} / {text:?}");
    // …而且不超過那根豎線：格子到此為止。
    let bar = last_column_of(&text, "|");
    assert!(walls[1] <= bar, "牆不越過豎線：{walls:?} / {text:?}");
}

/// **竪排這一頭沒有任何東西在鋪格子的底**，散文上、對齊那一行上、
/// `==標記==` 上都沒有——標記自己那一層照舊在。
///
/// 格子沒有底（見下一條），所以這三問是「有沒有人把它畫回來」。標記那一問
/// 是真的：它那一層底是「這裏標過」的答案，誰都不許抹掉。
#[test]
fn the_vertical_page_grounds_nothing_but_a_highlight() {
    let mut editor = editor_with("| 字 | 讀音 |\n| --- | --- |\n| 木頭 | ==mu== |\n見上表 | 附註");
    editor.set_layout(WritingLayout::Vertical);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    assert!(editor.enter_table(), "{}", editor.status());
    // Onto the row holding the highlight, **by line number**:
    // which rows an arrow key steps over is the layer's to say, and a grid
    // opens at the top layer where `Left` is one cell, not one 縱.
    editor.execute("3").unwrap();
    let config = vertical_config();
    let ink = ink(&config);
    let want = ink.at(yumete_config::rung::HEAD);
    let find = |buffer: &ratatui::buffer::Buffer, ch: &str| {
        (0..24u16)
            .flat_map(|x| (0..14u16).map(move |y| (x, y)))
            .find(|&(x, y)| at(buffer, x, y) == ch)
            .unwrap_or_else(|| panic!("{ch} is on the page"))
    };

    // Into the highlighted cell. 跨格是 `Tab` 的事。The
    // highlighter's ground is the answer to 「this is marked」 and the
    // cell may not rub it out.
    editor.on_key(Key::Tab);
    assert_eq!(editor.cell_position(), Some((2, 1)), "in the marked cell");
    let buffer = render_vertical(&mut editor, &config, 24, 14);
    let (x, y) = find(&buffer, "m");
    assert_eq!(
        buffer[(x, y)].bg,
        ink.wash(),
        "the highlight keeps its ground"
    );

    // Onto the rule row: drawn, not edited.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('2'));
    editor.on_key(Key::Enter);
    assert_eq!(editor.cursor_line(), 1, "on the rule: {}", editor.status());
    let buffer = render_vertical(&mut editor, &config, 24, 14);
    // **`─`，不是 `┄`**：`├┄┄┄┼┄┄┄┤` 是 `tf` 那一套，而 `tf` 併進了 `tb`。
    // 竪排這一頭的規則行由竪排自己畫成 `──┼─`，那是版面的事，不是哪一檔
    // 表格模式的事。
    // ⚠ **一格裏兩個字形**：竪排把兩個半角畫進同一個 縱 的槽裏，所以這一
    // 格的符號是 `──` 而不是 `─`。
    let (x, y) = find(&buffer, "\u{2500}\u{2500}");
    assert_ne!(buffer[(x, y)].bg, want, "the rule row is not a cell");

    // And out of the table, onto a paragraph that merely holds a `|`.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('e'));
    assert_eq!(editor.cursor_line(), 3, "on the prose: {}", editor.status());
    let buffer = render_vertical(&mut editor, &config, 24, 14);
    let (x, y) = find(&buffer, "附");
    assert_ne!(buffer[(x, y)].bg, want, "the prose is not a cell");
}

/// **竪排的格子不畫底色**：竪排的表是只讀的，光標本身就夠了。
///
/// 三條理由，記在 `vertical.rs` 那一段：這一頭的表是只讀的（`t t` 轉平了
/// 纔編）、它自己畫格線、而那層底和選中擠在相鄰兩鬥上。
/// 所以竪排不必像橫排那樣「底換成牆」，直接沒有。
#[test]
fn the_vertical_page_draws_no_cell_ground() {
    // Two characters in the first cell, because the cursor's own slot is
    // painted over by the block cursor last of all — the character *beside*
    // it is where the cell's ground has to show through.
    let mut editor = editor_with("| 字 | 讀音 |\n| --- | --- |\n| 木頭 | mu |\n");
    editor.set_layout(WritingLayout::Vertical);
    // `Left` walks to the next 縱, which on these short rows is the next
    // line of the file — 同上一條，方向鍵不隨出廠值翻。
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Left);
    editor.on_key(Key::Left);
    assert!(editor.enter_table_as(false), "{}", editor.status());
    assert_eq!(
        editor.layout(),
        WritingLayout::Vertical,
        "the page is not turned"
    );
    let (line, cell) = editor.cell_position().expect("in a cell");
    assert_eq!(cell, 0, "the first cell, on 木頭");
    assert!(editor.cell_box(line, cell).is_some(), "the cell has a box");
    let config = vertical_config();
    let ink = ink(&config);
    let buffer = render_vertical(&mut editor, &config, 24, 14);
    let want = ink.at(yumete_config::rung::HEAD);
    let find = |ch: &str| {
        (0..24u16)
            .flat_map(|x| (0..14u16).map(move |y| (x, y)))
            .find(|&(x, y)| at(&buffer, x, y) == ch)
            .unwrap_or_else(|| panic!("{ch} is on the page"))
    };
    // 光標那一格和旁邊那一格一樣——底色留給選中那一塊。
    let head = find("頭");
    assert_ne!(buffer[(head.0, head.1)].bg, want, "格子不該有自己的底");
    let other = find("m");
    assert_ne!(buffer[(other.0, other.1)].bg, want, "旁邊那一格也沒有");
}

#[test]
fn a_row_the_schema_cannot_account_for_is_marked_not_hidden() {
    let (dir, csv) = a_table_file("torn");
    // A hand edit left a row with four fields where the schema says three.
    std::fs::write(&csv, "char,ids_y,note\n一,⿰木目,x\n二,土,a,b\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    assert!(editor.row_is_ragged(2), "four fields, three columns");
    assert!(!editor.row_is_ragged(1), "and the good row is not");

    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let buffer = render(&editor, &config, 60, 10);
    let row = |y: u16| (0..60u16).map(|x| at(&buffer, x, y)).collect::<String>();
    // The extra field is drawn: hiding it would hide the damage. Two rows
    // are frozen above the data now — the column numbers and the header.
    assert!(row(3).contains("a") && row(3).contains("b"), "{:?}", row(3));
    // And the row number is marked, so it can be found from a distance.
    let torn = Some(ink(&config).mark());
    assert_eq!(buffer[(0, 3)].style().fg, torn, "the bad row's number");
    assert_ne!(buffer[(0, 2)].style().fg, torn, "not the good one's");

    std::fs::remove_dir_all(&dir).ok();
}

/// A click in a grid lands on the cell it was pointed at.
///
/// The columns are padded to line up on screen while the file behind them
/// is ragged, so a click resolved as prose lands off by the padding of
/// every column to its left — which looks random, and was.
#[test]
fn a_click_in_a_grid_lands_where_it_was_pointed() {
    let dir = std::env::temp_dir().join(format!("yumete-click-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "d.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids_y"}, {"name": "note"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("d.csv");
    // Ragged on purpose: one-character cells beside long ones is exactly
    // what padding hides and what the old mapping tripped over.
    std::fs::write(
        &csv,
        "char,ids_y,note\n木,木,樹\n相,⿰木目,看\n林,⿰木木,樹林很密\n杏,⿱木口,果\n",
    )
    .unwrap();

    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let config = Config::default();
    let mut seats = Seats::default();
    let (w, h) = (40u16, 10u16);
    // Draw once so the viewport is settled the way a click will read it.
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();

    // Point at every cell of every row, by finding what is drawn there —
    // and take the row's own number, drawn in the gutter, as the truth
    // about which line that is.
    let rope = editor.current_buffer().rope();
    // **The gutter numbers the window's own rows**, so a
    // row number is read back through where the table starts.
    let base = editor.table_row_base();
    let numbered = |y: u16| -> Option<usize> {
        let n: String = (0..6).map(|x| at(&buffer, x, y)).collect();
        n.trim().parse::<usize>().ok().map(|n| base + n - 1)
    };
    // The two frozen rows — the column numbers and the header — are not
    // rows of the table, and the numbers row is all digits.
    for y in 2..h {
        let Some(line) = numbered(y) else { continue };
        // The phantom last line a trailing newline opens has no cells to
        // point at.
        if rope.line(line).to_string().trim().is_empty() {
            continue;
        }
        for x in 0..w {
            let symbol = at(&buffer, x, y);
            if symbol.trim().is_empty() {
                continue;
            }
            let mouse = ratatui::crossterm::event::MouseEvent {
                kind: ratatui::crossterm::event::MouseEventKind::Down(
                    ratatui::crossterm::event::MouseButton::Left,
                ),
                column: x,
                row: y,
                modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
            };
            let Some(at_char) = text_at(&editor, &config, Some((w, h).into()), &seats, mouse)
            else {
                continue;
            };
            // The line is the row that was clicked…
            assert_eq!(
                rope.char_to_line(at_char),
                line,
                "click at ({x},{y}) on {symbol:?}"
            );
            // …and the character is the one drawn there, or its first half.
            let got = rope.char(at_char).to_string();
            assert!(
                got == symbol || yumete_cjk::str_width(&got) == 2,
                "click at ({x},{y}): drawn {symbol:?}, landed on {got:?}"
            );
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_indent_moves_the_cursor_as_well_as_the_page() {
    // The renderer wrapped with the indent and every motion wrapped
    // without it, so `j` and `k` landed on the character under a column
    // nobody was looking at, and a click was two cells off.
    let mut editor = editor_with("甲\n\n一二三四五六七八\n");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_indent(2);
    editor.set_soft_wrap(true);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    // About the rows the indent makes, not where scrolloff puts the page.
    config.editor.scrolloff = 0;
    // Eight cells: two go to the indent, so the first row holds three 字
    // and the rows under it hold four. Read from the *first* paragraph,
    // where the cursor is not standing — the one it is standing in is
    // shown as the file has it, flush and with its blank line back.
    let buffer = render_wrapped(&mut editor, &config, 8, 8);
    assert_eq!(at(&buffer, 0, 1), " ");
    assert_eq!(at(&buffer, 2, 1), "一");
    assert_eq!(at(&buffer, 0, 2), "四", "the second row starts flush");
    // Down into it, and it opens: no indent, and the blank line above it
    // is drawn again.
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('j'));
    let buffer = render_wrapped(&mut editor, &config, 8, 8);
    assert_eq!(at(&buffer, 0, 2), "一", "the paragraph being stood in");
    // …and the second `j` stepped one *visual* row inside it: open, eight
    // cells hold four 字, so the row under 一 begins at 五.
    assert_eq!(
        editor.current_buffer().rope().char(editor.cursor()),
        '五',
        "one row down, same column"
    );
}

#[test]
fn the_page_the_cursor_moves_on_is_the_page_that_is_drawn() {
    // Three parts of the program worked the geometry out separately — the
    // drawing, the mouse, and the event loop settling the 縱 length before
    // the keys that use it. They disagreed by the command row, the tab bar and
    // the detail panel, so the 縱 the cursor moved on was longer than the
    // 縱 on the screen and a click resolved to the wrong character.
    let mut editor = editor_with("一二三四五六七八九十\n");
    editor.set_layout(WritingLayout::Vertical);
    let config = vertical_config();
    let area = Rect::new(0, 0, 40, 20);
    let page = page_areas(&editor, &config, area, 0).panes[0];
    // Twenty rows, less the status line and the command row.
    assert_eq!(page.height, 18, "the page is not the terminal");
    let look = vertical::Look::of(&editor, &config);
    let lines = editor.current_buffer().line_count();
    let motion = vertical::zong_length_for(&config, page.height, lines, look);
    let drawn = vertical::Metrics::new(&config, page.height, lines, look).zong_len;
    assert_eq!(motion, drawn, "and both sides measure the same one");
}

#[test]
fn two_bands_read_top_right_to_bottom_left() {
    // 段組: a 縱 of fifty characters is tiring to read, and the traditional
    // answer is to halve the page and use the width instead. A terminal is
    // a wide, short shape, which is exactly what 段組 is for.
    let text: String = (0..12).map(|_| "一二三四五六七八\n").collect();
    let mut editor = editor_with(&text);
    editor.set_layout(WritingLayout::Vertical);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.paper_ticks = 0;

    // Narrow enough that twelve paragraphs cannot fit in one band.
    let one = render(&editor, &config, 14, 21);
    editor.set_pages_vertical(2);
    let two = render(&editor, &config, 14, 21);
    assert_ne!(buffer_text(&one), buffer_text(&two), "the page changed");

    let has = |b: &ratatui::buffer::Buffer, rows: std::ops::Range<u16>| {
        rows.flat_map(|y| (0..14u16).map(move |x| (x, y)))
            .any(|(x, y)| at(b, x, y) == "一")
    };
    assert!(has(&two, 0..2), "the first band opens at the top");
    assert!(has(&two, 8..14), "and the second band is a page of its own");
    // With one band the page runs top to bottom and there is no second one.
    assert!(!has(&one, 8..14), "one band: nothing starts halfway down");
}

/// **The cursor walks on into the lower band**, rather than staying at the
/// top band's left edge while the page scrolls one 縱 at a time. A frame
/// is drawn after every key, as in use, so each step is a step and not a
/// jump.
#[test]
fn the_cursor_walks_from_the_top_band_into_the_lower_one() {
    let text: String = (0..150).map(|_| "一二三\n").collect();
    let mut editor = editor_with(&text);
    editor.set_layout(WritingLayout::Vertical);
    editor.set_pages_vertical(2);
    let config = Config::default();
    let _ = ink(&config);
    let (w, h) = (40u16, 16u16);
    let mut seats = Seats::default();
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut lowest = 0;
    for _ in 0..40 {
        editor.on_key(Key::Char('h'));
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        lowest = lowest.max(caret_of(&mut terminal, &config).y);
    }
    assert!(
        lowest >= h / 2,
        "the caret reached the lower band: lowest row {lowest}"
    );
}

#[test]
fn a_paragraph_opens_two_squares_in_on_the_page() {
    // A Chinese paragraph is marked by an indent of two 字, and the blank
    // line it replaces costs a whole row.
    let mut editor = editor_with("那年冬天很冷。\n# 第一章\n窗外落着雪。\n");
    editor.set_indent(2);
    // …off the first paragraph, which is shown as the file has it while
    // the cursor is standing in it.
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('j'));
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(at(&buffer, 0, 0), " ");
    assert_eq!(at(&buffer, 1, 0), " ");
    assert_eq!(at(&buffer, 2, 0), "那", "two squares, then the paragraph");
    // A heading carries its own leading structure and is not pushed right.
    assert_eq!(at(&buffer, 0, 1), "#");
    // The caret sits on the first character, not in the indent.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    assert_eq!(
        yumete_core::wrap::column_of(
            editor.current_buffer().rope(),
            editor.cursor(),
            yumete_core::wrap::Measure::plain(40).with_indent(2)
        ),
        2
    );
}

#[test]
fn the_indent_takes_the_blank_line_off_the_page() {
    // Both marks at once is the one thing no typesetter does: the file
    // keeps the blank line (it is what makes it a paragraph in Markdown),
    // the page shows the indent instead. The numbers then run 1, 3, 5 —
    // which is the file's own numbering, not a renumbering.
    let mut editor = editor_with("第一段\n\n第二段\n\n第三段\n");
    editor.set_indent(2);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::Absolute;
    let buffer = render(&editor, &config, 40, 8);
    let row = |y: u16| row_text(&buffer, y).trim_end().to_string();
    assert!(row(0).ends_with("第一段"), "{:?}", row(0));
    assert!(row(1).ends_with("第二段"), "{:?}", row(1));
    assert!(row(2).ends_with("第三段"), "{:?}", row(2));
    assert!(row(0).starts_with('1'), "{:?}", row(0));
    assert!(
        row(1).starts_with('3'),
        "the file's own numbers: {:?}",
        row(1)
    );
    assert!(row(2).starts_with('5'), "{:?}", row(2));

    // `j` steps over it rather than onto it — a row nobody can see is not
    // a row the cursor may rest on.
    editor.on_key(Key::Char('j'));
    assert_eq!(editor.cursor_line(), 2, "j landed on the folded blank line");

    // With no indent the page is the file again.
    editor.set_indent(0);
    let buffer = render(&editor, &config, 40, 8);
    assert_eq!(row_text(&buffer, 1).trim_end(), "2");
}

/// A book of roughly `chars` 漢字, in paragraphs with a blank line between.
#[cfg(test)]
fn a_book_of(chars: usize) -> String {
    let pool: Vec<char> = (0x4E00u32..0x9FA5).filter_map(char::from_u32).collect();
    let mut out = String::with_capacity(chars * 4);
    let mut seed = 0x2545F491_4F6CDD1Du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut written = 0usize;
    while written < chars {
        let want = 40 + (next() % 360) as usize;
        for i in 0..want {
            out.push(pool[(next() % pool.len() as u64) as usize]);
            if i % 17 == 16 {
                out.push('。');
            }
        }
        out.push_str("\n\n");
        written += want;
    }
    out
}

/// How long a book takes to open, and to draw. A measurement, not an
/// assertion — run it with
/// `cargo test -p yumete-tui --release opening_a_book -- --ignored --nocapture`.
/// `$TMPDIR`，照編輯器的說法拼——`Buffer::open` 解析軟鏈接。
fn tmp() -> std::path::PathBuf {
    let dir = std::env::temp_dir();
    std::fs::canonicalize(&dir).unwrap_or(dir)
}

#[test]
#[ignore]
fn what_a_frame_costs() {
    use std::time::Instant;
    // **The input method is built once**, as the real editor builds it —
    // `no_ime()` loads 靈明's built-in 碼表, and a harness that builds one
    // per frame measures the table and not the page.
    let ime = no_ime();
    let config = Config::default();
    let frame = |editor: &mut Editor, n: u32| {
        editor.set_wrap_width(100 - 4);
        let t = Instant::now();
        for _ in 0..n {
            let _ = render_with(editor, &config, ime, 100, 40);
        }
        t.elapsed() / n
    };
    let mut editor = editor_with("那年冬天");
    println!("empty page: {:.2?} a frame", frame(&mut editor, 200));
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, &a_book_of(20_000))
        .expect("the fixture buffer is writable");
    println!("a book:     {:.2?} a frame", frame(&mut editor, 200));
    editor.set_segmentation_visible(true);
    println!("…segmented: {:.2?} a frame", frame(&mut editor, 200));
    editor.set_indent(2);
    println!("…indented:  {:.2?} a frame", frame(&mut editor, 200));

    // **兩半各一本書** (#281): the peek half draws its own document now, and
    // every whole-file memo behind it — `block_cache`, `md_tables`,
    // `pad_cache`, `fold_cache` — is a single slot keyed by buffer. Two
    // documents on one page could therefore mean two full walks a frame,
    // which is the shape #282 cost 8.26 s. This is the line that says
    // whether they need a second slot.
    let dir = tmp().join(format!("yumete-split-cost-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let other = dir.join("other.md");
    std::fs::write(&other, a_book_of(20_000)).unwrap();
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, &a_book_of(20_000))
        .expect("the fixture buffer is writable");
    editor
        .execute(&format!(":open {}", other.display()))
        .unwrap();
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('w'));
    editor.on_key(Key::Char('w'));
    println!("split, one book:  {:.2?} a frame", frame(&mut editor, 100));
    editor.execute(":buffer-previous").unwrap();
    println!("split, two books: {:.2?} a frame", frame(&mut editor, 100));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
#[ignore]
fn opening_a_book_of_ten_million_characters() {
    use std::time::Instant;
    println!(
        "{:>10}  {:>10}  {:>12}  {:>12}  {:>10}",
        "字", "open", "first frame", "40 × j", "G"
    );
    for chars in [10_000usize, 100_000, 1_000_000, 10_000_000] {
        let dir = tmp().join(format!("yumete-open-{chars}"));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("book.txt");
        std::fs::write(&path, a_book_of(chars)).unwrap();

        let mut editor = Editor::new();
        let t = Instant::now();
        editor.open_file(path.to_str().unwrap()).unwrap();
        let open = t.elapsed();

        let config = Config::default();
        let ime = no_ime();
        editor.set_wrap_width(96);
        let t = Instant::now();
        let _ = render_with(&editor, &config, ime, 100, 40);
        let first = t.elapsed();

        let t = Instant::now();
        for _ in 0..40 {
            editor.on_key(Key::Char('j'));
            let _ = render_with(&editor, &config, ime, 100, 40);
        }
        let scrolling = t.elapsed();

        let t = Instant::now();
        editor.on_key(Key::Char('G'));
        let _ = render_with(&editor, &config, ime, 100, 40);
        let end = t.elapsed();

        println!("{chars:>10}  {open:>10.1?}  {first:>12.1?}  {scrolling:>12.1?}  {end:>10.1?}");
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// Render horizontally with the readings laid out.
fn render_with_ruby(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    editor.set_ruby(yumete_core::ruby::Dialects::only(
        yumete_core::ruby::Dialect::Html,
    ));
    // Warning: **光標在哪一組裏，哪一組就露出源碼**（同 `**粗**` 的規
    // 矩）。這一族測的是**排版**——注音落在哪一格、哪一行買下上面那一行——
    // 而光標默認停在第 0 個字上，一篇以 `<ruby>` 開頭的稿子於是永遠在畫源
    // 碼。把它挪到第一個不在任何一組裏的字上，測的纔是要測的東西。
    let rope = editor.current_buffer().rope();
    let groups: Vec<(usize, usize)> = (0..rope.len_lines())
        .flat_map(|line| {
            let head = rope.line_to_char(line);
            editor
                .readings_on_line(line)
                .into_iter()
                .map(move |g| (head + g.start, head + g.end))
        })
        .collect();
    let inside = move |at: usize| groups.iter().any(|&(a, b)| at >= a && at < b);
    if inside(editor.cursor()) {
        // 行尾——Warning: 一步一步 `l` 走不行：從第一組走出來，正好踏進第二組。
        editor.on_key(yumete_core::input::Key::Char('g'));
        editor.on_key(yumete_core::input::Key::Char('l'));
    }
    assert!(
        !inside(editor.cursor()),
        "這一族測的是排版，光標得站在所有注音組外面"
    );
    render_wrapped(editor, config, w, h)
}

/// 疏排 on the horizontal page: a row of air above every row.
#[test]
fn an_always_margin_keeps_a_row_of_air_across_the_page() {
    let mut editor = editor_with("那年冬天。\n雪一直下。\n山路斷了。\n");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.command_line = false;
    let rows = |editor: &Editor| -> Vec<String> {
        let b = render(editor, &config, 30, 10);
        (0..b.area.height)
            .map(|y| {
                (0..b.area.width)
                    .map(|x| at(&b, x, y))
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    };
    // The factory margin: nothing to read, so the rows are against each other.
    assert!(rows(&editor)[1].contains("雪"), "{:?}", rows(&editor));

    editor.execute(":view-margin always").unwrap();
    let loose = rows(&editor);
    assert!(loose[0].trim().is_empty(), "a row of air first: {loose:?}");
    assert!(loose[1].contains("那"), "{loose:?}");
    assert!(loose[2].trim().is_empty(), "and between them: {loose:?}");
    assert!(loose[3].contains("雪"), "{loose:?}");

    // …and the caret follows the page it is drawn on.
    editor.on_key(Key::Char('j'));
    let (_, caret) = render_caret(&editor, &config, 30, 10);
    assert_eq!(caret.map(|p| p.y), Some(3), "the second row is drawn at 3");

    editor.execute(":view-margin dense").unwrap();
    assert!(rows(&editor)[1].contains("雪"));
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

/// A reader that knows 了 two ways, and 為 one.
struct Both;

impl yumete_cjk::Reader for Both {
    fn read(&self, word: &str) -> Option<Vec<String>> {
        match word {
            // 為了 is a word, and its 了 is 輕聲 — neither 平 nor 仄.
            "為了" => Some(vec!["wèi".into(), "le".into()]),
            "為" => Some(vec!["wèi".into()]),
            "了" => Some(vec!["liǎo".into()]),
            "他" => Some(vec!["tā".into()]),
            _ => None,
        }
    }

    fn available(&self) -> bool {
        true
    }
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

/// 焦點模式: the 段 being written keeps the page's ink and the rest of it
/// stands back a rung — the same recession a peeked pane is drawn at.
#[test]
fn focus_stands_the_rest_of_the_page_back_and_leaves_the_paragraph_lit() {
    let mut editor = editor_with("第一段。\n第二段。\n第三段。\n");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    config.editor.show_segmentation = false;
    editor.on_key(Key::Char('j'));

    let lit = render_wrapped(&mut editor, &config, 30, 8);
    // Warning: **Past the caret** — its block is painted into the page, so the
    // cell it stands on carries the block's ink, not the row's.
    let ink =
        |b: &ratatui::buffer::Buffer, y: u16| style_at(b, &config, 0, y).fg.unwrap_or(Color::Reset);
    // Nothing is stood back until it is asked for.
    assert_eq!(ink(&lit, 0), ink(&lit, 1), "{:?}", ink(&lit, 0));

    editor.execute(":view-focus").unwrap();
    let focused = render_wrapped(&mut editor, &config, 30, 8);
    // The cursor's own 段 is drawn exactly as it was.
    assert_eq!(ink(&focused, 1), ink(&lit, 1));
    // The others are not, and they are the *same* other — one rung, not a
    // gradient away from the cursor.
    assert_ne!(ink(&focused, 0), ink(&lit, 0));
    assert_eq!(ink(&focused, 0), ink(&focused, 2));

    editor.execute(":view-focus").unwrap();
    let again = render_wrapped(&mut editor, &config, 30, 8);
    assert_eq!(ink(&again, 0), ink(&lit, 0));
}

/// …and on a page whose ground the reader kept.
///
/// `[theme] ground = "terminal"` leaves the writing with no colour of its
/// own, so swapping palettes moves nothing: `:view-focus` said 「開」 in the
/// status line and drew an identical page. Standing a row back has to name
/// the ink out loud, which is what 縱書 has always done.
#[test]
fn focus_is_not_a_no_op_on_a_page_that_kept_the_terminal_ground() {
    let mut editor = editor_with("第一段。\n第二段。\n第三段。\n");
    let mut config = Config::default();
    config.theme.ground = yumete_config::Ground::Terminal;
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    config.editor.show_segmentation = false;
    editor.on_key(Key::Char('j'));

    let lit = render_wrapped(&mut editor, &config, 30, 8);
    // Warning: **Past the caret** — see the twin test above.
    let ink =
        |b: &ratatui::buffer::Buffer, y: u16| style_at(b, &config, 0, y).fg.unwrap_or(Color::Reset);
    // The reader's own ink, on the reader's own ground.
    assert_eq!(ink(&lit, 0), ratatui::style::Color::Reset);

    editor.execute(":view-focus").unwrap();
    let focused = render_wrapped(&mut editor, &config, 30, 8);
    // The cursor's 段 is still the reader's ink — that is the promise the
    // setting makes — and the rest of the page is now a colour.
    assert_eq!(ink(&focused, 1), ratatui::style::Color::Reset);
    assert_ne!(ink(&focused, 0), ratatui::style::Color::Reset);
    assert_eq!(
        ink(&focused, 0),
        ink(&focused, 2),
        "one rung, not a gradient"
    );
}

/// The same, set vertically — where the unit is the 縱 the 段 is written
/// down, and a paragraph that wraps keeps every 縱 it wraps into.
#[test]
fn focus_lights_the_whole_paragraph_even_where_it_wraps() {
    // Two paragraphs, the first long enough to need two 縱 at this height.
    let mut editor = editor_with(&format!("{}\n短。\n", "長".repeat(12)));
    let mut config = vertical_config();
    config.editor.command_line = false;
    // A one-cell gap, which the factory page does not have (`:view-margin`).
    config.editor.zong_gap = 1;
    editor.execute(":view-focus").unwrap();
    let buffer = render_vertical(&mut editor, &config, 20, 8);

    // The cursor is in the first paragraph, which wraps: the rightmost two
    // 縱 are both it, and both are lit.
    //
    // Warning: **not the cursor's own cell.** The block is painted as two
    // explicit colours rather than as `Modifier::REVERSED`
    // (see `Palette::reversed`), so the cell the cursor stands on says the
    // cursor's ink, not the paragraph's. Ask the slot below it — same 縱,
    // same 段, no block on it.
    let ink = |x: u16, y: u16| buffer[(x, y)].fg;
    assert_eq!(at(&buffer, 18, 1), "長");
    assert_eq!(at(&buffer, 15, 0), "長", "the same 段, wrapped");
    assert_eq!(
        ink(18, 1),
        ink(15, 0),
        "a wrap point is not a unit of writing"
    );
    // The next paragraph is another one, and stands back.
    assert_eq!(at(&buffer, 12, 0), "短");
    assert_ne!(ink(12, 0), ink(18, 1));
}

/// **`PAN.INS` 下，整扇面板退後一步，只剩正在打字的那一行亮着**：把左邊欄中
/// 除了輸入框外的其他字灰掉，人就立馬知道自己在 insert 模式。
///
/// 走的是挑選器開着時正文退後的同一支 `stand_back`。
#[test]
fn the_panel_stands_back_except_the_box_being_typed_in() {
    let mut editor = editor_with("那年冬天很冷。\n");
    let config = Config::default();
    editor.execute(":search").unwrap();

    // 面板開出來就在 `PAN.INS`；`Esc` 退到 `PAN.NOR`。
    assert_eq!(editor.mode(), Mode::Field, "開出來就能打字");
    let typing = render(&editor, &config, 80, 24);
    editor.on_key(Key::Esc);
    assert_ne!(editor.mode(), Mode::Field);
    let resting = render(&editor, &config, 80, 24);

    // Warning: **比的是兩個標籤，不是整行。** 框裏那一段底色本來就隨模式變
    // （「三檔底色」：沒選中是中間色、選中是白、insert 是全黑），拿它比就分
    // 不出「退後了」和「換了一檔底色」。標籤在框外面，兩個模式下本該一模一樣。
    let find_one = |want: char| {
        (0..24u16)
            .flat_map(|y| (0..24u16).map(move |x| (x, y)))
            .find(|&(x, y)| at(&resting, x, y) == want.to_string())
            .unwrap_or_else(|| panic!("面板上找不到「{want}」"))
    };
    // 「位置」那一行是開關那一列的，在搜索框下面——該退後。
    let (x, y) = find_one('位');
    assert_ne!(
        resting[(x, y)].style(),
        typing[(x, y)].style(),
        "「位置」那一行沒退後"
    );
    // Warning: **亮着的是那個框，不是那一行**。
    // 「搜: 」這個標籤和那一行兩頭的邊條都該跟着退後——人要找的是「我在哪個
    // 框裏打字」，標籤不是框。認後面那個冒號：面板的標題也是「搜索」。
    let (x, y) = (0..24u16)
        .flat_map(|y| (0..24u16).map(move |x| (x, y)))
        .find(|&(x, y)| at(&resting, x, y) == "搜" && at(&resting, x + 2, y) == ":")
        .expect("找得到「搜: 」那一行");
    assert_ne!(
        resting[(x, y)].style(),
        typing[(x, y)].style(),
        "「搜: 」那個標籤沒退後"
    );

    // 框本身沒退後。Warning: **不能拿兩個模式的樣式相比**——框裏那一段底色本來
    // 就隨模式變（「三檔底色」）。退後是**往紙色混**，而打字態那一檔比紙還
    // 暗，所以「仍然比紙暗」就說明沒被混過。
    let ink = crate::theme::Palette::of(&config);
    let Color::Rgb(pr, pg, pb) = ink.paper() else {
        panic!("主題的紙色該是 RGB")
    };
    let paper = pr as u32 + pg as u32 + pb as u32;
    let box_at = (x + 3..24)
        .find(|&x| !at(&typing, x, y).trim().is_empty())
        .expect("標籤後面是那個框");
    let Some(Color::Rgb(r, g, b)) = typing[(box_at, y)].style().bg else {
        panic!("框的底色該是 RGB")
    };
    assert!(
        r as u32 + g as u32 + b as u32 <= paper,
        "框被往紙色拉亮了，也就是跟着退後了"
    );
}

/// 焦點模式 dims the writing, not the page's furniture.
///
/// The 縱書 number band is the page's own — it is painted before any 縱 is
/// drawn and stays where it is — so the digits standing on it have to stay
/// too. Dimmed against a band that did not move, a stood-back 縱's number
/// measured 1.39:1.
#[test]
fn focus_leaves_the_number_band_where_it_is_digits_and_all() {
    let mut editor = editor_with("第一段。\n第二段。\n第三段。\n");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    config.editor.line_number_fill = true;
    config.editor.command_line = false;

    let lit = render_vertical(&mut editor, &config, 30, 12);
    editor.execute(":view-focus").unwrap();
    let focused = render_vertical(&mut editor, &config, 30, 12);

    // The band's rows are above the text; find the one carrying a digit on
    // a 縱 that is not the cursor's.
    // Warning: **Not the last row.** The status line carries digits too
    // (`Ln 1, Col 1`), and scanning the whole frame would make which
    // columns are found depend on how the status line happens to be laid
    // out — #394 (whole fields giving way on a narrow window) moves them,
    // and this test has nothing to do with the status line.
    let digit = |b: &ratatui::buffer::Buffer, x: u16| {
        (0..b.area.height.saturating_sub(1))
            .find(|&y| b[(x, y)].symbol().chars().any(|c| c.is_ascii_digit()))
            .map(|y| (b[(x, y)].fg, b[(x, y)].bg))
    };
    // The rightmost 縱 is the cursor's; the next 縱 leftward is not.
    let columns: Vec<u16> = (0..lit.area.width)
        .filter(|&x| digit(&lit, x).is_some())
        .collect();
    let x = columns[columns.len() - 2];
    assert!(digit(&lit, x).is_some(), "a number is on the band");
    assert_eq!(
        digit(&focused, x),
        digit(&lit, x),
        "the band and its digits both stay"
    );
}

/// Typewriter mode: the row being written stays in the middle, and the
/// paper moves under it.
#[test]
fn typewriter_keeps_the_line_you_are_writing_in_the_middle() {
    let mut editor = editor_with(&(1..=60).map(|n| format!("第{n}行。\n")).collect::<String>());
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.command_line = false;
    let rows = 13u16;
    let middle = 5;
    let mut seats = Seats::default();

    editor.execute(":view-typewriter").unwrap();
    editor.execute(":20").unwrap();
    assert_eq!(
        caret_over_time(&editor, &config, &mut seats, 30, rows).map(|p| p.y),
        Some(middle)
    );
    // …and it *stays* there: a step does not nudge, the page moves.
    for _ in 0..4 {
        editor.on_key(Key::Char('j'));
        assert_eq!(
            caret_over_time(&editor, &config, &mut seats, 30, rows).map(|p| p.y),
            Some(middle),
            "the paper moves, not the line"
        );
    }
    // Off again, and a step is a step.
    editor.execute(":view-typewriter").unwrap();
    editor.on_key(Key::Char('j'));
    assert_eq!(
        caret_over_time(&editor, &config, &mut seats, 30, rows).map(|p| p.y),
        Some(middle + 1)
    );
}

/// **A jump lands in the middle; a step nudges.**
///
/// Which it was is the editor's answer, not the page's: a hit two rows
/// below the bottom edge and one two rows above it are the same act, and
/// keying the decision on「did the page have to scroll」put one of them on
/// the fourth row from the top and the other in the middle.
/// Render repeatedly **keeping the page's own scroll**, the way the event
/// loop does: a fresh `Seats` starts at the top of the document and
/// re-derives the scroll from nothing, which is not what a second keystroke
/// sees.
fn caret_over_time(
    editor: &Editor,
    config: &Config,
    viewport: &mut Seats,
    w: u16,
    h: u16,
) -> Option<Position> {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), viewport, None))
        .unwrap();
    Some(caret_of(&mut terminal, config))
}

/// **`--keys` pages from the frame the loop would have drawn.** Two
/// runs over the same 200 lines: one steps as [`run`] steps — measured
/// for the keys, the page fitted, a frame drawn, the span it showed
/// handed back, then the key — and one through [`Offscreen`], the path
/// `--shot --keys` takes. A page key reads the span the last frame
/// drew, so with no frame between keys `C-f` had no view to scroll and
/// moved the caret instead. The tops are nvim's (`C-f`, 22 rows,
/// scrolloff 5: line 21) and helix's (`C-d`: line 7, where `gt` then
/// lands on 12), both measured with `scripts/oracle/`.
#[test]
fn the_offscreen_keys_page_from_the_frame_the_loop_draws() {
    let text: String = (1..=200).map(|i| format!("line {i}\n")).collect();
    let (w, h) = (80u16, 24u16);
    let editor_for = |keymap: &str| {
        let mut editor = Editor::new();
        editor.execute(":syntax text").unwrap();
        editor.replace_everything(&text);
        editor.execute(&format!(":keymap {keymap}")).unwrap();
        editor
    };
    let config = Config::default();
    crate::theme::settle(&config, None);
    let top = |editor: &Editor, seats: &Seats| {
        let (a, _) = seats[editor.live_pane()].drawn_span.expect("a frame");
        editor.current_buffer().rope().char_to_line(a) + 1
    };
    for (keymap, key, want) in [("vim", Key::Ctrl('f'), 21), ("helix", Key::Ctrl('d'), 7)] {
        // As the loop steps.
        let mut editor = editor_for(keymap);
        let mut ime = ImeSession::new(Scheme::LINGMING, vec![]);
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        let mut seats = Seats::default();
        let mut frame = |editor: &mut Editor, ime: &mut ImeSession, seats: &mut Seats| {
            measure_for_the_keys(editor, &config, ime, w, h, seats);
            fit_the_page(ime, editor, &config, w, h);
            terminal
                .draw(|f| draw(f, editor, &config, ime, seats, Pages::default()))
                .unwrap();
            if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
                editor.set_page_span(a, b);
            }
        };
        frame(&mut editor, &mut ime, &mut seats);
        editor.on_key(key);
        frame(&mut editor, &mut ime, &mut seats);
        let looped = (top(&editor, &seats), editor.cursor_line());
        // As `--shot --keys` steps.
        let mut editor = editor_for(keymap);
        let mut ime = ImeSession::new(Scheme::LINGMING, vec![]);
        let mut screen = Offscreen::new(w, h);
        screen.between_keys(&mut editor, &config, &mut ime, Pages::default());
        editor.on_key(key);
        let picture = screen.shot(&mut editor, &config, &mut ime, Form::Text, Pages::default());
        let shot = (top(&editor, &screen.seats), editor.cursor_line());
        assert_eq!(
            shot, looped,
            "{keymap}: --shot and the loop see different pages"
        );
        assert_eq!(looped.0, want, "{keymap}: the top line nvim and helix show");
        let first: usize = picture
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            first, want,
            "{keymap}: the picture starts where the page does\n{picture}"
        );
    }
}

/// Where vim's keys leave the cursor and the page, for
/// `scripts/oracle/view_sweep.py` to hold against nvim. Does nothing
/// unless `PROBE` names a file of `lines height scrolloff keys` rows; it
/// writes `line column top` per row beside it. A frame is drawn between
/// keys, as the loop draws one, because paging reads the last page.
/// `PROBE_KEYMAP=helix` runs the keys under helix's keymap, and
/// `PROBE_NOEOL` drops the file's closing newline.
#[test]
fn vim_view_probe() {
    let Ok(file) = std::env::var("PROBE") else {
        return;
    };
    let mut report = String::new();
    for row in std::fs::read_to_string(&file).unwrap().lines() {
        let mut parts = row.splitn(4, ' ');
        let n: usize = parts.next().unwrap().parse().unwrap();
        let h: u16 = parts.next().unwrap().parse().unwrap();
        let so: usize = parts.next().unwrap().parse().unwrap();
        let ks = parts.next().unwrap();
        let mut editor = Editor::new();
        editor.execute(":syntax text").unwrap();
        let mut text: String = (1..=n).map(|i| format!("line {i}\n")).collect();
        if std::env::var("PROBE_NOEOL").is_ok() {
            text.pop();
        }
        editor.replace_everything(&text);
        let keymap = std::env::var("PROBE_KEYMAP").unwrap_or_else(|_| "vim".into());
        editor.execute(&format!(":keymap {keymap}")).unwrap();
        let mut config = Config::default();
        if std::env::var("PROBE_GUTTER").is_err() {
            config.editor.line_numbers = yumete_config::LineNumbers::None;
        }
        config.editor.command_line = false;
        config.editor.scrolloff = so;
        crate::theme::settle(&config, None);
        let mut seats = Seats::default();
        editor.set_page(h as usize, 58);
        // The width rows fold at, as `fit_the_page` gives the loop: the
        // sixty columns nvim gets, with no gutter.
        editor.set_wrap_width(60);
        let frame = |editor: &mut Editor, seats: &mut Seats| {
            caret_over_time(editor, &config, seats, 60, h + 1);
            if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
                editor.set_page_span(a, b);
            }
        };
        frame(&mut editor, &mut seats);
        let mut it = ks.chars();
        while let Some(c) = it.next() {
            let key = match c {
                '<' => {
                    let name: String = it.by_ref().take_while(|&c| c != '>').collect();
                    match name.as_str() {
                        "Esc" => Key::Esc,
                        n => Key::Ctrl(n.chars().nth(2).unwrap()),
                    }
                }
                c => Key::Char(c),
            };
            editor.on_key(key);
            frame(&mut editor, &mut seats);
        }
        let top = seats[editor.live_pane()].drawn_span.map_or(0, |(a, _)| {
            editor.current_buffer().rope().char_to_line(a) + 1
        });
        report.push_str(&format!(
            "{} {} {}\n",
            editor.cursor_line() + 1,
            editor.cursor_column() + 1,
            top
        ));
    }
    std::fs::write(format!("{file}.out"), report).unwrap();
}

/// **A short window pages with less overlap, and `C-b` at the top still
/// keeps scrolloff** (nvim 0.12, measured with
/// `scripts/oracle/view_sweep.py`): `get_scroll_overlap` keeps two lines
/// from five rows up, one at four and none below that; `cursor_correct`
/// runs after a `C-b` that had nothing to scroll.
#[test]
fn under_vim_a_short_window_pages_with_less_overlap() {
    let after = |height: u16, so: usize, start: usize, keys: &[Key]| {
        let mut editor = Editor::new();
        editor.execute(":syntax text").unwrap();
        editor.replace_everything(&(1..=100).map(|n| format!("line {n}\n")).collect::<String>());
        editor.execute(":keymap vim").unwrap();
        let mut config = Config::default();
        config.editor.line_numbers = yumete_config::LineNumbers::None;
        config.editor.command_line = false;
        config.editor.scrolloff = so;
        crate::theme::settle(&config, None);
        editor.set_page(height as usize, 58);
        let mut seats = Seats::default();
        let frame = |editor: &mut Editor, seats: &mut Seats| {
            caret_over_time(editor, &config, seats, 60, height + 1);
            if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
                editor.set_page_span(a, b);
            }
        };
        frame(&mut editor, &mut seats);
        let goto = format!("{start}G")
            .chars()
            .map(Key::Char)
            .collect::<Vec<_>>();
        for &key in goto.iter().chain(keys) {
            editor.on_key(key);
            frame(&mut editor, &mut seats);
        }
        let top = seats[editor.live_pane()]
            .drawn_span
            .map(|(a, _)| editor.current_buffer().rope().char_to_line(a) + 1);
        (editor.cursor_line() + 1, top)
    };
    let f = Key::Ctrl('f');
    let b = Key::Ctrl('b');
    assert_eq!(
        after(3, 0, 1, &[f, f]),
        (7, Some(7)),
        "three rows: no overlap"
    );
    assert_eq!(after(4, 0, 1, &[f, f]), (7, Some(7)), "four rows: one line");
    assert_eq!(
        after(5, 0, 1, &[f, f]),
        (7, Some(7)),
        "five rows: two lines"
    );
    assert_eq!(after(4, 0, 50, &[b]), (49, Some(46)));
    assert_eq!(after(8, 5, 5, &[b]), (4, Some(1)), "pulled in by scrolloff");
    assert_eq!(after(8, 5, 3, &[b]), (3, Some(1)));
    assert_eq!(after(8, 0, 5, &[b]), (5, Some(1)), "no scrolloff, no pull");
}

/// **helix's `C-f` `C-b` `PgDn` `PgUp` scroll the view a whole height and
/// leave the cursor, pushed in by scrolloff** (`commands.rs` `page_down`:
/// `scroll` without `sync_cursor`). Measured in hx 25.07.1 in a pty, 200
/// lines at 80x24 (22 rows of text, scrolloff 5): `C-f` shows lines 23–44
/// with the cursor on 28; `C-f C-f C-b` leaves it on 39. A frame is drawn
/// between keys, as the loop draws one: a page reads the last page drawn.
#[test]
fn under_helix_a_page_scrolls_the_view_and_leaves_the_cursor() {
    let after = |keys: &[Key]| {
        let mut editor = Editor::new();
        editor.execute(":syntax text").unwrap();
        editor.replace_everything(&(1..=200).map(|n| format!("line {n}\n")).collect::<String>());
        let mut config = Config::default();
        config.editor.line_numbers = yumete_config::LineNumbers::None;
        config.editor.command_line = false;
        crate::theme::settle(&config, None);
        editor.set_page(22, 58);
        editor.set_wrap_width(60);
        let mut seats = Seats::default();
        let frame = |editor: &mut Editor, seats: &mut Seats| {
            caret_over_time(editor, &config, seats, 60, 23);
            if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
                editor.set_page_span(a, b);
            }
        };
        frame(&mut editor, &mut seats);
        for &key in keys {
            editor.on_key(key);
            frame(&mut editor, &mut seats);
        }
        let top = seats[editor.live_pane()]
            .drawn_span
            .map(|(a, _)| editor.current_buffer().rope().char_to_line(a) + 1);
        (editor.cursor_line() + 1, top)
    };
    let (f, b) = (Key::Ctrl('f'), Key::Ctrl('b'));
    assert_eq!(after(&[f]), (28, Some(23)), "hx: lines 23–44, cursor 28");
    assert_eq!(
        after(&[f, f, b]),
        (39, Some(23)),
        "hx: C-f C-f C-b, cursor 39"
    );
    assert_eq!(
        after(&[Key::PageDown, Key::PageDown, Key::PageUp]),
        (39, Some(23)),
        "hx: PgDn PgDn PgUp"
    );
}

/// **A `C-f` that leaves the last line at the top takes the cursor to
/// its end** when scrolloff is at least half an even window (nvim 0.12,
/// measured with `scripts/oracle/view_sweep.py`): nvim's
/// `cursor_correct_sms` pushes a cursor on the top line scrolloff rows'
/// worth of columns in, past the end of a short line, and `k` keeps
/// wanting that column.
#[test]
fn under_vim_a_page_to_the_last_line_can_take_the_cursor_to_its_end() {
    let after = |height: u16, so: usize, keys: &str| {
        let mut editor = Editor::new();
        editor.execute(":syntax text").unwrap();
        editor.replace_everything(&(1..=200).map(|n| format!("line {n}\n")).collect::<String>());
        editor.execute(":keymap vim").unwrap();
        let mut config = Config::default();
        config.editor.line_numbers = yumete_config::LineNumbers::None;
        config.editor.command_line = false;
        config.editor.scrolloff = so;
        crate::theme::settle(&config, None);
        editor.set_page(height as usize, 58);
        editor.set_wrap_width(60);
        let mut seats = Seats::default();
        let frame = |editor: &mut Editor, seats: &mut Seats| {
            caret_over_time(editor, &config, seats, 60, height + 1);
            if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
                editor.set_page_span(a, b);
            }
        };
        frame(&mut editor, &mut seats);
        for key in keys.chars().map(|c| {
            if c == 'F' {
                Key::Ctrl('f')
            } else {
                Key::Char(c)
            }
        }) {
            editor.on_key(key);
            frame(&mut editor, &mut seats);
        }
        (editor.cursor_line() + 1, editor.cursor_column() + 1)
    };
    assert_eq!(after(6, 5, "200GF"), (200, 8), "the line's end");
    assert_eq!(after(6, 5, "200GFk"), (199, 8), "still wanted");
    assert_eq!(after(8, 5, "196G4lF"), (200, 8));
    assert_eq!(after(4, 2, "200GF"), (200, 8), "scrolloff half the window");
    assert_eq!(after(4, 1, "200GF"), (200, 1), "less than half");
    assert_eq!(after(5, 5, "200GF"), (200, 1), "an odd window");
    assert_eq!(after(6, 5, "50F"), (200, 8), "a count");
    assert_eq!(after(6, 5, "100GF"), (104, 1), "not on the top line");
}

/// **helix centres a search hit off the page; a goto scrolls as little
/// as scrolloff allows** (hx 25.07.1: `ensure_cursor_in_view`
/// for `gg` `G` `:N`, `ensure_cursor_in_view_center` for a search).
#[test]
fn under_helix_a_search_centres_and_a_goto_scrolls_as_little_as_it_can() {
    let mut editor = editor_with(&(1..=60).map(|n| format!("第{n}行。\n")).collect::<String>());
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.command_line = false;
    // 13 terminal rows: twelve of page and the status line, so the last
    // row of the page is 11 and the middle of it is 5.
    let rows = 13u16;
    let (middle, so) = (5, config.editor.scrolloff as u16);
    assert_eq!(so, 5);
    let mut seats = Seats::default();

    // `:30` below the page: scrolloff rows up from the bottom.
    editor.execute(":30").unwrap();
    let caret = caret_over_time(&editor, &config, &mut seats, 30, rows);
    assert_eq!(caret.map(|p| p.y), Some(11 - so), "a goto below");

    // A search hit off the page lands in the middle, either way.
    editor.execute(":table-find 第55行").unwrap();
    let caret = caret_over_time(&editor, &config, &mut seats, 30, rows);
    assert_eq!(caret.map(|p| p.y), Some(middle), "forwards");
    editor.execute(":table-find 第9行").unwrap();
    let caret = caret_over_time(&editor, &config, &mut seats, 30, rows);
    assert_eq!(caret.map(|p| p.y), Some(middle), "and backwards");

    // `:30` then `:20` above the page: scrolloff rows down from the top.
    editor.execute(":30").unwrap();
    caret_over_time(&editor, &config, &mut seats, 30, rows);
    editor.execute(":20").unwrap();
    let caret = caret_over_time(&editor, &config, &mut seats, 30, rows);
    assert_eq!(caret.map(|p| p.y), Some(so), "a goto above");

    // `j` from there is a step: it moves one row.
    editor.on_key(Key::Char('j'));
    let caret = caret_over_time(&editor, &config, &mut seats, 30, rows);
    assert_eq!(caret.map(|p| p.y), Some(so + 1), "a step");

    // `C-o` back to line 30, off the page, is centred.
    editor.on_key(Key::Ctrl('o'));
    assert_eq!(editor.cursor_line(), 29);
    let caret = caret_over_time(&editor, &config, &mut seats, 30, rows);
    assert_eq!(caret.map(|p| p.y), Some(middle), "the jump list");
}

/// **vim's page never goes past the file's end for a jump** (nvim):
/// `G` fills the page down to the last line, and `L` lands where
/// it is without moving the page.
#[test]
fn under_vim_a_jump_to_the_end_fills_the_page() {
    let mut editor = editor_with(&(1..=60).map(|n| format!("第{n}行。\n")).collect::<String>());
    editor.execute(":keymap vim").unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.command_line = false;
    let rows = 13u16;
    let mut seats = Seats::default();
    let caret = caret_over_time(&editor, &config, &mut seats, 30, rows);
    assert_eq!(caret.map(|p| p.y), Some(0));
    // The page the frame drew, as the loop tells the editor after it.
    let twelve = editor.current_buffer().rope().line_to_char(12);
    editor.set_page_span(0, twelve);
    editor.on_key(Key::Char('L'));
    let caret = caret_over_time(&editor, &config, &mut seats, 30, rows);
    assert_eq!(
        caret.map(|p| p.y),
        Some(11 - config.editor.scrolloff as u16),
        "L keeps the page"
    );
    editor.on_key(Key::Char('G'));
    let caret = caret_over_time(&editor, &config, &mut seats, 30, rows);
    assert_eq!(
        caret.map(|p| p.y),
        Some(11),
        "the last line on the last row"
    );
}

/// **A scrolloff over half the window pins vim's cursor to the upper
/// middle row** (nvim, six rows, scrolloff 5): `j` and `k`
/// mid-file stay on the third row; from the top of the file the cursor
/// walks to the fourth before the page moves, and at the end the page
/// stops at the last line.
#[test]
fn under_vim_a_big_scrolloff_pins_the_cursor_to_the_middle() {
    let mut editor = editor_with(&(1..=100).map(|n| format!("line {n}\n")).collect::<String>());
    editor.execute(":keymap vim").unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.command_line = false;
    config.editor.scrolloff = 5;
    crate::theme::settle(&config, None);
    let rows = 7u16;
    let mut seats = Seats::default();
    let mut row_after = |editor: &mut Editor, keys: &str| {
        let mut y = 0;
        for c in keys.chars() {
            editor.on_key(Key::Char(c));
            y = caret_over_time(editor, &config, &mut seats, 30, rows).map_or(0, |p| p.y);
            if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
                editor.set_page_span(a, b);
            }
        }
        y
    };
    assert_eq!(
        row_after(&mut editor, "jjj"),
        3,
        "line 4: the fourth row, the page still"
    );
    assert_eq!(row_after(&mut editor, "j"), 2, "line 5: the third");
    assert_eq!(row_after(&mut editor, "50G"), 2);
    assert_eq!(row_after(&mut editor, "j"), 2, "j mid-file");
    assert_eq!(row_after(&mut editor, "k"), 2, "k mid-file");
    assert_eq!(row_after(&mut editor, "G"), 5, "G: the last row");
    assert_eq!(row_after(&mut editor, "kk"), 3, "the page stops at the end");
}

/// A block's ground is painted to the edge of the page even on a row whose
/// width the editor and ratatui disagree about.
///
/// `▓` and `—` are East-Asian *ambiguous*: two cells to an editor set up
/// for 漢字 prose, one to ratatui, which lays every span out with the Latin
/// widths and has no CJK setting. A fill sized by subtracting the editor's
/// width from the page's would stop the ground of a fenced line with
/// eleven `▓` in it eleven cells short of the right edge — visible in the
/// manual's own `:view-wrap` example.
#[test]
fn a_blocks_ground_reaches_the_edge_whatever_the_widths_say() {
    let mut editor = editor_with("前一段。\n\n```\n那年冬天。   ▓▓▓▓▓▓\n雪——一直下。\n```\n");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    // A fence has no ground of its own since #449 — 品色 says what it is
    // and the ``` says where it ends. This is about the *width* of a
    // ground, so it asks for one.
    config.theme.fill = true;
    let buffer = render(&editor, &config, 40, 8);
    let band = ink(&config).at(yumete_config::rung::BAND);
    // Rows 2–5 are the fence and what is inside it.
    for y in 2..=5 {
        let last = buffer.area.width - 1;
        assert_eq!(
            buffer[(last, y)].style().bg,
            Some(band),
            "row {y} of the fence is grounded to the last column",
        );
    }
}

#[test]
fn every_cell_of_the_frame_is_painted() {
    // The black-hole-in-light-mode bug, three times over: a rectangle
    // handed out and not painted shows the terminal's own ground. This is
    // the assertion that keeps it gone.
    //
    // Warning: **`空格 e` opens the explorer, and that is the point of it being
    // here**: a sweep over every rectangle wants a picker among them, and
    // a picker's own ring can pass a ground with no colour in it (#387).
    // Leave the keys.
    let mut editor = editor_with("那年冬天很冷。\n第二行\n第三行");
    let config = Config::default();
    let ink = ink(&config);
    for (w, h) in [(9u16, 12u16), (10, 12), (12, 5), (40, 10), (80, 24)] {
        for sidebar in [false, true] {
            if sidebar {
                editor.execute("open .").ok();
                editor.on_key(Key::Char(' '));
                editor.on_key(Key::Char('e'));
            }
            let buffer = render(&editor, &config, w, h);
            for y in 0..h {
                // Walked by display width: the second half of a wide glyph
                // is ratatui's own — it resets that cell and then never
                // sends it, because the glyph covers both columns.
                let mut x = 0;
                while x < w {
                    let cell = &buffer[(x, y)];
                    let bg = cell.style().bg;
                    assert!(
                        bg.is_some() && bg != Some(ratatui::style::Color::Reset),
                        "{w}x{h} sidebar={sidebar}: ({x},{y}) shows the terminal's own                              ground — a light page over a dark terminal has a hole there"
                    );
                    x += grapheme_width(cell.symbol()).max(1) as u16;
                }
            }
        }
    }
    let _ = ink;
}

#[test]
fn the_other_half_draws_the_file_its_caption_names() {
    // #281. The other work area keeps a *buffer id*, and the caption on the
    // divider prints that buffer's name — but the text under it came off
    // whichever file the keys happen to be in. Open the split on 乙, walk
    // the live half back to 甲, and the page said 甲 twice under two
    // different names.
    let dir = tmp().join(format!("yumete-281-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("jia.md"), "甲甲甲\n").unwrap();
    std::fs::write(dir.join("yi.md"), "乙乙乙\n").unwrap();
    let mut editor = Editor::new();
    editor
        .execute(&format!(":open {}", dir.join("jia.md").display()))
        .unwrap();
    editor
        .execute(&format!(":open {}", dir.join("yi.md").display()))
        .unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;

    // The split opens where you are standing: on 乙。Warning: **開它的是 `空格 2`
    // 而不是 `空格 w`**：`w` 走的是開着的區，點名的那一個纔開。
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('w'));
    editor.on_key(Key::Char('s'));
    assert!(editor.other_pane().is_some(), "the page is split");
    // Warning: **點名是「開出來**並跳過去**」**，所以要回第一半再往下走。
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('w'));
    editor.on_key(Key::Char('k'));

    // …and then the live half goes back to 甲, leaving the other half
    // looking at a file that is not the current one.
    editor
        .execute(":buffer-previous")
        .expect("two buffers to walk between");
    assert_eq!(editor.current_buffer().text(), "甲甲甲\n");

    let buffer = render(&editor, &config, 40, 9);
    let rows: Vec<String> = (0..9)
        .map(|y| row_text(&buffer, y).trim_end().to_string())
        .collect();
    // The upper window's own status line is the boundary; the lower
    // window's line, at the bottom, names 乙 的檔.
    let divider = rows
        .iter()
        .position(|r| r.contains("NOR"))
        .expect("the live window's line");
    assert!(
        rows[divider].contains("jia.md"),
        "the live line names 甲: {:?}",
        rows[divider]
    );
    assert!(
        rows[..divider].iter().any(|r| r == "甲甲甲"),
        "the live half is where the keys are: {rows:?}"
    );
    assert_eq!(
        rows[divider + 1],
        "乙乙乙",
        "and the other half is what it says it is: {rows:?}"
    );
    assert!(
        rows[7].contains("yi.md") && !rows[7].contains("NOR"),
        "the other line names 乙: {rows:?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **第二工作區：一張紙上兩個地方**。
///
/// 四個區是一套坐標，`空格 1`–`4` 一律「開出來**並跳過去**」，回去是
/// `空格 1`——兩個鍵，而換來的是一個說得清的模型。程序自己開一半而不挪鍵
/// （`:diff`、預覽）走的是別的門。
#[test]
fn the_other_work_area_is_a_second_place_on_the_same_page() {
    // 「誰用了卵」 is a question about two places at once, and a jump would
    // take you to one of them so you could not see the other. The second
    // work area answers it as it was asked.
    let mut editor = editor_with("第一行\n第二行\n第三行\n第四行\n");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;

    // One area: the whole page.
    let buffer = render(&editor, &config, 40, 9);
    assert_eq!(row_text(&buffer, 0).trim_end(), "第一行");

    // 空格 2 opens the other one, showing the same place; the divider
    // carries its caption.（開區是點名，`w` 只走開着的。）
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('w'));
    editor.on_key(Key::Char('s'));
    assert!(editor.other_pane().is_some());
    assert_eq!(editor.live_pane(), 1, "點名就過去了");
    let buffer = render(&editor, &config, 40, 9);
    let rows: Vec<String> = (0..9)
        .map(|y| row_text(&buffer, y).trim_end().to_string())
        .collect();
    // The upper window's status line is the boundary, quiet: the keys
    // are below.
    let divider = rows
        .iter()
        .position(|r| r.contains("[scratch]"))
        .expect("the upper window's line");
    assert!(divider > 0 && divider + 1 < 9, "an equal cut: {rows:?}");
    assert!(
        !rows[divider].contains("NOR"),
        "the upper line is the quiet kind: {:?}",
        rows[divider]
    );
    // Both halves show the file.
    assert_eq!(rows[0], "第一行");
    assert_eq!(rows[divider + 1], "第一行");

    // `空格 w` 走一步，兩半都留着——它換的是鍵，不是版面。
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('w'));
    editor.on_key(Key::Char('w'));
    assert_eq!(editor.live_pane(), 0, "走回第一半");
    assert!(editor.other_pane().is_some(), "兩半都還在");
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('w'));
    editor.on_key(Key::Char('w'));
    assert_eq!(editor.live_pane(), 1, "再走一步回到第二半");

    // 空格 Q keeps the half you are standing in.
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('w'));
    editor.on_key(Key::Char('o'));
    assert!(editor.other_pane().is_none());
    assert_eq!(editor.live_pane(), 0);
    let buffer = render(&editor, &config, 40, 9);
    assert!(
        !(0..9).any(|y| row_text(&buffer, y).starts_with('─')),
        "and the rule is gone"
    );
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

/// **一張圖自己說得出該用什麼字體。**
///
/// `--shot --html` 若一個字體都不聲明，就全靠嵌它的那一頁——而在普通的等寬字
/// 體上，一個漢字和一個全角 `ａ` **不是**兩個拉丁字母那麼寬，於是圖上每一列都
/// 錯開。而對不對得齊正是這些圖要給人看的東西：表格的牆、標籤站在它那個字上、
/// 竪排的縱。Warning: 一張在對齊上不可信的圖比沒有圖壞，因為它會被讀成編輯器的毛病
/// （比如 `gw` 的全角標籤）。
///
/// 字體只是第一道：每一格按欄號擺，字體再寬再窄也推不動別的格子，框綫由樣式
/// 表畫、不靠字形（`shot_html`）。所以拿一幀真畫面——空格菜單，有框——驗每一
/// 行的底色剛好鋪滿 `--cols`、框綫字一個不漏地換成了綫。
#[test]
fn a_picture_carries_the_font_that_keeps_its_columns() {
    let mut editor = editor_with("春江潮水連海平，海上明月共潮生。\n");
    editor.on_key(yumete_core::input::Key::Char(' '));
    let html = frame_to_html(
        &mut editor,
        &Config::default(),
        &ImeSession::empty(Scheme::LINGMING),
        60,
        14,
        None,
    );
    let sheet = html.split("</style>").next().unwrap_or_default();
    assert!(sheet.contains("font-family"), "沒有聲明字體：{sheet}");
    assert!(sheet.contains("LXGW WenKai Mono"), "不是文楷等寬：{sheet}");
    // 一條退路都沒有的話，別的機器上會掉到正文字體去。
    assert!(sheet.contains("monospace"), "沒有兜底的等寬：{sheet}");
    shot_html::tests::check(&html);
    assert!(
        html.contains("<i style=\"--x:3;--w:2\">春</i>"),
        "一個漢字佔兩格，按欄號擺"
    );
    assert!(html.contains("class=\"bx\""), "菜單的框是畫出來的綫");
    assert!(!html.contains("-- yumete"), "圖上沒有版本那一行");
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

/// `never` spends every column on writing: the 稿紙 ticks, which buy a cell
/// beside every 縱, have nowhere to go. The gap between 縱 is **not** one of
/// the things it takes — that is `zong_gap`, zero here so the ticks are the
/// whole difference being measured.
/// **窄到放不下八格的時候，一個字都不許丟**。
///
/// Warning: `set_wrap_width` 的 `.max(MIN_WRAP_WIDTH)` 若排在 `.min(available)` 後面，
/// 正文欄不到八格的時候按八格折、只畫得下五格——**中間那幾個字一格都沒畫，也
/// 走不到**（軟折行開着，沒有橫向滾動）。八格的窗口上三十六個字母會丟十二個。
#[test]
fn a_window_too_narrow_to_wrap_in_still_shows_every_character() {
    let config = Config::default();
    let all = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    for width in 8u16..=14 {
        let mut editor = editor_with(&format!("{all}\n"));
        let shot = frame_to_text(
            &mut editor,
            &config,
            &ImeSession::empty(Scheme::LINGMING),
            width,
            24,
            None,
        );
        for c in all.chars() {
            assert!(shot.contains(c), "{width} 欄下 {c} 沒畫出來：\n{shot}");
        }
    }
}

/// **一個分解寫的假名，點不許在畫面上丟掉**。
///
/// 着色的那一段按**字符**切，而分詞給的下標也是字符下標；一個詞的邊界落在基字
/// 和它的組合符號之間，那個符號就自己成了一段，而一段只有一個零寬符號畫不出任
/// 何一格——屏幕上 `が`（か＋U+3099）會成了 `か`，**換了一個字**。
#[test]
fn a_combining_mark_is_never_left_alone_in_its_own_span() {
    /// 一個只在基字和它的組合符號之間斷開的分詞器——真的詞典就是這麼斷的
    /// （下標是**字符**下標，而組合符號自己佔一個字符）。
    struct SplitsClusters;
    impl yumete_cjk::Segmenter for SplitsClusters {
        fn segment(&self, s: &str) -> Vec<(usize, usize)> {
            (0..s.chars().count()).map(|i| (i, i + 1)).collect()
        }
    }

    let config = Config::default();
    for text in ["A\u{304b}\u{3099}B\n", "\u{306f}\u{309a}\n", "e\u{301}x\n"] {
        let mut editor = editor_with(text);
        editor.set_segmenter(Box::new(SplitsClusters));
        editor.execute("word-mark color").unwrap();
        let shot = frame_to_text(
            &mut editor,
            &config,
            &ImeSession::empty(Scheme::LINGMING),
            40,
            8,
            None,
        );
        for c in text.chars().filter(|c| *c != '\n') {
            assert!(shot.contains(c), "{:?} 裏的 {c:?} 沒畫出來：\n{shot}", text);
        }
    }
}

/// **沒有邊欄就沒有地方畫稿紙的點**。
///
/// [`crate::vertical::Metrics::ticks`] 的註釋寫着「Ticks live in the lane;
/// with no lane there is nowhere to rule」，畫的那一句也要問它，不能直接讀配置。
/// 不然 `:view-margin never` 底下點照樣畫，而那時它落腳的那一格**是右邊那一縱
/// 自己的字欄**——人家那裏沒字的時候，點就進了人家的欄。
#[test]
fn with_no_lane_there_is_nowhere_to_rule() {
    let mut editor = editor_with("一二三\n甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉\n春夏秋冬\n");
    let mut config = vertical_config();
    config.editor.paper_ticks = 4;

    // 有邊欄的時候點是在的——不然這條測試驗的是「本來就沒有點」。
    let dense = render_vertical(&mut editor, &config, 30, 14);
    let dots = |b: &ratatui::buffer::Buffer| {
        (0..30u16)
            .flat_map(|x| (0..13u16).map(move |y| (x, y)))
            .filter(|&(x, y)| at(b, x, y) == ".")
            .count()
    };
    assert!(dots(&dense) > 0, "稿紙的點本來就該在");

    editor.execute("view-margin never").unwrap();
    let bare = render_vertical(&mut editor, &config, 30, 14);
    assert_eq!(dots(&bare), 0, "沒有邊欄，一個點都不許畫");
}

#[test]
fn no_margin_spends_every_column_on_writing() {
    // More text than the page can hold, so what is measured is how much of
    // it fits.
    let mut editor = editor_with(&"字".repeat(600));
    let mut config = vertical_config();
    config.editor.zong_gap = 0;
    config.editor.paper_ticks = 10;

    // With ticks a 縱 costs three cells: two for the 字 and one for its tick.
    let loose = render_vertical(&mut editor, &config, 40, 14);
    let fits = |b: &ratatui::buffer::Buffer| {
        // The text area only: the status line is inside the window and is
        // not writing, and its message differs between the two renders.
        (0..40u16)
            .flat_map(|x| (0..13u16).map(move |y| (x, y)))
            .filter(|&(x, y)| at(b, x, y) == "字")
            .count()
    };
    let before = fits(&loose);

    // With no margin a 縱 is two cells — one 漢字 — and nothing else is spent.
    editor.execute("view-margin never").unwrap();
    let tight = render_vertical(&mut editor, &config, 40, 14);
    assert!(
        fits(&tight) > before,
        "more of the writing is on the page: {} then {}",
        before,
        fits(&tight)
    );
    // The 稿紙 ticks are gone: that column is the whole point.
    assert!(
        (0..40u16).all(|x| (0..14u16).all(|y| at(&tight, x, y) != ".")),
        "no ticks without a margin"
    );

    // …and it comes back, because a toggle that does not is not one.
    editor.execute("view-margin dense").unwrap();
    let loose = render_vertical(&mut editor, &config, 40, 14);
    assert_eq!(fits(&loose), before, "back to where it was");
}

/// 竪排的號碼是**兩位一行**的，而隔一縱換一檔把它們分開（#512）。
///
/// Warning: 不是一位一行。密排時 `119` `118` 會讀成 `11` `11` 疊着 `9` `8`——
/// 這個理由成立，而解法是把**鄰居**分開，不必把號碼拉長。
#[test]
fn a_zong_number_is_two_digits_to_a_row_and_its_neighbour_is_a_rung_back() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    for i in 0..125 {
        for c in format!("{i}").chars() {
            editor.on_key(Key::Char(c));
        }
        editor.on_key(Key::Enter);
    }
    editor.on_key(Key::Esc);
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    editor.execute("view-margin never").unwrap();
    editor.execute("1").unwrap();
    let buffer = render_vertical(&mut editor, &config, 40, 16);

    // 126 lines: three digits, so **two** header rows, not three — and the
    // numbers sit on the bottom one, the row against the text.
    let rightmost = 40 - 1;
    let head = 1u16;
    let numbers: String = (0..40u16).map(|x| at(&buffer, x, head)).collect();
    assert!(
        numbers.ends_with("1110 9 8 7 6 5 4 3 2 1"),
        "20 down to 1, two digits to a row: {numbers:?}"
    );
    assert_eq!(at(&buffer, rightmost, 0), " ", "the row above is blank");

    // 縱 12 is 「12」 — both cells of one slot, one row.
    let x12 = rightmost - 11 * 2;
    let pair = format!("{}{}", at(&buffer, x12 - 1, head), at(&buffer, x12, head));
    assert_eq!(pair, "12", "two digits, one row: {pair:?}");

    // …and 11 beside it is drawn a rung back, or the two would read as one
    // run of four digits.
    let ink11 = buffer[(rightmost - 10 * 2, head)].style().fg;
    let ink12 = buffer[(x12, head)].style().fg;
    assert_ne!(
        ink11, ink12,
        "neighbouring numbers are told apart by colour"
    );
}

#[test]
fn a_vertical_page_is_ruled_like_稿紙() {
    let mut editor = editor_with(&"字".repeat(24));
    let mut config = vertical_config();
    config.editor.paper_ticks = 10;
    let buffer = render_vertical(&mut editor, &config, 20, 14);

    // Ruling the page gives every 縱 a margin — the rightmost included, which
    // otherwise sits flush against the edge — so the page steps in a column.
    // The first 縱 is the rightmost, so look from the right edge inward.
    let x = (0..20)
        .rev()
        .find(|&x| at(&buffer, x, 0) == "字")
        .expect("the 縱");
    assert_eq!(x, 17, "the page made room for the rule");
    // A tick at the tenth character down, and nowhere in between.
    assert_eq!(at(&buffer, x + 2, 9), ".", "the tenth 字");
    assert_eq!(at(&buffer, x + 2, 4).trim(), "", "and not the fifth");
}

#[test]
fn the_insert_caret_does_not_paint_out_a_half_width_character() {
    // A digit hangs against the slot's right edge. Asking only the left
    // cell whether the slot is blank says yes, and the caret's ideographic
    // space then covers the digit — which is what "I typed 1 and got a
    // space, and the 1 appeared only when I typed the next character"
    // looks like from the writing end.
    let mut editor = editor_with("輸入法");
    editor.on_key(Key::Char('A')); // insert at the end of the line
    editor.on_key(Key::Char('1'));
    let config = vertical_config();
    let buffer = render_vertical(&mut editor, &config, 30, 12);

    let found = (0..30)
        .flat_map(|x| (0..12).map(move |y| (x, y)))
        .any(|(x, y)| at(&buffer, x, y) == "1");
    assert!(found, "the digit was painted over by the caret");
}

/// **縱中橫裏，反白的是光標那一個字，不是整組**。
///
/// 整組反白就看不清光標位置，按 j/k 調整時沒有任何反饋，一直按 j 時光標像是
/// 卡在詞裏不動。`1997` 是四個落腳點，四幀要各不相同。
#[test]
fn the_caret_inside_a_緃中横_group_marks_one_character() {
    let mut config = vertical_config();
    config.editor.tatechuyoko = 4;
    let reversed = |buf: &ratatui::buffer::Buffer, w: u16, h: u16| -> Vec<(u16, u16, String)> {
        (0..w)
            .flat_map(|x| (0..h).map(move |y| (x, y)))
            .filter(|&(x, y)| blocked(buf, x, y, ink(&config)))
            .map(|(x, y)| (x, y, buf[(x, y)].symbol().to_string()))
            .collect()
    };
    // 光標逐個走過 `1`、`9`、`9`、`7`：每一步反白一格，而且是**不同的**一格。
    let mut seen: Vec<(u16, u16, String)> = Vec::new();
    for (n, want) in [(3usize, "1"), (4, "9"), (5, "9"), (6, "7")] {
        let mut editor = editor_with("那是 1997 年的事");
        // 走字用方向鍵：`Down` 在竪排下永遠是「縱裏往下一個字」。
        editor.set_layout(WritingLayout::Vertical);
        // Warning: **這一格是 `settings.rs` 推進來的，測試裏要自己撥**——不撥
        // 的話 `1997` 一個數字一格，根本不成組，這一條就什麼都沒驗到。
        editor.set_tatechuyoko(config.editor.tatechuyoko);
        for _ in 0..n {
            editor.on_key(Key::Down);
        }
        let buffer = render_vertical(&mut editor, &config, 52, 12);
        let marked = reversed(&buffer, 52, 12);
        assert_eq!(marked.len(), 1, "l×{n}：只反白一格，{marked:?}");
        assert_eq!(marked[0].2, want, "l×{n}");
        assert!(
            !seen.contains(&marked[0]),
            "l×{n}：和前一步是同一格，等於沒反饋"
        );
        seen.push(marked[0].clone());
    }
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
fn the_pane_holding_the_keys_says_how_to_give_them_back() {
    let dir = tmp().join(format!("yumete-hint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ch01.md"), "").unwrap();

    let mut editor = editor_with("那年冬天");
    let config = Config::default();
    editor.open_sidebar_at(&dir);
    let buffer = render(&editor, &config, 80, 12);
    // The keys go on the row below, so the status line can go on saying
    // which file you are in and where in it you are.
    let hint = command_line(&buffer);
    assert!(hint.contains(&say!("hint.sidebar")), "{hint:?}");
    // 那一格寫的是 `\u{2423}w`（空格記號＋w），`C-w` 不印在屏幕上——同一件事
    // 兩種按法，而這一行是硬砍的。
    assert!(hint.contains("\u{2423}w"), "how to get back: {hint:?}");
    let status = status_line(&buffer);
    assert!(
        status.contains("[scratch]"),
        "still says the file: {status:?}"
    );

    // With the keys back in the text it says what it always said.
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('w'));
    let buffer = render(&editor, &config, 80, 12);
    let status = status_line(&buffer);
    assert!(status.contains("NOR  "), "{status:?}");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_sidebar_takes_its_columns_off_the_page() {
    let dir = tmp().join(format!("yumete-side-tui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::write(dir.join("notes.md"), "").unwrap();
    let mut editor = editor_with("那年冬天");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);

    // Without it, the text starts at the left edge.
    let plain = render_with(&editor, &config, no_ime(), 60, 12);
    assert_eq!(at(&plain, 0, 0), "那");

    // Rooted explicitly rather than at the process's directory, which the
    // other tests share.
    editor.open_sidebar_at(&dir);
    let buffer = render_with(&editor, &config, no_ime(), 60, 12);
    let text = page_text(&buffer);
    assert!(text.contains("卷一"), "the tree: {text:?}");
    assert!(text.contains("notes.md"), "{text:?}");
    // A rule at its right edge, and the page begins after it — not under it.
    // 60 欄窗口，出廠 3/10 ＝ 18 欄，裏面那一堵在第 17 欄上。
    assert!(is_rule(&buffer, 17, 3));
    assert_eq!(at(&buffer, 18, 0), "那", "the text moved over, not under");

    std::fs::remove_dir_all(&dir).ok();
}

/// **哪一欄拿着鍵，框自己說**：`空格 s` 切換之後要看得出焦點在哪一欄。
///
/// 有焦點的那一圈是**雙線＋金色**，沒有的是細線。所以這裏問的是**墨色**，
/// 不是底色，也不是字形。
#[test]
fn the_rule_says_which_sidebar_has_the_keys() {
    let config = Config::default();
    let gold = ink(&config).gold();
    let mut editor = editor_with("那年冬天");
    // 左大綱、右字典——出廠 `sides` 把這兩個分在兩邊。
    // （字典在 `空格 N`，`d`/`D` 給診斷；大綱沒有鍵：`空格 s` 是 helix 的
    // 符號挑選器，大綱走 `:sidebar-outline`。）
    editor.execute(":sidebar-outline").unwrap();
    for key in " N".chars() {
        editor.on_key(Key::Char(key));
    }
    // 一欄兩堵牆，兩欄就是四堵。問正文那一行：上下兩條邊有焦點時整條是金的。
    let walls = |buffer: &ratatui::buffer::Buffer| -> Vec<bool> {
        (0..80)
            .filter(|&x| is_rule(buffer, x, 1))
            .map(|x| buffer[(x, 1)].style().fg == Some(gold))
            .collect()
    };
    // Warning: **`空格 N` 不收鍵**，所以鍵還在大綱
    // 那一欄裏——左邊。右邊那一扇是開着的，只是沒人在裏面。
    let buffer = render(&editor, &config, 80, 10);
    assert_eq!(
        walls(&buffer),
        [true, true, false, false],
        "字典開在右邊而鍵沒跟過去，金的還是左邊那兩堵"
    );

    // 走到右欄，金的就換過去——問的是「誰拿着鍵」，不是「誰剛開」。
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('w'));
    let buffer = render(&editor, &config, 80, 10);
    assert_eq!(walls(&buffer), [false, false, true, true], "走進右欄");

    // `C-w` 回正文，四堵都是細線。
    //
    // Warning: **一下就到，不是兩下**：開着的是 ①正文 ③左欄 ④右欄，
    // 而 `C-w` 走的是**號碼的次序**——④ 的下一個是 ①。按屏幕排（左欄
    // → 正文 → 右欄）的話，從右欄要走兩下。
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('w'));
    let buffer = render(&editor, &config, 80, 10);
    assert_eq!(walls(&buffer), [false; 4], "鍵在正文裏，誰都不金");
}

/// The text of each window of a two-window frame, cut at the divider
/// that stands in the same column on every text row.
fn two_halves(buffer: &ratatui::buffer::Buffer) -> (String, String) {
    let rows = buffer.area.height.saturating_sub(3);
    let at = (0..buffer.area.width)
        .find(|&x| (0..rows).all(|y| buffer[(x, y + 1)].symbol() == "\u{2502}"))
        .expect("a divider") as usize;
    let mut left = String::new();
    let mut right = String::new();
    for y in 0..rows {
        let row: Vec<&str> = (0..buffer.area.width)
            .map(|x| buffer[(x, y + 1)].symbol())
            .collect();
        left.push_str(&row[..at].concat());
        left.push('\n');
        right.push_str(&row[at + 1..].concat());
        right.push('\n');
    }
    (left, right)
}

/// **A csv window keeps its grid when the keys leave it** — to a page
/// or to another csv — and a page beside a grid carries none of it: no
/// column-number ruler, no cells padded out to the live table's widths.
#[test]
fn a_csv_window_is_drawn_as_its_grid_without_the_keys() {
    let dir = tmp().join(format!("yumete-grid-windows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("list.csv"),
        "name,qty,note\napple,3,red fruit\npear,12,green\n",
    )
    .unwrap();
    std::fs::write(dir.join("b.csv"), "city,pop\nOslo,700\nRome,2800\n").unwrap();
    std::fs::write(
        dir.join("notes.txt"),
        "Some prose here.\nSecond line of text.\n",
    )
    .unwrap();
    let config = Config::default();
    let beside = |other: &str| {
        let mut editor = Editor::new();
        editor.open_file(dir.join("list.csv")).unwrap();
        editor.on_key(Key::Ctrl('w'));
        editor.on_key(Key::Char('v'));
        editor
            .execute(&format!(":e {}", dir.join(other).display()))
            .unwrap();
        editor
    };

    let mut editor = beside("b.csv");
    let (left, right) = two_halves(&render(&editor, &config, 100, 12));
    assert!(
        left.contains("\u{2506}apple\u{2506}3  \u{2506}"),
        "the left window is its own grid:\n{left}"
    );
    assert!(!left.contains("apple,"), "not the source:\n{left}");
    assert!(right.contains("\u{2506}Oslo\u{2506}"), "{right}");
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('w'));
    let (left, right) = two_halves(&render(&editor, &config, 100, 12));
    assert!(left.contains("\u{2506}apple\u{2506}"), "{left}");
    assert!(
        right.contains("\u{2506}Oslo\u{2506}700 \u{2506}"),
        "and so is the right one:\n{right}"
    );

    let mut editor = beside("notes.txt");
    let (left, right) = two_halves(&render(&editor, &config, 100, 12));
    assert!(left.contains("\u{2506}apple\u{2506}"), "{left}");
    assert!(right.contains("Some prose here."), "{right}");
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('w'));
    let (_, right) = two_halves(&render(&editor, &config, 100, 12));
    assert!(
        right.contains("Some prose here."),
        "the page is drawn as written:\n{right}"
    );
    assert!(!right.contains('\u{2506}'), "with no grid in it:\n{right}");
    assert!(
        right.lines().next().unwrap_or("").contains("Some prose"),
        "and no ruler over it:\n{right}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **Two windows on one long csv scroll on their own**: each is drawn
/// around its own row.
#[test]
fn two_windows_on_one_csv_scroll_on_their_own() {
    let dir = tmp().join(format!("yumete-grid-scroll-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("key,value\n");
    for n in 1..=60 {
        text.push_str(&format!("row{n},v{n}\n"));
    }
    std::fs::write(dir.join("long.csv"), text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(dir.join("long.csv")).unwrap();
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('v'));
    for c in "50j".chars() {
        editor.on_key(Key::Char(c));
    }
    let (left, right) = two_halves(&render(&editor, &Config::default(), 100, 12));
    assert!(
        right.contains("row51"),
        "the right window at its row:\n{right}"
    );
    assert!(
        left.contains("row1\u{2506}") && !left.contains("row51"),
        "the left one at its own:\n{left}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A 字根 takes the two cells it is drawn in**.
///
/// Annex #11 calls the private-use area Ambiguous, so the width crate
/// — and ratatui with it — gives it one cell; but every glyph in the font
/// that carries 宇浩's 字根 (Yuniversus.ttf, 1000 units each) is full
/// width, so the ink would paint over whatever stood in the next cell.
///
/// The row below is the whole of it: a 字根 has to leave the same cells
/// blank that a 漢字 in its place would.
#[test]
fn a_private_use_character_is_drawn_two_cells_wide() {
    let cells = |text: &str| -> Vec<String> {
        let editor = editor_with(text);
        let buffer = render(&editor, &Config::default(), 24, 4);
        (0..8)
            .map(|x| buffer[(x, 0)].symbol().to_string())
            .collect()
    };
    let han = cells("A\u{4e00}B");
    let root = cells("A\u{e000}B");
    assert_eq!(han[5], " ", "a 漢字 leaves its second cell blank: {han:?}");
    assert_eq!(han[6], "B", "{han:?}");
    assert_eq!(root[5], " ", "and so does a 字根: {root:?}");
    assert_eq!(root[6], "B", "{root:?}");
}

/// **竪排插入態：線在邊界上，光標在字上**。
///
/// 在「餅」上按 `i`，光標應該在「餅」上：終端會在光標的位置畫 inline preedit，
/// 光標若在下一個字上就把它蓋住了。The rule and the anchor want different
/// cells, so the rule is painted and the terminal's cursor is left on the
/// character the text will appear at.
#[test]
fn the_vertical_insert_rule_sits_above_the_character_the_caret_is_on() {
    let mut editor = editor_with("雞蛋餅");
    // Warning: **Turn the page first.** `render_vertical_caret` sets the layout
    // when it draws, and `j` on a page that is still across moves by
    // *line* — on a one-line fixture, nowhere at all.
    editor.execute(":vertical").expect("the page turns");
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('i'));
    let config = vertical_config();
    let (buffer, caret) = render_vertical_caret(&mut editor, &config, 20, 8);
    let rows: Vec<String> = (0..8).map(|y| row_text(&buffer, y)).collect();
    let row_of = |c: &str| {
        (0..8u16)
            .find(|&y| rows[y as usize].contains(c))
            .unwrap_or_else(|| panic!("{rows:?}"))
    };
    let (egg, cake) = (row_of("蛋"), row_of("餅"));
    assert_eq!(cake, egg + 1, "餅 is the slot under 蛋: {rows:?}");
    // The rule is an underline on 蛋 — the boundary 餅 will be pushed down
    // from — and it is in the page, so a photograph has it.
    let underlined = |y: u16| {
        (0..20u16).any(|x| {
            buffer[(x, y)]
                .style()
                .add_modifier
                .contains(Modifier::UNDERLINED)
        })
    };
    assert!(underlined(egg), "the rule is on 蛋's slot: {rows:?}");
    assert!(!underlined(cake), "and not on 餅's: {rows:?}");
    // Warning: **而光標那一格在「餅」上**，不在「蛋」上：系統輸入法把 preedit 畫在
    // 光標格上，而文字出現的地方是「餅」。
    let at = caret.expect("insert leaves the terminal a cursor to anchor on");
    assert_eq!(at.y, cake, "the anchor is on 餅: {rows:?}");
}

/// **The block cursor is painted into the page, and is as wide as what it
/// stands on**.
///
/// Painted by the editor, the horizontal block matches the vertical one:
/// its colour and size are under control, and `--shot` captures it.
#[test]
fn the_block_cursor_is_painted_and_covers_what_it_stands_on() {
    let config = Config::default();
    // `ink()` settles the mood first; `Palette::of` on its own panics in a
    // test build (see `theme.rs`).
    let block = ink(&config).reversed(Style::default());
    let under = |text: &str, keys: &[Key], x: u16| {
        let mut editor = editor_with(text);
        for key in keys {
            editor.on_key(*key);
        }
        let buffer = render(&editor, &config, 24, 4);
        let cell = &buffer[(x, 0)];
        cell.bg == block.bg.expect("a ground") && Some(cell.fg) == block.fg
    };
    // Warning: **A wide glyph carries its own second cell.** ratatui resets the
    // cell a wide symbol runs into and the terminal paints the glyph across
    // both from the leading cell's style, so a 漢字 needs the block on its
    // first cell and nothing on the one after. A 字根 is the other case:
    // ratatui thinks it narrow, so the cell beside it is a real one holding
    // the space this editor pads with — and that one has to be painted.
    assert!(under("那年", &[], 3), "the block is on 那");
    assert!(!under("那年", &[], 5), "and not on 年");
    // A letter is one cell.
    assert!(under("ab", &[], 3));
    assert!(!under("ab", &[], 4));
    // **In Insert there is no block** — the bar is the terminal's, and it
    // paints nothing into the page.
    assert!(!under("那年", &[Key::Char('i')], 3), "a bar paints nothing");
    // **On a line break it is one cell**, after a 漢字 as after a letter:
    // the break is what it stands on, not the character before it.
    let past_the_end = |text: &str, x: u16| {
        let mut editor = editor_with(text);
        editor.execute(":keymap helix").unwrap();
        for key in [Key::Char('g'), Key::Char('l'), Key::Char('l')] {
            editor.on_key(key);
        }
        let buffer = render(&editor, &config, 24, 4);
        let cell = &buffer[(x, 0)];
        cell.bg == block.bg.expect("a ground") && Some(cell.fg) == block.fg
    };
    assert!(past_the_end("那年\nab", 7), "the block is on the break");
    assert!(!past_the_end("那年\nab", 8), "one cell, not 年's two");
    assert!(past_the_end("ab\ncd", 5) && !past_the_end("ab\ncd", 6));
}

/// **A block cursor on a 字根 covers both of its cells**, in the horizontal
/// layout too. The terminal draws its own block as wide as *it* thinks the
/// character is, and it thinks one cell; the other one is painted into the
/// page.
#[test]
fn a_block_cursor_on_a_private_use_character_covers_both_cells() {
    let painted = |text: &str, keys: &[Key]| {
        let mut editor = editor_with(text);
        for key in keys {
            editor.on_key(*key);
        }
        let buffer = render(&editor, &Config::default(), 24, 4);
        buffer[(5, 0)].style()
    };
    // Cell 5 is the second half of the character at cell 4.
    let plain = painted("A\u{e000}B", &[]);
    let under = painted("A\u{e000}B", &[Key::Char('l')]);
    assert_ne!(
        under, plain,
        "the other half is painted when the caret is on it"
    );
    // Warning: **Only under a block.** In Insert the caret is a bar, and half a
    // block beside a bar says something that is not true.
    let typing = painted("A\u{e000}B", &[Key::Char('l'), Key::Char('i')]);
    assert_eq!(typing, plain, "a bar paints nothing");
    // And a 漢字 needs none of it — the terminal knows that one is wide.
    let han = painted("A\u{4e00}B", &[]);
    let han_under = painted("A\u{4e00}B", &[Key::Char('l')]);
    assert_eq!(han_under, han, "nothing is painted for a 漢字");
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

/// The leftmost cell a name is drawn from, in rows `0..rows` — a list
/// stands left of its preview and the tree left of the page.
fn leftmost(buf: &ratatui::buffer::Buffer, name: &str, rows: u16) -> (u16, u16) {
    let width = buf.area.width;
    (0..rows)
        .filter_map(|y| {
            let row: String = (0..width)
                .map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol()))
                .collect();
            row.find(name)
                .map(|at| (row[..at].chars().count() as u16, y))
        })
        .min()
        .unwrap_or_else(|| panic!("{name} not drawn"))
}

/// The symbols of cells `from..to` on row `y`, joined.
fn cells(buf: &ratatui::buffer::Buffer, from: u16, to: u16, y: u16) -> String {
    (from..to)
        .map(|x| buf.cell((x, y)).map_or("", |c| c.symbol()))
        .collect()
}

fn icon_fixture(tag: &str) -> std::path::PathBuf {
    let dir = tmp().join(format!("yumete-icons-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    for name in ["draft.md", "notes.typ", "main.rs", "plain"] {
        std::fs::write(dir.join(name), "x\n").unwrap();
    }
    dir
}

/// One frame of `editor` at 100 by 24, with what the front end keeps
/// between frames in `seats`.
fn frame_kept(editor: &Editor, config: &Config, seats: &mut Seats) -> ratatui::buffer::Buffer {
    crate::theme::settle(config, None);
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The folder browser open on a scratch folder holding `name`, with
/// the highlight on it.
fn browsing(tag: &str, name: &str, text: &str) -> (std::path::PathBuf, Editor) {
    let dir = icon_fixture(tag);
    std::fs::write(dir.join(name), text).unwrap();
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    for c in name.chars().take_while(|c| *c != '.') {
        editor.on_key(Key::Char(c));
    }
    (dir, editor)
}

/// **The wheel over an open picker is its panes'**: over the preview
/// it moves the preview by the lines the text would move, over the
/// list it moves the highlight an entry a notch and stops at the ends,
/// and anywhere else it moves nothing.
#[test]
fn the_wheel_over_a_picker_moves_the_pane_under_the_pointer() {
    let text: String = (0..400)
        .map(|n| format!("row {n:03} of the text\n"))
        .collect();
    let (dir, mut editor) = browsing("wheel-picker", "long.txt", &text);
    // The whole folder listed, the highlight wherever it falls.
    for _ in 0..4 {
        editor.on_key(Key::Backspace);
    }
    let config = Config::default();
    let size = Some(ratatui::layout::Size::new(100, 24));
    let mut seats = Seats::default();
    frame_kept(&editor, &config, &mut seats);
    let list = seats.picker.list.expect("the list was drawn");
    let pane = seats.picker.preview.expect("the preview was drawn");
    let count = editor.picker().unwrap().matches().len();
    assert!(count > 2);

    // The list: down to the foot and no further, up to the head.
    let (lx, ly) = (list.x + 2, list.y + 4);
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, lx, ly),
        1,
        false,
    );
    assert_eq!(editor.picker().unwrap().selected(), 1, "one entry a notch");
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, lx, ly),
        99,
        false,
    );
    assert_eq!(editor.picker().unwrap().selected(), count - 1);
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, lx, ly),
        1,
        false,
    );
    assert_eq!(
        editor.picker().unwrap().selected(),
        count - 1,
        "the foot is the foot"
    );
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(true, lx, ly),
        99,
        false,
    );
    assert_eq!(editor.picker().unwrap().selected(), 0);
    // With a register awaited (`C-r`) the wheel moves the list all the
    // same, and the wait goes on: the next letter names the register
    // and is not typed.
    editor.on_key(Key::Ctrl('r'));
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, lx, ly),
        1,
        false,
    );
    assert_eq!(editor.picker().unwrap().selected(), 1);
    editor.on_key(Key::Char('q'));
    assert_eq!(
        editor.picker().unwrap().query(),
        "",
        "the letter was the register's name"
    );
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(true, lx, ly),
        9,
        false,
    );
    assert_eq!(editor.picker().unwrap().selected(), 0);

    // The preview of the long file: by the text's own step.
    for c in "long".chars() {
        editor.on_key(Key::Char(c));
    }
    frame_kept(&editor, &config, &mut seats);
    let (px, py) = (pane.x + 3, pane.y + 3);
    let step = editor.wheel_step();
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, px, py),
        2,
        false,
    );
    assert_eq!(
        editor.picker_preview_page().map(|p| p.first),
        Some(2 * step)
    );
    let drawn = frame_kept(&editor, &config, &mut seats);
    assert_eq!(
        leftmost(&drawn, &format!("row {:03} ", 2 * step), 24).1,
        pane.y + 1,
        "the pane's first row"
    );
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(true, px, py),
        9,
        false,
    );
    assert_eq!(
        editor.picker_preview_page().map(|p| p.first),
        Some(0),
        "the head is the head"
    );

    // While a code is half-typed in the query the pane still moves: the
    // caret is in the query and stays there.
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, px, py),
        1,
        true,
    );
    assert_eq!(editor.picker_preview_page().map(|p| p.first), Some(step));

    // Off both panes: the frame's corner, and the row under the box.
    let was = (
        editor.picker().unwrap().selected(),
        editor.picker_preview_page().map(|p| p.first),
    );
    for (x, y) in [(0, 0), (99, 23), (list.x, list.y + list.height)] {
        wheel_scroll(
            &mut editor,
            &config,
            size,
            &mut seats,
            notch(false, x, y),
            3,
            false,
        );
        let now = (
            editor.picker().unwrap().selected(),
            editor.picker_preview_page().map(|p| p.first),
        );
        assert_eq!(now, was, "the wheel at ({x}, {y})");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The wheel off a picker's panes leaves the text behind it where
/// it is**: a text of two hundred lines scrolled to its tenth, its top
/// line and its caret the same after notches beside the box, and moved
/// by the same notch once the picker is shut.
#[test]
fn the_wheel_beside_a_picker_does_not_scroll_the_text_behind_it() {
    let (mut editor, config, mut seats) = two_hundred_lines(false);
    for _ in 0..3 {
        editor.scroll(3, false);
    }
    loop_frame(&mut editor, &config, &mut seats);
    let behind = top_and_cursor(&editor, &seats);
    assert_eq!(behind, (Some(10), 15));
    let size = Some(ratatui::layout::Size::new(60, 23));
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('b'));
    loop_frame(&mut editor, &config, &mut seats);
    let list = seats.picker.list.expect("the list was drawn");
    for back in [false, true] {
        for (x, y) in [(0, 0), (59, 22), (list.x, list.y + list.height)] {
            wheel_scroll(
                &mut editor,
                &config,
                size,
                &mut seats,
                notch(back, x, y),
                3,
                false,
            );
            loop_frame(&mut editor, &config, &mut seats);
            assert!(editor.picker().is_some());
            assert_eq!(
                top_and_cursor(&editor, &seats),
                behind,
                "the wheel at ({x}, {y}) reached the text behind"
            );
        }
    }
    // The same notch with the picker shut does move it.
    editor.on_key(Key::Esc);
    loop_frame(&mut editor, &config, &mut seats);
    wheel_scroll(
        &mut editor,
        &config,
        size,
        &mut seats,
        notch(false, 10, 5),
        1,
        false,
    );
    loop_frame(&mut editor, &config, &mut seats);
    assert_ne!(
        top_and_cursor(&editor, &seats).0,
        behind.0,
        "with the picker shut the wheel scrolls it"
    );
}

/// `:convert` from end to end — Feature #241.
///
/// OpenCC is linked in, so the conversion happens inside `execute`: no
/// shell request comes out for the loop to service.
#[test]
fn convert_brings_back_the_manuscript_without_a_shell() {
    // 通規 in, 臺灣正體 out: 説 内 吴 are 字形 OpenCC has never heard of,
    // so this only works if the table was walked backwards first.
    let mut editor = editor_with("他説内人在裏面，吴先生録了一段。\n");
    editor.execute("convert c tw").unwrap();
    assert!(
        editor.take_shell_request().is_none(),
        "nothing is handed to a shell"
    );
    assert_eq!(
        editor.current_buffer().rope().to_string(),
        "他說內人在裡面，吳先生錄了一段。\n"
    );
    // And back the other way, where the table is walked forwards over
    // what OpenCC hands over.
    let mut editor = editor_with("他说内人在里面，吴先生录了一段。\n");
    editor.execute("convert s c").unwrap();
    assert!(editor.take_shell_request().is_none());
    assert_eq!(
        editor.current_buffer().rope().to_string(),
        "他説内人在裏面，吴先生録了一段。\n"
    );
}

/// The headless picture: `--shot`, and what a reviewer sees.
#[test]
fn a_frame_can_be_drawn_without_a_terminal() {
    let mut editor = editor_with("那年冬天，雪下得早。\n山路斷了。\n");
    let config = Config::default();
    let ime = ImeSession::empty(Scheme::LINGMING);
    let shot = frame_to_text(&mut editor, &config, &ime, 40, 8, None);
    // The writing is in it, one 漢字 to two cells and no space between two
    // of them — the blank a wide glyph owns is not part of the picture.
    assert!(shot.contains("那年冬天，雪下得早。"), "{shot}");
    assert!(shot.contains("山路斷了。"), "{shot}");
    // …and so is the status line, which is half of what a picture is for.
    assert!(shot.contains("NOR  "), "{shot}");
    assert_eq!(shot.lines().count(), 8, "one line per row: {shot}");
}

/// **`\|` is a pipe the cell holds, not a wall**.
///
/// Turned, a wall becomes a band **across** the 縱 — so the glyph swap must
/// not fire on every `|` in a table row, or a cell written `a \| b` is cut
/// in two by a rule that is not in the file.
#[test]
fn an_escaped_pipe_is_not_a_wall_on_the_turned_page() {
    let mut editor = editor_with("| 甲 | 乙 |\n| --- | --- |\n| a \\| b | 丙 |\n");
    editor.execute(":vertical").unwrap();
    let config = Config::default();
    let ime = ImeSession::empty(Scheme::LINGMING);
    let shot = frame_to_text(&mut editor, &config, &ime, 44, 14, None);
    // The cell keeps both characters, and no band is drawn between them…
    let rows: Vec<&str> = shot.lines().collect();
    let at = |c: char| rows.iter().position(|r| r.contains(c));
    let (back, pipe) = (
        at('\\').expect(shot.as_str()),
        at('|').expect(shot.as_str()),
    );
    assert_eq!(
        pipe,
        back + 1,
        "the escaped pipe follows its backslash: {shot}"
    );
    // …while the real walls are still bands, one per row of the table.
    assert!(shot.contains("┼"), "the rule row still crosses: {shot}");
    assert!(
        shot.matches("──").count() >= 2,
        "the bands are drawn: {shot}"
    );
}

/// **`:-:` turns into the same wall `---` does**.
///
/// The alignment markers are written on the rule row, and turned, that row
/// *is* the wall down the 縱 — so they have nowhere to go and are hidden,
/// and a band is as deep as its cells, not as wide as a marker.
#[test]
fn a_centred_column_turns_like_any_other() {
    let shoot = |rule: &str| {
        let mut editor = editor_with(&format!("| 甲 | 乙 |\n| {rule} | {rule} |\n| 一 | 二 |\n"));
        editor.execute(":vertical").unwrap();
        let config = Config::default();
        let ime = ImeSession::empty(Scheme::LINGMING);
        frame_to_text(&mut editor, &config, &ime, 34, 9, None)
    };
    let centred = shoot(":-:");
    assert!(
        !centred.contains(':'),
        "the markers are off the page: {centred}"
    );
    assert_eq!(centred, shoot("---"), "and the bands are the same depth");
}

/// A 縱書 page of 年表: one taller than the screen whose long cells wrap,
/// then a dozen short ones — more tables than the editor keeps answers
/// for, so walking there and back measures the first one again.
fn chronicle() -> String {
    // First a short table whose cells carry what is drawn but not
    // written — a tab's advance, a footnote's mark, a reading — and whose
    // longest cell is the one with the tabs.
    let mut text = String::from(
        "前言一段，說明下面幾張年表從何而來。\n\n| 名 | 說明 |\n| --- | --- |\n| 甲 | 注[^1] |\n| 乙 | 長\t\t\t\t\t長 |\n| 丙 | <ruby>漢<rt>ㄏㄢˋ</rt></ruby> |\n\n| 年 | 事 | 地 |\n| --- | --- | --- |\n",
    );
    let events = [
        (
            "一九一一",
            "辛亥革命爆發於武昌，各省相繼響應，清帝退位詔書次年頒布。",
            "武昌",
        ),
        ("一九一二", "民國成立", "南京"),
        (
            "一九一五",
            "**護國**運動起於雲南，討袁之聲遍及西南。",
            "昆明",
        ),
        (
            "一九一九",
            "五四運動，學生上街，要求外爭主權、內除國賊。",
            "北京",
        ),
        ("一九二一", "會議", "上海"),
    ];
    for round in 0..6 {
        for (year, what, place) in events {
            text.push_str(&format!(
                "| {year} | {what}{} | {place} |\n",
                "又".repeat(round)
            ));
        }
    }
    for n in 0..12 {
        text.push_str(&format!(
            "\n第{n}張表之前的一段話。\n\n| 名 | 說明 |\n| --- | --- |\n| 甲{n} | 第一條，寫得很長很長，長到一縱放不下纔好。 |\n| 乙 | 短 |\n"
        ));
    }
    text.push_str("\n後記一段。\n\n[^1]: 注文一句。\n");
    text
}

/// What has been done to an editor that a fresh one has to do too, to be
/// in the same state.
#[derive(Clone)]
enum Step {
    Say(&'static str),
    /// A fold closed over this line and the next.
    Fold(usize),
    Unfold,
    Candidate(usize, usize),
}

impl Step {
    fn take(&self, editor: &mut Editor) {
        match *self {
            Step::Say(command) => {
                editor.execute(command).unwrap();
            }
            Step::Fold(line) => {
                let rope = editor.current_buffer().rope();
                let (from, to) = (rope.line_to_char(line), rope.line_to_char(line + 1) + 1);
                editor.point_at(from);
                editor.drag_to(to);
                editor.execute(":view-fold").unwrap();
            }
            Step::Unfold => {
                editor.on_key(Key::Char('z'));
                editor.on_key(Key::Char('R'));
            }
            Step::Candidate(line, column) => {
                editor.set_candidate(vec![(line, column, "候".into())])
            }
        }
    }
}

/// A 縱書 editor over `text`, the caret at its start.
fn turned_editor(text: &str) -> Editor {
    let mut editor = Editor::new();
    editor.execute(":syntax markdown").unwrap();
    editor.paste_text(text);
    assert_eq!(editor.current_buffer().text(), text);
    editor.set_layout(WritingLayout::Vertical);
    editor.point_at(0);
    editor
}

/// **Every turned table on the page has its walls at the same depths in
/// every 縱, and no 縱 deeper than the page's** — asked of the layout the
/// frame was drawn from. Hands back each table row's walls, against the
/// room they were laid out in.
fn tables_line_up(
    editor: &Editor,
    config: &Config,
    (w, h): (u16, u16),
    seats: &Seats,
) -> Vec<((usize, usize), Vec<usize>)> {
    let rope = editor.current_buffer().rope();
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(editor, config);
    let page = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[editor.live_pane()];
    let room = vertical::zong_length_for(config, page.height, lines, look);
    let hidden = |l: usize| editor.markup_hidden_on_line(l);
    let folded = |l: usize| editor.line_is_folded(l);
    let drawn = |l: usize| editor.drawn_runs_on_line(l);
    let turned = |l: usize| editor.line_is_table_row(l);
    let grid = editor
        .grid_with(&hidden, &folded, &drawn, &turned)
        .with_zong_len(room);
    let (a, b) = seats[editor.live_pane()].drawn_span.expect("a frame");
    let mut table: Option<Vec<usize>> = None;
    let mut rows = Vec::new();
    for line in rope.char_to_line(a)..=rope.char_to_line(b.min(rope.len_chars())) {
        // A line inside a closed fold is not on the page at all.
        if editor.line_is_folded(line) {
            continue;
        }
        if !editor.line_is_table_row(line) {
            table = None;
            continue;
        }
        let count = yumete_core::zong::zong_count_in_line(rope, line, grid);
        for z in yumete_core::zong::zongs_from(
            rope,
            yumete_core::zong::Anchor {
                line,
                index_in_line: 0,
            },
            grid,
            count,
        ) {
            let slots = yumete_core::zong::zong_slots(rope, &z, grid);
            assert!(
                slots.len() <= room,
                "line {line}: {} slots in a 縱 of {room}",
                slots.len()
            );
            let walls: Vec<usize> = slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.text == "|")
                .map(|(i, _)| i)
                .collect();
            // The rule row is the wall down the 縱: its walls are where
            // the bands cross it, the same depths as everyone else's.
            match &table {
                Some(first) => assert_eq!(&walls, first, "line {line} 縱 {}", z.index_in_line),
                None => table = Some(walls.clone()),
            }
            if z.index_in_line == 0 {
                rows.push(((line, room), walls));
            }
        }
    }
    rows
}

/// The page and the status line of a frame; not the message row under
/// them, which says what the last command did.
fn the_page(frame: &ratatui::buffer::Buffer) -> String {
    let text = buffer_to_text(frame);
    let rows: Vec<&str> = text.lines().collect();
    rows[..rows.len() - 1].join("\n")
}

/// **A turned table never flickers.** After every key that moves across
/// it — `h`/`l` from 縱 to 縱, `j`/`k` down a cell, a page either way, a
/// click on a wrapped row's padding, a resize — and after every switch
/// that changes the page — the render level, a fold, a second window, a
/// candidate standing in a row — the frame drawn twice with nothing in
/// between is the same, it is the frame a fresh editor in the same state
/// draws, every table on it is lined up and no deeper than the page, and
/// no row's walls have moved since they were first drawn at that room.
///
/// Drawn the way the loop draws between keys ([`Offscreen::between_keys`]).
/// A band whose depth hung on the caret, the viewport, the window, the
/// order rows were asked in or which tables were still remembered would
/// show here.
#[test]
fn a_turned_table_draws_the_same_frame_however_it_was_reached() {
    let text = chronicle();
    let config = vertical_config();
    crate::theme::settle(&config, None);
    let mut ime = ImeSession::empty(Scheme::LINGMING);
    let mut said: Vec<Step> = vec![Step::Say(":render full")];
    let fresh_like = |said: &[Step], cursor: usize| {
        let mut fresh = turned_editor(&text);
        for step in said {
            step.take(&mut fresh);
        }
        fresh.point_at(cursor);
        fresh
    };
    let mut editor = fresh_like(&said, 0);
    let mut size = (60u16, 20u16);
    let mut screen = Offscreen::new(size.0, size.1);
    let seen: std::cell::RefCell<std::collections::HashMap<(usize, usize), Vec<usize>>> =
        Default::default();
    let mut frames = 0;
    let mut check = |editor: &mut Editor,
                     screen: &mut Offscreen,
                     said: &[Step],
                     size: (u16, u16),
                     alone: bool,
                     what: &str| {
        screen.between_keys(editor, &config, &mut ime, Pages::default());
        let once = screen.terminal.backend().buffer().clone();
        screen.between_keys(editor, &config, &mut ime, Pages::default());
        let twice = screen.terminal.backend().buffer().clone();
        assert_eq!(
            once,
            twice,
            "{what}: a second frame unlike the first\n{}",
            buffer_to_text(&twice)
        );
        for (row, walls) in tables_line_up(editor, &config, size, &screen.seats) {
            let mut seen = seen.borrow_mut();
            let had = seen.entry(row).or_insert_with(|| walls.clone());
            assert_eq!(*had, walls, "{what}: line {} moved its walls", row.0);
        }
        // A fresh editor, the same text and switches, the caret in the
        // same place and the page scrolled to the same 縱.
        if alone {
            let mut fresh = fresh_like(said, editor.cursor());
            let mut other = Offscreen::new(size.0, size.1);
            other.seats.owners = fresh.windows().leaves();
            other.seats[0].zong = screen.seats[0].zong;
            other.between_keys(&mut fresh, &config, &mut ime, Pages::default());
            let theirs = other.terminal.backend().buffer().clone();
            assert_eq!(
                the_page(&theirs),
                the_page(&twice),
                "{what}: a fresh editor draws another page"
            );
        }
        frames += 1;
        twice
    };
    check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "the first frame",
    );
    let mut last = editor.zong_position();
    for step in 0..40 {
        editor.on_key(Key::Char('h'));
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            &format!("h ×{}", step + 1),
        );
        let now = editor.zong_position();
        assert_ne!(
            (now.line, now.index_in_line),
            (last.line, last.index_in_line),
            "h ×{} stalled at {now:?}",
            step + 1
        );
        last = now;
        // Down into the cells of a wrapped row's later 縱, and of the row
        // whose `**` a caret would open were it allowed to.
        let marked = editor
            .current_buffer()
            .rope()
            .line(now.line)
            .to_string()
            .contains("**");
        if editor.line_is_table_row(now.line) && (now.index_in_line > 0 || marked) {
            let keys = match marked {
                true => "jjjkkkkkkkkkkkkkkj",
                false => "jjjk",
            };
            for key in keys.chars() {
                let (was, from) = (editor.zong_position(), editor.cursor());
                editor.on_key(Key::Char(key));
                check(
                    &mut editor,
                    &mut screen,
                    &said,
                    size,
                    true,
                    &format!("{key} in a wrapped row"),
                );
                let here = editor.zong_position();
                if here.line != was.line {
                    break;
                }
                // No step the reader cannot see: a caret that moved in the
                // file moved on the page.
                if editor.cursor() != from {
                    assert_ne!(
                        (here.index_in_line, here.slot),
                        (was.index_in_line, was.slot),
                        "{key} moved off the page"
                    );
                }
            }
            last = editor.zong_position();
        }
    }
    for step in 0..12 {
        editor.on_key(Key::Char('l'));
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            &format!("l ×{}", step + 1),
        );
    }
    // **A click on a wrapped row's padding**: the year band of the 縱
    // holding 「詔」 is blank there, and a click on it lands on a character
    // of that same 縱.
    let frame = screen.terminal.backend().buffer().clone();
    let area = frame.area;
    let at = (area.y..area.y + area.height)
        .flat_map(|y| (area.x..area.x + area.width).map(move |x| (x, y)))
        .find(|&(x, y)| frame[(x, y)].symbol() == "詔")
        .expect("a wrapped row's later 縱 on the page");
    let rule = |y: u16| {
        frame[(at.0, y)].symbol().contains('─') || frame[(at.0 + 1, y)].symbol().contains('─')
    };
    let top = (area.y..at.1)
        .find(|&y| rule(y))
        .expect("the head wall above");
    let padding = top + 1;
    assert_eq!(
        frame[(at.0, padding)].symbol().trim(),
        "",
        "the year band is blank in this 縱"
    );
    let click = ratatui::crossterm::event::MouseEvent {
        kind: MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left),
        column: at.0,
        row: padding,
        modifiers: KeyModifiers::NONE,
    };
    let hit = text_at(
        &editor,
        &config,
        Some(ratatui::layout::Size::new(size.0, size.1)),
        &screen.seats,
        click,
    )
    .expect("a click on the text");
    editor.point_at(hit);
    let drawn = check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "a click on padding",
    );
    let landed = editor.current_buffer().rope().char(hit).to_string();
    assert!(
        editor.zong_position().index_in_line > 0,
        "{:?}",
        editor.zong_position()
    );
    assert!(
        (padding..area.y + area.height).any(|y| drawn[(at.0, y)].symbol() == landed),
        "the click landed on 「{landed}」, which is not in the clicked 縱"
    );
    // Pages on through the dozen small tables, and back: the first table,
    // long forgotten by the editor, comes back as it was.
    for key in [Key::Ctrl('f'); 8].into_iter().chain([Key::Ctrl('b'); 8]) {
        editor.on_key(key);
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            &format!("{key:?}"),
        );
    }
    // A candidate standing in a row, as the input method puts one: the
    // writer's, not the table's.
    let rope = editor.current_buffer().rope();
    let row = (0..rope.len_lines())
        .find(|&l| editor.line_is_table_row(l) && rope.line(l).to_string().contains("一九一一"))
        .unwrap();
    let col = rope
        .line(row)
        .to_string()
        .find('一')
        .map(|b| rope.line(row).to_string()[..b].chars().count())
        .unwrap();
    said.push(Step::Candidate(row, col));
    said.last().unwrap().clone().take(&mut editor);
    check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "a candidate in a row",
    );
    said.pop();
    editor.set_candidate(Vec::new());
    check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "the candidate gone",
    );
    // The render level: the page changes, and settles at once.
    for level in [":render basic", ":render full"] {
        said.push(Step::Say(level));
        editor.execute(level).unwrap();
        seen.borrow_mut().clear();
        check(&mut editor, &mut screen, &said, size, true, level);
    }
    // A fold closed on the row with the tabs: that row is the fold's line
    // now and every other row is where it was — measured again while it
    // is closed, under another render level and back — and opened again,
    // the table is a fresh editor's.
    editor.point_at(0);
    let rope = editor.current_buffer().rope();
    let tabbed = (0..rope.len_lines())
        .find(|&l| rope.line(l).to_string().contains('\t'))
        .unwrap();
    for step in [
        Step::Fold(tabbed),
        Step::Say(":render basic"),
        Step::Say(":render full"),
        Step::Unfold,
    ] {
        if matches!(step, Step::Say(_)) {
            seen.borrow_mut().clear();
        }
        step.take(&mut editor);
        said.push(step);
        editor.point_at(0);
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            "a fold on a row, and open again",
        );
    }
    assert!(editor.line_is_table_row(tabbed), "the row is a row again");
    // A second window on the same file, and back to one.
    editor.execute(":vsplit").unwrap();
    check(&mut editor, &mut screen, &said, size, false, "two windows");
    editor.execute(":close").unwrap();
    check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "one window again",
    );
    // The window made shorter and narrower, and back.
    for to in [(52u16, 16u16), (60, 20)] {
        size = to;
        let seats = std::mem::take(&mut screen.seats);
        screen = Offscreen::new(size.0, size.1);
        screen.seats = seats;
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            &format!("resized to {to:?}"),
        );
    }
    assert!(frames > 60, "{frames} frames");
}

/// **A wrapped row's rules run on through the lanes between its 縱.**
/// With 句讀 hung in the margin, one of a row's 縱 buys a cell to its
/// right and its neighbour does not; the rule crosses that cell, or the
/// one row reads as two.
#[test]
fn a_wrapped_row_s_rules_cross_the_margin_between_its_zong() {
    let mut editor = turned_editor("前言一段。\n\n|年|事|\n|-|-|\n|一九一一|辛亥革命爆發於武昌，清朝覆亡。|\n|一九一二|民國|\n|甲乙丙丁戊己庚辛壬癸|子丑寅卯辰巳午未申酉戌亥|\n\n後記一段。\n");
    editor.execute(":view-hanging on").unwrap();
    let config = vertical_config();
    crate::theme::settle(&config, None);
    let mut ime = ImeSession::empty(Scheme::LINGMING);
    let mut screen = Offscreen::new(40, 14);
    screen.between_keys(&mut editor, &config, &mut ime, Pages::default());
    let shot = buffer_to_text(screen.terminal.backend().buffer());
    let rules: Vec<&str> = shot.lines().filter(|row| row.contains('┼')).collect();
    assert!(rules.len() >= 3, "{shot}");
    for row in rules {
        let rule = &row[row.find('─').unwrap()..row.find('┼').unwrap()];
        assert!(
            rule.chars().all(|c| c == '─'),
            "a gap in the rule `{row}`\n{shot}"
        );
    }
}

/// **The wheel over a wrapped row the page's edge cuts**: the page the
/// last frame drew is read back by which 縱 it ended with, so a row
/// whose first 縱 spans the whole row is not taken for the page's end —
/// and a cursor the wheel pushes keeps its scrolloff on a full page.
#[test]
fn the_wheel_counts_a_page_cut_inside_a_wrapped_row() {
    let cell: String = "天地玄黃宇宙洪荒日月盈昃辰宿列張寒來暑往秋收冬藏".repeat(8);
    let text = format!(
        "前言一段。\n\n| 名 | 說明 |\n| --- | --- |\n| 甲 | {cell} |\n| 乙 | 短 |\n\n後記一段。\n"
    );
    let mut editor = turned_editor(&text);
    let mut config = vertical_config();
    config.editor.scrolloff = 3;
    crate::theme::settle(&config, None);
    let mut ime = ImeSession::empty(Scheme::LINGMING);
    let mut screen = Offscreen::new(40, 12);
    screen.between_keys(&mut editor, &config, &mut ime, Pages::default());
    let drawn = |editor: &Editor, screen: &Offscreen| {
        let hidden = |l: usize| editor.markup_hidden_on_line(l);
        let folded = |l: usize| editor.line_is_folded(l);
        let drawn = |l: usize| editor.drawn_runs_on_line(l);
        let turned = |l: usize| editor.line_is_table_row(l);
        let grid = editor.grid_with(&hidden, &folded, &drawn, &turned);
        let span = screen.seats[editor.live_pane()]
            .drawn_span
            .expect("a frame");
        yumete_core::zong::page_of(editor.current_buffer().rope(), span, grid, 64)
    };
    let index = |editor: &Editor, z: &yumete_core::zong::Zong| {
        let hidden = |l: usize| editor.markup_hidden_on_line(l);
        let folded = |l: usize| editor.line_is_folded(l);
        let drawn = |l: usize| editor.drawn_runs_on_line(l);
        let turned = |l: usize| editor.line_is_table_row(l);
        let grid = editor.grid_with(&hidden, &folded, &drawn, &turned);
        let all = yumete_core::zong::zongs_from(
            editor.current_buffer().rope(),
            Default::default(),
            grid,
            256,
        );
        all.iter()
            .position(|a| (a.line, a.index_in_line) == (z.line, z.index_in_line))
            .unwrap()
    };
    let mut top = index(&editor, &drawn(&editor, &screen)[0]);
    for notch in 0..6 {
        editor.scroll(3, false);
        screen.between_keys(&mut editor, &config, &mut ime, Pages::default());
        let once = screen.terminal.backend().buffer().clone();
        screen.between_keys(&mut editor, &config, &mut ime, Pages::default());
        assert_eq!(
            &once,
            screen.terminal.backend().buffer(),
            "notch {notch}: the page settles at once"
        );
        let page = drawn(&editor, &screen);
        assert!(
            page.iter().any(|z| z.line == 4 && z.index_in_line > 0),
            "notch {notch}: the wide row is on the page"
        );
        // A notch is three 縱, and the frame after it does not take any
        // of them back.
        let now = index(&editor, &page[0]);
        assert_eq!(now, top + 3, "notch {notch}");
        top = now;
        let here = editor.zong_position();
        let at = page
            .iter()
            .position(|z| (z.line, z.index_in_line) == (here.line, here.index_in_line))
            .unwrap_or_else(|| panic!("notch {notch}: the cursor is on the page"));
        let so = config.editor.scrolloff.min((page.len() - 1) / 2);
        assert!(
            at >= so.min(page.len() - 1 - so),
            "notch {notch}: the cursor at 縱 {at} of {}",
            page.len()
        );
    }
}

/// **`h` through a wrapped table and out the other side, and `l` back**,
/// one 縱 a press: every 縱 of every row is stood in once each way.
#[test]
fn the_keys_walk_a_wrapped_table_zong_by_zong() {
    let mut editor = turned_editor("前。\n\n| 名 | 說明 |\n| --- | --- |\n| 甲 | 第一條，寫得很長很長，長到一縱放不下纔好，還要再長一些。 |\n| 乙 | 短 |\n\n後。\n");
    let config = vertical_config();
    crate::theme::settle(&config, None);
    let mut ime = ImeSession::empty(Scheme::LINGMING);
    let mut screen = Offscreen::new(60, 16);
    let mut frame =
        |editor: &mut Editor| screen.between_keys(editor, &config, &mut ime, Pages::default());
    frame(&mut editor);
    let mut onward = vec![editor.zong_position()];
    loop {
        editor.on_key(Key::Char('h'));
        frame(&mut editor);
        let p = editor.zong_position();
        if (p.line, p.index_in_line)
            == (
                onward.last().unwrap().line,
                onward.last().unwrap().index_in_line,
            )
        {
            break;
        }
        onward.push(p);
    }
    let wide = onward.iter().filter(|p| p.line == 4).count();
    assert!(wide >= 3, "the long row is several 縱: {onward:?}");
    assert!(
        onward.last().unwrap().line >= 7,
        "out the other side: {onward:?}"
    );
    let mut back = vec![*onward.last().unwrap()];
    loop {
        editor.on_key(Key::Char('l'));
        frame(&mut editor);
        let p = editor.zong_position();
        if (p.line, p.index_in_line)
            == (
                back.last().unwrap().line,
                back.last().unwrap().index_in_line,
            )
        {
            break;
        }
        back.push(p);
    }
    let key = |p: &yumete_core::zong::Position| (p.line, p.index_in_line);
    let back: Vec<_> = back.iter().rev().map(key).collect();
    assert_eq!(
        back,
        onward.iter().map(key).collect::<Vec<_>>(),
        "the same 縱 back"
    );
}

/// **A block's ground is a rectangle, not a staircase**.
///
/// The ground is painted with each slot, and a slot exists only where there
/// is writing — so without help a `::: tip` whose 縱 are of different lengths
/// comes out with a step cut off its side. Horizontally the ground runs to
/// the window's edge on every row of the block; turned, it runs to the foot.
#[test]
fn a_callout_ground_is_a_rectangle_on_the_turned_page() {
    // The cursor is left on the paragraph above: standing in the block
    // it paints its own cell and that row would be two cells short.
    let mut editor = editor_with("前面一段話。\n\n::: tip\n短。\n這一行長一些，字數不同。\n:::\n");
    editor.execute(":vertical").unwrap();
    let config = Config::default();
    let ime = ImeSession::empty(Scheme::LINGMING);
    let html = frame_to_html(&mut editor, &config, &ime, 30, 12, None);
    // `ink()`，不是 `Palette::of`：那一支會先 settle。這裏碰巧是在
    // `frame_to_html` 之後問的所以答對了，而「碰巧順序對」正是 §5.12.58
    // 那條測試紅了十七天的寫法。
    let ink = ink(&config);
    let ground = block_style(
        yumete_core::markdown::Block::Container(yumete_core::markdown::Callout::Tip),
        ink,
    )
    .and_then(|s| s.bg)
    .expect("a tip has a ground");
    let hex = match ground {
        ratatui::style::Color::Rgb(r, g, b) => format!("background:#{r:02X}{g:02X}{b:02X}"),
        other => panic!("the ground is not an rgb colour: {other:?}"),
    };
    // How many cells of each row carry it: the widths of the row's
    // background runs in that colour.
    let wide: Vec<usize> = html
        .lines()
        .filter(|row| row.starts_with("<div class=\"row\">"))
        .map(|row| {
            row.split("<b style=\"--x:")
                .skip(1)
                .filter(|run| run.contains(&format!("{hex}\"")))
                .filter_map(|run| {
                    run.split(";--w:")
                        .nth(1)?
                        .split(';')
                        .next()?
                        .parse::<usize>()
                        .ok()
                })
                .sum::<usize>()
        })
        .filter(|&n| n > 0)
        .collect();
    assert!(wide.len() >= 4, "the block covers several rows: {wide:?}");
    assert!(
        wide.iter().all(|&n| n == wide[0]),
        "every row of the block is the same width: {wide:?}"
    );
}

fn key(code: KeyCode, kind: KeyEventKind) -> KeyEvent {
    KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind)
}

#[test]
fn a_frame_is_skipped_only_when_nobody_would_have_seen_it() {
    // The rule the loop applies, stated where it can be checked (#314).
    // Three things override the skip: a picture was asked for, the floor
    // has been reached, or nothing is waiting.
    let skip = |waiting: bool, stale: bool, shot: bool| !(shot || !waiting || stale);

    assert!(
        skip(true, false, false),
        "input waiting and the page is fresh"
    );
    assert!(!skip(false, false, false), "nothing waiting — draw");
    assert!(
        !skip(true, true, false),
        "the floor keeps a held key visible"
    );
    assert!(
        !skip(true, false, true),
        ":shot must never photograph a skipped frame"
    );
}

#[test]
fn the_floor_gives_way_to_a_terminal_that_cannot_keep_up() {
    // #360: a frame is mostly *writing to a terminal*, and that write
    // blocks when the emulator falls behind. A fixed floor then does the
    // wrong thing twice over — it forces frames a congested loop cannot
    // afford, and after a very slow one it would wait so long that the
    // page reads as frozen. So: at least the floor, at most the ceiling,
    // and in between a multiple of what the last frame actually cost.
    let floor = |last: std::time::Duration| (last * FRAME_SLACK).clamp(FRAME_FLOOR, FRAME_CEILING);
    use std::time::Duration;
    assert_eq!(
        floor(Duration::from_millis(1)),
        FRAME_FLOOR,
        "a cheap frame keeps 10 fps"
    );
    assert_eq!(
        floor(Duration::from_millis(50)),
        Duration::from_millis(200),
        "a dear one backs off"
    );
    assert_eq!(
        floor(Duration::from_secs(2)),
        FRAME_CEILING,
        "and never backs off out of sight"
    );
}

// ---- Soft wrap (Feature #77) ------------------------------------------

/// A config for the wrap tests: no gutter, no overlay, so the rows read as
/// the text grid itself.
fn wrap_config() -> Config {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    config
}

#[test]
fn a_long_paragraph_continues_on_the_next_row() {
    let mut editor = Editor::new();
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏秋冬春夏")
        .expect("the fixture buffer is writable");
    let buf = render_wrapped(&mut editor, &wrap_config(), 8, 5);
    assert_eq!(row_text(&buf, 0), "春夏秋冬");
    assert_eq!(row_text(&buf, 1), "春夏秋冬");
    assert_eq!(row_text(&buf, 2).trim_end(), "春夏");
}

#[test]
fn without_wrapping_the_tail_of_a_paragraph_is_clipped() {
    let mut editor = Editor::new();
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏秋冬春夏")
        .expect("the fixture buffer is writable");
    editor.set_soft_wrap(false);
    let buf = render_wrapped(&mut editor, &wrap_config(), 8, 5);
    assert_eq!(row_text(&buf, 0), "春夏秋冬");
    assert_eq!(row_text(&buf, 1).trim(), "");
}

#[test]
fn a_continuation_row_carries_no_line_number() {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏")
        .expect("the fixture buffer is writable");
    let mut config = wrap_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let buf = render_wrapped(&mut editor, &config, 12, 5);
    let gutter = gutter_width(1, LineNumbers::Absolute, false);
    let first = row_text(&buf, 0);
    assert!(first.starts_with(&gutter_text(0, 0, gutter, LineNumbers::Absolute, false)));
    // The second row of the same paragraph is numberless: the number names
    // the paragraph, not the screen row.
    let second = row_text(&buf, 1);
    assert!(second.starts_with(&" ".repeat(gutter)), "{second:?}");
    // Warning: Twelve cells, a two-cell gutter and 漢字 two cells wide: four
    // characters fit on the first row now rather than five (#484).
    assert_eq!(second.trim(), "春夏", "{first:?} / {second:?}");
}

#[test]
fn the_row_a_final_newline_draws_is_not_numbered() {
    // 最後一行的 `\n` 不顯示爲新行：那一格是上一行的結束符畫出來的，
    // 所以它報 `~`，不報一個行號。helix 一樣。
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "春\n")
        .expect("the fixture buffer is writable");
    let mut config = wrap_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let buf = render_wrapped(&mut editor, &config, 12, 5);
    assert_eq!(row_text(&buf, 0).trim_end(), "1  春");
    assert_eq!(row_text(&buf, 1).trim_end(), "~");
    // 空檔只有一行，而那一行不是誰的結束符：它照樣報 1。
    let mut editor = Editor::new();
    let buf = render_wrapped(&mut editor, &config, 12, 5);
    assert_eq!(row_text(&buf, 0).trim_end(), "1");
}

#[test]
fn j_walks_the_rows_the_reader_sees() {
    let mut editor = Editor::new();
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏秋冬")
        .expect("the fixture buffer is writable");
    let config = wrap_config();
    render_wrapped(&mut editor, &config, 8, 5);
    // One paragraph, two rows: `j` from the first character lands under it
    // rather than at the end of the buffer.
    editor.on_key(Key::Char('j'));
    assert_eq!(editor.cursor(), 4);
    editor.on_key(Key::Char('k'));
    assert_eq!(editor.cursor(), 0);
}

#[test]
fn the_caret_follows_the_cursor_onto_the_second_row() {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "春夏秋冬春夏秋冬")
        .expect("the fixture buffer is writable");
    let config = wrap_config();
    render_wrapped(&mut editor, &config, 8, 5);
    editor.on_key(Key::Char('j'));
    let mut terminal = Terminal::new(TestBackend::new(8, 5)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut viewport, None))
        .unwrap();
    let at = caret_of(&mut terminal, &config);
    assert_eq!((at.x, at.y), (0, 1));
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

#[test]
fn a_selection_shows_the_line_break_it_covers() {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "甲\n\n乙\n")
        .expect("the fixture buffer is writable");
    let config = wrap_config();
    // Select the whole file: the blank paragraph in the middle is inside
    // the selection and must look like it.
    editor.on_key(Key::Char('%'));
    let buf = render_wrapped(&mut editor, &config, 8, 5);
    assert_eq!(
        buf[(0, 1)].style().bg,
        Some(ink(&config).selection()),
        "空行落在選區裏卻看不出來"
    );
}

#[test]
fn a_wrapped_paragraph_scrolls_by_row_not_by_paragraph() {
    let mut editor = Editor::new();
    // One paragraph of forty 漢字: five rows at width sixteen, in a
    // terminal that can show three of them.
    let text: String = "春夏秋冬".repeat(10);
    editor
        .current_buffer_mut()
        .insert(0, &text)
        .expect("the fixture buffer is writable");
    let config = wrap_config();
    for _ in 0..8 {
        editor.on_key(Key::Char('j'));
    }
    let buf = render_wrapped(&mut editor, &config, 16, 4);
    // The cursor left the first row behind, so the page did too — which is
    // impossible when a page is anchored at a paragraph.
    assert_eq!(editor.cursor_line(), 0);
    assert!(row_text(&buf, 0).contains('春'));
    let mut terminal = Terminal::new(TestBackend::new(16, 4)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut viewport, None))
        .unwrap();
    let at = caret_of(&mut terminal, &config);
    assert!(at.y < 3, "the caret stays on the page, was at row {}", at.y);
}

/// 疏排 and a reading over a paragraph that wraps: the row of air is bought
/// for every row, and a row bought has to be a row drawn.
///
/// `rows_on_screen` spends the screen row — the mouse, the scroll and the
/// caret are placed off it — so the painter must ask the same thing, not
/// `reading_line`. On the **tail** of a wrapped line that has ruby
/// somewhere on it the two disagree: the group is drawn over the row its
/// base begins on, so the tail's answer is 「nothing to draw」 and its air
/// row is never pushed. Everything below it then sits one row higher than
/// the page believes, and a click lands a line off.
/// `:view-margin`'s four answers, across the page: a line with a reading
/// **on its first row only**, wrapped into two, then a line with none.
#[test]
fn view_margin_decides_which_rows_buy_the_row_above() {
    use yumete_cjk::Margin;
    let rows = |margin: Margin| -> Vec<String> {
        let mut editor =
            editor_with("<ruby>永<rt>ㄩㄥˇ</rt></ruby>和九年歲在癸丑暮春之初\n後面一行");
        // About the text's own cells: no scrollbar's column.
        editor.set_scrollbar(false);
        let mut config = Config::default();
        config.editor.line_numbers = yumete_config::LineNumbers::None;
        config.editor.command_line = false;
        editor.set_margin(margin);
        let buffer = render_with_ruby(&mut editor, &config, 16, 10);
        (0..buffer.area.height)
            .map(|y| row_text(&buffer, y).trim_end().to_string())
            .take_while(|r| !r.contains("NORMAL"))
            .collect()
    };
    let head = |r: Vec<String>, n: usize| r.into_iter().take(n).collect::<Vec<_>>();
    assert_eq!(
        head(rows(Margin::Never), 3),
        ["永和九年歲在癸丑", "暮春之初", "後面一行"],
        "no row above anything, reading and all"
    );
    assert_eq!(
        head(rows(Margin::Dense), 4),
        ["ㄩㄥˇ", "永和九年歲在癸丑", "暮春之初", "後面一行"],
        "only the row the reading is over"
    );
    assert_eq!(
        head(rows(Margin::Loose), 5),
        ["ㄩㄥˇ", "永和九年歲在癸丑", "", "暮春之初", "後面一行"],
        "both rows of the read line; the unread line keeps none"
    );
    assert_eq!(
        head(rows(Margin::Always), 6),
        ["ㄩㄥˇ", "永和九年歲在癸丑", "", "暮春之初", "", "後面一行"],
        "every row"
    );
}

#[test]
fn a_loose_page_keeps_its_air_over_the_tail_of_a_read_paragraph() {
    let mut editor = editor_with("<ruby>永<rt>ㄩㄥˇ</rt></ruby>和九年歲在癸丑暮春之初\n後面一行");
    // About the text's own cells: no scrollbar's column.
    editor.set_scrollbar(false);
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.command_line = false;
    editor.execute(":view-margin always").unwrap();
    let buffer = render_with_ruby(&mut editor, &config, 16, 10);
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| row_text(&buffer, y).trim_end().to_string())
        .collect();
    assert_eq!(
        &rows[..6],
        ["ㄩㄥˇ", "永和九年歲在癸丑", "", "暮春之初", "", "後面一行",],
        "air over the tail as well as over the head: {rows:#?}"
    );
    // …and the caret is placed off the same count, so a page that lost the
    // row would put it on the wrong line of the terminal.
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('j'));
    let (_, caret) = render_caret(&editor, &config, 16, 10);
    assert_eq!(caret.map(|p| p.y), Some(5), "{rows:#?}");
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

/// **A photograph of a 項目 search has the results in it**.
///
/// The scan runs *after* a frame in the loop, on purpose: that frame is
/// the one whose header says 「正在找…」, so walking a book is visible
/// rather than looking like a freeze. A still picture has no second frame,
/// so without the same call here `--shot` would photograph 「正在找…」 for
/// ever — and a picture is how this repo reviews the front end. The fourth
/// of this family, after 字典, the inline candidate and the settings page.
#[test]
fn a_photograph_of_a_search_over_files_has_the_results_in_it() {
    let dir = tmp().join(format!("yumete-shot-find-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("一.md"), "那年冬天很冷。\n").unwrap();
    std::fs::write(dir.join("二.md"), "冷得出奇。\n").unwrap();
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.open_file(dir.join("一.md")).unwrap();

    editor.execute(":search").unwrap();
    // 位置那一格：按兩下 `6`，本文件 → 緩衝區 → 工作路徑（四檔輪替；
    // 號碼在開關那一列的末尾），然後回搜索框打字。
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('6'));
    editor.on_key(Key::Char('6'));
    editor.on_key(Key::Char('k'));
    editor.on_key(Key::Char('i'));
    editor.on_key(Key::Char('冷'));
    editor.on_key(Key::Enter);
    assert!(editor.is_scanning(), "那一趟是欠着的——這正是要拍的那一刻");

    // Warning: **24 行，不是 20**：面板有包含/排除/包含隱藏和忽略三行，
    // 20 行的窗口裏名單只畫得下第一個檔。
    let shot = frame_to_text(
        &mut editor,
        &Config::default(),
        &ImeSession::empty(Scheme::LINGMING),
        80,
        24,
        None,
    );
    assert!(!editor.is_scanning(), "拍完不該還欠着：{shot}");
    assert!(shot.contains("二.md"), "另一個檔要在照片上：{shot}");
    std::fs::remove_dir_all(&dir).ok();
}

/// **豎線＝下一個鍵是字，方塊＝下一個鍵是命令**。
///
/// 六個輸入行一律是豎線：`/`、`:`、`::`、注音、挑選器的查詢、搜索面板的
/// 三個框。不統一會讓人覺得奇怪。
#[test]
fn the_caret_is_a_bar_wherever_a_key_is_a_character() {
    use yumete_core::input::Mode;
    // `SetCursorStyle` 沒有 `Debug`，而它 `Display` 出來的正是那串終端轉義，
    // 三種形狀三個字符串——比記住 `\x1b[5 q` 是哪一個好讀。
    let shape = |mode, vertical, extending| format!("{}", caret_shape(mode, vertical, extending));
    let bar = format!("{}", SetCursorStyle::SteadyBar);
    let under = format!("{}", SetCursorStyle::SteadyUnderScore);
    let block = format!("{}", SetCursorStyle::SteadyBlock);
    assert_ne!(bar, block, "三個形狀真的不一樣");
    // 每一個自己佔一行打字的地方。
    for mode in [
        Mode::Command,
        Mode::Search,
        Mode::Ruby,
        Mode::Picker,
        Mode::Lookfor,
        Mode::Field,
    ] {
        assert!(mode.is_prompt(), "{mode:?} 該是一條輸入行");
        assert_eq!(shape(mode, false, false), bar, "{mode:?}");
        // Warning: **竪排下也是豎線**：提示行、邊欄的框、挑選器都是橫的，
        // 頁面轉了它們不轉。
        assert_eq!(shape(mode, true, false), bar, "{mode:?} 在竪排下");
    }
    // 正文裏那兩檔原樣不動。
    assert_eq!(shape(Mode::Insert, false, false), bar);
    assert_eq!(shape(Mode::Insert, true, false), under, "竪排的槓要橫着");
    assert_eq!(shape(Mode::Normal, false, false), block);
    assert_eq!(shape(Mode::Normal, false, true), under, "v 開着");
}

/// **A value typed in the settings panel has the bar, on a vertical page
/// too**, not an underline. The value is a line of horizontal text,
/// whatever way the page behind it runs.
#[test]
fn typing_a_setting_on_a_vertical_page_has_the_bar() {
    let bar = format!("{}", SetCursorStyle::SteadyBar);
    let block = format!("{}", SetCursorStyle::SteadyBlock);
    let under = format!("{}", SetCursorStyle::SteadyUnderScore);
    let mut editor = editor_with("那年冬天很冷。\n");
    editor.set_layout(WritingLayout::Vertical);
    let (shown, shape) = caret_now(&editor, true);
    assert_eq!(shown, (Mode::Insert, false), "read as typing");
    assert_eq!(
        format!("{shape}"),
        bar,
        "the bar, not the vertical page's underline"
    );
    assert_eq!(
        format!("{}", caret_now(&editor, false).1),
        block,
        "the page behind is in Normal"
    );
    editor.on_key(Key::Char('i'));
    assert_eq!(
        format!("{}", caret_now(&editor, false).1),
        under,
        "the page's own Insert keeps its underline"
    );
    editor.on_key(Key::Esc);
    editor.set_layout(WritingLayout::Horizontal);
    assert_eq!(format!("{}", caret_now(&editor, true).1), bar, "and across");
}

/// **鍵在框裏的時候，正文上不許有光標**。
///
/// `空格 /` 開出來那一下框裏整條是選中的，於是框不交光標位置回來——那一支不許
/// 掉到「把光標放在正文」上去。一根光標在稿子上閃，打的字卻進搜索框；
/// Warning: 而 macOS 的系統輸入法跟着的正是那一格，候選框會畫到稿子上。
#[test]
fn the_manuscript_keeps_no_caret_while_the_keys_are_in_a_box() {
    let mut editor = editor_with("那年冬天很冷。\n");
    // `/冷⏎` 先記下這個詞，再 `:search` 開面板——那一下整條選中。
    editor.on_key(Key::Char('/'));
    editor.on_key(Key::Char('冷'));
    editor.on_key(Key::Enter);
    editor.execute(":search").unwrap();
    assert_eq!(editor.mode(), yumete_core::input::Mode::Field, "鍵在框裏");

    let config = Config::default();
    let [left, _right] = sidebar_columns(&editor, 60);
    // Warning: **驗的是「不在正文裏」，不是「藏起來了」**：`TestBackend` 沒有
    // 「光標藏着」這個狀態可問，`get_cursor_position` 在藏起來的時候照樣
    // 交回 `(0, 0)`。而 `(0, 0)` 本來就在邊欄那一側，所以這一句對兩種情形
    // 說的是同一件事——而那件事正是要守的：鍵在框裏，稿子上就不許有光標。
    let (buf, at) = render_caret(&editor, &config, 60, 12);
    let at = at.expect("總有一個位置");
    assert!(
        at.x < left,
        "整條選中：x={} 該在 {left} 左邊\n{}",
        at.x,
        buffer_text(&buf)
    );

    // 打一個字，選中沒了，光標就該落在框裏——還是不在正文。
    editor.on_key(Key::Char('霜'));
    let (buf, at) = render_caret(&editor, &config, 60, 12);
    let at = at.expect("打字的時候要有光標");
    assert!(
        at.x < left,
        "打字時：x={} 該在 {left} 左邊\n{}",
        at.x,
        buffer_text(&buf)
    );
    assert!(at.y > 0, "而且在框那一行上，不是左上角：{at:?}");
}

/// **一個字簇佔幾格，不是逐字加得出來的**（#422）。
///
/// `Warning: ` 是兩個 `char`（U+26A0 ＋ VS16）：`Warning: ` 單獨一格，跟上 VS16 就成了 emoji
/// 呈現、兩格。`char_width` 一次只看一個字，看不見這件事，於是逐字加出來是
/// **1**，而 `str_width` 與真終端都說 **2**。
///
/// Warning: **寫 `Warning: ` 後面永遠跟一個空格，所以這一族看不出來**——蓋住的是空格。
#[test]
fn a_glyph_made_of_two_chars_takes_both_of_the_cells_it_is_drawn_in() {
    let mut editor = editor_with("\u{26a0}\u{fe0f}後\n");
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    let buffer = render(&editor, &config, 20, 6);
    // Warning: **這一條現在是綠的，留着是釘子。** 普通的橫排正文是把整行交給 ratatui
    // 畫的，而它自己按字簇的寬度推進——所以這條路本來就對。錯的是**我們自己算
    // 欄號**的那些地方（見下一條）。哪天有人把這一行改成逐字畫，這裏會說話。
    assert_eq!(at(&buffer, 0, 0), "\u{26a0}\u{fe0f}", "第一格是它");
    // Warning: **第二格讀不出東西**：`TestBackend` 裏寬字的第二格永遠是空的，所以
    // 驗的是**第三格**——後面那個字有沒有被推到它該在的地方。
    assert_eq!(
        at(&buffer, 2, 0),
        "後",
        "逐字加把 U+26A0 算成一格，後面整行往前挪了一格：{:?}",
        (0..6).map(|x| at(&buffer, x, 0)).collect::<Vec<_>>()
    );
}

/// **同一件事，在表格視圖裏看得見**（#422）。
///
/// 列寬是拿 `str_width` 算的（`Warning: ` ＝ 2），畫是逐字畫的（＝ 1），於是含 `Warning: `
/// 那一行的分隔線比別行往左錯一格。這一條驗的不是某個具體欄號，是**每一行的
/// 分隔線在同一欄**——量和畫給的是不是同一個答案。
#[test]
fn every_row_of_a_grid_puts_its_wall_in_the_same_column() {
    let mut editor = Editor::new();
    let _ = editor.current_buffer_mut().insert(
        0,
        "名稱XX\t說明\n\u{26a0}\u{fe0f}\t有警告\nXX\t有警告\n甲\t有警告\n",
    );
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    assert!(editor.enter_table(), "{}", editor.status());
    let buffer = render(&editor, &config, 40, 10);
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| (0..buffer.area.width).map(|x| at(&buffer, x, y)).collect())
        .collect();
    // Warning: **按格子數，不按字串的 char 下標**：寬字的第二格是空字串，拼起來之後
    // 下標和欄號就不是一回事了（第一版這麼寫，量出來三行都是 0）。
    let wall = |y: u16| -> Vec<u16> {
        (0..buffer.area.width)
            .filter(|&x| at(&buffer, x, y) == "┆")
            .collect()
    };
    let body: Vec<u16> = (0..buffer.area.height)
        .filter(|&y| (0..buffer.area.width).any(|x| at(&buffer, x, y) == "有"))
        .collect();
    assert!(body.len() >= 3, "三行都要在畫面上：\n{}", rows.join("\n"));
    let walls: Vec<Vec<u16>> = body.iter().map(|&y| wall(y)).collect();
    assert!(
        walls.windows(2).all(|w| w[0] == w[1]),
        "含 Warning: 那一行的牆錯位了 {walls:?}：\n{}",
        rows.join("\n")
    );
}

/// **截一行給搜索結果，不許超格，也不許從一個字簇中間切開**（#422）。
///
/// `fit_around` 逐 `char` 累加 `char_width`，而 `Warning: ` 是兩個 `char`：`Warning: ` 算
/// 一格、VS16 算零格，加起來 1，真終端給 2。兩個後果——① 交回來的東西比 `room`
/// 寬，結果行會頂穿面板的右牆；② 長度正好卡在中間的時候，切點落在 `Warning: ` 和 VS16
/// 之間，剩下一個光禿禿的 `Warning: `（一格、另一個字形）和一個沒人要的 VS16。
#[test]
fn a_row_cut_to_fit_never_overruns_and_never_splits_a_glyph() {
    let text = "前面Warning: 中間Warning: 後面的字還有很多很多";
    let chars: Vec<char> = text.chars().collect();
    // 「中間」那兩個字，按 char 數。
    let start = text.chars().take_while(|&c| c != '中').count();
    let mark = start..start + 2;
    assert_eq!(
        chars[mark.clone()].iter().collect::<String>(),
        "中間",
        "靶子對"
    );

    for room in 1..=yumete_cjk::str_width(text) + 2 {
        let (before, lit, after) = fit_around(text, mark.clone(), room);
        let whole = format!("{before}{lit}{after}");
        assert!(
            yumete_cjk::str_width(&whole) <= room,
            "room={room} 交回 {} 格：{whole:?}",
            yumete_cjk::str_width(&whole)
        );
        // 不許出現孤零零的 VS16，也不許出現後面沒跟 VS16 的 U+26A0。
        // Warning: 這一段量的就是那個警告記號本身，所以這裏留着它的碼位。
        for piece in [&before, &lit, &after] {
            assert!(
                !piece.starts_with('\u{fe0f}'),
                "room={room}：一段以 VS16 開頭，字簇被切開了 {piece:?}"
            );
        }
        let kept: String = whole
            .chars()
            .filter(|&c| c == '\u{26a0}' || c == '\u{fe0f}')
            .collect();
        assert!(
            kept.chars().count().is_multiple_of(2),
            "room={room}：U+26A0 和 VS16 的個數對不上 {whole:?}"
        );
    }
}

/// **底紋跱到哪個漢字就塗整個字**。
///
/// Warning: **一道底紋落在漢字的後半格上，整行就沒有了。** 一個漢字佔兩格，而
/// ratatui 把第二格存成一個默認樣式的空格；終端畫完寬字形就**跳過那一格**，
/// 於是塗在那裏的顏色寫進了緩衝區、永遠送不出去。一頁中文看着就是一道忽粗
/// 忽斷的線。半格畫不出來，所以往左退一格塗整個字。
#[test]
fn a_rule_that_lands_inside_a_han_character_tints_the_whole_of_it() {
    let config = Config::default();
    let ink = ink(&config);
    let tint = ink.at(yumete_config::rung::BAND);
    // 一行漢字：每一個佔兩格，所以**奇數欄全是後半格**。
    let mut editor = editor_with(&"那年冬天很冷".repeat(4));
    let band = {
        let buffer = render(&editor, &config, 90, 6);
        (0..90u16)
            .find(|&x| buffer.cell((x, 0)).is_some_and(|c| c.symbol() == "那"))
            .expect("找得到正文第一格")
    };

    // 第 4 欄是「年」的後半格（1-2 那、3-4 年）。
    editor.execute(":rulers 4").unwrap();
    let shot = render(&editor, &config, 90, 6);
    let lead = band + 2;
    assert_eq!(
        shot.cell((lead, 0)).map(|c| c.symbol().to_string()),
        Some("年".into())
    );
    assert!(
        shot.cell((lead, 0)).is_some_and(|c| c.bg == tint),
        "跱在後半格上，塗的是整個「年」"
    );

    // 第 3 欄是同一個字的前半格——塗的還是它，不是左邊那個。
    editor.execute(":rulers 3").unwrap();
    let shot = render(&editor, &config, 90, 6);
    assert!(
        shot.cell((lead, 0)).is_some_and(|c| c.bg == tint),
        "前半格照舊"
    );
    assert!(
        shot.cell((band, 0)).is_none_or(|c| c.bg != tint),
        "不許連左邊那個「那」一起塗"
    );
}

/// **`:rulers` 在指定的欄上鋪一道底紋**（#424）。
///
/// 出廠一道都沒有；`:rulers 80 100 120` 繪製多條。
///
/// Warning: **量的是格子的底色，不是 HTML 的 span 數。** 相鄰同色的格會併成
/// 一個 span，所以數 span 數不出鋪了幾格。
#[test]
fn rulers_tint_the_columns_they_name() {
    let config = Config::default();
    // Warning: 讀墨色要先定明暗，見 §5.12.58——`ink()` 那一支會先定。
    let ink = ink(&config);
    let (paper, tint) = (ink.paper(), ink.at(yumete_config::rung::BAND));
    assert_ne!(paper, tint, "底紋和紙要分得出來");
    let mut editor = editor_with(&format!(
        "{}\n{}\n{}",
        "x".repeat(70),
        "x".repeat(70),
        "x".repeat(70)
    ));
    let gutter = |ed: &Editor| -> u16 {
        // 行號那一條的寬度：第 1 欄畫在它右邊第一格。
        let buffer = render(ed, &config, 90, 8);
        let row = 0;
        (0..90u16)
            .find(|&x| buffer.cell((x, row)).is_some_and(|c| c.symbol() == "x"))
            .expect("找得到正文第一格")
    };
    let band = gutter(&editor);

    // 沒撥的時候一格都不鋪。
    let before = render(&editor, &config, 90, 8);
    assert!(
        (0..90u16).all(|x| before.cell((x, 0)).is_none_or(|c| c.bg != tint)),
        "出廠一道都沒有"
    );

    // 撥兩道：正好那兩欄變色，別的不變。
    editor.execute(":rulers 5 12").unwrap();
    let after = render(&editor, &config, 90, 8);
    for (column, want) in [
        (5u16, true),
        (12, true),
        (4, false),
        (6, false),
        (11, false),
    ] {
        let x = band + column - 1;
        let got = after.cell((x, 0)).map(|c| c.bg == tint).unwrap_or(false);
        assert_eq!(got, want, "第 {column} 欄（x={x}）該不該有底紋");
    }
    // 每一行都鋪，不只第一行。
    assert!(
        (0..3u16).all(|y| after.cell((band + 4, y)).is_some_and(|c| c.bg == tint)),
        "整條鋪下來"
    );

    // `off` 收乾淨。
    editor.execute(":rulers off").unwrap();
    let gone = render(&editor, &config, 90, 8);
    assert!(
        (0..90u16).all(|x| gone.cell((x, 0)).is_none_or(|c| c.bg != tint)),
        "關掉就一格都沒有"
    );

    // 光禿禿的 `:rulers` ＝ 第 80 和第 100 欄。
    editor.execute(":rulers").unwrap();
    assert_eq!(
        editor.rulers(),
        &[80, 100],
        "光禿禿的是兩道：文檔字串一道，代碼一道"
    );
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

/// **一張靜照不許拍到空的挑選器**。
///
/// `press` 等走查等到底，`frame_to` 也要等——不然
/// `ye --files PAT --open --shot`（挑選器是命令行開的，不是鍵開的）拍出來是
/// 「没有符合的」加 `0/0+`，圈還在轉，而同一棵樹命令行十一毫秒就走完了。
///
/// Warning: **這一格與上面那一格說的是兩件事，别合**：那一格要的正是「還没收過」
/// 的樣子（`render_with` 不替人收），這一格要的是「照片裏是跑完的樣子」。
#[test]
fn a_still_picture_waits_for_the_pickers_walk() {
    let dir = tmp().join(format!("yumete-picker-shot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make the fixture");
    std::fs::write(dir.join("一.md"), "一行\n").expect("write");
    let config = Config::default();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('f'));
    let shot = frame_to_text(&mut ed, &config, no_ime(), 80, 24, None);
    assert!(shot.contains("1/1"), "照片裏走查是跑完的：{shot}");
    assert!(!shot.contains("0/0+"), "不是空名單加一個加號：{shot}");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A page that is left alone stays where it is**: after `60G` the first
/// row on the page must not go 49, 48, 49, 48… once a redraw while no key
/// is pressed.
///
/// A jump asks for the middle on every frame until the next key, and with
/// every row two lines tall the middle can be a line out of reach. If the
/// grid answered 「at least that far down」 from one top and 「at most」 from
/// the other, each frame would undo the last. Every height from 14 to 33
/// lines is tried, since only some of them leave the middle out of reach.
#[test]
fn a_grid_left_alone_after_a_jump_does_not_rock() {
    let dir = std::env::temp_dir().join(format!("yumete-rock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("name,note\n");
    for i in 1..=80 {
        text.push_str(&format!("\"r{i} top\nr{i} bottom\",n{i}\n"));
    }
    let csv = dir.join("rock.csv");
    std::fs::write(&csv, &text).unwrap();
    let config = Config::default();
    crate::theme::settle(&config, None);
    // The number in the gutter of the first row drawn under the head.
    let first_row = |buffer: &ratatui::buffer::Buffer| -> Option<usize> {
        (0..buffer.area.height).find_map(|y| {
            let row = row_text(buffer, y);
            if !row.contains(|c: char| ('\u{2500}'..='\u{259f}').contains(&c)) {
                return None;
            }
            let digits: String = row
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.parse().ok()
        })
    };
    for height in 14..=33u16 {
        let mut editor = Editor::new();
        editor.open_file(&csv).unwrap();
        assert!(editor.enter_table(), "{}", editor.status());
        let mut terminal = Terminal::new(TestBackend::new(60, height)).unwrap();
        let mut seats = Seats::default();
        for key in "40G".chars() {
            editor.on_key(Key::Char(key));
        }
        let mut tops = Vec::new();
        for _ in 0..6 {
            terminal
                .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
                .unwrap();
            tops.push(first_row(terminal.backend().buffer()));
        }
        assert!(
            tops.windows(2).all(|pair| pair[0] == pair[1]),
            "{height} lines: the page moved with no key pressed: {tops:?}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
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

/// **The lines a selection touches carry a lit number**: the
/// writing's ink, where every other number is furniture. `x` takes a line
/// and its break, and the line after it stays unlit.
#[test]
fn a_selected_line_has_its_number_in_the_writings_ink() {
    let mut editor = editor_with("one\ntwo\nthree\nfour\n");
    editor.on_key(Key::Char('j'));
    editor.on_key(Key::Char('x'));
    editor.on_key(Key::Char('x'));
    let config = Config::default();
    let buffer = render(&editor, &config, 30, 8);
    let number = |row: u16| {
        (0..6)
            .map(|x| buffer[(x, row)].clone())
            .find(|cell| {
                cell.symbol().trim().chars().all(|c| c.is_ascii_digit())
                    && !cell.symbol().trim().is_empty()
            })
            .and_then(|cell| cell.style().fg)
    };
    let ink = ink(&config);
    assert_eq!(number(0), Some(ink.furniture()), "line 1 is not selected");
    assert_eq!(number(1), Some(ink.text()), "line 2 is");
    assert_eq!(number(2), Some(ink.text()), "and line 3");
    assert_eq!(
        number(3),
        Some(ink.furniture()),
        "line 4 is past the break `x` took"
    );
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

/// Cursor line and top line after `keys` on 250 lines of `line N` in a
/// view `height` rows tall, scrolloff `so`, a frame drawn between keys.
fn view_at_the_end(keymap: &str, height: u16, so: usize, keys: &str) -> (usize, usize) {
    let mut editor = Editor::new();
    editor.execute(":syntax text").unwrap();
    editor.replace_everything(&(1..=250).map(|n| format!("line {n}\n")).collect::<String>());
    editor.execute(&format!(":keymap {keymap}")).unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::None;
    config.editor.command_line = false;
    config.editor.scrolloff = so;
    crate::theme::settle(&config, None);
    editor.set_page(height as usize, 58);
    editor.set_wrap_width(60);
    let mut seats = Seats::default();
    let frame = |editor: &mut Editor, seats: &mut Seats| {
        caret_over_time(editor, &config, seats, 60, height + 1);
        if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
            editor.set_page_span(a, b);
        }
    };
    frame(&mut editor, &mut seats);
    let mut it = keys.chars();
    while let Some(c) = it.next() {
        let key = match c {
            '^' => Key::Ctrl(it.next().unwrap()),
            c => Key::Char(c),
        };
        editor.on_key(key);
        frame(&mut editor, &mut seats);
    }
    let top = seats[editor.live_pane()].drawn_span.map_or(0, |(a, _)| {
        editor.current_buffer().rope().char_to_line(a) + 1
    });
    (editor.cursor_line() + 1, top)
}

/// **helix's view at the end of the file counts the empty line after
/// the closing newline**, which it draws and the cursor can stand on
/// (hx 25.07.1 in a pty, 250 lines at 80x24: 22 rows, scrolloff 5).
/// `gb` lands scrolloff above that line; `C-f` and `C-d` scroll the
/// view their whole step and take the cursor to it, the view stopping
/// with it scrolloff rows down; a half page is the height halved and
/// rounded down.
#[test]
fn under_helix_the_view_at_the_end_counts_the_empty_last_line() {
    let at = |keys: &str| view_at_the_end("helix", 22, 5, keys);
    assert_eq!(at("ge"), (250, 234));
    assert_eq!(at("gegb"), (246, 234));
    assert_eq!(at("gegt"), (239, 234));
    assert_eq!(
        at("geztgt"),
        (246, 241),
        "two margins on seven rows: the lower one wins"
    );
    assert_eq!(at("ge^d"), (251, 245));
    assert_eq!(at("ge^d^d"), (251, 246));
    assert_eq!(at("ge^f"), (251, 246));
    assert_eq!(at(&"zj".repeat(260)), (251, 246));
    assert_eq!(
        view_at_the_end("helix", 11, 5, "^d^d^d"),
        (16, 11),
        "eleven rows: five a half page"
    );
}

/// **vim's view stops with the last line at its top and keeps no
/// scrolloff there** (nvim 0.12, `scripts/oracle/view_sweep.py`, 250
/// lines): `G` then `C-e` scrolls on until line 250 is the top line, the
/// cursor staying on it in its column; `C-y` from there leaves it; `H`
/// and `M` on a page the file ends in keep the window's scrolloff.
#[test]
fn under_vim_the_view_at_the_end_keeps_no_scrolloff() {
    let at = |height: u16, so: usize, keys: &str| view_at_the_end("vim", height, so, keys);
    assert_eq!(at(22, 5, &format!("G{}", "^e".repeat(17))), (250, 246));
    assert_eq!(at(22, 5, &format!("G{}", "^e".repeat(24))), (250, 250));
    assert_eq!(at(22, 0, &format!("G{}", "^e".repeat(24))), (250, 250));
    assert_eq!(at(7, 3, "Gzt^y"), (250, 246));
    assert_eq!(at(22, 5, "GztH"), (250, 245));
    assert_eq!(at(22, 5, "GztM"), (250, 245));
    assert_eq!(at(10, 5, "GztH"), (249, 245));
}

mod candidate_panel;
mod hover_and_floats;
mod input_method;
mod menus_and_hud;
mod pickers_and_search;
mod settings_panel;
mod status_and_tabs;
