//! Whole frames: what every cell holds, pictures and offscreen drawing, frames
//! skipped or drawn without a terminal, and the timing reports.

use super::*;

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
