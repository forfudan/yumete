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

/// The rows of a horizontal page as text, the gutter included.
fn page_rows(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| row_text(buffer, y).trim_end().to_string())
        .collect()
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

mod candidate_panel;
mod carets_and_glyphs;
mod gutter_and_marks;
mod horizontal_page;
mod hover_and_floats;
mod input_method;
mod menus_and_hud;
mod pickers_and_search;
mod ruby_and_meter;
mod scrollbars;
mod settings_panel;
mod status_and_tabs;
mod tables_and_grids;
mod vertical_page;
mod views_and_scrolling;
