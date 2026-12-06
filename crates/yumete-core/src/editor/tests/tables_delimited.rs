//! Delimited text read as a table: schemas, blocks in a document, CSV
//! windows, converting, sorting and pasting spreadsheets.

use super::*;

/// **A value with the file's own delimiter in it goes in quoted** —
/// 「Smith, John」 is one field, not one turned away at the door.
#[test]
fn a_value_holding_the_delimiter_is_quoted_on_the_way_in() {
    let dir = tmp().join(format!("yumete-cellquote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("quote.csv");
    std::fs::write(&csv, "who,n\nAmy,1\nBob,2\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    // Typed in, because a register filled from *outside* the grid is read the
    // way a spreadsheet reads it — one line of CSV, cut into cells.
    press(&mut ed, "gg");
    press(&mut ed, "c");
    for c in "Smith, John".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "who,n\n\"Smith, John\",1\nBob,2\n",
        "{}",
        ed.status()
    );
    assert_eq!(ed.row_cells(1).len(), 2, "still two fields");
    // …and what comes back out is the value, not the field.
    press(&mut ed, "y");
    press(&mut ed, "j");
    press(&mut ed, "R");
    assert_eq!(
        ed.current_buffer().text(),
        "who,n\n\"Smith, John\",1\n\"Smith, John\",2\n",
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A schema beside the data is told where the records start.**
///
/// `table_on_open` is the door the manual calls the ordinary one — 「放一份
/// schema 在資料旁邊，它就自動是表格」 — and it builds its view here rather
/// than through `enter_table`, so it must scan for record boundaries too, or
/// a field with a line break in it draws as two ragged rows with the quotes on
/// the page, in the very file the schema was written for.
#[test]
fn a_schema_beside_the_data_joins_a_record_that_runs_on() {
    let dir = tmp().join(format!("yumete-schemarecord-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "rows.csv", "schema": {"fields": [{"name": "name"}, {"name": "note"}, {"name": "n"}]}}]}"#,
    )
    .unwrap();
    let csv = dir.join("rows.csv");
    std::fs::write(&csv, "name,note,n\nalpha,\"first line\nsecond\",1\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();

    assert_eq!(
        ed.row_cells(1).len(),
        3,
        "one record, three fields: {}",
        ed.status()
    );
    assert_eq!(ed.cell_text(1, 1), "\"first line\nsecond\"");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_capital_s_sorts_a_delimited_file_downwards() {
    // `t S` sorts *down* on a delimited file: the branch must look at which
    // of the two was pressed, or the editor does the opposite of the key and
    // says nothing.
    //
    // There is no bare spelling (§5.7): `t0s` is what asks for 「the column
    // I am standing in」 — the same question, said out loud.
    let dir = tmp().join(format!("yumete-sortS-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sorted = |name: &str, keys: &str| {
        let csv = dir.join(name);
        std::fs::write(&csv, "字,序\n甲,1\n丙,3\n乙,2\n").unwrap();
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    // By code point, which is what the sort promises for anything that is
    // not a number: 丙 U+4E19, 乙 U+4E59, 甲 U+7532.
    assert_eq!(sorted("up.csv", " t0s"), "字,序\n丙,3\n乙,2\n甲,1\n");
    assert_eq!(sorted("down.csv", " t0S"), "字,序\n甲,1\n乙,2\n丙,3\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **抄一欄再貼回原處，那一欄一個字都不該變**。
///
/// `column_values` 交出來的是**檔裏的拼法**（`木\|水`，連反斜杠），所以
/// `put_column` 收到之後不能再轉義一遍，否則那一格成了 `木\\\|水`——本來是「木|
/// 水」，貼完成了「木\|水」。抄出去那一份的用處是「貼進表格軟件」，那邊要的也是字
/// 不是拼法。
#[test]
fn yanking_a_column_and_putting_it_back_changes_nothing() {
    let mut ed = typed("| a | b |\n| --- | --- |\n| 木\\|水 | x |\n| 火 | y |\n");
    press(&mut ed, " ty tp");
    let after = ed.current_buffer().rope().to_string();
    // 格子裏的字一個不變（寬度被重排是 `md_write` 本來的事）。
    assert!(after.contains("木\\|水"), "{after}");
    assert!(!after.contains("木\\\\"), "多了一層反斜杠：{after}");
    assert!(after.contains("| 火"), "{after}");
}

/// **CSV 排序按欄位的字排，不按引號**。
///
/// 取格子的那一支交的是原樣的那一段，引號在內——拿它排，`"Smith, John"` 就按
/// `"`（0x22）排，落在 `Amy` 前面。排序排的是人看得見的那幾個字。
#[test]
fn a_quoted_field_sorts_by_its_text_not_its_quote() {
    let dir = tmp().join(format!("yumete-csvsort-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("q.csv");
    std::fs::write(&path, "name,n\nBob,1\n\"Smith, John\",2\nAmy,3\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    press(&mut ed, " t1s");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "name,n\nAmy,3\nBob,1\n\"Smith, John\",2\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_block_of_delimited_text_becomes_a_table_and_goes_back() {
    let mut ed = typed("那年冬天。\n\n字,讀音\n永,ㄩㄥˇ\n和,ㄏㄜˊ\n\n雪下得早。\n");
    ed.execute(":3").unwrap();
    ed.execute(":convert-table pipe").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "那年冬天。\n\n| 字 | 讀音  |\n| -- | ----- |\n| 永 | ㄩㄥˇ |\n| 和 | ㄏㄜˊ |\n\n雪下得早。\n"
    );
    // The prose either side of the blank lines is untouched — a blank line
    // is where the block stops.
    assert!(ed.status.contains("2"), "rows and columns: {}", ed.status);
    // And it is a grid now, not five lines that happen to start with a pipe.
    assert!(ed.table.is_some(), "walked by cell straight away");

    // Back the other way, from anywhere inside it.
    ed.execute(":5").unwrap();
    ed.execute(":convert-table csv").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "那年冬天。\n\n字,讀音\n永,ㄩㄥˇ\n和,ㄏㄜˊ\n\n雪下得早。\n"
    );

    // One undo apiece: a conversion is one edit, not one per row.
    ed.on_key(Key::Char('u'));
    assert!(
        ed.current_buffer().text().contains("| 永 |"),
        "{}",
        ed.current_buffer().text()
    );
}

#[test]
fn a_selection_says_which_lines_the_table_is_made_of() {
    // No blank line anywhere: without a selection the walk would take the
    // heading and the sentence with it.
    let mut ed = typed("# 人物\n甲,乙\n丙,丁\n那年冬天。\n");
    ed.execute(":2").unwrap();
    press(&mut ed, "xx"); // the two data rows, and only those
    ed.execute(":convert-table pipe").unwrap();
    let text = ed.current_buffer().text();
    assert!(text.starts_with("# 人物\n| 甲 | 乙 |\n"), "{text:?}");
    assert!(text.ends_with("| 丙 | 丁 |\n那年冬天。\n"), "{text:?}");
}

/// **格子裏有分隔符就加引號**。
///
/// 按欄位決定加不加引號是 RFC 4180 的規矩，`:export` 那一邊也這麼做。同一個倉裏
/// 只有一種答案：`:export tsv` 脫引號，`:convert-table csv tsv` 也不把引號當成值
/// 的一部分搬過去，所以 csv→pipe→csv 是**來回**的。
#[test]
fn a_conversion_quotes_the_cell_that_holds_the_delimiter() {
    let mut ed =
        typed("| 字 | 註 | 部 |\n| -- | -- | -- |\n| 永 | 水 | 丶 |\n| 之 | 長, 久 | 丿 |\n");
    ed.execute(":3").unwrap();
    ed.execute(":convert-table csv").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "字,註,部\n永,水,丶\n之,\"長, 久\",丿\n",
        "{}",
        ed.status
    );
    // 轉回去還是原來那張表——這纔是「同一張表，換一種寫法」。
    ed.execute(":convert-table csv pipe").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "| 字 | 註     | 部 |\n| -- | ------ | -- |\n| 永 | 水     | 丶 |\n| 之 | 長, 久 | 丿 |\n",
        "{}",
        ed.status
    );
}

/// 分隔符不在資料裏的時候，一個引號都不加。
#[test]
fn a_delimiter_the_data_does_not_hold_needs_no_quotes() {
    let mut ed =
        typed("| 字 | 註 | 部 |\n| -- | -- | -- |\n| 永 | 水 | 丶 |\n| 之 | 長, 久 | 丿 |\n");
    ed.execute(":3").unwrap();
    ed.execute(":convert-table tsv").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "字\t註\t部\n永\t水\t丶\n之\t長, 久\t丿\n"
    );
}

#[test]
fn a_paragraph_is_not_quietly_cut_into_columns() {
    let mut ed = typed("那年冬天，雪下得早。\n他站在門口，看了很久，没有進去。\n");
    let before = ed.current_buffer().text();
    ed.execute(":convert-table pipe").unwrap();
    // Nothing regular separates these lines, so nothing is guessed at.
    assert_eq!(ed.current_buffer().text(), before);
    assert!(
        ed.status.contains("tab") || ed.status.contains("分隔"),
        "{}",
        ed.status
    );

    // …but a writer who says what the delimiter is gets what they asked
    // for, even a 、 — they have looked at their data.
    let mut ed = typed("甲、乙\n丙、丁\n");
    ed.execute(":convert-table 、 pipe").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "| 甲 | 乙 |\n| -- | -- |\n| 丙 | 丁 |\n"
    );

    // And `:convert-table pipe` on a table already made is a no-op, not a table
    // twice as wide.
    let before = ed.current_buffer().text();
    ed.execute(":convert-table pipe").unwrap();
    assert_eq!(ed.current_buffer().text(), before);
}

#[test]
fn a_table_exports_as_a_file_without_being_converted_in_place() {
    let dir = tmp().join(format!("yumete-csv-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("人物.md");
    std::fs::write(
        &path,
        "# 人物\n\n| 名 | 字 |\n| -- | -- |\n| 淵明 | 元亮 |\n",
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.execute(":5").unwrap();
    let before = ed.current_buffer().text();
    ed.execute(":export csv").unwrap();

    // Named after the file, and the manuscript untouched — this is a copy
    // handed out, not a conversion.
    let out = std::fs::read_to_string(dir.join("人物.csv")).unwrap();
    assert_eq!(out, "名,字\n淵明,元亮\n");
    assert_eq!(ed.current_buffer().text(), before);

    // `tsv` is the same table, split another way.
    ed.execute(":export tsv").unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("人物.tsv")).unwrap(),
        "名\t字\n淵明\t元亮\n"
    );

    // An existing file is not replaced unless the bang says so — the rule
    // `:w` keeps and the document exports keep. Both messages print the
    // path, so the path is not what tells them apart: what does is the
    // word, and whether the file on disk actually changed.
    std::fs::write(dir.join("人物.csv"), "別動我\n").unwrap();
    ed.execute(":export csv").unwrap();
    assert!(
        ed.status.contains(&say!(
            "export.target-exists",
            dir.join("人物.csv").display()
        )),
        "{}",
        ed.status
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("人物.csv")).unwrap(),
        "別動我\n",
        "refused means the file is untouched"
    );
    ed.execute(":export! csv").unwrap();
    assert!(
        ed.status
            .contains(&say!("export.wrote", dir.join("人物.csv").display())),
        "{}",
        ed.status
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("人物.csv")).unwrap(),
        "名,字\n淵明,元亮\n"
    );

    // And never onto something open in the editor — this would otherwise
    // write the table over the manuscript it came from. (A named path is
    // resolved against the working directory, the way `:w` resolves one,
    // so the test names it in full: `人物.md` alone would mean a file in
    // whatever directory the editor was started in.)
    ed.execute(&format!(":export csv {}", path.display()))
        .unwrap();
    assert!(
        ed.status.contains(&say!("export.same-as-the-manuscript")),
        "{}",
        ed.status
    );
    assert_eq!(ed.current_buffer().text(), before, "the manuscript stands");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        before,
        "…on disk as well as in memory"
    );

    // …and not onto a *different* file that is open either.
    let other = dir.join("地名.md");
    std::fs::write(&other, "# 地名\n").unwrap();
    ed.execute(&format!(":open {}", other.display())).unwrap();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.execute(":5").unwrap();
    ed.execute(&format!(":export! csv {}", other.display()))
        .unwrap();
    assert!(
        ed.status
            .contains(&say!("export.target-is-open", "地名.md")),
        "{}",
        ed.status
    );
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "# 地名\n");

    // Away from any table there is nothing to export.
    ed.execute(":1").unwrap();
    ed.execute(":export csv").unwrap();
    assert!(
        ed.status.contains('|'),
        "says what is missing: {}",
        ed.status
    );

    // A file that is already a grid exports as itself: reading a `.csv` and
    // writing a `.tsv` is the same conversion by another name.
    let csv = dir.join("表.csv");
    std::fs::write(&csv, "字,讀音\n永,ㄩㄥˇ\n").unwrap();
    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", csv.display())).unwrap();
    assert!(ed.execute(":table").is_ok());
    ed.execute(":export tsv").unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("表.tsv")).unwrap(),
        "字\t讀音\n永\tㄩㄥˇ\n"
    );

    // …and a cell that already holds the delimiter being written is
    // **quoted**, not refused (#311): the reader reads the quotes back, so
    // the conversion is one a `.csv` reader gets right.
    let tsv = dir.join("表二.tsv");
    std::fs::write(&tsv, "字\t讀音\n永\tㄩㄥˇ\n之\t一, 二\n").unwrap();
    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", tsv.display())).unwrap();
    assert!(ed.execute(":table").is_ok());
    ed.execute(":export csv").unwrap();
    let out = std::fs::read_to_string(dir.join("表二.csv")).expect("written");
    assert_eq!(out.lines().last(), Some("之,\"一, 二\""), "{out:?}");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_a_schema_names_is_read_as_a_grid() {
    let (dir, csv) = a_table("open");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();

    // No command needed: a schema next to the file is the file saying so.
    let view = ed.table().expect("read as a grid");
    assert_eq!(view.schema.columns.len(), 3);
    assert_eq!(view.schema.columns[0].heading(), "字");

    // Cells are ranges into the line, not a copy of it.
    ed.goto_line(2);
    assert_eq!(ed.cell_position(), Some((1, 0)));
    assert_eq!(ed.cell_text(1, 1), "⿰木目");
    assert_eq!(
        ed.cell_span(1, 1),
        Some((19, 22)),
        "the header is 17 characters"
    );

    // A file the schema does not name is ordinary text again.
    let other = dir.join("notes.md");
    std::fs::write(&other, "那年冬天\n").unwrap();
    ed.open_file(&other).unwrap();
    assert!(ed.table().is_none(), "a chapter is not a table");
    // …and coming back to the table reads it as one again.
    ed.execute("buffer-previous").unwrap();
    assert!(ed.table().is_some());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_grid_without_a_schema_is_split_on_what_its_lines_agree_about() {
    // The header-row fallback asks the sniffer, not 「is there a comma」: a
    // tab-separated file — which `:export tsv` in this very editor writes —
    // must not come back 「不是表格」, nor a page of prose whose lines happen
    // to hold one comma each come back a grid. Both are the sniffer's
    // question, so both are asked of the sniffer.
    let dir = tmp().join(format!("yumete-grid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let tsv = dir.join("讀音.tsv");
    std::fs::write(&tsv, "字\t讀音\t部\n永\tㄩㄥˇ\t水\n之\t\u{34E4}\t丿\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&tsv).unwrap();
    assert!(ed.execute(":table").is_ok());
    assert_eq!(ed.cell_text(1, 1), "ㄩㄥˇ", "tabs, not commas");
    assert_eq!(ed.cell_text(2, 2), "丿");

    // …and semicolons, which the sniffer knows as well.
    let scsv = dir.join("讀音.txt");
    std::fs::write(&scsv, "字;讀音\n永;ㄩㄥˇ\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&scsv).unwrap();
    assert!(ed.execute(":table").is_ok());
    assert_eq!(ed.cell_text(1, 1), "ㄩㄥˇ");

    // A page of prose is still not a grid: its lines do not agree.
    let prose = dir.join("散文.txt");
    std::fs::write(
        &prose,
        "那年冬天，雪下得早。\n他站在門口，看了很久，没有進去。\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&prose).unwrap();
    ed.execute(":table").unwrap();
    assert!(ed.cell_position().is_none(), "{}", ed.status);

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_column_goes_back_on_the_rows_it_was_taken_from() {
    let dir = tmp().join(format!("yumete-col-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("讀音.csv");
    // A blank line inside the file. It is a row of one empty cell, so the
    // column carries a blank of its own over it — which is what keeps the
    // cells below it from all moving up one when the column goes back.
    std::fs::write(&csv, "字,讀音,部\n永,ㄩㄥˇ,水\n\n之,ㄓ,丿\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.execute(":table").is_ok());
    press(&mut ed, " ty");
    press(&mut ed, "ll");
    press(&mut ed, " tv");
    assert_eq!(
        ed.current_buffer().text(),
        "字,讀音,字\n永,ㄩㄥˇ,永\n\n之,ㄓ,之\n",
        "{}",
        ed.status
    );

    // A value that holds the delimiter is refused by row and column, the
    // way `:convert-table csv` refuses one — never with the commas quietly
    // filtered out of it, 「長, 久」 going in as 「長 久」. Refused before
    // anything is written, so there is nothing to undo.
    let before = ed.current_buffer().text();
    ed.store("部\n水\n\n長, 久\n".to_string());
    press(&mut ed, " tv");
    assert_eq!(ed.current_buffer().text(), before, "nothing was written");
    let (row, column) = (ed.status.find('4'), ed.status.find('3'));
    assert!(
        matches!((row, column), (Some(r), Some(c)) if r < c),
        "row 4, column 3 — where it would have landed: {}",
        ed.status
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// A delimited grid sorts by one column or several, and keeps its rows.
#[test]
fn a_grid_sorts_by_the_columns_it_is_told() {
    let dir = tmp().join(format!("yumete-sort-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "d.csv", "schema": {"fields": [{"name": "char"}, {"name": "block"}, {"name": "n"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "char,block,n\n丙,B,2\n甲,A,10\n乙,B,9\n丁,A,1\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    let rows = |ed: &Editor| -> Vec<String> {
        ed.current_buffer()
            .text()
            .lines()
            .skip(1)
            .map(str::to_string)
            .collect()
    };

    // By the first column, ascending — the header stays put.
    ed.execute(":table-sort 1 a").unwrap();
    assert!(
        ed.current_buffer().text().starts_with("char,block,n\n"),
        "{}",
        ed.status()
    );
    assert_eq!(
        rows(&ed),
        ["丁,A,1", "丙,B,2", "乙,B,9", "甲,A,10"],
        "{}",
        ed.status()
    );

    // **Numbers as numbers**: 10 after 9, not before it.
    ed.execute(":table-sort 3 a").unwrap();
    assert_eq!(rows(&ed), ["丁,A,1", "丙,B,2", "乙,B,9", "甲,A,10"]);

    // Two columns: block ascending, then n descending inside each block.
    ed.execute(":table-sort 2 a 3 d").unwrap();
    assert_eq!(
        rows(&ed),
        ["甲,A,10", "丁,A,1", "乙,B,9", "丙,B,2"],
        "{}",
        ed.status()
    );

    // The rows are the same rows: nothing gained, nothing lost.
    let mut before: Vec<String> = "丙,B,2 甲,A,10 乙,B,9 丁,A,1"
        .split(' ')
        .map(str::to_string)
        .collect();
    before.sort();
    let mut after = rows(&ed);
    after.sort();
    assert_eq!(before, after);

    // `空格 t 3S` is the same thing from the keyboard.
    for key in " t3S".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(
        rows(&ed),
        ["甲,A,10", "乙,B,9", "丙,B,2", "丁,A,1"],
        "{}",
        ed.status()
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// A sort names every column first and acts last: `空格 t 1a2d8as`.
///
/// 「我認為正確的語法應該是 t1a2d8as 表示 對第一列升序，第二列降序，第八列升
/// 序，最後的 s 發出動作指令。原来的设计用的是 t1s2S8s 这样的命令，这个会在
/// t1s 直接生效（因为他是前綴碼的指令）。」 —— `s` is the action, so it can
/// never also be a column's direction; `a` and `d` are, and neither of them
/// acts.
#[test]
fn a_sort_names_its_columns_before_it_acts() {
    let dir = tmp().join(format!("yumete-sortkeys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "char,block,n\n丙,B,2\n甲,A,10\n乙,B,9\n丁,A,1\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    let rows = |ed: &Editor| -> Vec<String> {
        ed.current_buffer()
            .text()
            .lines()
            .skip(1)
            .map(str::to_string)
            .collect()
    };

    // Nothing has happened yet, and the half-typed command reads back as
    // what was typed — `1a2d`, a column at a time.
    for key in " t2a3d".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(ed.typed_so_far(), "␣t2a3d", "{}", ed.status());
    assert_eq!(
        rows(&ed),
        ["丙,B,2", "甲,A,10", "乙,B,9", "丁,A,1"],
        "not yet"
    );

    // …and now the action. Block ascending, then n descending inside it.
    ed.on_key(Key::Char('s'));
    assert_eq!(ed.typed_so_far(), "", "the command is spent");
    assert_eq!(
        rows(&ed),
        ["甲,A,10", "丁,A,1", "乙,B,9", "丙,B,2"],
        "{}",
        ed.status()
    );

    // One column keeps the old short spelling, direction in the verb.
    for key in " t1S".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(
        rows(&ed),
        ["甲,A,10", "乙,B,9", "丙,B,2", "丁,A,1"],
        "{}",
        ed.status()
    );

    // Both spellings at once: the last column takes its direction from the
    // verb, the ones before it from their own letter.
    for key in " t2a3S".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(
        rows(&ed),
        ["甲,A,10", "丁,A,1", "乙,B,9", "丙,B,2"],
        "{}",
        ed.status()
    );

    // **`d` is only a direction after a plain column number.** `空格 t d` is
    // still 「delete this row」 and a span is still a span.
    ed.goto_line(2);
    for key in " td".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(
        rows(&ed),
        ["丁,A,1", "乙,B,9", "丙,B,2"],
        "a row went: {}",
        ed.status()
    );

    // A sort abandoned half-way leaves no columns behind for the next one.
    for key in " t1a2d".chars() {
        ed.on_key(Key::Char(key));
    }
    ed.on_key(Key::Esc);
    assert_eq!(ed.typed_so_far(), "");
    for key in " t3a".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(ed.typed_so_far(), "␣t3a", "only this one");
    ed.on_key(Key::Char('s'));
    // **Numbers as numbers**, and only column three had a say.
    assert_eq!(rows(&ed), ["丁,A,1", "丙,B,2", "乙,B,9"], "{}", ed.status());

    std::fs::remove_dir_all(&dir).ok();
}

/// **`-` is a range, `,` is a list or a pair** (§5.7).
///
/// One key cannot do both jobs. A row *and* a column is two kinds of thing
/// where columns two through ten are a span of one kind, so once `t20,20g`
/// exists the two readings collide — and `t2-10g` would answer with row 2,
/// column 10: a plausible answer to a question nobody had asked.
#[test]
fn a_dash_spans_and_a_comma_pairs() {
    let mut ed =
        typed("| a | b | c |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n| 7 | 8 | 9 |\n");
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());

    // What has been typed reads back as what was typed, joint and all.
    press(&mut ed, " t2-3");
    assert_eq!(ed.typed_so_far(), "␣t2-3");
    ed.on_key(Key::Esc);
    press(&mut ed, " t1,3");
    assert_eq!(ed.typed_so_far(), "␣t1,3");
    ed.on_key(Key::Esc);
    // A span has exactly two ends; a list goes on as long as commas do.
    press(&mut ed, " t1,3,2");
    assert_eq!(ed.typed_so_far(), "␣t1,3,2");
    ed.on_key(Key::Esc);
    press(&mut ed, " t1-3");
    ed.on_key(Key::Char('-'));
    assert_eq!(ed.typed_so_far(), "", "a second dash is not part of a span");
    ed.on_key(Key::Esc);
    // The joint alone is not a zero: `t2-` reads back as `t2-`.
    press(&mut ed, " t2-");
    assert_eq!(ed.typed_so_far(), "␣t2-");
    ed.on_key(Key::Esc);

    // `t3,2g` — row 3, column 2. Two numbers, two kinds of thing.
    press(&mut ed, " t3,2g");
    assert_eq!(ed.cursor_line(), 2, "{}", ed.status());
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(1),
        "{}",
        ed.status()
    );
    // One number is the row, in the column you are already in.
    press(&mut ed, " t5g");
    assert_eq!(ed.cursor_line(), 4, "{}", ed.status());
    assert_eq!(
        ed.cell_position().map(|(_, c)| c),
        Some(1),
        "{}",
        ed.status()
    );
    // And the dash is not the pair: it says so rather than guessing.
    let where_it_was = ed.cursor_line();
    press(&mut ed, " t2-3g");
    assert_eq!(ed.cursor_line(), where_it_was, "{}", ed.status());
    assert!(ed.status().contains("t20,20g"), "{}", ed.status());
}

/// A row number a table does not have lands **in the table anyway**: `t1g`
/// in a Markdown table goes to the table's first row, not the document's.
///
/// The number is the gutter's, which is what makes it the same key in a
/// `.csv` and in a chapter — but a table key that walks the cursor three
/// screens up into the prose has left the thing it was pressed on.
#[test]
fn a_row_number_outside_the_table_is_clamped_into_it() {
    let mut ed = typed(
        "前文一
前文二
前文三

| a | b |
| --- | --- |
| 1 | 2 |
| 3 | 4 |
",
    );
    ed.goto_line(7);
    assert!(ed.enter_table(), "{}", ed.status());
    // The table's rows are lines 7 and 8; `t1g` is the first of them.
    press(&mut ed, " t1g");
    assert_eq!(
        ed.cursor_line(),
        6,
        "the table's first row: {}",
        ed.status()
    );
    // And a number past the end is its last row, not the file's.
    press(&mut ed, " t99g");
    assert_eq!(ed.cursor_line(), 7, "the table's last row: {}", ed.status());
    // A number the table does have is still that line, gutter and all.
    press(&mut ed, " t8g");
    assert_eq!(ed.cursor_line(), 7, "{}", ed.status());
}

/// **A sort names the column it sorts by** (§5.7).
///
/// The bare letter is gone: on 123 380 rows a sort costs real seconds and
/// `u` refunds the content but not the time. `0` is not a column, so it
/// was free to mean 「the one I am standing in」 — said out loud.
#[test]
fn a_sort_names_the_column_it_sorts_by() {
    let years = |ed: &Editor| -> Vec<String> {
        ed.current_buffer()
            .text()
            .lines()
            .skip(2)
            .filter_map(|l| l.split('|').nth(1))
            .map(|c| c.trim().to_string())
            .collect()
    };
    let mut ed = typed("| 年 | 事 |\n| --- | --- |\n| 1900 | 丙 |\n| 19 | 甲 |\n| 200 | 乙 |\n");
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());

    // A bare `t s` does nothing at all, and says what to type instead.
    let before = ed.current_buffer().text();
    press(&mut ed, " ts");
    assert_eq!(ed.current_buffer().text(), before, "nothing was sorted");
    assert!(ed.status().contains("t0s"), "{}", ed.status());

    // `t1,5,9s` — several columns at once, all ascending. Here the table
    // has two, so it is 事 first and 年 inside it: 丙 U+4E19, 乙 U+4E59,
    // 甲 U+7532.
    press(&mut ed, " t2,1s");
    assert_eq!(years(&ed), ["1900", "200", "19"], "{}", ed.status());
    // **Both columns are named.** A sort by two columns that named only
    // the first would hide the tiebreaker that decided every row where the
    // first ties — the Markdown path included.
    assert!(ed.status().contains('事'), "{}", ed.status());
    assert!(ed.status().contains('年'), "{}", ed.status());
    // One column keeps the long sentence, which is where the comparison
    // rule is written down.
    press(&mut ed, " t1s");
    assert!(ed.status().contains('年'), "{}", ed.status());
    assert!(!ed.status().contains('事'), "{}", ed.status());

    // A column that is not there is said, not ignored — the same rule the
    // sort has always followed, now that `/` follows it too.
    press(&mut ed, " t9/");
    assert!(ed.status().contains('9'), "{}", ed.status());
    assert!(!ed.status().is_empty());
}

/// **一章正文當中的那一塊，排得了序**。
///
/// 在逗號上按 `␣tt` 進表格模式，`␣t1s` 排序，`␣tq` 回到正文——這一路走得通：`s`
/// 在那一層的鍵表裏，不落到兜底那一句，命令那一路也不答「文中的表格區塊只讀不改
/// 寫」。Warning: 排序不許把整份檔案按表格自己的行重建一遍——一塊只是幾行，重建
/// 就等於改寫整章。
#[test]
fn a_delimited_block_in_a_chapter_sorts_without_touching_the_chapter() {
    let mut ed = typed("第三章\n\n那年冬天。\n\n乙,2\n甲,1\n丙,3\n\n後來又下了一場。\n");
    // 走到那一塊上（第五行）。
    for _ in 0..4 {
        ed.on_key(Key::Char('j'));
    }
    press(&mut ed, " tt");
    assert!(ed.table().is_some(), "進了格子：{}", ed.status());
    press(&mut ed, " t1s");
    assert_eq!(
        ed.current_buffer().text(),
        "第三章\n\n那年冬天。\n\n丙,3\n乙,2\n甲,1\n\n後來又下了一場。\n",
        "只動那三行，上下兩段一個字節都不碰：{}",
        ed.status()
    );
}

/// Sorting a table does not put the table away.
///
/// `t1s` must not drop back to the source view. A sort rewrites the *text*,
/// and forgetting the whole document re-asks 「is this a table?」 from
/// scratch — and a `.csv` with no schema beside it has only the answer the
/// reader gave it by hand.
#[test]
fn sorting_keeps_the_table_open() {
    let dir = tmp().join(format!("yumete-sortview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("plain.csv");
    std::fs::write(&csv, "char,n\n丙,2\n甲,10\n乙,9\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    for key in "t1s".chars() {
        ed.on_key(Key::Char(key));
    }
    assert!(ed.table().is_some(), "still a table: {}", ed.status());
    assert!(
        ed.current_buffer().text().starts_with("char,n\n丙,2\n"),
        "and it sorted: {:?}",
        ed.current_buffer().text()
    );

    // The same for a `|` table in a chapter — the mode is the reader's
    // answer there too.
    let mut ed = typed("前文\n| 字 | n |\n| --- | --- |\n| 丙 | 2 |\n| 甲 | 10 |\n");
    press(&mut ed, "gg");
    for _ in 0..3 {
        ed.on_key(Key::Char('j'));
    }
    assert!(ed.enter_table(), "{}", ed.status());
    for key in "t1s".chars() {
        ed.on_key(Key::Char(key));
    }
    assert!(ed.table().is_some(), "still a table: {}", ed.status());
}

/// 命令＋選擇＋動作: the digits inside a sequence are its argument, and
/// nothing leaks out of it.
#[test]
fn a_sequence_argument_belongs_to_its_own_sequence() {
    let mut ed = typed(&(1..=40).map(|n| format!("第{n}行。\n")).collect::<String>());

    // `g30g` — the sequence's own argument.
    press(&mut ed, "gg");
    for key in "g30g".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(ed.cursor_line(), 29, "{}", ed.status());

    // …and it does not leak: the next `j` moves one line, not thirty.
    let before = ed.cursor_line();
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.cursor_line(), before + 1, "the argument was spent");

    // An argument the verb does not use is dropped, not applied to
    // something else.
    for key in "g5h".chars() {
        ed.on_key(Key::Char(key));
    }
    let line = ed.cursor_line();
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.cursor_line(), line + 1, "still one line");

    // Esc in the middle of a sequence leaves nothing behind.
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('2'));
    ed.on_key(Key::Char('-'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.typed_so_far(), "", "the half-typed command is gone");
    let line = ed.cursor_line();
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.cursor_line(), line + 1);

    // The old order still works, because fifty years of fingers know it.
    press(&mut ed, "gg");
    for key in "30G".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(ed.cursor_line(), 29, "{}", ed.status());

    // A count before a plain key is still a count.
    press(&mut ed, "gg");
    for key in "5j".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(ed.cursor_line(), 5);
}

#[test]
fn a_component_leads_to_its_own_row() {
    let dir = tmp().join(format!("yumete-jump-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "d.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids_y"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("d.csv");
    // 木 and 目 have rows of their own; ⿰ is a descriptor and does not.
    std::fs::write(&csv, "char,ids_y\n相,⿰木目\n木,木\n目,目\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    press(&mut ed, "l");

    // The panel lists what the cell points at, and what it cannot.
    let d = ed.detail().unwrap();
    assert_eq!(
        d.links,
        vec![('木', Some(2)), ('目', Some(3))],
        "⿰ is the grammar, not a component: it is not listed at all"
    );

    // 「誰用了它」 is `t/`: 相 and 目 both use 目.
    ed.goto_line(4);
    press(&mut ed, "0");
    press(&mut ed, " t/");
    assert_eq!(ed.cursor_line(), 1, "相 uses 目");
    assert!(ed.status().contains("1/2"), "{}", ed.status());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_schema_with_a_typo_in_it_says_so_instead_of_vanishing() {
    // Dropping the parse error cost every label, both computed fields and
    // the whole jump, and the only clue was 「照首行」 in the status line.
    let dir = tmp().join(format!("yumete-badschema-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let schema = dir.join("datapackage.json");
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "char,ids_y\n一,⿰木目\n").unwrap();

    for (body, expect) in [
        ("{", "datapackage.json"),
        (
            r#"{"resources":[{"path":"d.csv","schema":{"fields":[]}}]}"#,
            "no fields",
        ),
        (
            r#"{"resources":[{"path":"d.csv","schema":{"fields":[{"name":"char"}],"primaryKey":"nope"}}]}"#,
            "not a field",
        ),
        (
            r#"{"resources":[{"path":"d.csv","dialect":{"delimiter":"::"},"schema":{"fields":[{"name":"char"}]}}]}"#,
            "one character",
        ),
        (
            r#"{"resources":[{"path":"d.csv","dialect":{"delimiter":"\n"},"schema":{"fields":[{"name":"char"}]}}]}"#,
            "separates rows",
        ),
    ] {
        std::fs::write(&schema, body).unwrap();
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.table().is_none(), "{expect}: not read as a grid");
        assert!(
            ed.status().starts_with("schema：") && ed.status().contains(expect),
            "opening says what is wrong: {}",
            ed.status()
        );
        // …and asking again says the same thing rather than falling back to
        // the header row as though no schema had been written at all.
        assert!(!ed.enter_table(), "{expect}");
        assert!(ed.status().contains(expect), "{}", ed.status());
    }

    // A schema for *other* files is not a problem; it is simply not this
    // file's, and the header row stands in.
    std::fs::write(
        &schema,
        r#"{"resources":[{"path":"somethingelse.csv","schema":{"fields":[{"name":"char"}]}}]}"#,
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    // Warning: **不抱怨那份 schema**——它寫的是別的文件。狀態欄說的是「表格畫好
    // 了」（`.csv` 打開就進表格），那是另一件事。
    for complaint in ["datapackage", "no fields", "not a field"] {
        assert!(!ed.status().contains(complaint), "{}", ed.status());
    }
    assert!(ed.enter_table());
    assert!(
        ed.status().contains(&say!("table.header-from-first-row")),
        "{}",
        ed.status()
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// A guessed block is not a `|` table, and reading its first line as a
/// Markdown header split a tab-delimited row on pipes: one column, and a
/// panel with nothing in it over a 碼表.
#[test]
fn a_block_table_reads_by_its_own_numbered_columns() {
    let mut ed = typed("一段話。\n\n木\tmu\t一\n林\tlin\t二\n森\tsen\t三\n");
    ed.goto_line(4);
    press(&mut ed, " tt");
    // 下到格內：全窗開在頂層，而這一條問的是格子裏的字。
    ed.on_key(Key::Enter);
    let panel = ed.detail().expect("a row of a block table answers");
    assert_eq!(panel.rows.len(), 3, "{:?}", panel.rows);
    assert_eq!(panel.rows[1].1.as_deref(), Some("lin"), "{:?}", panel.rows);
}

#[test]
fn a_delimited_grid_can_lose_and_move_a_row() {
    // The guard that makes a grid safe must not make this impossible: a
    // whole row is nothing *but* delimiters, so a guard on delimiters alone
    // refuses every ordinary way of deleting one. A table editor that cannot
    // remove a line is not one.
    let (dir, csv) = a_table("rows");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    let rows = ed.current_buffer().line_count();
    ed.goto_line(2);
    press(&mut ed, " td");
    assert_eq!(
        ed.current_buffer().line_count(),
        rows - 1,
        "{}",
        ed.status()
    );
    // The header is not a row anyone may delete.
    ed.goto_line(1);
    press(&mut ed, " td");
    assert_eq!(ed.current_buffer().line_count(), rows - 1);
    assert!(
        ed.status()
            .contains(&say!("table.header-cannot-be-deleted")),
        "{}",
        ed.status()
    );
    // Nor may a row be moved above it.
    ed.goto_line(2);
    press(&mut ed, " tk");
    assert!(ed.status().contains("到頭"), "{}", ed.status());
    // …and one undo takes any of it back.
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().line_count(), rows);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_filter_over_whole_rows_is_a_table_operation() {
    // The manual's own example is `LC_ALL=C sort` over a table, so the grid
    // takes it. What matters is that every row that comes back has a row's
    // shape, not that no delimiter moved.
    let (dir, csv) = a_table("pipe");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    let rows: Vec<String> = ed
        .current_buffer()
        .text()
        .lines()
        .skip(1)
        .map(str::to_string)
        .collect();
    assert!(rows.len() >= 2, "{rows:?}");
    ed.goto_line(2);
    press(&mut ed, "x");
    for _ in 1..rows.len() {
        press(&mut ed, "x");
    }
    // What a sort would send back: the same rows, another order.
    let mut sorted = rows.clone();
    sorted.reverse();
    ed.provide_pipe_output(
        &format!("{}\n", sorted.join("\n")),
        crate::editor::Put::Replace,
    );
    let now: Vec<String> = ed
        .current_buffer()
        .text()
        .lines()
        .skip(1)
        .map(str::to_string)
        .collect();
    assert_eq!(now, sorted, "{}", ed.status());

    // …and a command that sends back the wrong shape changes nothing.
    let before = ed.current_buffer().text();
    ed.goto_line(2);
    press(&mut ed, "x");
    ed.provide_pipe_output("一個欄位\n", crate::editor::Put::Replace);
    assert_eq!(ed.current_buffer().text(), before, "{}", ed.status());
    assert!(
        ed.status()
            .contains(&say!("table.filter-changed-shape", 1, 1, 3)),
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_block_from_a_spreadsheet_goes_in_as_cells() {
    // Every spreadsheet puts tab-separated rows on the clipboard, so a tab
    // is not refused outright — or a writer builds tables in a spreadsheet
    // and never brings them here.
    let mut ed = typed("| 字 | 音 |\n| --- | --- |\n| a | b |\n");
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    ed.goto_line(3);
    ed.set_register_for_test("木\tmu\n目\tmu\n禾\the\n");
    // **`R` writes over, `p` puts in**: a block fills the cells it lands on,
    // so it is the first key and not the second.
    press(&mut ed, "R");
    assert_eq!(
        ed.current_buffer().text(),
        "| 字 | 音 |\n| -- | -- |\n| 木 | mu |\n| 目 | mu |\n| 禾 | he |\n",
        "{}",
        ed.status()
    );
    assert!(ed.status().contains("3×2"), "{}", ed.status());

    // A pipe in a pasted cell goes in as the escape, not as a boundary.
    ed.goto_line(3);
    ed.set_register_for_test("a|b\tc\n");
    press(&mut ed, "R");
    assert_eq!(ed.row_cells(2).len(), 2, "{}", ed.current_buffer().text());
    assert!(ed.current_buffer().text().contains(r"a\|b"));
}

#[test]
fn a_block_too_wide_for_a_schema_is_refused() {
    let (dir, csv) = a_table("block");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    let width = ed.table().unwrap().schema.columns.len();
    ed.goto_line(2);
    let wide: String = (0..width + 1).map(|i| format!("{i}\t")).collect();
    ed.set_register_for_test(&wide);
    let before = ed.current_buffer().text();
    press(&mut ed, "R");
    assert_eq!(ed.current_buffer().text(), before, "{}", ed.status());
    assert!(
        ed.status()
            .contains(&say!("table.paste-does-not-fit", width)),
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn ordinary_text_is_still_pasted_as_text() {
    // One cell is not a block: no tab, no line break.
    let mut ed = typed("| a | b |\n| --- | --- |\n| x | y |\n");
    ed.goto_line(3);
    assert!(ed.enter_table());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    // **`R` writes over, `p` puts in**: a cell's worth of text has nowhere to
    // be inserted, so writing it over this cell is `R`.
    ed.set_register_for_test("春天");
    press(&mut ed, "R");
    assert_eq!(ed.cell_text(2, 0), "春天", "{}", ed.status());
    assert_eq!(ed.status(), say!("table.cell-replaced"));
    // …and `p` says so rather than guessing.
    press(&mut ed, "p");
    assert_eq!(ed.status(), say!("table.p-only-puts-records"));
    // …and a paragraph with commas in it is a paragraph, not a grid.
    ed.set_register_for_test("他說，這樣，那樣");
    press(&mut ed, "R");
    assert!(
        ed.cell_text(2, 0).contains('，'),
        "{}",
        ed.current_buffer().text()
    );
}

#[test]
fn a_whole_column_can_be_taken_and_put_back() {
    // Rows had `Y`; a column could only be moved one step at a time.
    let mut ed = typed("| 字 | 音 |\n| --- | --- |\n| 木 | mu |\n| 目 | mo |\n");
    ed.goto_line(1);
    assert!(ed.enter_table(), "{}", ed.status());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    ed.goto_line(4);
    press(&mut ed, "l");
    press(&mut ed, " ty");
    assert!(ed.status().contains("音"), "{}", ed.status());
    // Put it down the other column: one cell to a line, header included.
    press(&mut ed, "h");
    press(&mut ed, " tv");
    assert_eq!(
        ed.current_buffer().text(),
        "| 音 | 音 |\n| -- | -- |\n| mu | mu |\n| mo | mo |\n",
        "{}",
        ed.status()
    );
}

/// **The ruler numbers the columns at 基本, over the first line only.**
///
/// No level drawn into a page replaces a character you typed, and the ruler
/// does not either: 「tb 的原則是只能多字（標注）不能少字」, and a strip above
/// the table adds a row of annotation without hiding, folding or replacing one
/// character of what the writer typed (#379).
#[test]
fn the_ruler_numbers_the_columns_over_the_first_line_at_basic() {
    let mut ed = with_md_table();
    press(&mut ed, " tb");
    assert!(
        !ed.table_ruler_on_line(1).is_empty(),
        "基本 numbers the columns: {}",
        ed.status()
    );

    // 「畫，貼在表格上緣」: one ruler, over the first line and no other.
    assert_eq!(
        ed.table_ruler_on_line(1).len(),
        2,
        "two columns, two numbers"
    );
    for line in [0, 2, 3, 4, 5] {
        assert!(ed.table_ruler_on_line(line).is_empty(), "line {line}");
    }
}

/// **Nine routes, and not one of them changes a row's shape.**
///
/// Each of these is a way past a naive guard that would shift every column
/// of a row and then write the file out without a word.
///
/// Warning: **the invariant is the number of cells, not the characters.** A
/// cell may hold the delimiter — the editor quotes the field when one goes
/// in — so what is asserted is the thing the guard is built for: the number
/// of cells each row comes apart into. A route that refuses and a route that
/// quotes both pass; a route that shifts a column does not.
#[test]
fn no_route_at_all_changes_a_rows_shape() {
    let (dir, csv) = a_table("guardall");
    let shape = |ed: &Editor| (0..3).map(|n| ed.row_cells(n).len()).collect::<Vec<_>>();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    let clean = ed.current_buffer().text();
    let was = shape(&ed);
    assert_eq!(was.len(), 3, "three rows to watch");
    ed.goto_line(2);
    press(&mut ed, "l");

    // 1. Typed.
    press(&mut ed, "i");
    ed.on_key(Key::Char(','));
    assert_eq!(shape(&ed), was, "typed");
    // 2. A line break goes in too — the record is two lines and one row. A tab
    //    is still turned away: nothing quotes it into a use.
    ed.on_key(Key::Enter);
    assert_eq!(shape(&ed), was, "a line break");
    ed.on_key(Key::Char('\t'));
    assert_eq!(shape(&ed), was, "a tab");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('u'));
    assert_eq!(
        ed.current_buffer().text(),
        clean,
        "and one `u` takes it all back"
    );
    press(&mut ed, "l");
    // 3. Bracketed paste — ⌘V, which the manual says still works.
    press(&mut ed, "i");
    ed.paste_text("⿰木,目");
    assert_eq!(shape(&ed), was, "pasted");
    ed.paste_text("⿰木\n目");
    assert_eq!(shape(&ed), was, "pasted over two lines");
    // 4. An IME commit.
    ed.insert_committed("木,目");
    assert_eq!(shape(&ed), was, "committed by the IME");
    ed.on_key(Key::Esc);

    // 5. The system clipboard (`Space p`).
    ed.provide_clipboard("木,目", crate::editor::Pasting::AsIs { after: true });
    assert_eq!(shape(&ed), was, "from the system clipboard");
    // 6. `r` — two keystrokes in Normal mode, and the easiest of the lot.
    press(&mut ed, "r");
    ed.on_key(Key::Char(','));
    assert_eq!(shape(&ed), was, "overwritten with r");
    // 7. `R`, from a register holding a whole row.
    press(&mut ed, "0");
    press(&mut ed, "xy");
    press(&mut ed, "l");
    press(&mut ed, "R");
    assert_eq!(shape(&ed), was, "replaced from a register");
    // 8. `:s`, which rewrites whole lines at once — still refused outright,
    //    because it is not a cell edit and nothing quotes what it writes.
    assert!(ed.execute("s/⿰/a,b/").is_ok());
    assert_eq!(shape(&ed), was, "substituted");
    assert!(
        ed.status().contains("格"),
        "and it says why: {}",
        ed.status()
    );
    assert!(ed.execute("s/⿰/a\\rb/").is_ok());
    assert_eq!(shape(&ed), was, "substituted with a line break");

    // 9. Deleting the delimiter itself. An empty cell sits exactly on one,
    // so `d` there must not join its two neighbours — and on this table most
    // columns are empty on most rows, which makes it the likeliest accident
    // of all.
    std::fs::write(&csv, "char,ids_y,ids_g\n一,,⿰木目\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    let clean = ed.current_buffer().text();
    ed.goto_line(2);
    press(&mut ed, "l");
    assert_eq!(ed.cell_text(1, 1), "", "an empty cell");
    press(&mut ed, "d");
    assert_eq!(ed.current_buffer().text(), clean, "deleted an empty cell");
    press(&mut ed, "c");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), clean, "changed an empty cell");
    // **A whole row is the one cut that goes through**: it takes every
    // delimiter it owns with it and leaves every surviving row intact, so the
    // table is still a table. Which is what makes 「cut one or more rows and
    // paste somewhere else」 possible at all.
    press(&mut ed, "x");
    press(&mut ed, "d");
    assert_eq!(
        ed.current_buffer().text(),
        "char,ids_y,ids_g\n",
        "the row is gone"
    );
    press(&mut ed, "p");
    assert_eq!(ed.current_buffer().text(), clean, "and goes back whole");
    ed.goto_line(2);

    // And a substitution that only changes what is *inside* cells is the
    // useful kind, so it still runs.
    assert!(ed.execute("s/⿰木目/⿰禾布/").is_ok());
    assert_eq!(ed.current_buffer().text().matches(',').count(), 4);
    assert!(ed.current_buffer().text().contains("⿰禾布"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_grid_is_read_across_so_it_is_never_set_vertically() {
    let (dir, csv) = a_table("layout");
    let mut ed = Editor::new();
    ed.set_layout(Layout::Vertical);

    // Opening it is the ordinary door — the manual's own 「放一份 schema
    // 在資料旁邊，它就自動是表格」 — so it is the door that must hold the
    // rule, not only `:table`.
    ed.open_file(&csv).unwrap();
    assert!(ed.table().is_some());
    assert_eq!(ed.layout(), Layout::Horizontal, "a grid is read across");

    // …and it stays turned: the command is refused, not silently ignored.
    ed.execute("vertical").unwrap();
    assert_eq!(ed.layout(), Layout::Horizontal);
    assert!(ed.status().contains(":table-render off"), "{}", ed.status());

    // Leaving the grid gives the layout back. A toggle that does not
    // return you to where you were is not a toggle.
    ed.execute("table-render off").unwrap();
    assert_eq!(ed.layout(), Layout::Vertical, "back to 縱書");
    assert_eq!(
        ed.status(),
        crate::messages::say("table.off-back-to-vertical", &[])
    );

    // Asking for a level again turns it again, and off again gives it back.
    //
    // **全窗 is what turns the page**: `t b` draws nothing and leaves the
    // page alone. What it says is the window's own sentence, not 「已轉橫排」.
    ed.execute("table-render window").unwrap();
    assert_eq!(ed.layout(), Layout::Horizontal);
    ed.execute("table-render off").unwrap();
    assert_eq!(ed.layout(), Layout::Vertical);

    // A grid opened in a horizontal session leaves the layout alone, both
    // ways round — nothing was taken, so nothing is given back.
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert_eq!(ed.layout(), Layout::Horizontal);
    ed.execute("table-render off").unwrap();
    assert_eq!(ed.layout(), Layout::Horizontal);
    assert!(!ed.status().contains("轉回"), "{}", ed.status());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_with_no_schema_is_read_by_its_own_header() {
    // What `yumete -t` falls back on.
    let dir = tmp().join(format!("yumete-bare-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("anything.csv");
    std::fs::write(&csv, "name,reading,note\n雪,ゆき,\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    // Warning: **一份 `.csv` 打開就是表格**，不用再按 `空格 t t`——`.csv` 没有第二
    // 種讀法，那一按是白按的。
    assert!(ed.table().is_some(), "打開就在表格裏了");

    assert!(ed.enter_table(), "the header row is enough");
    let view = ed.table().unwrap();
    assert_eq!(view.schema.columns.len(), 3);
    assert_eq!(view.schema.columns[1].heading(), "reading");
    assert!(
        ed.status().contains(&say!("table.header-from-first-row")),
        "{}",
        ed.status()
    );

    // A file with nothing to split is not a table, and says so.
    let prose = dir.join("prose.txt");
    std::fs::write(&prose, "那年冬天\n").unwrap();
    ed.open_file(&prose).unwrap();
    assert!(!ed.enter_table());
    assert!(ed.table().is_none());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_table_with_no_schema_gets_one_written_beside_it() {
    // #218: the description is a `datapackage.json` beside the data,
    // written only when asked (`:table-schema write`).
    // This project's own 碼表 has no header and a tab between its two
    // columns, and both facts have to survive into the file.
    // Not `yumete-schema-<pid>`: `table::tests` uses that name in the same
    // process, and the two would remove each other's directory mid-test.
    let dir = tmp().join(format!("yumete-datapackage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let codes = dir.join("codes.txt");
    std::fs::write(&codes, "雪\txue\n月\tyue\n語\tyu\n星\txing\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(&codes).unwrap();
    assert!(ed.enter_table(), "a tab is a delimiter");
    assert!(
        ed.table().unwrap().from.as_os_str().is_empty(),
        "nobody's description yet"
    );

    // 「第一行是資料」 (#217), then the bare command only *says* how it reads.
    press(&mut ed, " tH");
    ed.execute(":table-schema").unwrap();
    let written = dir.join("datapackage.json");
    assert!(!written.exists(), "nothing is written by asking");
    assert!(ed.status().contains("Tab"), "{}", ed.status());

    ed.execute(":table-schema write").unwrap();
    let text = std::fs::read_to_string(&written).expect("written beside the data");
    assert!(text.contains("\"path\": \"codes.txt\""), "{text}");
    assert!(
        text.contains("\"delimiter\": \"\\t\""),
        "the tab is escaped, not typed: {text}"
    );
    assert!(
        text.contains("\"header\": false"),
        "what 空格 t H just said: {text}"
    );
    assert_eq!(
        text.matches("\"name\": \"").count(),
        4,
        "package, resource, two fields: {text}"
    );
    assert_eq!(
        ed.table().unwrap().from,
        written,
        "the description claims the file now"
    );

    // Reading the file again finds it and changes nothing.
    ed.leave_table();
    assert!(ed.enter_table());
    let view = ed.table().unwrap();
    assert_eq!(view.from, written);
    assert!(!view.schema.header, "still 「第一行是資料」");
    assert_eq!(view.schema.delimiter, '\t');
    assert_eq!(view.schema.columns.len(), 2);

    std::fs::remove_dir_all(&dir).ok();
}

/// **A write is addressed by identity, not by spelling.**
///
/// `main.typ`, `./main.typ`, the absolute path and a symlink pointing at it
/// are one manuscript. The export guard must not compare `PathBuf`s, or three
/// of those four spellings walk past it and 90,000 characters of a book
/// become an export of themselves.
/// `.` repeats **the edit you just made**, whatever characters it holds.
///
/// The abort guard looks for `.`, `u`, `q` and `:` as *commands* that must
/// not become a definition, not as characters anywhere in the recorded
/// sequence — an insertion is a sequence of typed characters. Otherwise
/// `i` `3` `.` `1` `4` Esc is refused as a definition, and `.` afterwards
/// silently replays an older edit into the document.
/// **A row's cell count does not change**, and not only at the gate.
///
/// Every writer that reaches the rope passes one: `gJ`, `:replace`, `:s` and
/// `:ruby-format` included. They must not ask `self.table` first, or they are
/// off in exactly the state a `|` table in a manuscript is normally edited in
/// — nobody types `:table-render basic` to fix a typo in their own
/// documentation.
#[test]
fn no_writer_changes_how_many_cells_a_row_has() {
    let table =
        "# 標題\n\n| 鍵 | 拆分 |\n| --- | --- |\n| 木 | 木 |\n| 林 | ⿰木木 |\n\n後面一段。\n";

    // `gJ` on a table row, with table mode never turned on.
    let mut ed = typed(table);
    press(&mut ed, "gg");
    for _ in 0..4 {
        press(&mut ed, "j");
    }
    assert!(ed.current_buffer().line(4).unwrap().starts_with("| 木"));
    press(&mut ed, "J");
    assert!(
        ed.status()
            .contains(&say!("table.join-would-change-columns")),
        "{}",
        ed.status()
    );
    assert_eq!(ed.current_buffer().text(), table, "the grid is untouched");

    // …and one line *above* the table: joining a paragraph onto the header
    // gives the header the paragraph's zero cells.
    press(&mut ed, "gg");
    press(&mut ed, "j");
    press(&mut ed, "J");
    assert!(
        ed.status()
            .contains(&say!("table.join-would-change-columns")),
        "{}",
        ed.status()
    );
    assert_eq!(ed.current_buffer().text(), table);

    // `:s` and `:replace` put a bare `|` into a cell.
    let mut ed = typed(table);
    ed.execute(":%s/木/a|b/g").ok();
    assert_eq!(ed.current_buffer().text(), table, "{}", ed.status());

    // …while a `|` in the prose around it is just a character.
    let mut ed = typed(table);
    ed.execute(":%s/後面/前 | 後/g").unwrap();
    assert!(
        ed.current_buffer().text().contains("前 | 後"),
        "{}",
        ed.status()
    );

    // …and a `|` inside a fence is writing about a table, not a table.
    let quoted = "```\n| 鍵 | 拆分 |\n```\n那年冬天。\n";
    let mut ed = typed(quoted);
    ed.execute(":%s/冬天/冬 | 天/g").unwrap();
    assert!(
        ed.current_buffer().text().contains("冬 | 天"),
        "{}",
        ed.status()
    );
}

/// `:ruby-format` rewrites as much text as `:replace` and kept none of its
/// rules: `#ruby("永", "ㄩㄥˇ")` carries a comma into every cell it touches.
#[test]
fn reformatting_the_readings_does_not_reshape_a_grid() {
    let dir = tmp().join(format!("yumete-rubygrid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "d.csv", "schema": {"fields": [{"name": "char"}, {"name": "note"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("d.csv");
    let source = "char,note\n永,<ruby>永<rt>ㄩㄥˇ</rt></ruby>\n和,平\n";
    std::fs::write(&csv, source).unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.execute(":ruby-format typst").unwrap();
    assert!(ed.status().contains("格"), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), source, "the grid is untouched");

    std::fs::remove_dir_all(&dir).ok();
}

/// A paste the cell refuses says so — in Insert as well as in Normal.
///
/// The text is a bare `|`, not a tab-separated block: a block is not
/// refused, it is a grid (#226).
#[test]
fn a_refused_paste_does_not_claim_to_have_happened() {
    let mut ed = typed("| 字 | 說明 |\n| --- | --- |\n| 木 | 樹 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    let before = ed.current_buffer().text();
    press(&mut ed, "i");
    ed.paste_text("甲 | 乙");
    assert_eq!(ed.current_buffer().text(), before, "{}", ed.status());
    assert!(!ed.status().contains("貼了"), "{}", ed.status());
}

/// A spreadsheet's clipboard lands as rows, and widens the table (#226).
#[test]
fn a_pasted_spreadsheet_becomes_rows() {
    let mut ed = typed("| 字 | 說明 |\n| --- | --- |\n| 木 | 樹 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "i");
    // Two rows, three columns, into a table two columns wide: the third
    // column is written rather than refused.
    ed.paste_text("甲\t乙\t丙\n丁\t戊\t己\n");
    let text = ed.current_buffer().text();
    assert!(text.contains("甲"), "{text}\n{}", ed.status());
    assert!(text.contains("己"), "{text}\n{}", ed.status());
    // The row that was standing there is overwritten from the cursor's
    // cell, the way every grid pastes a block.
    assert!(!text.contains("樹"), "{text}");
    // Three columns now, rule row included.
    for line in text.lines().filter(|l| crate::mdtable::is_row(l)) {
        assert_eq!(crate::mdtable::split(line).len(), 3, "{line}");
    }
}

#[test]
fn a_pasted_spreadsheet_lands_in_a_csv_too() {
    let dir = tmp().join(format!("yumete-paste-grid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "字,說明\n木,樹\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    ed.goto_line(2);
    ed.paste_text("甲\t乙\n丙\t丁\n");
    assert_eq!(
        ed.current_buffer().text(),
        "字,說明\n甲,乙\n丙,丁\n",
        "{}",
        ed.status()
    );

    // Three columns into a table two wide: named, and nothing moves.
    let before = ed.current_buffer().text();
    ed.paste_text("戊\t己\t庚\n");
    assert_eq!(ed.current_buffer().text(), before, "{}", ed.status());
    assert!(!ed.status().contains("貼了"), "{}", ed.status());

    let _ = std::fs::remove_dir_all(&dir);
}

/// A single line with no tab is still a cell, not a grid (#226).
#[test]
fn one_cell_of_text_is_not_a_spreadsheet() {
    let mut ed = typed("| 字 | 說明 |\n| --- | --- |\n| 木 | 樹 |\n");
    ed.goto_line(3);
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "i");
    ed.paste_text("大樹，很高");
    assert!(
        ed.current_buffer().text().contains("大樹，很高"),
        "{}",
        ed.status()
    );
    assert!(
        ed.status().contains(&say!("edit.pasted-characters", 5)),
        "{}",
        ed.status()
    );
}

// ── #216 · 文中的表格區塊 ────────────────────────────────────────────
//
// The third tier: a run of delimited lines **recognised where it stands**.
// Not a file that is a table (`.csv`), not a table declared with pipes —
// a 碼表 somebody pasted into a chapter, a `dict.yaml` under its preamble.

#[test]
fn a_code_table_pasted_into_a_chapter_is_read_where_it_stands() {
    let mut ed = typed("## 第三章\n木,AA\n目,BB\n田,CC\n\n那一年的雨下得久。\n");
    ed.execute(":2").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    let region = ed.block_region().expect("standing inside the block");
    // The heading above it is not a row of it, and neither is the prose
    // two lines below: **a blank line is a boundary, the heading is the
    // other one** — it holds no comma, so the walk stops there.
    assert_eq!((region.first, region.last), (1, 3));
    // Its first line is data, not a header: a 碼表 has no header, and
    // reading 木 as a column name would lose the row.
    assert_eq!(ed.cell_text(1, 0), "木");
    assert_eq!(ed.cell_text(3, 1), "CC");
    assert!(ed.table_here());
    ed.execute(":6").unwrap();
    assert!(!ed.table_here(), "the paragraph under it is prose");
}

#[test]
fn a_block_is_entered_on_the_delimiter_the_cursor_is_standing_on() {
    // Both a tab and a comma hold every line together. Standing on the
    // comma says which one is meant — nothing has to be prompted for.
    let mut ed = Editor::new();
    let dir = tmp().join(format!("yumete-block-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("章.md");
    std::fs::write(&file, "序\n木\tA,B\n目\tC,D\n田\tE,F\n").unwrap();
    ed.open_file(&file).unwrap();
    ed.execute(":2").unwrap();
    // Column 1 by default — the tab, which BLOCK_GUESSES tries first.
    assert!(ed.enter_table(), "{}", ed.status());
    assert_eq!(ed.cell_text(1, 1), "A,B", "the tab, tried first");
    ed.leave_table();
    // Now stand on the comma and ask again.
    ed.execute(":2").unwrap();
    press(&mut ed, "lll");
    assert_eq!(ed.char_at_cursor(), Some(','), "on the comma");
    assert!(ed.enter_table(), "{}", ed.status());
    assert_eq!(
        ed.cell_text(1, 0),
        "木\tA",
        "the comma, because you were on it"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dict_under_a_preamble_keeps_the_column_only_some_rows_carry() {
    // A generated `dict.yaml`: three dashes, a preamble, three dashes,
    // then the entries — and a 權重 on the entries that have earned one.
    let mut ed = typed(concat!(
        "---\n",
        "name: yuhao\n",
        "---\n",
        "木,AA\n",
        "目,BB,100\n",
        "田,CC\n",
        "水,DD\n",
    ));
    ed.execute(":4").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    let region = ed.block_region().expect("inside the entries");
    assert_eq!(
        (region.first, region.last),
        (3, 6),
        "the preamble is not the table"
    );
    // Three columns, not two: the row that carries a 權重 is still
    // carrying it, and a column drawn nowhere cannot be walked into.
    assert_eq!(ed.cell_text(4, 2), "100");
}

#[test]
fn prose_is_not_a_table_because_it_has_commas_in_it() {
    let mut ed = typed("She waited, and waited.\nThen the rain, at last, came.\n");
    assert!(!ed.enter_table(), "two lines that disagree are not a grid");
    assert!(ed.block_region().is_none());
}

#[test]
fn two_lines_of_a_block_must_agree_exactly_but_a_long_one_may_not() {
    // Fewer than four rows: 「most of them」 means nothing, so all of them.
    assert!(!Editor::rows_agree(&[2, 3]));
    assert!(Editor::rows_agree(&[2, 2]));
    assert!(!Editor::rows_agree(&[2, 2, 3]));
    // Past that the slack is real data: a 權重 on some entries only.
    assert!(Editor::rows_agree(&[2, 3, 2, 2]));
    assert!(!Editor::rows_agree(&[2, 3, 4, 2]));
    // One cell is not a column, however many lines agree about it.
    assert!(!Editor::rows_agree(&[1, 1, 1, 1]));
}

#[test]
fn putting_a_column_into_a_block_stops_at_the_blank_line() {
    // `t p` walks the *file* in a `.csv`. In a block it must walk the
    // block — otherwise a 碼表 pasted into a manuscript writes the yanked
    // column down the rest of the chapter.
    let mut ed = typed("木,AA\n目,BB\n田,CC\n\n他寫下,然後停筆\n");
    ed.execute(":1").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    // 格子的事歸表格界面：`t b` 是文檔，那裏的字母鍵是頁面的。
    press(&mut ed, " tt");
    press(&mut ed, " ty");
    press(&mut ed, "l");
    press(&mut ed, " tv");
    assert_eq!(ed.cell_text(0, 1), "木");
    assert_eq!(ed.cell_text(2, 1), "田");
    assert_eq!(
        ed.line_text(4).unwrap().trim_end_matches('\n'),
        "他寫下,然後停筆",
        "the prose under the block is not a row of it"
    );
}

/// **文中那一塊排得了序**。
///
/// 範圍是知道的（`block_region`），所以没有理由拒絕。Warning: 排序不許把**整份檔
/// 案**按表格自己的行重建一遍——一塊只是一章當中的幾行。按塊的行寫回，塊外面一個
/// 字節都不碰（見
/// [`a_delimited_block_in_a_chapter_sorts_without_touching_the_chapter`]）。
#[test]
fn a_block_is_sorted_where_it_lies() {
    let mut ed = typed("木,AA\n目,BB\n田,CC\n");
    ed.execute(":1").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    ed.execute(":table-sort 1").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "木,AA\n田,CC\n目,BB\n",
        "{}",
        ed.status()
    );
}

#[test]
fn the_keys_a_block_does_not_answer_say_which_ones_it_does() {
    let mut ed = typed("木,AA\n目,BB\n田,CC\n");
    ed.execute(":1").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " td");
    assert!(ed.status().contains("y v"), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "木,AA\n目,BB\n田,CC\n");
}

/// The block scan reads each line's opening **where the rope keeps it** when
/// it can (#313), rather than copying it out — so the answer must not depend
/// on where the rope happens to have divided the document into chunks.
///
/// Told against the specification: the first [`crate::markdown::PREFIX`]
/// characters of every line, fed to a scanner of its own.
#[test]
fn the_block_scan_reads_the_same_document_however_the_rope_holds_it() {
    // Big enough to span many of the rope's chunks, so lines fall on both
    // sides of a boundary — including lines longer than the opening that is
    // read, which are the ones that must still be copied.
    // The metadata key runs past the opening that is read, and its colon with
    // it: read as far as the contract says and this is not `key: value` at
    // all, so the front matter ends here. Read whole, it would not — which is
    // the difference a borrowed line must never make.
    let mut text = String::from("---\n");
    text.push_str(&format!("{}: 卷一\n", "k".repeat(70)));
    text.push_str("---\n\n");
    for i in 0..3_000 {
        text.push_str(&format!("## 第{i}節\n\n"));
        text.push_str(
            "The morning was clear and the road ran east, and he did not look back once.\n",
        );
        text.push_str("他站在門口。\n\n");
        text.push_str("```rust\nlet x = 1;\n```\n\n");
        text.push_str("> 引用一行\n\n");
    }
    let dir = tmp().join(format!("yumete-scanshape-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("shape.md");
    std::fs::write(&doc, &text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&doc).unwrap();

    let rope = ed.current_buffer().rope();
    let mut want = Vec::with_capacity(rope.len_lines());
    let mut scanner = crate::markdown::BlockScanner::new();
    for line in 0..rope.len_lines() {
        let whole = rope.line(line);
        let opening: String = whole.chars().take(crate::markdown::PREFIX).collect();
        want.push(scanner.feed(&opening, whole.len_chars()));
    }
    assert_eq!(
        ed.blocks_through(rope.len_lines() - 1),
        want,
        "the scan read a different document from the one the rope holds",
    );

    // And again one character in, since an edit is what throws the scan away.
    ed.execute(":2").unwrap();
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('甲'));
    let rope = ed.current_buffer().rope();
    let mut want = Vec::with_capacity(rope.len_lines());
    let mut scanner = crate::markdown::BlockScanner::new();
    for line in 0..rope.len_lines() {
        let whole = rope.line(line);
        let opening: String = whole.chars().take(crate::markdown::PREFIX).collect();
        want.push(scanner.feed(&opening, whole.len_chars()));
    }
    assert_eq!(
        ed.blocks_through(rope.len_lines() - 1),
        want,
        "after an edit"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// #380: a `.txt` whose every line is cut the same way opens as a grid.
///
/// The report that led here was 「tb 没對齊」 about a file that had never been
/// in tb: it opened as source, the tabs advanced to their stops, and the grey
/// ground that draws made it look like a broken table.
#[test]
fn a_txt_that_is_plainly_a_grid_opens_as_one_and_says_so() {
    let dir = tmp().join(format!("yumete-txt-grid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("拆分.txt");
    std::fs::write(&path, "雪\tvfg\t雨部\n風\tmqe\t風部\n雷\tfwq\t雨部\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    let view = ed
        .table()
        .expect("a tab in every line, the same number of them");
    assert_eq!(view.schema.columns.len(), 3, "three columns");
    assert!(
        ed.status().contains("Tab"),
        "and it names the mark: {}",
        ed.status()
    );
    assert!(
        ed.status().contains("t o"),
        "and the way back: {}",
        ed.status()
    );

    // Prose in the same directory is left alone: no mark appears the same
    // number of times in every line of it.
    let prose = dir.join("第一章.txt");
    std::fs::write(&prose, "那年冬天，甲說。\n乙没有答。\n風停了，雪還在下。\n").unwrap();
    ed.open_file(&prose).unwrap();
    assert!(ed.table().is_none(), "prose is not a grid");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The other half: 源碼模式 said once about a guessed grid is remembered.
///
/// Without this the feature is a thing to dismiss every morning, which is
/// worse than not having it.
#[test]
fn source_mode_is_remembered_for_a_guessed_grid_and_taken_back() {
    let dir = tmp().join(format!("yumete-txt-off-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let path = dir.join("表.txt");
    std::fs::write(&path, "甲\t一\n乙\t二\n丙\t三\n").unwrap();

    let mut ed = Editor::new();
    ed.keep_word_list_in(data.clone());
    ed.open_file(&path).unwrap();
    assert!(ed.table().is_some(), "guessed on the way in");

    ed.execute(":table-render off").unwrap();
    assert!(ed.table().is_none(), "and left when told to");
    assert!(
        data.join("source-mode.txt").is_file(),
        "the answer is written down, not just held"
    );

    // A new editor is tomorrow morning.
    let mut ed = Editor::new();
    ed.keep_word_list_in(data.clone());
    ed.open_file(&path).unwrap();
    assert!(ed.table().is_none(), "it does not ask again");

    // …and asking for a level again is the way back in, note withdrawn.
    ed.execute(":table-render basic").unwrap();
    assert!(ed.table().is_some(), "t b re-enters");
    let mut ed = Editor::new();
    ed.keep_word_list_in(data.clone());
    ed.open_file(&path).unwrap();
    assert!(ed.table().is_some(), "and the note is gone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`:paste-table <格式>` — 剪貼板裏那張表，轉成這一種再貼**。
///
/// 只有前端讀得了系統剪貼板，所以核心把要求留下等它取。這一條驗的是兩頭：命令留
/// 下了什麼要求，以及拿回來的字怎麼落地。
#[test]
fn paste_table_converts_what_the_clipboard_held() {
    use crate::editor::Pasting;
    use crate::table::Shape;

    // 命令留下一個要求，帶着目標格式——它自己不讀剪貼板。
    let mut ed = typed("");
    ed.execute(":paste-table pipe").unwrap();
    assert_eq!(
        ed.take_clipboard_read(),
        Some(Pasting::AsTable {
            to: Shape::Pipe,
            from: None
        })
    );
    assert_eq!(ed.take_clipboard_read(), None, "問過一次就没了");

    // 從電子表格抄來的那一種（跳格分隔），貼成 `|` 表格。
    let mut ed = typed("");
    ed.execute(":paste-table pipe").unwrap();
    let how = ed.take_clipboard_read().expect("要過了");
    ed.provide_clipboard("name\tqty\napple\t3\n", how);
    let text = ed.current_buffer().text();
    assert!(text.contains("| name"), "{text:?}");
    assert!(text.contains("| apple"), "{text:?}");

    // 反過來：剪貼板是 CSV，貼成 TSV——而且格子兩邊的空格留着。
    let mut ed = typed("");
    ed.execute(":paste-table tsv").unwrap();
    let how = ed.take_clipboard_read().expect("要過了");
    ed.provide_clipboard("  padded  ,1\nplain,3\n", how);
    assert!(
        ed.current_buffer().text().contains("  padded  \t1"),
        "分隔文本存得下那幾個空格：{:?}",
        ed.current_buffer().text()
    );

    // 源說得出來的時候就不嗅——一行也認。
    let mut ed = typed("");
    ed.execute(":paste-table csv pipe").unwrap();
    let how = ed.take_clipboard_read().expect("要過了");
    assert_eq!(
        how,
        Pasting::AsTable {
            to: Shape::Pipe,
            from: Some(Shape::Delimited(','))
        }
    );
    ed.provide_clipboard("甲,乙\n", how);
    assert!(
        ed.current_buffer().text().contains("| 甲"),
        "{:?}",
        ed.current_buffer().text()
    );

    // **`空格 t x` 的大寫是貼**：小寫轉這裏這一張，大寫要剪貼板那一張。
    let mut ed = typed("");
    press(&mut ed, " txP");
    assert_eq!(
        ed.take_clipboard_read(),
        Some(Pasting::AsTable {
            to: Shape::Pipe,
            from: None
        }),
        "空格 t x P 要的是剪貼板"
    );
    // 兩行——一行嗅不出分隔符，那是 `sniff_among` 有意的下限。
    let mut ed = typed("甲,乙\n丙,丁\n");
    press(&mut ed, "gg");
    press(&mut ed, " txt");
    assert_eq!(ed.take_clipboard_read(), None, "小寫不碰剪貼板");
    assert!(
        ed.current_buffer().text().contains('\t'),
        "小寫轉的是這裏這一張"
    );

    // 看不出是張表就說一聲，一個字都不貼。
    let mut ed = typed("");
    ed.execute(":paste-table pipe").unwrap();
    let how = ed.take_clipboard_read().expect("要過了");
    ed.provide_clipboard("那年冬天，山下起了大雪。\n", how);
    assert_eq!(ed.current_buffer().text(), "", "不是表格就什麼都不貼");
    assert_eq!(ed.status(), say!("table.no-delimiter-in-sight"));
}

/// **全窗表格裏 `gg`／`ge` 不許走出表格**。
///
/// txt 檔裏一段 tab-separated 的部分，`␣tt` 進去之後 `gg` 不許跑到檔案最頂端（退出
/// 全窗），和 markdown 裏的表格一樣——`forget_a_guessed_table` 不能在
/// `hold_the_pane` 前面跑，把猜來的視圖先扔了。
#[test]
fn the_window_holds_you_even_when_the_table_was_guessed() {
    let dir = tmp().join(format!("yumete-tsvhold-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    std::fs::write(
        &file,
        "前面一段。\n\n甲\t1901\n乙\t1902\n丙\t1903\n\n後面一段。\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.goto_line(3);
    press(&mut ed, " tt");
    assert!(ed.table().unwrap().takes_the_pane(), "{}", ed.status());
    let (first, last) = ed.table_row_span().expect("有幾行");

    press(&mut ed, "gg");
    assert!(
        ed.table().is_some(),
        "`gg` 不該把全窗表格扔掉：{}",
        ed.status()
    );
    assert_eq!(ed.cursor_line(), first, "`gg` 停在表格第一行");

    press(&mut ed, "ge");
    assert!(ed.table().is_some(), "`ge` 也不該：{}", ed.status());
    assert_eq!(ed.cursor_line(), last, "`ge` 停在表格最後一行");

    // 而「走出猜來的塊就把它忘掉」那一條在**內嵌**模式下照舊算。
    press(&mut ed, " tq");
    assert!(
        !ed.table().unwrap().takes_the_pane(),
        "回到內嵌：{}",
        ed.status()
    );
    press(&mut ed, "gg");
    assert!(
        ed.table().is_none(),
        "不佔窗的時候走出去就忘掉：{}",
        ed.status()
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **A column goes out and comes back one record to a value.**
///
/// Walked a line at a time, a record whose field holds a line break would be
/// taken once per line it is written on, with its quotes: `␣t y` would report
/// 42 cells of a 41-row table, and `␣t p` write every cell under the two-line
/// one two rows down. The row and column counts never change, so nothing
/// would say so.
#[test]
fn a_column_with_a_two_line_value_goes_out_and_comes_back_whole() {
    let dir = tmp().join(format!("yumete-column-records-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("c.csv");
    std::fs::write(&csv, "名,值,尾\n一,甲,A\n二,\"兩行\n的值\",B\n三,丙,C\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());

    press(&mut ed, "l ty");
    assert_eq!(
        ed.status(),
        say!("table.yanked-column", "值", 4),
        "header and three records"
    );
    press(&mut ed, "l tv");
    assert_eq!(ed.status(), say!("table.pasted-column", 4));
    assert_eq!(
        ed.current_buffer().text(),
        "名,值,值\n一,甲,甲\n二,\"兩行\n的值\",\"兩行\n的值\"\n三,丙,丙\n",
        "every value beside itself, the two-line one quoted once and whole"
    );
}

/// **Sorting a CSV re-reads which lines start a record.** A field holding a
/// line break, sorted to a new place, must not leave the old starts standing:
/// the grid would draw the record in two, and `Space t d` would take the
/// wrong lines and leave an unclosed quote in the file.
#[test]
fn a_sorted_csv_keeps_its_records_whole() {
    let dir = tmp().join(format!("yumete-sort-records-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("a.csv");
    std::fs::write(
        &csv,
        "name,age,city\nAlice,30,\"Paris, FR\"\nBob,25,\"He said \"\"hi\"\"\"\nCarol,41,\"line1\nline2\"\nDan,,Oslo\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " t2S");
    press(&mut ed, "jj t d");
    let text = ed.current_buffer().text();
    assert_eq!(
        text.matches('"').count() % 2,
        0,
        "every quote closed: {text:?}"
    );
    assert_eq!(
        text.contains("line1"),
        text.contains("line2\""),
        "Carol's field is whole or gone: {text:?}"
    );
    let kept = ["Alice", "Bob", "Carol", "Dan"]
        .iter()
        .filter(|n| text.contains(*n))
        .count();
    assert_eq!(kept, 3, "one record went, whole: {text:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A yanked column keeps its empty last cells**: pasted onto the next
/// column, `B,,Y` must become `B,,` and not keep its stale `Y`.
#[test]
fn a_column_with_empty_last_cells_pastes_whole() {
    let dir = tmp().join(format!("yumete-column-empty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("e.csv");
    std::fs::write(&csv, "n,a,c\nA,1,X\nB,,Y\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, "l ty");
    press(&mut ed, "l tv");
    // The heading travels with its column.
    assert_eq!(
        ed.current_buffer().text(),
        "n,a,a\nA,1,1\nB,,\n",
        "{}",
        ed.status()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A CSV opens with the selection in its first cell**, not stretched back
/// over the header line.
#[test]
fn a_csv_opens_with_the_selection_in_one_cell() {
    let dir = tmp().join(format!("yumete-csv-seat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("p.csv");
    std::fs::write(&csv, "name,age,city\nAlice,30,Oslo\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    let (start, end) = ed.selection();
    let rope = ed.current_buffer().rope();
    // Seated the way a step into a cell seats it: on the cell's first
    // character, and nothing of the header.
    assert_eq!(rope.char_to_line(start), 1, "{}", ed.status());
    assert_eq!(rope.slice(start..end).to_string(), "A", "{}", ed.status());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The grid is the live window's**: with a `.csv` taking its window, the
/// other window, drawn on a prose file, is not drawn in the table's columns.
#[test]
fn a_grid_in_one_window_does_not_take_the_other() {
    let dir = tmp().join(format!("yumete-grid-other-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let notes = dir.join("notes.md");
    let list = dir.join("list.csv");
    std::fs::write(&notes, "春天的早晨，河边的柳树发了新芽。\n第二行文字。\n").unwrap();
    std::fs::write(&list, "name,age\nann,3\nbob,4\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&notes).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    ed.execute(&format!(":e {}", list.display())).unwrap();
    assert!(
        ed.grid_has_the_pane(),
        "the csv window is a grid: {}",
        ed.status()
    );
    {
        let other = ed
            .windows()
            .leaves()
            .into_iter()
            .find(|&w| w != ed.live_window())
            .expect("two windows");
        let _look = ed.view_pane(ed.pane_of(other).expect("its pane"));
        assert!(
            !ed.grid_has_the_pane(),
            "the prose window is drawn as prose"
        );
    }
    assert!(ed.grid_has_the_pane(), "and the live one still is a grid");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Going back to a `.csv` window from deep in a long file** asks whether
/// the csv is a grid with the csv window's own place, not with the long
/// file's offset: that one is past the csv's end and the rope panics.
#[test]
fn back_to_a_csv_window_from_deep_in_a_long_file() {
    let dir = tmp().join(format!("yumete-grid-deep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let long = dir.join("long.typ");
    let list = dir.join("list.csv");
    let text: String = (0..400)
        .map(|n| format!("Line {n} of a long chapter, plain words.\n"))
        .collect();
    std::fs::write(&long, &text).unwrap();
    std::fs::write(&list, "name,age\nann,3\nbob,4\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&long).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    ed.execute(&format!(":e {}", list.display())).unwrap();
    assert!(
        ed.grid_has_the_pane(),
        "the csv window is a grid: {}",
        ed.status()
    );
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.current_buffer().path(), Some(long.as_path()));
    ed.on_key(Key::Char('G'));
    assert!(ed.sel.head() > 1000, "deep in the long file");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.current_buffer().path(), Some(list.as_path()));
    assert!(
        ed.grid_has_the_pane(),
        "the csv window is a grid again: {}",
        ed.status()
    );
    assert!(ed.sel.head() <= ed.current_buffer().rope().len_chars());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A directory holding a three-column `list.csv` and `other`, opened as two
/// windows side by side: the csv on the left, `other` on the right with the
/// keys.
fn a_csv_window_beside(tag: &str, other: (&str, &str)) -> (PathBuf, Editor) {
    let dir = tmp().join(format!("yumete-grid-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("list.csv"),
        "name,qty,note\napple,3,red fruit\npear,12,green\nplum,7,small\n",
    )
    .unwrap();
    std::fs::write(dir.join(other.0), other.1).unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("list.csv")).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    ed.execute(&format!(":e {}", dir.join(other.0).display()))
        .unwrap();
    (dir, ed)
}

/// The window without the keys.
fn the_other_window(ed: &Editor) -> crate::window::WindowId {
    ed.windows()
        .leaves()
        .into_iter()
        .find(|&w| w != ed.live_window())
        .expect("two windows")
}

/// **A csv window keeps its grid when the keys go to a page**: drawn
/// without them it is the same table, its own columns and header, and the
/// page beside it carries no table pieces.
#[test]
fn a_csv_window_keeps_its_grid_without_the_keys() {
    let (dir, ed) = a_csv_window_beside(
        "keeps",
        ("notes.txt", "Some prose here.\nSecond line of text.\n"),
    );
    assert!(!ed.grid_has_the_pane(), "the page with the keys is a page");
    assert!(ed.table().is_none());
    assert!(
        ed.table_ruler_on_line(0).is_empty(),
        "no ruler over the page"
    );
    {
        let _look = ed.view_pane(ed.pane_of(the_other_window(&ed)).unwrap());
        assert!(
            ed.grid_has_the_pane(),
            "the csv window is drawn as its grid"
        );
        assert_eq!(ed.table().map_or(0, |v| v.schema.columns.len()), 3);
        assert!(
            ed.table().is_some_and(|v| v.schema.header),
            "its header frozen"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Two csv windows each draw their own table**: the window left is not
/// drawn as source under the live table's column ruler and padding. The
/// keys move one cell, never the other window's.
#[test]
fn two_csv_windows_each_keep_their_own_grid() {
    let (dir, mut ed) = a_csv_window_beside("two", ("b.csv", "city,pop\nOslo,700\nRome,2800\n"));
    assert!(ed.grid_has_the_pane(), "{}", ed.status());
    assert_eq!(ed.table().map_or(0, |v| v.schema.columns.len()), 2);
    let left = the_other_window(&ed);
    let peeked = |ed: &Editor| {
        let _look = ed.view_pane(ed.pane_of(left).unwrap());
        (
            ed.grid_has_the_pane(),
            ed.table().map_or(0, |v| v.schema.columns.len()),
            ed.cell_position(),
        )
    };
    let before = peeked(&ed);
    assert!(before.0, "the csv window left is still a grid");
    assert_eq!(before.1, 3, "in its own columns");
    // Keys go to the live table only.
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.cell_position(), Some((2, 1)), "{}", ed.status());
    assert_eq!(peeked(&ed), before, "the other grid did not move");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Going back to a csv window finds the cell and the layer it was left
/// on**, not a grid asked again from the top.
#[test]
fn back_to_a_csv_window_finds_its_cell_and_layer() {
    let (dir, mut ed) = a_csv_window_beside(
        "back",
        ("notes.txt", "Some prose here.\nSecond line of text.\n"),
    );
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.grid_has_the_pane());
    press(&mut ed, "jjl");
    ed.on_key(Key::Enter);
    let (cell, layer, at) = (ed.cell_position(), ed.table_layer(), ed.cursor());
    assert_eq!(cell, Some((3, 1)), "{}", ed.status());
    assert_eq!(layer, crate::table::layer::Layer::Inside, "{}", ed.status());
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.table().is_none(), "the page has no grid");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(
        (ed.cell_position(), ed.table_layer(), ed.cursor()),
        (cell, layer, at)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Two windows on one csv each keep their own cell and layer.**
#[test]
fn two_windows_on_one_csv_keep_their_own_cells() {
    let dir = tmp().join(format!("yumete-grid-same-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let list = dir.join("list.csv");
    std::fs::write(
        &list,
        "name,qty,note\napple,3,red fruit\npear,12,green\nplum,7,small\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&list).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    assert!(ed.grid_has_the_pane(), "the split window is the same grid");
    press(&mut ed, "jjll");
    ed.on_key(Key::Enter);
    let right = (ed.cell_position(), ed.table_layer());
    assert_eq!(right.0, Some((3, 2)), "{}", ed.status());
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(
        ed.cell_position(),
        Some((1, 0)),
        "the left window's own cell"
    );
    assert_eq!(
        ed.table_layer(),
        crate::table::layer::Layer::Whole,
        "and its own layer"
    );
    {
        let _look = ed.view_pane(ed.pane_of(the_other_window(&ed)).unwrap());
        assert_eq!(
            (ed.cell_position(), ed.table_layer()),
            right,
            "the right one drawn where it was left"
        );
    }
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!((ed.cell_position(), ed.table_layer()), right);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A `t t` table in one window, prose in another**: the full-window grid
/// stays that window's when the keys go to the prose, and comes back with
/// them.
#[test]
fn a_full_window_table_stays_with_its_window() {
    let dir = tmp().join(format!("yumete-grid-tt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = dir.join("doc.md");
    let prose = dir.join("prose.md");
    std::fs::write(
        &doc,
        "Intro line.\n\n| a | b |\n| --- | --- |\n| one | two |\n| three | four |\n",
    )
    .unwrap();
    std::fs::write(&prose, "Plain words.\nMore plain words.\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&doc).unwrap();
    ed.execute("goto 5").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    press(&mut ed, " tt");
    assert!(ed.grid_has_the_pane(), "{}", ed.status());
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    ed.execute(&format!(":e {}", prose.display())).unwrap();
    assert!(!ed.grid_has_the_pane(), "the prose window is prose");
    {
        let _look = ed.view_pane(ed.pane_of(the_other_window(&ed)).unwrap());
        assert!(
            ed.grid_has_the_pane(),
            "the table window is drawn as its grid"
        );
    }
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(
        ed.grid_has_the_pane(),
        "and is one again with the keys: {}",
        ed.status()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Beside a 縱書 page a csv window still draws its grid**, and a page
/// its schema turned across is turned only while the keys are in it.
#[test]
fn a_csv_window_beside_a_vertical_page() {
    let (dir, csv) = a_table("zong-window");
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "春天的早晨，河边的柳树发了新芽。\n第二行文字。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_layout(Layout::Vertical);
    ed.open_file(&notes).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    ed.execute(&format!(":e {}", csv.display())).unwrap();
    assert_eq!(ed.layout(), Layout::Horizontal, "a grid is read across");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.layout(), Layout::Vertical, "the page is 縱書 again");
    {
        let _look = ed.view_pane(ed.pane_of(the_other_window(&ed)).unwrap());
        assert!(ed.grid_has_the_pane(), "the csv window is still its grid");
    }
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.layout(), Layout::Horizontal);
    assert!(ed.grid_has_the_pane());
    let _ = std::fs::remove_dir_all(&dir);

    // A `.csv` with no schema opens its grid without turning the page, and
    // coming back to it does not turn it either.
    let (dir, mut ed) = a_csv_window_beside("zong-plain", ("notes.md", "春天的早晨。\n第二行。\n"));
    ed.set_layout(Layout::Vertical);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.grid_has_the_pane());
    assert_eq!(ed.layout(), Layout::Vertical, "{}", ed.status());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A resumed session draws its csv windows as grids** before the keys
/// have been in them.
#[test]
fn resumed_csv_windows_come_back_as_grids() {
    let dir = tmp().join(format!("yumete-grid-resume-{}", std::process::id()));
    let work = dir.join("work");
    let data = dir.join("data");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let list = work.join("list.csv");
    let notes = work.join("notes.md");
    std::fs::write(&list, "name,qty\napple,3\npear,12\n").unwrap();
    std::fs::write(&notes, "Plain words.\nMore plain words.\n").unwrap();
    let fresh = || {
        let mut ed = Editor::new();
        ed.knows_its_paths(dir.join("config"), data.clone());
        ed.keep_session_in(data.join("sessions"), &work);
        ed
    };
    let mut ed = fresh();
    ed.open_file(&list).unwrap();
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    ed.execute(&format!(":open {}", notes.display())).unwrap();
    ed.save_session();

    let mut back = fresh();
    assert!(back.restore_session() > 0);
    back.restore_windows();
    assert_eq!(
        back.current_buffer().path(),
        Some(notes.as_path()),
        "the keys where they were"
    );
    assert!(back.table().is_none());
    let csv = the_other_window(&back);
    {
        let _look = back.view_pane(back.pane_of(csv).unwrap());
        assert!(
            back.grid_has_the_pane(),
            "the csv window is drawn as its grid"
        );
        assert_eq!(
            back.cell_position(),
            Some((2, 0)),
            "on the row it was left on"
        );
    }
    back.on_key(Key::Ctrl('w'));
    back.on_key(Key::Char('w'));
    assert!(back.grid_has_the_pane());
    assert_eq!(back.cell_position(), Some((2, 0)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fresh directory for one of the delimiter tests below, and the editor
/// paths that keep `tables.txt` inside it.
fn delimiter_dir(name: &str) -> (std::path::PathBuf, (std::path::PathBuf, std::path::PathBuf)) {
    let dir = tmp().join(format!("yumete-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let paths = (dir.join("config.toml"), dir.join("data"));
    (dir, paths)
}

#[test]
fn a_bar_cut_text_file_opens_as_a_grid() {
    // What `sqlite3` prints by default: fields cut by `|`, no bar at either
    // end. Every line agrees, so the plain-text door takes it like a TSV.
    let (dir, _) = delimiter_dir("bar-file");
    let file = dir.join("rows.txt");
    std::fs::write(&file, "fruit|colour|count\napple|red|3\npear|green|5\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    assert_eq!(
        grid_of(&ed),
        Some((Bounds::WholeFile, Separator::Delimiter('|'))),
        "{}",
        ed.status()
    );
    assert_eq!(ed.cell_text(1, 1), "red");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_markdown_pipe_table_is_never_read_as_bar_cut_text() {
    // Bars at both ends: a `|` table, even in a `.txt` and without a rule
    // row. Read as `|`-cut text it would grow an empty column down each side.
    let (dir, _) = delimiter_dir("bar-md");
    let piped = dir.join("piped.txt");
    std::fs::write(&piped, "| 字 | 碼 |\n| 甲 | ab |\n| 乙 | cd |\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&piped).unwrap();
    assert_ne!(
        grid_of(&ed).map(|g| g.1),
        Some(Separator::Delimiter('|')),
        "not on open"
    );
    assert!(ed.enter_table(), "{}", ed.status());
    assert_eq!(
        grid_of(&ed).map(|g| g.1),
        Some(Separator::Pipe),
        "a `|` table under ␣t t"
    );

    // The pipeless style, a rule row under a bare header: a `|` table too.
    let bare = dir.join("bare.txt");
    std::fs::write(&bare, "字 | 碼\n--- | ---\n甲 | ab\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&bare).unwrap();
    assert_ne!(
        grid_of(&ed).map(|g| g.1),
        Some(Separator::Delimiter('|')),
        "not on open"
    );

    // In a Markdown document, standing on a bar of the table.
    let doc = dir.join("doc.md");
    std::fs::write(
        &doc,
        "# 表\n\n| 字 | 碼 |\n| --- | --- |\n| 甲 | ab |\n\n正文。\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&doc).unwrap();
    ed.execute(":5").unwrap();
    assert_eq!(ed.char_at_cursor(), Some('|'));
    assert!(ed.enter_table(), "{}", ed.status());
    assert_eq!(grid_of(&ed).map(|g| g.1), Some(Separator::Pipe));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_bar_cut_block_beside_a_pipe_table_leaves_the_table_out() {
    // A note under a `|` table that happens to hold a bar is not a row of a
    // `|`-cut block reaching up into the table.
    let mut ed = typed("| 字 | 碼 |\n| 甲 | ab |\napple|red\npear|green\n");
    ed.execute(":3").unwrap();
    assert!(ed.enter_table(), "{}", ed.status());
    assert_eq!(grid_of(&ed).map(|g| g.1), Some(Separator::Delimiter('|')));
    let region = ed.block_region().expect("inside the block");
    assert_eq!(
        (region.first, region.last),
        (2, 3),
        "the `|` table is not in it"
    );
}

#[test]
fn table_delimiter_in_a_document_reads_only_the_block() {
    let (dir, paths) = delimiter_dir("delim-doc");
    let doc = dir.join("章.md");
    std::fs::write(
        &doc,
        "# 章\n\n正文。\n\napple^red^3\npear^green^5\n\n再寫。\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.knows_its_paths(paths.0.clone(), paths.1.clone());
    ed.open_file(&doc).unwrap();
    // In the prose: no block there, and the chapter is not turned into a grid.
    ed.execute(":3").unwrap();
    ed.execute(":table-delimiter ^").unwrap();
    assert_eq!(grid_of(&ed), None, "{}", ed.status());
    assert_eq!(ed.status(), say!("table.delimiter-no-block", "^"));
    // In the block: that block, read and not remembered.
    ed.execute(":5").unwrap();
    ed.execute(":table-delimiter ^").unwrap();
    assert_eq!(
        grid_of(&ed),
        Some((Bounds::Block, Separator::Delimiter('^'))),
        "{}",
        ed.status()
    );
    let kept = std::fs::read_to_string(paths.1.join("tables.txt")).unwrap_or_default();
    assert!(!kept.contains("章.md"), "{kept}");
    // Reopened, the chapter is prose.
    let mut again = Editor::new();
    again.knows_its_paths(paths.0.clone(), paths.1.clone());
    again.open_file(&doc).unwrap();
    assert_eq!(grid_of(&again), None);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn table_delimiter_in_plain_text_takes_the_block_when_the_file_is_more() {
    let (dir, paths) = delimiter_dir("delim-txt");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "序。\n\napple^red^3\npear^green^5\n\n完。\n").unwrap();
    let mut ed = Editor::new();
    ed.knows_its_paths(paths.0.clone(), paths.1.clone());
    ed.open_file(&file).unwrap();
    ed.execute(":3").unwrap();
    ed.execute(":table-delimiter ^").unwrap();
    assert_eq!(
        grid_of(&ed),
        Some((Bounds::Block, Separator::Delimiter('^'))),
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn table_delimiter_auto_forgets_the_choice() {
    // A ragged space-separated list: every line holds a space, so its block
    // is the whole file, and the choice is the file's.
    let (dir, paths) = delimiter_dir("delim-auto");
    let file = dir.join("list.txt");
    std::fs::write(&file, "木 AA 1\n目 BB\n田 CC 3\n").unwrap();
    let mut ed = Editor::new();
    ed.knows_its_paths(paths.0.clone(), paths.1.clone());
    ed.open_file(&file).unwrap();
    assert_eq!(grid_of(&ed), None, "a space is never guessed");
    ed.execute(":table-delimiter space").unwrap();
    assert_eq!(
        grid_of(&ed),
        Some((Bounds::WholeFile, Separator::Delimiter(' '))),
        "{}",
        ed.status()
    );

    let mut again = Editor::new();
    again.knows_its_paths(paths.0.clone(), paths.1.clone());
    again.open_file(&file).unwrap();
    assert_eq!(
        grid_of(&again).map(|g| g.1),
        Some(Separator::Delimiter(' ')),
        "remembered"
    );
    again.execute(":table-delimiter auto").unwrap();
    assert_eq!(grid_of(&again), None, "{}", again.status());
    assert_eq!(again.status(), say!("table.delimiter-forgotten"));
    again.execute(":table-delimiter auto").unwrap();
    assert_eq!(again.status(), say!("table.delimiter-not-remembered"));

    let mut third = Editor::new();
    third.knows_its_paths(paths.0.clone(), paths.1.clone());
    third.open_file(&file).unwrap();
    assert_eq!(grid_of(&third), None, "forgotten");
    std::fs::remove_dir_all(&dir).ok();
}
