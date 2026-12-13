//! Tables and grids as they are drawn: columns, cells and their grounds, the
//! column bar, row and detail panels, and turned tables.

use super::*;

/// **全窗裏一行記錄選起來是一條，不是幾段**。
///
/// 兩件一起：底色不只上在**光標那一格**上，不然 `x` 選一整行，亮的只有最
/// 後一格；而光標落在行尾那道牆上（`x` 把頭放在那裏），按格子的起點去數就
/// 數過了格子的內容，`window_at` 不許當成「光標被帶出欄外」把那一格捲了——
/// 不然 `dog` 畫成 `<g`，而那一行根本沒人在打字。
#[test]
fn a_record_selected_in_the_pane_lights_as_one_band() {
    let config = Config::default();
    let ink = ink(&config);
    // **ASCII only.** `TestBackend` leaves the second cell of a wide
    // glyph `Reset`, so a 漢字 row reads as 「第 二 條」 and every other
    // cell of the band looks unlit.
    let mut editor =
        editor_with("| who | verb |\n| --- | --- |\n| ann | sings |\n| bob | reads |\n");
    let mut seats = Seats::default();
    let (w, h) = (40u16, 8u16);
    let row_of = |editor: &Editor, seats: &mut Seats| -> (String, Vec<bool>) {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), seats, None))
            .unwrap();
        let y = caret_of(&mut terminal, &config).y;
        let buffer = terminal.backend().buffer().clone();
        let text: String = (0..w).map(|x| buffer[(x, y)].symbol()).collect();
        let lit = (0..w)
            .map(|x| buffer[(x, y)].style().bg == Some(ink.selection()))
            .collect();
        (text, lit)
    };

    for key in [' ', 't', 't', 'j'] {
        editor.on_key(Key::Char(key));
    }
    // 下到中層：這一條按光標那一行取色，而頂層没有光標。
    editor.on_key(Key::Enter);
    editor.on_key(Key::Char('x'));
    let (text, lit) = row_of(&editor, &mut seats);
    // **沒有被捲。** 那一格原樣畫着，`<` 不在這一行上。
    assert!(text.contains("reads"), "那一格原樣畫着：{text}");
    assert!(!text.contains('<'), "沒有被捲：{text}");
    // **亮的是一條，中間不斷。** 取頭尾之間每一格，一格不亮就是斷了。
    let first = lit.iter().position(|&on| on).expect("總得亮一段");
    let last = lit.iter().rposition(|&on| on).expect("總得亮一段");
    assert!(last > first + 4, "一整行記錄，不是一格：{text}");
    assert!(
        lit[first..=last].iter().all(|&on| on),
        "中間斷了：\n{text}\n{}",
        lit.iter()
            .map(|&on| if on { '#' } else { '.' })
            .collect::<String>()
    );
    // 兩格都在裏面——牆兩邊的字都亮着。
    let band: String = (first..=last)
        .map(|x| text[..].chars().nth(x).unwrap_or(' '))
        .collect();
    // 光標那一格畫的是光標,不是選中的底,所以帶子停在它前面一格。
    assert!(
        band.contains("bob") && band.contains("rea"),
        "兩格都在帶子裏：{band}"
    );
}

/// **隔行底色數的是記錄，不是寫出來的行**。
///
/// 一條跨三行的記錄把它後面每一行往下推三行而只往下推一行記錄，按寫出來的行
/// 數（`line - base + 2`）的話，從那裏到檔尾條紋整個錯開，連着兩行同色。
#[test]
fn the_stripes_count_records_not_lines() {
    let config = Config::default();
    let _ = ink(&config); // 先定下明暗，再讀底色（§5.12.58）。
    let dir = std::env::temp_dir().join(format!("yumete-stripes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 第 3 條跨兩行，第 4 條跨三行——兩種高度，一種偶一種奇。
    let mut text = String::from("c1,c2,c3\n");
    for i in 1..=8 {
        match i {
            3 => text.push_str("r3a,\"one\ntwo\",r3c\n"),
            4 => text.push_str("r4a,\"one\ntwo\nthree\",r4c\n"),
            _ => text.push_str(&format!("r{i}a,r{i}b,r{i}c\n")),
        }
    }
    let csv = dir.join("stripes.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    assert!(editor.enter_table(), "{}", editor.status());
    let mut seats = Seats::default();
    let (w, h) = (40u16, 20u16);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    // 每一條記錄畫在哪一行上——按它第一行的畫面行找，用行號欄認。
    let rows: Vec<(usize, u16)> = (0..h)
        .filter_map(|y| {
            let text: String = (0..w).map(|x| buffer[(x, y)].symbol()).collect();
            let n: String = text
                .chars()
                .take_while(|c| *c == ' ' || c.is_ascii_digit())
                .collect();
            n.trim().parse::<usize>().ok().map(|n| (n, y))
        })
        .collect();
    assert!(rows.len() >= 8, "八條記錄都在畫面上：{rows:?}");
    // 相鄰兩條記錄的底色必須不同，一條之內必須相同。
    let ground = |y: u16| buffer[(w - 2, y)].style().bg;
    for pair in rows.windows(2) {
        let (n, y) = pair[0];
        let (m, next) = pair[1];
        assert_ne!(ground(y), ground(next), "記錄 {n} 和 {m} 同色");
        for inner in (y + 1)..next {
            assert_eq!(
                ground(inner),
                ground(y),
                "記錄 {n} 自己的第 {inner} 行變了色"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **一個光標不給自己以外的格子上底色，不管那一格是不是空的**——空格子上的
/// 光標也不許亮兩格。
///
/// 空格子是一個位置，寬度是零，而這個編輯器的光標**蓋住它站的那個字**，所以
/// 「站着不動」在空格子上是一片一字符寬的選區，而那一個字符是**牆**。三處各
/// 自會上當：牆那一邊的格子也算被選到、「整格被選到」又讓它亮滿換行那一行的
/// 每一行、而 `b > to` 把光標讀成「選區越過了這一格」於是亮滿整格的寬。
///
/// 站着的那一格由**光標塊**畫（`blocked`），選中的底一格都不該有。真的選區
/// 一點不變，空格子照樣在帶子裏——上一條測的就是那個。
#[test]
fn a_caret_on_an_empty_cell_lights_no_cell_at_all() {
    let config = Config::default();
    let ink = ink(&config);
    // **ASCII only** — 同上一條：寬字的第二格 `TestBackend` 不發。
    // **逗號，不是豎線**：豎線表格的空格子裏有個空格，寬度是一；逗號表格的
    // 空格子寬度是零，而零寬正是這一條要測的那件事。
    let mut editor = editor_with("who,note,tag\nann,,\nbob,,\n");
    let mut seats = Seats::default();
    let (w, h) = (40u16, 8u16);
    // 光標那一行上，上了選中底色的格子；外加光標塊在不在它該在的地方。
    let look = |editor: &Editor, seats: &mut Seats| -> (Vec<bool>, bool) {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), seats, None))
            .unwrap();
        let at = caret_of(&mut terminal, &config);
        let buffer = terminal.backend().buffer().clone();
        let lit = (0..w)
            .map(|x| buffer[(x, at.y)].style().bg == Some(ink.selection()))
            .collect();
        (lit, blocked(&buffer, at.x, at.y, ink))
    };

    // 全窗，走進那個空格子。`Tab` 走一格，`l` 走一個字。
    for key in [' ', 't', 't', 'j'] {
        editor.on_key(Key::Char(key));
    }
    editor.on_key(Key::Tab);
    // **這一條問的是光標塊**，而頂層没有光標——整格是單位，記號是縫裏那兩
    // 道金邊。所以先下到中層。
    editor.on_key(Key::Enter);
    assert_eq!(
        editor.cell_position().map(|(_, c)| c),
        Some(1),
        "{}",
        editor.status()
    );
    let (lit, cursor) = look(&editor, &mut seats);
    let band = |lit: &[bool]| {
        lit.iter()
            .map(|&on| if on { '#' } else { '.' })
            .collect::<String>()
    };
    assert!(cursor, "站着的那一格看得見");
    assert_eq!(
        lit.iter().filter(|&&on| on).count(),
        0,
        "一格都没上底：{}",
        band(&lit)
    );

    // 隔壁那一格也是空的——牆兩邊不許一起亮。
    editor.on_key(Key::Tab);
    assert_eq!(
        editor.cell_position().map(|(_, c)| c),
        Some(2),
        "{}",
        editor.status()
    );
    let (lit, cursor) = look(&editor, &mut seats);
    assert!(cursor, "站着的那一格看得見");
    assert_eq!(
        lit.iter().filter(|&&on| on).count(),
        0,
        "一格都没上底：{}",
        band(&lit)
    );
}

/// #726: the cursor location in a table in insert mode.
///
/// A cell longer than the column it sits in, drawn from its first
/// character, would let the tail — which is where the typing is — fall off
/// the right edge, and the caret would stop at the column's last cell:
/// every further keystroke would change the file and nothing on the page.
/// The cell scrolls inside itself, the way the query boxes do.
#[test]
fn a_cell_scrolls_inside_itself_so_the_caret_cannot_be_typed_off_the_page() {
    let config = Config::default();
    let _ = ink(&config);
    let mut editor = editor_with("| 名 | 說明 |\n| --- | --- |\n| 甲 | 第一條 |\n");
    let mut seats = Seats::default();
    let (w, h) = (36u16, 8u16);
    // The caret's row as drawn, and the character the cursor stands on.
    let look = |editor: &Editor, seats: &mut Seats| -> (String, String) {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), seats, None))
            .unwrap();
        let at = caret_of(&mut terminal, &config);
        let row: String = (0..w)
            .map(|x| terminal.backend().buffer()[(x, at.y)].symbol())
            .collect();
        (
            row,
            terminal.backend().buffer()[(at.x, at.y)]
                .symbol()
                .to_string(),
        )
    };
    // 全窗, into the second column, and type far past its width.
    //
    // **摺起, asked for.** Scrolling a cell inside itself is
    // what the cap does when the tail has nowhere else to go; 軟折行 — what
    // the pane opens with — gives it somewhere, draws it underneath and
    // never scrolls. So this is the ring's second stop, which is the state
    // #726 is about.
    for key in [' ', 't', 't', ' ', 't', 'w', 'l', 'i'] {
        editor.on_key(Key::Char(key));
    }
    for key in "一二三四五六七八九十甲乙丙丁戊己庚辛壬癸".chars() {
        editor.on_key(Key::Char(key));
        let (row, under) = look(&editor, &mut seats);
        // **What was just typed is on the page**, past the fifteenth
        // character too.
        assert!(
            row.contains(key),
            "typing {key} left nothing on the page:\n{row}"
        );
        // **And the cursor is not standing on a mark.** A cell is reserved
        // at each end for them, so the caret has its own.
        assert!(
            under != yumete_core::mdtable::FOLD_MARK && under != yumete_core::mdtable::HEAD_MARK,
            "the caret is sitting on the {under} that says the cell is cut:\n{row}"
        );
    }
    // Once it has scrolled, the cell says so at the front — the one thing
    // `>` cannot say, because at the end of a long cell there is no tail
    // left for it to mark (see `mdtable::HEAD_MARK`).
    let (row, _) = look(&editor, &mut seats);
    assert!(!row.contains('一'), "the head has scrolled away:\n{row}");
    assert!(row.contains('癸'), "and the tail is on the page:\n{row}");
    assert!(
        row.contains(yumete_core::mdtable::HEAD_MARK),
        "a scrolled cell says its head is behind it:\n{row}"
    );
}

/// The same cell under **軟折行**, which is what the pane opens with:
/// the tail is drawn underneath instead of scrolled away, so
/// nothing typed ever leaves the page and no head is left behind.
///
/// It also covers [`table::char_at`]'s own bottom row: the hit test must
/// walk the rows `while line <= bottom`-style, including the last one, or
/// a click anywhere in it answers 「the first of its drawn lines」 — and
/// `the_caret_reads_back` says so the moment a cell of that row has two
/// of them.
#[test]
fn a_wrapped_cell_keeps_everything_typed_on_the_page() {
    let config = Config::default();
    let _ = ink(&config);
    let mut editor = editor_with("| 名 | 說明 |\n| --- | --- |\n| 甲 | 第一條 |\n");
    let mut seats = Seats::default();
    let (w, h) = (36u16, 8u16);
    for key in [' ', 't', 't', 'l', 'i'] {
        editor.on_key(Key::Char(key));
    }
    assert!(
        editor.cell_wrap(),
        "the pane opens on 軟折行: {}",
        editor.status()
    );
    let typed = "一二三四五六七八九十甲乙丙丁戊己庚辛壬癸";
    for key in typed.chars() {
        editor.on_key(Key::Char(key));
    }
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let page: String = (0..h)
        .map(|y| {
            (0..w)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    for c in typed.chars() {
        assert!(page.contains(c), "{c} is on the page:\n{page}");
    }
    assert!(
        !page.contains(yumete_core::mdtable::HEAD_MARK),
        "and nothing has scrolled off the front:\n{page}"
    );
}

/// **The column the right edge cuts wraps at the edge** under 折行: with
/// the caret in the first column, a long second column wider than what
/// is left of the window still has every character on the page.
#[test]
fn a_wrapped_column_the_edge_cuts_keeps_every_character_on_the_page() {
    let config = Config::default();
    let _ = ink(&config);
    let long = "子丑寅卯辰巳午未申酉戌亥".repeat(3) + "金木水火土";
    let mut editor = editor_with(&format!(
        "| 名 | 說明 |\n| --- | --- |\n| A | 短 |\n| B | {long} |\n"
    ));
    let mut seats = Seats::default();
    let (w, h) = (36u16, 12u16);
    for key in [' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    assert!(
        editor.cell_wrap(),
        "the pane opens on 軟折行: {}",
        editor.status()
    );
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let page: String = (0..h - 2)
        .map(|y| {
            (0..w)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    // Read back in order: a character the edge swallowed leaves a gap
    // that a per-character search would not see, since each one recurs.
    let read: String = page.chars().filter(|c| long.contains(*c)).collect();
    assert_eq!(read, long, "the cell reads back whole:\n{page}");
}

/// **`table_row_lines` cuts a tall row and opens the cursor's.** A row
/// past the cap keeps that many lines, the last ending in `…`; the row
/// under the cursor is drawn whole; and the row after the cut one is
/// still on the page.
#[test]
fn a_row_past_the_cap_is_cut_and_the_cursors_row_opens_whole() {
    let config = Config::default();
    let _ = ink(&config);
    let long = "子丑寅卯辰巳午未申酉戌亥".repeat(6) + "金木水火土";
    let mut editor = editor_with(&format!(
        "| 名 | 說明 |\n| --- | --- |\n| A | 短 |\n| B | {long} |\n| C | 尾 |\n"
    ));
    editor.set_table_row_lines(2);
    let mut seats = Seats::default();
    let (w, h) = (60u16, 12u16);
    for key in [' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    assert!(
        editor.cell_wrap(),
        "the pane opens on 軟折行: {}",
        editor.status()
    );
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut page = |editor: &Editor| -> String {
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        // The grid only: the status line cuts a long file name with `…`.
        (0..h - 2)
            .map(|y| {
                (0..w)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let cut = page(&editor);
    assert_eq!(
        editor
            .cell_position()
            .map(|(row, _)| editor.table_row_start(row)),
        Some(2),
        "on A:\n{cut}"
    );
    assert!(cut.contains('…'), "B is cut:\n{cut}");
    assert!(!cut.contains('土'), "B's last line is not drawn:\n{cut}");
    assert!(cut.contains('尾'), "C is still on the page:\n{cut}");
    editor.on_key(Key::Char('j'));
    let open = page(&editor);
    assert!(!open.contains('…'), "the cursor's row is not cut:\n{open}");
    for c in long.chars() {
        assert!(open.contains(c), "{c} is on the page:\n{open}");
    }
    assert!(open.contains('尾'), "C follows it:\n{open}");
    editor.set_table_row_lines(0);
    editor.on_key(Key::Char('k'));
    let whole = page(&editor);
    assert!(
        whole.contains('土') && !whole.contains('…'),
        "no cap, nothing cut:\n{whole}"
    );
}

/// #379, the design: 「在顶部预留一个信息栏（两行：列号+列名）。
/// 这个平常不显示，只是在下方是表格中间部分的时候显示。这样它是独立的，
/// 也就不会侵扰文本的区域了。」
///
/// The assertion that matters is not that the bar is *there* — it is that
/// the names and numbers stand over the columns **as the row below them is
/// drawn**, which is why they are placed by that row's own `Drawn` and not
/// worked out again. A bar that names one column while pointing at another
/// is worse than no bar.
#[test]
fn a_table_scrolled_past_its_head_is_given_a_bar_over_its_columns() {
    let mut source = String::from("| 地名 | 小傳 | 年代 |\n| --- | --- | --- |\n");
    for i in 0..40 {
        source.push_str(&format!("| 城{i} | 記事{i} | 年{i} |\n"));
    }
    let mut editor = editor_with(&source);
    for c in "tb".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.execute("30").unwrap();
    let buffer = render_with(&editor, &Config::default(), no_ime(), 44, 12);
    let numbers = row_text(&buffer, 0);
    let names = row_text(&buffer, 1);
    let row = row_text(&buffer, 2);
    assert!(
        names.contains("地名") && names.contains("年代"),
        "{names:?}"
    );
    assert!(
        numbers.contains('1') && numbers.contains('3'),
        "{numbers:?}"
    );

    // Each label ends where its column does, on the row under the bar.
    // The row opens with a wall of its own, so column 1 ends at the
    // *second* pipe — counted in screen cells, not in bytes.
    let mut walls = Vec::new();
    let mut at = 0u16;
    for g in yumete_cjk::graphemes(&row) {
        if g == "|" {
            walls.push(at);
        }
        at += yumete_cjk::grapheme_width(g) as u16;
    }
    assert!(walls.len() >= 2, "the row has its walls: {row:?}");
    assert_eq!(
        column_of(&numbers, "1") + 1,
        walls[1],
        "the number stands against its own wall: {numbers:?} over {row:?}"
    );
    assert_eq!(
        column_of(&names, "地名") + yumete_cjk::str_width("地名") as u16,
        walls[1],
        "and so does the name: {names:?} over {row:?}"
    );
}

/// The bar is the table's own top two rows brought up the page: the ruler
/// above, the names under it, exactly as they stand when the head is in
/// view — not the other way round.
#[test]
fn the_bar_is_ordered_the_way_the_table_top_is() {
    let mut source = String::from("| 地名 | 年代 |\n| --- | --- |\n");
    for i in 0..40 {
        source.push_str(&format!("| 城{i} | 年{i} |\n"));
    }
    let mut editor = editor_with(&source);
    for c in "tf".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.execute("36").unwrap();
    let buffer = render_with(&editor, &Config::default(), no_ime(), 44, 12);
    let (upper, lower) = (row_text(&buffer, 0), row_text(&buffer, 1));
    assert!(
        upper.contains('1') && !upper.contains("地名"),
        "numbers above: {upper:?}"
    );
    assert!(lower.contains("地名"), "names under them: {lower:?}");
}

/// **Not while the head is in view.** Entering a long table puts the
/// cursor a few rows below its head, and a bar naming columns that are
/// named two rows above it is two rows spent saying nothing.
#[test]
fn a_table_whose_head_is_still_in_view_is_given_no_bar() {
    let mut source = String::from("| 地名 | 小傳 | 年代 |\n| --- | --- | --- |\n");
    for i in 0..40 {
        source.push_str(&format!("| 城{i} | 記事{i} | 年{i} |\n"));
    }
    let mut editor = editor_with(&source);
    for c in "tb".chars() {
        editor.on_key(Key::Char(c));
    }
    // Three rows into a forty-row table, with the page thirty tall: the
    // head is right there.
    editor.set_page(30, 100);
    editor.execute("5").unwrap();
    assert!(
        !editor.table_head_is_off_the_page(0),
        "the head is on the page, so no bar"
    );
    // …and once the cursor is further down than the page is tall, it
    // cannot be, whatever the scroll did.
    editor.execute("36").unwrap();
    assert!(editor.table_head_is_off_the_page(0), "now it cannot be");
}

/// 平常不显示: a table the page can show whole has its own head in view, so
/// two rows spent repeating it would be two rows wasted.
#[test]
fn a_table_that_fits_is_given_no_bar() {
    let mut editor = editor_with("前文\n\n| 地名 | 年代 |\n| --- | --- |\n| 洛陽 | 春秋 |\n");
    for c in "tb".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.execute("5").unwrap();
    assert!(!editor.table_head_is_off_the_page(0), "its head is in view");
    let buffer = render_with(&editor, &Config::default(), no_ime(), 44, 12);
    assert!(
        row_text(&buffer, 0).contains("前文"),
        "the page starts at the file: {:?}",
        row_text(&buffer, 0)
    );
}

/// **A row never opens the panel unasked** — at any level, `tt` included,
/// and `tf` and `tb` behave alike: a floating panel nobody asked for is in
/// the way wherever it is.
///
/// Not even `tt`, though the panel is how a folded cell is read whole and
/// there is no prose to disturb: `␣i` asks for it, and
/// `:instant-info record` is how to have it always.
///
/// Warning: on a prose page the **cost** is the reason: the panel takes a
/// fifth of the width, so the paragraphs above and below would rewrap the
/// moment it appears, and scrolling past a table would make the page jump.
///
/// And `t i` outranks all of it either way: what the reader asked for is
/// not something a change of level may quietly undo.
#[test]
fn the_panel_opens_only_in_the_pane_and_never_unasked_on_a_page() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃";
    let source = format!("| 地名 | 備註 |\n| --- | --- |\n| 洛陽 | {long} |");
    // Warning: 表格組是 `空格 t`（`t` 是 till）。
    let at = |level: &str| {
        let mut editor = editor_with(&source);
        for key in ['j', 'j', ' '] {
            editor.on_key(Key::Char(key));
        }
        for c in level.chars() {
            editor.on_key(Key::Char(c));
        }
        editor
    };
    assert!(!at("to").detail_visible(), "源碼 leaves it shut");
    assert!(!at("tb").detail_visible(), "基本 leaves it shut");
    assert!(
        !at("tf").detail_visible(),
        "全 too — it is still a page of prose"
    );
    assert!(
        !at("tt").detail_visible(),
        "and the window, since 2026-10-20"
    );

    // Asked for, it opens at 基本 too…
    let mut editor = at("tb");
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('t'));
    editor.on_key(Key::Char('i'));
    assert!(editor.detail_visible(), "{}", editor.status());
    // …and the answer travels: walking up to 全 and back does not undo it.
    for c in "tftb".chars() {
        editor.on_key(Key::Char(c));
    }
    assert!(
        editor.detail_visible(),
        "the reader's answer outlives the level"
    );

    // The other way round: asked for at 全 and it opens there, which is
    // the whole of what 「按 ti 自己打开」 buys.
    let mut editor = at("tf");
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('t'));
    editor.on_key(Key::Char('i'));
    assert!(editor.detail_visible(), "{}", editor.status());
    // …and in the window it is the reader's to **open**, since the window
    // does not open it for them.
    let mut editor = at("tt");
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('t'));
    editor.on_key(Key::Char('i'));
    assert!(editor.detail_visible(), "{}", editor.status());
}

/// #379: 基本 numbers the columns too.    /// #379: 基本 numbers the columns too.
///
/// 基本's own law — it may add marks but never hide a character — allows
/// it, because a strip above the table adds a row and hides nothing. 源碼
/// gets none: there the file is drawn as it is written.
#[test]
fn 基本_numbers_the_columns_and_源碼_does_not() {
    let strip = |level: &str| -> String {
        let mut editor = editor_with("ch\t錐\nlongcode\t蜘\n");
        editor.on_key(Key::Char(' '));
        for c in level.chars() {
            editor.on_key(Key::Char(c));
        }
        let buffer = render_with(&editor, &Config::default(), no_ime(), 40, 8);
        row_text(&buffer, 0).trim_end().to_string()
    };
    // The numbers stand over their columns, so they are the row's whole
    // content — nothing of the file is on it.
    let basic = strip("tb");
    assert!(
        basic.contains('1') && basic.contains('2'),
        "基本: {basic:?}"
    );
    assert!(
        !basic.contains("ch"),
        "and it is not the table's first row: {basic:?}"
    );
    // **`t f` 併進了 `t b`**，所以「基本數得和全一樣」這句沒有第二邊可比。
    // 剩下的那一句纔是這一條的名字：源碼不數。
    let source = strip("to");
    assert!(source.contains("ch"), "源碼 starts at the file: {source:?}");
}

/// #378 on the drawn frame: a TSV read as a table squares its columns up
/// the way a Markdown table does, and the tab in it is a wall — one cell,
/// like a pipe — rather than a stop.
///
/// On the frame because the run list has lied once already (#374): it said
/// the columns lined up while ratatui was giving the tab no cell at all.
#[test]
fn a_delimited_table_squares_its_columns_up_like_a_pipe_one() {
    let mut editor = editor_with("ch\t錐\nlongcode\t蜘\nbk\t裘\n");
    for c in " tb".chars() {
        editor.on_key(Key::Char(c));
    }
    let buffer = render_with(&editor, &Config::default(), no_ime(), 40, 6);
    // Row 0 is the strip that numbers the columns; the rows follow it.
    let at: Vec<u16> = ["錐", "蜘", "裘"]
        .iter()
        .enumerate()
        .map(|(y, ch)| column_of(&row_text(&buffer, y as u16 + 1), ch))
        .collect();
    assert_eq!(at[0], at[1], "ch and longcode reach one column: {at:?}");
    assert_eq!(at[1], at[2], "and bk with them: {at:?}");
    // The wall is one cell, so the widest code is followed by exactly one
    // before its character — a tab advanced to a stop would be more.
    let row = row_text(&buffer, 2);
    let gutter = column_of(&row, "l");
    assert_eq!(at[1] - gutter, "longcode".len() as u16 + 1, "{row:?}");
}

/// #374, on the **drawn frame** rather than on the run list: a 碼表 lines
/// its characters up in one column whatever the code before them is.
///
/// The run list said so all along and the page still did not, because the
/// tab kept its cell in every width the editor asks and lost it in
/// ratatui: `unicode-width` answers `None` for a control character, so the
/// row came out one cell short of the column the caret was told it stood
/// in. Only a rendered frame catches that.
#[test]
fn a_code_table_puts_every_character_in_the_same_column() {
    let editor = editor_with("ch\t錐\nbkd\t蜘\nfvtf\t裘\n");
    let buffer = render_with(&editor, &Config::default(), no_ime(), 40, 6);
    let at: Vec<u16> = ["錐", "蜘", "裘"]
        .iter()
        .enumerate()
        .map(|(y, ch)| column_of(&row_text(&buffer, y as u16), ch))
        .collect();
    assert_eq!(at[0], at[1], "two letters and three reach the same stop");
    assert_eq!(
        at[1], at[2],
        "and four, which needs a whole stop of its own"
    );
    // The stop is eight, and the gutter is furniture in front of it.
    let gutter = column_of(&row_text(&buffer, 0), "c");
    assert_eq!(at[0] - gutter, 8, "{:?}", row_text(&buffer, 0));
}

/// One rendered row, as the reader sees it.
///
/// A wide glyph occupies two cells and ratatui blanks the second, so the
/// row is walked by display width rather than by cell.
/// #283. The panel's shape follows what it **holds**, not whether the
/// table has taken the window — a note's four-line strip along the bottom
/// would show a five-column row's two fields with no sign there are more.
#[test]
fn a_row_panel_goes_down_the_right_in_prose_too() {
    let mut editor = editor_with(
        "一段話。\n\n| A | B | C | D | E |\n| --- | --- | --- | --- | --- |\n| 1 | 2 | 3 | 4 | 5 |",
    );
    // `t i`, because a table on a page of prose does not open the panel
    // by itself any more (#495) — what is under test here is its *shape*
    // once it is open.
    for key in ['4', 'j', ' ', 't', 'b', ' ', 't', 'i'] {
        editor.on_key(Key::Char(key));
    }
    let config = Config::default();
    let frame = render(&editor, &config, 76, 24);
    let page: String = (0..24)
        .map(|y| row_text(&frame, y))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(page.contains(" 5 E"), "every field is there:\n{page}");
}

/// #283: in the window an over-wide cell is cut at 32 cells, and the
/// folded part must still be readable.
///
/// Three answers, and this is all three: the cut is marked, `t w` lifts
/// the cap, and the cell **being typed in** is drawn whole.
///
/// Not the caret's cell in Normal: that would make the column widths
/// jump, unlike the prose page. Normal has three ways to read a cut cell
/// and no moving columns: the panel down the right has it whole, `i`
/// opens it in place, and `t w` opens every one.
#[test]
fn the_grid_marks_a_cut_cell_t_w_lifts_the_cap_and_the_caret_reads_whole() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃";
    let mut editor = editor_with(&format!(
        "| 地名 | 備註 |\n| --- | --- |\n| 洛陽 | {long} |"
    ));
    for key in ['j', 'j', ' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    assert!(editor.grid_has_the_pane(), "{}", editor.status());
    // **One turn of the ring to the cap**: the pane opens on
    // 軟折行, and 摺起 is the stop after it.
    let ring = |editor: &mut Editor| {
        for key in [' ', 't', 'w'] {
            editor.on_key(Key::Char(key));
        }
    };
    ring(&mut editor);
    let config = Config::default();
    // **The grid, not the window**: the panel down the right is showing
    // the same cell whole, which is its job, and reading the two together
    // would let the panel answer for the grid.
    let page_at = |editor: &Editor, wide: u16| -> String {
        let frame = render(editor, &config, wide, 10);
        (0..10)
            .map(|y| grid_half(&frame, y))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let page = |editor: &Editor| page_at(editor, 120);
    // **A window the capped table just fills**, so there is no spare width
    // for the cut column to be given back (`table::share_spare`): the two
    // columns and their walls are 38 cells, the gutter is three and the
    // scrollbar takes one.
    let tight = |editor: &Editor| page_at(editor, 42);

    // The caret is in 地名, so 備註 is cut — and says so.
    let folded = tight(&editor);
    assert!(
        !folded.contains("玄黃"),
        "the tail is off the grid:\n{folded}"
    );
    assert!(
        folded.contains(&format!("{} >", "甲乙丙丁戊己庚辛壬癸子丑寅卯辰")),
        "and a mark stands where it stopped:\n{folded}"
    );

    // One more turn — 全文, every character of it on the grid.
    ring(&mut editor);
    let whole = page(&editor);
    assert!(whole.contains(long), "every character of it:\n{whole}");
    assert!(!whole.contains('>'), "and nothing left to unfold:\n{whole}");

    // Folded again, and walked into: in Normal the grid does not move.
    // **A column that rewrote itself on every `l`** is what this costs
    // otherwise — the key means「next cell」and the whole table shifted
    // sideways to answer it.
    // Round to 軟折行 and on to 摺起 again, then walk into the cut cell.
    ring(&mut editor);
    ring(&mut editor);
    editor.on_key(Key::Char('l'));
    assert_eq!(editor.cell_position().map(|(_, c)| c), Some(1));
    let stood_in = tight(&editor);
    assert!(
        !stood_in.contains("玄黃"),
        "standing in it does not open it:\n{stood_in}"
    );
    // The grid itself, not the two rows at the foot: the hint and the
    // position readout name the cell the caret is in, and it moved.
    //
    // **The seams come off both pages first.** The cell mark lives in them
    // and moves with the caret — that is what it is for — so comparing
    // them byte for byte would assert the opposite of #407. What is being
    // asserted is that the **columns** did not move: a folded column that
    // re-laid itself out on every `l` is the thing this test is for.
    let grid = |page: &str| {
        page.lines()
            .take(8)
            .map(|l| {
                l.chars()
                    .map(|c| match ('\u{2500}'..='\u{259f}').contains(&c) {
                        true => ' ',
                        false => c,
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(
        grid(&stood_in),
        grid(&folded),
        "and the grid is exactly as it was"
    );

    // …and it is still readable, three ways. The panel down the right has
    // it whole — asked for with `␣i`.
    for key in [' ', 'i'] {
        editor.on_key(Key::Char(key));
    }
    let frame = render(&editor, &config, 120, 10);
    let whole_page: String = (0..10)
        .map(|y| row_text(&frame, y))
        .collect::<Vec<_>>()
        .join("");
    assert!(
        long.chars().all(|c| whole_page.contains(c)),
        "the panel is showing it:\n{whole_page}"
    );
    // Typing in it opens it in place, the way it does in prose.
    editor.on_key(Key::Char('i'));
    let typing = page(&editor);
    assert!(
        typing.contains(long),
        "the cell being typed in is whole:\n{typing}"
    );
}

/// **Under 摺起 and 折行 the cap rises with the window**: a table that fits
/// the window at its capped widths gives the spare width back to the
/// columns the cap cut, never past a column's widest cell; a window too
/// narrow for the capped table is drawn exactly as the cap alone draws it.
#[test]
fn the_capped_grid_gives_a_wide_windows_spare_width_to_the_cut_columns() {
    let note = "A harbour town on seven hills with yellow trams and tiled walls";
    let place = "Rua Augusta 100 near the river and the square";
    let mut editor = editor_with(&format!(
        "| id | note | place |\n| --- | --- | --- |\n| 1 | {note} | {place} |\n| 2 | short | near |"
    ));
    for key in ['j', 'j', ' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    assert!(editor.grid_has_the_pane(), "{}", editor.status());
    let config = Config::default();
    let row = |editor: &Editor, wide: u16| -> String {
        let frame = render(editor, &config, wide, 10);
        (0..10)
            .map(|y| grid_half(&frame, y))
            .find(|line| line.contains("A harbour"))
            .unwrap_or_else(|| panic!("the row is on the page at {wide}"))
    };
    // 折行: too narrow for the capped table, the note wraps at the cap;
    // room for everything, it is one row and the record one line tall.
    let lines = |editor: &Editor, wide: u16| -> Vec<String> {
        let frame = render(editor, &config, wide, 10);
        (0..10).map(|y| grid_half(&frame, y)).collect()
    };
    let narrow = lines(&editor, 60);
    let first = narrow
        .iter()
        .find(|l| l.contains("A harbour"))
        .expect("the row is on the page");
    assert!(
        first.contains("A harbour town on seven hills "),
        "wrapped at the cap:\n{}",
        narrow.join("\n")
    );
    assert!(
        !first.contains("with"),
        "and no wider:\n{}",
        narrow.join("\n")
    );
    let wide = lines(&editor, 200);
    let at = wide
        .iter()
        .position(|l| l.contains("A harbour"))
        .expect("the row is on the page");
    assert!(
        wide[at].contains(&format!("{note}┆{place}┆")),
        "whole on one row:\n{}",
        wide.join("\n")
    );
    assert!(
        wide[at + 1].contains("short"),
        "the next record right under it:\n{}",
        wide.join("\n")
    );
    for key in [' ', 't', 'w'] {
        editor.on_key(Key::Char(key));
    }
    let cut_at = |text: &str, n: usize| format!("{}>", text.chars().take(n).collect::<String>());

    // Too narrow for the capped table: the cap alone.
    let narrow = row(&editor, 60);
    assert!(
        narrow.contains(&cut_at(note, 31)),
        "cut at the cap:\n{narrow}"
    );

    // Room for everything: every column at its widest cell and no wider.
    let wide = row(&editor, 200);
    assert!(
        wide.contains(&format!("{note}┆{place}┆")),
        "whole, and no wider:\n{wide}"
    );
    assert!(!wide.contains('>'), "nothing left cut:\n{wide}");

    // Between the two: 100 cells less a gutter of three and the scrollbar's
    // one leave 96, and the capped table takes 70 of them (`id` 3, two cut
    // columns at 32, three walls). Of the 26 over, the place needs 13 and is
    // given all 13, and the note has the other 13 — so the table reaches the
    // right edge.
    let between = row(&editor, 100);
    assert!(
        between.contains(&cut_at(note, 44)),
        "the note is given the rest:\n{between}"
    );
    assert!(
        between.contains(&format!("{place}┆")),
        "the place needs less and has it all:\n{between}"
    );
    assert_eq!(
        yumete_cjk::str_width(between.trim_end()),
        99,
        "the table fills the window up to its scrollbar:\n{between}"
    );
}

/// **`j` in a wrapped cell lands where the next drawn row starts**, at
/// every window width: the grid tells the editor how wide it drew each
/// column, and both cut the cell's rows with one breaker, between words.
#[test]
fn j_in_a_wrapped_cell_lands_where_the_grid_drew_the_next_row() {
    let note = "A harbour town on seven hills with yellow trams and tiled walls along the river";
    let source = format!("| id | note |\n| --- | --- |\n| 1 | {note} |\n| 2 | short |");
    let config = Config::default();
    for wide in [40u16, 60, 100] {
        let mut editor = editor_with(&source);
        for key in ['j', 'j', ' ', 't', 't', 'l'] {
            editor.on_key(Key::Char(key));
        }
        assert!(editor.grid_has_the_pane(), "{}", editor.status());
        assert_eq!(
            editor.cell_position().map(|(_, c)| c),
            Some(1),
            "in the note"
        );
        editor.on_key(Key::Enter);
        // The note's drawn rows, read off the frame: its column of every
        // line from the record's first down to the next record.
        let frame = render(&editor, &config, wide, 14);
        let page: Vec<String> = (0..14).map(|y| grid_half(&frame, y)).collect();
        let first = page
            .iter()
            .position(|l| l.contains("A harbour"))
            .expect("on the page");
        let drawn: Vec<String> = page[first..]
            .iter()
            .take_while(|l| !l.contains("short"))
            .filter_map(|l| l.rsplit('┆').nth(1).map(|c| c.trim().to_string()))
            .filter(|c| !c.is_empty())
            .collect();
        let whole = page.join("\n");
        // Wrapped only while the window cannot hold it: the spare width goes
        // to the wrapped column.
        assert_eq!(
            drawn.len() > 1,
            wide < 100,
            "{wide}: {} rows:\n{whole}",
            drawn.len()
        );
        let into = |editor: &Editor| -> String {
            let (line, cell) = editor.cell_position().expect("in a cell");
            let (a, b) = editor.cell_span(line, cell).expect("a cell");
            let start = editor.value_span(a, b).0;
            note.chars().skip(editor.cursor() - start).collect()
        };
        for row in &drawn[1..] {
            editor.on_key(Key::Char('j'));
            assert!(
                into(&editor).starts_with(row.as_str()),
                "{wide}: `j` onto 「{row}」:\n{whole}"
            );
        }
        editor.on_key(Key::Char('j'));
        assert_eq!(editor.cell_position().map(|(_, c)| c), Some(1), "{wide}");
        assert!(
            editor.grapheme_at_cursor().is_some_and(|g| g == "s"),
            "{wide}: out of the cell after its last drawn row ({} rows):\n{whole}",
            drawn.len()
        );
    }
}

/// 格內軟折行: every over-long cell soft-wraps into the empty rows under
/// it. The grid can do this and the prose page cannot: it owns its own
/// layout, so a row is as tall as its tallest cell and the rows under it
/// move down.
///
/// **It is what the pane opens with** (wrap, then folded, then full), and
/// `␣t w` turns the ring on from there — so this test walks wrapped
/// first, cut second.
#[test]
fn the_grid_opens_wrapped_and_one_turn_of_the_ring_cuts_the_rows_back() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃";
    let mut editor = editor_with(&format!(
        "| 地名 | 備註 |\n| --- | --- |\n| 洛陽 | {long} |\n| 長安 | 短 |"
    ));
    for key in ['j', 'j', ' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    let config = Config::default();
    // **A window the capped table just fills** (two columns and their
    // walls are 38 cells, the gutter three), so no spare width is there to
    // widen the cut column out of wrapping or folding (`table::share_spare`).
    let page = |editor: &Editor| -> Vec<String> {
        let frame = render(editor, &config, 41, 12);
        (0..12).map(|y| grid_half(&frame, y)).collect()
    };

    let row_of = |page: &[String], needle: &str| {
        page.iter()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle} is on the page: {page:?}"))
    };

    // As it opens: the tail is drawn underneath, in its own column.
    let wrapped = page(&editor);
    assert!(
        !wrapped.iter().any(|line| line.contains('>')),
        "nothing is cut any more:\n{}",
        wrapped.join("\n")
    );
    assert!(
        wrapped.iter().any(|line| line.contains("玄黃")),
        "every character of the cell is on the page:\n{}",
        wrapped.join("\n")
    );
    let below = row_of(&wrapped, "長安");
    assert!(
        below > row_of(&wrapped, "洛陽") + 1,
        "and the row under it has moved down:\n{}",
        wrapped.join("\n")
    );
    // The row is numbered once: the lines under it are the same row.
    let carried = &wrapped[row_of(&wrapped, "洛陽") + 1];
    assert!(
        carried
            .trim_start()
            .starts_with(|c: char| !c.is_ascii_digit()),
        "no second row number on the wrapped line: {carried:?}"
    );

    // One `␣t w`: 摺起 — one row each again, and the tail behind a `>`.
    for key in [' ', 't', 'w'] {
        editor.on_key(Key::Char(key));
    }
    let folded = page(&editor);
    assert_eq!(
        row_of(&folded, "長安"),
        row_of(&folded, "洛陽") + 1,
        "one row each:\n{}",
        folded.join("\n")
    );
    assert!(
        folded.iter().any(|line| line.contains('>')),
        "and the tail is off the grid behind a mark:\n{}",
        folded.join("\n")
    );
}

/// The other half of the same complaint: 「信息面板也没有换行功能来显示这个
/// 单元格的全部信息」. The panel is what the grid's cap points *at*, so a
/// panel that cuts the value at its own edge leaves the reader nowhere to
/// go at all.
#[test]
fn the_detail_panel_wraps_a_value_too_long_for_its_width() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃";
    let mut editor = editor_with(&format!(
        "| 地名 | 備註 |\n| --- | --- |\n| 洛陽 | {long} |"
    ));
    for key in ['j', 'j', ' ', 't', 't'] {
        editor.on_key(Key::Char(key));
    }
    // **Asked for.** Nobody's panel opens unasked, so the reader presses
    // `␣i` — the key for reading a cell whole.
    for key in [' ', 'i'] {
        editor.on_key(Key::Char(key));
    }
    let config = Config::default();
    let frame = render(&editor, &config, 120, 12);
    let page: String = (0..12)
        .map(|y| row_text(&frame, y))
        .collect::<Vec<_>>()
        .join("\n");
    // The caret is in 地名, so the grid has cut 備註 — the last character
    // of it can only be on the page because the panel wrapped to it.
    assert!(
        page.contains('黃'),
        "the tail is readable in the panel:\n{page}"
    );
}

/// #283. The ruler and the names stop at the same column the rows do:
/// all break on 「does this column start inside the window」, not 「does
/// the whole column fit」. The 32-cell cap keeps most columns well inside
/// the window; `t w` makes a column wider than the room left over the
/// ordinary case — and the column a mismatch would behead is the one the
/// reader has just asked to see whole.
#[test]
fn the_ruler_and_the_names_stop_where_the_rows_stop() {
    let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃宇宙洪荒日月盈昃";
    let mut editor = editor_with(&format!(
        "| 地名 | 小傳 |\n| --- | --- |\n| 洛陽 | {long} |"
    ));
    for key in ['j', 'j', 't', 't', 't', 'w'] {
        editor.on_key(Key::Char(key));
    }
    let config = Config::default();
    // The grid alone: the panel down the right names every field, so
    // reading the two together would let the panel answer for the ruler.
    let frame = render(&editor, &config, 96, 10);
    let grid: Vec<String> = (0..10).map(|y| grid_half(&frame, y)).collect();
    let heading = grid
        .iter()
        .position(|row| row.contains("地名"))
        .unwrap_or_else(|| panic!("a heading row:\n{}", grid.join("\n")));
    assert!(
        grid[heading].contains("小傳"),
        "the second column keeps its name:\n{}",
        grid.join("\n")
    );
    assert!(
        grid[heading - 1].contains('2'),
        "and its number:\n{}",
        grid.join("\n")
    );
}

/// Which screen row holds `needle`.
///
/// **Not a number written down.** How many screen rows a file line is
/// drawn at depends on what else the page puts above it — a reading, a row
/// of air, and (#379) the strip that numbers a table's columns at 基本
/// as well as at 全. A test that says 「row 3 is the fourth line of the
/// file」 breaks whenever the strip moves a level, which is a test failing
/// for something it is not about.
fn row_holding(buffer: &ratatui::buffer::Buffer, needle: &str) -> u16 {
    (0..buffer.area.height)
        .find(|&y| row_text(buffer, y).contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} is on the page"))
}

/// The same, for the **last** time `needle` appears.
fn last_column_of(text: &str, needle: &str) -> u16 {
    let at = text
        .rfind(needle)
        .unwrap_or_else(|| panic!("{needle:?} is on the page: {text:?}"));
    yumete_cjk::str_width(&text[..at]) as u16
}

#[test]
fn vims_half_page_walks_down_a_markdown_table() {
    let mut text = String::from("A line before the table, as on the keymap-actions page.\n\n| name | what |\n| --- | --- |\n");
    for i in 0..150 {
        // Wider than the window: as text each row wraps, while the grid
        // draws it as one.
        text.push_str(&format!(
            "| row{i} | {} |\n",
            "a long cell of text ".repeat(6)
        ));
    }
    let (mut editor, _path) = editor_on_disk("t.md", &text);
    editor.execute(":keymap vim").unwrap();
    // The table drawn as a grid, as the factory render level draws it.
    editor.set_render(yumete_core::editor::Render::Full);
    let config = Config::default();
    crate::theme::settle(&config, None);
    let (w, h) = (80u16, 24u16);
    editor.set_wrap_width((w as usize).saturating_sub(gutter_in(
        w as usize,
        editor.current_buffer().line_count(),
        config.editor.line_numbers,
        false,
    )));
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut seats = Seats::default();
    let mut seen = Vec::new();
    for _ in 0..7 {
        terminal
            .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        editor.on_key(yumete_core::input::Key::Ctrl('d'));
        seen.push(editor.cursor_line());
    }
    assert!(
        seen.windows(2).all(|w| w[1] > w[0]),
        "each C-d goes further down: {seen:?}"
    );
}

/// **Every `j` and every `k`, checked against the frame it drew.**
///
/// A handful of steps is not enough: at row 40 the grid could still draw
/// record 7's text in the first cell, and `k` could walk 7 → 1 → 6 → 5 → ….
/// Neither is visible in a frame or two — they need the whole walk.
///
/// So this one presses every key of the walk and reads the page back after
/// each press, holding three invariants: the gutter's numbers are
/// consecutive from the top of the page down, every drawn record is the
/// record its number says, and one press moves exactly one row.
#[test]
fn every_step_of_a_grid_walk_draws_the_row_it_says() {
    let dir = std::env::temp_dir().join(format!("yumete-walk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Forty records, one of them written over two lines, with the break at
    // row 7 — the shape that goes wrong at row 40.
    let mut text = String::from("c1,c2,c3\n");
    for i in 1..=40 {
        match i {
            7 => text.push_str("r7a,\"line one\nline two\",r7c\n"),
            _ => text.push_str(&format!("r{i}a,r{i}b,r{i}c\n")),
        }
    }
    let csv = dir.join("walk.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    assert!(editor.enter_table(), "{}", editor.status());
    let config = Config::default();
    crate::theme::settle(&config, None);
    let mut terminal = Terminal::new(TestBackend::new(60, 10)).unwrap();
    let mut seats = Seats::default();
    let ime = no_ime();

    // What the page says: (row number, the first field drawn in it).
    let read = |terminal: &mut Terminal<TestBackend>,
                editor: &Editor,
                seats: &mut Seats|
     -> Vec<(usize, String)> {
        terminal
            .draw(|frame| draw(frame, editor, &config, ime, seats, None))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..buffer.area.height)
            .filter_map(|y| {
                let row = row_text(&buffer, y);
                // **A seam is `┆` or the cell mark standing in its place.**
                // The two 金 edges — thick golden left and right borders,
                // not dashed — replace whatever glyph the seam held (#407),
                // and the left one of the first column stands in
                // the gutter — so a reader that knows only `┆` loses
                // exactly the row the caret is on, every time.
                // Box drawing **and** the block elements: the grid's own
                // rule is `┆`, the active cell's is `│`, and
                // the hair that marks a cell from inside is an eighth
                // block. All three stand in a seam.
                let seam = |c: char| ('\u{2500}'..='\u{259f}').contains(&c);
                // A data row has seams in it. The column-number band above
                // the header has none, and must not be read as a row.
                if !row.contains(seam) {
                    return None;
                }
                let row = row.trim_start();
                let digits: String = row.chars().take_while(|c| c.is_ascii_digit()).collect();
                let n: usize = digits.parse().ok()?;
                let first = row[digits.len()..]
                    .trim_start_matches(|c: char| c == ' ' || seam(c))
                    .split(seam)
                    .next()?
                    .trim()
                    .to_string();
                Some((n, first))
            })
            .collect()
    };
    // Record *n*'s first field, which is what row *n* must draw.
    let expect = |n: usize| format!("r{n}a");

    let walk = |terminal: &mut Terminal<TestBackend>,
                editor: &mut Editor,
                seats: &mut Seats,
                key: char,
                steps: usize,
                way: &str| {
        let mut was = editor.table_row_number();
        for step in 0..steps {
            editor.on_key(Key::Char(key));
            let now = editor.table_row_number();
            // **One press, one row** — a broken `k` goes
            // 7 → 1 → 6.
            let moved = now.abs_diff(was);
            assert!(
                moved <= 1,
                "{way} step {step}: row {was} → {now}, which is {moved} rows for one press"
            );
            let page = read(terminal, editor, seats);
            for &(n, ref first) in &page {
                assert_eq!(
                    *first,
                    expect(n),
                    "{way} step {step}: row {n} drew {first:?}\\n{page:?}"
                );
            }
            // The numbers down the page are consecutive.
            for pair in page.windows(2) {
                assert_eq!(
                    pair[1].0,
                    pair[0].0 + 1,
                    "{way} step {step}: {} then {}\\n{page:?}",
                    pair[0].0,
                    pair[1].0
                );
            }
            was = now;
        }
    };

    for c in "gg".chars() {
        editor.on_key(Key::Char(c));
    }
    assert_eq!(editor.table_row_number(), 1);
    walk(&mut terminal, &mut editor, &mut seats, 'j', 45, "down");
    assert_eq!(editor.table_row_number(), 40, "`j` reached the last record");
    walk(&mut terminal, &mut editor, &mut seats, 'k', 45, "up");
    assert_eq!(editor.table_row_number(), 1, "`k` came back to the first");
}

/// **The page starts at a record, never inside one.**
///
/// A multi-line record on the **first** line never tests this:
/// `viewport.top` is 0 there and the scroll is never taken at all. Put one
/// at record 7 and press `j` until it reaches the top of the window —
/// `viewport.top` must not land on its continuation line, or every row
/// from there is read from the middle of a record, and `line two of
/// seven"` is drawn as **column 1**.
///
/// This test is in this crate because the viewport is: the core-side tests
/// for the same fix pass with the viewport's normalisation taken out.
#[test]
fn the_grid_never_starts_a_page_inside_a_record() {
    let dir = std::env::temp_dir().join(format!("yumete-grid-scroll-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("c1,c2,c3,c4,c5,c6\n");
    for i in 1..=10 {
        match i {
            7 => text.push_str("r7a,r7b,r7c,r7d,\"line one\nline two\",r7f\n"),
            _ => text.push_str(&format!("r{i}a,r{i}b,r{i}c,r{i}d,r{i}e,r{i}f\n")),
        }
    }
    let csv = dir.join("seven.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    assert!(editor.enter_table(), "{}", editor.status());
    let config = Config::default();

    // **One `Seats` across every frame, as the event loop has.** The
    // viewport is what carries the scroll, and a fresh one per frame starts
    // at the top — which is why a test built on `render` could not reach
    // this state and passed with the fix taken out.
    crate::theme::settle(&config, None);
    let mut terminal = Terminal::new(TestBackend::new(72, 8)).unwrap();
    let mut seats = Seats::default();
    let ime = no_ime();
    let frame_now = |terminal: &mut Terminal<TestBackend>, editor: &Editor, seats: &mut Seats| {
        terminal
            .draw(|frame| draw(frame, editor, &config, ime, seats, None))
            .unwrap();
        terminal.backend().buffer().clone()
    };

    // Walk down past the multi-line record in a window too short to hold
    // the whole table, so the page has to scroll over it.
    for nth in 0..12 {
        let buffer = frame_now(&mut terminal, &editor, &mut seats);
        // The caret's row has the two 金 edges where its seams were
        // (#407), so the grid's own spelling is put back before it is
        // read — otherwise every check below quietly skips that one row.
        let rows: Vec<String> = (0..buffer.area.height)
            .map(|y| {
                row_text(&buffer, y).replace(
                    ['\u{2502}', '\u{2590}', '\u{258c}', '\u{2595}', '\u{258f}'],
                    "┆",
                )
            })
            .collect();
        // Record 7 appears on the page once. Read from the middle of
        // itself it would be drawn a second time, as a row of its own.
        //
        // `r7a┆` is the grid's own spelling — the detail panel down the
        // right prints the same field with spaces around it, and counting
        // that would test the assertion rather than the code.
        let sevens = rows.iter().filter(|r| r.contains("r7a┆")).count();
        assert!(
            sevens <= 1,
            "step {nth}: record 7 drawn twice:\n{}",
            rows.join("\n")
        );
        for row in &rows {
            // A row read from the middle of a record puts the cell's second
            // written line where the record's first field belongs — so it
            // shows up with no `r_a` beside it and no `line one` above it.
            let continues = row.contains("line two") && !row.contains("line one");
            let in_place = row.trim_start().starts_with('┆') || row.trim_start().starts_with('r');
            assert!(
                !continues || in_place,
                "step {nth}: a page began inside a record:\n{}",
                rows.join("\n")
            );
        }
        editor.on_key(Key::Char('j'));
    }
}

/// A directory holding a division table, its schema, and the CSV's path.
fn a_table_file(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("yumete-grid-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "division.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids_y"}, {"name": "note"}]}}]}"#,
    )
    .unwrap();
    let csv = dir.join("division.csv");
    std::fs::write(
        &csv,
        "char,ids_y,note\n一,⿰木目,x\n齾,⿰⿱⿰木目金,longer\n三,土,\n",
    )
    .unwrap();
    (dir, csv)
}

#[test]
fn the_caret_moves_inside_a_cell_not_only_between_cells() {
    let (dir, csv) = a_table_file("caret");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor.execute("2").unwrap();
    // One cell along at the top layer, then down into it: there is no
    // caret up there to measure.
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Enter);

    let caret = |e: &Editor, c: &Config| render_caret(e, c, 60, 10).1.unwrap().x;
    let at_start = caret(&editor, &config);

    // Inside the cell, the caret has to move with the cursor — pinned to
    // the cell's first 字 it would say the cursor had not moved at all.
    editor.on_key(Key::Char('l'));
    let one = caret(&editor, &config);
    assert_eq!(one, at_start + 2, "one 漢字 further along the cell");
    editor.on_key(Key::Char('l'));
    assert_eq!(caret(&editor, &config), at_start + 4);
    editor.on_key(Key::Char('h'));
    assert_eq!(caret(&editor, &config), one, "and back");

    // The same in Insert, where it decides where the next 字 lands. `Esc`
    // comes back up to the cells, where `i` is the cell's own door
    // (the layers are `Enter`/`Esc`).
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('i'));
    assert_eq!(caret(&editor, &config), at_start, "`i` is the cell's start");
    editor.on_key(Key::Right);
    assert_eq!(caret(&editor, &config), at_start + 2);

    std::fs::remove_dir_all(&dir).ok();
}

/// **A line break the writer typed inside a cell is a place to walk to**:
/// `l` in NOR goes past the LF symbol (hard wrap) in the cell.
///
/// Read off the page and not off the editor, because two answers have to
/// agree for the key to be worth pressing: the caret's file position, and
/// the glyph the page draws it on. A quoted field is the only kind that
/// can hold a break at all, and the quotes are off the page.
#[test]
fn the_caret_walks_a_cells_own_lines_and_is_drawn_on_the_character_it_is_on() {
    let (dir, csv) = a_table_file("break");
    std::fs::write(&csv, "char,ids_y,note\n一,\"頭一行\n第二行\",x\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor.execute("2").unwrap();
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Enter);

    let on = |e: &Editor, c: &Config| {
        let (buffer, at) = render_caret(e, c, 60, 10);
        let at = at.expect("a caret in the cell");
        (buffer[(at.x, at.y)].symbol().to_string(), at)
    };
    let (glyph, first) = on(&editor, &config);
    assert_eq!(
        glyph, "頭",
        "the caret is drawn on the cell's first character"
    );
    for want in ["一", "行"] {
        editor.on_key(Key::Char('l'));
        assert_eq!(on(&editor, &config).0, want);
    }
    // Onto the break itself, which these keys (helix's) stand on and the
    // page draws as `␊` — so the glyph under the caret is that mark.
    editor.on_key(Key::Char('l'));
    let (glyph, at) = on(&editor, &config);
    assert_eq!(glyph, yumete_cjk::LINE_FEED_PICTURE.to_string());
    assert_eq!(at.y, first.y, "still the cell's first drawn row");
    // And over it, onto the row the grid draws under it — the same cell,
    // so the same column.
    editor.on_key(Key::Char('l'));
    let (glyph, at) = on(&editor, &config);
    assert_eq!(glyph, "第", "`l` crosses the break the writer typed");
    assert_eq!((at.x, at.y), (first.x, first.y + 1));
    // And back up over it.
    editor.on_key(Key::Char('h'));
    editor.on_key(Key::Char('h'));
    assert_eq!(on(&editor, &config).0, "行");

    std::fs::remove_dir_all(&dir).ok();
}

/// **The cursor inside a cell covers the character it is on, and no more**,
/// in a line with LF too.
///
/// The page draws a quoted field without its `"`, so a band counted from
/// the source start would light the character after the caret's own block,
/// and the two together would read as a cursor two characters wide. Read
/// off the page, because that is the only place the two answers can be
/// seen to disagree.
#[test]
fn the_band_inside_a_cell_covers_what_the_selection_covers() {
    let (dir, csv) = a_table_file("band");
    std::fs::write(&csv, "char,ids_y,note\n一,\"頭一行\n第二段\",x\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor.execute("2").unwrap();
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Enter);

    // Which glyphs of the cell's row are painted over the row's own band.
    let lit = |editor: &Editor, config: &Config| -> Vec<String> {
        let (buffer, at) = render_caret(editor, config, 60, 10);
        let y = at.expect("a caret in the cell").y;
        let ground = buffer[(0, y)].bg;
        (0..40u16)
            .filter(|&x| buffer[(x, y)].bg != ground)
            .map(|x| buffer[(x, y)].symbol().to_string())
            .filter(|s| s.trim() != "")
            .collect()
    };
    assert_eq!(
        lit(&editor, &config),
        ["頭"],
        "a caret covers one character"
    );
    editor.on_key(Key::Char('v'));
    editor.on_key(Key::Char('l'));
    assert_eq!(
        lit(&editor, &config),
        ["頭", "一"],
        "and a selection covers two"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_grid_lines_its_columns_up_and_freezes_the_header() {
    let (dir, csv) = a_table_file("draw");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let buffer = render(&editor, &config, 60, 10);
    let row = |y: u16| (0..60u16).map(|x| at(&buffer, x, y)).collect::<String>();

    // **The column numbers** are the very top row: every numeric key in a
    // grid counts columns, and a 28-column 拆分表 gives no other way to
    // count to seventeen.
    let numbers = row(0);
    assert!(
        numbers.contains('1') && numbers.contains('2') && numbers.contains('3'),
        "{numbers:?}"
    );

    // The header is under them and names the columns; both are frozen.
    let head = row(1);
    assert!(
        head.starts_with("char"),
        "the header is frozen on top: {head:?}"
    );
    assert!(head.contains("ids_y") && head.contains("note"));

    // Every row's second column starts in the same terminal column — which
    // is the entire point of drawing a CSV as a grid.
    let column_of = |y: u16, want: &str| (0..60u16).find(|&x| at(&buffer, x, y) == want);
    let a = column_of(2, "⿰").expect("一's 拆分");
    let b = column_of(3, "⿰").expect("齾's 拆分");
    assert_eq!(a, b, "the same field of two rows starts in the same column");
    assert!(a > 4, "and after the first column, not at the edge");

    // The widest visible cell sets the column's width, so `longer` fits.
    assert!(row(3).contains("longer"), "{:?}", row(3));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_cell_the_cursor_is_in_is_a_box_not_a_word() {
    let (dir, csv) = a_table_file("cell");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    editor.execute("2").unwrap();
    // A grid opens at its top layer, so `l` is already a cell.
    editor.on_key(Key::Char('l'));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let buffer = render(&editor, &config, 60, 10);
    // Warning: **The box is a bracket, not a ground** (#407).
    // A cell filled with `ink.selection()` would leave a selection
    // *inside* it no colour to be drawn in; and the row it is on is
    // already lit with `HEAD`, so the cell cannot be told from its row by
    // a ground either. So the box is in the seam: two 金 rules in the gap
    // the page keeps between columns. It is still a box — the brackets
    // stand at the column's edges, past the end of the text — and the
    // ground is free for the selection alone.
    let gold = ink(&config).gold();
    let bracket: Vec<u16> = (0..60u16)
        .filter(|&x| buffer[(x, 2)].style().fg == Some(gold))
        .collect();
    assert_eq!(bracket.len(), 2, "one on each side: {bracket:?}");
    let (left, right) = (bracket[0], bracket[1]);
    // This grid draws its seams, so the mark is that same `┆` turned 金
    // — in either layer, see
    // `the_edges_round_the_cell_are_the_same_mark_in_either_layer`.
    assert_eq!(
        at(&buffer, left, 2),
        "\u{2506}",
        "the seam before it, in 金"
    );
    assert_eq!(at(&buffer, right, 2), "\u{2506}", "and the one after");
    assert_eq!(at(&buffer, left + 1, 2), "\u{2ff0}", "it is the 拆分 cell");
    // The brackets stand at the *column's* edges, not the text's — a cell
    // you are inside, not three highlighted characters. Counted, not
    // run-length: a wide glyph covers two terminal cells.
    assert!(
        right > left + 5,
        "the box is the column's width, not the text's: {left}..{right}"
    );
    let text_ends = (left..60).find(|&x| at(&buffer, x, 2) == " " && at(&buffer, x - 1, 2) == " ");
    assert!(
        text_ends.is_some_and(|e| right >= e),
        "the padding is inside it"
    );
    // …and no other **data** row is bracketed. The frozen rows above are
    // a different matter: the column's number and its heading are lit in
    // the same 金 up there, which is the second and third place the grid
    // says which cell you are in.
    // Only as far as the grid: the detail pane to the right of it names
    // the cell's own fields in the same 金, which is its job.
    let elsewhere: Vec<(u16, String)> = (0..=right)
        .filter(|&x| buffer[(x, 3)].style().fg == Some(gold))
        .map(|x| (x, at(&buffer, x, 3)))
        .collect();
    assert!(elsewhere.is_empty(), "not another row: {elsewhere:?}");

    std::fs::remove_dir_all(&dir).ok();
}

/// **At the top layer the cell wears a faint 金 ground and no caret**,
/// and the ground covers the border too.
///
/// A caret in this editor *covers* the character it stands on, so standing
/// still is a selection one grapheme wide — and up there the unit is the
/// cell, not a character in it. So the caret goes and the whole cell is
/// washed instead, its two seams included: a tint that stopped short of
/// its own edges reads as three things side by side rather than one cell.
///
/// **This is the whole of what separates the two layers**: the edges are
/// the same two 金 marks in either one, so if the ground stopped
/// answering, nothing on the page would say which layer the keys are in.
/// The other half of the pair is asserted in `yumete_core`'s
/// `the_caret_is_drawn_wherever_the_cell_is_not_the_unit`.
///
/// Not `selection()`, which stays free for a selection *inside* the cell
/// (#407): a cell on the selection's own ground would leave the word you
/// just took no colour to be drawn in.
#[test]
fn the_top_layer_washes_its_cell_and_draws_no_caret() {
    let (dir, csv) = a_table_file("noground");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    editor.execute("2").unwrap();
    editor.on_key(Key::Char('l'));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    let ink = ink(&config);

    // Warning: **the second cell of a wide glyph reads back as `Reset`**
    // whatever was painted over it, so a row of 漢字 has a hole every
    // other column and only the first cell of each can be asserted on.
    let grounds = |editor: &Editor, config: &Config, bg| -> Vec<u16> {
        let buffer = render(editor, config, 60, 10);
        (0..60u16)
            .filter(|&x| buffer[(x, 2)].style().bg == Some(bg))
            .collect()
    };
    let edges = |editor: &Editor, config: &Config| -> Vec<u16> {
        let buffer = render(editor, config, 60, 10);
        (0..60u16)
            .filter(|&x| buffer[(x, 2)].style().fg == Some(ink.gold()))
            .collect()
    };

    let washed = grounds(&editor, &config, ink.faint_wash());
    let bracket = edges(&editor, &config);
    assert_eq!(bracket.len(), 2, "one 金 edge each side: {bracket:?}");
    let whole: Vec<u16> = {
        let buffer = render(&editor, &config, 60, 10);
        (bracket[0]..=bracket[1])
            .filter(|&x| {
                !matches!(
                    buffer[(x, 2)].style().bg,
                    None | Some(ratatui::style::Color::Reset)
                )
            })
            .collect()
    };
    assert_eq!(
        washed, whole,
        "one block, edges included, and nothing outside it"
    );
    assert!(washed.len() > 2, "not just the two edges: {washed:?}");
    assert_eq!(
        grounds(&editor, &config, ink.selection()),
        Vec::<u16>::new(),
        "the selection's own ground is left free"
    );
    // Warning: **the painted block, not `render_caret`** — that helper falls
    // back to the terminal's own cursor, which a `TestBackend` reports at
    // `(0, 0)` whether or not anybody set it, so it can never answer
    // 「nobody set one this frame」.
    let block =
        |editor: &Editor, config: &Config| painted_caret(&render(editor, config, 60, 10), config);
    assert_eq!(
        block(&editor, &config),
        None,
        "no caret where the whole cell is the unit"
    );

    // Inside the cell it is an ordinary page again: caret, and no wash.
    editor.on_key(Key::Enter);
    assert!(
        block(&editor, &config).is_some(),
        "and inside one, the caret is back"
    );
    assert_eq!(
        grounds(&editor, &config, ink.faint_wash()),
        Vec::<u16>::new(),
        "the cell is not what is selected once you are typing in it"
    );
    assert_eq!(
        edges(&editor, &config).len(),
        2,
        "and the edges have not moved"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **The two 金 edges are the same mark in either layer**: dashed and
/// golden, as in NOR, so the border style is consistent in all three
/// layers.
///
/// The 金 ground is what says 「the whole cell is the unit」
/// (`the_top_layer_washes_its_cell_and_draws_no_caret`), so the mark does
/// not have to say it alone — and a border that changed shape as the
/// caret went in and out of a cell would be a second answer to 「does
/// this grid draw rules」.
///
/// Read both ways round, because the two halves are different code: on a
/// grid whose seams are **blank** (`:table-rules off`) the mark is the
/// eighth-block the editor keeps for it, and on one that draws its own
/// rule the seam keeps that rule and is only recoloured.
#[test]
fn the_edges_round_the_cell_are_the_same_mark_in_either_layer() {
    let (dir, csv) = a_table_file("edges");
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    editor.execute("table-rules off").unwrap();
    editor.execute("2").unwrap();
    // The second cell, so that there is a seam on **both** sides of it:
    // the first column starts at the page's edge and has nothing before
    // it to hug.
    editor.on_key(Key::Char('l'));
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);

    let edges = |editor: &Editor, config: &Config| -> Vec<String> {
        let buffer = render(editor, config, 60, 10);
        let gold = ink(config).gold();
        (0..60u16)
            .filter(|&x| buffer[(x, 2)].style().fg == Some(gold))
            .map(|x| at(&buffer, x, 2))
            .collect()
    };
    let hair = || vec!["\u{2595}".to_string(), "\u{258f}".to_string()];

    // A grid opens at its top layer, where the cell is the unit.
    assert_eq!(
        editor.table_layer(),
        yumete_core::table::layer::Layer::Whole,
        "{}",
        editor.status()
    );
    assert_eq!(edges(&editor, &config), hair(), "one eighth each side");

    // …and one `Enter` down nothing about them changes. What changes is
    // the ground, and that is the other test's to say.
    editor.on_key(Key::Enter);
    assert_eq!(
        editor.table_layer(),
        yumete_core::table::layer::Layer::Inside
    );
    assert_eq!(
        edges(&editor, &config),
        hair(),
        "the same eighth, inside the cell"
    );

    // **With the grid drawing its own rule, both layers only recolour
    // it.** Read against a seam the cell does not touch, so this says
    // what the rule *is* rather than which glyph `:table-rules line`
    // happens to draw.
    editor.execute("table-rules line").unwrap();
    let plain = |editor: &Editor, config: &Config| -> String {
        let buffer = render(editor, config, 60, 10);
        let gold = ink(config).gold();
        (0..60u16)
            .map(|x| (x, at(&buffer, x, 2)))
            .find(|(x, g)| {
                buffer[(*x, 2)].style().fg != Some(gold)
                    && g.chars()
                        .next()
                        .is_some_and(|c| ('\u{2500}'..='\u{257f}').contains(&c))
            })
            .map(|(_, g)| g)
            .expect("an untouched seam on the row")
    };
    let rule = plain(&editor, &config);
    assert_eq!(
        edges(&editor, &config),
        vec![rule.clone(), rule.clone()],
        "inside a cell, the drawn rule is only recoloured"
    );
    editor.on_key(Key::Esc);
    assert_eq!(
        editor.table_layer(),
        yumete_core::table::layer::Layer::Whole
    );
    assert_eq!(
        edges(&editor, &config),
        vec![rule.clone(), rule.clone()],
        "and at the top layer it is only recoloured too"
    );
    std::fs::remove_dir_all(&dir).ok();
}

// ---- The cell you are standing on (#229) ------------------------------

/// A `|` table is drawn as part of its page, so without #229 the only
/// sign that Insert is confined to a cell would be the column name in the
/// status line. The cell carries a ground — **its whole box**, padding
/// included, because the padding is the column's width and an empty cell
/// has no content to tint.
#[test]
fn a_pipe_tables_cell_carries_a_ground_too() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        .insert(0, "前文\n| 字 | 讀音 |\n| --- | --- |\n| 木 | mu |\n")
        .expect("the fixture buffer is writable");
    // Onto the `木` row. By line number, not by counting `j`: which rows a
    // `j` steps over depends on the layer, and this test is about how a
    // cell is drawn.
    editor.execute("4").unwrap();
    // 表格操作 (#275): the pipes stay on the page, which is what the
    // assertions below read. `t t` re-glyphs them into a grid instead.
    assert!(editor.enter_table_as(false), "{}", editor.status());
    // 跨格是 `Tab` 的事：`t b` 是文檔，那裏 `l` 走的是字。
    editor.on_key(Key::Tab);
    let (line, at) = editor.cell_position().expect("in a cell");
    assert_eq!(at, 1, "the second cell");
    let buf = render(&editor, &config, 30, 8);
    let want = ink.at(yumete_config::rung::HEAD);
    // By the row's own text, not by a number: the pane on the right
    // lists the cells, so  appears twice on the page.
    let row = row_holding(&buf, "| 木");
    let text = row_text(&buf, row);
    let mu = column_of(&text, "mu");
    // Warning: **Not the cells the caret stands on.** This test stands *in* the
    // cell on purpose, and the caret's block is painted into the page
    // — so those cells carry the block's ground, not the
    // cell's. Every other column of the cell still answers.
    for x in (mu..mu + 2).filter(|&x| !under_the_caret(&buf, &config, x, row)) {
        assert_eq!(
            buf[(x, row)].bg,
            want,
            "column {x} of {text:?} is in the cell"
        );
    }
    // The pipe that closes the cell is not in it.
    let bar = last_column_of(&text, "|");
    assert_ne!(buf[(bar, row)].bg, want, "the pipe is furniture");
    // And the cell on the same row that the cursor is *not* in stays plain.
    let mu_cell = editor.cell_box(line, at).expect("a box");
    let other = editor.cell_box(line, 0).expect("a box");
    assert!(
        other.1 <= mu_cell.0,
        "the first cell ends before the second"
    );
    let wood = column_of(&text, "木");
    assert_ne!(buf[(wood, row)].bg, want, "the other cell is not tinted");
}

/// The cell ground survives a `::: danger`, and still gives way to a
/// `==highlight==`.
///
/// A guard written as「the ground here is already `wash`」 would be wrong:
/// three things paint `wash` — a highlight, a danger callout, and the
/// search hit — so a `|` table inside a callout would have every
/// character already washed and lose the ground entirely.
#[test]
fn the_cell_ground_survives_a_callout_but_not_a_highlight() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    let want = ink.at(yumete_config::rung::HEAD);
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        .insert(
            0,
            "::: danger\n| 字頭 | 讀音 |\n| --- | --- |\n| 木頭 | ==mu== |\n:::\n",
        )
        .expect("the fixture buffer is writable");
    // **The line, said out loud.** Since #283 the level builds the view
    // on its own, so `j` on a table row is a step down the *column*; this
    // setup means a line of the file.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('4'));
    editor.on_key(Key::Enter);
    assert!(editor.enter_table(), "{}", editor.status());
    // **The page, and only the page.** The detail panel would show the
    // same row down the right, and it *wraps* a value too long for its
    // width — so 「==mu==」 would land there in pieces, one of which is on
    // the rule row, and a search for `mu` across the whole window would
    // answer with a row of `┄` rather than with the cell. Since #495 it is
    // shut unless asked for, which is what this wants.
    assert!(!editor.detail_visible(), "{}", editor.status());
    let row_with = |buf: &ratatui::buffer::Buffer, needle: &str| {
        (0..8u16)
            .find(|&y| row_text(buf, y).contains(needle))
            .unwrap_or_else(|| {
                panic!(
                    "{needle:?}: {:?}",
                    (0..8).map(|y| row_text(buf, y)).collect::<Vec<_>>()
                )
            })
    };
    // **Inside the callout, and the cell has no ground of its own**:
    // the callout's wash is what the characters wear, and
    // the cell is said by its two walls. The character *beside* the
    // cursor, because the block cursor paints its own slot last.
    let buf = render(&editor, &config, 30, 8);
    let y = row_with(&buf, "木頭");
    let text = row_text(&buf, y);
    assert_ne!(
        buf[(column_of(&text, "頭"), y)].bg,
        want,
        "格子不該有自己的底：{text:?}"
    );

    // Now into the highlighted cell. A highlighter's ground is the answer
    // to「this is marked」and nothing may rub it out.
    editor.on_key(Key::Char('l'));
    let buf = render(&editor, &config, 30, 8);
    let y = row_with(&buf, "mu");
    let text = row_text(&buf, y);
    let at = column_of(&text, "mu");
    assert_eq!(buf[(at, y)].bg, ink.wash(), "{text:?}");
}

/// A ground that says「an edit lands here」has to be told the truth about
/// where the cursor is. `:table` staying on is not that truth: `gg`, `G`,
/// `:N` and a search all walk out of the table without putting it away,
/// and the rule row is the drawing of the alignments rather than a row
/// anything can be typed into.
#[test]
fn no_cell_is_drawn_off_the_rows() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    // **格子說的是兩道金牆，不是一層底**。底色讓給選中那一塊，所以這一條問的
    // 是「有沒有那兩道牆」。
    let want = ink.gold();
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        // **The prose line holds a `|`.** With a pipe-free line under the
        // table `mdtable::boxes` returns nothing and a renderer that drew
        // no ground there would pass the assertion below on the very bug
        // it is written to catch. A line that has a pipe but does not open
        // with one is a paragraph, and it must not be given a cell.
        .insert(
            0,
            "| 字 | 讀音 |\n| --- | --- |\n| 木 | mu |\n見上表 | 附註",
        )
        .expect("the fixture buffer is writable");
    // **The line, said out loud.** Since #283 the level builds the view
    // on its own, so `j` on a table row is a step down the *column*; this
    // setup means a line of the file.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('3'));
    editor.on_key(Key::Enter);
    // 表格操作 (#275): the pipes stay on the page, which is what the
    // assertions below read. `t t` re-glyphs them into a grid instead.
    assert!(editor.enter_table_as(false), "{}", editor.status());
    // Found, not counted: `G` scrolls the header off, so a hard-coded
    // screen row would be asserting about a different line of the file
    // after the motion than before it.
    let row_with = |buf: &ratatui::buffer::Buffer, needle: &str| {
        (0..8u16)
            .find(|&y| row_text(buf, y).contains(needle))
            .unwrap_or_else(|| {
                panic!(
                    "{needle:?}: {:?}",
                    (0..8).map(|y| row_text(buf, y)).collect::<Vec<_>>()
                )
            })
    };
    // 金牆數一數：這一行上有，別的行上一道都沒有。
    let walls = |buf: &ratatui::buffer::Buffer, y: u16| -> usize {
        (0..30u16).filter(|&x| buf[(x, y)].fg == want).count()
    };
    // Standing in the table, the walls are there — otherwise the two
    // assertions below would pass on a renderer that never draws them.
    let buf = render(&editor, &config, 30, 8);
    // With its pipe: the pane lists the cells, so a bare `木` is on the
    // page twice and the first one is not in the table.
    let y = row_with(&buf, "| 木");
    assert_eq!(walls(&buf, y), 2, "一格兩道牆：{:?}", row_text(&buf, y));

    // Out of the table altogether. `ge` is not a table motion, so this is
    // the ordinary prose under it — no cell of anything.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('e'));
    assert_eq!(editor.cursor_line(), 3, "on the prose: {}", editor.status());
    let buf = render(&editor, &config, 30, 8);
    let y = row_with(&buf, "見");
    assert_eq!(walls(&buf, y), 0, "散文那一行：{:?}", row_text(&buf, y));

    // …and onto the rule. `clear_cell` refuses it and `move_cell_row`
    // steps over it, so nothing may say an edit lands in it.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('2'));
    editor.on_key(Key::Enter);
    assert_eq!(editor.cursor_line(), 1, "on the rule: {}", editor.status());
    let buf = render(&editor, &config, 30, 8);
    let y = row_with(&buf, "---");
    assert_eq!(walls(&buf, y), 0, "對齊那一行：{:?}", row_text(&buf, y));
}

/// The cell is `HEAD` and a selection is `SELECTION`, one rung louder and
/// patched on afterwards — which is the whole reason the cell was allowed
/// to be a ground at all. Nothing asserted it, so a patch that reordered
/// the two would have passed the suite.
#[test]
fn a_selection_inside_the_cell_still_reads_first() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    editor
        .current_buffer_mut()
        .insert(0, "| 字 | 讀音 |\n| --- | --- |\n| 木 | mu |\n")
        .expect("the fixture buffer is writable");
    // Onto the `木` row by line number: which rows a `j` steps over depends
    // on the layer, and this test is about how a cell is drawn.
    editor.execute("3").unwrap();
    // 表格操作 (#275): the pipes stay on the page, which is what the
    // assertions below read. `t t` re-glyphs them into a grid instead.
    assert!(editor.enter_table_as(false), "{}", editor.status());
    // 跨格是 `Tab` 的事：`t b` 是文檔，那裏 `l` 走的是字。
    editor.on_key(Key::Tab);
    assert_eq!(editor.cell_position().map(|(_, c)| c), Some(1), "on `mu`");
    // Then down into the cell, where `l` walks characters and the
    // selection covers two of them. It has to: the block cursor is painted
    // over its own slot last of all, so the column that answers this
    // question is the one **beside** the cursor.
    editor.on_key(Key::Enter);
    editor.on_key(Key::Char('v'));
    editor.on_key(Key::Char('l'));
    let buf = render(&editor, &config, 30, 8);
    // By the row's own text: the pane beside it lists the cells, so `mu`
    // is on the page twice, and what stands above the table is the page's
    // to decide (#379).
    let row = row_holding(&buf, "| 木");
    let text = row_text(&buf, row);
    let mu = column_of(&text, "mu");
    assert_eq!(
        buf[(mu, row)].bg,
        ink.at(yumete_config::rung::SELECTION),
        "the selection, not the cell, at column {mu} of {text:?}",
    );
}

/// The padding that squares the page up (#212) is *inside* the cell, so
/// the wall on the right stands past it, at the pipe — not up against the
/// last character the file actually holds.
///
/// Warning: **牆，不是底**。格子不鋪底（底色讓給選中那一塊），所以「補白算不算
/// 格子裏面」問的是牆站在哪。
#[test]
fn the_padding_inside_the_cell_is_part_of_the_cell() {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    let ink = ink(&config);
    let mut editor = Editor::new();
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    // `miao` is the widest cell of the second column, so the `mu` row is
    // padded by two columns the file does not hold.
    editor
        .current_buffer_mut()
        .insert(
            0,
            "| 字 | 讀音 |\n| --- | --- |\n| 木 | mu |\n| 目 | miao |\n",
        )
        .expect("the fixture buffer is writable");
    // **The line, said out loud.** Since #283 the level builds the view
    // on its own, so `j` on a table row is a step down the *column*; this
    // setup means a line of the file.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('3'));
    editor.on_key(Key::Enter);
    // 表格操作 (#275): the pipes stay on the page, which is what the
    // assertions below read. `t t` re-glyphs them into a grid instead.
    assert!(editor.enter_table_as(false), "{}", editor.status());
    // 跨格是 `Tab` 的事：`t b` 是文檔，那裏 `l` 走的是字。
    editor.on_key(Key::Tab);
    assert_eq!(editor.cell_position().map(|(_, c)| c), Some(1));
    let buf = render(&editor, &config, 30, 8);
    let want = ink.gold();
    let row = row_holding(&buf, "| 木");
    let text = row_text(&buf, row);
    let mu = column_of(&text, "mu");
    // 兩道牆，一左一右。
    let walls: Vec<u16> = (0..30u16).filter(|&x| buf[(x, row)].fg == want).collect();
    assert_eq!(walls.len(), 2, "一格兩道牆：{text:?}");
    // 左邊那一道在 `mu` 前面，右邊那一道在**補白之後**——補白是格子的一
    // 部分，牆要站過它去，不然那一截就被說成不屬於這一格。
    assert!(walls[0] < mu, "左牆在字前面：{walls:?} / {text:?}");
    assert!(walls[1] >= mu + 4, "右牆站過補白：{walls:?} / {text:?}");
    // …而且不超過那根豎線：格子到此為止。
    let bar = last_column_of(&text, "|");
    assert!(walls[1] <= bar, "牆不越過豎線：{walls:?} / {text:?}");
}

/// **竪排這一頭沒有任何東西在鋪格子的底**，散文上、對齊那一行上、
/// `==標記==` 上都沒有——標記自己那一層照舊在。
///
/// 格子沒有底（見下一條），所以這三問是「有沒有人把它畫回來」。標記那一問
/// 是真的：它那一層底是「這裏標過」的答案，誰都不許抹掉。
#[test]
fn the_vertical_page_grounds_nothing_but_a_highlight() {
    let mut editor = editor_with("| 字 | 讀音 |\n| --- | --- |\n| 木頭 | ==mu== |\n見上表 | 附註");
    editor.set_layout(WritingLayout::Vertical);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    assert!(editor.enter_table(), "{}", editor.status());
    // Onto the row holding the highlight, **by line number**:
    // which rows an arrow key steps over is the layer's to say, and a grid
    // opens at the top layer where `Left` is one cell, not one 縱.
    editor.execute("3").unwrap();
    let config = vertical_config();
    let ink = ink(&config);
    let want = ink.at(yumete_config::rung::HEAD);
    let find = |buffer: &ratatui::buffer::Buffer, ch: &str| {
        (0..24u16)
            .flat_map(|x| (0..14u16).map(move |y| (x, y)))
            .find(|&(x, y)| at(buffer, x, y) == ch)
            .unwrap_or_else(|| panic!("{ch} is on the page"))
    };

    // Into the highlighted cell. 跨格是 `Tab` 的事。The
    // highlighter's ground is the answer to 「this is marked」 and the
    // cell may not rub it out.
    editor.on_key(Key::Tab);
    assert_eq!(editor.cell_position(), Some((2, 1)), "in the marked cell");
    let buffer = render_vertical(&mut editor, &config, 24, 14);
    let (x, y) = find(&buffer, "m");
    assert_eq!(
        buffer[(x, y)].bg,
        ink.wash(),
        "the highlight keeps its ground"
    );

    // Onto the rule row: drawn, not edited.
    editor.on_key(Key::Char(':'));
    editor.on_key(Key::Char('2'));
    editor.on_key(Key::Enter);
    assert_eq!(editor.cursor_line(), 1, "on the rule: {}", editor.status());
    let buffer = render_vertical(&mut editor, &config, 24, 14);
    // **`─`，不是 `┄`**：`├┄┄┄┼┄┄┄┤` 是 `tf` 那一套，而 `tf` 併進了 `tb`。
    // 竪排這一頭的規則行由竪排自己畫成 `──┼─`，那是版面的事，不是哪一檔
    // 表格模式的事。
    // ⚠ **一格裏兩個字形**：竪排把兩個半角畫進同一個 縱 的槽裏，所以這一
    // 格的符號是 `──` 而不是 `─`。
    let (x, y) = find(&buffer, "\u{2500}\u{2500}");
    assert_ne!(buffer[(x, y)].bg, want, "the rule row is not a cell");

    // And out of the table, onto a paragraph that merely holds a `|`.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('e'));
    assert_eq!(editor.cursor_line(), 3, "on the prose: {}", editor.status());
    let buffer = render_vertical(&mut editor, &config, 24, 14);
    let (x, y) = find(&buffer, "附");
    assert_ne!(buffer[(x, y)].bg, want, "the prose is not a cell");
}

/// **竪排的格子不畫底色**：竪排的表是只讀的，光標本身就夠了。
///
/// 三條理由，記在 `vertical.rs` 那一段：這一頭的表是只讀的（`t t` 轉平了
/// 纔編）、它自己畫格線、而那層底和選中擠在相鄰兩鬥上。
/// 所以竪排不必像橫排那樣「底換成牆」，直接沒有。
#[test]
fn the_vertical_page_draws_no_cell_ground() {
    // Two characters in the first cell, because the cursor's own slot is
    // painted over by the block cursor last of all — the character *beside*
    // it is where the cell's ground has to show through.
    let mut editor = editor_with("| 字 | 讀音 |\n| --- | --- |\n| 木頭 | mu |\n");
    editor.set_layout(WritingLayout::Vertical);
    // `Left` walks to the next 縱, which on these short rows is the next
    // line of the file — 同上一條，方向鍵不隨出廠值翻。
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Left);
    editor.on_key(Key::Left);
    assert!(editor.enter_table_as(false), "{}", editor.status());
    assert_eq!(
        editor.layout(),
        WritingLayout::Vertical,
        "the page is not turned"
    );
    let (line, cell) = editor.cell_position().expect("in a cell");
    assert_eq!(cell, 0, "the first cell, on 木頭");
    assert!(editor.cell_box(line, cell).is_some(), "the cell has a box");
    let config = vertical_config();
    let ink = ink(&config);
    let buffer = render_vertical(&mut editor, &config, 24, 14);
    let want = ink.at(yumete_config::rung::HEAD);
    let find = |ch: &str| {
        (0..24u16)
            .flat_map(|x| (0..14u16).map(move |y| (x, y)))
            .find(|&(x, y)| at(&buffer, x, y) == ch)
            .unwrap_or_else(|| panic!("{ch} is on the page"))
    };
    // 光標那一格和旁邊那一格一樣——底色留給選中那一塊。
    let head = find("頭");
    assert_ne!(buffer[(head.0, head.1)].bg, want, "格子不該有自己的底");
    let other = find("m");
    assert_ne!(buffer[(other.0, other.1)].bg, want, "旁邊那一格也沒有");
}

#[test]
fn a_row_the_schema_cannot_account_for_is_marked_not_hidden() {
    let (dir, csv) = a_table_file("torn");
    // A hand edit left a row with four fields where the schema says three.
    std::fs::write(&csv, "char,ids_y,note\n一,⿰木目,x\n二,土,a,b\n").unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    assert!(editor.row_is_ragged(2), "four fields, three columns");
    assert!(!editor.row_is_ragged(1), "and the good row is not");

    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::Absolute;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::Absolute);
    let buffer = render(&editor, &config, 60, 10);
    let row = |y: u16| (0..60u16).map(|x| at(&buffer, x, y)).collect::<String>();
    // The extra field is drawn: hiding it would hide the damage. Two rows
    // are frozen above the data now — the column numbers and the header.
    assert!(row(3).contains("a") && row(3).contains("b"), "{:?}", row(3));
    // And the row number is marked, so it can be found from a distance.
    let torn = Some(ink(&config).mark());
    assert_eq!(buffer[(0, 3)].style().fg, torn, "the bad row's number");
    assert_ne!(buffer[(0, 2)].style().fg, torn, "not the good one's");

    std::fs::remove_dir_all(&dir).ok();
}

/// A click in a grid lands on the cell it was pointed at.
///
/// The columns are padded to line up on screen while the file behind them
/// is ragged, so a click resolved as prose lands off by the padding of
/// every column to its left — which looks random, and was.
#[test]
fn a_click_in_a_grid_lands_where_it_was_pointed() {
    let dir = std::env::temp_dir().join(format!("yumete-click-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "d.csv", "schema": {"fields": [{"name": "char"}, {"name": "ids_y"}, {"name": "note"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("d.csv");
    // Ragged on purpose: one-character cells beside long ones is exactly
    // what padding hides and what the old mapping tripped over.
    std::fs::write(
        &csv,
        "char,ids_y,note\n木,木,樹\n相,⿰木目,看\n林,⿰木木,樹林很密\n杏,⿱木口,果\n",
    )
    .unwrap();

    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    let config = Config::default();
    let mut seats = Seats::default();
    let (w, h) = (40u16, 10u16);
    // Draw once so the viewport is settled the way a click will read it.
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();

    // Point at every cell of every row, by finding what is drawn there —
    // and take the row's own number, drawn in the gutter, as the truth
    // about which line that is.
    let rope = editor.current_buffer().rope();
    // **The gutter numbers the window's own rows**, so a
    // row number is read back through where the table starts.
    let base = editor.table_row_base();
    let numbered = |y: u16| -> Option<usize> {
        let n: String = (0..6).map(|x| at(&buffer, x, y)).collect();
        n.trim().parse::<usize>().ok().map(|n| base + n - 1)
    };
    // The two frozen rows — the column numbers and the header — are not
    // rows of the table, and the numbers row is all digits.
    for y in 2..h {
        let Some(line) = numbered(y) else { continue };
        // The phantom last line a trailing newline opens has no cells to
        // point at.
        if rope.line(line).to_string().trim().is_empty() {
            continue;
        }
        for x in 0..w {
            let symbol = at(&buffer, x, y);
            if symbol.trim().is_empty() {
                continue;
            }
            let mouse = ratatui::crossterm::event::MouseEvent {
                kind: ratatui::crossterm::event::MouseEventKind::Down(
                    ratatui::crossterm::event::MouseButton::Left,
                ),
                column: x,
                row: y,
                modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
            };
            let Some(at_char) = text_at(&editor, &config, Some((w, h).into()), &seats, mouse)
            else {
                continue;
            };
            // The line is the row that was clicked…
            assert_eq!(
                rope.char_to_line(at_char),
                line,
                "click at ({x},{y}) on {symbol:?}"
            );
            // …and the character is the one drawn there, or its first half.
            let got = rope.char(at_char).to_string();
            assert!(
                got == symbol || yumete_cjk::str_width(&got) == 2,
                "click at ({x},{y}): drawn {symbol:?}, landed on {got:?}"
            );
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// The text of each window of a two-window frame, cut at the divider
/// that stands in the same column on every text row.
fn two_halves(buffer: &ratatui::buffer::Buffer) -> (String, String) {
    let rows = buffer.area.height.saturating_sub(3);
    let at = (0..buffer.area.width)
        .find(|&x| {
            (0..rows).all(|y| matches!(buffer[(x, y + 1)].symbol(), "\u{2502}" | BORDER_GRIP))
        })
        .expect("a divider") as usize;
    let mut left = String::new();
    let mut right = String::new();
    for y in 0..rows {
        let row: Vec<&str> = (0..buffer.area.width)
            .map(|x| buffer[(x, y + 1)].symbol())
            .collect();
        left.push_str(&row[..at].concat());
        left.push('\n');
        right.push_str(&row[at + 1..].concat());
        right.push('\n');
    }
    (left, right)
}

/// **A csv window keeps its grid when the keys leave it** — to a page
/// or to another csv — and a page beside a grid carries none of it: no
/// column-number ruler, no cells padded out to the live table's widths.
#[test]
fn a_csv_window_is_drawn_as_its_grid_without_the_keys() {
    let dir = tmp().join(format!("yumete-grid-windows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("list.csv"),
        "name,qty,note\napple,3,red fruit\npear,12,green\n",
    )
    .unwrap();
    std::fs::write(dir.join("b.csv"), "city,pop\nOslo,700\nRome,2800\n").unwrap();
    std::fs::write(
        dir.join("notes.txt"),
        "Some prose here.\nSecond line of text.\n",
    )
    .unwrap();
    let config = Config::default();
    let beside = |other: &str| {
        let mut editor = Editor::new();
        editor.open_file(dir.join("list.csv")).unwrap();
        editor.on_key(Key::Ctrl('w'));
        editor.on_key(Key::Char('v'));
        editor
            .execute(&format!(":e {}", dir.join(other).display()))
            .unwrap();
        editor
    };

    let mut editor = beside("b.csv");
    let (left, right) = two_halves(&render(&editor, &config, 100, 12));
    assert!(
        left.contains("\u{2506}apple\u{2506}3  \u{2506}"),
        "the left window is its own grid:\n{left}"
    );
    assert!(!left.contains("apple,"), "not the source:\n{left}");
    assert!(right.contains("\u{2506}Oslo\u{2506}"), "{right}");
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('w'));
    let (left, right) = two_halves(&render(&editor, &config, 100, 12));
    assert!(left.contains("\u{2506}apple\u{2506}"), "{left}");
    assert!(
        right.contains("\u{2506}Oslo\u{2506}700 \u{2506}"),
        "and so is the right one:\n{right}"
    );

    let mut editor = beside("notes.txt");
    let (left, right) = two_halves(&render(&editor, &config, 100, 12));
    assert!(left.contains("\u{2506}apple\u{2506}"), "{left}");
    assert!(right.contains("Some prose here."), "{right}");
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('w'));
    let (_, right) = two_halves(&render(&editor, &config, 100, 12));
    assert!(
        right.contains("Some prose here."),
        "the page is drawn as written:\n{right}"
    );
    assert!(!right.contains('\u{2506}'), "with no grid in it:\n{right}");
    assert!(
        right.lines().next().unwrap_or("").contains("Some prose"),
        "and no ruler over it:\n{right}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **Two windows on one long csv scroll on their own**: each is drawn
/// around its own row.
#[test]
fn two_windows_on_one_csv_scroll_on_their_own() {
    let dir = tmp().join(format!("yumete-grid-scroll-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("key,value\n");
    for n in 1..=60 {
        text.push_str(&format!("row{n},v{n}\n"));
    }
    std::fs::write(dir.join("long.csv"), text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(dir.join("long.csv")).unwrap();
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('v'));
    for c in "50j".chars() {
        editor.on_key(Key::Char(c));
    }
    let (left, right) = two_halves(&render(&editor, &Config::default(), 100, 12));
    assert!(
        right.contains("row51"),
        "the right window at its row:\n{right}"
    );
    assert!(
        left.contains("row1\u{2506}") && !left.contains("row51"),
        "the left one at its own:\n{left}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`\|` is a pipe the cell holds, not a wall**.
///
/// Turned, a wall becomes a band **across** the 縱 — so the glyph swap must
/// not fire on every `|` in a table row, or a cell written `a \| b` is cut
/// in two by a rule that is not in the file.
#[test]
fn an_escaped_pipe_is_not_a_wall_on_the_turned_page() {
    let mut editor = editor_with("| 甲 | 乙 |\n| --- | --- |\n| a \\| b | 丙 |\n");
    editor.execute(":vertical").unwrap();
    let config = Config::default();
    let ime = ImeSession::empty(Scheme::LINGMING);
    let shot = frame_to_text(&mut editor, &config, &ime, 44, 14, None);
    // The cell keeps both characters, and no band is drawn between them…
    let rows: Vec<&str> = shot.lines().collect();
    let at = |c: char| rows.iter().position(|r| r.contains(c));
    let (back, pipe) = (
        at('\\').expect(shot.as_str()),
        at('|').expect(shot.as_str()),
    );
    assert_eq!(
        pipe,
        back + 1,
        "the escaped pipe follows its backslash: {shot}"
    );
    // …while the real walls are still bands, one per row of the table.
    assert!(shot.contains("┼"), "the rule row still crosses: {shot}");
    assert!(
        shot.matches("──").count() >= 2,
        "the bands are drawn: {shot}"
    );
}

/// **`:-:` turns into the same wall `---` does**.
///
/// The alignment markers are written on the rule row, and turned, that row
/// *is* the wall down the 縱 — so they have nowhere to go and are hidden,
/// and a band is as deep as its cells, not as wide as a marker.
#[test]
fn a_centred_column_turns_like_any_other() {
    let shoot = |rule: &str| {
        let mut editor = editor_with(&format!("| 甲 | 乙 |\n| {rule} | {rule} |\n| 一 | 二 |\n"));
        editor.execute(":vertical").unwrap();
        let config = Config::default();
        let ime = ImeSession::empty(Scheme::LINGMING);
        frame_to_text(&mut editor, &config, &ime, 34, 9, None)
    };
    let centred = shoot(":-:");
    assert!(
        !centred.contains(':'),
        "the markers are off the page: {centred}"
    );
    assert_eq!(centred, shoot("---"), "and the bands are the same depth");
}

/// A 縱書 page of 年表: one taller than the screen whose long cells wrap,
/// then a dozen short ones — more tables than the editor keeps answers
/// for, so walking there and back measures the first one again.
fn chronicle() -> String {
    // First a short table whose cells carry what is drawn but not
    // written — a tab's advance, a footnote's mark, a reading — and whose
    // longest cell is the one with the tabs.
    let mut text = String::from(
        "前言一段，說明下面幾張年表從何而來。\n\n| 名 | 說明 |\n| --- | --- |\n| 甲 | 注[^1] |\n| 乙 | 長\t\t\t\t\t長 |\n| 丙 | <ruby>漢<rt>ㄏㄢˋ</rt></ruby> |\n\n| 年 | 事 | 地 |\n| --- | --- | --- |\n",
    );
    let events = [
        (
            "一九一一",
            "辛亥革命爆發於武昌，各省相繼響應，清帝退位詔書次年頒布。",
            "武昌",
        ),
        ("一九一二", "民國成立", "南京"),
        (
            "一九一五",
            "**護國**運動起於雲南，討袁之聲遍及西南。",
            "昆明",
        ),
        (
            "一九一九",
            "五四運動，學生上街，要求外爭主權、內除國賊。",
            "北京",
        ),
        ("一九二一", "會議", "上海"),
    ];
    for round in 0..6 {
        for (year, what, place) in events {
            text.push_str(&format!(
                "| {year} | {what}{} | {place} |\n",
                "又".repeat(round)
            ));
        }
    }
    for n in 0..12 {
        text.push_str(&format!(
            "\n第{n}張表之前的一段話。\n\n| 名 | 說明 |\n| --- | --- |\n| 甲{n} | 第一條，寫得很長很長，長到一縱放不下纔好。 |\n| 乙 | 短 |\n"
        ));
    }
    text.push_str("\n後記一段。\n\n[^1]: 注文一句。\n");
    text
}

/// What has been done to an editor that a fresh one has to do too, to be
/// in the same state.
#[derive(Clone)]
enum Step {
    Say(&'static str),
    /// A fold closed over this line and the next.
    Fold(usize),
    Unfold,
    Candidate(usize, usize),
}

impl Step {
    fn take(&self, editor: &mut Editor) {
        match *self {
            Step::Say(command) => {
                editor.execute(command).unwrap();
            }
            Step::Fold(line) => {
                let rope = editor.current_buffer().rope();
                let (from, to) = (rope.line_to_char(line), rope.line_to_char(line + 1) + 1);
                editor.point_at(from);
                editor.drag_to(to);
                editor.execute(":view-fold").unwrap();
            }
            Step::Unfold => {
                editor.on_key(Key::Char('z'));
                editor.on_key(Key::Char('R'));
            }
            Step::Candidate(line, column) => {
                editor.set_candidate(vec![(line, column, "候".into())])
            }
        }
    }
}

/// A 縱書 editor over `text`, the caret at its start.
fn turned_editor(text: &str) -> Editor {
    let mut editor = Editor::new();
    editor.execute(":syntax markdown").unwrap();
    editor.paste_text(text);
    assert_eq!(editor.current_buffer().text(), text);
    editor.set_layout(WritingLayout::Vertical);
    editor.point_at(0);
    editor
}

/// **Every turned table on the page has its walls at the same depths in
/// every 縱, and no 縱 deeper than the page's** — asked of the layout the
/// frame was drawn from. Hands back each table row's walls, against the
/// room they were laid out in.
fn tables_line_up(
    editor: &Editor,
    config: &Config,
    (w, h): (u16, u16),
    seats: &Seats,
) -> Vec<((usize, usize), Vec<usize>)> {
    let rope = editor.current_buffer().rope();
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(editor, config);
    let page = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[editor.live_pane()];
    let room = vertical::zong_length_for(config, page.height, lines, look);
    let hidden = |l: usize| editor.markup_hidden_on_line(l);
    let folded = |l: usize| editor.line_is_folded(l);
    let drawn = |l: usize| editor.drawn_runs_on_line(l);
    let turned = |l: usize| editor.line_is_table_row(l);
    let grid = editor
        .grid_with(&hidden, &folded, &drawn, &turned)
        .with_zong_len(room);
    let (a, b) = seats[editor.live_pane()].drawn_span.expect("a frame");
    let mut table: Option<Vec<usize>> = None;
    let mut rows = Vec::new();
    for line in rope.char_to_line(a)..=rope.char_to_line(b.min(rope.len_chars())) {
        // A line inside a closed fold is not on the page at all.
        if editor.line_is_folded(line) {
            continue;
        }
        if !editor.line_is_table_row(line) {
            table = None;
            continue;
        }
        let count = yumete_core::zong::zong_count_in_line(rope, line, grid);
        for z in yumete_core::zong::zongs_from(
            rope,
            yumete_core::zong::Anchor {
                line,
                index_in_line: 0,
            },
            grid,
            count,
        ) {
            let slots = yumete_core::zong::zong_slots(rope, &z, grid);
            assert!(
                slots.len() <= room,
                "line {line}: {} slots in a 縱 of {room}",
                slots.len()
            );
            let walls: Vec<usize> = slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.text == "|")
                .map(|(i, _)| i)
                .collect();
            // The rule row is the wall down the 縱: its walls are where
            // the bands cross it, the same depths as everyone else's.
            match &table {
                Some(first) => assert_eq!(&walls, first, "line {line} 縱 {}", z.index_in_line),
                None => table = Some(walls.clone()),
            }
            if z.index_in_line == 0 {
                rows.push(((line, room), walls));
            }
        }
    }
    rows
}

/// The page and the status line of a frame; not the message row under
/// them, which says what the last command did.
fn the_page(frame: &ratatui::buffer::Buffer) -> String {
    let text = buffer_to_text(frame);
    let rows: Vec<&str> = text.lines().collect();
    rows[..rows.len() - 1].join("\n")
}

/// **A turned table never flickers.** After every key that moves across
/// it — `h`/`l` from 縱 to 縱, `j`/`k` down a cell, a page either way, a
/// click on a wrapped row's padding, a resize — and after every switch
/// that changes the page — the render level, a fold, a second window, a
/// candidate standing in a row — the frame drawn twice with nothing in
/// between is the same, it is the frame a fresh editor in the same state
/// draws, every table on it is lined up and no deeper than the page, and
/// no row's walls have moved since they were first drawn at that room.
///
/// Drawn the way the loop draws between keys ([`Offscreen::between_keys`]).
/// A band whose depth hung on the caret, the viewport, the window, the
/// order rows were asked in or which tables were still remembered would
/// show here.
#[test]
fn a_turned_table_draws_the_same_frame_however_it_was_reached() {
    let text = chronicle();
    let config = vertical_config();
    crate::theme::settle(&config, None);
    let mut ime = ImeSession::empty(Scheme::LINGMING);
    let mut said: Vec<Step> = vec![Step::Say(":render full")];
    let fresh_like = |said: &[Step], cursor: usize| {
        let mut fresh = turned_editor(&text);
        for step in said {
            step.take(&mut fresh);
        }
        fresh.point_at(cursor);
        fresh
    };
    let mut editor = fresh_like(&said, 0);
    let mut size = (60u16, 20u16);
    let mut screen = Offscreen::new(size.0, size.1);
    let seen: std::cell::RefCell<std::collections::HashMap<(usize, usize), Vec<usize>>> =
        Default::default();
    let mut frames = 0;
    let mut check = |editor: &mut Editor,
                     screen: &mut Offscreen,
                     said: &[Step],
                     size: (u16, u16),
                     alone: bool,
                     what: &str| {
        screen.between_keys(editor, &config, &mut ime, Pages::default());
        let once = screen.terminal.backend().buffer().clone();
        screen.between_keys(editor, &config, &mut ime, Pages::default());
        let twice = screen.terminal.backend().buffer().clone();
        assert_eq!(
            once,
            twice,
            "{what}: a second frame unlike the first\n{}",
            buffer_to_text(&twice)
        );
        for (row, walls) in tables_line_up(editor, &config, size, &screen.seats) {
            let mut seen = seen.borrow_mut();
            let had = seen.entry(row).or_insert_with(|| walls.clone());
            assert_eq!(*had, walls, "{what}: line {} moved its walls", row.0);
        }
        // A fresh editor, the same text and switches, the caret in the
        // same place and the page scrolled to the same 縱.
        if alone {
            let mut fresh = fresh_like(said, editor.cursor());
            let mut other = Offscreen::new(size.0, size.1);
            other.seats.owners = fresh.windows().leaves();
            other.seats[0].zong = screen.seats[0].zong;
            other.between_keys(&mut fresh, &config, &mut ime, Pages::default());
            let theirs = other.terminal.backend().buffer().clone();
            assert_eq!(
                the_page(&theirs),
                the_page(&twice),
                "{what}: a fresh editor draws another page"
            );
        }
        frames += 1;
        twice
    };
    check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "the first frame",
    );
    let mut last = editor.zong_position();
    for step in 0..40 {
        editor.on_key(Key::Char('h'));
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            &format!("h ×{}", step + 1),
        );
        let now = editor.zong_position();
        assert_ne!(
            (now.line, now.index_in_line),
            (last.line, last.index_in_line),
            "h ×{} stalled at {now:?}",
            step + 1
        );
        last = now;
        // Down into the cells of a wrapped row's later 縱, and of the row
        // whose `**` a caret would open were it allowed to.
        let marked = editor
            .current_buffer()
            .rope()
            .line(now.line)
            .to_string()
            .contains("**");
        if editor.line_is_table_row(now.line) && (now.index_in_line > 0 || marked) {
            let keys = match marked {
                true => "jjjkkkkkkkkkkkkkkj",
                false => "jjjk",
            };
            for key in keys.chars() {
                let (was, from) = (editor.zong_position(), editor.cursor());
                editor.on_key(Key::Char(key));
                check(
                    &mut editor,
                    &mut screen,
                    &said,
                    size,
                    true,
                    &format!("{key} in a wrapped row"),
                );
                let here = editor.zong_position();
                if here.line != was.line {
                    break;
                }
                // No step the reader cannot see: a caret that moved in the
                // file moved on the page.
                if editor.cursor() != from {
                    assert_ne!(
                        (here.index_in_line, here.slot),
                        (was.index_in_line, was.slot),
                        "{key} moved off the page"
                    );
                }
            }
            last = editor.zong_position();
        }
    }
    for step in 0..12 {
        editor.on_key(Key::Char('l'));
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            &format!("l ×{}", step + 1),
        );
    }
    // **A click on a wrapped row's padding**: the year band of the 縱
    // holding 「詔」 is blank there, and a click on it lands on a character
    // of that same 縱.
    let frame = screen.terminal.backend().buffer().clone();
    let area = frame.area;
    let at = (area.y..area.y + area.height)
        .flat_map(|y| (area.x..area.x + area.width).map(move |x| (x, y)))
        .find(|&(x, y)| frame[(x, y)].symbol() == "詔")
        .expect("a wrapped row's later 縱 on the page");
    let rule = |y: u16| {
        frame[(at.0, y)].symbol().contains('─') || frame[(at.0 + 1, y)].symbol().contains('─')
    };
    let top = (area.y..at.1)
        .find(|&y| rule(y))
        .expect("the head wall above");
    let padding = top + 1;
    assert_eq!(
        frame[(at.0, padding)].symbol().trim(),
        "",
        "the year band is blank in this 縱"
    );
    let click = ratatui::crossterm::event::MouseEvent {
        kind: MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left),
        column: at.0,
        row: padding,
        modifiers: KeyModifiers::NONE,
    };
    let hit = text_at(
        &editor,
        &config,
        Some(ratatui::layout::Size::new(size.0, size.1)),
        &screen.seats,
        click,
    )
    .expect("a click on the text");
    editor.point_at(hit);
    let drawn = check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "a click on padding",
    );
    let landed = editor.current_buffer().rope().char(hit).to_string();
    assert!(
        editor.zong_position().index_in_line > 0,
        "{:?}",
        editor.zong_position()
    );
    assert!(
        (padding..area.y + area.height).any(|y| drawn[(at.0, y)].symbol() == landed),
        "the click landed on 「{landed}」, which is not in the clicked 縱"
    );
    // Pages on through the dozen small tables, and back: the first table,
    // long forgotten by the editor, comes back as it was.
    for key in [Key::Ctrl('f'); 8].into_iter().chain([Key::Ctrl('b'); 8]) {
        editor.on_key(key);
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            &format!("{key:?}"),
        );
    }
    // A candidate standing in a row, as the input method puts one: the
    // writer's, not the table's.
    let rope = editor.current_buffer().rope();
    let row = (0..rope.len_lines())
        .find(|&l| editor.line_is_table_row(l) && rope.line(l).to_string().contains("一九一一"))
        .unwrap();
    let col = rope
        .line(row)
        .to_string()
        .find('一')
        .map(|b| rope.line(row).to_string()[..b].chars().count())
        .unwrap();
    said.push(Step::Candidate(row, col));
    said.last().unwrap().clone().take(&mut editor);
    check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "a candidate in a row",
    );
    said.pop();
    editor.set_candidate(Vec::new());
    check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "the candidate gone",
    );
    // The render level: the page changes, and settles at once.
    for level in [":render basic", ":render full"] {
        said.push(Step::Say(level));
        editor.execute(level).unwrap();
        seen.borrow_mut().clear();
        check(&mut editor, &mut screen, &said, size, true, level);
    }
    // A fold closed on the row with the tabs: that row is the fold's line
    // now and every other row is where it was — measured again while it
    // is closed, under another render level and back — and opened again,
    // the table is a fresh editor's.
    editor.point_at(0);
    let rope = editor.current_buffer().rope();
    let tabbed = (0..rope.len_lines())
        .find(|&l| rope.line(l).to_string().contains('\t'))
        .unwrap();
    for step in [
        Step::Fold(tabbed),
        Step::Say(":render basic"),
        Step::Say(":render full"),
        Step::Unfold,
    ] {
        if matches!(step, Step::Say(_)) {
            seen.borrow_mut().clear();
        }
        step.take(&mut editor);
        said.push(step);
        editor.point_at(0);
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            "a fold on a row, and open again",
        );
    }
    assert!(editor.line_is_table_row(tabbed), "the row is a row again");
    // A second window on the same file, and back to one.
    editor.execute(":vsplit").unwrap();
    check(&mut editor, &mut screen, &said, size, false, "two windows");
    editor.execute(":close").unwrap();
    check(
        &mut editor,
        &mut screen,
        &said,
        size,
        true,
        "one window again",
    );
    // The window made shorter and narrower, and back.
    for to in [(52u16, 16u16), (60, 20)] {
        size = to;
        let seats = std::mem::take(&mut screen.seats);
        screen = Offscreen::new(size.0, size.1);
        screen.seats = seats;
        check(
            &mut editor,
            &mut screen,
            &said,
            size,
            true,
            &format!("resized to {to:?}"),
        );
    }
    assert!(frames > 60, "{frames} frames");
}

/// **A wrapped row's rules run on through the lanes between its 縱.**
/// With 句讀 hung in the margin, one of a row's 縱 buys a cell to its
/// right and its neighbour does not; the rule crosses that cell, or the
/// one row reads as two.
#[test]
fn a_wrapped_row_s_rules_cross_the_margin_between_its_zong() {
    let mut editor = turned_editor("前言一段。\n\n|年|事|\n|-|-|\n|一九一一|辛亥革命爆發於武昌，清朝覆亡。|\n|一九一二|民國|\n|甲乙丙丁戊己庚辛壬癸|子丑寅卯辰巳午未申酉戌亥|\n\n後記一段。\n");
    editor.execute(":view-hanging on").unwrap();
    let config = vertical_config();
    crate::theme::settle(&config, None);
    let mut ime = ImeSession::empty(Scheme::LINGMING);
    let mut screen = Offscreen::new(40, 14);
    screen.between_keys(&mut editor, &config, &mut ime, Pages::default());
    let shot = buffer_to_text(screen.terminal.backend().buffer());
    let rules: Vec<&str> = shot.lines().filter(|row| row.contains('┼')).collect();
    assert!(rules.len() >= 3, "{shot}");
    for row in rules {
        let rule = &row[row.find('─').unwrap()..row.find('┼').unwrap()];
        assert!(
            rule.chars().all(|c| c == '─'),
            "a gap in the rule `{row}`\n{shot}"
        );
    }
}

/// **The wheel over a wrapped row the page's edge cuts**: the page the
/// last frame drew is read back by which 縱 it ended with, so a row
/// whose first 縱 spans the whole row is not taken for the page's end —
/// and a cursor the wheel pushes keeps its scrolloff on a full page.
#[test]
fn the_wheel_counts_a_page_cut_inside_a_wrapped_row() {
    let cell: String = "天地玄黃宇宙洪荒日月盈昃辰宿列張寒來暑往秋收冬藏".repeat(8);
    let text = format!(
        "前言一段。\n\n| 名 | 說明 |\n| --- | --- |\n| 甲 | {cell} |\n| 乙 | 短 |\n\n後記一段。\n"
    );
    let mut editor = turned_editor(&text);
    let mut config = vertical_config();
    config.editor.scrolloff = 3;
    crate::theme::settle(&config, None);
    let mut ime = ImeSession::empty(Scheme::LINGMING);
    let mut screen = Offscreen::new(40, 12);
    screen.between_keys(&mut editor, &config, &mut ime, Pages::default());
    let drawn = |editor: &Editor, screen: &Offscreen| {
        let hidden = |l: usize| editor.markup_hidden_on_line(l);
        let folded = |l: usize| editor.line_is_folded(l);
        let drawn = |l: usize| editor.drawn_runs_on_line(l);
        let turned = |l: usize| editor.line_is_table_row(l);
        let grid = editor.grid_with(&hidden, &folded, &drawn, &turned);
        let span = screen.seats[editor.live_pane()]
            .drawn_span
            .expect("a frame");
        yumete_core::zong::page_of(editor.current_buffer().rope(), span, grid, 64)
    };
    let index = |editor: &Editor, z: &yumete_core::zong::Zong| {
        let hidden = |l: usize| editor.markup_hidden_on_line(l);
        let folded = |l: usize| editor.line_is_folded(l);
        let drawn = |l: usize| editor.drawn_runs_on_line(l);
        let turned = |l: usize| editor.line_is_table_row(l);
        let grid = editor.grid_with(&hidden, &folded, &drawn, &turned);
        let all = yumete_core::zong::zongs_from(
            editor.current_buffer().rope(),
            Default::default(),
            grid,
            256,
        );
        all.iter()
            .position(|a| (a.line, a.index_in_line) == (z.line, z.index_in_line))
            .unwrap()
    };
    let mut top = index(&editor, &drawn(&editor, &screen)[0]);
    for notch in 0..6 {
        editor.scroll(3, false);
        screen.between_keys(&mut editor, &config, &mut ime, Pages::default());
        let once = screen.terminal.backend().buffer().clone();
        screen.between_keys(&mut editor, &config, &mut ime, Pages::default());
        assert_eq!(
            &once,
            screen.terminal.backend().buffer(),
            "notch {notch}: the page settles at once"
        );
        let page = drawn(&editor, &screen);
        assert!(
            page.iter().any(|z| z.line == 4 && z.index_in_line > 0),
            "notch {notch}: the wide row is on the page"
        );
        // A notch is three 縱, and the frame after it does not take any
        // of them back.
        let now = index(&editor, &page[0]);
        assert_eq!(now, top + 3, "notch {notch}");
        top = now;
        let here = editor.zong_position();
        let at = page
            .iter()
            .position(|z| (z.line, z.index_in_line) == (here.line, here.index_in_line))
            .unwrap_or_else(|| panic!("notch {notch}: the cursor is on the page"));
        let so = config.editor.scrolloff.min((page.len() - 1) / 2);
        assert!(
            at >= so.min(page.len() - 1 - so),
            "notch {notch}: the cursor at 縱 {at} of {}",
            page.len()
        );
    }
}

/// **`h` through a wrapped table and out the other side, and `l` back**,
/// one 縱 a press: every 縱 of every row is stood in once each way.
#[test]
fn the_keys_walk_a_wrapped_table_zong_by_zong() {
    let mut editor = turned_editor("前。\n\n| 名 | 說明 |\n| --- | --- |\n| 甲 | 第一條，寫得很長很長，長到一縱放不下纔好，還要再長一些。 |\n| 乙 | 短 |\n\n後。\n");
    let config = vertical_config();
    crate::theme::settle(&config, None);
    let mut ime = ImeSession::empty(Scheme::LINGMING);
    let mut screen = Offscreen::new(60, 16);
    let mut frame =
        |editor: &mut Editor| screen.between_keys(editor, &config, &mut ime, Pages::default());
    frame(&mut editor);
    let mut onward = vec![editor.zong_position()];
    loop {
        editor.on_key(Key::Char('h'));
        frame(&mut editor);
        let p = editor.zong_position();
        if (p.line, p.index_in_line)
            == (
                onward.last().unwrap().line,
                onward.last().unwrap().index_in_line,
            )
        {
            break;
        }
        onward.push(p);
    }
    let wide = onward.iter().filter(|p| p.line == 4).count();
    assert!(wide >= 3, "the long row is several 縱: {onward:?}");
    assert!(
        onward.last().unwrap().line >= 7,
        "out the other side: {onward:?}"
    );
    let mut back = vec![*onward.last().unwrap()];
    loop {
        editor.on_key(Key::Char('l'));
        frame(&mut editor);
        let p = editor.zong_position();
        if (p.line, p.index_in_line)
            == (
                back.last().unwrap().line,
                back.last().unwrap().index_in_line,
            )
        {
            break;
        }
        back.push(p);
    }
    let key = |p: &yumete_core::zong::Position| (p.line, p.index_in_line);
    let back: Vec<_> = back.iter().rev().map(key).collect();
    assert_eq!(
        back,
        onward.iter().map(key).collect::<Vec<_>>(),
        "the same 縱 back"
    );
}

/// **A block's ground is a rectangle, not a staircase**.
///
/// The ground is painted with each slot, and a slot exists only where there
/// is writing — so without help a `::: tip` whose 縱 are of different lengths
/// comes out with a step cut off its side. Horizontally the ground runs to
/// the window's edge on every row of the block; turned, it runs to the foot.
#[test]
fn a_callout_ground_is_a_rectangle_on_the_turned_page() {
    // The cursor is left on the paragraph above: standing in the block
    // it paints its own cell and that row would be two cells short.
    let mut editor = editor_with("前面一段話。\n\n::: tip\n短。\n這一行長一些，字數不同。\n:::\n");
    editor.execute(":vertical").unwrap();
    let config = Config::default();
    let ime = ImeSession::empty(Scheme::LINGMING);
    let html = frame_to_html(&mut editor, &config, &ime, 30, 12, None);
    // `ink()`，不是 `Palette::of`：那一支會先 settle。這裏碰巧是在
    // `frame_to_html` 之後問的所以答對了，而「碰巧順序對」正是 §5.12.58
    // 那條測試紅了十七天的寫法。
    let ink = ink(&config);
    let ground = block_style(
        yumete_core::markdown::Block::Container(yumete_core::markdown::Callout::Tip),
        ink,
    )
    .and_then(|s| s.bg)
    .expect("a tip has a ground");
    let hex = match ground {
        ratatui::style::Color::Rgb(r, g, b) => format!("background:#{r:02X}{g:02X}{b:02X}"),
        other => panic!("the ground is not an rgb colour: {other:?}"),
    };
    // How many cells of each row carry it: the widths of the row's
    // background runs in that colour.
    let wide: Vec<usize> = html
        .lines()
        .filter(|row| row.starts_with("<div class=\"row\">"))
        .map(|row| {
            row.split("<b style=\"--x:")
                .skip(1)
                .filter(|run| run.contains(&format!("{hex}\"")))
                .filter_map(|run| {
                    run.split(";--w:")
                        .nth(1)?
                        .split(';')
                        .next()?
                        .parse::<usize>()
                        .ok()
                })
                .sum::<usize>()
        })
        .filter(|&n| n > 0)
        .collect();
    assert!(wide.len() >= 4, "the block covers several rows: {wide:?}");
    assert!(
        wide.iter().all(|&n| n == wide[0]),
        "every row of the block is the same width: {wide:?}"
    );
}

/// **同一件事，在表格視圖裏看得見**（#422）。
///
/// 列寬是拿 `str_width` 算的（`Warning: ` ＝ 2），畫是逐字畫的（＝ 1），於是含 `Warning: `
/// 那一行的分隔線比別行往左錯一格。這一條驗的不是某個具體欄號，是**每一行的
/// 分隔線在同一欄**——量和畫給的是不是同一個答案。
#[test]
fn every_row_of_a_grid_puts_its_wall_in_the_same_column() {
    let mut editor = Editor::new();
    let _ = editor.current_buffer_mut().insert(
        0,
        "名稱XX\t說明\n\u{26a0}\u{fe0f}\t有警告\nXX\t有警告\n甲\t有警告\n",
    );
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.command_line = false;
    assert!(editor.enter_table(), "{}", editor.status());
    let buffer = render(&editor, &config, 40, 10);
    let rows: Vec<String> = (0..buffer.area.height)
        .map(|y| (0..buffer.area.width).map(|x| at(&buffer, x, y)).collect())
        .collect();
    // Warning: **按格子數，不按字串的 char 下標**：寬字的第二格是空字串，拼起來之後
    // 下標和欄號就不是一回事了（第一版這麼寫，量出來三行都是 0）。
    let wall = |y: u16| -> Vec<u16> {
        (0..buffer.area.width)
            .filter(|&x| at(&buffer, x, y) == "┆")
            .collect()
    };
    let body: Vec<u16> = (0..buffer.area.height)
        .filter(|&y| (0..buffer.area.width).any(|x| at(&buffer, x, y) == "有"))
        .collect();
    assert!(body.len() >= 3, "三行都要在畫面上：\n{}", rows.join("\n"));
    let walls: Vec<Vec<u16>> = body.iter().map(|&y| wall(y)).collect();
    assert!(
        walls.windows(2).all(|w| w[0] == w[1]),
        "含 Warning: 那一行的牆錯位了 {walls:?}：\n{}",
        rows.join("\n")
    );
}

/// **A page that is left alone stays where it is**: after `60G` the first
/// row on the page must not go 49, 48, 49, 48… once a redraw while no key
/// is pressed.
///
/// A jump asks for the middle on every frame until the next key, and with
/// every row two lines tall the middle can be a line out of reach. If the
/// grid answered 「at least that far down」 from one top and 「at most」 from
/// the other, each frame would undo the last. Every height from 14 to 33
/// lines is tried, since only some of them leave the middle out of reach.
#[test]
fn a_grid_left_alone_after_a_jump_does_not_rock() {
    let dir = std::env::temp_dir().join(format!("yumete-rock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("name,note\n");
    for i in 1..=80 {
        text.push_str(&format!("\"r{i} top\nr{i} bottom\",n{i}\n"));
    }
    let csv = dir.join("rock.csv");
    std::fs::write(&csv, &text).unwrap();
    let config = Config::default();
    crate::theme::settle(&config, None);
    // The number in the gutter of the first row drawn under the head.
    let first_row = |buffer: &ratatui::buffer::Buffer| -> Option<usize> {
        (0..buffer.area.height).find_map(|y| {
            let row = row_text(buffer, y);
            if !row.contains(|c: char| ('\u{2500}'..='\u{259f}').contains(&c)) {
                return None;
            }
            let digits: String = row
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.parse().ok()
        })
    };
    for height in 14..=33u16 {
        let mut editor = Editor::new();
        editor.open_file(&csv).unwrap();
        assert!(editor.enter_table(), "{}", editor.status());
        let mut terminal = Terminal::new(TestBackend::new(60, height)).unwrap();
        let mut seats = Seats::default();
        for key in "40G".chars() {
            editor.on_key(Key::Char(key));
        }
        let mut tops = Vec::new();
        for _ in 0..6 {
            terminal
                .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut seats, None))
                .unwrap();
            tops.push(first_row(terminal.backend().buffer()));
        }
        assert!(
            tops.windows(2).all(|pair| pair[0] == pair[1]),
            "{height} lines: the page moved with no key pressed: {tops:?}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **The grid keeps a scrollbar like every window of text**: the rightmost
/// column is its track, the thumb stands at the top on the first page and at
/// the bottom once `G` reaches the last row, and no cell of the grid is drawn
/// in that column.
#[test]
fn the_grid_keeps_a_scrollbar_that_follows_the_page() {
    let dir = std::env::temp_dir().join(format!("yumete-grid-bar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("c1,c2,c3\n");
    for i in 1..=60 {
        text.push_str(&format!("r{i}a,r{i}b,r{i}c\n"));
    }
    let csv = dir.join("bar.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(&csv).unwrap();
    assert!(editor.enter_table(), "{}", editor.status());
    let config = Config::default();
    let ink = ink(&config);
    let (w, h) = (40u16, 20u16);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut seats = Seats::default();
    // The thumb's rows, and the bar's: track and thumb together.
    let mut thumb = |editor: &Editor| -> (Vec<u16>, Vec<u16>) {
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut seats, None))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        let ground = |y: u16| buffer[(w - 1, y)].style().bg;
        let thumb = (0..h).filter(|&y| ground(y) == Some(ink.scrollbar()));
        let track = (0..h).filter(|&y| {
            ground(y) == Some(ink.scrollbar()) || ground(y) == Some(ink.scrollbar_track())
        });
        (thumb.collect(), track.collect())
    };
    let (top, bar) = thumb(&editor);
    assert!(bar.len() > 10, "the right column is a bar: {bar:?}");
    assert!(!top.is_empty(), "a thumb on the first page");
    assert_eq!(
        top.first(),
        bar.first(),
        "at the top on the first page: {top:?}"
    );
    assert!(top.len() < bar.len() / 2, "a page of 60 rows: {top:?}");
    editor.on_key(Key::Char('G'));
    let (end, bar) = thumb(&editor);
    assert_eq!(end.last(), bar.last(), "at the bottom after `G`: {end:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
