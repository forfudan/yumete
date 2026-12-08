//! The pointer and the wheel: which events are worth a frame, clicks, drags
//! and where the wheel scrolls.

use super::*;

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

/// One press, drag or release of the left button at a cell.
fn mouse_at(
    editor: &mut Editor,
    config: &Config,
    size: ratatui::layout::Size,
    seats: &mut Seats,
    pointer: &mut Pointer,
    kind: &str,
    (x, y): (u16, u16),
) {
    left_button(
        editor,
        config,
        Some(size),
        seats,
        pointer,
        button(kind, x, y),
    );
}

/// **A rule dragged moves the edge between its two windows to the
/// pointer's column**, cell by cell, the windows beyond them as they were
/// and each of the two no narrower than its floor; a press let go where it
/// was moves nothing; a second press on it shares the row equally again.
/// The rule beside a column moves the whole column.
#[test]
fn a_rule_is_dragged_to_the_pointer_and_a_double_click_shares_the_row() {
    let mut editor = editor_with("山高月小，水落石出。\n");
    let config = Config::default();
    // 1 | (2 / 3) | 4, the keys in 1.
    editor.execute(":vsplit").unwrap();
    editor.execute(":vsplit").unwrap();
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('h'));
    editor.execute(":hsplit").unwrap();
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('h'));
    let size = ratatui::layout::Size::new(121, 30);
    let screen = Rect::new(0, 0, size.width, size.height);
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    let live = editor.live_window();
    let widths = |editor: &Editor| -> Vec<u16> {
        let areas = page_areas(editor, &config, screen, 0);
        (0..4).map(|i| areas.with_bar(i).width).collect()
    };
    assert_eq!(widths(&editor), [39, 39, 39, 41]);
    let rule = page_areas(&editor, &config, screen, 0).dividers[1];
    assert_eq!(rule.x, 79, "the rule right of the column");
    let mut act = |editor: &mut Editor, pointer: &mut Pointer, kind: &str, at: (u16, u16)| {
        mouse_at(editor, &config, size, &mut seats, pointer, kind, at)
    };
    act(&mut editor, &mut pointer, "down", (79, rule.y + 2));
    assert!(pointer.edge.is_some(), "any row of the rule holds it");
    act(&mut editor, &mut pointer, "up", (79, rule.y + 2));
    assert_eq!(pointer.edge, None);
    assert_eq!(widths(&editor), [39, 39, 39, 41], "let go where it was");
    // The foot of the rule, on the status-line row, is the rule's too.
    act(
        &mut editor,
        &mut pointer,
        "down",
        (79, rule.y + rule.height - 1),
    );
    act(&mut editor, &mut pointer, "drag", (90, 3));
    assert_eq!(widths(&editor), [39, 50, 50, 30], "the column moves whole");
    assert_eq!(page_areas(&editor, &config, screen, 0).dividers[1].x, 90);
    act(&mut editor, &mut pointer, "drag", (89, 20));
    assert_eq!(widths(&editor), [39, 49, 49, 31], "a cell at a time");
    act(&mut editor, &mut pointer, "drag", (120, 20));
    assert_eq!(widths(&editor), [39, 72, 72, 8], "stopped at the floor");
    act(&mut editor, &mut pointer, "drag", (2, 20));
    assert_eq!(
        widths(&editor),
        [39, 8, 8, 72],
        "the first is not this edge's"
    );
    act(&mut editor, &mut pointer, "up", (2, 20));
    assert_eq!(pointer.edge, None);
    assert_eq!(editor.live_window(), live, "the keys stay where they were");
    assert!(!editor.has_selection(), "and nothing is selected");
    // Twice on the rule where it stands now: that row equal again.
    let rule = page_areas(&editor, &config, screen, 0).dividers[1];
    for _ in 0..2 {
        act(&mut editor, &mut pointer, "down", (rule.x, rule.y + 4));
        act(&mut editor, &mut pointer, "up", (rule.x, rule.y + 4));
    }
    assert_eq!(widths(&editor), [39, 39, 39, 41]);
}

/// **In a stack the upper window's status line is the handle**, anywhere
/// along it: dragged, the edge under it follows the pointer's row. The
/// lowest window's line holds nothing, and a drag that begins in the text
/// selects text and sizes no window.
#[test]
fn a_status_line_over_another_window_drags_the_edge_and_the_lowest_holds_nothing() {
    let text: String = (1..=60)
        .map(|n| format!("第{n}行，雲深不知處。\n"))
        .collect();
    let mut editor = editor_with(&text);
    let config = Config::default();
    // 1 | (2 / 3), the keys in 3.
    editor.execute(":vsplit").unwrap();
    editor.execute(":hsplit").unwrap();
    let size = ratatui::layout::Size::new(121, 31);
    let screen = Rect::new(0, 0, size.width, size.height);
    let mut seats = Seats::default();
    let mut pointer = Pointer::default();
    let lines = |editor: &Editor| page_areas(editor, &config, screen, 0).lines;
    let was = lines(&editor);
    let (upper, lower, left) = (was[1], was[2], was[0]);
    assert_eq!(upper.y + 1 + (lower.y - upper.y), lower.y + 1);
    let mut act = |editor: &mut Editor, pointer: &mut Pointer, kind: &str, at: (u16, u16)| {
        mouse_at(editor, &config, size, &mut seats, pointer, kind, at)
    };
    // Far along the line, not at its start.
    let x = upper.x + upper.width - 4;
    act(&mut editor, &mut pointer, "down", (x, upper.y));
    assert!(pointer.edge.is_some());
    assert_eq!(
        editor.live_window(),
        editor.windows().leaves()[1],
        "a press on a status line gives its window the keys"
    );
    act(&mut editor, &mut pointer, "drag", (x - 9, upper.y + 5));
    assert_eq!(
        lines(&editor)[1].y,
        upper.y + 5,
        "the line is under the pointer"
    );
    assert_eq!(lines(&editor)[2].y, lower.y, "the foot of the column stays");
    act(&mut editor, &mut pointer, "drag", (x, 200));
    assert_eq!(
        lines(&editor)[1].y,
        lower.y - 3,
        "the lower window keeps its floor of three rows"
    );
    act(&mut editor, &mut pointer, "up", (x, 200));
    // The lowest lines of both columns are no edge.
    for line in [lines(&editor)[2], left] {
        act(&mut editor, &mut pointer, "down", (line.x + 5, line.y));
        assert_eq!(pointer.edge, None, "nothing under it to size");
        act(&mut editor, &mut pointer, "drag", (line.x + 5, line.y - 6));
        act(&mut editor, &mut pointer, "up", (line.x + 5, line.y - 6));
    }
    assert_eq!(lines(&editor)[1].y, lower.y - 3);
    assert_eq!(lines(&editor)[2].y, lower.y);
    // A drag from the text across the status line and the rule is a
    // selection, and the windows are where they were.
    let before = page_areas(&editor, &config, screen, 0);
    let pane = before.panes[1];
    act(&mut editor, &mut pointer, "down", (pane.x + 8, pane.y + 1));
    assert_eq!(pointer.edge, None);
    act(&mut editor, &mut pointer, "drag", (pane.x + 12, pane.y + 3));
    act(
        &mut editor,
        &mut pointer,
        "drag",
        (pane.x + 12, before.lines[1].y),
    );
    act(
        &mut editor,
        &mut pointer,
        "drag",
        (before.dividers[0].x, pane.y + 2),
    );
    act(
        &mut editor,
        &mut pointer,
        "up",
        (before.dividers[0].x, pane.y + 2),
    );
    assert!(editor.has_selection(), "the drag selected text");
    let after = page_areas(&editor, &config, screen, 0);
    assert_eq!(after.lines, before.lines);
    assert_eq!(after.dividers, before.dividers);
    // Twice on the upper line: the stack equal again.
    let line = lines(&editor)[1];
    for _ in 0..2 {
        act(&mut editor, &mut pointer, "down", (line.x + 3, line.y));
        act(&mut editor, &mut pointer, "up", (line.x + 3, line.y));
    }
    assert_eq!(lines(&editor)[1].y, upper.y);
    // Zen draws no status line, so a stack has no handle there.
    editor.execute(":view-zen").unwrap();
    let areas = page_areas(&editor, &config, screen, 0);
    let (x, y) = (
        areas.panes[1].x + 3,
        areas.panes[1].y + areas.panes[1].height - 1,
    );
    assert_eq!(
        crate::mouse::window_edge_at(&editor, &config, Some(size), &seats, left_click(x, y)),
        None
    );
}
