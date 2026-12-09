//! What rests over the page: hover entries, signatures, floats and notes, and
//! the language server's cell and info.

use super::*;

/// **The pointer resting on the status line's file name brings up its
/// whole path**, drawn in the frame, and resting on the text brings up
/// nothing: the text answers only with `mouse_hover_text` on.
#[test]
fn resting_on_the_file_name_shows_the_whole_path() {
    use ratatui::{backend::TestBackend, Terminal};
    let dir = std::env::temp_dir().join(format!("yumete-hover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("draft-one.md");
    std::fs::write(&file, "天地玄黄，宇宙洪荒。\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&file).unwrap();
    let config = Config::default();
    ink(&config);
    let (w, h) = (100u16, 24u16);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut seats = Seats::default();
    let screen = |terminal: &Terminal<TestBackend>| -> Vec<String> {
        let buf = terminal.backend().buffer();
        (0..h)
            .map(|y| {
                (0..w)
                    .filter_map(|x| buf.cell((x, y)).map(|c| c.symbol().to_string()))
                    .collect()
            })
            .collect()
    };
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let rows = screen(&terminal);
    let (y, line) = rows
        .iter()
        .enumerate()
        .rev()
        .find(|(_, r)| r.contains("draft-one.md"))
        .unwrap_or_else(|| panic!("the name on the status line: {rows:#?}"));
    let x = line
        .split("draft-one.md")
        .next()
        .map(|before| yumete_cjk::str_width(before) as u16)
        .unwrap();
    let t = std::time::Instant::now();
    seats
        .hover
        .configure(true, std::time::Duration::from_millis(500));
    seats.hover.moved(Some((x + 1, y as u16)), t);
    seats.hover.tick(t + std::time::Duration::from_millis(500));
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    assert!(seats.hover.on_screen(), "the panel was drawn");
    // The panel's inside, row by row: it stands at the pointer, above
    // the status line, between two walls.
    let buf = terminal.backend().buffer().clone();
    let left = x + 1;
    let inside: Vec<String> = (0..y as u16)
        .filter(|&row| buf.cell((left, row)).is_some_and(|c| c.symbol() == "│"))
        .map(|row| {
            (left + 1..w)
                .map(|col| {
                    buf.cell((col, row))
                        .map(|c| c.symbol().to_string())
                        .unwrap_or_default()
                })
                .take_while(|s| s != "│")
                .collect::<String>()
                .trim()
                .to_string()
        })
        .collect();
    assert!(!inside.is_empty(), "a panel above the status line");
    let title_row = (0..y as u16).find(|&row| {
        buf.cell((left, row))
            .is_some_and(|c| c.symbol() == "╭" || c.symbol() == "┌")
    });
    let title: String = title_row
        .map(|row| {
            (left..w)
                .map(|col| {
                    buf.cell((col, row))
                        .map(|c| c.symbol().to_string())
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(
        title
            .replace(' ', "")
            .contains(&yumete_core::say!("file.title")),
        "{title}"
    );
    // The file as the editor holds it: links resolved, and on Windows the
    // long name of an 8.3 temp directory.
    let whole = yumete_core::buffer::plain_spelling(&std::fs::canonicalize(&file).unwrap());
    assert!(inside.concat().contains(&whole), "{whole} in {inside:#?}");
    assert!(
        inside.concat().contains("UTF-8") && inside.concat().contains("LF"),
        "{inside:#?}"
    );

    // On the text: nothing.
    seats
        .hover
        .moved(Some((8, 0)), t + std::time::Duration::from_millis(1000));
    seats.hover.tick(t + std::time::Duration::from_millis(2000));
    assert_eq!(seats.hover.showing(), Some((8, 0)));
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    assert!(!seats.hover.on_screen(), "the text has no panel");
    assert!(!screen(&terminal).concat().contains(&whole));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The name sits in the corner of an empty row only**
/// (`[editor] signature`, on): any word on the row and it is gone; off,
/// the row is blank.
#[test]
fn the_signature_sits_on_an_empty_row_only() {
    let mut editor = editor_with("那年冬天。\n");
    let mut config = Config::default();
    let row = row_text(&render(&editor, &config, 80, 8), 7);
    assert!(row.trim_end().ends_with("yumete"), "{row:?}");
    assert_eq!(row.trim(), "yumete", "nothing else said: {row:?}");
    editor.execute(":view-wrap").unwrap();
    let row = row_text(&render(&editor, &config, 80, 8), 7);
    assert!(
        !row.trim().is_empty() && !row.contains("yumete"),
        "a word on the row, no name: {row:?}"
    );
    config.editor.signature = false;
    let row = row_text(&render(&editor_with("那年冬天。\n"), &config, 80, 8), 7);
    assert_eq!(row.trim(), "", "off: {row:?}");
}

/// **A float drawn whole gives `C-d` back to the text**: with a diagnostic
/// floated over `config.imported.toml`, `C-d` still pages. Three lines of
/// docs fit the float, so the frame says there is nothing to scroll, and
/// the key pages.
#[test]
fn a_float_drawn_whole_lets_the_page_turn() {
    let (mut editor, _path) = editor_on_disk("a.rs", &"fn one() {}\n".repeat(200));
    editor.execute(":keymap vim").unwrap();
    let config = Config::default();
    crate::theme::settle(&config, None);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut seats = Seats::default();
    editor.on_key(yumete_core::input::Key::Char(' '));
    editor.on_key(yumete_core::input::Key::Char('k'));
    editor.show_hover("fn one()\n\nThe first.");
    assert!(editor.hover_afloat().is_some(), "afloat");
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    editor.on_key(yumete_core::input::Key::Ctrl('d'));
    assert!(
        editor.cursor_line() > 0,
        "C-d pages the text: {}",
        editor.cursor_line()
    );
}

/// The rows of a frame as text, top to bottom.
/// Spaces are left out: a wide character's second cell is drawn as one.
fn frame_rows(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    let area = buffer.area;
    (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .replace(' ', "")
        })
        .collect()
}

/// **The float's bottom edge keeps its count and nothing more**; how to page
/// it is on the command line, said by the rows the drawing counted.
#[test]
fn the_float_s_floor_keeps_its_count_and_the_row_says_how_to_page_it() {
    let (mut editor, _path) = editor_on_disk("a.rs", &"fn one() {}\n".repeat(200));
    let config = Config::default();
    crate::theme::settle(&config, None);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut seats = Seats::default();
    let paging = yumete_core::say!("info.page-it", "C-d/C-u PgDn/PgUp").replace(' ', "");
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('k'));
    editor.show_hover((1..=40).map(|i| format!("第{i}行\n")).collect::<String>());
    // The frame the key lands on, then the one that row is drawn from.
    for _ in 0..2 {
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
    }
    let rows = frame_rows(terminal.backend().buffer());
    let floor = rows
        .iter()
        .find(|row| row.contains("/41"))
        .unwrap_or_else(|| panic!("a count on the float's edge: {rows:#?}"));
    assert!(
        !floor.contains("PgDn") && !floor.contains(&paging),
        "the edge says no keys: {floor:?}"
    );
    let row = rows.last().unwrap();
    assert!(
        row.contains(&paging),
        "the command line says how to page it: {row:?}"
    );

    // One that shows whole: no count on its edge, and no paging on the row.
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Char('h'));
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('k'));
    editor.show_hover("fn one()");
    for _ in 0..2 {
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
    }
    let rows = frame_rows(terminal.backend().buffer());
    assert!(editor.hover_afloat().is_some(), "afloat");
    assert!(
        !rows.last().unwrap().contains(&paging),
        "nothing to page: {:?}",
        rows.last()
    );
}

/// **The sidebar's floor keeps its count and nothing more**: with the docs
/// in the sidebar and the keys in the text, the command line names the
/// keys that page them while the sidebar drew more than it shows.
#[test]
fn the_sidebar_s_floor_keeps_its_count_and_the_row_says_how_to_page_it() {
    let (mut editor, _path) = editor_on_disk("a.rs", &"fn one() {}\n".repeat(200));
    let config = Config::default();
    crate::theme::settle(&config, None);
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    let mut seats = Seats::default();
    let paging = yumete_core::say!("info.page-it", "C-d/C-u PgDn/PgUp").replace(' ', "");
    editor.execute(":sidebar-info").unwrap();
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('k'));
    editor.show_hover("一句很長的話".repeat(60));
    assert!(editor.info_in_the_sidebar().is_some() && editor.panel_focus().is_none());
    for _ in 0..2 {
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
    }
    let rows = frame_rows(terminal.backend().buffer());
    let floor = rows
        .iter()
        .find(|row| row.contains('╰') || row.contains('╯'))
        .filter(|row| row.contains('/'))
        .unwrap_or_else(|| panic!("a count on the sidebar's floor: {rows:#?}"));
    assert!(
        !floor.contains("PgDn") && !floor.contains(&paging),
        "the floor says no keys: {floor:?}"
    );
    let row = rows.last().unwrap();
    assert!(
        row.contains(&paging),
        "the command line says how to page it: {row:?}"
    );
    // And the keys do what the row says, by the rows the sidebar drew.
    editor.on_key(Key::Ctrl('d'));
    assert_eq!(
        (editor.panel_scroll(), editor.cursor_line()),
        (4, 0),
        "C-d paged the sidebar"
    );

    // A short answer shows whole: the row says nothing of paging.
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Char('h'));
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('k'));
    editor.show_hover("fn one()");
    for _ in 0..2 {
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
    }
    assert!(!frame_rows(terminal.backend().buffer())
        .last()
        .unwrap()
        .contains(&paging));
}

/// A hover answer as a server writes it, Markdown with code fences in it.
fn markdown_told(value: &str) -> yumete_core::lsp::Told {
    let message =
        serde_json::json!({"id": 3, "result": {"contents": {"kind": "markdown", "value": value}}});
    match yumete_core::lsp::read(&message.to_string(), 1) {
        yumete_core::lsp::Notice::Answer {
            told: Some(told), ..
        } => told,
        other => panic!("an answer: {other:?}"),
    }
}

/// **A server's code is drawn in its grammar's colours, in the float and
/// in the side panel**: the fence's language when it names one, the
/// page's when it names none, and the backticks round the line are not
/// drawn. A language with no grammar keeps the one ink of inline code.
#[test]
fn a_hover_s_code_is_drawn_in_its_grammar_s_colours() {
    use yumete_core::code::Token;
    use yumete_core::markdown::Kind;
    let (mut editor, _path) = editor_on_disk("a.rs", "fn one() {}\n");
    editor.execute(":keymap vim").unwrap();
    let config = Config::default();
    crate::theme::settle(&config, None);
    let ink = ink(&config);
    let types = markup_style(Kind::Token(Token::Type), ink).fg;
    let code = markup_style(Kind::Code, ink).fg;
    assert_ne!(
        types, code,
        "the two inks differ, or the test proves nothing"
    );
    let value = "```python\ndef tally(words: int) -> str\n```\n\n```\npub fn tally(words: &[String]) -> usize\n```\n\n```klingon\nbortaS bIr jablu'DI'\n```\n\nCounts the words.";
    let drawn = |editor: &yumete_core::editor::Editor| {
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        let mut seats = Seats::default();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        terminal.backend().buffer().clone()
    };

    editor.on_key(yumete_core::input::Key::Char(' '));
    editor.on_key(yumete_core::input::Key::Char('k'));
    editor.show_hover(markdown_told(value));
    assert!(editor.hover_afloat().is_some(), "afloat");
    let float = drawn(&editor);
    assert_eq!(
        word_ink(&float, "int)"),
        Some(types.unwrap()),
        "the fence's own language"
    );
    assert_eq!(
        word_ink(&float, "usize"),
        Some(types.unwrap()),
        "a bare fence is the page's language"
    );
    assert_eq!(
        word_ink(&float, "bortaS"),
        Some(code.unwrap()),
        "no grammar: inline code, as before"
    );
    let text: String = float.content().iter().map(|c| c.symbol()).collect();
    assert!(
        !text.contains("`pub") && !text.contains("usize`"),
        "the backticks are not drawn"
    );

    // `Space K`: the same answer in the side panel, a row a line.
    editor.on_key(yumete_core::input::Key::Esc);
    editor.on_key(yumete_core::input::Key::Char(' '));
    editor.on_key(yumete_core::input::Key::Char('K'));
    editor.show_hover(markdown_told(value));
    assert!(
        editor.hover_afloat().is_none(),
        "in the side panel, not afloat"
    );
    let side = drawn(&editor);
    assert_eq!(
        word_ink(&side, "int)"),
        Some(types.unwrap()),
        "side panel: the fence's own language"
    );
    assert_eq!(
        word_ink(&side, "usize"),
        Some(types.unwrap()),
        "side panel: the page's language"
    );
    assert_eq!(
        word_ink(&side, "bortaS"),
        Some(code.unwrap()),
        "side panel: inline code"
    );
}

/// **The signature float, in every language**: the label in the page's
/// grammar's colours (a language with no grammar in inline code's ink),
/// read as code — `*mut T` keeps its asterisk; the parameter being filled
/// alone on the selection's ground; the docs under it; the overload count
/// on the border; and with `[editor] signature_help_docs` off, the label
/// alone.
#[test]
fn a_signature_is_drawn_in_its_grammar_s_colours() {
    use yumete_core::code::Token;
    use yumete_core::markdown::Kind;
    let mut config = Config::default();
    crate::theme::settle(&config, None);
    let ink = ink(&config);
    // The file, its text, the label, the parameter being filled, a word
    // of the label and its grammar's token (none: no grammar).
    type Case<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str, Option<Token>);
    let cases: &[Case] = &[
        (
            "sig.rs",
            "let a = 1;\n",
            "fn push(&mut self, value: *mut T)",
            "value: *mut T",
            "fn",
            Some(Token::Keyword),
        ),
        (
            "sig.py",
            "x = 1\n",
            "def tally(words, limit=8)",
            "limit=8",
            "def",
            Some(Token::Keyword),
        ),
        (
            "sig.typ",
            "= T\n",
            "text(fill: color, body: content)",
            "body: content",
            "text",
            Some(Token::Function),
        ),
        (
            "sig.txt",
            "plain\n",
            "tally(*words, **limit)",
            "**limit",
            "tally",
            None,
        ),
    ];
    let drawn = |editor: &yumete_core::editor::Editor, config: &Config| {
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        let mut seats = Seats::default();
        terminal
            .draw(|frame| draw(frame, editor, config, no_ime(), &mut seats, None))
            .unwrap();
        terminal.backend().buffer().clone()
    };
    let row_of = |buffer: &ratatui::buffer::Buffer, word: &str| {
        (0..buffer.area.height).find(|&y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .contains(word)
        })
    };
    for &(name, page, label, active, word, token) in cases {
        let (mut editor, _path) = editor_on_disk(name, page);
        editor.execute(":keymap vim").unwrap();
        editor.on_key(yumete_core::input::Key::Char('i'));
        let at = label.find(active).unwrap();
        let from = label[..at].chars().count();
        let one = yumete_core::lsp::Signature {
            label: label.to_string(),
            active: Some((from, from + active.chars().count())),
            param_doc: Some(yumete_core::lsp::Doc {
                text: "How many at most.".into(),
                markdown: false,
            }),
            doc: Some(yumete_core::lsp::Doc {
                text: "Counts the words.\n\nMore below.".into(),
                markdown: true,
            }),
        };
        let others = yumete_core::lsp::Signature {
            label: "fn other()".into(),
            ..Default::default()
        };
        editor.show_signature(Some(yumete_core::lsp::SignatureHelp {
            all: vec![one, others.clone(), others],
            active: None,
        }));
        assert!(editor.signature_here().is_some(), "{name}: up");
        config.editor.signature_help_docs = true;
        let buffer = drawn(&editor, &config);
        let want = match token {
            Some(token) => markup_style(Kind::Token(token), ink).fg,
            None => markup_style(Kind::Code, ink).fg,
        };
        assert_eq!(
            word_ink(&buffer, word),
            want,
            "{name}: `{word}` in the grammar's ink"
        );
        let y =
            row_of(&buffer, label).unwrap_or_else(|| panic!("{name}: the label is drawn whole"));
        let on: String = (0..buffer.area.width)
            .map(|x| &buffer[(x, y)])
            .filter(|c| c.bg == ink.selection() && c.modifier.contains(Modifier::BOLD))
            .map(|c| c.symbol())
            .collect();
        assert_eq!(on, active, "{name}: the parameter being filled, alone");
        assert!(
            row_of(&buffer, "How many at most.").is_some_and(|d| d > y),
            "{name}: the parameter's docs under it"
        );
        assert!(
            row_of(&buffer, "Counts the words.").is_some(),
            "{name}: the first paragraph"
        );
        assert!(
            row_of(&buffer, "More below.").is_none(),
            "{name}: only the first paragraph"
        );
        assert!(
            row_of(&buffer, "…").is_some(),
            "{name}: and a mark that there is more, on a row of its own or after the last one"
        );
        assert!(
            row_of(&buffer, "1/3").is_some(),
            "{name}: which overload, of how many"
        );

        config.editor.signature_help_docs = false;
        let bare = drawn(&editor, &config);
        assert!(row_of(&bare, label).is_some(), "{name}: the label");
        assert!(
            row_of(&bare, "How many at most.").is_none()
                && row_of(&bare, "Counts the words.").is_none(),
            "{name}: no docs"
        );

        // `println!(`'s fallback has no signature, only words: shown
        // with the docs off too, as it is the only answer.
        editor.show_signature_from_doc("Prints to the standard output.");
        assert!(
            row_of(&drawn(&editor, &config), "Prints to the standard output.").is_some(),
            "{name}: the fallback"
        );
    }
}

#[test]
fn the_complaint_does_not_float_while_you_are_typing() {
    use yumete_core::problem::Severity;
    let (mut editor, path) = editor_on_disk("c.rs", "一\n二\n三\n四\n");
    editor.set_problems(path, "test".into(), vec![said(1, Severity::Error)]);
    editor.execute(":2").unwrap();
    let config = Config::default();

    let says = |buffer: &ratatui::buffer::Buffer| -> bool {
        (0..buffer.area.height).any(|y| row_text(buffer, y).contains(&say!("problem.error")))
    };
    assert!(
        says(&render(&editor, &config, 40, 10)),
        "Normal 模式下浮窗在"
    );

    editor.on_key(yumete_core::input::Key::Char('i'));
    let buffer = render(&editor, &config, 40, 10);
    assert!(!says(&buffer), "插入模式下不畫");
    // Warning: 但那一格還亮着——「這裏有問題」不打斷，只是不彈框。
    assert_eq!(
        buffer[(PROBLEM_COLUMN, 1)].style().bg,
        Some(ink(&config).mark()),
        "行號左邊那一格照舊"
    );
}

/// **The cell right of the mode word: seven states, five marks**, the
/// loudest first — busy, errors, warnings, notes and hints, a missing
/// server; ready-and-clean and no-server-expected are both blank.
#[test]
fn the_server_cell_says_the_loudest_of_seven_states() {
    use super::ServerCell;
    use yumete_core::problem::Severity;
    let now = std::time::Instant::now();
    // (busy, [errors, warnings, info], missing) → state.
    let cases = [
        ((Some(now), [3, 2, 1], true), ServerCell::Busy(now)),
        (
            (None, [1, 4, 2], true),
            ServerCell::Problem(Severity::Error),
        ),
        ((None, [0, 1, 5], true), ServerCell::Problem(Severity::Warn)),
        ((None, [0, 0, 1], true), ServerCell::Problem(Severity::Note)),
        ((None, [0, 0, 0], false), ServerCell::Blank),
        ((None, [0, 0, 0], true), ServerCell::Missing),
    ];
    for ((busy, counts, missing), want) in cases {
        assert_eq!(
            ServerCell::of(busy, counts, missing),
            want,
            "{busy:?} {counts:?} {missing}"
        );
    }

    let config = Config::default();
    let ink = ink(&config);
    let bar = super::status_bar_style(&config);
    let drawn = |cell| super::server_cell(cell, ink, bar);
    let busy = drawn(ServerCell::Busy(now));
    assert!(spinner::FRAMES.contains(&busy.content.as_ref()), "{busy:?}");
    assert_eq!(busy.style.fg, Some(ink.gold()));
    // The problem marks are the gutter lane's, glyph and colour alike.
    for severity in [Severity::Error, Severity::Warn, Severity::Note] {
        let lane = super::problem_cell(severity, ink, bar);
        let cell = drawn(ServerCell::Problem(severity));
        assert_eq!(
            (cell.content, cell.style),
            (lane.content, lane.style),
            "{severity:?}"
        );
    }
    assert_eq!(
        drawn(ServerCell::Problem(Severity::Error)).style.bg,
        Some(ink.mark()),
        "錯是一塊朱"
    );
    assert_eq!(drawn(ServerCell::Problem(Severity::Warn)).content, "!");
    assert_eq!(drawn(ServerCell::Problem(Severity::Note)).content, "i");
    let missing = drawn(ServerCell::Missing);
    assert_eq!(
        (missing.content.as_ref(), missing.style.fg),
        ("?", Some(ink.furniture())),
        "暗的問號"
    );
    assert_eq!(drawn(ServerCell::Blank).content, " ");
    assert_eq!(
        drawn(ServerCell::Blank).style,
        bar,
        "空的那一格就是狀態欄本身"
    );
    for cell in [
        ServerCell::Busy(now),
        ServerCell::Problem(Severity::Error),
        ServerCell::Missing,
        ServerCell::Blank,
    ] {
        assert_eq!(
            yumete_cjk::str_width(&drawn(cell).content),
            1,
            "{cell:?} 只佔一格"
        );
    }
}

/// Warning: **Each state is a shape, not only a colour**: in the
/// black-and-white theme the hues are gone and the six cells must still
/// be told apart — by their glyph, or by a ground that is not the bar's.
#[test]
fn the_server_cell_reads_without_colour() {
    use super::ServerCell;
    use yumete_core::problem::Severity;
    let theme = yumete_config::ThemeConfig::named("bw").expect("bw");
    for dark in [true, false] {
        let ink = crate::theme::Palette::of_theme(&theme, dark);
        let bar = Style::default().bg(ink.sunken()).fg(ink.text());
        let shape = |cell| {
            let span = super::server_cell(cell, ink, bar);
            let filled = span.style.bg.is_some_and(|bg| Some(bg) != bar.bg);
            let glyph = match cell {
                ServerCell::Busy(_) => "spinner".to_string(),
                _ => span.content.to_string(),
            };
            (glyph, filled)
        };
        let all = [
            ServerCell::Busy(std::time::Instant::now()),
            ServerCell::Problem(Severity::Error),
            ServerCell::Problem(Severity::Warn),
            ServerCell::Problem(Severity::Note),
            ServerCell::Missing,
            ServerCell::Blank,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(shape(*a), shape(*b), "dark={dark}: {a:?} 和 {b:?} 只差顏色");
            }
        }
    }
}

/// The cell as drawn on the status line of the window with the keys,
/// and only there: a second window's line names its file and no more.
#[test]
fn the_status_line_carries_the_server_cell_beside_the_mode() {
    use yumete_core::problem::Severity;
    let (mut editor, path) = editor_on_disk("cell.rs", "one\ntwo\nthree\n");
    editor.set_end_of_line_diagnostics(None);
    let config = Config::default();
    let ink = ink(&config);
    let cell = |editor: &Editor| {
        let buffer = render(editor, &config, 60, 8);
        let y = buffer.area.height - 2;
        (buffer[(5, y)].symbol().to_string(), buffer[(5, y)].style())
    };
    assert_eq!(cell(&editor).0, " ", "nothing to say: blank");

    editor.note_the_server_is_missing(true);
    let (glyph, style) = cell(&editor);
    assert_eq!((glyph.as_str(), style.fg), ("?", Some(ink.furniture())));
    let line = status_line(&render(&editor, &config, 60, 8));
    assert!(line.starts_with(" NOR ? cell.rs"), "{line:?}");

    editor.set_problems(path.clone(), "test".into(), vec![said(0, Severity::Note)]);
    assert_eq!(cell(&editor).0, "i", "a note outranks the missing server");
    editor.set_problems(
        path.clone(),
        "test".into(),
        vec![said(0, Severity::Hint), said(1, Severity::Warn)],
    );
    assert_eq!(cell(&editor).0, "!");
    editor.set_problems(
        path.clone(),
        "test".into(),
        vec![said(1, Severity::Warn), said(2, Severity::Error)],
    );
    let (glyph, style) = cell(&editor);
    assert_eq!(
        (glyph.as_str(), style.bg),
        (" ", Some(ink.mark())),
        "errors: a solid 朱 cell"
    );
    assert_eq!(editor.problem_counts(), [1, 1, 0]);
    editor.note_the_server_is_busy(Some(std::time::Instant::now()));
    assert!(
        spinner::FRAMES.contains(&cell(&editor).0.as_str()),
        "busy outranks everything"
    );

    // A second window: its line has the name, never the cell.
    editor.note_the_server_is_busy(None);
    editor.execute(":vsplit").unwrap();
    let buffer = render(&editor, &config, 80, 8);
    let y = buffer.area.height - 2;
    let line = row_text(&buffer, y);
    assert_eq!(
        line.matches("NOR").count(),
        1,
        "one window has the keys: {line:?}"
    );
    let mark = Some(ink.mark());
    let filled = (0..buffer.area.width)
        .filter(|&x| buffer[(x, y)].style().bg == mark)
        .count();
    assert_eq!(
        filled, 1,
        "one 朱 cell on the row, the live window's: {line:?}"
    );
}

/// **`:info`'s language-server row in plain words**: which server, and
/// running, starting, not found (with what was looked for), could not
/// start, never answered, or exited. No row where none is expected.
#[test]
fn info_says_where_the_file_stands_with_its_server() {
    use super::standing_in_words as words;
    use crate::server::{Lost, Standing};
    assert_eq!(
        words(&Standing::Unserved),
        None,
        "no server in question, no row"
    );
    assert_eq!(words(&Standing::Unsaved), Some(say!("lsp.buffer-unsaved")));
    let both = words(&Standing::Serving(vec![
        ("alpha-ls".into(), true),
        ("beta-ls".into(), false),
    ]))
    .unwrap();
    assert!(
        both.contains(&say!("file.server-ready", "alpha-ls")),
        "{both}"
    );
    assert!(
        both.contains(&say!("file.server-starting", "beta-ls")),
        "{both}"
    );
    assert_ne!(
        say!("file.server-ready", "x"),
        say!("file.server-starting", "x")
    );
    let missing = words(&Standing::NotFound("alpha-ls".into())).unwrap();
    assert_eq!(missing, say!("file.server-not-found", "alpha-ls"));
    assert!(
        missing.contains("alpha-ls"),
        "says the command it looked for: {missing}"
    );
    let failed = words(&Standing::Lost(Lost::CannotStart {
        command: "alpha-ls".into(),
        why: "denied".into(),
    }))
    .unwrap();
    assert!(
        failed.contains("alpha-ls") && failed.contains("denied"),
        "{failed}"
    );
    let mute = words(&Standing::Lost(Lost::NoAnswer("alpha-ls".into()))).unwrap();
    let exited = words(&Standing::Lost(Lost::Exited("alpha-ls".into()))).unwrap();
    assert!(mute.contains("alpha-ls") && exited.contains("alpha-ls"));
    assert_ne!(mute, exited, "two ways to go, two sentences");
}

/// The screen after the pointer has rested on `at`, and whether a hover
/// panel was drawn.
fn rested_on(
    editor: &Editor,
    ime: &ImeSession,
    size: (u16, u16),
    at: (u16, u16),
) -> (bool, String) {
    rested_on_with(editor, &Config::default(), ime, size, at)
}

/// A book with one 百科 entry, 青石渡, and a chapter that names it on
/// both its lines.
fn a_book_naming_a_place(tag: &str) -> (Editor, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("yumete-hover-text-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(
        dir.join(".yumete/wiki.md"),
        "# 地名\n## 青石渡\n河邊的一個渡口，只有一條船。\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("第一章.md"),
        "船到青石渡的時候天還沒亮。\n青石渡的船夫姓何。\n",
    )
    .unwrap();
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.open_file(dir.join("第一章.md")).unwrap();
    editor.reload_project_words();
    (editor, dir)
}

/// **One rest of the pointer on `cell`, as the loop goes through it**:
/// the delay, the question to the text, the frame. The screen, row by
/// row.
fn rest_on_the_text(
    terminal: &mut ratatui::Terminal<ratatui::backend::TestBackend>,
    editor: &Editor,
    config: &Config,
    seats: &mut Seats,
    cell: (u16, u16),
) -> Vec<String> {
    let size = terminal.size().unwrap();
    let t = std::time::Instant::now();
    seats.hover.lost_focus();
    seats.hover.moved(Some(cell), t);
    seats.hover.tick(t + std::time::Duration::from_millis(500));
    ask_the_text(
        editor,
        config,
        Some(size),
        seats,
        &mut crate::server::Servers::default(),
    );
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..size.height).map(|y| row_text(buffer, y)).collect()
}

/// **With `mouse_hover_text` on, the pointer resting on a name of the
/// 百科 shows its entry under the line**, and the cursor, the selection
/// and the status line stay as they were. Off, the same rest draws the
/// frame it drew before. Past the line's end, in the gutter and on a
/// word no entry names, nothing is asked and nothing drawn.
#[test]
fn resting_on_a_name_shows_its_entry_and_moves_nothing() {
    use ratatui::{backend::TestBackend, Terminal};
    let (editor, dir) = a_book_naming_a_place("entry");
    let config = Config::default();
    ink(&config);
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
    let size = terminal.size().unwrap();
    let mut seats = Seats::default();
    seats
        .hover
        .configure(true, std::time::Duration::from_millis(500));
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let plain: Vec<String> = (0..size.height)
        .map(|y| row_text(terminal.backend().buffer(), y))
        .collect();
    let before = (
        editor.cursor(),
        editor.selection(),
        editor.status().to_string(),
        editor.info_afloat(),
    );
    // 石, the middle of the name on the first line.
    let cell = cell_on(&editor, &config, size, &seats, 3).expect("石 is on the page");
    assert!(
        plain[cell.1 as usize].contains("船到青石渡的時候天還沒亮。"),
        "{plain:#?}"
    );

    // Off: the rest asks nothing and the frame is the one before it.
    let off = rest_on_the_text(&mut terminal, &editor, &config, &mut seats, cell);
    assert!(!seats.hover.on_screen() && seats.hover.word().is_none());
    assert_eq!(off, plain, "off, every frame is as it was");

    seats.hover.configure_text(true);
    let on = rest_on_the_text(&mut terminal, &editor, &config, &mut seats, cell);
    assert!(seats.hover.on_screen(), "the entry was drawn:\n{on:#?}");
    assert_eq!(
        seats.hover.word().map(|word| word.over.clone()),
        Some(2..5),
        "the whole name"
    );
    let said = on
        .iter()
        .position(|row| row.contains("河邊的一個渡口"))
        .unwrap_or_else(|| panic!("the entry's words: {on:#?}"));
    assert!(
        said > cell.1 as usize,
        "under the line the name is on: {on:#?}"
    );
    assert_eq!(
        on[cell.1 as usize], plain[cell.1 as usize],
        "the line itself is not covered"
    );
    assert!(
        on.iter().any(|row| row.contains("地名")),
        "its 章節 line: {on:#?}"
    );
    let after = (
        editor.cursor(),
        editor.selection(),
        editor.status().to_string(),
        editor.info_afloat(),
    );
    assert_eq!(after, before, "nothing of the editor moved");

    // A place a click would read as the name, and the pointer is not on
    // it: past the first line's end, and in the gutter of the second,
    // which opens with the name.
    let end = cell_on(&editor, &config, size, &seats, 12).expect("the 。 that ends the first line");
    let second =
        cell_on(&editor, &config, size, &seats, 14).expect("青, the head of the second line");
    assert!(second.0 > 0, "a gutter left of the text");
    // 的, which the segmenter leaves by itself and no entry names.
    let particle = cell_on(&editor, &config, size, &seats, 5).expect("的");
    for (what, at) in [
        ("past the end", (end.0 + 6, end.1)),
        ("the gutter", (0, second.1)),
        ("no entry", particle),
    ] {
        let rows = rest_on_the_text(&mut terminal, &editor, &config, &mut seats, at);
        assert!(
            !seats.hover.on_screen() && seats.hover.word().is_none(),
            "{what}"
        );
        assert_eq!(
            seats.hover.text_owed(),
            None,
            "{what}: asked once, and that is all"
        );
        assert_eq!(rows, plain, "{what}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The panel stays while the pointer moves along the word and goes
/// when it leaves it**: the word's other cells are the same place.
#[test]
fn the_entry_stays_while_the_pointer_is_on_its_word() {
    use ratatui::{backend::TestBackend, Terminal};
    let (editor, dir) = a_book_naming_a_place("word");
    let config = Config::default();
    ink(&config);
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
    let size = terminal.size().unwrap();
    let mut seats = Seats::default();
    seats
        .hover
        .configure(true, std::time::Duration::from_millis(500));
    seats.hover.configure_text(true);
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let cell = |at: usize| cell_on(&editor, &config, size, &seats, at).expect("on the page");
    let (first, last, next) = (cell(2), cell(4), cell(5));
    rest_on_the_text(&mut terminal, &editor, &config, &mut seats, first);
    assert!(seats.hover.on_screen());
    let moved = |(column, row): (u16, u16)| {
        Event::Mouse(ratatui::crossterm::event::MouseEvent {
            kind: MouseEventKind::Moved,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    let now = std::time::Instant::now();
    hear_for_the_hover(
        &editor,
        &config,
        Some(size),
        &mut seats,
        &moved(last),
        false,
        now,
    );
    assert_eq!(seats.hover.showing(), Some(first), "still the rest it was");
    assert!(seats.hover.word_said().is_some());
    hear_for_the_hover(
        &editor,
        &config,
        Some(size),
        &mut seats,
        &moved(next),
        false,
        now,
    );
    assert!(seats.hover.word().is_none(), "off the word, the panel goes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **On a 竪排 page the entry stands beside the name's 縱**, not over
/// it.
#[test]
fn on_a_vertical_page_the_entry_stands_beside_the_names_zong() {
    use ratatui::{backend::TestBackend, Terminal};
    let (mut editor, dir) = a_book_naming_a_place("zong");
    editor.set_layout(WritingLayout::Vertical);
    let config = Config::default();
    ink(&config);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let size = terminal.size().unwrap();
    let mut seats = Seats::default();
    seats
        .hover
        .configure(true, std::time::Duration::from_millis(500));
    seats.hover.configure_text(true);
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let column = |buffer: &ratatui::buffer::Buffer, x: u16| -> String {
        (0..size.height)
            .map(|y| buffer[(x, y)].symbol().to_string())
            .collect()
    };
    let cell = cell_on(&editor, &config, size, &seats, 3).expect("石 is on the page");
    let plain = column(terminal.backend().buffer(), cell.0);
    assert!(
        plain.contains("青") && plain.contains("石") && plain.contains("渡"),
        "{plain}"
    );
    let rows = rest_on_the_text(&mut terminal, &editor, &config, &mut seats, cell);
    assert!(seats.hover.on_screen(), "{rows:#?}");
    assert!(
        rows.iter().any(|row| row.contains("河邊的一個渡口")),
        "{rows:#?}"
    );
    let (from, to) = seats
        .hover
        .word()
        .and_then(|word| word.zong)
        .expect("the 縱's cells");
    assert!(from <= cell.0 && cell.0 < to);
    for x in from..to {
        let now = column(terminal.backend().buffer(), x);
        assert!(
            !now.contains('│') && !now.contains('─'),
            "the panel is not over the 縱: {now}"
        );
    }
    assert_eq!(column(terminal.backend().buffer(), cell.0), plain);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A language server's answer is drawn in the float `Space k` draws
/// it in**: under its name, Markdown set as Markdown when the server
/// said it is Markdown and to the letter when it did not, under the
/// line the name is on. With no server to ask, nothing is asked.
#[test]
fn a_servers_answer_about_the_word_under_the_pointer_is_drawn() {
    use ratatui::{backend::TestBackend, Terminal};
    use yumete_core::editor::Pointed;
    let (editor, _path) = editor_on_disk("pointed.rs", "fn four() -> u8 {\n    4\n}\n");
    let config = Config::default();
    ink(&config);
    let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
    let size = terminal.size().unwrap();
    let mut seats = Seats::default();
    seats
        .hover
        .configure(true, std::time::Duration::from_millis(500));
    seats.hover.configure_text(true);
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let cell = cell_on(&editor, &config, size, &seats, 5).expect("the u of four");
    let over = match editor.what_is_at(5) {
        Some(Pointed::Code {
            over,
            line: 0,
            utf16: 5,
            ..
        }) => over,
        other => panic!("a question for the server about the name: {other:?}"),
    };
    assert_eq!(over, 3..7, "the whole name");
    assert!(editor.what_is_at(2).is_none(), "white space asks nothing");

    // No server runs: the rest asks nothing and settles.
    let rows = rest_on_the_text(&mut terminal, &editor, &config, &mut seats, cell);
    assert!(
        !seats.hover.on_screen() && seats.hover.word().is_none(),
        "{rows:#?}"
    );

    // The answer, as the loop hands it over.
    let mut drawn = |markdown: bool| {
        let t = std::time::Instant::now();
        seats.hover.lost_focus();
        seats.hover.moved(Some(cell), t);
        seats.hover.tick(t + std::time::Duration::from_millis(500));
        seats.hover.text_waits(crate::hover::Word {
            over: over.clone(),
            zong: None,
        });
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        assert!(
            !seats.hover.on_screen(),
            "nothing while the server has not answered"
        );
        let text =
            "```rust\nfn four() -> u8\n```\n\nAlways **four**, whatever is asked.".to_string();
        assert!(seats.hover.text_answered(Some(yumete_core::lsp::Told {
            text,
            markdown,
            ..Default::default()
        })));
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        assert!(seats.hover.on_screen());
        terminal.backend().buffer().clone()
    };
    let marked = drawn(true);
    let rows: Vec<String> = (0..size.height).map(|y| row_text(&marked, y)).collect();
    assert!(
        rows[cell.1 as usize].contains("fn four() -> u8 {"),
        "the line is not covered: {rows:#?}"
    );
    let title = yumete_core::messages::say(Info::Docs.tag(), &[]);
    let head = rows
        .iter()
        .position(|row| row.contains(&title))
        .unwrap_or_else(|| panic!("{title}: {rows:#?}"));
    assert!(head > cell.1 as usize, "under the line: {rows:#?}");
    // The emphasis is ink in the one and only asterisks in the other.
    let plain = drawn(false);
    let emphasis = |buffer: &ratatui::buffer::Buffer| {
        let y = (0..size.height)
            .find(|&y| row_text(buffer, y).contains("Always"))
            .expect("the sentence");
        let x = (0..size.width - 1)
            .find(|&x| buffer[(x, y)].symbol() == "f" && buffer[(x + 1, y)].symbol() == "o")
            .expect("four");
        (buffer[(x, y)].style(), row_text(buffer, y))
    };
    let ((set, _), (literal, row)) = (emphasis(&marked), emphasis(&plain));
    assert!(row.contains("**four**"), "{row:?}");
    assert_ne!(set, literal, "Markdown is set as Markdown");
    assert_eq!(editor.hover_here(), None, "`Space k` has not been answered");
}

/// **Resting on a change bar brings up what its lines said before the
/// change**; an added line had nothing before it, and says nothing.
#[test]
fn resting_on_a_change_bar_shows_the_text_before_it() {
    let mut editor = editor_with("one\ntwo\nthree\nfour");
    editor.on_key(Key::Esc);
    with_diff(
        &mut editor,
        "@@ -1,0 +2,1 @@\n+two\n@@ -3 +3 @@\n-the old third line\n+three\n",
    );
    let bar = bar_column(&editor, &Config::default());
    let (shown, screen) = rested_on(&editor, no_ime(), (60, 12), (bar, 2));
    assert!(shown, "a panel on the changed line's bar:\n{screen}");
    assert!(screen.contains("the old third line"), "{screen}");
    assert!(
        screen.contains(&yumete_core::say!("hover.change-was")),
        "{screen}"
    );
    let (shown, screen) = rested_on(&editor, no_ime(), (60, 12), (bar, 1));
    assert!(!shown, "an added line has no old text:\n{screen}");
    let (shown, _) = rested_on(&editor, no_ime(), (60, 12), (bar, 0));
    assert!(!shown, "an unchanged line has no bar");
}

/// **Resting on a vertical page's change bar brings up the same panel**:
/// the bar is the row under the numbers, across both cells of the 縱.
#[test]
fn resting_on_a_vertical_change_bar_shows_the_text_before_it() {
    let mut editor = editor_with("春江\n潮水\n明月");
    let mut config = vertical_config();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    with_diff(
        &mut editor,
        "@@ -2 +2 @@\n-an older second line\n+潮水\n@@ -3,0 +3,1 @@\n+明月\n",
    );
    let (w, h) = (30u16, 12u16);
    let buffer = render_vertical(&mut editor, &config, w, h);
    let lane = vertical::number_rows(LineNumbers::Absolute, 3);
    let azure = Some(ink(&config).vcs(crate::theme::Accent::Azure));
    assert_eq!(buffer[(26, lane)].style().bg, azure, "the second 縱's bar");
    for x in [26, 27] {
        let (shown, screen) = rested_on_with(&editor, &config, no_ime(), (w, h), (x, lane));
        assert!(shown, "a panel on the changed 縱's bar at {x}:\n{screen}");
        assert!(screen.contains("an older second line"), "{screen}");
        assert!(
            screen.contains(&yumete_core::say!("hover.change-was")),
            "{screen}"
        );
    }
    let (shown, screen) = rested_on_with(&editor, &config, no_ime(), (w, h), (24, lane));
    assert!(!shown, "an added 縱 has no old text:\n{screen}");
    let (shown, _) = rested_on_with(&editor, &config, no_ime(), (w, h), (28, lane));
    assert!(!shown, "an unchanged 縱 has no bar");
}

/// **Resting on the status line's input-method cell names the scheme**
/// when the window was too narrow for the cell to.
#[test]
fn resting_on_the_input_method_cell_names_the_scheme() {
    let mut editor = editor_with("one");
    editor.on_key(Key::Esc);
    let ime = ImeSession::from_table_text(Scheme::LINGMING, "a 甲\n");
    let name = ime.scheme_name().to_string();
    let bare = yumete_core::say!("ime.chinese-tag-bare");
    let h = 8u16;
    // The widest window whose status line has had to drop the name.
    let (w, y, x) = (16u16..80)
        .rev()
        .find_map(|w| {
            let (_, screen) = rested_on(&editor, &ime, (w, h), (0, 0));
            screen.lines().enumerate().find_map(|(y, row)| {
                let at = row.find(&bare)?;
                (!row.contains(&name))
                    .then(|| (w, y as u16, yumete_cjk::str_width(&row[..at]) as u16))
            })
        })
        .expect("a width that cuts the scheme's name");
    let (shown, screen) = rested_on(&editor, &ime, (w, h), (x + 1, y));
    assert!(shown, "a panel over the cell:\n{screen}");
    assert!(screen.contains(&name), "the scheme's name:\n{screen}");
    let (shown, _) = rested_on(&editor, &ime, (w, h), (0, 0));
    assert!(!shown, "the text has no panel");
}

#[test]
fn wrapping_a_panel_keeps_ascii_words_whole() {
    let lines = wrap_to("存不下第 1204 行第 17 列的字 at line 1204, column 17", 14);
    for line in &lines {
        assert!(!line.starts_with(' '), "{lines:?}");
    }
    let joined = lines.join("|");
    assert!(joined.contains("1204"), "a number is never cut: {lines:?}");
    assert!(
        !joined.contains("12|04") && !joined.contains("colu|mn"),
        "{lines:?}"
    );
}

/// **A path longer than a panel is wide is wrapped, never cut**: the body
/// of the central window is where a path that must be read whole is said
/// (where the one copy of a file's old text is), on as many rows as it
/// takes.
#[test]
fn wrapping_a_panel_keeps_a_long_path_whole() {
    let at = "/home/heron/.local/share/yumete/drafts/.tide.md.4321-1796785608424526000.yumete-tmp";
    let said = yumete_core::say!("buffer.in-place-lost", at);
    for width in [16, 40, 56] {
        let lines = wrap_to(&said, width);
        assert!(
            lines.iter().all(|l| yumete_cjk::str_width(l) <= width),
            "{width}: {lines:?}"
        );
        assert!(lines.concat().contains(at), "{width}: {lines:?}");
    }
}

/// #286: a panel places itself from its own width, so its left edge lands
/// on an odd column for half of all terminal widths — and over 漢字 prose
/// that is the second cell of somebody's character. The whole left wall
/// (`╭`, every `│`, `╰`) was computed, stored, and never emitted; the
/// reader saw the prose behind it showing through the gap.
#[test]
fn no_panel_wall_stands_in_the_second_half_of_a_漢字() {
    // Every row full of 漢字 — a page with blank rows under the panel
    // cannot show the fault, because there is no glyph to straddle.
    let line = "春夏秋冬花開花落又一年，江水東流不復回。".repeat(8);
    let prose = vec![line; 24].join("\n");
    let config = Config::default();
    // **Look for the corner that is missing, not for the one that is
    // wrong.** A wall written into the second half of a 漢字 never reaches
    // the terminal at all — `render_with` returns the backend's buffer,
    // which ratatui fills through `Buffer::diff`, and `diff` skips whatever
    // a wide glyph covers. So the broken frame holds no wall to inspect:
    // the only trace is a right corner whose left corner never arrived.
    // Warning: **一份稿子，四十個寬度**，編輯器只建一次。`editor_with` 是**一個鍵
    // 一個鍵**把稿子打進去的：每個寬度重建一次是 24 行 × 160 字 × 40 趟 ＝ 十五萬
    // 次按鍵。稿子與光標跟寬度無關，畫一幀也不動編輯器
    // （`render_with` 拿的是 `&Editor`），所以建一次就夠。
    let mut editor = editor_with(&prose);
    // 出廠是 `full`; the panel under test is `t`'s.
    editor.set_hud(Hud::Basic);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('t'));
    for width in 70..110u16 {
        let buffer = render_with(&editor, &config, no_ime(), width, 16);
        let mut tops = 0;
        let mut bottoms = 0;
        for y in 0..buffer.area.height {
            let row: Vec<&str> = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            let has = |s: &str| row.contains(&s);
            if has("╮") || has("┐") {
                tops += 1;
                assert!(
                    has("╭") || has("┌"),
                    "width {width}, row {y}: the panel's top-right corner is \
                     on the page and its top-left corner is not"
                );
            }
            if has("╯") || has("┘") {
                bottoms += 1;
                assert!(
                    has("╰") || has("└"),
                    "width {width}, row {y}: the panel's bottom-right corner \
                     is on the page and its bottom-left corner is not"
                );
            }
        }
        assert!(
            tops == 1 && bottoms == 1,
            "width {width}: expected exactly one panel on the page, \
             found {tops} top edges and {bottoms} bottom edges"
        );
    }
}

#[test]
fn a_panel_cuts_back_the_wide_glyph_on_its_left_edge() {
    use ratatui::layout::Rect;
    let mut buffer = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 10, 3));
    buffer[(2, 1)].set_symbol("漢");
    vertical::clear_wide_left_edge(&mut buffer, Rect::new(3, 0, 5, 3));
    assert_eq!(
        buffer[(2, 1)].symbol(),
        " ",
        "the intruding half is cut back"
    );
}

/// #294, the first slice of #299: a note **takes no rows off the page**.
///
/// A full-width four-row band along the bottom would be a wrong price
/// twice over: one short paragraph leaves most of that width blank, and
/// the four rows come off the manuscript whether the note fills them or
/// not. It floats, in the same panel every other pop-up is, so the page
/// keeps every row it had and the note merely stands over one corner of
/// it.
#[test]
fn a_note_floats_in_a_panel_and_takes_no_rows_off_the_page() {
    let mut body: Vec<String> = (1..=14)
        .map(|i| format!("第 {i} 段。那一年的雨下得久，他站在門口。"))
        .collect();
    body[1] = format!("末段的雨停了一次[^1]，{}", body[1]);
    let text = format!(
        "[^1]: 舊城的屋簷極寬，一到雨季，簷下就成了另一條街。\n\n{}",
        body.join("\n")
    );
    let config = Config::default();
    let mut editor = editor_with(&text);
    // 出廠是 `full`; this one reads the page's own rows.
    editor.set_hud(Hud::Basic);

    // Two rows down and onto the reference, which opens the panel by
    // itself — a footnote is not a table row, so it needs no `t i`.
    let quiet = render(&editor, &config, 70, 20);
    for _ in 0..3 {
        editor.on_key(Key::Char('j'));
    }
    editor.on_key(Key::Char('f'));
    editor.on_key(Key::Char('^'));
    let shown = render(&editor, &config, 70, 20);

    let rows = |b: &ratatui::buffer::Buffer| -> Vec<String> {
        (0..b.area.height).map(|y| row_text(b, y)).collect()
    };
    let page = rows(&shown);
    assert!(
        page.iter().any(|r| r.contains("舊城的屋簷極寬")),
        "the note is on the page: {page:?}"
    );
    assert!(
        page.iter().any(|r| r.contains('│')),
        "and it is in a ring, not a band: {page:?}"
    );
    // Its name in its own border, and where it is written said quietly on
    // the bottom edge.
    assert!(page.iter().any(|r| r.contains("[^1]")), "{page:?}");
    assert!(page.iter().any(|r| r.contains("第 1 行")), "{page:?}");

    // **The page kept its rows.** The panel stands over the bottom-right
    // corner, so the left of those same rows still holds the manuscript it
    // held before — a band would have blanked them to the full width.
    let before = rows(&quiet);
    for y in (shown.area.height - 6)..(shown.area.height - 3) {
        let cut = |r: &String| r.chars().take(8).collect::<String>();
        assert_eq!(
            cut(&before[y as usize]),
            cut(&page[y as usize]),
            "row {y} lost its manuscript to the note"
        );
    }
}

/// #294: 橫排 the panel **keeps to the right** and moves only up and down.
/// We always write from left to right, so the line start can always be
/// visible — so what it may cover is the tail of the lines it sits on,
/// and it flips up only when it would otherwise sit on the caret itself.
#[test]
fn the_note_panel_keeps_right_and_flips_up_only_to_get_off_the_caret() {
    let mut config = Config::default();
    // The rows below are counted at the old default of three.
    config.editor.scrolloff = 3;
    // Where the panel's top-left corner landed, and how the page reads.
    let corner = |editor: &Editor| -> ((u16, u16), Vec<String>) {
        let b = render(editor, &config, 70, 20);
        let page: Vec<String> = (0..b.area.height).map(|y| row_text(&b, y)).collect();
        let at = (0..b.area.height)
            .flat_map(|y| (0..b.area.width).map(move |x| (x, y)))
            .find(|&(x, y)| b[(x, y)].symbol() == "\u{256d}" || b[(x, y)].symbol() == "\u{250c}");
        (
            at.unwrap_or_else(|| panic!("no panel on the page: {page:?}")),
            page,
        )
    };
    // A manuscript whose reference sits on line `mark` of `lines` body
    // rows, with the caret standing on it. The note is two rows long at
    // this width — see the flip below for why that matters.
    let note = |lines: usize, mark: usize, pad: usize| -> Editor {
        let mut body: Vec<String> = (1..=lines)
            .map(|i| format!("第 {i} 段。那一年的雨下得久，他站在門口。"))
            .collect();
        // `pad` pushes the marker right, which is what decides whether the
        // caret ends up under the panel's own columns.
        body[mark] = format!("{}末段的雨停了一次[^1]，{}", "雨".repeat(pad), body[mark]);
        let text = format!(
            "[^1]: 舊城的屋簷極寬，一到雨季，簷下就成了另一條街，走過去要低頭。\n\n{}",
            body.join("\n")
        );
        let mut editor = editor_with(&text);
        // 出廠是 `full`; this one reads the page's own rows.
        editor.set_hud(Hud::Basic);
        for _ in 0..(mark + 2) {
            editor.on_key(Key::Char('j'));
        }
        editor.on_key(Key::Char('f'));
        editor.on_key(Key::Char('^'));
        editor
    };

    let flush_right = |page: &[String], y: u16| {
        page[y as usize].ends_with('\u{256e}') || page[y as usize].ends_with('\u{2510}')
    };

    // Caret high on the page and hard left: the panel goes low and right.
    // 「Right」 is its **far** edge against the page's — a narrow panel's
    // left corner is nowhere near the middle of the screen.
    let ((x, y), page) = corner(&note(40, 0, 0));
    assert!(x > 0, "panel should be off the left wall: {x}, {page:?}");
    assert!(
        flush_right(&page, y),
        "panel should be flush right: {page:?}"
    );
    assert!(y > 20 / 2, "panel should be low: {y}, {page:?}");

    // **Caret low but still at the start of its line: the panel stays
    // low.** A rule that read 「is the caret in these rows」 would flip to
    // the top here — but the panel stands in the right of the page and the
    // caret is nowhere near it, so the flip would buy nothing and move the
    // panel for no reason.
    let ((_, y), page) = corner(&note(40, 15, 0));
    assert!(y > 20 / 2, "panel should have stayed low: {y}, {page:?}");
    assert!(flush_right(&page, y), "and still flush right: {page:?}");

    // Caret low **and pushed into the panel's own columns**: now it is
    // genuinely in the way, so the panel flips to the top — and keeps to
    // the right, because that side never moves 橫排.
    let ((_, y), page) = corner(&note(40, 15, 14));
    assert_eq!(y, 0, "panel should have flipped to the top: {page:?}");
    assert!(flush_right(&page, y), "and still flush right: {page:?}");
}

/// **A long note keeps every character it draws**.
///
/// Warning: the body is wrapped to the box's inner width, not the room's full
/// width; otherwise each row is two cells too long and `put_text` stops at
/// the border: 「百廢具興」 with no 「。」. One 漢字 eaten per row, silently,
/// and only on entries long enough to reach the cap.
#[test]
fn a_note_wide_enough_to_be_capped_loses_no_character() {
    let config = Config::default();
    let long: String = "慶曆四年春，滕子京謫守巴陵郡，越明年，政通人和，百廢具興。"
        .chars()
        .cycle()
        .take(200)
        .collect();
    let area = Rect::new(0, 0, 100, 30);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    crate::theme::settle(&config, None);
    terminal
        .draw(|frame| {
            panel::draw(
                frame,
                &config,
                area,
                28,
                crate::chrome::Spot::cell((10, 2)),
                false,
                &panel::Panel {
                    stand: panel::Stand::Corner,
                    accent: None,
                    reading: false,
                    scroll: 0,
                    title: "岳陽樓".into(),
                    lede: None,
                    entry: false,
                    body: panel::Body::Prose(long.clone()),
                    tag: None,
                    which: None,
                    typing: false,
                    marked: false,
                    vertical_text: false,
                    code: Vec::new(),
                },
            );
        })
        .unwrap();
    let drawn = buffer_to_text(terminal.backend().buffer());
    // Every character of the source is on the screen, in order, once the
    // rows are joined — nothing fell off the right-hand edge.
    let joined: String = drawn
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '│')
        .collect();
    let mut at = 0usize;
    let hay: Vec<char> = joined.chars().collect();
    for want in long.chars().take(60) {
        let found = hay[at..].iter().position(|&c| c == want);
        assert!(found.is_some(), "「{want}」 was eaten: {drawn}");
        at += found.unwrap() + 1;
    }
}

/// **One float at a time** — a `:` menu beats a half-pressed
/// sequence, which beats the note the cursor is standing on. Typing a
/// command makes a 百科 entry go away.
#[test]
fn only_one_thing_floats_over_the_page_at_a_time() {
    let config = Config::default();
    // Warning: **Wide rings only.** The HUD beside the caret is a ring too —
    // two cells of what has been typed so far — and it is not a panel;
    // counting it made 「one float」 read as two.
    let rings = |editor: &Editor| {
        let buffer = render_with(editor, &config, no_ime(), 80, 24);
        (0..buffer.area.height)
            .filter(|&y| {
                let corner =
                    (0..buffer.area.width).any(|x| matches!(buffer[(x, y)].symbol(), "╭" | "┌"));
                let wide = (0..buffer.area.width)
                    .filter(|&x| buffer[(x, y)].symbol() == "─")
                    .count()
                    >= 10;
                corner && wide
            })
            .count()
    };

    // A half-pressed `空格` draws its key table…
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(' '));
    assert_eq!(rings(&editor), 1, "the key table, and nothing else");

    // …and a `:` line draws the command menu instead of it. Two rings
    // would be two things wanting the same corner.
    let mut editor = editor_with("那年冬天");
    editor.on_key(Key::Char(':'));
    assert_eq!(rings(&editor), 1, "the command menu, alone");
}

/// The trust question about a program of a project in `folder`.
fn asked_about(folder: &str) -> Editor {
    let mut editor = editor_with("reed\nheron\n");
    assert!(editor.ask_about_a_project_program(
        "wren-server",
        ".venv/bin/wren-server",
        std::path::Path::new(folder),
        folder,
        || false,
        true,
    ));
    editor
}

/// **A folder whose name holds spaces is shortened in the middle**, as any
/// path is: the question's `y` row keeps the folder's own name, which is
/// what tells one project from another.
#[test]
fn a_folder_with_spaces_in_its_name_keeps_its_last_name_in_the_question() {
    let config = Config::default();
    let folder = "~/Writing Desk/Drafts of the Year/A River Book";
    let editor = asked_about(folder);
    let screen = buffer_to_text(&render(&editor, &config, 44, 20));
    let row = screen
        .lines()
        .find(|row| row.contains("y  "))
        .unwrap_or_else(|| panic!("no y row:\n{screen}"));
    assert!(
        row.contains("A River Book"),
        "the folder's own name:\n{screen}"
    );
    assert!(
        row.contains("~/") && row.contains('…'),
        "cut in the middle:\n{screen}"
    );
    // Wide enough, it is whole.
    let screen = buffer_to_text(&render(&editor, &config, 100, 20));
    assert!(screen.contains(folder), "{screen}");
}

/// **A short window still says which program and where**: the question
/// may take the whole window, the status line included, since the editor
/// is stopped behind it. In a window with no room for its choices a line
/// on the bottom row says a question is waiting and what `Esc` does.
#[test]
fn the_trust_question_in_a_short_window_names_the_program_and_its_place() {
    let config = Config::default();
    let editor = asked_about("~/river-book");
    let choices = ["y  ", "n  ", "x  "];
    for h in [20u16, 10, 9, 8, 7] {
        let screen = buffer_to_text(&render(&editor, &config, 80, h));
        assert!(
            screen.contains("wren-server") && screen.contains(".venv/bin/wren-server"),
            "the program and its place at {h} rows:\n{screen}"
        );
        for key in choices {
            assert!(screen.contains(key), "{key:?} at {h} rows:\n{screen}");
        }
        assert!(crate::question::was_drawn(), "drawn at {h} rows");
    }
    // Five rows hold the choices and nothing else.
    let screen = buffer_to_text(&render(&editor, &config, 80, 5));
    assert!(choices.iter().all(|key| screen.contains(key)), "{screen}");
    assert!(crate::question::was_drawn());
    // Fewer hold no question: the bottom row says one is waiting.
    for h in [4u16, 3, 2] {
        let buffer = render(&editor, &config, 80, h);
        let screen = buffer_to_text(&buffer);
        assert!(!crate::question::was_drawn(), "not drawn at {h} rows");
        assert!(
            row_text(&buffer, h - 1).contains(&say!("ui.question-no-room")),
            "the bottom row says so at {h} rows:\n{screen}"
        );
    }
    // Too narrow for the walls is the same.
    let buffer = render(&editor, &config, 10, 20);
    assert!(!crate::question::was_drawn());
    assert!(
        !row_text(&buffer, 19).trim().is_empty(),
        "something is said"
    );
}
