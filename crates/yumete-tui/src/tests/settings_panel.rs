//! The settings page and panel: their rows and value lines, and the reports
//! of where data and words were looked for.

use super::*;

/// **設置頁鋪滿整個窗口，而且不在那裏留一根光標**（「設置」左側不許有光標）。
///
/// Warning: **量的是「我們有沒有去設它」，不是「終端有沒有畫它」**：`TestBackend`
/// 的那個 `cursor: bool` 沒有公開的讀法。可 ratatui 的合同就在那裏——
/// `Terminal::draw` 收到 `None` 就 `hide_cursor()`，
/// 所以「這一幀沒人設過」就是「這一幀它是藏着的」。**先把它擺到一個古怪的
/// 地方**，畫完還在那裏，就說明沒人動過它。
#[test]
fn the_settings_page_covers_the_footer_and_parks_no_cursor() {
    let ed = editor_with("那年冬天。\n");
    let config = Config::default();
    let page = yumete_config::panel::Panel::open(None, None);
    let (w, h) = (70u16, 16u16);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.set_cursor_position(Position::new(9, 9)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, &ed, &config, no_ime(), &mut viewport, Some(&page)))
        .unwrap();
    assert_eq!(
        caret_of(&mut terminal, &config),
        Position::new(9, 9),
        "沒在打字，誰都不該去設那根光標"
    );

    // **鋪滿整個窗口**：最後兩行是這一頁自己的頁腳，不是正文的狀態行——
    // 狀態行報的是一個此刻沒人在看的緩衝區，那是一句假話。
    let buf = terminal.backend().buffer().clone();
    let row = |y: u16| -> String {
        (0..w)
            .filter_map(|x| buf.cell((x, y)).map(|c| c.symbol().to_string()))
            .collect()
    };
    let last = row(h - 1);
    assert!(!last.contains("NORMAL"), "狀態行不該露出來：{last:?}");
    assert!(
        !last.contains(&editor_name()),
        "正文的檔名不該露出來：{last:?}"
    );
    // **Two rows at the foot**: the last is the command row,
    // blank while nothing is said, and the page's keys stand above it.
    assert!(last.trim().is_empty(), "the command row is blank: {last:?}");
    assert!(
        row(h - 2).contains("TBL.NOR"),
        "the page's own status line above it: {:?}",
        row(h - 2)
    );
    assert!(
        (3..6).any(|up| row(h - up).contains("jk")),
        "the keys above that"
    );
    // **On the panel's ground.**
    let panel_bg = buf.cell((w - 1, h - 3)).unwrap().bg;
    assert!(
        (0..w).all(|x| buf.cell((x, h - 1)).unwrap().bg == panel_bg),
        "the blank row is the panel's"
    );

    // A message goes on the command row and leaves the keys alone.
    let mut ed = ed;
    ed.set_status("saved".to_string());
    terminal
        .draw(|frame| draw(frame, &ed, &config, no_ime(), &mut viewport, Some(&page)))
        .unwrap();
    let buf = terminal.backend().buffer().clone();
    let row = |y: u16| -> String {
        (0..w)
            .filter_map(|x| buf.cell((x, y)).map(|c| c.symbol().to_string()))
            .collect()
    };
    assert!(row(h - 1).contains("saved"), "{:?}", row(h - 1));
    assert!(
        (2..5).any(|up| row(h - up).contains("jk")),
        "the keys are still there"
    );
    assert!(
        (0..w).all(|x| buf.cell((x, h - 1)).unwrap().bg == panel_bg),
        "a message is on the panel's ground"
    );
    assert_ne!(
        panel_bg,
        crate::theme::Palette::of(&config).paper(),
        "the panel's ground is not the page's"
    );
}

/// **With no command row, what the settings page says is on its own
/// bottom row** (with `command_line = false` the panel's messages are
/// still seen), and the row is the page's again when nothing is said.
#[test]
fn with_no_command_row_the_settings_page_says_it_on_its_bottom_row() {
    let mut ed = editor_with("那年冬天。\n");
    let mut config = Config::default();
    config.editor.command_line = false;
    let page = yumete_config::panel::Panel::open(None, None);
    let (w, h) = (70u16, 16u16);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut viewport = Seats::default();
    let last = |terminal: &Terminal<TestBackend>| -> String {
        let buf = terminal.backend().buffer();
        (0..w)
            .filter_map(|x| buf.cell((x, h - 1)).map(|c| c.symbol().to_string()))
            .collect()
    };
    terminal
        .draw(|frame| draw(frame, &ed, &config, no_ime(), &mut viewport, Some(&page)))
        .unwrap();
    assert!(
        !last(&terminal).contains("written to"),
        "{:?}",
        last(&terminal)
    );
    ed.set_status("written to config.toml, in force".to_string());
    terminal
        .draw(|frame| draw(frame, &ed, &config, no_ime(), &mut viewport, Some(&page)))
        .unwrap();
    assert!(
        last(&terminal).contains("written to config.toml"),
        "{:?}",
        last(&terminal)
    );
}

/// 那份測試文檔叫什麼——`editor_with` 開的是一個沒有名字的草稿。
fn editor_name() -> String {
    Editor::new().current_buffer().display_name().to_string()
}

/// `:yume-where` names every layer, in order, with what it holds.
///
/// The failure it exists for is silent: a reader installs 宇浩, types
/// 漢字, gets the cut table anyway, and has no way to ask which of six
/// directories the editor actually read. So the test is that the report
/// **names all six kinds of place**, says something about each, and ends
/// with the one answering now — not that any particular directory exists,
/// which depends on the machine.
#[test]
fn where_names_every_layer_it_looked_in() {
    use yumete_ime::{ImeSession, Scheme};
    let ime = ImeSession::new(Scheme::LINGMING, vec![std::path::PathBuf::from("/no/such")]);
    let report = super::where_report(&ime);

    // Every layer that exists on this machine is numbered and labelled.
    let numbered: Vec<&str> = report
        .lines()
        .filter(|l| {
            l.split_once(". ")
                .is_some_and(|(n, _)| n.parse::<u32>().is_ok())
        })
        .collect();
    assert!(numbered.len() >= 4, "too few layers:\n{report}");
    for (nth, line) in numbered.iter().enumerate() {
        assert!(
            line.starts_with(&format!("{}. ", nth + 1)),
            "layers must be numbered in order, got {line:?}\n{report}"
        );
    }
    // The built-in tables are named last, because they are what answers
    // when none of the directories do.
    let builtin = crate::say!("yume.where.builtin");
    assert!(report.contains(&builtin), "{report}");
    assert!(
        report.rfind(&builtin) > report.find("yumete"),
        "the built-in layer comes after the directories\n{report}"
    );
    // …and the last thing it says is which one is mounted — or that none is.
    let mounted = crate::source_said(&ime).unwrap_or_else(|| crate::say!("yume.where.no-table"));
    assert!(report.trim_end().ends_with(&mounted), "{report}");
    // **出廠自帶那一段一家一行**：嵌了幾張就寫幾行，每一行帶方案名，
    // 二進制裏第二張也報得出來。
    for scheme in yumete_ime::builtin_tables() {
        let name = scheme.factory_name().unwrap_or_else(|| scheme.tag());
        assert!(report.contains(name), "出廠自帶要寫出 {name}\n{report}");
    }
    // A directory with nothing in it says so rather than being left blank.
    assert!(
        report.contains(&crate::say!("yume.where.nothing")),
        "{report}"
    );
}

/// #220: an installed data file the core refuses names the *version*, not
/// the symptom. Otherwise `:yume` says nothing at all and the writer sees
/// only 拆分 comments that have stopped appearing.
#[test]
fn yume_names_a_data_file_the_core_will_not_have() {
    let entry = yumete_ime::data_set(Scheme::LINGMING)
        .into_iter()
        .find(|f| f.kind == yumete_ime::DataKind::Annotations)
        .expect("拆分 is in the manifest");
    let dir = std::env::temp_dir().join(format!("yumete-yume-fault-{}", std::process::id()));
    let path = dir.join(entry.file.replace('/', std::path::MAIN_SEPARATOR_STR));
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("fixture dir");
    let mut stale = b"YDV20260828".to_vec();
    stale.extend_from_slice(&[0u8; 64]);
    std::fs::write(&path, &stale).expect("fixture file");

    let ime = ImeSession::new(Scheme::LINGMING, vec![dir]);
    let said = data_faults(&ime);
    assert!(said.contains("chaifen.ydiv"), "names the file: {said}");
    assert!(
        said.contains("YDV20260828"),
        "names what the file says: {said}"
    );
    let want =
        yumete_ime::expected_magic(yumete_ime::DataKind::Annotations).expect("拆分 has a magic");
    assert!(
        said.contains(&String::from_utf8_lossy(want).into_owned()),
        "names what this build wants: {said}"
    );
}

/// The other half of the same rule: a directory with nothing in it is
/// missing everything, and says nothing. Otherwise the clause would be on
/// screen for every writer who has not installed the optional data.
#[test]
fn nothing_installed_is_not_a_fault_worth_saying() {
    let ime = ImeSession::new(
        Scheme::LINGMING,
        vec![std::path::PathBuf::from("/no/such/dir")],
    );
    assert_eq!(data_faults(&ime), "");
}

/// **The candidates of a value typed in the settings panel show over the
/// page**, not under it, in each of the three display styles.
#[test]
fn the_candidates_of_a_value_show_over_the_settings_page() {
    let mut ed = editor_with("那年冬天。\n");
    ed.open_value_line("paragraph mark symbol: ", "");
    let page = yumete_config::panel::Panel::open(None, None);
    let config = Config::default();
    for display in [
        PanelDisplay::Box,
        PanelDisplay::Bottom,
        PanelDisplay::Inline,
    ] {
        let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
        ime.set_panel_display(display);
        ime.input('b');
        let (w, h) = (80u16, 24u16);
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        let mut viewport = Seats::default();
        terminal
            .draw(|frame| draw(frame, &ed, &config, &ime, &mut viewport, Some(&page)))
            .unwrap();
        let text = buffer_to_text(terminal.backend().buffer());
        assert!(text.contains('吧'), "{display:?}:\n{text}");
    }
}

/// **The settings panel's `:` line does not compose** (`:q` there is a
/// command, not a reading in the IME), as the editor's own `:` line does
/// not; a value typed there does.
#[test]
fn the_settings_panels_colon_line_does_not_compose() {
    let mut ed = editor_with("那年冬天。\n");
    ed.open_value_command_line(":", "");
    assert!(!composes_here(&ed));
    ed.open_value_line("paragraph mark symbol: ", "");
    assert!(composes_here(&ed));
}

/// **What the IME is composing counts in fitting a value line**, so a
/// reading being composed does not run off the right edge: the label
/// gives way and the start of the line scrolls off, so the line, the
/// reading and the caret fit the row.
#[test]
fn a_value_line_makes_room_for_the_reading_being_composed() {
    let mut ed = editor_with("那年冬天。\n");
    ed.open_value_line("paragraph mark symbol: ", "abcdefghij");
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "bbbb 吧\n");
    for c in "bbbb".chars() {
        ime.input(c);
    }
    let preedit = yumete_cjk::str_width(&prompt_preedit(&ed, &ime));
    assert!(preedit >= 4, "composing: {preedit}");
    for w in 10..40u16 {
        let (label, skip) = prompt_view(&ed, &ime, w).unwrap();
        let before: String = ed.prompt_before_caret().chars().skip(skip).collect();
        let used = yumete_cjk::str_width(&label) + yumete_cjk::str_width(&before) + preedit + 1;
        assert!(used <= w as usize, "{w}: {label:?} {before:?} + {preedit}");
        assert!(!before.is_empty(), "{w}: something of the line shows");
    }
}

/// **A value line leaves room for the 中/英 tag**, so a long value and its
/// caret do not run under `[中 靈明]`: the value's view
/// gives way, the tag stands whole at the right edge with a space before
/// it, and the caret is left of that space; on a row too narrow for both
/// the tag goes and the value stays in sight. On its own row and on the
/// status line alike.
#[test]
fn a_value_line_leaves_room_for_the_language_tag() {
    let mut ed = editor_with("那年冬天。\n");
    ed.open_value_line("paragraph mark symbol: ", &"abcdefghij".repeat(4));
    let page = yumete_config::panel::Panel::open(None, None);
    let config = Config::default();
    crate::theme::settle(&config, None);
    let ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧\n");
    let tag = language_tag(&ed, &ime);
    assert!(!tag.is_empty(), "the IME is on for a value");
    let tw = yumete_cjk::str_width(&tag);
    for h in [2u16, 12] {
        for w in 6..60u16 {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            let mut viewport = Seats::default();
            terminal
                .draw(|frame| draw(frame, &ed, &config, &ime, &mut viewport, Some(&page)))
                .unwrap();
            let text = buffer_to_text(terminal.backend().buffer());
            let caret = caret_of(&mut terminal, &config);
            let row: String = text
                .lines()
                .nth(caret.y as usize)
                .unwrap_or_default()
                .to_string();
            assert!(
                row.contains("hij"),
                "{w}x{h}: the value's end shows: {row:?}"
            );
            if w as usize > tw + 1 + 4 {
                assert!(row.trim_end().ends_with(tag.as_str()), "{w}x{h}: {row:?}");
                assert!(
                    caret.x as usize + 1 + tw < w as usize,
                    "{w}x{h}: the caret {caret:?} is under the tag: {row:?}"
                );
                let line: String = row
                    .trim_end()
                    .strip_suffix(tag.as_str())
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    line.ends_with(' '),
                    "{w}x{h}: a space before the tag: {row:?}"
                );
            } else {
                assert!(caret.x < w, "{w}x{h}: {caret:?}");
            }
        }
    }
}

/// **The line being typed stays in sight on any window**, below eight rows
/// too: the page gives way first, then the setting's name, then the
/// start of the line — the caret and what stands before it always show,
/// and nothing panics on the way down.
#[test]
fn a_value_typed_in_the_settings_panel_stays_in_sight_on_a_tiny_window() {
    let mut ed = editor_with("那年冬天。\n");
    ed.open_value_line("keys that cross lines: ", "bxyz");
    let page = yumete_config::panel::Panel::open(None, None);
    let config = Config::default();
    for w in 1..40u16 {
        for h in 1..10u16 {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            let mut viewport = Seats::default();
            terminal
                .draw(|frame| draw(frame, &ed, &config, no_ime(), &mut viewport, Some(&page)))
                .unwrap();
            if w < 6 {
                continue;
            }
            let text = buffer_to_text(terminal.backend().buffer());
            let last = text
                .lines()
                .nth(h as usize - 1)
                .unwrap_or_default()
                .to_string();
            assert!(last.contains("bxyz"), "{w}x{h}: {last:?}\n{text}");
            let caret = caret_of(&mut terminal, &config);
            assert_eq!(caret.y, h - 1, "{w}x{h}");
            assert!(caret.x < w, "{w}x{h}: {caret:?}");
        }
    }
    // A line longer than the window: its end, where the caret is.
    ed.open_value_line("export fonts: ", &"serif, ".repeat(10));
    let mut terminal = Terminal::new(TestBackend::new(20, 4)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, &ed, &config, no_ime(), &mut viewport, Some(&page)))
        .unwrap();
    let text = buffer_to_text(terminal.backend().buffer());
    assert!(
        text.lines().nth(3).unwrap_or_default().contains("serif,"),
        "{text}"
    );
    assert!(caret_of(&mut terminal, &config).x < 20);
}

/// **離屏那一支答得出哪幾句**。
///
/// `--shot` 在兩個鍵之間叫 [`settings_request`]，答得出的就地辦了，答不出
/// 的放回去、末了報「沒人接」。這一條盯着那張名單：掉一句，`--keys` 裏那條
/// 命令就會一聲不吭地什麼都不做，而這個倉審前端靠的就是那張照片。
#[test]
fn the_offscreen_path_answers_every_setting_request() {
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    // Warning: **`menu:` 問，不撥**。撥一下寫的是 `PAGE_WISH`，而那是**進程全局**
    // 的——`the_row_holds_as_many_as_the_width_allows` 當場從 6 變成 4，而
    // 它單獨跑是綠的。同「改全局的測試要單獨一個二進制」那一族。
    for tag in [
        "commit:fluency",
        "panel:bottom",
        "inline-preedit:preview",
        "menu:",
        "predict:on",
        "charset:tonggui",
        "charset-sort:original",
        "lanes:tai",
        "single-char:next",
    ] {
        assert!(settings_request(&mut ime, tag).is_some(), "{tag} 沒人答");
    }
    assert_eq!(ime.panel_display(), PanelDisplay::Bottom);
    assert_eq!(ime.inline_preedit(), InlinePreedit::Preview);
    // 換方案要讀磁碟，報告要印幾行——那些留給循環。
    for tag in ["?", "~", "!", "where", "xingchen", "=/tmp/x.txt"] {
        assert!(
            settings_request(&mut ime, tag).is_none(),
            "{tag} 不該在這裏答"
        );
    }
}

/// **`:yume-where` names the word-list files it read, and how many entries
/// each held — never an entry.** The folders are made up for the test.
#[test]
fn where_lists_the_word_files_without_their_words() {
    let base = std::env::temp_dir().join(format!("yumete-where-words-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (app, own) = (base.join("app"), base.join("own"));
    std::fs::create_dir_all(app.join("data")).unwrap();
    std::fs::write(
        app.join("data/lingming_user_dict.txt"),
        "你们\tjk\n他们\tdf\n",
    )
    .unwrap();
    std::fs::create_dir_all(own.join("lingming")).unwrap();
    std::fs::write(own.join("lingming/user_dict.txt"), "她们\tdf\n").unwrap();
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "jk 你\n");
    let page = where_report(&ime);
    assert!(page.contains(&say!("yume.where.words-unread")), "{page}");
    ime.set_user_word_roots(yumete_ime::UserWordRoots {
        app: Some(app.clone()),
        own: Some(own.clone()),
    });
    let page = where_report(&ime);
    assert!(page.contains(&say!("yume.where.words-app")), "{page}");
    assert!(page.contains(&say!("yume.where.words-own")), "{page}");
    assert!(
        page.contains(&say!("yume.where.learn-off")),
        "learning, off by default: {page}"
    );
    // The path as this system writes it: `data\\…` on Windows.
    let native = |a: &str, b: &str| std::path::Path::new(a).join(b).display().to_string();
    let app_line = say!(
        "yume.where.words-file",
        native("data", "lingming_user_dict.txt"),
        2
    );
    assert!(page.contains(&app_line), "{page}");
    let own_line = say!(
        "yume.where.words-file",
        native("lingming", "user_dict.txt"),
        1
    );
    assert!(page.contains(&own_line), "{page}");
    for word in ["你们", "他们", "她们"] {
        assert!(!page.contains(word), "an entry leaked: {word}");
    }
    let _ = std::fs::remove_dir_all(&base);
}
