//! Registers, yanks and puts, the clipboard, and macros.

use super::*;

#[test]
fn named_registers_keep_more_than_one_thing() {
    let mut ed = typed("甲乙丙");
    press(&mut ed, "gg");
    press(&mut ed, "\"a"); // into register a…
    press(&mut ed, "vy");
    press(&mut ed, "gg2l");
    press(&mut ed, "vy"); // …and 丙 into the unnamed one
    press(&mut ed, "%");
    press(&mut ed, "\"aR"); // put register a over the lot
    assert_eq!(ed.current_buffer().text(), "甲");
}

#[test]
fn cutting_yanks_so_text_can_be_moved() {
    let mut ed = typed("甲乙丙");
    press(&mut ed, "ggvd"); // cut 甲 — 小寫的那一個進寄存器
    assert_eq!(ed.current_buffer().text(), "乙丙");
    press(&mut ed, "glp"); // and put it at the end
    assert_eq!(ed.current_buffer().text(), "乙丙甲");
}

/// **`d`/`c` 進寄存器，`A-d`/`A-c` 不進**——逐鍵同 helix（#405）。
///
/// `D` 這一族先與 vim、helix 保持一致，自己的設定以後再考慮——先保證使用者願意用
/// yumete。多選區也正好要 `C` 這個鍵（helix 的 `copy_selection_on_next_line`）。
/// 「`d` 剪切會污染寄存器」那一派（#492）由風味的 `delete_keeps_register` 給。
#[test]
fn the_small_letters_spend_the_register_and_the_alt_pair_does_not() {
    // `d` 進寄存器，同 helix。
    let mut ed = typed("甲乙丙");
    press(&mut ed, "ggy"); // 甲 進寄存器
    press(&mut ed, "ld"); // 乙 出去，把 甲 頂掉了
    assert_eq!(ed.current_buffer().text(), "甲丙");
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丙乙", "d 花掉了寄存器");

    // `c` 進寄存器，`A-c` 不進。
    let mut ed = typed("甲乙丙");
    press(&mut ed, "ggy");
    press(&mut ed, "lc");
    assert_eq!(ed.mode(), Mode::Insert, "{}", ed.status());
    ed.on_key(Key::Char('丁'));
    ed.on_key(Key::Esc);
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丁丙乙", "c 花掉了寄存器");

    let mut ed = typed("甲乙丙");
    press(&mut ed, "ggy");
    press(&mut ed, "l");
    ed.on_key(Key::Alt('c'));
    assert_eq!(ed.mode(), Mode::Insert, "{}", ed.status());
    ed.on_key(Key::Char('丁'));
    ed.on_key(Key::Esc);
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丁丙甲", "A-c 没動寄存器");

    // 數字對四個鍵都算數。
    let mut ed = typed("甲乙丙丁");
    press(&mut ed, "gg2");
    ed.on_key(Key::Alt('d'));
    assert_eq!(ed.current_buffer().text(), "丙丁");
    let mut ed = typed("甲乙丙丁");
    press(&mut ed, "gg2d");
    assert_eq!(ed.current_buffer().text(), "丙丁");
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "丙丁甲乙");
}

/// helix 的 `A-d`/`A-c` 在（#405），而 `D` 和 helix 一樣不綁——風味關着的時候
/// （`d_to_line_end` 是 basic 的一項）。
#[test]
fn the_alt_pair_is_back_and_the_capital_d_stays_unbound() {
    let mut ed = typed("甲乙丙");
    press(&mut ed, "ggy");
    press(&mut ed, "l");
    ed.on_key(Key::Alt('d'));
    assert_eq!(ed.current_buffer().text(), "甲丙", "A-d 刪掉了 乙");
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丙甲", "而寄存器裏還是 甲");

    // 原生鍵位下 `D` 空着，同 helix 頂層——而且**一句話都不說**：這一類提示是多
    // 餘的，它假設了使用者的意圖。
    let mut ed = typed("甲乙丙");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    press(&mut ed, "ggl");
    press(&mut ed, "D");
    assert_eq!(ed.current_buffer().text(), "甲乙丙", "什麼都没動");
    assert_eq!(ed.status(), "", "也什麼都没說");
}

#[test]
fn a_macro_records_and_replays() {
    let mut ed = typed("一二三四五六");
    press(&mut ed, "gg");
    // Warning: **`Q` records, `q` replays** — Helix's way round (#404).
    press(&mut ed, "Q"); // record: replace one character, step on
    press(&mut ed, "r");
    ed.on_key(Key::Char('〇'));
    press(&mut ed, "l");
    press(&mut ed, "Q"); // stop
    assert_eq!(ed.current_buffer().text(), "〇二三四五六");

    press(&mut ed, "q");
    assert_eq!(ed.current_buffer().text(), "〇〇三四五六");
    press(&mut ed, "3q"); // a count replays it that many times
    assert_eq!(ed.current_buffer().text(), "〇〇〇〇〇六");
}

#[test]
fn replace_swaps_the_selection_for_the_register() {
    let mut ed = typed("甲乙丙");
    press(&mut ed, "v"); // select 甲
    press(&mut ed, "y"); // yank it
    press(&mut ed, "%R"); // replace the whole buffer with the register
    assert_eq!(ed.current_buffer().text(), "甲");
}

#[test]
fn a_macro_keeps_the_key_a_sequence_was_waiting_for() {
    // `Q` ends a recording — but a `Q` that `f` is waiting for is an
    // operand. Dropping it would leave the macro as a bare `f`, which on
    // replay swallows whatever comes next — enough to delete a buffer. The
    // hazard is about the *ending* key, whichever letter that is.
    let mut ed = typed("aQb\ncQd\n");
    ed.goto_line(1);
    press(&mut ed, "Q");
    press(&mut ed, "fQ");
    press(&mut ed, "x");
    press(&mut ed, "Q");
    assert_eq!(
        ed.recorded_keys_for_test(),
        "fQx",
        "the `Q` of `fQ` is kept"
    );

    ed.goto_line(2);
    press(&mut ed, "q");
    assert_eq!(
        ed.current_buffer().text(),
        "aQb\ncQd\n",
        "replay finds Q and selects the line, changing nothing"
    );
}

#[test]
fn what_was_cut_three_edits_ago_is_still_reachable() {
    // If every yank and every delete overwrote one register, "where did
    // that paragraph go" would have no answer.
    let mut ed = typed("甲一\n乙二\n丙三\n");
    ed.goto_line(1);
    press(&mut ed, "xd");
    ed.goto_line(1);
    press(&mut ed, "xd");
    assert_eq!(ed.current_buffer().text(), "丙三\n");

    // Both are still there, newest first, and the named ones after them.
    ed.goto_line(1);
    press(&mut ed, "x");
    press(&mut ed, "\"ay");
    let menu = ed.paste_menu();
    assert_eq!(menu[0].1, "乙二\n", "the last thing cut");
    assert_eq!(menu[1].1, "甲一\n", "and the one before it");
    assert_eq!(menu[2].0, "\"a", "then the named registers");
    assert_eq!(menu[2].1, "丙三\n");

    // `Space \"` offers them, with the system clipboard first — the only
    // one the core cannot read for itself.
    type_keys(&mut ed, " \"");
    assert_eq!(ed.mode(), Mode::Picker);
    let shown = ed.picker().unwrap().matches();
    assert!(shown[0].label().contains("系統剪貼板"));
    assert!(shown[1].label().contains("乙二"));

    // Choosing one pastes it, without disturbing the ring's order.
    ed.on_key(Key::Down);
    ed.on_key(Key::Enter);
    assert_eq!(ed.mode(), Mode::Normal);
    assert!(
        ed.current_buffer().text().contains("乙二"),
        "{}",
        ed.current_buffer().text()
    );

    // Taking the same thing twice does not fill the list with it: `yy` is
    // one thing you took, not two.
    ed.goto_line(1);
    press(&mut ed, "y");
    let before = ed.paste_menu().len();
    press(&mut ed, "y");
    assert_eq!(ed.paste_menu().len(), before);
}

/// **粘貼面板右邊那半扇：系統剪貼板也畫得出來**。
///
/// 只有前端讀得了系統剪貼板，所以核心開面板的時候立一面旗，前端讀一次交回來。
/// 一扇一次——讀一次是一個 `pbpaste` 行程，綁在方向鍵上就是把副作用綁在走路上。
///
/// Warning: **`--shot` 驗不了這一條**：那一支畫一幀就走，從來不進循環（它自己會
/// 說這句話），而旗是循環裏收的。所以驗在這裏。
#[test]
fn the_paste_panel_can_show_what_is_on_the_system_clipboard() {
    let mut ed = typed("那年冬天\n");
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('"'));
    assert!(ed.take_clipboard_peek(), "開面板就問一次");
    assert!(!ed.take_clipboard_peek(), "問過就不再問——一扇一次");

    // 還没答上來：那一格空着，不猜。
    assert_eq!(ed.picker_preview(8), None, "没答之前不畫");

    ed.set_clipboard_seen(Some("剪貼板第一行\n還有第二行\n".to_string()));
    let (name, lines) = ed.picker_preview(8).expect("畫得出來了");
    assert_eq!(
        name,
        say!("register.system-clipboard"),
        "標題是那一條自己的名字"
    );
    assert_eq!(lines, ["剪貼板第一行", "還有第二行"], "多行的全在");

    // 讀不着（別的平臺、没有 pbpaste）就照舊空着，不是一句錯話。
    ed.set_clipboard_seen(None);
    assert_eq!(ed.picker_preview(8), None);
    ed.set_clipboard_seen(Some(String::new()));
    assert_eq!(ed.picker_preview(8), None, "空的也算没有");
}

#[test]
fn space_y_copies_every_selection_and_space_capital_y_the_main_one() {
    // helix's `yank_to_clipboard` and `yank_main_selection_to_clipboard`:
    // every selection, one to a line, or the primary alone.
    let mut ed = typed("那年\n冬天\n");
    press(&mut ed, "ggvlC");
    type_keys(&mut ed, " y");
    assert_eq!(ed.take_clipboard_request().as_deref(), Some("那年\n冬天"));
    type_keys(&mut ed, " Y");
    assert_eq!(
        ed.take_clipboard_request().as_deref(),
        Some("冬天"),
        "the copy made last is primary"
    );
}

#[test]
fn the_system_clipboard_goes_both_ways() {
    let mut ed = typed("那年冬天");
    press(&mut ed, "ggvl");
    // `Space y`, or `:clipboard-yank`.
    type_keys(&mut ed, " y");
    assert_eq!(ed.take_clipboard_request().as_deref(), Some("那年"));
    ed.execute(":clipboard-yank").unwrap();
    assert_eq!(ed.take_clipboard_request().as_deref(), Some("那年"));

    // Reading needs the platform, so the core asks and the front end
    // answers — the same shape the IME's requests use.
    type_keys(&mut ed, " p");
    assert_eq!(
        ed.take_clipboard_read(),
        Some(crate::editor::Pasting::AsIs { after: true })
    );
    assert_eq!(ed.take_clipboard_read(), None, "asked once");
    press(&mut ed, "gg");
    ed.provide_clipboard("外面的字", crate::editor::Pasting::AsIs { after: true });
    assert!(ed.current_buffer().text().contains("外面的字"));
}

#[test]
fn a_paste_from_outside_is_writing_not_keystrokes() {
    // Without bracketed paste a paste is a stream of keys, and in Normal
    // mode every character of the pasted paragraph runs as a command.
    let mut ed = typed("甲乙丙");
    press(&mut ed, "gg");
    ed.paste_text("那年冬天");
    assert_eq!(ed.current_buffer().text(), "那年冬天乙丙");
    // It replaces the selection, which is what pasting over something a
    // writer has just picked out means.
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "甲乙丙");

    // In Insert it lands at the caret like anything typed.
    let mut ed = typed("甲乙丙");
    press(&mut ed, "gg");
    ed.on_key(Key::Char('i'));
    ed.paste_text("那年");
    assert_eq!(ed.current_buffer().text(), "那年甲乙丙");

    // …and into a prompt it is text, minus the newline that would submit
    // it half-typed.
    let mut ed = typed("甲乙丙");
    ed.on_key(Key::Char('/'));
    ed.paste_text("那年\n冬天");
    assert_eq!(ed.prompt(), Some(("/", "那年冬天")));
}

#[test]
fn space_y_hands_the_selection_to_the_front_end() {
    let mut ed = typed("春江潮水");
    press(&mut ed, "ggvl");
    type_keys(&mut ed, " y");
    assert_eq!(ed.take_clipboard_request().as_deref(), Some("春江"));
    assert_eq!(ed.take_clipboard_request(), None, "taken once only");
}

#[test]
fn yank_and_paste_duplicate_the_selection() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "abc");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g')); // cursor at 0

    // Select "ab" (v + l), yank it, then paste after → "ababc".
    ed.on_key(Key::Char('v'));
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.selection(), (0, 2));
    ed.on_key(Key::Char('y'));
    ed.on_key(Key::Char('p'));
    assert_eq!(ed.current_buffer().text(), "ababc");
}

#[test]
fn whole_lines_are_pasted_as_whole_lines() {
    // `xy`, move, `p` is how a paragraph is moved; pasting the copied line
    // *into* another line cuts that line in two.
    let mut ed = typed("一二三\n四五六\n");
    type_keys(&mut ed, "ggxy");
    type_keys(&mut ed, "jlp");
    assert_eq!(ed.current_buffer().text(), "一二三\n四五六\n一二三\n");
}

/// **A count that writes has a ceiling, and says when it hits one** (#318).
///
/// Uncapped, `1000000p` is a million pastes: 1.78 s for two hundred thousand
/// of them, a buffer grown to forty-one million characters, and no way to see
/// it coming. A motion may have the million — it walks off the end and stops.
#[test]
fn a_paste_asked_for_a_million_stops_at_the_ceiling() {
    let mut ed = typed("雪\n");
    press(&mut ed, "xy");
    let before = ed.current_buffer().char_count();
    let started = std::time::Instant::now();
    press(&mut ed, "1000000p");
    let grew = ed.current_buffer().char_count() - before;
    assert_eq!(
        grew,
        2 * Editor::WRITING_MAX,
        "ten thousand pastes, no more"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "and it came back: {:?}",
        started.elapsed()
    );
    assert_eq!(
        ed.status,
        say!("count.writing-ceiling", Editor::WRITING_MAX),
        "the clipped count is not a silent one"
    );
}

/// **A macro answers to the ceiling too** (#318).
/// **`10q` 和 `1q` 按同樣多下 `u`**（#323）。
///
/// 數目是一條命令——`100p` 一下撤得掉，一個改動的巨集放十遍也一樣，不是十一下。
/// 巨集**裏面**每一條命令照舊各算一步（vim 也是這樣），算一步的是「放了幾遍」。
#[test]
fn a_count_on_a_macro_is_one_command_like_any_other_count() {
    let lines: String = (1..=12).map(|n| format!("line {n}\n")).collect();
    let mut ed = typed(&lines);
    // 錄一個「行首插一個 `!`、往下一行」的巨集。
    press(&mut ed, "QA!");
    ed.on_key(Key::Esc);
    press(&mut ed, "jQ");
    let after_recording = ed.current_buffer().rope().to_string();
    assert_eq!(
        after_recording.matches('!').count(),
        1,
        "錄的時候自己也做了一遍"
    );

    press(&mut ed, "10q");
    assert_eq!(
        ed.current_buffer().rope().to_string().matches('!').count(),
        11,
        "放了十遍"
    );

    // 一下 `u` 把那十遍整個撤掉，錄的時候那一遍還在。
    ed.on_key(Key::Char('u'));
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        after_recording,
        "一下撤完十遍"
    );
}

#[test]
fn a_macro_asked_for_a_million_stops_at_the_ceiling() {
    let mut ed = typed("雪\n");
    press(&mut ed, "Qxy"); // Warning: `Q` records, `q` replays (#404)
    press(&mut ed, "Q"); // stop
    press(&mut ed, "1000000q");
    assert_eq!(
        ed.status,
        say!("count.writing-ceiling", Editor::WRITING_MAX),
        "a macro may write, so its count is a writing count"
    );
}

/// **A macro round that changed nothing does not get another** (#318).
///
/// Costly on purpose: `%y` copies the whole buffer, and lands in the same
/// place every time. The second round proves there is nothing left to do; the
/// remaining 9998 would each copy a million characters again — thirty seconds.
#[test]
fn a_macro_that_moves_nothing_stops_replaying() {
    let dir = tmp().join(format!("yumete-macro-count-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("big.txt");
    std::fs::write(&path, format!("{}\n", "雪".repeat(1_000_000))).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    press(&mut ed, "Q%y");
    press(&mut ed, "Q"); // Warning: `Q` records, `q` replays (#404)
    let started = std::time::Instant::now();
    press(&mut ed, "10000q"); // exactly the ceiling: nothing is clipped here
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "two rounds, not ten thousand: {:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **vim 鍵位下 `q` 錄、`Q` 播，`~` 按完往前走**。
///
/// 這個倉跟的是 helix 的規矩（`Q` 錄、`q` 播）。一個 vim 的手按 `q` 本來是「開始
/// 錄」，在 helix 那一套下會當場把上一個巨集放一遍——倉裏自己寫過「一對調換了的
/// 鍵是最壞的一種分歧」，那句話說的正是這個。
#[test]
fn vim_keys_record_with_q_and_the_tilde_walks_on() {
    // `~~~` 在 vim 裏換三個字母，不是三下都換同一個。
    let mut ed = typed("alpha\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg~~~");
    assert_eq!(ed.current_buffer().text(), "ALPha\n");
    // helix 鍵位下不走（它作用在整個選區上）。
    let mut ed = typed("alpha\n");
    press(&mut ed, "gg~~~");
    assert_eq!(ed.current_buffer().text(), "Alpha\n");
    // 行尾不許走出去。
    let mut ed = typed("ab\ncd\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg~~~~");
    assert_eq!(ed.current_buffer().text(), "AB\ncd\n", "不跨行");

    // `q` 等一個寄存器字母再開始錄，再按一下 `q` 停——vim 的拼法（`qa` 的 `a` 是
    // 寄存器，不進插入模式）。
    let mut ed = typed("甲\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggq");
    assert!(ed.recording.is_none(), "q 先等一個字母");
    press(&mut ed, "a");
    assert!(ed.recording.is_some(), "qa 開始錄");
    assert_eq!(ed.mode(), Mode::Normal, "a 是寄存器，不是插入");
    press(&mut ed, "q");
    assert!(ed.recording.is_none(), "再按一下停");
}

/// **Insert 裏的 `C-r`（插寄存器）和 `C-k`（刪到行尾）**（§5.17 第五條）。
#[test]
fn insert_can_paste_a_register_and_kill_to_the_line_end() {
    // 先複製一個詞，再在別處插入模式裏把它放下來。
    let mut ed = typed("阿寧\n他說：\n");
    press(&mut ed, "gg");
    press(&mut ed, "vly"); // 複製「阿寧」
    ed.goto_line(2);
    press(&mut ed, "gl");
    press(&mut ed, "a"); // 進插入，落在行尾
    ed.on_key(Key::Ctrl('r'));
    ed.on_key(Key::Char('"'));
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "阿寧\n他說：阿寧\n",
        "{:?}",
        ed.current_buffer().text()
    );

    // Warning: **一個撤銷點**，不是兩個——這正是這個鍵存在的理由。
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "阿寧\n他說：\n");

    // `C-r` 後面按了別的鍵：什麼都不插，而且**不退出插入模式**。
    let mut ed = typed("甲\n");
    press(&mut ed, "ggi");
    ed.on_key(Key::Ctrl('r'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Insert, "還在插入模式：{}", ed.status());
    assert!(!ed.status().is_empty(), "要說一句");

    // `C-k` 刪到行尾。
    let mut ed = typed("那年冬天，雪下得早。\n");
    press(&mut ed, "gg");
    press(&mut ed, "4li"); // 停在「，」上，進插入
    ed.on_key(Key::Ctrl('k'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "那年冬天\n");

    // At the line's end it pulls the next line up, as helix's
    // `kill_to_line_end` does.
    let mut ed = typed("甲\n乙\n");
    press(&mut ed, "gg");
    press(&mut ed, "a");
    ed.on_key(Key::Ctrl('k'));
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "甲乙\n",
        "the next line pulled up"
    );
}

/// **`"` 那張表列的是格子裏裝着什麼，不是「a–z 哪一個」**（照 helix）。
///
/// 右邊那一列不寫說明——說明回答不了「a 是什麼」。存過東西的格子各佔一行、右邊印
/// 它存着的那段字，空的不列，`#` 排在最後——它不是格子，所以它是這張表上唯一一行
/// 說明。
#[test]
fn the_register_panel_shows_what_each_one_holds() {
    let mut ed = typed("這一段是要複製到 a 裏去的，它有點長，長到面板放不下要截斷\n短的一段\n");
    // 一個都没存過：只有 `#` 那一行。
    press(&mut ed, "\"");
    let Hint::Keys(title, keys) = ed.hint() else {
        panic!("按了 \" 那張表没出來：{:?}", ed.hint())
    };
    assert_eq!(title, "寄存器·剪貼板");
    assert_eq!(keys.len(), 1, "一個格子都没存過，表上只該有 # ：{keys:?}");
    assert_eq!(keys[0].0, "#");
    assert_eq!(keys[0].1, say!("hint.register.hash"));
    ed.on_key(Key::Esc);

    // 整行存進 a，第二行存進 k。
    press(&mut ed, "x\"ayjx\"ky\"");
    let Hint::Keys(_, keys) = ed.hint() else {
        panic!("按了 \" 那張表没出來：{:?}", ed.hint())
    };
    let rows: Vec<(&str, &str)> = keys
        .iter()
        .map(|(k, what)| (k.as_ref(), what.as_str()))
        .collect();
    assert_eq!(rows.len(), 3, "a、k，然後 #：{rows:?}");
    assert_eq!(rows[0].0, "a");
    assert_eq!(rows[1].0, "k");
    assert_eq!(
        rows[2],
        ("#", say!("hint.register.hash").as_str()),
        "# 排在最後，而且是一句說明"
    );
    // 二十四格（十二個漢字）就截，截的那一頭補一個 `…`，`…` 自己也算在裏面。
    assert_eq!(rows[0].1, "這一段是要複製到 a 裏去…");
    assert!(
        yumete_cjk::str_width(rows[0].1) <= 24,
        "一行最多二十四格：{:?} 寬 {}",
        rows[0].1,
        yumete_cjk::str_width(rows[0].1)
    );
    // 放得下的原樣印出來，不補 `…`。
    assert_eq!(rows[1].1, "短的一段");
}

/// **A yank is lit for a moment** (`[editor] yank_flash`, nvim's
/// `vim.hl.on_yank`): what was copied, until the moment is up or the text
/// changes; several cursors light together; a macro's replay does not.
#[test]
fn a_yank_lights_what_it_copied() {
    let mut ed = typed_vim("alpha beta\ngamma\n");
    assert!(ed.yank_flash().is_empty(), "nothing yet");
    press(&mut ed, "yy");
    assert_eq!(ed.yank_flash(), vec![(0, 11)], "the line and its break");
    assert!(ed
        .yank_flash_due_in()
        .is_some_and(|d| d <= super::edits::YANK_FLASH));
    press(&mut ed, "x");
    assert!(ed.yank_flash().is_empty(), "an edit puts it out");

    // Several cursors, one round.
    let mut ed = typed("alpha\nbeta\n");
    press(&mut ed, "ggCy");
    assert_eq!(
        ed.yank_flash().len(),
        2,
        "both cursors: {:?}",
        ed.yank_flash()
    );

    // The moment passes; a replayed yank lights nothing.
    let mut ed = typed_vim("alpha\nbeta\n");
    press(&mut ed, "qayyq");
    std::thread::sleep(super::edits::YANK_FLASH + std::time::Duration::from_millis(20));
    assert!(ed.yank_flash().is_empty(), "out on time");
    ed.yank_flash_tick();
    assert_eq!(
        ed.yank_flash_due_in(),
        None,
        "and the loop stops waking for it"
    );
    press(&mut ed, "j@a");
    assert!(ed.yank_flash().is_empty(), "not while a macro plays");
}

/// **N 段剪下來，N 段貼回去，逐字節還原**。
///
/// 寄存器是一串值，不是一個字串：`edit_each` 逐段 `store`，一個字串的話三段剪下來只
/// 剩一份活着，`P` 把同一截貼到每一段上——「甲一行…／乙**一**行…／丙**一**行…」。乙
/// 和丙那兩截除了撤銷棧之外哪兒都没有，而結果讀起來像通順的句子，所以什麽都不提醒
/// 寫的人。
///
/// 拿真 helix 對過：同一串鍵在那裏逐字節還原。
#[test]
fn cutting_at_many_cursors_and_putting_it_back_restores_every_piece() {
    let was = "甲一行寫了很多字。\n乙二行也寫了些。\n丙三行最後收尾。\n";
    let mut ed = typed(was);
    press(&mut ed, "gg");
    // `w` 選一個詞，`C` 把光標複製到下一行，兩下＝三段。
    press(&mut ed, "wCC");
    press(&mut ed, "d");
    // 這一支的分詞器没有詞典（`typed` 配的是按字類切的那一個），所以 `w` 取的是一
    // 個字；取幾個字不是這一格要驗的事，三段各剪掉自己那一個纔是。
    let cut = ed.current_buffer().rope().to_string();
    assert_eq!(
        cut, "甲行寫了很多字。\n乙行也寫了些。\n丙行最後收尾。\n",
        "三段都剪掉了"
    );
    // `;` 把每一段收成一點（不是只留主選區），`P` 各貼各的。
    press(&mut ed, ";P");
    assert_eq!(ed.current_buffer().rope().to_string(), was, "逐字還原");
}

/// **N 段複製，N 段貼回去**（`d` 那一條的另一半）。
///
/// `y` 逐段做：`self.span()` 只問主選區的話，三段複製拿回來的是同一截，`P` 把它貼
/// 到每一段上——「甲**三**一行…／乙**三**二行…／丙三三行…」，兩段對不上而讀起來不像
/// 壞的。拿真 helix 對過：那裏三段各貼各的。
#[test]
fn copying_at_many_cursors_puts_each_piece_at_its_own_cursor() {
    let mut ed = typed("甲一行寫了很多字。\n乙二行也寫了些。\n丙三行最後收尾。\n");
    press(&mut ed, "gg");
    press(&mut ed, "wCC");
    press(&mut ed, "y");
    press(&mut ed, ";P");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "甲一一行寫了很多字。\n乙二二行也寫了些。\n丙三三行最後收尾。\n",
        "三段各貼自己那一截"
    );
}

/// **`extend` 和 `V` 那一格每一段都要看得見**（同 `pending`／`count`／模式）。
///
/// 兩格漏了的話，病得不一樣：
///
/// - `vim_lines` 說的是「這一段選的是整行」，第一趟的 `extend_to_line_bounds` 會把它花掉，
///   後面幾段於是按字符那一路走。
/// - `extend` 漏掉**改的是鍵的意思**：vim 鍵位下 `d` 在可視模式裏當場剪，出了可視模式就
///   變成一個等移動的算符。而剪完那一下編輯器自己就出了可視模式——於是第二段起那一鍵
///   只是立了個算符，什麽都没剪，`Vd` 三段只有一段走。
#[test]
fn a_linewise_visual_cut_takes_whole_lines_at_every_cursor() {
    let mut ed = typed("一行\n二行\n三行\n四行\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    press(&mut ed, "ggjj");
    // Warning: **vim 鍵位下造第二段只有 `A-C` 這一條路**：`C` 在那一端是 `c$`、`s` 是換
    // 一個字，兩個都被別名搶走了，只有往上加一段的 `A-C` 到得了多選區那一支。
    ed.on_key(Key::Alt('C'));
    ed.on_key(Key::Alt('C'));
    assert_eq!(ed.sel.len(), 3, "第三、二、一行各一段");
    press(&mut ed, "V");
    press(&mut ed, "d");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "四行\n",
        "三段各拿走自己那一整行"
    );
}

/// **名字叫得出的格子也是一段一份**（`y`／`d` 那一條的最後一塊）。
///
/// `"a` 那幾格存的也是一串值，不是一個字串：否則 N 段各 `store` 一次，**後一段蓋掉
/// 前一段**——逐段編輯從後往前跑，剩下的是文檔上最前面那一截，三段貼出來是「甲一行
/// …／乙**一**行…／丙**一**行…」。helix 的寄存器無論有没有名字都是一串值。
#[test]
fn a_named_register_keeps_a_piece_for_every_cursor() {
    let was = "甲一行寫了很多字。\n乙二行也寫了些。\n丙三行最後收尾。\n";
    let mut ed = typed(was);
    press(&mut ed, "gg");
    press(&mut ed, "wCC");
    // `"a` 指定格子，`d` 剪進去。
    press(&mut ed, "\"ad");
    press(&mut ed, ";\"aP");
    assert_eq!(ed.current_buffer().rope().to_string(), was, "逐字還原");
}

/// **`"_` keeps nothing, `"+` is the system clipboard**, as in helix and vim:
/// `"_d` does not fill a register `_`, and `"+y` leaves the editor.
#[test]
fn the_black_hole_and_clipboard_registers_mean_what_they_mean_elsewhere() {
    let mut ed = typed("alpha bravo\n");
    press(&mut ed, "ggwy");
    assert_eq!(ed.register, "alpha ");
    press(&mut ed, "w\"_d");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "alpha \n",
        "`\"_d` still deletes"
    );
    assert!(!ed.registers.contains_key(&'_'), "`\"_` stores nothing");
    assert_eq!(
        ed.register, "alpha ",
        "and the unnamed register is untouched"
    );

    let mut ed = typed("alpha bravo\n");
    press(&mut ed, "ggw\"+y");
    assert_eq!(ed.take_clipboard_request().as_deref(), Some("alpha "));
    press(&mut ed, "\"+p");
    assert!(matches!(
        ed.take_clipboard_read(),
        Some(Pasting::AsIs { after: true })
    ));
    press(&mut ed, "\"*R");
    assert!(matches!(ed.take_clipboard_read(), Some(Pasting::Replace)));

    // helix's `空格 R`: the same, without naming a register; the clipboard's
    // text takes the selection's place.
    let mut ed = typed("alpha bravo\n");
    press(&mut ed, "ggw");
    press(&mut ed, " R");
    let how = ed.take_clipboard_read().expect("asked for the clipboard");
    assert!(matches!(how, Pasting::Replace));
    ed.provide_clipboard("charlie ", how);
    assert_eq!(ed.current_buffer().rope().to_string(), "charlie bravo\n");
}

/// **`p` under the vim keymap leaves a cursor, not a selection**, each case
/// measured against nvim.
#[test]
fn vim_paste_leaves_the_cursor_where_vim_does() {
    for (text, keys, want) in [
        ("foo bar baz\n", "yw$piZ", "foo bar bazfooZ \n"),
        ("one\ntwo\n", "yy3piZ", "one\nZone\none\none\ntwo\n"),
        ("last line", "yypiZ", "last line\nZlast line"),
    ] {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().rope().to_string(),
            want,
            "{keys} on {text:?}"
        );
    }
}

/// **vim's `"0` keeps the last yank through a delete** (nvim).
#[test]
fn vim_register_zero_is_the_last_yank() {
    let mut ed = typed_vim("foo bar baz\n");
    press(&mut ed, "yiwdw\"0P");
    assert_eq!(ed.current_buffer().rope().to_string(), "foobar baz\n");
}

/// **helix's `2R` replaces with two copies** (measured).
#[test]
fn a_count_on_r_is_copies() {
    let mut ed = typed("foo bar baz\n");
    press(&mut ed, "ggwyw2RiZ");
    assert_eq!(ed.current_buffer().rope().to_string(), "foo Zfoo foo baz\n");
}

/// **vim's `"1` and `"2` hold the last deletes of whole lines** (nvim:
/// `dd"1p` and `dddd"2p`).
#[test]
fn vim_numbered_registers_keep_the_line_deletes() {
    let mut ed = typed_vim("one\ntwo\nthree\n");
    press(&mut ed, "dd\"1p");
    assert_eq!(ed.current_buffer().rope().to_string(), "two\none\nthree\n");
    let mut ed = typed_vim("one\ntwo\nthree\n");
    press(&mut ed, "dddd\"2p");
    assert_eq!(ed.current_buffer().rope().to_string(), "three\none\n");
}

/// **A recording stopped by a bound key leaves that key out**, not only a
/// literal `Q` — otherwise a macro stopped by a binding ends with the
/// binding's key, and replaying it starts a new recording.
#[test]
fn a_macro_stopped_by_a_binding_does_not_hold_the_binding() {
    let mut ed = typed("abc\n");
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("R".to_string(), "record_macro".to_string());
    ed.set_key_aliases(aliases);
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('R'));
    assert_eq!(ed.recorded_keys_for_test(), "l");
    // The default key leaves itself out the same way, and a `Q` that `f`
    // is waiting for is kept.
    let mut ed = typed("aQc\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Char('Q'));
    press(&mut ed, "fQ");
    ed.on_key(Key::Char('Q'));
    assert_eq!(ed.recorded_keys_for_test(), "fQ");
}

/// **vim's `]p` adjusts the indent** (`:h ]p`; every case measured in nvim):
/// the first line put in that is not empty takes the cursor line's indent,
/// the others keep their place against it, none goes below zero, and empty
/// lines stay empty. `[p` and `]P` put before. Text within a line keeps its
/// first line where it lands.
#[test]
fn vim_bracket_p_pastes_with_the_cursor_lines_indent() {
    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    let line_col = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.cursor());
        (line, ed.cursor() - rope.line_to_char(line))
    };
    let mut ed = vim("a\n  b\n    c\n\nx\n");
    press(&mut ed, "jjyjG]p");
    assert_eq!(ed.current_buffer().text(), "a\n  b\n    c\n\nx\nc\n\n");
    assert_eq!(line_col(&ed), (5, 0));
    for keys in ["jjyjG[p", "jjyjG]P", "jjyjG[P"] {
        let mut ed = vim("a\n  b\n    c\n\n      x\n");
        press(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().text(),
            "a\n  b\n    c\n\n      c\n\n      x\n",
            "{keys}"
        );
        assert_eq!(line_col(&ed), (4, 6), "{keys}");
    }
    // Shifted left, and stopped at zero.
    let mut ed = vim("a\n    b\n  c\nx\n");
    press(&mut ed, "jyjG]p");
    assert_eq!(ed.current_buffer().text(), "a\n    b\n  c\nx\nb\nc\n");
    // A line of blanks counts as the first; it is emptied.
    let mut ed = vim("   \n  b\nx\n");
    press(&mut ed, "yjG]p");
    assert_eq!(ed.current_buffer().text(), "   \n  b\nx\n\nb\n");
    // A count puts each copy at the indent; `.` repeats it.
    let mut ed = vim("  a\nx\n");
    press(&mut ed, "yyj2]p");
    assert_eq!(ed.current_buffer().text(), "  a\nx\na\na\n");
    let mut ed = vim("  a\n    x\n      y\n");
    press(&mut ed, "yyj]pj.");
    assert_eq!(
        ed.current_buffer().text(),
        "  a\n    x\n    a\n      y\n      a\n"
    );
    // Written with tabs only when Tab types one, whatever the line has.
    let mut ed = vim("  a\n      b\n\tx\n");
    press(&mut ed, "yjG]p");
    assert_eq!(
        ed.current_buffer().text(),
        "  a\n      b\n\tx\n        a\n            b\n"
    );
    let mut ed = vim("  a\n      b\n\tx\n");
    ed.execute(":indent-tab tab").unwrap();
    press(&mut ed, "yjG]p");
    assert_eq!(
        ed.current_buffer().text(),
        "  a\n      b\n\tx\n\ta\n\t    b\n"
    );
    // Within a line: the lines after the first take the indent.
    let mut ed = vim("ab\n  cd\n    x\n");
    press(&mut ed, "lvjly2j]p");
    assert_eq!(ed.current_buffer().text(), "ab\n  cd\n  b\n    c  x\n");
    // One piece of a line is the plain `p`.
    let mut ed = vim("ab\n    x\n");
    press(&mut ed, "ylj]p");
    assert_eq!(ed.current_buffer().text(), "ab\n a   x\n");
}

/// **vim's `"A` adds to `a`, and `""` follows the register written**
/// (measured in nvim): lines to lines, text to text, text and lines make
/// lines; `"ayy` then `p` puts that line, `"Ap` reads `a`.
#[test]
fn vims_capital_register_adds_and_the_unnamed_one_follows() {
    let mut ed = typed_vim("one two\nthree four\nfive\n");
    press(&mut ed, "gg\"ayyj\"AyyGp");
    assert_eq!(
        ed.current_buffer().text(),
        "one two\nthree four\nfive\none two\nthree four\n"
    );
    let mut ed = typed_vim("one two\nthree four\nfive\n");
    press(&mut ed, "gg\"aywj\"Ayw");
    assert_eq!(ed.held('a'), "one three ");
    press(&mut ed, "gg\"ayyj\"Ayw");
    assert_eq!(ed.held('a'), "one two\nthree \n");
    press(&mut ed, "gg\"aywj\"Ayy");
    assert_eq!(ed.held('a'), "one \nthree four\n");
    let mut ed = typed_vim("one two\nthree four\nfive\n");
    press(&mut ed, "gg\"ayyjp");
    assert_eq!(
        ed.current_buffer().text(),
        "one two\nthree four\none two\nfive\n"
    );
    press(&mut ed, "G\"Ap");
    assert!(ed.current_buffer().text().ends_with("five\none two\n"));
    // `:reg` is the menu of what could be put.
    ed.execute(":reg").unwrap();
    assert!(ed.picker.is_some());
}

/// **Named macros**: a macro is recorded into a register as text, as helix
/// and vim keep one (`ihello<esc>`, helix's way of writing it, under both
/// keymaps), so `"ap` shows it and a line yanked into a register plays.
/// helix: `"aQ` … `Q`, `"aq`; `Q` alone uses `@`. vim: `qa` … `q`, `@a`,
/// `qA` adds, `@@` plays the last played, `Q` the last recorded.
#[test]
fn macros_live_in_registers() {
    // helix.
    let mut ed = typed("a\nb\nc\n");
    press(&mut ed, "gg");
    press(&mut ed, "\"aQ");
    press(&mut ed, "ghiX");
    ed.on_key(Key::Esc);
    press(&mut ed, "jQ");
    assert_eq!(ed.held('a'), "ghiX<esc>j");
    press(&mut ed, "\"aq");
    assert_eq!(ed.current_buffer().text(), "Xa\nXb\nc\n");
    press(&mut ed, "Q");
    press(&mut ed, "x");
    press(&mut ed, "Q");
    assert_eq!(ed.held('@'), "x");

    // vim.
    let mut ed = typed("a\nb\nc\nd\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    press(&mut ed, "qaiX");
    ed.on_key(Key::Esc);
    press(&mut ed, "jq");
    assert_eq!(ed.held('a'), "iX<esc>j");
    press(&mut ed, "@a");
    assert_eq!(ed.current_buffer().text(), "Xa\nXb\nc\nd\n");
    press(&mut ed, "@@");
    assert_eq!(ed.current_buffer().text(), "Xa\nXb\nXc\nd\n");
    press(&mut ed, "qA0q");
    assert_eq!(ed.held('a'), "iX<esc>j0", "qA adds to a");
    press(&mut ed, "Q");
    assert_eq!(
        ed.current_buffer().text(),
        "Xa\nXb\nXc\nXd\n",
        "Q plays the last recorded"
    );
    press(&mut ed, "@z");
    assert_eq!(ed.status(), say!("register.empty", 'z'));
    // A line yanked into a register plays as keys, its line break as Enter.
    let mut ed = typed("dd\none\ntwo\nthree\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg\"byyj@b");
    assert_eq!(ed.current_buffer().text(), "dd\ntwo\nthree\n");
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.cursor()),
        2,
        "Enter went down a line"
    );
}

/// **Text an input method commits is recorded as the characters it typed**:
/// its code letters never reach the editor, so without this a macro of
/// `A` 你好 `Esc` would hold `A<esc>` and type nothing. Played back, the
/// characters are typed as keys, no input method needed. A key waiting for
/// one character (`f`) takes the commit's first, and the macro holds that one.
#[test]
fn a_macro_records_what_the_input_method_commits() {
    // vim.
    let mut ed = typed_vim("ab\ncd\n");
    press(&mut ed, "qaA");
    ed.insert_committed("你好");
    ed.on_key(Key::Esc);
    press(&mut ed, "jq");
    assert_eq!(ed.held('a'), "A你好<esc>j");
    press(&mut ed, "@a");
    assert_eq!(ed.current_buffer().text(), "ab你好\ncd你好\n");

    // helix.
    let mut ed = typed("ab\ncd\n");
    press(&mut ed, "QA");
    ed.insert_committed("你好");
    ed.on_key(Key::Esc);
    press(&mut ed, "jQ");
    assert_eq!(ed.held('@'), "A你好<esc>j");
    press(&mut ed, "q");
    assert_eq!(ed.current_buffer().text(), "ab你好\ncd你好\n");

    // A line break in a commit is Enter.
    let mut ed = typed_vim("ab\n");
    press(&mut ed, "qaA");
    ed.insert_committed("一\n二");
    ed.on_key(Key::Esc);
    press(&mut ed, "q");
    assert_eq!(ed.held('a'), "A一<ret>二<esc>");

    // `f` and a commit: the macro finds the same character.
    let mut ed = typed_vim("甲，乙，丙\n");
    press(&mut ed, "qaf");
    ed.insert_committed("，乙");
    press(&mut ed, "q");
    assert_eq!(ed.held('a'), "f，");
    press(&mut ed, "@a");
    assert_eq!(ed.cursor(), 3, "the macro goes on to the next one");

    // `.` still repeats the insert, the commit included.
    let mut ed = typed_vim("ab\ncd\n");
    press(&mut ed, "A");
    ed.insert_committed("你好");
    ed.on_key(Key::Esc);
    press(&mut ed, "j.");
    assert_eq!(ed.current_buffer().text(), "ab你好\ncd你好\n");
}

/// **No commit in Normal mode is left out of a macro.** A key waiting for a
/// character (`f`, `t`) takes a commit's first and the macro holds that
/// one; a commit written in with nothing waiting goes in as a commit,
/// because its characters played as keys would be commands.
#[test]
fn a_macro_records_every_commit_in_normal_mode() {
    let mut ed = typed_vim("天，地，玄，黄\n");
    press(&mut ed, "0qat");
    ed.insert_committed("，地");
    press(&mut ed, "lq");
    assert_eq!(ed.held('a'), "t，l");
    assert_eq!(ed.cursor(), 1);
    press(&mut ed, "@a");
    assert_eq!(ed.cursor(), 3, "the macro goes on to the next one");

    // Nothing waiting: written in, and written in again.
    let mut ed = typed_vim("天地\n");
    press(&mut ed, "0qa");
    ed.insert_committed("玄黄");
    press(&mut ed, "q");
    assert_eq!(ed.held('a'), "<commit>玄黄</commit>");
    let once = ed.current_buffer().text().to_string();
    assert_eq!(once.matches("玄黄").count(), 1, "{once:?}");
    press(&mut ed, "@a");
    assert_eq!(ed.current_buffer().text().matches("玄黄").count(), 2);
}

/// **A commit `r` takes plays back as that commit**: `r` writes a commit of
/// several characters over the selection, and the macro keeps it as one, so
/// replaying does what the commit did — not `r` with its first character and
/// the rest as commands. A single character `r` takes as it takes the key,
/// and goes in as that key.
#[test]
fn a_macro_replays_a_commit_r_took_as_the_commit() {
    // helix: `e` selects the word; several characters become it, one is
    // written over each of its characters, as the key is.
    for (commit, held, text) in [
        ("你好", "er<commit>你好</commit>jgh", "你好\n你好\n"),
        ("你", "er你jgh", "你你你\n你你你\n"),
    ] {
        let mut ed = typed("abc\nabc\n");
        press(&mut ed, "Qer");
        ed.insert_committed(commit);
        press(&mut ed, "jghQ");
        assert_eq!(ed.held('@'), held);
        press(&mut ed, "q");
        assert_eq!(ed.current_buffer().text(), text);
    }

    // vim: over the caret's character, and over a Visual selection.
    for (keys, line) in [("qar", "你好bc"), ("qaver", "你好")] {
        let mut ed = typed_vim("abc\nabc\n");
        press(&mut ed, keys);
        ed.insert_committed("你好");
        press(&mut ed, "j0q");
        assert!(
            ed.held('a').contains("<commit>你好</commit>"),
            "{keys}: {}",
            ed.held('a')
        );
        press(&mut ed, "@a");
        let text = ed.current_buffer().text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], line, "{keys}: {text:?}");
        assert_eq!(lines[1], line, "{keys}: {text:?}");
    }
    // vim's Visual `r` ends Visual, the cursor at the start, for a commit of
    // several characters as for a key.
    let mut ed = typed_vim("abc def\n");
    press(&mut ed, "ver");
    ed.insert_committed("你好");
    assert_eq!(ed.current_buffer().text(), "你好 def\n");
    assert_eq!(ed.selection(), (0, 1));
    press(&mut ed, "x");
    assert_eq!(
        ed.current_buffer().text(),
        "好 def\n",
        "x takes one character: Visual is over"
    );
}

/// **A terminal's paste goes into a vim macro as what it typed**, as vim's
/// paste arrives as keys and is recorded with them; helix records keys alone.
/// A paste in Normal mode replaces the selection, which no keys say, so it is
/// not recorded under either keymap.
#[test]
fn a_vim_macro_records_a_paste_and_a_helix_one_does_not() {
    let mut ed = typed_vim("ab\ncd\n");
    press(&mut ed, "qaA");
    ed.paste_text(" x-y");
    ed.on_key(Key::Esc);
    press(&mut ed, "jq");
    assert_eq!(
        ed.held('a'),
        "A<C-v><space><C-v>120<C-v><minus><C-v>y<esc>j"
    );
    press(&mut ed, "@a");
    assert_eq!(ed.current_buffer().text(), "ab x-y\ncd x-y\n");

    // A paste over lines: each break is `C-j` and a digit its code, all of
    // it after `C-v` so it plays back as written (`C-v` Enter is a CR).
    let mut ed = typed_vim("ab\n");
    press(&mut ed, "qaA");
    ed.paste_text("1\r\n2");
    ed.on_key(Key::Esc);
    press(&mut ed, "q");
    assert_eq!(ed.held('a'), "A<C-v>049<C-v><C-j><C-v>050<esc>");

    // At a prompt, without the breaks the prompt drops.
    let mut ed = typed_vim("ab\nab\n");
    press(&mut ed, "qa/");
    ed.paste_text("b\n");
    ed.on_key(Key::Enter);
    press(&mut ed, "q");
    assert_eq!(ed.held('a'), "/b<ret>");

    // In Normal mode it is not recorded.
    let mut ed = typed_vim("ab\n");
    press(&mut ed, "qa");
    ed.paste_text("x");
    press(&mut ed, "q");
    assert_eq!(ed.held('a'), "");

    // helix.
    let mut ed = typed("ab\n");
    press(&mut ed, "QA");
    ed.paste_text("xy");
    ed.on_key(Key::Esc);
    press(&mut ed, "Q");
    assert_eq!(ed.held('@'), "A<esc>");
}

/// **vim's `p` on an empty line puts the text into that line** (each
/// measured in nvim): `yiwjp` over a blank line fills it, the cursor on the
/// last character put; `P` the same; a count puts that many; a charwise
/// piece over lines starts there with the cursor on its first character.
/// helix's `p` there puts after the line's break, at the next line.
#[test]
fn vims_p_on_an_empty_line_puts_into_it() {
    let line_col = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.cursor());
        (line, ed.cursor() - rope.line_to_char(line))
    };
    for (keys, text, after, at) in [
        ("yiwjp", "one\n\nthree\n", "one\none\nthree\n", (1, 2)),
        ("yiwjP", "one\n\nthree\n", "one\none\nthree\n", (1, 2)),
        ("yiwj2p", "one\n\nthree\n", "one\noneone\nthree\n", (1, 5)),
        ("yiwj2P", "one\n\nthree\n", "one\noneone\nthree\n", (1, 5)),
        ("yiwGp", "one\n\nthree\n\n", "one\n\nthree\none\n", (3, 2)),
        (
            "yiwG3p",
            "one\n\nthree\n\n",
            "one\n\nthree\noneoneone\n",
            (3, 8),
        ),
        ("vjyjjp", "ab\ncd\n\nef\n", "ab\ncd\nab\nc\nef\n", (2, 0)),
        ("vjyjjP", "ab\ncd\n\nef\n", "ab\ncd\nab\nc\nef\n", (2, 0)),
    ] {
        let mut ed = typed_vim(text);
        press(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), after, "{keys}");
        assert_eq!(line_col(&ed), at, "{keys}");
    }

    // helix (measured in hx): after the break, so at the next line.
    let mut ed = typed("one\n\nthree\n");
    press(&mut ed, "eyjp");
    assert_eq!(ed.current_buffer().text(), "one\n\nonethree\n");
}

/// **vim's Visual `p` keeps what it replaced, `P` keeps the register**, and
/// `gv` selects whole lines again after `V` (`:h v_P`, `:h gv`).
#[test]
fn visual_put_and_gv_behave_as_in_vim() {
    let cases = [
        ("foo bar\n", "yiwwviwp0viwp", "bar foo\n"),
        ("foo bar\n", "yiwwviwP0viwP", "foo foo\n"),
        ("a\nb\nc\n", "Vj>gvd", "c\n"),
        ("a\nb\nc\n", "yyjVpGp", "a\na\nc\nb\n"),
    ];
    for (start, keys, end) in cases {
        let mut ed = typed_vim(start);
        press(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), end, "{keys}");
    }
    let mut ed = typed_vim("a\nb\nc\n");
    press(&mut ed, "Vjy");
    ed.on_key(Key::Esc);
    press(&mut ed, "Ggvd");
    assert_eq!(ed.current_buffer().text(), "c\n", "`gv` after `V` and Esc");
}

/// Where line `line`, column `col` (both from 1, as nvim reports them) is.
fn at_line_col(text: &str, line: usize, col: usize) -> usize {
    let start: usize = text
        .split_inclusive('\n')
        .take(line - 1)
        .map(|l| l.chars().count())
        .sum();
    start + col - 1
}

/// **vim's Visual `p` keeps each side's kind** (`:h v_p`, every case
/// measured in nvim 0.12): over lines a charwise register is a line of its
/// own, over characters a linewise one splits the line; the cursor lands
/// on the first line put, or on the last character of text within a line.
#[test]
fn visual_put_keeps_what_kind_the_register_and_the_selection_are() {
    let lines = "alpha beta\nsecond line\n第三行文字\nfour\n";
    let cases = [
        (
            lines,
            "yiwjVp",
            "alpha beta\nalpha\n第三行文字\nfour\n",
            (2, 1),
        ),
        (
            lines,
            "yiwjVP",
            "alpha beta\nalpha\n第三行文字\nfour\n",
            (2, 1),
        ),
        (lines, "yiwjVjp", "alpha beta\nalpha\nfour\n", (2, 1)),
        (
            lines,
            "yiwjjVp",
            "alpha beta\nsecond line\nalpha\nfour\n",
            (3, 1),
        ),
        (
            lines,
            "vjyjjVp",
            "alpha beta\nsecond line\nalpha beta\ns\nfour\n",
            (3, 1),
        ),
        (
            lines,
            "yyjvep",
            "alpha beta\n\nalpha beta\n line\n第三行文字\nfour\n",
            (3, 1),
        ),
        (
            lines,
            "yyjvjp",
            "alpha beta\n\nalpha beta\n三行文字\nfour\n",
            (3, 1),
        ),
        (
            lines,
            "yyjv$p",
            "alpha beta\n\nalpha beta\n第三行文字\nfour\n",
            (3, 1),
        ),
        (
            lines,
            "yyjwvep",
            "alpha beta\nsecond \nalpha beta\n\n第三行文字\nfour\n",
            (3, 1),
        ),
        (
            lines,
            "yyGvep",
            "alpha beta\nsecond line\n第三行文字\n\nalpha beta\n\n",
            (5, 1),
        ),
        (
            lines,
            "wyiwjwvep",
            "alpha beta\nsecond beta\n第三行文字\nfour\n",
            (2, 11),
        ),
        (
            lines,
            "wyiwjwveP",
            "alpha beta\nsecond beta\n第三行文字\nfour\n",
            (2, 11),
        ),
        // `v` on an empty line takes its break, and the lines go in its
        // place.
        ("one\n\nthree\n", "yyjvp", "one\n\none\nthree\n", (3, 1)),
        ("one\n\nthree\n", "yyGvp", "one\n\n\none\nhree\n", (4, 1)),
        // The last line of a file with no final break.
        (
            "alpha beta\nsecond line\nfour",
            "yiwGVp",
            "alpha beta\nsecond line\nalpha",
            (3, 1),
        ),
        (
            "alpha beta\nsecond line\nfour",
            "yyGVp",
            "alpha beta\nsecond line\nalpha beta",
            (3, 1),
        ),
        (
            "alpha beta\nsecond line\nfour",
            "yyGvep",
            "alpha beta\nsecond line\n\nalpha beta\n\n",
            (4, 1),
        ),
    ];
    for (start, keys, end, (line, col)) in cases {
        let mut ed = typed_vim(start);
        press(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), end, "{keys} on {start:?}");
        assert_eq!(
            ed.cursor(),
            at_line_col(end, line, col),
            "{keys} on {start:?}: the cursor"
        );
    }
}

/// **`p` of an empty line after a last line with no break keeps the empty
/// line** (nvim: `first`, ``, `last`, `` with the cursor on the new one).
#[test]
fn putting_an_empty_line_after_an_unterminated_last_line_keeps_it() {
    let mut ed = typed_vim("first\n\nlast");
    press(&mut ed, "jyyGp");
    assert_eq!(ed.current_buffer().text(), "first\n\nlast\n\n");
    assert_eq!(ed.cursor(), at_line_col("first\n\nlast\n\n", 4, 1));
    let mut ed = typed_vim("first\nsecond\nlast");
    press(&mut ed, "jyyGp");
    assert_eq!(
        ed.current_buffer().text(),
        "first\nsecond\nlast\nsecond",
        "no break the file lacked"
    );
}

/// **A block put pads a short piece out to the block's width where text
/// follows it** (vim's `do_put`), so that text keeps its column; after `$`
/// the width is the widest piece. Measured in nvim.
#[test]
fn a_block_put_pads_short_pieces_where_text_follows() {
    let mut ed = typed_vim("one two\n\n第三行文字\n\nfive\n");
    press(&mut ed, "jj");
    ed.on_key(Key::Ctrl('v'));
    press(&mut ed, "jlyjp");
    assert_eq!(
        ed.current_buffer().text(),
        "one two\n\n第三行文字\n第\n  five\n"
    );
    let mut ed = typed_vim("abc\nd\nq\nxyz\n");
    ed.on_key(Key::Ctrl('v'));
    press(&mut ed, "j$yjjp");
    assert_eq!(
        ed.current_buffer().text(),
        "abc\nd\nqabc\nxd  yz\n",
        "after `$`, as wide as the widest"
    );
    let mut ed = typed_vim("a\nde\nq\nxyz\n");
    ed.on_key(Key::Ctrl('v'));
    press(&mut ed, "jlyjjp");
    assert_eq!(
        ed.current_buffer().text(),
        "a\nde\nqa\nxdeyz\n",
        "nothing follows on `q`: no spaces"
    );
}

/// **A motion that fails ends a vim macro** (vim beeps and flushes it), every
/// round still to come with it; helix plays every key. Measured in nvim.
#[test]
fn a_failing_motion_ends_a_vim_macro() {
    let four = "alpha\nbeta\ngamma\ndelta\n";
    let cases = [
        ("qaA!\u{1b}jq10@a", "alpha!\nbeta!\ngamma!\ndelta!\n"),
        ("Gqajjix\u{1b}q@a", "alpha\nbeta\ngamma\nxdelta\n"),
        ("qajix\u{1b}q3@a", "alpha\nxbeta\nxgamma\nxdelta\n"),
        ("Gqakix\u{1b}q5@a", "xalpha\nxbeta\nxgamma\ndelta\n"),
        ("qa0fzix\u{1b}q@a", "xalpha\nbeta\ngamma\ndelta\n"),
        ("qa$lix\u{1b}q@a", "alphxa\nbeta\ngamma\ndelta\n"),
        ("qa/zzz\nix\u{1b}q@a", "xalpha\nbeta\ngamma\ndelta\n"),
        ("qaddjq5@a", "beta\ndelta\n"),
        // `w` on the last word goes to its end; from there it fails.
        (
            "qa0wix\u{1b}q10@a",
            "alpha\nxbeta\nxgamma\nxdeltxxxxxxxxa\n",
        ),
    ];
    for (keys, end) in cases {
        let mut ed = typed_vim(four);
        press_keys(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), end, "{keys:?}");
    }
    // helix's macro plays every round, on past a `j` that cannot move.
    let mut ed = typed("a\nb\n");
    press_keys(&mut ed, "QAx\u{1b}jQ3q");
    assert_eq!(ed.current_buffer().text(), "ax\nbx\nxx");
}

/// **A paste in Insert is part of what vim's `.` repeats, and a macro
/// writes it back as it went in**: auto-pairs do not close a bracket in
/// it (nvim's paste sets the redo; its macro holds the pasted text).
#[test]
fn a_paste_in_insert_is_repeated_and_replayed_as_written() {
    let mut ed = typed_vim("ab\ncd\n");
    press(&mut ed, "A a");
    ed.paste_text("PP");
    press_keys(&mut ed, "b\u{1b}j.");
    assert_eq!(ed.current_buffer().text(), "ab aPPb\ncd aPPb\n");

    let mut ed = typed_vim("ab\ncd\n");
    press(&mut ed, "o");
    ed.paste_text("new");
    press_keys(&mut ed, "\u{1b}j.");
    assert_eq!(ed.current_buffer().text(), "ab\nnew\ncd\nnew\n");

    let mut ed = typed_vim("ab\ncd\n");
    press(&mut ed, "A");
    ed.paste_text(" (x");
    press_keys(&mut ed, "\u{1b}j.");
    assert_eq!(
        ed.current_buffer().text(),
        "ab (x\ncd (x\n",
        "`.` puts no closer in"
    );

    let mut ed = typed_vim("ab\ncd\n");
    press(&mut ed, "qaA");
    ed.paste_text(" (x");
    press_keys(&mut ed, "\u{1b}jq@a");
    assert_eq!(
        ed.current_buffer().text(),
        "ab (x\ncd (x\n",
        "the macro puts no closer in"
    );

    let mut ed = typed_vim("ab\ncd\n");
    press(&mut ed, "qaA");
    ed.paste_text("\"q");
    press_keys(&mut ed, "\u{1b}jq@a");
    assert_eq!(ed.current_buffer().text(), "ab\"q\ncd\"q\n");

    // Over lines: each break as it went in, no indent carried.
    let mut ed = typed_vim("  ab\ncd\n");
    press(&mut ed, "A");
    ed.paste_text("1\n2");
    press_keys(&mut ed, "\u{1b}G.");
    assert_eq!(ed.current_buffer().text(), "  ab1\n2\ncd1\n2\n");
}

/// **vim's registers**: `.` walks `"1p` back through the deletes, and
/// `".` `"-` `":` `"/` `"%` answer what vim answers.
#[test]
fn vims_numbered_and_read_only_registers() {
    let ed = vim_after("one\ntwo\nthree\nfour\n", "dddddd\"1p..");
    assert_eq!(
        ed.current_buffer().text().to_string(),
        "four\nthree\ntwo\none\n"
    );
    assert_eq!(
        vim_after("one two\n", "Ofoo\x1b").register_contents(Some('.')),
        "foo"
    );
    assert_eq!(
        vim_after("abcdef\n", "xx").register_contents(Some('-')),
        "b"
    );
    assert_eq!(
        vim_after("one two three\n", "wdiw").register_contents(Some('-')),
        "two"
    );
    assert_eq!(
        vim_after("one two\nthree\n", "dd").register_contents(Some('-')),
        "",
        "a line goes to \"1"
    );
    assert_eq!(
        vim_after("one two\n", ":s/one/ONE/\n").register_contents(Some(':')),
        "s/one/ONE/"
    );
    assert_eq!(
        vim_after("one two\n", "/two\n").register_contents(Some('/')),
        "two"
    );
    assert_eq!(
        vim_after("one two\n", "").register_contents(Some('%')),
        "",
        "a scratch buffer has no name"
    );
    let ed = vim_after("one two\n", "/two\n\"/P");
    assert_eq!(ed.current_buffer().text().to_string(), "one twotwo\n");
    // A yank into a read-only register keeps nothing there.
    assert_eq!(
        vim_after("one two\n", "\".yy").register_contents(Some('.')),
        "one two\n",
        "still the last Insert"
    );
}

/// **`:h quote1`'s exception** (measured against vim 9.1, and nvim 0.12
/// with its `%` left to vim): a delete made with `%` `(` `)` `` ` `` `{`
/// `}` goes into `"1` however short, and into `"-` as well; a named
/// register's delete of lines goes into `"1` too.
#[test]
fn vims_short_deletes_by_quote1_motions_go_to_register_one() {
    for (text, keys, gone) in [
        ("(ab) cd\n", "d%", "(ab)"),
        ("One two. Three four.\n", "d)", "One two. "),
        ("One two. Three four.\n", "wd(", "One "),
        ("abcdefg\n", "lmallld`a", "bcd"),
        ("abc def\n\nend\n", "ld}", "bc def"),
        ("(ab) cd\n", "c%X\x1b", "(ab)"),
    ] {
        let ed = vim_after(text, keys);
        assert_eq!(ed.register_contents(Some('1')), gone, "{keys:?}: \"1");
        assert_eq!(ed.register_contents(Some('-')), gone, "{keys:?}: \"-");
    }
    let ed = vim_after("one two\n", "dw");
    assert_eq!(
        ed.register_contents(Some('1')),
        "",
        "`dw` is a small delete"
    );
    assert_eq!(ed.register_contents(Some('-')), "one ");
    assert_eq!(
        vim_after("(ab) cd\n", "y%").register_contents(Some('1')),
        "",
        "a yank is not a delete"
    );
    let ed = vim_after("one\ntwo\n", "\"add");
    assert_eq!(ed.register_contents(Some('a')), "one\n");
    assert_eq!(
        ed.register_contents(Some('1')),
        "one\n",
        "a named delete of a line goes to \"1 too"
    );
    let ed = vim_after("X\n(ab) cd\n", "\"addd%");
    assert_eq!(
        (
            ed.register_contents(Some('1')),
            ed.register_contents(Some('2'))
        ),
        ("(ab)".into(), "X\n".into())
    );
}

/// **A delete or a yank into a read-only register is refused whole**, as
/// vim refuses it (`valid_yank_reg`) and helix does (`Registers::write`):
/// nothing deleted, and the status line says why.
#[test]
fn a_cut_into_a_read_only_register_is_refused_whole() {
    for keys in [
        "\"%dd", "\":dd", "\"/dw", "\".dd", "\"%x", "\".D", "v\":d", "\"%cw", "\"%X",
    ] {
        let ed = vim_after("one two\n", &format!("l{keys}"));
        assert_eq!(
            ed.current_buffer().text().to_string(),
            "one two\n",
            "{keys:?}"
        );
    }
    let ed = vim_after("one two\n", "\"%dd");
    assert!(ed.status().contains('%'), "{}", ed.status());
    let ed = vim_after("one\ntwo\n", "yy\":ddp");
    assert_eq!(
        ed.current_buffer().text().to_string(),
        "one\none\ntwo\n",
        "the yank before is what `p` puts"
    );
    // helix refuses `%` `#` `.` and keeps text in `:` and `/`.
    for keys in ["l\".d", "l\"%d", "l\"#d", "l\".cX\x1b"] {
        let mut ed = typed("aaa\n");
        press(&mut ed, &format!("gg{keys}"));
        assert_eq!(ed.current_buffer().text().to_string(), "aaa\n", "{keys:?}");
    }
    let mut ed = typed("aaa\n");
    press(&mut ed, "ggl\":d");
    assert_eq!(
        ed.current_buffer().text().to_string(),
        "aa\n",
        "helix's `:` takes text"
    );
}

/// **helix's `"."` is the selections' text** (measured against helix
/// 25.07.1): `x".p` puts a copy of the line under it.
#[test]
fn helixs_dot_register_is_the_selections_text() {
    let mut ed = typed("aaa\n");
    press(&mut ed, "ggx\".p");
    assert_eq!(ed.current_buffer().text().to_string(), "aaa\naaa\n");
    let mut ed = typed("aaa\n");
    press(&mut ed, "ggl\".y\".p");
    assert_eq!(
        ed.current_buffer().text().to_string(),
        "aaaa\n",
        "`\".y` writes nothing, `\".p` puts the selection"
    );
    assert_eq!(
        vim_after("one two\n", "Ofoo\x1b").register_contents(Some('.')),
        "foo",
        "vim's is the last Insert"
    );
}

/// **vim's `gp` and `gP` leave the cursor just past what they put**
/// (`:h gp`), every row measured in nvim 0.12 `--clean`: after the last
/// character of text, on the line's last when nothing follows; at the
/// start of the line after put lines, on the last line at the file's end;
/// after a block on its last line. Counted, in Visual mode, and with `.`.
#[test]
fn vims_gp_leaves_the_cursor_just_past_the_put_as_nvim_does() {
    let text = "alpha beta\nsecond line\nthird\nfour\n";
    for (keys, want, at) in [
        (
            "yiwgp",
            "aalphalpha beta\nsecond line\nthird\nfour\n",
            (1, 7),
        ),
        (
            "yiwgP",
            "alphaalpha beta\nsecond line\nthird\nfour\n",
            (1, 6),
        ),
        (
            "yiw3gp",
            "aalphaalphaalphalpha beta\nsecond line\nthird\nfour\n",
            (1, 17),
        ),
        (
            "yiw2gP",
            "alphaalphaalpha beta\nsecond line\nthird\nfour\n",
            (1, 11),
        ),
        (
            "yiw$gp",
            "alpha betaalpha\nsecond line\nthird\nfour\n",
            (1, 15),
        ),
        ("xgp", "lapha beta\nsecond line\nthird\nfour\n", (1, 3)),
        (
            "yyjgp",
            "alpha beta\nsecond line\nalpha beta\nthird\nfour\n",
            (4, 1),
        ),
        (
            "yyjgP",
            "alpha beta\nalpha beta\nsecond line\nthird\nfour\n",
            (3, 1),
        ),
        (
            "yyj2gp",
            "alpha beta\nsecond line\nalpha beta\nalpha beta\nthird\nfour\n",
            (5, 1),
        ),
        (
            "yyGgp",
            "alpha beta\nsecond line\nthird\nfour\nalpha beta\n",
            (5, 1),
        ),
        (
            "yyGgP",
            "alpha beta\nsecond line\nthird\nalpha beta\nfour\n",
            (5, 1),
        ),
        (
            "yjGgp",
            "alpha beta\nsecond line\nthird\nfour\nalpha beta\nsecond line\n",
            (6, 1),
        ),
        (
            "yjgP",
            "alpha beta\nsecond line\nalpha beta\nsecond line\nthird\nfour\n",
            (3, 1),
        ),
        (
            "vjyGgp",
            "alpha beta\nsecond line\nthird\nfalpha beta\nsour\n",
            (5, 2),
        ),
        (
            "vjygP",
            "alpha beta\nsalpha beta\nsecond line\nthird\nfour\n",
            (2, 2),
        ),
        (
            "lᵛjlyjgp",
            "alpha beta\nselpcond line\nthecird\nfour\n",
            (3, 5),
        ),
        (
            "lᵛjlyjgP",
            "alpha beta\nslpecond line\ntechird\nfour\n",
            (3, 4),
        ),
        (
            "lᵛjly2gp",
            "allplppha beta\nseececcond line\nthird\nfour\n",
            (2, 7),
        ),
        (
            "lᵛjly2p",
            "allplppha beta\nseececcond line\nthird\nfour\n",
            (1, 3),
        ),
        (
            "lᵛjlyGgp",
            "alpha beta\nsecond line\nthird\nfolpur\n  ec\n",
            (5, 4),
        ),
        (
            "yiwwviwgp",
            "alpha alpha\nsecond line\nthird\nfour\n",
            (1, 11),
        ),
        ("yiwjVgp", "alpha beta\nalpha\nthird\nfour\n", (3, 1)),
        (
            "yyjviwgp",
            "alpha beta\n\nalpha beta\n line\nthird\nfour\n",
            (4, 1),
        ),
        (
            "yyGVgp",
            "alpha beta\nsecond line\nthird\nalpha beta\n",
            (4, 1),
        ),
        (
            "yiwgp.",
            "aalphalalphapha beta\nsecond line\nthird\nfour\n",
            (1, 13),
        ),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "nvim: {keys}");
        assert_eq!(vim_at(&ed), at, "nvim: {keys}");
    }
}

/// **A vim macro stops where `J` has nothing to join and where `;` or `,`
/// find nothing**, as a beep flushes it in vim (`:h q`); every row measured
/// in nvim 0.12 `--clean`. `J`, `2J`, `gJ` and `J` on one line in Visual
/// fail on the last line; `3J` there joins nothing and goes on. `gJ`'s
/// count is how many lines become one, as `J`'s.
#[test]
fn a_vim_macro_stops_where_join_or_a_repeated_find_fails_as_nvim_does() {
    let text = "aa bb\ncc dd\nee ff\ngg\n";
    for (keys, want, at) in [
        ("qaJAx⎋q5@a", "aa bb cc ddx ee ffx ggx\n", (1, 23)),
        ("Gkqa0JAx⎋q3@a", "aa bb\ncc dd\nee ff ggx\n", (3, 1)),
        ("qa0gJAx⎋q5@a", "aa bbcc ddxee ffxggx\n", (1, 1)),
        ("qa02JAx⎋q5@a", "aa bb cc ddx ee ffx ggx\n", (1, 1)),
        ("qa03JAx⎋q5@a", "aa bb cc dd ee ffx ggxxxxx\n", (1, 26)),
        ("qa0VJAx⎋q5@a", "aa bb cc ddx ee ffx ggx\n", (1, 1)),
        ("qa02gJAx⎋q5@a", "aa bbcc ddxee ffxggx\n", (1, 1)),
        ("3gJ", "aa bbcc ddee ff\ngg\n", (1, 11)),
        ("fbqa;Ax⎋q3@a", "aa bbx\ncc dd\nee ff\ngg\n", (1, 6)),
        ("Fbqa$,Ax⎋q3@a", "aa bbx\ncc dd\nee ff\ngg\n", (1, 6)),
        ("fbqa0,Ax⎋q3@a", "aa bbx\ncc dd\nee ff\ngg\n", (1, 1)),
    ] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert_eq!(ed.current_buffer().text(), want, "nvim: {keys}");
        assert_eq!(vim_at(&ed), at, "nvim: {keys}");
    }
}

/// **`C-r` reads the registers that answer**, in Insert and on the `:`
/// line: `%` the file's name, `/` the last search, as `"%p` and `"/p` do.
#[test]
fn ctrl_r_reads_the_answering_registers() {
    let mut ed = typed("one two\n");
    press(&mut ed, "/two");
    ed.on_key(Key::Enter);
    press(&mut ed, "ggO");
    ed.on_key(Key::Ctrl('r'));
    ed.on_key(Key::Char('/'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "two\none two\n");
    press(&mut ed, ":");
    ed.on_key(Key::Ctrl('r'));
    ed.on_key(Key::Char('/'));
    assert!(ed.command_line.ends_with("two"), "{:?}", ed.command_line);
}

/// **`p` and `P` over a block replace it** (`:h v_p`, every case measured
/// in nvim 0.12 with `--clean`): a block register goes in as a block, a
/// charwise one on every line of the block, a linewise one below the
/// moving corner's line (`p`) or above the first (`P`); `gp` and `gP` land
/// past what was put. A block over a `v` selection is put as a block, over
/// `V` as lines.
#[test]
fn vim_put_over_a_block_replaces_it_as_nvim_does() {
    let four = "one two three\nfour five\nsix seven eight nine\nten\n";
    let short = "abcd\nabcd\nab\nabcd\n";
    let even = "abcd\nabcd\nabcd\nabcd\n";
    let cases: &[(&str, &str, &str, (usize, usize))] = &[
        // A block register.
        (
            four,
            "^jlyjj^jlp",
            "one two three\nfour five\nonx seven eight nine\nfon\n",
            (3, 1),
        ),
        (
            four,
            "^jlyjj^jlP",
            "one two three\nfour five\nonx seven eight nine\nfon\n",
            (3, 1),
        ),
        (
            four,
            "^jlyjj^jlgp",
            "one two three\nfour five\nonx seven eight nine\nfon\n",
            (4, 3),
        ),
        (
            four,
            "^jlyjj^jlgP",
            "one two three\nfour five\nonx seven eight nine\nfon\n",
            (4, 3),
        ),
        (
            four,
            "^jlyjj^jl2p",
            "one two three\nfour five\nononx seven eight nine\nfofon\n",
            (3, 1),
        ),
        (short, "^jlyll^jlp", "abab\nabab\nab\nabcd\n", (1, 3)),
        (short, "^jlyll^jlgp", "abab\nabab\nab\nabcd\n", (2, 4)),
        (short, "^jlyGll^kkkp", "ababd\nababd\nab\nabd\n", (1, 3)),
        (short, "^jly3l^jjjp", "abcab\nabcab\nab\nabc\n", (1, 4)),
        // A charwise register within a line: on every line of the block.
        (
            four,
            "yiwjj^jlp",
            "one two three\nfour five\nonex seven eight nine\nonen\n",
            (3, 3),
        ),
        (
            four,
            "yiwjj^jlP",
            "one two three\nfour five\nonex seven eight nine\nonen\n",
            (3, 3),
        ),
        (
            four,
            "yiwjj^jlgp",
            "one two three\nfour five\nonex seven eight nine\nonen\n",
            (3, 4),
        ),
        (
            four,
            "yiwjj^jl2p",
            "one two three\nfour five\noneonex seven eight nine\noneonen\n",
            (3, 6),
        ),
        (
            four,
            "yiwgg^3jllp",
            "one two three\noner five\none seven eight nine\none\n",
            (1, 3),
        ),
        (
            four,
            "yiwgg8l^3jp",
            "oneonehree\nfouone\nsixone eight nine\ntenone\n",
            (1, 6),
        ),
        (
            four,
            "yiwgg8l^3jgp",
            "oneonehree\nfouone\nsixone eight nine\ntenone\n",
            (1, 7),
        ),
        (short, "yiwll^jlp", "ababcd\nababcd\nab\nabcd\n", (1, 6)),
        (short, "yiwll^jlP", "ababcd\nababcd\nab\nabcd\n", (1, 6)),
        (
            short,
            "yiw3l^jjjp",
            "abcabcd\nabcabcd\nab\nabcabcd\n",
            (1, 7),
        ),
        // A charwise register over lines: once, where the block began.
        (
            four,
            "vjyjj^jlp",
            "one two three\nfour five\none two three\nfx seven eight nine\nn\n",
            (3, 1),
        ),
        (
            four,
            "vjyjj^jlgp",
            "one two three\nfour five\none two three\nfx seven eight nine\nn\n",
            (4, 2),
        ),
        // A linewise register.
        (
            four,
            "Gyy^p",
            "one two three\nfour five\nsix seven eight nine\nen\nten\n",
            (5, 1),
        ),
        (
            four,
            "Gyy^gp",
            "one two three\nfour five\nsix seven eight nine\nen\nten\n",
            (5, 1),
        ),
        (
            four,
            "Gyy^P",
            "one two three\nfour five\nsix seven eight nine\nten\nen\n",
            (4, 1),
        ),
        (
            four,
            "Gyy^gP",
            "one two three\nfour five\nsix seven eight nine\nten\nen\n",
            (5, 1),
        ),
        (
            four,
            "Gyygg^jlp",
            "e two three\nur five\nten\nsix seven eight nine\nten\n",
            (3, 1),
        ),
        (
            four,
            "Gyygg^jlgp",
            "e two three\nur five\nten\nsix seven eight nine\nten\n",
            (4, 1),
        ),
        (
            four,
            "Gyygg^jlP",
            "ten\ne two three\nur five\nsix seven eight nine\nten\n",
            (1, 1),
        ),
        (
            four,
            "Gyygg^jlgP",
            "ten\ne two three\nur five\nsix seven eight nine\nten\n",
            (2, 1),
        ),
        (short, "yyll^jlp", "ab\nab\nabcd\nab\nabcd\n", (3, 1)),
        (short, "yyll^jl2p", "ab\nab\nabcd\nabcd\nab\nabcd\n", (3, 1)),
        // At the first line's end, `P` puts the lines below it.
        (short, "yyll^jlP", "ab\nabcd\nab\nab\nabcd\n", (2, 1)),
        // Below the moving corner's line, wherever that corner is.
        (even, "yyGl^kkp", "abcd\nacd\nabcd\nacd\nacd\n", (3, 1)),
        (even, "yyGl^kkP", "abcd\nabcd\nacd\nacd\nacd\n", (2, 1)),
        (even, "yyGl^kkgp", "abcd\nacd\nabcd\nacd\nacd\n", (4, 1)),
        (even, "yyl^jjop", "acd\nabcd\nacd\nacd\nabcd\n", (2, 1)),
        (
            even,
            "yiw\"ayyjl^j\"ap",
            "abcd\nacd\nacd\nabcd\nabcd\n",
            (4, 1),
        ),
        // A block register over `v` and `V`.
        (
            four,
            "^jlyjjwvep",
            "one two three\nfour five\nsix on eight nine\nten fo\n",
            (3, 5),
        ),
        (
            four,
            "^jlyjjwveP",
            "one two three\nfour five\nsix on eight nine\nten fo\n",
            (3, 5),
        ),
        (
            four,
            "^jlyjjwvegp",
            "one two three\nfour five\nsix on eight nine\nten fo\n",
            (4, 6),
        ),
        (
            four,
            "^jlyjjVp",
            "one two three\nfour five\non\nfo\nten\n",
            (3, 1),
        ),
        (
            four,
            "^jlyjjVP",
            "one two three\nfour five\non\nfo\nten\n",
            (3, 1),
        ),
        (
            four,
            "^jlyjjVgp",
            "one two three\nfour five\non\nfo\nten\n",
            (5, 1),
        ),
        (
            four,
            "^jlyjjVjp",
            "one two three\nfour five\non\nfo\n",
            (3, 1),
        ),
    ];
    for &(text, keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
    // `p` leaves the block that went in the register, `P` the register as it was.
    let (ed, ..) = vim_block_run(four, "^jlyjj^jlp");
    assert!(ed.register_block);
    assert_eq!(ed.register_parts, ["si", "te"]);
    let (ed, ..) = vim_block_run(four, "yiwjj^jlP");
    assert!(!ed.register_block);
    assert_eq!(ed.register, "one");
    let (ed, ..) = vim_block_run(four, "yiwjj^jlgP");
    assert_eq!(ed.register_parts, ["si", "te"]);
    // One `u` takes the whole of it back.
    let (_, got, _) = vim_block_run(short, "yiwll^jlpu");
    assert_eq!(got, short);
    // nvim's `gP` over characters puts what it replaced in the register too.
    let (ed, ..) = vim_block_run("one two\n", "yiwwvegP");
    assert_eq!(ed.register, "two");
}

/// **A block goes whole into the register named for it, and into the ones
/// vim fills beside it** (`:h quote_number`, measured in nvim 0.12):
/// `"cy` holds every line of the block, `"0` holds a block yank, `"1` a
/// block delete over several lines and `"-` one within a line, each put
/// back as a block. `"_` leaves the registers as they were.
#[test]
fn a_vim_block_fills_every_register_it_names_as_a_block() {
    let text = "one two\nthree four\nfive six\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "l^jl\"cyG\"cp",
            "one two\nthree four\nfineve six\n  hr\n",
            (3, 3),
        ),
        ("l^jl\"cyjp", "one two\nthneree four\nfihrve six\n", (2, 3)),
        ("l^jlyjdd\"0P", "one two\nfneive six\n hr\n", (2, 2)),
        (
            "yyl^jl\"cdG\"1p",
            "o two\ntee four\nfineve six\n  hr\n",
            (3, 3),
        ),
        ("yyl^jdG\"-p", "oe two\ntree four\nfive six\n", (3, 2)),
        ("yyl^ldG\"-p", "o two\nthree four\nfineve six\n", (3, 3)),
        ("l^jl\"_dG\"0p", "o two\ntee four\nfive six\n", (3, 2)),
        ("yiwl^jl\"_dGp", "o two\ntee four\nfioneve six\n", (3, 5)),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **A block yank keeps its columns over short lines** (nvim's
/// `block_prep`, measured in nvim 0.12): a line that ends before the block
/// begins is taken as the block's width in spaces, one more after `$`; a
/// line that reaches the block and ends inside it is taken as it is, and
/// padded only where text follows it when put. A delete takes the same.
#[test]
fn a_vim_block_yank_pads_a_line_that_ends_before_it() {
    let text = "abcdefgh\nab\nabcdefgh\na\nabcdefgh\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("ll^jjjjlllyggP", "abcdefcdefgh\nab\nabcdefcdefgh\na     \nabcdefcdefgh\n", (1, 3)),
        ("ll^jjjjllldggP", "abcdefgh\nab\nabcdefgh\na     \nabcdefgh\n", (1, 3)),
        ("ll^jjjj$yggP", "abcdefghcdefgh\nab\nabcdefghcdefgh\na        \nabcdefghcdefgh\n", (1, 3)),
        ("ll^jjjj$ygg$p", "abcdefghcdefgh\nab      \nabcdefghcdefgh\na              \nabcdefghcdefgh\n", (1, 9)),
        (
            "ll^jjjjlllyG$p",
            "abcdefgh\nab\nabcdefgh\na\nabcdefghcdef\n        \n        cdef\n            \n        cdef\n",
            (5, 9),
        ),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **`"0` and `"1` keep a charwise yank or delete that ends in a line
/// break charwise**, as the unnamed register does (measured in nvim): the
/// lone break `ygn` takes on `/^$`, and `v$y`, put by `"0p` into the line,
/// not as a line below it.
#[test]
fn vim_numbered_registers_keep_a_charwise_line_break() {
    let text = "sun moon\n\nred blue\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("/^$\nygn\"0p", "sun moon\n\n\nred blue\n", (2, 1)),
        ("v$yjj\"0p", "sun moon\n\nrsun moon\ned blue\n", (3, 2)),
        ("v$djj\"1p", "\nrsun moon\ned blue\n", (2, 2)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        for c in keys.chars() {
            ed.on_key(match c {
                '\n' => Key::Enter,
                c => Key::Char(c),
            });
        }
        let rope = ed.current_buffer().rope().clone();
        let head = ed.sel.head();
        let line = rope.char_to_line(head);
        let cursor = (line + 1, head - rope.line_to_char(line) + 1);
        assert_eq!(
            (ed.current_buffer().text().as_str(), cursor),
            (want, at),
            "{keys:?}"
        );
    }
}

/// **Insert's `C-r` puts a block register as nvim 0.12 does**: the unnamed
/// one's pieces as lines (`C-r "`, `C-r C-r "`); a register named by its
/// letter or number as a block from the cursor's column down, as
/// `C-r C-o` puts any block, the cursor after its last piece. `C-r C-o`
/// puts lines above the cursor's line, and the Insert is one undo step.
#[test]
fn insert_ctrl_r_puts_a_block_register_as_nvim_does() {
    let text = "sun moon\nab\nred blue\nhot cold\nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "l^jlyjjjA®\"X\u{1b}",
            "sun moon\nab\nred blue\nhot coldun\nbX\nend\n",
            (5, 2),
        ),
        (
            "l^jlyjjjA®®\"X\u{1b}",
            "sun moon\nab\nred blue\nhot coldun\nbX\nend\n",
            (5, 2),
        ),
        (
            "l^jlyjjjA®0X\u{1b}",
            "sun moon\nab\nred blue\nhot coldun\nend     bX\n",
            (5, 10),
        ),
        (
            "l^jlyjjjwi®ø\"X\u{1b}",
            "sun moon\nab\nred blue\nhot uncold\nend bX\n",
            (5, 6),
        ),
        (
            "yjjjwi®ø\"X\u{1b}",
            "sun moon\nab\nsun moon\nab\nXred blue\nhot cold\nend\n",
            (5, 1),
        ),
        ("l^jlyjjjA®ø\"X\u{1b}u", text, (4, 8)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        for c in keys.chars() {
            ed.on_key(match c {
                '^' => Key::Ctrl('v'),
                '®' => Key::Ctrl('r'),
                'ø' => Key::Ctrl('o'),
                '\u{1b}' => Key::Esc,
                c => Key::Char(c),
            });
        }
        let rope = ed.current_buffer().rope().clone();
        let head = ed.sel.head();
        let line = rope.char_to_line(head);
        let cursor = (line + 1, head - rope.line_to_char(line) + 1);
        assert_eq!(
            (ed.current_buffer().text().as_str(), cursor),
            (want, at),
            "{keys:?}"
        );
    }
}

/// **A `.` recorded in a macro repeats once when the macro plays**: the
/// keys the `.` plays are not typed, so they are not recorded too.
#[test]
fn a_dot_in_a_macro_repeats_once() {
    let run = |keys: &str| {
        let mut ed = typed_vim("one two three four five six\nseven eight\n");
        keyed(&mut ed, keys);
        ed.current_buffer().text()
    };
    assert_eq!(run("qadw.q@a"), "five six\nseven eight\n");
    assert_eq!(run("dwqa.q@a"), "four five six\nseven eight\n");
    assert_eq!(run("qadw..q@a"), "\nseven eight\n");
}

/// **A count before vim's Visual `p` puts the register that many times**
/// in the selection's place (measured in nvim), words and lines alike.
#[test]
fn a_counted_visual_put_puts_that_many_copies() {
    let text = "sun moon\nsea sky\n天地\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("yiwjviw2p", "sun moon\nsunsun sky\n天地\n", (2, 6)),
        ("yiwjjv3p", "sun moon\nsea sky\nsunsunsun地\n", (3, 9)),
        ("yyjV2p", "sun moon\nsun moon\nsun moon\n天地\n", (2, 1)),
        ("yiwjV2p", "sun moon\nsun\nsun\n天地\n", (2, 1)),
        (
            "yyjviw2P",
            "sun moon\n\nsun moon\nsun moon\n sky\n天地\n",
            (3, 1),
        ),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **vim's `gp` over the whole file leaves the cursor at the end of the
/// last line** (measured in nvim): the empty line the delete left behind
/// goes, and the cursor past the put goes with it.
#[test]
fn a_visual_gp_over_the_whole_file_ends_on_the_last_line() {
    let text = "wind\nsea sky\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("yyggVGgp", "wind\n", (1, 4)),
        ("yyggVGgP", "wind\n", (1, 4)),
        ("yiwggVGgp", "wind\n", (1, 4)),
        ("jyyggVGgp", "sea sky\n", (1, 7)),
        ("yyggVG2gp", "wind\nwind\n", (2, 4)),
        ("yyGVgp", "wind\nwind\n", (2, 1)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **Naming a register in a block leaves its corner where it stood** past
/// a short line's end (measured in nvim): `l C-v j l "a y` over `sun` and
/// `x` yanks the one column the cursor is in, as plain `y` does, and after
/// `$` the block still runs to every line's end.
#[test]
fn a_register_named_in_a_block_keeps_the_corner() {
    let text = "sun\nx\nmoon\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("lᵛjl\"ayG\"ap", "sun\nx\nmouon\n  \n", (3, 3)),
        ("lᵛjl\"ayG\"aP", "sun\nx\nmuoon\n \n", (3, 2)),
        ("lᵛjlyGp", "sun\nx\nmouon\n  \n", (3, 3)),
        ("ᵛj$\"ayG\"ap", "sun\nx\nmsunoon\n x\n", (3, 2)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **A lone line break put after a last line with none opens an empty
/// line** (measured in nvim, whose written file then ends `moon⏎⏎`): the
/// break the file lacked does not swallow the line put.
#[test]
fn a_line_break_put_at_an_unterminated_end_opens_a_line() {
    let text = "sun\n\nmoon";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("jvyG$p", "sun\n\nmoon\n\n", (3, 4)),
        ("jvyG$2p", "sun\n\nmoon\n\n\n", (3, 4)),
        ("jvyG$gp", "sun\n\nmoon\n\n", (4, 1)),
        ("jvyG$P", "sun\n\nmoo\nn", (3, 3)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **A register named before vim's `v`, `V` or `C-v` is let go** (measured
/// in nvim): the yank goes to the unnamed register, `"ap` then finds `a`
/// empty, and a register named inside Visual mode still counts.
#[test]
fn a_register_named_before_visual_is_let_go() {
    let text = "sun moon\nsea\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("\"aveyj\"ap", text, (2, 1)),
        ("\"aVyj\"ap", text, (2, 1)),
        ("\"aᵛjyj\"ap", text, (2, 1)),
        ("\"aveyjp", "sun moon\nssunea\n", (2, 4)),
        ("v\"ayj\"ap", "sun moon\nssea\n", (2, 2)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **vim's `""` names the unnamed register** (measured in nvim): `""p`
/// puts what `p` puts, over a selection too, and `""y` or `""d` fill `"0`
/// as well, which the unnamed register then holds.
#[test]
fn the_unnamed_register_can_be_named() {
    let text = "sun moon\nsea\nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("yiwj\"\"p", "sun moon\nssunea\nend\n", (2, 4)),
        ("yiwjviw\"\"p", "sun moon\nsun\nend\n", (2, 3)),
        ("\"\"yiwj\"0p", "sun moon\nssunea\nend\n", (2, 4)),
        ("yyj\"\"dd\"0p", "sun moon\nend\nsea\n", (3, 1)),
        ("\"\"yyjp", "sun moon\nsea\nsun moon\nend\n", (3, 1)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **A vim macro may play itself** (measured in nvim): `qaq`, then a
/// recording that ends in `@a`, runs down the lines until its `j` fails on
/// the last one, and a count before it is spent the same way.
#[test]
fn a_vim_macro_plays_itself_until_a_motion_fails() {
    let text = "a1\na2\na3\na4\n";
    for keys in ["qaqqa0xj@aqk@a", "qaqqa0xj@aqk2@a"] {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            ("\n2\n3\n4\n", (4, 1)),
            "{keys}"
        );
    }
    // One that only ever plays itself stops.
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "qbqqb@bq@b");
    assert_eq!(ed.current_buffer().text(), text);
    // `@b` recorded into `a` is the two keys typed, not `b`'s keys as well.
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "qbxqqa@bq@a");
    assert_eq!(ed.current_buffer().text(), "\na2\na3\na4\n");
}

/// **vim's Visual `p` from an empty register still takes the selection**
/// (measured in nvim, which deletes before it finds nothing to put): into
/// the unnamed register for `p`, as `d` would, and into none for `P`; a
/// block goes the same way.
#[test]
fn a_visual_put_from_an_empty_register_takes_the_selection() {
    let text = "sun moon\nsea sky\nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("0jviw\"bp", "sun moon\n sky\nend\n", (2, 1)),
        ("0yiwjviw\"bpp", "sun moon\n seasky\nend\n", (2, 4)),
        ("0yiwjviw\"bPp", "sun moon\n sunsky\nend\n", (2, 4)),
        ("0yiwjV\"bpp", "sun moon\nend\nsea sky\n", (3, 1)),
        ("0yiwjlᵛjl\"bpp", "sun moon\ns easky\ne nd\n", (2, 3)),
        ("0yiwjlᵛjl\"bPp", "sun moon\ns sunsky\ne\n", (2, 5)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(
            (ed.current_buffer().text().as_str(), vim_at(&ed)),
            (want, at),
            "{keys}"
        );
    }
}

/// **A macro played by a `:normal` inside a macro runs where `:normal`
/// stands** (measured in nvim): its keys are not left for the macro outside
/// to press after the `:normal` is done. The ceiling on macros played inside
/// macros counts how deep they go, not how many play.
#[test]
fn a_macro_played_by_normal_inside_a_macro_runs_in_place() {
    let mut ed = typed_vim("pen\ncup\nhat\n");
    feed_vim(&mut ed, "qbxqu");
    feed_vim(&mut ed, "qa:%norm @b⏎q");
    feed_vim(&mut ed, "u@a");
    assert_eq!(ed.current_buffer().text(), "en\nup\nat\n");
    let mut ed = typed_vim("pen\n");
    feed_vim(&mut ed, "qbAy⎋q");
    feed_vim(&mut ed, "qa@b@bq");
    let before = ed.current_buffer().text().matches('y').count();
    feed_vim(&mut ed, "5001@a");
    let after = ed.current_buffer().text().matches('y').count();
    assert_eq!(after - before, 10_002, "every play plays");
}

/// **vim's put writes the file's own line breaks** (nvim keeps lines, and
/// writes a CRLF file's with CRLF): lines yanked in a LF file go into a
/// CRLF one as CRLF, by `p`, Visual `p` and Insert `C-r`.
#[test]
fn a_vim_put_writes_the_line_breaks_of_the_file_it_goes_into() {
    let dir = tmp().join(format!("yumete-put-ending-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (lf, crlf) = (dir.join("lf.txt"), dir.join("crlf.txt"));
    for (keys, want) in [
        ("p", "ab\r\nsun\r\nmoon\r\ncd\r\n"),
        ("Vp", "sun\r\nmoon\r\ncd\r\n"),
        ("oʳ\"⎋", "ab\r\nsun\r\nmoon\r\n\r\ncd\r\n"),
    ] {
        std::fs::write(&lf, "sun\nmoon\n").unwrap();
        std::fs::write(&crlf, "ab\r\ncd\r\n").unwrap();
        let mut ed = Editor::new();
        ed.open_file(&lf).unwrap();
        ed.execute(":keymap vim").unwrap();
        feed_vim(&mut ed, "yj");
        ed.open_file(&crlf).unwrap();
        for c in keys.chars() {
            match c {
                'ʳ' => {
                    ed.on_key(Key::Ctrl('r'));
                }
                c => feed_vim(&mut ed, &c.to_string()),
            }
        }
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A line break put at the very end of a file with no final break starts
/// a last line of its own** (nvim writes `three\n\n`), by a multi-line `:s`
/// and by one that goes a line at a time.
#[test]
fn a_break_put_at_the_end_of_an_unterminated_file_makes_a_line() {
    for command in ["%s/\\n/\\r/g", "3s/$/\\r/"] {
        assert_eq!(
            substituted("ink,\npen,\npaper", command),
            "ink,\npen,\npaper\n\n",
            "{command}"
        );
    }
    assert_eq!(
        substituted("ink\r\npaper", "%s/\\n/\\r/g"),
        "ink\r\npaper\r\n\r\n"
    );
}

/// **A vim put into a file with both kinds of line break keeps the
/// register's breaks** (nvim reads such a file as `unix`, the `\r` part of
/// its lines): a put changes them only between a CRLF and a LF file.
#[test]
fn a_vim_put_into_a_file_of_mixed_line_breaks_keeps_its_breaks() {
    for (text, keys, want) in [
        ("oak\r\nelm\r\nash\n", "Gyyp", "oak\r\nelm\r\nash\nash\n"),
        ("oak\nelm\nash\r\n", "Gyyp", "oak\nelm\nash\r\nash\r\n"),
        (
            "oak\r\nelm\nash\r\nfir\n",
            "Vjdp",
            "ash\r\noak\r\nelm\nfir\n",
        ),
        (
            "oak\r\nelm\nash\r\nfir\n",
            "yjGp",
            "oak\r\nelm\nash\r\nfir\noak\r\nelm\n",
        ),
    ] {
        let mut ed = Editor::new();
        ed.add_buffer(crate::Buffer::from_text(text));
        ed.execute(":keymap vim").unwrap();
        feed_vim(&mut ed, &format!("gg{keys}"));
        assert_eq!(ed.current_buffer().text(), want, "{text:?} {keys}");
    }
}

/// **vim's `@` of a register never set fails like a motion** (measured in
/// nvim): it ends the macro playing it and the rest of a `:normal` line,
/// while a macro that ran that `:normal` goes on after it. One `qaq` set to
/// nothing plays nothing, and the keys after it run.
#[test]
fn playing_an_empty_register_ends_what_plays_it() {
    let mut ed = typed_vim("@zAx\u{1b}\nreed\n");
    feed_vim(&mut ed, "\"qy$j@q");
    assert_eq!(ed.current_buffer().text(), "@zAx\u{1b}\nreed\n");
    feed_vim(&mut ed, ":normal @zAy⏎");
    assert_eq!(ed.current_buffer().text(), "@zAx\u{1b}\nreed\n");
    let mut ed = typed_vim(":normal @zAy\nAw\u{1b}\nreed\n");
    feed_vim(&mut ed, "\"a2yyjj@a");
    assert_eq!(
        ed.current_buffer().text(),
        ":normal @zAy\nAw\u{1b}\nreedw\n"
    );
    let mut ed = typed_vim("kite sail\n");
    feed_vim(&mut ed, "qaq:normal x@ax⏎");
    assert_eq!(ed.current_buffer().text(), "te sail\n");
    let mut ed = typed_vim("xyz\nxyz\nxyz\n");
    feed_vim(&mut ed, "qaqqbx@ajxq@b");
    assert_eq!(ed.current_buffer().text(), "yz\nz\nyz\n");
    assert_eq!(vim_at(&ed), (3, 1));
}

/// **A key binding whose keys play a macro, pressed while a macro
/// replays, plays it in place and reads its keys as vim's** (measured in
/// nvim with `nmap <C-q> @bj`): `b` deletes a character before the
/// binding's `j`, as `x` in Normal mode does, on every line the outer macro
/// reaches.
#[test]
fn a_binding_that_plays_a_macro_plays_it_in_place_inside_a_macro() {
    let mut ed = typed_vim("pen\ncup\nhat\nmug\n");
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("C-q".to_string(), "@@bj".to_string());
    ed.set_key_aliases(aliases);
    feed_vim(&mut ed, "Gqbxqgg");
    feed_vim(&mut ed, "qaA1⎋");
    ed.on_key(Key::Ctrl('q'));
    feed_vim(&mut ed, "A2⎋q");
    assert_eq!(ed.current_buffer().text(), "pen\ncup2\nhat\nug\n");
    feed_vim(&mut ed, "j@a");
    assert_eq!(ed.current_buffer().text(), "pen\ncup2\nhat\nug2\n");
    assert_eq!(vim_at(&ed), (4, 3));
}

/// **A failing motion ends the keys of a binding under the vim keymap,
/// and the macro playing it** (measured in nvim with `nmap <C-q> jA!<Esc>`):
/// on the last line the `j` fails and the `A!` after it never runs, and a
/// macro of the binding stops at that round.
#[test]
fn a_failing_motion_ends_the_binding_and_its_macro() {
    let bound = || {
        let mut ed = typed_vim("ab\ncd\nef\n");
        let mut aliases = std::collections::HashMap::new();
        aliases.insert("C-q".to_string(), "@jA!\u{1b}".to_string());
        ed.set_key_aliases(aliases);
        ed
    };
    let mut ed = bound();
    feed_vim(&mut ed, "G");
    ed.on_key(Key::Ctrl('q'));
    assert_eq!(ed.current_buffer().text(), "ab\ncd\nef\n");
    assert_eq!(vim_at(&ed), (3, 1));
    let mut ed = bound();
    feed_vim(&mut ed, "qq");
    ed.on_key(Key::Ctrl('q'));
    feed_vim(&mut ed, "q4@q");
    assert_eq!(ed.current_buffer().text(), "ab\ncd!\nef!\n");
    assert_eq!(vim_at(&ed), (3, 3));
}

/// **A binding that plays a macro that presses the binding stops** (vim's
/// `E223`), saying so, instead of taking the stack and the editor with it.
#[test]
fn a_binding_that_presses_itself_through_a_macro_stops() {
    let mut ed = typed_vim("one\ntwo\nthree\n");
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("C-k".to_string(), "@@aj".to_string());
    ed.set_key_aliases(aliases);
    feed_vim(&mut ed, "qa");
    ed.on_key(Key::Ctrl('k'));
    feed_vim(&mut ed, "q");
    ed.on_key(Key::Ctrl('k'));
    assert_eq!(ed.status(), say!("macro.too-deep", Editor::BINDING_DEPTH));
    assert_eq!(ed.current_buffer().text(), "one\ntwo\nthree\n");
    // The keys still to press were given up, and the next ones work.
    feed_vim(&mut ed, "jx");
    assert_eq!(ed.current_buffer().text(), "one\nwo\nthree\n");
}

/// **vim's `Vp` from an empty register leaves the cursor at the start of
/// the line** (measured in nvim): the lines go, nothing is put, and the
/// cursor stands at the very start of the line that came up, wanting that
/// column after.
#[test]
fn linewise_put_from_an_empty_register_goes_to_the_line_start() {
    let mut ed = typed_vim("red fox jumps\nblue owl sings\ngrey cat naps\n");
    feed_vim(&mut ed, "jwwVp");
    assert_eq!(ed.current_buffer().text(), "red fox jumps\ngrey cat naps\n");
    assert_eq!(vim_at(&ed), (2, 1));
    feed_vim(&mut ed, "k");
    assert_eq!(vim_at(&ed), (1, 1));
}

/// **vim's count may come before a register's name**: `3"ap` is `"a3p`,
/// and counts on both sides multiply (`2"a3p` puts six), each measured in
/// nvim `--clean`. helix lets a count before `"` go.
#[test]
fn vim_a_count_before_the_register_name_counts() {
    for (keys, want) in [
        ("\"ayyj3\"ap", "ab\ncd\nab\nab\nab\n"),
        ("\"ayyj\"a3p", "ab\ncd\nab\nab\nab\n"),
        ("\"ayyj2\"a3p", "ab\ncd\nab\nab\nab\nab\nab\nab\n"),
        ("2\"ayyj\"ap", "ab\ncd\nab\ncd\n"),
    ] {
        let mut ed = typed_vim("ab\ncd\n");
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().rope().to_string(), want, "{keys}");
    }
    let mut ed = typed("ab\ncd\n");
    press(&mut ed, "gg");
    press(&mut ed, "x\"ay3\"ap");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "ab\nab\ncd\n",
        "helix"
    );
}
