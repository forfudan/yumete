//! Running programs and the browser preview: shell and filter commands, the
//! preview page, conversion and answers from background work.

use super::*;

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
            super::run_for_language(
                &mut editor,
                &config,
                &run,
                &crate::server::Servers::default()
            ),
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

/// **`:format` on a `.mojo` runs the project's own `mojo`**, wherever it was
/// installed — `.venv/bin` by uv or pip, `.pixi/envs/<env>/bin` by pixi —
/// once the folder is trusted, and a pixi one in its environment.
///
/// Until then the trust question is put and the text is left as it was.
#[cfg(unix)]
#[test]
fn mojo_formats_with_the_projects_own_mojo_once_the_folder_is_trusted() {
    use std::os::unix::fs::PermissionsExt;
    use yumete_core::say;
    for (case, bin) in [("venv", ".venv/bin"), ("pixi", ".pixi/envs/default/bin")] {
        let dir =
            std::env::temp_dir().join(format!("yumete-mojo-format-{case}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join(bin)).unwrap();
        std::fs::create_dir_all(dir.join(".pixi/envs/default/share/max")).unwrap();
        // A stand-in for `mojo format -q -`: refuses any other arguments,
        // capitalises standard input, and says which MODULAR_HOME it got.
        let mojo = dir.join(bin).join("mojo");
        std::fs::write(
            &mojo,
            "#!/bin/sh
[ \"$1 $2 $3\" = \"format -q -\" ] || exit 3
             tr a-z A-Z
printf '%s' \"${MODULAR_HOME:-none}\"
",
        )
        .unwrap();
        std::fs::set_permissions(&mojo, std::fs::Permissions::from_mode(0o755)).unwrap();
        let file = dir.join("src").join("a.mojo");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "fn main():\n    pass\n").unwrap();

        let mut editor = Editor::new();
        editor.open_file(&file).unwrap();
        // The factory's runner and no servers, so trusting starts nothing.
        let config = Config {
            language: yumete_config::factory_runners(),
            ..Config::default()
        };
        let run = yumete_core::editor::LanguageRun {
            verb: "format".to_string(),
            language: "mojo".to_string(),
            path: file.clone(),
        };
        let mut servers = crate::server::Servers::default();
        assert_eq!(
            super::run_for_language(&mut editor, &config, &run, &servers),
            say!("language.waits-for-trust", "format", "mojo"),
            "{case}"
        );
        assert!(editor.query().is_some(), "{case}: the question is put");
        assert_eq!(editor.current_buffer().text(), "fn main():\n    pass\n");

        // `:workspace-trust` finds the folder by the formatter's program.
        servers.obey(
            yumete_core::editor::LspControl::Trust(None),
            &mut editor,
            &config,
        );
        assert_eq!(
            super::run_for_language(&mut editor, &config, &run, &servers),
            say!("language.replaced", "format"),
            "{case}"
        );
        let text = editor.current_buffer().text();
        assert!(
            text.starts_with("FN MAIN():\n    PASS\n"),
            "{case}: {text:?}"
        );
        match case {
            "pixi" => assert!(text.ends_with("share/max"), "{text:?}"),
            _ => assert!(text.ends_with("none"), "a .venv is run as it is: {text:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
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
