//! Selections: several cursors, splitting, sifting and aligning selections,
//! and select mode.

use super::*;

#[test]
fn alt_semicolon_flips_which_end_the_cursor_is_on() {
    let mut ed = typed("一二三四五");
    press(&mut ed, "gglvll"); // select 二三四, cursor on the last of them
    let (start, end) = ed.selection();
    assert_eq!((start, end), (1, 4));
    assert_eq!(ed.cursor(), 3, "the cursor is on the selection's last 字");
    ed.on_key(Key::Alt(';'));
    assert_eq!(ed.selection(), (start, end), "the range is unchanged");
    assert_eq!(ed.cursor(), start, "but the cursor is at the other end");
    // …so extending now grows it the other way.
    press(&mut ed, "h");
    assert_eq!(ed.selection().0, start - 1);
}

#[test]
fn percent_selects_the_whole_buffer() {
    let mut ed = typed("上\n中\n下");
    press(&mut ed, "%");
    assert_eq!(ed.selection(), (0, ed.current_buffer().char_count()));
}

/// **Undo and redo**, against helix 25.07.1: `u` keeps every cursor, and
/// redo after `r` comes back to the change.
#[test]
fn undo_keeps_every_cursor_and_redo_finds_the_change() {
    let marked = |ed: &mut Editor| {
        press(ed, "iZ");
        ed.on_key(Key::Esc);
        ed.current_buffer().text().to_string()
    };
    let mut ed = typed("ab\ncd\nef\n");
    press(&mut ed, "ggCCrxu");
    assert_eq!(marked(&mut ed), "Zab\nZcd\nZef\n");
    let mut ed = typed("aa\nbb\ncc\ndd\nee\n");
    press(&mut ed, "ggCCJu");
    assert_eq!(marked(&mut ed), "Zaa\nZbb\nZcc\ndd\nee\n");

    // `r` then a character through the input method, as Chinese is typed.
    let mut ed = typed("ab\ncd\nef\n");
    press(&mut ed, "gglr");
    ed.insert_committed("x");
    press(&mut ed, "jjuU");
    assert_eq!(marked(&mut ed), "aZx\ncd\nef\n");
}

#[test]
fn extend_to_line_bounds_covers_whole_lines() {
    let mut ed = typed("一二三\n四五六");
    press(&mut ed, "lv");
    press(&mut ed, "j");
    press(&mut ed, "X");
    assert_eq!(ed.selection(), (0, 7));
}

#[test]
fn dollar_keeps_the_selections_a_command_passes() {
    // helix's `$` (`shell_keep_pipe`): each selection goes to the command on
    // its own, and the ones it exits 0 on stay.
    use crate::editor::How;
    let mut ed = typed("甲\n乙\n丙\n");
    press(&mut ed, "ggCC");
    assert_eq!(ed.sel.len(), 3);
    press(&mut ed, "$");
    type_keys(&mut ed, "grep 乙\n");
    let want = ed.take_shell_request().expect("asked");
    assert_eq!(
        want.how,
        How::Keep(vec!["甲".into(), "乙".into(), "丙".into()])
    );
    ed.provide_kept(&[false, true, false]);
    assert_eq!(ed.sel.len(), 1);
    assert_eq!(ed.cursor_line(), 1);
    // None kept: all stay, and it is said.
    ed.provide_kept(&[false]);
    assert_eq!(ed.sel.len(), 1);
    assert!(!ed.status().is_empty());
}

#[test]
fn x_selects_a_line_and_d_deletes_the_selection() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "first\nsecond\nthird");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g')); // top

    // x selects the whole first line (including its newline).
    ed.on_key(Key::Char('x'));
    assert_eq!(ed.selection(), (0, 6)); // "first\n"

    // A second x extends to the second line.
    ed.on_key(Key::Char('x'));
    assert_eq!(ed.selection(), (0, 13)); // "first\nsecond\n"

    // d deletes the two selected lines.
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), "third");
}

#[test]
fn extend_mode_keeps_the_anchor_while_moving() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "abcdef");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g')); // cursor at 0

    // v enters select mode; two l's extend the selection to cover "abc" —
    // the cursor's own grapheme is already in it.
    ed.on_key(Key::Char('v'));
    assert!(ed.is_extending());
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.selection(), (0, 3));

    // d deletes the selection and leaves select mode.
    ed.on_key(Key::Char('d'));
    assert_eq!(ed.current_buffer().text(), "def");
    assert!(!ed.is_extending());
}

#[test]
fn esc_leaves_select_mode() {
    let mut ed = typed("abc");
    ed.on_key(Key::Char('v'));
    assert!(ed.is_extending());
    ed.on_key(Key::Esc);
    assert!(!ed.is_extending(), "Esc is every modal editor's way out");
}

/// **`A-x` 縮到整行**（helix 的 `shrink_to_line_bounds`）——`X` 的反面。
#[test]
fn shrinking_to_line_bounds_is_the_other_half_of_x() {
    // 從第一行中間選到第三行中間：兩頭都不在行界上，所以收成中間那一整行。
    let mut ed = typed("一二三\n四五六\n七八九\n");
    press(&mut ed, "ggl");
    press(&mut ed, "vjj");
    ed.on_key(Key::Alt('x'));
    let (from, to) = ed.selection();
    assert_eq!(from, 4, "開頭挪到第二行的行首");
    assert_eq!(to, 8, "末尾退到第三行之前");
    // 跨不過一行的，一個字都不動——helix 自己也不動。
    let mut ed = typed("一二三\n");
    press(&mut ed, "ggvl");
    let was = ed.selection();
    ed.on_key(Key::Alt('x'));
    assert_eq!(ed.selection(), was, "一行之內不動");
}

/// **多選區那四個 helix 綁着的鍵**（§5.13.6）。
///
/// `A-,` 去掉主選區（`,` 的反面）、`A--` 全併成一段、`A-_` 只併挨着的、`A-:` 全部
/// 轉成正向。
#[test]
fn the_four_multi_selection_keys_helix_has() {
    // `C` 往下複製一段選區，造出三個光標。
    let three = || {
        let mut ed = typed("甲一\n乙二\n丙三\n");
        press(&mut ed, "ggC");
        press(&mut ed, "C");
        ed
    };
    let mut ed = three();
    assert_eq!(ed.sel.len(), 3);
    // `A-,` 去掉主選區，剩兩段。
    ed.on_key(Key::Alt(','));
    assert_eq!(ed.sel.len(), 2, "去掉主選區");
    // 只剩一段的時候不動，而且說一句。
    let mut ed = typed("甲\n");
    press(&mut ed, "gg");
    ed.on_key(Key::Alt(','));
    assert_eq!(ed.sel.len(), 1);
    assert!(!ed.status().is_empty(), "說一句，不是一聲不吭");
    // `A--` 把三段拉成一段，從最前到最後。
    let mut ed = three();
    ed.on_key(Key::Alt('-'));
    assert_eq!(ed.sel.len(), 1);
    assert_eq!(ed.selection().0, 0);
    assert!(ed.selection().1 >= 6, "拉到第三行：{:?}", ed.selection());
    // `A-_` 只併挨着的——三段各在一行、中間隔着字，所以一段都不併。
    let mut ed = three();
    ed.on_key(Key::Alt('_'));
    assert_eq!(ed.sel.len(), 3, "隔着字的不併");
    // `A-:` 全部轉成正向。
    let mut ed = typed("alpha beta\n");
    press(&mut ed, "gglllvbb");
    assert!(ed.sel.head() < ed.sel.anchor(), "先弄成反向的");
    ed.on_key(Key::Alt(':'));
    assert!(ed.sel.head() >= ed.sel.anchor(), "轉成正向");
}

/// **選區模式裏 `/`/`n`/`N` 加一段選區**（量過 helix）。
///
/// helix 的 select 下 `n`/`N` 綁的是 `extend_search_next`/`_prev`，`/` 的搜索走
/// `Movement::Extend` 且**模式不變**——而 `search_impl` 的 `Extend` 是把命中**推進**
/// 選區裏、當主選區，原來那一段留着，不是把它一路拉長。
#[test]
fn searching_inside_a_selection_extends_it() {
    let mut ed = typed("alpha beta gamma\n");
    press(&mut ed, "gg");
    press(&mut ed, "v");
    press(&mut ed, "/gamma");
    ed.on_key(Key::Enter);
    assert!(ed.is_extending(), "還在選區模式裏");
    assert_eq!(ed.sel.len(), 2, "the match is a selection of its own");
    let (from, to) = ed.selection();
    assert_eq!((from, to), (11, 16), "the primary is gamma");
    // Normal 裏還是跳走，不是延伸。
    let mut ed = typed("alpha beta gamma\n");
    press(&mut ed, "gg");
    press(&mut ed, "/gamma");
    ed.on_key(Key::Enter);
    assert!(!ed.is_extending());
    assert_eq!(ed.selection().0, 11, "選中的就是那一處");
}

/// **次選區交出去的是撐開一個字素之後的範圍，而且塌着的那些也要交**（#405）。
///
/// 主選區塌着的時候有光標替它說話，次選區没有——它塌着的時候能被看見的只有它站的那
/// 一格底色。所以這一支不許像 `span()` 那樣回一個零寬的範圍，否則 `C` 複製出來的那一
/// 串空光標在屏幕上一個都看不見。
#[test]
fn the_secondary_selections_are_a_grapheme_wide_even_when_collapsed() {
    let mut ed = typed("那年冬天\n雪下得早");
    assert!(
        ed.secondary_selections().is_empty(),
        "只有一段的時候什麽都不交，畫面才會一格不動"
    );

    // 第二段塌在第 6 個字上（第二行的「下」）。
    ed.sel.push(crate::selection::Range::at(6));
    let secondary = ed.secondary_selections();
    assert_eq!(secondary.len(), 1, "兩段裏有一段不是主選區：{secondary:?}");
    assert_eq!(
        secondary[0],
        (0, 1),
        "主選區是剛加進去的那一段，交出來的是原來那個"
    );

    // 撐開的那一段照樣多一個字素。
    ed.sel.push(crate::selection::Range::new(2, 3));
    let mut secondary = ed.secondary_selections();
    secondary.sort();
    assert_eq!(
        secondary,
        vec![(0, 1), (6, 7)],
        "兩段次選區，各自寬一個字素"
    );
}

/// **`C` 往下再加一個選區，`A-C` 往上，`,` 只留主選區**（#405，helix 的拼法）。
#[test]
fn the_capital_c_grows_a_second_selection_down_the_page() {
    let mut ed = typed("- 買菜\n- 倒垃圾\n- 寫第三章\n");
    press(&mut ed, "ggll"); // 停在第一行第三格（「買」）
    assert_eq!(ed.sel.len(), 1);

    press(&mut ed, "C");
    assert_eq!(ed.sel.len(), 2, "第二行同一列長出一段");
    press(&mut ed, "C");
    assert_eq!(ed.sel.len(), 3, "第三行也是");

    // 三段各在各行的同一列上。
    let rope = ed.current_buffer().rope().clone();
    let lines: Vec<usize> = {
        let mut lines: Vec<usize> = ed.sel.iter().map(|r| rope.char_to_line(r.head)).collect();
        lines.sort();
        lines
    };
    assert_eq!(lines, vec![0, 1, 2], "一行一段");

    // 主選區是最後長出來的那一個。
    assert_eq!(rope.char_to_line(ed.sel.primary().head), 2);

    // `,` 收回去。
    press(&mut ed, ",");
    assert_eq!(ed.sel.len(), 1, "只留主選區");
    assert_eq!(
        rope.char_to_line(ed.sel.primary().head),
        2,
        "留下的是主選區那一段"
    );

    // `A-C` 往上長。
    ed.on_key(Key::Alt('C'));
    assert_eq!(ed.sel.len(), 2, "往上也長得出來");
}

/// Warning: **太短的行跳過，不是把選區壓到行尾**（helix 的規矩）。
///
/// 一串長短不一的列表項，壓到行尾等於在每一行的不同位置放一個光標，那不是「同一列」。
#[test]
fn a_copied_selection_skips_a_line_that_is_too_short() {
    let mut ed = typed("甲乙丙丁\n戊\n己庚辛壬\n");
    press(&mut ed, "gglll"); // 第一行第四格（「丁」）
    press(&mut ed, "C");
    assert_eq!(ed.sel.len(), 2, "第二行只有一個字，跳過它");
    let rope = ed.current_buffer().rope().clone();
    assert_eq!(
        rope.char_to_line(ed.sel.primary().head),
        2,
        "落在第三行，不是被壓到第二行的行尾"
    );
}

/// 往下没有一行到得了這一列的時候，說一句而不是靜靜地什麽都不做。
#[test]
fn copying_says_so_when_there_is_no_room() {
    let mut ed = typed("甲乙丙丁\n戊\n");
    press(&mut ed, "gglll");
    press(&mut ed, "C");
    assert_eq!(ed.sel.len(), 1, "下面没有一行夠長");
    assert!(!ed.status().is_empty(), "要說一句：{:?}", ed.status());
}

/// **移動作用在每一段上**（#405 Phase 1 第四步）。
#[test]
fn a_motion_moves_every_selection_not_just_the_primary() {
    let mut ed = typed("甲乙丙丁\n戊己庚辛\n壬癸子丑\n");
    press(&mut ed, "ggCC");
    assert_eq!(ed.sel.len(), 3, "三行同一列各一段");

    // `l` 三段各往右一格。
    let before: Vec<usize> = ed.sel.iter().map(|r| r.head).collect();
    press(&mut ed, "l");
    let after: Vec<usize> = ed.sel.iter().map(|r| r.head).collect();
    assert_eq!(ed.sel.len(), 3, "還是三段");
    for (was, now) in before.iter().zip(&after) {
        assert_eq!(
            *now,
            was + 1,
            "每一段都往右走了一格：{before:?} → {after:?}"
        );
    }

    // `f` 等一個字符，逐段各找各的：三行的第四個字各不相同。
    let mut ed = typed("甲乙丙丁\n戊己丙辛\n壬癸丙丑\n");
    press(&mut ed, "ggCC");
    press(&mut ed, "f丙");
    let rope = ed.current_buffer().rope().clone();
    let heads: Vec<(usize, usize)> = ed
        .sel
        .iter()
        .map(|r| {
            (
                rope.char_to_line(r.head),
                r.head - rope.line_to_char(rope.char_to_line(r.head)),
            )
        })
        .collect();
    assert_eq!(ed.sel.len(), 3, "三段都找到了自己那一行的 丙");
    for (_, column) in &heads {
        assert_eq!(*column, 2, "各在各行的第三格：{heads:?}");
    }

    // `gl` 到各自的行尾——三行一樣長，所以三段都在。
    let mut ed = typed("甲乙丙丁\n戊己庚辛\n壬癸子丑\n");
    press(&mut ed, "ggCC");
    press(&mut ed, "gl");
    assert_eq!(ed.sel.len(), 3, "三段各到各自的行尾");

    // **`gg` moves every selection, and they merge into one** (measured
    // against helix 25.07.1, whose `goto_file_start_impl` transforms each),
    // not the primary alone.
    let mut ed = typed("甲乙丙丁\n戊己庚辛\n壬癸子丑\n");
    press(&mut ed, "ggllCC");
    press(&mut ed, "gg");
    assert_eq!(ed.sel.len(), 1, "三段一起到檔首，併成一段");
}

/// **helix's rules for making selections** (measured against helix
/// 25.07.1): `C` copies a selection a whole selection-height down, `A-s`
/// puts a cursor on an empty line, `S` keeps an empty piece, and `C-d` moves
/// every cursor.
#[test]
fn copying_and_splitting_selections_follow_helix() {
    let rows = |ed: &Editor| -> Vec<usize> {
        let rope = ed.current_buffer().rope().clone();
        ed.sel.iter().map(|r| rope.char_to_line(r.head)).collect()
    };
    let mut ed = typed("ab\ncd\nef\ngh\n");
    press(&mut ed, "ggxxC");
    assert_eq!(ed.sel.len(), 2);
    let rope = ed.current_buffer().rope().clone();
    let spans: Vec<String> = ed
        .sel
        .iter()
        .map(|r| {
            let (a, b) = r.span();
            rope.slice(a..crate::motion::next_grapheme(&rope, b))
                .to_string()
        })
        .collect();
    assert_eq!(spans, vec!["ab\ncd\n", "ef\ngh\n"]);

    let mut ed = typed("ab\n\ncd\n");
    press(&mut ed, "%");
    ed.on_key(Key::Alt('s'));
    press(&mut ed, "AX");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "abX\nX\ncdX\n");

    let mut ed = typed("a,b,,c\n");
    press(&mut ed, "%S,");
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.len(), 4);

    let text: String = (0..60).map(|i| format!("line {i:02}\n")).collect();
    let mut ed = typed(&text);
    press(&mut ed, "ggC");
    ed.on_key(Key::Ctrl('d'));
    let at = rows(&ed);
    assert_eq!(at.len(), 2);
    assert!(
        at[0] > 1 && at[1] == at[0] + 1,
        "both moved, one apart: {at:?}"
    );
}

/// **Multi-selection edges measured against helix 25.07.1**: `a` at the
/// other cursors, `>` twice on one line, `v j` overlaps, `u` keeping every
/// cursor, `i` keeping its selection, and the way a merged selection faces.
#[test]
fn several_selections_leave_insert_indent_merge_and_undo_as_helix_does() {
    let spans = |ed: &Editor| -> Vec<String> {
        let rope = ed.current_buffer().rope().clone();
        ed.sel
            .iter()
            .map(|r| {
                let (a, b) = r.span();
                rope.slice(a..crate::motion::next_grapheme(&rope, b))
                    .to_string()
            })
            .collect()
    };
    // `a`, type, `Esc`: every selection is the old one plus what was typed.
    let mut ed = typed("ab\nab\nab\n");
    press(&mut ed, "ggCaX");
    ed.on_key(Key::Esc);
    assert_eq!(spans(&ed), vec!["aX", "aX"]);
    // `>` with two cursors on one line indents it once, and they move with it.
    let mut ed = typed("a a\n");
    press(&mut ed, "%sa");
    ed.on_key(Key::Enter);
    press(&mut ed, ">");
    let pad = " ".repeat(ed.indent_width());
    assert_eq!(ed.current_buffer().text(), format!("{pad}a a\n"));
    assert_eq!(spans(&ed), vec!["a", "a"]);
    // `C` `v` `j` on three lines: the two selections overlap and merge.
    let mut ed = typed("abc\nabc\nabc\n");
    press(&mut ed, "ggCvj");
    assert_eq!(ed.sel.len(), 1, "{:?}", spans(&ed));
    // `u` brings back every cursor, where the typing began.
    let mut ed = typed("abc\nabc\n");
    press(&mut ed, "ggCAX");
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.sel.len(), 2);
    assert_eq!(spans(&ed), vec!["\n", "\n"]);
    // `i` keeps the selection, after what was typed.
    let mut ed = typed("foo bar\nfoo bar\n");
    press(&mut ed, "ggCwiX");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "Xfoo bar\nXfoo bar\n");
    assert_eq!(spans(&ed), vec!["foo ", "foo "]);
    // …and a move inside the insert drops it, as helix's `i` `→` does.
    let mut ed = typed("foo bar\n");
    press(&mut ed, "ggwi");
    ed.on_key(Key::Right);
    press(&mut ed, "X");
    ed.on_key(Key::Esc);
    assert_eq!(spans(&ed), vec!["o"]);
    // `b` from the file's start merges backward, as helix's `Range::merge`.
    let mut ed = typed("xa xb\n");
    press(&mut ed, "%sx");
    ed.on_key(Key::Enter);
    press(&mut ed, "b");
    let one = ed.sel.primary();
    assert!(one.anchor > one.head, "{one:?}");
}

/// **The keys that must reach every selection, not the primary alone**
/// (measured against helix 25.07.1 with two cursors): `~`, `Home`/`End`,
/// `ge`, the insert mode's arrows and `C-w`, and a paste at one cursor of two
/// copied pieces.
#[test]
fn the_keys_that_moved_the_primary_alone_reach_every_selection() {
    let lines = |ed: &Editor| ed.current_buffer().text();
    // `~` at both cursors.
    let mut ed = typed("ab\ncd\n");
    press(&mut ed, "ggC~");
    assert_eq!(lines(&ed), "Ab\nCd\n");
    // `End` puts both on their own line's last character.
    let mut ed = typed("abc\nabcde\n");
    press(&mut ed, "ggC");
    ed.on_key(Key::End);
    let rope = ed.current_buffer().rope().clone();
    let cols: Vec<usize> = ed
        .sel
        .iter()
        .map(|r| r.head - rope.line_to_char(rope.char_to_line(r.head)))
        .collect();
    assert_eq!(cols, vec![2, 4], "{cols:?}");
    // `ge`: every selection to the last line, merged.
    let mut ed = typed("ab\nab\nab\n");
    press(&mut ed, "ggCge");
    assert_eq!(ed.sel.len(), 1);
    // Insert mode: `Right` then typing, at both cursors.
    let mut ed = typed("ab\nab\n");
    press(&mut ed, "ggCi");
    ed.on_key(Key::Right);
    press(&mut ed, "X");
    ed.on_key(Key::Esc);
    assert_eq!(lines(&ed), "aXb\naXb\n");
    // Insert mode: `C-w` at both cursors.
    let mut ed = typed("foo bar\nfoo bar\n");
    press(&mut ed, "%");
    ed.on_key(Key::Alt('s'));
    press(&mut ed, "A");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Esc);
    assert_eq!(lines(&ed), "foo \nfoo \n");
    // Two pieces copied, pasted at one cursor: the first piece, as helix's
    // `paste_impl` hands one value per selection.
    let mut ed = typed("abc\nabc\n");
    press(&mut ed, "ggCly,P");
    assert_eq!(lines(&ed), "abc\nabbc\n");
}

/// **編輯逐段各做一次，而且只留一個撤銷點**（#405 Phase 1 第五步）。
#[test]
fn an_edit_runs_on_every_selection_and_undoes_as_one() {
    let mut ed = typed("甲乙丙\n丁戊己\n庚辛壬\n");
    press(&mut ed, "ggCC");
    assert_eq!(ed.sel.len(), 3, "三行同一列各一段");

    press(&mut ed, "d");
    assert_eq!(
        ed.current_buffer().text(),
        "乙丙\n戊己\n辛壬\n",
        "三行的第一個字一起没了"
    );
    assert_eq!(ed.sel.len(), 3, "三段都還在");

    // Warning: **一次 `u` 全退回去。** N 段就是 N 次 snapshot，不堵住的話按一次只退一行。
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "甲乙丙\n丁戊己\n庚辛壬\n",
        "一個撤銷點"
    );
}

/// Warning: **前面那一刀會把後面幾段的新位置推走**，所以從後往前做的時候收着的結果要跟着挪。
///
/// Warning: **這一條驗過它抓不抓得住**：把 `edit_each` 裏挪位那一段關掉，它報
/// `[(0,0), (1,2), (3,0)]` —— 第二段歪了兩格，第三段整個跑到第四行去了。
#[test]
fn the_selections_after_an_edit_land_where_the_text_actually_is() {
    let mut ed = typed("甲乙丙丁戊\n己庚辛壬癸\n子丑寅卯辰\n");
    press(&mut ed, "ggCC");
    // 各選各行的頭兩個字：`v` 撐開再 `l`。
    press(&mut ed, "vl");
    press(&mut ed, "d");
    assert_eq!(
        ed.current_buffer().text(),
        "丙丁戊\n辛壬癸\n寅卯辰\n",
        "三行各去掉頭兩個字"
    );

    // 三段各落在各自那一行的行首，而不是被前面那一刀推歪。
    let rope = ed.current_buffer().rope().clone();
    let where_: Vec<(usize, usize)> = ed
        .sel
        .iter()
        .map(|r| {
            let line = rope.char_to_line(r.head);
            (line, r.head - rope.line_to_char(line))
        })
        .collect();
    assert_eq!(where_, vec![(0, 0), (1, 0), (2, 0)], "各在各行的行首");
}

/// **插入模式下 N 個光標一起打字**（#405 Phase 1 第六步）——md 列表集體操作的那個用例。
#[test]
fn typing_in_insert_lands_at_every_selection() {
    let mut ed = typed("- 買菜\n- 倒垃圾\n- 寫第三章\n");
    press(&mut ed, "ggCC");
    assert_eq!(ed.sel.len(), 3);

    press(&mut ed, "i");
    assert_eq!(ed.mode(), Mode::Insert, "{}", ed.status());
    assert_eq!(ed.sel.len(), 3, "三段各進各的插入點");
    for c in "☐ ".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "☐ - 買菜\n☐ - 倒垃圾\n☐ - 寫第三章\n",
        "三行各多了一個記號"
    );

    // Warning: 一次插入是一次撤銷（§5.12.3），N 段也是一次。
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "- 買菜\n- 倒垃圾\n- 寫第三章\n",
        "一個撤銷點，不是每敲一鍵一個"
    );
}

/// `c` 逐段各改各的，改完打的字也落在每一段上。
#[test]
fn the_change_key_reaches_every_selection() {
    let mut ed = typed("- 買菜\n- 倒垃圾\n- 寫第三章\n");
    press(&mut ed, "ggCC");
    press(&mut ed, "c");
    assert_eq!(ed.mode(), Mode::Insert, "{}", ed.status());
    ed.on_key(Key::Char('▸'));
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "▸ 買菜\n▸ 倒垃圾\n▸ 寫第三章\n",
        "三行的記號一起換了"
    );
}

/// **目標列每一段各記一份**（#405）。
///
/// 不是 `Editor` 上的一個 `goal_column`——那樣 N 段一起按 `j` 會一起瞄準主選區那一
/// 列。這一條驗兩件事：兩段各在各的列上往下走；跨過一行短行之後，原來那一列還記得
/// 住。
#[test]
fn every_selection_remembers_its_own_goal_column() {
    // 甲乙丙丁戊 / 己庚辛 / 壬癸子丑寅 —— 中間那一行到得了第二格，到不了第五格。
    // Warning: 中間那一行不能只有一個字：兩段會一起被壓到同一格，`normalize` 當場把它們併成
    // 一段，於是要驗的那件事還没開始就没了。
    let mut ed = typed("甲乙丙丁戊\n己庚辛\n壬癸子丑寅\n");
    let rope = ed.current_buffer().rope().clone();
    let column = |ed: &Editor, at: usize| {
        let rope = ed.current_buffer().rope();
        at - rope.line_to_char(rope.char_to_line(at))
    };

    // 兩段：第一行第二格、第一行第五格。Warning: 直接裝，因為 `C` 造出來的兩段在同一列上，
    // 同一列的話「共用一個目標列」和「各記一份」看起來一樣。
    ed.sel = crate::selection::Selections::one(crate::selection::Range::at(1));
    ed.sel.push(crate::selection::Range::at(4));
    assert_eq!(ed.sel.len(), 2);

    // 往下一行：一段落在第二格，一段落在第五格。
    press(&mut ed, "j");
    let mut at: Vec<usize> = ed.sel.iter().map(|r| r.head).collect();
    at.sort();
    let lines: Vec<usize> = at.iter().map(|&a| rope.char_to_line(a)).collect();
    assert_eq!(lines, vec![1, 1], "兩段都到了第二行");
    let cols: Vec<usize> = at.iter().map(|&a| column(&ed, a)).collect();
    // 第二行到得了第二格，到不了第五格——後面那一段被壓到行尾。
    assert_eq!(cols, vec![1, 3], "一段照走，一段被壓到行尾：{cols:?}");

    // Warning: 要緊的是**再往下一行**：各自回到自己原來那一列。
    press(&mut ed, "j");
    let mut at: Vec<usize> = ed.sel.iter().map(|r| r.head).collect();
    at.sort();
    let cols: Vec<usize> = at.iter().map(|&a| column(&ed, a)).collect();
    assert_eq!(cols, vec![1, 4], "各自回到第二格和第五格：{cols:?}");
}

/// **`A-s` 把每一段選區按行切開**（#405 Phase 2，helix 的
/// `split_selection_on_newline`）。
#[test]
fn alt_s_splits_a_selection_into_one_per_line() {
    let mut ed = typed("甲一\n乙二\n丙三\n丁四\n");
    press(&mut ed, "gg");
    // 選中頭三行：`x` 選一行，再按兩次往下延。
    press(&mut ed, "xxx");
    assert_eq!(ed.sel.len(), 1, "還是一段");

    ed.on_key(Key::Alt('s'));
    assert_eq!(
        ed.sel.len(),
        3,
        "一行一段：{:?}",
        ed.sel.iter().collect::<Vec<_>>()
    );

    // 三段各在各行，而且各自蓋住那一行的正文。
    let rope = ed.current_buffer().rope().clone();
    let got: Vec<String> = ed
        .sel
        .iter()
        .map(|r| {
            let (a, b) = ed.drawn(*r);
            rope.slice(a..b).chars().collect()
        })
        .collect();
    assert_eq!(got, vec!["甲一", "乙二", "丙三"], "每一段就是那一行");

    // Warning: 只佔一行的選區切完還是一段，不是零段。
    let mut ed = typed("甲一\n乙二\n");
    press(&mut ed, "ggx");
    ed.on_key(Key::Alt('s'));
    assert_eq!(ed.sel.len(), 1, "一行切不出第二段");
}

/// **正則那四個**（`s`/`S`/`A-k`/`A-K`，#405 Phase 2）。
///
/// Warning: 它們開的是**搜索那一扇**提示行，所以拼音、簡繁、模糊、正則四個開關一起管用，
/// 中文也照打——helix 的 `s` 只認正則。
#[test]
fn the_regex_family_sifts_the_selections() {
    let after = |steps: &str| {
        let mut ed = typed("甲一 甲二 甲三\n乙一 乙二\n丙一 甲四\n");
        press(&mut ed, "gg");
        press(&mut ed, steps);
        ed
    };

    // `s` 在每一段選區裏選出所有匹配。全選之後找「甲」，四處。
    // Warning: `press` 不認 `\n`，Enter 要自己按——它逐字元送 `Key::Char`。
    let mut ed = after("%s甲");
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.len(), 4, "四個甲：{:?}", ed.status());

    // `K` 只留下匹配的那幾段：按行切開之後，帶「甲」的有兩行。（`A-k` 不是它的別
    // 名，helix 没有；那是風味的移動行。）
    let mut ed = after("%");
    ed.on_key(Key::Alt('s'));
    assert_eq!(ed.sel.len(), 3, "先切成三行");
    ed.on_key(Key::Char('K'));
    for c in "甲".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.len(), 2, "第一行和第三行有甲");

    // `A-K` 反過來，只剩没有「甲」的那一行。
    let mut ed = after("%");
    ed.on_key(Key::Alt('s'));
    ed.on_key(Key::Alt('K'));
    for c in "甲".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.len(), 1, "只剩第二行");

    // Warning: **一處都没有的時候選區不動**，並且說一句——清空是没有這個狀態的。
    let mut ed = after("%");
    let before = ed.sel.len();
    press(&mut ed, "s戊");
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.len(), before, "没動");
    assert!(!ed.status().is_empty(), "要說一句：{:?}", ed.status());
}

/// Warning: **`Esc` 退出去要把那一格放掉**，不然下一次按 `/` 會做上一次那件事。
#[test]
fn leaving_the_sift_prompt_does_not_leave_the_key_armed() {
    let mut ed = typed("甲一 甲二\n");
    press(&mut ed, "gg");
    press(&mut ed, "%");
    press(&mut ed, "s");
    ed.on_key(Key::Esc);
    // 現在按普通的搜索：它該是搜索，不該去篩選區。
    let before = ed.sel.len();
    press(&mut ed, "/甲");
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.len(), before, "那是一次搜索，不是一次篩選");
}

/// **`(` `)` 換主選區，`_` 去兩端空白，`&` 對齊**（#405 Phase 3）。
#[test]
fn phase_three_turns_trims_and_aligns() {
    // `(` `)` 一段都不動，動的只是哪一段是主的。
    let mut ed = typed("甲一\n乙二\n丙三\n");
    press(&mut ed, "ggCC");
    assert_eq!(ed.sel.len(), 3);
    let was = ed.sel.primary_index();
    press(&mut ed, ")");
    assert_eq!(ed.sel.len(), 3, "一段都没動");
    assert_ne!(ed.sel.primary_index(), was, "換了一段");
    press(&mut ed, "(");
    assert_eq!(ed.sel.primary_index(), was, "轉回來了");

    // `_` 去兩端空白。按行切開之後每一段帶着行首的縮進。
    let mut ed = typed("  甲一\n    乙二\n");
    press(&mut ed, "gg");
    press(&mut ed, "%");
    ed.on_key(Key::Alt('s'));
    assert_eq!(ed.sel.len(), 2);
    press(&mut ed, "_");
    let rope = ed.current_buffer().rope().clone();
    let got: Vec<String> = ed
        .sel
        .iter()
        .map(|r| {
            let (a, b) = ed.drawn(*r);
            rope.slice(a..b).chars().collect()
        })
        .collect();
    assert_eq!(got, vec!["甲一", "乙二"], "縮進去掉了：{got:?}");

    // `&` 把兩段的開頭對齊。Warning: 算的是**顯示寬度**：一個漢字兩格。
    // 甲 一\nabc 二\n ＝ 0甲 1空 2一 3換行 4a 5b 6c 7空 8二 9換行
    let mut ed = typed("甲 一\nabc 二\n");
    press(&mut ed, "gg");
    ed.sel = crate::selection::Selections::one(crate::selection::Range::at(2)); // 「一」
    ed.sel.push(crate::selection::Range::at(8)); // 「二」
    press(&mut ed, "&");
    let text = ed.current_buffer().text();
    // 「甲 」是三格，「abc 」是四格——補一個空格之後兩個都是四格。
    assert_eq!(text, "甲  一\nabc 二\n", "{text:?}");

    // Warning: 一個撤銷點。
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "甲 一\nabc 二\n");
}

/// **`"#p` 在第 N 段貼一個 N**（#405 Phase 3）——編號列表那個用例。
///
/// §5.13.1 說的就是它：一串列表項要編號，不用一行一行敲。
#[test]
fn the_hash_register_numbers_the_selections() {
    let mut ed = typed("- 買菜\n- 倒垃圾\n- 寫第三章\n- 回信\n");
    press(&mut ed, "gg");
    press(&mut ed, "CCC"); // 四行同一列各一個光標
    press(&mut ed, "l"); // 挪到記號後面那一格
    assert_eq!(ed.sel.len(), 4);
    press(&mut ed, "\"#p");
    assert_eq!(
        ed.current_buffer().text(),
        "- 1買菜\n- 2倒垃圾\n- 3寫第三章\n- 4回信\n",
        "{:?}",
        ed.current_buffer().text()
    );

    // Warning: 一個撤銷點。
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "- 買菜\n- 倒垃圾\n- 寫第三章\n- 回信\n"
    );

    // Warning: **只有一段的時候它是「1」**，不是空的。
    let mut ed = typed("甲\n");
    press(&mut ed, "gg");
    press(&mut ed, "\"#p");
    assert!(
        ed.current_buffer().text().contains('1'),
        "{:?}",
        ed.current_buffer().text()
    );
}

/// `C-a`/`C-x` 也逐段各做各的（#405 Phase 3）。
#[test]
fn bumping_a_number_reaches_every_selection() {
    let mut ed = typed("1. 甲\n1. 乙\n1. 丙\n");
    press(&mut ed, "gg");
    press(&mut ed, "CC");
    assert_eq!(ed.sel.len(), 3);
    ed.on_key(Key::Ctrl('a'));
    assert_eq!(
        ed.current_buffer().text(),
        "2. 甲\n2. 乙\n2. 丙\n",
        "三行各加一：{:?}",
        ed.current_buffer().text()
    );
    // 一個撤銷點。
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "1. 甲\n1. 乙\n1. 丙\n");
}

/// **`A-(` `A-)` 輪轉的是裝在選區裏的字，邊界不動**（#405 Phase 3）。
#[test]
fn the_alt_parens_turn_what_the_selections_hold() {
    let rotate = |alt: char| {
        let mut ed = typed("甲\n乙乙\n丙丙丙\n");
        press(&mut ed, "gg");
        press(&mut ed, "%");
        ed.on_key(Key::Alt('s'));
        assert_eq!(ed.sel.len(), 3);
        ed.on_key(Key::Alt(alt));
        ed
    };

    // 往後：每一段拿上一段的字。
    let ed = rotate(')');
    assert_eq!(
        ed.current_buffer().text(),
        "丙丙丙\n甲\n乙乙\n",
        "{:?}",
        ed.current_buffer().text()
    );

    // 往前：反過來。
    let mut ed = rotate('(');
    assert_eq!(
        ed.current_buffer().text(),
        "乙乙\n丙丙丙\n甲\n",
        "{:?}",
        ed.current_buffer().text()
    );

    // Warning: 長短不一也對得上，而且一個撤銷點。
    assert_eq!(ed.sel.len(), 3, "還是三段");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "甲\n乙乙\n丙丙丙\n");
}

/// **竪排下目標格也每一段各記一份**（同 `goal_column`）。
///
/// `goal_slot` 不在 `Editor` 上——那樣 N 段一起按 `h` 會一起瞄準主選區那一格。
#[test]
fn every_selection_remembers_its_own_goal_slot_in_vertical() {
    let mut ed = typed("甲乙丙丁戊\n己庚辛\n壬癸子丑寅\n");
    ed.execute(":vertical").unwrap();
    press(&mut ed, "gg");
    // 兩段，各在第一縱的第二格和第五格。
    ed.sel = crate::selection::Selections::one(crate::selection::Range::at(1));
    ed.sel.push(crate::selection::Range::at(4));
    assert_eq!(ed.sel.len(), 2);

    let slot = |ed: &Editor, at: usize| {
        let rope = ed.current_buffer().rope();
        at - rope.line_to_char(rope.char_to_line(at))
    };

    // 跨到下一縱：中間那一縱只有三個字，第五格到不了。
    // Warning: **換縱用方向鍵**：`Left` 在竪排下永遠是下一縱，而哪個字母換縱歸
    // `vertical_keys` 管——驗的是目標格每段各記一份，和哪個字母無關，所以不該跟着
    // 出廠值翻。
    ed.on_key(Key::Left);
    let mut at: Vec<usize> = ed.sel.iter().map(|r| r.head).collect();
    at.sort();
    assert_eq!(ed.sel.len(), 2, "兩段還在：{at:?}");

    // Warning: 再跨一縱：各自回到自己原來那一格。
    ed.on_key(Key::Left);
    let mut at: Vec<usize> = ed.sel.iter().map(|r| r.head).collect();
    at.sort();
    let slots: Vec<usize> = at.iter().map(|&a| slot(&ed, a)).collect();
    assert_eq!(slots, vec![1, 4], "各自回到第二格和第五格：{slots:?}");
}

/// **多選區下不畫內嵌的 preedit**。核心這一側只負責答得出「有幾段」。
#[test]
fn the_editor_says_when_it_holds_many_selections() {
    let mut ed = typed("甲\n乙\n");
    press(&mut ed, "gg");
    assert!(!ed.has_many_selections(), "一段");
    press(&mut ed, "C");
    assert!(ed.has_many_selections(), "兩段");
    press(&mut ed, ",");
    assert!(!ed.has_many_selections(), "收回去之後又是一段");
}

/// Warning: **撤銷之後每一段選區都要收回來，不只是主選區**。
///
/// `undo` 叫的是 `set_head`/`set_anchor`，那兩支問的**永遠是主選區**，剩下幾段若
/// 還指着已經不存在的位置，下一幀 `draw_horizontal` 拿它們去切 rope，
/// `next_grapheme` 當場 panic，整個編輯器退出：
///
/// ```text
/// Char index out of bounds: char index 4, Rope char length 0
///   motion::right ← next_grapheme ← secondary_selections ← draw_horizontal
/// ```
#[test]
fn undo_pulls_every_selection_back_inside_the_text() {
    let mut ed = typed("- 買菜\n- 倒垃圾\n- 寫第三章\n- 回信\n");
    press(&mut ed, "gg");
    press(&mut ed, "CCC");
    press(&mut ed, "l");
    assert_eq!(ed.sel.len(), 4);
    press(&mut ed, "\"#p");
    press(&mut ed, "u");

    // 每一段都在文本裏面。
    let len = ed.current_buffer().rope().len_chars();
    for one in ed.sel.iter() {
        assert!(one.anchor <= len && one.head <= len, "{one:?} 超出 {len}");
    }
    // Warning: **而且畫面那一支不許崩**——這纔是真機上炸的那一步。
    for (a, b) in ed.secondary_selections() {
        assert!(a <= len && b <= len, "({a},{b}) 超出 {len}");
    }
}

/// Warning: **整份稿子被刪光也不許崩。** 日誌裏那一條的 rope 長度是 **0**。
#[test]
fn an_emptied_buffer_does_not_take_the_selections_out_of_bounds() {
    let mut ed = typed("甲一\n乙二\n丙三\n");
    press(&mut ed, "gg");
    press(&mut ed, "CC");
    assert_eq!(ed.sel.len(), 3);
    // 全選、刪光。
    press(&mut ed, "%");
    press(&mut ed, "d");
    let len = ed.current_buffer().rope().len_chars();
    for (a, b) in ed.secondary_selections() {
        assert!(a <= len && b <= len, "({a},{b}) 超出 {len}");
    }
    assert!(ed.sel.iter().all(|r| r.head <= len && r.anchor <= len));
}

/// **`:align`, mini.align's `=`**: the selected lines on the first sign, by
/// display width, `+=` and `=>` as one sign, one space either side; lines
/// without it left alone; under both keymaps.
#[test]
fn align_lines_up_the_selected_lines_on_a_sign() {
    let text = "a = 1\nlong_name += 2\n甲乙 => 3\nnone here\n  s =\"x=y\"\n";
    let lined = "a         = 1\nlong_name += 2\n甲乙      => 3\nnone here\n  s       = \"x=y\"\n";
    let mut ed = typed_vim(text);
    press(&mut ed, "ggVG");
    ed.execute(":align").unwrap();
    assert_eq!(ed.current_buffer().text(), lined, "vim");
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text, "one undo");

    let mut ed = typed(text);
    press(&mut ed, "%");
    ed.execute(":align =").unwrap();
    assert_eq!(ed.current_buffer().text(), lined, "helix");

    // Another sign; and one line is nothing to line up.
    let mut ed = typed("a: 1\nlonger: 2\n");
    press(&mut ed, "%");
    ed.execute(":align :").unwrap();
    assert_eq!(ed.current_buffer().text(), "a      : 1\nlonger : 2\n");
    // A full-width sign takes no spaces, and the padding is full-width.
    let mut ed = typed("甲：一\n乙乙乙：二\nab：三\n");
    press(&mut ed, "%");
    ed.execute(":align ：").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "甲\u{3000}\u{3000}：一\n乙乙乙：二\nab\u{3000}\u{3000}：三\n"
    );
    let mut ed = typed("a：一\n乙乙：二\n");
    press(&mut ed, "%");
    ed.execute(":align ：").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "a\u{3000} ：一\n乙乙：二\n",
        "a half column left over"
    );
    let mut ed = typed("a = 1\nb\n");
    press(&mut ed, "%");
    ed.execute(":align").unwrap();
    assert_eq!(ed.current_buffer().text(), "a = 1\nb\n");
    assert!(!ed.status().is_empty(), "says why");
}

/// **一組選區上按 `a`，每一段都插在它自己後面**。
///
/// `edit_each` 每一段都把 `pending`／`count`／寄存器擺回去，模式也要擺——否則第一趟
/// 跑完已經在插入態，而 `selection()` 在插入態不含光標下那一格，只有最後那一段對。
/// 拿真 helix 對過：`第一句話很長。!中間。!第三句也在這裏。!`。
#[test]
fn an_append_at_every_selection_lands_after_each_of_them() {
    let mut ed = typed("第一句話很長。中間。第三句也在這裏。\nz\n");
    press(&mut ed, "gg");
    // `%` 選全檔，`s。` 把它篩成每一個 `。` 一段。
    press(&mut ed, "%s。");
    ed.on_key(Key::Enter);
    press(&mut ed, "a!");
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().rope().to_string(),
        "第一句話很長。!中間。!第三句也在這裏。!\nz\n"
    );
}

/// **Single-cursor keys aligned with helix 25.07.1** (each measured): `I`
/// after the indent, `t` skipping the target next to it, `J` leaving the
/// cursor on its text, `C-u` keeping the indent and joining at a line's
/// start, `C-k` joining at its end, and `w` going on past a line break.
#[test]
fn single_cursor_keys_follow_helix() {
    let text = |ed: &Editor| ed.current_buffer().text();
    let span = |ed: &Editor| -> String {
        let rope = ed.current_buffer().rope().clone();
        let (a, b) = ed.sel.primary().span();
        rope.slice(a..crate::motion::next_grapheme(&rope, b).min(rope.len_chars()))
            .to_string()
    };
    let mut ed = typed("  ab\n");
    press(&mut ed, "ggIX");
    ed.on_key(Key::Esc);
    assert_eq!(text(&ed), "  Xab\n");

    let mut ed = typed("a,b,c\n");
    press(&mut ed, "ggt,");
    assert_eq!(span(&ed), "a,b");

    let mut ed = typed("ab\ncd\n");
    press(&mut ed, "ggJ");
    assert_eq!(text(&ed), "ab cd\n");
    assert_eq!(span(&ed), "a");

    let mut ed = typed("  abc\n");
    press(&mut ed, "gglA");
    ed.on_key(Key::Ctrl('u'));
    ed.on_key(Key::Esc);
    assert_eq!(text(&ed), "  \n");
    let mut ed = typed("ab\ncd\n");
    press(&mut ed, "ggji");
    ed.on_key(Key::Ctrl('u'));
    ed.on_key(Key::Esc);
    assert_eq!(text(&ed), "abcd\n");
    let mut ed = typed("ab\ncd\n");
    press(&mut ed, "ggA");
    ed.on_key(Key::Ctrl('k'));
    ed.on_key(Key::Esc);
    assert_eq!(text(&ed), "abcd\n");

    let mut ed = typed("xa\n\nyb\n");
    press(&mut ed, "ggww");
    assert_eq!(span(&ed), "yb");
    let mut ed = typed("xa\nyb");
    press(&mut ed, "ggjww");
    assert_eq!(span(&ed), "yb", "no break after it: nowhere to go");
}

/// **Under `v`, `n` adds the next match as a selection** (helix's
/// `search_impl` with `Movement::Extend` pushes it): `e` `*` `v` `n` `n` then
/// `c` changes all three.
#[test]
fn n_in_select_mode_adds_a_selection() {
    let mut ed = typed("cat dog cat dog cat\n");
    press(&mut ed, "gge*vnncX");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "X dog X dog X\n");
}

/// **Several cursors**, each case checked against helix or vim.
#[test]
fn several_cursors_after_the_review() {
    use yumete_cjk::KeyPreset;
    let text = |ed: &Editor| ed.current_buffer().text().to_string();

    // helix's redo puts the cursors back where the change left them, and an
    // undo after it back where they were before (helix 25.07.1, a `Z` typed
    // at each cursor after the keys).
    let marked = |keys: &[&str]| {
        let mut ed = typed("abc\ndef\n");
        press(&mut ed, "gg");
        for k in keys {
            match *k {
                "Esc" => {
                    ed.on_key(Key::Esc);
                }
                k => press(&mut ed, k),
            }
        }
        press(&mut ed, "iZ");
        ed.on_key(Key::Esc);
        text(&ed)
    };
    assert_eq!(marked(&["lCiX", "Esc", "gguU"]), "aXZbc\ndXZef\n");
    assert_eq!(marked(&["lCiX", "Esc", "uggU"]), "aXZbc\ndXZef\n");
    assert_eq!(marked(&["CiX", "Esc", "u,U"]), "XZabc\nXZdef\n");
    assert_eq!(marked(&["lCiX", "Esc", "uUggu"]), "aZbc\ndZef\n");

    // `Space c` comments every cursor's line, and the cursors stay on them.
    let mut ed = typed("fn a() {}\nfn b() {}\nfn c() {}\n");
    ed.set_syntax(crate::syntax::Syntax::Code(crate::code::Language::Rust));
    press(&mut ed, "gg");
    ed.on_key(Key::Char('C'));
    ed.on_key(Key::Char('C'));
    ed.on_key(Key::Char(' '));
    ed.on_key(Key::Char('c'));
    assert_eq!(
        text(&ed),
        "// fn a() {}\n// fn b() {}\n// fn c() {}\n",
        "every line, one decision"
    );
    press(&mut ed, "iX");
    ed.on_key(Key::Esc);
    assert_eq!(
        text(&ed),
        "X// fn a() {}\nX// fn b() {}\nX// fn c() {}\n",
        "no cursor left on stale text"
    );

    // vim: an operator and its motion run at every cursor.
    let mut ed = typed("one two three\nfour five six seven\n");
    ed.set_key_preset(KeyPreset::Vim);
    press(&mut ed, "gg");
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Alt('C'));
    press(&mut ed, "dw");
    assert_eq!(text(&ed), "two three\nfive six seven\n");
    // …and `u` brings every cursor back, not only the primary.
    press(&mut ed, "u");
    press(&mut ed, "iQ");
    ed.on_key(Key::Esc);
    assert_eq!(text(&ed), "Qone two three\nQfour five six seven\n");

    // vim: a counted insert repeats at every cursor, once each.
    let mut ed = typed("ab\ncd\n");
    ed.set_key_preset(KeyPreset::Vim);
    press(&mut ed, "j");
    ed.on_key(Key::Alt('C'));
    press(&mut ed, "3iX");
    ed.on_key(Key::Esc);
    assert_eq!(text(&ed), "XXXab\nXXXcd\n");

    // `J` with two cursors on one line joins it once (helix dedups).
    let mut ed = typed("aa bb\ncc\ndd\nee\n");
    press(&mut ed, "ggxsb");
    ed.on_key(Key::Enter);
    press(&mut ed, "J");
    assert_eq!(text(&ed), "aa bb cc\ndd\nee\n");

    // `C-a` with two cursors that reach one number bumps it once (vim's
    // rule; helix's only takes a selection that is the number).
    let mut ed = typed("k k 9\n");
    press(&mut ed, "xsk");
    ed.on_key(Key::Enter);
    ed.set_key_preset(KeyPreset::Vim);
    assert_eq!(ed.sel.len(), 2);
    ed.on_key(Key::Ctrl('a'));
    assert_eq!(text(&ed), "k k 10\n");

    // `md` on a pair that encloses another cursor moves that cursor by one
    // bracket, not two, and not by none.
    let mut ed = typed("(a\n[b]\nc)\n");
    press(&mut ed, "ggl");
    ed.on_key(Key::Char('C'));
    press(&mut ed, "mdm");
    press(&mut ed, "iX");
    ed.on_key(Key::Esc);
    assert_eq!(text(&ed), "Xa\nXb\nc\n");
}

/// **helix's `&` lines selections up in columns**, the nth on each line
/// with the nth on the others, by where each one's head is; a selection
/// over two lines refuses it. **`_` over nothing but blanks leaves the
/// primary's cursor.** Each measured in hx 25.07.1.
#[test]
fn helix_align_and_trim_as_helix_does() {
    let run = |text: &str, keys: &str| {
        let mut ed = typed(text);
        press(&mut ed, "gg");
        feed_helix(&mut ed, keys);
        ed.current_buffer().rope().to_string()
    };
    assert_eq!(
        run("one two one\nthree one four\nfive\n", "%so⏎&"),
        "      one two one\nthree one f our\nfive\n"
    );
    assert_eq!(
        run("one two one\nthree one four\nfive\n", "%sone⏎&"),
        "      one two one\nthree one four\nfive\n"
    );
    assert_eq!(
        run("ab cd\nefgh ij kl\nm\nnopq rs\n", "%S ⏎&"),
        "ab cd\nefgh ij kl\nm\nnopq rs\n"
    );
    assert_eq!(
        run("  alpha beta  \ngamma\n", "w_cZ⎋"),
        " Zalpha beta  \ngamma\n"
    );
}

/// **helix's `g|` moves every selection** (`goto_column_impl` transforms
/// each range): on three lines `CC5g|d` deletes each line's fifth
/// character, and in select mode each selection reaches its own fifth.
#[test]
fn goto_column_moves_every_selection() {
    let text = "abcdefgh\nabcdefgh\nabcdefgh\n";
    let mut ed = typed(text);
    press(&mut ed, "CC5g|d");
    assert_eq!(ed.current_buffer().text(), "abcdfgh\n".repeat(3));
    let mut ed = typed(text);
    press(&mut ed, "CCv5g|d");
    assert_eq!(ed.current_buffer().text(), "fgh\n".repeat(3));
}
