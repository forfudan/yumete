//! What a language server answers: diagnostics, hovers and the docs float,
//! signatures and overloads, and the info slot they share.

use super::*;

/// **光標在同一個名字裏走，那一則說明不收也不重問**。
///
/// 在同一個標識符裏挪光標，說明留在屏幕上——收了再問是很没效率的。服務器說得出它
/// 說的是哪一段（`Hover.range`，rust-analyzer 與 mojo-lsp-server 量過都給），所以
/// 判準是那一段，不是「還在問過的那一個字上」。
#[test]
fn a_hover_stays_while_the_cursor_walks_the_thing_it_describes() {
    use crate::lsp::{Over, Told};
    let mut ed = typed("let n = counted(x)\n");
    ed.set_syntax(crate::syntax::Syntax::Code(crate::code::Language::Rust));
    // `counted` 坐在第 8..15 個字上。
    let line = "let n = counted(x)";
    let (from, to) = (
        line.find("counted").unwrap(),
        line.find("counted").unwrap() + 7,
    );
    ed.goto_line(1);
    for _ in 0..from {
        ed.on_key(Key::Char('l'));
    }
    assert_eq!(ed.cursor(), from, "站在名字頭上");

    ed.show_hover(Told {
        text: "fn counted(text: &str) -> usize".to_string(),
        markdown: false,
        over: Some(Over {
            from: (0, from),
            to: (0, to),
        }),
        ..Told::default()
    });
    assert!(ed.hover_here().is_some(), "問到了");

    // 在名字裏走：那一則照舊在，而且不再欠一次問。
    for step in 1..(to - from) {
        ed.on_key(Key::Char('l'));
        assert_eq!(ed.cursor(), from + step);
        assert!(ed.hover_here().is_some(), "走到第 {step} 格還在");
        assert_eq!(ed.docs_owed(), None, "第 {step} 格不必重問");
    }

    // 走出去：收掉。
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.cursor(), to, "出了那個名字");
    assert!(ed.hover_here().is_none(), "走出去就收");
}

#[test]
fn space_h_selects_every_place_the_server_names() {
    // helix's `select_references_to_symbol_under_cursor`: the server's
    // `documentHighlight` spans become the selections.
    use crate::lsp::Span;
    let dir = tmp().join(format!("yumete-space-h-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "let n = 1;\nn + n\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "j");
    type_keys(&mut ed, " h");
    let (_, line, column) = ed.take_highlights_query().expect("asked");
    assert_eq!((line, column), (1, 0));
    ed.show_highlights(vec![
        Span {
            from: (0, 4),
            to: (0, 5),
        },
        Span {
            from: (1, 0),
            to: (1, 1),
        },
        Span {
            from: (1, 4),
            to: (1, 5),
        },
    ]);
    assert_eq!(ed.sel.len(), 3);
    assert_eq!(ed.cursor(), 11, "the one the caret was on is primary");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn equals_asks_the_server_to_format_the_selection() {
    // helix's `=` (`format_selections`).
    use crate::lsp::TextEdit;
    let dir = tmp().join(format!("yumete-equals-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn  a(){}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "x=");
    let (_, from, to, ..) = ed.take_format_query().expect("asked");
    assert_eq!((from, to), ((0, 0), (1, 0)));
    let edit = |from, to, text: &str| TextEdit {
        path: std::path::PathBuf::new(),
        from,
        to,
        text: text.into(),
    };
    ed.formatted(
        vec![edit((0, 2), (0, 4), " "), edit((0, 7), (0, 7), " ")],
        None,
    );
    assert_eq!(ed.current_buffer().text(), "fn a() {}\n", "{}", ed.status());
    // An answer for a text that has since changed is dropped.
    press(&mut ed, "=");
    let _ = ed.take_format_query();
    press(&mut ed, "ia\u{1b}");
    ed.formatted(vec![edit((0, 0), (0, 0), "zz")], None);
    assert!(!ed.current_buffer().text().contains("zz"));
    // Two selections: one at a time, as helix.
    press(&mut ed, "C=");
    assert!(ed.take_format_query().is_none(), "{}", ed.status());
    // vim's `=` is not helix's.
    let mut vim = typed_vim("甲\n");
    press(&mut vim, "=");
    assert!(vim.take_format_query().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **光標這一行上，服務器說的話**。
///
/// 一行是紅的，要知道它是什麽錯：號碼旁邊那一格只說得出有多響，說不出是什麽——這
/// 一支是浮框要畫的那一條。
#[test]
fn the_line_the_cursor_is_on_says_what_the_server_said() {
    use crate::problem::{Problem, Severity};
    let said = |line: usize, severity: Severity, message: &str, who: Option<&str>| Problem {
        line,
        utf16_column: 0,
        severity,
        message: message.to_string(),
        source: who.map(str::to_string),
        code: None,
    };
    let dir = tmp().join(format!("yumete-here-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.rs");
    std::fs::write(
        &path,
        "one
two
three
",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    ed.set_problems(
        path,
        "test".into(),
        vec![
            said(
                1,
                Severity::Hint,
                "有個 count 長得像",
                Some("rust-analyzer"),
            ),
            said(1, Severity::Error, "找不到 conut", Some("rustc")),
            said(2, Severity::Warn, "没人用過", None),
        ],
    );

    // 第 1 行（0 起算）没話說。
    press(&mut ed, "gg");
    assert_eq!(ed.problem_here(), None);

    // 第 2 行有兩句——Warning: **最響的先說**，另一句跟在下面。只給前一句等於把最有用
    // 的那半截藏起來。
    press(&mut ed, "j");
    let (severity, body) = ed.problem_here().expect("這一行有話");
    assert_eq!(severity, Severity::Error, "兩句裏最響的那一檔");
    assert_eq!(
        body,
        [
            "找不到 conut（rustc）",
            "有個 count 長得像（rust-analyzer）"
        ],
        "誰說的寫在括號裏——同一行上 rustc 和 clippy 各說一句時，那是唯一的線索"
    );

    // 没說是誰說的，就不寫那個括號。
    press(&mut ed, "j");
    let (severity, body) = ed.problem_here().expect("這一行也有");
    assert_eq!(severity, Severity::Warn);
    assert_eq!(body, ["没人用過"]);
    std::fs::remove_dir_all(&dir).ok();
}

/// `:diagnostics-all` — 語言服務器說過的話，排成一張 `gf` 走得動的單子（#53/#54）。
///
/// Warning: **列的是每一個檔，不是手上這一個。** 一個服務器看的是整個 crate，報回來
/// 的多半是還没打開的那幾個檔——只列當前緩衝區，等於把「翻頁翻不到的那些錯」藏
/// 起來，而那正是這張單子唯一的用處。
#[test]
fn the_diagnostics_listing_names_every_file_a_server_complained_about() {
    use crate::problem::{Problem, Severity};
    let said = |line: usize, severity: Severity, message: &str| Problem {
        line,
        utf16_column: 0,
        severity,
        message: message.to_string(),
        source: Some("rust-analyzer".into()),
        code: None,
    };
    let mut ed = Editor::new();

    // 一句話都没有的時候，說的是「還没人說過話」——不是「乾淨」。這一步裏還分
    // 不出這兩件事（服務器根本没接上），所以只敢說前一句。
    ed.execute(":diagnostics-all").unwrap();
    assert!(
        ed.status().contains(&say!("problem.none")),
        "{}",
        ed.status()
    );

    ed.set_problems(
        std::path::PathBuf::from("src/zoo.rs"),
        "test".into(),
        vec![said(8, Severity::Warn, "unused variable")],
    );
    ed.set_problems(
        std::path::PathBuf::from("src/app.rs"),
        "test".into(),
        vec![
            said(4, Severity::Error, "cannot find value `x`"),
            said(1, Severity::Note, "…and here"),
        ],
    );
    ed.execute(":diagnostics-all").unwrap();
    let listing = ed.current_buffer().text();
    let lines: Vec<&str> = listing.lines().collect();
    assert_eq!(lines.len(), 3, "兩個檔三句話：{listing}");
    // 按檔名、再按行排好——單子是拿來一行一行往下走的。
    assert!(lines[0].starts_with("src/app.rs:2:"), "{}", lines[0]);
    assert!(lines[1].starts_with("src/app.rs:5:"), "{}", lines[1]);
    assert!(lines[2].starts_with("src/zoo.rs:9:"), "{}", lines[2]);
    assert!(lines[1].contains("cannot find value"), "{}", lines[1]);

    // 服務器改口說某個檔乾淨了，那個檔就整個離開單子。
    ed.set_problems(
        std::path::PathBuf::from("src/app.rs"),
        "test".into(),
        Vec::new(),
    );
    ed.execute(":diagnostics-all").unwrap();
    let listing = ed.current_buffer().text();
    assert_eq!(listing.lines().count(), 1, "只剩 zoo：{listing}");
    assert!(listing.contains("src/zoo.rs:9:"), "{listing}");
}

/// **作廢了的補全答案不許擺出來**。
///
/// 打了 `coun`、問題發出去了，服務器還没回話的時候打一個空格——
/// `maybe_ask_what_comes_next` 把那個問題清掉（一個詞結束了）。答案隨後到。
/// Warning: 守衛不能寫成 `is_some_and`：問題作廢時 `completion_at` 已經是 `None`，
/// `None.is_some_and(..)` 是 `false`——放行。
///
/// 擺出來還不只是多一張單子：單子錨在**新**光標上，而 `Tab` 拿的是服務器按
/// **舊**正文算出來的替換範圍，砍掉的是別的字。
#[test]
fn an_answer_to_a_question_that_was_dropped_is_not_shown() {
    use crate::lsp::Offer;
    // Warning: 要一個**真的路徑**：問服務器問的是「哪個檔的哪一行哪一列」。
    let dir = tmp().join(format!("yumete-drop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rs = dir.join("a.rs");
    std::fs::write(&rs, "fn main() {\n}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&rs).unwrap();
    ed.goto_line(2);
    ed.on_key(Key::Char('i'));
    for c in "coun".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(ed.take_completion_query().is_some(), "問出去了");

    // 空格：一個詞結束了，那個問題作廢。
    ed.on_key(Key::Char(' '));

    ed.show_offers(
        vec![Offer {
            label: "counted".into(),
            insert: "counted".into(),
            kind: 3,
            detail: None,
            filter: None,
            replacing: Some(crate::lsp::Replacing {
                line: 0,
                from: 0,
                to: 4,
            }),
            deprecated: false,
        }],
        false,
    );
    assert!(ed.offers_here().is_none(), "作廢的答案不擺出來");
    std::fs::remove_dir_all(&dir).ok();
}

/// **`空格 k` 問來的那一則說明，光標走開就作廢**。
///
/// 走出之後回到這個字母，它不應該再出現。光標一走不只是**不畫**，答案也從
/// `hovered` 裏清掉——否則走回那一格它又冒出來，一個早就過去的問題的答案，看着像
/// 剛問的。
#[test]
fn a_hover_is_thrown_away_once_the_cursor_walks_off_it() {
    let dir = tmp().join("yumete-hover-walks-off");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn compile_the_table() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");
    assert!(ed.writes_code(), "這是一個代碼檔，不然 `空格 k` 根本不問");

    // 問出去、答案回來：站着的這一格看得見。
    press(&mut ed, " k");
    ed.show_hover("fn compile_the_table()");
    assert_eq!(
        ed.hover_afloat(),
        Some("fn compile_the_table()"),
        "答案就在光標這一格"
    );

    // 往右走一格：不畫了。
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.hover_afloat(), None, "光標走開就不畫");

    // Warning: **走回來也不許再冒出來。**
    ed.on_key(Key::Char('h'));
    assert_eq!(ed.hover_afloat(), None, "問題已經過去了，答案不許復活");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **走開再走回來，`空格 k` 一下就該開**。
///
/// `空格 k`/`K` 開過文檔窗口、移動光標之後，下次開文檔按一下就夠。
///
/// 這是上面那一條的另一半：那一則說明走開就作廢，所以**記着「按過這個鍵」的那一
/// 格不能只比位置**——走回同一格，位置又對上了，這一鍵就會被當成「又按了一次」，
/// 去收一扇早就不在的窗。第一下白按，第二下纔開。
#[test]
fn asking_again_after_walking_back_opens_it_in_one_press() {
    let dir = tmp().join(format!("yumete-hover-again-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn compile_the_table() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");

    press(&mut ed, " k");
    let _ = ed.take_hover_query();
    ed.show_hover("fn compile_the_table()");
    assert!(ed.hover_afloat().is_some(), "開着");

    // 走一格再走回來：屏幕上没有東西了（上面那一條釘着的行為）。
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('h'));
    assert_eq!(ed.hover_afloat(), None, "答案作廢了");

    // Warning: **這一下就該問出去**，而不是去收一扇不在的窗。
    press(&mut ed, " k");
    assert!(
        ed.hover_query_is_pending(),
        "一下就問了出去：{}",
        ed.status()
    );

    // 而真正開着的時候，再按一次照舊收起來——那一半没動。
    let _ = ed.take_hover_query();
    ed.show_hover("fn compile_the_table()");
    assert!(ed.hover_afloat().is_some());
    press(&mut ed, " k");
    assert_eq!(ed.hover_afloat(), None, "開着的時候按一下就收");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **`:info docs` 讓文檔跟着光標走**。
///
/// Warning: **是命令不是鍵**：即時顯示做成一個命令開關，不用快捷鍵，這樣即時顯示
/// 和在哪裏顯示就分開了，不會混在一起。`空格 k`/`空格 K` 說的是「畫在哪」，這一個
/// 說的是「什麽時候問」。
#[test]
fn the_info_command_picks_which_one_follows_the_cursor() {
    use crate::sidebar::{Info, View};
    let dir = tmp().join("yumete-docs-follow");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn compile_the_table() {}\nfn other() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");

    // 出廠：代碼檔即時顯示診斷（推薦的那一種），文檔要叫。
    assert_eq!(ed.info_live(), Info::Problems, "出廠診斷即時");
    assert!(ed.showing(View::Info).is_none(), "出廠不開邊欄");
    assert_eq!(ed.docs_owed(), None, "不是文檔就不問服務器");

    ed.execute(":instant-info docs").unwrap();
    // Warning: **它不替人開一扇面板**：docs on 只是開啓即時顯示文檔，不是強行打開
    // 側欄。畫在哪是另一條軸——没有邊欄就浮。
    assert_eq!(ed.info_live(), Info::Docs);
    assert!(ed.showing(View::Info).is_none(), "不開邊欄");
    assert!(!ed.sidebar_focused(), "焦點留在正文");

    // 光標停穩之前不問——按住 j 連走的時候一格都不問。
    assert_eq!(ed.docs_owed(), None, "剛動過，等它停穩");
    assert!(
        ed.docs_due_in().is_some(),
        "而且要給循環一個鬧鐘，不然它一睡不醒"
    );

    // `:info` 不帶名字：回到按稿子算。
    ed.execute(":instant-info").unwrap();
    assert_eq!(ed.info_live(), Info::Problems, "回到按稿子算");
    assert_eq!(ed.docs_owed(), None, "不是文檔就不問");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **那一格開着的時候，`空格 k` 不再浮一個**。
///
/// 右側欄開着時，`空格 k` 在側欄中顯示，不另彈窗。兩個面在說同一件事，是這個編輯
/// 器一直在拆的東西。
#[test]
fn space_k_uses_the_panel_when_it_is_open_and_floats_when_it_is_not() {
    let dir = tmp().join("yumete-docs-or-float");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn compile_the_table() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");

    // 那一格没開：浮。
    press(&mut ed, " k");
    ed.show_hover("fn compile_the_table()");
    assert_eq!(ed.hover_afloat(), Some("fn compile_the_table()"), "浮着");
    assert!(ed.info_in_the_sidebar().is_none());

    // 開出那一格再問：不浮了，畫進去。
    ed.execute(":sidebar-info").unwrap();
    press(&mut ed, " k");
    ed.show_hover("fn compile_the_table()");
    assert_eq!(ed.hover_afloat(), None, "那一格開着就不浮");
    assert_eq!(ed.hover_here(), Some("fn compile_the_table()"));
    assert_eq!(
        ed.info_now(),
        Some(crate::sidebar::Info::Docs),
        "那一格擺着文檔"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **浮着的那一則翻得動**——`PageUp`/`PageDown`/`C-u`/`C-d`（同 helix 的
/// `Popup::handle_event`）。
#[test]
fn the_floating_docs_take_the_four_paging_keys_and_nothing_else() {
    let dir = tmp().join("yumete-docs-paging");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn compile_the_table() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");
    press(&mut ed, " k");
    ed.show_hover((1..=40).map(|i| format!("第{i}行\n")).collect::<String>());
    assert_eq!(ed.info_scroll(), 0, "從頭讀");

    ed.on_key(Key::Ctrl('d'));
    assert_eq!(ed.info_scroll(), 4, "半頁");
    ed.on_key(Key::PageDown);
    assert_eq!(ed.info_scroll(), 12, "一頁");
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.info_scroll(), 8);
    ed.on_key(Key::PageUp);
    assert_eq!(ed.info_scroll(), 0, "翻回頂上");
    // Warning: **光標一個字都没動**——那兩個鍵歸浮窗，正文没看見它們。
    assert_eq!(ed.cursor_line(), 0, "翻的是浮窗，不是稿子");

    // Warning: 別的鍵照舊不收：`l` 挪光標，浮窗跟着没。
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.hover_afloat(), None, "挪了光標就没了");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **A float that shows all it has gives the paging keys back**: a one-line
/// diagnostic floated over `config.imported.toml` does not stop `C-d` paging.
#[test]
fn a_float_with_nothing_more_to_show_lets_the_page_turn() {
    let dir = tmp().join("yumete-float-gives-way");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn one() {}\n".repeat(200)).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.set_page(20, 80);
    for keymap in ["helix", "vim"] {
        ed.execute(&format!(":keymap {keymap}")).unwrap();
        // One line: nothing to scroll, so the page turns.
        press(&mut ed, "gg");
        press(&mut ed, " k");
        ed.show_hover("fn one()");
        assert!(ed.hover_afloat().is_some(), "{keymap}: afloat");
        ed.on_key(Key::Ctrl('d'));
        assert!(ed.cursor_line() > 0, "{keymap}: C-d pages the text");

        // Forty lines the drawing showed whole: the page turns as well.
        press(&mut ed, "gg");
        press(&mut ed, " k");
        ed.show_hover((1..=40).map(|i| format!("第{i}行\n")).collect::<String>());
        ed.note_float_room(Some(0));
        ed.on_key(Key::Ctrl('d'));
        assert!(ed.cursor_line() > 0, "{keymap}: it all showed");

        // One long line the drawing cut into rows: those rows scroll.
        press(&mut ed, "gg");
        press(&mut ed, " k");
        ed.show_hover("一句很長的話".repeat(40));
        ed.note_float_room(Some(3));
        ed.on_key(Key::Ctrl('d'));
        assert_eq!(
            (ed.info_scroll(), ed.cursor_line()),
            (3, 0),
            "{keymap}: the float's rows"
        );
        // At its end it keeps the key, as helix's popup does.
        ed.on_key(Key::Ctrl('d'));
        assert_eq!(
            (ed.info_scroll(), ed.cursor_line()),
            (3, 0),
            "{keymap}: stays at its end"
        );
        ed.note_float_room(None);
        press(&mut ed, "l");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// **The command line names the paging keys only when they page the float**
/// — the answer the keys themselves ask (`info_paging_room`) — beside the
/// key that puts it in the sidebar.
#[test]
fn the_row_says_how_to_page_the_float_only_when_it_pages() {
    let dir = tmp().join("yumete-float-paging-row");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn one() {}\n".repeat(200)).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.set_page(20, 80);
    press(&mut ed, "gg");
    press(&mut ed, " k");
    ed.show_hover("一句很長的話".repeat(40));
    ed.status.clear();
    let into = say!("info.into-the-sidebar", ed.the_key_into_the_info_panel());
    let paging = say!("info.page-it", "C-d/C-u PgDn/PgUp");

    // The drawing cut it into rows: the keys page it, and the row says so.
    ed.note_float_room(Some(3));
    assert_eq!(info_row(&ed), Some(format!("{into} · {paging}")));
    // It all showed: the keys turn the page, and the row says only the way
    // into the sidebar.
    ed.note_float_room(Some(0));
    assert_eq!(info_row(&ed), Some(into.clone()));
    ed.on_key(Key::Ctrl('d'));
    assert!(ed.cursor_line() > 0, "C-d turned the page, as the row said");

    // Uncounted (vertical text), a one-line answer has nothing to page.
    press(&mut ed, "gg");
    press(&mut ed, " k");
    ed.show_hover("fn one()");
    ed.status.clear();
    ed.note_float_room(None);
    assert_eq!(info_row(&ed), Some(into));

    let _ = std::fs::remove_dir_all(&dir);
}

/// **With the info in the sidebar and the keys in the text**, the row names
/// the paging keys only for what they page: the docs, by the rows the
/// sidebar drew (`note_sidebar_room`); never the 字典, whose keys the text
/// keeps.
#[test]
fn the_row_says_how_to_page_the_sidebar_only_when_the_keys_page_it() {
    let dir = tmp().join("yumete-sidebar-paging-row");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn one() {}\n".repeat(200)).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.set_page(20, 80);
    ed.execute(":sidebar-info").unwrap();
    press(&mut ed, "gg");
    press(&mut ed, " k");
    ed.show_hover("一句很長的話".repeat(40));
    ed.status.clear();
    assert_eq!(ed.info_now(), Some(crate::sidebar::Info::Docs));
    assert_eq!(ed.panel_focus(), None, "the keys are in the text");
    let paging = say!("info.page-it", "C-d/C-u PgDn/PgUp");

    // One line, folded into many rows: the sidebar's count, not the line's.
    ed.note_sidebar_room(Some(6));
    assert_eq!(info_row(&ed), Some(paging.clone()));
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(
        (ed.panel_scroll(), ed.cursor_line()),
        (4, 0),
        "C-d paged the sidebar"
    );
    ed.on_key(Key::PageDown);
    assert_eq!(
        (ed.panel_scroll(), ed.cursor_line()),
        (6, 0),
        "to its last row, and no further"
    );

    // It all shows: nothing said, and the keys turn the page.
    ed.note_sidebar_room(Some(0));
    assert_eq!(info_row(&ed), None);
    ed.on_key(Key::Ctrl('d'));
    assert!(ed.cursor_line() > 0, "C-d turned the page");

    let _ = std::fs::remove_dir_all(&dir);

    // The 字典 in the sidebar: the four keys stay the text's, so the row
    // does not name them, however tall the panel is.
    let mut ed = typed("那年冬天");
    press(&mut ed, " N");
    ed.set_dictionary(
        "那",
        crate::editor::Found {
            rows: (0..30).map(|_| ("拆分", "刀二阝".to_string())).collect(),
            divided: true,
        },
    );
    ed.status.clear();
    assert_eq!(ed.info_now(), Some(crate::sidebar::Info::Dictionary));
    assert_eq!(ed.panel_focus(), None, "the keys are in the text");
    ed.note_sidebar_room(Some(20));
    assert_eq!(
        info_row(&ed),
        None,
        "the dictionary is not paged from the text"
    );
    ed.on_key(Key::PageDown);
    assert_eq!(ed.panel_scroll(), 0, "and PgDn did not page it");
}

/// **五種信息共用一格，所以 `Tab` 的環上它只佔一格**（#426）。
///
/// 百科絕不侵入程序文件，所以不可能同時有百科和文檔——它們是一個 enum。Warning: 不
/// 是三扇面板（百科、文檔、診斷）：那樣一份 `.rs` 轉得到一扇講詞條的面板，而底邊
/// 那一行寫着「Tab 文檔 > 診斷」——那正是要拆掉的誤會。它們是**一格的五種內容**，
/// `Tab` 換的是面板，`PageUp`/`PageDown` 換的是內容。
#[test]
fn the_five_kinds_share_one_slot_so_tab_only_sees_one() {
    use crate::sidebar::{Side, View};
    let dir = tmp().join("yumete-wiki-or-docs");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("a.rs"), "fn one() {}\n").unwrap();
    std::fs::write(dir.join("b.md"), "一段散文。\n").unwrap();
    let mut ed = Editor::new();

    // Warning: **別寫成「`Info` 在環上不超過一格」**——`View::ALL` 裏它本來就只
    // 有一個，那句話恆真，什麼都没驗。要驗的是**這一份稿子轉得到哪幾扇**：百科、
    // 文檔、診斷若各是一扇，一份 `.rs` 就轉得到一扇講詞條的面板。兩份稿子的環逐字
    // 相同，因為內容不在環上。
    let mut rings = Vec::new();
    for name in ["a.rs", "b.md"] {
        ed.open_file(dir.join(name)).unwrap();
        rings.push(ed.views_on(Side::Left));
    }
    assert_eq!(rings[0], rings[1], "代碼與散文轉得到的是同一組：{rings:?}");
    // **信息只佔一格。** 它在右邊自己坐着（定死的），而 `View::ALL` 裏只有一個
    // `Info`——百科、文檔、診斷不是三扇面板。
    assert_eq!(View::ALL.iter().filter(|&&v| v == View::Info).count(), 1);
    assert_eq!(ed.side_of(crate::sidebar::Panel::Info), Side::Right);
    assert!(
        !rings[0].contains(&View::Info),
        "所以它不在左邊那個環上：{rings:?}"
    );

    // Warning: **換了稿子那一格不必跟着換**——它擺什麽是問出來的，所以屏幕上
    // 永遠不會留下一扇這份稿子裏根本不存在的面板。
    ed.execute(":sidebar-info").unwrap();
    assert_eq!(ed.showing(View::Info), Some(Side::Right));
    ed.open_file(dir.join("a.rs")).unwrap();
    assert_eq!(ed.showing(View::Info), Some(Side::Right), "那一格還在");
    assert_eq!(
        ed.info_live(),
        crate::sidebar::Info::Problems,
        "而擺的已經是代碼那一種"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **信息那一格裏 `w` 要調得動寬窄**，提示行也要寫出來。
///
/// Warning: **它只有一個身份**：文檔若既是常駐面板又被 `transient` 當成「光標頂上
/// 來的那一層」認，鍵走臨時那一支，而那一支接不住就把鍵扔了（`w`、`Tab` 一個都不
/// 管用），提示行也只寫得出臨時那兩個鍵。五種併成一扇，這一族自己就對了（#426）。
#[test]
fn the_width_key_works_in_the_info_panel() {
    use crate::sidebar::{Info, Side, View, Width};
    let dir = tmp().join("yumete-docs-width");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn one() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");

    press(&mut ed, " K");
    ed.show_hover("fn one()");
    let side = Side::Right;
    assert_eq!(ed.showing(View::Info), Some(side));
    assert_eq!(
        ed.info_in_this_sidebar(side),
        Some(Info::Docs),
        "擺的是文檔"
    );

    // 鍵交進那一側。
    for _ in 0..4 {
        if ed.panel_focus() == Some(side) {
            break;
        }
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char('w'));
    }
    assert_eq!(ed.panel_focus(), Some(side), "鍵進到右欄了");

    // 提示行要寫着它——不寫的話讀者按了没反應只會以為自己記錯了。
    // Warning: 問在按之前：按完那一行寫的是「邊欄：4/10」那句回聲。
    let Hint::Keys(title, keys) = ed.hint() else {
        panic!("那一行空了：{:?}", ed.hint())
    };
    assert_eq!(title, say!("label.panel.docs"), "標題寫此刻擺的那一種");
    let said: Vec<&str> = keys.iter().map(|(k, _)| k.as_ref()).collect();
    assert!(said.contains(&"w"), "提示行要說 w：{said:?}");

    let was: Width = ed.width_of(side);
    ed.on_key(Key::Char('w'));
    assert_ne!(ed.width_of(side), was, "Warning: w 要調得動寬窄");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **散文裏 `空格 k`/`空格 K` 問的是百科**。
///
/// 文本文件不說「這不是程序文件所以不能顯示文檔」，而是顯示百科；`空格 K` 強制在
/// 邊欄顯示。
#[test]
fn in_a_manuscript_those_two_keys_ask_the_wiki_instead() {
    let mut ed = typed("那年冬天很冷。\n");
    press(&mut ed, "gg");
    assert!(!ed.writes_code(), "這是一份散文");
    assert_eq!(
        ed.info_live(),
        crate::sidebar::Info::Wiki,
        "散文即時顯示百科"
    );

    press(&mut ed, " K");
    assert_ne!(
        ed.status(),
        say!("lsp.not-code"),
        "Warning: 不許再說「這不是程序文件」"
    );
    // Warning: **光是「没說錯話」不算驗過**：只斷言那一句的話，「什麽都没做」也
    // 是綠的。要驗的是它真把那一格開了出來——`空格 K` 說的是「強制在邊欄顯示」。
    assert_eq!(
        ed.showing(crate::sidebar::View::Info),
        Some(crate::sidebar::Side::Right),
        "空格 K 一定把那一格開出來"
    );
    assert!(!ed.sidebar_focused(), "鍵留在正文");

    // 光標挪到詞條名上，那一格自己就有東西了——不必再按一次。
    let mut with = typed("那年冬天君山很冷。\n");
    press(&mut with, "gg");
    assert_eq!(with.info_live(), crate::sidebar::Info::Wiki);
}

/// **「什麽時候問」和「在哪裏顯示」是兩件事**。
///
/// docs on 只是開啓即時顯示文檔，不是強行打開側欄；開了之後，就算不開側欄，也會即
/// 時在浮窗顯示文檔，不需要手動按 `空格 k`。
///
/// 所以兩條軸各管各的，四個格子都要對：
///
/// | | 邊欄没開 | 邊欄開着 |
/// | --- | --- | --- |
/// | 即時的不是文檔 | 按 `空格 k` 纔問，浮 | 按 `空格 k` 纔問，進邊欄 |
/// | `:info docs` | **自己問**，浮 | **自己問**，進邊欄 |
#[test]
fn asking_and_showing_are_two_separate_things() {
    use crate::sidebar::{Info, View};
    let dir = tmp().join("yumete-docs-two-axes");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn compile_the_table() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");

    // Warning: **`:info docs` 不開邊欄。** 它只管「什麽時候問」。
    ed.execute(":instant-info docs").unwrap();
    assert!(ed.showing(View::Info).is_none(), "它不該替人開一扇面板");

    // Warning: **等它停穩**——光標剛動過的時候去抖那一道本來就攔着，不等的話
    // 下面幾條是假綠的。
    std::thread::sleep(std::time::Duration::from_millis(320));

    // 邊欄没開：自己問，答案浮起來——不必按 `空格 k`。
    assert!(ed.docs_owed().is_some(), "開着就自己問");
    ed.show_hover("fn compile_the_table()");
    assert_eq!(
        ed.hover_afloat(),
        Some("fn compile_the_table()"),
        "没有邊欄就浮"
    );

    // 開一格出來：同一個開關，答案改走邊欄。
    // Warning: `:sidebar-*` 把鍵交給了那一格，`l` 就不再挪正文的光標了——要先
    // 把鍵拿回來，不然下面那一問看不出光標動過。
    ed.execute(":sidebar-info").unwrap();
    for _ in 0..4 {
        if ed.panel_focus().is_none() {
            break;
        }
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char('w'));
    }
    ed.on_key(Key::Char('l'));
    std::thread::sleep(std::time::Duration::from_millis(320));
    assert!(ed.docs_owed().is_some(), "照樣自己問");
    ed.show_hover("fn compile_the_table()");
    assert_eq!(ed.hover_afloat(), None, "有邊欄就不浮");
    assert_eq!(ed.info_now(), Some(Info::Docs), "進邊欄");

    // 再關掉它：回到浮窗，開關一個字都没動。`q` 是「鍵還給正文」，收走那一格的是
    // `空格 w q`（＝`C-w q`）。
    press(&mut ed, " wI");
    press(&mut ed, " wq");
    assert!(ed.showing(View::Info).is_none(), "關掉了");
    assert_eq!(ed.info_live(), Info::Docs, "開關没動");
    ed.on_key(Key::Char('l'));
    std::thread::sleep(std::time::Duration::from_millis(320));
    assert!(ed.docs_owed().is_some(), "關了邊欄也照樣問");
    ed.show_hover("fn compile_the_table()");
    assert_eq!(
        ed.hover_afloat(),
        Some("fn compile_the_table()"),
        "又浮回來了"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **即時顯示永遠只有一種**（#426）。
///
/// 永遠只有一種信息即時顯示，其他的都必須手動觸發。
///
/// Warning: **它是一個值**（`:instant-info`，一個 [`crate::sidebar::Info`]），
/// 不是每種一個布爾：兩個布爾說得出「兩個都關」這種没有名字的狀態，而那一秒裏
/// 那一格畫什麽都是錯的。一個值說不出第三種。
#[test]
fn only_one_kind_is_ever_live() {
    use crate::sidebar::Info;
    let dir = tmp().join("yumete-docs-or-problems");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn one() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");

    // 出廠：代碼裏診斷自己冒，文檔要按鍵叫。
    assert_eq!(ed.info_live(), Info::Problems, "出廠診斷即時");

    ed.execute(":instant-info docs").unwrap();
    assert_eq!(ed.info_live(), Info::Docs, "換一個就是換一個");

    ed.execute(":instant-info diagnostics").unwrap();
    assert_eq!(ed.info_live(), Info::Problems, "反過來也一樣");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **文檔浮着的時候診斷不許疊上去**：錯誤警告提示行不許遮掉文檔的浮窗。
#[test]
fn a_diagnostic_never_stacks_on_top_of_the_docs_float() {
    let dir = tmp().join("yumete-no-stacking");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn one() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");
    ed.set_problems(
        file.clone(),
        "test".into(),
        vec![crate::problem::Problem {
            line: 0,
            utf16_column: 3,
            severity: crate::problem::Severity::Warn,
            message: "說不通".into(),
            source: None,
            code: None,
        }],
    );

    // 出廠診斷即時：光標在這一行上，它自己浮出來。
    assert!(ed.problem_afloat().is_some(), "診斷浮着");

    // 問一次文檔，答案回來——這一刻診斷要讓開。
    press(&mut ed, " k");
    ed.show_hover("fn one()");
    assert!(ed.hover_afloat().is_some(), "文檔浮着");
    assert!(ed.problem_afloat().is_none(), "Warning: 兩個浮窗不許疊");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **有那一格就用那一格，此刻擺着哪一種都算**。
///
/// 有邊欄的話，`空格 k` 在邊欄顯示而不是浮窗（暫時頂掉診斷）。
///
/// Warning: **判準是「有没有一塊地方」，不是「我那一種在擺着嗎」。** 五種共用右
/// 邊那一格——診斷擺着的時候那就是文檔的地方，頂掉它，不要另浮一個。
#[test]
fn the_slot_is_a_place_whatever_is_in_it() {
    use crate::sidebar::{Info, View};
    let dir = tmp().join("yumete-either-slot");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn one() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");
    ed.set_problems(
        file.clone(),
        "test".into(),
        vec![crate::problem::Problem {
            line: 0,
            utf16_column: 3,
            severity: crate::problem::Severity::Warn,
            message: "說不通".into(),
            source: None,
            code: None,
        }],
    );

    // 一格都没有：`空格 k` 浮。
    press(&mut ed, " k");
    ed.show_hover("fn one()");
    assert_eq!(ed.hover_afloat(), Some("fn one()"), "没地方就浮");

    // `空格 I` 把**診斷**送進邊欄——文檔並没有佔着那一格。
    press(&mut ed, " L");
    assert!(ed.showing(View::Info).is_some(), "那一格開了");
    assert_eq!(ed.info_now(), Some(Info::Problems), "擺的是診斷");

    // Warning: 這時 `空格 k` 該頂掉它，不該另浮一個。
    press(&mut ed, " k");
    ed.show_hover("fn one()");
    assert_eq!(ed.info_now(), Some(Info::Docs), "那一格換成了文檔");
    assert_eq!(ed.hover_afloat(), None, "Warning: 不許再浮一個");
    assert!(ed.problem_afloat().is_none(), "診斷讓開了");

    // 反過來：`空格 i` 把它換回診斷。
    press(&mut ed, " l");
    assert_eq!(ed.info_now(), Some(Info::Problems), "換回診斷");

    // Warning: **`Tab` 不在五種之間轉**：文檔和診斷不會同時出現，也就無從 Tab 循環。
    // 換一種按 `PageUp`/`PageDown`，而 `Tab` 在那一格上一動不動——只有一扇，它無處
    // 可去。
    let side = crate::sidebar::Side::Right;
    let was = ed.panel(side).map(|p| p.view());
    ed.cycle_view(side, false);
    assert_eq!(ed.panel(side).map(|p| p.view()), was, "Tab 換不走它");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **那一格開出來擺的是此刻「應該」擺的那一種**：在有診斷的行上開邊欄，出來的不
/// 是空的文檔面板。
#[test]
fn the_slot_opens_showing_whichever_it_ought_to() {
    use crate::sidebar::{Info, View};
    let dir = tmp().join("yumete-slot-opens");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn one() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");
    ed.set_problems(
        file.clone(),
        "test".into(),
        vec![crate::problem::Problem {
            line: 0,
            utf16_column: 3,
            severity: crate::problem::Severity::Warn,
            message: "說不通".into(),
            source: None,
            code: None,
        }],
    );

    // 出廠診斷即時：開出來是診斷。
    press(&mut ed, " wI");
    assert!(ed.showing(View::Info).is_some(), "那一格開了");
    assert_eq!(ed.info_now(), Some(Info::Problems), "出廠擺診斷");

    // 換成文檔即時：那一格**當場**跟着換，不必關了再開——不出一個文檔浮窗而撇下側
    // 欄。
    ed.execute(":instant-info docs").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(320));
    assert!(ed.docs_owed().is_some(), "問得出去");
    ed.show_hover("fn one()");
    assert_eq!(ed.info_now(), Some(Info::Docs), "換成文檔");
    assert_eq!(ed.hover_afloat(), None, "有那一格就不浮");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **四個鍵翻的是那一則的行，五種都收，光標留在正文**（#426）。
///
/// 這幾種信息要麼在浮窗、要麼在右邊欄，所以 page up / page down 對五類一律翻頁，
/// 光標留在編輯區。
///
/// Warning: **不只文檔收這四個鍵**：否則散文裏默認浮的百科被切在「…」上卻翻不動，
/// `C-u`/`C-d` 去翻了正文——等於没有出路。Warning: **也不是「換一種」**：五種各自
/// 有自己的鍵（`空格 d`/`空格 k`/`空格 i`/`t i`），再造一個輪換鍵是白花那一對鍵，
/// 而 helix 拿它們滾浮窗（`Popup::handle_event`）。
#[test]
fn the_four_keys_scroll_whichever_kind_is_showing() {
    let dir = tmp().join("yumete-info-paging");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn one() {}\nfn two() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");
    press(&mut ed, " k");
    ed.show_hover((1..=40).map(|i| format!("第{i}行\n")).collect::<String>());
    assert_eq!(ed.info_scroll(), 0, "從頭讀");

    let line = ed.cursor_line();
    ed.on_key(Key::PageDown);
    assert_eq!(ed.info_scroll(), 8, "一頁");
    assert_eq!(ed.cursor_line(), line, "Warning: 光標一個字都没動");
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(ed.info_scroll(), 12, "半頁");
    ed.on_key(Key::PageUp);
    assert_eq!(ed.info_scroll(), 4);
    ed.on_key(Key::Ctrl('u'));
    assert_eq!(ed.info_scroll(), 0, "翻回頂上，不翻進負數");
    assert_eq!(ed.cursor_line(), line, "全程没挪過光標");

    // Warning: **浮窗没了就讓路**（同 helix）：那四個鍵照舊翻正文。
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.hover_afloat(), None, "挪了光標浮窗就没了");
    let mut plain = loaded(&"一行\n".repeat(200));
    plain.set_page(20, 80);
    plain.execute("1").unwrap();
    plain.on_key(Key::PageDown);
    assert!(
        plain.cursor_line() > 10,
        "没浮窗就翻正文：{}",
        plain.cursor_line()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **The next letter narrows the list on screen; the server is not asked
/// again unless it said its list is incomplete**, as helix does. The span
/// `Tab` replaces grows with the word, and taking the word back widens the
/// list again; taking it back to nothing closes it. An answer the caret has
/// typed past (word characters only) is still shown, narrowed.
#[test]
fn the_server_list_narrows_as_the_word_grows() {
    let offer = |label: &str, filter: Option<&str>| crate::lsp::Offer {
        label: label.into(),
        insert: label.trim_end_matches("()").into(),
        kind: 2,
        detail: None,
        filter: filter.map(str::to_string),
        // `n.t` asked after the `t`: the server replaces that one `t`.
        replacing: Some(crate::lsp::Replacing {
            line: 0,
            from: 2,
            to: 3,
        }),
        deprecated: false,
    };
    let from_the_server = || {
        vec![
            offer("to_string()", Some("to_string")),
            offer("to_owned()", Some("to_owned")),
            offer("try_into()", Some("try_into")),
            offer("type_id()", Some("type_id")),
        ]
    };
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    let dir = tmp().join(format!("yumete-narrow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rs = dir.join("a.rs");
    std::fs::write(&rs, "\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&rs).unwrap();
    press(&mut ed, "i");
    press(&mut ed, "n.t");
    assert!(
        ed.take_completion_query().is_some(),
        "the first letter asks"
    );
    ed.show_offers(from_the_server(), false);
    assert_eq!(
        labels(&ed),
        ["to_string()", "to_owned()", "try_into()", "type_id()"]
    );

    // `o`, `_`, `s`: narrowed here, the server not asked.
    for c in "o_s".chars() {
        ed.on_key(Key::Char(c));
        assert!(
            ed.take_completion_query().is_none(),
            "a complete list is not asked for again"
        );
    }
    assert_eq!(
        labels(&ed),
        ["to_string()"],
        "matched by filterText, not the label"
    );
    // Backspace widens it again.
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Backspace);
    assert_eq!(
        labels(&ed),
        ["to_string()", "to_owned()", "try_into()"],
        "`to` is in try_into too, fuzzily"
    );
    // Tab replaces the whole `to`, not only the `t` the server saw.
    ed.on_key(Key::Tab);
    assert_eq!(ed.current_buffer().text(), "n.to_string\n");
    ed.on_key(Key::Esc);

    // Taken back to nothing: closed.
    press(&mut ed, "o");
    press(&mut ed, "n.t");
    ed.take_completion_query();
    ed.show_offers(from_the_server(), false);
    ed.on_key(Key::Backspace);
    assert!(labels(&ed).is_empty(), "no word, no list");
    ed.on_key(Key::Esc);

    // Incomplete: narrowed now, and asked again.
    press(&mut ed, "o");
    press(&mut ed, "n.t");
    ed.take_completion_query();
    ed.show_offers(from_the_server(), true);
    ed.on_key(Key::Char('y'));
    assert_eq!(
        labels(&ed),
        ["type_id()", "try_into()"],
        "the prefix before the fuzzy one"
    );
    assert!(
        ed.take_completion_query().is_some(),
        "an incomplete list is asked for again"
    );
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);

    // Typed past before the answer came: still shown, narrowed.
    press(&mut ed, "o");
    press(&mut ed, "n.t");
    ed.take_completion_query();
    for c in "yp".chars() {
        ed.on_key(Key::Char(c));
        ed.take_completion_query();
    }
    // The answer to the last question, asked after `typ`… arrives after `type`.
    ed.on_key(Key::Char('e'));
    ed.take_completion_query();
    ed.completion_at = Some(ed.caret() - 1);
    ed.show_offers(from_the_server(), false);
    assert_eq!(labels(&ed), ["type_id()"]);
    std::fs::remove_dir_all(&dir).ok();
}

/// **In code, words stand in when the server has nothing**, as Zed's
/// `completions.words = "fallback"`: a comment, where rust-analyzer offers
/// nothing, gets the open files' words; a server with something to say keeps
/// the list to itself. The next letter narrows the words without asking
/// again.
#[test]
fn in_code_words_stand_in_when_the_server_has_nothing() {
    let labels = |ed: &Editor| -> Vec<String> {
        ed.offers_here()
            .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default()
    };
    let dir = tmp().join(format!("yumete-word-fallback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rs = dir.join("a.rs");
    std::fs::write(&rs, "// whenever it rains\n").unwrap();
    let mut ed = Editor::new();
    ed.set_word_completion(4);
    ed.open_file(&rs).unwrap();
    press(&mut ed, "Go");
    press(&mut ed, "// when");
    assert!(labels(&ed).is_empty(), "nothing before the server answers");
    assert!(
        ed.take_completion_query().is_some(),
        "the server is asked first"
    );
    ed.show_offers(Vec::new(), false);
    assert_eq!(
        labels(&ed),
        ["whenever"],
        "it had nothing: the words stand in"
    );
    ed.on_key(Key::Char('e'));
    assert_eq!(labels(&ed), ["whenever"]);
    assert!(
        ed.take_completion_query().is_none(),
        "the server is not asked again"
    );
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);

    // The server has something: its list alone.
    press(&mut ed, "o");
    press(&mut ed, "when");
    ed.take_completion_query();
    ed.show_offers(
        vec![crate::lsp::Offer {
            label: "when_ready".into(),
            insert: "when_ready".into(),
            kind: 3,
            detail: None,
            filter: None,
            replacing: None,
            deprecated: false,
        }],
        false,
    );
    assert_eq!(labels(&ed), ["when_ready"]);
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:info`：這份檔案是什麼**。
///
/// 即時那一條叫 `:instant-info`——`:info docs` 那樣的名字會讓人以為是「查看這個文
/// 檔的信息」——這個名字留給真正回答那件事的一頁。
#[test]
fn the_file_report_says_what_this_file_is() {
    let dir = tmp().join(format!("yumete-fileinfo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".yumete.toml"), "").unwrap();
    let file = dir.join("ch01.md");
    std::fs::write(&file, "# 卷一\n\n那年冬天，雪下得早。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(&file).unwrap();

    let page = ed.file_report(Some("marksman（在跑）".into()), true);
    for want in [
        &say!("file.title"),
        &say!("file.where"),
        &say!("file.size"),
        &say!("file.lines"),
        &say!("file.han"),
        &say!("file.language"),
        &say!("file.root"),
        &say!("file.servers"),
    ] {
        assert!(page.contains(want.as_str()), "少了「{want}」：\n{page}");
    }
    assert!(page.contains("ch01.md"), "{page}");
    assert!(
        page.contains("marksman"),
        "服務器那一行是前端填的：\n{page}"
    );
    // 漢字數和 `:count` 說的是同一個數——兩處各數一遍就是兩個答案。
    let (han, _, _) = ed.counts_of(&ed.current_buffer().rope().to_string());
    assert!(
        page.contains(&format!("| {} | {han} |", say!("file.han"))),
        "{page}"
    );
    // 没有服務器的時候那一行整個不寫，而不是寫一個空格。
    let bare = ed.file_report(None, false);
    assert!(!bare.contains(&say!("file.servers")), "{bare}");

    // **還没存過的草稿**：位置和大小都說「還没存過」，不說一個假路徑。
    let draft = Editor::new();
    let page = draft.file_report(None, false);
    assert_eq!(page.matches(&say!("file.never-saved")).count(), 2, "{page}");

    std::fs::remove_dir_all(&dir).ok();
}

/// **`:info` counts the file's diagnostics** beside its servers: the three
/// numbers the status line's cell is drawn from, hints counted as info.
#[test]
fn the_file_report_counts_the_diagnostics_beside_the_servers() {
    use crate::problem::{Problem, Severity};
    let dir = tmp().join(format!("yumete-fileinfo-counts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.rs");
    std::fs::write(&file, "fn main() {}\nfn other() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(&file).unwrap();
    let row = |page: &str| {
        page.lines()
            .find(|l| l.starts_with(&format!("| {} |", say!("file.problems"))))
            .map(str::to_string)
    };

    // No server in question and nothing said: no row.
    assert_eq!(row(&ed.file_report(None, false)), None);
    // A server, a clean file: the row says so in numbers.
    let clean = row(&ed.file_report(Some("srv (running)".into()), true));
    assert_eq!(
        clean,
        Some(format!(
            "| {} | {} |",
            say!("file.problems"),
            say!("file.problem-counts", 0, 0, 0)
        ))
    );
    // A server that was not found checked nothing: no zeros for it.
    let missing = ed.file_report(Some("not found".into()), false);
    assert!(
        missing.contains("not found") && row(&missing).is_none(),
        "{missing}"
    );
    // **No empty heading**: the table's first row is a real one.
    let lines: Vec<&str> = missing.lines().filter(|l| l.starts_with('|')).collect();
    assert!(
        lines[0].starts_with(&format!("| {} |", say!("file.where"))),
        "{missing}"
    );
    assert_eq!(lines[1], "| --- | --- |");

    let path = ed.current_buffer().path().unwrap().to_path_buf();
    let one = |line, severity| Problem {
        line,
        utf16_column: 0,
        severity,
        message: "sample".into(),
        source: None,
        code: None,
    };
    ed.set_problems(
        path,
        "srv".into(),
        vec![
            one(0, Severity::Error),
            one(0, Severity::Warn),
            one(1, Severity::Warn),
            one(1, Severity::Note),
            one(1, Severity::Hint),
        ],
    );
    assert_eq!(ed.problem_counts(), [1, 2, 2]);
    // Said even with no server row: the diagnostics are there to count.
    let counted = row(&ed.file_report(None, false));
    assert_eq!(
        counted,
        Some(format!(
            "| {} | {} |",
            say!("file.problems"),
            say!("file.problem-counts", 1, 2, 2)
        ))
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **問它的那個括號没了，那一則就該收**：打了 `first_time_ever(` 出了簽名，刪
/// 掉它改打 `println!`，簽名面板不許留着。
#[test]
fn a_signature_goes_away_with_the_bracket_that_asked_for_it() {
    let dir = tmp().join(format!("yumete-sigstale-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn main() {\n    \n}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.goto_line(2);
    press(&mut ed, "A");

    for c in "first_time_ever(".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(ed.take_signature_query().is_some());
    ed.show_signature(Some(
        crate::lsp::Signature {
            label: "fn first_time_ever() -> bool".into(),
            active: None,
            ..Default::default()
        }
        .into(),
    ));
    assert!(ed.signature_here().is_some(), "打完 `(` 就浮著");
    // 裏面再打字，它還在——手正往那一對括號裏填。
    ed.on_key(Key::Char('x'));
    assert!(ed.signature_here().is_some(), "填參數的時候照舊浮著");

    // **另一次調用的左括號一打下去，舊答案當場就該没**：先打 `std::env::var` 出
    // 了簽名，再打 `println!(`，打到括號時不許還是 `std::env::var` 的簽名。
    for c in ", println!(".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(
        ed.signature_here().is_none(),
        "新的左括號配不上舊答案：{:?}",
        ed.signature_here().map(|s| s.label())
    );
    // 而同一次調用裏的逗號不該把它弄掉——否則每打一個逗號那一扇就闃一下。
    ed.show_signature(Some(
        crate::lsp::Signature {
            label: "fn println(args: Arguments)".into(),
            active: None,
            ..Default::default()
        }
        .into(),
    ));
    assert!(ed.signature_here().is_some());
    ed.on_key(Key::Char('1'));
    ed.on_key(Key::Char(','));
    assert!(ed.signature_here().is_some(), "逗號不該把它收掉");

    // 把 `first_time_ever(x` 整段刪掉。
    for _ in 0.."first_time_ever(x".chars().count() {
        ed.on_key(Key::Backspace);
    }
    assert!(ed.signature_here().is_none(), "括號没了就不該還浮著");

    // 改打別的，那一格上現在是 `p`，更不該浮著上一次的答案。
    for c in "println!".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(
        ed.signature_here().is_none(),
        "上一次調用的答案不該站在新打的字旁邊"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **The signature stays up while an argument is typed**, by helix's rules:
/// entering Insert asks; while one is up, every edit asks again once the
/// typing has been still for 120 ms, and an empty answer to that closes it
/// (no hover fallback); `)` alone does not close it; the server's own trigger
/// characters ask.
#[test]
fn the_signature_follows_the_caret_by_helix_rules() {
    let dir = tmp().join(format!("yumete-sig-helix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn main() {\n    push(1, 2);\n}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    let push = |active: Option<(usize, usize)>| -> crate::lsp::SignatureHelp {
        crate::lsp::Signature {
            label: "fn push(a: u8, b: u8)".into(),
            active,
            ..Default::default()
        }
        .into()
    };
    ed.goto_line(2);
    // Onto the `2`, then Insert: asked at once, with nothing typed.
    press(&mut ed, "f2");
    assert!(
        ed.take_signature_query().is_none(),
        "Normal mode does not ask"
    );
    press(&mut ed, "i");
    assert!(ed.take_signature_query().is_some(), "entering Insert asks");
    ed.show_signature(Some(push(Some((15, 20)))));
    assert!(ed.signature_here().is_some(), "up without a bracket typed");

    // Typing in the argument: not asked at once, asked once things are still.
    ed.on_key(Key::Char('0'));
    assert!(ed.take_signature_query().is_none(), "not on every key");
    assert!(ed.signature_due_in().is_some(), "but due");
    ed.signature_tick();
    assert!(ed.take_signature_query().is_none(), "not before the 120 ms");
    ed.signature_due = Some(std::time::Instant::now());
    ed.signature_tick();
    assert!(ed.take_signature_query().is_some(), "asked again");
    ed.show_signature(Some(push(Some((15, 20)))));
    assert!(ed.signature_here().is_some());

    // The caret leaves the call: the next answer is empty, and that closes it.
    ed.on_key(Key::End);
    ed.signature_due = Some(std::time::Instant::now());
    ed.signature_tick();
    assert!(ed.take_signature_query().is_some());
    ed.show_signature(None);
    assert!(ed.signature_here().is_none(), "an empty answer closes it");
    assert!(
        ed.take_signature_doc_query().is_none(),
        "no hover fallback for an answer asked again"
    );
    ed.on_key(Key::Esc);

    // `)` alone does not close it.
    press(&mut ed, "o");
    for c in "push(".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(ed.take_signature_query().is_some());
    ed.show_signature(Some(push(None)));
    ed.on_key(Key::Char(')'));
    assert!(
        ed.signature_here().is_some(),
        "`)` waits for the server to say"
    );
    ed.on_key(Key::Esc);

    // The server's own trigger characters.
    ed.set_signature_triggers(
        crate::code::Language::Rust.name(),
        vec!["(".into(), ",".into(), "<".into()],
    );
    press(&mut ed, "o");
    ed.take_signature_query();
    for c in "Vec<".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(
        ed.take_signature_query().is_some(),
        "`<` asks when the server says so"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **簽名回空就在同一處補問一句 hover**。
///
/// 量出來的：rust-analyzer 對**宏**的 `signatureHelp` 一律回 `null`，可同一處的
/// `hover` 答得好好的（`println!` 就是）。回退那一段**最多一段**。
#[test]
fn no_signature_falls_back_to_one_paragraph_of_the_doc() {
    let dir = tmp().join(format!("yumete-sigdoc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn main() {\n    println!\n}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.goto_line(2);
    press(&mut ed, "A");

    ed.on_key(Key::Char('('));
    assert!(ed.take_signature_query().is_some(), "`(` 問了一次");
    // 服務器說「没有簽名」——那就回頭問一句 hover，**問在那個名字上**。
    //
    // Warning: **補問的坐標是被調用的那個名字，不是問簽名那一格**（左括號後面）：
    // 括號裏什麼都没有，hover 照樣回 `null`。行是 `    println!(`，`(` 在第 12
    // 列，被調用的那個名字的末字 `n` 在第 10 列。
    ed.show_signature(None);
    let asked = ed.take_signature_doc_query();
    assert_eq!(
        asked.as_ref().map(|(_, l, c)| (*l, *c)),
        Some((1, 10)),
        "問在 `println` 上"
    );
    // 而且只排一次：取走了就没了。
    assert!(ed.take_signature_doc_query().is_none(), "只問一遍");

    // 答案回來：只留正文第一段，後面還有就單排一個 `…`。
    //
    // Warning: **餵的是過了 `lsp::inline` 的那一份**——產線上遞進來的就是它，圍欄
    // 已經拆成行內代碼了。餵服務器原文的話，這一格看不見「跳圍欄」那道閘已經失效。
    ed.show_signature_from_doc(
        "`std::macros`\n\nPrints to the standard output, with a newline.\n\nOn all platforms…",
    );
    assert_eq!(
        ed.signature_here().map(|s| s.text.as_str()),
        Some("Prints to the standard output, with a newline.\n…"),
    );
    // 回退那一段是說明，不是簽名：没有簽名那一行，没有一行當代碼上色，也没有
    // 「正在填第幾個參數」可說。
    let shown = ed.signature_here().expect("浮着");
    assert_eq!(shown.label_rows, 0, "no label line");
    assert!(shown.code.is_empty(), "prose is not coloured as code");
    assert!(shown.accent.is_none(), "没有參數可加重");

    // 簽名真的有的時候，一句 hover 都不補問。
    ed.on_key(Key::Char(','));
    assert!(ed.take_signature_query().is_some());
    ed.show_signature(Some(
        crate::lsp::Signature {
            label: "fn push(&mut self, value: T)".into(),
            active: None,
            ..Default::default()
        }
        .into(),
    ));
    assert!(ed.take_signature_doc_query().is_none(), "有簽名就不再問");

    std::fs::remove_dir_all(&dir).ok();
}

/// Three overloads of one function, the server saying `active` is in use.
fn three_overloads(active: Option<usize>) -> crate::lsp::SignatureHelp {
    let all = (1..=3)
        .map(|n| crate::lsp::Signature {
            label: format!("fn clamp{n}(v: u8)"),
            ..Default::default()
        })
        .collect();
    crate::lsp::SignatureHelp { all, active }
}

/// A Rust file open with the caret on the argument of `clamp(1)`, in Insert
/// mode, under `keymap`.
fn in_a_call(name: &str, keymap: &str) -> (Editor, std::path::PathBuf) {
    let dir = tmp().join(format!("yumete-sig-{name}-{keymap}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn main() {\n    clamp(1);\n}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute(&format!(":keymap {keymap}")).unwrap();
    ed.goto_line(2);
    press(&mut ed, "f1");
    press(&mut ed, "i");
    (ed, dir)
}

/// **Every overload is kept and `Alt-n` `Alt-p` walk them**, round from
/// the last to the first, under both keymaps; asked again in the same call,
/// the one the reader walked to stays, unless the server names another.
/// They type nothing, and do nothing while no float is up.
#[test]
fn alt_n_and_alt_p_walk_the_overloads() {
    for keymap in ["helix", "vim"] {
        let (mut ed, dir) = in_a_call("overloads", keymap);
        assert!(
            ed.take_signature_query().is_some(),
            "{keymap}: entering Insert asks"
        );
        ed.show_signature(Some(three_overloads(Some(0))));
        let at = |ed: &Editor| ed.signature_here().map(|s| (s.nth, s.of, s.label()));
        assert_eq!(
            at(&ed),
            Some((0, 3, "fn clamp1(v: u8)".to_string())),
            "{keymap}"
        );
        ed.on_key(Key::Alt('n'));
        ed.on_key(Key::Alt('n'));
        assert_eq!(at(&ed).map(|s| s.0), Some(2), "{keymap}");
        ed.on_key(Key::Alt('n'));
        assert_eq!(
            at(&ed).map(|s| s.0),
            Some(0),
            "{keymap}: round to the first"
        );
        ed.on_key(Key::Alt('p'));
        assert_eq!(
            at(&ed),
            Some((2, 3, "fn clamp3(v: u8)".to_string())),
            "{keymap}: round to the last"
        );

        // Asked again, the server's choice unchanged: the reader's stays.
        ed.show_signature(Some(three_overloads(Some(0))));
        assert_eq!(
            at(&ed).map(|s| s.0),
            Some(2),
            "{keymap}: kept across a re-ask"
        );
        // The server names another: it knows more.
        ed.show_signature(Some(three_overloads(Some(1))));
        assert_eq!(
            at(&ed).map(|s| s.0),
            Some(1),
            "{keymap}: the server's new choice"
        );
        ed.show_signature(Some(three_overloads(Some(9))));
        assert_eq!(
            at(&ed).map(|s| s.0),
            Some(0),
            "{keymap}: a number past them is the first"
        );

        // One overload: nothing to walk.
        ed.show_signature(Some(
            crate::lsp::Signature {
                label: "fn one()".into(),
                ..Default::default()
            }
            .into(),
        ));
        ed.on_key(Key::Alt('n'));
        assert_eq!(at(&ed), Some((0, 1, "fn one()".to_string())), "{keymap}");
        assert_eq!(
            ed.current_buffer().text(),
            "fn main() {\n    clamp(1);\n}\n",
            "{keymap}: nothing typed"
        );

        // No float: the keys do nothing.
        ed.on_key(Key::Esc);
        press(&mut ed, "i");
        ed.on_key(Key::Alt('n'));
        ed.on_key(Key::Alt('p'));
        assert!(ed.signature_here().is_none(), "{keymap}");
        assert_eq!(
            ed.current_buffer().text(),
            "fn main() {\n    clamp(1);\n}\n",
            "{keymap}: nothing typed"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// **`C-s` asks for the signature by hand, then walks its overloads**, as
/// Neovim's `i_CTRL-S`, under both keymaps; with the Windows keys on it
/// saves, and asks nothing.
#[test]
fn ctrl_s_asks_for_the_signature_then_walks_it() {
    for keymap in ["helix", "vim"] {
        let (mut ed, dir) = in_a_call("ctrl-s", keymap);
        ed.take_signature_query();
        // The server, asked on entering Insert, says nothing: closed.
        ed.show_signature(None);
        assert!(ed.signature_here().is_none());
        ed.on_key(Key::Ctrl('s'));
        assert!(
            ed.take_signature_query().is_some(),
            "{keymap}: asked by hand"
        );
        ed.show_signature(Some(three_overloads(None)));
        assert_eq!(ed.signature_here().map(|s| s.nth), Some(0), "{keymap}");
        ed.on_key(Key::Ctrl('s'));
        assert_eq!(
            ed.signature_here().map(|s| s.nth),
            Some(1),
            "{keymap}: the next overload"
        );
        assert!(
            ed.take_signature_query().is_none(),
            "{keymap}: up, it walks and does not ask"
        );
        std::fs::remove_dir_all(&dir).ok();

        let (mut ed, dir) = in_a_call("ctrl-s-windows", keymap);
        ed.take_signature_query();
        ed.set_flavor(yumete_cjk::Flavor {
            level: yumete_cjk::FlavorLevel::Basic,
            items: [(yumete_cjk::FlavorItem::WindowsKeys, true)]
                .into_iter()
                .collect(),
        });
        press(&mut ed, "2");
        ed.on_key(Key::Ctrl('s'));
        assert!(
            ed.take_signature_query().is_none(),
            "{keymap}: the Windows keys' C-s does not ask"
        );
        let saved = std::fs::read_to_string(dir.join("a.rs")).unwrap();
        assert!(
            saved.contains('2') && saved == ed.current_buffer().text(),
            "{keymap}: saved: {saved:?}"
        );
        assert_eq!(ed.mode, Mode::Insert);
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// **Under an open completion list the signature's keys do nothing**: the
/// float is hidden, the overload stays, and the list stays open with its
/// choice written in.
#[test]
fn the_signature_keys_wait_under_the_completion_list() {
    let (mut ed, dir) = in_a_call("under-list", "vim");
    ed.on_key(Key::Esc);
    press(&mut ed, "o");
    ed.on_key(Key::Char('c'));
    ed.on_key(Key::Char('l'));
    let offer = |label: &str| crate::lsp::Offer {
        label: label.into(),
        insert: label.into(),
        kind: 3,
        detail: None,
        filter: None,
        replacing: None,
        deprecated: false,
    };
    ed.completion_at = Some(ed.caret());
    ed.show_offers(vec![offer("clamp"), offer("clamped")], false);
    ed.on_key(Key::Tab);
    ed.show_signature(Some(three_overloads(Some(0))));
    assert!(
        ed.completion_panel().is_some_and(|p| p.chosen.is_some()),
        "a list, one chosen"
    );
    ed.take_signature_query();
    for key in [Key::Alt('n'), Key::Alt('p'), Key::Ctrl('s')] {
        ed.on_key(key);
        assert!(
            ed.completion_panel().is_some_and(|p| p.chosen.is_some()),
            "{key:?}: the list stays"
        );
        assert_eq!(
            ed.signature_here().map(|s| s.nth),
            Some(0),
            "{key:?}: the hidden float stays"
        );
        assert!(
            ed.take_signature_query().is_none(),
            "{key:?}: nothing asked"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **`C-s` on one overload asks again**, and inside a macro, whose
/// signature the server answers with nothing, it falls back to the hover on
/// the name called, as typing `(` does.
#[test]
fn ctrl_s_asks_again_and_falls_back_inside_a_macro() {
    let dir = tmp().join(format!("yumete-sig-macro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn main() {\n    println!(\"{}\", 1);\n}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute(":keymap vim").unwrap();
    ed.goto_line(2);
    press(&mut ed, "f1");
    press(&mut ed, "i");
    ed.take_signature_query();
    ed.show_signature(Some(
        crate::lsp::Signature {
            label: "fn one()".into(),
            ..Default::default()
        }
        .into(),
    ));
    ed.on_key(Key::Ctrl('s'));
    assert!(
        ed.take_signature_query().is_some(),
        "one overload: asked again"
    );
    ed.show_signature(None);
    let asked = ed.take_signature_doc_query();
    assert_eq!(
        asked.map(|(_, l, c)| (l, c)),
        Some((1, 10)),
        "the hover on `println`"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **Another call is another overload list**: the overload walked to in
/// `bar(` is not carried into the answer for `foo(` after `bar(b)` closes.
#[test]
fn the_overload_walked_to_stays_with_its_call() {
    let (mut ed, dir) = in_a_call("nested", "vim");
    ed.take_signature_query();
    ed.on_key(Key::Esc);
    press(&mut ed, "A");
    for c in "foo(a, bar(".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.take_signature_query();
    ed.show_signature(Some(three_overloads(None)));
    ed.on_key(Key::Alt('n'));
    assert_eq!(ed.signature_here().map(|s| s.nth), Some(1), "bar's second");
    for c in "b), ".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.show_signature(Some(three_overloads(None)));
    assert_eq!(
        ed.signature_here().map(|s| s.nth),
        Some(0),
        "foo's own first"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **The hover's words, read once**: an entity it wrote as text stays text.
#[test]
fn the_fallback_s_words_are_read_once() {
    let (mut ed, dir) = in_a_call("entities", "vim");
    ed.show_signature_from_doc("Takes &lt; as written, and `&amp;`.");
    assert_eq!(
        ed.signature_here().map(|s| s.text.as_str()),
        Some("Takes &lt; as written, and `&amp;`.")
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **換了檔，問服務器的那幾句就不算了**。
///
/// `signature_on` 記的是字元下標，而下標只在它自己那一份文檔裏有意思。回退那一句
/// hover 要拿它到當前 rope 上算坐標（見 `a_hover_on_the_callee`），所以一格留在身
/// 上的舊下標會問出一句問在別處的話。
#[test]
fn switching_the_document_drops_what_was_asked_about_the_last_one() {
    let dir = tmp().join(format!("yumete-sigswap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let one = dir.join("a.rs");
    let two = dir.join("b.rs");
    std::fs::write(&one, "fn main() {\n    println!\n}\n").unwrap();
    std::fs::write(&two, "fn other() {\n    let x = 1;\n}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    ed.goto_line(2);
    press(&mut ed, "A");
    ed.on_key(Key::Char('('));
    assert!(ed.take_signature_query().is_some(), "`(` 問了一次");

    // 答案還没回來就翻到另一份。
    ed.open_file(&two).unwrap();
    ed.show_signature(None);
    assert!(
        ed.take_signature_doc_query().is_none(),
        "別問在另一份檔的下標上"
    );
    assert!(ed.signature_here().is_none(), "也不許浮着上一份的答案");

    std::fs::remove_dir_all(&dir).ok();
}

/// **`Esc` 按下去之後，再叫一次就該回來——不必先動光標**。
///
/// `Esc` 立的是一個「這個位置上別浮」的閂，而手動叫的那一句要解掉它——只有光標挪
/// 開纔解得掉的話，內容放回去了而畫面照樣壓着，`空格 k` 按多少下都不出文檔。
#[test]
fn asking_for_the_float_again_outranks_the_esc_that_hushed_it() {
    let mut ed = typed("| 名 | 說明 |\n| --- | --- |\n| 甲 | 第一條 |");
    ed.execute("goto 3").unwrap();
    let summon = |ed: &mut Editor| {
        ed.on_key(Key::Char(' '));
        ed.on_key(Key::Char('i'));
    };
    summon(&mut ed);
    assert!(ed.info_afloat().is_some(), "空格 i 浮出記錄");
    ed.on_key(Key::Esc);
    assert!(ed.info_afloat().is_none(), "Esc 把它按下去");
    summon(&mut ed);
    assert!(ed.info_afloat().is_some(), "再叫一次就回來，光標一步没動");
}

/// 同上一條，釘的是 `空格 k` 這個鍵。
///
/// 按 Esc 關了文檔，再按 `空格 k` 就要出文檔，不必動一下光標。文檔那一扇要有語言
/// 服務器纔出得來，所以這裏照 `asking_again_after_walking_back_opens_it_in_one_press`
/// 的辦法，自己把答覆餵進去。
#[test]
fn space_k_after_an_esc_opens_the_doc_again_without_moving() {
    let dir = tmp().join(format!("yumete-hover-esc-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn compile_the_table() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "gg");

    press(&mut ed, " k");
    let _ = ed.take_hover_query();
    ed.show_hover("fn compile_the_table()");
    assert!(ed.hover_afloat().is_some(), "開着");

    ed.on_key(Key::Esc);
    assert_eq!(ed.hover_afloat(), None, "Esc 把它按下去");

    // Warning: **光標一步没動。** 那個閂不能只認「光標挪開」，否則這一下白按。
    press(&mut ed, " k");
    assert!(
        ed.hover_afloat().is_some(),
        "再按一次就回來：{}",
        ed.status()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **Diagnostics follow every edit, once**: a paste is not held over to move
/// a fresher word later, a whole-file replacement moves only the lines it
/// changed, and an undo takes them back.
#[test]
fn diagnostics_follow_pastes_replacements_and_undo_once() {
    let dir = tmp().join(format!("yumete-diag-follow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn a() {}\nfn b() {}\nfn c() {}\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    let say = |ed: &mut Editor, line: usize| {
        ed.set_problems(
            file.clone(),
            "test".into(),
            vec![crate::problem::Problem {
                line,
                utf16_column: 0,
                severity: crate::problem::Severity::Error,
                message: "no".into(),
                source: None,
                code: None,
            }],
        );
    };
    let line = |ed: &Editor| ed.problems.of(&file).first().map(|p| p.line);

    // A paste of two lines at the top, then the server's word for the new
    // text: a later key does not move it a second time.
    say(&mut ed, 2);
    press(&mut ed, "gg");
    ed.paste_text("x\ny\n");
    say(&mut ed, 4);
    press(&mut ed, "l");
    ed.move_the_problems();
    assert_eq!(line(&ed), Some(4));

    // The whole file replaced by itself and one more line at the end: the
    // complaint stays where it was, not on line 1.
    let text = ed.current_buffer().text();
    ed.replace_everything(&format!("{text}fn d() {{}}\n"));
    ed.move_the_problems();
    assert_eq!(line(&ed), Some(4));

    // A line opened above, then undone.
    press(&mut ed, "ggO");
    ed.on_key(Key::Esc);
    ed.move_the_problems();
    assert_eq!(line(&ed), Some(5));
    press(&mut ed, "u");
    ed.move_the_problems();
    assert_eq!(line(&ed), Some(4));

    std::fs::remove_dir_all(&dir).ok();
}

/// `:lsp-restart`, `:lsp-stop` and `:lsp-info` are written down for the
/// front end, which runs the servers, and taken once.
#[test]
fn the_lsp_commands_wait_for_the_front_end() {
    use crate::editor::LspControl;
    let mut ed = Editor::new();
    for (line, control) in [
        ("lsp-restart", LspControl::Restart),
        ("lsp-stop", LspControl::Stop),
        ("lsp-info", LspControl::Info),
        ("workspace-trust", LspControl::Trust(None)),
        ("workspace-untrust", LspControl::Untrust),
        ("workspace-exclude", LspControl::Exclude(None)),
    ] {
        ed.execute(line).unwrap();
        assert_eq!(ed.take_lsp_control(), Some(control), "{line}");
        assert_eq!(ed.take_lsp_control(), None, "{line}: taken once");
    }
}

/// **A repository's own git filters are asked about with the same question**:
/// it names the commands git would run, each as one line of plain text, and
/// its three answers go to the front end as the other's do.
#[test]
fn the_filter_question_names_what_git_would_run_and_answers_as_the_program_one() {
    use crate::editor::LspControl;
    let folder = PathBuf::from("/somewhere/vault");
    let long = format!("sample-filter {}", "x".repeat(200));
    let programs = [
        "sample-crypt clean".to_string(),
        "sample-large\u{1b}[2J\n    filter-process".to_string(),
        long,
        "a fourth".to_string(),
    ];
    for (key, control) in [
        (Key::Char('y'), LspControl::Trust(Some(folder.clone()))),
        (Key::Char('x'), LspControl::Exclude(Some(folder.clone()))),
        (Key::Char('n'), LspControl::NotNow(folder.clone())),
    ] {
        let mut ed = Editor::new();
        assert!(ed.ask_about_a_repositorys_filters(&programs, &folder, "~/vault"));
        let asked = ed.query().expect("asked");
        let lines: Vec<&str> = asked.body.lines().collect();
        assert_eq!(lines.len(), 6, "{lines:?}");
        assert_eq!(lines[1], "sample-crypt clean");
        assert_eq!(
            lines[2], "sample-large [2J filter-process",
            "no control character, and its blanks closed up"
        );
        assert!(lines[3].ends_with('…') && lines[3].chars().count() == 161);
        assert_eq!(lines[4], "…", "the fourth is not listed");
        let keys: Vec<char> = asked.choices.iter().map(|a| a.key).collect();
        assert_eq!(keys, ['y', 'n', 'x']);
        assert!(asked.choices[0].label.contains("~/vault"));
        assert!(
            !ed.ask_about_a_repositorys_filters(&programs, &folder, "~/vault"),
            "one question at a time"
        );
        // Raised by a file opening: a key typed before it is drawn answers
        // nothing.
        ed.on_key(key);
        assert!(ed.query().is_some(), "typed ahead of the question");
        assert!(ed.the_question_was_seen());
        ed.on_key(key);
        assert!(ed.query().is_none(), "{key:?} answers");
        assert_eq!(ed.take_lsp_control(), Some(control), "{key:?}");
    }
}

/// **Whether a project folder's own program may run is asked, and the answer
/// goes to the front end**: `y` trusts the folder, `x` never, `n` and `Esc`
/// not now. Every other key leaves the question standing.
#[test]
fn the_project_program_question_hands_its_answer_to_the_front_end() {
    use crate::editor::LspControl;
    let folder = PathBuf::from("/somewhere/demo");
    for (key, control) in [
        (Key::Char('y'), LspControl::Trust(Some(folder.clone()))),
        (Key::Char('x'), LspControl::Exclude(Some(folder.clone()))),
        (Key::Char('n'), LspControl::NotNow(folder.clone())),
        (Key::Esc, LspControl::NotNow(folder.clone())),
    ] {
        let mut ed = Editor::new();
        assert!(ed.ask_about_a_project_program(
            "pyright-langserver",
            "~/demo/.venv/bin/pyright-langserver",
            &folder,
            "~/demo",
            || true,
            true,
        ));
        let asked = ed.query().expect("asked");
        let keys: Vec<char> = asked.choices.iter().map(|a| a.key).collect();
        assert_eq!(keys, ['y', 'n', 'x']);
        // A key typed before the question was drawn answers nothing.
        ed.on_key(Key::Char('y'));
        assert!(ed.query().is_some(), "typed ahead of the question");
        assert_eq!(ed.take_lsp_control(), None);
        assert!(ed.the_question_was_seen());
        assert!(
            !ed.ask_about_a_project_program(
                "other",
                "x",
                &folder,
                "~",
                || panic!("a question already standing looks nothing up"),
                false
            ),
            "one question at a time"
        );
        ed.on_key(Key::Char('j'));
        assert!(ed.query().is_some(), "a stray key answers nothing");
        assert_eq!(ed.take_lsp_control(), None);
        ed.on_key(key);
        assert!(ed.query().is_none(), "{key:?} answers");
        assert_eq!(ed.take_lsp_control(), Some(control), "{key:?}");
    }
}
