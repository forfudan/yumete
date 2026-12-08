//! The window layout: borders and sidebars, their steps and widths, the
//! second work area and the pane holding the keys.

use super::*;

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

/// **A rule between two windows carries the grip a sidebar's wall has**,
/// on the two rows at its middle; the status line that bounds a stack
/// shows none.
#[test]
fn a_rule_between_windows_carries_the_grip() {
    let mut editor = editor_with("秋水共長天一色。\n");
    let config = Config::default();
    editor.execute(":vsplit").unwrap();
    editor.execute(":vsplit").unwrap();
    editor.execute(":hsplit").unwrap();
    let (w, h) = (120u16, 30u16);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, w, h), 0);
    let buffer = render(&editor, &config, w, h);
    assert_eq!(areas.dividers.len(), 2);
    for rule in &areas.dividers {
        let gripped: Vec<u16> = (rule.y..rule.y + rule.height)
            .filter(|&y| buffer[(rule.x, y)].symbol() == BORDER_GRIP)
            .collect();
        let middle = rule.y + (rule.height - 2) / 2;
        assert_eq!(gripped, vec![middle, middle + 1], "two rows at the middle");
        assert!((rule.y..rule.y + rule.height).all(|y| is_rule(&buffer, rule.x, y)));
    }
    for line in &areas.lines {
        assert!(
            (line.x..line.x + line.width).all(|x| buffer[(x, line.y)].symbol() != BORDER_GRIP),
            "no grip on a status line"
        );
    }
    // A rule one row high is all grip; none has no cell to draw.
    assert_eq!(
        crate::frame::grip_cells(yumete_core::window::Split::Beside, Rect::new(7, 3, 1, 1)),
        [(7, 3)]
    );
    assert!(
        crate::frame::grip_cells(yumete_core::window::Split::Beside, Rect::new(7, 3, 1, 0))
            .is_empty()
    );
}

/// **A zoomed window is drawn alone over the whole text area**: no rule,
/// no other window's text or status line, and its own line saying which
/// window of how many it is. The others keep a place of no size in the
/// order, which everything that reads the layout has to take: a frame, a
/// click, a drag, the wheel, the scrollbar's thumb, the heading path, the
/// layout's number, a vertical page, the keys in a sidebar. Unzoomed, each
/// window is where it was, scrolled as it was.
#[test]
fn a_zoomed_window_is_drawn_alone_and_the_rest_keep_their_places() {
    let text: String = (1..=80).map(|n| format!("第{n}行，風過竹林。\n")).collect();
    let mut editor = editor_with(&text);
    let config = Config::default();
    editor.execute(":view-heading-path on").unwrap();
    editor.execute(":vsplit").unwrap();
    editor.execute(":hsplit").unwrap();
    for _ in 0..40 {
        editor.on_key(Key::Char('j'));
    }
    // 1 | (2 / 3): the keys go to 2, in the middle of the order.
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('k'));
    let (w, h) = (120u16, 30u16);
    let size = Some(ratatui::layout::Size::new(w, h));
    let screen = Rect::new(0, 0, w, h);
    let mut seats = Seats::default();
    let frame = |editor: &Editor, seats: &mut Seats| {
        crate::theme::settle(&config, None);
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), seats, None))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    frame(&editor, &mut seats);
    let before = page_areas(&editor, &config, screen, 0);
    let tops: Vec<_> = (0..3).map(|i| seats[i].top).collect();
    assert_eq!(editor.live_pane(), 1);
    let unzoomed = layout_of(&editor, &config, ratatui::layout::Size::new(w, h));

    editor.execute(":window-zoom").unwrap();
    let areas = page_areas(&editor, &config, screen, 0);
    assert!(areas.dividers.is_empty());
    assert_eq!(areas.panes.len(), 3);
    for i in [0, 2] {
        for rect in [
            areas.panes[i],
            areas.lines[i],
            areas.bars[i],
            areas.paths[i],
        ] {
            assert_eq!(rect.width * rect.height, 0, "window {i} has no cell");
        }
    }
    let whole = Rect::new(
        areas.paths[1].x,
        areas.paths[1].y,
        areas.with_bar(1).width,
        areas.paths[1].height + areas.panes[1].height + areas.lines[1].height,
    );
    assert_eq!(whole, areas.text, "the zoomed window has the text area");
    assert_ne!(
        layout_of(&editor, &config, ratatui::layout::Size::new(w, h)),
        unzoomed,
        "a zoom is a new layout to draw"
    );
    let buffer = frame(&editor, &mut seats);
    let line = row_text(&buffer, areas.lines[1].y);
    assert!(line.contains(&say!("ui.zoom-of", 2, 3)), "{line}");
    for y in areas.text.y..areas.text.y + areas.text.height {
        for x in areas.text.x..areas.text.x + areas.text.width {
            assert_ne!(buffer[(x, y)].symbol(), BORDER_GRIP, "no rule at {x},{y}");
        }
    }
    assert_eq!(
        (areas.text.y..areas.text.y + areas.text.height)
            .filter(|&y| row_text(&buffer, y).contains("NOR"))
            .count(),
        1,
        "one status line"
    );
    assert_eq!((seats[0].top, seats[2].top), (tops[0], tops[2]));

    // Wherever the pointer is in the text area, the window is the zoomed one.
    let live = editor.live_window();
    let mut pointer = Pointer::default();
    for rect in [before.panes[0], before.panes[2], before.lines[0]] {
        let (x, y) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
        assert_eq!(
            window_at(&editor, &config, size, &seats, left_click(x, y)),
            Some(live)
        );
        assert_eq!(
            crate::mouse::window_edge_at(&editor, &config, size, &seats, left_click(x, y)),
            None
        );
        for kind in ["down", "drag", "up"] {
            left_button(
                &mut editor,
                &config,
                size,
                &mut seats,
                &mut pointer,
                button(kind, x, y + u16::from(kind == "drag")),
            );
        }
        assert_eq!(editor.live_window(), live);
        assert!(editor.zoomed(), "a click in the window keeps the zoom");
        wheel_scroll(
            &mut editor,
            &config,
            size,
            &mut seats,
            notch(false, x, y),
            1,
            false,
        );
        frame(&editor, &mut seats);
    }
    let _ = held_bar(&mut editor, &config, size, &mut seats);
    let path = areas.paths[1];
    let _ = crate::heading_path::row_at(
        &editor,
        &config,
        size,
        &seats,
        left_click(path.x + 2, path.y),
    );
    assert_eq!((seats[0].top, seats[2].top), (tops[0], tops[2]));

    // The keys in a sidebar: the window is zoomed still and says so.
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('E'));
    assert!(editor.panel_focus().is_some() && editor.zoomed());
    let buffer = frame(&editor, &mut seats);
    let areas = page_areas(&editor, &config, screen, 0);
    let line = row_text(&buffer, areas.lines[1].y);
    assert!(line.contains(&say!("ui.zoom-of", 2, 3)), "{line}");
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('l'));
    assert!(editor.panel_focus().is_none() && editor.zoomed());
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('e'));
    // A vertical page, and zen, each with the zoom.
    editor.execute(":vertical").unwrap();
    frame(&editor, &mut seats);
    editor.execute(":vertical").unwrap();
    editor.execute(":view-zen").unwrap();
    frame(&editor, &mut seats);
    editor.execute(":view-zen off").unwrap();
    assert!(editor.zoomed());

    editor.execute(":window-zoom off").unwrap();
    frame(&editor, &mut seats);
    let after = page_areas(&editor, &config, screen, 0);
    assert_eq!(after.panes, before.panes);
    assert_eq!(after.dividers, before.dividers);
    assert_eq!((seats[0].top, seats[2].top), (tops[0], tops[2]));
}
