//! Windows and tabs: splitting, closing and moving between them.

use super::*;

#[test]
fn helix_window_keys_turn_swap_and_open_a_file_in_a_split() {
    // helix's `C-w t`, `C-w H J K L` and `C-w f F`.
    let dir = tmp().join(format!("yumete-cw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("二.md"), "雪\n").unwrap();
    let one = dir.join("一.md");
    std::fs::write(&one, "見 二.md\n那年冬天。\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    let cw = |ed: &mut Editor, key: char| {
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char(key));
    };
    let area = crate::window::Area::new(0, 0, 81, 25);
    let right_of = |ed: &Editor, id| {
        ed.windows()
            .neighbour(id, crate::window::Direction::Right, area)
    };

    cw(&mut ed, 'v');
    let (left, right) = (ed.windows().leaves()[0], ed.windows().leaves()[1]);
    assert_eq!(ed.live_window(), right);
    // `C-w H`: the live window trades places with the one on its left.
    cw(&mut ed, 'H');
    assert_eq!(ed.live_window(), right, "the keys stay with it");
    assert_eq!(right_of(&ed, right), Some(left));
    // `C-w t`: beside becomes below.
    cw(&mut ed, 't');
    assert_eq!(right_of(&ed, right), None);
    assert_eq!(ed.windows().len(), 2);

    // `C-w f`: what `gf` opens, in a new window below.
    cw(&mut ed, 'o');
    press(&mut ed, "f二");
    cw(&mut ed, 'f');
    assert_eq!(ed.windows().len(), 2, "{}", ed.status());
    assert_eq!(ed.current_buffer().display_name(), "二.md");
    // Nothing to open: no window is left behind.
    cw(&mut ed, 'o');
    press(&mut ed, "gg");
    cw(&mut ed, 'f');
    assert_eq!(ed.windows().len(), 1, "{}", ed.status());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_key_moves_between_the_two_panes() {
    let dir = tmp().join(format!("yumete-panes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ch01.md"), "那年冬天\n").unwrap();

    let mut ed = Editor::new();
    ed.open_sidebar_at(&dir);
    assert!(ed.sidebar_focused());

    // `C-w` walks the regions — with one panel and one work area that is two
    // of them, so it goes back and forth (#293).
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(!ed.sidebar_focused(), "the keys are with the text");
    // …and the text really has them.
    ed.on_key(Key::Char('i'));
    assert_eq!(ed.mode(), Mode::Insert);
    ed.on_key(Key::Esc);

    ed.on_key(Key::Ctrl('w'));

    ed.on_key(Key::Char('w'));
    assert!(ed.sidebar_focused(), "and back again");
    // **Esc is not one of the panel's doors** — it is reserved for leaving
    // Insert in a panel that has a field.
    ed.on_key(Key::Esc);
    assert!(ed.sidebar_focused(), "Esc did nothing");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(!ed.sidebar_focused());

    // With no sidebar open it does nothing at all.
    ed.close_panel(crate::sidebar::Side::Left);
    assert!(ed.panel(crate::sidebar::Side::Left).is_none());
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(!ed.sidebar_focused());

    std::fs::remove_dir_all(&dir).ok();
}

/// **`:q` in the last window leaves**, whatever tabs are open (helix's and
/// vim's, measured): it refuses while a tab is unsaved and shows it; `:q!`
/// leaves regardless. Closing a file is `:bc`.
#[test]
fn quit_in_the_last_window_leaves_and_a_file_closes_with_bc() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "甲");
    ed.on_key(Key::Esc);
    ed.execute(":new").unwrap();
    // Two tabs, one window: `:q` is leaving, and the other tab is unsaved.
    assert!(matches!(ed.execute(":q"), Err(EditorError::UnsavedChanges)));
    assert_eq!(ed.current_buffer().text(), "甲", "it shows the unsaved one");
    // `:bc` on a clean tab puts it away and stays.
    ed.execute(":new").unwrap();
    assert_eq!(ed.execute(":bc").unwrap(), CommandOutcome::Continue);
    assert_eq!(ed.execute(":q!").unwrap(), CommandOutcome::Quit);
}

/// **`空格 Q`：只留一個工作區，別的全收**。
///
/// Warning: **`空格 Q` 收的是邊欄加上另一個工作區**，不只是兩個邊欄。「區域」這個名
/// 詞一立，「收拾乾淨」就只有一個意思。
#[test]
fn space_shift_q_keeps_one_work_area_and_closes_the_rest() {
    use crate::sidebar::Side;
    let mut ed = typed("那年冬天");
    // Warning: **兩邊各開一個，`any` 不算數**：檔案樹與大綱若**同在左邊**，後一個
    // 把前一個頂掉，前置條件若寫 `any`——只收左邊照樣綠。出廠 `sides` 前四格全是
    // 左，右邊那一個是字典。
    ed.execute(":sidebar-outline").unwrap(); // 大綱：左
    press(&mut ed, " N"); // 字典：右
    for side in Side::BOTH {
        // Warning: 別寫 `panel(side).is_some() || info_in_this_sidebar(side)
        // .is_some()`——後半句蘊含前半句（那一支先問 `panel(side)`），或起來等於
        // 没寫。
        assert!(ed.panel(side).is_some(), "{side:?} 先得有東西可收");
    }

    // 再開一個工作區——`空格 Q` 連它一起收。
    press(&mut ed, " ws");
    assert!(ed.other_pane().is_some(), "第二工作區先得有");

    press(&mut ed, " wo");
    for side in Side::BOTH {
        assert!(ed.panel(side).is_none(), "{side:?} 收了");
    }
    assert!(ed.other_pane().is_none(), "另一個工作區也收了");
    assert!(ed.panel_focus().is_none(), "鍵回到正文");
}

/// **`空格 w` 的 h/j/k/l 是走，不是開**。
///
/// `空格 w` 加 h/j/k/l 在看得見的窗口裏導航，不開新的窗口。四個方向鍵不和
/// `E`/`I`/`s` 共用那一支「没有就開一個」。
#[test]
fn the_direction_keys_walk_between_regions_and_never_open_one() {
    use crate::sidebar::Side;
    let mut ed = typed("那年冬天。\n");
    // 一個編輯區、兩欄都没開——四個方向一個都走不動，而且什麼都不許開。
    assert!(ed.panel(Side::Left).is_none() && ed.panel(Side::Right).is_none());
    assert!(ed.other_pane().is_none());
    for key in [' ', 'w', 'j'] {
        ed.on_key(Key::Char(key));
    }
    assert!(ed.other_pane().is_none(), "j 切出了一個新的編輯區");
    press(&mut ed, " wh");
    assert!(ed.panel(Side::Left).is_none(), "h 把左欄開出來了");
    press(&mut ed, " wl");
    assert!(ed.panel(Side::Right).is_none(), "l 把右欄開出來了");
    assert_eq!(ed.status(), "", "走到頭不說話——同 j 走到最後一行");

    // 開出來之後，同樣那幾個鍵就走得動了。四個方向是**按位置的**（窗口是樹）：從
    // 左欄往右一步回到窗口，往上往下没有東西就不動。
    press(&mut ed, " wE");
    assert_eq!(ed.panel_focus(), Some(Side::Left));
    press(&mut ed, " wk");
    assert_eq!(
        ed.panel_focus(),
        Some(Side::Left),
        "邊欄上面没有東西，k 不動"
    );
    press(&mut ed, " wl");
    assert_eq!(ed.panel_focus(), None, "l 回到窗口");

    // `s` 和 `E`/`I` 照舊是「没有就開一個」——那是它們的本分。
    press(&mut ed, " ws");
    assert!(ed.other_pane().is_some(), "s 切得出第二個編輯區");
}

/// **`C-w e`/`C-w i`：開關左右欄，鍵不過去**。
///
/// `空格 w e`／`空格 w i` 開關左右邊欄，**不**把焦點移過去。大寫那一對是開了就走
/// 進去，而且只開不關——關是小寫那一對的事。
#[test]
fn the_region_group_toggles_a_bar_without_going_into_it() {
    use crate::sidebar::Side;
    let mut ed = typed("那年冬天。\n");
    ed.execute(":sidebar-explorer").unwrap();
    ed.execute(":sidebar-info").unwrap();
    assert!(ed.panel(Side::Left).is_some() && ed.panel(Side::Right).is_some());
    while ed.panel_focus().is_some() {
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char('w'));
    }

    // 隔空關掉右邊那一格，鍵一直在正文裏。
    press(&mut ed, " wi");
    assert!(ed.panel(Side::Right).is_none(), "右欄關了");
    assert!(ed.panel(Side::Left).is_some(), "左欄没動");
    assert!(!ed.sidebar_focused(), "鍵一直在正文裏");

    // 再按一次就開回來——它是開關，不是「關」。
    press(&mut ed, " wi");
    assert!(ed.panel(Side::Right).is_some(), "又開回來了");
    assert!(!ed.sidebar_focused(), "開了鍵也不過去");

    // 左邊同一套。
    press(&mut ed, " we");
    assert!(ed.panel(Side::Left).is_none(), "左欄關了");

    // **大寫是開了就走進去**，而且不關——已經開着的按它只是走進去。
    press(&mut ed, " wE");
    assert_eq!(ed.panel_focus(), Some(Side::Left), "開出來並且走進去");
    press(&mut ed, " wE");
    assert!(ed.panel(Side::Left).is_some(), "Warning: 大寫只開不關");
    assert_eq!(ed.panel_focus(), Some(Side::Left));

    // `C-w q` 關掉手上這一區，`C-w` 那一組兩扇門走的是同一條路。
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('q'));
    assert!(ed.panel(Side::Left).is_none(), "C-w q 關掉了");
}

/// **`:q!` in a split closes the region, not the file**: with one file open
/// and the window split, it does not quit the editor and throw the changes
/// away.
#[test]
fn quitting_a_split_closes_only_that_region() {
    let mut ed = typed("one\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Ctrl('w'));
    press(&mut ed, "s");
    assert!(ed.other_pane().is_some(), "the window is split");
    press(&mut ed, "oprecious");
    ed.on_key(Key::Esc);
    let out = ed.execute(":q!").expect(":q! answers");
    assert_eq!(out, CommandOutcome::Continue, "the editor stays open");
    assert!(ed.other_pane().is_none(), "the region closed");
    assert!(
        ed.current_buffer().rope().to_string().contains("precious"),
        "the change stays"
    );
    assert_eq!(
        ed.execute(":q!").expect("again"),
        CommandOutcome::Quit,
        "the last region quits"
    );
}

/// Windows: `C-w v` opens one beside, `C-w s` one below, as many as there is
/// room for; `h j k l` walk by where they lie; `C-w q` closes the one the
/// keys are in; `:vsplit file` opens the file there.
#[test]
fn windows_open_beside_and_below_and_close_one_at_a_time() {
    use crate::sidebar::Side;
    let dir = tmp().join(format!("yumete-windows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "# 甲\n\n一\n").unwrap();
    std::fs::write(dir.join("b.md"), "# 乙\n\n二\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("a.md")).unwrap();
    let one = ed.live_window();

    // Beside: the new window takes the keys, shows the same buffer.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    let two = ed.live_window();
    assert_ne!(two, one);
    assert_eq!(ed.windows().leaves(), [one, two]);
    assert_eq!(ed.live_pane(), 1);
    assert!(ed
        .current_buffer()
        .path()
        .is_some_and(|p| p.ends_with("a.md")));
    let (placed, _) = ed.windows().place(crate::window::Area::new(0, 0, 81, 20));
    assert_eq!(placed[0].area.x, 0, "{placed:?}");
    assert_eq!(placed[1].area.x, 41, "beside: the second half on the right");

    // Below, from the second: three windows; `h` walks back to the first.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    let three = ed.live_window();
    assert_eq!(ed.windows().len(), 3);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('h'));
    assert_eq!(ed.live_window(), one, "{}", ed.status());
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('l'));
    assert!([two, three].contains(&ed.live_window()));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.live_window(), two);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.live_window(), three);

    // `:vsplit b.md`: a fourth window with the other file; the others keep a.md.
    ed.execute(&format!(":vsplit {}", dir.join("b.md").display()))
        .unwrap();
    assert_eq!(ed.windows().len(), 4);
    assert!(ed
        .current_buffer()
        .path()
        .is_some_and(|p| p.ends_with("b.md")));
    assert!(ed
        .pane_of(one)
        .is_some_and(|p| ed.buffer_with(p.buffer).is_some()));

    // `C-w q` closes this one only; the keys land in a neighbour.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('q'));
    assert_eq!(ed.windows().len(), 3);
    assert!(ed
        .current_buffer()
        .path()
        .is_some_and(|p| p.ends_with("a.md")));
    assert_eq!(ed.buffer_count(), 2, "the buffer stays open");

    // `C-w w` walks every region, sidebars included; `C-w o` keeps this one.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('E'));
    assert_eq!(ed.panel_focus(), Some(Side::Left));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(
        ed.panel_focus(),
        None,
        "after the left sidebar comes the first window"
    );
    assert_eq!(ed.live_window(), one);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('o'));
    assert_eq!(ed.windows().leaves(), [one]);
    assert!(ed.panel(Side::Left).is_none());
    // In the last window `C-w q` is `:q`, as in helix and vim: it leaves,
    // with two files open and saved.
    ed.on_key(Key::Ctrl('w'));
    assert_eq!(
        ed.on_key(Key::Char('q')),
        KeyOutcome::Quit,
        "{}",
        ed.status()
    );
    assert_eq!(ed.buffer_count(), 2, "no tab was closed");
    std::fs::remove_dir_all(&dir).ok();
}

/// Closing a window hands the keys to the window they were in last, as VS
/// Code and tmux do, not to the first window on screen; with no such window
/// left, to the one that takes the room, as vim does.
#[test]
fn closing_a_window_goes_back_to_the_one_used_last() {
    let mut ed = Editor::new();
    let top = ed.live_window();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    let middle = ed.live_window();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    let bottom = ed.live_window();
    assert_eq!(ed.windows().leaves(), [top, middle, bottom]);

    // From the bottom into the middle, close: back to the bottom.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.live_window(), middle);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('q'));
    assert_eq!(ed.live_window(), bottom, "not the first window on screen");

    // Three again; from the top into the middle, close: back to the top.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.live_window(), top);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    let fresh = ed.live_window();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('k'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.live_window(), top);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.live_window(), fresh);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('q'));
    assert_eq!(ed.live_window(), top);

    // Every window used before is gone: the one that takes the room.
    let mut ed = Editor::new();
    ed.execute(":hsplit").unwrap();
    ed.execute(":hsplit").unwrap();
    let [one, two, three] = ed.windows().leaves()[..] else {
        panic!()
    };
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('o'));
    assert_eq!(ed.windows().leaves(), [three]);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    let [_, middle, below] = ed.windows().leaves()[..] else {
        panic!()
    };
    assert!(![one, two].contains(&middle));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.live_window(), middle);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('q'));
    assert_eq!(ed.live_window(), below);
}

/// `C-w n`: helix's group, `s` a blank window below and `v` one beside; the
/// vim preset opens it at once, below; `:hnew`/`:vnew` are the commands. The
/// window split from keeps its buffer, even the empty one yumete starts
/// with.
#[test]
fn a_blank_window_opens_below_or_beside_on_a_buffer_of_its_own() {
    let mut ed = Editor::new();
    let one = ed.live_window();
    let first = ed.current_buffer().id();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.windows().len(), 1, "helix: `n` waits for where");
    ed.on_key(Key::Char('v'));
    let two = ed.live_window();
    assert_eq!(ed.windows().leaves(), [one, two]);
    assert_ne!(ed.current_buffer().id(), first, "a buffer of its own");
    assert!(ed.current_buffer().path().is_none() && ed.current_buffer().char_count() == 0);
    assert_eq!(ed.buffer_count(), 2, "the pristine buffer was not replaced");
    assert_eq!(ed.pane_of(one).map(|p| p.buffer), Some(first));
    let (placed, _) = ed.windows().place(crate::window::Area::new(0, 0, 81, 20));
    assert_eq!(placed[1].area.x, 41, "v: beside");

    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('n'));
    ed.on_key(Key::Ctrl('s'));
    assert_eq!(ed.windows().len(), 3, "C-s as well as s");
    assert_eq!(ed.buffer_count(), 3);

    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('n'));
    ed.on_key(Key::Char('x'));
    assert_eq!(ed.windows().len(), 3, "any other key opens nothing");

    ed.execute(":vnew").unwrap();
    ed.execute(":hnew").unwrap();
    assert_eq!(ed.windows().len(), 5);
    assert_eq!(ed.buffer_count(), 5);

    let mut vim = Editor::new();
    vim.set_key_preset(yumete_cjk::KeyPreset::Vim);
    vim.on_key(Key::Ctrl('w'));
    vim.on_key(Key::Ctrl('n'));
    assert_eq!(vim.windows().len(), 2, "vim: C-w C-n opens it at once");
    let (placed, _) = vim.windows().place(crate::window::Area::new(0, 0, 80, 21));
    assert_eq!(
        placed[1].area.y, 10,
        "below, the upper window's status line the boundary"
    );
}

/// **As many windows as fit, and no more**: on a small screen a split that
/// would leave a window under two rows is refused and said, and the keys
/// stay in a window that is drawn.
#[test]
fn a_split_with_no_room_is_refused() {
    let mut ed = typed("那年冬天。\n");
    ed.note_text_area(crate::window::Area::new(0, 0, 40, 7));
    for _ in 0..4 {
        ed.on_key(Key::Ctrl('w'));
        press(&mut ed, "s");
    }
    assert_eq!(ed.status(), say!("pane.no-room"));
    let (placed, _) = ed.windows().place(crate::window::Area::new(0, 0, 40, 7));
    assert!(placed.iter().all(|p| p.area.height >= 2), "{placed:?}");
    assert!(placed.iter().any(|p| p.id == ed.live_window()));
}

/// **vim's `C-w` keys** (each measured in nvim on three windows stacked):
/// `W` `t` `b` `p` and a count go to a window, `x` leaves the keys where
/// they were on the screen, `r` `R` keep them with their window, `K` takes
/// the top, `c` never closes the last window, and `q` there is `:q`, as in
/// helix.
#[test]
fn vims_window_keys_go_rearrange_and_close() {
    let mut ed = typed("one\n");
    ed.execute(":keymap vim").unwrap();
    let w = |ed: &mut Editor, keys: &str| {
        for k in keys.chars() {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char(k));
        }
    };
    w(&mut ed, "ss");
    let all = ed.windows().leaves();
    assert_eq!(all.len(), 3);
    let at = |ed: &Editor| ed.windows().index_of(ed.live_window()).unwrap();
    w(&mut ed, "t");
    assert_eq!(at(&ed), 0);
    w(&mut ed, "W");
    assert_eq!(at(&ed), 2, "W from the first wraps to the last");
    w(&mut ed, "p");
    assert_eq!(at(&ed), 0, "p: the one before");
    w(&mut ed, "b");
    assert_eq!(at(&ed), 2);
    press(&mut ed, "2");
    w(&mut ed, "w");
    assert_eq!(at(&ed), 1, "a count names the window");
    // `x` from the first: the keys stay at the top, in the other window.
    w(&mut ed, "t");
    let first = ed.live_window();
    w(&mut ed, "x");
    assert_eq!(ed.windows().leaves(), [all[1], all[0], all[2]]);
    assert_eq!((at(&ed), ed.live_window()), (0, all[1]));
    // `r`: the last comes round to the first, the keys with their window.
    let live = ed.live_window();
    w(&mut ed, "r");
    assert_eq!(ed.windows().leaves(), [all[2], all[1], all[0]]);
    assert_eq!(ed.live_window(), live);
    w(&mut ed, "R");
    assert_eq!(ed.windows().leaves(), [all[1], all[0], all[2]]);
    // `K` from the middle: the top.
    w(&mut ed, "j");
    let middle = ed.live_window();
    assert_eq!(middle, first);
    w(&mut ed, "K");
    assert_eq!(ed.windows().leaves()[0], middle);
    // `c` closes, but not the last; `q` there quits.
    w(&mut ed, "cc");
    assert_eq!(ed.windows().len(), 1);
    w(&mut ed, "c");
    assert_eq!(ed.windows().len(), 1);
    assert_eq!(ed.status(), say!("region.only-one-left"));
    // The text is unsaved, so `:q` refuses, and so does `C-w q`.
    let refused = ed.execute(":q").unwrap_err().to_string();
    w(&mut ed, "q");
    assert_eq!(ed.status(), refused, "C-w q in the last window is :q");
}

/// **A new window opens below or to the right under every keymap**, and
/// the keys go to it: splitting is not a habit of the hands, so it is one
/// behaviour.
#[test]
fn a_new_window_opens_below_or_to_the_right_under_every_keymap() {
    for (vim, want) in [(false, 1), (true, 1)] {
        for key in ['s', 'v'] {
            let mut ed = typed("one\n");
            if vim {
                ed.execute(":keymap vim").unwrap();
            }
            let old = ed.live_window();
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char(key));
            let leaves = ed.windows().leaves();
            assert_eq!(leaves.len(), 2);
            assert_ne!(ed.live_window(), old);
            assert_eq!(
                ed.windows().index_of(ed.live_window()),
                Some(want),
                "vim {vim}, C-w {key}"
            );
        }
    }
}

/// **Closing a tab leaves the windows**: another window that showed it goes
/// back to the file it showed before, as helix's views do, and the tab bar
/// marks the tab another window shows.
#[test]
fn closing_a_tab_sends_other_windows_back_and_tabs_say_where_they_are() {
    let dir = tmp().join(format!("yumete-tabs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["a.md", "b.md", "c.md"] {
        std::fs::write(dir.join(name), format!("{name}\n")).unwrap();
    }
    let mut ed = Editor::new();
    for name in ["a.md", "b.md", "c.md"] {
        ed.execute(&format!(":open {}", dir.join(name).display()))
            .unwrap();
    }
    ed.execute(":vsplit").unwrap();
    assert_eq!(
        ed.tabs_shown_elsewhere(),
        [false, false, true],
        "c is in both"
    );
    ed.execute(":buffer-close").unwrap();
    let other = ed.other_pane().expect("the other window stays");
    let shown = ed
        .buffers
        .iter()
        .position(|b| b.id() == other.buffer)
        .unwrap();
    assert_eq!(
        ed.buffers[shown].display_name(),
        "b.md",
        "it went back to b"
    );
    let elsewhere = ed.tabs_shown_elsewhere();
    assert_eq!(elsewhere.iter().filter(|&&v| v).count(), 1);
    assert!(elsewhere[shown]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A sidebar is a window with no file** (vim's answers): `:x` and `ZZ`
/// close it writing nothing, `:wq` refuses; `:close` never closes the last
/// window; `:only` keeps this one.
#[test]
fn a_sidebar_has_no_file_and_close_and_only_are_vims() {
    use crate::sidebar::Side;
    let dir = tmp().join(format!("yumete-sidebar-quit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "a\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("a.md")).unwrap();
    press(&mut ed, "ix");
    ed.on_key(Key::Esc);
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    assert_eq!(ed.panel_focus(), Some(Side::Left));
    assert_eq!(ed.execute(":wq").unwrap(), CommandOutcome::Continue);
    assert_eq!(ed.status(), say!("region.nothing-to-write"));
    assert!(ed.panel(Side::Left).is_some(), ":wq refused");
    assert_eq!(ed.execute(":x").unwrap(), CommandOutcome::Continue);
    assert!(ed.panel(Side::Left).is_none(), ":x closed the sidebar");
    assert_eq!(
        std::fs::read_to_string(dir.join("a.md")).unwrap(),
        "a\n",
        "nothing written"
    );
    assert_eq!(ed.execute(":close").unwrap(), CommandOutcome::Continue);
    assert_eq!(
        ed.status(),
        say!("region.only-one-left"),
        ":close keeps the last window"
    );
    ed.execute(":vsplit").unwrap();
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    ed.execute(":only").unwrap();
    assert!(ed.other_pane().is_none() && ed.panel(Side::Left).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A group is one node however it is opened** (the key tree): a key under
/// `Space w` is `C-w`'s too, and `Space w` still lists `C-w`'s own keys
/// beside it.
#[test]
fn space_w_and_ctrl_w_are_one_group() {
    let mut ed = typed("one\n");
    ed.set_key_aliases(lines_of(&[("<space>wz", "select_all")]));
    press(&mut ed, " w");
    let (_, rows) = ed.pending_menu().expect("the window menu");
    let keys: Vec<&str> = rows.iter().map(|(k, _)| k.as_ref()).collect();
    assert!(
        keys.contains(&"z") && keys.contains(&"v") && keys.contains(&"q"),
        "{keys:?}"
    );
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    press(&mut ed, "z");
    assert_eq!(ed.selection(), (0, 4), "C-w z is the same key");
}

/// **`:bc` on a preview closes the preview**, not the file it followed:
/// with one file open the keys go back to it, never into a preview
/// following nothing. **A preview is a window**: `:q` and `␣wq` beside one
/// close only the window they are in, and leave only from the last window.
/// **`:bc` goes back to what this window showed before**, not to the tab
/// beside it in the list, which may be the preview open in the next window.
#[test]
fn bc_goes_back_to_this_windows_last_tab() {
    let (mut ed, dir) = a_typst_book("bc-back");
    let main = dir.join("main.typ");
    let text = ed.live_window();
    ed.open_page_window(main.clone()).unwrap();
    assert_eq!(ed.live_window(), text);
    ed.execute(":keymap-actions").unwrap();
    assert_ne!(ed.current_buffer().path(), Some(main.as_path()));
    ed.execute(":bc").unwrap();
    assert_eq!(ed.live_window(), text);
    assert!(
        !ed.current_buffer().is_preview(),
        "not the preview of the next window"
    );
    assert_eq!(
        ed.current_buffer().path(),
        Some(main.as_path()),
        "the tab this window showed before"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn switching_the_layout_moves_no_window() {
    let (mut ed, dir) = a_markdown_note("sides");
    let main = dir.join("notes.md");
    let text = ed.live_window();
    let page = ed
        .open_page_window_of(main.clone(), crate::buffer::PreviewKind::Markdown, false)
        .expect("room");
    assert_eq!(
        window_columns(&ed),
        [(text, 0), (page, 41)],
        "the preview on the right"
    );
    ed.execute(":vertical").unwrap();
    assert_eq!(ed.layout(), crate::zong::Layout::Vertical);
    assert_eq!(ed.live_window(), text);
    assert_eq!(
        window_columns(&ed),
        [(text, 0), (page, 41)],
        "`:vertical` moves neither"
    );
    ed.execute(":vertical off").unwrap();
    assert_eq!(
        window_columns(&ed),
        [(text, 0), (page, 41)],
        "nor `:vertical off`"
    );
    // Opened from a 縱書 page, the preview goes below.
    ed.execute(":vertical").unwrap();
    ed.execute(":preview-window").unwrap();
    assert_eq!(ed.windows().len(), 1);
    let page = ed
        .open_page_window_of(main.clone(), crate::buffer::PreviewKind::Markdown, false)
        .expect("room");
    assert_eq!(
        window_columns(&ed),
        [(text, 0), (page, 0)],
        "a preview opens below a 縱書 page"
    );
    let (placed, _) = ed.windows().place(crate::window::Area::new(0, 0, 81, 20));
    assert!(placed[1].area.y > placed[0].area.y, "below, not above");
    // The keys go to the window that is there.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('j'));
    assert_eq!(
        ed.live_window(),
        page,
        "`C-w j` goes down, into the preview"
    );
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.live_window(), text, "`C-w k` comes back");
    ed.execute(":vertical off").unwrap();
    assert_eq!(
        window_columns(&ed),
        [(text, 0), (page, 0)],
        "and stays below"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **vim's `C-w v` opens on the right, as everyone's does**: splitting is
/// not a habit of the hands, so it is one behaviour; `vsplit_left` and
/// `hsplit_above` are actions of their own for whoever binds them.
#[test]
fn vim_window_keys_split_to_the_right_as_everyone_s_do() {
    let mut ed = typed_vim("那年冬天。\n");
    let one = ed.live_window();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    let two = ed.live_window();
    assert_eq!(
        window_columns(&ed),
        [(one, 0), (two, 41)],
        "vim's C-w v: on the right"
    );
    for (name, label) in [
        ("vsplit_left", "hint.region.split-left"),
        ("hsplit_above", "hint.region.split-above"),
    ] {
        assert_eq!(
            yumete_cjk::actions::action(name).map(|a| a.help),
            Some(label),
            "{name} is an action of its own"
        );
    }
}

/// **`␣wn` opens a window on the side its letter names**: `h` `j` `k` `l`
/// blank, `H` `J` `K` `L` with the buffer picker open in it.
#[test]
fn space_w_n_opens_a_window_on_a_side() {
    let mut ed = typed("那年冬天。\n");
    let one = ed.live_window();
    press(&mut ed, " wnh");
    let two = ed.live_window();
    assert_eq!(
        window_columns(&ed),
        [(two, 0), (one, 41)],
        "the new window on the left"
    );
    assert_eq!(ed.mode(), Mode::Normal);
    press(&mut ed, " wnL");
    assert_eq!(ed.windows().len(), 3);
    assert_eq!(ed.mode(), Mode::Picker, "the buffer picker is open in it");
}

/// **A side-by-side split opens on the right on any page**, as helix opens
/// it, and the windows stay put when the page turns.
#[test]
fn a_split_opens_on_the_right_on_any_page() {
    let mut ed = typed("那年冬天。\n");
    ed.execute(":vertical").unwrap();
    let one = ed.live_window();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    let two = ed.live_window();
    assert_ne!(one, two);
    assert_eq!(
        window_columns(&ed),
        [(one, 0), (two, 41)],
        "縱書 too: the new window on the right"
    );
    ed.execute(":vertical off").unwrap();
    assert_eq!(
        window_columns(&ed),
        [(one, 0), (two, 41)],
        "`:vertical off` moves neither"
    );
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('h'));
    assert_eq!(
        ed.live_window(),
        one,
        "`C-w h` goes to the window on the left"
    );
}

/// **`C-w w` with a count goes to that window under either keymap**: one
/// action, one meaning.
#[test]
fn a_count_on_ctrl_w_w_goes_to_that_window_under_helix_keys_too() {
    let mut ed = typed("one\n");
    ed.execute(":keymap helix").unwrap();
    ed.execute(":vsplit").unwrap();
    ed.execute(":vsplit").unwrap();
    assert_eq!(ed.windows().len(), 3);
    let order = ed.windows().leaves();
    ed.focus_window(order[2]);
    press(&mut ed, "1");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(
        ed.live_window(),
        order[0],
        "the first window, as vim's `1 C-w w`"
    );
}

/// The widths, or the heights, of the windows on a screen of `area`.
fn window_sizes(ed: &Editor, area: crate::window::Area, wide: bool) -> Vec<u16> {
    let (placed, _) = ed.windows().place(area);
    placed
        .iter()
        .map(|p| if wide { p.area.width } else { p.area.height })
        .collect()
}

/// **vim reads a count typed after `C-w` as it reads one before it**
/// (measured in nvim: `C-w 5 +` is `5 C-w +`, `2 C-w 3 +` is six rows,
/// `C-w 1 0 _` is ten rows, `C-w 3 w` goes to the third window, `Del` takes
/// a digit back and `C-w 0` is no command). None of helix's window commands
/// takes a count: a digit there closes the group.
#[test]
fn vim_reads_a_count_typed_after_c_w() {
    let area = crate::window::Area::new(0, 0, 120, 40);
    let three = |vim: bool| {
        let mut ed = typed("渡口的燈還亮着。\n");
        if vim {
            ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        }
        ed.note_text_area(area);
        for key in ['s', 's', 'k', 'k', '='] {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char(key));
        }
        ed
    };
    let keys = |ed: &mut Editor, before: &str, after: &[Key]| {
        press(ed, before);
        ed.on_key(Key::Ctrl('w'));
        for &key in after {
            ed.on_key(key);
        }
    };
    let digits = |keys: &str| keys.chars().map(Key::Char).collect::<Vec<_>>();
    let high = |ed: &Editor| window_sizes(ed, area, false);
    let start = high(&three(true));
    assert_eq!(start.len(), 3);
    let taller = |by: u16| vec![start[0] + by, start[1] - by, start[2]];

    let mut ed = three(true);
    keys(&mut ed, "", &digits("5+"));
    assert_eq!(high(&ed), taller(5), "C-w 5 +");
    assert!(ed.pending == Pending::None, "the group closed on its key");
    let mut before = three(true);
    keys(&mut before, "5", &digits("+"));
    assert_eq!(high(&before), high(&ed), "5 C-w + is the same");

    let mut ed = three(true);
    keys(&mut ed, "2", &digits("3+"));
    assert_eq!(high(&ed), taller(6), "2 C-w 3 +: the two multiply");

    // `0` is a digit after another, and no command alone.
    let mut ed = three(true);
    keys(&mut ed, "", &digits("10_"));
    assert_eq!(high(&ed)[0], 11, "C-w 1 0 _: ten rows and the status line");
    let mut ed = three(true);
    keys(&mut ed, "", &digits("0"));
    assert!(ed.pending == Pending::None, "C-w 0 is no command");
    assert_eq!(high(&ed), start);

    // `Del` takes a digit back: 15, then 1.
    let mut ed = three(true);
    keys(
        &mut ed,
        "",
        &[Key::Char('1'), Key::Char('5'), Key::Delete, Key::Char('+')],
    );
    assert_eq!(high(&ed), taller(1), "C-w 1 5 Del +");

    // A window named after `C-w`, as before it; `Esc` drops the count.
    let mut ed = three(true);
    let order = ed.windows().leaves();
    assert_eq!(ed.live_window(), order[0]);
    keys(&mut ed, "", &digits("3w"));
    assert_eq!(ed.live_window(), order[2], "C-w 3 w");
    keys(&mut ed, "", &[Key::Char('2'), Key::Esc]);
    assert!(ed.pending == Pending::None);
    keys(&mut ed, "", &digits("w"));
    assert_eq!(
        ed.live_window(),
        order[0],
        "the next one, round to the first"
    );

    // Under helix's keys `5` closes the group, and no window is sized.
    let mut ed = three(false);
    let start = high(&ed);
    keys(&mut ed, "", &digits("5"));
    assert!(
        ed.pending == Pending::None,
        "the digit closed helix's group"
    );
    ed.on_key(Key::Esc);
    assert_eq!(high(&ed), start);
}

/// **The sizes of windows, on vim's keys under both keymaps**: `C-w +` `-`
/// `>` `<` with a count, `C-w =`, and `C-w _` `|` with a count or without
/// (each as nvim did it on three windows, the next one paying). helix
/// binds none of the seven, so they are an item of the flavour there.
#[test]
fn the_window_size_keys_take_counts_under_both_keymaps() {
    let area = crate::window::Area::new(0, 0, 120, 40);
    for vim in [false, true] {
        let mut ed = typed("那年冬天。\n");
        if vim {
            ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        }
        ed.note_text_area(area);
        let cw = |ed: &mut Editor, count: &str, key: char| {
            press(ed, count);
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char(key));
        };
        cw(&mut ed, "", 'v');
        cw(&mut ed, "", 'v');
        cw(&mut ed, "", 'h');
        let wide = |ed: &Editor| window_sizes(ed, area, true);
        assert_eq!(wide(&ed), [39, 39, 40], "vim {vim}");
        cw(&mut ed, "5", '>');
        assert_eq!(wide(&ed), [39, 44, 35], "vim {vim}: the next one pays");
        cw(&mut ed, "", '<');
        assert_eq!(wide(&ed), [39, 43, 36], "vim {vim}");
        cw(&mut ed, "20", '|');
        assert_eq!(wide(&ed), [39, 20, 59], "vim {vim}");
        cw(&mut ed, "", '|');
        assert_eq!(
            wide(&ed),
            [8, 102, 8],
            "vim {vim}: the others at their floors"
        );
        cw(&mut ed, "", '=');
        assert_eq!(wide(&ed), [39, 39, 40], "vim {vim}");
        // The heights, in a column of the middle window and one below it.
        cw(&mut ed, "", 's');
        let high = |ed: &Editor| window_sizes(ed, area, false);
        assert_eq!(high(&ed), [40, 20, 20, 40], "vim {vim}");
        cw(&mut ed, "", 'k');
        cw(&mut ed, "3", '+');
        assert_eq!(high(&ed), [40, 23, 17, 40], "vim {vim}");
        cw(&mut ed, "8", '-');
        assert_eq!(high(&ed), [40, 15, 25, 40], "vim {vim}");
        cw(&mut ed, "9", '_');
        assert_eq!(
            high(&ed),
            [40, 10, 30, 40],
            "vim {vim}: nine rows over the status line"
        );
        cw(&mut ed, "", '_');
        assert_eq!(high(&ed), [40, 37, 3, 40], "vim {vim}");
        // A width from inside the column is the column's.
        cw(&mut ed, "4", '>');
        assert_eq!(wide(&ed), [39, 43, 43, 36], "vim {vim}");
        cw(&mut ed, "", '=');
        assert_eq!(wide(&ed), [39, 39, 39, 40], "vim {vim}");
        assert_eq!(high(&ed), [40, 20, 20, 40], "vim {vim}");
        // `Space w` is the same group.
        if !vim {
            press(&mut ed, " w>");
            assert_eq!(wide(&ed), [39, 40, 40, 39]);
        }
    }
    // With the item off helix's group has none of the keys; vim's has its
    // own seven still, and loses only the zoom.
    let mut ed = typed("那年冬天。\n");
    ed.note_text_area(area);
    ed.set_flavor(yumete_cjk::Flavor {
        level: yumete_cjk::FlavorLevel::Basic,
        items: [(yumete_cjk::FlavorItem::WindowSizes, false)].into(),
    });
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    for key in ['>', 'm'] {
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char(key));
    }
    assert_eq!(window_sizes(&ed, area, true), [59, 60]);
    assert!(!ed.zoomed());
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    for key in ['>', 'm'] {
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char(key));
    }
    assert_eq!(window_sizes(&ed, area, true), [58, 61]);
    assert!(!ed.zoomed());
}

/// `:window-width` and `:window-height` set a size, change it, or say it;
/// `:resize` is vim's name for the height; `:window-equal` shares the rows
/// out again.
#[test]
fn the_window_size_commands_set_change_and_say() {
    let area = crate::window::Area::new(0, 0, 120, 40);
    let mut ed = typed("那年冬天。\n");
    ed.note_text_area(area);
    ed.execute(":vsplit").unwrap();
    ed.execute(":hsplit").unwrap();
    // 1 | (2 / 3), the keys in 3.
    ed.execute(":window-width 30").unwrap();
    assert_eq!(window_sizes(&ed, area, true), [89, 30, 30]);
    ed.execute(":window-width +5").unwrap();
    assert_eq!(window_sizes(&ed, area, true), [84, 35, 35]);
    ed.execute(":window-width -15").unwrap();
    assert_eq!(window_sizes(&ed, area, true), [99, 20, 20]);
    ed.execute(":window-width").unwrap();
    assert_eq!(ed.status(), say!("pane.width", 20));
    // Twelve rows over the status line, as vim's `:resize 12` gives.
    ed.execute(":window-height 12").unwrap();
    assert_eq!(window_sizes(&ed, area, false), [40, 27, 13]);
    ed.execute(":window-height").unwrap();
    assert_eq!(ed.status(), say!("pane.height", 12));
    ed.execute(":resize +3").unwrap();
    assert_eq!(window_sizes(&ed, area, false), [40, 24, 16]);
    ed.execute(":res").unwrap();
    assert_eq!(ed.status(), say!("pane.height", 15));
    // Where no status line is drawn the rows asked for are all of them.
    ed.note_status_rows(0);
    ed.execute(":resize 12").unwrap();
    assert_eq!(window_sizes(&ed, area, false), [40, 28, 12]);
    ed.execute(":resize").unwrap();
    assert_eq!(ed.status(), say!("pane.height", 12));
    ed.note_status_rows(1);
    ed.execute(":resize 15").unwrap();
    assert!(ed.execute(":window-width wide").is_err());
    assert!(ed.execute(":window-height +").is_err());
    ed.execute(":window-equal").unwrap();
    assert_eq!(window_sizes(&ed, area, true), [59, 60, 60]);
    assert_eq!(window_sizes(&ed, area, false), [40, 20, 20]);
    // A size is stopped at the floor a split is refused under.
    ed.execute(":window-height 1").unwrap();
    assert_eq!(window_sizes(&ed, area, false), [40, 37, 3]);
    ed.execute(":window-width 500").unwrap();
    assert_eq!(window_sizes(&ed, area, true), [8, 111, 111]);
}

/// **A size the window already has leaves the zoom on**: `:resize N` to
/// the height it has, and `C-w +` with no row left to take, change no cell.
#[test]
fn a_size_already_had_leaves_the_zoom_on() {
    let area = crate::window::Area::new(0, 0, 60, 24);
    let mut ed = typed("那年冬天。\n");
    ed.note_text_area(area);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    ed.execute(":resize 11").unwrap();
    let sizes = window_sizes(&ed, area, false);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('m'));
    assert!(ed.zoomed());
    ed.execute(":resize 11").unwrap();
    assert!(ed.zoomed(), ":resize to the height it has");
    ed.execute(":resize 99").unwrap();
    assert!(!ed.zoomed(), "a height that changes ends it");
    let most = window_sizes(&ed, area, false);
    assert_ne!(most, sizes);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('m'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('+'));
    assert!(ed.zoomed(), "C-w + at the limit");
    ed.execute(":window-zoom off").unwrap();
    assert_eq!(window_sizes(&ed, area, false), most);
}

/// **Zoom**: the window with the keys has the whole text area and the
/// others wait, the layout kept; `C-w m` under both keymaps and
/// `:window-zoom [on|off]`. One window has nothing to zoom. Going to
/// another window, and whatever moves, sizes, opens or closes one, lays
/// them all out again first; going into a sidebar does not.
#[test]
fn a_window_is_zoomed_and_what_moves_a_window_ends_it() {
    let area = crate::window::Area::new(0, 0, 120, 40);
    let three = |vim: bool| {
        let mut ed = typed("那年冬天。\n");
        if vim {
            ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        }
        ed.note_text_area(area);
        ed.execute(":vsplit").unwrap();
        ed.execute(":vsplit").unwrap();
        ed.execute(":window-width 30").unwrap();
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char('h'));
        ed
    };
    let mut ed = Editor::new();
    ed.note_text_area(area);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('m'));
    assert!(!ed.zoomed());
    assert_eq!(ed.status(), say!("pane.zoom-one-window"));
    for vim in [false, true] {
        let mut ed = three(vim);
        assert_eq!(window_sizes(&ed, area, true), [39, 49, 30]);
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char('m'));
        assert!(ed.zoomed(), "vim {vim}");
        assert_eq!(ed.status(), say!("pane.zoom-on"));
        assert_eq!(ed.zoom_place(), Some((2, 3)));
        assert_eq!(window_sizes(&ed, area, true), [0, 120, 0]);
        assert_eq!(ed.switch_state(":window-zoom"), Some(true));
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char('m'));
        assert!(!ed.zoomed(), "vim {vim}");
        assert_eq!(ed.status(), say!("pane.zoom-off"));
        assert_eq!(ed.zoom_place(), None);
        assert_eq!(window_sizes(&ed, area, true), [39, 49, 30], "as it was");
    }
    ed.execute(":window-zoom on").unwrap();
    assert!(!ed.zoomed());
    let mut ed = three(false);
    ed.execute(":window-zoom on").unwrap();
    ed.execute(":window-zoom on").unwrap();
    assert!(ed.zoomed());
    ed.execute(":window-zoom off").unwrap();
    assert!(!ed.zoomed());
    // Each of these ends it and then does what it does.
    fn run(ed: &mut Editor, line: &str) {
        ed.execute(line).unwrap();
    }
    type Act<'a> = &'a dyn Fn(&mut Editor);
    let ends: [(&str, Act); 11] = [
        ("to the next window", &|ed| {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char('w'));
        }),
        ("to the window on the left", &|ed| {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char('h'));
        }),
        ("a split", &|ed| run(ed, ":hsplit")),
        ("a new window", &|ed| run(ed, ":vnew")),
        ("a close", &|ed| run(ed, ":close")),
        ("only", &|ed| run(ed, ":only")),
        ("a swap", &|ed| {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char('L'));
        }),
        ("a turn", &|ed| {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char('t'));
        }),
        ("a width", &|ed| run(ed, ":window-width +1")),
        ("equal", &|ed| run(ed, ":window-equal")),
        ("a window closed from elsewhere", &|ed| {
            let other = ed.windows().leaves()[0];
            ed.close_window(other);
        }),
    ];
    for (what, act) in ends {
        let mut ed = three(false);
        ed.execute(":window-zoom").unwrap();
        act(&mut ed);
        assert!(!ed.zoomed(), "{what}");
    }
    // vim's own: exchange, rotate, to an edge.
    for key in ['x', 'r', 'K'] {
        let mut ed = three(true);
        ed.execute(":window-zoom").unwrap();
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char(key));
        assert!(!ed.zoomed(), "C-w {key}");
    }
    // **What ends up doing nothing leaves the zoom on**: a height with no
    // stack to size, a file to open where the line names none, and, in a
    // text area with no room for it, a split, a turn and a window sent to
    // an edge.
    let mut ed = three(false);
    ed.execute(":window-zoom").unwrap();
    ed.execute(":window-height +1").unwrap();
    assert!(ed.zoomed(), "a height with no stack to size");
    for key in ['f', 'F'] {
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char(key));
        assert_eq!(ed.status(), say!("buffer.no-file-named-on-this-line"));
        assert!(ed.zoomed(), "C-w {key} with no file named");
        assert_eq!(ed.zoom_place(), Some((2, 3)));
    }
    ed.execute(":window-zoom off").unwrap();
    assert_eq!(window_sizes(&ed, area, true), [39, 49, 30], "as it was");
    let tight = crate::window::Area::new(0, 0, 40, 4);
    for (vim, keys) in [(false, "vst"), (true, "vsK")] {
        let mut ed = typed("那年冬天。\n");
        if vim {
            ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        }
        ed.note_text_area(tight);
        for _ in 0..3 {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char('v'));
        }
        ed.execute(":window-zoom").unwrap();
        let before = ed.windows().clone();
        for key in keys.chars() {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char(key));
            assert_eq!(ed.status(), say!("pane.no-room"), "C-w {key}");
            assert!(ed.zoomed(), "C-w {key} with no room");
            assert!(ed.windows() == &before, "C-w {key}");
        }
    }
    // The keys in a sidebar and back: the zoom is of the window still.
    let mut ed = three(false);
    ed.execute(":window-zoom").unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('E'));
    assert!(ed.panel_focus().is_some());
    assert!(ed.zoomed(), "into a sidebar");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('l'));
    assert!(ed.panel_focus().is_none());
    assert!(ed.zoomed(), "and back to the window zoomed");
    assert_eq!(ed.zoom_place(), Some((2, 3)));
    // Zen is another switch.
    ed.execute(":view-zen").unwrap();
    assert!(ed.zoomed() && ed.zen());
    ed.execute(":view-zen off").unwrap();
    assert!(ed.zoomed());
}

/// **A window split and its new window closed is the size it was**, in a
/// row or a stack sized by hand: the room goes back to the window the new
/// one was split from (nvim with `splitright` and `splitbelow` gives it to
/// the window before the one closed, and to the next for the first). A
/// `C-w f` or `C-w F` that finds no file to open changes no size at all.
#[test]
fn a_split_closed_again_gives_its_room_back() {
    let dir = tmp().join(format!("yumete-split-back-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (tea, bridge) = (dir.join("tea.md"), dir.join("bridge.md"));
    std::fs::write(&tea, "山腳下的茶鋪每日清晨開門。\n掌櫃的先把銅壺擦亮。\n").unwrap();
    std::fs::write(&bridge, "石橋三孔。\n").unwrap();
    let cw = |ed: &mut Editor, key: char| {
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char(key));
    };
    // tea | bridge in 121 columns, tea made 40 wide.
    let area = crate::window::Area::new(0, 0, 121, 9);
    let mut ed = Editor::new();
    ed.open_file(&tea).unwrap();
    ed.note_text_area(area);
    ed.execute(&format!(":vsplit {}", bridge.display()))
        .unwrap();
    cw(&mut ed, 'h');
    ed.execute(":window-width 40").unwrap();
    assert_eq!(window_sizes(&ed, area, true), [40, 80]);
    cw(&mut ed, 'v');
    assert_eq!(window_sizes(&ed, area, true), [20, 19, 80]);
    cw(&mut ed, 'q');
    assert_eq!(window_sizes(&ed, area, true), [40, 80]);
    ed.execute(":window-width").unwrap();
    assert_eq!(ed.status(), say!("pane.width", 40));
    // The last of the row split, and the first of the pair closed: the
    // room goes on to the one left of the two.
    cw(&mut ed, 'l');
    cw(&mut ed, 'v');
    cw(&mut ed, 'h');
    assert_eq!(window_sizes(&ed, area, true), [40, 40, 39]);
    cw(&mut ed, 'q');
    assert_eq!(window_sizes(&ed, area, true), [81, 39]);

    // A stack of two, the upper one 14 rows over its status line.
    let area = crate::window::Area::new(0, 0, 100, 22);
    for key in ['f', 'F'] {
        let mut ed = Editor::new();
        ed.open_file(&tea).unwrap();
        ed.note_text_area(area);
        cw(&mut ed, 's');
        cw(&mut ed, 'k');
        ed.execute(":resize 14").unwrap();
        ed.execute(":window-width 30").unwrap();
        let before = ed.windows().clone();
        assert_eq!(window_sizes(&ed, area, false), [15, 7]);
        cw(&mut ed, key);
        assert_eq!(ed.status(), say!("buffer.no-file-named-on-this-line"));
        assert_eq!(window_sizes(&ed, area, false), [15, 7], "C-w {key}");
        assert!(
            ed.windows().shares() == before.shares(),
            "C-w {key}: every share is the one it was"
        );
        ed.execute(":window-height").unwrap();
        assert_eq!(ed.status(), say!("pane.height", 14));
        // One opened by hand and closed, the same.
        cw(&mut ed, 's');
        assert_eq!(window_sizes(&ed, area, false), [8, 7, 7]);
        cw(&mut ed, 'q');
        assert_eq!(window_sizes(&ed, area, false), [15, 7]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A size a window already has leaves a row nobody sized equal**: the
/// next split shares the row out as it would have without the command.
#[test]
fn a_size_already_had_leaves_the_row_equal() {
    let area = crate::window::Area::new(0, 0, 100, 9);
    let cw = |ed: &mut Editor, key: char| {
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char(key));
    };
    let mut plain = typed("渡口的燈還亮着。\n");
    plain.note_text_area(area);
    cw(&mut plain, 'v');
    assert_eq!(window_sizes(&plain, area, true), [49, 50]);
    let mut ed = typed("渡口的燈還亮着。\n");
    ed.note_text_area(area);
    cw(&mut ed, 'v');
    ed.execute(":window-width 50").unwrap();
    ed.execute(":window-width +0").unwrap();
    ed.execute(":window-height 8").unwrap();
    press(&mut ed, "50");
    cw(&mut ed, '|');
    assert_eq!(window_sizes(&ed, area, true), [49, 50]);
    let (_, rules) = ed.windows().place(area);
    let rule = rules[0];
    assert!(!ed.drag_window_edge((rule.how, rule.first, rule.second), rule.area.x));
    cw(&mut ed, 'v');
    cw(&mut plain, 'v');
    assert_eq!(window_sizes(&plain, area, true), [32, 32, 34]);
    assert_eq!(window_sizes(&ed, area, true), [32, 32, 34]);
}

/// **A very uneven split turns when equal halves would fit**: the two
/// keep their weights, and the short one is laid out at its floor.
#[test]
fn an_uneven_split_turns_with_the_short_half_at_its_floor() {
    let area = crate::window::Area::new(0, 0, 120, 6);
    let mut ed = typed("渡口的燈還亮着。\n");
    ed.note_text_area(area);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    ed.execute(":window-width 20").unwrap();
    assert_eq!(window_sizes(&ed, area, true), [99, 20]);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('t'));
    assert_ne!(ed.status(), say!("pane.no-room"));
    assert_eq!(window_sizes(&ed, area, true), [120, 120], "turned");
    assert_eq!(window_sizes(&ed, area, false), [3, 3]);
    // In the rows of a taller terminal the weights are the ones kept.
    let tall = crate::window::Area::new(0, 0, 120, 60);
    assert_eq!(window_sizes(&ed, tall, false), [49, 11]);
    // With no room for two floors it is refused as before.
    let mut ed = typed("渡口的燈還亮着。\n");
    let flat = crate::window::Area::new(0, 0, 120, 5);
    ed.note_text_area(flat);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('t'));
    assert_eq!(ed.status(), say!("pane.no-room"));
    assert_eq!(window_sizes(&ed, flat, true), [59, 60]);
}

/// **vim's window keys read a count** (measured in nvim, before `C-w` or
/// after it): `h` `j` `k` `l` go that many windows over, stopping at the
/// last; `s` `v` `n` make the new window that many rows high or columns
/// wide; `q` closes and `o` keeps the window of that number, the last when
/// there are fewer; `r` and `R` turn that many times. helix's take none.
#[test]
fn vims_window_keys_read_a_count() {
    let area = crate::window::Area::new(0, 0, 120, 40);
    let fresh = |vim: bool, split: char| {
        let mut ed = typed("渡口的燈還亮着。\n");
        if vim {
            ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        }
        ed.note_text_area(area);
        for _ in 0..2 {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char(split));
        }
        let first = ed.windows().leaves()[0];
        ed.focus_window(first);
        ed
    };
    let cw = |ed: &mut Editor, before: &str, after: &str| {
        press(ed, before);
        ed.on_key(Key::Ctrl('w'));
        press(ed, after);
    };
    let at = |ed: &Editor| ed.windows().index_of(ed.live_window()).unwrap();

    for (split, ahead, back) in [('s', 'j', 'k'), ('v', 'l', 'h')] {
        let mut ed = fresh(true, split);
        cw(&mut ed, "2", &ahead.to_string());
        assert_eq!(at(&ed), 2, "2 C-w {ahead}");
        cw(&mut ed, "9", &back.to_string());
        assert_eq!(at(&ed), 0, "9 C-w {back} stops at the first");
        cw(&mut ed, "", &format!("2{ahead}"));
        assert_eq!(at(&ed), 2, "C-w 2 {ahead}");
        let mut ed = fresh(false, split);
        cw(&mut ed, "2", &ahead.to_string());
        assert_eq!(at(&ed), 1, "helix's {ahead} takes no count");
    }

    // The new window's size: rows over its status line, or columns.
    for (key, wide, size) in [('s', false, 4u16), ('v', true, 20), ('n', false, 4)] {
        let mut ed = typed("渡口的燈還亮着。\n");
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        ed.note_text_area(area);
        cw(
            &mut ed,
            &(size - u16::from(!wide)).to_string(),
            &key.to_string(),
        );
        let sizes = window_sizes(&ed, area, wide);
        assert_eq!(sizes[at(&ed)], size, "N C-w {key}: {sizes:?}");
    }
    let mut ed = typed("渡口的燈還亮着。\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.note_text_area(area);
    cw(&mut ed, "", "3s");
    assert_eq!(window_sizes(&ed, area, false)[at(&ed)], 4, "C-w 3 s");
    let mut ed = typed("渡口的燈還亮着。\n");
    ed.note_text_area(area);
    cw(&mut ed, "3", "s");
    let sizes = window_sizes(&ed, area, false);
    assert!(
        sizes[0].abs_diff(sizes[1]) <= 1,
        "helix's halves: {sizes:?}"
    );

    // `q` and `o` name a window.
    let mut ed = fresh(true, 's');
    let order = ed.windows().leaves();
    cw(&mut ed, "2", "q");
    assert_eq!(ed.windows().leaves(), [order[0], order[2]]);
    assert_eq!(ed.live_window(), order[0]);
    cw(&mut ed, "9", "q");
    assert_eq!(ed.windows().leaves(), [order[0]]);
    let mut ed = fresh(true, 's');
    let order = ed.windows().leaves();
    cw(&mut ed, "2", "o");
    assert_eq!(ed.windows().leaves(), [order[1]]);
    assert_eq!(ed.live_window(), order[1]);
    let mut ed = fresh(false, 's');
    let order = ed.windows().leaves();
    cw(&mut ed, "2", "o");
    assert_eq!(ed.windows().leaves(), [order[0]], "helix's o: this one");

    // `r` and `R` turn that many times, the keys with their window.
    let mut ed = fresh(true, 's');
    let order = ed.windows().leaves();
    cw(&mut ed, "2", "r");
    assert_eq!(ed.windows().leaves(), [order[1], order[2], order[0]]);
    assert_eq!(ed.live_window(), order[0]);
    let mut ed = fresh(true, 's');
    let order = ed.windows().leaves();
    cw(&mut ed, "2", "R");
    assert_eq!(ed.windows().leaves(), [order[2], order[0], order[1]]);
    assert_eq!(ed.live_window(), order[0]);
    cw(&mut ed, "3", "r");
    assert_eq!(
        ed.windows().leaves(),
        [order[2], order[0], order[1]],
        "a whole turn"
    );
}

/// **vim's window keys keep their count with a sidebar holding the keys**
/// (vim keys): from the explorer `2 C-w l` goes into the windows and one
/// further, as `C-w 2 l` does, and `C-w 2 q` and `C-w 2 c` close window 2,
/// as a numbered close names a window wherever the keys are; the sidebar
/// stays, and keeps the keys.
#[test]
fn a_count_reaches_the_window_keys_from_a_sidebar() {
    let area = crate::window::Area::new(0, 0, 120, 40);
    let fresh = || {
        let mut ed = typed("渡口的燈還亮着。\n");
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        ed.note_text_area(area);
        for _ in 0..2 {
            ed.on_key(Key::Ctrl('w'));
            ed.on_key(Key::Char('v'));
        }
        let first = ed.windows().leaves()[0];
        ed.focus_window(first);
        ed.on_key(Key::Ctrl('w'));
        press(&mut ed, "e");
        ed.on_key(Key::Ctrl('w'));
        press(&mut ed, "h");
        assert!(ed.sidebar_focused(), "C-w e, C-w h");
        ed
    };
    let cw = |ed: &mut Editor, before: &str, after: &str| {
        press(ed, before);
        ed.on_key(Key::Ctrl('w'));
        press(ed, after);
    };
    let at = |ed: &Editor| ed.windows().index_of(ed.live_window()).unwrap();
    for (before, after, lands) in [("2", "l", 1), ("9", "l", 2), ("", "2l", 1), ("", "l", 0)] {
        let mut ed = fresh();
        cw(&mut ed, before, after);
        assert!(!ed.sidebar_focused(), "{before} C-w {after}");
        assert_eq!(at(&ed), lands, "{before} C-w {after}");
    }
    for close in ["2q", "2c"] {
        let mut ed = fresh();
        let order = ed.windows().leaves();
        cw(&mut ed, "", close);
        assert_eq!(ed.windows().leaves(), [order[0], order[2]], "C-w {close}");
        assert!(
            ed.sidebar_focused(),
            "C-w {close}: the sidebar keeps the keys"
        );
        // The window the keys left, named from the sidebar.
        let mut ed = fresh();
        let order = ed.windows().leaves();
        cw(&mut ed, "", &format!("1{}", &close[1..]));
        assert_eq!(ed.windows().leaves(), [order[1], order[2]], "C-w 1{close}");
        assert!(ed.sidebar_focused(), "C-w 1{close}");
    }
    let mut ed = fresh();
    cw(&mut ed, "2", "q");
    assert_eq!(ed.windows().leaves().len(), 2, "2 C-w q");
}
