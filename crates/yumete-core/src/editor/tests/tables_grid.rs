//! The grid: walking and editing cells and records, the cell layer, and what
//! each key means inside a table.

use super::*;

/// **A record written over several lines is one row, wherever it sits.**
///
/// A field holding a line break is one record (RFC 4180 §2.6), drawn as one
/// row with the right number of columns. What this pins is a record **away
/// from the first line**: there `viewport.top` is not 0 and the scroll is
/// taken, and a continuation line read as a row start would put
/// `line two of seven"` in **column 1** of the detail panel and measure the
/// first column's width against it.
///
/// One rule in three places: a line may be a continuation line, and anything
/// that names a grid row by a line has to normalise to the record's first
/// line ([`Editor::table_row_start`]).
#[test]
fn a_record_over_several_lines_is_one_row_wherever_it_sits() {
    let dir = tmp().join(format!("yumete-record-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Six plain records, then one holding a line break in its fifth field,
    // then three more — not a record on line 1.
    let mut text = String::from("c1,c2,c3,c4,c5,c6\n");
    for i in 1..=10 {
        match i {
            7 => text.push_str("r7a,r7b,r7c,r7d,\"line one\nline two\",r7f\n"),
            _ => text.push_str(&format!("r{i}a,r{i}b,r{i}c,r{i}d,r{i}e,r{i}f\n")),
        }
    }
    let csv = dir.join("seven.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    // Record 7 starts on file line 7 and spans two of them; the continuation
    // line names that same row rather than one of its own.
    assert_eq!(ed.record_height(7), 2);
    assert_eq!(
        ed.table_row_start(8),
        7,
        "line 8 is record 7's, not its own"
    );
    assert_eq!(ed.table_row_index(7), 6, "the seventh record, zero-based");
    assert_eq!(ed.table_row_index(8), 6, "and so is its continuation line");

    // **Read from either of its lines, the record cuts into six fields** —
    // and the fifth is the one the writer broke, not the first.
    for line in [7, 8] {
        let source = ed.row_source(line);
        let cells = ed.row_cells(line);
        assert_eq!(cells.len(), 6, "line {line}: {source:?}");
        let shown: Vec<String> = cells.iter().map(|&s| ed.cell_shown(&source, s)).collect();
        assert_eq!(
            shown[0], "r7a",
            "line {line}: column 1 is the record's first field"
        );
        assert_eq!(shown[4], "line one\nline two", "line {line}");
        assert_eq!(shown[5], "r7f", "line {line}");
    }
    // The quotes are the file's syntax and the grid does not draw them.
    assert!(!ed.row_source(7).is_empty());
    assert!(ed
        .cell_shown(&ed.row_source(7), ed.row_cells(7)[4])
        .starts_with("line one"));

    // **`j` and `k` move one record a press**, in both directions. The page
    // already shows the whole record, so a press that stepped into its second
    // line would look like a press that did nothing.
    press(&mut ed, "gg");
    for want in 1..=10 {
        assert_eq!(ed.table_row_number(), want, "after {} × j", want - 1);
        press(&mut ed, "j");
    }
    for want in (1..=10).rev() {
        assert_eq!(ed.table_row_number(), want, "on the way back up");
        press(&mut ed, "k");
    }
}

/// **`Tab` walks the record's cells, not the written line's.**
///
/// `row_cells`, `cell_span`, `cell_box`, `cell_position` and `go_to_cell` all
/// measure in **the record**, not in the caret's own line. On a record's first
/// line the two agree; one line further down they are out by the length of
/// everything above, and the record's second written line would be walked as
/// though it were a row of its own — `Tab` going 5 → 3 → 4 → 5 → 1.
#[test]
fn tab_walks_the_cells_of_the_record_not_of_the_line() {
    let dir = tmp().join(format!("yumete-tabwalk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("c1,c2,c3,c4,c5,c6\n");
    for i in 1..=10 {
        match i {
            7 => text.push_str("r7a,r7b,r7c,r7d,\"line one\nline two\",r7f\n"),
            _ => text.push_str(&format!("r{i}a,r{i}b,r{i}c,r{i}d,r{i}e,r{i}f\n")),
        }
    }
    let csv = dir.join("tabwalk.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    // **The caret on the continuation line is still in the record's fifth
    // field** — it is the second half of the cell the writer broke.
    let second = ed.current_buffer().rope().line_to_char(8);
    ed.move_head(second);
    assert_eq!(ed.cell_position(), Some((7, 4)), "{}", ed.status());

    // Walk the record cell by cell.
    press(&mut ed, "gg");
    for _ in 0..6 {
        press(&mut ed, "j");
    }
    assert_eq!(ed.table_row_number(), 7, "{}", ed.status());
    for want in 1..6 {
        ed.on_key(Key::Tab);
        assert_eq!(
            ed.cell_position().map(|(_, c)| c),
            Some(want),
            "Tab 第 {want} 次：{}",
            ed.status()
        );
        assert_eq!(ed.table_row_number(), 7, "still in record 7");
    }
    // Off the end of the record and into the next one, not back into itself.
    ed.on_key(Key::Tab);
    assert_eq!(ed.table_row_number(), 8, "{}", ed.status());
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(0));

    let _ = std::fs::remove_dir_all(&dir);
}

/// **The 記錄 panel waits to be asked, and goes when you leave the row.**
///
/// It is not on by default; `␣i` turns it on for this row (as `␣k` does for a
/// definition), and when the cursor leaves the row it disappears. Every kind
/// of info in the right sidebar follows the same logic, so `␣i` and `␣I`
/// differ in *where* they put it and in nothing else.
///
/// `:instant-info record` is still the way to have it always, untouched.
#[test]
fn the_record_panel_is_asked_for_and_lasts_one_row() {
    let dir = tmp().join(format!("yumete-panel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("rows.csv");
    // A multi-line record among plain ones: walking inside *it* is still the
    // same row, which is the half a one-line record cannot show.
    let text = "y,a,n\n1751,,116\n1765,\"one\ntwo\",130\n1769,,134\n";
    std::fs::write(&csv, text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    let shown = |ed: &Editor| ed.info_now() == Some(crate::sidebar::Info::Record);
    assert!(!shown(&ed), "nothing opens by itself");

    for key in [" i", " I"] {
        press(&mut ed, "gg");
        press(&mut ed, key);
        assert!(shown(&ed), "{key} asks for it");
        // Along the row it is still that row's question.
        ed.on_key(Key::Tab);
        assert!(shown(&ed), "{key}: still the same row after Tab");
        // Off the row it is gone.
        press(&mut ed, "j");
        assert!(!shown(&ed), "{key}: left the row");
        // Pressing it twice puts it away.
        press(&mut ed, key);
        assert!(shown(&ed), "{key} again");
        press(&mut ed, key);
        assert!(!shown(&ed), "{key} twice puts it away");
    }

    // A record written over two lines is **one** row: walking from its first
    // line to its second does not leave it.
    press(&mut ed, "gg");
    press(&mut ed, "j");
    assert_eq!(ed.table_row_number(), 2, "the two-line record");
    press(&mut ed, " i");
    assert!(shown(&ed));
    // ⚠ Counted, not a fixed number of presses: which cell along the row a
    // `j` lands in is the goal column's to say, and `Tab` sets that goal — so
    // a fixed two presses would walk off the end of the record instead of onto
    // its second line. What this is about is the step that *crosses* onto the
    // second written line, whichever cell that is.
    let first = ed.cursor_line();
    for i in 0.. {
        assert!(
            i < 6,
            "`Tab` never reached the record's second written line"
        );
        ed.on_key(Key::Tab);
        if ed.cursor_line() != first {
            break;
        }
    }
    assert_eq!(
        ed.table_row_number(),
        2,
        "its second written line is still its row"
    );
    assert!(shown(&ed), "its second written line is still its row");
    press(&mut ed, "j");
    assert!(!shown(&ed), "and the record after it is not");

    // `:instant-info record` is the way to have it always — asked or not.
    ed.execute(":instant-info record").unwrap();
    press(&mut ed, "gg");
    assert!(shown(&ed), "instant means instant: {}", ed.status());
    press(&mut ed, "j");
    assert!(shown(&ed), "and it does not expire with the row");
}

/// **A file whose rows each hold an unpaired quote still walks straight.**
///
/// The symptoms this guards against are a row far down the file drawing
/// record 7's text, and `k` walking 7 → 1 → 6 → 5. The shape: a field whose
/// content is a lone `"` opens a field that never closes on its line, so
/// **every** such line reports 「runs on」.
///
/// Warning: `record_first` must not walk *backwards* while the line above runs
/// on — on a file like this that walk collapses (`k` goes 4 → 2 → 1 → 1 → 1
/// and `j` to the bottom reaches row 4 of 17). Boundaries are scanned forward
/// from the header, so there is nothing to collapse — those rows join into
/// records, which is what RFC 4180 says they are, and the walk is one row a
/// press either way.
#[test]
fn rows_holding_an_unpaired_quote_still_walk_one_row_a_press() {
    let dir = tmp().join(format!("yumete-stray-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("c1,c2,c3\n");
    for i in 1..=20 {
        match (3..=8).contains(&i) {
            true => text.push_str(&format!("r{i}a,\",r{i}c\n")),
            false => text.push_str(&format!("r{i}a,r{i}b,r{i}c\n")),
        }
    }
    let csv = dir.join("stray.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    // Down to the bottom and back up, one row a press, never jumping.
    press(&mut ed, "gg");
    let mut seen = vec![ed.table_row_number()];
    for _ in 0..30 {
        press(&mut ed, "j");
        seen.push(ed.table_row_number());
    }
    let bottom = *seen.last().expect("walked");
    assert!(
        bottom > 4,
        "`j` reached row {bottom}, which the backward walk capped at 4"
    );
    for pair in seen.windows(2) {
        assert!(
            pair[1] == pair[0] || pair[1] == pair[0] + 1,
            "`j` went {} → {}: {seen:?}",
            pair[0],
            pair[1]
        );
    }
    let mut back = vec![ed.table_row_number()];
    for _ in 0..30 {
        press(&mut ed, "k");
        back.push(ed.table_row_number());
    }
    assert_eq!(*back.last().expect("walked"), 1, "`k` came home: {back:?}");
    for pair in back.windows(2) {
        assert!(
            pair[1] == pair[0] || pair[1] + 1 == pair[0],
            "`k` went {} → {}: {back:?}",
            pair[0],
            pair[1]
        );
    }
}

/// **Every way of saying 「go to row 40」 lands on row 40.**
///
/// Inside the full-window grid the window is bounded and the rule the gutter
/// already keeps is that every number in sight means a row of *this table*.
/// A record holding a line break puts the file's lines one ahead of the
/// table's rows, so `:40`, `40G` and `␣t40g` all count in table rows, as the
/// gutter does, never in file lines.
#[test]
fn every_way_of_going_to_a_grid_row_lands_on_that_row() {
    let dir = tmp().join(format!("yumete-goto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("c1,c2,c3\n");
    for i in 1..=40 {
        match i {
            7 => text.push_str("r7a,\"line one\nline two\",r7c\n"),
            _ => text.push_str(&format!("r{i}a,r{i}b,r{i}c\n")),
        }
    }
    let csv = dir.join("goto.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    // …and the same file with no line break in it anywhere, as the control.
    // Warning: **the control is the half that matters.** My first fix put the row →
    // line translation inside `move_to_line`, which a dozen callers hand a
    // 1-based *file line* — so `gg` landed a row low in **every** table, this
    // one included, and only a case with nothing special in it says so.
    let mut plain = String::from("c1,c2,c3\n");
    for i in 1..=40 {
        plain.push_str(&format!("r{i}a,r{i}b,r{i}c\n"));
    }
    let flat = dir.join("plain.csv");
    std::fs::write(&flat, &plain).unwrap();
    let mut control = Editor::new();
    control.open_file(&flat).unwrap();
    assert!(control.enter_table(), "{}", control.status());

    // Every row, by every route, in both files: the row has to be the one
    // named — the number *and* the content under it.
    for (what, ed) in [("with a break", &mut ed), ("plain", &mut control)] {
        for want in [1usize, 2, 6, 7, 8, 20, 39, 40] {
            for how in ["colon", "G", "gg", "tg"] {
                match how {
                    // `:N` is the **file's** line N, in a grid as anywhere
                    // else — older than the grid, and pinned by two tests
                    // that have used it that way for months. Checked here so
                    // the difference between the two numbers is on the record
                    // rather than something to rediscover.
                    "colon" => {
                        let _ = ed.execute(&format!(":{want}")).unwrap();
                        assert_eq!(
                            ed.cursor_line() + 1,
                            want.min(ed.current_buffer().line_count()),
                            "{what}: `:{want}` is the file's line"
                        );
                        continue;
                    }
                    "G" => press(ed, &format!("{want}G")),
                    // `gg` takes no count: it is row 1 and nothing else, and
                    // it is how the broken `move_to_line` showed itself.
                    "gg" => {
                        press(ed, "gg");
                        assert_eq!(ed.table_row_number(), 1, "{what}: gg is row 1");
                        continue;
                    }
                    _ => press(ed, &format!(" t{want}g")),
                }
                assert_eq!(ed.table_row_number(), want, "{what}: {how} to row {want}");
                let source = ed.row_source(ed.table_row_start(ed.cursor_line()));
                let first = ed.cell_shown(&source, ed.row_cells(ed.cursor_line())[0]);
                assert_eq!(
                    first,
                    format!("r{want}a"),
                    "{what}: {how} to row {want}: {source:?}"
                );
            }
        }
    }
}

/// **<kbd>Enter</kbd> inside a cell makes a line break, and the editor puts
/// the quotes there**: anything can be typed into a cell, and the quotes are
/// the editor's business.
///
/// And takes them away again: a pair that is no longer earning its place goes
/// with the line break that asked for it, which is
/// [`crate::table::quote_for`]'s own rule — quoted only when it has to be.
#[test]
fn a_line_break_typed_into_a_cell_quotes_the_field() {
    let dir = tmp().join(format!("yumete-cellbreak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("break.csv");
    std::fs::write(&csv, "name,note\n一,第一條\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "ggl");
    assert_eq!(ed.record_height(1), 1, "one line to begin with");

    press(&mut ed, "i");
    ed.on_key(Key::Enter);
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "name,note\n一,\"\n第一條\"\n",
        "the field is quoted around the break"
    );
    assert_eq!(ed.record_height(1), 2, "two lines of the file");
    assert_eq!(ed.row_cells(1).len(), 2, "one row of the grid");

    // Take the break away and the quotes go with it. The caret after `i` is
    // on the break itself — it is the value's first character — so this is
    // the forward delete.
    press(&mut ed, "i");
    ed.on_key(Key::Delete);
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "name,note\n一,第一條\n",
        "{}",
        ed.status()
    );
    assert_eq!(ed.record_height(1), 1);
    std::fs::remove_dir_all(&dir).ok();
}

/// **A record over several lines types like any other.**
///
/// Warning: the caret inside a cell is counted in the **value**, so the span
/// it edits must be the value too, not the span with the quotes — otherwise
/// typing lands in front of the opening `"`, `alpha,"first line` becomes
/// `alpha,ZZ"first line` and the record stops parsing. Both ends are the
/// value ([`Editor::value_span`]).
#[test]
fn a_record_over_several_lines_types_like_any_other() {
    let dir = tmp().join(format!("yumete-recordrw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("rw.csv");
    let text = "name,note,n\nalpha,\"first line\nsecond line\",1\nbravo,plain,2\n";
    std::fs::write(&csv, text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    // Into the quoted cell: the caret lands on the value's first character,
    // not on the `"` in front of it.
    press(&mut ed, "ggl");
    press(&mut ed, "iZZ");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("\"ZZfirst line\n"),
        "{:?}",
        ed.current_buffer().text()
    );
    assert_eq!(
        ed.row_cells(1).len(),
        3,
        "the record still has three fields"
    );

    // The plain record below it types as it always did.
    press(&mut ed, "j0");
    press(&mut ed, "iZZ");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("ZZbravo"),
        "{:?}",
        ed.current_buffer().text()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`Enter` into a quoted cell lands in the value.**
///
/// Warning: the walls must not come from `cell_span`, which carries the
/// quotes — then the near wall of a quoted field is the opening `"`, one
/// `i X` writes `X` *outside* the value, `write_the_cell` quotes what it reads
/// back and `"first line"` is written as `"X""first line"""`, the field's own
/// quotes turned into escaped ones. Typing from the top layer asks the value
/// (`insert_bounds`), so only this door can show it.
#[test]
fn enter_into_a_quoted_cell_lands_on_the_value() {
    let dir = tmp().join(format!("yumete-entercell-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("q.csv");
    std::fs::write(&csv, "name,note,n\nalpha,\"first line\nsecond line\",1\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    press(&mut ed, "ggl");
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("f"),
        "the caret is on the value's first character, not the quote"
    );
    press(&mut ed, "iX");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer()
            .text()
            .contains("\"Xfirst line\nsecond line\",1"),
        "{:?}",
        ed.current_buffer().text()
    );
    assert_eq!(
        ed.row_cells(1).len(),
        3,
        "and the row still has three cells"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A cell nobody changed comes out of Insert byte for byte.**
///
/// `tidy_the_cell` rewrites a cell on the way out of Insert so the quotes are
/// the editor's to add and drop. Warning: the span *between* the quotes is
/// still the file's own text, where one `"` of the value is written `""`, so
/// it is not the value — handing it to `quote_for` would escape it a second
/// time, turning `"he said ""ok"""` into `"he said """"ok"""""` on an `i`
/// `Esc` with nothing typed, and doubling it again on every later visit. The
/// cell draws the same either way; only reading the file back shows it.
///
/// **Only a value holding a `"` can see this**: everywhere else the span
/// between the quotes *is* the value. `scripts/table_keys.py` sweeps the cell
/// shapes for it.
#[test]
fn insert_and_escape_leave_an_escaped_quote_exactly_as_it_was() {
    let dir = tmp().join(format!("yumete-requote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("q.csv");
    let before = "name,note\nA,\"he said \"\"ok\"\"\"\n";
    std::fs::write(&csv, before).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    press(&mut ed, "ggl");
    // `cell_text` hands back the file's own text, quotes and all — which is
    // exactly the thing that must not move.
    let source = "\"he said \"\"ok\"\"\"";
    assert_eq!(ed.cell_text(1, 1), source, "before anything");
    for round in 1..=3 {
        press(&mut ed, "i");
        ed.on_key(Key::Esc);
        assert_eq!(
            ed.current_buffer().text(),
            before,
            "round {round}: nothing was typed, so nothing may change"
        );
    }
    // …and a cell that *is* typed into still comes out escaped once.
    press(&mut ed, "iX");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.cell_text(1, 1),
        "\"Xhe said \"\"ok\"\"\"",
        "escaped once, not twice"
    );
    assert!(
        ed.current_buffer()
            .text()
            .contains("A,\"Xhe said \"\"ok\"\"\"\n"),
        "{:?}",
        ed.current_buffer().text()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A record short of the schema's columns goes back where it was cut
/// from**: what is cut is what is put back.
///
/// `x d` takes a ragged record away like any other — the cut side never asks
/// how many cells it had — so the put side must not want *exactly* the
/// table's width either (`put_takes_whole_rows`), or the pair is one-way: `P`
/// falls through to the ordinary cell guard and answers 「',' 是格與格的分隔」
/// about the record this very table has just given up.
///
/// Wider than the table is still refused — that is not a record this grid
/// gave up. `scripts/table_keys.py` covers the 欄數不齊 shape.
#[test]
fn a_record_short_of_its_columns_is_put_back_where_it_was_cut() {
    let dir = tmp().join(format!("yumete-ragged-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("g.csv");
    let before = "n,v,t\nA,one,X\nB,short\nC,three,Z\n";
    std::fs::write(&csv, before).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    press(&mut ed, "ggjxd");
    assert_eq!(
        ed.current_buffer().text(),
        "n,v,t\nA,one,X\nC,three,Z\n",
        "the ragged record is cut like any other"
    );
    press(&mut ed, "P");
    assert_eq!(ed.current_buffer().text(), before, "{}", ed.status());

    // …and a record **wider** than the table is still turned away: it is not
    // one this grid gave up, and every column past the last has nowhere to go.
    ed.set_register_for_test("D,four,W,extra\n");
    let now = ed.current_buffer().text();
    press(&mut ed, "P");
    assert_eq!(
        ed.current_buffer().text(),
        now,
        "nothing moved: {}",
        ed.status()
    );
    assert!(!ed.status().is_empty(), "and it said why");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A word motion lands on a grapheme, never inside one.**
///
/// A segmenter counts a combining mark as a thing of its own, so `w` and `e`
/// must step by grapheme as `l` and `x` do, or they stop *between* a letter
/// and its mark and the next `i` writes a character between the two: `m̀x`
/// becomes `mZ̀x`. Every line below is what **real helix 25.07** answers,
/// measured with `scripts/oracle/hx_keys.py`; the last two are the ordinary
/// text that must not move.
///
/// The shapes come from real data in `scripts/table_keys.py` — the 拆分表's
/// `pinyin` column holds twenty of these (`ê̄`, `m̩`, `ŋ̍`, `d͡z`).
#[test]
fn a_word_motion_lands_on_a_grapheme_never_inside_one() {
    for (text, keys, want) in [
        ("m\u{300}x yz\n", "w", "m\u{300}Zx yz\n"),
        ("m\u{300}x yz\n", "e", "m\u{300}Zx yz\n"),
        ("m\u{300}x yz\n", "ww", "m\u{300}x Zyz\n"),
        ("d\u{361}z yz\n", "w", "d\u{361}Zz yz\n"),
        ("d\u{361}z yz\n", "e", "d\u{361}Zz yz\n"),
        ("\u{5185}\u{fe00}x yz\n", "e", "\u{5185}\u{fe00}Zx yz\n"),
        ("ab m\u{300}x\n", "ee", "abZ m\u{300}x\n"),
        ("alpha beta\n", "e", "Zalpha beta\n"),
        ("alpha beta\n", "ee", "alphaZ beta\n"),
    ] {
        let mut ed = typed(text);
        press(&mut ed, keys);
        press(&mut ed, "iZ");
        ed.on_key(Key::Esc);
        assert_eq!(ed.current_buffer().text(), want, "{keys} on {text:?}");
    }
}

/// **A quoted cell's own `"` cannot be cut out from under it.**
///
/// vim's `X` cuts the character before the cursor, and on the first character
/// of `"甲,乙"` that character is the opening quote — which is not part of the
/// value but the editor's own mark that the value is quoted. Cutting it would
/// leave `二,甲,乙",B`: four columns in a table of three, with a quote left
/// standing. Emptying the whole cell takes the pair together and stays
/// allowed. Swept by `scripts/table_keys.py --preset vim`.
#[test]
fn a_quoted_cells_own_quote_is_not_cut_out_from_under_it() {
    let dir = tmp().join(format!("yumete-quote-wall-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("g.csv");
    let before = "n,v,t\nA,\"one,two\",X\n";
    std::fs::write(&csv, before).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    ed.execute(":keymap vim").unwrap();

    press(&mut ed, "ggl");
    press(&mut ed, "X");
    assert_eq!(ed.current_buffer().text(), before, "{}", ed.status());
    assert_eq!(ed.status(), say!("table.divider-cannot-be-deleted"));

    // Inside the cell it is the same quote and the same answer…
    ed.on_key(Key::Enter);
    press(&mut ed, "X");
    assert_eq!(ed.current_buffer().text(), before, "{}", ed.status());
    // …while a character of the value goes as it always did.
    press(&mut ed, "lX");
    assert_eq!(
        ed.current_buffer().text(),
        "n,v,t\nA,\"ne,two\",X\n",
        "{}",
        ed.status()
    );

    // And emptying the cell takes both quotes with it.
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "ggld");
    assert_eq!(
        ed.current_buffer().text(),
        "n,v,t\nA,,X\n",
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **At the cell layer a vim operator waits for its motion, and every motion
/// is 「this cell」.**
///
/// vim spells `c` and `d` as operators, so the motion key that follows has to
/// be taken by them: `s` is `@c{n}l`, and if `c` started insert on the spot
/// the `l` would be typed into the cell. `cw` must not leave a `w`, `cc` a
/// `c`, nor `dd` run two `d`s — on a record short of its columns the second
/// one would empty the cell the cursor had fallen back to.
/// Swept by `scripts/table_keys.py --preset vim`.
#[test]
fn a_vim_operator_at_the_cell_layer_waits_and_means_the_cell() {
    let dir = tmp().join(format!("yumete-cell-operator-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("g.csv");
    let before = "n,v,t\nA,one,X\nB,short\n";
    std::fs::write(&csv, before).unwrap();
    let open = || {
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        ed.execute(":keymap vim").unwrap();
        ed
    };

    for keys in ["ggls山", "gglcw山", "gglcc山"] {
        let mut ed = open();
        press(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert_eq!(
            ed.current_buffer().text(),
            "n,v,t\nA,山,X\nB,short\n",
            "{keys}: {}",
            ed.status()
        );
    }

    // A bare `d` waits, as it does in vim; `dd` and `dw` are the cell.
    let mut ed = open();
    press(&mut ed, "ggld");
    assert_eq!(ed.current_buffer().text(), before, "a bare `d` waits");
    press(&mut ed, "d");
    assert_eq!(
        ed.current_buffer().text(),
        "n,v,t\nA,,X\nB,short\n",
        "{}",
        ed.status()
    );

    // The record short of its columns keeps its first cell: one `dd` is one
    // operation, even though the first `d` would move the cursor there.
    let mut ed = open();
    press(&mut ed, "ggjjldd");
    assert_eq!(
        ed.current_buffer().text(),
        "n,v,t\nA,one,X\nB,\n",
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`j` walks the cell's own rows before it leaves the cell.**
///
/// `hjkl` stay within the cell in Normal and Insert, and `j`/`k` still go
/// across cells vertically — but a cell has rows of its own once a line break
/// is typed into one, and those come first: in a two-line field one `j` goes
/// to the second line, not the record below. On the last record the key is
/// not given back to the prose path, which would walk out of the bottom of the
/// grid and drop the caret in the first column — `j j` drifting a column left.
#[test]
fn j_walks_the_rows_inside_a_cell_before_the_cell_below() {
    let dir = tmp().join(format!("yumete-cellrows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("rows.csv");
    std::fs::write(&csv, "name,note,n\nalpha,\"one\ntwo\",1\nbravo,three,2\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    press(&mut ed, "ggl");
    ed.on_key(Key::Enter);
    let at = |ed: &Editor| ed.grapheme_at_cursor().unwrap_or_default();
    assert_eq!(at(&ed), "o", "on 「one」");
    press(&mut ed, "j");
    assert_eq!(at(&ed), "t", "the cell's second row, not the record below");
    press(&mut ed, "k");
    assert_eq!(at(&ed), "o", "and back up inside the cell");

    // Out of the cell only at its last row, and into the same column.
    press(&mut ed, "jj");
    assert_eq!(
        at(&ed),
        "t",
        "「three」 — the same column of the next record"
    );
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(1), "column kept");

    // **The last record keeps the caret.** Falling through to the prose path
    // here is what moved the caret out of the column.
    let was = ed.caret();
    press(&mut ed, "jjj");
    assert_eq!(ed.caret(), was, "nothing below the last record to step to");
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(1), "and no drift");
    std::fs::remove_dir_all(&dir).ok();
}

/// **`j` walks what is drawn, `gj` what is written** — the editor's own split
/// ([`Editor::move_textual_line`]), answered for one cell.
///
/// Under 折行 a cell too wide for the cap is drawn on more than one row, and
/// those rows are not in the file: `j` steps through them and `gj` steps over
/// the lot to the next record, exactly as they do over a wrapped paragraph.
#[test]
fn a_wrapped_cell_has_rows_for_j_that_gj_steps_over() {
    let dir = tmp().join(format!("yumete-wraprow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("wide.csv");
    // One logical line, two drawn rows: 40 letters against a cap of 32.
    let wide = "x".repeat(40);
    std::fs::write(&csv, format!("name,note\nalpha,{wide}\nbravo,short\n")).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    ed.set_cell_width(crate::editor::CellWidth::Wrap);

    press(&mut ed, "ggl");
    ed.on_key(Key::Enter);
    let column = |ed: &Editor| ed.caret() - ed.cell_here().unwrap().0;
    assert_eq!(column(&ed), 0);
    press(&mut ed, "j");
    assert_eq!(
        column(&ed),
        crate::mdtable::MAX_COLUMN,
        "`j` steps onto the cell's second drawn row"
    );
    assert_eq!(
        ed.cell_position().map(|(l, _)| l),
        Some(1),
        "still that record"
    );

    // `gj` from the top of the same cell has no line of the file to go to
    // inside it, so it is the next record.
    press(&mut ed, "k");
    press(&mut ed, "gj");
    assert_eq!(
        ed.cell_position().map(|(l, _)| l),
        Some(2),
        "`gj` steps over the drawn rows: {}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`j` in a wrapped cell lands where a drawn row starts** — between words,
/// at whatever width the grid drew the column, because the rows it walks are
/// cut by the breaker the grid draws with
/// ([`crate::mdtable::cell_drawn_rows`]).
///
/// Cut by character at the cap instead, `j` in a cell of English notes put
/// the caret in the middle of a word on the row below.
#[test]
fn j_in_a_wrapped_cell_lands_on_the_drawn_row_starts_at_any_width() {
    let dir = tmp().join(format!("yumete-wordrows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("notes.csv");
    let note =
        "The ferry leaves at dawn and returns before the tide turns again near the old stone pier";
    std::fs::write(&csv, format!("id,note\n1,{note}\n2,Short\n")).unwrap();
    // `None`: no frame has said a width, and the cap stands.
    for drawn in [None, Some(20), Some(45), Some(66)] {
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        ed.set_cell_width(crate::editor::CellWidth::Wrap);
        let width = drawn.unwrap_or(crate::mdtable::MAX_COLUMN);
        if let Some(w) = drawn {
            ed.note_drawn_columns(1, vec![3, w]);
        }
        let starts: Vec<usize> = crate::wrap::line_rows(note, width)
            .into_iter()
            .map(|(a, _)| a)
            .collect();
        assert!(starts.len() > 1, "{width}: the note wraps");

        press(&mut ed, "ggl");
        ed.on_key(Key::Enter);
        let column = |ed: &Editor| ed.caret() - ed.cell_here().unwrap().0;
        for &start in &starts[1..] {
            press(&mut ed, "j");
            assert_eq!(
                column(&ed),
                start,
                "{width}: `j` onto the start of a drawn row"
            );
            assert_eq!(
                ed.cell_position().map(|(l, _)| l),
                Some(1),
                "{width}: still that record"
            );
        }
        press(&mut ed, "j");
        assert_eq!(
            ed.cell_position().map(|(l, _)| l),
            Some(2),
            "{width}: out at the last row"
        );
        press(&mut ed, "k");
        assert_eq!(
            column(&ed),
            *starts.last().unwrap(),
            "{width}: `k` back in lands on the last drawn row's start"
        );
        for &start in starts[..starts.len() - 1].iter().rev() {
            press(&mut ed, "k");
            assert_eq!(
                column(&ed),
                start,
                "{width}: `k` onto the start of a drawn row"
            );
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **A drawn row is a row of the value as drawn**: a quoted field's `""` is
/// one `"` on the grid, so the rows are cut on that text and read back onto
/// the file — and a line the writer broke ends a row whatever its width.
#[test]
fn wrapped_cell_rows_follow_the_drawn_value_through_quotes_and_line_breaks() {
    let dir = tmp().join(format!("yumete-quoterows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("quoted.csv");
    // Drawn: `say ""no"" more words here` is `say "no" more words here`.
    std::fs::write(
        &csv,
        "id,note\n1,\"say \"\"no\"\" more words\nnext line\"\n2,x\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    ed.set_cell_width(crate::editor::CellWidth::Wrap);
    // `say "no" more ` fits 14; `words` goes down.
    ed.note_drawn_columns(1, vec![3, 14]);
    press(&mut ed, "ggl");
    ed.on_key(Key::Enter);
    let at = |ed: &Editor| ed.grapheme_at_cursor().unwrap_or_default();
    press(&mut ed, "j");
    assert_eq!(
        at(&ed),
        "w",
        "「words」 opens the second drawn row: {}",
        ed.status()
    );
    press(&mut ed, "j");
    assert_eq!(at(&ed), "n", "「next line」, the line the writer broke");
    press(&mut ed, "kk");
    assert_eq!(at(&ed), "s", "and back to the top");
    std::fs::remove_dir_all(&dir).ok();
}

/// **Leaving Insert comes to rest on a character of the cell**, and an empty
/// cell has none to name.
///
/// `a` ends with the caret one past the cell's last character, which in a
/// delimited file is the delimiter — and the status line must not read it out
/// as this cell's own character (「`,` U+002C」). The same position is what an
/// empty cell's caret always sits on, and there the readout has to say nothing
/// rather than name the separator.
#[test]
fn the_caret_comes_to_rest_inside_the_cell_it_typed_in() {
    let dir = tmp().join(format!("yumete-restcell-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("rest.csv");
    std::fs::write(&csv, "name,note\nalpha,beta\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    press(&mut ed, "gg");
    press(&mut ed, "a");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("a"),
        "the cell's last character, not the delimiter after it"
    );

    // An empty cell: nothing to name, so nothing is named.
    press(&mut ed, "ld");
    assert_eq!(
        ed.cell_text(1, 1),
        "",
        "the cell was cleared: {}",
        ed.status()
    );
    assert_eq!(
        ed.grapheme_at_cursor(),
        None,
        "an empty cell holds no character"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`h` and `l` cross a line break of the cell's own**, in Normal as well:
/// `l` goes on past the LF mark (hard wrap) in the cell.
///
/// A record over several lines is several *file* lines, and a clamp that keeps
/// `h`/`l` on one line would keep them on one of the cell's own written lines
/// — while the grid draws those lines one under the other inside the one cell.
/// The caret would reach the character before the break and stop, and the
/// writing under it could only be reached with `j`.
#[test]
fn hl_cross_a_break_the_writer_typed_and_stop_at_the_cells_walls() {
    let dir = tmp().join(format!("yumete-cellbreak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("break.csv");
    let text = "name,note,n\nalpha,\"first line\nsecond\",1\n";
    std::fs::write(&csv, text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    press(&mut ed, "ggl");
    ed.on_key(Key::Enter);
    // `cell_text` is the source, quotes and all; the caret is in the value.
    assert_eq!(ed.cell_text(1, 1), "\"first line\nsecond\"");
    assert_eq!(ed.grapheme_at_cursor().as_deref(), Some("f"));
    // Nine steps along the written line, and the tenth over the break the grid
    // draws as `␊`.
    press(&mut ed, "lllllllll");
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("e"),
        "the last character of the line the writer typed"
    );
    // **These keys are helix's**, and helix stands on a line break: on `ab\ncd`
    // real `hx` parks on it after `ll` and reaches `c` only on the third press
    // (`scripts/oracle/hx_keys.py`). In a cell that break is drawn as `␊`, so
    // it is a column of the page and a place to be.
    let brk = text.find("\nsecond").expect("the break the writer typed");
    press(&mut ed, "l");
    assert_eq!(ed.cursor(), brk, "onto the `␊`");
    press(&mut ed, "l");
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("s"),
        "and over it, onto the line under it in the same cell"
    );
    assert_eq!(ed.cell_position(), Some((1, 1)), "still that one cell");
    // To the cell's last character — and the step after that is the next cell
    // (aligned upward: h/l cross too).
    press(&mut ed, "lllll");
    assert_eq!(ed.grapheme_at_cursor().as_deref(), Some("d"));
    press(&mut ed, "l");
    assert_eq!(ed.cell_position(), Some((1, 2)), "into the cell next door");
    press(&mut ed, "h");
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("d"),
        "and back onto its last"
    );
    // And back up over it, which is the step that has to agree with the one down.
    press(&mut ed, "hhhhhh");
    assert_eq!(ed.cursor(), brk, "the same column on the way back");
    press(&mut ed, "h");
    assert_eq!(ed.grapheme_at_cursor().as_deref(), Some("e"));

    // **vim's caret has nowhere to be on a break**, so there the step is taken
    // whole — one press from the end of the written line to the writing below.
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "l");
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("s"),
        "vim crosses in one press: {}",
        ed.cursor()
    );
    press(&mut ed, "h");
    assert_eq!(ed.grapheme_at_cursor().as_deref(), Some("e"), "and back");
    // **And the cell is the document, so `G` is its far end** (設計 §03). This
    // one moved the head itself instead of going through `run_motion`, so the
    // clamp never saw it and `G` walked out of the cell onto the record below.
    press(&mut ed, "G");
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("d"),
        "the cell's last character"
    );
    assert_eq!(ed.cell_position(), Some((1, 1)), "still in the cell");
    std::fs::remove_dir_all(&dir).ok();
}

/// **The arrows in Insert reach both of a cell's written lines.**
///
/// The cell's own two ends are what bound them ([`Editor::insert_bounds`]).
/// Warning: they must not step by [`crate::motion::right`], which stops at the
/// end of a *file* line — the place before the break, where appending to that
/// written line happens, would be out of reach. Insert never moves the layer,
/// so the door the typing came through must not change the answer.
#[test]
fn the_arrows_in_insert_walk_a_cells_own_lines_from_either_door() {
    let dir = tmp().join(format!("yumete-cellbreakins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let text = "name,note,n\nalpha,\"first line\nsecond\",1\n";
    let open = |name: &str| {
        let csv = dir.join(name);
        std::fs::write(&csv, text).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        ed
    };

    // Through `Enter`, inside the cell.
    let mut ed = open("ins-inside.csv");
    press(&mut ed, "ggl");
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char('i'));
    for _ in 0..10 {
        ed.on_key(Key::Right);
    }
    ed.on_key(Key::Char('X'));
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("first lineX\nsecond"),
        "the end of the written line is a place to type: {:?}",
        ed.current_buffer().text()
    );

    // And from the top layer, where `i` opens Insert without crossing down.
    let mut ed = open("ins-whole.csv");
    press(&mut ed, "ggl");
    ed.on_key(Key::Char('i'));
    for _ in 0..11 {
        ed.on_key(Key::Right);
    }
    ed.on_key(Key::Char('X'));
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("first line\nXsecond"),
        "one more arrow is the line below: {:?}",
        ed.current_buffer().text()
    );
    assert_eq!(
        ed.row_cells(1).len(),
        3,
        "the record still has three fields"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A record over several lines goes back where it came from.**
///
/// `x d` then `P` is the one key sequence whose whole job is 「put that back」.
/// Warning: the guard that lets whole rows through must not ask `str::lines`
/// — each line of a record whose field holds a line break is the wrong number
/// of cells on its own, so the table would turn away the record it had itself
/// just given up, answering 「',' 是格與格的分隔」 about a record, and `p`
/// would say 「只可插入記錄」 for the same reason.
#[test]
fn a_record_over_several_lines_goes_back_where_it_came_from() {
    let dir = tmp().join(format!("yumete-recordput-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("put.csv");
    let text = "name,note,n\nalpha,\"one two\nthree four\",1\nbravo,plain,2\n";
    std::fs::write(&csv, text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    // Taken out…
    press(&mut ed, "ggxd");
    assert_eq!(
        ed.current_buffer().text(),
        "name,note,n\nbravo,plain,2\n",
        "{}",
        ed.status()
    );
    // …and put back, byte for byte.
    press(&mut ed, "P");
    assert_eq!(ed.current_buffer().text(), text, "{}", ed.status());
    assert_eq!(ed.row_cells(1).len(), 3, "and it is one record again");
    assert_eq!(ed.cell_text(1, 1), "\"one two\nthree four\"");

    // And `p` puts a copy of it below, which is the other half of the same key.
    press(&mut ed, "ggxyp");
    assert_eq!(
        ed.current_buffer().text(),
        "name,note,n\nalpha,\"one two\nthree four\",1\nalpha,\"one two\nthree four\",1\nbravo,plain,2\n",
        "{}",
        ed.status()
    );
    // The rows were re-scanned, so the copy is row 2 and not two broken rows.
    assert_eq!(ed.cell_position().map(|(_, cell)| cell), Some(2));
    assert_eq!(ed.row_cells(3).len(), 3, "the copy is one record of three");
    std::fs::remove_dir_all(&dir).ok();
}

/// **The structural keys move a whole record.**
///
/// Each of them asks 「which record am I in」, not 「which line am I on」 —
/// the same question for all but a handful of records and the wrong one for
/// those: asked by line, `t d` would cut the record's first line off and
/// leave `three four",1` standing as a row that parses as nothing, `t j` would
/// move that line past the next record, and `t r` would open the new row
/// *between* the record's two lines. Sorting sorts records for the same
/// reason.
#[test]
fn the_structural_keys_move_a_whole_record() {
    let dir = tmp().join(format!("yumete-recordrow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let text = "name,note,n\nalpha,\"one two\nthree four\",1\nbravo,plain,2\n";
    let open = |name: &str| {
        let csv = dir.join(name);
        std::fs::write(&csv, text).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        press(&mut ed, "gg");
        ed
    };

    // `t d` — the record, both its lines, and `u` puts it back.
    let mut ed = open("drop.csv");
    press(&mut ed, " td");
    assert_eq!(
        ed.current_buffer().text(),
        "name,note,n\nbravo,plain,2\n",
        "{}",
        ed.status()
    );
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text);

    // `t j` — two records change places, and the one that moved is still one.
    let mut ed = open("shift.csv");
    press(&mut ed, " tj");
    assert_eq!(
        ed.current_buffer().text(),
        "name,note,n\nbravo,plain,2\nalpha,\"one two\nthree four\",1\n",
        "{}",
        ed.status()
    );
    assert_eq!(
        ed.row_cells(ed.cursor_line()).len(),
        3,
        "the cursor followed it"
    );

    // `t r` — the new row goes under the record, not inside it.
    let mut ed = open("open.csv");
    press(&mut ed, " tr");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "name,note,n\nalpha,\"one two\nthree four\",1\n,,\nbravo,plain,2\n",
        "{}",
        ed.status()
    );

    // And the sort carries the record whole.
    let mut ed = open("sort.csv");
    press(&mut ed, " t1S");
    assert_eq!(
        ed.current_buffer().text(),
        "name,note,n\nbravo,plain,2\nalpha,\"one two\nthree four\",1\n",
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`h`/`l` cross at the cell's two ends, and the table's own two ends say
/// so** (aligned upward: h/l cross too).
///
/// The arrows in Insert cross (#376) and `j`/`k` cross at the cell's first
/// and last row, so a direction that stopped only here would be half a rule.
/// 設計 §04's 「到邊了說一句」 is what is left where there is nowhere to step:
/// the first cell of the table and the last.
#[test]
fn hl_cross_at_the_cells_ends_and_the_tables_ends_say_so() {
    let dir = tmp().join(format!("yumete-cellwall-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("wall.csv");
    std::fs::write(&csv, "name,note\nalpha,one\nbravo,two\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    press(&mut ed, "ggl");
    ed.on_key(Key::Enter);
    press(&mut ed, "ll");
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("e"),
        "the cell's last character"
    );
    assert_eq!(
        ed.status(),
        "",
        "a step that moved says nothing: {}",
        ed.status()
    );
    // Off the end of the row: the first cell of the record below, first
    // character — the same landing the arrow keys in Insert make.
    press(&mut ed, "l");
    assert_eq!(ed.cell_position(), Some((2, 0)), "{}", ed.status());
    assert_eq!(ed.grapheme_at_cursor().as_deref(), Some("b"));
    // And back, onto the last character of the cell it came from.
    press(&mut ed, "h");
    assert_eq!(ed.cell_position(), Some((1, 1)));
    assert_eq!(ed.grapheme_at_cursor().as_deref(), Some("e"));
    // 詞 keeps the cell as its world (設計 §01), so there is a way to stay in.
    press(&mut ed, "www");
    assert_eq!(
        ed.cell_position(),
        Some((1, 1)),
        "`w` does not leave: {}",
        ed.status()
    );

    // The table's own two ends have nowhere to step, and say so.
    press(&mut ed, "gg");
    ed.on_key(Key::Esc);
    press(&mut ed, "gh");
    ed.on_key(Key::Enter);
    press(&mut ed, "h");
    assert_eq!(
        ed.status(),
        say!("table.cell-starts-here"),
        "{}",
        ed.status()
    );
    // Back up to the cells first: inside one, `ge` is the cell's own far end.
    // (`ge` is the last row under these keys; a bare `G` is helix's no-op.)
    ed.on_key(Key::Esc);
    press(&mut ed, "ge");
    press(&mut ed, "gl");
    ed.on_key(Key::Enter);
    press(&mut ed, "lll");
    assert_eq!(ed.status(), say!("table.cell-ends-here"), "{}", ed.status());
    std::fs::remove_dir_all(&dir).ok();
}

/// **`o` inside a cell opens a line of the cell** — 設計 §03 的中層那一格. At
/// the top layer the same letter opens a row, which is one key with one
/// meaning per layer rather than two.
#[test]
fn o_inside_a_cell_opens_a_line_of_the_cell() {
    let dir = tmp().join(format!("yumete-cellopen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let text = "name,note,n\nalpha,one,1\n";
    let open = |name: &str| {
        let csv = dir.join(name);
        std::fs::write(&csv, text).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        press(&mut ed, "ggl");
        ed
    };

    let mut ed = open("below.csv");
    ed.on_key(Key::Enter);
    press(&mut ed, "oX");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "name,note,n\nalpha,\"one\nX\",1\n",
        "{}",
        ed.status()
    );
    assert_eq!(ed.row_cells(1).len(), 3, "one record of three still");

    let mut ed = open("above.csv");
    ed.on_key(Key::Enter);
    press(&mut ed, "OX");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "name,note,n\nalpha,\"X\none\",1\n",
        "{}",
        ed.status()
    );

    // The top layer keeps its own meaning: a row, with every delimiter in it.
    let mut ed = open("row.csv");
    press(&mut ed, "o");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "name,note,n\nalpha,one,1\n,,\n",
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A file that ends in a newline has no row after its last one** (#384).
///
/// `ropey` reports a trailing empty line for every file that ends in a newline
/// — which is nearly every file — and the grid drew a row there: all cells
/// blank, and the caret could walk into it and type. What reached the disk was
/// the byte typed, welded to the end of the file with no separator and with the
/// trailing newline gone. `row_is_ragged` had the guard from the beginning; the
/// drawing, the caret and the write path each asked `line_count()` instead.
#[test]
fn a_grid_puts_no_row_after_the_last_line_of_the_file() {
    let dir = tmp().join(format!("yumete-phantom-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let open = |name: &str, text: &str| {
        let csv = dir.join(name);
        std::fs::write(&csv, text).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        ed
    };

    // Two rows under a header, and the file ends in a newline.
    let ed = open("trail.csv", "a,b\n1,2\n3,4\n");
    assert_eq!(
        ed.table_row_span(),
        Some((1, 2)),
        "rows 1 and 2, and no third"
    );

    // The same data without the trailing newline reads the same — so a bug
    // here would look like a property of the data.
    let ed = open("bare.csv", "a,b\n1,2\n3,4");
    assert_eq!(ed.table_row_span(), Some((1, 2)));

    // `j` on the bottom row stays there; there is no phantom row to step onto.
    let mut ed = open("walk.csv", "a,b\n1,2\n3,4\n");
    press(&mut ed, "jjjjjj");
    assert_eq!(ed.cursor_line(), 2, "the last row of writing, not past it");

    // And what a keystroke there writes lands in a cell, not on the end of
    // the file: never `a,b\n1,2\n3,4\nx` — no separator, no line break, and the
    // file's own trailing newline eaten.
    press(&mut ed, "ix\u{1b}");
    assert!(
        ed.current_buffer().text().ends_with('\n'),
        "the trailing newline survives: {:?}",
        ed.current_buffer().text()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn t_still_works_when_the_grid_is_read_by_character() {
    // `Tab` reads the grid by character — which is how you get *inside* a
    // cell, and exactly where the lesson tells the reader to press `t/`.
    // `t/` works in both grains.
    let mut ed = typed("| 字 | 拆分 |\n| -- | -- |\n| 木 | 木 |\n| 相 | 木目 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('t'));
    assert!(
        ed.pending_menu().is_some(),
        "空格 t opened nothing in the char grain"
    );
}

#[test]
fn taking_back_a_word_stays_inside_its_cell() {
    // **長的那一格放在數據行上**：`A` 和 `C-u` 是格子的鍵，所以這一條走全窗，而
    // 全窗把標題凍在頂上、光標帶進第一條記錄。
    let mut ed = typed("| 甲 | 乙 |\n| --- | --- |\n| 丙 | 春天到了很好 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    press(&mut ed, "l");
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Ctrl('u'));
    // The cell emptied; the pipe beside it is still there.
    let text = ed.current_buffer().text();
    assert_eq!(
        text.lines().next().unwrap().matches('|').count(),
        3,
        "{text}"
    );
    assert!(!text.contains("春天"), "{text}");
}

/// **表格裏每一個鍵都停得上那道牆，一道牆一下**。
///
/// `t f` 與 `t t` 裏表格的邊框**選得上**（一格的選區）而改不動，就像對着
/// `people,love` 做事——這正是同一張表**沒進表格模式**時的樣子。
///
/// 「一步看不見就不算一步」那一條仍然對，只是用在空格上：三個檔案字元
/// `space | space` 畫成一個 `┆`，占着一欄的是那個 `|`，兩邊的空格一欄也不占。
/// 所以藏的是空格，停的是牆——通則本身，不是例外。代價：過一道牆多按一下 `l`。
#[test]
fn every_motion_stands_on_the_table_wall_once() {
    let text = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    let table = "| a | b |\n| --- | --- |\n| some people | love me |\n";

    // 進了表格模式：`w` 依次給「people」、那道牆、「love」。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    // **這一條整個講的是格子裏的字**，所以先下到中層：表格開在頂層，那裏 `l`
    // 走的是格子。
    ed.on_key(Key::Enter);
    // 走到 `people` 的頭一個字母上。⚠ 這個循環没有別的出口，而光標停在一格上
    // 不動時它就不會停——所以數着按，走不到就當場紅。
    for i in 0.. {
        if text(&ed) == "p" {
            break;
        }
        assert!(i < 40, "`l` 走不到 `people` 的頭上：{:?}", text(&ed));
        ed.on_key(Key::Char('l'));
        assert!(ed.cursor_line() == 2, "走過頭了：{:?}", text(&ed));
    }
    // 每一步是「那一個詞加它後面那個空格」，helix 的 `w` 本來就是這樣。牆兩邊
    // 那個空格在畫面上不占欄，所以畫出來讀作「people、那道牆、love」——選區的
    // 邊停在那裏不動（[`Stepping::Edge`]），往前推會把牆也染上。
    for want in ["people ", "| ", "love "] {
        ed.on_key(Key::Char('w'));
        assert_eq!(text(&ed), want, "一步一個詞，牆也算一個");
    }

    // …而一格一格走的那幾個鍵停在牆上**一下**：空格不占欄，牆占一欄。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    ed.on_key(Key::Enter);
    // 走到 `people` 的**末**一個字母上——算出來的位置，不數按鍵：進表格那一
    // 下本身會把光標挪進第一格。
    let last = ed.current_buffer().text().find("people").expect("fixture") + 5;
    for i in 0.. {
        if ed.selection().0 >= last {
            break;
        }
        assert!(i < 40, "`l` 走不到 `people` 的末一個字母上");
        ed.on_key(Key::Char('l'));
        assert!(ed.cursor_line() == 2, "走過頭了");
    }
    assert_eq!(text(&ed), "e", "停在 `people` 的末一個字母上");
    // ⚠ **走到牆上，別數按鍵**：`t f` 折疊時把檔案自帶的補白從頁面上撤掉，於是
    // 末字再一下正好是牆；`t b` 把補白留在頁面上（它只加字，從不拿走），所以中間
    // 隔着幾格空白。隔幾格是排版算出來的，不是這一條要問的事——要問的是「牆上站
    // 得住，而且只站一下」。
    for i in 0.. {
        assert!(i < 20, "`l` 走不到那道牆上：{:?}", text(&ed));
        ed.on_key(Key::Char('l'));
        if text(&ed) == "|" {
            break;
        }
        assert_eq!(text(&ed), " ", "牆之前只該是補白：{:?}", text(&ed));
    }
    ed.on_key(Key::Char('l'));
    assert_eq!(text(&ed), " ", "牆只站一下，過去就是下一格的補白");
}

/// **空格子保得住它那一個落點**。
///
/// `| one |  | three |` 中間那一格是空的，`row_cells` 把它報在一個位置上，而那
/// 個位置正是牆帶走的兩個空格之一。藏掉它，那一格就一個落點都没有了：`l` 會從
/// `one` 一步跨到 `three`，第 2 欄按鍵根本到不了。拆分表上五格裏四格是空的，
/// 所以這不是邊角——把光標放進空格子填東西，正是表格編輯器最主要的用處。
#[test]
fn an_empty_cell_keeps_the_one_place_it_has() {
    let table = "| a | b | c |\n| --- | --- | --- |\n| one |  | three |\n";
    let column = |ed: &Editor| ed.cell_position().map(|(_, c)| c);

    // 全窗：牆不是東西，所以 `one` 的末字之後下一步就是那個空格子。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    // ⚠ 數着按，而且走的是 `Tab`：跨格是它的事，`l` 在格子裏走不出去，而在頂層
    // 它走的本來就是格——兩邊都不該拿它當「走到第 N 格」。
    for i in 0.. {
        if column(&ed) == Some(1) {
            break;
        }
        assert!(i < 8, "`Tab` 走不到那個空格子上");
        ed.on_key(Key::Tab);
    }
    assert_eq!(column(&ed), Some(1), "空格子進得去：{}", ed.status());
    // 進得去，也寫得進。
    press(&mut ed, "iTWO");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("| one | TWO | three |"),
        "{}",
        ed.current_buffer().text()
    );

    // 全：牆是字，所以那一格由「左牆、它自己、右牆」三個落點說出來。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    let mut seen = Vec::new();
    for _ in 0..6 {
        ed.on_key(Key::Char('l'));
        seen.push(column(&ed));
    }
    assert!(seen.contains(&Some(1)), "第 2 欄停得上：{seen:?}");
}

/// **五道能把表格弄壞的門，一條判準關上**。
///
/// 判準是 §5.12.70 給剪那一半定的那一條：**改完還是不是一張表**。插那一半也照
/// 它問——不只問「要打的是什麼字」，也問「打在哪」。
#[test]
fn five_doors_that_broke_a_table_are_shut() {
    let table = "| who | verb |\n| --- | --- |\n| cat | eats |\n| dog | digs |\n";

    // ① 整行剪走之後，光標留在下一行的**行首那道牆**上，而全窗把它畫在第一格
    //    的末字上——看起來是個正常的格内光標，`i` 一按就寫到了牆外面。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    press(&mut ed, "xd");
    press(&mut ed, "iZ");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("| Zdog | digs |"),
        "寫進了格子裏：{}",
        ed.current_buffer().text()
    );

    // ② `o` 開的新行，光標不落在它自己的行首那道牆上。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    press(&mut ed, "owl");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("| wl "),
        "開的是一行，不是半行：{}",
        ed.current_buffer().text()
    );

    // ③ 標題行上按 `O`，不把分隔行擠到第三行——markdown 要它緊跟標題。
    let mut ed = typed(table);
    ed.execute("goto 1").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " ttO");
    ed.on_key(Key::Esc);
    let whole = ed.current_buffer().text();
    let lines: Vec<&str> = whole.lines().collect();
    assert!(lines[0].contains("who"), "標題還在第一行：{lines:?}");
    assert!(
        crate::mdtable::rule_of(lines[1]).is_some(),
        "分隔行還在第二行：{lines:?}"
    );

    // ④ `:s` 把分隔行改成別的——格數一個不少也不放過。
    let mut ed = typed(table);
    assert!(ed.execute("%s/---/xxx/g").is_ok());
    assert_eq!(ed.current_buffer().text(), table, "一個字沒動");
    assert_eq!(ed.status(), say!("table.rule-row-is-drawn"));
    // 而有用的那一半照舊。
    assert!(ed.execute("%s/cat/CAT/").is_ok());
    assert!(
        ed.current_buffer().text().contains("| CAT |"),
        "{}",
        ed.status()
    );

    // ⑤ `] 空格` 在兩行之間插一個空行，把一張表斷成兩張。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "] ");
    assert_eq!(ed.current_buffer().text(), table, "一個字沒動");
    assert_eq!(ed.status(), say!("table.no-blank-line-inside"));
}

/// **表格的幾個邊角**。
#[test]
fn the_older_holes_the_review_found_are_shut() {
    let three = "| who | verb | what |\n| --- | --- | --- |\n| cat | eats | fish |\n| dog | digs | bone |\n| owl | sees | mice |\n";

    // ① 單欄表：有分隔行就是一張表。進得去、報「表格：1 欄」，渲染與護欄那一套
    //    也認它，所以 `x d` 把標題剪掉有人攔。
    let one = "| only |\n| --- |\n| aa |\n| bb |\n";
    let mut ed = typed(one);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "xd");
    assert_eq!(
        ed.current_buffer().text(),
        one,
        "標題剪不走：{}",
        ed.status()
    );
    assert_eq!(ed.status(), say!("table.header-cannot-be-deleted"));

    // ② 標題行說自己那一句，不說通用那一句。
    let mut ed = typed(three);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "xd");
    assert_eq!(
        ed.status(),
        say!("table.header-cannot-be-deleted"),
        "{}",
        ed.status()
    );
    // 而標題行裏改一個欄名照舊（另起一個，上面那一下 `x` 的選區還撐着）。
    let mut ed = typed(three);
    assert!(ed.enter_table(), "{}", ed.status());
    // 按字走是中層：表格開在頂層，那裏 `hjkl` 走格子。
    ed.on_key(Key::Enter);
    press(&mut ed, "lld");
    assert!(
        ed.current_buffer().text().starts_with("| wh "),
        "{}",
        ed.current_buffer().text()
    );

    // ③ 整張表剪得走——剪完一張表都没有了，弄不壞什麽。
    let mut ed = typed(three);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "%d");
    assert_eq!(ed.current_buffer().text(), "", "{}", ed.status());

    // ④ 破行：同一欄的下一格比較窄時，光標落在那一格裏，不落在行尾那道牆上。
    let ragged = "| a | b | c |\n| --- | --- | --- |\n| one | two | three |\n| short |\n";
    let mut ed = typed(ragged);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    // ⚠ 數着按，而且走的是 `Tab`：跨格是它的事，`l` 在格子裏走不出去，而在頂層
    // 它走的本來就是格——兩邊都不該拿它當「走到第 N 格」。
    for i in 0.. {
        if ed.cell_position().map(|(_, c)| c) == Some(2) {
            break;
        }
        assert!(i < 8, "`Tab` 走不到第三格");
        ed.on_key(Key::Tab);
    }
    ed.on_key(Key::Char('j'));
    let (from, to) = ed.selection();
    let at = ed.current_buffer().rope().slice(from..to).to_string();
    assert_ne!(at, "|", "落在格子裏，不落在牆上：{}", ed.status());

    // ⑤ 全窗裏 `I`/`A` 是這一格的兩頭，不是這一行的（那兩頭是牆）。
    let mut ed = typed(three);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " ttAZ");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("| catZ |"),
        "{}",
        ed.current_buffer().text()
    );
    let mut ed = typed(three);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " ttIZ");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer().text().contains("| Zcat |"),
        "{}",
        ed.current_buffer().text()
    );

    // ⑥ 數目超出剩下的行數，選區不塌——`4x` 在三行的表上等於 `3x`。
    let mut ed = typed(three);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt4xd");
    assert_eq!(
        ed.current_buffer().text(),
        "| who | verb | what |\n| --- | --- | --- |\n",
        "三行一起走：{}",
        ed.status()
    );
}

/// **帶引號的 CSV 欄位：逗號在引號裏就是欄位裏的字**。
#[test]
fn a_quoted_comma_is_not_a_wall() {
    // 名字不許和別的測試撞:同一個進程裏兩條測試共用一個臨時目錄,就會互相
    // 刪掉對方的夾具( 用的是
    // `yumete-quoted-`)。
    let dir = tmp().join(format!("yumete-quoted-comma-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("q.csv");
    let text = "name,note,n\nalpha,\"one, two\",1\nbeta,plain,2\n";
    std::fs::write(&csv, text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();

    // **三格，中間那個逗號是欄位裏的字**。問的是格子本身，不是畫出來的牆有幾
    // 道——没有哪一層往頁面上畫牆。
    assert_eq!(ed.row_cells(1).len(), 3, "三格：{:?}", ed.row_cells(1));
    // ⚠ 引號是檔案的語法，`cell_text` 交的是檔案裏那一段原文。
    assert_eq!(ed.cell_text(1, 1), "\"one, two\"", "引號裏的逗號不是牆");

    // 剪一行再貼回來——貼得回去，那一行不丟。
    press(&mut ed, " tt");
    press(&mut ed, "xd");
    assert!(!ed.current_buffer().text().contains("alpha"), "剪走了");
    press(&mut ed, "P");
    assert_eq!(
        ed.current_buffer().text(),
        text,
        "貼得回來：{}",
        ed.status()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **全窗裏「這一行」是「這一格」，行號是表格的行號**。
#[test]
fn the_pane_reads_a_line_as_a_cell_and_a_number_as_a_row() {
    let mut ed =
        typed("前文\n\n| who | verb |\n| --- | --- |\n| some people | love me |\n| x | y |\n");
    ed.execute("goto 5").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    let text = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    // 到第二格，再下到中層。**走到格尾的是 `gl`，不是 `l`**：`l` 在兩頭跨得
    // 出去，所以它不是「走到這一格的末字」那一步。
    ed.on_key(Key::Tab);
    ed.on_key(Key::Enter);
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(1), "在第二格裏");
    // `g h` / `g l` / `g s` 是這一格的兩頭，不是這一行的。
    press(&mut ed, "gl");
    assert_eq!(text(&ed), "e", "格尾：{}", ed.status());
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(1));
    press(&mut ed, "gh");
    assert_eq!(text(&ed), "l", "格頭：{}", ed.status());
    press(&mut ed, "gl");
    ed.on_key(Key::Home);
    assert_eq!(text(&ed), "l", "Home 同 g h");
    ed.on_key(Key::End);
    assert_eq!(text(&ed), "e", "End 同 g l");

    // 行號數的是表格畫出來的那個：這張表從檔案第 5 行起。
    press(&mut ed, "1G");
    assert_eq!(ed.table_row_number(), 1, "{}", ed.status());
    assert_eq!(ed.cursor_line(), 4, "檔案的第 5 行");
    press(&mut ed, "2G");
    assert_eq!(ed.table_row_number(), 2, "{}", ed.status());

    // 正文裏一點不變。
    press(&mut ed, " to");
    press(&mut ed, "2G");
    assert_eq!(ed.cursor_line(), 1, "正文裏還是檔案行號：{}", ed.status());
}

/// **全窗裏按詞走的那幾個鍵不出這一格**。
///
/// 按詞走仍是按字符，不跨格：格子只能用 hjkl 與 Tab/S-Tab 走。所以細的鍵跨格
/// （`h`/`l` 一個字、`j`/`k` 一行、`Tab` 一格），按詞或更大的一律留在出發那一格
/// 裏。`t o`／`t b`／`t f` 不受這一條管——那三層是文本。
#[test]
fn word_motions_do_not_leave_a_cell_in_the_pane() {
    let table = "| who | verb |\n| --- | --- |\n| some people | love me |\n| x | y |\n";
    let column = |ed: &Editor| ed.cell_position().map(|(_, c)| c);
    let text = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    let pane = || {
        let mut ed = typed(table);
        ed.execute("goto 3").unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        press(&mut ed, " tt");
        ed
    };

    // `w` 走到格尾就停，再按不動。
    let mut ed = pane();
    for _ in 0..6 {
        ed.on_key(Key::Char('w'));
        assert_eq!(column(&ed), Some(0), "`w` 出格了：{}", text(&ed));
    }
    assert_eq!(text(&ed), "e", "停在這一格的末一個字上");

    // `b` 同理，停在格頭。
    let mut ed = pane();
    for _ in 0..12 {
        ed.on_key(Key::Char('l'));
    }
    assert_eq!(column(&ed), Some(1), "先走到第二格");
    for _ in 0..6 {
        ed.on_key(Key::Char('b'));
        assert_eq!(column(&ed), Some(1), "`b` 出格了：{}", text(&ed));
    }

    // `f` 看不見格子外面——找不到就說找不到，而不是挪到格子邊上。
    let mut ed = pane();
    let was = ed.selection();
    press(&mut ed, "fv"); // `v` 只在下一格的 `love` 裏
    assert_eq!(ed.selection(), was, "一動不動：{}", ed.status());
    press(&mut ed, "fp"); // 本格裏有
                          // helix 的 `f` 是「從這裏選到那個字」，所以比的是選區的末一個字。
    assert!(
        text(&ed).ends_with('p'),
        "本格裏的照樣找得到：{}",
        text(&ed)
    );

    // 而跨格的那三個照舊跨得過去。
    let mut ed = pane();
    for _ in 0..12 {
        ed.on_key(Key::Char('l'));
    }
    assert_eq!(column(&ed), Some(1), "`l` 跨得過去");
    let mut ed = pane();
    ed.on_key(Key::Tab);
    assert_eq!(column(&ed), Some(1), "`Tab` 跨得過去");
    let mut ed = pane();
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.cursor_line(), 3, "`j` 換得了行");

    // **`t f` 不受這一條管**：那一層是文本，`w` 照舊走過牆去。
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    for _ in 0..6 {
        ed.on_key(Key::Char('w'));
    }
    assert_eq!(column(&ed), Some(1), "`t f` 裏 `w` 照舊跨得過去");
}

/// **全窗那一層沒有牆可站**。
///
/// `t o`、`t b`、`t f` 講的是文本（內容加分隔符，雖然畫成了別的樣子），`t t`
/// 只講內容（內容由一個專門的界面處理）。所以同一道 `space | space`，在 `t f`
/// 是三個字元、中間那個占一欄，在 `t t` 一個也不是——`l` 從一格的末字直接進下
/// 一格。
#[test]
fn the_pane_has_no_wall_to_stand_on() {
    let text = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };
    let table = "| a | b |\n| --- | --- |\n| some people | love me |\n";
    // **格子裏的字，所以先下到中層**：表格開在頂層，那裏 `l` 走的是格子，而這一
    // 條問的是一格的末字再按一下落在哪。
    let to_the_last_letter = |ed: &mut Editor| {
        ed.on_key(Key::Enter);
        ed.on_key(Key::Esc);
        ed.on_key(Key::Enter);
        let last = ed.current_buffer().text().find("people").expect("fixture") + 5;
        for i in 0.. {
            if ed.selection().0 >= last {
                break;
            }
            assert!(i < 40, "`l` 走不到 `people` 的末一個字母上");
            ed.on_key(Key::Char('l'));
        }
        assert_eq!(text(ed), "e");
    };

    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    to_the_last_letter(&mut ed);
    // **`t b`：牆是字，站得上去**——它和補白一樣都在頁面上，`t b` 只加字從不
    // 拿走。
    for i in 0.. {
        assert!(i < 20, "`l` 走不到那道牆上：{:?}", text(&ed));
        ed.on_key(Key::Char('l'));
        if text(&ed) == "|" {
            break;
        }
    }

    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    assert!(ed.grid_has_the_pane(), "{}", ed.status());
    to_the_last_letter(&mut ed);
    // **全窗 裏沒有牆可站，也沒有牆可停**。牆在 `t b` 是一個字、占一欄，在全窗
    // 根本不畫；而一格的末字再按一下，走的是隔壁那一格——與插入態的 `→` 逐字相
    // 同（往上對齊：h/l 也跨）。`Tab` 照舊，只是不是唯一的路。
    ed.on_key(Key::Char('l'));
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(1),
        "末字再一下是隔壁那一格"
    );
    ed.on_key(Key::Char('h'));
    assert_eq!(text(&ed), "e", "回來落在末字上");
    ed.on_key(Key::Tab);
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(1), "`Tab` 照舊");
}

/// **整行拿得走，也貼得回來**。
///
/// `d` 刪得掉邊框，所以一行或幾行可以整個刪、剪、貼到別處。
///
/// 判準不是「這一刀裏有沒有 `|`」，是「切完還是不是一張表」。整行連它自己那
/// 幾道牆一起走，活下來的每一行一道牆都不少；從一行中間挖掉一道牆不是。
#[test]
fn whole_rows_are_the_one_cut_a_grid_lets_through() {
    let table = "| a | b |\n| --- | --- |\n| one | two |\n| three | four |\n";
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");

    // 一行：`x` 選整行，`d` 拿走，`p` 貼回來。
    press(&mut ed, "xd");
    assert_eq!(
        ed.current_buffer().text(),
        "| a | b |\n| --- | --- |\n| three | four |\n",
        "{}",
        ed.status()
    );
    // `P` 貼在當前行之前，正好貼回它原來那一格。
    press(&mut ed, "P");
    assert_eq!(ed.current_buffer().text(), table, "{}", ed.status());

    // 兩行一起也行。
    ed.execute("goto 3").unwrap();
    press(&mut ed, "2xd");
    assert_eq!(
        ed.current_buffer().text(),
        "| a | b |\n| --- | --- |\n",
        "{}",
        ed.status()
    );

    // 而標題、分隔行、一行中間那道牆照舊拿不走，各說各的理由。
    let mut ed = typed(table);
    ed.execute("goto 1").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "xd");
    assert_eq!(ed.current_buffer().text(), table, "標題：{}", ed.status());
    ed.execute("goto 2").unwrap();
    press(&mut ed, "xd");
    assert_eq!(ed.current_buffer().text(), table, "分隔行：{}", ed.status());
    assert_eq!(
        ed.status(),
        say!("table.rule-row-is-drawn"),
        "說得出改對齊的鍵"
    );
    ed.execute("goto 3").unwrap();
    // `| one | two |`：走到格與格之間那一道牆上。⚠ 數着按走不到——`t b` 把補
    // 白留在頁面上，隔幾格是排版算出來的。
    for i in 0.. {
        assert!(i < 20, "`l` 走不到中間那道牆上");
        if i > 0 && ed.current_buffer().rope().char(ed.selection().0) == '|' {
            break;
        }
        ed.on_key(Key::Char('l'));
    }
    assert_eq!(
        ed.current_buffer().rope().char(ed.selection().0),
        '|',
        "站在中間那道牆上"
    );
    press(&mut ed, "d");
    assert_eq!(
        ed.current_buffer().text(),
        table,
        "行中間那道牆：{}",
        ed.status()
    );
    assert_eq!(ed.status(), say!("table.divider-cannot-be-deleted"));
}

/// **`t d` 兩條路都把拿走的那一行放進剪貼簿**。
///
/// 分隔符那條路（`drop_row`）與 Markdown 那條（`md_drop_row`）都 `store`——
/// 否則 `t d` 之後按 `p`，`.md` 會答「没有取過東西」。一個鍵一個承諾。
#[test]
fn dropping_a_row_puts_it_in_the_register_on_both_paths() {
    let table = "| a | b |\n| --- | --- |\n| one | two |\n| three | four |\n";
    let mut ed = typed(table);
    ed.execute("goto 3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " td");
    // `t d` 寫回去的時候順手把表排齊了，所以比的是排齊之後那一份。
    let lined_up = "| a     | b    |\n| ----- | ---- |\n| three | four |\n";
    assert_eq!(ed.current_buffer().text(), lined_up, "{}", ed.status());
    press(&mut ed, "P");
    assert!(
        ed.current_buffer().text().contains("| one | two |"),
        "拿走的那一行回得來：{}",
        ed.current_buffer().text()
    );
}

/// **撕開的表，十個結構鍵一個都不許重排它**。
///
/// `mdtable::format` 攔着兩種表（撕開的 #328、跑飛的 #292），註釋寫着「Every door
/// into this module passes here … so the guard cannot be walked around by an
/// edit」。Warning: `md_write` 不許直接叫 `compose`，否則排序、加行、加列、刪列、
/// 挪列和三個對齊鍵全從旁邊繞過去：一格裏打了個裸的 `|`，按一下排序，**每一行都
/// 多出一格空的、標題多出一個没名字的欄**——而排序一行字都不該動。
#[test]
fn a_torn_table_is_left_alone_by_every_key_that_rewrites_it() {
    // 第 3 行有 3 格，標題只有 2 格——`y|z` 裏那個裸的 `|`。
    let torn = "| a | b |\n| --- | --- |\n| 3 | x |\n| 1 | y|z |\n| 2 | w |\n";
    for keys in [
        " t1s", " tr", " tR", " tc", " tC", " tD", " tl", " t<", " t=", " t>", " tF",
    ] {
        let mut ed = typed(torn);
        press(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().rope().to_string(),
            torn,
            "{keys} 動了一張撕開的表"
        );
    }

    // 跑飛的那一種同理：一欄五百格寬，排序不許把整張表撐開。
    let wide = format!(
        "| a | b |\n| --- | --- |\n| 3 | {} |\n| 1 | y |\n",
        "X".repeat(500)
    );
    let mut ed = loaded(&wide);
    press(&mut ed, " t1s");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        wide,
        "跑飛的表也不許動"
    );

    // 而一張好表照樣排得了序。
    let mut ed = typed("| a | b |\n| --- | --- |\n| 3 | x |\n| 1 | y |\n");
    press(&mut ed, " t1s");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "| a | b |\n| - | - |\n| 1 | y |\n| 3 | x |\n"
    );
}

/// **狀態欄的列號不許超過那一行畫出來的長度**。
///
/// `cursor_visual_column` 加了畫出來的（註號、補齊的格寬），也要減藏起來的
/// （`**`、`(url)`、`[^1]` 的本體）。`:render off`/`basic` 下什麼都没藏，所以看不
/// 出差別；`:render full` 底下少減一處，五百七十三個光標位置裏有四十九個報得比那
/// 一行還長。
#[test]
fn the_column_never_points_past_the_end_of_the_drawn_row() {
    let text = "An image ![img](http://i.com/a.png) and a note[^1] here.\n";
    let mut ed = typed(text);
    ed.execute(":render full").unwrap();
    // 這一行此刻畫出來有多寬。Warning: **每一步都要重算**：光標站進一段標記裏，那
    // 一段就露出來，行就長了——那正是這條規矩成立的前提。
    let wide = |ed: &Editor| -> usize {
        let drawn: usize = ed
            .drawn_on_line(0)
            .iter()
            .map(|(_, t)| yumete_cjk::str_width(t))
            .sum();
        let Some(line) = ed.line_text(0) else {
            return drawn;
        };
        let chars: Vec<char> = line.chars().collect();
        let hidden: usize = ed
            .hidden_on_line(0)
            .iter()
            .map(|&(a, b)| {
                chars[a.min(chars.len())..b.min(chars.len())]
                    .iter()
                    .map(|&c| yumete_cjk::char_width(c))
                    .sum::<usize>()
            })
            .sum();
        let whole: usize = chars.iter().map(|&c| yumete_cjk::char_width(c)).sum();
        drawn + whole.saturating_sub(hidden)
    };

    // 走遍這一行的每一個光標位置。
    press(&mut ed, "gg0");
    for step in 0..text.chars().count() {
        let (col, drawn) = (ed.cursor_visual_column(), wide(&ed));
        assert!(
            col <= drawn,
            "第 {step} 步：列號 {col} 超過了畫出來的 {drawn} 格"
        );
        ed.on_key(Key::Char('l'));
    }
}

#[test]
fn hjkl_walk_cells_when_the_file_is_a_grid() {
    let (dir, csv) = a_table("move");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    assert_eq!(ed.cell_position(), Some((1, 0)), "row 2, first cell");

    press(&mut ed, "l");
    assert_eq!(ed.cell_position(), Some((1, 1)), "one cell right");
    press(&mut ed, "l");
    assert_eq!(ed.cell_position(), Some((1, 2)));
    press(&mut ed, "l");
    assert_eq!(ed.cell_position(), Some((1, 2)), "the row ends");
    press(&mut ed, "h");
    assert_eq!(ed.cell_position(), Some((1, 1)));

    // Down a row keeps the column, and the cursor lands on the cell's start
    // rather than wherever the character count happened to fall.
    press(&mut ed, "j");
    assert_eq!(ed.cell_position(), Some((2, 1)));
    assert_eq!(ed.cell_text(2, 1), "土");
    press(&mut ed, "k");
    assert_eq!(ed.cell_position(), Some((1, 1)));

    // `0` and `$` are the row's ends, as they are a line's.
    press(&mut ed, "$");
    assert_eq!(ed.cell_position(), Some((1, 2)));
    press(&mut ed, "0");
    assert_eq!(ed.cell_position(), Some((1, 0)));

    // A count applies, as it does to every other motion.
    press(&mut ed, "2l");
    assert_eq!(ed.cell_position(), Some((1, 2)));

    std::fs::remove_dir_all(&dir).ok();
}

/// **A cell holds the delimiter and a line break — and the row keeps its
/// shape**: anything can be typed into a cell, and the quotes are the
/// editor's business.
///
/// An unquoted field cannot hold either character, so what refuses them is
/// only the *unquoted* state: the keystroke that needs quoting puts the
/// quotes there first ([`Editor::quote_the_cell`]), and what may never change
/// — the number of cells the row comes apart into — is what is asserted here.
#[test]
fn a_cell_cannot_be_typed_out_of() {
    let (dir, csv) = a_table("guard");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    let before = ed.current_buffer().text();
    let wide = ed.row_cells(1).len();

    // The delimiter goes in, and the field is quoted around it.
    press(&mut ed, "i");
    ed.on_key(Key::Char(','));
    assert_eq!(
        ed.row_cells(1).len(),
        wide,
        "still one row: {}",
        ed.current_buffer().text()
    );
    assert!(
        ed.current_buffer().text().contains("\",一\""),
        "{}",
        ed.current_buffer().text()
    );

    // So does a line break: the record is two lines of the file and one row of
    // the grid.
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.row_cells(1).len(),
        wide,
        "{}",
        ed.current_buffer().text()
    );
    assert_eq!(ed.record_height(1), 2, "two lines, one record");

    // Backspace at the cell's start would join it to the one before — and
    // `Home` inside a cell is that start (the value's, not the field's).
    ed.on_key(Key::Home);
    ed.on_key(Key::Backspace);
    assert!(ed.status().contains("格首"), "{}", ed.status());
    assert_eq!(ed.row_cells(1).len(), wide, "the delimiter survives");

    // …and one `u` takes the whole typing session back.
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), before, "and undoes itself");

    // A tab is still turned away: nothing quotes it into a use.
    press(&mut ed, "i");
    ed.on_key(Key::Char('\t'));
    assert_eq!(
        ed.current_buffer().text(),
        before,
        "a tab has no business here"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_detail_panel_says_what_the_whole_row_is() {
    let (dir, csv) = a_table("detail");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);

    let d = ed.detail().expect("a row has fields");
    // **標題一律是行號**，不用主鍵的值（主鍵的值可能很長）。這張表有主鍵 `字`，
    // 標題仍寫行號，不寫「一」。
    assert_eq!(d.title, "1", "titled by its row number");
    // Numbered exactly as the rows are, or the panel can never find the
    // field the cursor is in — which is how it came to scroll to the top
    // and light nothing.
    assert_eq!(d.here, " 1 字", "and it says which field you are in");
    assert!(
        d.rows.iter().any(|(name, _)| *name == d.here),
        "and it is one of them"
    );
    // **Numbered, and all of them** — the keys count columns (`t3/`,
    // `t20,20g`), and an empty field is a finding in a 拆分表, not a thing
    // to hide.
    assert_eq!(
        d.rows,
        vec![
            (" 1 字".to_string(), Some("一".to_string())),
            (" 2 ids_y".to_string(), Some("⿰木目".to_string())),
            (" 3 ids_g".to_string(), Some("⿰木目".to_string())),
        ]
    );

    // The header is not a row and has nothing to say about itself.
    ed.goto_line(1);
    assert!(ed.detail().is_none());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_key_index_is_not_rebuilt_while_a_cell_is_being_typed_in() {
    // The panel resolves the cell's components on every frame, so the
    // index behind it must not be rebuilt on every keystroke — over a
    // hundred thousand rows that was ten milliseconds a character.
    let dir = tmp().join(format!("yumete-index-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "d.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids_y"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "char,ids_y\n相,⿰木目\n木,木\n目,目\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    press(&mut ed, "l");
    assert_eq!(ed.detail().unwrap().links[0], ('木', Some(2)));

    // Typing in a cell that is not the key column cannot move a row or
    // rename one — table mode refuses Enter — so the index stands.
    ed.on_key(Key::Char('i'));
    for _ in 0..5 {
        ed.on_key(Key::Char('土'));
        assert_eq!(
            ed.detail().unwrap().links.last(),
            Some(&('目', Some(3))),
            "still resolving, without a rebuild"
        );
    }
    ed.on_key(Key::Esc);

    // But a row that really is renamed is seen, because leaving Insert
    // makes the index stale again.
    ed.goto_line(3);
    press(&mut ed, "c");
    ed.on_key(Key::Char('水'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.cell_text(2, 0), "水", "木's row is now 水's");
    ed.goto_line(2);
    press(&mut ed, "l");
    let links = ed.detail().unwrap().links;
    assert!(
        links.iter().any(|&(c, line)| c == '木' && line.is_none()),
        "木 has no row any more, and the panel says so: {links:?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_cell_is_entered_three_ways_and_typing_stays_inside_it() {
    let (dir, csv) = a_table("inside");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    press(&mut ed, "l");
    assert_eq!(ed.cell_text(1, 1), "⿰木目");

    // `i` is the cell's first character…
    ed.on_key(Key::Char('i'));
    assert_eq!(ed.mode(), Mode::Insert);
    assert_eq!(ed.cursor(), ed.cell_span(1, 1).unwrap().0);
    // …and inside, the arrows move by character, which is how the middle
    // of a 拆分 sequence is reached at all.
    ed.on_key(Key::Right);
    ed.on_key(Key::Right);
    ed.on_key(Key::Char('金'));
    assert_eq!(ed.cell_text(1, 1), "⿰木金目");
    // At the cell's edge they step next door — walking is not joining (#376).
    ed.on_key(Key::End);
    ed.on_key(Key::Right);
    assert_eq!(
        ed.cell_position(),
        Some((1, 2)),
        "into the one to the right"
    );
    assert_eq!(
        ed.cursor(),
        ed.cell_span(1, 2).unwrap().0,
        "in at its start"
    );
    ed.on_key(Key::Left);
    assert_eq!(
        ed.cursor(),
        ed.cell_span(1, 1).unwrap().1,
        "back in at its end"
    );
    ed.on_key(Key::Home);
    ed.on_key(Key::Left);
    assert_eq!(ed.cell_position(), Some((1, 0)));
    ed.on_key(Key::Right);
    assert_eq!(ed.cell_position(), Some((1, 1)));
    // Up and down keep to the column — the step `j` and `k` take from Normal.
    ed.on_key(Key::Down);
    assert_eq!(ed.cursor_line(), 2, "{}", ed.status());
    ed.on_key(Key::Up);
    assert_eq!(ed.cell_position(), Some((1, 1)));
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('u'));

    // `a` is after its last character.
    press(&mut ed, "a");
    assert_eq!(ed.cursor(), ed.cell_span(1, 1).unwrap().1);
    ed.on_key(Key::Char('金'));
    assert_eq!(ed.cell_text(1, 1), "⿰木目金");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('u'));

    // `c` takes the whole cell out and starts again — the common case in a
    // grid, where you land on a cell to give it a new value.
    press(&mut ed, "c");
    assert_eq!(ed.mode(), Mode::Insert);
    assert_eq!(ed.cell_text(1, 1), "", "emptied");
    ed.on_key(Key::Char('土'));
    assert_eq!(ed.cell_text(1, 1), "土");
    // The neighbours are untouched — the delimiters are still there.
    assert_eq!(ed.cell_text(1, 0), "一");
    assert_eq!(ed.cell_text(1, 2), "⿰木目");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('u'));
    assert_eq!(
        ed.cell_text(1, 1),
        "⿰木目",
        "and it all undoes in one step"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **`空格 t` 單子上寫着的每一個鍵，按下去都真的有事發生**。
///
/// Warning: **這一族的錯容易犯**：單子上寫了一個鍵，而那一支 `match` 裏没有它，
/// 於是按下去落到最後那個兜底，回的是「`t` 之後可以按這些」——等於編輯器自己說了
/// 一遍那張單子，卻没做事。往這一組搬鍵（如 `T`）時最容易漏。
///
/// 判準就是那個兜底：按完之後狀態欄**不許**是 `table_keys_say(那一檔)`。別的
/// 任何一句都算數——包括「這一招在這種表上做不了」，那是一個真的回答。
#[test]
fn every_key_the_table_group_lists_does_something() {
    use crate::editor::Bounds;

    // 四種處境，各有各的一張單子。
    let prose = || typed("那一年的雨下得久。\n");
    let md = || {
        let mut ed = typed("| 姓名 | 年紀 |\n| --- | --- |\n| 甲 | 三十 |\n| 乙 | 四十 |\n");
        ed.execute(":3").unwrap();
        ed
    };
    let block = || {
        let mut ed = typed("## 第三章\n木,AA\n目,BB\n田,CC\n\n那一年的雨下得久。\n");
        ed.execute(":2").unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        ed
    };

    let dir = tmp().join(format!("yumete-tkeys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("t.csv");
    std::fs::write(&csv, "char,ids_y\n相,⿰木目\n木,木\n目,目\n").unwrap();
    let file = || {
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        ed.goto_line(2);
        ed
    };

    // **第四檔就是全窗表格**：`.csv` 開起來窗口本來就是它的，所以 `␣t w` 只在
    // 這一張單子上，而這一條測試走得到它。
    // 一檔：在哪一種表格裏、窗口是不是這張表的、怎麽造出來。
    type Case<'a> = (Option<Bounds>, bool, &'a dyn Fn() -> Editor);
    let cases: [Case; 4] = [
        (None, false, &prose),
        (Some(Bounds::Md), false, &md),
        (Some(Bounds::Block), false, &block),
        (Some(Bounds::WholeFile), true, &file),
    ];

    for (inside, in_pane, make) in cases {
        // 兩句「什麽都没發生」：没人認的鍵落到兜底（再念一遍那張單子），以及
        // 光標根本不在表格裏那一句——後者擋在那一支 `match` 的中間。
        let dead = [
            Editor::table_keys_say(inside, in_pane),
            say!("hint.table.not-in-a-table"),
        ];
        // 先驗這一條測試自己驗得出東西：一個**不在**單子上的鍵要落到其中一句。
        let mut ed = make();
        press(&mut ed, " tZ");
        assert!(
            dead.contains(&ed.status().to_string()),
            "{inside:?}：没人認的鍵——{}",
            ed.status()
        );

        for (keys, what) in Editor::table_keys(inside, in_pane) {
            for token in keys.split_whitespace() {
                let mut ed = make();
                press(&mut ed, " t");
                press(&mut ed, token);
                // **開出一層菜單也算做了事**（如 `␣t x`）。那一類鍵不動狀態欄，
                // 它把下一問擺出來——`pending_menu` 有東西就是它做到了。
                let opened = ed.pending_menu().is_some();
                assert!(
                    opened || !dead.contains(&ed.status().to_string()),
                    "{inside:?}：單子上寫着 `␣t {token}`（{what}），按下去什麽都没發生——{}",
                    ed.status()
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`x` takes a record, `%` takes the table**: selecting a whole record is a
/// must, and copying the whole table is the other thing a reader wants.
///
/// The point of saying 「record」 rather than 「line」 is the fixture's second
/// row: a field holding a line break is two lines of the file and one row of
/// the grid, and `x` is the key that takes a row.
#[test]
fn x_takes_a_record_and_percent_takes_this_table() {
    let dir = tmp().join(format!("yumete-take-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("t.csv");
    let text = "a,b\n1,one\n2,\"two\nlines\"\n3,three\n";
    std::fs::write(&csv, text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    let taken = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };

    // The one-line record, whole — and the cursor was in the middle of it.
    ed.goto_line(2);
    press(&mut ed, "l");
    press(&mut ed, "x");
    assert_eq!(taken(&ed), "1,one\n", "{}", ed.status());

    // Pressed again it takes one more **record**, and the next one is two
    // lines of the file.
    press(&mut ed, "x");
    assert_eq!(taken(&ed), "1,one\n2,\"two\nlines\"\n", "{}", ed.status());

    // Standing in the two-line record, one `x` takes both of its lines.
    ed.goto_line(3);
    press(&mut ed, "x");
    assert_eq!(
        taken(&ed),
        "2,\"two\nlines\"\n",
        "一條記錄兩行：{}",
        ed.status()
    );

    // **`%` is this table, header and all** — and a file that is nothing but
    // a table is all of it.
    press(&mut ed, "%");
    assert_eq!(taken(&ed), text, "{}", ed.status());

    std::fs::remove_dir_all(&dir).ok();
}

/// **`v` grows by whole cells along the row**, for picking some cells of a
/// line to paste over another row.
///
/// The motions land the caret on a cell's first character, so a selection
/// that simply stopped there would be 「these two cells and the first 字 of
/// the third」. What the reader wants is cells.
#[test]
fn v_grows_by_whole_cells_along_the_row() {
    let dir = tmp().join(format!("yumete-vcells-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("v.csv");
    std::fs::write(&csv, "a,b,c\n一,二,三\n四,五,六\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    let taken = |ed: &Editor| {
        let (from, to) = ed.selection();
        ed.current_buffer().rope().slice(from..to).to_string()
    };

    ed.goto_line(2);
    press(&mut ed, "v");
    assert_eq!(taken(&ed), "一", "一格起步");
    press(&mut ed, "l");
    assert_eq!(taken(&ed), "一,二", "兩格，連中間那個分隔符");
    press(&mut ed, "l");
    assert_eq!(taken(&ed), "一,二,三", "三格");
    // …and back, a cell at a time.
    press(&mut ed, "h");
    assert_eq!(taken(&ed), "一,二", "縮回兩格");

    // **A point is not a selection**: with nothing being extended the caret
    // just stands in its cell, which the two 金 edges mark.
    //
    // `Esc` is what stops extending — at the top layer it does not cross a
    // layer, it does what it does everywhere (`esc_at_the_top_stays_at_the_top`).
    ed.on_key(Key::Esc);
    ed.goto_line(3);
    press(&mut ed, "l");
    assert_eq!(taken(&ed), "五", "一個字素，不是一格");

    std::fs::remove_dir_all(&dir).ok();
}

/// **A run of cells copies and is written over another row's cells**, for
/// picking some cells of a line and pasting them over another row.
///
/// One for one, left to right, and the row keeps every delimiter it had —
/// what is being replaced is contents. The key is `R`, not `p`: a row's cell
/// count belongs to the table, so there is nothing a run can be *inserted*
/// into, and 「寫到已經有東西的地方」 is `R` in both reference keymaps.
#[test]
fn a_run_of_cells_goes_over_another_rows_cells() {
    let dir = tmp().join(format!("yumete-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("run.csv");
    std::fs::write(&csv, "a,b,c,d\n一,二,三,四\n壹,貳,參,肆\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();

    // Two cells of row 1 — narrower than the row, so it is a run.
    ed.goto_line(2);
    press(&mut ed, "vl");
    press(&mut ed, "y");
    assert!(ed.status().contains('2'), "取了兩格：{}", ed.status());

    // **`p` is not the key.** It puts a record in, and a run is not one.
    ed.on_key(Key::Esc);
    ed.goto_line(3);
    press(&mut ed, "p");
    assert_eq!(ed.status(), say!("table.p-only-puts-records"));
    assert_eq!(
        ed.current_buffer().text(),
        "a,b,c,d\n一,二,三,四\n壹,貳,參,肆\n"
    );

    // Down to row 2 and over its first two cells.
    press(&mut ed, "R");
    assert_eq!(
        ed.current_buffer().text(),
        "a,b,c,d\n一,二,三,四\n一,二,參,肆\n",
        "{}",
        ed.status()
    );

    // …and it can start anywhere on the row, not only at its head.
    ed.goto_line(3);
    ed.on_key(Key::Tab);
    ed.on_key(Key::Tab);
    press(&mut ed, "R");
    assert_eq!(
        ed.current_buffer().text(),
        "a,b,c,d\n一,二,三,四\n一,二,一,二\n",
        "{}",
        ed.status()
    );

    // **Doesn't fit, nothing moves.** Two cells in the register, and the
    // cursor on the last column.
    ed.goto_line(3);
    for _ in 0..3 {
        ed.on_key(Key::Tab);
    }
    press(&mut ed, "R");
    assert_eq!(ed.status(), say!("table.cells-do-not-fit", 2, 1));
    assert_eq!(
        ed.current_buffer().text(),
        "a,b,c,d\n一,二,三,四\n一,二,一,二\n"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **An empty column does not stop a selection growing**: `v l l` goes on
/// past empty cells.
///
/// A cell with nothing in it is one position wide, so stepping back from its
/// end would land on the padding, which belongs to no cell — and the next `l`
/// would then read the cell *before* it and walk back.
#[test]
fn an_empty_cell_does_not_stop_the_selection_growing() {
    let mut ed = typed("| 名 | 說明 | 數 |\n| --- | --- | --- |\n| 甲 |  | 12 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    press(&mut ed, "vl");
    assert_eq!(ed.cell_position().map(|(_, at)| at), Some(1), "在空格子上");
    press(&mut ed, "l");
    assert_eq!(ed.cell_position().map(|(_, at)| at), Some(2), "走過去了");
    press(&mut ed, "y");
    assert_eq!(ed.status(), say!("table.yanked-cells", 3));
}

/// **`y` over whole records takes records**, however many rows are
/// selected.
///
/// The far end of the selection is measured against its own record, not the
/// *near* record's cells — that subtraction would saturate to zero, and `x y`
/// would say 「取了一格」 and take one. What `x` and `%` leave standing is
/// records, and a record is a line — which is the one thing `p` can put into a
/// grid.
#[test]
fn y_over_whole_records_takes_records() {
    let mut ed = typed("| 名 | 數 |\n| --- | --- |\n| 甲 | 12 |\n| 乙 | 34 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    press(&mut ed, "xy");
    assert_eq!(ed.status(), say!("table.yanked-records", 1));
    press(&mut ed, "p");
    let text = ed.current_buffer().text();
    assert_eq!(text.lines().count(), 5, "一條記錄進來了：{text}");
    assert_eq!(text.lines().nth(3), text.lines().nth(2), "{text}");
    press(&mut ed, "2x");
    press(&mut ed, "y");
    assert_eq!(ed.status(), say!("table.yanked-records", 2));
    press(&mut ed, "%");
    press(&mut ed, "y");
    assert_eq!(
        ed.status(),
        say!("table.yanked-records", 5),
        "整張表也是記錄"
    );
}

/// **`R` writes the register's records over the records here** — the other
/// half of 「`p` puts in, `R` writes over」.
///
/// Warning: **the guard has to be told this is whole rows going in.** Asked without
/// a position it reads the row's own `|` as delimiters being typed into a cell,
/// and answers 「格子裏要寫，寫成 \|」 about a pipe nobody typed.
#[test]
fn r_writes_a_record_over_another_record() {
    let mut ed = typed("| 名 | 數 |\n| --- | --- |\n| 甲 | 12 |\n| 乙 | 34 |\n");
    ed.goto_line(4);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    press(&mut ed, "xy");
    assert_eq!(ed.status(), say!("table.yanked-records", 1));
    // Nothing selected, so the target is the cursor's own record.
    ed.goto_line(3);
    press(&mut ed, "R");
    assert_eq!(ed.status(), say!("table.records-replaced", 1));
    let text = ed.current_buffer().text();
    assert_eq!(text.lines().count(), 4, "没多出一行：{text}");
    assert_eq!(text.lines().nth(2), text.lines().nth(3), "{text}");
}

/// **Both keymaps' spelling of 「this line's two ends」 walks cells at the top
/// layer**: `gh` and `gl` work in the cell layer under the helix keymap too.
///
/// `0`/`$`/`Home`/`End` are claimed by the layer model; `g h`/`g l`/`g s` are a
/// `g` sequence and must be claimed as well, or the helix hand cannot reach a
/// motion the vim hand can — and gets the cell's own two ends instead, which
/// at the top layer is where the cursor already is.
#[test]
fn the_rows_two_ends_answer_to_either_spelling() {
    let mut ed = typed("| 名 | 說明 | 數 |\n| --- | --- | --- |\n| 甲 | 第一條 | 12 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    let at = |ed: &Editor| ed.cell_position().map(|(_, at)| at);
    for keys in ["$", "gl"] {
        press(&mut ed, "0");
        press(&mut ed, keys);
        assert_eq!(at(&ed), Some(2), "{keys}");
    }
    for keys in ["0", "gh", "gs"] {
        press(&mut ed, "$");
        press(&mut ed, keys);
        assert_eq!(at(&ed), Some(0), "{keys}");
    }
    ed.on_key(Key::End);
    assert_eq!(at(&ed), Some(2));
    ed.on_key(Key::Home);
    assert_eq!(at(&ed), Some(0));

    // **Inside a cell they are that cell's own two ends** — which is what
    // makes vim's `0 v $` mean 「this cell」 without anybody teaching it to.
    press(&mut ed, "l");
    ed.on_key(Key::Enter);
    let (first, past) = ed.cell_span(2, 1).unwrap();
    press(&mut ed, "gl");
    assert_eq!(ed.caret(), past - 1, "格尾是這一格的末字");
    press(&mut ed, "gh");
    assert_eq!(ed.caret(), first, "格首是這一格的頭一個字");
    assert_eq!(at(&ed), Some(1), "没離開這一格");
}

/// **`%` takes the table, not the chapter it sits in.**
#[test]
fn percent_in_a_document_takes_the_table_and_stops() {
    let mut ed = typed("前文\n\n| a | b |\n| --- | --- |\n| 一 | 二 |\n\n後文\n");
    ed.execute(":syntax markdown").unwrap();
    ed.goto_line(5);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    press(&mut ed, "%");
    let (from, to) = ed.selection();
    let took = ed.current_buffer().rope().slice(from..to).to_string();
    assert!(took.starts_with("| a | b |"), "從表頭起：{took:?}");
    assert!(took.trim_end().ends_with("|"), "到末一行止：{took:?}");
    assert!(
        !took.contains("前文") && !took.contains("後文"),
        "不碰散文：{took:?}"
    );
}

/// **A grid opens on cells, and one key goes inside one.**
///
/// The reverse of what #356 settled, and deliberately: that decision —
/// 「the cell is not what a writer mostly wants — the characters in it are」
/// — holds when reaching the characters means a toggle with no mark on the
/// screen. Going down is one key with a word on the status line, so the cheap
/// default is the one that reads a table rather than edits it.
#[test]
fn a_grid_opens_on_cells_and_one_key_goes_inside_one() {
    let dir = tmp().join(format!("yumete-layer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "d.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids_y"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "char,ids_y\n相,⿰木目\n木,木\n目,目\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    // **開着就是整格**: the whole cell is the unit, and the mode word says so.
    assert_eq!(ed.table_layer(), Layer::Whole);
    assert_eq!(ed.mode_label().as_deref(), Some("TBL.NOR"));
    assert!(
        !ed.table_layer().caret(Mode::Normal),
        "no character to stand on"
    );
    // **The status line names the column and stops there** (#496).
    assert_eq!(ed.table_status().as_deref(), Some("char"));

    // By the cell: one `l` crosses the whole of 「相」 and the delimiter.
    press(&mut ed, "l");
    assert_eq!(ed.cell_position(), Some((1, 1)));
    assert_eq!(ed.char_at_cursor(), Some('⿰'), "at the cell's first 字");

    // `Enter`, and the same key steps one character.
    ed.on_key(Key::Enter);
    assert_eq!(ed.table_layer(), Layer::Inside);
    assert_eq!(
        ed.mode_label().as_deref(),
        Some("CEL.NOR"),
        "the layer is in the word"
    );
    // …and the status line still names nothing but the column the cursor is
    // in, which by now is the second one (#496).
    assert_eq!(
        ed.table_status().as_deref(),
        Some("ids_y"),
        "still just the column"
    );
    // …and the hint row says nothing about it: moving by cell is folded into
    // `␣t`, so the hint is not needed. 三格裏最貴的一格不花在單子上已經有的東西上。
    ed.status.clear();
    let Hint::Keys(_, keys) = ed.hint() else {
        panic!("still in a grid")
    };
    assert!(!keys.iter().any(|(k, _)| *k == "T"), "{keys:?}");
    press(&mut ed, "l");
    assert_eq!(ed.char_at_cursor(), Some('木'), "one 字, not one cell");
    press(&mut ed, "l");
    assert_eq!(ed.char_at_cursor(), Some('目'));

    // **And at the cell's edge `l` steps into the one next door** (aligned
    // upward: h/l cross too). 「相」 is the whole of the first cell, so the
    // first press is already at its edge.
    //
    // The arrows in Insert cross too (#376). A direction means the same thing
    // in either mode, which is the rule 「typing does not change what a
    // direction means」 that `j`/`k` and the arrows already keep.
    ed.goto_line(2);
    press(&mut ed, "l");
    assert_eq!(
        ed.char_at_cursor(),
        Some('⿰'),
        "`l` crosses at the cell's edge"
    );
    assert_eq!(ed.cell_position(), Some((1, 1)), "into the next cell");
    press(&mut ed, "h");
    assert_eq!(
        ed.char_at_cursor(),
        Some('相'),
        "and back onto its last character"
    );
    ed.on_key(Key::Tab);
    assert_eq!(ed.char_at_cursor(), Some('⿰'), "`Tab` crosses too");

    // `Esc` back up, and the cursor snaps to cells again.
    ed.on_key(Key::Esc);
    assert_eq!(ed.table_layer(), Layer::Whole);
    press(&mut ed, "h");
    assert_eq!(ed.cell_position(), Some((1, 0)));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn enter_asks_who_uses_this_when_the_cell_is_not_a_link() {
    // Standing on 卵 in the key column, `Enter` does not stop at 「這一格不指向
    // 任何一行」 — true, and useless. The question a 拆分表 is corrected by
    // is the other way round: *who uses this?*
    let dir = tmp().join(format!("yumete-who-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "d.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids_y"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("d.csv");
    std::fs::write(
        &csv,
        "char,ids_y\n木,木\n相,⿰木目\n林,⿰木木\n目,目\n杏,⿱木口\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.execute("2").unwrap();
    assert_eq!(ed.cell_text(1, 0), "木", "the key column");

    // Every 木 in the column the schema names, down it from the top —
    // and the cursor starts at the **first** whatever row it was standing
    // on, so asking about 木 gives the same route every time.
    //
    // Five, not four: 林 is ⿰木木 and that is two of them, exactly as `/`
    // would count two matches on one line. A column search differs from a
    // row search in its *direction* and in nothing else.
    press(&mut ed, " t/");
    assert_eq!(ed.cursor_line(), 1, "木 itself, the first of them");
    assert!(ed.status().contains("1/5"), "{}", ed.status());
    // …and the match is the selection, as `/` leaves it.
    let (a, b) = ed.selection();
    assert_eq!(
        ed.current_buffer().rope().slice(a..b).to_string(),
        "木",
        "the match is what is marked"
    );
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.cursor_line(), (2), "相");
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.cursor_line(), (3), "林's first 木");
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.cursor_line(), (3), "…and its second");
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.cursor_line(), (5), "杏");
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.cursor_line(), (1), "and round again");
    ed.on_key(Key::Char('N'));
    assert_eq!(ed.cursor_line(), (5), "and back");

    // …and the reverse question again, from a different row.
    ed.on_key(Key::Tab);
    ed.execute("5").unwrap();
    assert_eq!(ed.cell_text(4, 0), "目");
    press(&mut ed, " t/");
    assert!(
        ed.status().contains("1/2"),
        "目 is used twice: {}",
        ed.status()
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn d_on_a_grid_means_the_cell() {
    let (dir, csv) = a_table("clear");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    let cell = ed.cell_text(1, 0);
    assert!(!cell.is_empty());
    press(&mut ed, "d");
    assert_eq!(ed.cell_text(1, 0), "", "{}", ed.status());
    assert_eq!(
        ed.row_cells(1).len(),
        ed.row_cells(0).len(),
        "the row kept its shape"
    );
    // Warning: **`d` cuts the cell into the register, `A-d` leaves it alone** —
    // prose's rule, and the grid follows it key for key, so one key never
    // means opposite things in prose and in a table.
    //
    // **`R` 把它蓋回去，不是 `p`**：一格插不進一行裏去，所以「寫到已經有東西的
    // 地方」是 `R`。
    press(&mut ed, "R");
    assert_eq!(ed.cell_text(1, 0), cell, "what `d` cut can be put back");
    ed.on_key(Key::Alt('d'));
    assert_eq!(ed.cell_text(1, 0), "", "A-d 也清得掉");
    // 而寄存器没動：剛纔那一格還在上面，蓋得回來。
    press(&mut ed, "R");
    assert_eq!(ed.cell_text(1, 0), cell, "A-d 不吃寄存器");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn row_goes_straight_to_the_row_a_character_names() {
    // The index has always been built and has always answered in about
    // 300 ns; nothing let a person ask it. Finding 木 in a 123,380-row
    // table meant `/^木,` and hoping no other row started that way.
    let dir = tmp().join(format!("yumete-row-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "d.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids_y"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "char,ids_y\n相,⿰木目\n木,木\n目,目\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.execute("table-jump 目").is_ok());
    assert_eq!(ed.cursor_line(), 3, "{}", ed.status());
    assert!(ed.execute("table-jump 卵").is_ok());
    assert!(ed.status().contains("没有"), "{}", ed.status());
    // …and `C-o` comes back, because a jump is a jump.
    assert!(ed.execute("table-jump 木").is_ok());
    assert_eq!(ed.cursor_line(), 2);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_hidden_column_is_read_and_written_but_not_walked() {
    // Two of the 拆分表's twenty-eight columns are empty in all 123,380
    // rows and cost eight cells each across the whole page. `:table-hide`
    // is for those — the file still has them, this reader does not care.
    // **A way of looking, kept in the data directory**: nothing about it
    // goes beside the data.
    let dir = tmp().join(format!("yumete-hide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "h.csv", "schema": {"fields": [{"name": "a"}, {"name": "b"}, {"name": "c"}]}}]}"#,
    )
    .unwrap();
    let csv = dir.join("h.csv");
    let text = "a,b,c\n一,,三\n";
    std::fs::write(&csv, text).unwrap();
    let paths = (dir.join("config.toml"), dir.join("data"));
    let mut ed = Editor::new();
    ed.knows_its_paths(paths.0.clone(), paths.1.clone());
    ed.open_file(&csv).unwrap();
    assert!(ed.table().is_some());
    assert!(ed.column_shows(1), "nothing hidden yet");
    ed.execute(":table-hide 2").unwrap();
    assert!(!ed.column_shows(1), "b is hidden: {}", ed.status());
    ed.goto_line(2);
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(0));
    press(&mut ed, "l");
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(2),
        "`l` steps over the hidden column, not into it"
    );
    press(&mut ed, "h");
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(0));
    // …and the file is untouched: hidden is about reading, not about data.
    assert!(ed.execute("w").is_ok());
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), text);
    assert!(!std::fs::read_to_string(dir.join("datapackage.json"))
        .unwrap()
        .contains("hidden"));
    assert!(
        paths.1.join("tables.txt").is_file(),
        "remembered in the data directory"
    );

    // Remembered for this file: the next session hides it too, until shown.
    let mut again = Editor::new();
    again.knows_its_paths(paths.0.clone(), paths.1.clone());
    again.open_file(&csv).unwrap();
    assert!(!again.column_shows(1), "still hidden");
    again.execute(":table-show 2").unwrap();
    assert!(again.column_shows(1));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn table_check_answers_the_four_questions_nobody_can_answer_by_eye() {
    let dir = tmp().join(format!("yumete-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "c.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("c.csv");
    std::fs::write(
        &csv,
        // line 2 names a component with no row; line 3 is the wrong width;
        // line 5 repeats line 4's name.
        "char,ids\n相,⿰木卵\n寬,一,二\n木,木\n木,木\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.execute("table-check").is_ok());
    let out = ed.current_buffer().text();
    // **檔名不在行上**：整份報告說的就是這一個檔，緩衝區的名字已經寫着。行頭那
    // 個號就是去處，`gf` 讀它。
    // No column is declared a link, so a component with no row is not a
    // finding: the list opens on the wrong-width row.
    assert!(!out.contains("卵"), "{out}");
    assert!(
        out.starts_with("3: ") && out.contains(&say!("chaifen.wrong-column-count", 3, 3, 2)),
        "{out}"
    );
    assert!(
        out.contains("\n5: ") && out.contains(&say!("chaifen.duplicate-row-name", 5, "木", 4)),
        "{out}"
    );
    assert!(!out.contains("c.csv"), "檔名不該在行上：{out}");
    // ⿰ is grammar, so it is not listed as a missing component.
    // A clean table says so and opens nothing.
    std::fs::write(&csv, "char,ids\n木,木\n目,目\n").unwrap();
    ed.open_file(&csv).unwrap();
    ed.execute("reload!").ok();
    let buffers = ed.buffer_count();
    assert!(ed.execute("table-check").is_ok());
    assert!(
        ed.status().contains(&say!("table.check-clean", "c.csv", 2)),
        "{}",
        ed.status()
    );
    assert_eq!(ed.buffer_count(), buffers, "no buffer for no findings");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_column_search_reads_down_before_across() {
    // `/` reads the page the way a page is read; a table has a second way
    // a document does not have. The only difference is the direction: the
    // pattern is a regex, the match is the selection, `n` walks, it wraps.
    let dir = tmp().join(format!("yumete-colsearch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("d.csv");
    // Two columns. Read across, 甲 comes at row 1 then row 2; read down,
    // both of column A come before either of column B.
    std::fs::write(&csv, "a,b\n甲一,甲二\n甲三,甲四\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    assert!(
        ed.execute("table-find column 甲").is_ok(),
        "{}",
        ed.status()
    );
    assert!(ed.status().contains("1/4"), "{}", ed.status());
    // The hits are *shown* in the other work area; the cursor stays where
    // it was standing, which is the point of the split (Feature #176).
    let where_am_i = |ed: &Editor| {
        let at = ed.other_pane().expect("the other work area").cursor();
        let line = ed.current_buffer().rope().char_to_line(at);
        let cell = ed
            .row_cells(line)
            .iter()
            .position(|&(from, to)| {
                let start = ed.current_buffer().rope().line_to_char(line);
                at >= start + from && at <= start + to
            })
            .unwrap_or(0);
        (line, cell)
    };
    assert_eq!(where_am_i(&ed), (1, 0), "column a, row 1");
    ed.on_key(Key::Char('n'));
    assert_eq!(where_am_i(&ed), (2, 0), "column a, row 2 — still column a");
    ed.on_key(Key::Char('n'));
    assert_eq!(where_am_i(&ed), (1, 1), "only now column b");
    ed.on_key(Key::Char('n'));
    assert_eq!(where_am_i(&ed), (2, 1));
    ed.on_key(Key::Char('n'));
    assert_eq!(where_am_i(&ed), (1, 0), "and it wraps");

    // A row search is `/`, and reads the other way.
    assert!(ed.execute("table-find row 甲").is_ok());
    assert_eq!(ed.cursor_line(), 1);

    // No direction means row, because that is what a search is anywhere
    // but a table.
    assert!(ed.execute("table-find 甲").is_ok());
    // A pattern is a pattern in both directions.
    assert!(ed.execute("table-find column 甲[一三]").is_ok());
    assert!(ed.status().contains("1/2"), "{}", ed.status());
    std::fs::remove_dir_all(&dir).ok();
}

/// `J K H L` and `C-d`/`C-u` mean "several rows" in a table, and a table's
/// rows are not the same width twice — so aiming at a *character* column,
/// which is what the page motions do everywhere else, drifts sideways as
/// it goes: in column 5, press J, land in column 10.
#[test]
fn paging_through_a_table_keeps_to_the_column() {
    let dir = tmp().join(format!("yumete-page-column-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("wide.csv");
    // Deliberately ragged, and by a lot: the first field swings between 1
    // and 19 characters, so the character offset of column c on one row is
    // past the end of another row entirely.
    let mut text = String::from("a,b,c,d\n");
    for i in 0..40 {
        let wide = "x".repeat(1 + (i % 7) * 3);
        text.push_str(&format!("{wide},b{i},c{i},d{i}\n"));
    }
    std::fs::write(&csv, &text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.set_page(8, 8);
    assert!(ed.enter_table(), "{}", ed.status());
    // Row 7 is the widest of the seven; half a page on is one of the
    // narrowest, whose whole line is shorter than where column c starts
    // here.
    ed.goto_line(7);
    press(&mut ed, "ll");
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(2), "column c");
    let row = ed.cursor_line();
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(2),
        "still column c"
    );
    assert!(ed.cursor_line() > row + 1, "and it moved several rows");
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(2),
        "and coming back"
    );
    assert_eq!(ed.cursor_line(), row, "to the row it started on");
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(2),
        "C-d is the same motion"
    );
    ed.on_key(Key::Ctrl('f'));
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(2),
        "and a whole page of it"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_table_with_no_declared_scope_searches_all_of_it() {
    // No refusal like 「這張表没說哪些是拆分欄」: a schema is an optimisation
    // — two columns instead of twenty-eight — not a licence.
    let dir = tmp().join(format!("yumete-scope-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "a,b\n甲,乙\n丙,甲\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    ed.goto_line(2);
    press(&mut ed, " t/");
    assert_eq!(ed.cursor_line(), (1), "{}", ed.status());
    assert!(
        ed.status().contains("未指定"),
        "and it says so: {}",
        ed.status()
    );
    assert!(ed.status().contains("1/2"), "{}", ed.status());
    ed.on_key(Key::Char('n'));
    // Down the first column and then down the second: the second hit is
    // the 甲 in row 2's *other* column.
    assert_eq!(ed.cursor_line(), (2), "the other column");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_cell_can_be_copied_and_a_row_can_be_duplicated() {
    // The guard that makes the grid safe must not make this impossible:
    // `v l y` reaches across the delimiter, and pasting what it took has to
    // go through. In the grid the cell is the unit, so it is the unit copy
    // and paste work in too.
    let (dir, csv) = a_table("copy");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    press(&mut ed, "l");
    assert_eq!(ed.cell_text(1, 1), "⿰木目");

    // One key takes the cell, one key writes it over another. **`R`, not
    // `p`**: a row's cell count belongs to the table, so nothing cell-sized
    // can be *inserted* into one.
    press(&mut ed, "y");
    assert!(ed.status().contains("一格"), "{}", ed.status());
    press(&mut ed, "j");
    assert_eq!(ed.cell_text(2, 1), "土");
    press(&mut ed, "R");
    assert_eq!(ed.cell_text(2, 1), "⿰木目", "the cell was replaced");
    assert_eq!(ed.cell_text(2, 0), "二", "and its neighbours are untouched");
    assert_eq!(ed.cell_text(2, 2), "土");
    assert_eq!(ed.current_buffer().text().matches(',').count(), 6);

    // A whole row in the register becomes a whole new row — which is how a
    // variant character gets its neighbour's decomposition.
    press(&mut ed, "Y");
    press(&mut ed, "p");
    let text = ed.current_buffer().text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "a row was added: {lines:?}");
    assert_eq!(lines[2], lines[3], "and it is a copy of the one above");
    assert_eq!(ed.cursor_line(), 3, "the cursor is on the new row");
    assert!(!ed.row_is_ragged(3), "which is a whole row, not a fragment");

    // **Half a row goes over the cells from here on**, for picking some cells
    // of a line and pasting them over another row: one cell for one cell,
    // left to right, every delimiter kept.
    ed.goto_line(4);
    ed.set_register_for_test("二,土");
    press(&mut ed, "R");
    assert_eq!(
        ed.current_buffer().text().lines().count(),
        4,
        "no row was added"
    );
    assert_eq!(ed.cell_text(3, 0), "二", "{}", ed.status());
    assert_eq!(ed.cell_text(3, 1), "土");
    assert!(ed.status().contains('2'), "說了幾格：{}", ed.status());

    std::fs::remove_dir_all(&dir).ok();
}

/// A substitution that would reshape a grid names a way through, and the
/// way through works.
#[test]
fn the_grid_refusal_names_a_way_through() {
    let table = "| 鍵 | 拆分 |\n| --- | --- |\n| 木 | 木 |\n";
    let mut ed = typed(table);
    ed.execute(":%s/拆分/拆分 | 註/").ok();
    assert!(
        ed.status()
            .contains(&say!("table.substitution-would-change-width", 1, 4, 5)),
        "{}",
        ed.status()
    );
    assert_eq!(ed.current_buffer().text(), table);
    // …and with the flag it goes through.
    ed.execute(":%s/拆分/拆分 | 註/t").unwrap();
    assert!(
        ed.current_buffer().text().contains("拆分 | 註"),
        "{}",
        ed.status()
    );
}

/// **The panel's refusal names a way the panel can take.**
///
/// Not the `:s` sentence, 「加 t 旗標(`:%s/…/…/gt`)」: there is nowhere in a
/// panel to type a flag. `:replace!` is forceable and its bang is read.
#[test]
fn the_panels_grid_refusal_names_the_bang() {
    let table = "| 鍵 | 拆分 |\n| --- | --- |\n| 木 | 木 |\n";
    let find_and_replace = |ed: &mut Editor| {
        ed.search.query = "拆分".to_string();
        ed.search.replace = "拆分 | 註".to_string();
        ed.owed_search = true;
        ed.settle_search();
        ed.replace_all_found();
    };

    let mut ed = typed(table);
    ed.execute(":replace").ok();
    find_and_replace(&mut ed);
    assert!(ed.status().contains(":replace!"), "{}", ed.status());
    assert!(!ed.status().contains("t 旗標"), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), table, "refused, so unchanged");

    // …and with the bang it goes through.
    let mut ed = typed(table);
    ed.execute(":replace!").ok();
    find_and_replace(&mut ed);
    assert!(
        ed.current_buffer().text().contains("拆分 | 註"),
        "{}\n{}",
        ed.current_buffer().text(),
        ed.status()
    );
}

/// The same paste into a CSV — the block lands, and one too wide is
/// refused rather than shifting every column right of it (#226).
#[test]
fn j_and_k_in_a_grid_keep_the_cell_they_are_in() {
    // **In a grid the column is the cell** (#357). The goal column is worked
    // out from the document — text plus the padding a `|` table carries — and
    // `t f`/`t t` draw a grid of their own to different widths, so `j` walked
    // one set of columns under a page laid out to another and the caret
    // drifted sideways as it went down. Two rows whose cells are wildly
    // different widths make the two answers disagree on purpose.
    let dir = tmp().join(format!("yumete-gridjk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("book.md");
    std::fs::write(
        &doc,
        "| 名 | 註 |\n| --- | --- |\n| 甲 | 這是很長的一格 |\n| 乙乙乙乙乙乙乙 | 丁丁丁 |\n| 丙 | 戊 |\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.open_file(&doc).unwrap();
    ed.execute(":3").unwrap();
    assert!(ed.enter_table_as(true), "{}", ed.status());
    // `hjkl` by character, which is where the drift would show — so down into
    // the cell first.
    ed.on_key(Key::Tab);
    ed.on_key(Key::Enter);

    // Stand in the second cell of the first data row, two characters in.
    let (line, _) = ed.cell_position().unwrap();
    let (from, _) = ed.cell_span(line, 1).unwrap();
    ed.set_cursor(from + 2);
    assert_eq!(ed.cell_position().map(|(_, c)| c), Some(1));

    // Down: the same cell, the same way into it — not whichever cell the
    // document's own column happens to land in on a much wider row.
    ed.on_key(Key::Char('j'));
    let (below, cell) = ed.cell_position().unwrap();
    assert_eq!(cell, 1, "j kept the cell it was in");
    assert_eq!(below, line + 1, "and went one row down");
    let (a, _) = ed.cell_span(below, 1).unwrap();
    assert_eq!(ed.cursor(), a + 2, "and the same way into it");

    // …and back up again lands where it started.
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.cursor(), from + 2, "k comes back");

    // Into a cell too narrow to hold that offset, the caret stops on that
    // cell's **last character** rather than spilling into the one after it.
    // Warning: **On the character, not past it.** The content's end is the
    // space beside the wall — drawn, but not a character of the cell, and 全窗
    // is a view of the content.
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('j'));
    let (last, cell) = ed.cell_position().unwrap();
    assert_eq!(cell, 1, "still the same cell");
    let (a, b) = ed.cell_span(last, 1).unwrap();
    let on_the_last = motion::prev_grapheme(ed.current_buffer().rope(), b).max(a);
    assert_eq!(
        ed.cursor(),
        (a + 2).min(on_the_last),
        "clamped, not spilled"
    );
    assert_ne!(ed.cursor(), b, "不停在内容後面那一格");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_search_in_the_grid_stays_in_the_table() {
    // **A hit the caret cannot reach is worse than no hit** (#354). With the
    // grid holding the pane the caret is held inside the table, while `/`
    // searched the whole document: it found 甲 in the prose, the clamp dragged
    // the caret back to the table's edge — **onto no match at all** — and the
    // next `n` searched from there and found the same unreachable hit again.
    // So `n` stopped going round the table, which is the one thing it is for.
    let dir = tmp().join(format!("yumete-gridfind-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("book.md");
    std::fs::write(
        &doc,
        "甲在上面這段散文裏。\n\n| 名 | 註 |\n| --- | --- |\n| 乙 | 甲 |\n| 丙 | 甲 |\n\n甲也在下面。\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.open_file(&doc).unwrap();
    ed.execute(":5").unwrap();
    // **The pane**, which is where the caret is held (`t t`) — the clamp and
    // this scope are tied to the same question, `takes_the_pane`.
    assert!(ed.enter_table_as(true), "{}", ed.status());
    let (first, last) = ed.table_row_span().expect("a table under the cursor");

    let selected = |ed: &Editor| {
        let (a, b) = ed.selection();
        ed.current_buffer().rope().slice(a..b).to_string()
    };

    ed.on_key(Key::Char('/'));
    ed.insert_committed("甲");
    ed.on_key(Key::Enter);

    // Six presses over two in-table hits: every one of them must land **on a
    // 甲**, and every one inside the table.
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..6 {
        assert_eq!(selected(&ed), "甲", "press {i} left the caret off the hit");
        let line = ed.cursor_line();
        assert!(
            (first..=last).contains(&line),
            "press {i} landed on line {line}, outside {first}..={last}"
        );
        seen.insert(line);
        ed.on_key(Key::Char('n'));
    }
    assert_eq!(seen.len(), 2, "it went round both rows, not stuck on one");

    // …and a word only the prose says is said to be absent, rather than found
    // where the caret cannot follow.
    ed.on_key(Key::Char('/'));
    ed.insert_committed("散文");
    ed.on_key(Key::Enter);
    assert!(
        !ed.status().is_empty(),
        "it says the table does not hold it"
    );
    assert_eq!(selected(&ed), "甲", "and nothing moved");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_quoted_field_is_read_as_the_one_field_it_is() {
    // **One quoted comma is enough, and the file need not be strange** (#307,
    // #311): clean rows, and somewhere among them `2500,"Smith, John",note`.
    // `cells` reads the quotes rather than splitting on the delimiter and
    // nothing more — split that way, the row would have four fields, and an
    // edit to the one *beside* the name would write the row back from the
    // wrong pieces (`2500,"Smith,ZZ,note`). So there is nothing to refuse: the
    // row is a row and its cells are its cells.
    let dir = tmp().join(format!("yumete-quoted-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("people.csv");
    let text = "id,name,note\n1,佐藤,甲\n2500,\"Smith, John\",note\n3,鈴木,丙\n";
    std::fs::write(&csv, text).unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    // Three cells on the quoted row, and the middle one is the whole name.
    assert_eq!(ed.cell_text(2, 1), "\"Smith, John\"");
    assert_eq!(ed.cell_text(2, 2), "note");

    // Changing the cell *beside* the name leaves the name alone — which is
    // the whole point.
    ed.execute(":3").unwrap();
    ed.on_key(Key::Tab);
    ed.on_key(Key::Tab);
    press(&mut ed, "cZZ");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "id,name,note\n1,佐藤,甲\n2500,\"Smith, John\",ZZ\n3,鈴木,丙\n",
        "{}",
        ed.status()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_grid_is_drawn_where_the_cursor_goes() {
    // The parser and the drawing both read the quotes (#391), or the two
    // halves of the same table disagree about a row: the cursor walks three
    // cells and the page draws four boxes, and the bar at the top of the page
    // (#379) — which numbers the columns off the drawing — names one column
    // while pointing at another. Nothing is written wrongly, because writing
    // goes through the cells; it is the picture that would be false.
    let dir = tmp().join(format!("yumete-drawn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("people.csv");
    std::fs::write(
        &csv,
        "name,note,age\n\"Smith, John\",ok,30\n\"Doe, Jane\",fine,60\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    for line in 0..3 {
        assert_eq!(
            ed.table_cells_on_line(line),
            ed.row_cells(line),
            "line {} is drawn in different places than it is walked",
            line + 1
        );
        assert_eq!(ed.table_cells_on_line(line).len(), 3, "line {}", line + 1);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// A record whose quote runs on is two lines to a grid that reads one record
/// to a line — and `:table-check` says *that*, not 「this line is 1 column」
/// (#391).
#[test]
fn a_record_that_runs_on_is_named_by_the_check() {
    let dir = tmp().join(format!("yumete-runs-on-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("people.csv");
    // Most of the file is a clean grid, so it opens: the warning at the door
    // is only ever asked of a file that fails to be one.
    let text =
        "name,note,age\n\"Smith, John\",ok,30\n\"runs on,here,40\nstill going\",no,50\n甲,乙,丙\n";
    std::fs::write(&csv, text).unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    ed.execute(":table-check").unwrap();
    let listing = ed.current_buffer().text();
    assert!(listing.starts_with("3: "), "{listing:?}");
    assert!(
        listing.contains(&say!("chaifen.field-runs-on", 3)),
        "{listing:?}"
    );
    // …and the quoted name on line 2 is not listed at all: it is one field.
    assert!(!listing.contains("2: "), "{listing:?}");
    assert!(
        !listing.contains("people.csv"),
        "檔名不該在行上：{listing:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **`t w` is one ring of three stops** — 軟折行 → 摺起 → 全文 — and the grid
/// opens on the first of them: one key cycles soft wrap, folded and full
/// length, in that order.
///
/// One key, not two switches over one axis each opening the table out of
/// whatever the other had done: the question they would answer is a cycle.
#[test]
fn the_width_key_is_one_ring_of_three_stops() {
    let mut ed = typed("| 名 | 數 |\n| --- | --- |\n| 甲 | 12 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    assert!(ed.grid_has_the_pane(), "{}", ed.status());

    assert_eq!(
        ed.cell_width_now(),
        CellWidth::Wrap,
        "全窗表格 opens 軟折行"
    );
    press(&mut ed, " tw");
    assert_eq!(ed.cell_width_now(), CellWidth::Fold, "then 摺起");
    assert_eq!(
        ed.status(),
        say!(
            "table.folds-on",
            crate::mdtable::MAX_COLUMN.to_string(),
            crate::mdtable::FOLD_MARK
        )
    );
    press(&mut ed, " tw");
    assert_eq!(ed.cell_width_now(), CellWidth::Whole, "then 全文");
    press(&mut ed, " tw");
    assert_eq!(ed.cell_width_now(), CellWidth::Wrap, "and round again");
    assert_eq!(ed.status(), say!("table.wrap-on"));

    // **`t a` went with the ring.** A letter nothing answers falls to the
    // group's own 「`ta` is not a key combination here」, not to 折行.
    press(&mut ed, " ta");
    assert_eq!(
        ed.cell_width_now(),
        CellWidth::Wrap,
        "t a is not a width key any more"
    );
}

/// **源碼 and 基本 draw every cell whole, and `t w` is not theirs.**
///
/// In the document (`t b`), `t w` does not change the layout: a cell always
/// shows its full length, because `t b` promises that no letter or symbol of
/// the source is hidden. The switch is the pane's alone, it does not travel
/// back to the page, and the list does not offer the key where the editor
/// would refuse it.
#[test]
fn the_page_draws_every_cell_whole_and_the_width_key_is_not_on_its_list() {
    use crate::editor::Bounds;

    let mut ed = typed("| 名 | 數 |\n| --- | --- |\n| 甲 | 12 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());

    // Set from inside the pane and carried out of it: the page still draws
    // every cell whole.
    ed.set_cell_width(CellWidth::Fold);
    assert_eq!(ed.cell_width_now(), CellWidth::Whole);
    assert!(!ed.cell_folds(), "基本 不藏");

    press(&mut ed, " tw");
    assert_eq!(
        ed.cell_width_now(),
        CellWidth::Whole,
        "t w draws nothing here"
    );

    let listed = |pane: bool| {
        Editor::table_keys(Some(Bounds::Md), pane)
            .iter()
            .any(|(k, _)| k == "w")
    };
    assert!(!listed(false), "and the page's list does not offer it");
    assert!(listed(true), "the pane's does");
}

/// 「我们应该允许表格模式在 insert 状态下通过上下左右键跨表格移动（包括行末跨到下一
/// 行的头）」(#376). Walking out of a cell is not joining two of them: an arrow
/// key moves and writes nothing, so the rule that keeps `Enter` and
/// `Backspace` inside one cell was never about it.
#[test]
fn insert_arrows_walk_the_grid_they_are_typing_in() {
    let (dir, csv) = a_table("arrows");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    assert_eq!(ed.cell_position(), Some((1, 0)));
    let before = ed.current_buffer().text();

    ed.on_key(Key::Char('i'));
    // At the cell's end, Right steps into the next one.
    ed.on_key(Key::End);
    ed.on_key(Key::Right);
    assert_eq!(ed.cell_position(), Some((1, 1)), "{}", ed.status());
    // …and Left at the start comes back — to the far end of what it walked
    // into, because that is the side it came in from.
    ed.on_key(Key::Left);
    assert_eq!(ed.cell_position(), Some((1, 0)));
    let (start, end) = ed.insert_bounds().unwrap();
    assert!(end > start, "that cell has something in it");
    assert_eq!(ed.cursor(), end, "entered from the right");

    // Off the end of the row and into the first cell of the next.
    for _ in 0..3 {
        ed.on_key(Key::End);
        ed.on_key(Key::Right);
    }
    assert_eq!(
        ed.cell_position(),
        Some((2, 0)),
        "the row ran on into the next"
    );

    // Up and down keep the column, which is the step `j` and `k` take.
    ed.on_key(Key::Up);
    assert_eq!(ed.cell_position(), Some((1, 0)));
    ed.on_key(Key::Down);
    assert_eq!(ed.cell_position(), Some((2, 0)));

    assert_eq!(ed.mode(), Mode::Insert, "still typing");
    assert_eq!(ed.current_buffer().text(), before, "walking wrote nothing");

    std::fs::remove_dir_all(&dir).ok();
}

/// `Tab` at the last cell of a Markdown table opens another row — org-mode's
/// rule, and the right one, because the table is being filled in. An arrow key
/// is not filling anything in, so it stops there (#376).
#[test]
fn an_arrow_key_off_the_end_of_a_table_does_not_open_a_row() {
    let mut ed = typed("| 字 | 註 |\n| -- | -- |\n| 永 | 水 |\n");
    ed.execute(":3").unwrap();
    ed.enter_table();
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    press(&mut ed, "l");
    assert_eq!(ed.cell_position(), Some((2, 1)), "the last cell");
    let before = ed.current_buffer().text();

    ed.on_key(Key::Char('i'));
    ed.on_key(Key::End);
    ed.on_key(Key::Right);
    assert_eq!(ed.current_buffer().text(), before, "no row was opened");
    assert_eq!(ed.cell_position(), Some((2, 1)), "and nowhere to go");

    // Tab in the same place still does what Tab does.
    ed.on_key(Key::Tab);
    assert_ne!(
        ed.current_buffer().text(),
        before,
        "Tab opened one: {}",
        ed.status()
    );
}

/// **佔滿整扇窗的那種表格裏不開多選區**（§5.13.8 三）。
///
/// 硬衝突只有一條：橫向滾動要「把光標那一格整個留在屏幕上」，兩個光標在不同列時無解。
/// Warning: **稿子裏的 `|` 表格不擋**——那一條是建模上的不順，不是畫面上的壞，而批量改一整欄
/// 正是表格最常做的事。
#[test]
fn a_full_pane_table_holds_one_cursor() {
    let dir = tmp().join(format!("yumete-tblsel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Warning: **要一個整檔就是一張表的檔**（`Bounds::WholeFile`）：Markdown 的 `|` 表格永遠
    // 不滿版，`pane` 那一格只給 CSV、碼表這一類。
    let file = dir.join("表.csv");
    std::fs::write(
        &file,
        "名,說明,數\n甲,第一條,12\n乙,第二條,345\n丙,第三條,6\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    assert!(ed.enter_table(), "進得去");
    assert!(
        ed.table().is_some_and(|v| v.takes_the_pane()),
        "而且是滿版那一種"
    );

    press(&mut ed, "C");
    assert_eq!(ed.sel.len(), 1, "還是一個光標");
    assert!(ed.status().contains("表格"), "要說一句：{:?}", ed.status());

    ed.on_key(Key::Alt('s'));
    assert_eq!(ed.sel.len(), 1, "按行切也不行");
    ed.on_key(Key::Char('s'));
    assert_eq!(ed.mode(), Mode::Normal, "提示行也不開：{}", ed.status());

    // Warning: **稿子裏的 `|` 表格照開。**
    let mut ed = typed("| 名 | 說明 |\n| --- | --- |\n| 甲 | 一 |\n| 乙 | 二 |\n");
    press(&mut ed, "gg");
    press(&mut ed, "C");
    assert_eq!(ed.sel.len(), 2, "稿子裏的表格照開：{:?}", ed.status());

    let _ = std::fs::remove_dir_all(&dir);
}

/// **格子裏 `PageUp`/`PageDown` 照舊翻格**。
///
/// Warning: **別把它們收去做「換一種信息」**：`table_motion` 只在粒度是「格」的時候
/// 纔接它們，而 `-t` 出廠的粒度是「字」——那樣它既不翻格，又因為讓了路而不翻別的
/// （#426）。
#[test]
fn the_grid_keeps_the_paging_keys() {
    let dir = tmp().join("yumete-grid-paging");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("g.csv");
    let mut rows = vec!["甲,乙,丙".to_string()];
    rows.extend((1..40).map(|i| format!("{i},{},{}", i * 2, i * 3)));
    std::fs::write(&file, rows.join("\n") + "\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.set_page(20, 80);
    ed.execute(":table").unwrap();
    press(&mut ed, "gg");
    assert!(ed.table_here(), "讀成格子了");

    let was = ed.cursor_line();
    ed.on_key(Key::PageDown);
    assert!(
        ed.cursor_line() > was,
        "翻得動：{} → {}",
        was,
        ed.cursor_line()
    );
    let down = ed.cursor_line();
    ed.on_key(Key::PageUp);
    assert!(ed.cursor_line() < down, "往回也翻得動");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 格子裏那兩個鍵跟着同一個開關走——格子和正文是一條規矩，不許分家。
#[test]
fn yank_on_delete_reaches_the_grid_too() {
    let table = "| 姓名 | 年紀 |\n| --- | --- |\n| 甲 | 三十 |\n";
    let cell_cleared_with = |key: Key, on: bool| -> Editor {
        let mut ed = typed(table);
        ed.set_flavor_level(match on {
            true => yumete_cjk::FlavorLevel::Basic,
            false => yumete_cjk::FlavorLevel::Full,
        });
        ed.goto_line(3);
        // 格子的事歸表格界面：`t b` 是文檔，那裏 `y`／`d` 是頁面的鍵，不是「這一
        // 格」。
        press(&mut ed, " tt");
        press(&mut ed, "l");
        press(&mut ed, "y"); // 三十 進寄存器
        press(&mut ed, "h");
        ed.on_key(key);
        ed
    };
    // 開着：`d` 剪，寄存器換成那一格。
    let ed = cell_cleared_with(Key::Char('d'), true);
    assert_eq!(ed.paste_menu()[0].1, "甲");
    // 關掉：`d` 只清空，而 `A-d` 成了剪的那一個。
    let ed = cell_cleared_with(Key::Char('d'), false);
    assert_eq!(ed.paste_menu()[0].1, "三十", "`d` 不動寄存器了");
    let ed = cell_cleared_with(Key::Alt('d'), false);
    assert_eq!(ed.paste_menu()[0].1, "甲", "換成 `A-d` 剪");
}

/// **`t` is `␣t` at the top layer of a grid, and till inside a cell.**
///
/// The opening message of a delimited file says 「按 t o 回到源碼模式」, so
/// `t o` at the top layer goes to the source view rather than searching the
/// cell for an 「o」.
#[test]
fn t_is_the_table_group_at_the_top_layer_and_till_inside_a_cell() {
    let dir = tmp().join(format!("yumete-t-alias-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("t.csv");
    std::fs::write(&csv, "名,值,尾\n一,平常,A\n").unwrap();
    let open = || {
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        assert!(ed.cell_is_the_unit(), "the grid opens at the top layer");
        ed
    };

    // The same two keys, with and without the space, do the same thing.
    for keys in ["tH", " tH"] {
        let mut ed = open();
        press(&mut ed, keys);
        assert_eq!(ed.status(), say!("table.header-is-data", 3), "{keys:?}");
    }
    for keys in ["to", " to"] {
        let mut ed = open();
        press(&mut ed, keys);
        assert_eq!(ed.status(), say!("table.off"), "{keys:?}");
        assert!(!ed.grid_has_the_pane(), "{keys:?} handed the window back");
    }

    // Inside a cell `t` stops before a character, the way it does in text.
    let mut ed = open();
    press(&mut ed, "j");
    press(&mut ed, "l");
    ed.on_key(Key::Enter);
    assert!(!ed.cell_is_the_unit(), "Enter went into the cell");
    press(&mut ed, "t常");
    let rope = ed.current_buffer().rope();
    assert_eq!(
        rope.char(ed.caret()),
        '平',
        "till 常 stops on 平: {}",
        ed.status()
    );
    assert!(
        !ed.cell_is_the_unit(),
        "and the caret is still inside the cell"
    );
}

/// **The record panel shows the value, not the bytes**: no quotes, and the
/// line break the writer typed.
#[test]
fn the_record_panel_shows_a_two_line_value_as_the_grid_does() {
    let dir = tmp().join(format!("yumete-panel-value-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("p.csv");
    std::fs::write(&csv, "名,值\n二,\"兩行\n的值\"\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    let detail = ed.detail().expect("a row answers");
    let value = detail
        .rows
        .iter()
        .find(|(name, _)| name.ends_with("值"))
        .and_then(|(_, v)| v.clone());
    assert_eq!(value.as_deref(), Some("兩行\n的值"));
}

/// **A double click goes into the cell, with the caret where it was
/// clicked** (design §04).
#[test]
fn a_second_click_goes_into_the_cell_on_the_character_clicked() {
    let dir = tmp().join(format!("yumete-double-click-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "名,值\n一,平常之日\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    let rope = ed.current_buffer().rope().clone();
    let at = rope.line_to_char(1) + "一,平常".chars().count(); // on 之

    ed.point_at(at);
    assert!(ed.cell_is_the_unit(), "one click selects the cell");
    ed.point_into(at);
    assert!(!ed.cell_is_the_unit(), "the second goes into it");
    assert_eq!(
        ed.current_buffer().rope().char(ed.caret()),
        '之',
        "on the character clicked"
    );

    // Inside already, a second click is one more click.
    let back = rope.line_to_char(1) + "一,".chars().count(); // on 平
    ed.point_into(back);
    assert!(!ed.cell_is_the_unit(), "still inside");
    assert_eq!(ed.current_buffer().rope().char(ed.caret()), '平');
}

/// **`␣y` at the cell layer copies what `y` takes**, not the one character the
/// caret sits on.
#[test]
fn space_y_at_the_cell_layer_copies_the_cell() {
    let dir = tmp().join(format!("yumete-space-y-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("y.csv");
    std::fs::write(&csv, "名,值\n一,平常之日\n二,\"兩行\n的值\"\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "l y");
    assert_eq!(ed.take_clipboard_request().as_deref(), Some("平常之日"));
    assert_eq!(ed.status(), say!("edit.copied-to-clipboard", 4));
    // A two-line value goes out as the value: its line break, no quotes.
    press(&mut ed, "j y");
    assert_eq!(ed.take_clipboard_request().as_deref(), Some("兩行\n的值"));
    // Inside the cell it is the character selection again.
    press(&mut ed, "k");
    ed.on_key(Key::Enter);
    press(&mut ed, "vl y");
    assert_eq!(ed.take_clipboard_request().as_deref(), Some("平常"));
}

/// **A torn Markdown table refuses an edit and says so**: the refusal is not
/// overwritten by 「added a column」, and `Space t d` does not put the row in
/// the register when nothing was deleted.
#[test]
fn a_refused_table_edit_does_not_claim_it_worked() {
    let text = "| a | b |\n|---|---|\n| 1 | 2 | 3 |\n| 4 | 5 |\n";
    let mut ed = typed(text);
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    let said = say!("table.column-added");
    press(&mut ed, " tc");
    assert_eq!(ed.current_buffer().text(), text);
    assert_ne!(ed.status(), said, "the refusal is what is said");
    press(&mut ed, " td");
    assert_eq!(ed.current_buffer().text(), text);
    assert!(
        ed.register.is_empty(),
        "nothing was taken, so nothing is held"
    );
}

#[test]
fn space_t_t_takes_the_mark_the_cursor_is_on() {
    // `^` is no guess of the sniffer's; standing on one says it is meant.
    let mut ed = typed("序。\n\napple^red^3\npear^green^5\n\n完。\n");
    ed.execute(":3").unwrap();
    assert!(!ed.enter_table(), "nothing points at the caret yet");
    ed.execute(":3").unwrap();
    press(&mut ed, "f^");
    assert_eq!(ed.char_at_cursor(), Some('^'));
    assert!(ed.enter_table(), "{}", ed.status());
    assert_eq!(
        grid_of(&ed),
        Some((Bounds::Block, Separator::Delimiter('^')))
    );
    assert_eq!(ed.cell_text(3, 1), "green");
    // A letter is a cell's content, not a delimiter.
    ed.leave_table();
    ed.execute(":3").unwrap();
    press(&mut ed, "fr");
    assert!(!ed.enter_table(), "{}", ed.status());
}
