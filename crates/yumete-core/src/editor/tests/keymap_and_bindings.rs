//! Keymaps and bindings: the helix and vim presets, flavours, bindings and
//! aliases, groups and menus, the hint row and the key lists.

use super::*;

#[test]
fn the_retired_keys_say_what_replaced_them() {
    // Warning: `*` simply *is* `g/` (#404): a key spelled the same in vi, in
    // Helix and here, doing the same thing, does not need a phrasebook entry —
    // a hint that could have done the job costs a keystroke and teaches nothing.
    // The phrasebook is for the keys we deliberately spell differently.

    // **`Enter` is silent** (#353). Standing on a footnote the panel names
    // the key that follows it, which is where a reader looking for one looks.
    let mut ed = typed("那年冬天。\n");
    ed.on_key(Key::Enter);
    assert!(ed.status().is_empty(), "{}", ed.status());

    // Warning: **`gw` 是 helix 的 `gw`：跳轉標籤**（#406）。查定義在 `gD`（#355）；
    // helix 使用者按 `gw` 問的**不是查定義**，給他們一句「它搬家了」是一個看起來像
    // 答案而答錯了問題的回答。搬家那句話只留給真正搬了家的鍵。
    let mut ed = typed("那年冬天。\n");
    press(&mut ed, "gw");
    assert!(
        !ed.status().contains("gD"),
        "gw 不再談查定義：{}",
        ed.status()
    );
}

#[test]
fn a_key_with_an_owner_speaks_and_one_without_stays_quiet() {
    // Warning: **綁了的鍵照舊說它該說的話，没綁的一個字都不說。** 没有一本猜
    // 「你想按的是哪個鍵」的對照簿（按 `C-r` 答「重做是 U」那一族）。
    let ask = |key: Key| {
        let mut ed = typed("那年冬天。\n");
        ed.on_key(key);
        assert_eq!(
            ed.current_buffer().text(),
            "那年冬天。\n",
            "{}",
            ed.status()
        );
        assert_eq!(ed.mode(), Mode::Normal, "{}", ed.status());
        ed.status().to_string()
    };
    // **`(` 和 `)` 有主人**（#405 Phase 3：換一段當主選區）——它們說的是自己做了
    // 什麼（「本來就只有一處選區」），不是猜你想按哪個鍵。
    for key in ['(', ')'] {
        let said = ask(Key::Char(key));
        assert!(said.contains('一'), "{key}: {said}");
    }
    // 没綁的那幾個：一個字都不說。
    // (`C-c` comments, as helix's.)
    for key in [Key::Ctrl('r'), Key::Char('0')] {
        assert_eq!(ask(key), "", "{key:?}");
    }
    // `0` 在計數裏照舊是數字，這一條没動。
    let mut ed = typed("那年冬天。\n");
    press(&mut ed, "gg20l");
    assert!(
        ed.status().is_empty(),
        "a count swallows it: {}",
        ed.status()
    );
}

#[test]
fn the_case_keys_moved_under_one_prefix() {
    // §5.2.3 ②: Helix spends three top-level keys on an operation that is
    // the identity on 漢字. Here they are a group, and the three top-level
    // keys Helix gives it are unbound.
    let lower = |keys: &str| {
        let mut ed = typed("Hello World\n");
        press(&mut ed, keys);
        ed.current_buffer().text()
    };
    assert_eq!(lower("x`l"), "hello world\n");
    assert_eq!(lower("x`u"), "HELLO WORLD\n");
    assert_eq!(lower("x``"), "hELLO wORLD\n");
    // Warning: **`~` is the third member, not a hint about the group** (#404).
    // It does what it does in vi and in Helix — switch the case of the
    // selection — which is exactly `` ` `` `` ` ``. The group keeps the other
    // two.
    let mut ed = typed("Hello World\n");
    press(&mut ed, "x~");
    assert_eq!(ed.current_buffer().text(), "hELLO wORLD\n");
    // Helix's 轉大寫 is `Alt-\``, which we do **not** have. An unbound key says
    // nothing at all: a hint assumes the reader's intent, and that is wrong.
    // The group's own menu is where a reader meets those keys.
    let mut ed = typed("Hello World\n");
    ed.on_key(Key::Alt('`'));
    assert_eq!(ed.status(), "", "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "Hello World\n", "也没動稿子");
}

#[test]
fn the_space_menu_opened_by_backslash_is_signed_with_it() {
    // Under vim with `vim_space_menu` off, `\` opens the Space menu, and the
    // sign and the title say `\`, not `␣`.
    let mut ed = typed_vim("那年冬天。\n");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    press(&mut ed, "\\");
    assert_eq!(ed.typed_so_far(), "\\");
    let Hint::Keys(title, _) = ed.hint() else {
        panic!("{:?}", ed.hint())
    };
    assert_eq!(title, "\\");
    // The flavour puts the menu back on Space, and the sign with it.
    let mut ed = typed_vim("那年冬天。\n");
    press(&mut ed, " ");
    assert_eq!(ed.typed_so_far(), "␣");
    // vim's case menu is `` g` ``, and the table menu is under Space.
    press(&mut ed, "\u{1b}g`");
    assert_eq!(ed.typed_so_far(), "g`");
    press(&mut ed, "\u{1b} t");
    assert_eq!(ed.typed_so_far(), "␣t");
}

/// **`:help` 教的鍵要和真的綁法一致**。
///
/// 那張表是按**位置**讀的（`u U` 撤銷/重做），所以巨集那一行寫 `Q q`：`Q` 錄、
/// `q` 放。那兩個鍵自己的註釋寫着「調換了的一對是最糟的那一種分歧：按錯了不是没
/// 反應，它開始錄，蓋掉你本來要放的那一段」。表格那一組同理：它在空格選單裏，這一
/// 頁不寫 `t r`、`t s`。
#[test]
fn the_help_page_names_keys_that_are_really_bound() {
    let mut ed = typed("那年冬天\n");
    ed.execute(":help").unwrap();
    let page = ed.current_buffer().rope().to_string();
    assert!(
        page.contains("`Q q`"),
        "巨集那一對寫反了：{}",
        &page[..200.min(page.len())]
    );
    assert!(!page.contains("`q Q`"));

    // 表格那一組：`:help table` 裏每一條都要帶空格鍵。
    let mut ed = typed("那年冬天\n");
    ed.execute(":help table").unwrap();
    let page = ed.current_buffer().rope().to_string();
    for stale in ["`t r", "`t s", "`t/ ", "`t i", "`t y", "`t o"] {
        assert!(!page.contains(stale), "{stale:?} 還是舊寫法：\n{page}");
    }
    assert!(page.contains("␣t"), "{page}");
}

#[test]
fn the_keys_a_keyboard_has_are_not_swallowed() {
    // PageUp/PageDown reach the editor: the table that turns a terminal's
    // keys into the editor's has a line for them, or they fall off the end in
    // every mode. `C-a`/`C-e` are the `:` line's there, and Insert does not
    // swallow them.
    let mut ed = loaded(&"一行\n".repeat(200));
    ed.set_page(20, 80);
    ed.execute("1").unwrap();
    ed.on_key(Key::PageDown);
    assert!(ed.cursor_line() > 10, "a page down: {}", ed.cursor_line());
    let down = ed.cursor_line();
    ed.on_key(Key::PageUp);
    assert!(ed.cursor_line() < down, "and a page back");

    // …and in Insert, without leaving it.
    ed.on_key(Key::Char('i'));
    let was = ed.cursor_line();
    ed.on_key(Key::PageDown);
    assert!(ed.cursor_line() > was, "a page down while typing");
    assert_eq!(ed.mode(), Mode::Insert, "and still typing");
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Ctrl('a'));
    assert_eq!(
        ed.cursor(),
        crate::motion::line_start(ed.current_buffer().rope(), ed.cursor()),
        "C-a is the line's start, as it is on the `:` line"
    );
    ed.on_key(Key::Ctrl('e'));
    assert_eq!(
        ed.cursor(),
        crate::motion::line_end(ed.current_buffer().rope(), ed.cursor())
    );
}

/// **A bound command line is heard** (e.g. `"C-q" = ":quit"`): its quit
/// leaves, as a run of keys reaching `:quit` does, and its error is shown.
/// Neither is dropped.
#[test]
fn a_bound_quit_leaves_and_a_bound_error_is_said() {
    let bind = |left: &str, right: &str| {
        let mut ed = Editor::new();
        let mut aliases = std::collections::HashMap::new();
        aliases.insert(left.to_string(), right.to_string());
        ed.set_key_aliases(aliases);
        ed
    };
    let mut ed = bind("Q", ":quit");
    assert_eq!(
        ed.on_key(Key::Char('Q')),
        KeyOutcome::Quit,
        "a bound :quit leaves"
    );
    let mut ed = bind("Q", "@:quit\n");
    assert_eq!(
        ed.on_key(Key::Char('Q')),
        KeyOutcome::Quit,
        "so does a run of keys that types it"
    );
    let mut ed = bind("Q", ":no-such-command");
    assert_eq!(ed.on_key(Key::Char('Q')), KeyOutcome::Continue);
    assert!(!ed.status().is_empty(), "the error is said");
    // A modified buffer is not left by a bound :quit either, and says why.
    let mut ed = bind("Q", ":quit");
    type_keys(&mut ed, "ix");
    ed.on_key(Key::Esc);
    assert_eq!(ed.on_key(Key::Char('Q')), KeyOutcome::Continue);
    assert!(!ed.status().is_empty(), "{}", ed.status());
}

/// **An action does the same under either preset**: its keys are helix's.
/// Under the vim preset `delete_selection` does not play vim's `d`, which
/// waits for a motion, nor `redo` vim's `U`.
#[test]
fn actions_mean_the_same_under_the_vim_preset() {
    let mut ed = typed("abc\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("Q".to_string(), "delete_selection".to_string());
    aliases.insert("K".to_string(), "redo".to_string());
    ed.set_key_aliases(aliases);
    press(&mut ed, "gg0");
    ed.on_key(Key::Char('Q'));
    assert_eq!(
        ed.current_buffer().text(),
        "bc\n",
        "deleted, not waiting for a motion"
    );
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "abc\n");
    ed.on_key(Key::Char('K'));
    assert_eq!(ed.current_buffer().text(), "bc\n", "redone");
    assert_eq!(
        ed.key_preset(),
        yumete_cjk::KeyPreset::Vim,
        "and the preset is back"
    );
}

/// **A one-key binding acts on every cursor** (`"C-q" = "@w"`): which
/// cursors a key acts on is decided after the binding swaps it, not from the
/// key pressed.
#[test]
fn a_one_key_binding_moves_every_cursor() {
    let mut ed = typed("one two\nthree four\n");
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("C-q".to_string(), "@w".to_string());
    ed.set_key_aliases(aliases);
    press(&mut ed, "gg");
    press(&mut ed, "C");
    assert_eq!(ed.sel.len(), 2);
    ed.on_key(Key::Ctrl('q'));
    press(&mut ed, "d");
    assert_eq!(
        ed.current_buffer().text(),
        "two\nfour\n",
        "both cursors moved a word"
    );
}

/// **A bound name runs that command, whatever the preset**: a vim-only
/// command bound under helix's keymap does vim's thing, and a count reaches
/// it.
#[test]
fn a_bound_command_runs_by_name_under_either_preset() {
    let mut ed = typed("one two three four\n");
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("K".to_string(), "move_next_word_start".to_string());
    ed.set_key_aliases(aliases);
    press(&mut ed, "gg");
    press(&mut ed, "2K");
    let (from, to) = ed.selection();
    let picked: String = ed.current_buffer().rope().slice(from..to).to_string();
    let mut plain = typed("one two three four\n");
    press(&mut plain, "gg2w");
    let (a, b) = plain.selection();
    assert_eq!(
        picked,
        plain.current_buffer().rope().slice(a..b).to_string(),
        "a count reaches the command, as `2w`"
    );
    press(&mut ed, ";");
    // vim's `X`, under the helix preset, where `X` is something else.
    assert!(ed.run_normal("delete_char_backward"));
    assert_eq!(
        ed.current_buffer().text(),
        "one tw three four\n",
        "vim's X: the character before the cursor"
    );
}

#[test]
fn key_aliases_remap_normal_mode_keys() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "abc");
    ed.on_key(Key::Esc);

    // Remap `q` to behave as `d` (delete). Keys say they are keys (`@`).
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("q".to_string(), "@d".to_string());
    ed.set_key_aliases(aliases);

    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('q')); // aliased to `d` → deletes 'a'
    assert_eq!(ed.current_buffer().text(), "bc");
}

/// **A binding may say what it does, not which key does it** (#429): an
/// action's name, a `:command`, or keys.
#[test]
fn a_binding_takes_an_action_name_or_a_command_or_keys() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "abc");
    ed.on_key(Key::Esc);
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("q".to_string(), "delete_selection".to_string());
    aliases.insert("Z".to_string(), ":goto 1".to_string());
    aliases.insert("Y".to_string(), "@gl".to_string());
    ed.set_key_aliases(aliases);

    // A name: what `d` does today, whatever key that is tomorrow.
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('q'));
    assert_eq!(ed.current_buffer().text(), "bc");

    // Keys still work, so every keymap written before this goes on working.
    ed.on_key(Key::Char('Y'));
    assert_eq!(ed.cursor(), 1, "gl went to the end of the line");

    // And a command line runs as though typed.
    ed.on_key(Key::Char('Z'));
    assert_eq!(ed.cursor(), 0);

    // Every name in the table is spelled the way the table spells it — a
    // typo here would be silently played as keys into the manuscript.
    for action in yumete_cjk::actions::ALL {
        assert!(
            yumete_cjk::actions::action(action.name).is_some(),
            "{} is not findable by its own name",
            action.name
        );
    }
}

/// **An action whose key is a chord is carried out, not dropped.** A chord
/// has no letter of its own, so the table spells it as the control byte it is
/// (`"\u{1b}"` is Esc, `"\u{1}"` is `C-a`) — and the player must send it as
/// that key, not as `Key::Char`, which the editor answers with nothing.
/// Otherwise the named actions `:keymap-actions` lists are bindable and dead:
/// binding a key to `increment` simply does nothing.
#[test]
fn an_action_bound_to_a_chord_is_really_pressed() {
    let mut ed = typed("第 7 章");
    press(&mut ed, "ggll");
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("q".to_string(), "increment".to_string());
    aliases.insert("Q".to_string(), "decrement".to_string());
    aliases.insert("z".to_string(), "collapse_selection".to_string());
    ed.set_key_aliases(aliases);

    ed.on_key(Key::Char('q'));
    assert_eq!(
        ed.current_buffer().text(),
        "第 8 章",
        "increment did nothing"
    );
    ed.on_key(Key::Char('Q'));
    ed.on_key(Key::Char('Q'));
    assert_eq!(
        ed.current_buffer().text(),
        "第 6 章",
        "decrement did nothing"
    );

    // …and the one that is Esc rather than a `C-` chord.
    ed.on_key(Key::Char('x'));
    assert!(ed.span().1 > ed.span().0, "x selected nothing to collapse");
    ed.on_key(Key::Char('z'));
    assert_eq!(ed.span().0, ed.span().1, "collapse_selection did nothing");
    // Warning: **That action's key is `;`** — Esc does not collapse, as in
    // helix.
}

/// **没綁的鍵就是没反應**。
///
/// 没有一本「別的編輯器那個鍵在我們這兒叫什麼」的對照簿：按 `$` 不答「行尾是
/// gl」，按 `@` 不答「重放宏是 q」。這一類提示是多餘的——比如按了 D 之後提示應
/// 該按 alt-d，這個提示假設了使用者的意圖，這是不對的。
#[test]
fn an_unbound_key_says_nothing_at_all() {
    // 一個鍵一個編輯器：`Z` 是 helix 的黏滯視圖前綴，連着按會讀成 `ZD` 那一串，
    // 而「`ZD` 爲無效按鍵組合」報的是手指真按出來的東西，不是猜意圖——留着的。
    // With the flavour off: `$`, `^` and `D` are flavour keys at the factory.
    let quiet = |key: Key| {
        let mut ed = typed("一行字\n");
        ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
        ed.goto_line(1);
        ed.on_key(key);
        assert_eq!(ed.status(), "", "{key:?} 不許説話");
        assert_eq!(ed.current_buffer().text(), "一行字\n", "也不許動稿子");
    };
    for c in ['$', '^', '@', '+', '-', '\\', 'D'] {
        quiet(Key::Char(c));
    }
    // `A-`` is helix's uppercase (the case menu is the flavour's), so it is
    // not here.
    // `C-c` comments, as helix's.
    quiet(Key::Ctrl('r'));
    // `0` 照舊是數字（有計數在走的時候），這一條没動。
    let mut ed = typed("一行字\n");
    press(&mut ed, "gg20l");
    assert_eq!(ed.status(), "", "{}", ed.status());
}

/// **A bare count gets a panel of its own**: typing `10` shows `10` on the
/// HUD, with a shortcut hint panel for what a count does.
///
/// Only the keys where N means something other than 「do it N times」: 57 keys
/// take a count, and a panel listing all of them is the whole keymap again.
#[test]
fn a_bare_count_lists_the_keys_where_the_number_is_not_a_repeat() {
    let mut ed = Editor::new();
    press(&mut ed, "10");
    let (title, rows) = ed.pending_menu().expect("a count is a sequence too");
    assert_eq!(title, say!("hint.count.title", 10));
    // The count is written into every row: this panel exists to say what *this*
    // number does, not what a number does.
    assert!(rows.iter().all(|(_, what)| what.contains("10")), "{rows:?}");
    let keys: Vec<&str> = rows.iter().map(|(k, _)| k.as_ref()).collect();
    assert_eq!(
        keys,
        ["J", "gg", "G", "A-.", "gt gc gb", "…"],
        "helix spelling"
    );

    // Warning: **The vim keymap differs by two rows**: repeating an `f`/`t` is
    // `;` there, and under helix `;` collapses the selection instead; and the
    // screen rows are vim's own `H M L` (`gt gc gb` work there too). The rows
    // name the keys the commands are on, not a table per keymap.
    let mut ed = Editor::new();
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "10");
    let (_, rows) = ed.pending_menu().expect("the same panel, vim's spelling");
    let keys: Vec<&str> = rows.iter().map(|(k, _)| k.as_ref()).collect();
    assert_eq!(keys, ["J", "gg", "G", ";", "H M L", "…"]);

    // It goes the moment the count is spent.
    let mut ed = Editor::new();
    press(&mut ed, "10j");
    assert!(ed.pending_menu().is_none(), "the count was spent");
}

#[test]
fn a_key_alias_may_name_a_sequence() {
    // Warning: **The example is `kJ`** — joining upwards, two keys, which is
    // what makes it an example worth having here. `J` is helix's join and
    // there is no `gK` (it is in neither vim nor helix).
    let mut ed = typed("上一句\n下一句\n");
    ed.goto_line(2);
    let mut aliases = std::collections::HashMap::new();
    aliases.insert("z".to_string(), "@kJ".to_string());
    ed.set_key_aliases(aliases);
    ed.on_key(Key::Char('z'));
    assert_eq!(ed.current_buffer().text(), "上一句下一句\n");
}

#[test]
fn an_alias_that_names_itself_does_not_spin() {
    let mut ed = typed("abc\n");
    ed.goto_line(1);
    let mut aliases = std::collections::HashMap::new();
    // `x` stands for `xx` — which stands for `xx`, and so on.
    aliases.insert("x".to_string(), "@xx".to_string());
    ed.set_key_aliases(aliases);
    ed.on_key(Key::Char('x'));
    // It runs once, one level deep, and comes back.
    assert!(!ed.current_buffer().text().is_empty());
}

/// **幾條容易漏的邊角，各釘一格**。
///
/// 下面每一個斷言都是一支只走常路的測試擋不住的——擋不住的理由各寫在旁邊。
#[test]
fn what_the_night_review_caught() {
    // ── 一、vim 的 `V` 之後 `y`/`p` 不再是整行（今夜改出來的回歸）。
    //    「整行」全樹只有一處守着，而新那一段寫在它前面並且 return。
    let mut ed = typed("alpha\nbeta\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggVly");
    press(&mut ed, "jp");
    assert_eq!(
        ed.current_buffer().text(),
        "alpha\nbeta\nalpha\n",
        "V 之後 y 取整行"
    );
    assert!(!ed.vim_lines, "`vim_lines` 要花掉，不然下一個 d 拿它當整行");

    // ── 二、可視模式裏打的數字不許漏到下一個鍵。
    let mut ed = typed("Alpha\n甲\n乙\n丙\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggv2u");
    press(&mut ed, "j");
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.sel.head()),
        1,
        "那個 2 被 u 花掉了，j 只走一行"
    );

    // ── 三、使用者自己綁的鍵不搶。
    let mut ed = typed("alpha beta\n");
    ed.execute(":keymap vim").unwrap();
    ed.set_key_aliases([("p".to_string(), "@gl".to_string())].into_iter().collect());
    press(&mut ed, "ggvlp");
    assert_eq!(
        ed.current_buffer().text(),
        "alpha beta\n",
        "走別名，不是換寄存器"
    );

    // ── 四、`A-x` 在「正好是整行」的選區上不許動。照抄 helix 的 `end != range.to()`
    //    要記得半開與閉的差別，否則每一次都退掉最後一行。兩頭都在行中間的選區撞
    //    不到這一條。
    let mut ed = typed("一二三\n四五六\n七八九\n");
    press(&mut ed, "ggxx");
    let whole = ed.selection();
    ed.on_key(Key::Alt('x'));
    assert_eq!(ed.selection(), whole, "已經是整行，一個字都不動");

    // ── 五、`A-_` 要併得了首尾相接的兩段，不只是「隔着字的不併」。
    let mut ed = typed("一二三四\n");
    ed.sel.rebuild(
        vec![
            crate::selection::Range::new(0, 1),
            crate::selection::Range::new(2, 3),
        ],
        0,
    );
    assert_eq!(ed.sel.len(), 2);
    ed.on_key(Key::Alt('_'));
    assert_eq!(ed.sel.len(), 1, "首尾相接的要併起來");

    // ── 六、`3O` 打出來的東西：`O` 那一路的落點和 `3o` 一樣要算對。
    let vim_open = |steps: &str, text: &str| {
        let mut ed = typed("X\n");
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        press(&mut ed, steps);
        press(&mut ed, text);
        ed.on_key(Key::Esc);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(vim_open("3O", "hi"), "hi\nhi\nhi\nX\n");
    assert_eq!(vim_open("3o", "hi"), "X\nhi\nhi\nhi\n");

    // ── 七、`3o` 整段算一個命令，`u` 一下全回去（`add_blank_line` 自己 snapshot，
    //    不是三下）。
    let mut ed = typed("X\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg3o");
    press(&mut ed, "hi");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "X\nhi\nhi\nhi\n");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "X\n", "一下全回去");

    // ── 八、没花掉的插入計數不許記到下一次插入上。
    let mut ed = typed("X\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg5i");
    press(&mut ed, "ab");
    ed.execute(":new").unwrap();
    press(&mut ed, "cc");
    press(&mut ed, "Q");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "Q", "5 不許跟到 cc 上");

    // ── 九、`md`*c*/`ds`*c* 要認括號那一族，和 `mi`*c* 一樣。
    let off = |steps: &str| {
        let mut ed = typed("（甲乙）\n");
        press(&mut ed, "gg2l");
        press(&mut ed, steps);
        ed.current_buffer().text().to_string()
    };
    assert_eq!(off("md("), "甲乙\n", "按半角括號找得到全角的");
    assert_eq!(off("mr(《"), "《甲乙》\n", "mr 同理");
    let mut ed = typed("「甲乙」\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg2lds[");
    assert_eq!(
        ed.current_buffer().text(),
        "甲乙\n",
        "vim 的 ds[ 也管這一族"
    );

    // ── 十、`]空格` 每一段各加一條、吃計數、不動選區。
    let mut ed = typed("甲\n乙\n");
    press(&mut ed, "ggvl");
    let was = ed.selection();
    press(&mut ed, "]\u{20}");
    assert_eq!(ed.selection(), was, "選區一個字都不動");
    let mut ed = typed("甲\n");
    press(&mut ed, "gg3]\u{20}");
    assert_eq!(ed.current_buffer().text(), "甲\n\n\n\n", "3]空格 加三條");

    // ── 十一、提示行那張動作表要收 `ge`/`gE`（算子真的認它們）。
    let mut ed = typed("alpha beta gamma\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    press(&mut ed, "d");
    let said = match ed.hint() {
        crate::editor::Hint::Says(text) => text,
        other => panic!("該是一句話：{other:?}"),
    };
    assert!(said.contains("ge"), "漏了 ge：{said}");
}

/// **插入態的四個和弦**（對齊 helix）。
///
/// `Key::Ctrl(_) | Key::Alt(_) => {}` 那一條兜底不許把它們收了：`C-h`（退格）、
/// `C-j`（換行）、`C-d`（往後刪一個字）、`A-d`（往後刪一個詞）。前三個是終端在
/// vi 之前就這麼發的控制碼，helix 的插入態也都綁着。
#[test]
fn the_four_chords_insert_mode_used_to_swallow() {
    let run = |steps: &dyn Fn(&mut Editor)| {
        let mut ed = typed("alpha beta\n");
        press(&mut ed, "gg");
        steps(&mut ed);
        ed.current_buffer().text().to_string()
    };
    // `C-h` 退格。
    assert_eq!(
        run(&|ed| {
            press(ed, "ll");
            ed.on_key(Key::Char('i'));
            ed.on_key(Key::Ctrl('h'));
        }),
        "apha beta\n"
    );
    // `C-j` 換行。
    assert_eq!(
        run(&|ed| {
            press(ed, "ll");
            ed.on_key(Key::Char('i'));
            ed.on_key(Key::Ctrl('j'));
        }),
        "al\npha beta\n"
    );
    // `C-d` 往後刪一個字。
    assert_eq!(
        run(&|ed| {
            ed.on_key(Key::Char('i'));
            ed.on_key(Key::Ctrl('d'));
        }),
        "lpha beta\n"
    );
    // `A-d` 往後刪一個詞。
    assert_eq!(
        run(&|ed| {
            ed.on_key(Key::Char('i'));
            ed.on_key(Key::Alt('d'));
        }),
        // To the word's end, the space kept (helix 25.07.1, measured).
        " beta\n"
    );
    // Warning: **`A-d` 不跨行**，和插入態每一條編輯一樣。
    assert_eq!(
        run(&|ed| {
            press(ed, "gl");
            ed.on_key(Key::Char('a'));
            ed.on_key(Key::Alt('d'));
        }),
        "alpha beta\n"
    );
}

/// **The keys that would do something *else* here** (#428) — worse than
/// doing nothing, because the hand does not stop to check.
///
/// Warning: Not an attempt to be vim: the two editors disagree about what a motion
/// *is*, and 「按下去會改錯字」 is the only thing worth translating.
#[test]
fn the_vim_preset_takes_back_the_keys_that_meant_something_else() {
    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    let text = |ed: &Editor| ed.current_buffer().text();

    // **`J` 合併行**。helix 那一套裏 `J` 不翻頁，選了 vim 鍵位的人用 `C-d`/`C-u`
    // 翻——兩套鍵位下都綁着。
    let mut ed = vim("一\n二\n三\n");
    press(&mut ed, "J");
    assert_eq!(text(&ed), "一二\n三\n", "J joins, same as vim");
    // `gJ` 兩套鍵位下都還是合併行。
    let mut ed = vim("一\n二\n三\n");
    press(&mut ed, "J");
    assert_eq!(text(&ed), "一二\n三\n", "gJ too");

    // **`K` 查光標下這個東西**（同掛着 LSP 的 Neovim）——它不動稿子。
    let mut ed = vim("一\n二\n三\n");
    press(&mut ed, "K");
    assert_eq!(text(&ed), "一\n二\n三\n", "K does not touch the page");

    // `D` and `C` take the rest of the line, not the selection.
    //
    // Warning: vim 預設的 `w` 是 vim 自己的——落在詞頭，不把光標留在空格上（B3）——
    // 於是 `wD` 留下那個空格，和真 vim 一樣。
    let mut ed = vim("alpha beta\n二\n");
    press(&mut ed, "wD");
    assert_eq!(text(&ed), "alpha \n二\n", "D is d$，而 w 停在詞頭");
    let mut ed = vim("alpha beta\n二\n");
    press(&mut ed, "wCX");
    assert_eq!(text(&ed), "alpha X\n二\n", "C is c$");

    // `S` changes the line and **keeps** it; `dd` takes it away.
    let mut ed = vim("一\n二\n");
    press(&mut ed, "SX");
    assert_eq!(text(&ed), "X\n二\n", "S clears the line, leaving it");
    let mut ed = vim("一\n二\n");
    press(&mut ed, "dd");
    assert_eq!(text(&ed), "二\n", "dd takes the line with it");

    // **`Y` 是「到行尾」，跟 nvim**。
    //
    // Warning: **不是經典 vim 的 `yy`**。nvim 0.6 起出廠是 `y$`，理由是和 `D`
    // （`d$`）`C`（`c$`）成一套，而今天手上是 nvim 的人遠多於 vim。**一個鍵都没
    // 丟**：`yy` 是「複製整行」。
    let mut ed = vim("一二三\n");
    press(&mut ed, "lYp");
    assert_eq!(text(&ed), "一二二三三\n", "Y 是 y$：複製「二三」貼在光標後");
    let mut ed = vim("一\n二\n");
    press(&mut ed, "yyp");
    assert_eq!(text(&ed), "一\n一\n二\n", "yy 照舊是整行");

    // `;` repeats the last find, `,` turns it round. In vim's hands these are
    // pressed a dozen times a minute.
    let mut ed = vim("a.b.c.d\n");
    press(&mut ed, "f.;");
    assert_eq!(ed.sel.head(), 3, "the second dot");
    press(&mut ed, ",");
    assert_eq!(ed.sel.head(), 1, "and back to the first");
}

/// **The five a vim hand reaches for without thinking** (#428): `C-r`,
/// `t`/`T`, `>>`/`<<`, and `*`.
#[test]
fn the_vim_preset_answers_the_keys_a_vim_hand_expects() {
    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    let text = |ed: &Editor| ed.current_buffer().text();

    // `C-r` is vim's redo; a vim hand pressing `C-r` gets the redo, not a
    // line of prose pointing at `U`.
    let mut ed = vim("一\n二\n三\n");
    press(&mut ed, "ddu");
    assert_eq!(text(&ed), "一\n二\n三\n", "u put it back");
    ed.on_key(Key::Ctrl('r'));
    assert_eq!(text(&ed), "二\n三\n", "C-r takes it away again");

    // `t` is `f` one short. This editor has no till of its own — `t` is the
    // table group — but inside an operator's wait nothing else `t` could be.
    let mut ed = vim("alpha, beta\n");
    press(&mut ed, "dt,");
    assert_eq!(text(&ed), ", beta\n", "up to but not including the comma");
    let mut ed = vim("alpha, beta\n");
    press(&mut ed, "df,");
    assert_eq!(text(&ed), " beta\n", "…where `f` takes the comma too");

    // `>>` and `<<` are operators as well, so `>j` indents both lines.
    let mut ed = vim("一\n二\n三\n");
    press(&mut ed, ">>");
    assert!(text(&ed).starts_with("    一"), "{:?}", text(&ed));
    let mut ed = vim("一\n二\n三\n");
    press(&mut ed, ">j");
    assert!(text(&ed).starts_with("    一\n    二"), "{:?}", text(&ed));

    // `*` is 「this word, elsewhere」, which is `g/` here.
    let mut ed = vim("甲乙 丙丁\n甲乙 戊\n");
    press(&mut ed, "*");
    assert!(!ed.status().is_empty(), "it looked: {}", ed.status());
}

/// The vim preset: what a vim hand types does what it means (#428).
#[test]
fn the_vim_preset_translates_what_a_vim_hand_types() {
    let vim = || {
        let mut ed = typed("甲乙丙丁\n戊己庚\n辛壬\n");
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    let text = |ed: &Editor| ed.current_buffer().text();

    let mut ed = vim();
    press(&mut ed, "x");
    assert_eq!(text(&ed), "乙丙丁\n戊己庚\n辛壬\n", "x cuts one character");
    press(&mut ed, "p");
    assert!(
        text(&ed).starts_with("乙甲"),
        "…into the register: {:?}",
        text(&ed)
    );

    let mut ed = vim();
    press(&mut ed, "dd");
    assert_eq!(text(&ed), "戊己庚\n辛壬\n", "dd takes the line");

    let mut ed = vim();
    press(&mut ed, "$");
    assert_eq!(ed.sel.head(), 3, "$ is the end of the line");
    press(&mut ed, "0");
    assert_eq!(ed.sel.head(), 0, "0 its start");

    // A held `d` that nothing completes is pressed for real, and `Esc` lets
    // go of it without pressing it.
    let mut ed = vim();
    ed.on_key(Key::Char('d'));
    ed.on_key(Key::Esc);
    assert_eq!(
        text(&ed),
        "甲乙丙丁\n戊己庚\n辛壬\n",
        "Esc drops the held d"
    );

    // vim's `X`: the character before, cut, never across the line's start.
    let mut ed = vim();
    press(&mut ed, "llX");
    assert_eq!(text(&ed), "甲丙丁\n戊己庚\n辛壬\n", "X cuts the one before");
    press(&mut ed, "p");
    assert!(
        text(&ed).starts_with("甲丙乙"),
        "into the register: {:?}",
        text(&ed)
    );
    let mut ed = vim();
    press(&mut ed, "j5X");
    assert_eq!(
        text(&ed),
        "甲乙丙丁\n戊己庚\n辛壬\n",
        "nothing before the start of a line"
    );

    // `10` is a count, not a `0`.
    let mut ed = vim();
    press(&mut ed, "2x");
    assert_eq!(
        text(&ed),
        "丙丁\n戊己庚\n辛壬\n",
        "a count reaches the translation"
    );
}

/// **前綴綁得動**（B4）。
///
/// vim 的前綴鍵是分號、yumete 的是空格，而有人拿 space/backspace 當 h/l 用。兩件
/// 都不用改代碼——右邊寫成**鍵**就行，`;` 綁成一個空格，空格綁成 `l`。動作表裏那
/// 句「前綴不給綁」說的是不能綁到*動作名*上（綁了就把整組吃掉），綁成鍵是通的。
/// **没人知道就等於没有**，所以釘一條。
#[test]
fn a_prefix_can_be_rebound_because_the_right_hand_side_is_keys() {
    let mut ed = typed("alpha beta\n");
    let mut aliases = std::collections::HashMap::new();
    // `"@ "` is the at-sign and then a space: keys, one of which is 空格.
    aliases.insert(";".to_string(), "@ ".to_string());
    aliases.insert(" ".to_string(), "@l".to_string());
    ed.set_key_aliases(aliases);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));

    // 空格當 `l` 用：一步一個字。
    ed.on_key(Key::Char(' '));
    assert_eq!(ed.cursor(), 1, "空格右移一格");
    ed.on_key(Key::Char(' '));
    assert_eq!(ed.cursor(), 2);

    // …而 `;` 開的是那個選單：它在等第二個鍵，所以下一個 `f` 是「打開文件」而
    // 不是「找字符」。
    ed.on_key(Key::Char(';'));
    assert!(ed.pending_menu().is_some(), "; 開出了空格選單");
}

/// **對齊：`C-s`、vim 的 `` ` ``、`gu`/`gU`/`g~`、`gn`/`gN`。**
///
/// 鍵位有明確答案就照做，佔着的挪到空鍵上。
#[test]
fn the_keys_that_were_waiting_on_a_decision() {
    // `C-s` 把這個選區記進跳轉表，人不動；`C-o` 回得來。
    let mut ed = typed("一\n二\n三\n四\n五\n");
    ed.goto_line(2);
    let was = ed.sel.head();
    ed.on_key(Key::Ctrl('s'));
    assert_eq!(ed.sel.head(), was, "C-s 不挪光標");
    ed.goto_line(5);
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.sel.head()),
        1,
        "C-o 回到記下的那一處"
    );

    // vim 鍵位下 `` ` `` 跳標記，字形組搬到 ``g` ``。
    let mut ed = typed_vim("alpha\nbeta\ngamma\n");
    press(&mut ed, "ggjma");
    press(&mut ed, "gg");
    press(&mut ed, "`a");
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.sel.head()),
        1,
        "`a 跳回標記"
    );
    press(&mut ed, "gg");
    press(&mut ed, "g`u");
    assert_eq!(
        ed.current_buffer().text(),
        "Alpha\nbeta\ngamma\n",
        "g`u 轉大寫"
    );
    // helix 鍵位下 `` ` `` 還是字形組。
    let mut ed = typed("alpha\n");
    press(&mut ed, "gg`u");
    assert_eq!(ed.current_buffer().text(), "Alpha\n", "helix：` 仍是字形組");

    // vim 的大小寫算子，連「加倍就是一整行」那條規矩一起。
    let mut ed = typed_vim("alpha beta\ngamma\n");
    press(&mut ed, "gg");
    press(&mut ed, "guw");
    assert_eq!(
        ed.current_buffer().text(),
        "alpha beta\ngamma\n",
        "本來就是小寫，没動"
    );
    let mut ed = typed_vim("ALPHA BETA\ngamma\n");
    press(&mut ed, "gg");
    press(&mut ed, "guw");
    assert_eq!(
        ed.current_buffer().text(),
        "alpha BETA\ngamma\n",
        "guw 一個詞"
    );
    let mut ed = typed_vim("alpha beta\ngamma\n");
    press(&mut ed, "gg");
    press(&mut ed, "gUU");
    assert_eq!(
        ed.current_buffer().text(),
        "ALPHA BETA\ngamma\n",
        "gUU 一整行"
    );
    let mut ed = typed_vim("aL\n");
    press(&mut ed, "gg");
    press(&mut ed, "g~~");
    assert_eq!(ed.current_buffer().text(), "Al\n", "g~~ 整行互換");

    // vim's `gn` selects the match the cursor stands in (measured in nvim:
    // `/甲⏎gnd` leaves `甲乙丙甲`); under helix `gn` is still the next file.
    let mut ed = typed_vim("甲乙甲丙甲\n");
    press(&mut ed, "gg");
    press(&mut ed, "/甲");
    ed.on_key(Key::Enter);
    let before = ed.sel.head();
    press(&mut ed, "gn");
    assert!(ed.extend, "gn selects");
    assert_eq!(
        (ed.sel.anchor(), ed.sel.head()),
        (before, before),
        "the match under the cursor"
    );
    press(&mut ed, "d");
    assert_eq!(ed.current_buffer().text(), "甲乙丙甲\n");
}

/// **`z` 那一層照 helix 的 view mode 補齊**。
///
/// helix 那一層裏大半條目做的是這個編輯器已經有的事，所以它們是**同一支的第二個
/// 拼法**：一個 helix 的手按 `z C-d` 要得到半頁，而不是「`z` 不認得這個鍵」。
#[test]
fn the_z_layer_answers_what_helix_binds_there() {
    let text: String = (0..200).map(|n| format!("第{n:03}行。\n")).collect();
    let line = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.sel.head());

    // 半頁：`z C-d` 和裸 `C-d` 落在同一行。
    let mut a = loaded(&text);
    a.goto_line(1);
    a.on_key(Key::Ctrl('d'));
    let mut b = loaded(&text);
    b.goto_line(1);
    b.on_key(Key::Char('z'));
    b.on_key(Key::Ctrl('d'));
    assert_eq!(line(&a), line(&b), "z C-d 就是 C-d");

    // `z空格` 是半頁的另一個拼法，`z退格` 往回。
    let mut c = loaded(&text);
    c.goto_line(1);
    c.on_key(Key::Char('z'));
    c.on_key(Key::Char(' '));
    assert_eq!(line(&c), line(&a), "z空格 也是半頁");
    c.on_key(Key::Char('z'));
    c.on_key(Key::Backspace);
    assert_eq!(line(&c), 0, "z退格 往回半頁");

    // 整頁。
    let mut d = loaded(&text);
    d.goto_line(1);
    d.on_key(Key::Ctrl('f'));
    let mut e = loaded(&text);
    e.goto_line(1);
    e.on_key(Key::Char('z'));
    e.on_key(Key::Ctrl('f'));
    assert_eq!(line(&d), line(&e), "z C-f 就是 C-f");

    // `z/` 開的是搜索行，同裸 `/`。
    let mut f = loaded(&text);
    f.on_key(Key::Char('z'));
    f.on_key(Key::Char('/'));
    assert_eq!(f.mode, Mode::Search, "z/ 開搜索");
    f.on_key(Key::Esc);
    f.on_key(Key::Char('z'));
    f.on_key(Key::Char('?'));
    assert_eq!(f.mode, Mode::Search, "z? 也是");

    // **`zj`/`zk` 只滾視窗**：光標那一行的文字不動，它在屏幕上換一行坐。
    let mut h = loaded(&text);
    let rope = h.current_buffer().rope().clone();
    h.set_page_span(rope.line_to_char(10), rope.line_to_char(30));
    h.goto_line(20);
    let was = line(&h);
    h.on_key(Key::Char('z'));
    h.on_key(Key::Char('j'));
    assert_eq!(line(&h), was, "光標的文字没動");

    // 擠到邊上纔把光標一起帶走：光標就坐在最上面那一行，視窗再往下只能帶着它走。
    let mut i = loaded(&text);
    let rope = i.current_buffer().rope().clone();
    i.set_page_span(rope.line_to_char(10), rope.line_to_char(30));
    i.goto_line(11);
    i.on_key(Key::Char('z'));
    i.on_key(Key::Char('j'));
    assert_eq!(line(&i), 11, "光標被擠得跟着走一行");

    // `Z` 是同一層，按完不收：一路 `jjj` 都歸它，`Esc` 纔收。
    let mut j = loaded(&text);
    let rope = j.current_buffer().rope().clone();
    j.set_page_span(rope.line_to_char(0), rope.line_to_char(20));
    j.goto_line(1);
    // In it `j` scrolls: from the file's top the view goes down two and
    // pushes the cursor along, as helix's does (scrolloff 0 here). Each
    // scroll counts from the last one, though no frame was drawn between.
    j.on_key(Key::Char('Z'));
    j.on_key(Key::Char('j'));
    j.on_key(Key::Char('j'));
    assert_eq!(line(&j), 2, "Zjj: two scrolls, the cursor pushed along");
    j.on_key(Key::Esc);
    j.on_key(Key::Char('j'));
    assert_eq!(line(&j), 3, "Esc 之後 j 又是走一行");

    // **認不得的鍵報的是手指真按出來的那一串**（「`ze` 爲無效按鍵組合，請重試」）。
    // 不是每一層自己寫一句——那種句子一加鍵就得重寫。
    let mut g = loaded(&text);
    g.on_key(Key::Char('z'));
    g.on_key(Key::Char('e'));
    assert!(
        g.status().contains("ze"),
        "報的是 ze，不是光禿禿一個 e：{}",
        g.status()
    );
}

/// **一句話管所有的層：「`ze` 爲無效按鍵組合，請重試」**。
///
/// 各組按了一個無效的鍵，直接說出那一串。不是每一層自己寫一句——那種句子一加鍵就
/// 得重寫；更不能不說話——按下去什麼都不發生，讀者分不出「按錯了」和「壞了」。
#[test]
fn an_unknown_key_says_the_whole_run_that_was_typed() {
    let each = [
        ("z", 'e', "ze"), // 視窗那一層
        ("`", 'q', "`q"), // 字形組
        ("m", 'q', "mq"), // 配對那一族
        ("]", 'o', "]o"), // 往後跳那一族
    ];
    for (lead, bad, want) in each {
        let mut ed = typed("甲乙丙\n");
        for c in lead.chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Char(bad));
        assert!(
            ed.status().contains(want),
            "按 {lead}{bad} 要報 {want}，報的是：{}",
            ed.status()
        );
    }

    // `Esc` 退出一層是正常的事，不是按錯。
    let mut ed = typed("甲乙丙\n");
    ed.on_key(Key::Char('z'));
    ed.on_key(Key::Esc);
    assert!(
        !ed.status().contains("無效"),
        "Esc 不算按錯：{}",
        ed.status()
    );
}

/// **helix 那個討論裏的四行配置，照抄就該生效**。
///
/// [#10361](https://github.com/helix-editor/helix/discussions/10361)：92 個人想讓
/// `d`/`c` 不進寄存器。出廠值照 helix 不動（§5.110），而讀者自己寫得出來——
///
/// ```toml
/// [keys.normal]
/// "A-d" = "delete_selection"
/// "d" = "delete_selection_noyank"
/// "A-c" = "change_selection"
/// "c" = "change_selection_noyank"
/// ```
///
/// 兩頭都要對：左邊 `"A-d"` 是一個和弦，不是 `A`、`-`、`d` 三個鍵連按（`Key::Alt`
/// 要連得上那一層）；右邊 `delete_selection` 按的是進寄存器的那一個。
#[test]
fn the_four_lines_from_that_helix_discussion_do_what_they_say() {
    let swap: std::collections::HashMap<String, String> = [
        ("A-d", "delete_selection"),
        ("d", "delete_selection_noyank"),
        ("A-c", "change_selection"),
        ("c", "change_selection_noyank"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let typed_with_swap = || {
        let mut ed = typed("甲乙丙");
        ed.set_key_aliases(swap.clone());
        // 「甲」進寄存器，底下四個鍵誰吃掉它就看得見。
        press(&mut ed, "ggy");
        press(&mut ed, "l");
        ed
    };

    // `d` 刪掉「乙」而**不動**寄存器——裏面還是「甲」。
    let mut ed = typed_with_swap();
    press(&mut ed, "d");
    assert_eq!(ed.current_buffer().text(), "甲丙", "刪掉了 乙");
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丙甲", "寄存器没被 乙 吃掉");

    // `A-d` 是剪：寄存器換成「乙」。
    let mut ed = typed_with_swap();
    ed.on_key(Key::Alt('d'));
    assert_eq!(ed.current_buffer().text(), "甲丙", "一樣刪掉了 乙");
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丙乙", "而 乙 進了寄存器");

    // `c` 改寫而不動寄存器，`A-c` 改寫並進寄存器。
    let mut ed = typed_with_swap();
    press(&mut ed, "c");
    assert_eq!(ed.mode(), Mode::Insert, "改寫就進插入");
    ed.on_key(Key::Esc);
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丙甲", "寄存器没動");

    let mut ed = typed_with_swap();
    ed.on_key(Key::Alt('c'));
    assert_eq!(ed.mode(), Mode::Insert);
    ed.on_key(Key::Esc);
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丙乙", "乙 進了寄存器");
}

/// **没配過的話，出廠值一個鍵都没動**——這是 §5.110 那條規矩的看門狗。
#[test]
fn the_factory_keys_still_follow_helix() {
    let mut ed = typed("甲乙丙");
    press(&mut ed, "ggy");
    press(&mut ed, "l");
    press(&mut ed, "d");
    assert_eq!(ed.current_buffer().text(), "甲丙");
    press(&mut ed, "glp");
    assert_eq!(
        ed.current_buffer().text(),
        "甲丙乙",
        "出廠的 `d` 是剪，同 helix"
    );
}

/// **一條命令撥得動那件事**（Yumete 鍵位風味的一項）。
///
/// `delete_keeps_register` 是 `full` 那一檔的：開着就把 `d`/`c` 和 `A-d`/`A-c`
/// 對調——正文和格子一起管，而 `[keys.normal]` 那四行照舊蓋過它。
#[test]
fn the_flavor_swaps_the_pair_in_prose_and_in_a_grid() {
    // 出廠 `basic`：`d` 剪。
    let mut ed = typed("甲乙丙");
    assert_eq!(ed.flavor().level, yumete_cjk::FlavorLevel::Basic);
    assert!(ed.yank_on_delete(), "出廠進寄存器，同 helix 同 vi");
    ed.execute(":keymap-yumete-flavor full").unwrap();
    assert!(!ed.yank_on_delete());
    assert!(
        ed.status().contains(&say!("keys.flavor.full")),
        "{}",
        ed.status()
    );

    // `d` 只刪，寄存器裏還是剛複製的「甲」。
    press(&mut ed, "ggy");
    press(&mut ed, "l");
    press(&mut ed, "d");
    assert_eq!(ed.current_buffer().text(), "甲丙");
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丙甲", "`d` 不再吃寄存器");

    // 而 `A-d` 變成剪的那一個。
    let mut ed = typed("甲乙丙");
    ed.execute(":keymap-yumete-flavor full").unwrap();
    press(&mut ed, "ggy");
    press(&mut ed, "l");
    ed.on_key(Key::Alt('d'));
    press(&mut ed, "glp");
    assert_eq!(ed.current_buffer().text(), "甲丙乙", "`A-d` 剪");

    // 不帶參數就報：那一檔、開着幾項，而且不許改它。26 項寫不進一行，所以只有
    // 按名字寫過的、被配置佔了鍵的纔逐項列。
    let mut ed = typed("甲");
    ed.execute(":keymap-yumete-flavor").unwrap();
    let item = say!("keys.flavor.item.delete-keeps-register");
    let helix = yumete_cjk::FlavorItem::ALL
        .iter()
        .filter(|i| i.info().keymaps.contains(&yumete_cjk::KeyPreset::Helix))
        .count();
    let on = yumete_cjk::FlavorItem::ALL
        .iter()
        .filter(|i| i.info().keymaps.contains(&yumete_cjk::KeyPreset::Helix) && ed.flavor_on(**i))
        .count();
    assert!(
        ed.status().contains(&say!("keys.flavor.basic"))
            && ed.status().contains(&say!("keys.flavor.count", on, helix)),
        "出廠那一檔和項數：{}",
        ed.status()
    );
    assert!(
        !ed.status().contains(&item),
        "没單獨設過的項不列：{}",
        ed.status()
    );
    assert!(ed.yank_on_delete(), "問一句不許改它");

    // **被 `[keys.normal]` 蓋過就要說出來**。
    let mut ed = typed("甲");
    ed.set_key_aliases(std::collections::HashMap::from([(
        "d".to_string(),
        "@x".to_string(),
    )]));
    ed.execute(":keymap-yumete-flavor full").unwrap();
    assert!(
        ed.status().contains(&say!(
            "keys.flavor.item-taken",
            item,
            say!("keys.flavor.on"),
            "d",
            "[keys.normal]"
        )),
        "配置綁了 d，報告要說它說了算：{}",
        ed.status()
    );
}

/// **一項按名字寫的開關蓋過那一檔，而那一項只屬於 helix**：vim 的手有 `"_d`，這一
/// 項在 vim 鍵位下不生效，報告裏也不列它。
#[test]
fn an_item_by_name_beats_the_level_and_stays_off_under_vim() {
    let item = yumete_cjk::FlavorItem::DeleteKeepsRegister;
    let mut ed = typed("甲");
    ed.set_flavor(yumete_cjk::Flavor {
        level: yumete_cjk::FlavorLevel::Off,
        items: std::collections::BTreeMap::from([(item, true)]),
    });
    assert!(!ed.yank_on_delete(), "按名字開的那一項，`off` 也關不掉它");
    ed.execute(":keymap-yumete-flavor basic").unwrap();
    assert!(!ed.yank_on_delete(), "換一檔不抹按名字寫的那一項");

    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    assert!(ed.yank_on_delete(), "vim 鍵位下這一項不生效");
    ed.execute(":keymap-yumete-flavor").unwrap();
    assert!(
        !ed.status()
            .contains(&say!("keys.flavor.item.delete-keeps-register")),
        "vim 鍵位下不列它：{}",
        ed.status()
    );

    // `:keymap` 一行說出鍵位和風味。
    ed.execute(":keymap").unwrap();
    assert!(
        ed.status().contains(&say!("keys.flavor.basic")),
        "{}",
        ed.status()
    );
}

/// **vim 鍵位下 `gh`/`gl` 按不出來，而 `0`/`$` 照走**（對齊 vim）。
///
/// vim 的 `gh` 是進 Select 模式、`gl` 没綁，行首行末那三個鍵是 `0`/`^`/`$`——借
/// helix 的字母再給一遍是重複，而且把 `gh` 佔住了。**這個編輯器没有 Select 模式**
/// （只有一個擴選模式，兩套鍵位都是 `v` 進），所以那個字母是**留空**，不是改派別
/// 的意思。
///
/// Warning: **`gh`/`gl` 是這兩個動作在這個倉裏的內部拼法**，不只是鍵：`0`/`$`/`^`
/// 在 vim 鍵位下就是展開成它們的（`keymap.rs` 那張表），`::` 挑一個動作、
/// `[keys.normal]` 裏寫 `"X" = "gl"` 走的也是那條路。所以攔的是「人剛按出來的那一
/// 下」，不是這個動作——攔錯了層，`0` 和 `$` 一起啞掉。
#[test]
fn the_vim_preset_hides_two_helix_letters_but_keeps_the_motions() {
    use yumete_cjk::KeyPreset::{Helix, Vim};
    let at = |preset, keys: &str| -> usize {
        let mut ed = typed("abcde\nfghij\n");
        ed.set_key_preset(preset);
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.sel.head()
    };
    // helix：照舊。
    assert_eq!(at(Helix, "gl"), 4, "helix 的 `gl` 是行末");
    assert_eq!(at(Helix, "llgh"), 0, "helix 的 `gh` 是行首");
    // vim：那兩個字母什麼都不做，光標停在原處。
    assert_eq!(at(Vim, "gl"), 0, "vim 的 `gl` 按不出來");
    assert_eq!(at(Vim, "llgh"), 2, "vim 的 `gh` 按不出來");
    // …而同一個動作，vim 自己那三個鍵走得到。
    assert_eq!(at(Vim, "$"), 4, "vim 的 `$`");
    assert_eq!(at(Vim, "ll0"), 0, "vim 的 `0`");
    assert_eq!(at(Vim, "ll^"), 0, "vim 的 `^`");
    // A binding of the reader's presses its keys as typed: `gl` is
    // nothing there either, and vim's `$` is the line's end.
    for (keys, end) in [("@gl", 0), ("@$", 4)] {
        let mut ed = typed("abcde\nfghij\n");
        ed.set_key_preset(Vim);
        ed.set_key_aliases([("X".to_string(), keys.to_string())].into_iter().collect());
        press(&mut ed, "ggX");
        assert_eq!(ed.sel.head(), end, "{keys}");
    }
}

/// **Three small rules**, each against nvim: a charwise paste over lines
/// leaves the cursor on its first character, `r<Enter>` keeps a CRLF file
/// CRLF, and a zero-width space still separates words.
#[test]
fn what_round_three_found_in_tonights_keys() {
    let mut ed = typed_vim("ab\ncd\nef\n");
    press(&mut ed, "vjyG0PiZ");
    assert_eq!(ed.current_buffer().rope().to_string(), "ab\ncd\nZab\ncef\n");

    // A file read from disk knows its line ending.
    let path = tmp().join(format!("yumete-crlf-r-{}.txt", std::process::id()));
    std::fs::write(&path, "ab\r\ncd\r\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "r");
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().rope().to_string(), "\r\nb\r\ncd\r\n");
    let _ = std::fs::remove_file(&path);

    assert_eq!(crate::units::units("foo\u{200B}bar"), 2);
    assert_eq!(crate::units::units("cafe\u{301} re\u{301}sume\u{301}"), 2);
}

/// **Three more edges**: `A-d` on trailing blanks takes them all (helix),
/// `:q!` with a sidebar focused closes the sidebar, and vim's `gi` follows the
/// text and falls back to the cursor (nvim).
#[test]
fn what_round_four_found_in_tonights_keys() {
    for (text, want) in [
        ("a  \n  b\n", "a\n  b\n"),
        ("a  \n", "a\n"),
        ("a  \n\n", "a\n\n"),
    ] {
        let mut ed = typed(text);
        press(&mut ed, "ggli");
        ed.on_key(Key::Alt('d'));
        ed.on_key(Key::Esc);
        assert_eq!(
            ed.current_buffer().rope().to_string(),
            want,
            "A-d in {text:?}"
        );
    }

    let mut ed = typed("one\n");
    ed.execute(":sidebar-outline").unwrap();
    assert!(ed.panel_focus().is_some(), "the sidebar has the keys");
    assert_eq!(
        ed.execute(":q!").expect(":q! answers"),
        CommandOutcome::Continue
    );
    assert!(ed.panel_focus().is_none(), "the sidebar closed");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "one\n",
        "the text stays"
    );

    let path = tmp().join("yumete-gi-no-stop.txt");
    std::fs::write(&path, "abc def\n").unwrap();
    let mut ed = Editor::new();
    ed.execute(":keymap vim").unwrap();
    ed.open_file(&path).unwrap();
    std::fs::remove_file(&path).ok();
    press(&mut ed, "giX");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "Xabc def\n",
        "no stop yet: at the cursor"
    );
    let mut ed = typed_vim("one\nabc def\nxyz\n");
    press(&mut ed, "ggjwiQ");
    ed.on_key(Key::Esc);
    press(&mut ed, "ggddjgiR");
    assert_eq!(ed.current_buffer().rope().to_string(), "abc QRdef\nxyz\n");
}

/// **Five small rules**: vim's Esc leaves Visual with the cursor where it
/// stood (nvim: `vll<Esc>iZ` and `lVj<Esc>iZ`); `gq` keeps paragraphs opened
/// by U+3000 apart; `s` reads a regex; a `.txt` whose lines hold the same
/// number of spaces is not a grid unless asked; `t p`/`t P` put a column in
/// beside this one and `t v` writes over it.
#[test]
fn what_the_morning_decided() {
    let mut ed = typed_vim("甲乙丙丁\n");
    press(&mut ed, "vll");
    ed.on_key(Key::Esc);
    press(&mut ed, "iZ");
    assert_eq!(ed.current_buffer().rope().to_string(), "甲乙Z丙丁\n");
    let mut ed = typed_vim("abc\ndef\n");
    press(&mut ed, "lVj");
    ed.on_key(Key::Esc);
    press(&mut ed, "iZ");
    assert_eq!(ed.current_buffer().rope().to_string(), "abc\ndZef\n");

    let mut ed = typed_vim("　　天色渐暗。\n　　他走进屋里。\n");
    press(&mut ed, "ggVGgq");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "　　天色渐暗。\n　　他走进屋里。\n"
    );
    // A line with no indent after one is the same paragraph, wrapped.
    let mut ed = typed_vim("　　天色渐暗，他\n走进屋里。\n");
    press(&mut ed, "ggVGgq");
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "　　天色渐暗，他走进屋里。\n"
    );
    let mut ed = typed_vim("aa bb\ncc dd\n");
    press(&mut ed, "ggVGgq");
    assert_eq!(ed.current_buffer().rope().to_string(), "aa bb cc dd\n");

    let mut ed = typed("foo bar 中文 baz\n");
    press(&mut ed, "%s[a-z]+");
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.iter().count(), 3, "{}", ed.status());
    press(&mut ed, "c-");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().rope().to_string(), "- - 中文 -\n");

    let path = tmp().join("yumete-shopping-list.txt");
    std::fs::write(&path, "buy milk tomorrow\ncall mum tonight\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    assert!(ed.table().is_none(), "two spaces a line is not a grid");
    // Named, a space still cuts: the lines convert as three columns.
    ed.execute(":convert-table space pipe").unwrap();
    let text = ed.current_buffer().text().to_string();
    assert!(
        text.starts_with("| buy") && text.contains("| tomorrow |"),
        "{text}"
    );
    std::fs::remove_file(&path).ok();

    let dir = tmp().join(format!("yumete-column-beside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("poets.csv");
    for (keys, want) in [
        (" tp", "姓,名,朝代,朝代\n李,白,唐,唐\n李,商隐,晚唐,晚唐\n"),
        (" tP", "姓,朝代,名,朝代\n李,唐,白,唐\n李,晚唐,商隐,晚唐\n"),
        (" tv", "姓,朝代,朝代\n李,唐,唐\n李,晚唐,晚唐\n"),
    ] {
        std::fs::write(&csv, "姓,名,朝代\n李,白,唐\n李,商隐,晚唐\n").unwrap();
        let mut ed = Editor::new();
        ed.open_file(&csv).unwrap();
        assert!(ed.enter_table(), "{}", ed.status());
        press(&mut ed, "ll ty");
        press(&mut ed, "h");
        press(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys}: {}", ed.status());
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **A key inside a group is a command by name** (step 3 of the keymap
/// plan): `goto_line_start` bound to a key does what `g h` does, at every
/// cursor, and `file_picker` opens the picker `Space f` does.
#[test]
fn a_group_key_is_bindable_by_its_name() {
    let bind = |ed: &mut Editor, left: &str, right: &str| {
        let mut aliases = std::collections::HashMap::new();
        aliases.insert(left.to_string(), right.to_string());
        ed.set_key_aliases(aliases);
    };
    let mut a = typed("abc\ndef\n");
    let mut b = typed("abc\ndef\n");
    press(&mut a, "ggllC");
    press(&mut b, "ggllC");
    bind(&mut a, "Q", "goto_line_start");
    a.on_key(Key::Char('Q'));
    press(&mut b, "gh");
    type_keys(&mut a, "ix");
    type_keys(&mut b, "ix");
    a.on_key(Key::Esc);
    b.on_key(Key::Esc);
    assert_eq!(
        a.current_buffer().text(),
        "xabc\nxdef\n",
        "both cursors went"
    );
    assert_eq!(a.current_buffer().text(), b.current_buffer().text());
}

/// **Select mode's keys are `extend_*` commands, which extend in either
/// mode** (step 4 of the keymap plan; helix's select keymap). Bound in Normal
/// mode they extend the selection without entering select mode, and one that
/// waits for a character extends when it arrives.
#[test]
fn an_extend_command_extends_from_normal_mode() {
    let bind = |ed: &mut Editor, pairs: &[(&str, &str)]| {
        let aliases = pairs
            .iter()
            .map(|(l, r)| (l.to_string(), r.to_string()))
            .collect();
        ed.set_key_aliases(aliases);
    };
    let mut ed = typed("one two three\n");
    press(&mut ed, "gg");
    bind(
        &mut ed,
        &[("Q", "extend_char_right"), ("R", "extend_next_char")],
    );
    ed.on_key(Key::Char('Q'));
    ed.on_key(Key::Char('Q'));
    assert_eq!(
        ed.selection(),
        (0, 3),
        "three characters, the first and two more"
    );
    assert!(!ed.extend, "and not in select mode");
    ed.on_key(Key::Char('R'));
    ed.on_key(Key::Char('h'));
    assert_eq!(ed.selection(), (0, 10), "on to the h of three");
    assert!(!ed.extend);
    // The same keys in select mode do what they always did.
    let mut a = typed("one two three\n");
    let mut b = typed("one two three\n");
    press(&mut a, "ggvlwfh");
    bind(
        &mut b,
        &[
            ("Q", "extend_char_right"),
            ("R", "extend_next_word_start"),
            ("S", "extend_next_char"),
        ],
    );
    press(&mut b, "gg");
    for k in ['Q', 'R', 'S', 'h'] {
        b.on_key(Key::Char(k));
    }
    assert_eq!(a.selection(), b.selection());
}

/// **A key added to a group keeps the group**: with `[keys.normal.space]
/// q = …`, `Space` still opens its menu (with `q` in it), its own keys still
/// work, a `no_op` takes a key out of it, and a group of the reader's own is
/// titled with its label.
#[test]
fn a_key_added_to_a_group_keeps_the_group() {
    let mut ed = typed("one\n");
    let aliases: std::collections::HashMap<String, Vec<String>> = [
        ("<space>q", vec![":quit".to_string()]),
        ("<space>f", vec!["no_op".to_string()]),
        ("<space>xa", vec!["select_all".to_string()]),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    ed.set_key_aliases(aliases);
    ed.set_key_labels(
        [("<space>x".to_string(), "My tools".to_string())]
            .into_iter()
            .collect(),
    );
    ed.on_key(Key::Char(' '));
    let Some(Hint::Keys(title, rows)) = ed.pending_keys() else {
        panic!("no menu")
    };
    let keys: Vec<&str> = rows.iter().map(|(k, _)| k.as_ref()).collect();
    assert_eq!(title, say!("hint.space.title"));
    assert!(
        keys.contains(&"q") && keys.contains(&"x") && keys.contains(&"b"),
        "{keys:?}"
    );
    assert!(!keys.contains(&"f"), "no_op takes f out: {keys:?}");
    // A key of the group's own still does what it did.
    ed.on_key(Key::Char('w'));
    assert!(ed.pending == Pending::Region);
    ed.on_key(Key::Esc);
    // The reader's own group, by its name.
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('x'));
    let Some(Hint::Keys(title, _)) = ed.pending_keys() else {
        panic!("no menu")
    };
    assert_eq!(title, "My tools");
    ed.on_key(Key::Char('a'));
    assert_eq!(ed.selection(), (0, 4), "select_all ran");
    // And `Space q` quits.
    let mut ed = Editor::new();
    ed.set_key_aliases(
        [("<space>q".to_string(), ":quit".to_string())]
            .into_iter()
            .collect(),
    );
    ed.on_key(Key::Char(' '));
    assert_eq!(ed.on_key(Key::Char('q')), KeyOutcome::Quit);
}

/// **A list runs in order, and select mode reads `[keys.select]` over
/// `[keys.normal]`.**
#[test]
fn a_list_runs_in_order_and_select_mode_has_its_own_lines() {
    let mut ed = typed("one two\n");
    let normal: std::collections::HashMap<String, Vec<String>> = [
        (
            "Q".to_string(),
            vec!["select_all".to_string(), "delete_selection".to_string()],
        ),
        ("R".to_string(), vec!["move_char_right".to_string()]),
    ]
    .into_iter()
    .collect();
    ed.set_key_aliases(normal);
    ed.set_select_aliases(
        [("R".to_string(), "extend_char_left".to_string())]
            .into_iter()
            .collect(),
    );
    press(&mut ed, "gg");
    ed.on_key(Key::Char('R'));
    assert_eq!(ed.cursor(), 1, "Normal mode's R");
    press(&mut ed, "v");
    ed.on_key(Key::Char('R'));
    assert_eq!(ed.cursor(), 0, "select mode's R");
    press(&mut ed, ";");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('Q'));
    assert_eq!(ed.current_buffer().text(), "", "select_all, then delete");
}

/// **Insert mode's keys are commands, and `[keys.insert]` binds them**:
/// helix's `jk` to leave, a key of one's own for a line break, and a `j` not
/// followed by `k` typed after all.
#[test]
fn insert_mode_keys_can_be_bound() {
    let mut ed = typed("\n");
    ed.set_insert_aliases(
        [
            ("jk".to_string(), "normal_mode".to_string()),
            ("C-l".to_string(), "insert_newline".to_string()),
        ]
        .into_iter()
        .collect(),
    );
    press(&mut ed, "gg");
    ed.on_key(Key::Char('i'));
    for k in ['a', 'j', 'x'] {
        ed.on_key(Key::Char(k));
    }
    ed.on_key(Key::Ctrl('l'));
    ed.on_key(Key::Char('b'));
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('k'));
    assert_eq!(ed.mode, Mode::Normal, "jk left Insert mode");
    assert_eq!(
        ed.current_buffer().text(),
        "ajx\nb\n",
        "j without k was typed; C-l broke the line"
    );
}

/// **A name means one command under either keymap**: under the vim keymap
/// `I` runs `vim_insert_at_line_start` (on a blank line, after its spaces),
/// while a key bound to `insert_at_line_start` does helix's (the line's
/// start).
#[test]
fn a_helix_name_is_helix_under_the_vim_keymap() {
    let run = |bound: bool| {
        let mut ed = typed("   \nx\n");
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        ed.set_key_aliases(
            [("Q".to_string(), "insert_at_line_start".to_string())]
                .into_iter()
                .collect(),
        );
        press(&mut ed, "gg");
        ed.on_key(Key::Char(if bound { 'Q' } else { 'I' }));
        ed.on_key(Key::Char('z'));
        ed.on_key(Key::Esc);
        ed.current_buffer().text()
    };
    assert_eq!(run(false), "   z\nx\n", "vim's I");
    assert_eq!(run(true), "z   \nx\n", "helix's insert_at_line_start");
}

/// **A key bound to a motion is that motion after an operator** (Zed's way):
/// under the vim keymap, with `Q` bound to `jump_next_word_end`, `dQ` deletes
/// to the word's end.
#[test]
fn an_operator_takes_a_bound_motion() {
    let mut ed = typed("one two\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.set_key_aliases(
        [("Q".to_string(), "jump_next_word_end".to_string())]
            .into_iter()
            .collect(),
    );
    press(&mut ed, "gg");
    ed.on_key(Key::Char('d'));
    ed.on_key(Key::Char('Q'));
    assert_eq!(
        ed.current_buffer().text(),
        " two\n",
        "de, not a d of nothing"
    );
}

/// **A picker's, a prompt's and a sidebar's keys are bound by name**:
/// `[keys.picker]`, `[keys.prompt]`
#[test]
fn a_hint_names_a_key_that_is_another_commands_default() {
    // A key the reader bound stays on the hint even when the place chain has
    // it as a default of some other command (`C-a` goes to the line's start
    // on a picker's query).
    use yumete_cjk::actions::{Place, PlaceCmd};
    let mut ed = Editor::new();
    let lines: HashMap<String, String> = [("C-a".to_string(), "next_entry".to_string())]
        .into_iter()
        .collect();
    ed.set_place_bindings(Place::Picker, lines);
    let said = ed
        .place_keys_written(Place::Picker, PlaceCmd::NextEntry)
        .unwrap_or_default();
    assert!(said.contains("C-a"), "{said}");
}

/// and `[keys.sidebar]` are read before the defaults, which stay.
#[test]
fn the_three_places_take_their_own_bindings() {
    use crate::sidebar::Side;
    use yumete_cjk::actions::Place;
    let lines = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };

    // A picker: `C-j` walks down, and the default `Tab` still does.
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "第一篇")
        .expect("the fixture buffer is writable");
    ed.execute(":new").unwrap();
    ed.current_buffer_mut()
        .insert(0, "第二篇")
        .expect("the fixture buffer is writable");
    ed.set_place_bindings(
        Place::Picker,
        lines(&[("C-j", "next_entry"), ("C-k", "prev_entry")]),
    );
    type_keys(&mut ed, " b");
    assert_eq!(ed.mode(), Mode::Picker);
    let at = |ed: &Editor| ed.picker().map(|p| p.selected());
    assert_eq!(at(&ed), Some(0));
    ed.on_key(Key::Ctrl('j'));
    assert_eq!(at(&ed), Some(1), "C-j is the next entry");
    ed.on_key(Key::Ctrl('k'));
    assert_eq!(at(&ed), Some(0));
    ed.on_key(Key::Tab);
    assert_eq!(at(&ed), Some(1), "the default key stays");

    // A prompt's binding works on the `:` line and on a picker's query, which
    // borrows the prompt's keys; `C-w` takes a word there too. The key is
    // one the picker's own table does not name: that table is read first.
    ed.set_place_bindings(
        Place::Prompt,
        lines(&[("C-l", "move_char_left"), ("C-y", "@hello")]),
    );
    type_keys(&mut ed, "ab cd");
    ed.on_key(Key::Ctrl('w'));
    assert_eq!(
        ed.picker().map(|p| p.query().to_string()).as_deref(),
        Some("ab ")
    );
    ed.on_key(Key::Ctrl('l'));
    assert_eq!(ed.picker().map(|p| p.caret()), Some(2));
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal);
    ed.on_key(Key::Char(':'));
    ed.on_key(Key::Ctrl('y'));
    assert_eq!(
        ed.prompt(),
        Some((":", "hello")),
        "keys a binding plays are typed"
    );
    ed.on_key(Key::Ctrl('l'));
    ed.on_key(Key::Char('X'));
    assert_eq!(ed.prompt(), Some((":", "hellXo")));
    ed.on_key(Key::Esc);

    // A sidebar: `n` walks down, and `j` bound to `no_op` does nothing.
    let mut ed = typed("# 一\n\n# 二\n\n# 三\n");
    ed.execute(":sidebar-outline").unwrap();
    ed.focus_slot(Side::Left);
    ed.set_place_bindings(
        Place::Sidebar,
        lines(&[("n", "move_line_down"), ("j", "no_op")]),
    );
    let at = |ed: &Editor| ed.panel(Side::Left).map(|p| p.selected());
    assert_eq!(at(&ed), Some(0));
    ed.on_key(Key::Char('n'));
    assert_eq!(at(&ed), Some(1), "n is the next row");
    ed.on_key(Key::Char('j'));
    assert_eq!(at(&ed), Some(1), "j is unbound");
    ed.on_key(Key::Char('G'));
    assert_eq!(at(&ed), Some(2), "the other defaults stay");
}

/// **A binding's command reaches the cursors its own key reaches**: with two
/// cursors, `"zx" = "delete_selection"` deletes at both, not at the first
/// with a plain `x` sent to the other because `x` alone moves every cursor.
/// A list does the same, each command in turn.
#[test]
fn a_two_key_binding_reaches_every_cursor() {
    let two_cursors = |bound: &str, to: &[&str]| {
        let mut ed = typed("ab ab\n");
        press(&mut ed, "gg");
        type_keys(&mut ed, "xsa\n");
        assert_eq!(ed.sel.len(), 2);
        let mut aliases = HashMap::new();
        aliases.insert(
            bound.to_string(),
            to.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        );
        ed.set_key_aliases(aliases);
        ed
    };
    let mut ed = two_cursors("zx", &["delete_selection"]);
    type_keys(&mut ed, "zx");
    assert_eq!(ed.current_buffer().text(), "b b\n", "both a's deleted");
    assert_eq!(ed.sel.len(), 2, "and both cursors kept");
    let mut ed = two_cursors("Q", &["delete_selection", "move_char_right"]);
    ed.on_key(Key::Char('Q'));
    assert_eq!(ed.current_buffer().text(), "b b\n", "a list's command too");
    assert_eq!(ed.sel.len(), 2);
}

/// **The reader's own keys follow them into the places** (`[keys]
/// inherit`): a `[keys.normal]` line of one key naming a command the sidebar
/// has walks the sidebar too, a `[keys.insert]` one edits a prompt, and the
/// place's own table still wins. Off, nothing follows.
#[test]
fn the_readers_own_keys_follow_them_into_the_places() {
    use crate::sidebar::Side;
    use yumete_cjk::actions::Place;
    let mut ed = typed("# 一\n\n# 二\n\n# 三\n");
    let mut normal = HashMap::new();
    normal.insert("n".to_string(), "move_line_down".to_string());
    normal.insert("e".to_string(), "move_line_up".to_string());
    normal.insert("J".to_string(), "no_op".to_string());
    ed.set_key_aliases(normal);
    ed.execute(":sidebar-outline").unwrap();
    ed.focus_slot(Side::Left);
    let at = |ed: &Editor| ed.panel(Side::Left).map(|p| p.selected());
    ed.on_key(Key::Char('n'));
    assert_eq!(at(&ed), Some(1), "n walks the sidebar as it walks the text");
    ed.on_key(Key::Char('e'));
    assert_eq!(at(&ed), Some(0));
    ed.on_key(Key::Char('J'));
    assert_eq!(
        at(&ed),
        Some(2),
        "a key unbound in the text still pages here"
    );
    let mut own = HashMap::new();
    own.insert("n".to_string(), "goto_file_start".to_string());
    ed.set_place_bindings(Place::Sidebar, own);
    ed.on_key(Key::Char('n'));
    assert_eq!(at(&ed), Some(0), "[keys.sidebar] wins");
    ed.set_place_bindings(Place::Sidebar, HashMap::<String, String>::new());
    ed.set_place_inheritance(false);
    ed.on_key(Key::Char('n'));
    assert_eq!(at(&ed), Some(0), "off, n is not the sidebar's");

    let mut ed = Editor::new();
    let mut insert = HashMap::new();
    insert.insert("C-b".to_string(), "move_char_left".to_string());
    ed.set_insert_aliases(insert);
    ed.on_key(Key::Char(':'));
    type_keys(&mut ed, "ab");
    ed.on_key(Key::Ctrl('b'));
    ed.on_key(Key::Char('X'));
    assert_eq!(
        ed.prompt(),
        Some((":", "aXb")),
        "an Insert line edits the prompt"
    );
}

/// **A hint row names the keys as they are bound now**: a default key taken
/// for something else leaves the row, and the reader's own key for the
/// command joins it; with the defaults the row is the default row.
#[test]
fn the_hint_row_follows_the_bindings() {
    use crate::sidebar::Side;
    use yumete_cjk::actions::Place;
    let row = |ed: &Editor| match ed.hint() {
        Hint::Keys(_, rows) => rows.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let mut ed = typed("# 一\n\n# 二\n");
    ed.execute(":sidebar-outline").unwrap();
    ed.focus_slot(Side::Left);
    assert_eq!(row(&ed)[0], "j k J K g G");
    assert!(row(&ed).contains(&"w".to_string()));
    let mut lines = HashMap::new();
    lines.insert("j".to_string(), "no_op".to_string());
    lines.insert("n".to_string(), "move_line_down".to_string());
    lines.insert("w".to_string(), "no_op".to_string());
    ed.set_place_bindings(Place::Sidebar, lines);
    assert_eq!(row(&ed)[0], "k J K g G n", "j is gone and n is there");
    assert!(
        !row(&ed).contains(&"w".to_string()),
        "a key bound to nothing is not named"
    );

    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "一")
        .expect("the fixture buffer is writable");
    type_keys(&mut ed, " b");
    assert_eq!(row(&ed)[1], "Tab S-Tab ↑ ↓");
    let mut lines = HashMap::new();
    // Not `C-j`: a terminal sends it as `Enter`.
    lines.insert("C-y".to_string(), "next_entry".to_string());
    ed.set_place_bindings(Place::Picker, lines);
    assert_eq!(row(&ed)[1], "Tab S-Tab ↑ ↓ C-y");
}

/// **The search panel's boxes and moving keys are bound by name**: a box
/// reads `[keys.field]`, then the prompt's table, so `C-w` and `C-a` work in
/// it as on the `:` line; the panel's moving keys are the sidebar's, so
/// `[keys.sidebar]` reaches them.
#[test]
fn the_search_panel_takes_the_sidebar_and_field_tables() {
    use crate::search_panel::Field;
    use crate::sidebar::Side;
    use yumete_cjk::actions::Place;
    let mut ed = typed("甲 乙\n甲 丙\n");
    ed.execute(":search").unwrap();
    assert_eq!(ed.mode(), Mode::Field, "the query box has the keys");
    type_keys(&mut ed, "ab cd");
    ed.on_key(Key::Ctrl('w'));
    assert_eq!(
        ed.search().query,
        "ab ",
        "C-w takes a word, as on the : line"
    );
    ed.on_key(Key::Ctrl('a'));
    ed.on_key(Key::Char('X'));
    assert_eq!(ed.search().query, "Xab ");
    ed.on_key(Key::Ctrl('u'));
    type_keys(&mut ed, "甲");
    let mut lines = HashMap::new();
    lines.insert("C-n".to_string(), "move_line_down".to_string());
    ed.set_place_bindings(Place::Field, lines);
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(
        ed.search().field,
        Field::Results,
        "[keys.field] walks to the next box"
    );
    assert_eq!(ed.mode(), Mode::Normal);
    assert_eq!(ed.panel_focus(), Some(Side::Left));
    let mut lines = HashMap::new();
    lines.insert("n".to_string(), "move_line_up".to_string());
    ed.set_place_bindings(Place::Sidebar, lines);
    ed.on_key(Key::Char('n'));
    assert_eq!(
        ed.search().field,
        Field::Query,
        "[keys.sidebar] reaches the search panel"
    );
}

/// **A name means its table action however it is reached**: in the `␣tt`
/// grid `l` steps a cell, and so does a key bound to `move_char_right`, not
/// one character. A `[keys.table]` line holds only in a table, and
/// `table_next_cell` is the step `Tab` takes while typing in a cell.
#[test]
fn a_bound_name_does_its_table_action_in_the_grid() {
    let grid = || {
        let mut ed = typed("| 甲甲 | 乙 |\n| --- | --- |\n| 木木 | 水 |\n");
        ed.goto_line(3);
        assert!(ed.enter_table(), "{}", ed.status());
        press(&mut ed, " tt");
        assert!(ed.layers_here());
        ed
    };
    let mut ed = grid();
    ed.on_key(Key::Char('l'));
    let by_l = ed.cell_position();
    let mut ed = grid();
    let mut normal = HashMap::new();
    normal.insert("n".to_string(), "move_char_right".to_string());
    ed.set_key_aliases(normal);
    ed.on_key(Key::Char('n'));
    assert_eq!(
        ed.cell_position(),
        by_l,
        "a bound name steps a cell, as l does"
    );
    // A group's key too: `g h` is the record's first cell, as `Home` is.
    let mut home = grid();
    home.on_key(Key::Home);
    press(&mut ed, "gh");
    assert_eq!(
        ed.cell_position(),
        home.cell_position(),
        "g h is the record's start in the grid"
    );

    let mut ed = grid();
    let mut table = HashMap::new();
    table.insert("w".to_string(), "move_char_right".to_string());
    ed.set_table_aliases(table);
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.cell_position(), by_l, "[keys.table] holds in the grid");
    let mut prose = typed("one two\n");
    let mut table = HashMap::new();
    table.insert("w".to_string(), "no_op".to_string());
    prose.set_table_aliases(table);
    prose.on_key(Key::Char('w'));
    assert_ne!(prose.sel.head(), 0, "and not outside a table");

    let mut ed = grid();
    let mut insert = HashMap::new();
    insert.insert("C-l".to_string(), "table_next_cell".to_string());
    ed.set_insert_aliases(insert);
    let before = ed.cell_position();
    press(&mut ed, "i");
    ed.on_key(Key::Ctrl('l'));
    assert_ne!(
        ed.cell_position(),
        before,
        "table_next_cell steps while typing"
    );
}

/// **On a vertical page a bound name walks the screen as its key does**:
/// with the letters walking the screen (the default), `h` is one 縱 onward,
/// and so is a key bound to `move_char_left`, not one character back. Both
/// ways of setting the letters agree.
#[test]
fn a_bound_name_walks_a_vertical_page_as_its_key_does() {
    for logical in [false, true] {
        for (key, name) in [
            ('h', "move_char_left"),
            ('l', "move_char_right"),
            ('j', "move_visual_line_down"),
            ('k', "move_visual_line_up"),
        ] {
            let at = |bind: bool| {
                let mut ed = typed("一二三四五\n六七八九十\n甲乙丙丁戊\n");
                ed.set_layout(crate::zong::Layout::Vertical);
                if logical {
                    ed.set_vertical_keys(yumete_cjk::VerticalKeys::Logical);
                }
                ed.goto_line(2);
                press(&mut ed, "ll");
                if bind {
                    let mut aliases = HashMap::new();
                    aliases.insert("n".to_string(), name.to_string());
                    ed.set_key_aliases(aliases);
                    ed.on_key(Key::Char('n'));
                } else {
                    ed.on_key(Key::Char(key));
                }
                ed.sel.head()
            };
            assert_eq!(
                at(true),
                at(false),
                "{name} as {key}, letters following the text: {logical}"
            );
        }
    }
    // `extend_char_left` by name walks the screen as `v h` does, its head
    // where `h`'s goes.
    let head = |bind: bool| {
        let mut ed = typed("一二三四五\n六七八九十\n甲乙丙丁戊\n");
        ed.set_layout(crate::zong::Layout::Vertical);
        ed.goto_line(2);
        press(&mut ed, "ll");
        if bind {
            ed.set_key_aliases(
                [("n".to_string(), "extend_char_left".to_string())]
                    .into_iter()
                    .collect(),
            );
            press(&mut ed, "n");
        } else {
            press(&mut ed, "vh");
        }
        ed.sel.head()
    };
    assert_eq!(head(true), head(false));
}

/// **Keys that match their editor.** helix's `ge` is the start of the last
/// line; under vim, `]p` pastes, `C-n`/`C-p` move a line, `_` is the first
/// non-blank a count of lines down, `&` does nothing, `q`/`@` take their
/// register letter, and the fold keys `zn` and the `gt`/`gs` pair are not
/// helix's motions.
#[test]
fn keys_that_did_not_match_their_editor_now_do() {
    let line_col = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.cursor());
        (line, ed.cursor() - rope.line_to_char(line))
    };
    // helix `ge`.
    let mut ed = typed("one\ntwo\nthree\n");
    press(&mut ed, "ggll");
    press(&mut ed, "ge");
    assert_eq!(
        line_col(&ed),
        (2, 0),
        "the start of the last line, not the file's end"
    );

    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    // `]p` pastes after.
    let mut ed = vim("ab\n");
    press(&mut ed, "yl]p");
    assert_eq!(ed.current_buffer().text(), "aab\n", "]p pastes");
    // `C-n` / `C-p` are lines.
    let mut ed = vim("one\ntwo\nthree\n");
    ed.on_key(Key::Ctrl('n'));
    assert_eq!(line_col(&ed).0, 1);
    ed.on_key(Key::Ctrl('p'));
    assert_eq!(line_col(&ed).0, 0);
    // `_` with a count: the first non-blank, count − 1 lines down.
    let mut ed = vim("a\n  b\n");
    press(&mut ed, "2_");
    assert_eq!(line_col(&ed), (1, 2));
    // `&` does nothing (helix's align does not run).
    let mut ed = vim("a b\n");
    press(&mut ed, "&");
    assert_eq!(ed.current_buffer().text(), "a b\n");
    // `zn` is a fold key under vim, not helix's search-next.
    let mut ed = vim("x y x\n");
    press(&mut ed, "*");
    let at = ed.cursor();
    press(&mut ed, "zn");
    assert_eq!(ed.cursor(), at, "zn does not search");
    // `qa` records, `@a` replays.
    let mut ed = vim("a\nb\nc\n");
    press(&mut ed, "qaA!");
    ed.on_key(Key::Esc);
    press(&mut ed, "jq");
    press(&mut ed, "@a");
    assert_eq!(
        ed.current_buffer().text(),
        "a!\nb!\nc\n",
        "@a replays the one macro"
    );
}

/// **The flavour's keys at the factory level, and gone with it off**: `X`
/// the line above, a bare `G` the last line, `0 ^ $` the line's ends,
/// `A-j`/`A-k` move the lines.
#[test]
fn the_basic_flavour_keys_and_helix_without_them() {
    // `X` selects the line above; again, one more.
    let mut ed = typed("一\n二\n三\n");
    ed.goto_line(3);
    press(&mut ed, "X");
    assert_eq!(ed.selection(), (4, 6), "the third line");
    press(&mut ed, "X");
    assert_eq!(ed.selection(), (2, 6), "and the second");
    // Off: helix's `X`, the line's bounds.
    let mut ed = typed("一\n二\n三\n");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    ed.goto_line(3);
    press(&mut ed, "X");
    assert_eq!(ed.selection(), (4, 6), "the line, once");
    press(&mut ed, "X");
    assert_eq!(ed.selection(), (4, 6), "and no further");

    // A bare `G`: the last line's start.
    let mut ed = typed("一\n二\n三\n");
    press(&mut ed, "ggG");
    assert_eq!(ed.cursor_line(), 2);
    press(&mut ed, "2G");
    assert_eq!(ed.cursor_line(), 1, "a count's line, as helix's");

    // `0 ^`; `$` is helix's `shell_keep_pipe`, not the line's end.
    let mut ed = typed("  甲乙\n");
    ed.goto_line(1);
    press(&mut ed, "gl");
    assert_eq!(ed.sel.head(), 3);
    press(&mut ed, "0");
    assert_eq!(ed.sel.head(), 0);
    press(&mut ed, "$");
    assert_eq!(ed.mode(), Mode::Command, "$ asks for a command");
    ed.on_key(Key::Esc);
    assert_eq!(ed.sel.head(), 0, "$ is not the line's end under helix");
    press(&mut ed, "^");
    assert_eq!(ed.sel.head(), 2);

    // `A-j` / `A-k` move the line, and the cursor goes with it; the last
    // line keeps having no break.
    let mut ed = typed("一\n二\n三");
    ed.goto_line(1);
    ed.on_key(Key::Alt('j'));
    assert_eq!(ed.current_buffer().text(), "二\n一\n三");
    assert_eq!(ed.cursor_line(), 1);
    ed.on_key(Key::Alt('j'));
    assert_eq!(ed.current_buffer().text(), "二\n三\n一");
    ed.on_key(Key::Alt('j'));
    assert_eq!(ed.current_buffer().text(), "二\n三\n一", "nowhere further");
    ed.on_key(Key::Alt('k'));
    ed.on_key(Key::Alt('k'));
    assert_eq!(ed.current_buffer().text(), "一\n二\n三");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "二\n一\n三", "one undo a move");
}

/// **The Space menu's flavour rows come and go with their items.**
#[test]
fn the_space_menu_follows_the_flavour() {
    let listed = |ed: &mut Editor, key: &str| -> bool {
        press(ed, " ");
        let (_, rows) = ed.pending_menu().expect("the Space menu");
        ed.on_key(Key::Esc);
        rows.iter()
            .any(|(keys, _)| keys.split(' ').any(|k| k == key))
    };
    let mut ed = typed("甲\n");
    assert!(listed(&mut ed, "t") && listed(&mut ed, "z"));
    assert!(
        !listed(&mut ed, "q"),
        "Space q is in neither helix nor vim (2026-11-03)"
    );
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    assert!(!listed(&mut ed, "t") && !listed(&mut ed, "z"));
    assert!(listed(&mut ed, "f"), "helix's own rows stay");
    // One item by name, the rest off.
    ed.set_flavor(yumete_cjk::Flavor {
        level: yumete_cjk::FlavorLevel::Off,
        items: std::collections::BTreeMap::from([(yumete_cjk::FlavorItem::Tables, true)]),
    });
    assert!(listed(&mut ed, "t") && !listed(&mut ed, "z"));
}

/// **`Esc` collapses (full), Insert's `C-c` leaves (basic), and helix's
/// `` ` `` lowercases with the flavour off.**
#[test]
fn esc_ctrl_c_and_the_backtick() {
    let mut ed = typed("ab\ncd\n");
    press(&mut ed, "ggC");
    assert!(ed.sel.is_plural());
    ed.on_key(Key::Esc);
    assert!(
        ed.sel.is_plural(),
        "basic: Esc leaves the cursors, as helix's"
    );
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Full);
    ed.on_key(Key::Esc);
    assert!(!ed.sel.is_plural(), "full: one cursor");

    let mut ed = typed("ab\n");
    press(&mut ed, "i");
    ed.on_key(Key::Ctrl('c'));
    assert_eq!(ed.mode(), Mode::Normal);

    let mut ed = typed("AB\n");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    press(&mut ed, "gg%`");
    assert_eq!(ed.current_buffer().text(), "ab\n", "helix's ` lowercases");
    press(&mut ed, "%");
    ed.on_key(Key::Alt('`'));
    assert_eq!(ed.current_buffer().text(), "AB\n", "and A-` uppercases");
}

/// **vim's `x` is a command** (`vim_delete_char_forward`), and a count
/// before it still takes that many characters, never the break.
#[test]
fn vim_x_is_a_name_and_takes_its_count() {
    let mut ed = typed_vim("甲乙丙丁\n");
    press(&mut ed, "gg2x");
    assert_eq!(ed.current_buffer().text(), "丙丁\n");
    press(&mut ed, "9x");
    assert_eq!(ed.current_buffer().text(), "\n", "not the break");
    press(&mut ed, "p");
    assert!(
        ed.current_buffer().text().contains("丙丁"),
        "x fills the register"
    );
}

/// **Under vim, the keys are vim's**: `gw` formats, the labels are `gW`;
/// `]c` is the next change; Insert `C-c` leaves and `C-d` takes an indent
/// off. `Space` opens the menu while `vim_space_menu` is on, and moves right
/// with it off, the menu then on `\`.
#[test]
fn under_vim_the_keys_are_vims() {
    let mut ed = typed_vim("甲乙\n");
    press(&mut ed, "gW");
    assert!(ed.take_owed_jump(), "gW: the labels");

    let mut ed = typed_vim("    甲\n");
    press(&mut ed, "A");
    ed.on_key(Key::Ctrl('d'));
    assert_eq!(ed.current_buffer().text(), "甲\n", "C-d: an indent off");
    ed.on_key(Key::Ctrl('c'));
    assert_eq!(ed.mode(), Mode::Normal, "C-c leaves");

    let mut ed = typed_vim("甲乙\n");
    press(&mut ed, " ");
    assert!(ed.pending_menu().is_some(), "Space: the menu");
    ed.on_key(Key::Esc);
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    press(&mut ed, "gg ");
    assert_eq!(ed.sel.head(), 1, "off: Space moves right");
    press(&mut ed, "\\");
    assert!(ed.pending_menu().is_some(), "and the menu is on \\");
    ed.on_key(Key::Esc);

    // helix's keys under vim go with the item.
    let mut ed = typed_vim("甲\n乙\n");
    press(&mut ed, "ggC");
    // `C` is the preset's `c$` here; `A-C` is helix's copy upward.
    ed.on_key(Key::Esc);
    let mut ed = typed_vim("甲\n乙\n");
    press(&mut ed, "j");
    ed.on_key(Key::Alt('C'));
    assert!(ed.sel.is_plural(), "basic: helix's A-C");
    let mut ed = typed_vim("甲\n乙\n");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    press(&mut ed, "j");
    ed.on_key(Key::Alt('C'));
    assert!(!ed.sel.is_plural(), "off: vim has no A-C");
}

/// **Small alignments**: helix's `C-c` comments and `gm` goes to the file
/// changed last; vim's `C-e` `C-y` scroll, `''` goes back where the last
/// jump came from and again, and Insert `C-y` `C-e` type the character above
/// and below.
#[test]
fn the_small_alignment_batch() {
    // helix `C-c`: the line's comment, as `Space c`.
    let mut ed = typed("let a = 1;\n");
    ed.current_buffer_mut()
        .set_syntax(crate::syntax::Syntax::parse("rust").expect("rust"));
    ed.goto_line(1);
    ed.on_key(Key::Ctrl('c'));
    assert!(
        ed.current_buffer().text().starts_with("//"),
        "{:?}",
        ed.current_buffer().text()
    );

    // vim `C-e` `C-y` scroll: the page is asked to move, the cursor's
    // line stays where it was (the renderer moves the page).
    let mut ed = typed_vim(&"一行\n".repeat(100));
    ed.set_page(20, 80);
    ed.goto_line(10);
    // What the renderer says is on screen: lines 1 to 20.
    ed.page_span = (0, ed.current_buffer().rope().line_to_char(20));
    ed.on_key(Key::Ctrl('e'));
    assert!(
        matches!(ed.aim, Some(crate::editor::Aim::Row(_))),
        "C-e scrolls"
    );
    assert_eq!(ed.cursor_line(), 9);
    ed.aim = None;
    ed.on_key(Key::Ctrl('y'));
    assert!(
        matches!(ed.aim, Some(crate::editor::Aim::Row(_))),
        "C-y scrolls"
    );

    // vim `''`: back and forth between two places.
    let mut ed = typed_vim(&"一行\n".repeat(50));
    press(&mut ed, "gg");
    press(&mut ed, "40G");
    assert_eq!(ed.cursor_line(), 39);
    press(&mut ed, "''");
    assert_eq!(ed.cursor_line(), 0, "back where the jump came from");
    press(&mut ed, "''");
    assert_eq!(ed.cursor_line(), 39, "and again");
    // `''` lands on the first non-blank, ``` `` ``` on the spot itself.
    let mut ed = typed_vim(&format!("  abc def\n{}", "x\n".repeat(30)));
    press(&mut ed, "ggwwG''");
    assert_eq!(ed.cursor(), 2, "the first non-blank");

    // vim Insert `C-y` `C-e`, by screen column: 甲 is two columns wide.
    let mut ed = typed_vim("甲乙丙\nab\nxyz\n");
    ed.goto_line(2);
    press(&mut ed, "A");
    // Column 2: below it `z`; then column 3, the second half of 乙 above.
    ed.on_key(Key::Ctrl('e'));
    ed.on_key(Key::Ctrl('y'));
    assert_eq!(ed.current_buffer().text(), "甲乙丙\nabz乙\nxyz\n");
    // Past the end of the line below: nothing.
    ed.on_key(Key::Ctrl('e'));
    assert_eq!(ed.current_buffer().text(), "甲乙丙\nabz乙\nxyz\n");
}

/// **Bound and keyless commands reach every cursor**: vim's `x` and `]p`,
/// and a name bound in `[keys.insert]`.
#[test]
fn every_cursor_takes_vim_x_put_and_insert_bindings() {
    let mut ed = typed_vim("abc\nabc\n");
    press(&mut ed, "ggj");
    ed.on_key(Key::Alt('C'));
    assert!(ed.sel.is_plural(), "two cursors: {}", ed.status());
    press(&mut ed, "x");
    assert_eq!(ed.current_buffer().text(), "bc\nbc\n", "{}", ed.status());

    let mut ed = typed_vim("alpha\ngamma\ngamma\n");
    press(&mut ed, "ggyiwjj");
    ed.on_key(Key::Alt('C'));
    assert!(ed.sel.is_plural());
    press(&mut ed, "]p");
    let text = ed.current_buffer().text();
    assert!(text.starts_with("alpha\n"), "{text:?}");
    assert_eq!(text.matches("alpha").count(), 3, "{text:?}");

    let mut ed = typed("abc\nabc\n");
    ed.set_insert_aliases(
        [("C-l".to_string(), "delete_char_backward".to_string())]
            .into_iter()
            .collect(),
    );
    press(&mut ed, "ggC");
    press(&mut ed, "i12");
    ed.on_key(Key::Ctrl('l'));
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "1abc\n1abc\n",
        "{}",
        ed.status()
    );
}

/// **A key listed for an action is a key that reaches it**: under vim `gn`
/// selects the next match, `ge` is the previous word's end and `[p` pastes,
/// so neither the vim column nor `:keymap-actions` names them for
/// next-buffer, the last line and the previous paragraph.
#[test]
fn the_vim_column_names_only_keys_that_reach_the_action() {
    let docs = Editor::commands_for_docs();
    let vim_keys = |name: &str| -> Vec<String> {
        docs.iter()
            .find(|(n, ..)| *n == name)
            .map(|(_, _, _, vim, _)| vim.iter().map(|k| k.concat()).collect())
            .unwrap_or_default()
    };
    let helix_keys = |name: &str| -> Vec<String> {
        docs.iter()
            .find(|(n, ..)| *n == name)
            .map(|(_, _, helix, _, _)| helix.iter().map(|k| k.concat()).collect())
            .unwrap_or_default()
    };
    assert!(
        !vim_keys("goto_next_buffer").contains(&"gn".to_string()),
        "{:?}",
        vim_keys("goto_next_buffer")
    );
    assert!(
        helix_keys("goto_next_buffer").contains(&"gn".to_string()),
        "helix keeps it"
    );
    assert!(
        !vim_keys("goto_last_line").contains(&"ge".to_string()),
        "{:?}",
        vim_keys("goto_last_line")
    );
    assert!(
        !vim_keys("goto_prev_paragraph").contains(&"[p".to_string()),
        "{:?}",
        vim_keys("goto_prev_paragraph")
    );

    // And `:keymap-actions` under vim does not say `gn` for next-buffer.
    let mut ed = typed("一\n");
    ed.execute(":keymap vim").unwrap();
    ed.execute(":keymap-actions").unwrap();
    let listing = ed.current_buffer().text();
    let row = listing
        .lines()
        .find(|l| l.contains("`goto_next_buffer`"))
        .expect("a row");
    // | name | what | helix | vim | yours |
    let cells: Vec<&str> = row.split('|').map(str::trim).collect();
    assert_eq!(cells[3], "`g n`", "helix's: {row}");
    assert!(!cells[4].contains("`g n`"), "not vim's: {row}");
}

/// **The key lists follow the flavour and every place a row applies**: a
/// Select-mode row is listed, Space under vim is the menu's, vim's sticky `Z`
/// is listed as it answers, and a key the reader has bound to something else
/// leaves the column in force.
#[test]
fn the_key_lists_follow_the_flavour_and_the_readers_lines() {
    let docs = Editor::commands_for_docs();
    let keys = |name: &str, vim: bool| -> Vec<String> {
        docs.iter()
            .find(|(n, ..)| *n == name)
            .map(|(_, _, helix, vim_keys, _)| {
                let keys = if vim { vim_keys } else { helix };
                keys.iter().map(|k| k.concat()).collect()
            })
            .unwrap_or_default()
    };
    assert!(
        keys("extend_to_file_start", false).contains(&"gg".to_string()),
        "{:?}",
        keys("extend_to_file_start", false)
    );
    assert!(
        !keys("move_char_right", true).contains(&" ".to_string()),
        "Space is the menu's under vim"
    );
    assert!(
        !keys("operator_yank", true).contains(&"Zy".to_string()),
        "{:?}",
        keys("operator_yank", true)
    );

    let mut ed = typed("一\n");
    let mine: HashMap<String, Vec<String>> =
        [("x".to_string(), vec!["goto_next_buffer".to_string()])]
            .into_iter()
            .collect();
    ed.set_key_aliases(mine);
    ed.execute(":keymap-actions").unwrap();
    let listing = ed.current_buffer().text();
    let row = listing
        .lines()
        .find(|l| l.contains("`extend_line_below`"))
        .expect("a row");
    let cells: Vec<&str> = row.split('|').map(str::trim).collect();
    assert!(
        !cells[3].split(' ').any(|k| k == "`x`"),
        "x is the reader's now: {row}"
    );
    let row = listing
        .lines()
        .find(|l| l.contains("`goto_next_buffer`"))
        .expect("a row");
    assert!(
        row.trim_end_matches('|').trim_end().ends_with("`x`"),
        "{row}"
    );
}

/// **A keymap's own group name titles its menu under that keymap only.**
#[test]
fn a_keymaps_own_label_is_that_keymaps() {
    let mut ed = typed("一\n");
    let mut space: HashMap<String, Vec<String>> = HashMap::new();
    space.insert("<space>xa".into(), vec!["file_picker".into()]);
    ed.set_keymap_aliases(
        yumete_cjk::KeyPreset::Vim,
        space,
        HashMap::new(),
        HashMap::new(),
    );
    ed.set_keymap_labels(
        yumete_cjk::KeyPreset::Vim,
        [("<space>x".to_string(), "Vim tools".to_string())]
            .into_iter()
            .collect(),
    );
    ed.execute(":keymap vim").unwrap();
    assert_eq!(
        ed.key_label_for(" x").map(String::as_str),
        Some("Vim tools")
    );
    ed.execute(":keymap helix").unwrap();
    assert_eq!(ed.key_label_for(" x"), None);
}

/// **A binding for one keymap holds under that keymap only**: `<tab>` to the
/// next buffer under vim leaves helix's Tab as it was.
#[test]
fn a_keymaps_own_binding_stays_in_that_keymap() {
    let mut ed = typed("一\n");
    ed.new_buffer();
    let mut tab: HashMap<String, Vec<String>> = HashMap::new();
    tab.insert("<tab>".into(), vec!["goto_next_buffer".into()]);
    ed.set_keymap_aliases(
        yumete_cjk::KeyPreset::Vim,
        tab,
        HashMap::new(),
        HashMap::new(),
    );
    ed.execute(":keymap vim").unwrap();
    let before = ed.buffer_position().0;
    ed.on_key(Key::Char('\t'));
    assert_ne!(
        ed.buffer_position().0,
        before,
        "under vim, Tab is the next buffer"
    );
    ed.execute(":keymap helix").unwrap();
    let before = ed.buffer_position().0;
    ed.on_key(Key::Char('\t'));
    assert_eq!(
        ed.buffer_position().0,
        before,
        "under helix, Tab is helix's own"
    );
}

/// **`:keymap-actions` lists helix | vim | yours**: the reader's own lines in
/// their column, flavour keys marked `*`.
#[test]
fn the_action_list_has_a_column_for_each_keymap_and_one_for_yours() {
    let mut ed = typed("一\n");
    let mut tab: HashMap<String, Vec<String>> = HashMap::new();
    tab.insert("<tab>".into(), vec!["goto_next_buffer".into()]);
    ed.set_keymap_aliases(
        yumete_cjk::KeyPreset::Helix,
        tab,
        HashMap::new(),
        HashMap::new(),
    );
    ed.execute(":keymap-actions").unwrap();
    let listing = ed.current_buffer().text();
    let row = |name: &str| -> Vec<String> {
        listing
            .lines()
            .find(|l| l.contains(&format!("`{name}`")))
            .expect("a row")
            .split('|')
            .map(|c| c.trim().to_string())
            .collect()
    };
    assert_eq!(row("goto_next_buffer")[5], "`<tab>`", "yours");
    assert!(
        listing.contains("| **helix** |"),
        "the keymap in force in bold"
    );
    // `A-j` moves a line down by the flavour, under helix.
    assert!(listing.contains('*'), "a flavour key is marked");
}

/// **A group moved to another key keeps the reader's keys**: `;` opens Space
/// with `q` in it, by the run `"@ "` or by `space_mode`.
#[test]
fn a_moved_group_keeps_the_readers_keys() {
    for opener in ["@ ", "space_mode"] {
        let mut ed = typed("one\n");
        ed.set_key_aliases(lines_of(&[(";", opener), ("<space>q", "select_all")]));
        press(&mut ed, ";");
        let (_, rows) = ed.pending_menu().expect("the Space menu on ;");
        assert!(rows.iter().any(|(k, _)| k == "q"), "{opener}: {rows:?}");
        press(&mut ed, "q");
        assert_eq!(ed.selection(), (0, 4), "{opener}: ; q is Space q");
    }
}

/// **Under vim with Space moving right, `\` is the Space group, the reader's
/// keys in it**: `[keys.normal.space]` names the group, and Space itself
/// moves without drawing a menu. Written flat, `"<space>b"` is the Space
/// key, held for its `b`.
#[test]
fn backslash_reaches_the_readers_space_keys() {
    let mut flat = typed_vim("一二三\n");
    flat.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    flat.set_key_aliases(lines_of(&[("<space>b", "select_all")]));
    press(&mut flat, " ");
    assert_eq!(flat.sel.head(), 0, "Space waits for its b");
    press(&mut flat, "l");
    assert_eq!(flat.sel.head(), 2, "and lets go: Space, then l");
    let mut ed = typed_vim("一二\n");
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Off);
    let mut shapes = yumete_cjk::KeyShapes::default();
    shapes.normal.in_space_table.insert("<space>b".into());
    ed.set_key_shapes(shapes);
    ed.set_key_aliases(lines_of(&[("<space>b", "select_all")]));
    press(&mut ed, " ");
    assert_eq!(ed.sel.head(), 1, "Space moves right");
    assert!(ed.pending_menu().is_none(), "and draws no menu");
    press(&mut ed, "\\");
    let (title, rows) = ed.pending_menu().expect("the menu on \\");
    assert_eq!(title, "\\");
    assert!(rows.iter().any(|(k, _)| k == "b"), "{rows:?}");
    press(&mut ed, "b");
    let mut all = typed_vim("一二\n");
    all.set_key_aliases(lines_of(&[("Q", "select_all")]));
    press(&mut all, "Q");
    assert_eq!(ed.selection(), all.selection(), "\\ b is the reader's");
}

/// **A count before a group reaches the reader's key in it**, and a key
/// that does not go on with a run held there lets the reader's own key for
/// what was held act first.
#[test]
fn a_held_run_in_a_group_lets_the_readers_prefix_act() {
    let mut ed = typed("abcdef\n");
    ed.set_key_aliases(lines_of(&[("<space>q", "move_char_right")]));
    press(&mut ed, "3 q");
    assert_eq!(ed.cursor(), 3, "3 Space q");

    let mut ed = typed("abcdef\n");
    ed.set_key_aliases(lines_of(&[
        ("<space>b", "move_char_right"),
        ("<space>bd", "select_all"),
    ]));
    press(&mut ed, " bl");
    assert_eq!(ed.cursor(), 2, "Space b was the reader's, then l");
    press(&mut ed, " bd");
    assert_eq!(ed.selection(), (0, 7), "Space b d");
}

/// **A run four keys deep keeps the keys before it**: `gggg` goes to the
/// last line, and `gg` then a key that does not go on is still the first
/// line.
#[test]
fn a_run_four_keys_deep() {
    let mut ed = typed("a\nb\nc\n");
    ed.set_key_aliases(lines_of(&[("gggg", "goto_last_line")]));
    press(&mut ed, "gggg");
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.cursor()),
        2,
        "gggg"
    );
    press(&mut ed, "ggj");
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.cursor()),
        1,
        "gg, then j"
    );
}

/// **A `[keys.table]` group has a menu in the grid**: its table is a group of
/// the reader's there, titled with its label, and outside a table the key is
/// what it is everywhere else.
#[test]
fn a_table_grids_group_draws_a_menu() {
    let bind = |ed: &mut Editor| {
        let mut shapes = yumete_cjk::KeyShapes::default();
        shapes.table.groups.push(yumete_cjk::KeyGroup {
            path: ",".into(),
            sticky: false,
            inherit: true,
        });
        ed.set_key_shapes(shapes);
        ed.set_table_aliases(lines_of(&[(",l", "move_char_right")]));
        ed.set_key_labels(
            [(",".to_string(), "cells".to_string())]
                .into_iter()
                .collect(),
        );
    };
    let grid = || {
        let mut ed = typed("| 甲甲 | 乙 |\n| --- | --- |\n| 木木 | 水 |\n");
        ed.goto_line(3);
        assert!(ed.enter_table(), "{}", ed.status());
        press(&mut ed, " tt");
        ed
    };
    let mut by_l = grid();
    by_l.on_key(Key::Char('l'));
    let mut ed = grid();
    bind(&mut ed);
    press(&mut ed, ",");
    let (title, rows) = ed.pending_menu().expect("the group's menu");
    assert_eq!(title, "cells");
    assert!(rows.iter().any(|(k, _)| k == "l"), "{rows:?}");
    press(&mut ed, "l");
    assert_eq!(ed.cell_position(), by_l.cell_position(), ", l steps a cell");

    let mut prose = typed("one two\n");
    bind(&mut prose);
    press(&mut prose, ",");
    assert!(prose.pending_menu().is_none(), "no group outside a table");
}

/// **The preset's keys are not the page's**: under the vim keymap `x` is the
/// preset's `vim_delete_char_forward`, and a page holds no text for it to
/// cut, so nothing in a preview's table names it.
#[test]
fn the_presets_keys_are_not_the_pages() {
    let (mut ed, dir) = a_typst_book("preset");
    let main = dir.join("main.typ");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.open_page_window(main.clone()).unwrap();
    press(&mut ed, " ww");
    assert!(ed.page_window_has_the_keys());
    let before = ed.text_of(&main).map(|(_, _, text)| text);
    press(&mut ed, "x");
    assert!(ed.page_window_has_the_keys());
    assert_eq!(
        ed.text_of(&main).map(|(_, _, text)| text),
        before,
        "the vim `x` cut nothing"
    );
    assert_eq!(ed.take_page_steps(), Vec::new());
    std::fs::remove_dir_all(&dir).ok();
}

/// **`gg` and `zf` are twins**: each keymap's key runs its own named
/// action, and each action does one thing whichever keymap is in use.
#[test]
fn gg_and_zf_are_twin_actions() {
    // vim's `gg` keeps the column, in Visual mode too; helix's goes to the
    // file's start.
    let mut ed = typed_vim("abcd\nabcd\nabcd\n");
    press(&mut ed, "jjllgg");
    assert_eq!((ed.cursor_line(), ed.cursor_column()), (0, 2));
    let mut ed = typed_vim("abcd\nabcd\nabcd\n");
    press(&mut ed, "jjllvgg");
    assert_eq!(
        (ed.cursor_line(), ed.cursor_column()),
        (0, 2),
        "vgg keeps it too"
    );
    let mut ed = typed("abcd\nabcd\nabcd\n");
    ed.execute(":keymap helix").unwrap();
    press(&mut ed, "jjllgg");
    assert_eq!((ed.cursor_line(), ed.cursor_column()), (0, 0));
    // vim's `zf` waits for a motion.
    let mut ed = typed_vim("a\nb\nc\nd\n");
    press(&mut ed, "zfj");
    assert_eq!(ed.cursor_line(), 0);
    press(&mut ed, "j");
    assert_eq!(ed.cursor_line(), 2, "lines 1 and 2 are one closed fold");
}

/// **`:keymap-actions` leaves a key out of each column whose keymap made it
/// a group**, the keymap not in force included: a `[keys.vim.normal.v]`
/// table takes `v` from vim's column while helix is in force, and leaves
/// helix's `v` alone.
#[test]
fn the_action_list_drops_a_group_key_from_the_column_not_in_force() {
    let row_of = |ed: &mut Editor| -> Vec<String> {
        ed.execute(":keymap-actions").unwrap();
        let listing = ed.current_buffer().text();
        let row = listing
            .lines()
            .find(|l| l.contains("`select_mode`"))
            .expect("a row")
            .to_string();
        row.split('|').map(|c| c.trim().to_string()).collect()
    };
    let has_v = |cell: &str| cell.split(' ').any(|k| k.trim_end_matches('*') == "`v`");
    let group_on_v = |ed: &mut Editor, keymap: yumete_cjk::KeyPreset| {
        let mut shapes = yumete_cjk::KeyShapes::default();
        shapes.normal.groups.push(yumete_cjk::KeyGroup {
            path: "v".into(),
            sticky: false,
            inherit: false,
        });
        ed.set_keymap_shapes(keymap, shapes);
        ed.set_keymap_aliases(
            keymap,
            lines_of(&[("vq", "select_all")]),
            HashMap::new(),
            HashMap::new(),
        );
    };

    let mut ed = typed("一\n");
    let plain = row_of(&mut ed);
    assert!(
        has_v(&plain[3]) && has_v(&plain[4]),
        "both keymaps put it on v: {plain:?}"
    );

    let mut ed = typed("一\n");
    group_on_v(&mut ed, yumete_cjk::KeyPreset::Vim);
    let row = row_of(&mut ed);
    assert!(has_v(&row[3]), "helix, in force, keeps v: {row:?}");
    assert!(!has_v(&row[4]), "vim's v opens the reader's group: {row:?}");

    let mut ed = typed_vim("一\n");
    group_on_v(&mut ed, yumete_cjk::KeyPreset::Helix);
    let row = row_of(&mut ed);
    assert!(
        !has_v(&row[3]),
        "helix's v opens the reader's group: {row:?}"
    );
    assert!(has_v(&row[4]), "vim, in force, keeps v: {row:?}");
}

/// **The keys of a binding of the reader's under the vim keys are vim's,
/// as typed** (measured in nvim with `nmap <C-l> wrQ` and `nmap <C-l> $l`):
/// `w` goes on to the next line, fails at the file's last character and
/// ends the binding there, and `$` is vim's.
#[test]
fn a_binding_presses_its_keys_as_typed_under_vim() {
    let bound = |keys: &str| {
        let mut ed = typed_vim("fig nut\nyam pea\n");
        let mut aliases = std::collections::HashMap::new();
        aliases.insert("C-l".to_string(), keys.to_string());
        ed.set_key_aliases(aliases);
        ed
    };
    let mut ed = bound("@wrQ");
    ed.on_key(Key::Ctrl('l'));
    assert_eq!(ed.current_buffer().text(), "fig Qut\nyam pea\n");
    ed.on_key(Key::Ctrl('l'));
    assert_eq!(ed.current_buffer().text(), "fig Qut\nQam pea\n");
    assert_eq!(vim_at(&ed), (2, 1));
    let mut ed = bound("@wrQ");
    feed_vim(&mut ed, "G$");
    ed.on_key(Key::Ctrl('l'));
    assert_eq!(ed.current_buffer().text(), "fig nut\nyam pea\n");
    let mut ed = bound("@$l");
    ed.on_key(Key::Ctrl('l'));
    feed_vim(&mut ed, "x");
    assert_eq!(ed.current_buffer().text(), "fig nu\nyam pea\n");
    // Recorded, the binding is its key, played once.
    let mut ed = bound("@wrQ");
    feed_vim(&mut ed, "qa");
    ed.on_key(Key::Ctrl('l'));
    feed_vim(&mut ed, "q@a");
    assert_eq!(ed.current_buffer().text(), "fig Qut\nQam pea\n");
}

/// An editor in Insert mode with the flavour's `windows_keys` on.
fn windows_hand(vim: bool) -> Editor {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .set_syntax_by_hand(crate::syntax::Syntax::Text);
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    if vim {
        ed.execute(":keymap vim").unwrap();
    }
    ed.set_flavor(yumete_cjk::Flavor {
        level: yumete_cjk::FlavorLevel::Basic,
        items: [(yumete_cjk::FlavorItem::WindowsKeys, true)]
            .into_iter()
            .collect(),
    });
    ed.on_key(Key::Char('i'));
    ed
}

/// **`C-z` and `C-y` step the typing a sentence at a time and stay in
/// Insert mode; `u` and redo still take the whole Insert**, under both
/// keymaps.
#[test]
fn the_windows_keys_step_the_typing_by_sentences() {
    for vim in [false, true] {
        let mut ed = windows_hand(vim);
        press(&mut ed, "今天下雨。我没带伞。还在路上");
        ed.on_key(Key::Ctrl('z'));
        assert_eq!(
            ed.current_buffer().text(),
            "今天下雨。我没带伞。",
            "vim: {vim}"
        );
        assert_eq!(
            ed.cursor(),
            10,
            "the caret is where that sentence was typed from"
        );
        ed.on_key(Key::Ctrl('z'));
        assert_eq!(ed.current_buffer().text(), "今天下雨。");
        ed.on_key(Key::Ctrl('y'));
        assert_eq!(ed.current_buffer().text(), "今天下雨。我没带伞。");
        assert_eq!(ed.mode, Mode::Insert);
        press(&mut ed, "走");
        assert_eq!(ed.current_buffer().text(), "今天下雨。我没带伞。走");
        ed.on_key(Key::Ctrl('y'));
        assert_eq!(
            ed.current_buffer().text(),
            "今天下雨。我没带伞。走",
            "typing drops what was stepped back over"
        );
        ed.on_key(Key::Esc);
        press(&mut ed, "u");
        assert_eq!(
            ed.current_buffer().text(),
            "",
            "vim: {vim}: u takes the whole Insert"
        );
        match vim {
            true => ed.on_key(Key::Ctrl('r')),
            false => ed.on_key(Key::Char('U')),
        };
        assert_eq!(
            ed.current_buffer().text(),
            "今天下雨。我没带伞。走",
            "vim: {vim}: and redo gives it all back"
        );
        press(&mut ed, "u");
        ed.on_key(Key::Char('i'));
        ed.on_key(Key::Ctrl('z'));
        assert_eq!(ed.current_buffer().text(), "", "nothing older to step to");
        ed.on_key(Key::Ctrl('y'));
        assert_eq!(
            ed.current_buffer().text(),
            "今天下雨。",
            "one sentence on, from Insert mode"
        );
    }
}

/// **Shift with an arrow, Home or End selects in Insert mode**, and over
/// that selection typing replaces, `Backspace` deletes, `C-c` copies,
/// `C-x` cuts and a plain move ends it.
#[test]
fn the_windows_keys_select_and_typing_replaces() {
    for vim in [false, true] {
        let mut ed = windows_hand(vim);
        press(&mut ed, "alpha beta");
        for _ in 0..4 {
            ed.on_key(Key::ShiftLeft);
        }
        assert_eq!(ed.selection(), (6, 10), "vim: {vim}");
        assert_eq!(ed.mode, Mode::Insert);
        press(&mut ed, "X");
        assert_eq!(ed.current_buffer().text(), "alpha X");
        assert_eq!(ed.selection(), (7, 7));
        ed.on_key(Key::ShiftHome);
        assert_eq!(ed.selection(), (0, 7));
        ed.on_key(Key::Ctrl('c'));
        assert_eq!(ed.take_clipboard_request().as_deref(), Some("alpha X"));
        assert_eq!(ed.selection(), (0, 7), "a copy keeps the selection");
        ed.on_key(Key::ShiftRight);
        assert_eq!(ed.selection(), (1, 7), "the other end stays");
        ed.on_key(Key::Ctrl('x'));
        assert_eq!(ed.take_clipboard_request().as_deref(), Some("lpha X"));
        assert_eq!(ed.current_buffer().text(), "a");
        press(&mut ed, "bc");
        ed.on_key(Key::ShiftLeft);
        ed.on_key(Key::Backspace);
        assert_eq!(
            ed.current_buffer().text(),
            "ab",
            "Backspace deletes the selection and no more"
        );
        ed.on_key(Key::ShiftLeft);
        ed.on_key(Key::ShiftLeft);
        ed.on_key(Key::Left);
        assert_eq!(ed.selection(), (0, 0), "a plain move ends the selection");
        press(&mut ed, "Z");
        assert_eq!(ed.current_buffer().text(), "Zab");
        ed.on_key(Key::ShiftEnd);
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode, Mode::Normal);
        assert_eq!(ed.sel.anchor(), ed.sel.head(), "Esc ends it too");
        assert_eq!(ed.current_buffer().text(), "Zab");
    }
}

/// **`C-a` selects everything, and a paste and an input method's commit
/// replace what is selected**; `C-v` asks for the clipboard and what comes
/// back goes in at the caret.
#[test]
fn the_windows_keys_paste_and_commit_over_the_selection() {
    let mut ed = windows_hand(false);
    press(&mut ed, "one\ntwo");
    ed.on_key(Key::Ctrl('a'));
    assert_eq!(ed.selection(), (0, 7));
    ed.on_key(Key::Ctrl('v'));
    let how = ed
        .take_clipboard_read()
        .expect("C-v asks for the clipboard");
    assert_eq!(how, crate::editor::Pasting::Typed);
    ed.provide_clipboard("pasted", how);
    assert_eq!(ed.current_buffer().text(), "pasted");
    assert_eq!(ed.mode, Mode::Insert);
    ed.on_key(Key::ShiftLeft);
    ed.on_key(Key::ShiftLeft);
    ed.insert_committed("好");
    assert_eq!(ed.current_buffer().text(), "past好");
    ed.on_key(Key::ShiftHome);
    ed.paste_text("新");
    assert_eq!(
        ed.current_buffer().text(),
        "新",
        "a terminal's own paste replaces it too"
    );
    // A drag of the mouse selects the same way.
    press(&mut ed, "字符");
    ed.point_at(0);
    ed.drag_to(2);
    press(&mut ed, "X");
    assert_eq!(ed.current_buffer().text(), "X符");
}

/// **`C-s` saves from Insert mode and stays there.**
#[test]
fn the_windows_keys_save_from_insert_mode() {
    let dir = std::env::temp_dir().join(format!("yumete-windows-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("saved.txt");
    let mut ed = windows_hand(true);
    ed.execute(&format!(":write {}", path.display())).unwrap();
    press(&mut ed, "kept");
    ed.on_key(Key::Ctrl('s'));
    assert_eq!(std::fs::read_to_string(&path).unwrap().trim_end(), "kept");
    assert_eq!(ed.mode, Mode::Insert);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The Windows keys come with `full`, and they are Insert mode's
/// alone**: below it, Shift with an arrow is the arrow and `C-z` steps
/// nothing; at `full`, Shift with an arrow selects; on, Normal mode's keys
/// are the keymap's.
#[test]
fn the_windows_keys_come_at_full_and_never_in_normal_mode() {
    let mut ed = Editor::new();
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.set_flavor_level(yumete_cjk::FlavorLevel::Full);
    ed.on_key(Key::Char('i'));
    press(&mut ed, "abc。def");
    assert!(ed.selects_with_shift(), "full");
    for level in [yumete_cjk::FlavorLevel::Off, yumete_cjk::FlavorLevel::Basic] {
        let mut ed = Editor::new();
        ed.set_auto_pairs(crate::editor::AutoPairs::Off);
        ed.set_flavor_level(level);
        ed.on_key(Key::Char('i'));
        press(&mut ed, "abc。def");
        assert!(!ed.selects_with_shift(), "{level:?}");
        ed.on_key(Key::ShiftLeft);
        assert_eq!(
            (ed.cursor(), ed.selection()),
            (6, (6, 6)),
            "{level:?}: the arrow"
        );
        ed.on_key(Key::Ctrl('z'));
        ed.on_key(Key::Ctrl('y'));
        press(&mut ed, "X");
        assert_eq!(ed.current_buffer().text(), "abc。deXf", "{level:?}");
    }
    let mut ed = windows_hand(false);
    press(&mut ed, "abc def");
    assert!(ed.selects_with_shift());
    ed.on_key(Key::Esc);
    assert!(!ed.selects_with_shift());
    let before = ed.selection();
    ed.on_key(Key::ShiftLeft);
    ed.on_key(Key::Left);
    ed.on_key(Key::Right);
    ed.on_key(Key::Right);
    assert_eq!(ed.selection(), before, "Shift and Left moved as Left does");
    ed.on_key(Key::Ctrl('z'));
    assert!(
        ed.take_suspend_request(),
        "Normal mode's C-z is the keymap's"
    );
    assert_eq!(ed.current_buffer().text(), "abc def");
}
