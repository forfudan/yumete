//! Pickers and search: the search box, the results list, the filter line,
//! previews, icons and the walk over files.

use super::*;

/// 輸入框要看得出是個框（#447）。
///
/// 空的 尋找 框若與面板同底色，只有一個光標浮在那裏，看不出是一格能打字的地方。
///
/// Warning: **不畫上下那兩道線**——沒什麼用，還能節約兩行。說「這裏打得了字」的
/// 是名字（`位置:`/`搜:`/`換:`）和三檔底色，線會是第三重說法，而邊欄一共只有
/// 那麼多行。所以這一條盯的是**底色那一半**，以及三格緊挨着標題行排下來。
#[test]
fn the_search_box_is_drawn_as_a_box() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('/'));
    let config = Config::default();
    let (buf, _) = render_caret(&ed, &config, 60, 16);
    let row = |y: u16| -> String {
        (0..60)
            .filter_map(|x| buf.cell((x, y)).map(|c| c.symbol().to_string()))
            .collect()
    };
    // 標題、搜 —— 這個次序就是「這裏能打字」的全部說法。
    // Warning: **「位置」在開關那一列的末尾、包含/排除的上面，號碼 `6`**——那四格說的
    // 都是「搜哪裏、搜哪些」，是一組；「搜」緊貼着標題行。一格一個字符，全角字
    // 的第二格是空的，所以比的是第一個字。
    let first = say!("label.panel.search").chars().next().unwrap();
    assert!(row(0).contains(first), "{:?}", row(0));
    let query = say!("search.label.query").chars().next().unwrap();
    assert!(row(1).contains(query), "搜緊跟標題：{:?}", row(1));
    assert!(!row(1).contains("──"), "那兩道線去掉了：{:?}", row(1));
    let scope = say!("search.label.scope").chars().next().unwrap();
    let at = (0..16)
        .find(|&y| row(y).contains(scope))
        .expect("位置那一行在");
    // Warning: **行首那一格是框的牆**（有焦點是 `║`，沒焦點是 `│`），不是空格，
    // 所以不寫 `starts_with(" 6 ")`。
    assert!(
        row(at)
            .trim_start_matches(['║', '│', ' '])
            .starts_with("6 "),
        "號碼是 6：{:?}",
        row(at)
    );
    assert!(at > 2, "位置排在七個開關下面，不在搜的正下方：第 {at} 行");

    // **三檔底色，只鋪在打得了字的那一段上**：「正在打字」和「鍵不在這一格」
    // 若都是紙那一檔，三格看着一個樣，老是搞錯。
    //
    // Warning: **按字符找那一格，別按列號猜。** 邊欄開在哪一側、窗口分幾份，都不
    // 是這條測試要管的事；它要管的只有「名字之後那一段是什麼顏色」。
    let ink = crate::theme::Palette::of(&config);
    let chrome = ink.ground(yumete_config::rung::CHROME).bg;
    let tag = say!("search.label.query");
    let lead = tag.chars().next().expect("名字不是空的");
    let column = |buf: &ratatui::buffer::Buffer, y: u16, ch: char| -> u16 {
        (0..60)
            .find(|x| {
                buf.cell((*x, y))
                    .is_some_and(|c| c.symbol().starts_with(ch))
            })
            .unwrap_or_else(|| panic!("第 {y} 行上找得到 {ch}"))
    };
    let label_at = column(&buf, 1, lead);
    // **框接在它自己那個名字後面**，不補齊到最寬那一個（見 `draw_search`：
    // 補齊浪費格子）。
    let box_at = label_at + yumete_cjk::str_width(&tag) as u16;
    // 名字那幾格不鋪框的底色——三檔說的是「這裏打得了字」，而名字不是框。
    //
    // Warning: **打字的時候它量不成 `chrome`**：`PAN.INS` 下整扇
    // 面板退後一步，只剩那個框不退，而名字在框外面。所以這裏只問「它不是框
    // 那一檔」；它等不等於面板底，下面 ②③ 兩個不退後的狀態纔問得了。
    assert_ne!(
        buf.cell((label_at, 1)).expect("名字那一段").style().bg,
        Some(ink.sunken()),
        "「{tag}」不該跟着框一起變色"
    );
    // ① 正在打字：梯子的盡頭，第 100 檔。
    assert_eq!(
        buf.cell((box_at, 1)).expect("框裏").style().bg,
        Some(ink.sunken()),
        "打字的時候是最深那一檔"
    );
    assert_ne!(chrome, Some(ink.sunken()), "框與面板同色，等於沒有框");

    // ② `Esc` 出框：底色照舊是中間那一檔，**只有光標壓住的那個字反白**，
    // 這樣就能用 `h`/`l` 在搜索欄中移動光標。
    ed.on_key(Key::Esc);
    // 框裏有字纔看得出「只反白一個」——空框的光標壓着的是那個空格。
    ed.on_key(Key::Char('i'));
    for c in "冬天".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    let (buf, _) = render_caret(&ed, &config, 60, 16);
    // Warning: **框不墊一層紙色**：名字已經說明了那裏能打字，
    // 底色是第二重。所以「沒被反白的那幾格」量的是**面板底**。
    let plain = chrome;
    // 不打字了，面板不退後——名字那幾格這時候就該量成面板底。
    assert_eq!(
        buf.cell((label_at, 1)).expect("名字那一段").style().bg,
        chrome,
        "「{tag}」留在面板的底色上"
    );
    let reversed = |buf: &ratatui::buffer::Buffer, x: u16| {
        buf.cell((x, 1)).expect("框裏").style().bg == Some(ink.text())
    };
    // 光標在末尾（「冬天」佔四格），壓着的是第五格那個空位。
    assert!(reversed(&buf, box_at + 4), "光標那一格反白");
    assert_eq!(
        buf.cell((box_at, 1)).expect("冬").style().bg,
        plain,
        "Warning: 整條不再反白"
    );
    assert_eq!(buf.cell((box_at + 2, 1)).expect("天").style().bg, plain);

    // `h` 挪一格，反白跟着走——這就是 `hl` 在框裏挪光標的樣子。
    ed.on_key(Key::Char('h'));
    let (buf, _) = render_caret(&ed, &config, 60, 16);
    assert!(reversed(&buf, box_at + 2), "退到「天」上");
    assert!(!reversed(&buf, box_at + 4), "原來那一格讓出來了");
    assert_eq!(
        buf.cell((box_at, 1)).expect("冬").style().bg,
        plain,
        "隔壁那個字沒跟着反"
    );
    // Warning: **全角字的第二格在這裏永遠是 `Reset`，別去斷言它。** ratatui 的
    // `Buffer::diff` 跳過寬字形的後半格（那一格的 symbol 是空的），所以它
    // 根本沒送到 `TestBackend` 的緩衝區裏——`put_text` 明明寫過的「冬」的
    // 第二格，量出來也是 `Reset`。真終端上寬字自己就蓋滿兩列。

    // ③ 走到結果上：鍵不在這一格，那一行就整條是面板底——什麽都不加。
    ed.on_key(Key::Char('j'));
    let (buf, _) = render_caret(&ed, &config, 60, 16);
    assert_eq!(
        buf.cell((box_at, 1)).expect("框裏").style().bg,
        plain,
        "鍵不在這一格：面板底，一層都不鋪"
    );
}

/// **`window_start` 的兩條規矩**。
#[test]
fn a_list_only_scrolls_when_the_highlight_would_leave_it() {
    // 窗口三行，正停在 5、6、7 上，選中 6：一動不動。
    assert_eq!(window_start(5, 6, 3, 20), 5);
    // 往上走出去一行：窗口跟着上一行，選中的那一行就在最上面。
    assert_eq!(window_start(5, 4, 3, 20), 4);
    // 往下走出去一行：窗口下一行，選中的那一行在最下面。
    assert_eq!(window_start(5, 8, 3, 20), 6);
    // 窗口裏往上走：**窗口不動**。
    assert_eq!(window_start(5, 5, 3, 20), 5, "走到窗口最上面那一行，還不翻");
    assert_eq!(window_start(5, 7, 3, 20), 5, "走到最下面那一行，也還不翻");
    // 單子比窗口短：從頭畫。
    assert_eq!(window_start(9, 1, 8, 4), 0);
    // 記着的那個數大過單子：夾回去。
    assert_eq!(window_start(99, 19, 3, 20), 17);
    assert_eq!(window_start(0, 0, 0, 20), 0, "一行都放不下也不許算崩");
}

/// **往上按 `k`，亮條先在窗口裏走，走到頂纔翻頁**。
///
/// Warning: **一幀畫不出這件事。** 拿選中那一行倒推窗口的算法，任何單獨一幀都
/// 「看着對」；錯的是**兩幀之間**窗口該不該動。所以這一條一連畫好幾幀，
/// `Seats` 從頭到尾是同一個。
#[test]
fn walking_up_the_results_moves_the_highlight_before_it_moves_the_list() {
    let mut ed = editor_with(
        &(1..=40)
            .map(|i| format!("第{i}行　這一行有一個這字\n"))
            .collect::<String>(),
    );
    let config = Config::default();
    let mut seats = Seats::default();
    // 打開搜索、找「這」、把鍵交回名單。
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('/'));
    for c in "這".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    // 一路往下走，走到單子深處——這時窗口一定捲過。
    // Warning: **窗口 24 行**：面板底下有包含/排除/包含隱藏和忽略三行，
    // 18 行的窗口裏名單只剩兩三行，亮條一走就頂到頭，這一條要
    // 驗的「窗口不許跟着動」就沒有地方發生。
    keep_drawing(&mut ed, &config, &mut seats, 40, 24, &"j".repeat(30));
    let deep = seats.listed[0];
    assert!(deep > 0, "走這麽遠，窗口該捲過了");
    let at = ed.search().selected;

    // **往上按三下：窗口一動不動，選中的那一行自己往上走。**
    keep_drawing(&mut ed, &config, &mut seats, 40, 24, "kkk");
    assert_eq!(ed.search().selected, at - 3, "亮條走了三行");
    assert_eq!(
        seats.listed[0], deep,
        "Warning: 窗口不許跟着動——這就是報的那一條"
    );

    // 一直往上，走到窗口頂上就該翻了。
    keep_drawing(&mut ed, &config, &mut seats, 40, 24, &"k".repeat(30));
    assert_eq!(ed.search().selected, 0, "走到第一條");
    assert_eq!(seats.listed[0], 0, "翻到了單子頭上");
}

/// **一連畫好幾幀，邊欄的捲動位置跨幀留着**——那正是 [`window_start`] 要記
/// 的東西，一幀一幀單畫是看不出來的。
fn keep_drawing(
    editor: &mut Editor,
    config: &Config,
    seats: &mut Seats,
    w: u16,
    h: u16,
    keys: &str,
) -> ratatui::buffer::Buffer {
    crate::theme::settle(config, None);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut last = None;
    for key in keys.chars() {
        editor.on_key(Key::Char(key));
        terminal
            .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
            .unwrap();
        last = Some(terminal.backend().buffer().clone());
    }
    last.unwrap_or_else(|| terminal.backend().buffer().clone())
}

/// The command row: the bottom row of all, and the one a `:` is typed into.
/// **替換進行中那一扇窗**：數字、槽、檔名、`Esc 終止替換`。
///
/// Warning: **`--shot` 看不到它。** 那一支畫一幀之前會把欠着的活先做完，而這一扇
/// 正是「活還沒做完」纔有的——所以它只能在這裏驗，手裏攥着循環的那一邊。
///
/// 範圍走「所有緩衝」而不是「工作路徑」：後者問的是進程的當前目錄，而當前目錄
/// 是進程全局的，測試裏動它會弄紅鄰居。
#[test]
fn the_window_says_how_far_the_replacing_has_got() {
    // 過 `REPLACE_IN_ONE_GO`（32）纔分批，分批纔停得下來。
    let dir = tmp().join(format!("yumete-replacing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut editor = Editor::new();
    for n in 0..40 {
        let path = dir.join(format!("卷{n:02}.md"));
        std::fs::write(&path, "霜降之後，草木搖落。\n").unwrap();
        editor.open_file(&path).unwrap();
    }

    editor.execute(":replace-buffers").unwrap();
    editor.on_key(Key::Char('霜'));
    editor.on_key(Key::Tab);
    editor.on_key(Key::Char('雪'));
    editor.on_key(Key::Enter);
    // 走查跑在旁邊，每一幀收一批——這裏沒有幀，所以自己收到收完為止。
    for _ in 0..2000 {
        editor.collect_search_results();
    }
    // 走到結果那一格（搜/換/七個開關/包含/排除…），`R` 只在那裏活着。
    for _ in 0..12 {
        editor.on_key(Key::Char('j'));
    }
    editor.on_key(Key::Char('R'));
    assert!(editor.query().is_some(), "中央那一扇先問一句");
    editor.on_key(Key::Char('y'));
    assert!(editor.replacing_a_batch(), "分批做着");

    let config = Config::default();
    let page = |editor: &Editor| -> Vec<String> {
        let buffer = render_with(editor, &config, no_ime(), 100, 30);
        (0..buffer.area.height)
            .map(|y| row_text(&buffer, y))
            .collect()
    };
    let shown = page(&editor);
    let said = |page: &[String], needle: &str| page.iter().any(|row| row.contains(needle));
    let (done, total, name) = editor.replace_progress().expect("走到哪了");
    assert!(
        said(&shown, &say!("search.replacing-progress", done, total)),
        "{}",
        shown.join("\n")
    );
    assert!(
        said(&shown, &name),
        "此刻動的那一個：{name}\n{}",
        shown.join("\n")
    );
    assert!(
        said(&shown, &say!("hint.replacing.stop")),
        "{}",
        shown.join("\n")
    );

    // **按了 Esc 之後那一扇讓位給問句**——兩扇疊在同一個落點上只剩一團亂碼。
    editor.ask_whether_to_stop_replacing();
    let asking = page(&editor);
    assert!(
        said(&asking, &say!("search.abort-what", done)),
        "{}",
        asking.join("\n")
    );
    assert!(
        !said(&asking, &say!("hint.replacing.stop")),
        "{}",
        asking.join("\n")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **一塊改動比帶子放得下還高**。
///
/// 六十行改六十行 ＝ 一百二十條，而二十四行的屏幕上帶子只畫得下九條。只畫那
/// 九條**而一個字都不說**的話，讀者看見的是「改了九行」，新的那一側一次都
/// 露不出來。所以底邊左端寫着 `9/120`，而 `C-f` 那一族翻得到最後一條。
#[test]
fn a_change_taller_than_the_band_says_how_much_is_hidden() {
    let was: Vec<String> = (1..=60).map(|n| format!("第{n}行 原來的樣子")).collect();
    let now: Vec<String> = (1..=60).map(|n| format!("第{n}行 改過的樣子")).collect();
    let mut editor = editor_with(&format!("{}\n", now.join("\n")));
    let diff = format!(
        "@@ -1,60 +1,60 @@\n{}{}",
        was.iter()
            .map(|one| format!("-{one}\n"))
            .collect::<String>(),
        now.iter()
            .map(|one| format!("+{one}\n"))
            .collect::<String>(),
    );
    let lines = editor.current_buffer().rope().len_lines();
    editor.set_vcs(yumete_core::vcs::Changes::from_diff(&diff, lines));
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('x'));

    let config = Config::default();
    let page = |editor: &Editor| -> Vec<String> {
        let buffer = render_with(editor, &config, no_ime(), 60, 24);
        (0..buffer.area.height)
            .map(|y| row_text(&buffer, y))
            .collect()
    };
    let shown = page(&editor);
    let joined = shown.join("\n");
    assert!(joined.contains("/120"), "說得出藏了多少：\n{joined}");
    assert!(
        joined.contains("第1行 原來的樣子"),
        "從舊的那一側起：\n{joined}"
    );

    // `C-f` 那一族翻得到最後一條——新的那一側不是看不見的。
    for _ in 0..20 {
        editor.on_key(Key::Ctrl('f'));
    }
    let joined = page(&editor).join("\n");
    assert!(
        joined.contains("第60行 改過的樣子"),
        "翻得到新的那一側：\n{joined}"
    );
    assert!(joined.contains("120/120"), "翻到底就停住：\n{joined}");
}

#[test]
fn the_hit_you_are_standing_on_is_told_apart_from_the_rest() {
    // On a long line of 漢字 a hit in the ordinary selection ground is easy
    // to lose. Three cues, none of which costs a column: the row is banded,
    // the hit itself takes 朱 washed to a highlighter's ground, and the
    // row's *number* turns 朱 — the number is kept rather than replaced by
    // an arrow, because which line it is is what a gutter is for.
    let mut editor = editor_with("那年冬天很冷。\n第二行。\n那年夏天很熱。\n");
    let mut config = Config::default();
    config.editor.line_numbers = yumete_config::LineNumbers::Absolute;
    // `g/`: 「這個詞還在哪裏」, the next one gone to.
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('/'));
    assert_eq!(editor.cursor_line(), 2, "{}", editor.status());

    let buffer = render(&editor, &config, 40, 9);
    let ink = ink(&config);
    let rows = buffer.area.height;
    // The hit's row is banded: a ground the plain row beside it has not.
    let grounds = |y: u16| -> Vec<Option<ratatui::style::Color>> {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].style().bg)
            .collect()
    };
    let plain = grounds(1);
    assert!(
        grounds(2).iter().any(|bg| !plain.contains(bg)),
        "the hit's row is banded"
    );
    let numbered = (0..rows).any(|y| buffer[(0, y)].style().fg == Some(ink.mark()));
    assert!(numbered, "and the line number of the one stood on is 朱");
}

/// **A picker box no wider than 72 columns draws no preview** (helix's
/// `MIN_AREA_WIDTH_FOR_PREVIEW`, against the picker's own width), so an
/// 80-column terminal gives the list the whole box; `C-t` puts a preview
/// away where there is room for one.
#[test]
fn a_narrow_picker_draws_no_preview() {
    let config = Config::default();
    let boxes = |w: u16, hide: bool| {
        let mut editor = Editor::new();
        editor.execute(":new").unwrap();
        editor.on_key(Key::Char(' '));
        editor.on_key(Key::Char('b'));
        if hide {
            editor.on_key(Key::Ctrl('t'));
        }
        let (frame, _) = render_caret(&editor, &config, w, 24);
        buffer_to_text(&frame)
            .lines()
            .map(|l| l.matches('╭').count())
            .max()
            .unwrap_or(0)
    };
    assert_eq!(
        boxes(80, false),
        1,
        "80 columns: a 72-column box, the list alone"
    );
    assert_eq!(
        boxes(100, false),
        2,
        "100 columns: the list and the preview"
    );
    assert_eq!(boxes(100, true), 1, "C-t put the preview away");
}

/// The panel follows the page, not the prompt: a `/` search in a vertically
/// set document still picks from a vertical list, in the same skin.
#[test]
fn a_search_prompt_gets_the_panel_the_page_uses() {
    let mut editor = editor_with("那年冬天");
    editor.set_layout(WritingLayout::Vertical);
    editor.on_key(Key::Char('/'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');
    let config = vertical_config();
    let buffer = render_vertical_with(&mut editor, &config, &ime, 40, 20);

    // Numbered with the full-width digits — the vertical panel — on the
    // floats' ground.
    let text = buffer_text(&buffer);
    assert!(text.contains('１'), "vertical panel expected: {text:?}");
    let paper = crate::chrome::panel_ground(crate::theme::Palette::of(&config));
    assert!(
        (0..buffer.area.height)
            .any(|y| { (0..buffer.area.width).any(|x| buffer[(x, y)].style().bg == Some(paper)) }),
        "panel should wear the floats' ground"
    );
}

/// **`[editor] icons` puts a three-cell column before each name in the
/// file picker** (#1040): `MD ` in letters, a glyph and its pad cell and
/// a space in Nerd glyphs, three blanks for a type it does not know. The
/// column moves every name over by three; with the setting at its
/// default the names stand where they always have. The label is not
/// touched, so the query's hits still land on the name.
#[test]
fn icons_stand_in_a_column_of_their_own_in_the_file_picker() {
    let dir = icon_fixture("picker");
    let mut editor = Editor::new();
    editor.open_file_picker_with("", dir.clone(), yumete_core::editor::Sieve::default());
    editor.wait_for_the_picker();
    let picker = editor.picker().unwrap();
    let chosen = picker.matches()[picker.selected()].label().to_string();
    assert!(
        picker.items().iter().all(|i| !i.label().contains("MD")),
        "the label stays the name"
    );

    let plain_config = Config::default();
    assert_eq!(
        plain_config.editor.icons,
        yumete_config::Icons::None,
        "off by default"
    );
    let plain = render_with(&editor, &plain_config, no_ime(), 100, 24);
    let mut ascii_config = Config::default();
    ascii_config.editor.icons = yumete_config::Icons::Ascii;
    let ascii = render_with(&editor, &ascii_config, no_ime(), 100, 24);
    let mut nerd_config = Config::default();
    nerd_config.editor.icons = yumete_config::Icons::Nerd;
    let nerd = render_with(&editor, &nerd_config, no_ime(), 100, 24);
    let ink = ink(&ascii_config);

    for (name, tag, glyph) in [
        ("draft.md", "MD", '\u{f0354}'),
        ("notes.typ", "TY", '\u{f0b1b}'),
        ("main.rs", "RS", '\u{f1617}'),
        ("plain", "  ", yumete_core::icons::FILE),
    ] {
        let (px, py) = leftmost(&plain, name, 22);
        assert_ne!(
            cells(&plain, px.saturating_sub(3), px, py),
            format!("{tag} "),
            "{name}: no tag when off"
        );
        let (x, y) = leftmost(&ascii, name, 22);
        assert_eq!((x, y), (px + 3, py), "{name}: three cells further in");
        assert_eq!(cells(&ascii, x - 3, x, y), format!("{tag} "), "{name}");
        let tint = match name == chosen {
            true => ink.text(),
            false => ink.quiet(),
        };
        if tag.trim().is_empty() {
            continue;
        }
        assert_eq!(ascii.cell((x - 3, y)).unwrap().fg, tint, "{name}: one ink");
        assert_eq!(
            ascii.cell((x, y)).unwrap().fg,
            ink.text(),
            "{name}: the name keeps its own"
        );

        let (x, y) = leftmost(&nerd, name, 22);
        assert_eq!(
            (x, y),
            (px + 3, py),
            "{name}: a glyph is two cells and a space"
        );
        assert_eq!(
            nerd.cell((x - 3, y)).unwrap().symbol(),
            glyph.to_string(),
            "{name}"
        );
        assert_eq!(
            cells(&nerd, x - 2, x, y),
            "  ",
            "{name}: the pad cell, then the space"
        );
        assert_eq!(nerd.cell((x - 3, y)).unwrap().fg, tint, "{name}");
    }
    let (x, y) = leftmost(&nerd, "plain", 22);
    assert_eq!(
        nerd.cell((x - 3, y)).unwrap().symbol(),
        yumete_core::icons::FILE.to_string(),
        "an unknown type"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`Space e` standing on a folder previews its entries with the same
/// icon column** (#1040), in the quiet ink, and with none when the
/// setting is off.
#[test]
fn icons_mark_the_entries_in_a_folders_preview() {
    let dir = icon_fixture("folder-preview");
    let shelf = dir.join("shelf");
    std::fs::create_dir_all(shelf.join("sub")).unwrap();
    for name in ["draft.md", "notes.typ"] {
        std::fs::write(shelf.join(name), "x\n").unwrap();
    }
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    for c in "shelf".chars() {
        editor.on_key(Key::Char(c));
    }
    let picker = editor.picker().unwrap();
    assert_eq!(
        picker.matches()[picker.selected()].label(),
        "shelf/",
        "the folder is highlighted"
    );

    let plain = render_with(&editor, &Config::default(), no_ime(), 100, 24);
    let mut ascii_config = Config::default();
    ascii_config.editor.icons = yumete_config::Icons::Ascii;
    let ascii = render_with(&editor, &ascii_config, no_ime(), 100, 24);
    let mut nerd_config = Config::default();
    nerd_config.editor.icons = yumete_config::Icons::Nerd;
    let nerd = render_with(&editor, &nerd_config, no_ime(), 100, 24);
    let ink = ink(&ascii_config);

    for (name, tag) in [("draft.md", "MD "), ("notes.typ", "TY "), ("sub/", "   ")] {
        let (px, py) = leftmost(&plain, name, 22);
        let (x, y) = leftmost(&ascii, name, 22);
        assert_eq!((x, y), (px + 3, py), "{name}: three cells further in");
        assert_eq!(cells(&ascii, x - 3, x, y), tag, "{name}");
        assert_eq!(
            ascii.cell((x, y)).unwrap().fg,
            ink.text(),
            "{name}: the name keeps its own ink"
        );
        if tag.trim().is_empty() {
            continue;
        }
        assert_eq!(
            ascii.cell((x - 3, y)).unwrap().fg,
            ink.quiet(),
            "{name}: the quiet ink"
        );
    }
    let (x, y) = leftmost(&nerd, "sub/", 22);
    assert_eq!(
        nerd.cell((x - 3, y)).unwrap().symbol(),
        yumete_core::icons::FOLDER.to_string(),
        "a folder's glyph"
    );
    assert_eq!(nerd.cell((x - 3, y)).unwrap().fg, ink.quiet());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The picker's preview colours a Markdown file as its page does**:
/// bold, emphasis and a code span in their own inks with their marks
/// left in, and a `#` inside a fence as a line of the fence's code, not
/// as a heading.
#[test]
fn the_picker_preview_colours_markdown_as_the_page_does() {
    use yumete_core::markdown::Kind;
    let dir = icon_fixture("markdown-preview");
    let text =
        "# Title\n\nsome **bold** and *slant* and `code` here\n\n```sh\n# not a title\nls\n```\n";
    std::fs::write(dir.join("chapter.md"), text).unwrap();
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    for c in "chapter".chars() {
        editor.on_key(Key::Char(c));
    }
    let config = Config::default();
    let drawn = render_with(&editor, &config, no_ime(), 100, 24);
    let ink = ink(&config);
    let at = |words: &str| {
        let (x, y) = leftmost(&drawn, words, 24);
        drawn.cell((x, y)).unwrap().clone()
    };
    let wears = |words: &str, kind: Kind| {
        let (cell, style) = (at(words), markup_style(kind, ink));
        assert_eq!(
            Some(cell.fg),
            style.fg.or(Some(ink.text())),
            "{words}: its ink"
        );
        assert!(
            cell.modifier.contains(style.add_modifier),
            "{words}: its weight"
        );
    };
    wears("bold", Kind::Strong);
    wears("slant", Kind::Emphasis);
    wears("code", Kind::Code);
    // A heading has the ink of its level, in the heading's weight.
    assert_ne!(at("Title").fg, ink.text());
    assert!(at("Title").modifier.contains(Modifier::BOLD));
    wears("**bold", Kind::Marker);
    assert_eq!(at("some").fg, ink.text());
    // The fence's own line, and a line of its code that begins with `#`.
    wears("```sh", Kind::Marker);
    assert_ne!(
        at("# not a title").fg,
        at("Title").fg,
        "a comment of the code, not a heading"
    );
    assert!(!at("# not a title").modifier.contains(Modifier::BOLD));
    // Writing that is no markup is plain, `#` or not.
    std::fs::write(dir.join("plain"), "#1 of the notes\nand a line\n").unwrap();
    for _ in 0.."chapter".len() {
        editor.on_key(Key::Backspace);
    }
    for c in "plain".chars() {
        editor.on_key(Key::Char(c));
    }
    let drawn = render_with(&editor, &config, no_ime(), 100, 24);
    let (x, y) = leftmost(&drawn, "#1 of the notes", 24);
    assert_eq!(drawn.cell((x, y)).unwrap().fg, ink.text());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A docstring that closes below the preview's last row is still a
/// string**: the lines past the pane are read for the parser, and its
/// words are not coloured as keywords and numbers.
#[test]
fn the_picker_preview_colours_a_string_that_closes_below_it() {
    let dir = icon_fixture("long-docstring");
    let mut text = String::from("\"\"\"Adds two numbers.\n\n");
    for n in 0..60 {
        text.push_str(&format!(
            "The sum is not large, and row {n} says so for 10 rows.\n"
        ));
    }
    text.push_str("\"\"\"\n\ndef add(a, b):\n    return a + b\n");
    std::fs::write(dir.join("sums.py"), text).unwrap();
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    for c in "sums".chars() {
        editor.on_key(Key::Char(c));
    }
    let config = Config::default();
    let drawn = render_with(&editor, &config, no_ime(), 100, 24);
    let string = drawn.cell(leftmost(&drawn, "Adds two", 24)).unwrap().fg;
    assert_ne!(
        string,
        ink(&config).text(),
        "a string has an ink of its own"
    );
    for words in ["The sum", "not large", "and row 3 ", "for 10 rows"] {
        assert_eq!(
            drawn.cell(leftmost(&drawn, words, 24)).unwrap().fg,
            string,
            "{words}: a string's ink"
        );
    }
    assert!(
        (0..24).all(|y| !cells(&drawn, 0, 100, y).contains("row 30 ")),
        "the rows read on are not drawn"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A paged preview is parsed whole, once**: `C-f` past where the
/// head was read on to, and a row deep inside a string that opened
/// at the top is still a string; the frames after it, and a query
/// keystroke that leaves the highlight where it is, parse nothing
/// again.
#[test]
fn a_paged_preview_is_parsed_once_and_keeps_a_string_a_string() {
    let mut text = String::from("\"\"\"Adds two numbers.\n\n");
    for n in 0..600 {
        text.push_str(&format!("The sum is not large, and row {n:03} says so.\n"));
    }
    text.push_str("\"\"\"\n\ndef add(a, b):\n    return a + b\n");
    let (dir, mut editor) = browsing("paged-docstring", "sums.py", &text);
    let config = Config::default();
    let mut seats = Seats::default();
    frame_kept(&editor, &config, &mut seats);
    assert_eq!(seats.picker.parses, 0, "a head is not a paged text");

    for _ in 0..22 {
        editor.on_key(Key::Ctrl('f'));
    }
    let paged = frame_kept(&editor, &config, &mut seats);
    let first = editor.picker_preview_page().expect("paged").first;
    assert!(
        first > 22 + PREVIEW_READS_ON,
        "past what the head read on to: {first}"
    );
    let row = format!("row {:03} ", first);
    let string = paged.cell(leftmost(&paged, &row, 24)).unwrap().fg;
    assert_ne!(
        string,
        ink(&config).text(),
        "{row}: a string has an ink of its own"
    );
    assert_eq!(seats.picker.parses, 1);

    // Frames, and a keystroke in the query that keeps the entry.
    frame_kept(&editor, &config, &mut seats);
    editor.on_key(Key::Char('.'));
    let typed = frame_kept(&editor, &config, &mut seats);
    assert_eq!(
        editor.picker_preview_page().map(|p| p.first),
        Some(first),
        "the page stays"
    );
    assert_eq!(typed.cell(leftmost(&typed, &row, 24)).unwrap().fg, string);
    assert_eq!(seats.picker.parses, 1, "nothing parsed again");
    assert_eq!(editor.preview_texts_read(), 1, "and nothing read again");

    // The foot: the code after the string closes is code.
    for _ in 0..40 {
        editor.on_key(Key::Ctrl('f'));
    }
    let foot = frame_kept(&editor, &config, &mut seats);
    assert_ne!(
        foot.cell(leftmost(&foot, "return a + b", 24)).unwrap().fg,
        string,
        "code after the string"
    );
    assert_eq!(
        foot.cell(leftmost(&foot, "row 599 ", 24)).unwrap().fg,
        string,
        "and the string up to its close"
    );
    // The head again, from the same parse: one string from its first
    // row to its last.
    for _ in 0..80 {
        editor.on_key(Key::Ctrl('b'));
    }
    let top = frame_kept(&editor, &config, &mut seats);
    assert_eq!(top.cell(leftmost(&top, "Adds two", 24)).unwrap().fg, string);
    assert_eq!(seats.picker.parses, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A file past the size a preview is coloured up to is drawn plain**,
/// its head and its pages alike, and is never parsed.
#[test]
fn a_file_past_the_limit_is_previewed_plain() {
    let text = "def add(a, b):\n    return a + b\n".repeat(40_000);
    assert!(text.len() > yumete_core::editor::preview_paging::PREVIEW_PLAIN_PAST);
    let (dir, mut editor) = browsing("plain-preview", "big.py", &text);
    let config = Config::default();
    let mut seats = Seats::default();
    let plain = ink(&config).text();
    let head = frame_kept(&editor, &config, &mut seats);
    let (x, y) = leftmost(&head, "def add", 24);
    assert_eq!(
        head.cell((x, y)).unwrap().fg,
        plain,
        "a keyword in the page's own ink"
    );
    assert_eq!(head.cell((x + 4, y)).unwrap().fg, plain);

    editor.on_key(Key::Ctrl('f'));
    let paged = frame_kept(&editor, &config, &mut seats);
    let (x, y) = leftmost(&paged, "def add", 24);
    assert_eq!(paged.cell((x, y)).unwrap().fg, plain);
    assert!(editor.picker_preview_page().is_some_and(|p| p.first > 0));
    assert_eq!(seats.picker.parses, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The row of `buf` the command row's hint is on, as text.
fn hint_row(buf: &ratatui::buffer::Buffer) -> String {
    cells(buf, 0, buf.area.width, buf.area.height - 1)
}

/// **A parse kept is of the text it was made from and of no other**:
/// a file of the same name in another folder, reached through the
/// folder picker without a frame between, is parsed for itself and
/// drawn in its own colours.
#[test]
fn a_kept_parse_is_never_the_colours_of_another_text() {
    let dir = icon_fixture("two-notes");
    let mut string = String::from("\"\"\"One long string.\n\n");
    for n in 0..200 {
        string.push_str(&format!("still the string, at row {n:03} of it\n"));
    }
    string.push_str("\"\"\"\n");
    let code: String = (0..200)
        .map(|n| format!("value_{n:03} = {n} + 1\n"))
        .collect();
    for (folder, text) in [("a", &string), ("b", &code)] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(dir.join(folder).join("notes.py"), text).unwrap();
    }
    let mut editor = Editor::new();
    editor.set_root(&dir);
    let config = Config::default();
    let mut seats = Seats::default();
    let into = |editor: &mut Editor, name: &str| {
        for c in name.chars() {
            editor.on_key(Key::Char(c));
        }
        editor.on_key(Key::Enter);
    };
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    into(&mut editor, "a/");
    for c in "notes".chars() {
        editor.on_key(Key::Char(c));
    }
    frame_kept(&editor, &config, &mut seats);
    editor.on_key(Key::Ctrl('f'));
    let first = frame_kept(&editor, &config, &mut seats);
    let string_ink = first
        .cell(leftmost(&first, "still the string", 24))
        .unwrap()
        .fg;
    assert_ne!(string_ink, ink(&config).text());
    assert_eq!(seats.picker.parses, 1);

    // Out and into `b/` with no frame between: its `notes.py` is code.
    for _ in 0..8 {
        editor.on_key(Key::Backspace);
    }
    into(&mut editor, "../");
    into(&mut editor, "b/");
    for c in "notes".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Ctrl('f'));
    let second = frame_kept(&editor, &config, &mut seats);
    let (x, y) = leftmost(&second, "value_0", 24);
    assert_ne!(
        second.cell((x, y)).unwrap().fg,
        string_ink,
        "a name is not a string"
    );
    assert_eq!(seats.picker.parses, 2, "parsed for itself");

    // And the same file written again while the highlight is away.
    // With its text gone from the pane the parse is gone too.
    for _ in 0..8 {
        editor.on_key(Key::Backspace);
    }
    frame_kept(&editor, &config, &mut seats);
    assert!(
        seats.picker.inks.is_none(),
        "no parse outlives the paged text it is of"
    );
    std::fs::write(dir.join("b").join("notes.py"), &string).unwrap();
    for c in "notes".chars() {
        editor.on_key(Key::Char(c));
    }
    frame_kept(&editor, &config, &mut seats);
    editor.on_key(Key::Ctrl('f'));
    let third = frame_kept(&editor, &config, &mut seats);
    assert_eq!(
        third
            .cell(leftmost(&third, "still the string", 24))
            .unwrap()
            .fg,
        string_ink,
        "a string now"
    );
    assert_eq!(seats.picker.parses, 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The hint row names the paging keys in the frame that draws the
/// preview, and not where no pane is drawn**: in a window too narrow
/// for the pane the keys are not named, and pressed they read nothing.
#[test]
fn the_paging_keys_are_named_with_the_pane_and_not_without_it() {
    let text: String = (0..400)
        .map(|n| format!("row {n:03} of the text\n"))
        .collect();
    let (dir, mut editor) = browsing("named-keys", "long.txt", &text);
    let config = Config::default();
    let named = |editor: &Editor| format!("{:?}", editor.hint()).contains("C-f");
    // The first frame of the entry: the row is drawn before the pane,
    // and says what the pane then showed. The window is wide enough
    // for the folder's name and every key after it.
    assert!(!named(&editor), "nothing drawn yet, nothing known");
    let wide = render_with(&editor, &config, no_ime(), 320, 24);
    assert!(hint_row(&wide).contains("C-f"), "{}", hint_row(&wide));
    assert!(named(&editor));
    // Too narrow for a pane.
    render_with(&editor, &config, no_ime(), 78, 24);
    assert!(!named(&editor));
    let read = (editor.preview_texts_read(), editor.preview_bytes_read());
    editor.on_key(Key::Ctrl('f'));
    assert!(editor.picker_preview_page().is_none());
    assert_eq!(
        (editor.preview_texts_read(), editor.preview_bytes_read()),
        read,
        "nothing read for a pane not drawn"
    );
    // The pane hidden with `C-t` in a wide window: the same.
    editor.on_key(Key::Ctrl('t'));
    let hidden = render_with(&editor, &config, no_ime(), 320, 24);
    assert!(!hint_row(&hidden).contains("C-f"), "{}", hint_row(&hidden));
    editor.on_key(Key::Ctrl('f'));
    assert!(editor.picker_preview_page().is_none());
    // Shown again, the keys are named again and turn the page.
    editor.on_key(Key::Ctrl('t'));
    let shown = render_with(&editor, &config, no_ime(), 320, 24);
    assert!(hint_row(&shown).contains("C-f"), "{}", hint_row(&shown));
    editor.on_key(Key::Ctrl('f'));
    assert!(editor.picker_preview_page().is_some_and(|p| p.first > 0));
    // A short file has no page to turn, and the row says nothing of one.
    for _ in 0..8 {
        editor.on_key(Key::Backspace);
    }
    for c in "plain".chars() {
        editor.on_key(Key::Char(c));
    }
    let short = render_with(&editor, &config, no_ime(), 320, 24);
    assert!(!hint_row(&short).contains("C-f"), "{}", hint_row(&short));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **With the keys on its list (`[editor] picker_browse`) a picker draws
/// no search row and no caret, and the input method does not compose**:
/// the list begins under the top border, in every state. `/` puts the
/// filter line on the command row, 「Filter: 」 and the caret there, the
/// input method composing there and the picker's own hint row gone; a
/// filter kept with `Enter` is a reverse-video mark on the count row,
/// with no caret. Nothing is drawn over the list in any state.
#[test]
fn a_picker_with_the_keys_on_its_list_has_no_search_row_and_no_caret() {
    let dir = icon_fixture("list-keys");
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.set_picker_browse(true);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    let config = Config::default();
    let frame_of = |editor: &Editor, ime: &ImeSession, high: u16| {
        crate::theme::settle(&config, None);
        let mut terminal = Terminal::new(TestBackend::new(100, high)).unwrap();
        let mut viewport = Seats::default();
        terminal
            .draw(|frame| draw(frame, editor, &config, ime, &mut viewport, None))
            .unwrap();
        let at = terminal.get_cursor_position().unwrap();
        (terminal.backend().buffer().clone(), at)
    };
    let frame = |editor: &Editor| frame_of(editor, no_ime(), 24);
    let rows = |buf: &ratatui::buffer::Buffer| -> Vec<String> {
        (0..buf.area.height)
            .map(|y| cells(buf, 0, buf.area.width, y))
            .collect()
    };
    let row_of =
        |buf: &ratatui::buffer::Buffer, what: &str| rows(buf).iter().position(|r| r.contains(what));
    // The column where `what` begins on row `y`, cell by cell.
    let column_of = |buf: &ratatui::buffer::Buffer, y: usize, what: &str| {
        (0..buf.area.width).find(|&x| cells(buf, x, buf.area.width, y as u16).starts_with(what))
    };
    // The command row is the frame's last; the filter line's label.
    let bottom = 23usize;
    let label = say!("picker.filter-label");
    // A row as read, without the cells a wide character's second half
    // and the blanks leave: what the reader sees, letter by letter.
    let squeezed = |row: &str| row.replace(' ', "");
    let tag = label.replace(' ', "");
    // A box drawn inside the list's ring would show as a corner just
    // after the list's wall: none in any state.
    let no_box = |buf: &ratatui::buffer::Buffer| !rows(buf).iter().any(|r| r.contains("│╭"));

    // On the list: no search row, the first entry under the border.
    // `│../` is the entry in the list, not the preview's title of it.
    let (buf, at) = frame(&editor);
    let first = row_of(&buf, "│../").expect("the first entry");
    let top = first - 1;
    assert!(
        rows(&buf)[top].contains('╭'),
        "the list begins under the top border"
    );
    assert_eq!(
        (at.x, at.y),
        (0, 0),
        "nobody set the cursor, so it is hidden"
    );
    assert!(
        !composes_here(&editor),
        "the input method would take j and k"
    );
    assert!(
        !squeezed(&rows(&buf)[bottom]).starts_with(&tag),
        "no filter line on the list"
    );
    assert!(no_box(&buf));
    let whole = editor.picker().map(|p| p.matches().len()).unwrap();
    let hints = rows(&buf)[bottom].clone();

    // Typing: the filter line on the command row with the caret on it;
    // the list has not moved and nothing covers it; and 中文.
    editor.on_key(Key::Char('/'));
    let (buf, at) = frame(&editor);
    assert!(
        squeezed(&rows(&buf)[bottom]).starts_with(&tag),
        "the filter line: {}",
        rows(&buf)[bottom]
    );
    assert!(
        rows(&buf)[bottom].starts_with(label.chars().next().unwrap()),
        "from the row's first cell: {}",
        rows(&buf)[bottom]
    );
    // The hint row begins with the picker's title, a folder here.
    let named = "yumete-icons-list-keys";
    assert!(
        hints.contains(named),
        "the list's hint row names the picker: {hints}"
    );
    assert!(
        !rows(&buf)[bottom].contains(named),
        "the picker's hint row gives way to it: {}",
        rows(&buf)[bottom]
    );
    assert_eq!(
        usize::from(at.y),
        bottom,
        "the caret left the picker for the command row"
    );
    assert_eq!(
        usize::from(at.x),
        yumete_cjk::str_width(&label),
        "after the label"
    );
    assert_eq!(
        row_of(&buf, "│../"),
        Some(first),
        "the list stands where it stood"
    );
    assert!(no_box(&buf));
    assert!(composes_here(&editor));
    for c in "dra".chars() {
        editor.on_key(Key::Char(c));
    }
    let (buf, at) = frame(&editor);
    assert!(
        squeezed(&rows(&buf)[bottom]).starts_with(&format!("{tag}dra")),
        "what is typed: {}",
        rows(&buf)[bottom]
    );
    assert_eq!(
        (usize::from(at.x), usize::from(at.y)),
        (yumete_cjk::str_width(&label) + 3, bottom)
    );
    assert!(
        rows(&buf)[first].contains("│dra"),
        "the narrowed list from the same row: {}",
        rows(&buf)[first]
    );
    assert!(no_box(&buf));

    // A filter kept: the line gone, a mark with the count on the count
    // row under a rule, no caret, and the keys on the list.
    editor.on_key(Key::Enter);
    assert!(editor.picker_lists());
    let narrowed = editor.picker().map(|p| p.matches().len()).unwrap();
    assert!(narrowed > 0 && narrowed < whole);
    let (buf, at) = frame(&editor);
    assert!(
        !squeezed(&rows(&buf)[bottom]).starts_with(&tag),
        "the filter line is gone"
    );
    let count = format!("1/{narrowed}");
    let marked = rows(&buf)
        .iter()
        .position(|r| r.contains("dra") && r.contains(&count))
        .expect("the filter is said on the count row, with its count");
    assert!(marked < bottom, "inside the picker, not on the command row");
    let x = column_of(&buf, marked, "dra").unwrap();
    assert!(
        !buf[(x, marked as u16)]
            .modifier
            .contains(Modifier::REVERSED),
        "not lit"
    );
    assert!(
        rows(&buf)[marked - 1].contains('─'),
        "a rule over it: {}",
        rows(&buf)[marked - 1]
    );
    assert!(
        rows(&buf)[first].contains("│dra"),
        "the list still from the same row"
    );
    assert_eq!((at.x, at.y), (0, 0), "and there is no caret");
    assert!(!composes_here(&editor));
    // `x` clears it: no mark.
    editor.on_key(Key::Char('x'));
    let (buf, _) = frame(&editor);
    assert!(
        !rows(&buf)[marked].contains("dra"),
        "no mark without a filter: {}",
        rows(&buf)[marked]
    );

    // The input method's code shows on the filter line while it is
    // composed, where the caret, and so the system's candidates, stand.
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    editor.on_key(Key::Char('/'));
    assert!(
        composes_here(&editor)
            && ime_handle(
                &mut ime,
                &mut editor,
                KeyCode::Char('b'),
                KeyModifiers::NONE
            )
    );
    let (buf, at) = frame_of(&editor, &ime, 24);
    assert!(
        squeezed(&rows(&buf)[bottom]).starts_with(&format!("{tag}b")),
        "the code on the line: {}",
        rows(&buf)[bottom]
    );
    assert_eq!(usize::from(at.y), bottom);
    assert!(
        ime_handle(&mut ime, &mut editor, KeyCode::Esc, KeyModifiers::NONE),
        "the code put away"
    );
    editor.on_key(Key::Esc);

    // A short picker types its filter on the command row too.
    editor.on_key(Key::Char('/'));
    let (buf, at) = frame_of(&editor, no_ime(), 9);
    assert_eq!(usize::from(at.y), 8, "the command row of a nine-row frame");
    assert!(squeezed(&rows(&buf)[8]).starts_with(&tag));
    editor.on_key(Key::Esc);

    // The setting off: the row and its caret from the start, no line.
    editor.on_key(Key::Esc);
    editor.set_picker_browse(false);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    let (buf, at) = frame(&editor);
    assert_eq!(usize::from(at.y), top + 1);
    assert_eq!(row_of(&buf, "│../"), Some(top + 3));
    assert!(!squeezed(&rows(&buf)[bottom]).starts_with(&tag));
    assert!(composes_here(&editor));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **With no command row (`[editor] command_line = false`) a list's
/// filter is typed on the status line**, where a `:` or `/` is then.
#[test]
fn with_no_command_row_the_filter_line_is_on_the_status_line() {
    let dir = icon_fixture("list-keys-status");
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.set_picker_browse(true);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    editor.on_key(Key::Char('/'));
    editor.on_key(Key::Char('d'));
    let mut config = Config::default();
    config.editor.command_line = false;
    crate::theme::settle(&config, None);
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, &editor, &config, no_ime(), &mut viewport, None))
        .unwrap();
    let at = terminal.get_cursor_position().unwrap();
    let buf = terminal.backend().buffer().clone();
    let label = say!("picker.filter-label");
    let line = cells(&buf, 0, buf.area.width, 23);
    assert!(
        line.replace(' ', "")
            .starts_with(&format!("{}d", label.replace(' ', ""))),
        "the status line takes the filter: {line}"
    );
    assert_eq!(
        (usize::from(at.x), at.y),
        (yumete_cjk::str_width(&label) + 1, 23)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The list never moves when the filter line opens or closes**, and
/// `Esc` on it puts back the entry that was highlighted: nothing is
/// drawn over the list, so its page is the same in every state.
#[test]
fn the_filter_line_never_moves_the_list() {
    let dir = tmp().join(format!("yumete-line-keeps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for n in 1..=42 {
        std::fs::write(dir.join(format!("ch{n:02}.md")), "x\n").unwrap();
    }
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.set_picker_browse(true);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    let config = Config::default();
    crate::theme::settle(&config, None);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let mut viewport = Seats::default();
    // Every row of the list, read off the frame.
    let mut list = |editor: &Editor| -> Vec<String> {
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut viewport, None))
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        let rows: Vec<String> = (0..buf.area.height)
            .map(|y| cells(&buf, 0, buf.area.width, y))
            .collect();
        let top = rows
            .iter()
            .position(|r| r.contains('╭'))
            .expect("the picker's border");
        rows[top + 1..top + 20]
            .iter()
            .map(|row| {
                let at = row.find('│').map_or(0, |i| i + '│'.len_utf8());
                row[at..]
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    };
    let chosen = |editor: &Editor| {
        editor
            .picker()
            .and_then(|p| p.chosen())
            .map(|i| i.label().to_string())
    };
    // A highlight near the foot of the page, where a box would have
    // covered it, then `/`: the list is row for row the same.
    for _ in 0..19 {
        editor.on_key(Key::Char('j'));
    }
    let before = chosen(&editor);
    let shown = list(&editor);
    editor.on_key(Key::Char('/'));
    assert_eq!(list(&editor), shown, "the filter line opened");
    editor.on_key(Key::Esc);
    assert_eq!(chosen(&editor), before, "the entry highlighted before `/`");
    assert_eq!(list(&editor), shown, "the filter line closed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The filter line's right end names what `Enter` and `Esc` do there,
/// then the 中/英 tag**, as a `/` line stands its tag, on the command row
/// and on the status line where there is none; the keys give way first
/// when what is typed needs the room, and a caret at the end of a query
/// that fills the row stands after its last character.
#[test]
fn the_filter_line_names_its_keys_and_the_language_at_its_right_end() {
    let dir = icon_fixture("list-keys-right");
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.set_picker_browse(true);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    editor.on_key(Key::Char('/'));
    let ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧\n");
    let keep = say!("hint.picker.keep-filter").replace(' ', "");
    let cancel = say!("hint.picker.cancel-search").replace(' ', "");
    let line_of = |editor: &Editor, ime: &ImeSession, wide: u16, command_line: bool| {
        let mut config = Config::default();
        config.editor.command_line = command_line;
        crate::theme::settle(&config, None);
        let mut terminal = Terminal::new(TestBackend::new(wide, 24)).unwrap();
        let mut viewport = Seats::default();
        terminal
            .draw(|frame| draw(frame, editor, &config, ime, &mut viewport, None))
            .unwrap();
        let at = terminal.get_cursor_position().unwrap();
        let buf = terminal.backend().buffer().clone();
        (cells(&buf, 0, buf.area.width, 23), buf, at)
    };
    // The command row, then the status line with no command row.
    for command_line in [true, false] {
        let (line, ..) = line_of(&editor, &ime, 100, command_line);
        let squeezed = line.replace(' ', "");
        assert!(
            squeezed.contains(&format!("Enter{keep}")),
            "Enter's cell: {line}"
        );
        assert!(
            squeezed.contains(&format!("Esc{cancel}")),
            "Esc's cell: {line}"
        );
        assert!(
            line.trim_end().ends_with(']') && line.contains("[中"),
            "the tag at the right end: {line}"
        );
        let keys_at = squeezed.find(&keep).unwrap();
        let tag_at = squeezed.find("[中").unwrap();
        assert!(keys_at < tag_at, "the keys before the tag: {line}");
    }
    // At 80 columns a long query takes the room: the keys go first, the
    // tag stays.
    for c in "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz".chars() {
        editor.on_key(Key::Char(c));
    }
    let (line, ..) = line_of(&editor, &ime, 80, true);
    assert!(
        !line.replace(' ', "").contains(&keep),
        "the keys gave way: {line}"
    );
    assert!(line.contains("[中"), "the tag stays: {line}");
    // A query longer than the row: the caret after its last character,
    // on a blank cell, not on the character.
    for c in "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz".chars() {
        editor.on_key(Key::Char(c));
    }
    let (line, buf, at) = line_of(&editor, no_ime(), 80, true);
    assert_eq!(at.y, 23);
    assert!(at.x < 80, "inside the row: {line}");
    assert_eq!(
        buf[(at.x, 23)].symbol(),
        " ",
        "after the last character: {line}"
    );
    assert_eq!(
        buf[(at.x - 1, 23)].symbol(),
        "z",
        "which is drawn just before it: {line}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **With no command row and two windows, the filter is typed on the
/// status line of the window with the keys**, and that status line is
/// itself again after `Enter` and after `Esc`.
#[test]
fn with_no_command_row_and_a_split_the_filter_line_is_the_live_windows_status_line() {
    let dir = icon_fixture("list-keys-split");
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.set_picker_browse(true);
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('v'));
    let mut config = Config::default();
    config.editor.command_line = false;
    let label = say!("picker.filter-label").replace(' ', "");
    let status_of = |editor: &Editor| {
        crate::theme::settle(&config, None);
        let mut terminal = Terminal::new(TestBackend::new(120, 24)).unwrap();
        let mut viewport = Seats::default();
        terminal
            .draw(|frame| draw(frame, editor, &config, no_ime(), &mut viewport, None))
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        cells(&buf, 0, buf.area.width, 23)
    };
    let calm = status_of(&editor);
    assert!(!calm.replace(' ', "").contains(&label));
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    editor.on_key(Key::Char('/'));
    editor.on_key(Key::Char('d'));
    let typing = status_of(&editor);
    assert!(
        typing.replace(' ', "").contains(&format!("{label}d")),
        "the live window's status line: {typing}"
    );
    editor.on_key(Key::Enter);
    let kept = status_of(&editor);
    assert!(
        !kept.replace(' ', "").contains(&label),
        "a status line again after Enter: {kept}"
    );
    editor.on_key(Key::Char('/'));
    editor.on_key(Key::Esc);
    let back = status_of(&editor);
    assert!(
        !back.replace(' ', "").contains(&label),
        "and after Esc: {back}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **With `[editor] picker_browse` off the filter line's paths draw
/// nothing**: a picker opened, typed into and walked draws the same
/// frame whether or not the setting was ever turned on before it.
#[test]
fn with_the_setting_off_a_picker_draws_the_same_whole_frame() {
    let dir = icon_fixture("list-keys-off");
    let config = Config::default();
    let frame_of = |touched: bool| {
        let mut editor = Editor::new();
        editor.set_root(&dir);
        if touched {
            editor.set_picker_browse(true);
            editor.set_picker_browse(false);
        }
        editor.on_key(Key::Char(' '));
        editor.on_key(Key::Char('e'));
        for c in "/dr".chars() {
            editor.on_key(Key::Char(c));
        }
        editor.on_key(Key::Tab);
        assert!(editor.filter_line_keys().is_none());
        render_with(&editor, &config, no_ime(), 100, 24)
    };
    assert_eq!(frame_of(false), frame_of(true));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The mark of a filter names the key that clears it as bound**, and
/// no key when none is.
#[test]
fn the_filter_mark_names_the_key_that_clears_it() {
    let dir = icon_fixture("mark-key");
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.set_picker_browse(true);
    let bind = |editor: &mut Editor, pairs: &[(&str, &str)]| {
        let lines: std::collections::HashMap<String, String> = pairs
            .iter()
            .map(|(k, c)| (k.to_string(), c.to_string()))
            .collect();
        editor.set_place_bindings(yumete_core::actions::Place::PickerList, lines);
    };
    // Compared without blanks: a wide character is drawn with its
    // second cell after it.
    let bare = |text: &str| text.replace(' ', "");
    let mark_row = |editor: &Editor| -> String {
        let buf = render_with(editor, &Config::default(), no_ime(), 100, 24);
        (0..buf.area.height)
            .map(|y| bare(&cells(&buf, 0, buf.area.width, y)))
            .find(|r| r.contains(&bare(&say!("picker.filter-mark", "dra"))))
            .unwrap_or_default()
    };
    bind(&mut editor, &[("u", "clear_filter")]);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    for c in "/dra".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Enter);
    let row = mark_row(&editor);
    assert!(
        row.contains(&bare(&say!("picker.filter-clear", "xu"))),
        "both keys that clear it: {row}"
    );
    // `x` given to another command: only `u` is named.
    editor.on_key(Key::Esc);
    bind(
        &mut editor,
        &[("x", "move_line_down"), ("u", "clear_filter")],
    );
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    for c in "/dra".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Enter);
    let row = mark_row(&editor);
    assert!(row.contains("dra"), "the mark is there: {row}");
    assert!(
        row.contains(&bare(&say!("picker.filter-clear", "u"))),
        "the key that still clears it: {row}"
    );
    assert!(
        !row.contains(&bare(&say!("picker.filter-clear", "xu"))),
        "and not the key given away: {row}"
    );
    // With no key left to clear it, the mark names none.
    editor.on_key(Key::Esc);
    bind(
        &mut editor,
        &[("x", "move_line_down"), ("u", "move_line_up")],
    );
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    for c in "/dra".chars() {
        editor.on_key(Key::Char(c));
    }
    editor.on_key(Key::Enter);
    let row = mark_row(&editor);
    assert!(row.contains("dra"), "the mark is there: {row}");
    assert!(
        !row.contains(&bare(&say!("picker.filter-clear", ""))),
        "with no hint: {row}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`C-c` on a picker list's filter line puts a half-typed code away
/// first**, as `Esc` does: the line stays open, and only the next press
/// leaves it, so no code is left in the engine for the list, where
/// nothing composes, or for Insert later.
#[test]
fn c_c_on_the_filter_line_drops_the_code_before_it_leaves() {
    let dir = icon_fixture("list-keys-cc");
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.set_picker_browse(true);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    editor.on_key(Key::Char('/'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八 巴\n");
    let press = |ime: &mut ImeSession, editor: &mut Editor, code: KeyCode, mods: KeyModifiers| {
        if !(composes_here(editor) && ime_handle(ime, editor, code, mods)) {
            if let Some(key) = map_key(code, mods) {
                editor.on_key(key);
            }
        }
    };
    press(
        &mut ime,
        &mut editor,
        KeyCode::Char('b'),
        KeyModifiers::NONE,
    );
    assert!(ime.is_composing());
    press(
        &mut ime,
        &mut editor,
        KeyCode::Char('c'),
        KeyModifiers::CONTROL,
    );
    assert!(!ime.is_composing(), "the code is put away");
    assert!(editor.picker_box_is_a_search(), "and the box is still open");
    press(
        &mut ime,
        &mut editor,
        KeyCode::Char('c'),
        KeyModifiers::CONTROL,
    );
    assert!(editor.picker_lists(), "the next press leaves for the list");
    assert!(!ime.is_composing());
    // With the setting off `C-c` is what it was: past the engine, and the
    // picker closes.
    editor.on_key(Key::Esc);
    editor.set_picker_browse(false);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    press(
        &mut ime,
        &mut editor,
        KeyCode::Char('b'),
        KeyModifiers::NONE,
    );
    assert!(!ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char('c'),
        KeyModifiers::CONTROL
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The sidebar's tree: a file's tag after its indent, a folder's
/// glyph in the folder's gold** (#1040). Letters leave a folder blank,
/// and its name still lines up with the files' names.
#[test]
fn icons_mark_the_files_in_the_sidebar_tree() {
    let dir = icon_fixture("sidebar");
    let mut editor = editor_with("一行");
    editor.open_sidebar_at(&dir);
    let panel = editor.panel(yumete_core::sidebar::Side::Left).unwrap();
    let chosen = panel.rows()[panel.selected()].name.clone();

    let plain = render_with(&editor, &Config::default(), no_ime(), 80, 14);
    let mut ascii_config = Config::default();
    ascii_config.editor.icons = yumete_config::Icons::Ascii;
    let ascii = render_with(&editor, &ascii_config, no_ime(), 80, 14);
    let mut nerd_config = Config::default();
    nerd_config.editor.icons = yumete_config::Icons::Nerd;
    let nerd = render_with(&editor, &nerd_config, no_ime(), 80, 14);
    let ink = ink(&ascii_config);

    let (px, py) = leftmost(&plain, "draft.md", 12);
    let (x, y) = leftmost(&ascii, "draft.md", 12);
    assert_eq!((x, y), (px + 3, py), "three cells further in");
    assert_eq!(cells(&ascii, x - 3, x, y), "MD ");
    if chosen != "draft.md" {
        assert_eq!(
            ascii.cell((x - 3, y)).unwrap().fg,
            ink.quiet(),
            "the quiet ink"
        );
    }
    let (dx, dy) = leftmost(&ascii, "drafts", 12);
    assert_eq!(dx, x, "a folder's name lines up with a file's");
    assert_eq!(cells(&ascii, dx - 3, dx, dy), "   ", "no tag for a folder");
    assert_eq!(cells(&ascii, dx - 5, dx - 3, dy), "▸ ", "its mark stays");

    let (nx, ny) = leftmost(&nerd, "drafts", 12);
    assert_eq!(nx, dx);
    let folder = nerd.cell((nx - 3, ny)).unwrap();
    assert_eq!(folder.symbol(), yumete_core::icons::FOLDER.to_string());
    if chosen != "drafts" {
        assert_eq!(folder.fg, ink.gold(), "the folder's own gold");
    }
    let (fx, fy) = leftmost(&nerd, "main.rs", 12);
    assert_eq!(nerd.cell((fx - 3, fy)).unwrap().symbol(), "\u{f1617}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A tab carries its file's icon, and a click still finds the tab**
/// (#1040): the bar is measured from the same label it draws.
#[test]
fn icons_go_on_the_tabs_and_the_clicks_follow_them() {
    let dir = icon_fixture("tabs");
    let mut editor = Editor::new();
    editor.open_file(dir.join("draft.md")).unwrap();
    editor.open_file(dir.join("main.rs")).unwrap();
    let mut config = Config::default();
    config.editor.icons = yumete_config::Icons::Ascii;
    let buf = render_with(&editor, &config, no_ime(), 80, 12);
    let area = page_areas(&editor, &config, Rect::new(0, 0, 80, 12), 0).tabs;
    let spans = tab_spans(&editor, config.editor.icons, area);
    assert_eq!(spans.len(), 2);
    for ((x, w, i), want) in spans.into_iter().zip([" MD draft.md ", " RS main.rs "]) {
        assert_eq!(cells(&buf, x, x + w, area.y), want, "tab {i}");
    }
    let plain = tab_spans(&editor, yumete_config::Icons::None, area);
    assert_eq!(plain[0].1, " draft.md ".len() as u16, "no icon when off");

    // And the buffer picker, `空格 b`, takes each buffer's from its file.
    config.editor.tabs = yumete_config::Tabs::Never;
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('b'));
    let buf = render_with(&editor, &config, no_ime(), 100, 24);
    let (x, y) = leftmost(&buf, "main.rs", 22);
    assert_eq!(cells(&buf, x - 3, x, y), "RS ");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A query that matches nothing, and the frame still draws**.
///
/// The hint row goes on the end of the footer, so the caret's column
/// must not be worked out by subtracting byte lengths from the whole of
/// it — anything after the query would put the index inside a 漢字 and
/// the editor would panic **while drawing**, which is the one place a
/// panic takes the session with it (`space f j j Esc` quits).
///
/// 挑選器只有一層，所以 `jj` 直接打進查詢框。
#[test]
fn the_picker_draws_with_a_query_that_matches_nothing() {
    let mut editor = Editor::new();
    let config = Config::default();
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('f'));
    for c in "jj".chars() {
        editor.on_key(Key::Char(c));
    }
    assert!(editor.picker().is_some(), "窗還開着");
    // Panicked here before the fix, whatever the query matched.
    let text = buffer_to_text(&render_with(&editor, &config, no_ime(), 80, 24));
    assert!(text.contains("jj"), "the query is drawn: {text}");
    // **And the box keeps its shape with nothing in it** — the query
    // matches no file, and the panel is still a panel, with the reason
    // written in it.
    assert!(
        text.contains(&yumete_core::say!("picker.nothing-matched")),
        "{text}"
    );
}

/// **名單一頁一頁地讓，高亮不釘在最後一行**。
///
/// Warning: 第一行若取 `at - (deep - 1)`，往下走過一屏之後高亮永遠貼着底邊，
/// 被選中的那一條後面還有什麼一條都看不見。helix 的擺法是 `cursor - cursor % rows`
/// ——窗口停着，高亮在這一頁裏走。
#[test]
fn the_pickers_list_turns_by_pages_instead_of_dragging_the_bottom_row() {
    let root = tmp().join(format!("yumete-picker-pages-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("make the fixture");
    for n in 1..=40 {
        std::fs::write(root.join(format!("ch{n:02}.md")), "一行\n").expect("write");
    }
    let mut editor = Editor::new();
    let config = Config::default();
    editor.open_file_picker_with("", root.clone(), yumete_core::editor::Sieve::default());
    // 走查跑在旁邊，而這裏沒有主循環替它收（同 `wait_for_the_search`）。
    editor.wait_for_the_picker();
    // `Tab` 走一條，不是 `j`——`j` 是查詢詞裏的一個字母。
    for _ in 0..20 {
        editor.on_key(Key::Tab);
    }
    let text = buffer_to_text(&render_with(&editor, &config, no_ime(), 80, 24));
    assert!(text.contains("ch21.md"), "站着的那一條在上面：{text}");
    // 二十四行的窗口上名單十四行深，高亮在第二十一條：一頁一頁地讓是
    // 第十五到第二十八條，所以它**後面**還有七條看得見。貼底的擺法會是
    // 「第八到第二十一條」，高亮是最後一行，底下一條都沒有。
    assert!(text.contains("ch28.md"), "後面那幾條也畫得出來：{text}");
    assert!(!text.contains("ch08.md"), "前一頁不畫了：{text}");
    let _ = std::fs::remove_dir_all(&root);
}

/// **搜索面板矮下去的時候不許畫到邊欄的標籤行上**。
///
/// `switch()` 和 `draw_box()` 各要一道閘：位置/包含/排除三格在最下面，
/// 10 到 12 行的窗口裏沒有閘它們就畫在「Tab 文件 > …」那一行上。金色的號碼
/// 是另一支畫的，所以要分開攔。
#[test]
fn the_search_panel_stays_off_the_tab_row() {
    let config = Config::default();
    for height in 9..=14u16 {
        let mut ed = Editor::new();
        ed.on_key(Key::Char(' '));
        ed.on_key(Key::Char('/'));
        ed.on_key(Key::Esc);
        // 換到走磁碟的範圍，底下那三格纔畫得出來。
        ed.on_key(Key::Char('6'));
        ed.on_key(Key::Char('6'));
        let text = buffer_to_text(&render_with(&ed, &config, no_ime(), 90, height));
        let tabs = text
            .lines()
            .find(|r| r.contains("Tab "))
            .unwrap_or_else(|| panic!("{height} 行：找不到標籤那一行\n{text}"));
        // Warning: **框自己的牆和角不算「畫上去的東西」**（有焦點那一圈是
        // 雙線，底邊左端就是一個 `╚`，只 `trim` 不夠）。攔的是面板那三格的內容。
        let head: String = tabs
            .chars()
            .take_while(|c| *c != 'T')
            .filter(|c| !"║│╚╰╔╭ ".contains(*c))
            .collect();
        assert!(
            head.is_empty(),
            "{height} 行：標籤那一行前面畫了「{head}」\n{text}"
        );
    }
}

/// **面板矮下去的時候一樣樣讓，不許畫到邊框上**。
///
/// 有查詢框和橫線，`deep` 若寫死成 `rows - 5`，四行的時候腳注畫在橫線
/// 上、「沒有符合的」畫在下邊框上；五行的時候那兩句疊在同一行。
#[test]
fn the_picker_keeps_its_shape_when_the_window_is_short() {
    let config = Config::default();
    for height in 6..=10u16 {
        let mut editor = Editor::new();
        editor.on_key(Key::Char(' '));
        editor.on_key(Key::Char('f'));
        let text = buffer_to_text(&render_with(&editor, &config, no_ime(), 40, height));
        let rows: Vec<&str> = text.lines().collect();
        // 最後一道邊框那一行上只許有邊框。
        let bottom = rows
            .iter()
            .rposition(|r| r.contains('╰'))
            .unwrap_or_else(|| panic!("{height} 行：找不到下邊框\n{text}"));
        let drawn: String = rows[bottom]
            .chars()
            .filter(|c| !"╰╯─ ".contains(*c))
            .collect();
        assert!(
            drawn.is_empty(),
            "{height} 行：下邊框上畫了「{drawn}」\n{text}"
        );
        // 橫線那一行上也只許有橫線。
        if let Some(ruled) = rows.iter().position(|r| r.contains('├')) {
            let on_it: String = rows[ruled]
                .chars()
                .filter(|c| !"├┤─ ".contains(*c))
                .collect();
            assert!(
                on_it.is_empty(),
                "{height} 行：橫線上畫了「{on_it}」\n{text}"
            );
        }
    }
}

/// **挑選器搜索框裏的光標跟着 `←`/`→` 走**。
///
/// 挑選器只有打字一層：挪光標的是方向鍵，`h` 和 `l` 是查詢詞裏的字母，
/// 而形狀一律是豎線。
#[test]
fn the_pickers_caret_sits_on_the_character_it_is_standing_on() {
    let mut editor = Editor::new();
    let config = Config::default();
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('f'));
    for c in "this".chars() {
        editor.on_key(Key::Char(c));
    }
    let (_, typing) = render_caret(&editor, &config, 80, 24);
    let typing = typing.expect("打字的時候有光標");

    // Warning: **`←` 要把它往左挪一格。**
    editor.on_key(Key::Left);
    let moved = render_caret(&editor, &config, 80, 24)
        .1
        .expect("框裏有光標");
    assert_eq!(moved.x, typing.x - 1, "← 往左一格");
    assert_eq!(moved.y, typing.y, "還在那一行");
    editor.on_key(Key::Right);
    let (_, back) = render_caret(&editor, &config, 80, 24);
    assert_eq!(back, Some(typing), "→ 回去");

    // `h` 不挪光標了，它是查詢詞裏的一個字母。
    editor.on_key(Key::Char('h'));
    assert_eq!(editor.picker().map(|p| p.query()), Some("thish"));

    // 形狀：一層，一律是豎線。
    assert_eq!(
        format!("{}", caret_shape(editor.mode(), false, false)),
        format!("{}", SetCursorStyle::SteadyBar),
        "挑選器一律是豎線"
    );
}

/// **挑選器一開，每一扇窗的狀態行都跟着正文退後**，只有命令行不退；而狀態行
/// 上的字不變——不寫 `PIC`，照舊說它那扇窗。關掉之後一格不差地回來。
#[test]
fn every_status_line_stands_back_behind_the_picker() {
    let config = Config::default();
    let mut ed = editor_with("一行字\n兩行字\n");
    ed.execute(":vsplit").unwrap();
    let (w, h) = (100, 30);
    let areas = page_areas(&ed, &config, Rect::new(0, 0, w, h), 0);
    assert_eq!(areas.lines.len(), 2, "two windows, two status lines");
    assert_eq!(areas.command.height, 1, "a command row");
    let cells = |r: Rect| -> Vec<(u16, u16)> {
        (r.y..r.y + r.height)
            .flat_map(|y| (r.x..r.x + r.width).map(move |x| (x, y)))
            .collect()
    };
    let closed = render(&ed, &config, w, h);
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('b'));
    assert_eq!(ed.mode(), Mode::Picker, "the buffer picker is open");
    let open = render(&ed, &config, w, h);
    assert!(
        !buffer_to_text(&open).contains("PIC"),
        "no picker word anywhere"
    );
    for line in &areas.lines {
        assert_eq!(
            row_text(&open, line.y),
            row_text(&closed, line.y),
            "the same words"
        );
        // The cell after a wide 字 is left in the terminal's colours, which
        // nothing mixes.
        let painted =
            |&(x, y): &(u16, u16)| matches!(closed[(x, y)].style().fg, Some(Color::Rgb(..)));
        for (x, y) in cells(*line).into_iter().filter(painted) {
            let (was, now) = (closed[(x, y)].style(), open[(x, y)].style());
            assert_ne!(
                (was.fg, was.bg),
                (now.fg, now.bg),
                "({x},{y}) of a status line stands back"
            );
        }
    }
    // Its words change (the picker's keys are written there), its ground
    // does not.
    let paper = ink(&config).page().bg;
    let grounds: Vec<_> = cells(areas.command)
        .into_iter()
        .filter_map(|(x, y)| {
            open[(x, y)]
                .style()
                .bg
                .filter(|bg| matches!(bg, Color::Rgb(..)))
        })
        .collect();
    assert!(!grounds.is_empty(), "the command row is painted");
    assert!(
        grounds.iter().all(|bg| Some(*bg) == paper),
        "the command row does not stand back: {grounds:?}"
    );
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal);
    let again = render(&ed, &config, w, h);
    for line in &areas.lines {
        for (x, y) in cells(*line) {
            assert_eq!(
                again[(x, y)],
                closed[(x, y)],
                "({x},{y}) comes back as it was"
            );
        }
    }
}

/// **選中那一條畫成選中的樣子**。
///
/// 挑選器只有一層，**鍵永遠在搜索框裏**，單子不是鍵去得了的地方——整條反白
/// 說不出「鍵在這兒」，剩下的唯一意思就是「選中的是這一條」。沒有第二個地方
/// 可去，就沒有要避的混淆，所以這一格不畫成淡的。
#[test]
fn the_picked_row_wears_the_selection_ground() {
    let config = Config::default();
    let ink = ink(&config);
    let grounds = |ed: &Editor| -> Vec<ratatui::style::Color> {
        let frame = render_with(ed, &config, no_ime(), 80, 24);
        frame
            .content()
            .iter()
            .filter_map(|cell| cell.style().bg)
            .collect()
    };
    let mut ed = Editor::new();
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('f'));
    assert!(ed.picker().is_some(), "空格 f 開得了挑選器");
    ed.wait_for_the_picker();
    let lit = ink.at(yumete_config::rung::SELECTION);
    let fresh = grounds(&ed);
    assert!(fresh.contains(&lit), "開門那一下第一條就選着，而且看得出來");
    assert!(
        !fresh.contains(&ink.at(yumete_config::rung::BAND)),
        "不再是淡的那一檔"
    );
    // 打過字、走過一條，照樣是選中那一種。
    ed.on_key(Key::Char('m'));
    ed.on_key(Key::Tab);
    assert!(grounds(&ed).contains(&lit), "走一條也畫得出來");
    // 而它**還是選着的**——`Enter` 照舊開得了它。
    assert!(ed.picker().expect("開着").chosen().is_some(), "照舊預選着");
}

/// **查詢框裏打滿中文，光標不許跑到框外面**。
///
/// Warning: 那一行不能整條畫出去、光標也整條算出去：`put_text` 把越過右牆那一截
/// 悄悄截掉，而光標那一格照整條算。搜索面板那三格用的是同一個辦法（`window_on`）。
#[test]
fn the_pickers_query_box_keeps_the_caret_inside_it() {
    let mut editor = Editor::new();
    let config = Config::default();
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('f'));
    editor.on_key(Key::Char('i'));
    // 一列二十四格，一個漢字兩格——二十個字遠遠超過框的寬度。
    for c in "一二三四五六七八九十百千萬億兆京垓秭穰".chars() {
        editor.on_key(Key::Char(c));
    }
    let (frame, caret) = render_caret(&editor, &config, 80, 24);
    let caret = caret.expect("打字的時候有光標");
    // 框在哪一列：名單那一半的右牆就是 `limit`，照 `draw_picker` 自己那一套
    // 算（頁腳佔最後一行，所以它能用的那一塊高 23）。
    let room = Rect::new(0, 0, 80, 23);
    let box_ = crate::chrome::place(
        room,
        picker_box(room).expect("面板擺得下"),
        crate::chrome::Anchor::Centre,
    )
    .expect("面板擺得下");
    let names = match box_.width > PICKER_PREVIEW_MIN_WIDTH {
        true => (box_.width * 2 / 5).max(24),
        false => box_.width,
    };
    let limit = box_.x + names - 1;
    assert!(
        caret.x < limit,
        "光標在框裏（第 {} 欄，牆在 {limit}）",
        caret.x
    );
    // 而且它停在最後打進去的那個字上——窗口貼着光標往左展。
    let row = buffer_to_text(&frame)
        .lines()
        .nth(caret.y as usize)
        .expect("那一行畫出來了")
        .to_string();
    assert!(row.contains('穰'), "看得見的是打的那幾個字：{row}");
}

/// **挑選器開門就收中文**。
///
/// 開門就是查詢框，第一下按鍵就該能打中文，而中文檔名正是這一扇存在的理由。
#[test]
fn the_picker_composes_from_the_first_keystroke() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('f'));
    assert!(editor.picker().is_some(), "the picker is open");
    assert!(composes_here(&editor), "開門就在框裏，框收中文");
    // 打過字還是收，`Esc` 關掉之後回正文那一套。
    editor.on_key(Key::Char('x'));
    assert!(composes_here(&editor), "the query takes 中文");
    editor.on_key(Key::Esc);
    assert!(editor.picker().is_none(), "Esc 一下就關");
    assert!(!composes_here(&editor), "回 Normal，鍵不再是字");
}

/// **一趟走得久的搜索要看得出它在動**（§5.101）。
///
/// 一個 `-uu` 開着的大資料夾（二十多萬個檔、幾十 GB）頭一處命中可以在一分鐘
/// 開外——搜索沒壞，但一聲不吭就像壞了。
#[test]
fn the_panel_says_which_file_the_walk_is_on() {
    let dir = tmp().join(format!("yumete-going-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // 夠多的檔，走查纔來得及被看見還在走。
    std::fs::create_dir_all(dir.join("深")).unwrap();
    for n in 0..4000 {
        std::fs::write(
            dir.join("深").join(format!("第{n:04}章.md")),
            "那年冬天。\n",
        )
        .unwrap();
    }

    let config = Config::default();
    let mut editor = editor_with("那年冬天。\n");
    editor.set_root(&dir);
    editor.execute(":search").unwrap();
    editor.search_mut().query = "冬天".to_string();
    editor.search_mut().scope = yumete_core::search_panel::Where::Working;
    // 前端那一條路：先欠着，再在背景裏還——`--grep --open` 走的就是它。
    editor.run_owed_search();
    // 等走查真的動起來（它在旁邊那條線程上）。
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while editor.search_progress().1.is_empty() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let (looked, at) = editor.search_progress();
    assert!(!at.is_empty(), "走查要說得出它在看哪一個檔");
    assert!(editor.still_searching(), "四千個檔，這時候還沒走完");

    let buffer = render_with(&editor, &config, no_ime(), 90, 30);
    let whole = buffer_to_text(&buffer).replace(' ', "");
    // **窄的邊欄裏先保住數目，路徑摺掉**：會跳的那個數字就是「它還活着」，
    // 而路徑是錦上添花——整行裝不下的時候後半截讓位。
    assert!(
        whole.contains("已搜"),
        "面板底下要有那一行（看過 {looked} 個，在 {at}）：{whole:?}"
    );
    // 單線，不是雙線——那一道是分隔，不是這一塊有焦點。
    assert!(
        whole.contains('├') || whole.contains('╠'),
        "那一行上面要有一道線"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **走查還在跑的時候，腳注上兩個記號**。
///
/// `+` 說「這個數還會漲」，轉圈說「正在做事」。走完兩個一起收，只剩一個乾淨的數目。
///
/// Warning: **這一格不靠時序。** 收是主循環（或者 `wait_for_the_picker`）做的事，而
/// 這裏誰都還沒收過——所以「名單還是空的、走查還在跑」是確定的，不是賭線程慢。
#[test]
fn the_pickers_footnote_says_the_walk_is_still_going() {
    let dir = tmp().join(format!("yumete-picker-spin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make the fixture");
    std::fs::write(dir.join("一.md"), "一行\n").expect("write");
    let config = Config::default();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('f'));
    let going = buffer_to_text(&render_with(&ed, &config, no_ime(), 80, 24));
    assert!(
        going.contains("0/0+"),
        "名單還空着，而那個 + 說它會漲：{going}"
    );
    let turning = (0..8).any(|k| {
        let was = std::time::Instant::now() - crate::spinner::TICK * k;
        going.contains(crate::spinner::frame(Some(was)))
    });
    assert!(turning, "八格裏有一格畫在上面：{going}");

    ed.wait_for_the_picker();
    let done = buffer_to_text(&render_with(&ed, &config, no_ime(), 80, 24));
    assert!(done.contains("1/1"), "走完了，一條：{done}");
    assert!(!done.contains("1/1+"), "沒有半截那個記號了：{done}");
    assert!(
        !(0..8).any(|k| {
            let was = std::time::Instant::now() - crate::spinner::TICK * k;
            done.contains(crate::spinner::frame(Some(was)))
        }),
        "圈也收了：{done}"
    );
    std::fs::remove_dir_all(&dir).ok();
}
