//! The command line and the commands that do not belong to another topic:
//! the prompt and its history, help, switches and settings, script conversion,
//! shell and filter commands, `:sort`, export and shots.

use super::*;

/// **每一張值表都答得出「我現在是哪一檔」**。
///
/// `Param::Words` 自己的註釋寫着一張值表「幾乎總該」有個缺省，理由是「a setting
/// that cannot answer 「which am I now」 is a setting with a hole in it」。
/// `:indent-hint` 也一樣：光打它不許答「不認得「」」——問的人連問了什麼都没說，
/// 編輯器不該怪他說錯了。
#[test]
fn a_bare_setting_command_answers_which_one_it_is_now() {
    let mut ed = typed("那年冬天\n");
    ed.execute(":indent-hint").unwrap();
    assert!(
        ed.status().contains(&say!("layout.indent-hint", "none")),
        "{}",
        ed.status()
    );

    // 設一檔，再問一次，答的是那一檔。
    ed.execute(":indent-hint color").unwrap();
    let after = ed.status().to_string();
    ed.execute(":indent-hint").unwrap();
    assert_eq!(ed.status(), after, "問一次不該把它改掉");

    // 給一個不認得的詞，照舊是「不認得」。
    assert!(ed.execute(":indent-hint nope").is_err());
}

#[test]
fn a_shot_names_a_file_and_waits_for_the_frame_it_is_a_picture_of() {
    let dir = tmp().join(format!("yumete-shot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chapter.md");
    std::fs::write(&path, "永和九年。\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();

    // **Bare `:shot` is the clipboard**, which is what a person who says
    // 「截個圖」 means. It names no file, so no guard applies to it.
    ed.execute(":shot").unwrap();
    assert_eq!(ed.take_screenshot_request(), Some(ShotJob::Screen));
    // …and taking it takes it: one `:shot`, one picture.
    assert_eq!(ed.take_screenshot_request(), None);
    // `screen` says the same thing out loud.
    ed.execute(":shot screen").unwrap();
    assert_eq!(ed.take_screenshot_request(), Some(ShotJob::Screen));

    // Nothing is written here either: the picture is of the frame that has
    // not been drawn yet, so all `:shot html` may do is say which file.
    ed.execute(":shot html").unwrap();
    let Some(ShotJob::Page { target, text }) = ed.take_screenshot_request() else {
        panic!("no page parked: {}", ed.status());
    };
    assert!(!text, "html keeps its colours");
    // Not beside the manuscript, and dated — so it never collides.
    assert_eq!(target.parent(), Some(downloads_dir().as_path()));
    let name = target.file_name().unwrap().to_string_lossy().into_owned();
    let (stem, when) = name
        .strip_suffix(".html")
        .and_then(|n| n.rsplit_once('_'))
        .unwrap_or_else(|| panic!("{name} is not 章_年月日時分秒.html"));
    assert_eq!(stem, "chapter");
    assert_eq!(when.len(), 14, "{name}");
    assert!(when.chars().all(|c| c.is_ascii_digit()), "{name}");
    assert!(!dir.join("chapter.shot.html").exists());

    // **The word says the format**, not the extension — no path has to be
    // spelled out to reach it.
    ed.execute(":shot txt").unwrap();
    let Some(ShotJob::Page { target, text }) = ed.take_screenshot_request() else {
        panic!("no page parked: {}", ed.status());
    };
    assert!(text, "txt drops them");
    assert!(
        target.to_string_lossy().ends_with(".txt"),
        "{}",
        target.display()
    );

    // `png` is the other picture entirely — the window, taken by the
    // platform, but kept rather than pasted.
    ed.execute(":shot png").unwrap();
    let Some(ShotJob::Png { target }) = ed.take_screenshot_request() else {
        panic!("no png parked: {}", ed.status());
    };
    assert_eq!(target.parent(), Some(downloads_dir().as_path()));

    // A name given is a name kept — and a **relative** one is reckoned from the
    // working directory, like every other path typed into a command, not
    // handed to the operating system to resolve against **the process's cwd**.
    ed.execute(":shot txt page.txt").unwrap();
    assert_eq!(
        ed.take_screenshot_request(),
        Some(ShotJob::Page {
            target: ed.working_dir().join("page.txt"),
            text: true,
        })
    );
    // 絕對路徑原樣過去。
    let named = tmp().join("yumete-shot-absolute.txt");
    ed.execute(&format!(":shot txt {}", named.display()))
        .unwrap();
    assert_eq!(
        ed.take_screenshot_request(),
        Some(ShotJob::Page {
            target: named,
            text: true
        })
    );

    // A scratch buffer has no name to derive one from, exactly as an
    // export has not — but it may still photograph the screen.
    let mut scratch = Editor::new();
    assert!(matches!(
        scratch.execute(":shot html"),
        Err(EditorError::NoFileName)
    ));
    scratch.execute(":shot").unwrap();
    assert_eq!(scratch.take_screenshot_request(), Some(ShotJob::Screen));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_shot_refuses_a_file_that_is_already_there_and_one_that_is_open() {
    let dir = tmp().join(format!("yumete-shot2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chapter.md");
    std::fs::write(&path, "永和九年。\n").unwrap();
    let taken = dir.join("已經有了.html");
    std::fs::write(&taken, "早就在這裏了\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();

    // A dated name cannot collide, so the guard is only ever reached by a
    // name the writer spelled out. Already there: refused, and nothing is
    // parked for the front end — otherwise the refusal would be printed
    // and the file written anyway.
    ed.execute(&format!(":shot html {}", taken.display()))
        .unwrap();
    assert_eq!(ed.take_screenshot_request(), None);
    assert!(ed.status().contains("已經有了.html"), "{}", ed.status());

    // The bang is the answer, the same one `:export!` takes.
    ed.execute(&format!(":shot! html {}", taken.display()))
        .unwrap();
    assert_eq!(
        ed.take_screenshot_request(),
        Some(ShotJob::Page {
            target: taken.clone(),
            text: false,
        })
    );

    // Never onto a file this editor is holding: the chapter itself is the
    // one a hurried `:shot!` would otherwise overwrite with a picture.
    ed.execute(&format!(":shot! html {}", path.display()))
        .unwrap();
    assert_eq!(ed.take_screenshot_request(), None);

    // And the bang on the clipboard is refused rather than ignored —
    // there is nothing there to overwrite, and a `!` that does nothing is
    // how a person comes to believe it did something.
    ed.execute(":shot!").unwrap();
    assert_eq!(ed.take_screenshot_request(), None);
    assert!(ed.status().contains('!'), "{}", ed.status());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn export_names_the_file_after_the_chapter_and_carries_the_layout() {
    let dir = tmp().join(format!("yumete-ex-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chapter.md");
    std::fs::write(&path, "# 第一章\n\n<ruby>永<rt>ㄩㄥˇ</rt></ruby>和九年。\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.set_layout(crate::zong::Layout::Vertical);
    ed.set_hanging_punctuation(true);
    ed.execute(":export html").unwrap();

    // Named after the chapter, not after the format — and set by the
    // export's settings, not by how the editing window shows the draft.
    let out = std::fs::read_to_string(dir.join("chapter.html")).unwrap();
    assert!(!out.contains("writing-mode: vertical-rl"), "{out}");
    assert!(!out.contains("hanging-punctuation"), "{out}");
    assert!(out.contains("<h1 id=\"第一章\">第一章</h1>"), "{out}");
    // The export's own words carry it.
    ed.execute(":export! html vertical hanging").unwrap();
    let out = std::fs::read_to_string(dir.join("chapter.html")).unwrap();
    assert!(out.contains("writing-mode: vertical-rl"), "{out}");
    assert!(out.contains("hanging-punctuation"), "{out}");

    // A scratch buffer has no name to derive one from.
    let mut ed = Editor::new();
    assert!(matches!(
        ed.execute(":export html"),
        Err(EditorError::NoFileName)
    ));

    std::fs::remove_dir_all(&dir).ok();
}

/// 繁體 to 繁體 is a 字形 table and nothing else — no OpenCC at all (#241).
#[test]
fn mainland_glyphs_need_no_program_at_all() {
    let mut ed = typed("他說內人在裏面，吳先生溫了酒。\n");
    assert!(ed.execute("convert t c").is_ok());
    assert!(ed.take_shell_request().is_none(), "nothing to run");
    assert_eq!(
        ed.current_buffer().text(),
        "他説内人在裏面，吴先生温了酒。\n"
    );
    // One edit, so one `u` takes the book back.
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "他說內人在裏面，吳先生溫了酒。\n"
    );
}

/// Everything else is OpenCC's, linked in: the buffer is converted inside
/// `execute`, nothing is handed to a shell, and one `u` undoes it (#241).
#[test]
fn simplified_to_traditional_is_converted_in_place() {
    let mut ed = typed("他说内人在里面。\n");
    assert!(ed.execute("convert s c").is_ok());
    assert!(ed.take_shell_request().is_none(), "no program is run");
    // OpenCC's s2t, then the 字形 table on top of it.
    assert_eq!(ed.current_buffer().text(), "他説内人在裏面。\n");
    assert!(ed.status().contains('2'), "how much moved: {}", ed.status());
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "他说内人在里面。\n",
        "one undo step"
    );
}

/// **No `opencc` on `PATH`, no difference** (#241): the conversion never looks
/// for a program. Run in a child test process with an empty `PATH`, so the
/// tests beside it that do run programs keep theirs.
#[test]
fn convert_works_with_an_empty_path() {
    const MARK: &str = "YUMETE_TEST_EMPTY_PATH";
    if std::env::var_os(MARK).is_none() {
        let me = std::env::current_exe().expect("the test binary");
        let out = std::process::Command::new(me)
            .args([
                "--exact",
                "editor::tests::commands::convert_works_with_an_empty_path",
                "--nocapture",
            ])
            .env("PATH", "")
            .env(MARK, "1")
            .output()
            .expect("the test binary runs");
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{said}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(said.contains("1 passed"), "the child ran the test: {said}");
        return;
    }
    assert_eq!(
        std::env::var_os("PATH").as_deref(),
        Some(std::ffi::OsStr::new(""))
    );
    let mut ed = typed("头发干燥，后面还有。\n");
    assert!(ed.execute("convert s t").is_ok());
    assert_eq!(ed.current_buffer().text(), "頭髮乾燥，後面還有。\n");
    assert!(ed.execute("convert t s").is_ok());
    assert_eq!(ed.current_buffer().text(), "头发干燥，后面还有。\n");
}

/// A pair OpenCC cannot do is refused before anything is touched, and the
/// refusal says where to look (#241).
#[test]
fn a_pair_opencc_cannot_do_is_refused_rather_than_attempted() {
    let mut ed = typed("なにか\n");
    for line in [
        "convert jp s",
        "convert c g",
        "convert s s",
        "convert! s t",
        "convert! s hk",
        "convert! hk s",
    ] {
        assert!(ed.execute(line).is_ok(), "{line}");
        assert!(
            ed.take_shell_request().is_none(),
            "{line} spawned something ({})",
            ed.status()
        );
        assert!(!ed.status().is_empty(), "{line} said nothing");
        assert_eq!(ed.current_buffer().text(), "なにか\n", "{line} edited");
    }
    // A word that is not a side at all is a parse error, so the `:` line
    // stays open with what was typed.
    assert!(ed.execute("convert s zh").is_err());
}

/// **`:convert!` 連詞一起換**（#241），用那一下 `!` 說，不用第三個參數。
/// [`Editor::execute`] 在解析之前不許削掉那個 `!`，否則它到不了這條命令手上，默默跑
/// 了只換字的那一套。
#[test]
fn convert_with_a_bang_changes_the_words_too() {
    let mut ed = typed("内存不足\n");
    assert!(ed.execute("convert! s tw").is_ok());
    assert_eq!(ed.current_buffer().text(), "記憶體不足\n");

    // And without it, the character-only config.
    let mut ed = typed("内存不足\n");
    assert!(ed.execute("convert s tw").is_ok());
    assert_eq!(ed.current_buffer().text(), "內存不足\n");
}

/// **`!` between 簡體 and 香港繁體 is not a route** (#241): the refusal is the
/// ordinary 「no word-level variant」 one, and the text is left alone.
#[test]
fn convert_with_a_bang_to_hong_kong_is_refused() {
    let mut ed = typed("内存不足\n");
    assert!(ed.execute("convert! s hk").is_ok());
    assert_eq!(ed.current_buffer().text(), "内存不足\n");
    let said = ed.status().to_string();
    assert!(ed.execute("convert! s t").is_ok());
    assert_eq!(
        said.replace("hk", "t"),
        ed.status(),
        "the same refusal as any pair without words"
    );
    // Without the bang Hong Kong works.
    assert!(ed.execute("convert s hk").is_ok());
    assert_eq!(ed.current_buffer().text(), "內存不足\n");
}

/// `:convert` alone explains rather than guessing a direction (#241).
#[test]
fn convert_on_its_own_says_what_it_can_do() {
    let mut ed = typed("甲\n");
    let before = ed.buffer_count();
    assert!(ed.execute("convert").is_ok());
    assert_eq!(ed.buffer_count(), before + 1, "a listing");
    let out = ed.current_buffer().text();
    for side in ["s", "tw", "hk", "jp", "c", "g"] {
        assert!(out.contains(side), "{side} missing from:\n{out}");
    }
    assert!(out.contains('!'), "and where the bang works:\n{out}");
    // 日本新字体 has no way back to 簡體, and the page must not offer one.
    let jp = out
        .lines()
        .find(|l| l.trim_start().starts_with("jp  →"))
        .unwrap_or_else(|| panic!("no jp row:\n{out}"));
    assert!(!jp.contains(" s"), "{jp}");
}

#[test]
fn a_bang_sends_the_selection_through_a_command() {
    let mut ed = typed("丙\n甲\n乙\n");

    // Warning: **`|`, not `!`**. The key that replaces the selection with a
    // command's output is helix's `|`; `!` there *inserts* the output in
    // front and leaves the text alone — a helix hand pressing `!date⏎` must
    // not watch a paragraph vanish.
    //
    // The key opens the command line with the verb already typed, so it is a
    // shortcut rather than a second mechanism — and pressing it by accident
    // shows what it was about to do.
    ed.goto_line(1);
    press(&mut ed, "x");
    press(&mut ed, "x");
    press(&mut ed, "x");
    ed.on_key(Key::Char('|'));
    assert_eq!(ed.mode(), Mode::Command);
    assert_eq!(ed.prompt(), Some((":", "pipe ")));

    // Running it asks the front end, with the selection as the input.
    for c in "tr -d ' '".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    let asked = ed.take_shell_request().expect("a command to run");
    assert_eq!(asked.line, "tr -d ' '");
    assert_eq!(
        asked.how,
        How::Pipe("丙\n甲\n乙\n".to_string(), crate::editor::Put::Replace)
    );

    // What it says goes back in place of what it was given, as one edit.
    ed.provide_pipe_output("丙甲乙\n", crate::editor::Put::Replace);
    assert_eq!(ed.current_buffer().text(), "丙甲乙\n");
    ed.on_key(Key::Char('u'));
    assert_eq!(
        ed.current_buffer().text(),
        "丙\n甲\n乙\n",
        "one `u` takes it back"
    );

    // `:sh` is the other one: nothing is replaced, the answer comes back in
    // a buffer of its own.
    ed.execute("sh wc -l").unwrap();
    let asked = ed.take_shell_request().unwrap();
    assert_eq!(asked.how, How::Capture);
    let before = ed.buffer_count();
    ed.provide_shell_output("wc -l", "3\n");
    assert_eq!(ed.buffer_count(), before + 1);
    assert!(
        ed.current_buffer().text().contains("$ wc -l"),
        "what was run"
    );
    assert!(ed.current_buffer().display_name().contains("wc -l"));
}

#[test]
fn ctrl_z_asks_the_front_end_to_suspend() {
    // helix's and vim's `C-z`: the front end gives the terminal back.
    for vim in [false, true] {
        let mut ed = if vim {
            typed_vim("那年\n")
        } else {
            typed("那年\n")
        };
        assert!(!ed.take_suspend_request());
        ed.on_key(Key::Ctrl('z'));
        assert!(ed.take_suspend_request(), "vim: {vim}");
        assert!(!ed.take_suspend_request(), "asked once");
    }
}

#[test]
fn unknown_command_is_reported() {
    let mut ed = Editor::new();
    assert!(matches!(
        ed.execute(":frobnicate"),
        Err(EditorError::Command(CommandError::Unknown(_)))
    ));
}

/// A reading and a picker's query are typed text, and typed text is edited
/// in the middle.
#[test]
fn every_prompt_has_a_caret() {
    // Ruby mode: type a reading, go back into it, fix it.
    let mut ed = typed("那年冬天。\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Char('v'));
    ed.execute(":ruby").unwrap();
    assert_eq!(ed.mode(), Mode::Ruby, "{}", ed.status());
    for c in "hàn".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Left);
    ed.on_key(Key::Left);
    ed.on_key(Key::Char('X'));
    assert_eq!(ed.prompt().map(|(_, line)| line), Some("hXàn"));
    ed.on_key(Key::Home);
    ed.on_key(Key::Char('Z'));
    assert_eq!(ed.prompt().map(|(_, line)| line), Some("ZhXàn"));
    assert_eq!(ed.prompt_before_caret(), "Z");
    ed.on_key(Key::Esc);

    // The picker's query, the same way — and with one state there is no `i`
    // to press first.
    let mut ed = typed("那年冬天。\n");
    ed.open_buffer_picker();
    for c in "abc".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Left);
    ed.on_key(Key::Backspace);
    assert_eq!(ed.picker().map(|p| p.query()), Some("ac"));
    // `C-a`: a helix picker's `Home` is its first entry.
    ed.on_key(Key::Ctrl('a'));
    ed.on_key(Key::Delete);
    assert_eq!(ed.picker().map(|p| p.query()), Some("c"));
    assert_eq!(ed.picker().map(|p| p.caret()), Some(0));
}

/// A preview server is a running thing: `:preview` while one is up asks
/// *where* it is, not for a second one.
/// `:help` is written from what the editor actually runs on.
/// `:markdown` writes the pieces a manuscript keeps needing.
#[test]
fn markdown_writes_a_footnote_and_a_table() {
    let mut ed = typed("那年冬天[^2]，山下起了大雪。\n\n[^2]: 據縣志。\n");
    press(&mut ed, "gg");
    press(&mut ed, "llll");

    // **The next free number**, not one more than the last: 2 is taken.
    ed.execute(":markdown-footnote").unwrap();
    let text = ed.current_buffer().text();
    assert!(text.contains("[^1]"), "{text}");
    assert!(text.contains("[^1]: "), "and its note is opened: {text}");
    assert_eq!(ed.mode(), Mode::Insert, "the cursor is in the note");
    // Typing goes into the note, not into the sentence.
    type_keys(&mut ed, "說法不一");
    assert!(ed.current_buffer().text().contains("[^1]: 說法不一"));
    ed.on_key(Key::Esc);

    // An inline note leaves the cursor between the brackets.
    let mut ed = typed("那年冬天。\n");
    press(&mut ed, "gg");
    ed.execute(":markdown-footnote-inline").unwrap();
    assert_eq!(ed.mode(), Mode::Insert);
    type_keys(&mut ed, "存疑");
    assert!(
        ed.current_buffer().text().starts_with("^[存疑]"),
        "{}",
        ed.current_buffer().text()
    );
}

#[test]
fn help_is_the_editor_describing_itself() {
    let mut ed = typed("那年冬天。\n");
    ed.execute(":help").unwrap();
    let text = ed.current_buffer().text();
    assert!(ed.buffer_name().contains("help"), "{}", ed.buffer_name());
    // Every key the Space menu declares is in it, because it is *made* of
    // that list rather than written beside it.
    for (key, _) in super::groups::SPACE.menu(&super::groups::Context::for_docs()) {
        // 鍵名走同一支：空格鍵在表裏是 `' '`，畫出來是 `␣`。
        assert!(
            text.contains(&format!("\u{2423}{key}")),
            "\u{2423}{key} missing"
        );
    }
    assert!(text.contains("g/") && text.contains("gd"), "{text}");

    // …and the command section is the parser's own table.
    ed.execute(":help commands").unwrap();
    let text = ed.current_buffer().text();
    for entry in crate::command::COMMANDS {
        assert!(
            text.contains(&format!(":{}", entry.name)),
            "{} missing",
            entry.name
        );
    }
    // Aliases go in the reader's brackets: full-width in Chinese, ASCII after
    // a space in English.
    let aliased = crate::command::COMMANDS
        .iter()
        .find(|e| !e.aliases.is_empty())
        .expect("an alias");
    let spelt = say!("label.in-brackets", aliased.aliases.join(" "));
    assert!(
        text.contains(&format!("`:{}`{spelt}", aliased.name)),
        "{text}"
    );
    let brackets = &crate::messages::table()["label.in-brackets"];
    assert_eq!((brackets.zhs, brackets.en), ("（{0}）", " ({0})"));

    // A section that does not exist says which ones do.
    ed.execute(":help 火星文").unwrap();
    assert!(ed.status().contains("chinese"), "{}", ed.status());
}

/// §5.2.2 fault 5: the built-in help taught a command that errors.
///
/// The help and the parser are two files that need not meet: `:help` can
/// teach `:segment on` while the parser asserts `parse(":segment")` is an
/// error. So every `:` the help writes out is read back by the parser that
/// has to run it.
#[test]
fn the_help_teaches_no_command_the_parser_refuses() {
    for page in [
        Editor::new().help_common(),
        Editor::help_chinese(),
        Editor::help_vertical(),
        Editor::new().help_table(),
    ] {
        for line in page.lines() {
            // The pages are lists of `` `keys` — 說明 ``; only the rows
            // whose keys start with `:` are commands.
            let Some(rest) = line.strip_prefix("- `:") else {
                continue;
            };
            let Some(command) = rest.split('`').next() else {
                continue;
            };
            assert!(
                crate::command::parse(&format!(":{command}")).is_ok(),
                "`:help` teaches `:{command}`, which the parser refuses: {:?}",
                crate::command::parse(&format!(":{command}"))
            );
        }
    }
}

#[test]
fn the_prompt_can_be_edited_in_the_middle() {
    // A typo in a long `:%s` need not mean backspacing through all of it.
    let mut ed = typed("一二三\n");
    ed.on_key(Key::Char(':'));
    for c in "s/x/y/".chars() {
        ed.on_key(Key::Char(c));
    }
    assert_eq!(ed.prompt(), Some((":", "s/x/y/")));
    // Back over the closing `/`, fix the letter, and the tail is still there.
    ed.on_key(Key::Left);
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Char('z'));
    assert_eq!(ed.prompt(), Some((":", "s/x/z/")));
    assert_eq!(ed.prompt_caret(), 5, "the caret stayed where the edit was");
    ed.on_key(Key::Home);
    assert_eq!(ed.prompt_caret(), 0);
    ed.on_key(Key::End);
    assert_eq!(ed.prompt_caret(), 6);
    // `C-w` takes a word back, `C-u` the whole line.
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char(':'));
    for c in "sh wc -w".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Ctrl('w'));
    assert_eq!(ed.prompt(), Some((":", "sh wc ")));
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.prompt(), Some((":", "")));

    // A full-width space is three bytes, and `byte index + 1` lands inside
    // it — a Chinese writer types one without thinking about it.
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char(':'));
    for c in "grep 甲　乙".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Ctrl('w'));
    assert_eq!(ed.prompt(), Some((":", "grep 甲　")));
}

#[test]
fn the_prompt_remembers_what_was_typed_at_it() {
    let mut ed = typed("一二三\n");
    for line in ["toc", "w"] {
        ed.on_key(Key::Char(':'));
        for c in line.chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
    }
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Up);
    assert_eq!(ed.prompt(), Some((":", "w")), "the newest first");
    ed.on_key(Key::Up);
    assert_eq!(ed.prompt(), Some((":", "toc")));
    ed.on_key(Key::Up);
    assert_eq!(
        ed.prompt(),
        Some((":", "toc")),
        "and it stops at the oldest"
    );
    ed.on_key(Key::Down);
    assert_eq!(ed.prompt(), Some((":", "w")));
    // **它停在最新那一條，不回到空行**（照 helix 的 `change_history`：兩頭都是夾，
    // 不是繞）。vim 的 `c_<Down>` 會把原來那一行還回來，兩個參考實現在這一處不同，
    // 跟的是 helix。空行用 `C-u`。
    ed.on_key(Key::Down);
    assert_eq!(ed.prompt(), Some((":", "w")), "and it stops at the newest");
    // **從沒走過的空行上，兩個方向各從一頭起**：往回是最新，往前是最舊。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Down);
    assert_eq!(
        ed.prompt(),
        Some((":", "toc")),
        "forward from a fresh prompt is the oldest"
    );
    ed.on_key(Key::Down);
    assert_eq!(ed.prompt(), Some((":", "w")));
    ed.on_key(Key::Esc);

    // The search prompt keeps its own, because patterns and commands are
    // not the same list.
    press(&mut ed, "/二");
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Up);
    assert_eq!(ed.prompt(), Some(("/", "二")));
}

#[test]
fn command_mode_runs_the_colon_line_and_quit_signals() {
    let mut ed = Editor::new();
    // Type some text so the buffer is modified.
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "hi");
    ed.on_key(Key::Esc);

    // :q on a modified buffer is refused, and the status line says so.
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.mode(), Mode::Command);
    type_keys(&mut ed, "q");
    assert_eq!(ed.on_key(Key::Enter), KeyOutcome::Continue);
    assert!(!ed.status().is_empty());

    // :q! quits.
    ed.on_key(Key::Char(':'));
    type_keys(&mut ed, "q!");
    assert_eq!(ed.on_key(Key::Enter), KeyOutcome::Quit);
}

/// **格式化換的是整份稿子，不是光標底下那一個字**。
///
/// `:format` 的 `kind = "filter"` 把**整個緩衝**餵給外面那個程序，所以回來那一段
/// 不許交給 `provide_pipe_output`——那一支換的是**選區**。Normal 模式下選區是一個
/// 字，整份格式化好的稿子就會貼在那一個字上，原文原封不動留在後面。
#[test]
fn a_filter_over_the_whole_buffer_replaces_the_whole_buffer() {
    let mut ed = typed("aaa\nbbb\nccc\n");
    ed.execute(":1").unwrap();
    ed.provide_formatted_text("AAA\nBBB\nCCC\n");
    assert_eq!(ed.current_buffer().text(), "AAA\nBBB\nCCC\n");
    // 一個撤回點。
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "aaa\nbbb\nccc\n");
    // 一模一樣就什麼都不做——不佔一個撤回點，也不把緩衝標成改過的。
    let before = ed.current_buffer().revision();
    ed.provide_formatted_text("aaa\nbbb\nccc\n");
    assert_eq!(ed.current_buffer().revision(), before, "没變就別動");
}

#[test]
fn a_bare_number_on_the_command_line_is_a_line_number() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "一\n二\n三\n")
        .expect("the fixture buffer is writable");
    ed.execute(":2").unwrap();
    assert_eq!(ed.cursor_line(), 1);
    ed.execute(":goto 3").unwrap();
    assert_eq!(ed.cursor_line(), 2);
}

/// What is typed on the settings panel stays out of the command history:
/// its `:w` and `:q` are the panel's, and `Up` on the editor's command line
/// must not walk back into them.
#[test]
fn the_settings_panel_leaves_no_command_history() {
    let mut ed = Editor::new();
    let typed = |ed: &mut Editor, line: &str| {
        ed.on_key(Key::Char(':'));
        for c in line.chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
    };
    typed(&mut ed, "count");
    ed.set_settings_open(true);
    typed(&mut ed, "w");
    ed.set_settings_open(false);
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Up);
    assert_eq!(
        ed.prompt().map(|(_, line)| line.to_string()).as_deref(),
        Some("count")
    );
}

/// **helix 的 shell 四件**。
///
/// Warning: helix 的 `|` 用輸出換掉選區，而 helix 的 `!` 是**插在前面、原文不動**
/// ——拼混了會丟字。四個鍵各歸各的，而且**只有兩個把選區餵給命令**（`shell_impl`：
/// `Replace | Ignore => true`）。
#[test]
fn bang_opens_the_command_line_at_a_shell_command_under_either_keymap() {
    for vim in [false, true] {
        let mut ed = if vim {
            typed_vim("甲\n")
        } else {
            typed("甲\n")
        };
        ed.on_key(Key::Char('!'));
        assert_eq!(
            ed.prompt().map(|(_, text)| text.to_string()).as_deref(),
            Some("!"),
            "vim {vim}"
        );
        ed.on_key(Key::Esc);
        assert!(ed.prompt().is_none(), "Esc lets it go (vim {vim})");
        assert_eq!(
            ed.current_buffer().text(),
            "甲\n",
            "nothing written (vim {vim})"
        );
    }
    // Off, vim's `!` is unbound again: no command line.
    let mut ed = typed_vim("甲\n");
    let mut flavor = yumete_cjk::Flavor::default();
    flavor
        .items
        .insert(yumete_cjk::FlavorItem::ShellOnBang, false);
    ed.set_flavor(flavor);
    ed.on_key(Key::Char('!'));
    assert!(ed.prompt().is_none(), "vim's ! with the item off");
}

/// **vim's `!` in Visual mode filters the selected lines**: it opens the
/// command line at `:pipe`, whole lines go to the command whichever Visual
/// mode chose them, and Visual ends with the line. helix's select mode keeps
/// the flavour's `:!`.
#[test]
fn bang_in_vim_visual_filters_the_selected_lines() {
    use crate::editor::{How, Put};
    let asked = |ed: &mut Editor| ed.prompt().map(|(_, text)| text.to_string());
    for keys in ["Vj", "lvj", "l\u{16}j"] {
        let mut ed = typed_vim("pear x\napple y\nfig\n");
        for c in keys.chars() {
            ed.on_key(match c {
                '\u{16}' => Key::Ctrl('v'),
                c => Key::Char(c),
            });
        }
        ed.on_key(Key::Char('!'));
        assert_eq!(asked(&mut ed).as_deref(), Some("pipe "), "{keys}!");
        press(&mut ed, "sort");
        ed.on_key(Key::Enter);
        let want = ed.take_shell_request().expect("a shell request");
        assert_eq!(
            want.how,
            How::Pipe("pear x\napple y\n".to_string(), Put::Replace),
            "{keys}! feeds whole lines"
        );
        assert!(!ed.is_extending(), "{keys}! ends Visual");
        ed.provide_pipe_output("apple y\npear x\n", Put::Replace);
        assert_eq!(ed.current_buffer().text(), "apple y\npear x\nfig\n");
    }
    // Given up, the line ends Visual and changes nothing.
    let mut ed = typed_vim("pear x\napple y\n");
    press(&mut ed, "Vj!");
    ed.on_key(Key::Esc);
    assert!(ed.prompt().is_none() && !ed.is_extending());
    assert!(ed.take_shell_request().is_none());
    // The flavour's `shell_on_bang` is Normal mode's `!`: off, Visual's `!`
    // still filters.
    let mut ed = typed_vim("pear x\napple y\n");
    let mut flavor = yumete_cjk::Flavor::default();
    flavor
        .items
        .insert(yumete_cjk::FlavorItem::ShellOnBang, false);
    ed.set_flavor(flavor);
    press(&mut ed, "V!");
    assert_eq!(asked(&mut ed).as_deref(), Some("pipe "));
    // helix's select mode: the flavour's `:!`, as in Normal mode.
    let mut ed = typed("pear x\napple y\n");
    press(&mut ed, "vj!");
    assert_eq!(asked(&mut ed).as_deref(), Some("!"));
}

#[test]
fn the_four_shell_keys_each_do_their_own_thing() {
    let asked = |key: Key| {
        let mut ed = typed("丙\n甲\n乙\n");
        // helix's own `!`: the flavour's `shell_on_bang` lays `:!` over it.
        let mut flavor = yumete_cjk::Flavor::default();
        flavor
            .items
            .insert(yumete_cjk::FlavorItem::ShellOnBang, false);
        ed.set_flavor(flavor);
        ed.goto_line(1);
        press(&mut ed, "x");
        ed.on_key(key);
        let line = ed.prompt().map(|(_, text)| text.to_string());
        for c in "cat".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
        (line, ed.take_shell_request())
    };
    use crate::editor::{How, Put};
    for (key, verb, put, fed) in [
        (Key::Char('|'), "pipe ", Put::Replace, "丙\n"),
        (Key::Char('!'), "pipe-before ", Put::Before, ""),
        (Key::Alt('!'), "pipe-after ", Put::After, ""),
        (Key::Alt('|'), "pipe-to ", Put::Nowhere, "丙\n"),
    ] {
        let (line, want) = asked(key);
        assert_eq!(line.as_deref(), Some(verb), "{key:?} 開的是哪一條命令");
        let want = want.expect("a shell request");
        assert_eq!(want.how, How::Pipe(fed.to_string(), put), "{key:?}");
    }

    // 插在前面/後面的，原文留着。
    let put_round = |put: Put| {
        let mut ed = typed("甲\n");
        ed.goto_line(1);
        press(&mut ed, "x");
        ed.provide_pipe_output("乙\n", put);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(put_round(Put::Before), "乙\n甲\n");
    assert_eq!(put_round(Put::After), "甲\n乙\n");
    assert_eq!(put_round(Put::Replace), "乙\n");
}

/// **Normal 下再按一次 Esc，是「把輸入法的挂起再說一遍」**：在別的窗口用系統輸入
/// 法打完字切回來，輸入法還開着、鍵被吞掉的時候用。
///
/// Warning: **只在 Esc 没有別的事可做的時候。** 它先收窗口、先收選區；那幾件都不是這
/// 一件，而一個鍵一次只該做一件事。
#[test]
fn a_second_escape_says_the_suspension_again() {
    let mut ed = typed("那年冬天很冷。\n");
    ed.goto_line(1);
    assert!(!ed.take_say_it_again(), "什麽都没按，就什麽都不必說");

    // 延伸開着的那一下：Esc 關掉延伸，不說。
    // Warning: **它不收選區**（對齊 helix），所以「有事可做」只問延伸。
    ed.on_key(Key::Char('v'));
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Esc);
    assert!(!ed.take_say_it_again(), "那一下 Esc 是關延伸");
    assert!(ed.span().1 > ed.span().0, "選區留着");

    // 再按一次：没別的事了。
    ed.on_key(Key::Esc);
    assert!(ed.take_say_it_again(), "這一下纔是");
    assert!(!ed.take_say_it_again(), "取走就没了，不會每一幀都重發");
}

/// **`` `s `` 只換選中的那一段**：一個對選區做繁簡替換的快捷鍵。
///
/// Warning: **收在 `` ` `` 底下**：那一組本來就是「把選區裏的字換一種寫法」
/// （`` `l `` 轉小寫、`` `u `` 轉大寫），簡繁與大小寫是同一類事。
/// Warning: **`` `w ``/`` `h `` 而不是 `` `tw ``/`` `hk ``**：後者裏 `` `t `` 既是
/// 完整命令又是 `` `tw `` 的前綴，只能靠超時去猜。
#[test]
fn the_backtick_group_converts_only_what_is_picked() {
    let mut ed = typed("他說內人在裏面。\n第二行不動。\n");
    ed.goto_line(1);
    // 選中第一行（`v` 開始，`gl` 到行尾）。
    ed.on_key(Key::Char('v'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('`'));
    ed.on_key(Key::Char('s'));

    assert!(ed.take_shell_request().is_none(), "不跑外部程序");
    assert_eq!(
        ed.current_buffer().text(),
        "他说内人在里面。\n第二行不動。\n",
        "第二行一個字都没動"
    );
}

/// **Enter on a shell line runs what is typed and no more**: the ghost is a
/// guess beside the line, not part of it, so a guess nobody took is never
/// run. An empty shell line runs nothing.
#[test]
fn enter_on_a_shell_line_does_not_run_the_ghost() {
    let mut ed = typed("x\n");
    press(&mut ed, ":!echo b");
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.take_shell_request().map(|s| s.line),
        Some("echo b".to_string())
    );
    press(&mut ed, ":!ec");
    assert_eq!(ed.prompt_ghost(), "ho b");
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.take_shell_request().map(|s| s.line),
        Some("ec".to_string())
    );
    press(&mut ed, ":!");
    assert_eq!(ed.prompt_ghost(), "ec");
    ed.on_key(Key::Enter);
    assert_eq!(ed.take_shell_request().map(|s| s.line), None);
}

/// A shell line: `Shell:` for its label with the `!` hidden in it, the last
/// shell command as its ghost, `C-p`/`C-n` over shell lines only, and vim's
/// `!` for the previous command.
#[test]
fn a_shell_line_has_its_label_ghost_history_and_bang() {
    let mut ed = typed("x\n");
    let run = |ed: &mut Editor, line: &str| {
        press(ed, ":");
        press(ed, line);
        ed.on_key(Key::Enter);
        ed.take_shell_request().map(|s| s.line)
    };
    assert_eq!(run(&mut ed, "!echo a"), Some("echo a".to_string()));
    ed.execute(":view-focus").unwrap();
    press(&mut ed, ":view-focus");
    ed.on_key(Key::Enter);
    assert_eq!(
        run(&mut ed, "pipe-after echo b"),
        Some("echo b".to_string())
    );

    // The label, and the `!` it stands for.
    press(&mut ed, ":");
    assert_eq!(ed.prompt_label().as_deref(), Some(":"));
    press(&mut ed, "!");
    assert_eq!(ed.prompt_label(), Some(say!("ui.prompt-shell")));
    assert_eq!(ed.prompt_drawn(), "");
    assert_eq!(ed.prompt_before_caret(), "");
    // The ghost is the last shell command, whichever verb ran it.
    assert_eq!(ed.prompt_ghost(), "echo b");
    press(&mut ed, "ec");
    assert_eq!(ed.prompt_ghost(), "ho b");
    // **Tab is the list's and never takes the ghost**; the keys that go
    // forward take it: one to the right and the line's end all of it, a
    // word forward one word.
    ed.on_key(Key::Tab);
    assert_ne!(
        ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
        Some("!echo b"),
        "Tab does not take the ghost"
    );
    ed.on_key(Key::Ctrl('u'));
    press(&mut ed, "ec");
    ed.on_key(Key::Right);
    assert_eq!(
        ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
        Some("!echo b")
    );
    assert_eq!(ed.prompt_drawn(), "echo b");
    for end in [Key::End, Key::Ctrl('e')] {
        ed.on_key(Key::Ctrl('u'));
        press(&mut ed, "ec");
        ed.on_key(end);
        assert_eq!(
            ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
            Some("!echo b"),
            "{end:?}"
        );
    }
    ed.on_key(Key::Ctrl('u'));
    press(&mut ed, "ec");
    ed.on_key(Key::Alt('f'));
    assert_eq!(
        ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
        Some("!echo"),
        "one word of it"
    );
    assert_eq!(ed.prompt_ghost(), " b");
    ed.on_key(Key::Alt('f'));
    assert_eq!(
        ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
        Some("!echo b")
    );
    // In the middle of the line the same keys only move.
    ed.on_key(Key::Ctrl('u'));
    press(&mut ed, "ec");
    ed.on_key(Key::Left);
    ed.on_key(Key::Right);
    assert_eq!(
        ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
        Some("!ec")
    );
    // **The ghost is the newest earlier command that begins as typed**, not
    // the last one only: `echo a` ran before `echo b`.
    ed.on_key(Key::Ctrl('u'));
    press(&mut ed, "echo a");
    assert_eq!(
        ed.prompt_ghost(),
        "",
        "typed in full, nothing is left to guess"
    );
    ed.on_key(Key::Backspace);
    assert_eq!(ed.prompt_ghost(), "b", "the newer of the two");
    ed.on_key(Key::Ctrl('u'));
    press(&mut ed, "echo  ");
    assert_eq!(ed.prompt_ghost(), "", "no earlier command begins so");
    ed.on_key(Key::Ctrl('u'));
    press(&mut ed, "ec");
    ed.on_key(Key::Right);

    // C-p walks shell lines only, keeping the verb it started on (helix's
    // shared shell register): `pipe-after echo b` comes back as `!echo b`.
    ed.on_key(Key::Ctrl('u'));
    press(&mut ed, "!");
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(
        ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
        Some("!echo b")
    );
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(
        ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
        Some("!echo a")
    );
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(
        ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
        Some("!echo a"),
        "stops at the oldest"
    );
    ed.on_key(Key::Esc);
    // Without a verb, every command as before.
    press(&mut ed, ":");
    ed.on_key(Key::Ctrl('p'));
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(
        ed.prompt().map(|(_, t)| t.to_string()).as_deref(),
        Some("view-focus")
    );
    ed.on_key(Key::Esc);

    // `!` is the previous shell command, whichever verb ran it, `\!` a `!` of
    // its own.
    assert_eq!(run(&mut ed, "!!"), Some("echo b".to_string()));
    assert_eq!(run(&mut ed, "!! | wc"), Some("echo b | wc".to_string()));
    // The ghost is the command as it ran, not as typed.
    press(&mut ed, ":!");
    assert_eq!(ed.prompt_ghost(), "echo b | wc");
    ed.on_key(Key::Esc);
    assert_eq!(run(&mut ed, "!echo hi\\!"), Some("echo hi!".to_string()));
    let mut fresh = typed("x\n");
    assert_eq!(run(&mut fresh, "!!"), None);
    assert_eq!(fresh.status(), say!("shell.no-previous"));
}

/// **命令像一支函數：說明、參數、診斷三句話**。
///
/// 說明那一塊是函數的 docstring 加上參數的類型，打得不對時還要給診斷。
#[test]
fn the_line_is_described_as_a_function_with_its_argument() {
    use crate::command::about_the_line;

    // 裸命令：只說命令自己的事。
    let bare = about_the_line(":ruby-render").expect("a command");
    assert!(bare.word.is_none(), "還没挑參數");
    assert!(bare.wrong.is_none(), "没有錯");

    // 末尾一個空格仍舊是裸命令——按下 Enter 跑的就是它。
    let spaced = about_the_line(":ruby-render ").expect("a command");
    assert!(spaced.word.is_none(), "空格不算挑了一個詞");

    // 挑中一個詞：**兩句都在**，命令的說明不被換掉。
    let picked = about_the_line(":ruby-render off").expect("a command");
    assert_eq!(picked.help, bare.help, "命令的說明留着");
    assert!(picked.word.is_some(), "參數的說明加在下面");
    assert!(picked.wrong.is_none());

    // 打錯了：說哪裏不對，而那一句正是按下 Enter 會報的。
    let bad = about_the_line(":ruby-render on").expect("a command");
    assert_eq!(bad.help, bare.help, "命令的說明還在");
    assert!(bad.word.is_none(), "没有參數可說");
    let said = bad.wrong.expect("a complaint");
    assert!(said.contains("on"), "點名那個詞：{said}");

    // 整條命令不存在是另一回事，那一句在 Err 裏。
    assert!(matches!(about_the_line(":nonsense-command"), Err(Some(_))));
    assert!(matches!(about_the_line(":"), Err(None)), "什麼都没打");
}

/// **`force` 只給補得上前提的那些命令**。
///
/// 末尾那個 `force` 不是無條件削掉的：否則**任何**末一格吃整行的命令都把它丟掉，
/// `:open force` 開的是挑選器而不是那個叫 `force` 的檔。一條没有前提的命令，那個
/// 詞不可能是說給它聽的——它是參數的一部分。
#[test]
fn the_word_force_belongs_to_the_argument_when_there_is_no_prerequisite() {
    let dir = a_little_book("forceword");
    std::fs::write(dir.join("force"), "這個檔叫 force。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute("open force").unwrap();
    assert_eq!(
        ed.current_buffer().path().and_then(|p| p.file_name()),
        Some(std::ffi::OsStr::new("force")),
        "開的是那個檔，不是挑選器：{}",
        ed.status()
    );

    // …而補前提那一路一個字都没變：橫排的頁面上，`force` 仍舊把竪排一併打開。
    let mut ed = typed("那年冬天。\n");
    ed.execute("view-hanging").unwrap();
    assert!(ed.status().contains('!'), "先報缺前提：{}", ed.status());
    ed.execute("view-hanging!").unwrap();
    assert_eq!(ed.layout(), Layout::Vertical, "{}", ed.status());
    std::fs::remove_dir_all(&dir).ok();
}

/// **⇥ 挑中一個主題，也要先畫出來**：命令面板 ⇥ 到主題的時候會暫時預覽這個主題。
///
/// `Key::Tab` 在命令行裏自己一支，走不到那個 `other` 分支——而喊預覽的是那裏，所以
/// ⇥ 那一支要自己喊。手打 `:theme mogao` 預覽得了，⇥ 到同一個名字上也要一樣，而 ⇥
/// 正是挑主題最順手的那條路（名字就在單子上）。
#[test]
fn a_theme_picked_with_tab_is_previewed_the_way_a_typed_one_is() {
    use crate::editor::{Shown, Trial};
    let theme_shown = |ed: &mut Editor| -> Option<String> {
        match ed.take_trial() {
            Some(Trial::Show(Shown::Theme(name))) => Some(name),
            _ => None,
        }
    };
    let mut ed = typed("那年冬天。\n");
    press(&mut ed, ":theme ");
    assert_eq!(theme_shown(&mut ed), None, "還没有名字，没什麼可畫");

    // ⇥ 把一個名字寫到行上，預覽跟着它。
    ed.on_key(Key::Tab);
    let first = theme_shown(&mut ed).expect("⇥ 到一個主題上就該先畫出來");
    assert!(ed.command_line().contains(&first), "{}", ed.command_line());
    // 再 ⇥ 一下是另一個主題，預覽也換一個。
    ed.on_key(Key::Tab);
    let second = theme_shown(&mut ed).expect("第二下也要");
    assert_ne!(second, first, "⇥ 走到了下一個");
    // ⇧⇥ 走回去。
    ed.on_key(Key::BackTab);
    assert_eq!(theme_shown(&mut ed).as_deref(), Some(first.as_str()));
    // Esc 把原來那個樣子放回去。
    ed.on_key(Key::Esc);
    assert_eq!(ed.take_trial(), Some(Trial::Undo), "退出去要還原");
}

/// **A shell line's edges**: a file name with a space goes in quoted, and a
/// quoted word is read back for the next Tab; a full-width space before the
/// `!` hides the `!` and nothing more.
#[test]
fn a_shell_line_quotes_names_and_counts_characters() {
    let dir = tmp().join(format!("yumete-shell-quote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("my file.txt"), "").unwrap();
    let mut ed = typed("x\n");
    assert!(ed.set_working_dir(&dir));
    let line = |ed: &Editor| ed.prompt().map(|(_, t)| t.to_string()).unwrap_or_default();
    let offers = |ed: &Editor| {
        ed.shell_offers()
            .map(|(list, _, _)| list)
            .unwrap_or_default()
    };
    press(&mut ed, ":!cat my");
    assert_eq!(offers(&ed), ["my\\ file.txt"]);
    ed.on_key(Key::Tab);
    assert_eq!(line(&ed), "!cat my\\ file.txt");
    ed.on_key(Key::Esc);
    press(&mut ed, ":!cat my\\ f");
    assert_eq!(
        offers(&ed),
        ["my\\ file.txt"],
        "the escaped space is part of the word"
    );
    ed.on_key(Key::Esc);

    press(&mut ed, ":\u{3000}!echo hi");
    assert_eq!(ed.prompt_drawn(), "echo hi");
    ed.on_key(Key::Esc);

    // The caret stays after the `!` that `Shell:` stands for.
    press(&mut ed, ":!ls");
    ed.on_key(Key::Home);
    press(&mut ed, "x");
    assert_eq!(line(&ed), "!xls");
    ed.on_key(Key::Left);
    ed.on_key(Key::Left);
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(line(&ed), "!xls");
    ed.on_key(Key::End);
    ed.on_key(Key::Ctrl('w'));
    assert_eq!(line(&ed), "!");
    ed.on_key(Key::Ctrl('w'));
    assert_eq!(line(&ed), "!");
    ed.on_key(Key::Esc);
    std::fs::remove_dir_all(&dir).ok();
}

/// **vim's `:` from Visual leaves Visual** (`:h v_:`, measured in nvim): the
/// command still takes the selected lines; the cursor goes where the command
/// put it, else to the start of the Visual area, and Esc on the `:` line
/// ends Visual too.
#[test]
fn vims_colon_line_from_visual_leaves_visual() {
    let lines: String = (1..=8).map(|n| format!("a{n} aa\n")).collect();
    let line = |ed: &Editor, n: usize| {
        ed.current_buffer()
            .text()
            .lines()
            .nth(n)
            .unwrap_or_default()
            .to_string()
    };
    let mut ed = typed_vim(&lines);
    keyed(&mut ed, "jVj:s/a/Q/⏎");
    assert!(!ed.is_extending(), "Visual is over");
    press(&mut ed, "x");
    assert_eq!(
        (line(&ed, 1), line(&ed, 2)),
        ("Q2 aa".into(), "3 aa".into()),
        "x takes one character on the last line changed"
    );
    let mut ed = typed_vim(&lines);
    keyed(&mut ed, "j3lvjh:⎋");
    assert!(!ed.is_extending());
    assert_eq!(
        (ed.cursor_line(), ed.cursor_column()),
        (1, 3),
        "Esc: the start of the Visual area"
    );
    press(&mut ed, "x");
    assert_eq!(line(&ed, 1), "a2 a");
    // `V` with the cursor below: the first line's start.
    let mut ed = typed_vim(&lines);
    keyed(&mut ed, "j3lVj:⎋");
    assert_eq!((ed.cursor_line(), ed.cursor_column()), (1, 0));
    // A substitution that finds nothing leaves it at the start too.
    let mut ed = typed_vim(&lines);
    keyed(&mut ed, "jvj:s/zzz/Q/⏎");
    assert_eq!(
        (ed.cursor_line(), ed.cursor_column(), ed.is_extending()),
        (1, 0, false)
    );
    // An empty line goes to the range's last line, the column kept.
    let mut ed = typed_vim(&lines);
    keyed(&mut ed, "j3lvk:⏎");
    assert_eq!((ed.cursor_line(), ed.cursor_column()), (1, 3));
    // Helix's select mode is not vim's Visual: Esc on `:` keeps it.
    let mut ed = typed(&lines);
    keyed(&mut ed, "vj:⎋");
    assert!(ed.is_extending(), "helix untouched");
}

/// **`:config-open` and `:config-open-workspace`** (helix's): the global file
/// the frontend named, even before it exists, and the project's
/// `.yumete/config.toml`; `:config-reload` is `:reload-config`.
#[test]
fn config_open_opens_the_global_and_the_project_files() {
    let dir = tmp().join(format!("yumete-config-open-{}", std::process::id()));
    let project = dir.join("novel");
    std::fs::create_dir_all(project.join(".yumete")).unwrap();
    std::fs::write(project.join(".yumete").join("config.toml"), "[editor]\n").unwrap();
    let global = dir.join("config.toml");

    let mut ed = Editor::new();
    ed.execute(":config-open").unwrap();
    assert_eq!(
        ed.current_buffer().path(),
        None,
        "no file named: {}",
        ed.status()
    );
    ed.set_config_file(global.clone());
    ed.execute(":config-open").unwrap();
    assert_eq!(
        ed.current_buffer().path(),
        Some(global.as_path()),
        "opens though it is not there yet"
    );

    assert!(ed.set_working_dir(&project));
    ed.execute(":config-open-workspace").unwrap();
    assert_eq!(
        ed.current_buffer().path(),
        Some(project.join(".yumete").join("config.toml").as_path())
    );
    assert_eq!(
        ed.current_buffer().char_count(),
        "[editor]\n".chars().count()
    );

    ed.execute(":config-open").unwrap();
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('#'));
    ed.on_key(Key::Esc);
    ed.execute(":w").unwrap();
    assert!(
        global.is_file(),
        ":w makes the file, though its folder was not there: {}",
        ed.status()
    );
    // A folder not there yet takes `:w!`, as helix's `:config-open` does.
    let nested = dir.join("yumete").join("config.toml");
    ed.set_config_file(nested.clone());
    ed.execute(":config-open").unwrap();
    assert!(
        ed.execute(":w").is_err() || !nested.is_file(),
        "asks for :w!"
    );
    ed.execute(":w!").unwrap();
    assert!(nested.is_file(), ":w! makes the folder: {}", ed.status());

    ed.execute(":config-reload").unwrap();
    assert!(
        ed.take_config_reload(),
        ":config-reload asks for the reload"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Enter on an empty `:` line runs the last command again**, as helix's
/// prompt does, under every keymap: not a habit of the hands.
#[test]
fn an_empty_command_line_repeats_the_last_command() {
    let run = |ed: &mut Editor, line: &str| {
        ed.on_key(Key::Char(':'));
        press(ed, line);
        ed.on_key(Key::Enter);
    };
    let mut ed = typed("aaa\n");
    ed.execute(":keymap helix").unwrap();
    run(&mut ed, "s/a/b/");
    assert_eq!(ed.current_buffer().text(), "baa\n");
    run(&mut ed, "");
    assert_eq!(
        ed.current_buffer().text(),
        "bba\n",
        "the last command again"
    );
    let mut ed = typed_vim("aaa\n");
    run(&mut ed, "s/a/b/");
    run(&mut ed, "");
    assert_eq!(ed.current_buffer().text(), "bba\n", "under vim's keys too");
    // The kept history is a session before this one: its last line may be
    // the `:wq` that ended it, so Enter does not reach back to it, and the
    // grey does not offer it.
    let mut ed = typed("aaa\n");
    ed.command_history.push(String::from("s/a/b/"));
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.prompt_ghost(), "", "nothing run in this session yet");
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.current_buffer().text(),
        "aaa\n",
        "the session before is not repeated"
    );
}

/// **vim's `:setl`** sets this buffer's options as `:set` does, and bare
/// says what they are rather than opening the settings panel.
#[test]
fn setlocal_sets_and_shows_this_buffers_options() {
    let mut ed = typed_vim("abc\n");
    ed.execute(":setl ts=3").unwrap();
    assert_eq!(ed.tab_stop(), 3);
    ed.execute(":setlocal").unwrap();
    assert!(ed.status().contains("ts=3"), "{}", ed.status());
}

/// **The `:` lines and the searches outlive the session**: what one
/// editor typed, the next one on the same data directory walks back to,
/// and a private one keeps nothing.
#[test]
fn the_command_history_is_kept_for_the_next_session() {
    let data = std::env::temp_dir().join(format!("yumete-history-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    let start = |remember: bool| {
        let mut ed = Editor::new();
        ed.knows_its_paths(data.join("config.toml"), data.clone());
        ed.set_remembering(remember);
        ed
    };
    let mut ed = start(true);
    ed.on_key(Key::Char(':'));
    press(&mut ed, "set ts=3");
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char('/'));
    press(&mut ed, "needle");
    ed.on_key(Key::Enter);
    let next = start(true);
    assert_eq!(next.command_history, ["set ts=3"]);
    assert_eq!(next.search_history, ["needle"]);
    let mut private = start(false);
    assert!(
        private.command_history.is_empty(),
        "a private session reads none"
    );
    private.on_key(Key::Char(':'));
    press(&mut private, "set ts=5");
    private.on_key(Key::Enter);
    assert_eq!(start(true).command_history, ["set ts=3"], "and writes none");
    std::fs::remove_dir_all(&data).ok();
}

/// **An empty `:` line shows the last command in grey**, as `/` shows the
/// last pattern, so `Enter` says what it will run.
#[test]
fn an_empty_command_line_shows_the_last_command() {
    let mut ed = typed("aaa\n");
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.prompt_ghost(), "", "nothing typed yet, nothing to show");
    press(&mut ed, "s/a/b/");
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char(':'));
    assert_eq!(ed.prompt_ghost(), "s/a/b/");
    press(&mut ed, "w");
    assert_ne!(ed.prompt_ghost(), "s/a/b/", "typing takes it away");
}

/// **`:insert-output` and `:append-output` are helix's names** for
/// `:pipe-before` and `:pipe-after`: the output before or after the
/// selection, nothing fed in.
#[test]
fn insert_output_and_append_output_are_the_pipe_verbs() {
    use crate::command::{parse, Command};
    use crate::editor::Put;
    assert_eq!(
        parse(":insert-output date"),
        Ok(Command::PipeInto("date".to_string(), Put::Before))
    );
    assert_eq!(
        parse(":append-output date"),
        Ok(Command::PipeInto("date".to_string(), Put::After))
    );
}

/// **`:decimo` hands decimo the expression as one word** and its options as
/// options: `sqrt(e)` is not the shell's, `-pi` is an expression, and
/// `-P 50` or `--precision=50` are decimo's. A POSIX shell's quoting; decimo
/// does not run on Windows.
#[cfg(not(windows))]
#[test]
fn decimo_takes_its_expression_whole_and_its_options_as_options() {
    use crate::editor::shell::{decimo_words, quoted};
    assert_eq!(
        decimo_words("sqrt(e) -P 50"),
        ("sqrt(e)".to_string(), "'-P' '50'".to_string())
    );
    assert_eq!(
        decimo_words("1 / 3 + pi --pad -P50"),
        ("1 / 3 + pi".to_string(), "'--pad' '-P50'".to_string())
    );
    assert_eq!(
        decimo_words("-pi * 2 --precision=20"),
        ("-pi * 2".to_string(), "'--precision=20'".to_string())
    );
    assert_eq!(
        decimo_words("-P 30"),
        (String::new(), "'-P' '30'".to_string())
    );
    assert_eq!(quoted("it's"), "'it'\\''s'");
}

/// **`:decimo-replace` with no expression evaluates the selection**, and
/// `:decimo` asks for one; when decimo is installed the line run is its.
#[test]
fn decimo_replace_reads_the_selection_when_nothing_is_written() {
    let mut ed = typed("sqrt(2)\n");
    press(&mut ed, "%");
    ed.execute(":decimo-replace -P 10").unwrap();
    match ed.take_shell_request() {
        Some(shell) => {
            assert_eq!(shell.line, "decimo 'sqrt(2)' '-P' '10'");
            assert!(matches!(
                shell.how,
                crate::editor::How::Pipe(_, crate::editor::Put::Replace)
            ));
        }
        None => assert_eq!(
            ed.status(),
            say!("shell.decimo-missing"),
            "decimo is not installed here"
        ),
    }
    let mut ed = typed("x\n");
    assert!(ed.execute(":decimo").is_err(), "an expression is needed");
}

/// **A value asked for at a line's end stays on that line** (`:decimo`):
/// with the caret on the line break it goes in front of the break, its own
/// line break dropped; on a character it goes after that character.
#[test]
fn a_value_goes_after_the_caret_and_stays_on_its_line() {
    let mut ed = typed("pi = \nnext\n");
    ed.sel.set_anchor(5);
    ed.sel.set_head(5);
    assert_eq!(
        ed.current_buffer().rope().char(5),
        '\n',
        "the caret on the line break"
    );
    ed.provide_pipe_output("3.14159\n", crate::editor::Put::Value);
    assert_eq!(ed.current_buffer().text(), "pi = 3.14159\nnext\n");
    let mut ed = typed("x=\n");
    ed.sel.set_anchor(1);
    ed.sel.set_head(1);
    ed.provide_pipe_output("2\n", crate::editor::Put::Value);
    assert_eq!(
        ed.current_buffer().text(),
        "x=2\n",
        "after the character under the caret"
    );
}

/// **`:decimo-append` keeps the expression and writes its value after it**,
/// ` = ` between, on the same line; `:decimo-replace` and `:decimo-append`
/// evaluate the selection, so an expression written after them is refused.
#[test]
fn decimo_append_writes_the_value_after_the_expression() {
    let mut ed = typed("sqrt(2)\nnext\n");
    press(&mut ed, "gg");
    ed.sel.set_anchor(0);
    ed.sel.set_head(7);
    ed.provide_pipe_output("1.41421\n", crate::editor::Put::Equation);
    assert_eq!(ed.current_buffer().text(), "sqrt(2) = 1.41421\nnext\n");
    let mut ed = typed("sqrt(2)\n");
    press(&mut ed, "%");
    ed.execute(":decimo-replace sqrt(e)").unwrap();
    assert!(ed.take_shell_request().is_none());
    assert_eq!(
        ed.status(),
        say!("shell.decimo-selection-only", "decimo-replace")
    );
    ed.execute(":decimo-append -P 5").unwrap();
    match ed.take_shell_request() {
        Some(shell) => {
            assert_eq!(shell.line, "decimo 'sqrt(2)' '-P' '5'");
            assert!(matches!(
                shell.how,
                crate::editor::How::Pipe(_, crate::editor::Put::Equation)
            ));
        }
        None => assert_eq!(ed.status(), say!("shell.decimo-missing")),
    }
}

/// **A command run from vim's Visual mode answers for the whole selection**:
/// vim leaves Visual mode before the output comes back, so the span is the
/// one the command was given, not the one character left under the caret.
/// The status says whether the text was replaced or added to.
#[test]
fn a_pipe_from_visual_mode_puts_its_answer_over_the_whole_selection() {
    use crate::editor::Put;
    let piped = |text: &str, keys: &str, line: &str, out: &str| -> Editor {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        ed.on_key(Key::Char(':'));
        for c in line.chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
        let Some(Shell {
            how: crate::editor::How::Pipe(_, put),
            ..
        }) = ed.take_shell_request()
        else {
            panic!("a pipe for {line}: {}", ed.status());
        };
        ed.provide_pipe_output(out, put);
        ed
    };
    let ed = piped("x abc y\n", "wvll", "pipe tr a-z A-Z", "ABC");
    assert_eq!(ed.current_buffer().text(), "x ABC y\n");
    assert_eq!(ed.status(), say!("edit.pipe-replaced-characters", 3));
    let ed = piped("b\na\nnext\n", "Vj", "pipe sort", "a\nb\n");
    assert_eq!(
        ed.current_buffer().text(),
        "a\nb\nnext\n",
        "linewise, no line twice"
    );
    let ed = piped("x abc y\n", "wvll", "insert-output echo", "1");
    assert_eq!(ed.current_buffer().text(), "x 1abc y\n");
    assert_eq!(ed.status(), say!("edit.pipe-inserted-characters", 1));
    let ed = piped("x abc y\n", "wvll", "append-output echo", "1");
    assert_eq!(ed.current_buffer().text(), "x abc1 y\n");

    // The value of a selected expression, as `:decimo-replace` and
    // `:decimo-append` ask for it.
    let valued = |put: Put| {
        let mut ed = typed_vim("x 1+1 y\n");
        press(&mut ed, "wvll");
        ed.ask_the_shell("calc".into(), put);
        ed.on_key(Key::Esc);
        ed.provide_pipe_output("2\n", put);
        ed
    };
    let ed = valued(Put::Replace);
    assert_eq!(ed.current_buffer().text(), "x 2 y\n");
    let ed = valued(Put::Equation);
    assert_eq!(ed.current_buffer().text(), "x 1+1 = 2 y\n");
    assert_eq!(ed.status(), say!("edit.pipe-inserted-characters", 4));

    // Text changed while the command ran: the answer is not put in.
    let mut ed = typed_vim("x abc y\n");
    press(&mut ed, "wvll");
    ed.ask_the_shell("calc".into(), Put::Replace);
    ed.on_key(Key::Esc);
    press(&mut ed, "iz");
    ed.on_key(Key::Esc);
    let typed_in = ed.current_buffer().text().to_string();
    ed.provide_pipe_output("ABC", Put::Replace);
    assert_eq!(ed.current_buffer().text(), typed_in);
    assert_eq!(ed.status(), say!("shell.text-changed-meanwhile"));
}

/// Every `on`/`off` command says what it is now under `:`, so one added
/// without a line in `switch_state` is caught here. The front end answers
/// for its two, and the table ones answer only on a table.
#[test]
fn every_switch_says_what_it_is_now() {
    let ed = Editor::new();
    // The front end's two, the table's two (nothing to switch away from a
    // table), and the scrollbar's marks (a switch for each kind, said once
    // the kind is typed).
    let elsewhere = [
        "theme-fill",
        "yume",
        "yume-autocompletion",
        "table-detail",
        "table-header",
        "view-scrollbar-marks",
    ];
    let mut seen = 0;
    let mut silent = Vec::new();
    for e in crate::command::COMMANDS {
        let switch = e.params.iter().any(|p| {
            p.words()
                .is_some_and(|w| w.iter().map(|w| w.name).eq(["on", "off"]))
        });
        if !switch || elsewhere.contains(&e.name) {
            continue;
        }
        if ed.switch_state(e.name).is_none() {
            silent.push(e.name);
        }
        seen += 1;
    }
    assert!(
        silent.is_empty(),
        "these do not say what they are now: {silent:?}"
    );
    assert!(seen > 20, "only {seen} switches found");
    assert_eq!(ed.switch_state(":view-focus"), Some(false));
    assert_eq!(ed.switch_state("goto 3"), None);
    assert_eq!(
        ed.switch_state(":view-scrollbar-marks changes"),
        Some(false)
    );
    assert_eq!(
        ed.switch_state(":view-scrollbar-marks sea"),
        Some(true),
        "a kind by its prefix"
    );
    assert_eq!(
        ed.switch_state(":view-scrollbar-marks"),
        None,
        "no kind yet"
    );
}

/// **`:sort` with one selection is vim's**: the selected lines, or every line
/// when nothing is selected, by code point; `!` reverses, `i` ignores case and
/// keeps equal lines in their order (vim's `:sort i` gives `a B b C`).
#[test]
fn sort_orders_the_selected_lines_or_the_whole_buffer() {
    let text = "丙\nb\n甲\nA\na\n";
    let mut ed = typed_vim(text);
    ed.execute(":sort").unwrap();
    assert_eq!(ed.current_buffer().text(), "A\na\nb\n丙\n甲\n");
    assert_eq!(
        ed.caret(),
        0,
        "the cursor at the start of the range, as vim's"
    );
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text, "one undo");
    ed.execute(":sort!").unwrap();
    assert_eq!(ed.current_buffer().text(), "甲\n丙\nb\na\nA\n");
    ed.execute(":sort -r").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "甲\n丙\nb\na\nA\n",
        "helix's flag, the same order"
    );

    let mut ed = typed_vim("B\na\nC\nb\n");
    ed.execute(":sort i").unwrap();
    assert_eq!(ed.current_buffer().text(), "a\nB\nb\nC\n");

    // A Visual selection is the range; the lines outside it stay.
    let mut ed = typed_vim("d\nc\nb\na\n");
    press(&mut ed, "jVj");
    ed.execute(":sort").unwrap();
    assert_eq!(ed.current_buffer().text(), "d\nb\nc\na\n");

    // A last line without a newline is sorted as a line, and stays without one.
    let mut ed = typed_vim("b\na");
    ed.execute(":sort").unwrap();
    assert_eq!(ed.current_buffer().text(), "a\nb");
}

/// **`:sort` with several selections is helix's**: the selections' texts
/// sorted among themselves, the boundaries kept, the selections kept.
#[test]
fn sort_with_several_selections_sorts_their_texts() {
    let split = |text: &str| {
        let mut ed = typed(text);
        press(&mut ed, "%S,");
        ed.on_key(Key::Enter);
        ed
    };
    let mut ed = split("c,b,a");
    ed.execute(":sort").unwrap();
    assert_eq!(ed.current_buffer().text(), "a,b,c");
    ed.execute(":sort --reverse").unwrap();
    assert_eq!(ed.current_buffer().text(), "c,b,a");

    // By code point: 丙 U+4E19, 乙 U+4E59, 甲 U+7532.
    let mut ed = split("乙,甲,丙");
    ed.execute(":sort").unwrap();
    assert_eq!(ed.current_buffer().text(), "丙,乙,甲");

    // Texts of other lengths move, and every selection goes with its text.
    let mut ed = split("ccc,a,bb");
    ed.execute(":sort").unwrap();
    assert_eq!(ed.current_buffer().text(), "a,bb,ccc");
    let rope = ed.current_buffer().rope().clone();
    let spans: Vec<String> = ed
        .sel
        .iter()
        .map(|r| {
            let (a, b) = r.span();
            rope.slice(a..crate::motion::next_grapheme(&rope, b))
                .to_string()
        })
        .collect();
    assert_eq!(spans, ["a", "bb", "ccc"]);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "ccc,a,bb", "one undo");

    // `-i` is stable, as helix's `sort_by` is.
    let mut ed = split("b,A,a,B");
    ed.execute(":sort -i").unwrap();
    assert_eq!(ed.current_buffer().text(), "A,a,b,B");
}

/// **vim's `:sort!` is the stable sort turned round**: lines equal under
/// `i` come out last first.
#[test]
fn vims_sort_bang_reverses_ties_too() {
    let ed = vim_after("pear\nApple\nbanana\napple\nBanana\n", ":sort! i\n");
    assert_eq!(
        ed.current_buffer().text().to_string(),
        "pear\nBanana\nbanana\napple\nApple\n"
    );
    let ed = vim_after("pear\nApple\nbanana\napple\nBanana\n", ":sort i\n");
    assert_eq!(
        ed.current_buffer().text().to_string(),
        "Apple\napple\nbanana\nBanana\npear\n"
    );
}

/// **vim's `:sort n` and `u`, and a range in front** (measured against
/// nvim 0.12): numbers by value, lines without one first; `u` keeps the
/// first of equal lines; `:%sort` and `:2-3sort` sort what they name.
#[test]
fn vims_sort_takes_numbers_unique_and_a_range() {
    let sorted = |text: &str, line: &str| {
        vim_after(text, &format!("{line}\n"))
            .current_buffer()
            .text()
            .to_string()
    };
    assert_eq!(
        sorted("x10\nx9\n-3 y\nz\nx100\n", ":sort n"),
        "z\n-3 y\nx9\nx10\nx100\n"
    );
    assert_eq!(
        sorted("x10\nx9\n-3 y\nz\nx100\n", ":sort! n"),
        "x100\nx10\nx9\n-3 y\nz\n"
    );
    assert_eq!(sorted("2 -\n1-2\n-1\n1\n", ":sort n"), "-1\n1-2\n1\n2 -\n");
    assert_eq!(sorted("c\na\nb\na\nc\n", ":sort u"), "a\nb\nc\n");
    assert_eq!(
        sorted("a2\nb2\na1\nc\nd\n", ":sort nu"),
        "c\nd\na1\na2\nb2\n",
        "`u` compares text, not the number"
    );
    assert_eq!(sorted("b\nA\na\nB\n", ":sort iu"), "A\nb\n");
    assert_eq!(sorted("a\nc\nb\na\n", ":sort! u"), "c\nb\na\n");
    assert_eq!(sorted("c\na\nb\na\n", ":%sort"), "a\na\nb\nc\n");
    assert_eq!(sorted("d\nc\nb\na\n", ":2,3sort"), "d\nb\nc\na\n");
    assert_eq!(sorted("d\nc\nb\na\n", ":2-4sort"), "d\na\nb\nc\n");
    assert_eq!(
        sorted("d\nc\nb\na\n", ":1,4sort"),
        "a\nb\nc\nd\n",
        "`,` is a span, as in vim"
    );
    assert_eq!(sorted("d\nc\nb\nc\nb\n", ":2-$sort u"), "d\nb\nc\n");
    assert_eq!(sorted("d\nc10\nb9\na\n", "jVj:sort n"), "d\nb9\nc10\na\n");
    assert_eq!(
        sorted("b\na\n", ":9sort"),
        "b\na\n",
        "no such line sorts nothing"
    );
}

/// **`C-c` closes `:`, `/` and a picker as `Esc` does**, under both keymaps
/// (helix's `ui/prompt.rs` and `ui/picker.rs` take it with `Esc`; vim's
/// cmdline abandons on it), and the key after it reaches the text.
#[test]
fn ctrl_c_closes_the_command_line_the_search_line_and_a_picker() {
    for vim in [false, true] {
        let mut ed = match vim {
            true => typed_vim("ab\ncd\nef\n"),
            false => typed("ab\ncd\nef\n"),
        };
        press(&mut ed, "gg");
        type_keys(&mut ed, ":xy");
        ed.on_key(Key::Ctrl('c'));
        assert_eq!(
            (ed.mode(), ed.prompt()),
            (Mode::Normal, None),
            "vim {vim}: the : line"
        );
        type_keys(&mut ed, "/zz");
        ed.on_key(Key::Ctrl('c'));
        assert_eq!(
            (ed.mode(), ed.prompt()),
            (Mode::Normal, None),
            "vim {vim}: the / line"
        );
        ed.open_buffer_picker();
        type_keys(&mut ed, "q");
        ed.on_key(Key::Ctrl('c'));
        assert_eq!(ed.mode(), Mode::Normal, "vim {vim}: the picker");
        assert!(ed.picker().is_none());
        ed.on_key(Key::Char('j'));
        assert_eq!(
            ed.cursor_line(),
            1,
            "vim {vim}: j moves the cursor, not into a line"
        );
    }
}

/// **vim's `@:` runs the last `:` line again** (`:h @:`), measured in nvim
/// 0.12 `--clean`: with a count that many times, each its own undo step,
/// and `@@` after it runs it again; with none run yet nothing happens.
#[test]
fn vims_at_colon_runs_the_last_command_line_again() {
    let text = "a\nb\nc\nd\ne\nf\n";
    let run = |keys: &str| {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        (ed.current_buffer().text(), vim_at(&ed))
    };
    assert_eq!(run(":s/$/X/⏎j@:"), ("aX\nbX\nc\nd\ne\nf\n".into(), (2, 1)));
    assert_eq!(
        run(":s/$/X/⏎j@:j@@"),
        ("aX\nbX\ncX\nd\ne\nf\n".into(), (3, 1))
    );
    assert_eq!(
        run(":s/$/X/⏎j3@:"),
        ("aX\nbXXX\nc\nd\ne\nf\n".into(), (2, 1))
    );
    assert_eq!(run(":d⏎2@:"), ("d\ne\nf\n".into(), (1, 1)));
    assert_eq!(
        run(":d⏎@:u"),
        ("b\nc\nd\ne\nf\n".into(), (1, 1)),
        "one step each"
    );
    assert_eq!(run(":norm Ay⏎j@:").0, "ay\nby\nc\nd\ne\nf\n");
    assert_eq!(run("@:"), (text.into(), (1, 1)));
}

/// **vim's `C-r C-w`, `C-r C-a` and `C-r C-l` on the `:` and `/` lines**,
/// measured in nvim 0.12 `--clean`: the word under the cursor or the first
/// after it on the line, the WORD likewise, and the whole line.
#[test]
fn vims_ctrl_r_ctrl_w_puts_the_word_under_the_cursor_on_the_line() {
    let text = "foo.bar baz-qux\n  zz\n";
    let run = |keys: &str, opener: char, what: char| {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        ed.on_key(Key::Char(opener));
        ed.on_key(Key::Ctrl('r'));
        ed.on_key(Key::Ctrl(what));
        ed.command_line.clone()
    };
    assert_eq!(run("", ':', 'w'), "foo");
    assert_eq!(run("w", ':', 'w'), "bar", "on the `.`, the word after it");
    assert_eq!(run("w", ':', 'a'), "foo.bar");
    assert_eq!(run("", ':', 'l'), "foo.bar baz-qux");
    assert_eq!(run("3l", '/', 'w'), "bar");
    assert_eq!(run("fz", ':', 'w'), "baz");
    assert_eq!(run("j", ':', 'w'), "zz");
    assert_eq!(run("j", ':', 'l'), "  zz");
}

/// **vim's `:normal` runs its keys as typed in Normal mode** (`:h :normal`),
/// every row measured in nvim 0.12 `--clean`: once at the cursor, or from
/// the start of each line of a range or of the lines selected, lines taken
/// by number; a failing motion ends that line's keys; an unfinished command
/// is given up as `Esc` gives it up; the run is one undo point, `.` repeats
/// its last change, and a macro plays inside it.
#[test]
fn vims_normal_command_runs_keys_on_each_line_as_nvim_does() {
    let text = "one two\nthree four\nfive\nsix seven\n";
    for (keys, want, at) in [
        (
            ":%norm A;⏎",
            "one two;\nthree four;\nfive;\nsix seven;\n",
            (4, 10),
        ),
        (
            ":%normal A;⏎",
            "one two;\nthree four;\nfive;\nsix seven;\n",
            (4, 10),
        ),
        (
            ":2,3norm Ix ⏎",
            "one two\nx three four\nx five\nsix seven\n",
            (3, 2),
        ),
        (
            ":2-3norm Ix ⏎",
            "one two\nx three four\nx five\nsix seven\n",
            (3, 2),
        ),
        ("w:norm dw⏎", "one \nthree four\nfive\nsix seven\n", (1, 4)),
        (
            ":%norm! A;⏎",
            "one two;\nthree four;\nfive;\nsix seven;\n",
            (4, 10),
        ),
        (
            "jVj:norm A!⏎",
            "one two\nthree four!\nfive!\nsix seven\n",
            (3, 5),
        ),
        (
            "jVj:'<,'>norm A!⏎",
            "one two\nthree four!\nfive!\nsix seven\n",
            (3, 5),
        ),
        (
            ":%norm d⏎",
            "one two\nthree four\nfive\nsix seven\n",
            (4, 1),
        ),
        (":%norm 2x⏎", "e two\nree four\nve\nx seven\n", (4, 1)),
        (
            ":norm ihello⏎",
            "helloone two\nthree four\nfive\nsix seven\n",
            (1, 5),
        ),
        (":%norm jdd⏎", "one two\nfive\n", (2, 1)),
        (
            ":%norm fvx⏎",
            "one two\nthree four\nfie\nsix seen\n",
            (4, 7),
        ),
        (
            ":%norm yyp⏎",
            "one two\none two\none two\none two\none two\nthree four\nfive\nsix seven\n",
            (5, 1),
        ),
        (
            ":%norm 99jx⏎",
            "one two\nthree four\nfive\n seven\n",
            (4, 1),
        ),
        (
            "G:%norm A;⏎u",
            "one two\nthree four\nfive\nsix seven\n",
            (1, 7),
        ),
        (
            ":%norm A;⏎j.",
            "one two;\nthree four;\nfive;\nsix seven;;\n",
            (4, 11),
        ),
        (
            ":norm :s/o/X/⏎x",
            "ne two\nthree four\nfive\nsix seven\n",
            (1, 1),
        ),
        (
            ":norm /four⏎x",
            "ne two\nthree four\nfive\nsix seven\n",
            (1, 1),
        ),
        (
            "qa0xjq:%norm @a⏎",
            "e two\nhree four\nive\nix seven\n",
            (4, 1),
        ),
        (
            ":%norm i\"q\" ⏎",
            "\"q\" one two\n\"q\" three four\n\"q\" five\n\"q\" six seven\n",
            (4, 4),
        ),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "nvim: {keys}");
        assert_eq!(vim_at(&ed), at, "nvim: {keys}");
    }
    // Nothing to run is vim's `E471`.
    let mut ed = typed_vim(text);
    assert!(ed.execute(":3norm").is_err());
    // `!` leaves the reader's bindings out, the keymap's own still there.
    let mut ed = typed_vim(text);
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("x".to_string(), "@dd".to_string());
    ed.set_key_aliases(aliases);
    feed_vim(&mut ed, ":2norm! x⏎");
    assert_eq!(
        ed.current_buffer().text(),
        "one two\nhree four\nfive\nsix seven\n",
        ":normal! x"
    );
    feed_vim(&mut ed, ":2norm x⏎");
    assert_eq!(
        ed.current_buffer().text(),
        "one two\nfive\nsix seven\n",
        ":normal x, the binding"
    );
    feed_vim(&mut ed, "x");
    assert_eq!(
        ed.current_buffer().text(),
        "one two\nsix seven\n",
        "the binding is back after `!`"
    );
    // The keys are no part of a recording: the `:` line is.
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "qa:norm A;⏎q");
    assert_eq!(ed.held('a'), ":norm<space>A;<ret>");
}

/// **`空格 ,` flips the settings of the page, and its menu says where each
/// stands**: a switch says on or off, a setting with values names the one in
/// force, and in its values the one in force is ticked.
#[test]
fn space_comma_flips_settings_and_shows_their_values() {
    let mut ed = typed("one\n");
    let row = |ed: &Editor, key: &str| -> String {
        let Hint::Keys(_, rows) = ed.hint() else {
            panic!("no key list: {:?}", ed.hint())
        };
        rows.into_iter()
            .find(|(k, _)| k == key)
            .unwrap_or_else(|| panic!("no row {key}"))
            .1
    };
    let value = |said: String| {
        said.split_once(crate::editor::MENU_VALUE)
            .map(|(_, v)| v.to_string())
    };
    press(&mut ed, " ,");
    assert_eq!(
        value(row(&ed, "f")),
        Some(say!("label.off")),
        "focus is off"
    );
    assert_eq!(
        value(row(&ed, "l")),
        Some(say!("label.line-numbers.absolute"))
    );
    assert_eq!(value(row(&ed, "1-4")), Some("1".into()), "one page");
    assert_eq!(value(row(&ed, ",")), None, "the settings page has no value");
    press(&mut ed, "f");
    assert_eq!(ed.switch_state(":view-focus"), Some(true), "f flips focus");
    press(&mut ed, " ,");
    assert_eq!(value(row(&ed, "f")), Some(say!("label.on")));
    press(&mut ed, "l");
    assert_eq!(
        value(row(&ed, "a")),
        Some("✓".into()),
        "the value in force is ticked"
    );
    assert_eq!(value(row(&ed, "r")), None);
    press(&mut ed, "r");
    assert_eq!(ed.line_numbers(), crate::editor::LineNumbers::Relative);
    press(&mut ed, " ,3");
    assert_eq!(ed.pages_horizontal(), 3, "a digit cuts the page in use");
}
