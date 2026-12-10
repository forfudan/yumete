//! The sidebar, the pickers and the explorer, the palette, and the panels the
//! other topics do not own.

use super::*;

/// **挑選器的框和搜索面板的框，同一個鍵一個答案**。
///
/// 兩扇面板的刪字鍵是同一條規矩：末尾那一格上刪掉看得見的最後一個字，不是「末尾
/// 就什麼都別動」。各自自洽而合起來不是一條規矩，是這一條要攔的。
///
/// Warning: 挑選器只有一層，`D` 和 vim 的那一整套編輯鍵在框裏都是查詢詞裏的字母；
/// 這一條驗的是 `Delete`。
#[test]
fn the_picker_box_and_the_panel_box_answer_d_the_same_way() {
    use crate::picker::Picker;
    let mut p = Picker::new("文件", Vec::new());
    p.push('a');
    p.push('b');
    // 光標停在文字後面那一格——框裏的常態。
    p.move_caret(crate::picker::Caret::End);
    p.delete();
    assert_eq!(
        p.query(),
        "a",
        "挑選器的 Delete 在末尾刪的是看得見的最後那個字"
    );

    // 空框上按，不許 panic，也不許憑空生出東西。
    let mut p = Picker::new("文件", Vec::new());
    p.delete();
    assert_eq!(p.query(), "");
}

#[test]
fn a_key_that_names_a_view_opens_it_switches_to_it_and_closes_it() {
    let dir = tmp().join(format!("yumete-toggle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ch01.md"), "# 第一章\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", dir.join("ch01.md").display()))
        .unwrap();
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Explorer);
    assert!(ed.sidebar_focused());

    // A *different* view's door means 「show me the outline」, not 「close」 —
    // `:sidebar-outline`, since `空格 s` is helix's symbol picker.
    ed.execute(":sidebar-outline").unwrap();
    assert_eq!(
        ed.panel(crate::sidebar::Side::Left).unwrap().view(),
        crate::sidebar::View::Outline
    );
    assert!(ed.sidebar_focused());

    // The same door again closes it: a toggle that cannot undo itself is not
    // a toggle.
    ed.execute(":sidebar-outline").unwrap();
    assert!(ed.panel(crate::sidebar::Side::Left).is_none());

    // **A panel's command is its switch**: the outline opens with the keys,
    // and the same command puts it away wherever the keys are.
    ed.execute(":sidebar-outline").unwrap();
    assert!(ed.sidebar_focused(), "a list takes the keys");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.panel(crate::sidebar::Side::Left).is_some() && !ed.sidebar_focused());
    ed.execute(":sidebar-outline").unwrap();
    assert!(
        ed.panel(crate::sidebar::Side::Left).is_none(),
        "showing, so it closes"
    );

    // **The file tree in the sidebar has no key of its own**: `空格 e` browses
    // on the picker, and the sidebar is named by the command.
    ed.execute(":sidebar-explorer").unwrap();
    assert_eq!(
        ed.panel(crate::sidebar::Side::Left).unwrap().view(),
        crate::sidebar::View::Explorer
    );
    // Another list's command takes the same side over rather than closing it.
    ed.execute(":sidebar-buffers").unwrap();
    assert_eq!(
        ed.panel(crate::sidebar::Side::Left).unwrap().view(),
        crate::sidebar::View::Buffers
    );
    ed.execute(":sidebar-buffers").unwrap();
    assert!(ed.panel(crate::sidebar::Side::Left).is_none());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_sidebar_shows_three_views_of_the_same_question() {
    let dir = tmp().join(format!("yumete-views-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ch01.md"), "# 第一章\n那年\n## 一\n雪\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", dir.join("ch01.md").display()))
        .unwrap();
    ed.execute(":new").unwrap();

    // `Space o` opens straight onto the outline of the file being written…
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    assert!(
        ed.panel(crate::sidebar::Side::Left)
            .unwrap()
            .rows()
            .is_empty(),
        "a scratch has none"
    );

    // …and on a chapter it is the hashes the writer already types.
    ed.prev_buffer();
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    let names: Vec<&str> = ed
        .panel(crate::sidebar::Side::Left)
        .unwrap()
        .rows()
        .iter()
        .map(|r| r.name.trim())
        .collect();
    assert_eq!(names, ["第一章", "一"]);

    // Entering a heading puts the cursor on it and hands the keys back.
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.cursor_line(), 2);
    assert!(!ed.sidebar_focused());

    // Tab walks from the tree on to the buffers, which name what is open.
    ed.open_sidebar_at(&dir);
    ed.on_key(Key::Tab);
    assert_eq!(
        ed.panel(crate::sidebar::Side::Left).unwrap().view(),
        crate::sidebar::View::Buffers
    );
    let names: Vec<String> = ed
        .panel(crate::sidebar::Side::Left)
        .unwrap()
        .rows()
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names[0].starts_with("ch01.md"), "{names:?}");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_sidebar_walks_the_tree_with_the_same_keys_the_text_uses() {
    let dir = tmp().join(format!("yumete-sidekeys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::write(dir.join("卷一/ch01.md"), "第一章\n").unwrap();
    std::fs::write(dir.join("notes.md"), "").unwrap();

    let mut ed = Editor::new();
    ed.open_sidebar_at(&dir);
    assert!(ed.sidebar_focused());

    // `l` opens the directory, `j` steps onto the chapter, `l` opens it —
    // and opening a file means going to write in it, so the keys go back.
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.current_buffer().text(), "第一章\n");
    assert!(!ed.sidebar_focused(), "the keys went back to the text");
    assert!(
        ed.panel(crate::sidebar::Side::Left).is_some(),
        "but the tree stays up"
    );

    // The keys are with the text now, so `空格 w` walks back into the tree;
    // `q` sends them back to the writing and leaves the tree up, and `C-w q`
    // is the one that puts it away.
    type_keys(&mut ed, " ww");
    assert!(ed.sidebar_focused());
    ed.on_key(Key::Char('q'));
    assert!(!ed.sidebar_focused(), "q 把鍵還給正文");
    assert!(ed.panel(crate::sidebar::Side::Left).is_some(), "樹留着");
    type_keys(&mut ed, " ww");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('q'));
    assert!(
        ed.panel(crate::sidebar::Side::Left).is_none(),
        "C-w q closes it"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **Which side each panel lives on is yumete's to say** — #293.
///
/// The location of each type of panel is fixed by yumete; it is not a
/// setting, and there is no command to move one left or right. This keeps
/// the model concise and stable, and less buggy.
#[test]
fn the_panels_go_where_yumete_puts_them() {
    use crate::sidebar::{Panel, Side, View};
    let dir = tmp().join(format!("yumete-sides-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "那年冬天\n").unwrap();

    let mut ed = Editor::new();
    // The whole of the layout, in one place and answerable without an editor
    // in any particular state.
    for panel in [Panel::Files, Panel::Buffers, Panel::Outline, Panel::Search] {
        assert_eq!(ed.side_of(panel), Side::Left, "{panel:?}");
    }
    assert_eq!(
        ed.side_of(Panel::Info),
        Side::Right,
        "「這是什麽」跟着眼睛走"
    );

    ed.open_sidebar_at(&dir);
    assert!(ed.panel(Side::Left).is_some(), "the tree opens on the left");
    assert!(ed.panel(Side::Right).is_none());

    // **`Tab` walks the views that share this slot, and only those** — five
    // on the left (雙鏈 among them), and the 信息 slot is not among them.
    for want in [
        View::Buffers,
        View::Outline,
        View::Search,
        View::Links,
        View::Explorer,
    ] {
        ed.on_key(Key::Tab);
        assert_eq!(ed.panel(Side::Left).unwrap().view(), want);
    }

    // **一個槽一扇面板**（#426）：信息那一扇開在右邊，樹留在左邊，兩邊各坐各的。
    let mut ed = typed("那年冬天");
    ed.open_sidebar_at(&dir);
    // 開樹的那一支把鍵交給它，`C-w w` 轉回正文——`空格 N` 要在正文裏按。
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(
        ed.panel(Side::Left).unwrap().view(),
        View::Explorer,
        "先是文件樹"
    );
    ed.on_key(Key::Char(' '));
    // Warning: 大寫：進邊欄的是 `空格 N`。
    ed.on_key(Key::Char('N'));
    assert_eq!(
        ed.info_in_this_sidebar(Side::Right),
        Some(crate::sidebar::Info::Dictionary)
    );
    assert_eq!(
        ed.panel(Side::Left).unwrap().view(),
        View::Explorer,
        "樹没讓位"
    );

    // …and a column with one view in it says so rather than looking broken.
    // Warning: 大寫纔是「進那一欄」，小寫是「開關那一欄」（`hint.region.into-bar`）。
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('I'));
    ed.on_key(Key::Tab);
    assert_eq!(ed.status(), say!("sidebar.only-view-on-this-side"));

    // **開了，而鍵留在原處**：`空格 N` 不把鍵交給邊欄。
    let mut ed = typed("那年冬天");
    ed.open_sidebar_at(&dir);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('N'));
    assert_eq!(ed.panel_focus(), None, "the keys stay in the writing");

    // 再按一次 `空格 N` 就收起來——連那一格一起還回去，不留一扇空的。
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('N'));
    assert_eq!(ed.info_in_this_sidebar(Side::Right), None, "字典没了");
    assert!(
        ed.panel(Side::Right).is_none(),
        "Warning: 那一格也還回去了，不留空框"
    );

    assert_eq!(Panel::parse("outline"), Some(Panel::Outline));
    assert_eq!(Panel::parse("explorer"), Some(Panel::Files), "vscode 的詞");
    assert_eq!(Panel::parse("files"), None, "舊拼法不留別名");
    assert_eq!(Panel::parse("nope"), None);

    std::fs::remove_dir_all(&dir).ok();
}

/// `C-w` walks the regions, `Esc` does nothing, `q` closes — Feature #293.
/// **窄到畫不下的時候，面板不許拿着鍵**。
///
/// 四扇常駐面板不許「拿着鍵、一個字不畫」：狀態欄 `PAN.NOR`、提示行列着鍵位，而
/// 那一塊是空的。搜索那一支問 `room_for_a_panel`，別的四扇也問。
#[test]
fn a_window_too_narrow_for_a_panel_does_not_let_one_hold_the_keys() {
    use crate::sidebar::Side;
    let dir = tmp().join(format!("yumete-narrow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "一\n").unwrap();

    let mut ed = Editor::new();
    ed.note_window(100, 30);
    ed.open_sidebar_at(&dir);
    assert_eq!(ed.panel_focus(), Some(Side::Left), "寬窗口下進得去");

    // 把終端拖窄：鍵自己回正文，而且說一句。
    ed.note_window(26, 30);
    assert_eq!(ed.panel_focus(), None, "窄到畫不下就不許拿着鍵");
    assert!(ed.status().contains("過窄"), "{}", ed.status());

    // 窄着的時候再按也進不去。
    ed.open_sidebar_at(&dir);
    ed.note_window(26, 30);
    assert_eq!(ed.panel_focus(), None);

    // 拉寬回來就照舊。
    ed.note_window(100, 30);
    ed.open_sidebar_at(&dir);
    assert_eq!(ed.panel_focus(), Some(Side::Left), "拉寬回來進得去");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_panel_has_two_doors_and_esc_is_neither_of_them() {
    use crate::sidebar::Side;
    let dir = tmp().join(format!("yumete-regions-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "一\n").unwrap();

    let mut ed = Editor::new();
    ed.open_sidebar_at(&dir);
    assert!(ed.sidebar_focused());

    // **Esc is not a door.** A panel with a field in it spends Esc on leaving
    // Insert, so one press too many must not put the panel away.
    ed.on_key(Key::Esc);
    assert_eq!(ed.panel_focus(), Some(Side::Left), "Esc did nothing at all");

    // With one panel and one work area the ring is two long, and C-w walks it
    // both ways round.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.panel_focus(), None, "C-w handed the keys to the writing");
    assert!(ed.panel(Side::Left).is_some(), "and left the panel up");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.panel_focus(), Some(Side::Left), "and round again");

    // **`q` 把鍵還給正文，面板留着**。它和 `C-w w` 在這一刻看起來一樣，因為這個
    // 環只有兩格；三格的時候 `C-w w` 走到下一格，`q` 直接回正文。關掉那一格是
    // `C-w q`。
    ed.on_key(Key::Char('q'));
    assert_eq!(ed.panel_focus(), None, "q 把鍵還給正文");
    assert!(ed.panel(Side::Left).is_some(), "面板留着");

    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('q'));
    assert!(ed.panel(Side::Left).is_none(), "C-w q 纔收走那一格");
    assert_eq!(ed.panel_focus(), None);

    // Nothing open but the writing: one region, and neither key has anywhere
    // to go. Warning: **`空格 w` 不開第二工作區**：它走的是**開着的**。
    // **「去哪裏」和「開出來」是兩個動作。** 走一步只走開着的；要多一個編輯區
    // 得說出來——`C-w s`（切一刀，照 helix 的 hsplit）。
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.other_pane().is_none(), "C-w w 只走，不開");
    type_keys(&mut ed, " ww");
    assert!(ed.other_pane().is_none(), "空格 w w 也一樣");
    type_keys(&mut ed, " ws");
    assert!(ed.other_pane().is_some(), "切一刀纔開");

    // Two windows and a panel: three regions, and `w` walks all three in
    // the order they lie — the windows in tree order, then the left sidebar.
    ed.open_sidebar_at(&dir);
    // `C-w l` from the left sidebar lands back in the window the keys left
    // (walking is by position, and the sidebar spans both).
    type_keys(&mut ed, " wl");
    assert_eq!(ed.panel_focus(), None);
    assert_eq!(ed.live_pane(), 1, "back where the keys were");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(
        ed.panel_focus(),
        Some(Side::Left),
        "after the last window, the left panel"
    );
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.panel_focus(), None, "round again");
    assert_eq!(ed.live_pane(), 0, "the first window");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.live_pane(), 1, "the other window is a region too");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn space_b_picks_a_buffer_by_name() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "第一篇")
        .expect("the fixture buffer is writable");
    ed.execute(":new").unwrap();
    ed.current_buffer_mut()
        .insert(0, "第二篇")
        .expect("the fixture buffer is writable");
    ed.execute(":new").unwrap();
    ed.current_buffer_mut()
        .insert(0, "第三篇")
        .expect("the fixture buffer is writable");

    // Space opens the menu; `b` opens the picker over the open files.
    type_keys(&mut ed, " b");
    assert_eq!(ed.mode(), Mode::Picker);
    assert_eq!(ed.picker().map(|p| p.total()), Some(3));

    // Down one and Enter shows that buffer.
    ed.on_key(Key::Down);
    ed.on_key(Key::Enter);
    assert_eq!(ed.mode(), Mode::Normal);
    assert_eq!(ed.current_buffer().text(), "第二篇");
}

/// **一下 `Esc` 就關，退格到頭什麼都不做**。
///
/// 挑選器裏没有模式：`Esc` 不分查詢層與列表層，退到頭的那一下退格也不換層。四個
/// 編輯器（helix、VS Code、Zed、nvim）一個都没有挑選器裏的模式，四個都是一下
/// `Esc` 關掉。「開門就打字」和「一下關窗」是同一件事的兩半，只做一半就要按兩次
/// 纔關得掉。
#[test]
fn one_esc_closes_the_picker_and_backspacing_an_empty_query_does_nothing() {
    let mut ed = Editor::new();
    type_keys(&mut ed, " b");
    assert!(
        ed.picker().is_some_and(|p| p.query().is_empty()),
        "開門就在框裏"
    );
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal);
    assert!(ed.picker().is_none(), "一下就關");

    type_keys(&mut ed, " b");
    ed.on_key(Key::Char('x'));
    ed.on_key(Key::Backspace); // back over the `x`
    assert_eq!(ed.mode(), Mode::Picker);
    assert_eq!(
        ed.picker().map(|p| p.query()),
        Some(""),
        "退回空的，窗還開着"
    );
    ed.on_key(Key::Backspace); // nothing left to go back over
    assert_eq!(ed.mode(), Mode::Picker, "空着再退一下，什麼都不發生");
    assert!(ed.picker().is_some(), "尤其不是關窗");
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal, "出門只有 Esc 這一條");
}

#[test]
fn space_j_lists_the_jumps_and_space_quote_opens_the_last_picker() {
    let dir = tmp().join(format!("yumete-jumps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let one = dir.join("一.md");
    std::fs::write(&one, "那年\n冬天\n山下\n").unwrap();
    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    ed.open_file(&one).unwrap();
    type_keys(&mut ed, " '");
    assert_eq!(ed.mode(), Mode::Normal, "no picker yet: {}", ed.status());
    type_keys(&mut ed, " j");
    assert_eq!(ed.mode(), Mode::Normal, "no jumps yet: {}", ed.status());
    press(&mut ed, "ge");
    type_keys(&mut ed, " j");
    assert_eq!(ed.mode(), Mode::Picker);
    let labels: Vec<String> = ed
        .picker()
        .map(|p| p.items().iter().map(|i| i.label().to_string()).collect())
        .unwrap_or_default();
    assert_eq!(labels, ["一.md:1  那年"]);
    ed.on_key(Key::Enter);
    assert_eq!(ed.cursor_line(), 0, "Enter goes there");
    // The picker closed last opens again as it was.
    type_keys(&mut ed, " '");
    assert_eq!(ed.mode(), Mode::Picker);
    let _ = std::fs::remove_dir_all(&dir);
}

/// helix's four pickers on `空格 s` `S` `d` `D`. With no language server,
/// `s` is the outline and `S` the project's headings, each with the heading
/// above it; `d` and `D` list the diagnostics in helix's columns, the worst
/// first on a line; `l` is the problem at the cursor.
#[test]
fn the_symbol_and_diagnostics_pickers_follow_helix() {
    let dir = tmp().join(format!("yumete-four-pickers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    let ch1 = dir.join("卷一").join("ch1.md");
    std::fs::write(&ch1, "# 第一章\n\n雪。\n\n## 初雪\n\n# 第二章\n").unwrap();
    std::fs::write(dir.join("after.md"), "# 後記\n").unwrap();
    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    ed.open_file(&ch1).unwrap();

    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('s'));
    let labels = |ed: &Editor| -> Vec<String> {
        ed.picker()
            .map(|p| p.items().iter().map(|i| i.label().to_string()).collect())
            .unwrap_or_default()
    };
    assert_eq!(labels(&ed), ["#  第一章", "## 初雪   第一章", "#  第二章"]);
    // The server is asked too; with none, the outline stands.
    let ask = ed.take_symbols_query().expect("asked");
    ed.symbols_without_a_server(ask);
    ed.on_key(Key::Char('二'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.cursor_line(), 6, "Enter goes to the heading");

    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('S'));
    let ask = ed.take_symbols_query().expect("asked");
    assert_eq!(ask, crate::editor::SymbolAsk::Workspace(String::new()));
    ed.symbols_without_a_server(ask);
    let rows = labels(&ed);
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert!(
        rows[0].starts_with("#  後記") && rows[0].ends_with("after.md"),
        "{rows:?}"
    );
    assert!(
        rows[2].contains("初雪") && rows[2].contains("第一章") && rows[2].contains("ch1.md"),
        "{rows:?}"
    );
    ed.on_key(Key::Esc);
    // An open file is listed as its buffer stands, saved or not.
    ed.current_buffer_mut()
        .insert(0, "# 序\n")
        .expect("the buffer is writable");
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('S'));
    let ask = ed.take_symbols_query().expect("asked");
    ed.symbols_without_a_server(ask);
    let rows = labels(&ed);
    assert!(rows.iter().any(|r| r.contains('序')), "{rows:?}");
    ed.on_key(Key::Esc);

    use crate::problem::{Problem, Severity};
    let said = |line, severity, message: &str, code: Option<&str>| Problem {
        line,
        utf16_column: 0,
        severity,
        message: message.into(),
        source: Some("rustc".into()),
        code: code.map(str::to_string),
    };
    ed.set_problems(
        ch1.clone(),
        "test".into(),
        vec![
            said(2, Severity::Hint, "a hint", None),
            said(2, Severity::Error, "an error", Some("E1")),
        ],
    );
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('d'));
    assert_eq!(
        labels(&ed),
        ["ERROR rustc E1 an error", "HINT  rustc    a hint"]
    );
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('D'));
    let rows = labels(&ed);
    assert!(
        rows[0].starts_with("ERROR rustc E1 ")
            && rows[0].contains("ch1.md")
            && rows[0].ends_with("an error"),
        "{rows:?}"
    );
    ed.on_key(Key::Esc);

    // `空格 l`: the problem at the cursor, in a float.
    ed.set_cursor(ed.current_buffer().rope().line_to_char(2));
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('l'));
    assert!(ed.picker().is_none());
    assert_ne!(ed.status(), say!("problem.none-here"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `:sidebar-info` leaves the keys in the writing — the panel is drawn from
/// where the cursor is — and the two doors in and out still work.
#[test]
fn the_info_panel_leaves_the_keys_in_the_writing() {
    let mut ed = Editor::new();
    ed.execute(":sidebar-info").unwrap();
    assert!(ed.panel_focus().is_none(), "the keys stayed in the writing");
    assert!(ed.showing(crate::sidebar::View::Info).is_some());
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.panel_focus().is_some(), "C-w walks into the panel");
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.panel_focus().is_none(), "空格 w walks back out");
    ed.execute(":sidebar-info").unwrap();
    assert!(
        ed.showing(crate::sidebar::View::Info).is_none(),
        "the same command puts it away"
    );
}

/// **一扇挑選器一個狀態**：開門就在框裏打字，`Tab`/`S-Tab`、`C-n`/`C-p`、
/// `↑`/`↓` 走單子，`Enter` 開，`Esc` 關；高亮那一條在旁邊預覽。
///
/// Warning: **`j`、`q`、`i` 是查詢詞裏的字母**，不是列表那一層的命令。
#[test]
fn the_picker_walks_its_list_and_shows_what_it_is_standing_on() {
    let dir = tmp().join(format!("yumete-picker-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("一.md"), "第一章的頭一句。\n第二句。\n").unwrap();
    std::fs::write(dir.join("二.md"), "另一章。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("一.md")).unwrap();
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('f'));
    assert!(ed.picker().is_some(), "空格 f 開得了挑選器");
    // 走查跑在旁邊，而這裏没有主循環替它收（同 `wait_for_the_search`）。
    ed.wait_for_the_picker();

    // The preview is the file the highlight is on — the open buffer where
    // there is one, so unsaved writing shows.
    let (name, lines) = ed.picker_preview(4).expect("something highlighted");
    assert!(name.ends_with(".md"), "{name}");
    assert!(!lines.is_empty());

    // **六個移動鍵，一個一個按過**：往前 `Tab`/`C-n`/`↓`，往後 `S-Tab`/`C-p`/`↑`。
    // 單子上兩條，所以走一步換一條、再走一步換回來。
    let first = ed.picker_preview(4).unwrap().0;
    for forward in [Key::Tab, Key::Ctrl('n'), Key::Down] {
        ed.on_key(forward);
        assert_ne!(
            ed.picker_preview(4).unwrap().0,
            first,
            "{forward:?} 往前走了一條"
        );
        ed.on_key(Key::Up);
        assert_eq!(ed.picker_preview(4).unwrap().0, first, "↑ 走回來了");
    }
    for back in [Key::BackTab, Key::Ctrl('p'), Key::Up] {
        ed.on_key(back);
        assert_ne!(
            ed.picker_preview(4).unwrap().0,
            first,
            "{back:?} 往後走了一條"
        );
        ed.on_key(Key::Down);
        assert_eq!(ed.picker_preview(4).unwrap().0, first, "↓ 走回來了");
    }

    // 打字就篩，`Enter` 開中那一條。
    ed.on_key(Key::Char('二'));
    assert_eq!(ed.picker().unwrap().matches().len(), 1);
    ed.on_key(Key::Enter);
    assert!(ed.picker().is_none());
    assert!(ed
        .current_buffer()
        .path()
        .is_some_and(|p| p.ends_with("二.md")));
    std::fs::remove_dir_all(&dir).ok();
}

/// **`空格 e` — browsing, one directory at a time.**
///
/// Measured against the real helix: its `space e` is the picker widget over
/// one directory, with `../` as the first row, not a tree. The thing that
/// makes it browsing rather than picking is that Enter on a directory
/// re-roots the same picker instead of choosing anything.
#[test]
fn the_explorer_lists_one_directory_and_walks_into_it() {
    let dir = tmp().join(format!("yumete-explorer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::create_dir_all(dir.join("target")).unwrap();
    std::fs::write(dir.join("卷一").join("一.md"), "第一章。\n").unwrap();
    std::fs::write(dir.join("序.md"), "序。\n").unwrap();
    std::fs::write(dir.join("target").join("built.md"), "built\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("序.md")).unwrap();

    type_keys(&mut ed, " e");
    let rows = |ed: &Editor| -> Vec<String> {
        ed.picker()
            .unwrap()
            .matches()
            .iter()
            .map(|i| i.label().to_string())
            .collect()
    };
    // Directories first, `..` at the head, and everything shown, the build
    // tree included, as helix's explorer shows it.
    assert_eq!(
        rows(&ed),
        vec!["../", "target/", "卷一/", "序.md"],
        "listed once, in that order"
    );

    // **Enter on a directory does not choose anything**: the picker stays up,
    // one level down, with the query cleared.
    ed.on_key(Key::Char('卷'));
    ed.on_key(Key::Enter);
    assert!(ed.picker().is_some(), "still browsing");
    assert_eq!(rows(&ed), vec!["../", "一.md"]);
    assert_eq!(ed.picker().unwrap().query(), "", "a step is not a search");

    // Its preview is what is in it, so a directory can be read before it is
    // entered.
    let (name, shown) = ed.picker_preview(4).expect("something highlighted");
    assert_eq!(name, "../");
    assert!(shown.contains(&String::from("卷一/")), "{shown:?}");

    // `..` climbs, and a file opens and closes the picker, as `空格 f` does.
    ed.on_key(Key::Enter);
    assert_eq!(
        rows(&ed),
        vec!["../", "target/", "卷一/", "序.md"],
        "back up"
    );
    ed.on_key(Key::Char('序'));
    ed.on_key(Key::Enter);
    assert!(
        ed.picker().is_none(),
        "a file is a choice, and a choice closes it"
    );
    assert!(ed
        .current_buffer()
        .path()
        .is_some_and(|p| p.ends_with("序.md")));
    std::fs::remove_dir_all(&dir).ok();
}

/// **`A-h` in the explorer keeps it the explorer**: it lists the same
/// directory again with the new sieve, and the sieve lasts as it walks. It
/// does not turn into the project's file picker.
#[test]
fn alt_h_in_the_explorer_lists_the_same_directory_again() {
    let dir = tmp().join(format!("yumete-explorer-sieve-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("子倉")).unwrap();
    std::fs::write(dir.join("子倉").join("章.md"), "章。\n").unwrap();
    std::fs::write(dir.join(".點.md"), "點。\n").unwrap();
    std::fs::write(dir.join(".gitignore"), "子倉/\n").unwrap();
    std::fs::write(dir.join("序.md"), "序。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("序.md")).unwrap();
    let rows = |ed: &Editor| -> Vec<String> {
        let mut rows: Vec<String> = ed
            .picker()
            .unwrap()
            .matches()
            .iter()
            .map(|i| i.label().to_string())
            .collect();
        rows.sort();
        rows
    };
    type_keys(&mut ed, " e");
    let title = ed.picker().unwrap().title.clone();
    assert_eq!(
        rows(&ed),
        vec!["../", ".gitignore", ".點.md", "子倉/", "序.md"],
        "everything at first"
    );
    // One press hides both; the title is still the directory, one level only.
    ed.on_key(Key::Alt('h'));
    assert_eq!(ed.picker().unwrap().title, title, "still the explorer");
    assert_eq!(rows(&ed), vec!["../", "序.md"]);
    // Then the ignored half comes back, and the sieve lasts into a directory.
    ed.on_key(Key::Alt('h'));
    assert_eq!(rows(&ed), vec!["../", "子倉/", "序.md"]);
    for c in "子倉".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    assert_eq!(rows(&ed), vec!["../", "章.md"]);
    let sieve = ed.picker().unwrap().sieve.clone().unwrap();
    assert_eq!(
        (sieve.hidden, sieve.ignored),
        (false, true),
        "kept on the way down"
    );
    // A typed query survives the press.
    ed.on_key(Key::Char('章'));
    ed.on_key(Key::Alt('h'));
    assert_eq!(ed.picker().unwrap().query(), "章");
    std::fs::remove_dir_all(&dir).ok();
}

/// `空格 E` starts where this file is, not where the project is — helix's
/// `file_explorer_in_current_buffer_directory`.
#[test]
fn the_other_explorer_starts_in_this_files_own_directory() {
    let dir = tmp().join(format!("yumete-explorer-here-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::write(dir.join("卷一").join("一.md"), "第一章。\n").unwrap();
    std::fs::write(dir.join("序.md"), "序。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一").join("一.md")).unwrap();

    type_keys(&mut ed, " E");
    let rows: Vec<String> = ed
        .picker()
        .unwrap()
        .matches()
        .iter()
        .map(|i| i.label().to_string())
        .collect();
    assert_eq!(rows, vec!["../", "一.md"], "the chapter's own folder");
    std::fs::remove_dir_all(&dir).ok();
}

/// **字母鍵是查詢詞裏的字母，不是命令**。
///
/// `j`/`k`、`q`、`i`、`g`/`G`、`d`/`D`/`c`/`C`/`a`/`A`/`I` 那一套框裏的編輯鍵、`/`
/// ——没有那樣一層命令，每一個都落進查詢詞。
#[test]
fn the_pickers_old_commands_are_letters_of_the_query_now() {
    let mut ed = Editor::new();
    type_keys(&mut ed, " b");
    for c in "jqigGdDcCaAI/".chars() {
        ed.on_key(Key::Char(c));
    }
    assert_eq!(ed.mode(), Mode::Picker, "一個都没把窗關掉");
    assert_eq!(
        ed.picker().map(|p| p.query()),
        Some("jqigGdDcCaAI/"),
        "全進了框"
    );
}

/// **`A-h` 轉一格：跳過哪些，四態繞回來，打過的字留着**。
///
/// 次序照搜索面板那個 `7` 鍵：`(隱藏, 忽略)` 走 `(f,f) → (f,t) → (t,f) → (t,t) →
/// (f,f)`。隱藏那一檔真的管用——點開頭的目錄本來一條都不列，撥到第三格就列得出來。
#[test]
fn alt_h_cycles_what_the_picker_skips_and_keeps_the_query() {
    let dir = tmp().join(format!("yumete-picker-sieve-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".隱")).unwrap();
    std::fs::write(dir.join("甲稿.md"), "一行\n").unwrap();
    std::fs::write(dir.join(".隱/乙稿.md"), "一行\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    type_keys(&mut ed, " f");
    ed.wait_for_the_picker();

    // 出廠那一格：隱藏和忽略都不搜，所以 `.隱/` 底下那一份不在單子上。
    let skipping = |ed: &Editor| {
        let sieve = ed
            .picker()
            .expect("開着")
            .sieve
            .clone()
            .expect("走磁碟那一扇有篩子");
        (sieve.hidden, sieve.ignored)
    };
    assert_eq!(skipping(&ed), (false, false), "出廠是「不搜隱藏＋忽略」");
    let listed = |ed: &mut Editor| {
        ed.wait_for_the_picker();
        ed.picker().expect("開着").total()
    };
    let plain = listed(&mut ed);

    // 打幾個字，往後每一格都要原封不動留着。
    ed.on_key(Key::Char('稿'));
    assert_eq!(ed.picker().map(|p| p.query()), Some("稿"));

    // 第二格：放開忽略那一半（`.gitignore` 擋掉的目錄）。隱藏還關着。
    ed.on_key(Key::Alt('h'));
    assert_eq!(skipping(&ed), (false, true), "第一步放開的是忽略那一半");
    assert_eq!(ed.picker().map(|p| p.query()), Some("稿"), "打過的字留着");

    // 第三格：隱藏的搜、忽略的不搜——`.隱/乙稿.md` 這下進來了。
    ed.on_key(Key::Alt('h'));
    assert_eq!(skipping(&ed), (true, false));
    assert!(
        listed(&mut ed) > plain,
        "隱藏那一檔真的管用：{} > {plain}",
        listed(&mut ed)
    );
    assert_eq!(ed.picker().map(|p| p.query()), Some("稿"));

    // 第四格：全部搜索。
    ed.on_key(Key::Alt('h'));
    assert_eq!(skipping(&ed), (true, true));

    // 再一下繞回出廠那一格。
    ed.on_key(Key::Alt('h'));
    assert_eq!(skipping(&ed), (false, false), "四態繞回來");
    assert_eq!(listed(&mut ed), plain, "單子也回到原樣");
    assert_eq!(ed.picker().map(|p| p.query()), Some("稿"));
    std::fs::remove_dir_all(&dir).ok();
}

/// **挑選器那一行提示：一行，`Tab S-Tab` 寫在前面，`A-h` 寫着此刻跳過哪些**。
#[test]
fn the_pickers_hint_row_names_what_the_walk_skips() {
    let mut ed = Editor::new();
    type_keys(&mut ed, " f");
    let row = |ed: &Editor| match ed.hint() {
        crate::editor::Hint::Keys(_, keys) => keys,
        other => panic!("提示行不是一排鍵：{other:?}"),
    };
    let keys = row(&ed);
    let shown: Vec<&str> = keys.iter().map(|(k, _)| k.as_ref()).collect();
    assert_eq!(
        shown,
        vec!["Enter", "Tab S-Tab ↑ ↓", "A-h", "Esc"],
        "次序是定下來的"
    );
    assert_eq!(keys[0].1, say!("hint.picker.open"));
    assert_eq!(keys[1].1, say!("hint.sidebar.move"));
    assert_eq!(
        keys[2].1,
        say!("hint.picker.skip-hidden-and-ignored"),
        "出廠那一格"
    );
    assert_eq!(
        keys[3].1,
        say!("hint.close"),
        "Esc 說的是「關」，不是「回列表」"
    );

    // 轉一格，提示行跟着改。
    ed.on_key(Key::Alt('h'));
    assert_eq!(row(&ed)[2].1, say!("hint.picker.skip-hidden"));
    ed.on_key(Key::Alt('h'));
    assert_eq!(row(&ed)[2].1, say!("hint.picker.skip-ignored"));
    ed.on_key(Key::Alt('h'));
    assert_eq!(row(&ed)[2].1, say!("hint.picker.search-everything"));

    // Warning: **不走磁碟的那幾扇不寫 `A-h`**——那裏没有篩子，按下去什麼都不發生，而没綁
    // 的鍵不許寫進提示行。
    let mut ed = Editor::new();
    type_keys(&mut ed, " b");
    let shown: Vec<String> = row(&ed).iter().map(|(k, _)| k.to_string()).collect();
    assert_eq!(
        shown,
        vec!["Enter", "Tab S-Tab ↑ ↓", "Esc"],
        "緩衝區那一扇没有 A-h"
    );
}

/// **挑選器開着，模式詞照舊說它底下那扇窗**：挑選器浮在頁面上，鍵寫在命令行，
/// 狀態行不換成它的詞。關掉落在 Normal，所以開着的時候說的也是 Normal 那個詞。
#[test]
fn an_open_picker_leaves_the_mode_word_to_the_window() {
    let mut ed = typed("那年冬天很冷。");
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('b'));
    assert_eq!(ed.mode(), Mode::Picker, "鍵歸挑選器");
    assert_eq!(ed.mode_label().as_deref(), Some("NOR"), "狀態行說的是窗");
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal);
    assert_eq!(ed.mode_label().as_deref(), Some("NOR"), "關掉之後同一個詞");
}

/// **模式詞說的是「鍵在哪」，不只是「鍵是什麼」**。
///
/// 站在結果名單上和站在正文裏按 `d` 的後果完全不同：一個清搜索詞，一個刪稿子。所
/// 以不都寫 `NORMAL`，而是 `PAN.NOR` 和 `PAN.INS`——同時表示區域和狀態。
///
/// 順帶測第二件：**下面那一行已經說了的，這一行不再說一遍**。`:` 那一行寫着
/// `:`，`/` 那一行寫着「搜索:」——模式詞在那五種情況下是第二遍，而這條線上
/// 每一格都要跟位置、檔名、字符讀數搶（#394、#500）。
#[test]
fn the_mode_word_says_which_surface_has_the_keys() {
    let mut ed = typed("那年冬天很冷。");
    assert_eq!(ed.mode_label().as_deref(), Some("NOR"), "正文裏");

    ed.on_key(Key::Char('i'));
    assert_eq!(ed.mode_label().as_deref(), Some("INS"));
    ed.on_key(Key::Esc);

    ed.on_key(Key::Char('v'));
    assert_eq!(ed.mode_label().as_deref(), Some("SEL"), "選區在長");
    ed.on_key(Key::Esc);

    // 開面板，鍵落在查詢框裏。
    ed.open_search();
    assert_eq!(ed.mode(), Mode::Field);
    assert_eq!(ed.mode_label().as_deref(), Some("PAN.INS"), "框裏在打字");

    // `Esc` 出框，鍵還在面板裏——這一格不寫 `NORMAL`。
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal, "模式真的是 Normal");
    assert!(ed.sidebar_focused(), "而鍵在面板裏");
    assert_eq!(
        ed.mode_label().as_deref(),
        Some("PAN.NOR"),
        "所以說 PAN.NOR"
    );

    // 五個不畫的：下面那一行已經寫着它們自己的名字了。
    let mut ed = typed("那年冬天很冷。");
    for key in [':', '/'] {
        ed.on_key(Key::Char(key));
        assert_eq!(ed.mode_label(), None, "{key} 那一行自己會說");
        ed.on_key(Key::Esc);
    }
}

/// **鍵交回正文之後，那一行不再是空的**。
///
/// `Enter` 站在一處命中上，鍵落到正文、名單留在屏幕上——這是設計：要讀的是那一
/// 句話在自己的上下文裏讀不讀得通。鍵位行若從那一刻起整行空白，眼前擺着十一處命
/// 中，而没有一個字說怎麼走它們、怎麼回去。手冊自己的規矩是：拿着鍵的那一半有義
/// 務說出路。
#[test]
fn the_row_says_the_way_back_while_the_list_is_still_up() {
    let mut ed = typed("那年冬天很冷。\n冷得出奇。\n那年的冷。");
    // 没有面板的正文：這一行本來就該是空的。
    assert!(matches!(ed.hint(), Hint::Quiet), "没開面板就没話說");

    ed.open_search();
    for c in "冷".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.settle_search();
    // 站在一處命中上按 Enter：鍵交回正文。
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Enter);
    assert!(!ed.sidebar_focused(), "鍵在正文裏");

    let Hint::Keys(_, keys) = ed.hint() else {
        panic!("那一行又空了：{:?}", ed.hint());
    };
    let said: Vec<&str> = keys.iter().map(|(key, _)| key.as_ref()).collect();
    assert!(said.contains(&"n N"), "走命中的鍵要在：{said:?}");
    assert!(
        said.iter().any(|k| k.contains('w')),
        "回名單的鍵要在：{said:?}"
    );
}

/// **`:bd` 之後緩衝區那一扇面板不許留着關掉的那一條**。
///
/// 那一扇的行是推進去存着的（`refresh_panel`），不是每幀現算；所以
/// `close_buffer` 和換緩衝區那條路一樣要叫 `refresh_sidebar`——否則單子上那一條還
/// 在，還標着「你在這裏」，按下去打開的是一個已經不在的號碼。
#[test]
fn closing_a_buffer_redraws_the_buffer_list() {
    use crate::sidebar::Side;
    let dir = tmp().join(format!("yumete-bd-panel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("one.md"), "甲\n").unwrap();
    std::fs::write(dir.join("two.md"), "乙\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("one.md")).unwrap();
    ed.open_file(dir.join("two.md")).unwrap();
    ed.execute(":sidebar-buffers").unwrap();
    let names = |ed: &Editor| -> Vec<String> {
        ed.panel(Side::Left)
            .expect("那一扇開着")
            .rows()
            .iter()
            .map(|r| r.name.clone())
            .collect()
    };
    assert_eq!(names(&ed).len(), 2, "兩條：{:?}", names(&ed));
    ed.execute(":buffer-close!").unwrap();
    assert_eq!(names(&ed).len(), 1, "關掉一條就該少一條：{:?}", names(&ed));
    // 「你在這裏」那個記號也跟着走——它是按號碼標的，而號碼被往前挪了。
    let rows = ed.panel(Side::Left).expect("那一扇開着").rows().to_vec();
    assert!(rows[0].expanded, "剩下那一條就是眼前這一份：{rows:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **一層目錄砍在排序之後**。
///
/// 目錄給出來的次序是文件系統的次序，先砍再排的話，超過上限的那一層留下的是任意
/// 的五百個，`ch0001.md` 可能不在樹上而 `ch0600.md` 在。
#[test]
fn a_huge_directory_keeps_the_first_names_not_an_arbitrary_five_hundred() {
    let dir = tmp().join(format!("yumete-bigdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for n in 1..=600 {
        std::fs::write(dir.join(format!("ch{n:04}.md")), "一行\n").unwrap();
    }
    let mut panel = crate::sidebar::Sidebar::new(&dir);
    panel.rebuild();
    let names: Vec<&str> = panel.rows().iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names.len(), 500, "上限照舊是五百");
    assert_eq!(names[0], "ch0001.md", "留下的是按名字數的頭五百個");
    assert_eq!(names[499], "ch0500.md");
    std::fs::remove_dir_all(&dir).ok();
}

/// **挑選器開門那一刻名單是空的，走查在旁邊跑**：流式，和 helix 一樣不設上限。
///
/// 走查不跑在按鍵那一下上，也不封頂兩萬個檔、硬停五秒：那樣大目錄裏開一次
/// `空格 f` 凍最多五秒，而第兩萬個之後的檔打出全名也搜不到。
///
/// 第二半盯的是**散文檔排在前面**那一條。流式之後次序由磁盤決定，所以它是一格明
/// 寫的平手條件，不靠收的次序。三個檔按路徑排是 丙.md／乙.rs／甲.md，而名單上要是
/// 丙.md／甲.md／乙.rs。
#[test]
fn the_picker_opens_before_the_walk_has_found_anything() {
    let dir = tmp().join(format!("yumete-picker-stream-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["甲.md", "乙.rs", "丙.md"] {
        std::fs::write(dir.join(name), "一行\n").unwrap();
    }
    let mut ed = Editor::new();
    ed.set_root(&dir);
    type_keys(&mut ed, " f");
    assert!(ed.picker().is_some(), "面板立刻就開");
    // 收是主循環（或者 `wait_for_the_picker`）做的事，而這裏誰都還没收過。
    assert_eq!(ed.picker().unwrap().total(), 0, "開門那一刻名單是空的");
    assert!(ed.still_filling_the_picker(), "走查在旁邊跑");

    ed.wait_for_the_picker();
    assert!(!ed.still_filling_the_picker(), "走完就撤");
    let names: Vec<&str> = ed
        .picker()
        .unwrap()
        .matches()
        .iter()
        .map(|one| one.label())
        .collect();
    assert_eq!(
        names,
        ["丙.md", "甲.md", "乙.rs"],
        "散文檔在前，各按走查次序"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`Space ?` is helix's command palette**: the list of every command and
/// key's command, searched by what each does.
#[test]
fn space_question_mark_opens_the_palette() {
    let mut ed = typed("one\n");
    press(&mut ed, " ?");
    assert_eq!(ed.mode(), Mode::Lookfor);
}

/// **The outline's fold keys belong to the outline's own panel.** With the
/// outline on the left and the keys in the right sidebar, `h` there does not
/// fold the heading highlighted on the left.
#[test]
fn h_in_the_other_sidebar_leaves_the_outline_alone() {
    use crate::sidebar::Side;
    let mut ed = typed("# 一\n\n## 甲\n\n# 二\n");
    ed.execute(":sidebar-outline").unwrap();
    let rows = |ed: &Editor| ed.panel(Side::Left).map(|p| p.rows().len());
    assert_eq!(rows(&ed), Some(3));
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('N'));
    ed.focus_slot(Side::Right);
    assert_eq!(ed.panel_focus(), Some(Side::Right));
    ed.on_key(Key::Char('h'));
    assert_eq!(rows(&ed), Some(3), "the outline on the left is not folded");
    ed.focus_slot(Side::Left);
    ed.on_key(Key::Char('h'));
    assert_eq!(rows(&ed), Some(2), "in its own panel `h` folds it");
}

/// **The palette and `:keymap-actions` show the key a command is on now**:
/// vim's under the vim keymap, the reader's own where they moved it, not
/// helix's default.
#[test]
fn the_palette_shows_the_key_in_force() {
    let mut ed = Editor::new();
    assert_eq!(ed.keys_now("move_next_word_start").as_deref(), Some("w"));
    assert_eq!(
        ed.keys_now("vim_insert_mode"),
        None,
        "helix's keymap has no key for it"
    );
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    assert_eq!(
        ed.keys_now("vim_insert_mode").as_deref(),
        Some("i"),
        "vim's key under vim"
    );
    ed.set_key_preset(yumete_cjk::KeyPreset::Helix);
    let mut lines = HashMap::new();
    lines.insert("w".to_string(), "no_op".to_string());
    lines.insert("n".to_string(), "move_next_word_start".to_string());
    ed.set_key_aliases(lines);
    assert_eq!(
        ed.keys_now("move_next_word_start").as_deref(),
        Some("n"),
        "the reader's own key"
    );
}

/// **The sidebar's keys on the status line, when the hint row is off, are
/// the same sentence**: the keys come from the table, the words from the
/// message files.
#[test]
fn the_sidebar_sentence_reads_as_before() {
    use crate::sidebar::Side;
    let mut ed = typed("# 一\n\n# 二\n");
    ed.execute(":sidebar-outline").unwrap();
    ed.focus_slot(Side::Left);
    let want = format!(
        "j k {} · J K {} · g G {} · l {} · h {} · Tab {} · w {} · R {} · C-w {} · q {}",
        say!("hint.sidebar.word.move"),
        say!("hint.sidebar.word.page"),
        say!("hint.sidebar.word.ends"),
        say!("hint.sidebar.word.enter"),
        say!("hint.sidebar.word.collapse"),
        say!("hint.sidebar.other-view"),
        say!("hint.sidebar.width"),
        say!("hint.sidebar.word.reread"),
        say!("hint.sidebar.word.next-region"),
        say!("hint.to-the-text"),
    );
    assert_eq!(ed.sidebar_keys(), want);
}

/// **The palette names the keys that run a command now**: under vim, `x`
/// is vim's, a helix key the flavour switched off does nothing, and with
/// `vim_space_menu` off the menu is on `\`.
#[test]
fn the_palette_names_the_keys_vim_really_has() {
    let mut ed = typed_vim("abc\n");
    assert_eq!(ed.keys_now("vim_delete_char_forward").as_deref(), Some("x"));
    assert_eq!(ed.keys_now("extend_line_below"), None, "x is vim's");
    assert_eq!(ed.keys_now("select_all"), None, "% is vim's");
    ed.execute(":keymap-yumete-flavor off").unwrap();
    assert_eq!(
        ed.keys_now("delete_word_forward"),
        None,
        "A-d does nothing with the item off"
    );
    assert!(
        ed.keys_now("file_picker")
            .is_some_and(|k| k.starts_with('\\')),
        "{:?}",
        ed.keys_now("file_picker")
    );
}

/// **A sidebar opened again shows the panel it was closed on**, by `C-w e`
/// and by the tab line's block alike, not the first panel.
#[test]
fn a_sidebar_reopens_on_its_last_panel() {
    use crate::sidebar::{Side, View};
    let dir = tmp().join(format!("yumete-last-panel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "# 一\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("a.md")).unwrap();
    ed.open_sidebar_showing(&dir, View::Outline);
    ed.toggle_sidebar(Side::Left);
    assert!(ed.panel(Side::Left).is_none());
    ed.toggle_sidebar(Side::Left);
    assert_eq!(ed.panel(Side::Left).map(|p| p.view()), Some(View::Outline));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The buffer list's `+` follows the edit and the save**, as the 大綱 does.
#[test]
fn the_buffer_list_follows_the_modified_mark() {
    let dir = tmp().join(format!("yumete-buflist-plus-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("one.md");
    std::fs::write(&file, "text\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute(":sidebar-buffers").unwrap();
    ed.panel_focus = None;
    let name = |ed: &Editor| {
        let side = ed.showing(crate::sidebar::View::Buffers).unwrap();
        ed.panel(side).unwrap().rows()[0].name.clone()
    };
    assert!(!name(&ed).ends_with('+'), "{}", name(&ed));
    press(&mut ed, "ix");
    ed.on_key(Key::Esc);
    assert!(name(&ed).ends_with(" +"), "an edit marks it: {}", name(&ed));
    press(&mut ed, ":w");
    ed.on_key(Key::Enter);
    assert!(!name(&ed).ends_with('+'), "a save clears it: {}", name(&ed));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A click into a sidebar puts the typing down first**: from Insert or
/// with a `:` line open, the keys a sidebar reads are Normal mode's, so the
/// text is left as `Esc` leaves it and the line is shut — and the next key
/// moves in the sidebar instead of typing into the text.
#[test]
fn a_click_into_a_sidebar_puts_the_typing_down() {
    let (mut ed, _) = two_files_side_by_side();
    ed.execute(":sidebar-outline").unwrap();
    let side = ed.panel_focus().expect("open");
    let live = ed.live_window();
    ed.focus_window(live);
    let text = ed.current_buffer().rope().to_string();
    press(&mut ed, "iX");
    assert_eq!(ed.mode(), Mode::Insert);
    ed.click_sidebar(side, Some(0));
    assert_eq!(ed.mode(), Mode::Normal, "Insert is left");
    assert_eq!(ed.panel_focus(), Some(side));
    press(&mut ed, "j");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        format!("X{text}"),
        "j moved in the sidebar, not into the text"
    );
    assert_eq!(ed.panel(side).expect("open").selected(), 1);
    ed.focus_window(live);
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        text,
        "what was typed is one change, undone whole"
    );

    press(&mut ed, ":so");
    assert_eq!(ed.mode(), Mode::Command);
    ed.click_sidebar(side, Some(0));
    assert_eq!(ed.mode(), Mode::Normal, "the line is shut");
    assert!(ed.prompt().is_none());
    assert_eq!(ed.panel_focus(), Some(side));
}

/// **A picker's helix keys** (`ui/picker.rs`): `Home` `End` the first and
/// the last entry, `C-d` `C-u` a page, `C-t` the preview, `C-v` `C-s` the
/// entry in a split. Under vim the query keeps the cmdline's `Home` and
/// `C-u`.
#[test]
fn a_pickers_helix_keys() {
    let three = |vim: bool| {
        let mut ed = match vim {
            true => typed_vim("第一篇"),
            false => typed("第一篇"),
        };
        ed.execute(":new").unwrap();
        ed.current_buffer_mut().insert(0, "第二篇").unwrap();
        ed.execute(":new").unwrap();
        ed.current_buffer_mut().insert(0, "第三篇").unwrap();
        ed.open_buffer_picker();
        ed
    };
    let at = |ed: &Editor| ed.picker().map(|p| p.selected());
    let mut ed = three(false);
    ed.on_key(Key::End);
    assert_eq!(at(&ed), Some(2), "End: the last entry");
    ed.on_key(Key::Home);
    assert_eq!(at(&ed), Some(0), "Home: the first");
    ed.on_key(Key::PageDown);
    let paged = at(&ed);
    ed.on_key(Key::Home);
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(at(&ed), paged, "C-d: PageDown");
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(at(&ed), Some(0), "C-u: PageUp");
    type_keys(&mut ed, "篇");
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(
        ed.picker().map(|p| p.query()),
        Some("篇"),
        "C-u pages, the query stays"
    );
    assert_eq!(ed.picker().map(|p| p.preview_hidden), Some(false));
    ed.on_key(Key::Ctrl('t'));
    assert_eq!(
        ed.picker().map(|p| p.preview_hidden),
        Some(true),
        "C-t puts the preview away"
    );
    ed.on_key(Key::Ctrl('t'));
    assert_eq!(
        ed.picker().map(|p| p.preview_hidden),
        Some(false),
        "and back"
    );
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Down);
    let Some(crate::picker::Item::Buffer(i, _)) = ed.picker().and_then(|p| p.chosen()) else {
        panic!("a buffer")
    };
    let wanted = ed.buffers[i].text();
    ed.on_key(Key::Ctrl('v'));
    assert_eq!(ed.mode(), Mode::Normal);
    assert!(ed.other_pane().is_some(), "C-v split the window");
    assert_eq!(
        ed.current_buffer().text(),
        wanted,
        "the new window shows the entry"
    );

    let mut ed = three(true);
    type_keys(&mut ed, "篇");
    ed.on_key(Key::Home);
    assert_eq!(
        ed.picker().map(|p| p.caret()),
        Some(0),
        "vim: Home moves the caret"
    );
    ed.on_key(Key::End);
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(
        ed.picker().map(|p| p.query()),
        Some(""),
        "vim: C-u clears to the caret"
    );
    ed.on_key(Key::Ctrl('s'));
    assert!(ed.other_pane().is_some(), "vim: C-s split the window too");
}

/// **helix's prompt keys on the `:` line and a picker's query** (hx
/// 25.07.1 in a pty, `:insert-output echo one two` and the keys, then
/// Enter): `A-b` lands before `two`, twice before `one`; `A-f` twice from
/// the start before `echo`'s next word; `A-b C-k` leaves `one`; between
/// two spaces `A-b` stops after the first; a `/` ends a word; `C-r "`
/// puts the yank at the caret, its line break left out, and `C-r` then
/// `Esc` closes the prompt.
#[test]
fn helix_prompt_keys_edit_the_line_and_a_pickers_query() {
    let line = |ed: &Editor| (ed.command_line.clone(), ed.command_caret);
    let typed_line = |text: &str, keys: &[Key]| {
        let mut ed = typed("kiwi\n");
        press(&mut ed, ":");
        type_keys(&mut ed, text);
        for &key in keys {
            ed.on_key(key);
        }
        ed
    };
    let (b, f) = (Key::Alt('b'), Key::Alt('f'));
    let ed = typed_line("echo one two", &[b]);
    assert_eq!(line(&ed), ("echo one two".into(), 9));
    let ed = typed_line("echo one two", &[b, b]);
    assert_eq!(line(&ed).1, 5);
    let ed = typed_line("echo one two", &[Key::Ctrl('a'), f, f]);
    assert_eq!(line(&ed).1, 9);
    let ed = typed_line("echo one two", &[b, Key::Ctrl('k')]);
    assert_eq!(line(&ed), ("echo one ".into(), 9));
    let ed = typed_line("echo one  two", &[b, b]);
    assert_eq!(line(&ed).1, 9, "between two spaces, after the first");
    let ed = typed_line("echo a/bc/de", &[b]);
    assert_eq!(line(&ed).1, 10, "a slash ends a word");

    let mut ed = typed("kiwi\n");
    press(&mut ed, "xy:echo Q");
    ed.on_key(Key::Ctrl('r'));
    press(&mut ed, "\"");
    assert_eq!(
        line(&ed),
        ("echo Qkiwi".into(), 10),
        "C-r \" the yank, no line break"
    );
    ed.on_key(Key::Ctrl('r'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal, "C-r then Esc closes the prompt");
    press(&mut ed, "j");
    assert!(ed.pending_register.is_none(), "and the wait is over");

    // The same keys on a picker's query.
    let mut ed = typed("kiwi\n");
    press(&mut ed, "xy");
    ed.open_buffer_picker();
    type_keys(&mut ed, "ab cd");
    let query = |ed: &Editor| ed.picker().map(|p| (p.query().to_string(), p.caret()));
    ed.on_key(b);
    assert_eq!(query(&ed), Some(("ab cd".into(), 3)));
    ed.on_key(Key::Ctrl('k'));
    assert_eq!(query(&ed), Some(("ab ".into(), 3)));
    ed.on_key(Key::Home);
    ed.on_key(f);
    assert_eq!(query(&ed), Some(("ab ".into(), 3)));
    ed.on_key(Key::Ctrl('r'));
    press(&mut ed, "\"");
    assert_eq!(query(&ed), Some(("ab kiwi".into(), 7)));
    assert_eq!(ed.mode(), Mode::Picker);
}

/// **`A-Enter` opens what a picker stands on and keeps the picker** (helix's
/// `alt!(Enter)`: the entry's action with no `close_fn`), its highlight
/// where it was; `Enter` then opens the next one and closes it.
#[test]
fn alt_enter_opens_the_entry_and_keeps_the_picker() {
    let mut ed = typed("第一篇");
    ed.execute(":new").unwrap();
    ed.current_buffer_mut().insert(0, "第二篇").unwrap();
    ed.execute(":new").unwrap();
    ed.current_buffer_mut().insert(0, "第三篇").unwrap();
    ed.open_buffer_picker();
    ed.on_key(Key::Down);
    let chosen = |ed: &Editor| match ed.picker().and_then(|p| p.chosen()) {
        Some(crate::picker::Item::Buffer(i, _)) => ed.buffers[i].text(),
        _ => panic!("a buffer"),
    };
    let wanted = chosen(&ed);
    let selected = ed.picker().map(|p| p.selected());
    ed.on_key(Key::Alt('\n'));
    assert_eq!(ed.current_buffer().text(), wanted, "the entry is open");
    assert_eq!(ed.mode(), Mode::Picker, "the picker stays");
    assert_eq!(
        ed.picker().map(|p| p.selected()),
        selected,
        "on the same entry"
    );
    ed.on_key(Key::Down);
    let next = chosen(&ed);
    ed.on_key(Key::Enter);
    assert_eq!(ed.mode(), Mode::Normal);
    assert_eq!(ed.current_buffer().text(), next);
}

/// **Outside a picker `A-Enter` is Enter**: Option+Enter in Insert writes a
/// line break, as it did before the picker took the key.
#[test]
fn alt_enter_outside_a_picker_is_enter() {
    let mut ed = typed("ab\n");
    press(&mut ed, "ggA");
    ed.on_key(Key::Alt('\n'));
    press(&mut ed, "cd");
    assert_eq!(ed.current_buffer().text(), "ab\ncd\n");
}

/// **helix's prompt's `C-s` and `A-d`** (`ui/prompt.rs`): the word under
/// the cursor in the text goes in at the caret, and the word after the
/// caret goes, with the separators after it. vim's command line gives
/// neither key a meaning, so under the vim keys they do nothing.
#[test]
fn helix_prompt_takes_the_word_under_the_cursor_and_deletes_a_word_ahead() {
    let line = |ed: &Editor| (ed.command_line.clone(), ed.command_caret);
    // helix's word (`textobject_word`): the run of word characters or of
    // punctuation the cursor is on, nothing on a space.
    for (moves, want) in [
        ("lll", "x"),
        ("lllllll", "x."),
        ("llllll", "xbar"),
        ("llll", "xbar"),
        ("llllllllllll", "x第3章文字"),
        ("llllllllllllllll", "x第3章文字"),
    ] {
        let mut ed = typed("foo bar.baz 第3章文字\n");
        press(&mut ed, "gg");
        press(&mut ed, moves);
        press(&mut ed, "/x");
        ed.on_key(Key::Ctrl('s'));
        assert_eq!(line(&ed).0, want, "{moves}");
    }

    let mut ed = typed("kiwi\n");
    press(&mut ed, ":");
    type_keys(&mut ed, "echo one two");
    ed.on_key(Key::Home);
    ed.on_key(Key::Alt('f'));
    ed.on_key(Key::Alt('d'));
    assert_eq!(line(&ed), ("echo two".into(), 5));
    ed.on_key(Key::Alt('d'));
    assert_eq!(line(&ed), ("echo ".into(), 5));

    // A picker's query: `A-d` there too, and `C-s` is the picker's split.
    let mut ed = typed("kiwi\n");
    ed.open_buffer_picker();
    type_keys(&mut ed, "ab cd");
    ed.on_key(Key::Ctrl('a'));
    ed.on_key(Key::Alt('d'));
    assert_eq!(
        ed.picker().map(|p| (p.query().to_string(), p.caret())),
        Some(("cd".into(), 0))
    );

    let mut ed = typed_vim("alpha beta\n");
    press(&mut ed, "w/x");
    ed.on_key(Key::Ctrl('s'));
    ed.on_key(Key::Alt('d'));
    assert_eq!(line(&ed), ("x".into(), 1), "not under the vim keys");
}
