//! How the view follows the cursor under the vim and helix keymaps:
//! paging, scrolloff, the view at the end and typewriter scrolling.

use super::*;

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
