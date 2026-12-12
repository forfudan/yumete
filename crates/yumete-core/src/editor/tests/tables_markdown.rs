//! Markdown pipe tables: squared up on the page, the table keys, and typing
//! inside a cell.

use super::*;

/// **A `|` table still refuses a line break**: a row of one *is* a line, and
/// there is no quoting to lean on.
#[test]
fn a_pipe_table_takes_no_line_break_in_a_cell() {
    let mut ed = typed("| 名 | 數 |\n| --- | --- |\n| 甲 | 12 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    let before = ed.current_buffer().text();
    press(&mut ed, "i");
    ed.on_key(Key::Enter);
    assert_eq!(ed.status(), say!("table.enter-makes-no-newline"));
    assert_eq!(ed.current_buffer().text(), before);
}

/// **A table can be emptied of rows, and then it has no cell**: zero rows is
/// a legitimate state, with no cell to edit.
///
/// For a header with nothing under it, the whole-file branch of
/// [`Editor::table_row_span_at`] must not hand back an inverted pair, or the
/// grid's scroll clamp turns it into line 0: the header is **drawn a second
/// time as row 1**, `i` writes a one-column record under a three-column
/// schema, and `d`/`y` speak about a cell that is not there. The caret must
/// not stand on `ropey`'s trailing empty line either (#384), or `␣t r` and `o`
/// open their row *under* it and write a blank line into the file, and `␣t H`
/// — the one way to edit the column names — leaves the caret off the row it
/// has just made editable.
///
/// This is the one place `scripts/table_keys.py` cannot put a cursor.
#[test]
fn a_table_emptied_of_rows_has_no_cell_and_keeps_its_header() {
    let dir = tmp().join(format!("yumete-rowless-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("g.csv");
    std::fs::write(&csv, "名,值,尾\n一,平常,A\n").unwrap();
    // Every case starts from a table one `␣t d` past its last row.
    let empty = || {
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        press(&mut ed, " td");
        assert_eq!(ed.current_buffer().text(), "名,值,尾\n", "{}", ed.status());
        ed
    };

    let ed = empty();
    assert_eq!(ed.table_row_span(), None, "a header is not a row");
    assert!(ed.table_is_rowless(), "{}", ed.status());
    assert!(ed.grid_has_the_pane(), "the window still shows this table");
    // On the header line, not on the trailing one the file's newline makes.
    assert_eq!(ed.cursor_line(), 0, "{}", ed.status());

    // The keys that mean 「this cell」 say so, and the whole sequence a reader
    // would type changes nothing — the 山 after a refused `i` is an unbound
    // key, which clears the sentence, so the two are asked separately.
    for key in ["i", "a", "c", "x", "d", "y"] {
        let mut ed = empty();
        press(&mut ed, key);
        assert_eq!(ed.status(), say!("table.no-rows"), "{key}");
    }
    for keys in ["i山", "a山", "c山", "x", "d", "y"] {
        let mut ed = empty();
        press(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert_eq!(ed.current_buffer().text(), "名,值,尾\n", "{keys}");
    }
    // And from inside the cell layer: `Enter` crosses into a cell that is not
    // there, so `i` has no one-column record to write.
    let mut ed = empty();
    ed.on_key(Key::Enter);
    press(&mut ed, "i山");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "名,值,尾\n", "{}", ed.status());

    // The keys that open a row still do, with the schema's own columns in it
    // — and with no blank line in front of it.
    for keys in [" tr山", " tR山", "o山", "O山"] {
        let mut ed = empty();
        press(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert_eq!(
            ed.current_buffer().text(),
            "名,值,尾\n山,,\n",
            "{keys}: {}",
            ed.status()
        );
    }

    // 「剪什麼就放回什麼」 holds here too: `␣t d` yanked that record.
    for keys in ["p", "P", "R"] {
        let mut ed = empty();
        press(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().text(),
            "名,值,尾\n一,平常,A\n",
            "{keys}: {}",
            ed.status()
        );
    }

    // `␣t H` is the way to edit the column names: row one becomes data, and
    // the caret has to land on it for `c` to have a cell to change.
    let mut ed = empty();
    press(&mut ed, " tH");
    assert_eq!(ed.cursor_line(), 0, "{}", ed.status());
    press(&mut ed, "c新");
    ed.on_key(Key::Esc);
    press(&mut ed, " tH");
    assert_eq!(ed.current_buffer().text(), "新,值,尾\n", "{}", ed.status());
    assert!(ed.table_is_rowless(), "still a header and nothing under it");

    // **And a file that was a header to begin with**, which is what `:w` on a
    // table nobody has typed a row into leaves on disk. Entering must not land
    // the caret on `ropey`'s trailing empty line, one below the header, or
    // every row-opener writes its blank line into the file first.
    let bare = dir.join("h.csv");
    std::fs::write(&bare, "名,值,尾\n").unwrap();
    for keys in ["o山", "O山", " tr山", " tR山"] {
        let mut ed = Editor::new();
        ed.open_file(&bare).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        assert!(ed.table_is_rowless(), "{keys}: {}", ed.status());
        assert_eq!(ed.cursor_line(), 0, "{keys}: on the header, not below it");
        press(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert_eq!(
            ed.current_buffer().text(),
            "名,值,尾\n山,,\n",
            "{keys}: {}",
            ed.status()
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_cell_pasted_into_a_pipe_table_keeps_its_backslashes() {
    // `\|` is the escape, so a backslash is doubled with it: a cell whose
    // own text is `C:\` written as `C:\` would read back as an escape
    // waiting for the pipe that follows. Replacing the pipe alone is
    // `escape`'s job and half of it.
    let mut ed = typed("| 字 | 註 |\n| -- | -- |\n| 永 | 水 |\n");
    ed.execute(":3").unwrap();
    ed.enter_table();
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    press(&mut ed, "l");
    ed.store("註\nC:\\ 與 |\n".to_string());
    press(&mut ed, " tv");
    // Written escaped…
    assert!(
        ed.current_buffer().text().contains(r"C:\\ 與 \|"),
        "{}",
        ed.current_buffer().text()
    );
    // …and read back as itself.
    assert_eq!(
        crate::mdtable::unescape(ed.cell_text(2, 1).trim()),
        r"C:\ 與 |"
    );
}

// ---- Tables squared up on the page (Feature #212) ---------------------

/// The width of one line **as the page draws it**: what is left after
/// 所見即所得 has taken its markup off, plus the padding drawn back on.
fn drawn_width(ed: &Editor, line: usize) -> usize {
    let text = ed.line_text(line).unwrap_or_default();
    let chars: Vec<char> = text.trim_end_matches(['\n', '\r']).chars().collect();
    let hidden = ed.hidden_on_line(line);
    let visible: usize = (0..chars.len())
        .filter(|at| !hidden.iter().any(|&(a, b)| (a..b).contains(at)))
        .map(|at| yumete_cjk::char_width(chars[at]))
        .sum();
    let drawn: usize = ed
        .drawn_on_line(line)
        .iter()
        .map(|(_, text)| text.chars().map(yumete_cjk::char_width).sum::<usize>())
        .sum();
    visible + drawn
}

/// #212: a table nobody has formatted is drawn as a table anyway.
#[test]
fn a_table_is_squared_up_on_the_page_and_not_in_the_file() {
    const TEXT: &str = "|甲|乙|\n|---|---|\n|一二三|四|\n";
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(TEXT));
    assert!(!ed.drawn_on_line(0).is_empty(), "the header is padded");
    let widths: Vec<usize> = (0..3).map(|l| drawn_width(&ed, l)).collect();
    assert_eq!(widths[0], widths[1], "{widths:?}");
    assert_eq!(widths[1], widths[2], "{widths:?}");
    // …and the file is exactly what was typed.
    assert_eq!(ed.current_buffer().text(), TEXT);
    assert!(!ed.current_buffer().is_modified());
}

/// #212: the ragged page the *file* cannot fix.
///
/// This table is padded perfectly in the source — every other reader of it
/// sees straight pipes. 所見即所得 then takes six columns off one row and
/// none off the next, and the page is ragged however the file is written.
#[test]
fn the_padding_makes_up_for_what_所見即所得_took() {
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(
        "| 方案 | 說明                 |\n| ---- | -------------------- |\n| 光華 | `宇浩`系列的**基礎** |\n| 星陳 | 大字集               |\n",
    ));
    // With the markup on the page the file is already square, so nothing
    // is drawn: the padding is not a second opinion about a formatted
    // table.
    ed.execute("render basic").unwrap();
    let source: Vec<usize> = (0..4).map(|l| drawn_width(&ed, l)).collect();
    assert!(source.iter().all(|w| *w == source[0]), "{source:?}");
    assert!(ed.drawn_on_line(2).is_empty(), "{:?}", ed.drawn_on_line(2));

    ed.execute("render full").unwrap();
    // Off the marked-up row: the construct the cursor is in is never
    // hidden, which is the one row that would not be short.
    press(&mut ed, "G");
    let widths: Vec<usize> = (0..4).map(|l| drawn_width(&ed, l)).collect();
    assert!(widths.iter().all(|w| *w == widths[0]), "{widths:?}");
    // Six columns of markup came off that one row — `` ` `` twice and
    // `**` twice — and six columns of padding went back on. Only there:
    // the rows that lost nothing are still exactly the file.
    assert_eq!(
        ed.drawn_on_line(2)
            .iter()
            .map(|(_, text)| text.chars().count())
            .sum::<usize>(),
        6,
        "{:?}",
        ed.drawn_on_line(2)
    );
    assert!(ed.drawn_on_line(3).is_empty(), "{:?}", ed.drawn_on_line(3));
}

/// #212: every table in the document, not only the one the cursor is in.
#[test]
fn every_table_on_the_page_is_squared_up_not_only_the_cursors() {
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(
        "|甲|乙|\n|---|---|\n|一二三|四|\n\n中間一段散文。\n\n|丙|丁|\n|---|---|\n|五六七|八|\n",
    ));
    press(&mut ed, "gg");
    for table in [0, 6] {
        let widths: Vec<usize> = (table..table + 3).map(|l| drawn_width(&ed, l)).collect();
        assert_eq!(widths[0], widths[1], "table at {table}: {widths:?}");
        assert_eq!(widths[1], widths[2], "table at {table}: {widths:?}");
    }
    assert!(ed.drawn_on_line(4).is_empty(), "prose is not a table");
}

/// #212: a table in a fence is writing *about* a table.
#[test]
fn a_quoted_table_is_not_padded() {
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(
        "```\n|甲|乙|\n|---|---|\n|一二三|四|\n```\n",
    ));
    for line in 1..4 {
        assert!(ed.drawn_on_line(line).is_empty(), "line {line}");
    }
}

/// **Where the walls of each 縱 of a turned row stand**, as slot indices —
/// the page the editor itself lays out, at a room of `room` slots.
fn turned_walls(ed: &Editor, line: usize, room: usize) -> Vec<Vec<usize>> {
    let hidden = |l: usize| ed.markup_hidden_on_line(l);
    let folded = |l: usize| ed.line_is_folded(l);
    let drawn = |l: usize| ed.drawn_runs_on_line(l);
    let turned = |l: usize| ed.line_is_table_row(l);
    let grid = ed
        .grid_with(&hidden, &folded, &drawn, &turned)
        .with_zong_len(room);
    let rope = ed.current_buffer().rope();
    let count = crate::zong::zong_count_in_line(rope, line, grid);
    crate::zong::zongs_from(
        rope,
        crate::zong::Anchor {
            line,
            index_in_line: 0,
        },
        grid,
        count,
    )
    .iter()
    .map(|z| {
        let slots = crate::zong::zong_slots(rope, z, grid);
        slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.text == "|")
            .map(|(i, _)| i)
            .collect()
    })
    .collect()
}

/// Each 縱 of a turned row as the slots it draws — what the page shows of it.
fn turned_picture(ed: &Editor, line: usize, room: usize) -> Vec<String> {
    let hidden = |l: usize| ed.markup_hidden_on_line(l);
    let folded = |l: usize| ed.line_is_folded(l);
    let drawn = |l: usize| ed.drawn_runs_on_line(l);
    let turned = |l: usize| ed.line_is_table_row(l);
    let grid = ed
        .grid_with(&hidden, &folded, &drawn, &turned)
        .with_zong_len(room);
    let rope = ed.current_buffer().rope();
    let count = crate::zong::zong_count_in_line(rope, line, grid);
    crate::zong::zongs_from(
        rope,
        crate::zong::Anchor {
            line,
            index_in_line: 0,
        },
        grid,
        count,
    )
    .iter()
    .map(|z| {
        crate::zong::zong_slots(rope, z, grid)
            .iter()
            .map(|s| s.text.clone())
            .collect()
    })
    .collect()
}

/// **A turned table is measured whole**, wherever the page is: a 竪排 screen
/// holds far more lines than it is tall, and a window of rows counted from
/// the top of the page would measure a table forty lines down by its header
/// alone. The bands are the table's, so the page's place does not enter
/// into them.
#[test]
fn a_vertical_table_is_measured_whole_wherever_the_page_is() {
    let mut text = String::new();
    for i in 0..40 {
        text.push_str(&format!("第{i}段閒話，把表格推到頁面左邊去。\n"));
    }
    text.push_str("|甲|乙|\n|---|---|\n|一二三|四|\n|五|六七八|\n");
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(&text));
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Markdown);
    ed.set_layout(Layout::Vertical);
    ed.set_page(24, 60);
    let page = |ed: &Editor| {
        (40..44)
            .map(|line| turned_walls(ed, line, 24))
            .collect::<Vec<_>>()
    };
    ed.set_page_top(0);
    let from_the_top = page(&ed);
    assert_eq!(
        from_the_top[0],
        vec![vec![0, 4, 8]],
        "甲 padded to 一二三's three"
    );
    assert!(
        from_the_top.iter().all(|row| *row == from_the_top[0]),
        "{from_the_top:?}"
    );
    ed.set_page_top(41);
    assert_eq!(page(&ed), from_the_top, "the page's place is not in it");
}

/// **A turned table does not move with the caret.** It is read-only, so no
/// markup opens under the caret there: were a cell's `**` to come back as
/// the caret stood on it, its band would deepen by four and every row of the
/// table would be redrawn on a key that changed nothing in it.
#[test]
fn a_turned_table_does_not_move_with_the_caret() {
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(
        "| 名 | 說明 |\n| --- | --- |\n| 甲 | **重要**的事 |\n| 乙 | 平常 |\n",
    ));
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Markdown);
    ed.set_layout(Layout::Vertical);
    ed.execute("render full").unwrap();
    let table = |ed: &Editor| {
        (0..4)
            .map(|line| turned_walls(ed, line, 24))
            .collect::<Vec<_>>()
    };
    let away = table(&ed);
    let rope = ed.current_buffer().rope();
    let star = rope.line_to_char(2)
        + rope
            .line(2)
            .to_string()
            .find('*')
            .map(|b| rope.line(2).to_string()[..b].chars().count())
            .unwrap();
    ed.sel.set_head(star);
    ed.sel.set_anchor(star);
    assert!(
        !ed.markup_hidden_on_line(2).is_empty(),
        "the `**` stays off the page under the caret"
    );
    assert_eq!(table(&ed), away, "and the bands stay where they were");
}

/// **A turned table measured once answers afterwards as a fresh editor
/// does**, whatever is switched in between: each setting that lays a row out
/// differently is part of what the bands are remembered against, and what
/// is only the window's — a fold, a second window — is not part of them at
/// all.
#[test]
fn a_turned_table_after_a_switch_is_the_table_a_fresh_editor_draws() {
    let text = "前。\n\n| 年 | 事 |\n| --- | --- |\n| 1911 | **辛亥**革命，爆發於武昌。 |\n| 1912 | 民國成立。 |\n\n後。\n";
    let make = |switch: &dyn Fn(&mut Editor)| {
        let mut ed = Editor::new();
        ed.add_buffer(crate::Buffer::from_text(text));
        ed.current_buffer_mut()
            .set_syntax(crate::syntax::Syntax::Markdown);
        ed.set_layout(Layout::Vertical);
        switch(&mut ed);
        ed
    };
    let table = |ed: &Editor, rows: std::ops::Range<usize>| {
        rows.map(|line| turned_picture(ed, line, 10))
            .collect::<Vec<_>>()
    };
    type Switch<'a> = (&'a str, &'a dyn Fn(&mut Editor));
    let switches: [Switch; 3] = [
        ("hanging", &|ed| {
            ed.execute("view-hanging on").unwrap();
        }),
        ("render full", &|ed| {
            ed.execute("render full").unwrap();
        }),
        ("緃中横", &|ed| ed.set_tatechuyoko(4)),
    ];
    let plain = table(&make(&|_| {}), 2..6);
    for (name, switch) in switches {
        let mut ed = make(&|_| {});
        assert_eq!(table(&ed, 2..6), plain);
        switch(&mut ed);
        let after = table(&ed, 2..6);
        assert_eq!(after, table(&make(switch), 2..6), "{name}");
        assert_ne!(
            after, plain,
            "{name} lays the table out differently, or the test proves nothing"
        );
    }
    // A fold closed on the longest row, and a second window on the file:
    // the other rows stay exactly where they were.
    let mut ed = make(&|_| {});
    ed.fold_lines(4, 5);
    assert!(!ed.line_is_table_row(4), "the fold's line is the fold's");
    assert_eq!(table(&ed, 2..4), plain[..2]);
    ed.execute("vsplit").unwrap();
    assert_eq!(table(&ed, 2..4), plain[..2]);
}

/// #212: the two settings that mean "draw me the file".
#[test]
fn the_padding_goes_away_when_the_page_is_the_file() {
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(
        "|甲|乙|\n|---|---|\n|一二三|四|\n",
    ));
    assert!(!ed.drawn_on_line(0).is_empty());

    // `:render off` is a request for the file exactly as it is.
    ed.execute("render off").unwrap();
    assert!(ed.drawn_on_line(0).is_empty(), "{:?}", ed.drawn_on_line(0));
    ed.execute("render basic").unwrap();
    assert!(!ed.drawn_on_line(0).is_empty());

    // **竪排 squares a table up too** — counted in slots rather than cells
    // (`mdtable::Measure`). A row is one 縱 and the walls turn with it, so the
    // grid wants squaring up exactly as the flat one does — and 甲 (one slot)
    // against 一二三 (three) is ragged without it, though in *cells* the two
    // are 2 and 6.
    ed.set_layout(Layout::Vertical);
    // …by the 縱 it is laid out in, not by anything drawn: its bands are
    // counted in slots, and every row of a turned table is the same depth, so
    // the bands line up across the 縱.
    assert!(ed.drawn_on_line(0).is_empty(), "{:?}", ed.drawn_on_line(0));
    assert_eq!(turned_walls(&ed, 0, 24), turned_walls(&ed, 2, 24));
    assert_eq!(
        turned_walls(&ed, 0, 24),
        vec![vec![0, 4, 6]],
        "甲 padded to 一二三's three"
    );

    // Neither is a candidate: `has_candidate` answers only for what the
    // writer typed, and the padding is derived.
    assert!(!ed.has_candidate());
}

/// #212 with #211: a candidate and the padding on the same line.
///
/// Two runs standing before the same character would be two answers to
/// "what is drawn here", and the caret, the click map and the wrap would
/// each pick their own.
#[test]
fn a_candidate_and_the_padding_are_one_run_each() {
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(
        "|甲|乙|\n|---|---|\n|一二三|四|\n",
    ));
    let at = ed.drawn_on_line(0).first().map(|&(at, _)| at).unwrap();
    ed.set_candidate(vec![(0, at, "候".to_string())]);
    let runs = ed.drawn_on_line(0);
    let mut anchors: Vec<usize> = runs.iter().map(|&(at, _)| at).collect();
    anchors.dedup();
    assert_eq!(anchors.len(), runs.len(), "one run per anchor: {runs:?}");
    // **The candidate comes first in it.** It continues the word the caret
    // is in; the padding's job is to reach the closing pipe, so it belongs
    // on the far side of what was typed.
    let held = runs
        .iter()
        .find(|(_, text)| text.contains('候'))
        .map(|(_, text)| text.clone())
        .unwrap_or_else(|| panic!("{runs:?}"));
    assert!(held.starts_with('候'), "{held:?}");
}

/// #212 with #211: the caret stands between the two of them.
///
/// A candidate and the padding are drawn at the same anchor, and the caret
/// goes *after* what was typed and *before* the space that reaches to the
/// pipe. Counting the whole run drew the caret on the pipe after every
/// keystroke in a table — even with no candidate at all, since the one
/// space off a pipe is anchored exactly where a caret typing at the end of
/// a cell is.
#[test]
fn the_caret_stands_after_what_was_typed_and_before_the_padding() {
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(
        "|a|bbb|
|-|-|
|cc|d|
",
    ));
    // Typing at the end of the first cell: the caret is on the `|` at
    // index 2, and the padding that widens that cell is anchored there.
    ed.set_cursor(2);
    let hide = |line: usize| ed.hidden_on_line(line);
    let fold = |line: usize| ed.line_is_folded(line);
    let drawn = |line: usize| ed.drawn_on_line(line);
    let typed = |line: usize| ed.typed_on_line(line);
    let m = crate::wrap::Measure::new(crate::wrap::NO_WRAP, &hide)
        .with_folds(&fold)
        .with_drawn(&drawn)
        .with_typed_drawn(&typed);
    let at = crate::wrap::position(ed.current_buffer().rope(), 2, m);
    // `| a` — the caret is right after the `a` it just typed, not out on
    // the pipe two cells further along.
    assert_eq!(at.column, 3, "{:?}", ed.drawn_on_line(0));
}

/// #212: `:syntax` changes what comes off the page without touching a byte
/// of the file, so the padding memo has to be keyed on it too.
#[test]
fn the_padding_follows_the_syntax_the_file_is_read_with() {
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(
        "| `a` | bbbb |
| --- | ---- |
| cc | d |
",
    ));
    ed.execute("render full").unwrap();
    let with_markup_off = ed.drawn_on_line(0);
    ed.execute("syntax text").unwrap();
    let as_plain_text = ed.drawn_on_line(0);
    // With the backticks back on the page the first cell is two cells
    // wider, so it cannot want the same padding.
    assert_ne!(
        with_markup_off, as_plain_text,
        "the memo answered for the other syntax"
    );
}

#[test]
fn the_markdown_grid_keys_say_so_on_a_locked_file() {
    let mut ed = typed("| 甲 | 乙 |\n| --- | --- |\n| 一 | 二 |\n");
    press(&mut ed, " tt");
    // 下到格內：全窗開在頂層，而這一條問的是格子裏的字。
    ed.on_key(Key::Enter);
    ed.goto_line(3);
    assert!(ed.execute("readonly").is_ok());
    let before = ed.current_buffer().text();
    for keys in [" tr", " td", " tR", " tc", " tD"] {
        press(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().text(),
            before,
            "`{keys}` moved a locked grid"
        );
        assert!(ed.status().contains("只讀"), "`{keys}`: {}", ed.status());
    }
    assert!(ed.execute("table-sort").is_ok());
    assert_eq!(ed.current_buffer().text(), before, "`:table-sort` moved it");
    assert!(ed.status().contains("只讀"), "{}", ed.status());
}

/// The same table, squared up — which is what makes it one the editor keeps
/// squared up as it is typed in (#329).
fn with_lined_up_md_table() -> Editor {
    let mut ed = typed("前文\n| 字 | 讀音 |\n| -- | ---- |\n| 木 | mu   |\n| 目 | mu   |\n後文\n");
    ed.goto_line(4);
    ed
}

/// A document whose second table has a cell far wider than the cap, and a
/// first table with different columns — so a test can tell the two apart.
/// **格子裏哪一個進寄存器，和正文同一條規矩**（#492）。
///
/// 正文是「`d` 進、`A-d` 不進」，格子裏也是——同一個鍵在散文裏和表格裏意思不許相
/// 反：一個編輯器一條規矩。
///
/// 填表是這條規矩最值錢的地方：複製一個值，路上順手清掉兩格再貼，那個值不許没了。
#[test]
fn clearing_a_cell_keeps_the_register_under_the_same_rule_as_prose() {
    let table = "| 姓名 | 年紀 |\n| --- | --- |\n| 甲 | 三十 |\n";
    let cleared_with = |key: &str| -> Editor {
        let mut ed = typed(table);
        ed.goto_line(3);
        // 格子的事歸表格界面：`t b` 是文檔，那裏 `y`／`d` 是頁面的鍵，不是「這一
        // 格」。
        press(&mut ed, " tt");
        press(&mut ed, "l");
        press(&mut ed, "y"); // 三十 進寄存器
        press(&mut ed, "h");
        press(&mut ed, key);
        ed
    };

    // `d`：清掉「甲」，而它進了寄存器——和正文的 `d` 一樣。
    let ed = cleared_with("d");
    assert!(
        ed.current_buffer().text().contains("|  | 三十"),
        "{}",
        ed.current_buffer().text()
    );
    assert_eq!(ed.paste_menu()[0].1, "甲", "`d` 剪，所以寄存器上是那一格");

    // `A-d`：同樣清掉，而剛複製好的那個「三十」原封不動。`D` 不是它的別名。
    let mut ed = typed(table);
    ed.goto_line(3);
    press(&mut ed, " tt");
    press(&mut ed, "l");
    press(&mut ed, "y");
    press(&mut ed, "h");
    ed.on_key(Key::Alt('d'));
    assert!(
        ed.current_buffer().text().contains("|  | 三十"),
        "{}",
        ed.current_buffer().text()
    );
    assert_eq!(ed.paste_menu()[0].1, "三十", "`A-d` 不動寄存器");
    // 而 `D` 在格子裏也没綁了，按它什麼都不動。
    let mut ed = typed(table);
    ed.goto_line(3);
    press(&mut ed, " tb");
    press(&mut ed, "D");
    assert!(
        ed.current_buffer().text().contains("| 甲 "),
        "{}",
        ed.current_buffer().text()
    );
}

fn with_two_md_tables() -> Editor {
    let long = "一二三四五六七八九十一二三四五六七八九十一二三四五";
    typed(&format!(
        "| 姓名 | 年紀 |\n| --- | --- |\n| 甲 | 三十 |\n\n段落\n\n\
         | 地名 | 備註 |\n| --- | --- |\n| 洛陽 | {long} |\n"
    ))
}

/// **全窗表格 is bounded**: `gg`, `G` and `:120` do not walk out of it — only
/// `tq`/`tf`/`tb` leave it for another mode, or `t[ t]` go to another table
/// — and the gutter numbers this table's own rows, so `t1g` is its first row.
#[test]
fn the_window_holds_the_table_it_was_opened_on() {
    let mut ed = typed(
        "前文一
前文二

| a | b |
| --- | --- |
| 1 | 2 |
| 3 | 4 |
| 5 | 6 |

後文

| c | d |
| --- | --- |
| 7 | 8 |
",
    );
    ed.goto_line(6);
    press(&mut ed, " tt");
    let (first, last) = ed.table_row_span().expect("a table under the cursor");
    assert_eq!((first, last), (5, 7), "rows are lines 6, 7 and 8");
    assert_eq!(
        ed.table_row_base(),
        first,
        "the window counts from its first row"
    );

    // `gg` is the table's first row, not the file's first line, and `ge` its
    // last. Warning: **they mean that outright**, rather than running off the
    // file and being dragged back by 「窗子拉得住你」 — so they do not say it,
    // and `ge` lands in a cell instead of on the last row's trailing `|`. The
    // message is for the keys that really do try to leave.
    press(&mut ed, "gg");
    assert_eq!(ed.cursor_line(), first, "{}", ed.status());
    assert_eq!(ed.table_row_number(), 1, "and it is row 1 in the window");
    press(&mut ed, "ge");
    assert_eq!(ed.cursor_line(), last, "{}", ed.status());
    assert_eq!(ed.table_row_number(), 3);
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(0),
        "落在格子裏，不是牆上"
    );

    // **`<n>G` counts the rows the gutter draws**, not the file's lines — the
    // table starts on line 6 here, so `2G` is the second row and not the
    // blank line above the table.
    press(&mut ed, "2G");
    assert_eq!(ed.cursor_line(), first + 1, "{}", ed.status());
    press(&mut ed, "1G");
    assert_eq!(ed.cursor_line(), first, "{}", ed.status());
    press(&mut ed, "99G");
    assert_eq!(ed.cursor_line(), last, "past the end is the last row");
    // `t<n>g` counts the same rows the gutter draws.
    press(&mut ed, " t1g");
    assert_eq!(ed.cursor_line(), first, "{}", ed.status());
    press(&mut ed, " t2g");
    assert_eq!(ed.cursor_line(), first + 1, "{}", ed.status());
    press(&mut ed, " t99g");
    assert_eq!(ed.cursor_line(), last, "past the end is the last row");

    // `t ]` is the way to the next table, and it is never held.
    press(&mut ed, " t]");
    assert!(
        ed.cursor_line() > last,
        "into the next table: {}",
        ed.status()
    );
    press(&mut ed, " t[");
    assert!(ed.cursor_line() <= last, "and back: {}", ed.status());

    // And the way out is a key that says so: `t q` gives the window back
    // and `gg` is the file's again.
    press(&mut ed, " tq");
    press(&mut ed, "gg");
    assert_eq!(ed.cursor_line(), 0, "{}", ed.status());
}

/// The other half of the same law: **an open cell does not move the
/// column**. It juts out past its own wall, and every other row keeps the
/// alignment it had — which is what lets the layout be worked out once
/// per edit instead of once per keystroke.
#[test]
fn a_cell_being_typed_in_juts_out_rather_than_widening_its_column() {
    let mut ed = with_two_md_tables();
    ed.goto_line(9);
    press(&mut ed, " tt");
    for i in 0.. {
        if ed.cell_position().map(|(_, c)| c) == Some(1) {
            break;
        }
        assert!(i < 8, "`Tab` 走不到第二格");
        ed.on_key(Key::Tab);
    }
    ed.on_key(Key::Enter);
    // The header row of that table is drawn at the folded width…
    let shut = drawn_width(&ed, 6);
    ed.on_key(Key::Char('i'));
    assert!(ed.hidden_on_line(8).is_empty(), "the cell is open");
    assert_eq!(
        drawn_width(&ed, 6),
        shut,
        "…and the rows around it are drawn exactly as wide as before"
    );
}

/// #283. 「markdown中的表格没办法用ti打开信息侧栏」—— `detail()` asked what
/// the *file* was and sent every Markdown question to the note panel, so
/// the row panel could only ever be reached by opening a `.csv`.
#[test]
fn t_i_reads_a_markdown_row_by_the_columns_of_its_own_table() {
    let mut ed = with_two_md_tables();
    ed.goto_line(9);
    press(&mut ed, " tt");
    // 下到格內：全窗開在頂層，而這一條問的是格子裏的字。
    ed.on_key(Key::Enter);
    // **Asked for** (#495). On a page of prose the fifth of the width it
    // takes rewraps the paragraphs around the table, so only `tt` opens it
    // unasked. This test is about `t i` reaching the *row* panel in Markdown
    // at all.
    press(&mut ed, " ti");
    assert!(ed.detail_visible(), "the panel opens where it is asked for");
    let panel = ed.detail().expect("a row of a Markdown table answers");
    let names: Vec<String> = panel.rows.iter().map(|(n, _)| n.clone()).collect();
    assert!(
        names[0].ends_with("地名"),
        "the second table's own: {names:?}"
    );
    assert_eq!(
        panel.rows[0].1.as_deref(),
        Some("洛陽"),
        "and the value beside its own name, not one column over: {:?}",
        panel.rows
    );
    // The folded cell is read whole here — 「表格用來掃，側欄用來讀」.
    assert!(
        panel.rows[1]
            .1
            .as_deref()
            .unwrap_or_default()
            .chars()
            .count()
            == 25,
        "the panel is where the tail went: {:?}",
        panel.rows[1]
    );

    // The header is not a row, and neither is the `|---|`.
    ed.goto_line(7);
    assert!(
        ed.detail().is_none_or(|d| d.rows.is_empty()),
        "the header names columns"
    );
    ed.goto_line(8);
    assert!(
        ed.detail().is_none_or(|d| d.rows.is_empty()),
        "the rule is the shape"
    );
}

/// A document whose two tables are **different widths** — the case that
/// tells a stale schema from a fresh one.
fn with_a_narrow_and_a_wide_table() -> Editor {
    typed(
        "第一張，兩欄。\n\n| 甲 | 乙 |\n| --- | --- |\n| 一 | 二 |\n\n\
         第二張，五欄。\n\n| A | B | C | D | E |\n| --- | --- | --- | --- | --- |\n\
         | 木 | 一 | 木 | 四 | 五 |\n| 林 | 二 | 木木 | 四 | 五 |\n",
    )
}

/// #283, the last of it. Everything that counts columns counts **this**
/// table's: the view carries the schema of whichever table was entered, so
/// walking to a wider one does not leave every question answered by the
/// narrower one.
#[test]
fn the_second_table_is_measured_by_its_own_width() {
    let mut ed = with_a_narrow_and_a_wide_table();
    ed.goto_line(11);
    press(&mut ed, " tt");
    // 下到格內：全窗開在頂層，而這一條問的是格子裏的字。
    ed.on_key(Key::Enter);

    // The panel: five fields, not the first table's two.
    let panel = ed.detail().expect("a row of the wide table answers");
    assert_eq!(panel.rows.len(), 5, "{:?}", panel.rows);
    assert!(panel.rows[4].0.ends_with('E'), "{:?}", panel.rows[4]);

    // `t5/` looks in the fifth column. Clamped to the narrow table's two,
    // the fifth column of a five-column table would not be there — and the
    // refusal would name the wrong width, the shape of bug that is hardest
    // to disbelieve: a wrong answer with a number on it.
    press(&mut ed, " t5/");
    assert!(
        !ed.status().contains("没有"),
        "column five is there: {}",
        ed.status()
    );
    press(&mut ed, " t6/");
    assert!(
        ed.status().contains('5'),
        "five columns, not two: {}",
        ed.status()
    );

    // `:table-check` reads the table the cursor is in — not the file, in
    // which every paragraph is a line 「寬度不對」.
    assert!(ed.execute("table-check").is_ok());
    assert!(
        ed.status().contains('2'),
        "two rows, rule and header excluded: {}",
        ed.status()
    );
}

/// The first table's columns are not the second table's. `t y` names the
/// table the cursor is in, not the first table from anywhere in the file.
#[test]
fn a_column_is_named_by_the_table_the_cursor_is_in() {
    let mut ed = with_two_md_tables();
    ed.goto_line(3);
    press(&mut ed, " tf ty");
    assert!(ed.status().contains("姓名"), "{}", ed.status());
    ed.goto_line(9);
    press(&mut ed, " ty");
    assert!(ed.status().contains("地名"), "{}", ed.status());
}

#[test]
fn a_pipe_table_is_a_grid_wherever_it_is() {
    let mut ed = with_md_table();
    let before = ed.current_buffer().text();
    assert!(ed.enter_table(), "{}", ed.status());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    // **Looking does not rewrite.** Entering must not lay the whole region
    // out, which marks a file modified for having been read — and
    // `:table-render off` does not undo it.
    assert_eq!(
        ed.current_buffer().text(),
        before,
        "entering changed nothing"
    );
    // `t f` is the tidy-up, said out loud: the columns line up on the
    // terminal, which is what a Markdown table is supposed to look like.
    // (`t t` is 「read this as a grid」 now — one letter, one meaning.)
    press(&mut ed, " tF");
    assert_eq!(
        ed.current_buffer().text(),
        "前文\n| 字 | 讀音 |\n| -- | ---- |\n| 木 | mu   |\n| 目 | mu   |\n後文\n"
    );
    // And `l` walks to the next cell rather than the next character.
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(0));
    press(&mut ed, "l");
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(1));
    assert_eq!(ed.cell_text(3, 1), "mu");
}

#[test]
fn the_grid_is_only_where_the_table_is() {
    // The point of scoping the mode to the region: walking out of the
    // table into the prose under it gives every key back. A mode that is
    // on everywhere would make `l` in a paragraph jump to the line's end.
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    assert!(ed.table_status().is_some(), "standing in it");
    ed.goto_line(6);
    assert!(ed.table_status().is_none(), "standing in the prose below");
    assert!(ed.md_region().is_none());
    // And `|` may be typed in prose, where it is just a character.
    press(&mut ed, "i|");
    assert!(
        ed.current_buffer().text().contains("|後文"),
        "{}",
        ed.status()
    );
    ed.on_key(Key::Esc);
    ed.goto_line(4);
    assert!(
        ed.table_status().is_some(),
        "and walking back in brings it back"
    );
}

#[test]
fn moving_down_a_column_steps_over_the_rule_and_walks_out_the_far_side() {
    // `ti` and `ta` let the cursor leave the table up and down, back into
    // the prose. A table drawn *in* a document is part of it, so the row
    // after the last one is the paragraph under the table.
    // The rule row is a stop of its own: it owns a line of the page at this
    // level, so a motion may stand on it. `t t` is the one place it stays
    // skipped, because the pane does not draw it.
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    ed.goto_line(2);
    ed.enter_table();
    press(&mut ed, "j");
    assert_eq!(
        ed.cell_position().map(|(l, _)| l),
        Some(2),
        "the `|---|` rule"
    );
    press(&mut ed, "j");
    assert_eq!(ed.cell_position().map(|(l, _)| l), Some(3));
    press(&mut ed, "j");
    assert_eq!(ed.cell_position().map(|(l, _)| l), Some(4), "the last row");
    press(&mut ed, "j");
    assert_eq!(ed.cursor_line(), 5, "and out into the prose under it");
    assert!(
        ed.md_region().is_none(),
        "where the grid's rules do not apply"
    );
    // Back in, over the rule again, and out the top — where `hjkl` are
    // letters again, which is what makes the mode safe to leave on.
    press(&mut ed, "kkkk");
    assert_eq!(ed.cell_position().map(|(l, _)| l), Some(1), "the header");
    press(&mut ed, "k");
    assert_eq!(ed.cursor_line(), 0, "and out above it");
    assert!(ed.md_region().is_none(), "the paragraph over the table");
}

#[test]
fn paging_a_column_stops_at_the_table_edge_even_though_a_step_does_not() {
    // A page is a count of the **grid's** rows, so running out of them is
    // where it stops — `j` walking out into the prose is a step the reader
    // asked for one row at a time.
    let mut ed = with_md_table();
    ed.set_page(80, 40);
    ed.goto_line(2);
    assert!(ed.enter_table(), "{}", ed.status());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    // 進全窗那一下把光標帶進**第一條記錄**（標題凍在窗口頂上，不是走得上去的
    // 一行），所以上下兩頭就是數據行的兩頭。
    assert_eq!(
        ed.cell_position().map(|(l, _)| l),
        Some(3),
        "{}",
        ed.status()
    );
    // 翻頁是六個 Ctrl 鍵，不是 `J`/`K`（見 `table_motion`）。
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(
        ed.cell_position().map(|(l, _)| l),
        Some(4),
        "{}",
        ed.status()
    );
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(
        ed.cell_position().map(|(l, _)| l),
        Some(3),
        "{}",
        ed.status()
    );
}

#[test]
fn a_column_of_han_lines_up_by_width_not_by_character_count() {
    // The reason this module exists. Every other formatter pads to a
    // character count, so a column mixing 漢字 with Latin comes out
    // ragged on the very terminal it is being written on.
    let mut ed = typed("| a | 甲 |\n| --- | --- |\n| bbbb | 乙丙 |\n");
    ed.goto_line(1);
    assert!(ed.enter_table());
    press(&mut ed, " tF");
    let widths: Vec<usize> = ed
        .current_buffer()
        .text()
        .lines()
        .map(yumete_cjk::str_width)
        .collect();
    assert!(widths.windows(2).all(|w| w[0] == w[1]), "{widths:?}");
}

#[test]
fn a_header_with_no_rule_gets_one() {
    // The first table anyone tries this on is one they are in the middle
    // of writing, and it has no `|---|` yet. Refusing it would be refusing
    // the whole feature at the moment it is most wanted.
    let mut ed = typed("| 字 | 讀音 |\n");
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "| 字 | 讀音 |\n| --- | --- |\n");
    assert!(
        ed.status().contains("分隔行"),
        "and it says so: {}",
        ed.status()
    );
}

#[test]
fn t_adds_and_drops_rows_and_columns() {
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    // A new row below this one, and the cursor goes to it.
    press(&mut ed, " tr");
    assert_eq!(ed.current_buffer().line_count(), 8);
    assert_eq!(ed.cell_position().map(|(l, _)| l), Some(4));
    press(&mut ed, " td");
    assert_eq!(
        ed.current_buffer().text(),
        "前文\n| 字 | 讀音 |\n| -- | ---- |\n| 木 | mu   |\n| 目 | mu   |\n後文\n"
    );
    // A new column to the right — of every row, and of the rule.
    press(&mut ed, " tc");
    assert_eq!(
        ed.current_buffer().text(),
        "前文\n| 字 |   | 讀音 |\n| -- | - | ---- |\n| 木 |   | mu   |\n| 目 |   | mu   |\n後文\n"
    );
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(1),
        "the cursor lands in it"
    );
    press(&mut ed, " tD");
    assert_eq!(
        ed.current_buffer().text(),
        "前文\n| 字 | 讀音 |\n| -- | ---- |\n| 木 | mu   |\n| 目 | mu   |\n後文\n"
    );
}

#[test]
fn the_header_is_not_a_row_anyone_may_delete() {
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    ed.goto_line(2);
    ed.enter_table();
    let before = ed.current_buffer().text();
    press(&mut ed, " td");
    assert_eq!(ed.current_buffer().text(), before);
    assert!(
        ed.status().contains(&say!("table.heading-row-stays")),
        "{}",
        ed.status()
    );
}

#[test]
fn t_moves_a_row_and_a_column_with_the_cursor_on_it() {
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    press(&mut ed, " tj");
    assert_eq!(
        ed.current_buffer().text(),
        "前文\n| 字 | 讀音 |\n| -- | ---- |\n| 目 | mu   |\n| 木 | mu   |\n後文\n"
    );
    assert_eq!(
        ed.cell_position().map(|(l, _)| l),
        Some(4),
        "the cursor went with it"
    );
    press(&mut ed, " tl");
    assert_eq!(
        ed.current_buffer().text(),
        "前文\n| 讀音 | 字 |\n| ---- | -- |\n| mu   | 目 |\n| mu   | 木 |\n後文\n"
    );
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(1));
}

#[test]
fn alignment_is_a_keystroke_and_shows_in_the_source() {
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    // 第二欄：跨格是 `Tab` 的事，`t b` 裏 `l` 走的是字。
    ed.on_key(Key::Tab);
    press(&mut ed, " t>");
    assert!(
        ed.current_buffer().text().contains("| ---: |"),
        "{}",
        ed.current_buffer().text()
    );
    assert!(
        ed.current_buffer().text().contains("|   mu |"),
        "and the padding moves to the left: {}",
        ed.current_buffer().text()
    );
}

#[test]
fn tab_walks_the_cells_while_typing() {
    // What makes a table quick to fill in: you never reach for a pipe.
    let mut ed = typed("| a | b |\n| --- | --- |\n|  |  |\n");
    ed.goto_line(3);
    assert!(ed.enter_table());
    press(&mut ed, "i");
    press(&mut ed, "木");
    ed.on_key(Key::Tab);
    press(&mut ed, "mu");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        // Nobody laid this table out, so filling a row in does not lay it
        // out either (#329): the two cells are the whole diff.
        "| a | b |\n| --- | --- |\n| 木 | mu |\n"
    );
    // And back the other way.
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::BackTab);
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(0));
}

#[test]
fn tab_at_the_end_of_the_last_row_opens_another() {
    let mut ed = typed("| a | b |\n| --- | --- |\n| x | y |\n");
    ed.goto_line(3);
    assert!(ed.enter_table());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    press(&mut ed, "l");
    press(&mut ed, "i");
    ed.on_key(Key::Tab);
    assert_eq!(ed.current_buffer().line_count(), 5);
    assert_eq!(
        ed.cell_position(),
        Some((3, 0)),
        "at the start of the new row"
    );
}

#[test]
fn typing_keeps_the_columns_lined_up() {
    let mut ed = with_lined_up_md_table();
    assert!(ed.enter_table());
    press(&mut ed, "c");
    press(&mut ed, "薔薇");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "前文\n| 字   | 讀音 |\n| ---- | ---- |\n| 薔薇 | mu   |\n| 目   | mu   |\n後文\n",
        "the column widened around what was typed into it"
    );
}

/// #329: 兩個字的編輯換來五千行 diff.
#[test]
fn a_table_nobody_squared_up_is_not_squared_up_by_editing_it() {
    // A manuscript's worth of hand-typed table. Squaring it up would rewrite
    // every one of these rows to hold two characters.
    let mut rows = String::from("|字|讀音|\n|-|-|\n");
    for _ in 0..60 {
        rows.push_str("|木|mu|\n");
    }
    let mut ed = typed(&rows);
    let before = ed.current_buffer().text();
    ed.goto_line(4);
    assert!(ed.enter_table());
    press(&mut ed, "c");
    press(&mut ed, "薔薇");
    ed.on_key(Key::Esc);

    let after = ed.current_buffer().text();
    let moved = before
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(moved, 1, "one cell was edited, so one line moved");
    assert_eq!(ed.line_text(3).as_deref(), Some("|薔薇|mu|\n"));

    // And `t F` is the door that does square it up, which is why declining
    // above costs nothing.
    press(&mut ed, " tF");
    assert_eq!(ed.line_text(3).as_deref(), Some("| 薔薇 | mu   |\n"));
}

#[test]
fn one_undo_takes_back_one_edit_and_its_reflow() {
    // The reflow is part of the edit, not a second one: a person who adds
    // a column and presses `u` wants the table they had.
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    let before = ed.current_buffer().text();
    press(&mut ed, " tc");
    assert_ne!(ed.current_buffer().text(), before);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), before);
}

#[test]
fn a_pipe_cannot_be_typed_into_a_cell() {
    // The same invariant the CSV grid keeps: a row's cell count never
    // changes while it is being read as one.
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    press(&mut ed, "i|");
    assert!(
        !ed.current_buffer().text().contains("||"),
        "{}",
        ed.status()
    );
    // `\|` is the escape a Markdown table does have, and it survives.
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    press(&mut ed, "c");
    press(&mut ed, r"a\");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains(r"a\"),
        "{}",
        ed.current_buffer().text()
    );
}

#[test]
fn an_indented_table_stays_in_its_list_item() {
    let mut ed = typed("- 一項\n  | a | b |\n  | --- | --- |\n  | x | y |\n");
    ed.goto_line(4);
    assert!(ed.enter_table(), "{}", ed.status());
    let text = ed.current_buffer().text();
    assert!(text.lines().skip(1).all(|l| l.starts_with("  |")), "{text}");
}

#[test]
fn prose_with_a_comma_in_it_is_not_a_table() {
    // The header-row fallback does not take any first line with a comma, or
    // `:table` on a manuscript would turn the chapter into a grid.
    let dir = tmp().join(format!("yumete-prose-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("章.md");
    std::fs::write(
        &file,
        "他說，這不是表格。\n下一段没有逗號\n又一段，有兩個，逗號\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    assert!(!ed.enter_table(), "{}", ed.status());
    assert!(ed.table().is_none());
    assert!(ed.status().contains("不像表格"), "{}", ed.status());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_header_on_the_last_line_with_no_newline_still_gets_its_rule() {
    // `line_to_char` of a line that does not exist is the end of the text,
    // so the rule row must not be written there: welded onto the header's
    // own end, the table would be gone — in exactly the case the feature
    // advertises.
    let mut ed = typed("前文\n| a | b |");
    assert_eq!(ed.current_buffer().text(), "前文\n| a | b |");
    ed.goto_line(2);
    assert!(ed.enter_table(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "前文\n| a | b |\n| --- | --- |");
}

#[test]
fn the_rule_row_is_drawn_not_written() {
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    // `gg`, `G`, `:N` and a search all land on the rule; cell motion does
    // not. Standing there, nothing may change it.
    let before = ed.current_buffer().text();
    for door in ["c", "i", "a"] {
        ed.goto_line(3);
        press(&mut ed, door);
        assert_eq!(
            ed.mode(),
            Mode::Normal,
            "`{door}` must not open a cell here"
        );
        assert!(ed.status().contains("分隔行"), "`{door}`: {}", ed.status());
        assert_eq!(ed.current_buffer().text(), before);
    }
    // …and a structural key on it means the header it belongs to.
    ed.goto_line(3);
    press(&mut ed, " td");
    assert_eq!(ed.current_buffer().text(), before);
    assert!(
        ed.status().contains(&say!("table.heading-row-stays")),
        "{}",
        ed.status()
    );
    press(&mut ed, " tr");
    assert_eq!(ed.current_buffer().line_count(), 8, "a row was opened");
    assert_eq!(ed.cell_position().map(|(l, _)| l), Some(3));
}

#[test]
fn the_table_mode_does_not_follow_the_cursor_out_of_the_table() {
    let mut ed = with_md_table();
    // 表格操作, so the page is still the manuscript's to set — `t t` turns
    // it horizontal on purpose (#275).
    press(&mut ed, " tb");
    ed.goto_line(6);
    // `o` in the prose below opens a line, not a row.
    press(&mut ed, "o");
    ed.on_key(Key::Esc);
    let text = ed.current_buffer().text();
    assert!(!text.contains("|  |"), "{text}");
    // The page is still the manuscript's page.
    ed.set_layout(Layout::Vertical);
    assert_eq!(ed.layout(), Layout::Vertical);
    // And a substitution in prose is about prose.
    ed.goto_line(1);
    assert!(ed.execute("%s/前文/前 | 文/").is_ok(), "{}", ed.status());
    assert!(
        ed.current_buffer().text().contains("前 | 文"),
        "{}",
        ed.status()
    );
}

#[test]
fn a_cell_may_hold_an_escaped_pipe() {
    // The manual says so — 「`|` 打不進格子…要用寫 `\|`」 — and it must be true.
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    press(&mut ed, "c");
    press(&mut ed, r"a\|b");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains(r"a\|b"),
        "{}",
        ed.current_buffer().text()
    );
    // It is one cell, not two.
    assert_eq!(ed.cell_text(3, 0), r"a\|b");
    assert_eq!(ed.row_cells(3).len(), 2);
    // A bare pipe is still refused.
    press(&mut ed, "i");
    press(&mut ed, "|");
    ed.on_key(Key::Esc);
    assert_eq!(ed.row_cells(3).len(), 2, "{}", ed.current_buffer().text());
    // And `c` on a cell that holds the escape empties it, as documented.
    press(&mut ed, "c");
    press(&mut ed, "Q");
    ed.on_key(Key::Esc);
    assert_eq!(ed.cell_text(3, 0), "Q", "{}", ed.current_buffer().text());
}

#[test]
fn a_row_pasted_on_the_header_lands_under_the_rule() {
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    // 整行整格的鍵歸表格界面：`t b` 是文檔，那裏 `Y`／`p` 是頁面的。進全窗那一
    // 下自己把光標帶進第一條記錄，這一條問的正是「貼進去之後規則行還在不在它那一
    // 行上」。
    press(&mut ed, " tt");
    press(&mut ed, "Y");
    press(&mut ed, "p");
    let text = ed.current_buffer().text();
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[2].starts_with("| -"),
        "the rule is still line 2: {lines:?}"
    );
    assert_eq!(lines.len(), 7);
}

#[test]
fn a_table_in_a_code_fence_is_a_quotation() {
    let mut ed = typed("說明：\n\n```\n| a | b |\n| --- | --- |\n| xxxx | y |\n```\n");
    ed.goto_line(4);
    let before = ed.current_buffer().text();
    assert!(!ed.enter_table(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), before);
    assert!(ed.status().contains("代碼塊"), "{}", ed.status());
}

#[test]
fn one_column_is_a_line_with_a_pipe_in_it() {
    let mut ed = typed("一段話\n| 這行以豎線開頭\n又一段\n");
    ed.goto_line(2);
    let before = ed.current_buffer().text();
    assert!(!ed.enter_table(), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), before);
}

#[test]
fn a_crlf_table_stays_crlf() {
    let mut ed = Editor::new();
    let buffer = crate::Buffer::from_text("| a | b |\r\n| --- | --- |\r\n| xxx | y |\r\n");
    ed.add_buffer(buffer);
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());
    let text = ed.current_buffer().text();
    assert_eq!(text.matches("\r\n").count(), 3, "{text:?}");
    assert!(!text.contains("|\n"), "{text:?}");
}

#[test]
fn a_new_buffer_is_not_the_table_that_was_open() {
    let mut ed = with_md_table();
    assert!(ed.enter_table());
    ed.provide_shell_output("wc -l", "3\n");
    assert!(
        ed.table().is_none(),
        "the grid does not follow to another file"
    );
    press(&mut ed, "o");
    ed.on_key(Key::Esc);
    assert!(
        !ed.current_buffer().text().contains("|  |"),
        "{}",
        ed.current_buffer().text()
    );
}

#[test]
fn t_s_puts_the_rows_in_order_by_this_column() {
    // The first thing anyone does to a 年表 or a 人物表. **`t0s`**, with no
    // bare letter (§5.7): `0` is not a column, so it is free to mean 「the
    // one I am standing in」.
    let mut ed = typed("| 年 | 事 |\n| --- | --- |\n| 1900 | 丙 |\n| 19 | 甲 |\n| 200 | 乙 |\n");
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " t0s");
    let text = ed.current_buffer().text();
    let years: Vec<&str> = text
        .lines()
        .skip(2)
        .filter_map(|l| l.split('|').nth(1))
        .map(str::trim)
        .collect();
    assert_eq!(years, ["19", "200", "1900"], "numbers compare as numbers");
    press(&mut ed, " t0S");
    let text = ed.current_buffer().text();
    let years: Vec<&str> = text
        .lines()
        .skip(2)
        .filter_map(|l| l.split('|').nth(1))
        .map(str::trim)
        .collect();
    assert_eq!(years, ["1900", "200", "19"]);
    // The header stayed the header.
    assert!(text.starts_with("| 年"), "{text}");
}

#[test]
fn one_long_cell_does_not_widen_every_row() {
    // Without a ceiling, one 備註 sentence makes every line of the table
    // as wide as itself, and a table two hundred columns across is not a
    // table anybody can read on a page set to forty.
    let long: String = "很".repeat(40);
    let mut ed = typed(&format!(
        "| a | b |\n| --- | --- |\n| x | {long} |\n| y | 短 |\n"
    ));
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());
    let text = ed.current_buffer().text();
    let short = text.lines().nth(3).unwrap();
    assert!(
        yumete_cjk::str_width(short) < 45,
        "the short row stayed short: {short:?}"
    );
    // …and nothing was truncated.
    assert!(text.contains(&long), "the long cell is still whole");
}

#[test]
fn a_quoted_table_stays_a_quotation_even_when_walked_into() {
    // Refusing at the door was not enough: `gg`, `G`, `:N` and a search
    // all land outside the cells — the manual says so — and from a quoted
    // example in a code fence `t t` reformatted somebody's text.
    let mut ed =
        typed("| a | b |\n| --- | --- |\n| x | y |\n\n說明：\n\n```\n|字|讀音|\n|--|--|\n```\n");
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());
    let before = ed.current_buffer().text();
    // Walk into the fence the way a search would.
    ed.goto_line(8);
    assert!(ed.md_region().is_none(), "a quotation is not a table");
    // The structural keys are the ones that would rewrite it. `t` here is
    // vi's till-motion again, and `o` opens an ordinary line.
    press(&mut ed, " tt");
    assert_eq!(ed.current_buffer().text(), before, "{}", ed.status());
    assert!(
        ed.current_buffer().text().contains("|字|讀音|"),
        "the quotation is as it was written"
    );
    // …and back in the real table the keys work.
    ed.goto_line(1);
    assert!(ed.md_region().is_some());
    press(&mut ed, " tr");
    assert_ne!(ed.current_buffer().text(), before);
}

/// The same motions in a `|` table, which is the shape they can walk
/// **out** of: a grid is the whole file and clamps at its last line, but a
/// Markdown table has prose under it, and a page is longer than most
/// tables anybody writes.
#[test]
fn paging_through_a_pipe_table_stops_at_its_last_row() {
    let mut ed = Editor::new();
    let mut text = String::from("前文\n\n| a | b | c |\n| --- | --- | --- |\n");
    for i in 0..6 {
        // Ragged again, so keeping the column is a real claim and not the
        // accident of every row being the same width.
        text.push_str(&format!("| {} | b{i} | c{i} |\n", "x".repeat(1 + i * 4)));
    }
    text.push_str("\n後文\n");
    ed.current_buffer_mut()
        .insert(0, &text)
        .expect("the fixture buffer is writable");
    ed.set_page(8, 8);
    ed.goto_line(5);
    assert!(ed.enter_table(), "{}", ed.status());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    press(&mut ed, "ll");
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(2), "column c");

    // **A page counts the grid's own rows** — and in the window the heading
    // is frozen at the top rather than being a row you can page onto, so the
    // two ends are the data rows' two ends.
    let (first_row, last_row) = ed.table_row_span().expect("in the table");
    // Pages down, and keeps going: six rows is shorter than a page, so
    // this runs off the end — and stops on the last row, in its column,
    // rather than carrying on into the prose under the table.
    for _ in 0..3 {
        ed.on_key(Key::Ctrl('d'));
        assert_eq!(
            ed.cell_position().map(|(_, c)| c),
            Some(2),
            "still column c"
        );
    }
    assert_eq!(ed.cursor_line(), last_row, "and stopped at the last row");

    // …and up again, which stops at the first row rather than in the blank
    // line above the table. `C-f` and `C-b` are the same motion by another
    // name.
    for _ in 0..3 {
        ed.on_key(Key::Ctrl('u'));
        assert_eq!(ed.cell_position().map(|(_, c)| c), Some(2), "coming back");
    }
    assert_eq!(ed.cursor_line(), first_row, "the first row is the top");
    for _ in 0..3 {
        ed.on_key(Key::Ctrl('f'));
    }
    assert_eq!(ed.cursor_line(), last_row, "C-f pages the same way");
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(2));
    for _ in 0..3 {
        ed.on_key(Key::Ctrl('b'));
    }
    assert_eq!(ed.cursor_line(), first_row, "and C-b back");

    // `C-f`/`C-b` are the whole page rather than half of it, and page the
    // same way — down and up the rows, not across the columns. (`L`/`H` are
    // the sentence motions.)
    ed.on_key(Key::Ctrl('f'));
    assert_eq!(ed.cursor_line(), last_row, "a whole page down");
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(2), "in its column");
    ed.on_key(Key::Ctrl('b'));
    assert_eq!(ed.cursor_line(), first_row, "and a whole page back");
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(2));
}

/// #275. A `|` table is drawn as a grid or keeps its layout and its page
/// depending on which key you pressed: the three modes each have their own
/// key, and the middle one does not borrow the top one's.
#[test]
fn a_pipe_table_is_drawn_as_a_grid_only_when_that_is_the_key_pressed() {
    // `t n` — 表格操作: the syntax stays on the page, the keys are the
    // grid's, and a 縱書 manuscript is still 縱書.
    let mut ed = with_md_table();
    ed.set_layout(Layout::Vertical);
    press(&mut ed, " tb");
    assert_eq!(ed.layout(), Layout::Vertical, "{}", ed.status());
    assert!(ed.table().unwrap().in_prose(), "{}", ed.status());
    assert!(
        !ed.table().unwrap().takes_the_pane(),
        "three lines, not the pane"
    );

    // `t t` — 「照舊把整頁轉橫」, because a grid is read across. **Drawn and
    // having the window are the same thing**: there is no level that draws a
    // grid into a page that keeps its prose.
    press(&mut ed, " tt");
    assert!(ed.grid_is_drawn(), "{}", ed.status());
    assert!(ed.table().unwrap().takes_the_pane(), "{}", ed.status());
    assert_eq!(ed.layout(), Layout::Horizontal, "{}", ed.status());

    // …and `t q` gives the window back to whichever surface it took it from:
    // back to the markdown file, in the table mode it was in before.
    press(&mut ed, " tq");
    assert!(!ed.grid_is_drawn(), "back on t b: {}", ed.status());
    assert!(
        ed.table().unwrap().in_prose(),
        "and still inside the document"
    );

    // And any of them switches straight into any other — `t n` is a
    // surface, not the way out — which is what gives the page back.
    press(&mut ed, " tb");
    assert!(ed.table().unwrap().in_prose(), "{}", ed.status());
    assert_eq!(ed.layout(), Layout::Vertical, "{}", ed.status());

    // `t q` is refused outside the full-screen grid, and `t o` is the one
    // way back to prose.
    press(&mut ed, " tq");
    assert!(
        ed.table().is_some(),
        "t q is the window's key: {}",
        ed.status()
    );
    press(&mut ed, " to");
    assert!(ed.table().is_none(), "{}", ed.status());
}

/// The frozen header is drawn, not stood on.
#[test]
fn the_grid_never_stands_on_the_header_it_draws() {
    let mut ed = with_md_table();
    ed.goto_line(2); // 「| 字 | 讀音 |」, the header itself
    press(&mut ed, " tt");
    assert_eq!(
        ed.cursor_line(),
        3,
        "the first row, not the heading: {}",
        ed.status()
    );

    // And `k` there stops: above it is a line the grid draws out of the
    // schema, where a caret would be a lie and a keystroke an edit to the
    // column names.
    press(&mut ed, "k");
    assert_eq!(ed.cursor_line(), 3, "{}", ed.status());

    // 表格操作 keeps the header *and* the rule row on the page, so there each
    // is a line like any other and `k` walks onto both in turn (a row that
    // owns a line of the page is a row a motion may stand on).
    press(&mut ed, " tb");
    press(&mut ed, "k");
    assert_eq!(
        ed.cursor_line(),
        2,
        "the rule row is drawn: {}",
        ed.status()
    );
    press(&mut ed, "k");
    assert_eq!(ed.cursor_line(), 1, "{}", ed.status());
}

/// **全窗 is not a fifth level**, so asking for it again changes nothing and
/// the level it was asked for from is still underneath. Asking again must
/// not walk in as 畫成表格 — quietly demoting 全窗表格 and losing the window
/// `t q` would give back.
#[test]
fn asking_for_the_window_again_does_not_demote_the_level_underneath() {
    let mut ed = with_md_table();
    ed.goto_line(3);
    press(&mut ed, " tt");
    let before = (ed.table_level(), ed.table.as_ref().map(|v| v.pane));
    ed.execute(":table-render window").unwrap();
    assert_eq!(
        (ed.table_level(), ed.table.as_ref().map(|v| v.pane)),
        before,
        "{}",
        ed.status()
    );
    assert_eq!(ed.status(), say!("table.already-the-window"));

    // And bare `:table-render` says 全窗 rather than the level beneath it.
    ed.execute(":table-render").unwrap();
    assert_eq!(ed.status(), say!("table.already-the-window"));

    // The way out is still a level.
    ed.execute(":table-render off").unwrap();
    assert!(ed.table.is_none(), "{}", ed.status());
}

/// A table with a header, a rule and nothing under them has **no rows**.
#[test]
fn a_table_with_no_rows_yet_does_not_call_its_rule_a_row() {
    let mut ed = typed("前文\n| 字 | 讀音 |\n| --- | --- |\n後文\n");
    ed.goto_line(2);
    press(&mut ed, " tt");
    assert!(ed.table().is_some(), "{}", ed.status());
    assert_eq!(ed.table_row_span(), None, "the rule is drawn, not written");
    assert!(
        !ed.grid_has_the_pane(),
        "and there is nothing to give a window to"
    );
}

/// `t ]` into a table of a different shape names *that* table's columns.
#[test]
fn the_next_table_is_drawn_with_its_own_columns() {
    let mut ed = typed(
        "| 名字 | 出場 |\n| --- | --- |\n| 阿寧 | 三 |\n\n             | 甲 | 乙 | 丙 | 丁 |\n| --- | --- | --- | --- |\n| 一 | 二 | 三 | 四 |\n",
    );
    ed.goto_line(3);
    press(&mut ed, " tt");
    assert_eq!(ed.table_column_count(), 2, "{}", ed.status());
    assert!(!ed.row_is_ragged(2), "two cells, two columns");

    press(&mut ed, " t]");
    assert_eq!(
        ed.cursor_line(),
        6,
        "the row, not the header: {}",
        ed.status()
    );
    assert_eq!(ed.table_column_count(), 4, "the schema still says two");
    assert!(
        !ed.row_is_ragged(6),
        "four cells is not ragged in a four-column table"
    );
    assert_eq!(
        ed.table_headings(),
        vec!["甲", "乙", "丙", "丁"],
        "{}",
        ed.status()
    );
    assert!(
        ed.table_status().is_some_and(|s| s.starts_with('甲')),
        "{:?}",
        ed.table_status()
    );
}

/// The window a grid took, given back the moment there is nothing to draw.
///
/// `G` in 全窗表格 is a file-wide motion, and the widget draws only between
/// the table's first and last row — so it drew nothing at all, and the
/// window went blank with a live cursor behind it.
#[test]
fn the_window_comes_back_when_the_cursor_walks_out_of_the_grid() {
    let mut ed = with_md_table();
    press(&mut ed, " tt");
    assert!(ed.grid_has_the_pane(), "{}", ed.status());

    // 後文 — the paragraph under the table, which no grid can draw.
    ed.goto_line(6);
    assert!(ed.table().unwrap().takes_the_pane(), "the mode is still on");
    assert!(
        !ed.grid_has_the_pane(),
        "and the page draws itself: {}",
        ed.status()
    );

    // Walking back in brings it back, unasked.
    ed.goto_line(4);
    assert!(ed.grid_has_the_pane(), "{}", ed.status());
}

#[test]
fn every_table_in_a_markdown_file_is_drawn_at_once() {
    // 「對於這個文件中所有的表格都生效」 — and each draws its own ruler,
    // because the numbers over one table are that table's columns.
    let mut ed = typed("| a | b |\n| --- | --- |\n| 1 | 2 |\n\n中間\n\n| c | d | e |\n| --- | --- | --- |\n| 3 | 4 | 5 |\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Markdown);
    ed.goto_line(5);
    assert!(ed.enter_table(), "{}", ed.status());
    assert_eq!(ed.table_ruler_on_line(0).len(), 2, "{}", ed.status());
    assert_eq!(ed.table_ruler_on_line(6).len(), 3, "the second table");
    // The paragraph between them is still a paragraph: no ruler over it.
    assert!(ed.table_ruler_on_line(4).is_empty(), "中間");
    assert!(
        ed.table_ruler_on_line(8).is_empty(),
        "a data row carries no ruler"
    );
}

#[test]
fn the_level_hands_the_keys_over_without_a_key_being_pressed() {
    // #283's half-delivered promise: `TableLevel::Basic` is the factory
    // value and says the columns line up **and** the keys belong to the
    // grid — but the padding asked the level and the keys asked the view,
    // and only a `t` key ever built a view. So a freshly opened `.md` was
    // padded *and* soft-wrapping, with `hjkl` walking letters: a state
    // neither `t o` nor `t b` names.
    let mut ed = typed("散文\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n散文\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Markdown);
    assert_eq!(ed.table_level(), TableLevel::Basic, "the factory value");
    press(&mut ed, "2j");
    assert!(
        ed.table_row_at(2),
        "a row of a table is one row, however wide: {}",
        ed.status()
    );
    assert!(!ed.table_row_at(0), "the prose above it is prose");
    // The keys are the grid's, and nothing was said to announce it.
    assert!(
        ed.cell_position().is_some(),
        "hjkl walk cells: {}",
        ed.status()
    );

    // …and `t o` is still a real off switch: walking back in does not
    // build it again, because the level is what was put down.
    press(&mut ed, " to");
    assert_eq!(ed.table_level(), TableLevel::Off);
    press(&mut ed, "kj");
    assert!(!ed.table_row_at(2), "`t o` stays off: {}", ed.status());
    assert!(ed.cell_position().is_none());
}

#[test]
fn the_view_is_never_built_over_a_table_that_is_not_one() {
    // The automatic door is read-only, so it may only open on tables that
    // **already parse** — the set the renderer draws. `t b` writes a
    // `| --- |` under a bare header, and a key may rewrite the buffer
    // where opening a file and moving a cursor may not.
    let mut ed =
        typed("| 甲 | 乙 |\n| 一 | 二 |\n\n```\n| a | b |\n| --- | --- |\n| 1 | 2 |\n```\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Markdown);
    let was = ed.current_buffer().text();
    for line in 1..=8 {
        ed.goto_line(line);
        press(&mut ed, "l");
        assert!(
            ed.cell_position().is_none(),
            "line {line} is prose: {}",
            ed.status()
        );
    }
    assert_eq!(ed.current_buffer().text(), was, "no rule row was written");
}

#[test]
fn a_vertical_page_never_takes_the_keys_on_its_own() {
    // The two halves of the promise arrive together or not at all: 縱書
    // pads nothing (a grid is read across), so on its own it takes no keys
    // either, and `t b` there stays the reader's own decision.
    //
    // Typed with the page **already turned**, so this is the door not
    // opening. A view built while the page was flat is asked the same
    // question by `table_here`, so it goes quiet on the turn too — this
    // test is the half that never builds one at all.
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::Markdown);
    ed.set_layout(Layout::Vertical);
    ed.on_key(Key::Char('i'));
    for c in "| a | b |\n| --- | --- |\n| 1 | 2 |\n".chars() {
        ed.on_key(if c == '\n' { Key::Enter } else { Key::Char(c) });
    }
    ed.on_key(Key::Esc);
    press(&mut ed, "ggjl");
    assert!(ed.cell_position().is_none(), "{}", ed.status());
    assert!(!ed.table_row_at(0));

    // And it is the turned page that stopped it, not the file: flatten the
    // page and the very next key hands the keys over.
    ed.set_layout(Layout::Horizontal);
    press(&mut ed, "l");
    assert!(ed.cell_position().is_some(), "{}", ed.status());
}

/// #276. `:table 3 4` quickly puts a table of three rows and four columns into
/// Markdown, with a blank line above and below, the caret in the leftmost
/// cell of the header and Insert mode on. Rows first, counting the header;
/// there is no second spelling beside this one. It asks to be standing on a
/// blank line.
#[test]
fn a_new_table_is_written_with_room_around_it_and_typed_into() {
    let mut ed = typed("前文。\n\n後文。\n");
    press(&mut ed, "ggj");
    ed.execute(":table 3 4").unwrap();
    let text = ed.current_buffer().text();
    let lines: Vec<&str> = text.lines().collect();
    let rows: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| l.starts_with('|'))
        .collect();
    assert_eq!(rows.len(), 4, "a heading, a rule and two more rows: {text}");
    assert_eq!(rows[0].matches('|').count(), 5, "four columns: {text}");
    assert!(rows[1].contains("---"), "{text}");

    // 「上下有空白行」 — and the prose is still on both sides of it.
    let first = lines.iter().position(|l| l.starts_with('|')).unwrap();
    let last = lines.iter().rposition(|l| l.starts_with('|')).unwrap();
    assert_eq!(lines[0], "前文。", "{text}");
    assert!(
        lines[first - 1].trim().is_empty(),
        "a blank line above: {text}"
    );
    assert!(
        lines[last + 1].trim().is_empty(),
        "a blank line below: {text}"
    );
    assert!(
        lines.contains(&"後文。"),
        "the prose under it is still there: {text}"
    );

    // 「光標自動到標題欄最左的一格並進去編輯模式」
    assert_eq!(ed.mode(), Mode::Insert, "typing goes straight in");
    type_keys(&mut ed, "字");
    let text = ed.current_buffer().text();
    let heading = text.lines().find(|l| l.starts_with('|')).unwrap();
    // The row is padded as it is typed (#212), so the cell is asked for
    // rather than the spelling of the line.
    let cells = crate::mdtable::split(heading);
    assert_eq!(
        cells[0].trim(),
        "字",
        "the first heading took it: {heading}"
    );
    assert!(cells[1].trim().is_empty(), "and only it: {heading}");

    // Standing on a blank line uses it rather than pushing one more in.
    let mut ed = typed("前文。\n\n後文。\n");
    press(&mut ed, "gg");
    press(&mut ed, "j");
    ed.execute(":table 2 2").unwrap();
    let text = ed.current_buffer().text();
    assert!(
        !text.contains("\n\n\n"),
        "no line the writer did not ask for: {text:?}"
    );

    // **In the middle of a paragraph it refuses**, so as not to break a
    // paragraph by accident. Putting the table under the line instead would be
    // a guess at where the paragraph ends.
    let mut ed = typed("那年冬天，雪下得比往常都早。\n");
    press(&mut ed, "gg");
    ed.execute(":table 2 2").unwrap();
    assert_eq!(ed.current_buffer().text(), "那年冬天，雪下得比往常都早。\n");
    assert_eq!(ed.status(), say!("table.needs-a-blank-line"));

    // Leading spaces are still a blank line: `trim` is the judge.
    let mut ed = typed("前文。\n   \n");
    press(&mut ed, "ggj");
    ed.execute(":table 2 2").unwrap();
    assert!(ed.current_buffer().text().contains('|'), "{}", ed.status());

    // Two numbers, and only sane ones.
    let mut ed = typed("\n");
    assert!(ed.execute(":table 0 4").is_err());
    assert!(ed.execute(":table 4 99").is_err());
    // On its own it is a small one rather than an error.
    assert!(ed.execute(":table").is_ok());
}

#[test]
fn aligning_a_table_measures_what_the_terminal_draws() {
    // 「重排對齊」 that counts characters leaves a column of 漢字 ragged:
    // 木 is one character and two cells, and a table lines up in cells.
    let mut ed = typed("| 字 | 拆分 | 說明 |\n| --- | --- | --- |\n| 木 | 木 | 樹 |\n| 相 | ⿰木目 | 看 |\n| a | bb | ccc |\n");
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tF");
    let text = ed.current_buffer().text();
    let widths: Vec<usize> = text.lines().map(yumete_cjk::str_width).collect();
    assert!(
        widths.windows(2).all(|w| w[0] == w[1]),
        "every row is the same width on the terminal:\n{text}"
    );
}

/// A table's padding is a walk down every row of it, and the caret only
/// changes the answer under 所見即所得 — so under `:render basic` moving the
/// caret must not throw the walk away.
///
/// Told by poisoning the memo: what comes back second is what was
/// remembered, or it was worked out again.
#[test]
fn moving_the_caret_does_not_throw_a_table_s_padding_away() {
    let mut ed = typed("| 甲 | 乙 |\n| --- | --- |\n| 一 | 二 |\n");
    assert!(
        !ed.drawn_on_line(2).is_empty(),
        "the short row is padded out"
    );

    let poison = |ed: &Editor| {
        let mut held = ed.pad_cache.borrow_mut();
        let (_, runs) = held.as_mut().expect("the walk is remembered");
        for row in runs.runs.iter_mut() {
            *row = vec![(0, "毒".to_string())];
        }
    };

    poison(&ed);
    ed.on_key(Key::Char('j'));
    assert_eq!(
        ed.drawn_on_line(2),
        vec![(0, "毒".to_string())],
        "`:render basic` hides the same runs wherever the caret is",
    );

    // 所見即所得 puts markup back under the selection, so there the answer
    // really does move with the caret and the memo has to go.
    ed.execute(":render full").unwrap();
    assert!(!ed.drawn_on_line(2).is_empty());
    poison(&ed);
    ed.on_key(Key::Char('k'));
    assert_ne!(
        ed.drawn_on_line(2),
        vec![(0, "毒".to_string())],
        "under 所見即所得 the caret decides what comes off the row",
    );
}

/// **A stopwatch on typing in a table** (#316) — `#[ignore]`d; it prints.
///
/// `cargo test -p yumete-core --release the_cost_of_a_key_in_a_table -- --ignored --nocapture`
#[test]
#[ignore]
fn the_cost_of_a_key_in_a_table() {
    use std::time::Instant;
    for rows in [500usize, 2000, 5000] {
        let mut text = String::from("| 名 | 註 |\n| --- | --- |\n");
        for i in 0..rows {
            text.push_str(&format!("| 第{i}行 | 甲乙丙丁 |\n"));
        }
        let dir = tmp().join(format!("yumete-padbench-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join(format!("t{rows}.md"));
        std::fs::write(&doc, &text).unwrap();

        let mut ed = Editor::new();
        ed.open_file(&doc).unwrap();
        ed.set_wrap_width(120);
        ed.set_page(50, 120);
        ed.execute(":20").unwrap();
        // The padding only exists when the page squares the table up.
        assert!(ed.enter_table(), "{}", ed.status());
        assert!(ed.table_padding_on(), "the padding is what this measures");
        ed.on_key(Key::Char('i'));
        // Warm whatever wants warming.
        ed.on_key(Key::Char('甲'));

        let began = Instant::now();
        let n = 20;
        for _ in 0..n {
            ed.on_key(Key::Char('乙'));
        }
        println!(
            "{rows:>6} rows   {:>8.2} ms a key",
            began.elapsed().as_secs_f64() * 1000.0 / n as f64
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// A step down a table costs the same whatever the table is long (#320).
///
/// **A ratio, on purpose.** A wall-clock bar would say more about the machine
/// than about the code; what this guards is a shape — three walks of the
/// whole table on every keystroke — and a shape shows up as「eight times the
/// rows, eight times the time」whatever the machine. With the walks, that
/// ratio is about twenty; without them, under one — the bigger table is if
/// anything the faster, because its rows are the ones the caches were warmed
/// on. The bar is three.
///
/// The page is left undivided, as a headless caller leaves it (`:shot`,
/// `--figure`, this test): that is the worst case, because the window a table
/// is measured over would stretch from the top of the screen to wherever the
/// cursor has got to.
#[test]
fn a_step_down_a_table_costs_the_same_however_long_it_is() {
    use std::time::{Duration, Instant};
    let dir = tmp().join(format!("yumete-rowcost-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cost = |rows: usize| -> Duration {
        let mut text = String::from("| 字 | 讀音 |\n| -- | ---- |\n");
        for i in 0..rows {
            text.push_str(&format!("| 木{i} | mu   |\n"));
        }
        let doc = dir.join(format!("t{rows}.md"));
        std::fs::write(&doc, &text).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&doc).unwrap();
        ed.set_page(50, 80);
        ed.goto_line(rows / 4);
        assert!(ed.enter_table(), "the table opened");
        ed.on_key(Key::Char('T'));
        for _ in 0..5 {
            ed.on_key(Key::Char('j'));
        }
        let n = 200;
        let began = Instant::now();
        for _ in 0..n {
            ed.on_key(Key::Char('j'));
        }
        began.elapsed() / n
    };
    // The first table pays for whatever the process has not warmed up yet, so
    // it is thrown away rather than measured.
    cost(1_000);
    // Best of three apiece: reproduced red under load at 411µs against 108µs, where the
    // same pair unloaded is well inside the bound. See [`best_of`].
    let small = best_of(3, || cost(1_000));
    let big = best_of(3, || cost(8_000));
    std::fs::remove_dir_all(&dir).ok();
    // **Why four.** Measured unloaded, five runs: the ratio is **0.91–0.94** — eight
    // times the rows genuinely cost the same, which is the whole claim. The regression
    // this guards (a `j` reading the table again) would make it about **8**, so four
    // sits with four times the headroom under it and half the distance to the fault
    // above it. Three would be too close to the noise: a single unlucky sample under a
    // loaded `cargo test --workspace` can reach 3.8.
    assert!(
        big <= small * 4,
        "eight times the rows cost {big:?} against {small:?} — a `j` is reading the table again"
    );
}

/// What one `j` costs in a long table (#320). Run with
/// `cargo test --release -- --ignored the_cost_of_a_step_down_a_table --nocapture`.
///
/// Twice per size, because the answer must not depend on something the keys
/// have no business depending on: whether the page has been divided yet. The
/// front end hands over the top of the screen every frame, and a caller that
/// draws nothing — `:shot`, `--figure`, a test — never does.
#[test]
#[ignore = "a benchmark, not a test"]
fn the_cost_of_a_step_down_a_table() {
    use std::time::Instant;
    for rows in [500usize, 5_000, 10_000] {
        let mut text = String::from("| 字 | 讀音 |\n| -- | ---- |\n");
        for i in 0..rows {
            text.push_str(&format!("| 木{i} | mu   |\n"));
        }
        let dir = tmp().join(format!("yumete-rowbench-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join(format!("t{rows}.md"));
        std::fs::write(&doc, &text).unwrap();
        for scrolls in [true, false] {
            let mut ed = Editor::new();
            ed.open_file(&doc).unwrap();
            ed.set_page(50, 80);
            ed.goto_line(rows / 2);
            assert!(ed.enter_table());
            ed.on_key(Key::Char('T'));
            for _ in 0..5 {
                ed.on_key(Key::Char('j'));
            }
            let n = 50;
            let began = Instant::now();
            for _ in 0..n {
                if scrolls {
                    ed.set_page_top(ed.cursor_line().saturating_sub(25));
                }
                ed.on_key(Key::Char('j'));
            }
            let each = began.elapsed().as_secs_f64() * 1000.0 / n as f64;
            let page = match scrolls {
                true => "page follows",
                false => "page undivided",
            };
            println!("{rows:>6} rows  {page:<15} {each:>8.3} ms a `j`");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// **表格不折行，不等光標站進去**。
///
/// `:info` 印出來的表格，開檔就不折行，不是點了檔裏某處纔不折。`table_lines_at` 不能
/// 要 `self.table` 先存在——它只在光標站到 `|` 行上那一刻才建。
#[test]
fn a_markdown_table_does_not_wrap_before_the_cursor_has_been_in_it() {
    let mut ed = typed(
        "# 題\n\n| 一個很長很長的欄位名字 | 另一個很長很長的值 |\n| --- | --- |\n| 位置 | x |\n",
    );
    ed.set_wrap_width(40);
    assert!(ed.table().is_none(), "光標在標題那行，表格視圖還没建");
    for line in 2..=4 {
        assert!(ed.table_row_at(line), "第 {line} 行是表格的一行，不該折");
    }
    // 散文與標題照舊折。
    assert!(!ed.table_row_at(0), "標題不是表格");
    assert!(!ed.table_row_at(1), "空行不是表格");
    // 走進去再走出來，答案不變。
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('j'));
    assert!(ed.table_row_at(2));
    ed.on_key(Key::Char('k'));
    ed.on_key(Key::Char('k'));
    assert!(ed.table_row_at(2), "走出來了也還是表格");
}

/// 引在圍欄裏的表格是「表格的例子」，照舊折行（手冊裏好幾張）。
#[test]
fn a_table_quoted_in_a_fence_still_wraps() {
    let mut ed = typed("```\n| a | b |\n| --- | --- |\n```\n");
    ed.set_wrap_width(40);
    assert!(!ed.table_row_at(1), "圍欄裏的不算表格");
}

/// **A two-line value is refused by a `|` table, whole.**
///
/// Written in, it would break the row in two; split into two values, every
/// cell below would move down. Neither is a paste, so nothing is written.
#[test]
fn a_pipe_table_refuses_a_column_holding_a_line_break() {
    let dir = tmp().join(format!("yumete-pipe-refuses-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("s.csv");
    let md = dir.join("m.md");
    std::fs::write(&csv, "名,值\n一,甲\n二,\"兩行\n的值\"\n").unwrap();
    let table = "前言。\n\n| 名 | 值 |\n| --- | --- |\n| 子 | 丑 |\n| 寅 | 卯 |\n\n後記。\n";
    std::fs::write(&md, table).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "l ty");
    ed.open_file(&md).unwrap();
    press(&mut ed, "jjl tp");
    assert_eq!(ed.status(), say!("table.column-value-has-a-line-break", 3));
    assert_eq!(ed.current_buffer().text(), table, "not one cell written");
}

/// **A GFM table without outer pipes is read, coloured and lined up**:
/// `Space t F` writes the pipes in.
#[test]
fn a_table_without_outer_pipes_is_a_table() {
    let mut ed = markdown("姓 | 名\n--- | ---\n李 | 白\n\n一句话 | 不是表格\n");
    assert!(
        matches!(ed.block_of(0), crate::markdown::Block::Table { .. }),
        "{:?}",
        ed.block_of(0)
    );
    assert!(matches!(
        ed.block_of(2),
        crate::markdown::Block::Table { .. }
    ));
    assert!(
        !matches!(ed.block_of(4), crate::markdown::Block::Table { .. }),
        "a bar in prose"
    );
    assert!(ed.md_row_at(2));
    assert!(!ed.md_row_at(4));
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tF");
    let text = ed.current_buffer().text().to_string();
    for line in text.lines().take(3) {
        assert!(line.starts_with('|') && line.ends_with('|'), "{line:?}");
    }
    assert_eq!(
        crate::mdtable::split(text.lines().next().unwrap()),
        ["姓", "名"]
    );
}

/// A squared-up table of fruit with an empty cell, the grid open and the
/// caret in that cell: row 3, the second column.
fn fruit_with_an_empty_cell() -> Editor {
    let mut ed = typed("| 果 | 色 |\n| -- | -- |\n| 梨 |    |\n| 桃 | 紅 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    ed.on_key(Key::Tab);
    assert_eq!(ed.cell_position(), Some((2, 1)));
    ed
}

/// The text of line `line`, without its break.
fn row_text(ed: &Editor, line: usize) -> String {
    ed.current_buffer()
        .rope()
        .line(line)
        .to_string()
        .trim_end_matches('\n')
        .to_string()
}

/// **A space is typed in a `|` cell like any letter**: a cell is its box,
/// wall to wall, so the letter after a space — which is padding the moment
/// it is typed — still lands in the cell. Into an empty cell, and at the
/// end of a filled one; leaving Insert lays the table out again with the
/// inner space kept, and the caret in the cell it was typed in.
#[test]
fn a_space_is_typed_in_a_pipe_cell() {
    let mut ed = fruit_with_an_empty_cell();
    press(&mut ed, "ia b");
    assert_eq!(ed.status(), "", "nothing refused");
    assert!(row_text(&ed, 2).contains("a b"), "{}", row_text(&ed, 2));
    ed.on_key(Key::Esc);
    assert_eq!(row_text(&ed, 2), "| 梨 | a b |");
    assert_eq!(row_text(&ed, 3), "| 桃 | 紅  |", "the table square");
    assert_eq!(ed.cell_position(), Some((2, 1)), "the caret in its cell");
    let (a, b) = ed.row_cells(2)[1];
    let at = ed.caret() - ed.current_buffer().rope().line_to_char(2);
    assert!((a..b).contains(&at), "on the content: {at} in {a}..{b}");

    // A word, a space and a word after what a cell already holds.
    let mut ed = fruit_with_an_empty_cell();
    ed.goto_line(4);
    ed.on_key(Key::Tab);
    assert_eq!(ed.cell_position(), Some((3, 1)));
    press(&mut ed, "A 透了 的");
    assert_eq!(ed.status(), "", "nothing refused");
    ed.on_key(Key::Esc);
    assert_eq!(row_text(&ed, 3), "| 桃 | 紅 透了 的 |");
    assert_eq!(ed.cell_position(), Some((3, 1)));
}

/// **Spaces at a cell's ends are its padding, and the ones inside it are
/// its text**: typed first they go when the table is laid out again, typed
/// between two words they stay, however many, and a full-width space
/// between two characters stays as well.
#[test]
fn spaces_inside_a_cell_are_kept_and_spaces_at_its_ends_are_padding() {
    let mut ed = fruit_with_an_empty_cell();
    press(&mut ed, "i  a  b ");
    assert_eq!(ed.status(), "", "nothing refused");
    ed.on_key(Key::Esc);
    assert_eq!(row_text(&ed, 2), "| 梨 | a  b |");
    assert_eq!(ed.cell_position(), Some((2, 1)));

    let mut ed = fruit_with_an_empty_cell();
    press(&mut ed, "i青\u{3000}白");
    assert_eq!(ed.status(), "", "nothing refused");
    ed.on_key(Key::Esc);
    assert_eq!(row_text(&ed, 2), "| 梨 | 青\u{3000}白 |");

    // A space alone, then out and in again: the cell is still empty, and
    // still takes a letter.
    let mut ed = fruit_with_an_empty_cell();
    press(&mut ed, "i ");
    ed.on_key(Key::Esc);
    assert_eq!(ed.cell_position(), Some((2, 1)), "the caret in its cell");
    press(&mut ed, "i綠");
    assert_eq!(ed.status(), "", "nothing refused");
    ed.on_key(Key::Esc);
    assert_eq!(row_text(&ed, 2), "| 梨 | 綠 |");
}

/// **Text still may not land outside a row's walls**: before its first
/// pipe or after its last the line would stop being a row. Every place
/// between them is a cell's, both sides of each wall; a line of prose
/// under the table refuses nothing.
#[test]
fn text_outside_a_rows_walls_is_still_refused() {
    let mut ed = fruit_with_an_empty_cell();
    let rope = ed.current_buffer().rope().clone();
    let start = rope.line_to_char(2);
    let row: Vec<char> = row_text(&ed, 2).chars().collect();
    let refused = Some(say!("table.not-inside-a-cell"));
    assert_eq!(ed.cell_refuses_text_at(Some(start), "x"), refused, "before");
    assert_eq!(
        ed.cell_refuses_text_at(Some(start + row.len()), "x"),
        refused,
        "after the closing pipe"
    );
    for at in 1..row.len() {
        assert_eq!(
            ed.cell_refuses_text_at(Some(start + at), "x"),
            None,
            "between the walls, at {at} of {:?}",
            row_text(&ed, 2)
        );
    }
    // And typed there for real: `I` in the first cell writes after the wall.
    ed.on_key(Key::BackTab);
    press(&mut ed, "I雪 ");
    assert_eq!(ed.status(), "", "nothing refused");
    ed.on_key(Key::Esc);
    assert_eq!(row_text(&ed, 2), "| 雪 梨 |    |");
    assert!(row_text(&ed, 2).starts_with('|'), "still a row");
}

/// **A delimited table takes a space wherever it took one**: its cells
/// run delimiter to delimiter, and nowhere on a record is outside one.
#[test]
fn a_delimited_cell_takes_spaces_as_before() {
    let dir = tmp().join(format!("yumete-csv-spaces-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("orchard.csv");
    std::fs::write(&csv, "果,色\n梨,\n桃,紅\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    ed.goto_line(2);
    ed.on_key(Key::Tab);
    assert_eq!(ed.cell_position(), Some((1, 1)));
    press(&mut ed, "ia b ");
    assert_eq!(ed.status(), "", "nothing refused");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "果,色\n梨,a b \n桃,紅\n");
    let rope = ed.current_buffer().rope().clone();
    for at in rope.line_to_char(1)..rope.line_to_char(2) {
        assert_eq!(ed.cell_refuses_text_at(Some(at), "x"), None, "{at}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A scroll measures every row of a table on the same window.** Only the
/// rows on the page are measured, so a scroll that brings a wider cell in
/// widens its column — for a row that was on the page already as much as for
/// the row that came in, in the same frame, or the columns jump twice.
#[test]
fn a_scroll_measures_every_row_on_the_window_the_page_now_shows() {
    let mut text = String::from("|名|值|\n|---|---|\n");
    for i in 0..60 {
        let name = if i == 10 {
            "很長很長很長的名字".to_string()
        } else {
            i.to_string()
        };
        text.push_str(&format!("|{name}|x|\n"));
    }
    let open = |top: usize| {
        let mut ed = Editor::new();
        ed.add_buffer(crate::Buffer::from_text(&text));
        ed.current_buffer_mut()
            .set_syntax(crate::syntax::Syntax::Markdown);
        ed.set_page(10, 80);
        ed.set_page_top(top);
        ed
    };
    let mut scrolled = open(0);
    let before = scrolled.drawn_runs_on_line(8);
    scrolled.set_page_top(5);
    let fresh = open(5).drawn_runs_on_line(8);
    assert_ne!(before, fresh, "the wide cell on line 12 widens the column");
    assert_eq!(scrolled.drawn_runs_on_line(8), fresh);
}
