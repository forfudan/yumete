//! Searching: `/` and `*`, `n` and `gn`, the search panel and its walk over
//! the project, and replacing from the panel.

use super::*;

/// 面板裏存的是一個**相對 `PathBuf`**，分隔符是哪一個由平臺決定（Windows 上是
/// `\`）。下面那幾條斷言問的是**哪幾個檔、各幾處**，不是一個路徑怎麼拼，所以比之前
/// 先正規化成 `/`。
///
/// 寫進稿子的那一種另有規矩，見 `complete.rs::as_a_link_spells_it`。
fn slashes(path: &std::path::Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// **A capital is how you ask for the case** (#301).
///
/// A pattern with none in it ignores case; one with a capital does not. The
/// rule earns its keep on a manuscript: 漢字 has no case, so nearly every
/// search here takes the first branch for free, while `TODO` — a mark, not a
/// word — still finds only the mark.
#[test]
fn a_pattern_with_no_capital_in_it_ignores_case() {
    // 一0 段1 ␠2 T3 O4 D5 O6 ␠7 二8 段9 ␠10 t11 o12 d13 o14
    let mut ed = typed("一段 TODO 二段 todo 三段。");
    let find = |ed: &mut Editor, pattern: &str| {
        ed.set_cursor(0);
        ed.on_key(Key::Char('/'));
        for c in pattern.chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
        ed.selection()
    };
    // No capital: either one will do, so the nearer one wins.
    assert_eq!(find(&mut ed, "todo"), (3, 7), "lower case takes either");
    // A capital: the mark, and only the mark.
    assert_eq!(find(&mut ed, "TODO"), (3, 7));
    // `(?-i)` is the one-off way to mean lower case and nothing else…
    assert_eq!(find(&mut ed, "(?-i)todo"), (11, 15), "the lower-case one");
    // …and the setting is the standing one.
    ed.set_smart_case(false);
    assert_eq!(
        find(&mut ed, "todo"),
        (11, 15),
        "off: lower case means lower"
    );
}

/// **vim's `*` and `#` look for the word whole and land on its start**:
/// `the` skips `then`, and `x` after `*` takes the word's first letter.
#[test]
fn vim_star_and_hash_find_the_whole_word() {
    let mut ed = typed_vim("the then other the\n");
    press(&mut ed, "*");
    assert_eq!(ed.cursor(), 15, "the second the, not then or other");
    press(&mut ed, "x");
    assert_eq!(ed.current_buffer().text(), "the then other he\n");
    let mut ed = typed_vim("the then other the\n");
    press(&mut ed, "$#");
    assert_eq!(ed.cursor(), 0);
    // A Chinese word has no word edge and is looked for as written.
    let mut ed = typed_vim("春江花月夜，春江\n");
    press(&mut ed, "*");
    assert!(
        ed.status().contains("2/2") || ed.cursor() > 0,
        "{}",
        ed.status()
    );
}

#[test]
fn star_searches_for_the_selection() {
    let mut ed = typed("春江春江\n");
    // Two `l` for two characters: a selection here is half-open, so `v`
    // starts one of width zero rather than one covering the cursor's own
    // grapheme the way Helix does.
    press(&mut ed, "vl"); // select 春江
    press(&mut ed, "g/");
    let (from, to) = ed.selection();
    assert_eq!(
        ed.current_buffer().rope().slice(from..to).to_string(),
        "春江",
        "the other occurrence of the selected text"
    );
    assert_eq!((from, to), (2, 4));
    // The *next* one after where you are standing, which here is the
    // second of two.
    assert!(ed.status().contains("2/2"), "{}", ed.status());
}

/// **窄到擺不下就不進面板模式**（三選二）。
///
/// 26 欄的窗口上面板分到 2 欄，而 2 欄畫不出一個格子。照常開面板的話，狀態欄寫着
/// `PAN.NOR`、提示行列着鍵位，而面板那一塊是空白——人在對着一扇看不見的面板打字。
#[test]
fn a_window_too_narrow_for_the_panel_searches_on_the_line() {
    let mut ed = typed("那年冬天很冷。");
    ed.note_window(26, 10);
    ed.open_search();
    assert_eq!(ed.mode(), Mode::Search, "退回 `/` 那一行");
    assert!(
        ed.showing(crate::sidebar::View::Search).is_none(),
        "面板一扇都没開"
    );
    assert!(!ed.status().is_empty(), "說了一句為什麼");

    ed.note_window(Editor::PANEL_NEEDS, 10);
    ed.on_key(Key::Esc);
    ed.open_search();
    assert_eq!(ed.mode(), Mode::Field, "擺得下就照舊開面板");
    assert!(
        ed.showing(crate::sidebar::View::Search).is_some(),
        "面板開着"
    );
}

/// **搜索面板那四件**。
///
/// 一張測試管四條，因為它們是同一條路上的四步：開面板、走格子、改範圍、勾替換。
#[test]
fn the_search_panel_walks_the_way_it_is_drawn() {
    use crate::search_panel::{Field, Where};
    let mut ed = typed("那年冬天很冷，冷得出奇。");
    ed.open_search();
    assert_eq!(ed.search_for_test().field, Field::Query, "開在查詢框上");

    // ① **範圍那一格按 `6` 到，`jk` 永遠走不上去**（它不是輸入框：四選一，`6`
    // 換一檔；指定文件夾只能 `:search 某目錄` 進來）。它在開關那一列的末尾、包含
    // /排除上面，和那三格合成「搜哪裏、搜哪些」一組，號碼接着往下排，落在 `6`。
    // Warning: **先讓名單有行。** 空名單不是落腳點，而這一條要測的是「`j` 跳過範
    // 圍」，不是「空名單進不進得去」。
    ed.on_key(Key::Char('冬'));
    assert!(!ed.search().hits.is_empty(), "本文件是邊打邊搜的");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('j'));
    assert_eq!(
        ed.search_for_test().field,
        Field::Results,
        "j 一步到結果，不停在範圍上"
    );
    ed.on_key(Key::Char('6'));
    assert_eq!(
        ed.search_for_test().field,
        Field::Scope,
        "6 把鍵交到範圍那一格"
    );
    assert!(
        matches!(ed.search_for_test().scope, Where::Buffers),
        "本文件 → 緩衝區"
    );
    ed.on_key(Key::Char('6'));
    assert!(
        matches!(ed.search_for_test().scope, Where::Working),
        "緩衝區 → 工作路徑"
    );
    ed.on_key(Key::Char('6'));
    assert!(
        matches!(ed.search_for_test().scope, Where::Project),
        "工作路徑 → 項目路徑"
    );
    ed.on_key(Key::Char('6'));
    assert!(
        matches!(ed.search_for_test().scope, Where::Buffer),
        "轉了一圈回到本文件"
    );
    assert_eq!(ed.mode(), Mode::Normal, "輪盤從頭到尾不進打字狀態");
    ed.on_key(Key::Char('i'));
    assert_eq!(ed.mode(), Mode::Normal, "位置那一格打不了字");

    // ② **指定文件夾只有命令進得去**，而且它不在輪替上。
    ed.execute(":search .").unwrap();
    assert_eq!(
        ed.search_for_test().scope,
        Where::Named(".".into()),
        "命令的參數就是範圍"
    );
    // Warning: **命令不許把開着的面板開關掉**。
    assert!(ed.sidebar_focused(), ":search 進來，鍵在面板上");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('6'));
    assert!(
        matches!(ed.search_for_test().scope, Where::Buffer),
        "`6` 從它身上回本文件"
    );

    // ③ **包含/排除看範圍走不走磁碟**。走磁碟纔停得住。
    //
    // Warning: **先把名單填上**：空名單不是落腳點，而這一段要測的是「停得住哪幾
    // 格」。`6` 那幾下把上一趟的結果換掉了，所以在本文件上重跑一趟。
    ed.search_for_test().field = Field::Query;
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Enter);
    assert!(!ed.search().hits.is_empty(), "本文件上找得到「冬」");
    ed.search_for_test().scope = Where::Project;
    ed.search_for_test().field = Field::Query;
    ed.on_key(Key::Char('j'));
    assert_eq!(
        ed.search_for_test().field,
        Field::Include,
        "走磁碟：停在包含上"
    );
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search_for_test().field, Field::Exclude, "再往下是排除");
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search_for_test().field, Field::Results, "再往下纔是結果");

    // ③b **換回「本文件」，那三格一起灰掉**，`jk` 連同七行開關一起跳過——不讓
    // 使用者從它們上面經過浪費 `jk`。
    ed.search_for_test().scope = Where::Buffer;
    ed.search_for_test().field = Field::Query;
    ed.on_key(Key::Char('j'));
    assert_eq!(
        ed.search_for_test().field,
        Field::Results,
        "跳過開關、位置，也跳過包含排除"
    );
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.search_for_test().field, Field::Query, "回來也跳過");

    // ④ **替換是第五行，一行三態**：關 → 字面替換 → 智能大小寫 → 回關。開上就
    // 把模糊放下。
    ed.search_for_test().fuzzy = true;
    ed.on_key(Key::Char('5'));
    assert!(ed.search_for_test().replacing, "5 開上了");
    assert!(
        !ed.search_for_test().preserve_case,
        "第二檔是出廠那一種：打什麼就寫什麼"
    );
    assert!(
        !ed.search_for_test().fuzzy,
        "Warning: 模糊自動關掉——鬆的範圍不許拿去替換"
    );
    ed.on_key(Key::Char('5'));
    assert!(ed.search_for_test().replacing, "第三檔還在替換");
    assert!(
        ed.search_for_test().preserve_case,
        "第三檔是跟着原文的大小寫"
    );
    ed.on_key(Key::Char('5'));
    assert!(!ed.search_for_test().replacing, "轉一圈回到關");
    assert!(
        !ed.search_for_test().preserve_case,
        "關了就不留着上一檔的設定"
    );

    // ② 到了結果列表的頂上再按 `k`，出得去。
    ed.search_for_test().field = Field::Results;
    ed.search_for_test().selected = 0;
    ed.on_key(Key::Char('k'));
    assert_ne!(
        ed.search_for_test().field,
        Field::Results,
        "Warning: 從前 step(false) 在第 0 條上飽和，列表是進得去出不來的地方"
    );
}

/// The search panel: a box, three switches, and what they found — #419 一.
#[test]
fn the_search_panel_looks_through_the_buffer_as_you_type() {
    use crate::search_panel::Case;
    use crate::sidebar::{Side, View};
    let mut ed = typed("霜降於石階。\n那一年的霜來得早。\n無。\n");
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));

    // `空格 /` opens it, and the keys land in the box.
    type_keys(&mut ed, " /");
    assert_eq!(ed.panel(Side::Left).map(|p| p.view()), Some(View::Search));
    assert_eq!(ed.mode(), Mode::Field);
    assert_eq!(ed.panel_focus(), Some(Side::Left));

    // Typing searches; the count is the real one and the excerpts are a few
    // characters either side, not the whole paragraph.
    ed.on_key(Key::Char('霜'));
    assert_eq!(ed.search().total, 2);
    assert_eq!(ed.search().hits.len(), 2);
    assert_eq!(ed.search().hits[0].line, 0);
    assert_eq!(ed.search().hits[1].line, 1);
    assert!(ed.search().hits[1].excerpt.contains('霜'));

    // **The page follows**: `n` walks the same hits, because it is the same
    // search (#415's gap, closed).
    assert!(ed.last_search().contains('霜'), "{:?}", ed.last_search());

    // Backspacing back to nothing is 「not asked」, not 「found nothing」.
    ed.on_key(Key::Backspace);
    assert!(!ed.search().asked());
    assert_eq!(ed.search().total, 0);

    // A pattern that finds nothing is a different finding.
    ed.on_key(Key::Char('龘'));
    assert!(ed.search().asked());
    assert_eq!(ed.search().total, 0);
    assert!(!ed.search().broken);

    // **正則 off means the pattern is a string.** `。` is a full stop either
    // way, but `.` is not: with 正則 off it is one character, not any.
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Char('.'));
    assert_eq!(ed.search().total, 0, "a literal dot is not in the text");
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal, "Esc leaves the box, not the panel");
    // 匹配模式是第三行，按一下從 字面 轉到 正則。
    ed.on_key(Key::Char('3'));
    assert!(ed.search().regex);
    assert!(
        ed.search().total > 0,
        "as a pattern it matches every character"
    );

    // Warning: **A broken pattern keeps the hits and says so**, rather than
    // flickering the list empty on the way to a finished one.
    let found = ed.search().hits.len();
    ed.on_key(Key::Char('i'));
    assert_eq!(ed.mode(), Mode::Field);
    ed.on_key(Key::Char('['));
    assert!(ed.search().broken);
    assert_eq!(
        ed.search().hits.len(),
        found,
        "the last good answer is still there"
    );

    // 大小寫 is three ways round, not a tick — the first switch, `1`.
    ed.on_key(Key::Esc);
    assert_eq!(ed.search().case, Case::Smart);
    ed.on_key(Key::Char('1'));
    assert_eq!(ed.search().case, Case::Sensitive);
    ed.on_key(Key::Char('1'));
    assert_eq!(ed.search().case, Case::Insensitive);
    ed.on_key(Key::Char('1'));
    assert_eq!(ed.search().case, Case::Smart, "round again");
}

/// **`Enter` 只做一件事：跑一遍搜索**。它不改光標位置，不改狀態——好處是在搜得到
/// 和搜不到東西的時候，`Enter` 的行為都一樣。
///
/// Warning: **它不兼「把鍵交到第一條結果上」**——那會讓它在找得到和找不到的時候做
/// 兩件不同的事，正是這一條要去掉的分岔。
#[test]
fn enter_only_runs_the_search_and_changes_nothing_else() {
    use crate::search_panel::Field;
    let mut ed = typed("霜降於石階。\n那一年的霜來得早。\n霜花結在窗上。");
    ed.open_search();
    ed.on_key(Key::Char('霜'));
    assert_eq!(ed.search().total, 3, "本文件是邊打邊搜的");

    ed.on_key(Key::Enter);
    // **跑完把鍵交回面板**，可**落在哪一格不動**。
    assert_eq!(ed.mode(), Mode::Normal, "「打完了，去找」是一句完整的話");
    assert_eq!(
        ed.search().field,
        Field::Query,
        "焦點没動——去結果是接着按 j"
    );
    assert_eq!(ed.search().total, 3);

    // **找不到的時候一模一樣**——這就是這條規矩買來的東西。
    // Warning: 上一下 `Enter` 已經把鍵交回面板了，要改詞得先 `/` 回那一行、再 `i`
    // 進去（`/` 只挪窩，不進 insert）。
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Char('甲'));
    assert_eq!(ed.search().total, 0);
    ed.on_key(Key::Enter);
    assert_eq!(ed.mode(), Mode::Normal, "找不到，Enter 也是同一句話");
    assert_eq!(ed.search().field, Field::Query);

    // 去結果就是接着按 `j`。
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Results);
}

/// **`/` 回搜索框換一個詞，`hl` 在框裏挪光標，`i` 從光標處插**。
#[test]
fn the_panel_walks_letters_with_hl_and_comes_back_to_the_box_with_a_slash() {
    use crate::search_panel::Field;
    let mut ed = typed("那年冬天很冷，冷得出奇。");
    ed.open_search();
    for c in "冬天".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Results, "鍵落到結果上了");

    // ① **`/` 不管站在哪一格，都回搜索行：光標末尾、字留着，可是不進 insert。**
    //
    // Warning: **挪窩和打字是兩個鍵**：`/` 從任何位置快速跳到搜索行但不進插入模
    // 式，要再按一下 `aci`。這扇面板有四個輸入框，`aci` 要留給「就地插入」，跨格子
    // 纔歸 `/`。
    ed.on_key(Key::Char('/'));
    assert_eq!(ed.mode(), Mode::Normal, "回到了那一行，可是還没進去");
    assert_eq!(ed.search().field, Field::Query);
    assert!(ed.search().ghost_now().is_empty(), "框裏有字，没有灰字");
    assert_eq!(
        ed.search().caret,
        ed.search().query.chars().count(),
        "光標在末尾"
    );
    ed.on_key(Key::Char('i'));
    assert_eq!(ed.mode(), Mode::Field, "再按一下 i 纔打得了字");
    ed.on_key(Key::Char('夜'));
    assert_eq!(ed.search().query, "冬天夜", "接在後面");
    for _ in 0..3 {
        ed.on_key(Key::Backspace);
    }
    ed.on_key(Key::Char('霜'));

    // ② `hl` 在框裏挪光標，不再走格子。
    ed.on_key(Key::Esc);
    for c in "降石".chars() {
        ed.on_key(Key::Char('i'));
        ed.on_key(Key::Char(c));
        ed.on_key(Key::Esc);
    }
    assert_eq!(ed.search().query, "霜降石");
    let end = ed.search().caret;
    assert_eq!(end, 3, "光標出廠在末尾");
    ed.on_key(Key::Char('h'));
    assert_eq!(ed.search().caret, 2);
    assert_eq!(
        ed.search().field,
        Field::Query,
        "Warning: 走的是字，不是格子"
    );
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.search().caret, 3);
    assert_eq!(ed.search().field, Field::Query);

    // ③ `i` 從光標那裏插，不跳末尾。
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('大'));
    assert_eq!(ed.search().query, "霜大降石", "插在光標那裏");

    // ④ 走到別的格子，光標跟着挪到那一格的末尾——一個 caret 伺候所有的框。
    // Warning: **位置那一格 `jk` 走不上去**（它和開關同一列），按 `6`；它不是輸入
    // 框，所以光標不往那裏挪，也不畫在那裏。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('6'));
    assert_eq!(ed.search().field, Field::Scope);
    assert!(!ed.search().takes_text(), "位置那一格打不了字");

    // 包含那一格是真的輸入框，走上去光標就挪到它的末尾。
    ed.search_for_test().scope = crate::search_panel::Where::Project;
    ed.search_for_test().include = "*.md".into();
    ed.search_for_test().field = Field::Query;
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Include);
    assert_eq!(
        ed.search().caret,
        4,
        "Warning: 不挪的話，塊光標會停在框外面"
    );
}

/// **一行都没有的名單不是一個落腳點**。
///
/// 空名單什麼都不畫，所以鍵也不許走得進去：否則往前走是「按了 `j` 人不見了」，往
/// 回繞是「按 `k` 消失一下，再按又出現在『排除』那一行」——繞過的正是隊尾那個空
/// 名單。
#[test]
fn an_empty_list_is_not_a_place_to_stand() {
    use crate::search_panel::{Field, Where};
    let mut ed = typed("那年冬天很冷。");
    ed.open_search();
    ed.on_key(Key::Esc);
    assert_eq!(ed.search().field, Field::Query);
    assert!(ed.search().hits.is_empty(), "還没搜，名單空着");

    // ① 本文件、没有換框、没有包含排除——「搜」底下無處可去，`j` 原地不動。
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Query, "空名單不是落腳點");

    // ② 往回繞也不許掉進去：走磁盤的範圍下，`k` 一下就到「排除」。
    ed.search_for_test().scope = Where::Working;
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.search().field, Field::Exclude, "繞過空名單");

    // ③ 名單有行了，它照舊是一個落腳點。
    ed.search_for_test().scope = Where::Buffer;
    ed.search_for_test().field = Field::Query;
    // 還在 `PAN.NOR`，先 `i` 進去纔打得了字。
    ed.on_key(Key::Char('i'));
    for c in "冬天".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    assert!(!ed.search().hits.is_empty(), "找到了");
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Results, "有行就走得進去");
}

/// **記着的那個詞是一行灰字，不是一段選中的文字**（§5.74）。
///
/// 搜過「這」、回到正文、再按 `空格 /`，搜索框不是一條亮色長條：整條反白在這個倉
/// 裏別處是「這一整段被選上了」，而那一刻它想說的是「上次搜的是這個」——同一個樣
/// 子不能說兩件事。和 `/` 那一行一個規矩：框是空的，詞寫成灰字。
#[test]
fn the_remembered_pattern_is_a_grey_guess_not_a_selection() {
    use crate::search_panel::Field;
    let mut ed = typed("霜降於石階。\n那一年的霜來得早。");
    ed.open_search();
    for c in "霜".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.on_key(Key::Char('q'));

    // ① 再開一次：框空着，上次那個詞是灰的。
    ed.open_search();
    assert_eq!(ed.search().field, Field::Query);
    assert_eq!(ed.search().query, "", "框是空的");
    assert_eq!(ed.search().ghost_now(), "霜", "上次那個詞寫成灰字");
    assert_eq!(ed.search().caret, 0, "光標在最前，同 `/`");

    // ② `Tab` 把灰字收進來。Warning: **框裏有字之後 `Tab` 還是「下一格」**——灰字只在
    // 空框上有，收完就没了，所以兩件事不打架。
    ed.on_key(Key::Tab);
    assert_eq!(ed.search().query, "霜", "Tab 收進來了");
    assert_eq!(ed.search().ghost_now(), "", "收完就没有灰字了");
    assert_eq!(ed.search().caret, 1, "光標跟到末尾");
    ed.on_key(Key::Tab);
    assert_ne!(ed.search().field, Field::Query, "再按一下就是下一格");

    // ③ 打字就是打字，不必先替掉什麼。
    ed.open_search();
    assert_eq!(ed.search().ghost_now(), "霜");
    // 「年」在那一句裏真有，④ 纔看得出它去找了。
    ed.on_key(Key::Char('年'));
    assert_eq!(ed.search().query, "年");
    assert_eq!(ed.search().ghost_now(), "", "一打字灰字就没了");

    // ④ 空框按 `Enter` ＝ 再找一次它，同 `/⏎`。
    // Warning: 還在框裏，`q` 是一個字——先 `Esc` 出來纔是「關」。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('q'));
    ed.open_search();
    assert_eq!(ed.search().query, "", "框是空的");
    ed.on_key(Key::Enter);
    assert_eq!(ed.search().query, "年", "Enter 先把灰字收進來");
    assert!(ed.search().total > 0, "而且真的去找了");
}

/// **挪窩和打字是兩個鍵**。
///
/// `aci` 只在那一行上用；`/` 從任何位置快速跳到搜索行但不進插入模式，要再按一下
/// `aci`。
///
/// Warning: **這扇面板有四個輸入框**（查詢/換成/包含/排除），這是分開的理由：
/// 要是 `aci` 也能跨格子回查詢框，站在「包含」裏就再也按不出「在包含裏插入」了。
#[test]
fn moving_to_the_query_row_and_typing_in_it_are_two_keys() {
    use crate::search_panel::Field;
    let mut ed = typed("那年冬天很冷。");
    ed.open_search();
    for c in "冬天".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);

    // 「位置」那一格打不了字——`aci` 在它上面照舊只說一句，不挪窩。
    ed.on_key(Key::Char('6'));
    assert_eq!(ed.search().field, Field::Scope);
    for key in ['i', 'a', 'c', 'I', 'A', 'C'] {
        ed.on_key(Key::Char(key));
        assert_eq!(ed.search().field, Field::Scope, "`{key}` 不該挪窩");
        assert_eq!(ed.mode(), Mode::Normal, "`{key}` 不該進 insert");
        assert!(!ed.status().is_empty(), "`{key}` 要說一句");
    }

    // `/` 挪得了窩，可是停在門口。
    ed.on_key(Key::Char('/'));
    assert_eq!(ed.search().field, Field::Query, "`/` 回搜索行");
    assert_eq!(ed.mode(), Mode::Normal, "`/` 不進 insert");
    ed.on_key(Key::Char('i'));
    assert_eq!(ed.mode(), Mode::Field, "再按一下纔進去");
    assert_eq!(ed.search().query, "冬天", "一路上没動過搜索詞");
}

/// **框裏的 Normal 也編輯得了**：`d` 刪光標選區這一類鍵在 Normal 裏照樣能用，
/// 不必移到最後、`i` 進插入、再從後往前刪。
///
/// 鍵全是正文裏同名同義的那幾個，一個都没新發明。Warning: **`gh`/`gl` 和 `w b e` 不
/// 搬進來**：它們是為一長行散文準備的，而這是個兩三個字的框；`A`/`I` 本來就把
/// 行首行尾這兩個去處帶上了。
#[test]
fn the_box_deletes_and_changes_where_the_cursor_stands() {
    use crate::search_panel::Field;
    let mut ed = typed("那年冬天很冷。");
    ed.open_search();
    for c in "冬天很冷".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);

    // `hhh` 退到「天」上，`d` 刪它——正文裏 `d` 刪選區，框裏光標壓着誰就是誰。
    for _ in 0..3 {
        ed.on_key(Key::Char('h'));
    }
    assert_eq!(ed.search().caret, 1);
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.search().query, "冬很冷");
    // Warning: **刪完照樣邊改邊搜**：本文件那一種不必按 Enter。
    assert_eq!(ed.search().total, 0, "「冬很冷」不在正文裏");

    // `c` ＝ **刪了再插**，不是「不刪只插」：光標壓着「很」，它先没。
    ed.on_key(Key::Char('c'));
    assert_eq!(ed.mode(), Mode::Field);
    ed.on_key(Key::Char('天'));
    assert_eq!(ed.search().query, "冬天冷");
    assert_eq!(ed.search().caret, 2);

    // `D` 刪到行尾；光標停在哪就從哪開始。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('D'));
    assert_eq!(ed.search().query, "冬天");

    // 三個入口：`a` 光標後、`I` 行首、`A` 行尾。
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('a'));
    assert_eq!(ed.mode(), Mode::Field);
    ed.on_key(Key::Char('冷'));
    assert_eq!(ed.search().query, "冬天冷", "插在光標**後面**");
    // Warning: **光標停在末尾的時候 `D` 刪掉最後那一個字**，不答「無事可刪」。同
    // 一個位置上 `d` 也這麼做（按的人想刪的是看得見的最後那個字）——一行鍵位寫着
    // 「dD 刪除」，兩個鍵對同一個光標位置只有一種答案。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('D'));
    assert_eq!(ed.search().query, "冬天", "末尾按 D 刪掉看得見的最後一個字");
    // 刪掉了，補回來再往下走。
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Char('冷'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.search().query, "冬天冷");
    ed.on_key(Key::Char('I'));
    ed.on_key(Key::Char('下'));
    assert_eq!(ed.search().query, "下冬天冷");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('A'));
    ed.on_key(Key::Char('了'));
    assert_eq!(ed.search().query, "下冬天冷了");

    // Warning: **站在結果上，這幾個鍵一個都不許動框。**
    //
    // 先換一個找得到的詞：空名單不是落腳點，而「下冬天冷了」一處都配不上，`j` 於
    // 是原地不動。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Ctrl('u'));
    ed.on_key(Key::Char('冷'));
    assert!(!ed.search().hits.is_empty(), "本文件是邊打邊搜的");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Results);
    let was = ed.search().query.clone();
    for k in ['d', 'D', 'c', 'C', 'a', 'I', 'A'] {
        ed.on_key(Key::Char(k));
    }
    assert_eq!(ed.search().query, was, "結果那一格上它們什麼都不是");
}

/// **簡繁異字形：「書齋」找得到「书斋」**。
///
/// 表與那個**有意的不對稱**在 [`crate::glyphs`]；這一條盯的是它真的接到了面板上。
#[test]
fn a_query_in_one_script_finds_the_other_writing() {
    use crate::search_panel::Field;
    let mut ed = typed("書齋的雪。\n书斋杂记的雪。\n他的頭髮白了。\n他的头发白了。\n");
    ed.open_search();
    for c in "書齋".chars() {
        ed.on_key(Key::Char(c));
    }
    assert_eq!(ed.search().total, 2, "繁簡兩行都找得到");

    // Warning: **含混的放寬，精確的不放。** `class(發)` 是「發发」，不含「髮」：
    // 所以搜「發」中的是第 4 行的「头发」，**不是**第 3 行的「頭髮」。
    for _ in 0..2 {
        ed.on_key(Key::Backspace);
    }
    ed.on_key(Key::Char('發'));
    assert_eq!(ed.search().total, 1, "只有一處");
    assert_eq!(
        ed.search().hits[0].line,
        3,
        "中的是「头发」那一行，不是「頭髮」"
    );
    ed.on_key(Key::Backspace);
    for c in "头发".chars() {
        ed.on_key(Key::Char(c));
    }
    assert_eq!(ed.search().total, 2, "「头发」是含混的那一個，兩邊都中");

    // **中文匹配是第二行，四態**：繁簡+拼音 → 繁簡 → 拼音 → 無。按兩下就走到
    // 「只剩拼音」，簡繁折疊關掉了。
    assert!(ed.search().glyphs, "出廠開着");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('2'));
    assert!(
        ed.search().glyphs && !ed.search().pinyin,
        "第二態：只剩繁簡"
    );
    ed.on_key(Key::Char('2'));
    assert!(
        !ed.search().glyphs && ed.search().pinyin,
        "第三態：只剩拼音"
    );
    assert_eq!(ed.search().total, 1, "關掉之後只有「头发」那一行");

    // Warning: **和正則不互斥。** 整串改寫會把使用者寫的 `.` `*` 一起吃掉，所以
    // `glyphs::widen_pattern` 先解析式子，只折「原樣打出來的那些字」。
    ed.on_key(Key::Char('2'));
    ed.on_key(Key::Char('2'));
    assert!(
        ed.search().glyphs && ed.search().pinyin,
        "轉一圈回到出廠那一態"
    );
    ed.on_key(Key::Char('3'));
    assert!(ed.search().regex);
    assert_eq!(ed.search().total, 2, "正則底下照樣折字形：「头发」兩邊都中");
    assert_eq!(ed.search().field, Field::Query, "按號碼不挪焦點");
}

/// **拼音搜索：`shuzhai` 找得到「書齋」「书斋」**。
///
/// **只認全拼**：`sz` 和 `shuzh` 都不算。
#[test]
fn letters_find_the_characters_they_are_read_as() {
    use crate::search_panel::Field;
    let mut ed = typed("那年書齋下起了大雪。\n山那邊是书斋。\n路上遇見一個人。\n");
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    type_keys(&mut ed, " /");
    for c in "shuzhai".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(ed.search().pinyin, "出廠開着");
    assert_eq!(ed.search().total, 2, "簡繁兩種寫法念的是同一個音，都中");

    // Warning: **只認全拼**：半個音節不算。`shuzh` 的 `zh` 湊不成一個音節。
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Backspace);
    assert_eq!(ed.search().total, 0, "「shuzh」的 zh 湊不成音節，不算");

    // Warning: **而 `shu` 是算的**——它本身就是一整個音節，中的是兩個「書」。
    // 「只認全拼」說的是「每個字吃掉一整個音節」，不是「必須把詞打完」。
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Backspace);
    assert_eq!(ed.search().total, 2, "兩個「書」");

    // 按 `3` 關掉，拼音那一路就不跑了。
    let mut ed = typed("那年書齋下起了大雪。\n");
    type_keys(&mut ed, " /");
    for c in "shuzhai".chars() {
        ed.on_key(Key::Char(c));
    }
    assert_eq!(ed.search().total, 1);
    // 中文匹配按三下：繁簡+拼音 → 繁簡 → 拼音 → 無。
    ed.on_key(Key::Esc);
    for _ in 0..3 {
        ed.on_key(Key::Char('2'));
    }
    assert!(!ed.search().pinyin);
    assert_eq!(
        ed.search().total,
        0,
        "關掉就只剩字面那一路，而文稿裏没有這七個字母"
    );
    assert_eq!(ed.search().field, Field::Query, "按號碼不挪焦點");
}

/// **模糊: 「差不多是這幾個字」** — a novelist remembers roughly which
/// characters but not the sentence. The panel's other setting is a regular
/// expression, which answers a different question (a *shape*); this one is a
/// fourth switch, and it stands in place of 正則 and 完整匹配 rather than
/// beside them.
#[test]
fn the_loose_switch_finds_a_half_remembered_phrase() {
    let mut ed = typed("他輕輕地説了一句。\n他説。\n走了很久，天亮纔聽見有人説話。\n");
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    type_keys(&mut ed, " /");
    type_keys(&mut ed, "他説");
    assert_eq!(ed.search().total, 1, "as a string, only the exact one");

    // 模糊是匹配模式的第三態。Warning: 光標走不上去——`Esc` 出框，按兩下 `3`：
    // 字面 → 正則 → 模糊。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('3'));
    ed.on_key(Key::Char('3'));
    assert!(ed.search().fuzzy);

    // 他輕輕地説 as well as 他説 — and **not** the third line, where the two
    // characters are a sentence apart: that is the window, and without it this
    // switch would answer 「every line」.
    assert_eq!(ed.search().total, 2);
    assert_eq!(ed.search().hits[0].line, 0);
    assert_eq!(ed.search().hits[1].line, 1);

    // Warning: The page is left a pattern it can keep: `n` walks the **exact** ones,
    // which are a subset of the list, rather than a regex that cannot say
    // 「nearly」.
    assert_eq!(ed.last_search(), "他説");

    // **匹配模式是三選一**：字面 → 正則 → 模糊 → 回字面。不是兩個獨立的勾——那樣
    // 「兩個都關」纔是默認，那一檔没有名字。此刻停在模糊，再按兩下繞回正則。
    ed.on_key(Key::Char('3'));
    assert!(!ed.search().fuzzy && !ed.search().regex, "模糊 → 字面");
    ed.on_key(Key::Char('3'));
    assert!(ed.search().regex);
    assert!(!ed.search().fuzzy, "正則 and 模糊 are not both on");
}

/// **模糊 is for finding, never for replacing.** A loose match covers
/// characters nobody typed, so 「replace them all」 would hand the manuscript
/// a range the writer cannot predict.
#[test]
fn the_loose_switch_is_not_there_when_the_panel_replaces() {
    let mut ed = typed("他輕輕地説了一句。\n");
    type_keys(&mut ed, " /");
    ed.on_key(Key::Esc);
    // 匹配模式按兩下：字面 → 正則 → 模糊。
    ed.on_key(Key::Char('3'));
    ed.on_key(Key::Char('3'));
    assert!(ed.search().fuzzy);

    ed.execute(":replace").unwrap();
    assert!(ed.search().replacing);
    assert!(
        !ed.search().fuzzy,
        "it comes off when the panel starts changing things"
    );
    // Warning: **而且轉不回去**：替換開着的時候匹配模式只在 字面 和 正則 之間轉，
    // 繞幾圈都到不了模糊。
    for _ in 0..6 {
        ed.on_key(Key::Char('3'));
        assert!(!ed.search().fuzzy, "替換開着就轉不到模糊");
    }
}

/// `空格 /` fills the box with something worth pressing Enter on — #419.
#[test]
fn the_box_opens_holding_the_last_pattern_or_what_is_marked() {
    let mut ed = typed("霜降於石階。\n那一年的霜來得早。\n");
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));

    // Nothing searched yet and nothing marked: an empty box. Warning: The cursor
    // covers its own grapheme, and that is **not** a selection anybody made.
    type_keys(&mut ed, " /");
    assert_eq!(ed.search().query, "");
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));

    // **再開一次：框是空的，上次那個詞寫成灰字**，不是整條選中——那會讓人疑惑
    // 是什麼意思。打字就是打字，`Tab` 把灰字收進來，`Enter` 直接再找一次它——同
    // `/` 那一行。
    type_keys(&mut ed, " /");
    assert_eq!(ed.search().query, "", "框是空的");
    assert_eq!(ed.search().ghost_now(), "霜", "上次那個詞寫成灰字");
    ed.on_key(Key::Char('雪'));
    assert_eq!(ed.search().query, "雪", "打字就是打字，不必先替掉什麼");
    assert_eq!(ed.search().ghost_now(), "", "一打字灰字就没了");

    // A short selection wins over it: you marked it, the intention is on the
    // screen.
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('v'));
    ed.on_key(Key::Char('l'));
    type_keys(&mut ed, " /");
    assert_eq!(ed.search().query, "霜降", "{:?}", ed.search().query);
}

/// **看一眼不是改一下**。
///
/// 走到別的檔的命中上，面板自己為了預覽把那一份打開了。「名單還算不算數」問的
/// `search_mark` 不許把自己造成的變化讀成「稿子動過了」：一個字都没改，標題就不從
/// 「找到 2 處」變成「按 Enter 重新查找」。
#[test]
fn walking_onto_a_hit_in_another_file_does_not_stale_the_list() {
    let dir = a_little_book("previewstale");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.open_search_with("霜", crate::search_panel::Where::Project);
    ed.settle_search();
    assert!(
        ed.search().hits.len() > 2,
        "好幾個檔：{:?}",
        ed.search().files
    );
    assert!(!ed.search_is_stale(), "剛跑完的名單當然算數");

    // 一路走到頭——中間一定會跨進別的檔。
    let crossed = (0..ed.search().rows().len()).any(|_| {
        ed.on_key(Key::Char('j'));
        ed.current_buffer()
            .path()
            .is_some_and(|p| p.ends_with("b.md"))
    });
    assert!(crossed, "走到別的檔上了");
    assert!(!ed.search_is_stale(), "預覽不是修改：{}", ed.status());
    std::fs::remove_dir_all(&dir).ok();
}

/// **`ye --grep … --open`**：面板開着、搜索跑完、鍵落在第一處命中上。
#[test]
fn the_command_line_can_open_the_editor_with_the_search_already_run() {
    let dir = a_little_book("openwith");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_search_with("霜", crate::search_panel::Where::Project);
    // **那一趟是欠着的**：前端先畫一幀再在背景裏跑，而没有主循環的呼叫方自己還
    // 掉——`--shot` 和 `--keys` 那兩條路做的就是這一下。
    ed.settle_search();

    assert_eq!(ed.search().query, "霜");
    assert!(ed.search().total >= 4, "找到了：{}", ed.search().total);
    assert_eq!(
        ed.search().field,
        crate::search_panel::Field::Results,
        "鍵在名單上"
    );
    // **站的是第一處命中，不是第一個檔名。** 停在檔名那一行上，正文那半還是空的。
    assert!(
        matches!(ed.search().row(), Some(crate::search_panel::Row::Hit(_))),
        "站在命中上，而不是 {:?}",
        ed.search().row()
    );
    assert!(
        ed.current_buffer().path().is_some(),
        "正文那半開着那一處所在的檔"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **Searching past this file** — #419 二.
#[test]
fn the_search_panel_walks_the_folder_when_it_is_told_to() {
    use crate::search_panel::{Row, Where};
    use crate::sidebar::Side;
    let dir = a_little_book("searchtree");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();

    // Warning: **A wider scope does not run as you type.** A hundred chapters read
    // off the disk per letter is not a thing to do, and the panel says so.
    ed.execute(":search-working").unwrap();
    ed.on_key(Key::Char('霜'));
    assert!(ed.search().stale, "it is waiting to be told to look");
    ed.on_key(Key::Enter);
    // Warning: **走磁盤那一趟是欠着的**：`Enter` 只記一筆，前端畫完一幀「正在找…」
    // 再回頭跑。没有主循環的地方自己還（`settle_search`）。
    assert!(ed.is_scanning(), "記下了，還没跑");
    ed.settle_search();
    assert!(!ed.search().stale);

    // Four: one here, two next door, one in the chapter above. **The file
    // being written is searched once**, from memory — not again off the disk.
    assert_eq!(ed.search().total, 4, "{:?}", ed.search().hits);
    let rows = ed.search().rows();
    let files: Vec<String> = rows
        .iter()
        .filter_map(|r| match r {
            Row::File { path, hits, .. } => Some(format!("{} {hits}", slashes(path))),
            Row::Hit(_) => None,
        })
        .collect();
    assert_eq!(
        files,
        vec![
            "卷一/a.md 1".to_string(),
            "c.md 1".to_string(),
            "卷一/b.md 2".to_string()
        ]
    );

    // **Unsaved work is work.** What is on the screen is what is searched.
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    for c in "i霜霜".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    type_keys(&mut ed, " /");
    // Warning: **開面板那一下不順手搜一趟**：框是空的，記着的那個詞只是一行灰字。
    // `Enter` 把灰字收進來再去找，而走磁盤那一趟是欠着的，所以這裏要還一次——同
    // 上面第一段。
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 6, "the two just typed count too");

    // 項目路徑：這本書没有 `.git` 也没有 `.yumete`，所以它就是工作路徑本身。
    ed.execute(":search-project").unwrap();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 6, "{:?}", ed.search().total);
    assert!(
        ed.search()
            .hits
            .iter()
            .any(|h| h.file.as_ref().is_some_and(|p| p.ends_with("c.md"))),
        "the one above is in it too"
    );

    // **緩衝區那一檔只看內存**，磁碟上没打開的那幾個檔不在裏面。
    ed.execute(":search-buffers").unwrap();
    ed.on_key(Key::Enter);
    let in_buffers = ed.search().total;
    assert!(in_buffers < 6, "打開的那幾份而已，{in_buffers}");
    assert!(
        ed.search().hits.iter().all(|h| h.buffer.is_some()),
        "每一處命中身上記着是哪一個緩衝區"
    );

    // A folder named outright — and one that is not there says so rather
    // than quietly searching this file alone.
    //
    // Warning: **相對路徑從工作路徑算起**（見下一支測試），不從**當前緩衝的文件
    // 夾**算起——否則同一個 `../卷一` 在不同的 buffer 裏指着不同的地方，而屏幕上看
    // 不出來。這裏 `set_root` 把工作路徑也挪到了書根上，所以這個文件夾的名字就是
    // `卷一`。
    ed.execute(":search 卷一").unwrap();
    assert!(matches!(ed.search().scope, Where::Named(_)));
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 5, "the same folder by another name");
    ed.execute(":search 没有這個").unwrap();
    assert_eq!(ed.status(), say!("search.no-such-folder", "没有這個"));

    // Nothing was left on the left-hand slot but the panel itself.
    assert!(ed.panel(Side::Left).is_some());
    std::fs::remove_dir_all(&dir).ok();
}

/// **一個空文件夾不說「2 處」**。
///
/// 範圍指名一個文件夾的時候，眼前這一份只在它在那個文件夾底下時纔從內存裏搜。算
/// 「它相對根叫什麼名字」那一句不許寫成 `strip_prefix(…).unwrap_or(here)`——剝不
/// 掉就把整條絕對路徑當名字接着用，屏幕上唯一看得出的破綻是檔名那一行變成一條截
/// 斷的絕對路徑。
#[test]
fn a_named_folder_does_not_search_the_file_you_happen_to_have_open() {
    let dir = a_little_book("searchoutside");
    let empty = dir.join("空的");
    std::fs::create_dir_all(&empty).unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();

    // ① 空文件夾就是空的——眼前這一份有「霜」也不算。
    ed.execute(":search 空的").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 0, "{:?}", ed.search().hits);

    // ② 指名一個真的文件夾，只算它底下的。`卷一` 裏有 a.md（1）和 b.md（2）。
    ed.execute(":search 卷一").unwrap();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 3, "{:?}", ed.search().hits);

    // ③ 眼前這一份在根底下的時候照舊從內存裏搜——没存的字也要找得到。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    for c in "i霜".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    type_keys(&mut ed, " /");
    ed.execute(":search 卷一").unwrap();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(
        ed.search().total,
        4,
        "剛打的那一個也算：{:?}",
        ed.search().total
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **開了中文匹配，不把人家對的正則說成錯的**。
///
/// 把一個字換成 `[…]` 是合法性上的降級：`(?-u)` 底下類裏放不下多字節的字，248 層
/// 括號加一層就超了嵌套上限，六萬個漢字乘八倍就超了程序上限。三種都是「本來編得
/// 過、開了開關編不過」，面板不許把編不過畫成**你寫錯了**。
#[test]
fn widening_a_pattern_never_makes_it_stop_compiling() {
    let mut ed = typed("書齋下雪。");
    ed.open_search();
    for c in "(?-u)書".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    // `3` 轉一檔：字面 → 正則。
    ed.on_key(Key::Char('3'));
    assert!(ed.search().regex, "轉到正則了");
    assert!(ed.search().glyphs, "中文匹配出廠開着");
    ed.on_key(Key::Enter);
    assert!(!ed.search().broken, "式子是對的，不許說它壞");
    assert_eq!(ed.search().total, 1, "{:?}", ed.search().hits);

    // 嵌套那一種：248 層括號裏一個漢字，加一層方括號就過不去。
    let deep = format!("{}書{}", "(".repeat(248), ")".repeat(248));
    let mut ed = typed("書齋");
    ed.open_search();
    for c in deep.chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('3'));
    ed.on_key(Key::Enter);
    assert!(!ed.search().broken, "248 層也是對的式子");
    assert_eq!(ed.search().total, 1);
}

/// **`R` 動一個以上的檔就走中央那扇窗**。
///
/// 只要改了一個以上的緩衝區或檔，就要確認：兩個檔就彈；只動一個檔的照舊是狀態欄
/// 上那一行。
///
/// Warning: **閘不是「超過 10 個文件**而且**超過 100 處」**：那條線底下三個檔和一
/// 個檔一字不差，而那正是「看得見的那一處」和「看不見的那一本」的分界。
#[test]
fn replacing_a_whole_book_asks_in_the_middle_of_the_screen() {
    let armed = |files: usize, hits: usize| {
        let mut ed = typed("霜一\n霜二\n");
        ed.execute(":replace").unwrap();
        ed.on_key(Key::Char('霜'));
        ed.on_key(Key::Tab);
        ed.on_key(Key::Char('雪'));
        ed.on_key(Key::Enter);
        ed.on_key(Key::Esc);
        // 名單本身只有這一份稿子；兩個數字直接擺成要驗的那一對。
        let panel = ed.search_for_test();
        panel.field = crate::search_panel::Field::Results;
        panel.total = hits;
        panel.files = (0..files)
            .map(|n| (Some(std::path::PathBuf::from(format!("卷{n}.md"))), None))
            .collect();
        ed.on_key(Key::Char('R'));
        ed
    };

    // 一本書：中央那一扇。
    let ed = armed(20, 2000);
    let asked = ed.query().expect("中央那一扇要擺出來");
    assert_eq!(
        asked.title,
        say!("write.oversize-title"),
        "和 :w 同一個標題"
    );
    assert_eq!(asked.body, say!("search.replace-all-what", 20, 2000));
    assert_eq!(asked.choices.len(), 2, "繼續/取消，没有「看一眼」");

    // **兩個檔也彈**，哪怕只有兩處。
    let ed = armed(2, 2);
    let asked = ed.query().expect("兩個檔就該停一下");
    assert_eq!(asked.body, say!("search.replace-all-what", 2, 2));

    // **一個檔也停**：站在檔名那一行上按 `r`（動的是同一批字）走的是中央窗，這裏
    // 也一樣，不落到狀態欄上那一行小浮框。問句和 `r` 那一扇同一句。
    let ed = armed(1, 9);
    let asked = ed.query().expect("一個檔也要停一下");
    assert!(asked.body.contains('9'), "說的是那 9 處：{}", asked.body);
    assert_eq!(
        asked.title,
        say!("write.oversize-title"),
        "同一扇窗，同一個標題"
    );
}

/// **替換做到一半按 `Esc`：先問一句，三條路**。
///
/// 「已替換 N 個文件，確定終止嗎？」——`y` 終止並保留當前替換結果、`u` 全部撤回、
/// `n` 繼續替換。這一條驗的是那三條路各自落在哪裏，以及 `Esc` 讀成「不中止」。
#[test]
fn stopping_a_replace_halfway_asks_which_of_three_things_to_do() {
    // 四十個檔：過了 `REPLACE_IN_ONE_GO`，所以它是分批做的，中間停得下來。
    let armed = || {
        let mut ed = typed("霜降\n");
        ed.execute(":replace").unwrap();
        ed.on_key(Key::Char('霜'));
        ed.on_key(Key::Tab);
        ed.on_key(Key::Char('雪'));
        ed.on_key(Key::Enter);
        ed.on_key(Key::Esc);
        let panel = ed.search_for_test();
        panel.field = crate::search_panel::Field::Results;
        panel.total = 40;
        panel.files = (0..40)
            .map(|n| (Some(std::path::PathBuf::from(format!("卷{n}.md"))), None))
            .collect();
        ed.on_key(Key::Char('R'));
        // 中央那一扇問「動得太多」——答應它。
        ed.on_key(Key::Char('y'));
        assert!(ed.replacing_a_batch(), "分批做着");
        ed
    };

    let mut ed = armed();
    assert_eq!(
        ed.replace_progress(),
        Some((0, 40, "卷0.md".to_string())),
        "走到哪了"
    );

    // `Esc`：三條路擺出來，而且這會兒不往下做了。
    ed.ask_whether_to_stop_replacing();
    let asked = ed.query().expect("要問一句");
    assert_eq!(asked.body, say!("search.abort-what", 0));
    assert_eq!(asked.choices.len(), 3, "留着/全撤回/繼續");
    assert!(!ed.replacing_a_batch(), "問着的時候不往下做");

    // `n`：接着做。
    ed.on_key(Key::Char('n'));
    assert!(ed.query().is_none());
    assert!(ed.replacing_a_batch(), "答了繼續就接着做");

    // `Esc` 本身讀成「不中止」——順手按下去不會把一趟做了一半的替換丟在那裏。
    ed.ask_whether_to_stop_replacing();
    ed.on_key(Key::Esc);
    assert!(ed.replacing_a_batch(), "Esc ＝ n ＝ 繼續");

    // `y`：停在這裏。
    ed.ask_whether_to_stop_replacing();
    ed.on_key(Key::Char('y'));
    assert!(!ed.replacing_a_batch(), "不做了");
    assert_eq!(ed.replace_progress(), None, "那一批不在了");
}

/// **`R` 問的問題要和名單上那個一樣**（否則會丟字）。
///
/// 名單是**逐行**跑出來的，`swap_all` 也逐行跑，不把整份稿子接成一條字符串再跑一
/// 次式子：那樣一個跨行的貪婪式子一口吃掉整份稿子——`霜[\s\S]*三` 在三行的稿子上
/// 名單寫着「1 處」，按 `R` 之後磁碟上只剩兩個字節，而同一處按 `r` 做的是對的事。
/// 同一張名單上 `r` 和 `R` 只有一種答案。
#[test]
fn replacing_them_all_asks_the_question_the_list_answered() {
    // ① 跨行的貪婪式子：只換名單上那一處。
    let mut ed = typed("霜一\n霜二\n霜三\n");
    ed.execute(":replace").unwrap();
    for c in "霜[\\s\\S]*三".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Tab);
    for c in "X".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('3')); // 字面 → 正則
    assert!(ed.search().regex);
    ed.on_key(Key::Enter);
    assert_eq!(ed.search().total, 1, "名單上就一處：{:?}", ed.search().hits);
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('y'));
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "霜一\n霜二\nX\n",
        "名單說一處就換一處，別把整份稿子吃掉"
    );

    // ② `^` 没有 `(?m)`，逐行跑就是逐行錨定——名單說三處，就該換三處。
    let mut ed = typed("霜一\n霜二\n霜三\n");
    ed.execute(":replace").unwrap();
    for c in "^霜".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char('X'));
    ed.on_key(Key::Enter);
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('3'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.search().total, 3, "{:?}", ed.search().hits);
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.current_buffer().rope().to_string(), "X一\nX二\nX三\n");

    // ③ 一個換行吃不得：`\s*` 跨行的那一種。
    let mut ed = typed("甲 乙\n甲\n乙\n末\n");
    ed.execute(":replace").unwrap();
    for c in "甲\\s*乙".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char('X'));
    ed.on_key(Key::Enter);
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('3'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.search().total, 1, "{:?}", ed.search().hits);
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.current_buffer().rope().to_string(), "X\n甲\n乙\n末\n");
}

/// **`R` 在第 500 處之後的那幾個檔也動**。
///
/// 名單封頂 [`crate::search_panel::MOST`] 條而 `total` 不封頂，所以 `R` 不許拿名單
/// 推出要動哪幾個檔：否則一本大書裏排在後面的檔整個漏掉，而問句照着 `total` 問
/// 「把這 602 處全部換掉？」、換完說「共替換 600 處」——一聲不吭地換了一半。
#[test]
fn replacing_them_all_reaches_the_files_past_the_end_of_the_list() {
    use crate::search_panel::MOST;
    let dir = tmp().join(format!("yumete-capreplace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".yumete.toml"), "").unwrap();
    let many: String = (0..MOST + 100).map(|i| format!("甲{i}\n")).collect();
    std::fs::write(dir.join("甲.md"), &many).unwrap();
    std::fs::write(dir.join("乙.md"), "甲尾\n甲尾\n").unwrap();
    std::fs::write(dir.join("丙.md"), "没有\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("丙.md")).unwrap();
    ed.execute(":replace-working").unwrap();
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char('X'));
    ed.on_key(Key::Enter);
    ed.settle_search();

    assert_eq!(ed.search().total, MOST + 102, "{:?}", ed.search().total);
    assert_eq!(ed.search().hits.len(), MOST, "名單封頂");
    assert_eq!(
        ed.search().files.len(),
        2,
        "有命中的是兩個檔：{:?}",
        ed.search().files
    );

    ed.search_for_test().field = crate::search_panel::Field::Results;
    ed.on_key(Key::Char('R'));
    // 兩個檔，所以走中央那一扇。數的是**真會動的那幾個檔**，不是名單——名單封頂
    // 500 條，兩個數一分家，問句就在替一件和它說的不一樣的事徵求同意。
    assert_eq!(
        ed.query().expect("兩個檔走中央那一扇").body,
        say!("search.replace-all-what", 2, MOST + 102),
        "問句說的檔數要是真會動的那幾個"
    );
    ed.on_key(Key::Char('y'));

    // 兩個檔都要換乾淨——第二個檔的那兩處排在第 500 處之後。
    for name in ["甲.md", "乙.md"] {
        ed.open_file(dir.join(name)).unwrap();
        let text = ed.current_buffer().rope().to_string();
        assert!(!text.contains('甲'), "{name} 還剩「甲」");
        assert!(text.contains('X'), "{name} 一處都没換");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **拼音配上的那一處，換上去的錢號還是一個**。
///
/// 非正則那一路 `replacement()` 把 `$` 加倍，指望 `caps.expand` 還原成一個。可拼音
/// 那一路的命中不是正則配上的，`expand` 走「原樣用」那一支，加倍的錢號不能就那麼
/// 進了稿子。同一個詞打「書齋」去查是對的——兩條路要一種答案。
#[test]
fn a_dollar_sign_survives_the_pinyin_path_exactly_once() {
    for query in ["shuzhai", "書齋"] {
        let mut ed = typed("書齋裏");
        ed.execute(":replace").unwrap();
        for c in query.chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Tab);
        for c in "US$100".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
        ed.search_for_test().field = crate::search_panel::Field::Results;
        ed.on_key(Key::Char('R'));
        ed.on_key(Key::Char('y'));
        assert_eq!(
            ed.current_buffer().rope().to_string(),
            "US$100裏",
            "查 {query} 的時候錢號多了一個"
        );
    }
}

/// **`R` 換完人還在原來那一份上**，不被丟在它最後碰過的那個檔上。
///
/// `replace_file` 是用 `with_buffer` 借位的，可它底下的 `buffer_for` 為了動一個還
/// 没打開的檔會真的 `open_file`，那一下就把 `current` 挪走了。Warning:
/// `with_buffer` 記的「原來在哪」要是挪之前的——否則在第二十章寫到一半按個 `R`，
/// 人落在書裏最後一個被改到的檔上、光標 1 行 1 列。
#[test]
fn replacing_them_all_leaves_you_where_you_started() {
    let dir = a_little_book("replacehome");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    let home = ed.current_buffer().id();

    ed.execute(":replace-working").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char('Z'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert!(
        ed.search().files.len() > 1,
        "好幾個檔：{:?}",
        ed.search().files
    );

    ed.search_for_test().field = crate::search_panel::Field::Results;
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('y'));

    assert_eq!(ed.current_buffer().id(), home, "回到出發的那一份");
    assert!(
        ed.current_buffer().rope().to_string().contains('Z'),
        "而那一份自己也換了"
    );
    // 別的檔照樣換到了——留在原地不等於没做事。
    ed.open_file(dir.join("卷一/b.md")).unwrap();
    let text = ed.current_buffer().rope().to_string();
    assert!(
        text.contains('Z') && !text.contains('霜'),
        "b.md 没換到：{text}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **一處都没換過，`u` 不說「撤回了剛纔那次替換」**。
///
/// 那一句是有條件的。按 `u` 的人正是慌了神的那一個，屏幕不許告訴他剛纔發生的是另
/// 一件事——撤掉的其實是他自己上一筆改動。
#[test]
fn undo_in_the_panel_only_claims_a_replacement_when_there_was_one() {
    let mut ed = typed("甲一");
    ed.execute(":replace").unwrap();
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char('Z'));
    ed.on_key(Key::Enter);
    ed.search_for_test().field = crate::search_panel::Field::Results;

    // ① 什麼都没換，就按 `u`。
    ed.on_key(Key::Char('u'));
    assert_ne!(ed.status(), say!("search.undone"), "没換過，別說換過");

    // ② 真換一次再按，就該說了。`typed` 是打出來的，所以上面那個 `u` 把字也撤掉
    // 了——換一份乾淨的。
    let mut ed = typed("甲一");
    ed.execute(":replace").unwrap();
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char('Z'));
    ed.on_key(Key::Enter);
    ed.search_for_test().field = crate::search_panel::Field::Results;
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('y'));
    assert!(ed.current_buffer().rope().to_string().contains('Z'));
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.status(), say!("search.undone"));
    assert_eq!(ed.current_buffer().rope().to_string(), "甲一", "字也回來了");
}

/// **兩份没名字的草稿不併成一行，`r` 兩份都換得掉**。
///
/// 緩衝區那一檔裏 `Hit::file` 放的是**給人看的名字**，而没有名字的草稿一律叫
/// `[scratch]`。名單若按名字分組，兩份草稿共用一行檔名，標題寫着「2 處」，而 `r`
/// 按下去回頭拿名字去撈緩衝區號，撈到的永遠是第一份。
#[test]
fn two_drafts_with_the_same_name_get_a_row_each() {
    use crate::search_panel::Row;
    let mut ed = Editor::new();
    // 兩份没有名字的草稿，各有一處。
    ed.execute(":new").unwrap();
    for c in "i草稿甲".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.execute(":new").unwrap();
    for c in "i草稿甲".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);

    ed.execute(":search-buffers").unwrap();
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 2, "{:?}", ed.search().hits);

    let heads: Vec<Row> = ed
        .search()
        .rows()
        .into_iter()
        .filter(|r| matches!(r, Row::File { .. }))
        .collect();
    assert_eq!(heads.len(), 2, "一份草稿一行：{heads:?}");
    for head in &heads {
        let Row::File { hits, buffer, .. } = head else {
            unreachable!()
        };
        assert_eq!(*hits, 1, "每一行底下就一處");
        assert!(buffer.is_some(), "緩衝區那一檔的行要帶號");
    }
}

/// **框裏 `d` 和 `D` 對同一個光標位置給出一種答案**。
///
/// `Enter` 之後光標停在文字後面那一格。`d` 在那裏刪得掉最後一個字（按的人想刪的
/// 是看得見的最後那個字），`D` 也是——屏幕上那一行寫着「dD 刪除」。
#[test]
fn d_and_d_agree_at_the_end_of_a_box() {
    use crate::search_panel::Field;
    for key in ['d', 'D', 'C'] {
        let mut ed = typed("霜");
        ed.open_search();
        for c in "hello".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
        ed.on_key(Key::Esc);
        assert_eq!(ed.search().field, Field::Query);
        ed.on_key(Key::Char(key));
        assert_eq!(ed.search().query, "hell", "{key} 在末尾上什麼都没刪");
    }

    // 退一格再按，刪的就是從那裏到末尾。
    let mut ed = typed("霜");
    ed.open_search();
    for c in "hello".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('D'));
    assert_eq!(ed.search().query, "hel");
}

/// **只重搜這一份的那條快路，要和整趟重搜守同一條規矩**。
///
/// 「不在那個根底下就不搜」兩邊都守：否則 `:search 一個空文件夾` 報「無結果」，回
/// 正文打一個字，快路又報出兩處來。兩處問同一件事而各問各的，改一邊就在另一邊留
/// 一個洞——所以合成了一句 `the_open_one_in_scope`。
#[test]
fn the_fast_rescan_keeps_the_file_out_of_scope_out() {
    let dir = a_little_book("rescanoutside");
    std::fs::create_dir_all(dir.join("空的")).unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute(":search 空的").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 0);

    // 回正文多打一個「霜」，那一份還是不在「空的」裏。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    for c in "i霜".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.refresh_the_edited_file();
    assert_eq!(
        ed.search().total,
        0,
        "打了字也不該冒出來：{:?}",
        ed.search().hits
    );
    assert!(ed.search().files.is_empty(), "{:?}", ed.search().files);
}

/// **快路也要維護那張「有命中的檔」**。
#[test]
fn the_fast_rescan_keeps_the_file_list_honest() {
    let dir = a_little_book("rescanfiles");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    // c.md 裏没有「雪」，先讓它進不了那張表。
    ed.open_file(dir.join("c.md")).unwrap();
    ed.execute(":search-working").unwrap();
    ed.on_key(Key::Char('雪'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert!(ed.search().files.is_empty(), "{:?}", ed.search().files);

    // 在它裏面打一個「雪」出來，它就該進表。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    for c in "i雪".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.refresh_the_edited_file();
    assert_eq!(ed.search().total, 1, "{:?}", ed.search().hits);
    assert_eq!(
        ed.search().files.len(),
        1,
        "進表了：{:?}",
        ed.search().files
    );

    // 再刪掉，它就該出去。鍵還在正文裏（上面走過去就没回來）。
    ed.on_key(Key::Char('u'));
    ed.refresh_the_edited_file();
    assert_eq!(ed.search().total, 0, "{:?}", ed.search().hits);
    assert!(
        ed.search().files.is_empty(),
        "出表了：{:?}",
        ed.search().files
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **淡色標記在「緩衝區」那一檔也在**。
///
/// 緩衝區那一檔没有根（它不走磁碟），命中身上帶的也不是路徑而是緩衝區號。所以
/// `search_marks` 不能拿「命中身上的路徑」比「眼前這一份相對搜索根的路徑」——那
/// 一比永遠是 `None == Some(名字)`，一處都配不上。本文件那一檔有標記、換成緩衝區
/// 就没了，看着像畫面出了毛病，而其實是範圍換了。
#[test]
fn the_dim_marks_follow_the_buffer_when_the_scope_is_buffers() {
    let dir = a_little_book("searchmarks");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/b.md")).unwrap();

    // 本文件那一檔：有幾處就畫幾處，站着的那一處不畫（它另有顏色）。
    ed.open_search();
    for c in "霜".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    let in_file = ed.search_marks();
    assert!(!in_file.is_empty(), "本文件那一檔本來就有");

    // 換成緩衝區，同一份文件、同一個詞——標記不該消失。
    ed.execute(":search-buffers").unwrap();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert!(
        ed.search().hits.iter().all(|h| h.buffer.is_some()),
        "緩衝區那一檔的命中身上記着號"
    );
    let in_buffers = ed.search_marks();
    assert!(!in_buffers.is_empty(), "換個範圍，眼前這一份的標記還在");
    // 多出來的那一處是「站着的那一處」：跨檔的名單從一行檔名開始，所以此刻没有站
    // 在任何一處命中上，一處都不必讓位。
    for span in &in_file {
        assert!(in_buffers.contains(span), "{span:?} 不見了：{in_buffers:?}");
    }

    std::fs::remove_dir_all(&dir).ok();
}

/// **`G` 跳到名單的最後一**行**，不是最後一處命中**。
///
/// `selected` 是 `rows()` 的下標，不是 `hits` 的。兩個數只在本文件那一檔裏相等——
/// 那時候名單是平的，没有檔名行。一跨檔，每個檔頭佔一行，`hits.len() - 1` 就短了
/// 「檔數」那麼多行，而且短得没有聲音：`row()` 自己會夾到範圍裏，所以它不報錯，只
/// 是停在名單中間。
#[test]
fn g_in_the_results_goes_to_the_last_row_not_the_last_hit() {
    use crate::search_panel::{Field, Row};
    let dir = a_little_book("searchlastrow");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();

    ed.execute(":search-working").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.settle_search();

    // 四處命中分在三個檔裏：七行。
    let rows = ed.search().rows();
    assert_eq!(ed.search().hits.len(), 4, "{:?}", ed.search().hits);
    assert_eq!(rows.len(), 7, "{rows:?}");

    ed.search_for_test().field = Field::Results;
    ed.on_key(Key::Char('G'));
    assert_eq!(ed.search().selected, 6, "最後一行");
    assert!(
        matches!(ed.search().row(), Some(Row::Hit(i)) if i == 3),
        "而且那一行上站着最後一處命中：{:?}",
        ed.search().row()
    );

    // 往上一步就該是倒數第二行，再 `G` 回得去。
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.search().selected, 5);
    ed.on_key(Key::End);
    assert_eq!(ed.search().selected, 6, "End 和 G 同一個意思");

    std::fs::remove_dir_all(&dir).ok();
}

/// **`:search 某目錄` 的相對路徑從工作路徑算，絕對路徑就是絕對路徑**。
///
/// 不從項目路徑算，開頭一個 `/` 也不當項目根：在 `crates/` 裏敲
/// `:search yumete-core` 找得到，和同一個位置 `:open yumete-core/…` 一樣；
/// `strip_prefix("/")` 若把**所有**絕對路徑都接到項目根後面，絕對路徑根本打不進
/// 來。
///
/// 別家的做法：收相對路徑的兩家都要先寫一個記號纔按項目根算——VS Code 是 `./`、
/// Sublime 是 `//`，兩家的單槓都留給絕對路徑；Emacs 的項目根**就是** git 根，可它
/// 一讓你打路徑，基準就切回當前緩衝的目錄。**把光禿禿的相對路徑按版本庫根算，没
/// 有一家這麼做。**
#[test]
fn a_named_folder_is_reckoned_from_the_working_directory() {
    use crate::search_panel::Where;
    let dir = a_little_book("searchnamed");
    let deep = dir.join("卷一");
    let mut ed = Editor::new();
    // 項目路徑是書根，工作路徑挪到卷一裏——兩者從此不是同一個地方。
    ed.set_root(&dir);
    assert!(ed.set_working_dir(&deep), "挪得進去");

    // ① 相對路徑從**工作路徑**算。書根底下也有一個 `c.md`，可相對的那一個不是它。
    ed.execute(":search .").unwrap();
    let here = ed.search().scope.clone();
    let Where::Named(named) = here else {
        panic!("{:?}", ed.search().scope)
    };
    assert_eq!(
        named,
        std::path::PathBuf::from("."),
        "屏幕上寫着你打的那個字"
    );
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    let in_volume = ed.search().total;

    // ② 同一個詞，項目路徑那一檔多出書根底下那一處。
    ed.execute(":search-project").unwrap();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert!(
        ed.search().total > in_volume,
        "項目比卷一大：{} vs {in_volume}",
        ed.search().total
    );

    // ③ **絕對路徑就是絕對路徑**，不再被接到項目根後面。
    ed.execute(&format!(":search {}", dir.display())).unwrap();
    assert!(
        matches!(ed.search().scope, Where::Named(_)),
        "{:?}",
        ed.status()
    );

    // ④ 打不存在的還是當場說，不悄悄退回「只搜這個文件」。
    ed.execute(":search 没有這個").unwrap();
    assert_eq!(ed.status(), say!("search.no-such-folder", "没有這個"));
    std::fs::remove_dir_all(&dir).ok();
}

/// **一條寫錯的 glob 之後再改正文，不許 `usize` 下溢**。
///
/// 走到壞 glob 那一支把 `total` 歸零。接着在正文裏打一個字，只重搜一份那一支若算
/// `total - 這一份的處數` ＝ `0 - N`——debug 當場 panic，release 畫出個天文數字。
/// 只重搜一份是按檔名在名單上找那一段，這一支守的是同一條算式。
#[test]
fn a_bad_glob_leaves_the_three_numbers_agreeing() {
    let dir = a_little_book("badglob");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute(":search-project").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert!(ed.search().total > 0, "這一份裏有命中");

    // 包含那一格打一條編譯不過的 glob。
    ed.search_for_test().include = "[".into();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 0);
    assert!(ed.search().hits.is_empty(), "名單空了");

    // 這一行若算 `total - N` 就是 `0 - N`。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    press(&mut ed, "i霜");
    ed.on_key(Key::Esc);
    ed.refresh_the_edited_file();
    std::fs::remove_dir_all(&dir).ok();
}

/// **緩衝區那一檔的「檔名」是標籤，不是路徑**。
///
/// `show_hit` 和 `replace_file` 不許只認路徑：拿 `[scratch]` 去 `open_file`，而
/// `Buffer::open` 對不存在的路徑回的是 `Ok` 加一條空繩——走過去看見一張白紙、`R`
/// 換了 0 處一聲不吭，還多出一個叫 `[scratch]` 的空檔。
#[test]
fn a_hit_in_an_unnamed_draft_is_reached_by_its_buffer_not_its_name() {
    let mut ed = typed("甲甲\n");
    let was = ed.buffer_count();
    ed.execute(":replace-buffers").unwrap();
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.search().total, 2, "没有名字的草稿也在裏面");
    assert!(
        ed.search().hits.iter().all(|h| h.buffer.is_some()),
        "每一處都記着號"
    );

    // ① 走過去不許開出一份空的新緩衝。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.buffer_count(), was, "没有多出一個 [scratch]");
    assert_eq!(ed.current_buffer().text(), "甲甲\n", "還在那一份草稿上");

    // ② 全部換掉要真的換到。
    ed.search_for_test().replace = "乙".into();
    ed.search_for_test().field = crate::search_panel::Field::Results;
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.buffer_count(), was, "還是没有多出來的空檔");
    assert_eq!(ed.current_buffer().text(), "乙乙\n", "草稿裏那兩處換掉了");
}

/// **包含/排除那兩格真的管用**。
///
/// 寫法照 `.gitignore`：不帶斜杠的只看檔名，帶斜杠的釘在範圍的根上，多條用逗號隔
/// 開。
#[test]
fn the_include_and_exclude_boxes_narrow_the_walk() {
    let dir = a_little_book("sieveboxes");
    std::fs::write(dir.join("c.txt"), "霜在這裏\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute(":search-project").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    let all = ed.search().total;
    assert!(all >= 4, "不篩的時候 md 和 txt 都在：{all}");

    // 只搜 .txt。
    ed.search_for_test().include = "*.txt".into();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 1, "只剩那一個 txt");

    // 只搜 .md。
    ed.search_for_test().include = "*.md".into();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, all - 1, "txt 那一處没了");

    // 排除 .md，等於只剩 txt。
    ed.search_for_test().include = String::new();
    ed.search_for_test().exclude = "*.md".into();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 1, "排除掉 md");

    // Warning: **帶斜杠的釘在根上**，不帶的看任何一層——同 `.gitignore`。
    ed.search_for_test().exclude = String::new();
    ed.search_for_test().include = "卷一/*.md".into();
    ed.on_key(Key::Enter);
    ed.settle_search();
    let under = ed.search().total;
    ed.search_for_test().include = "*.md".into();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert!(
        ed.search().total >= under,
        "釘在根上的那一條蓋得更窄：{under}"
    );

    // 多條用逗號。
    ed.search_for_test().include = "*.txt, 卷一/*.md".into();
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, under + 1, "兩條加起來");
    std::fs::remove_dir_all(&dir).ok();
}

/// **走查什麼時候停**。
///
/// 三個常量是真實世界的數，測試裏造不出那麼大的樹；判斷那一半是純函數，餵什麼數
/// 都行。要守的是：寬限只歸搜索那一趟，挑選器和 `[[` 補全到地板就停——它們在按鍵
/// 上同步跑，中間没有「正在找…」那一幀。
#[test]
fn only_the_search_walk_waits_out_the_grace() {
    use crate::editor::walk_is_done;
    use std::time::Duration;
    let instant = Duration::from_millis(1);

    // 没到地板，誰都不停。
    assert!(!walk_is_done(0, 0, instant, true, false));
    assert!(!walk_is_done(0, 0, instant, false, false));

    // 到了地板：挑選器當場停，搜索還肯等。
    assert!(
        walk_is_done(crate::editor::WALK_CEILING, 0, instant, false, false),
        "挑選器到地板就停"
    );
    assert!(
        !walk_is_done(crate::editor::WALK_CEILING, 0, instant, true, false),
        "搜索還肯等"
    );
    assert!(
        walk_is_done(
            crate::editor::WALK_CEILING,
            0,
            crate::editor::WALK_GRACE,
            true,
            false
        ),
        "等滿寬限纔停"
    );

    // 條目那個地板和文本那個地板是「或」。
    assert!(walk_is_done(
        0,
        crate::editor::VISIT_CEILING,
        instant,
        false,
        false
    ));

    // 硬停不管有没有到地板，也不管是誰。
    assert!(walk_is_done(
        0,
        0,
        crate::editor::WALK_DEADLINE,
        true,
        false
    ));
    assert!(walk_is_done(
        0,
        0,
        crate::editor::WALK_DEADLINE,
        false,
        false
    ));

    // **管道那一邊一條都不認**：地板、寬限、硬停，全不停。
    assert!(!walk_is_done(
        crate::editor::WALK_CEILING,
        0,
        crate::editor::WALK_GRACE,
        true,
        true
    ));
    assert!(!walk_is_done(
        0,
        crate::editor::VISIT_CEILING,
        instant,
        false,
        true
    ));
    assert!(
        !walk_is_done(0, 0, crate::editor::WALK_DEADLINE, true, true),
        "連那五秒硬停也不認"
    );
}

/// **二進制檔不搜，也不算進走查的地板**。
///
/// 開着「搜索隱藏和忽略」搜 yumete 自己的倉，`target/` 會把兩萬個檔的地板吃光，
/// 走到頂就停，處數反而變少。量過：`-uu` 走這個倉是 51,673 個檔，**其中 44,503
/// 個是二進制**（86%），文本只有 7,170；那些二進制檔不許**整個讀進內存（共
/// 5.26 GB）再因為不是 UTF-8 丟掉**。
///
/// 判準照抄 helix：`BinaryDetection::quit(b'\x00')`（`global_search`）。
#[test]
fn a_file_with_a_nul_in_it_is_not_prose() {
    let dir = tmp().join(format!("yumete-binwalk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("稿.md"), "霜降於石階。\n").unwrap();
    // 一個 `.o` 的樣子：頭上就有 NUL。
    std::fs::write(dir.join("a.o"), b"\x7fELF\x00\x00\x00\xE9\x9C\x9C").unwrap();
    // Warning: **NUL 在一千零二十四個字節之後的不算**，同 helix：探頭只探那麼深。
    let mut late = vec![b'x'; 2048];
    late.push(0);
    std::fs::write(dir.join("遲.txt"), &late).unwrap();

    let mut seen: Vec<String> = Vec::new();
    let walked = crate::editor::walk_prose(&dir, &crate::editor::Sieve::default(), &mut |path| {
        seen.push(path.file_name().unwrap().to_string_lossy().into_owned());
    });
    seen.sort();
    assert_eq!(
        seen,
        vec!["稿.md".to_string(), "遲.txt".to_string()],
        "`.o` 不交出去"
    );
    assert!(!walked.cut, "三個檔走得完");

    // 挑選器那一支照舊看得見它——開一個 `.png` 是正常的事，搜它不是。
    let mut all: Vec<String> = Vec::new();
    crate::editor::walk(&dir, &mut |path| {
        all.push(path.file_name().unwrap().to_string_lossy().into_owned());
    });
    assert_eq!(all.len(), 3, "{all:?}");
    std::fs::remove_dir_all(&dir).ok();
}

/// **管道那一邊没有上限，而且邊搜邊交**。
///
/// rg 打印全部；這一頭跳過大文件、提早停止，都只在畫面那條線程上。
/// [`crate::editor::WALK_CEILING`] 那幾道闸護的是畫面那條線程；管道没有畫面，少
/// 看了一半卻說找完了纔是錯的答案。異步地邊搜邊打印。
///
/// 這裏驗三件：① 很大的檔在管道裏搜得到，行號還是對的；② **編輯器裏也搜得到**
/// （不設闸，搜全部）；③ 出口回 `false` 就當場收攝。
#[test]
fn the_pipe_has_no_ceiling_and_hands_hits_over_as_it_finds_them() {
    let dir = tmp().join(format!("yumete-nocap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 剛好越過那道閘，命中擺在最後一行——整個檔讀不下來就找不着它。
    let filler = "這是一行無關的字。\n";
    let rows = (4 * 1024 * 1024 / filler.len()) + 100;
    let mut text = filler.repeat(rows);
    text.push_str("霜降於石階。\n");
    std::fs::write(dir.join("大稿.md"), &text).unwrap();
    assert!(text.len() > 4 * 1024 * 1024, "靶子要比從前那道闸大");

    let ask = |uncapped: bool| -> Editor {
        let mut ed = Editor::new();
        ed.set_root(&dir);
        let s = ed.search_mut();
        s.query = "shuangjiang".to_string();
        s.scope = crate::search_panel::Where::Working;
        s.uncapped = uncapped;
        ed
    };

    // ① 管道：搜得到，而且行號是最後一行。
    let mut ed = ask(true);
    let mut got: Vec<(usize, usize)> = Vec::new();
    ed.run_the_search_into(&mut |hit| {
        got.push((hit.line, hit.column));
        true
    });
    assert_eq!(got, vec![(rows, 0)], "最後一行，第一欄");
    assert!(!ed.search().cut, "管道裏走查不封頂");
    // 交出去的不留在名單裏——不封頂的時候名單是會漲到没邊的。
    assert!(ed.search().hits.is_empty(), "印完就不要了");
    assert_eq!(ed.search().total, 1);

    // ② 編輯器：**也搜得到**——不設闸，搜全部。一次搜索漏掉一個檔而不說，比多讀
    // 幾秒更貴。安全網是：搜索默認是本文件，切換到搜索路徑也必須 `Enter` 觸發。
    let mut ed = ask(false);
    ed.run_the_search();
    assert_eq!(ed.search().total, 1, "大檔也要搜：{}", ed.status());

    // ③ 出口回 `false` 就收攤。再寫兩個小檔，只收第一處。
    std::fs::write(dir.join("甲.md"), "霜一\n霜二\n").unwrap();
    std::fs::write(dir.join("乙.md"), "霜三\n").unwrap();
    let mut ed = ask(true);
    let mut seen = 0usize;
    ed.run_the_search_into(&mut |_| {
        seen += 1;
        false
    });
    assert_eq!(seen, 1, "說了收攤就不該再來第二處");

    std::fs::remove_dir_all(&dir).ok();
}

/// **隱藏與忽略是兩件事，各撥各的**。
///
/// 在一個工作區的根上搜，那裏的 `.gitignore` 寫着 `/yu/`（幾個兄弟倉各是各的倉，
/// 父倉有意不跟蹤）——整個子倉一處都搜不到，而要撥的開關若只叫「隱藏」，就找不到
/// 它。所以 hidden 和 ignore 分開。
///
/// 按 `7` 轉一格，四態，方框裏列的是**不搜哪些**：
/// `[隱藏+忽略]`（出廠）→`[隱藏]`→`[忽略]`→`[無]`。
#[test]
fn hidden_and_ignored_are_two_switches_not_one() {
    let dir = tmp().join(format!("yumete-twoswitch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("子倉")).unwrap();
    std::fs::write(dir.join(".gitignore"), "/子倉/\n").unwrap();
    std::fs::write(dir.join("正文.md"), "霜降於石階。\n").unwrap();
    std::fs::write(dir.join(".點.md"), "霜在點文件裏。\n").unwrap();
    std::fs::write(dir.join("子倉").join("章.md"), "霜在被忽略的倉裏。\n").unwrap();

    // 走查認的是 `.gitignore` 這個名字，不要求真有一個 `.git`——`require_git(false)`。
    let found = |hidden: bool, ignored: bool| -> Vec<String> {
        let sieve = crate::editor::Sieve {
            hidden,
            ignored,
            include: String::new(),
            exclude: String::new(),
            uncapped: false,
        };
        let mut seen: Vec<String> = Vec::new();
        crate::editor::walk_prose(&dir, &sieve, &mut |path| {
            seen.push(path.file_name().unwrap().to_string_lossy().into_owned());
        });
        seen.sort();
        seen
    };

    assert_eq!(
        found(false, false),
        vec!["正文.md".to_string()],
        "出廠：兩樣都不搜"
    );
    assert_eq!(
        found(false, true),
        vec!["正文.md".to_string(), "章.md".to_string()],
        "只放開忽略：被忽略的倉進得去，點文件仍然跳過"
    );
    assert_eq!(
        found(true, false),
        vec![
            ".gitignore".to_string(),
            ".點.md".to_string(),
            "正文.md".to_string()
        ],
        "只放開隱藏：點文件搜得到（`.gitignore` 自己也是一個點文件），而它說的話仍然算數"
    );
    assert_eq!(
        found(true, true),
        vec![
            ".gitignore".to_string(),
            ".點.md".to_string(),
            "正文.md".to_string(),
            "章.md".to_string(),
        ],
        "兩樣都放開"
    );

    // `7` 轉一格，順序是「先放開忽略」——想找回來的多半是被忽略的目錄。
    let mut ed = Editor::new();
    ed.set_root(&dir);
    // 窄到擺不下就不進面板模式，而測試裏窗口是 0×0——先說一個擺得下的大小。
    ed.note_window(100, 30);
    ed.open_search();
    // 這一格只在走磁碟的範圍下按得動——本文件與緩衝區是一張現成的表，按路徑篩它
    // 没有意思，那時它畫灰（見 `Field::Hidden`）。
    ed.search_mut().scope = crate::search_panel::Where::Working;
    let state = |ed: &Editor| (ed.search().hidden, ed.search().ignored);
    assert_eq!(state(&ed), (false, false), "出廠");
    assert!(ed.search().on_disk(), "範圍要走磁碟，這一格纔按得動");
    // 開起來光標在查詢框裏（`Mode::Field`），那時數字是要打進去的字。`Esc` 退到
    // 面板的 Normal，號碼纔是號碼。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('7'));
    assert_eq!(state(&ed), (false, true), "第一步放開的是忽略");
    ed.on_key(Key::Char('7'));
    assert_eq!(state(&ed), (true, false));
    ed.on_key(Key::Char('7'));
    assert_eq!(state(&ed), (true, true));
    ed.on_key(Key::Char('7'));
    assert_eq!(state(&ed), (false, false), "轉回出廠");

    std::fs::remove_dir_all(&dir).ok();
}

/// **A lone `\r` is a character, not a line break** — Feature #395.
///
/// A paragraph pasted out of an old Mac text file carries one, and every tool
/// a writer might check the count against — `wc -l`, git, vim, VS Code —
/// counts only `\n`. ropey counts `\r`, `\v`, `\f`, NEL, LS and PS as well,
/// **unless its `unicode_lines` feature is off**, which is what this crate now
/// says in its `Cargo.toml` (the same line helix has).
///
/// Warning: CRLF is untouched: `\r\n` is one break either way — that is ropey's
/// core, not the feature.
#[test]
fn a_lone_carriage_return_does_not_start_a_line() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .replace(0..0, "CR\rhere\nsecond\n")
        .unwrap();
    assert_eq!(
        ed.current_buffer().line_count(),
        3,
        "two lines and the empty one after the last break, as `wc -l` counts"
    );
    // …and the `\r` is *in* the first line, where a reader can see it (#398
    // draws it as ␍).
    let first: String = ed.current_buffer().rope().line(0).chars().collect();
    assert!(first.starts_with("CR\rhere"), "{first:?}");

    // The other five that came with the feature are characters too.
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .replace(0..0, "a\u{b}b\u{c}c\u{85}d\u{2028}e\u{2029}f\n")
        .unwrap();
    assert_eq!(ed.current_buffer().line_count(), 2, "one line, and the end");

    // Warning: CRLF still ends a line — that is ropey's core, not the feature.
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .replace(0..0, "one\r\ntwo\r\n")
        .unwrap();
    assert_eq!(ed.current_buffer().line_count(), 3);
    let first: String = ed.current_buffer().rope().line(0).chars().collect();
    assert_eq!(first, "one\r\n", "and the pair is the break, not two");
}

/// **A comma inside `{…}` belongs to the glob** (VS Code's rule).
#[test]
fn a_brace_list_in_the_include_field_is_one_glob() {
    let got: Vec<&str> = crate::editor::globs("*.{md,txt}, notes/**,,").collect();
    assert_eq!(got, ["*.{md,txt}", "notes/**"]);
}

/// The walk is the book's, and it reads `.gitignore` — #308, #362, #419 二.
///
/// Warning: This is the coverage for `:grep` as well, because the walk is the
/// same walk.
#[test]
fn the_search_reads_the_ignore_file_and_roots_itself_in_the_book() {
    let dir = a_little_book("searchwalk");
    std::fs::create_dir_all(dir.join("target")).unwrap();
    std::fs::write(dir.join("target/built.md"), "霜霜霜\n").unwrap();
    std::fs::create_dir_all(dir.join("舊稿")).unwrap();
    std::fs::write(dir.join("舊稿/old.md"), "霜霜\n").unwrap();
    std::fs::write(dir.join(".gitignore"), "舊稿/\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute(":search-project").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.settle_search();

    let files: Vec<String> = ed
        .search()
        .hits
        .iter()
        .filter_map(|h| h.file.as_ref().map(|p| p.display().to_string()))
        .collect();
    assert!(
        files.iter().any(|f| f.contains("c.md")),
        "the book's own: {files:?}"
    );
    assert!(
        !files.iter().any(|f| f.contains("built.md")),
        "build output is not prose: {files:?}"
    );
    assert!(
        !files.iter().any(|f| f.contains("old.md")),
        "`.gitignore` said to skip it: {files:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

impl Editor {
    /// Walk the results to the header of a file holding `hits` of them.
    #[cfg(test)]
    fn search_go_to_file_with(&mut self, hits: usize) {
        for _ in 0..self.search().rows().len() {
            if matches!(self.search().row(), Some(crate::search_panel::Row::File { hits: n, .. }) if n == hits)
            {
                return;
            }
            self.on_key(Key::Char('j'));
        }
        panic!("no file with {hits} hits: {:?}", self.search().rows());
    }
}

/// **換掉整個檔之後，高亮落在下一個檔的頭一處**。
///
/// `r` 站在檔名那一行上換的是整個檔，而那一行**不是一處命中**——
/// `the_hit_under_the_highlight` 於是答 `None`。這時高亮不許回到名單最頂上，否則
/// 要回到剛剛的地方還得自己用 `j` 移動。
#[test]
fn replacing_a_whole_file_leaves_the_highlight_on_the_next_one() {
    use crate::search_panel::{Field, Row};
    let dir = a_little_book("replacewholefile");
    std::fs::write(dir.join("卷一/a.md"), "阿甯站在門口。\n").unwrap();
    std::fs::write(dir.join("卷一/b.md"), "阿甯回頭。\n阿甯没有說話。\n").unwrap();
    std::fs::write(dir.join("c.md"), "第二天，阿甯走了。\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute(":replace-project").unwrap();
    for c in "阿甯".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Down);
    for c in "阿寧".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 4);
    for _ in 0..3 {
        ed.on_key(Key::Char('j'));
    }
    assert_eq!(ed.search().field, Field::Results);

    // 站到有兩處命中的那個檔的檔名那一行上，換掉整個檔。
    ed.search_go_to_file_with(2);
    let two = match ed.search().row() {
        Some(Row::File { path, .. }) => path,
        other => panic!("要站在檔名那一行上：{other:?}"),
    };
    ed.on_key(Key::Char('r'));
    assert!(ed.query().is_some(), "整個檔全換要先問一句");
    ed.on_key(Key::Char('y'));
    ed.settle_search();

    // 那個檔沒了，而高亮**不在名單頂上**：它站在接下來那一處命中上。
    assert_eq!(ed.search().total, 2, "那個檔的兩處換掉了");
    let Some(Row::Hit(at)) = ed.search().row() else {
        panic!("高亮該落在一處命中上：{:?}", ed.search().row())
    };
    let now = ed.search().hits[at].file.clone();
    assert_ne!(now, Some(two), "換掉的那個檔不該還在高亮底下");
    assert_ne!(ed.search().selected, 0, "也不該回到名單最頂上");
    std::fs::remove_dir_all(&dir).ok();
}

/// **Changing what was found** — #419 三.
#[test]
fn the_panel_changes_one_hit_one_file_or_all_of_them() {
    use crate::search_panel::Field;
    let dir = a_little_book("searchreplace");
    std::fs::write(dir.join("卷一/a.md"), "阿甯站在門口。\n").unwrap();
    std::fs::write(dir.join("卷一/b.md"), "阿甯回頭。\n阿甯没有說話。\n").unwrap();
    std::fs::write(dir.join("c.md"), "第二天，阿甯走了。\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute(":replace-project").unwrap();
    assert!(
        ed.search().replacing,
        "`:replace` opens with the row showing"
    );
    for c in "阿甯".chars() {
        ed.on_key(Key::Char(c));
    }
    // **`↓` between the boxes keeps you typing** — they are filled in one
    // after the other. (`Tab` belongs to the slot: it walks its views.)
    ed.on_key(Key::Down);
    assert_eq!(ed.search().field, Field::Replace);
    assert_eq!(ed.mode(), Mode::Field);
    for c in "阿寧".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 4);

    // **`Enter` 跑一遍搜索並把鍵交回面板**，去結果接着按 `j`。
    // Warning: **走磁碟的範圍底下多兩格**：查詢 → 包含 → 排除 → 結果。
    assert_eq!(ed.mode(), Mode::Normal);
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Include);
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Exclude);
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Results);

    // **One hit** — 站到**只有一處命中**的那個檔底下那一行。
    //
    // Warning: **不許靠「名單頭一行是誰」**。檔與檔之間的先後是「誰先跑完誰先
    // 到」，頭一行可能正是有兩處命中的那個檔——在它身上換掉一處，下面那一句「找有
    // 兩處命中的那個檔」就撲空了，而且是三趟裏壞一趟的那種壞法。這一條問的是「一
    // 處、一檔、全部」三種換法，不是名單的次序。
    ed.search_go_to_file_with(1);
    ed.on_key(Key::Char('j'));
    assert!(matches!(
        ed.search().row(),
        Some(crate::search_panel::Row::Hit(_))
    ));
    // Warning: **換完之後眼前這一份未必還是剛改的那一份**（換完跟着高亮走，而下一
    // 處多半在別的檔裏）。所以按下去之前先記住改的是誰——這一條問的是「改在緩衝區
    // 裏、没落到盤上」，不是「光標停在哪」。
    let changed = match ed.search().row() {
        Some(crate::search_panel::Row::Hit(at)) => ed.search().hits[at].file.clone(),
        _ => None,
    }
    .expect("一處命中帶着它的檔名");
    ed.on_key(Key::Char('r'));
    assert_eq!(ed.search().total, 3, "{}", ed.status());
    // Warning: **Nothing reached the disk.**
    assert_eq!(
        std::fs::read_to_string(dir.join("卷一/a.md")).unwrap(),
        "阿甯站在門口。\n"
    );
    ed.open_file(dir.join(&changed)).unwrap();
    assert!(ed.current_buffer().is_modified(), "{}", changed.display());

    // **One file**, from its header row — the one with two hits under it, so
    // that 「a file」 and 「a hit」 cannot be mistaken for each other.
    //
    // Warning: **這一個也先問一句**，和 `R` 一樣：`r` 站在檔名那一行上不許一聲不
    // 吭就換掉整個檔——兩個鍵差一個 Shift，兩行差一個 `j`。
    ed.search_go_to_file_with(2);
    ed.on_key(Key::Char('r'));
    assert_eq!(
        ed.search().total,
        3,
        "還没答應，一處都没換：{}",
        ed.status()
    );
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.search().total, 3, "答了不換，就真的没換");
    ed.search_go_to_file_with(2);
    ed.on_key(Key::Char('r'));
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.search().total, 1, "{}", ed.status());

    // **All of them — and this one asks in the window in the middle.**
    ed.on_key(Key::Char('R'));
    assert!(ed.query().is_some(), "全換要先問一句：{}", ed.status());
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.search().total, 1, "answered no, nothing changed");
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.search().total, 0, "{}", ed.status());

    // Warning: **Still nothing on the disk**; `:write-all` is the moment of yes.
    assert!(std::fs::read_to_string(dir.join("c.md"))
        .unwrap()
        .contains('甯'));
    ed.execute(":write-all").unwrap();
    for name in ["卷一/a.md", "卷一/b.md", "c.md"] {
        let after = std::fs::read_to_string(dir.join(name)).unwrap();
        assert!(
            !after.contains('甯') && after.contains('寧'),
            "{name}: {after:?}"
        );
    }

    // `:search` after a `:replace` is 「just looking」: the row goes away and
    // `r`/`R` with it.
    ed.execute(":search").unwrap();
    assert!(!ed.search().replacing);
    std::fs::remove_dir_all(&dir).ok();
}

/// **拼音找到的那一處，也得換得掉**。
///
/// 找是一回事，換是另一回事，而這兩邊要問同一個問題：找走 `Look`（字面 ＋ 拼音兩
/// 路合並），換也走它，不自己編一個正則。否則 `sifuqi` 在「伺服器」那一行一個字都
/// 配不上，`r` 按下去只報一句「那一處已經不在那裏了」——看着像文稿被人改過。
#[test]
fn a_hit_found_by_its_sound_can_be_replaced() {
    use crate::search_panel::Field;
    let mut ed = typed("這是伺服器。\n再說一遍：伺服器。\n");
    ed.execute(":replace").unwrap();
    assert!(ed.search().replacing);
    assert!(ed.search().pinyin, "拼音那一格出廠就開着");
    for c in "sifuqi".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Down);
    assert_eq!(ed.search().field, Field::Replace);
    for c in "服務器".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    assert_eq!(ed.search().total, 2, "唸出來就找得到");

    ed.on_key(Key::Char('j'));
    assert_eq!(ed.search().field, Field::Results);
    while !matches!(ed.search().row(), Some(crate::search_panel::Row::Hit(_))) {
        ed.on_key(Key::Char('j'));
    }
    ed.on_key(Key::Char('r'));
    assert_eq!(
        ed.current_buffer().text(),
        "這是服務器。\n再說一遍：伺服器。\n",
        "{}",
        ed.status()
    );

    // `R` 是全部，先問一句。
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('y'));
    assert_eq!(
        ed.current_buffer().text(),
        "這是服務器。\n再說一遍：服務器。\n"
    );
}

/// `空格 /` opens the panel, not a prompt — Feature #419.
#[test]
fn space_slash_opens_the_search_panel_with_the_keys_in_the_box() {
    let mut ed = Editor::new();
    type_keys(&mut ed, " /");
    assert_eq!(
        ed.prompt(),
        None,
        "no `:` line: what to look for goes in the box"
    );
    assert_eq!(
        ed.panel(crate::sidebar::Side::Left).map(|p| p.view()),
        Some(crate::sidebar::View::Search)
    );
    assert_eq!(ed.mode(), Mode::Field);
}

/// `n` with nothing to repeat says so.
#[test]
fn n_with_no_search_behind_it_says_so() {
    let mut ed = typed("那年冬天。\n");
    ed.on_key(Key::Char('n'));
    assert!(
        ed.status().contains("還没有搜索過") || ed.status().contains("searched"),
        "{}",
        ed.status()
    );
}

#[test]
fn search_moves_the_cursor_to_the_match_and_wraps() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "one two one");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g')); // cursor at 0

    // /two → the match becomes the selection, "two" at 4..7.
    ed.on_key(Key::Char('/'));
    type_keys(&mut ed, "two");
    ed.on_key(Key::Enter);
    assert_eq!(ed.selection(), (4, 7));

    // /one from here finds the second "one" (index 8).
    ed.on_key(Key::Char('/'));
    type_keys(&mut ed, "one");
    ed.on_key(Key::Enter);
    assert_eq!(ed.selection(), (8, 11));

    // n wraps around to the first "one" (index 0).
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.selection(), (0, 3));

    // And what is selected is what an edit takes.
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), " two one");
}

/// **`N` 往回走，而不是把自己又找一遍**。
///
/// Warning: **匹配只有一個字的時候看不出來。** 一次搜索落地之後光標停在匹配的**最
/// 後一個字**上（開頭在 `anchor`），所以 `search_backward` 不能找「開頭在光標之前
/// 的最後一處」——匹配兩個字以上，當前這一處的開頭就在光標之前，它會找回自己，光
/// 標紋絲不動。中文搜的多半是兩個字以上。
///
/// Warning: **`n_and_shift_n_cost_the_same` 看不見它**：原地不動也是一樣快。
#[test]
fn shift_n_walks_back_even_when_the_match_is_more_than_one_character() {
    let mut ed = typed("朱宇浩。甲乙丙。朱宇浩。丁戊己。朱宇浩。");
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('/'));
    for c in "朱宇浩".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    assert_eq!(ed.selection(), (8, 11), "往下找到第二處");
    ed.on_key(Key::Char('N'));
    assert_eq!(ed.selection(), (0, 3), "N 回到第一處");
    ed.on_key(Key::Char('N'));
    assert_eq!(ed.selection(), (16, 19), "再一下繞到最後一處");

    // 單個字那一種也要對——別為了上面那條把它改壞。
    let mut ed = typed("甲。乙。甲。丙。甲。");
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.selection(), (4, 5));
    ed.on_key(Key::Char('N'));
    assert_eq!(ed.selection(), (0, 1));
}

/// `N` walks backwards, and lands where a full sweep would (#319).
///
/// The full sweep is the oracle: it is correct, and only correct — one
/// forward pass over the whole range keeping the best match so far. The
/// tested one stops at the first line above the cursor that has a match,
/// which is a different shape of the same question, so the two are asked it
/// side by side on everything that makes a search subtle: nothing to find, a
/// match on the cursor's own line before and after the caret, a wrap, a
/// pattern that matches the empty string, 全角 text, and a range that is not
/// the whole file (the pane a table holds, #354).
#[test]
fn a_backward_search_lands_where_the_full_sweep_did() {
    use regex::Regex;
    // The pass this replaced, kept here and nowhere else.
    fn sweep(
        rope: &ropey::Rope,
        pattern: &Regex,
        from: usize,
        within: std::ops::Range<usize>,
    ) -> Option<(usize, usize)> {
        let (mut before, mut last) = (None, None);
        let mut at = rope.line_to_char(within.start.min(rope.len_lines()));
        for slice in rope
            .lines_at(within.start.min(rope.len_lines()))
            .take(within.end.saturating_sub(within.start))
        {
            let whole = slice.to_string();
            // **換行符不進正則**，同被測的那一支。神諭若把整行連換行符一起餵進去，
            // 就和被測的那一支**同病**：`甲$` 兩邊都答「没有」，而對的答案是末行那
            // 個甲。見 `crate::editor::line_body`。
            let text = crate::editor::line_body(&whole).0.to_string();
            // Warning: **照正則引擎自己的枚舉走**（`find_iter`，同被測的那一支）。
            // 神諭不該自己實現一遍切分：自己按位元組往前挪
            // （`byte += m.end().max(m.start() + 1)`）的話，空匹配之後挪的那一格
            // **落在漢字中間**——`text.get(byte..)` 回 `None`，迴圈就停了，`x*` 在
            // 「一行而已」上只數得出開頭那一處，而引擎數得出五處。
            for m in pattern.find_iter(&text) {
                let start = at + text[..m.start()].chars().count();
                let range = (start, start + m.as_str().chars().count());
                if start < from {
                    before = Some(range);
                }
                last = Some(range);
            }
            at += slice.len_chars();
        }
        before.or(last)
    }

    let texts = [
        "",
        "一行而已",
        "one two one",
        "甲\n乙\n甲\n丙\n甲\n",
        "甲甲甲\n乙乙乙\n甲乙甲\n",
        "no matches at all\nnone here either\n",
        "甲\n\n\n甲\n\n",
        "tail without a newline\n甲",
    ];
    let patterns = ["甲", "one", "[甲乙]", "x*", "^", "甲$", "(?i)ONE"];
    for text in texts {
        let rope = ropey::Rope::from_str(text);
        let lines = rope.len_lines();
        for pattern in patterns {
            let re = Regex::new(pattern).unwrap();
            // 掃描器收 ：通配關着就是一條光禿禿的式子，而這條對照測試驗的正是
            // 那一路與老實掃一遍的結果逐個相同。
            let look = crate::editor::find::Look::plain(re.clone());
            for from in 0..=rope.len_chars() {
                for within in [
                    0..lines,
                    0..lines.min(2),
                    lines.saturating_sub(2)..lines,
                    1..lines,
                ] {
                    if within.start > within.end {
                        continue;
                    }
                    assert_eq!(
                        search_backward(&rope, &look, from, within.clone()),
                        sweep(&rope, &re, from, within.clone()),
                        "/{pattern}/ from {from} within {within:?} of {text:?}"
                    );
                }
            }
        }
    }
}

/// **A ratio, on purpose** — see the note on
/// [`a_step_down_a_table_costs_the_same_however_long_it_is`]. Both keys travel
/// the same distance to the same kind of match, so on a file of any size they
/// should cost about the same; the forward pass made `N` sixty times dearer on
/// a 1.8 MB manuscript, because it read the whole of it every time.
#[test]
fn n_and_shift_n_cost_the_same() {
    use std::time::{Duration, Instant};
    let mut text = String::new();
    for i in 0..20_000 {
        match i % 10 {
            0 => text.push_str("阿寧走到窗前。\n"),
            _ => text.push_str("這一行没有要找的東西，只是把檔案撐開。\n"),
        }
    }
    // Warning: **不要拿 `typed` 搭這個台。** 它一個字一個字按進去，而這裏是兩萬行、
    // 近四十萬字——搭台的時間會淹掉被測的那幾十次 `n`。
    let built = || -> Editor {
        let mut ed = Editor::new();
        ed.current_buffer_mut()
            .insert(0, &text)
            .expect("新緩衝寫得進去");
        ed.on_key(Key::Char('/'));
        for c in "阿寧".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
        ed
    };
    // 每個鍵各搭一個台、只搭一次，每一趟從同一行出發：`n` 的台上沒有 `N` 留下的
    // 東西，反之亦然；計時只包着那四十下鍵，所以每一趟重搭只是白花時間。
    let press = |ed: &mut Editor, key: char| -> Duration {
        ed.execute(":10000").unwrap();
        let n = 40;
        // The first press pays for compiling the pattern and for whatever the
        // rope has not touched yet.
        ed.on_key(Key::Char(key));
        let began = Instant::now();
        for _ in 0..n {
            ed.on_key(Key::Char(key));
        }
        began.elapsed() / n
    };
    let (mut ahead, mut behind) = (built(), built());
    // Warning: **best of three, not one each.** Measured once each, this goes
    // red under a loaded `cargo test --workspace` and green on its own — see
    // [`best_of`].
    let forward = best_of(3, || press(&mut ahead, 'n'));
    let backward = best_of(3, || press(&mut behind, 'N'));
    // Measured unloaded: the ratio is 0.99–1.15, so six is five times the headroom.
    // The threshold was never the trouble here — one unlucky sample was, and [`best_of`]
    // is the answer to that.
    assert!(
        backward <= forward * 6,
        "`N` cost {backward:?} against `n`'s {forward:?} — it is reading the whole file"
    );
}

#[test]
fn patterns_are_regular_expressions() {
    // Half of revising a manuscript is a pattern, not a string.
    let mut ed = typed("他說。她說。他問。");
    ed.execute(":%s/[他她]說/X/g").unwrap();
    assert_eq!(ed.current_buffer().text(), "X。X。他問。");

    // 「每個。後面斷行」 — the batch edit a Chinese draft needs most. The
    // last 。 ends the file, so its break starts a last line, as in vim.
    let mut ed = typed("甲。乙。丙。");
    ed.execute(r":%s/。/。\r/g").unwrap();
    assert_eq!(ed.current_buffer().text(), "甲。\n乙。\n丙。\n\n");

    // Capture groups.
    let mut ed = typed("阿寧說道：好。");
    ed.execute(r":%s/(.+)說道/$1說/").unwrap();
    assert_eq!(ed.current_buffer().text(), "阿寧說：好。");

    // A pattern that does not compile says which part is wrong.
    let mut ed = typed("甲乙丙");
    ed.execute(":%s/[未閉合/X/").unwrap();
    assert!(ed.status().starts_with("bad pattern"), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "甲乙丙");
}

#[test]
fn search_takes_a_pattern_and_star_takes_text() {
    let mut ed = typed("第一章\n第十二章\n尾聲");
    press(&mut ed, "gg");
    ed.on_key(Key::Char('/'));
    type_keys(&mut ed, "第.+章");
    ed.on_key(Key::Enter);
    // The whole match is the selection, however long it turned out to be.
    // `/` looks *past* the cursor, as it does in vi, so the second heading
    // is found first and `n` wraps around to the first.
    assert_eq!(ed.selection(), (4, 8));
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.selection(), (0, 3));

    // `g/` searches for the *text* selected, so its punctuation is
    // literal: the second （甲） is found (§14).
    let mut ed = typed("（甲）乙（甲）\n");
    press(&mut ed, "ggvll");
    press(&mut ed, "g/");
    let (from, to) = ed.selection();
    assert_eq!(
        ed.current_buffer().rope().slice(from..to).to_string(),
        "（甲）",
        "（甲） found as text, not as a group"
    );
}

/// What a search costs on the table this editor was built for.
///
/// A measurement, not an assertion. Run it with
/// `cargo test -p yumete-core --release searching_a_big_table -- --ignored --nocapture`.
#[test]
#[ignore]
fn searching_a_big_table() {
    use std::time::Instant;
    // 宇浩's 拆分表: 123,380 rows of 28 columns.
    let mut csv = String::from("char,ids_y,ids_g,ids_t,ids_h,o1,o2,block,unicode,pinyin,sypy,tupa,meaning,note,ids_j,ids_k,ids_v,ids_u,ids_s,ids_b,ids_m,ids_p,ids_x,ids_z,b1,b2,d1,d2\n");
    let pool: Vec<char> = (0x4E00u32..0x9FA5).filter_map(char::from_u32).collect();
    for i in 0..123_380usize {
        let c = pool[i % pool.len()];
        csv.push_str(&format!(
            "{c},⿰木{c},⿰木{c},⿰木{c},⿰木{c},,,CJK,{:04X},pin,sy,tu,,,,,,,,,,,,,,,,\n",
            0x4E00 + (i % 20000)
        ));
    }
    let dir = tmp().join("yumete-table-bench");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("division.csv");
    std::fs::write(&path, &csv).unwrap();

    let mut ed = Editor::new();
    let t = Instant::now();
    ed.open_file(path.to_str().unwrap()).unwrap();
    println!("open:          {:.1?}", t.elapsed());
    let t = Instant::now();
    assert!(ed.enter_table(), "{}", ed.status());
    println!("enter table:   {:.1?}", t.elapsed());

    let t = Instant::now();
    ed.execute(":table-find column 龜").ok();
    println!("search column: {:.1?}  ({})", t.elapsed(), ed.status());
    let t = Instant::now();
    ed.execute(":table-find row 龜").ok();
    println!("search row:    {:.1?}  ({})", t.elapsed(), ed.status());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_listing_is_walked_back_the_way_grep_is() {
    let text = format!("{MERGED}{MERGED}");
    let mut ed = merged(&text);
    ed.execute(":check-merge").unwrap();
    let listing = ed.current_buffer().text();
    assert!(
        listing.starts_with("[scratch]:2: HEAD ⇄ feature/枝\n"),
        "{listing}"
    );
    assert_eq!(listing.lines().count(), 2);
    assert!(
        listing.lines().nth(1).unwrap().contains(":9: "),
        "{listing}"
    );

    // And a clean file says so rather than opening an empty buffer.
    let mut ed = merged("一句話\n");
    let before = ed.current_buffer().id();
    ed.execute(":check-merge").unwrap();
    assert_eq!(ed.current_buffer().id(), before, "{}", ed.status());
    assert!(ed.status().contains("没有"), "{}", ed.status());
}

/// **背景搜索：數目和命令行那一路一樣**（§5.93）。
///
/// `ye -G 某詞 -u` 在命令行找到四處，同一句加 `-O` 進編輯器也要是四處。那道「最多
/// 三到五秒」的閘護的是畫面那條線程；搜索在旁邊跑，那道閘對面板不成立。
#[test]
fn the_panel_finds_as_many_as_the_pipe_does() {
    let dir = tmp().join(format!("yumete-bg-search-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::write(dir.join(".yumete"), "").unwrap();
    for n in 0..40 {
        std::fs::write(dir.join(format!("第{n:02}章.md")), "那年冬天，霜下得早。\n").unwrap();
    }
    std::fs::write(dir.join("卷一/末.md"), "霜一\n霜二\n").unwrap();

    // 管道那一路：同步跑，不封頂，一條一條印出去。
    let mut counted = 0usize;
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第00章.md")).unwrap();
    ed.search.query = "霜".to_string();
    ed.search.scope = crate::search_panel::Where::Working;
    ed.search.uncapped = true;
    ed.search_now_into(Some(&mut |_: &crate::search_panel::Hit| {
        counted += 1;
        true
    }));
    assert_eq!(counted, 42, "四十個檔各一處，加末尾那一份的兩處");

    // 面板那一路：交給旁邊跑，等它跑完，數目要一樣。
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第00章.md")).unwrap();
    ed.search.query = "霜".to_string();
    ed.search.scope = crate::search_panel::Where::Working;
    // 面板裏 `Enter` 做的就是這一下：記一筆，讓前端畫完一幀再還
    // （`look_again` 的非 live 那一支）。
    ed.owed_search = true;
    ed.settle_search();
    assert!(!ed.still_searching(), "`settle_search` 要等到底");
    assert_eq!(ed.search.total, 42, "和管道那一路同一個數");
    assert!(!ed.search.cut, "不許再說「半截的」");

    std::fs::remove_dir_all(&dir).ok();
}

/// **`g/`（和 `*`/`#`）在英文上取的是那個詞，不是一個字母**。
///
/// 兩件事都要對，只對一件還是錯的：
///
/// 一、**「有選區」的判準是 `to > from + 1`**（同搜索面板的 `open_search`）。這個編
/// 輯器每一次移動都留下選區，光標蓋着自己那一格，所以 `to > from` 永遠成立——用它
/// 的話「取光標下那個詞」那條路一次都走不到。
///
/// 二、**問對人**。`segment_line` 是**畫分詞底線**用的，它有意把拉丁詞整段濾掉；問
/// 它的話英文落到最後那條退路，取一個字符。中文看不出來（分詞器認中文詞）。
#[test]
fn looking_for_this_word_takes_the_word_not_one_letter() {
    let hits = |text: &str, steps: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, steps);
        press(&mut ed, "g/");
        ed.status().to_string()
    };
    // `alpha` 三處；光標站在它頭上、中間，答案都該是三。搜的若是字母，站在 `a`
    // 上是九處，站在 `l` 上是三處——數目湊巧也是三，而搜的是另一樣東西。
    let three = hits("alpha beta\ngamma alpha\nalpha\n", "");
    assert!(three.contains('3'), "站在詞首：{three}");
    let also = hits("alpha beta\ngamma alpha\nalpha\n", "l");
    assert_eq!(also, three, "站在詞中間，答案一樣");
    // 中文那一邊一個字都没變。
    let cn = hits("那年冬天他抬頭看了看。\n冬天很冷。\n那年很長。\n", "2l");
    assert!(cn.contains('2'), "「冬天」兩處：{cn}");
    // 真的選中了一段，問的還是那一段。
    let mut ed = typed("alpha beta\ngamma alpha\nalpha beta\n");
    press(&mut ed, "gg");
    press(&mut ed, "vee"); // 選中 `alpha beta`
    press(&mut ed, "g/");
    assert!(ed.status().contains('2'), "選中一整句：{}", ed.status());
}

/// **vim 的 `#`：往回找光標下這個詞**。
///
/// `g/` 往前、`g?` 是在副編輯區給你看，没有一支是往回——所以這是一個新動作，而且
/// **只在 vim 鍵位下有鍵**（它不走鍵位表：那張表是「鍵 → 一串鍵」，而 helix 那一套
/// 上没有鍵可映）。
#[test]
fn the_vim_hash_walks_back_through_this_word() {
    // 「beta」在三行裏各一處。
    let mut ed = typed("alpha beta gamma\nbeta again here\nand beta once more");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    // 光標停在第一處的 `b` 上。
    press(&mut ed, "fb");
    // `*` 往前：第二處。
    press(&mut ed, "*");
    let first = ed.selection().0;
    // `#` 往回：回到第一處。
    press(&mut ed, "#");
    let back = ed.selection().0;
    assert!(back < first, "`#` 往回走：{back} 該在 {first} 前面");
    // 再往回：前面没有了，繞到最末一處。
    press(&mut ed, "#");
    assert!(ed.selection().0 > first, "到頭繞回最末一處");

    // Warning: **`#` 只在 vim 鍵位下。** helix 那一套裏它不是一個鍵——往回找在那邊
    // 没有鍵（`g/` 往前、`g?` 是在副編輯區看），要的人在配置裏繫得上。
    let mut ed = typed("alpha beta gamma\nbeta again here");
    let was = ed.current_buffer().text();
    press(&mut ed, "gg#");
    assert_eq!(ed.current_buffer().text(), was, "helix 鍵位下 `#` 不動稿子");
}

/// « », ｢ ｣, 〝 〞 and the vertical forms join the families by shape, and the
/// menus list one row per key ending in `…`.
#[test]
fn look_alikes_and_vertical_forms_join_their_families() {
    let take_inside = |text: &str, key: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        press(&mut ed, "lll");
        press(&mut ed, &format!("mi{key}"));
        press(&mut ed, "d");
        ed.current_buffer().text().to_string()
    };
    assert_eq!(take_inside("他說«不要走»然後。\n", "<"), "他說«»然後。\n");
    assert_eq!(take_inside("他說｢不要走｣然後。\n", "["), "他說｢｣然後。\n");
    assert_eq!(
        take_inside("他說〝不要走〞然後。\n", "\""),
        "他說〝〞然後。\n"
    );
    assert_eq!(
        take_inside("他說﹁不要走﹂然後。\n", "["),
        "他說﹁﹂然後。\n"
    );
    assert_eq!(
        take_inside("他說﹃不要走﹄然後。\n", "{"),
        "他說﹃﹄然後。\n"
    );
    assert_eq!(
        take_inside("他說︵不要走︶然後。\n", "("),
        "他說︵︶然後。\n"
    );
    assert_eq!(
        take_inside("他讀︽紅樓夢︾很久。\n", "<"),
        "他讀︽︾很久。\n"
    );

    let mut ed = typed("x\n");
    press(&mut ed, "mi");
    let Hint::Keys(_, rows) = ed.hint() else {
        panic!("no key list")
    };
    let pairs: Vec<(&str, &str)> = rows
        .iter()
        .skip_while(|(key, _)| key != "(")
        .map(|(key, what)| (key.as_ref(), what.as_str()))
        .collect();
    assert_eq!(
        &pairs[..7],
        &[
            ("(", "( …"),
            ("[", "[ 「 【 〔 …"),
            ("{", "{ 『 〖 …"),
            ("<", "< « 〈 《 …"),
            ("\"", "\" “ 〝 …"),
            ("'", "' ‘ …"),
            ("`", "` …"),
        ]
    );
    assert_eq!(pairs.len(), 8, "then the any-symbol row");
}

/// **正文改過，側欄自己跟上，而且只重搜改過的那一份**。
///
/// 正文修改後及時刷新側欄、重新搜索——只重新搜索**被修改的文件**，免得不必要的搜
/// 索；回側欄也不必先按一下 Enter 刷新纔能再按 Enter 跳轉。
#[test]
fn the_panel_follows_an_edit_and_only_rescans_the_file_that_changed() {
    use crate::search_panel::Row;
    let dir = a_little_book("searchfollows");
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute(":search-working").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 4, "這一份一處，隔壁兩處，上一層一處");
    assert!(!ed.search_is_stale());

    // **偷偷改盤上的隔壁那一份。** 下面刷新之後它那兩處要原封不動——那就是
    // 「只重搜了被改的那一份」的證據。整趟重搜會把它讀成三處。
    std::fs::write(dir.join("卷一/b.md"), "霜霜霜\n").unwrap();

    // 回正文，在這一份裏再打一個「霜」。
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    press(&mut ed, "i霜");
    ed.on_key(Key::Esc);
    assert!(ed.search_is_stale(), "改完的這一刻，名單答的還是上一版");

    // 畫下一幀之前前端問的就是這一句。
    ed.refresh_the_edited_file();
    assert!(!ed.search_is_stale(), "刷過了，不必再按 Enter");
    assert_eq!(ed.search().total, 5, "這一份變成兩處，隔壁照舊兩處");
    let files: Vec<String> = ed
        .search()
        .rows()
        .iter()
        .filter_map(|r| match r {
            Row::File { path, hits, .. } => Some(format!("{} {hits}", slashes(path))),
            Row::Hit(_) => None,
        })
        .collect();
    // 改過的那一份重搜了，排在最前——這一條是刷新那一支的行為，照舊作數。
    assert_eq!(
        files.first().map(String::as_str),
        Some("卷一/a.md 2"),
        "{files:?}"
    );
    // Warning: **其餘兩個比的是集合，不是次序**。檔與檔之間的先後是「誰先跑完誰先
    // 到」，而這一條問的是**數目**：b.md 還是兩處，說明没去讀它。
    let mut rest: Vec<&str> = files[1..].iter().map(String::as_str).collect();
    rest.sort_unstable();
    assert_eq!(
        rest,
        vec!["c.md 1", "卷一/b.md 2"],
        "Warning: b.md 還是兩處——盤上明明改成了三處，說明没去讀它"
    );

    // **按一次 Enter 就跳走**，不必先按一次刷新。
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    ed.search_for_test().field = crate::search_panel::Field::Results;
    ed.search_for_test().selected = ed
        .search()
        .rows()
        .iter()
        .position(|r| matches!(r, Row::Hit(_)))
        .expect("名單上有命中");
    let was = ed.current_buffer().id();
    ed.on_key(Key::Enter);
    assert!(
        !ed.sidebar_focused() || ed.current_buffer().id() != was,
        "一下就走了"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **換掉一處之後，高亮要落在它之後那一處，不是落在第幾行**。
///
/// 重搜一趟會把 `selected` 歸零、把折起來的檔全掀開，所以重搜前後的行號不是同一
/// 套。照號碼放回去的話，折過一個檔再按 `r`，高亮就落在一處讀者没看過的命中上，
/// 而下一下 `r` 換的就是它。
#[test]
fn replacing_one_hit_leaves_the_eye_on_the_next_one_not_on_a_row_number() {
    use crate::search_panel::{Row, Where};
    let dir = a_little_book("standstill");
    std::fs::write(dir.join("卷一/a.md"), "阿甯一。\n阿甯二。\n阿甯三。\n").unwrap();
    std::fs::write(dir.join("卷一/b.md"), "阿甯四。\n阿甯五。\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute(":replace-project").unwrap();
    for c in "阿甯".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Down);
    for c in "阿寧".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 5, "{}", ed.status());

    ed.search_for_test().field = crate::search_panel::Field::Results;

    // **折起走在前面的那個檔**，於是重搜一掀開，後面每一行的號碼都挪了位——
    // 這正是「照號碼放回去」會掉進去的那個坑。
    let first_file = ed
        .search()
        .rows()
        .iter()
        .find_map(|row| match row {
            Row::File { path, buffer, .. } => Some((path.clone(), *buffer)),
            Row::Hit(_) => None,
        })
        .expect("頭一行是檔名");
    ed.search_for_test().folded.insert(first_file.clone());

    // 站到**另一個檔**的頭一處命中上，記下它是哪一行。
    let (at, line) = ed
        .search()
        .rows()
        .iter()
        .enumerate()
        .find_map(|(at, row)| match row {
            Row::Hit(h) => Some((at, ed.search().hits[*h].line)),
            Row::File { .. } => None,
        })
        .expect("折起一個之後還有命中");
    ed.search_for_test().selected = at;
    ed.on_key(Key::Char('r'));
    assert_eq!(ed.search().total, 4, "換掉一處：{}", ed.status());

    // 站的仍舊是一處**命中**（不是檔名那一行），而且是剛纔那一處之後的。
    match ed.search().row() {
        Some(Row::Hit(h)) => {
            let now = ed.search().hits[h].line;
            assert!(now > line, "站在它之後那一處上：{line} → {now}");
        }
        other => panic!("站的不是命中：{other:?}；{:?}", ed.search().rows()),
    }
    // 折起來的那個檔還折着——讀者說過的話，重搜一趟不該掀開。
    assert!(
        ed.search().folded.contains(&first_file),
        "{:?}",
        ed.search().folded
    );
    let _ = Where::Project;
    std::fs::remove_dir_all(&dir).ok();
}

/// **從結果裏跳進去改的那一份，名單跟着改**。
///
/// 從結果按 Enter 進了一份緩衝、改了點什麼，名單要刷新，否則別的結果會跳到錯的位
/// 置上。只重搜一份不認準名單**開頭**那一段（「正在寫的那一份」不是開搜索那一刻的
/// 那一份）；而 `j` 預覽也不許把「過期了」那個戳抹掉，否則連「按 Enter 重新查找」
/// 都不說了，跳過去落在改動前的位置上。
///
/// 同一處的另一個形狀：命中不許被整段插進名單開頭，讓同一個檔在名單上出現兩次。這
/// 一支一併守着。
#[test]
fn the_file_you_jumped_into_and_edited_is_rescanned() {
    let dir = tmp().join(format!("yumete-rescanmine-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("one.md"), "甲\n").unwrap();
    std::fs::write(dir.join("two.md"), "霜一\n霜二\n").unwrap();
    std::fs::write(dir.join(".yumete.toml"), "").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    // 開着的是 one.md，它一處都没有——`mine` 因此是 0。
    ed.open_file(dir.join("one.md")).unwrap();
    ed.execute(":search-working").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 2, "{:?}", ed.search().hits);
    // 走到 two.md 的命中上——面板為了預覽把它打開了，於是眼前這一份換了人。
    // 頭幾下還在框裏走，第四下纔站上第一處命中——站上去面板就把 two.md 打開了。
    for _ in 0..5 {
        ed.on_key(Key::Char('j'));
    }
    assert!(
        ed.current_buffer()
            .path()
            .is_some_and(|p| p.ends_with("two.md")),
        "眼前這一份換成了預覽出來的那一個：{:?}",
        ed.current_buffer().path()
    );
    // 按 Enter 跳過去（鍵也就回了正文），在 two.md 裏打一個「霜」出來。
    ed.on_key(Key::Enter);
    for c in "i霜".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.refresh_the_edited_file();
    let listed: Vec<_> = ed
        .search()
        .hits
        .iter()
        .map(|h| (h.file.clone(), h.line, h.at))
        .collect();
    let mut once = listed.clone();
    once.sort();
    once.dedup();
    assert_eq!(listed.len(), once.len(), "一處都不許重：{listed:?}");
    assert_eq!(
        ed.search().total,
        3,
        "剛打出來的那一處也在名單上：{listed:?}"
    );
    assert!(!ed.search_is_stale(), "改的那一份重搜過了，不必再按 Enter");

    // **別的那幾處還指得準。** 回名單走到下一處，光標要落在「霜」上，不是改動之前
    // 的那個偏移上——差的正是剛打進去的那一個字。
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Char('j'));
    let at = ed.cursor();
    let rope = ed.current_buffer().rope();
    assert_eq!(rope.char(at), '霜', "{:?}", ed.current_buffer().text());
    std::fs::remove_dir_all(&dir).ok();
}

/// **挑選器不嫌檔大**。
///
/// `ye --files` 搜得到的檔，挑選器也要搜得到：
/// `assets/division/yuhao_division_golden_source.csv` 是 7.63 MB，兩趟都不按大
/// 小跳檔。`A-h` 那四態管的是隱藏與 `.gitignore`，不管大小。
#[test]
fn a_big_file_is_neither_hidden_from_the_picker_nor_from_the_search() {
    let dir = tmp().join(format!("yumete-bigpick-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("small.txt"), "hi\n").unwrap();
    // 一個比 4 MB 大的檔。
    std::fs::write(dir.join("big.txt"), "x".repeat(5 * 1024 * 1024)).unwrap();

    let sieve = crate::editor::Sieve::default();
    let mut names: Vec<String> = Vec::new();
    crate::editor::walk_with(&dir, &sieve, &mut |p| {
        names.push(p.file_name().unwrap().to_string_lossy().into_owned())
    });
    names.sort();
    assert_eq!(names, ["big.txt", "small.txt"], "按檔名挑的那一趡不看大小");

    // 而要**讀**它的那一趡也不跳（不設闸，搜全部）。
    let mut read: Vec<String> = Vec::new();
    crate::editor::walk_prose(&dir, &sieve, &mut |p| {
        read.push(p.file_name().unwrap().to_string_lossy().into_owned())
    });
    read.sort();
    assert_eq!(read, ["big.txt", "small.txt"], "搜內容那一趡也不再嫌檔大");

    std::fs::remove_dir_all(&dir).ok();
}

/// **說停就停，不是走完纔停**。
///
/// 挑選器那一趟撥的是 `Sieve::uncapped`（名單没有上限），所以停得下它的只有這一
/// 格。没有它，一個 `/` 上開一次挑選器會留下一條遍歷整塊磁盤的線程。
#[test]
fn a_walk_told_to_stop_stops_at_the_next_entry() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = tmp().join(format!("yumete-walk-stop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for n in 0..20 {
        std::fs::write(dir.join(format!("{n:02}.md")), "一行\n").unwrap();
    }
    let sieve = crate::editor::Sieve::default();

    // 第一個檔上就撥，於是只走得到那一個。
    let stop = AtomicBool::new(false);
    let mut seen = 0usize;
    crate::editor::walk_until_told(&dir, &sieve, &stop, &mut |_| {
        seen += 1;
        stop.store(true, Ordering::Relaxed);
    });
    assert_eq!(seen, 1, "二十個檔，走了一個就停");

    // 開跑之前就撥上去的話，一個都不走。
    let stop = AtomicBool::new(true);
    let mut none = 0usize;
    crate::editor::walk_until_told(&dir, &sieve, &stop, &mut |_| none += 1);
    assert_eq!(none, 0, "一開頭就停");
    std::fs::remove_dir_all(&dir).ok();
}

/// **撤回一次跨檔替換也要先問**。
///
/// 只要改了一個以上的緩衝區或檔，就要確認：替換問一次，撤回也問一次，兩頭對稱。
/// 唯二兩個做得出「一個手勢跨檔撤回」的編輯器都是這樣（IntelliJ 的
/// `Undo Replace?`、VS Code 的 `Undo in N Files`/`Undo this File`）。
#[test]
fn taking_a_cross_file_replacement_back_asks_first() {
    let (dir, mut ed) = a_book_with_frost("ask");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "霜丙\n",
        "出發的是丙"
    );
    replace_the_frost(&mut ed);
    // 三個檔都換了，人回到出發那一份。
    assert_eq!(ed.status(), say!("search.replaced", 3));

    ed.on_key(Key::Char('u'));
    let asked = ed.query().expect("三個檔要先問一句");
    assert_eq!(
        asked.title,
        say!("write.oversize-title"),
        "和替換那一扇同一個標題"
    );
    assert_eq!(asked.body, say!("search.undo-all-what", 3, 3));
    // 三顆：全部撤銷／只撤銷眼前這一份／不撤銷。眼前這一份是丙，它也在這一批裏。
    let labels: Vec<&str> = asked.choices.iter().map(|one| &*one.label).collect();
    assert_eq!(
        labels,
        [
            say!("search.undo-all-go"),
            say!("search.undo-all-one", "丙.md"),
            say!("search.undo-all-no")
        ],
        "「只撤銷」寫的是眼前那一份的名字"
    );

    // 「不撤銷」：一個字都不動，而那一批留在案上。
    ed.on_key(Key::Char('n'));
    assert!(ed.query().is_none(), "窗關了");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "雪丙\n",
        "還是換過的樣子"
    );

    // 再按一下 `u`，窗照樣出來——那一批没丟。
    ed.on_key(Key::Char('u'));
    assert!(ed.query().is_some(), "那一批還在案上");
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.status(), say!("search.undone-files", 3));
    for name in ["甲.md", "乙.md", "丙.md"] {
        ed.open_file(dir.join(name)).unwrap();
        assert!(
            ed.current_buffer().rope().to_string().starts_with('霜'),
            "{name} 復原了"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **只撤銷眼前這一份，別的留着**。
#[test]
fn taking_back_only_the_file_you_are_in_leaves_the_others() {
    let (dir, mut ed) = a_book_with_frost("one");
    replace_the_frost(&mut ed);
    ed.on_key(Key::Char('u'));
    assert!(ed.query().is_some());
    // `o` ＝「只撤銷 丙.md」。
    ed.on_key(Key::Char('o'));
    assert_eq!(ed.status(), say!("search.undone"), "一份，所以是單數那一句");
    let seen = |ed: &mut Editor, name: &str| {
        ed.open_file(dir.join(name)).unwrap();
        ed.current_buffer().rope().to_string()
    };
    assert_eq!(seen(&mut ed, "丙.md"), "霜丙\n", "眼前那一份回去了");
    assert_eq!(seen(&mut ed, "甲.md"), "雪甲\n", "別的兩份還換着");
    assert_eq!(seen(&mut ed, "乙.md"), "雪乙\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// **後來又改過的那一份不許撤**（否則會吃掉寫的人自己打的字）。
///
/// 一步撤銷不等於那次替換：`R` 之後在那幾個檔裏手打過字，面板那個 `u` 照單撤一步，
/// 撤掉的是**那幾個字**，屏幕上卻寫着「撤回了剛纔那次替換」。所以比一次撤銷棧的深
/// 度，對不上就跳過並且點名。IntelliJ 攔的是同一件事。
#[test]
fn a_file_edited_after_the_replacement_is_left_alone_and_named() {
    let (dir, mut ed) = a_book_with_frost("moved");
    replace_the_frost(&mut ed);
    // 人在丙上。換完之後再動它一次——這一份於是「後來又改過」。
    // Warning: 鍵還在面板手裏（換完不交還），所以這一下走命令，不走鍵。
    ed.execute(":s/丙/丙！/").unwrap();
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "雪丙！\n",
        "那一下落下了"
    );

    ed.on_key(Key::Char('u'));
    assert!(ed.query().is_some(), "三個檔要先問一句");
    // 眼前這一份改過了，可它還在案上——按鈕照給，撤的時候纔攔。
    ed.on_key(Key::Char('y'));
    // 另兩份復原了，丙没動，而且屏幕上點了名。
    let told = ed.query().expect("要說出是哪幾個檔没撤");
    assert!(
        told.body.starts_with(&say!("search.undone-but-changed")),
        "{:?}",
        told.body
    );
    assert!(
        told.body.ends_with("丙.md"),
        "名字接在那句話後面：{:?}",
        told.body
    );
    assert_eq!(told.choices.len(), 1, "一顆按鈕的窗，不問什麼");
    ed.on_key(Key::Char('y'));

    let seen = |ed: &mut Editor, name: &str| {
        ed.open_file(dir.join(name)).unwrap();
        ed.current_buffer().rope().to_string()
    };
    assert_eq!(
        seen(&mut ed, "丙.md"),
        "雪丙！\n",
        "手打的那一下還在，替換也還在"
    );
    assert_eq!(seen(&mut ed, "甲.md"), "霜甲\n", "没動過的那兩份復原了");
    assert_eq!(seen(&mut ed, "乙.md"), "霜乙\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// 上面三支共用的台：三個檔各一處「霜」，人站在丙上，面板開着替換那一行。
fn a_book_with_frost(tag: &str) -> (std::path::PathBuf, Editor) {
    let dir = tmp().join(format!("yumete-undo-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["甲", "乙", "丙"] {
        std::fs::write(dir.join(format!("{name}.md")), format!("霜{name}\n")).unwrap();
    }
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("丙.md")).unwrap();
    ed.execute(":replace-working").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char('雪'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    ed.search_for_test().field = crate::search_panel::Field::Results;
    (dir, ed)
}

/// **換不了的只讀檔要說出來。** 問的那一句數進了它的那一處，答的那一句少了一處而
/// 不說為什麽，讀起來就是全換完了。
#[cfg(unix)]
#[test]
fn a_replacement_names_the_read_only_files_it_skipped() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp().join(format!("yumete-replace-ro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["甲", "乙", "丙"] {
        std::fs::write(dir.join(format!("{name}.md")), format!("霜{name}\n")).unwrap();
    }
    let locked = dir.join("甲.md");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o444)).unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("丙.md")).unwrap();
    ed.execute(":replace-working").unwrap();
    ed.on_key(Key::Char('霜'));
    ed.on_key(Key::Tab);
    ed.on_key(Key::Char('雪'));
    ed.on_key(Key::Enter);
    ed.settle_search();
    ed.search_for_test().field = crate::search_panel::Field::Results;
    replace_the_frost(&mut ed);
    assert_eq!(ed.status(), say!("search.replaced-skipping", 2, 1));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

/// 同上：按 `R`、答應那一扇窗。
fn replace_the_frost(ed: &mut Editor) {
    ed.on_key(Key::Char('R'));
    assert!(ed.query().is_some(), "三個檔要先問一句");
    ed.on_key(Key::Char('y'));
}

/// **vim's search offsets** (`:h search-offset`), every row measured in nvim
/// 0.12 `--clean`: `e`, `s` and `b` count characters from the match's end or
/// start, a line's break not counted; a number alone counts lines, to the
/// line's start. `n` and `N` keep the offset, `//` and a pattern alone drop
/// it, an empty line keeps it, and `*` drops it. After an operator `e` is
/// inclusive, a line offset linewise, and `s` exclusive.
#[test]
fn vims_search_offsets_land_where_they_say() {
    let text = "aa foo bb\ncc foo dd\nee ff\ngg foo hh\nii\n";
    let run = |keys: &str| {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        (ed.current_buffer().text(), vim_at(&ed))
    };
    assert_eq!(run("/foo/e⏎").1, (1, 6));
    assert_eq!(run("/foo/e+1⏎").1, (1, 7));
    assert_eq!(run("/foo/e-1⏎").1, (1, 5));
    assert_eq!(run("/foo/s-1⏎").1, (1, 3));
    assert_eq!(run("/foo/b+2⏎").1, (1, 6));
    assert_eq!(run("/foo/+1⏎").1, (2, 1));
    assert_eq!(run("/foo/-1⏎").1, (1, 1));
    assert_eq!(run("/foo/+9⏎").1, (5, 1));
    assert_eq!(run("/foo/e+9⏎").1, (2, 6), "a line's break is not counted");
    assert_eq!(run("/foo/e⏎n").1, (2, 6));
    assert_eq!(run("/foo/e⏎N").1, (4, 6));
    assert_eq!(run("/foo/s-1⏎n").1, (2, 3));
    assert_eq!(run("G?foo?e⏎").1, (4, 6));
    assert_eq!(run("G?foo?e⏎n").1, (2, 6));
    assert_eq!(run("/foo/e⏎//⏎").1, (2, 4));
    assert_eq!(run("/foo/e⏎/foo⏎").1, (2, 4));
    assert_eq!(run("/foo/e⏎/⏎").1, (2, 6), "an empty line keeps it");
    assert_eq!(run("/foo/e⏎*").1, (2, 4));
    assert_eq!(
        run("d/foo/e⏎"),
        (" bb\ncc foo dd\nee ff\ngg foo hh\nii\n".into(), (1, 1))
    );
    assert_eq!(run("d/foo/+1⏎"), ("ee ff\ngg foo hh\nii\n".into(), (1, 1)));
    assert_eq!(
        run("wd/foo/s-1⏎"),
        ("aa  foo dd\nee ff\ngg foo hh\nii\n".into(), (1, 4))
    );
    assert_eq!(run("y/foo/e⏎").1, (1, 1));
    let mut ed = typed_vim("x and/or y and z\nand q\n");
    feed_vim(&mut ed, "/and/or⏎");
    assert_eq!(vim_at(&ed), (1, 3), "what follows is let go");
    let mut ed = typed_vim("aa foo bb\n   cc foo dd\nee ff\n");
    feed_vim(&mut ed, "/o/e⏎cnZ⎋");
    assert_eq!(
        ed.current_buffer().text(),
        "aa fZ bb\n   cc foo dd\nee ff\n"
    );
}

/// **`\zs` and `\ze` set where a match starts and ends** (measured in nvim):
/// `/`, `n`, `N`, `?`, `gn` and `:s` all act on that part, and the next
/// match is looked for from where the last one ended, so `/a\zsa` on
/// `aaaa` stops on the second and the fourth `a`.
#[test]
fn a_search_match_starts_at_zs_and_ends_at_ze() {
    let run = |text: &str, keys: &str| -> (String, usize) {
        let mut ed = typed_vim(text);
        press_vim_surround(&mut ed, keys);
        (ed.current_buffer().text(), ed.cursor())
    };
    let text = "abab xab\nfoo ab\n";
    assert_eq!(run(text, "/a\\zsb\n").1, 1);
    assert_eq!(run(text, "/a\\zsb\nn").1, 3);
    assert_eq!(run(text, "/a\\zsb\nnn").1, 7);
    assert_eq!(
        run(text, "/a\\zsb\nN").1,
        14,
        "back from the first, round to the last"
    );
    assert_eq!(run(text, "/a\\zeb\nn").1, 6);
    assert_eq!(run("aaaa\n", "/a\\zsa\n").1, 1);
    assert_eq!(
        run("aaaa\n", "/a\\zsa\nn").1,
        3,
        "not the overlapping third"
    );
    assert_eq!(run("aaaa\n", "$?a\\zsa\n").1, 1);
    assert_eq!(run(text, "/a\\zsb\ngnd").0, "aab xab\nfoo ab\n");
    assert_eq!(run(text, "/a\\zeb\ncgnY\x1b.").0, "abYb xYb\nfoo ab\n");
    assert_eq!(run(text, ":%s/a\\zsb/X/g\n").0, "aXaX xaX\nfoo aX\n");
    assert_eq!(run(text, ":%s/a\\zeb/Y/g\n").0, "YbYb xYb\nfoo Yb\n");
    assert_eq!(run("aaaa\n", ":s/a\\zsa/Z/g\n").0, "aZaZ\n");
    // The pattern's own groups keep their numbers, and `$0` is what goes.
    assert_eq!(
        run("sun moon\n", ":s/(s)u\\zs(n)/<$2$1$0>/\n").0,
        "su<nsn> moon\n"
    );
    // In a class, or after an escaped backslash, it is not a mark.
    assert_eq!(run("a\\zsb\n", ":s/a\\\\zs/X/\n").0, "Xb\n");
}

/// **A match at a line's end counts as on the line's last character**
/// (measured in nvim): from that character `/$` and `n` go on to the next
/// line's end, and `d/$` stops short of the last character it reaches.
#[test]
fn a_search_from_a_line_end_goes_to_the_next_line_end() {
    let run = |keys: &str| -> (String, usize) {
        let mut ed = typed_vim("one two\nthree four\nfive\n");
        press_vim_surround(&mut ed, keys);
        (ed.current_buffer().text(), ed.cursor())
    };
    assert_eq!(
        run("$/$\n").1,
        17,
        "the end of the second line, on its last character"
    );
    assert_eq!(run("/$\nn").1, 17);
    assert_eq!(run("$/$\nn").1, 22);
    assert_eq!(run("$/$\nnn").1, 6, "round to the first line's end");
    assert_eq!(
        run("$?$\nN").1,
        6,
        "back to the top past the end it stands on"
    );
    assert_eq!(run("G$/$\n").1, 6);
    assert_eq!(run("lld/$\n").0, "ono\nthree four\nfive\n");
    assert_eq!(run("$d/$\n").0, "one twr\nfive\n");
    assert_eq!(run("jjd?$\n").0, "one two\nthree fou\nfive\n");
}

/// **`/` 那一行的繁簡拼音通配**（`A-j` 翻它）。
///
/// 出廠是關的，而那扇面板上那兩個勾出廠是開的：`/` 是最常按的鍵，而拼音通配會讓
/// `/de`、`/shi` 這種英文短詞連帶配上一堆漢字，那一行要的是「按一下纔通配」。
///
/// 兩樣一起翻：那一行只有一個鍵，分不開也不必分，要分得開就開那扇面板。
#[test]
fn the_search_line_matches_across_glyphs_and_pinyin_when_asked() {
    let text = "第一行無關。\n這一行有书字。\n第三行有書齋。\n";
    let found = |wild: bool, pattern: &str| -> usize {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        ed.on_key(Key::Char('/'));
        if wild {
            ed.on_key(Key::Alt('j'));
        }
        press(&mut ed, pattern);
        ed.on_key(Key::Enter);
        ed.cursor_line()
    };
    // 關着：繁體只配繁體，拼音一條都不配（光標留在原處）。
    assert_eq!(found(false, "書"), 2, "關着，配的是第三行那個繁體");
    assert_eq!(found(false, "shuzhai"), 0, "關着，拼音不配，光標没動");

    // 開着：簡體也配得上，拼音也配得上。
    assert_eq!(found(true, "書"), 1, "開着，配到第二行那個簡體");
    assert_eq!(found(true, "shuzhai"), 2, "開着，shuzhai 配到「書齋」");

    // Warning: **它是一格留着的狀態，不是這一次的**——按兩下翻回去。
    let mut ed = typed(text);
    press(&mut ed, "gg");
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Alt('j'));
    ed.on_key(Key::Alt('j'));
    press(&mut ed, "書");
    ed.on_key(Key::Enter);
    assert_eq!(ed.cursor_line(), 2, "翻回去就又只配繁體");
}

/// **換掉一處之後，編輯區跟着高亮走，而名單上檔的先後不動**。
///
/// 換完之後編輯區移到高亮那一項的位置，不停在已經替換的那一處；剛換過的那個檔和它
/// 的結果也不跳到名單最上方，否則又要往下找回剛剛的位置。
///
/// 兩件事同一支 `look_again_and_stand_still`：它要挪高亮也看一眼，而那一趟重搜不許
/// 把剛動過的那個檔排到最前面——它開在緩衝區裏，從內存搜，先跑完。
#[test]
fn replacing_one_hit_follows_the_highlight_and_leaves_the_file_order_alone() {
    use crate::search_panel::{Field, Row};
    let dir = a_little_book("replaceorder");
    std::fs::write(dir.join("卷一/a.md"), "阿甯站在門口。\n").unwrap();
    std::fs::write(dir.join("卷一/b.md"), "阿甯回頭。\n阿甯没有說話。\n").unwrap();
    std::fs::write(dir.join("c.md"), "第二天，阿甯走了。\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/a.md")).unwrap();
    ed.execute(":replace-project").unwrap();
    for c in "阿甯".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Down);
    for c in "阿寧".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.settle_search();
    assert_eq!(ed.search().total, 4);
    while ed.search().field != Field::Results {
        ed.on_key(Key::Char('j'));
    }

    // 名單上檔的先後，換之前記一次。
    let files_before: Vec<_> = ed
        .search()
        .rows()
        .iter()
        .filter_map(|row| match row {
            Row::File { path, .. } => Some(path.clone()),
            Row::Hit(_) => None,
        })
        .collect();
    assert!(files_before.len() >= 2, "{files_before:?}");

    // 走到第二個檔底下的頭一處，換掉它。
    ed.search_go_to_file_with(2);
    ed.on_key(Key::Char('j'));
    let was = match ed.search().row() {
        Some(Row::Hit(at)) => ed.search().hits[at].clone(),
        _ => panic!("該站在一處命中上"),
    };
    ed.on_key(Key::Char('r'));
    assert_eq!(ed.search().total, 3, "{}", ed.status());

    // ① 編輯區跟着高亮走：眼前這一份就是高亮那一處所在的那個檔。
    let now = match ed.search().row() {
        Some(Row::Hit(at)) => ed.search().hits[at].clone(),
        _ => panic!("換完該站在下一處命中上"),
    };
    assert_ne!(now.line, was.line, "高亮該挪到下一處去了");
    let here = ed.current_buffer().path().map(|p| p.to_path_buf());
    let wanted = now.file.as_ref().map(|f| dir.join(f));
    assert_eq!(
        here.and_then(|p| std::fs::canonicalize(p).ok()),
        wanted.and_then(|p| std::fs::canonicalize(p).ok()),
        "編輯區該站在高亮那一處所在的檔上"
    );

    // ② 名單上檔的先後一格不動——剛動過的那一個不許竄到最前面。
    let files_after: Vec<_> = ed
        .search()
        .rows()
        .iter()
        .filter_map(|row| match row {
            Row::File { path, .. } => Some(path.clone()),
            Row::Hit(_) => None,
        })
        .collect();
    assert_eq!(files_before, files_after, "檔的先後不該因為重搜而變");
}

/// **`r` 站在檔名那一行上，問句走中央那扇窗**。
///
/// 和 `R` 動得多時一樣——同一類動作一種形狀，不是狀態欄上一行。兩者按鍵數一樣（都
/// 是一下 `y`），差的是**會不會真的讀它**。
#[test]
fn replacing_a_whole_file_asks_in_the_middle_of_the_page() {
    use crate::search_panel::{Field, Row};
    let dir = a_little_book("replacewindow");
    std::fs::write(dir.join("卷一/b.md"), "阿甯回頭。\n阿甯没有說話。\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/b.md")).unwrap();
    ed.execute(":replace-project").unwrap();
    for c in "阿甯".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Down);
    for c in "阿寧".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    ed.settle_search();
    while ed.search().field != Field::Results {
        ed.on_key(Key::Char('j'));
    }
    ed.search_go_to_file_with(2);
    assert!(matches!(ed.search().row(), Some(Row::File { .. })));

    ed.on_key(Key::Char('r'));
    let asked = ed.query().expect("該開中央那扇窗");
    assert!(asked.body.contains('2'), "問句要說換幾處：{}", asked.body);
    assert!(asked.choices.iter().any(|c| c.key == 'y'), "y 要在那扇窗上",);
    // 落點與 `R` 那一扇同一個，所以 `y` 按下去真的換。
    ed.on_key(Key::Char('y'));
    assert_eq!(ed.search().total, 0, "{}", ed.status());
}

/// **Three vim rules**: `Esc` leaves the reader's own split alone, `/` lands
/// on the match's first character, and `zX` with no level set closes the
/// folds (vim's 'foldlevel' starts at 0).
#[test]
fn vims_esc_search_and_zx_as_nvim() {
    let mut ed = typed_vim("foo bar\nbaz\n");
    ed.execute(":vsplit").unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    ed.on_key(Key::Esc);
    assert!(
        ed.other_pane().is_some(),
        "Esc keeps a split the reader made"
    );

    let mut ed = typed_vim("foo bar\n");
    press(&mut ed, "gg/bar");
    ed.on_key(Key::Enter);
    press(&mut ed, "x");
    assert_eq!(ed.current_buffer().text(), "foo ar\n");

    let mut ed = typed_vim("a\nb\nc\nd\n");
    press(&mut ed, "ggzfjzozX");
    assert!(ed.fold_head(0), "zX closes it again");
}

/// **`/` and `?` are motions after an operator** (`:h /`, exclusive),
/// measured against nvim: the operator waits on the search line and takes
/// the text up to the match when Enter is pressed.
#[test]
fn an_operator_takes_a_search_motion() {
    let run = |text: &str, keys: &str| {
        let mut ed = typed_vim(text);
        keyed(&mut ed, keys);
        (
            ed.current_buffer().text(),
            ed.register_contents(None),
            ed.sel.head(),
        )
    };
    assert_eq!(
        run("alpha beta gamma\n", "d/eta⏎"),
        ("eta gamma\n".into(), "alpha b".into(), 0)
    );
    assert_eq!(
        run("alpha beta gamma\n", "y/ga⏎"),
        ("alpha beta gamma\n".into(), "alpha beta ".into(), 0)
    );
    // Backwards onto the first column of a line above, from the first
    // column: `:h exclusive-linewise` makes it the line.
    assert_eq!(
        run("one\nalpha beta\nthree\n", "jjd?alpha⏎").0,
        "one\nthree\n"
    );
    // From mid-line the motion stops at the end of the line before.
    assert_eq!(run("one\ntwo\nthree\n", "ld/thr⏎").0, "o\nthree\n");
    assert_eq!(run("one\ntwo\nthree\n", "c/thr⏎X⎋").0, "X\nthree\n");
    // A count reaches that many matches, written before or after `d`.
    assert_eq!(run("ab cd ab cd ab\n", "d2/cd⏎").0, "cd ab\n");
    assert_eq!(run("ab cd ab cd ab\n", "2d/cd⏎").0, "cd ab\n");
    // `.` searches again from where it is pressed.
    assert_eq!(run("ab cd ab cd ab\n", "c/ab⏎X⎋w.").0, "Xab Xab\n");
    // No match: nothing is taken.
    assert_eq!(run("ab cd ab cd ab\n", "d/zz⏎").0, "ab cd ab cd ab\n");
    // `n` afterwards walks the pattern the operator searched for.
    assert_eq!(run("ab cd ab cd ab\n", "d/cd⏎n").2, 6);
    // A search motion's delete goes into `"1` however short (`:h quote1`).
    assert_eq!(run("ab cd ab cd ab\n", "d/cd⏎\"1p").0, "cab d ab cd ab\n");
}

/// **Esc on an operator's search line lets go of the operator**, and the
/// next plain `/` only moves.
#[test]
fn an_operators_search_line_given_up_forgets_the_operator() {
    let mut ed = typed_vim("ab cd ab cd ab\n");
    keyed(&mut ed, "d/cd⎋");
    assert_eq!(ed.mode(), Mode::Normal);
    keyed(&mut ed, "/cd⏎");
    assert_eq!(ed.current_buffer().text(), "ab cd ab cd ab\n");
    assert_eq!(ed.sel.head(), 3);
}

/// **Chinese typed into an operator's search line** is searched for, as on
/// the plain `/` line.
#[test]
fn an_operators_search_line_takes_chinese() {
    let mut ed = typed_vim("甲乙丙丁\n");
    keyed(&mut ed, "d/");
    assert_eq!(ed.mode(), Mode::Search);
    ed.insert_committed("丙");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().text(), "丙丁\n");
}

/// **`dn`, `dN`, `dgn`, `cgn`, `ygn`**, measured against nvim on the same
/// line after `/cd⏎`.
#[test]
fn an_operator_takes_n_and_gn() {
    let run = |keys: &str| {
        let mut ed = typed_vim("ab cd ab cd ab\n");
        keyed(&mut ed, "/cd⏎");
        keyed(&mut ed, keys);
        (
            ed.current_buffer().text(),
            ed.register_contents(None),
            ed.sel.head(),
        )
    };
    assert_eq!(run("0dn").0, "cd ab cd ab\n");
    assert_eq!(run("$dN").0, "ab cd ab b\n");
    assert_eq!(run("0d2n").0, "cd ab\n");
    // Past the last match `n` wraps, and the motion goes backwards.
    assert_eq!(run("$dn").0, "ab b\n");
    assert_eq!(run("0dgn"), ("ab  ab cd ab\n".into(), "cd".into(), 3));
    // Standing in a match, `gn` is that match.
    assert_eq!(run("0wldgn").0, "ab  ab cd ab\n");
    assert_eq!(run("$dgN").0, "ab cd ab  ab\n");
    assert_eq!(run("0dgN").0, "ab cd ab  ab\n");
    assert_eq!(run("0d2gn").0, "ab cd ab  ab\n");
    assert_eq!(run("0ygn"), ("ab cd ab cd ab\n".into(), "cd".into(), 3));
    // `.` after `cgn` changes the next match, and with none left changes
    // nothing: the `X` it would type is not pressed in Normal mode.
    assert_eq!(run("0cgnX⎋.").0, "ab X ab X ab\n");
    assert_eq!(run("0cgnX⎋..").0, "ab X ab X ab\n");
}

/// **`gn` and `gN` select the match in Visual mode**, and in Visual mode
/// grow the selection to the next match (measured against nvim).
#[test]
fn gn_selects_the_match() {
    let run = |keys: &str| {
        let mut ed = typed_vim("ab cd ab cd ab\n");
        keyed(&mut ed, "/cd⏎");
        keyed(&mut ed, keys);
        ed
    };
    let ed = run("0gn");
    assert!(ed.extend);
    assert_eq!((ed.sel.anchor(), ed.sel.head()), (3, 4));
    let ed = run("$gN");
    assert_eq!((ed.sel.anchor(), ed.sel.head()), (10, 9));
    assert_eq!(run("0gnd").current_buffer().text(), "ab  ab cd ab\n");
    assert_eq!(run("0gngnd").current_buffer().text(), "ab  ab\n");
    assert_eq!(run("0vgnd").current_buffer().text(), " ab cd ab\n");
    assert_eq!(run("$vgNd").current_buffer().text(), "ab cd ab \n");
    let ed = run("0llllvgN");
    assert_eq!((ed.sel.anchor(), ed.sel.head()), (4, 3));
    let ed = run("$vhhhhhgn");
    assert_eq!((ed.sel.anchor(), ed.sel.head()), (13, 3));
    let ed = run("0Vgn");
    assert!(!ed.vim_lines);
    assert_eq!((ed.sel.anchor(), ed.sel.head()), (0, 4));
}

/// **Visual `gn` that wraps past the file's end lands on the match's
/// start**, the anchor staying where it was, so the selection runs back
/// to the match (measured against nvim).
#[test]
fn visual_gn_that_wraps_lands_on_the_match_start() {
    let run = |keys: &str| {
        let mut ed = typed_vim("foo one\nbar two\nfoo three\nlast line\n");
        keyed(&mut ed, "/foo⏎");
        keyed(&mut ed, keys);
        ed
    };
    let ed = run("G$vgn");
    assert_eq!((ed.sel.anchor(), ed.sel.head()), (34, 0));
    assert_eq!(run("G$vgnd").current_buffer().text(), "\n");
    assert_eq!(
        run("G$v2gnd").current_buffer().text(),
        "foo one\nbar two\n\n"
    );
    // Without a wrap, the end of the match.
    assert_eq!(
        run("0vgnd").current_buffer().text(),
        "foo one\nbar two\n three\nlast line\n"
    );
}

/// **`V` then `gn` goes charwise from where `V` was pressed** to the
/// match's last character, as nvim does.
#[test]
fn linewise_visual_gn_goes_charwise_from_where_v_was_pressed() {
    let run = |keys: &str| {
        let mut ed = typed_vim("foo one\nbar two\nfoo three\nlast line\n");
        keyed(&mut ed, "/three⏎");
        keyed(&mut ed, keys);
        ed
    };
    let ed = run("ggjVgn");
    assert!(ed.extend && !ed.vim_lines);
    assert_eq!((ed.sel.anchor(), ed.sel.head()), (12, 24));
    assert_eq!(
        run("ggjVgnd").current_buffer().text(),
        "foo one\nbar \nlast line\n"
    );
    assert_eq!(
        run("ggjVjgnd").current_buffer().text(),
        "foo one\nbar \nlast line\n"
    );
    // A match before the anchor: the cursor goes to its start.
    let mut ed = typed_vim("foo one\nbar two\nfoo three\nlast line\n");
    keyed(&mut ed, "/two⏎G0VgNd");
    assert_eq!(ed.current_buffer().text(), "foo one\nbar ast line\n");
}

/// **`gn` takes a match of no width**: `/^$` on an empty line selects its
/// line break, so `dgn` deletes the empty line, `cgn` writes there, and
/// `.` goes on to the next (measured against nvim).
#[test]
fn gn_takes_a_match_of_no_width() {
    let run = |text: &str, keys: &str| {
        let mut ed = typed_vim(text);
        keyed(&mut ed, keys);
        ed
    };
    let text = "alpha\n\nbeta\n\ngamma\n";
    assert_eq!(
        run(text, "/^$⏎dgn").current_buffer().text(),
        "alpha\nbeta\n\ngamma\n"
    );
    assert_eq!(
        run(text, "/^$⏎dgn.").current_buffer().text(),
        "alpha\nbeta\ngamma\n"
    );
    assert_eq!(
        run(text, "/^$⏎cgnX⎋").current_buffer().text(),
        "alpha\nXbeta\n\ngamma\n"
    );
    assert_eq!(
        run(text, "/^$⏎gnd").current_buffer().text(),
        "alpha\nbeta\n\ngamma\n"
    );
    // Grown from Visual, the selection ends on the line break before the match.
    assert_eq!(
        run(text, "/^$⏎vgnd").current_buffer().text(),
        "alpha\n\ngamma\n"
    );
    assert_eq!(
        run(text, "/^$⏎ggvgnd").current_buffer().text(),
        "\nbeta\n\ngamma\n"
    );
    // The empty line after the last line break is not a line to find.
    assert_eq!(run(text, "G/^$⏎").sel.head(), 6);
    assert_eq!(
        run(text, "/^$⏎v3gnd").current_buffer().text(),
        "alpha\n\ngamma\n"
    );
    // The file's last line break has no line after it: nothing to join.
    assert_eq!(
        run("alpha\n\nbeta\n\n", "/^$⏎Gdgn").current_buffer().text(),
        "alpha\n\nbeta\n\n"
    );
    // At a written line's end, the break joins the lines, and taken by `y`
    // it is put inside a line.
    let text = "alpha\nbeta\ngamma\n";
    assert_eq!(
        run(text, "/$⏎dgn").current_buffer().text(),
        "alphabeta\ngamma\n"
    );
    assert_eq!(
        run(text, "/$⏎ygnGP").current_buffer().text(),
        "alpha\nbeta\ngamm\na\n"
    );
    assert_eq!(
        run(text, "/$⏎vgnd").current_buffer().text(),
        "alph\ngamma\n"
    );
}

/// **`d/pat` made linewise by `:h exclusive-linewise` leaves the cursor
/// where the line's writing begins**, not in its old column.
#[test]
fn a_search_delete_made_linewise_lands_on_the_first_non_blank() {
    let run = |text: &str, keys: &str| {
        let mut ed = typed_vim(text);
        keyed(&mut ed, keys);
        (ed.current_buffer().text(), ed.sel.head())
    };
    let text = "  alpha beta\n  gamma delta\n  epsilon zeta\nend\n";
    assert_eq!(
        run(text, "j0d/^  epsilon⏎"),
        ("  alpha beta\n  epsilon zeta\nend\n".into(), 15)
    );
    assert_eq!(run(text, "j0ld/^end⏎"), ("  alpha beta\nend\n".into(), 13));
    assert_eq!(
        run(text, "/^end⏎ggj0ldn"),
        ("  alpha beta\nend\n".into(), 13)
    );
    // From past the indent it stays charwise.
    assert_eq!(run(text, "j0llld/^end⏎").0, "  alpha beta\n  g\nend\n");
}

/// **A vim search that finds nothing says it was not found**, for `/` and
/// for `n`: outside a table the whole file was searched, and the line after
/// the last line break, which vim's search leaves out, is no table.
#[test]
fn a_failed_vim_search_says_not_found() {
    let mut ed = typed_vim("天地玄黄\n宇宙洪荒\n");
    keyed(&mut ed, "/日月⏎");
    assert_eq!(ed.status(), say!("find.not-found", "日月"));
    keyed(&mut ed, "n");
    assert_eq!(ed.status(), say!("find.not-found", "日月"));
}

/// **vim's `gn` takes the match the cursor stands in or the next one**
/// (measured in nvim 0.12), from the line's matches found once: on the
/// last match or past several, at a count, and round from the last line.
#[test]
fn vims_gn_finds_the_match_at_or_after_the_cursor_on_its_line() {
    let text = "ox ab cd ab ef ab\nab end\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("/ab⏎$dgn", "ox ab cd ab ef \nab end\n", (1, 15)),
        ("/ab⏎0fedgn", "ox ab cd ab ef \nab end\n", (1, 15)),
        ("/ab⏎0fcdgn", "ox ab cd  ef ab\nab end\n", (1, 10)),
        ("/ab⏎0fc2gnd", "ox ab cd ab ef \nab end\n", (1, 15)),
        ("/ab⏎0fbdgn", "ox  cd ab ef ab\nab end\n", (1, 4)),
        ("/ab⏎j$dgn", "ox  cd ab ef ab\nab end\n", (1, 4)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        keyed(&mut ed, keys);
        let rope = ed.current_buffer().rope().clone();
        let line = rope.char_to_line(ed.sel.head());
        let cursor = (line + 1, ed.sel.head() - rope.line_to_char(line) + 1);
        assert_eq!(
            (ed.current_buffer().text().as_str(), cursor),
            (want, at),
            "{keys:?}"
        );
    }
}

/// **A count before vim's `/` or `?` goes to that match** (measured in
/// nvim), counted from the cursor and round the end of the file; `n`
/// afterwards goes one further.
#[test]
fn a_count_before_a_search_goes_to_that_match() {
    let text = "sun moon\nmoon sea\nsky moon\nmoon star moon\nend\n";
    let cases: &[(&str, (usize, usize))] = &[
        ("3/moon⏎", (3, 5)),
        ("G3?moon⏎", (3, 5)),
        ("3/moon⏎n", (4, 1)),
        ("7/moon⏎", (2, 1)),
        ("/moon⏎", (1, 5)),
    ];
    for &(keys, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, &format!("0{keys}"));
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **A count before vim's `*` or `#` goes that many matches on** (measured
/// in nvim), round the file's end.
#[test]
fn a_count_before_star_or_hash_goes_that_many_matches_on() {
    let text = "cat one\ncat two\nthe cat\ncat end\ncatnap\n";
    for (keys, at) in [
        ("2*", (3, 5)),
        ("3*", (4, 1)),
        ("4*", (1, 1)),
        ("2#", (3, 5)),
        ("5#", (4, 1)),
        ("3*n", (1, 1)),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **vim's `*` and `#` are jumps** (`:h jump-motions`): `C-o` comes back to
/// where they were pressed.
#[test]
fn vims_star_and_hash_are_jumps() {
    for keys in ["w*", "w#"] {
        let mut ed = typed_vim("one two three\nfour two\nfive two\n");
        feed_vim(&mut ed, keys);
        assert_ne!(vim_at(&ed), (1, 5), "{keys}");
        ed.on_key(Key::Ctrl('o'));
        assert_eq!(vim_at(&ed), (1, 5), "{keys}");
    }
}

/// **vim's `g*` and `g#` find the word inside other words, and operators
/// take all four of `*` `#` `g*` `g#`** (measured in nvim): `d2*` deletes
/// up to the second match of the whole word, `dg*` up to the word inside a
/// longer one, and `n` after them goes on with that word.
#[test]
fn star_motions_and_their_g_forms() {
    let mut ed = typed_vim("sun moon sunset\nmoon sun x\nsun end\n");
    feed_vim(&mut ed, "g*");
    assert_eq!(vim_at(&ed), (1, 10));
    let mut ed = typed_vim("sun moon sunset\nmoon sun x\nsun end\n");
    feed_vim(&mut ed, "g#");
    assert_eq!(vim_at(&ed), (3, 1));
    let mut ed = typed_vim("sun moon sunset\nmoon sun x\nsun end\n");
    feed_vim(&mut ed, "dg*");
    assert_eq!(ed.current_buffer().text(), "sunset\nmoon sun x\nsun end\n");
    let mut ed = typed_vim("sun moon sunset\nmoon sun x\nsun end\n");
    feed_vim(&mut ed, "d2*");
    assert_eq!(ed.current_buffer().text(), "sun end\n");
    let mut ed = typed_vim("sun moon sunset\nmoon sun x\nsun end\n");
    feed_vim(&mut ed, "d*n");
    assert_eq!(ed.current_buffer().text(), "sun x\nsun end\n");
    assert_eq!(vim_at(&ed), (2, 1));
}

/// **vim's Visual `g*` and `g#` grow the selection** (measured in nvim):
/// the cursor goes to the start of the word's match inside other words, the
/// mode stays Visual, so `d` and `y` take everything up to it, and `n`
/// after it goes on with the word.
#[test]
fn visual_g_star_and_g_hash_grow_the_selection() {
    let text = "sun moon sunset\nmoon sun x\n";
    for (keys, want, at) in [
        ("vg*⎋", text, (1, 10)),
        ("vg*d", "unset\nmoon sun x\n", (1, 1)),
        ("vg#d", "un x\n", (1, 1)),
        ("vg*⎋n", text, (2, 6)),
        ("wvg*y", text, (1, 5)),
        ("Vg*d", "moon sun x\n", (1, 10)),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **vim's `/` in Visual mode puts the cursor on the match's first
/// character** (measured in nvim), as it does in Normal mode: the
/// selection then ends there, so `d` keeps the rest of the match.
#[test]
fn a_visual_search_lands_on_the_match_start() {
    let mut ed = typed_vim("red fox jumps\nblue owl sings\ngrey cat naps\n");
    feed_vim(&mut ed, "wv/ow⏎d");
    assert_eq!(ed.current_buffer().text(), "red wl sings\ngrey cat naps\n");
    let mut ed = typed_vim("red fox jumps\nblue owl sings\ngrey cat naps\n");
    feed_vim(&mut ed, "wV/at⏎");
    assert_eq!(vim_at(&ed), (3, 7));
}

/// **vim's `*` and `#` on a block look for the block's text** (nvim's
/// `v_star-default`, measured): its pieces, joined by line breaks, become
/// the last search, the block ends, and the cursor goes from where it
/// stood as `n` would, `#` passing the block's own text over.
#[test]
fn star_and_hash_on_a_block_look_for_its_text() {
    let text = "oak elm ash\nelm oak\nash ash elm\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("wᵛll*x", "oak elm ash\nlm oak\nash ash elm\n", (2, 1)),
        ("wᵛ*x", "oak elm ash\nlm oak\nash ash elm\n", (2, 1)),
        ("wllᵛhh#x", "oak elm ash\nelm oak\nash ash lm\n", (3, 9)),
        ("jwᵛll2#x", "oak elm ash\nelm ak\nash ash elm\n", (2, 5)),
        ("wᵛll*nx", "oak elm ash\nelm oak\nash ash lm\n", (3, 9)),
        // Over two lines nothing matches, and the cursor stays.
        ("wᵛjl*x", "oak elm ash\nelm ok\nash ash elm\n", (2, 6)),
    ];
    for &(keys, after, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), after, "{keys}");
        assert_eq!(vim_at(&ed), at, "{keys}");
        assert!(ed.block.is_none() && !ed.extend, "{keys}");
    }
}

/// **vim's `*` goes to the only match there is** (measured in nvim): the
/// search wraps round to it, so the cursor lands on the word's start, and
/// from Visual mode on the selection's start with Visual mode ended.
#[test]
fn star_goes_to_the_only_match() {
    let mut ed = typed_vim("red fox jumps\nblue owl sings\ngrey cat naps\n");
    feed_vim(&mut ed, "wwll*");
    assert_eq!(vim_at(&ed), (1, 9));
    let mut ed = typed_vim("red fox jumps\nblue owl sings\ngrey cat naps\n");
    feed_vim(&mut ed, "wwlvl*d⎋");
    assert_eq!(
        ed.current_buffer().text(),
        "red fox jumps\nblue owl sings\ngrey cat naps\n"
    );
    assert_eq!(vim_at(&ed), (1, 10));
}

/// **vim's Visual `N` looks back from the cursor** (measured in nvim), which
/// stands on a match's first character, not from where the selection began.
#[test]
fn vims_visual_n_looks_back_from_the_cursor() {
    let mut ed = typed_vim("one cat\ntwo cat\ncat end\n");
    feed_vim(&mut ed, "/cat⏎vnN⎋");
    assert_eq!(vim_at(&ed), (1, 5));
    let mut ed = typed_vim("one cat\ntwo cat\ncat end\n");
    feed_vim(&mut ed, "?cat⏎ggvnn⎋");
    assert_eq!(vim_at(&ed), (2, 5));
}

/// **vim's Visual `*` and `#` look for what is selected** (nvim's default
/// `v_*`), one character or a blank as well, not the word under the cursor.
#[test]
fn vims_visual_star_looks_for_one_selected_character() {
    let mut ed = typed_vim("ten to tent t\n");
    feed_vim(&mut ed, "v*");
    assert_eq!(vim_at(&ed), (1, 5));
    let mut ed = typed_vim("a  b a b\n");
    feed_vim(&mut ed, "lv*");
    assert_eq!(vim_at(&ed), (1, 3));
    let mut ed = typed_vim("ten to tent t\n");
    feed_vim(&mut ed, "$v#");
    assert_eq!(vim_at(&ed), (1, 11));
}

/// **vim's Visual `*` over several lines** (nvim's `v_*`): the lines are
/// looked for joined, without the last one's own break, so `xyz` and the
/// empty line after it look for `xyz` at a line's end. Text on both sides
/// of a break is not looked for, and Visual ends where the cursor stood,
/// as it does on an empty line with nothing to look for.
#[test]
fn vims_visual_star_over_lines_looks_for_the_line_end() {
    for keys in ["vj$*", "vj*", "vj$#"] {
        let mut ed = typed_vim("xyz\n\nxyz\nxyzw\n");
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), (3, 1), "{keys}");
        assert!(!ed.extend, "{keys}");
    }
    let mut ed = typed_vim("xyz\n\nxyz\nxyzw\n");
    feed_vim(&mut ed, "vj$*n");
    assert_eq!(vim_at(&ed), (1, 1));
    let mut ed = typed_vim("xyz\n\nxyz\n");
    feed_vim(&mut ed, "jv*");
    assert_eq!(vim_at(&ed), (2, 1));
    assert!(!ed.extend);
    let mut ed = typed_vim("xyz\nuvw\nxyz\nuvw\n");
    feed_vim(&mut ed, "vjl*");
    assert_eq!(vim_at(&ed), (2, 2));
    assert!(!ed.extend);
    // `V` ends too, so `x` after it takes a character, not the line.
    for keys in ["V*x", "Vj*x"] {
        let mut ed = typed_vim("xyz\n\nxyz\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), "xyz\n\nyz\n", "{keys}");
    }
}

/// **vim's `#` and `g#` make the search go backward** (measured in nvim):
/// `n` after them goes back and `N` on, and `*` forward again.
#[test]
fn vims_hash_makes_n_search_backward() {
    for (keys, want) in [
        ("3G#N", (3, 1)),
        ("3G#n", (1, 1)),
        ("3GV#N", (3, 1)),
        ("3Gg#n", (1, 1)),
        ("3G#*N", (2, 1)),
        ("2G*n", (1, 1)),
    ] {
        let mut ed = typed_vim("mint\nmint\nmint\nzz\n");
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), want, "{keys}");
    }
}

/// **vim's `n` after `*` and `#` searches from the cursor**: once the
/// cursor has left the match it was put on, `n` and `N` go to the next one
/// past where it stands, wrapping, and each is a jump `''` comes back from
/// (measured in nvim).
#[test]
fn vims_n_after_star_searches_from_the_cursor() {
    for (keys, want) in [
        ("3G*ggn", (2, 1)),
        ("3G*Gn", (1, 1)),
        ("3G*ggN", (5, 1)),
        ("3G#ggn", (5, 1)),
        ("3G#Gn", (4, 1)),
        ("3G#3Gn", (2, 1)),
        ("3G*lN", (4, 1)),
        ("3G*n", (5, 1)),
        ("3G*n''", (4, 1)),
        ("3G#n''", (2, 1)),
    ] {
        let mut ed = typed_vim("foo a\nfoo b\nfoo c\nfoo d\nfoo e\n");
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), want, "{keys}");
    }
}

/// **vim's Visual `n` after `*` grows the selection to the match**, as
/// after `/` (measured in nvim): `*`, `v`, `n`, `d` takes both words.
#[test]
fn vims_visual_n_after_star_grows_the_selection() {
    for (keys, want, text) in [
        ("3G*vnd", (4, 1), "foo a\nfoo b\nfoo c\noo e\n"),
        ("3G*vNd", (3, 1), "foo a\nfoo b\noo d\nfoo e\n"),
        ("3G*Vnd", (3, 1), "foo a\nfoo b\nfoo c\n"),
        ("3G*ggvnd", (1, 1), "oo b\nfoo c\nfoo d\nfoo e\n"),
    ] {
        let mut ed = typed_vim("foo a\nfoo b\nfoo c\nfoo d\nfoo e\n");
        feed_vim(&mut ed, keys);
        assert_eq!(
            (vim_at(&ed), ed.current_buffer().rope().to_string().as_str()),
            (want, text),
            "{keys}"
        );
    }
}

/// #1118. **`/` and `n` light the other hits on the page while they count
/// them**, under both keymaps: the one the caret stands in is the
/// selection's, the rest come back from `search_hits_in`; an edit, or the
/// caret leaving the hit, puts them out with the count.
#[test]
fn slash_and_n_light_the_other_hits_while_they_count() {
    for keymap in [":keymap helix", ":keymap vim"] {
        let mut ed = typed("甲乙 甲\n乙乙\n");
        ed.execute(keymap).unwrap();
        let page = [(0, ed.current_buffer().rope().len_chars())];
        assert!(
            ed.search_hits_in(&page).is_empty(),
            "{keymap}: no search yet"
        );
        for key in [Key::Char('/'), Key::Char('乙'), Key::Enter] {
            ed.on_key(key);
        }
        assert_eq!(ed.search_index(), Some((1, 3)), "{keymap}");
        assert_eq!(ed.search_hits_in(&page), vec![(5, 6), (6, 7)], "{keymap}");
        ed.on_key(Key::Char('n'));
        assert_eq!(ed.search_index(), Some((2, 3)), "{keymap}");
        assert_eq!(ed.search_hits_in(&page), vec![(1, 2), (6, 7)], "{keymap}");
        // Only the lines the page draws are read.
        assert_eq!(ed.search_hits_in(&[(0, 4)]), vec![(1, 2)], "{keymap}");
        ed.on_key(Key::Char('N'));
        assert_eq!(ed.search_hits_in(&page), vec![(5, 6), (6, 7)], "{keymap}");
        // Leaving the hit puts them out.
        ed.on_key(Key::Char('j'));
        assert_eq!(ed.search_index(), None, "{keymap}");
        assert!(ed.search_hits_in(&page).is_empty(), "{keymap}: moved off");
        // So does an edit, with the caret still on a hit.
        ed.on_key(Key::Char('k'));
        ed.on_key(Key::Char('n'));
        assert!(!ed.search_hits_in(&page).is_empty(), "{keymap}");
        ed.execute(":%s/甲/丙/g").unwrap();
        assert!(ed.search_hits_in(&page).is_empty(), "{keymap}: edited");
    }
}
