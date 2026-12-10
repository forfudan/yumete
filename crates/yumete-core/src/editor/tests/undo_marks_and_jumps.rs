//! Undo and redo, history by steps and by time, marks, the change list and
//! the jump list.

use super::*;

#[test]
fn an_edit_that_did_nothing_leaves_nothing_to_undo() {
    // An undo point is pushed when a command makes an edit, not when it
    // *announces* one: three keys that did nothing must not leave three undo
    // steps that do nothing, or `u` becomes "sometimes works".
    let mut ed = typed("那年冬天");
    press(&mut ed, "x");
    press(&mut ed, "d");
    assert_eq!(ed.current_buffer().text(), "");

    // Nothing left to delete. These change nothing, so they are not places
    // to come back to.
    press(&mut ed, "d");
    press(&mut ed, "d");
    press(&mut ed, "d");
    // Nor is an Insert session that typed nothing.
    press(&mut ed, "i");
    ed.on_key(Key::Esc);
    press(&mut ed, "a");
    ed.on_key(Key::Esc);

    ed.on_key(Key::Char('u'));
    assert_eq!(
        ed.current_buffer().text(),
        "那年冬天",
        "one `u` goes back to the last edit that happened"
    );

    // A refused edit is the same case: the guard stopped it, so there is
    // nothing to undo — and the text before it is still one `u` away.
    let (dir, csv) = a_table("undo");
    let mut ed = Editor::new();
    ed.open_file(&csv).unwrap();
    ed.goto_line(2);
    press(&mut ed, "l");
    press(&mut ed, "i");
    ed.on_key(Key::Char('土'));
    // **A tab, not the delimiter**: a cell holds the delimiter — the editor
    // quotes the field when one goes in — so the refusal this test needs is
    // the one character a cell of a delimited file still has no use for.
    ed.on_key(Key::Char('\t'));
    ed.on_key(Key::Char('\t'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.cell_text(1, 1), "土⿰木目");
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.cell_text(1, 1), "⿰木目", "the refusals cost nothing");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn every_far_jump_leaves_a_way_back() {
    // A table's `Enter` is not a one-way door: following 相 → 木 and coming
    // back does not mean remembering 相 and searching for it again.
    let dir = tmp().join(format!("yumete-jumps-{}", std::process::id()));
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

    // `:table-jump` goes and leaves a way back; `t?` shows and leaves
    // nothing, because nothing was left.
    ed.goto_line(2);
    press(&mut ed, "l"); // 相's 拆分
    let was = ed.cursor();
    press(&mut ed, " t?");
    assert_eq!(ed.cursor(), was, "a peek does not move you");
    ed.execute("table-jump 木").unwrap();
    assert_eq!(ed.cursor_line(), 2, "木's own row: {}", ed.status());
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor(), was, "and back where the jump started");
    ed.on_key(Key::Ctrl('i'));
    assert_eq!(ed.cursor_line(), 2, "…and forward again");

    // The same list holds every far motion, not only the table's.
    let mut ed = typed("一\n二\n三\n四\n五\n六\n七\n八\n");
    ed.execute("7").unwrap();
    assert_eq!(ed.cursor_line(), 6);
    ed.execute("2").unwrap();
    assert_eq!(ed.cursor_line(), 1);
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor_line(), 6, "back to where `:2` was typed");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor_line(), 0, "and to where `:7` was typed");
    // `gg` and `ge` are far motions too, and now leave a way back — which
    // is what `remember_jump`'s own doc comment always claimed.
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor_line(), 8, "and to where `gg` was pressed");
    ed.on_key(Key::Ctrl('o'));
    assert!(ed.status().contains("没有更早"), "{}", ed.status());
    ed.on_key(Key::Ctrl('i'));
    assert_eq!(ed.cursor_line(), 0);

    // A search is a link: you look something up and you want to be back
    // where you were writing.
    let mut ed = typed("一\n二\n三\n四\n五\n六\n七\n八\n");
    ed.execute("3").unwrap();
    let was = ed.cursor();
    press(&mut ed, "/八");
    ed.on_key(Key::Enter);
    assert_eq!(ed.cursor_line(), 7);
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor(), was, "back to where the search was typed");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_jump_list_follows_edits_files_and_windows() {
    // Shaped by how a writer and a helix/vim user each work.
    let dir = tmp().join(format!("yumete-jumps-fix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.md"), dir.join("b.md"));
    std::fs::write(&a, "一\n二\n三\n").unwrap();
    std::fs::write(&b, "乙\n").unwrap();
    let back = |ed: &mut Editor| ed.on_key(Key::Ctrl('o'));
    let line = |ed: &Editor| ed.cursor_line();

    // A place moves with what is written above it.
    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    press(&mut ed, "jjgg");
    press(&mut ed, "i零");
    ed.on_key(Key::Enter);
    ed.on_key(Key::Esc);
    back(&mut ed);
    assert_eq!(
        ed.current_buffer().rope().line(line(&ed)).to_string(),
        "三\n",
        "{}",
        ed.status()
    );

    // A file reached any way at all is a file `C-o` comes back from.
    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    press(&mut ed, "j");
    ed.open_file(&b).unwrap();
    back(&mut ed);
    assert_eq!(ed.current_buffer().display_name(), "a.md");
    assert_eq!(line(&ed), 1, "where it was left");
    press(&mut ed, "ga");
    assert_eq!(ed.current_buffer().display_name(), "b.md");
    back(&mut ed);
    assert_eq!(
        ed.current_buffer().display_name(),
        "a.md",
        "ga is a jump too"
    );

    // helix's `n` is not a jump: one `C-o` goes back to before the search.
    let mut ed = typed("甲\n乙\n甲\n乙\n甲\n");
    press(&mut ed, "gg");
    type_keys(&mut ed, "/甲\n");
    press(&mut ed, "n");
    assert_eq!(line(&ed), 4);
    back(&mut ed);
    assert_eq!(line(&ed), 0, "{}", ed.status());

    // `C-s` then `C-o` goes back, not nowhere; a count goes further.
    let mut ed = typed("一\n二\n三\n四\n");
    press(&mut ed, "gg");
    press(&mut ed, "j");
    ed.on_key(Key::Ctrl('s'));
    press(&mut ed, "j");
    ed.on_key(Key::Ctrl('s'));
    press(&mut ed, "j");
    ed.on_key(Key::Ctrl('s'));
    back(&mut ed);
    assert_eq!(line(&ed), 2, "the place before this one");
    press(&mut ed, "2");
    back(&mut ed);
    assert_eq!(line(&ed), 0, "two further back");

    // Each window walks its own list.
    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    press(&mut ed, "ge");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    let before = line(&ed);
    back(&mut ed);
    assert_eq!(
        line(&ed),
        before,
        "the other window's jump is not this one's"
    );

    // A closed file is opened again, under every keymap.
    for vim in [false, true] {
        let mut ed = Editor::new();
        if vim {
            ed.execute(":keymap vim").unwrap();
        }
        ed.open_file(&a).unwrap();
        ed.open_file(&b).unwrap();
        let index = ed
            .buffers
            .iter()
            .position(|b| b.display_name() == "a.md")
            .unwrap();
        ed.buffers.remove(index);
        ed.current = ed.buffers.len() - 1;
        back(&mut ed);
        let name = ed.current_buffer().display_name().to_string();
        assert_eq!(name, "a.md", "vim: {vim}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vim_counts_its_own_jump_motions() {
    // `:h jump-motions`: `}` is one, `ge` (back to a word's end) is not.
    let mut ed = typed_vim("一。\n\n二。\n\n三。\n");
    press(&mut ed, "}}");
    let far = ed.cursor_line();
    ed.on_key(Key::Ctrl('o'));
    assert!(ed.cursor_line() < far, "{}", ed.status());
    let mut ed = typed_vim("one two three\nfour\n");
    press(&mut ed, "$");
    assert_eq!(ed.cursor(), 12);
    press(&mut ed, "ge");
    ed.on_key(Key::Ctrl('o'));
    assert_ne!(
        ed.cursor(),
        12,
        "`ge` noted no jump, so `C-o` does not land where it started: {}",
        ed.status()
    );
}

#[test]
fn a_counted_edit_is_one_undo_point() {
    // **`100p` is one command in the hand, so it is one press of `u`** (#323).
    // `repeat` ran the action a hundred times and each announced a point of its
    // own, so taking back one keystroke took a hundred — which nobody reads as
    // 「precise」, they read it as 「undo is broken」.
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "ab");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('v'));
    ed.on_key(Key::Char('l'));
    ed.on_key(Key::Char('y'));
    let before = ed.current_buffer().text();

    type_keys(&mut ed, "10");
    ed.on_key(Key::Char('p'));
    let after = ed.current_buffer().text();
    assert_ne!(after, before, "ten pastes changed the text");
    assert!(after.len() > before.len() + 15, "all ten landed: {after:?}");

    ed.on_key(Key::Char('u'));
    assert_eq!(
        ed.current_buffer().text(),
        before,
        "one `u` takes back the whole count"
    );

    // …and it is still *one* point, not a group that swallowed what came
    // before: redo puts it back, and a second undo goes past it.
    ed.on_key(Key::Char('U'));
    assert_eq!(ed.current_buffer().text(), after, "redo restores the run");
}

#[test]
fn a_mark_names_a_place_and_survives_the_afternoon() {
    // The jump list remembers where you came *from*; a mark remembers
    // where you meant to come back **to**.
    let dir = tmp().join(format!("yumete-marks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let one = dir.join("ch01.md");
    let two = dir.join("ch02.md");
    std::fs::write(&one, "一\n二\n三\n四\n五\n").unwrap();
    std::fs::write(&two, "甲\n乙\n丙\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    ed.goto_line(4);
    press(&mut ed, "M");
    ed.on_key(Key::Char('a'));
    assert!(ed.status().contains('a'), "{}", ed.status());

    // Off to another chapter, and back by name — the file opens itself.
    ed.open_file(&two).unwrap();
    ed.goto_line(2);
    press(&mut ed, "'");
    ed.on_key(Key::Char('a'));
    assert_eq!(ed.cursor_line(), 3, "{}", ed.status());
    assert_eq!(ed.current_buffer().path(), Some(one.as_path()));

    // …and `C-o` goes back to where `'a` was pressed, because a mark is a
    // jump.
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.current_buffer().path(), Some(two.as_path()));

    // A letter nobody marked says so rather than moving.
    press(&mut ed, "'");
    ed.on_key(Key::Char('z'));
    assert!(ed.status().contains('z'), "{}", ed.status());
    std::fs::remove_dir_all(&dir).ok();
}

/// **指名開一個檔，回到上次停的那一行**。
///
/// Warning: **和會話是兩件事。** 會話按工作路徑分檔、只記二十四個，而且 `restore_session`
/// 有一道閘——**只在没有指名文件的時候才還原**，所以 `ye 某個檔` 不靠它回到上次那
/// 一行。這一份是全局的 `places.txt`，記一千個，答的是「不管從哪裏打開，這個檔我
/// 停在哪」。
#[test]
fn opening_a_file_by_name_goes_back_to_where_i_was() {
    let dir = tmp().join(format!("yumete-places-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let one = dir.join("ch01.md");
    std::fs::write(
        &one,
        (1..=40).map(|n| format!("第{n}行\n")).collect::<String>(),
    )
    .unwrap();

    let mut ed = Editor::new();
    ed.knows_its_paths(dir.join("nothing.toml"), dir.join("data"));
    ed.open_file(&one).unwrap();
    ed.goto_line(20);
    assert_eq!(ed.cursor_line(), 19);
    // Warning: **`places.txt` 不靠會話**——這一趟連 `keep_session_in` 都没叫過，而它
    // 照樣要記下來（第一版把這一句排在會話那道閘後面，於是一次都没寫過）。
    ed.save_session();

    // 另一天，另一個編輯器，指名開同一個檔。
    let mut ed = Editor::new();
    ed.knows_its_paths(dir.join("nothing.toml"), dir.join("data"));
    ed.open_file(&one).unwrap();
    assert_eq!(ed.cursor_line(), 19, "回到上次那一行");

    // 没記過的檔照舊從頭開。
    let two = dir.join("ch02.md");
    std::fs::write(&two, "甲\n乙\n丙\n").unwrap();
    ed.open_file(&two).unwrap();
    assert_eq!(ed.cursor_line(), 0, "没記過就從第 1 行");

    std::fs::remove_dir_all(&dir).ok();
}

/// #1121. **A place named on the command line wins over the line the file
/// was left on**, and its column counts characters, as `ye --grep` prints it.
#[test]
fn a_place_named_when_opening_wins_over_the_remembered_line() {
    let dir = tmp().join(format!("yumete-open-at-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let one = dir.join("ch01.md");
    let mut text: String = (1..=40).map(|n| format!("第{n}行\n")).collect();
    text.push_str("甲乙丙丁\n");
    std::fs::write(&one, text).unwrap();

    let mut ed = Editor::new();
    ed.knows_its_paths(dir.join("nothing.toml"), dir.join("data"));
    ed.open_file(&one).unwrap();
    ed.goto_line(20);
    ed.save_session();

    let mut ed = Editor::new();
    ed.knows_its_paths(dir.join("nothing.toml"), dir.join("data"));
    ed.open_file(&one).unwrap();
    ed.open_at(41, Some(3));
    assert_eq!(ed.cursor_line(), 40, "the line named, not the one left on");
    let rope = ed.current_buffer().rope();
    assert_eq!(rope.char(ed.cursor()), '丙', "the third character");

    // A column past the line's end is its last character; a line past the
    // file's end is its last line.
    ed.open_at(41, Some(99));
    assert_eq!(ed.current_buffer().rope().char(ed.cursor()), '丁');
    ed.open_at(1, None);
    ed.open_at(usize::MAX, None);
    assert_eq!(ed.cursor_line(), 40);

    // A column inside a cluster is the cluster's start, and an empty file
    // has only its one place.
    let family = dir.join("family.md");
    std::fs::write(&family, "ab\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}cd\n").unwrap();
    ed.open_file(&family).unwrap();
    for column in 3..=7 {
        ed.open_at(1, Some(column));
        assert_eq!(ed.cursor(), 2, "column {column} is inside the family");
    }
    ed.open_at(1, Some(8));
    assert_eq!(ed.current_buffer().rope().char(ed.cursor()), 'c');
    let empty = dir.join("empty.md");
    std::fs::write(&empty, "").unwrap();
    ed.open_file(&empty).unwrap();
    ed.open_at(1, Some(5));
    assert_eq!(ed.cursor(), 0);

    std::fs::remove_dir_all(&dir).ok();
}

/// **A column inside a cluster longer than the run read before it is still
/// the cluster's start**: forty flags pair from the first of them, and a
/// joined family of eighty-one characters is one cluster from its first.
#[test]
fn a_place_named_inside_a_long_cluster_is_the_cluster_s_start() {
    let dir = tmp().join(format!("yumete-open-at-long-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let flags = dir.join("flags.md");
    let text = format!("ab{}cd\n", "\u{1F1EF}\u{1F1F5}".repeat(40));
    std::fs::write(&flags, text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&flags).unwrap();
    for at in 2..82 {
        ed.open_at(1, Some(at + 1));
        assert_eq!(ed.cursor(), at - at % 2, "column {} is in a flag", at + 1);
    }
    ed.open_at(1, Some(83));
    assert_eq!(ed.current_buffer().rope().char(ed.cursor()), 'c');

    let family = dir.join("family.md");
    let text = format!("ab{}\u{1F467}cd\n", "\u{1F469}\u{200D}".repeat(40));
    std::fs::write(&family, text).unwrap();
    ed.open_file(&family).unwrap();
    for column in 3..=83 {
        ed.open_at(1, Some(column));
        assert_eq!(ed.cursor(), 2, "column {column} is inside the family");
    }
    ed.open_at(1, Some(84));
    assert_eq!(ed.current_buffer().rope().char(ed.cursor()), 'c');

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn closing_a_file_does_not_send_a_jump_into_a_different_one() {
    // `close_buffer` removes one and every later buffer shifts down, so a
    // jump list and a mark kept by *index* came to name a different
    // chapter than the one they were set in.
    let dir = tmp().join(format!("yumete-ids-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, c) = (dir.join("a.md"), dir.join("b.md"), dir.join("c.md"));
    std::fs::write(&a, "甲一\n甲二\n甲三\n").unwrap();
    std::fs::write(&b, "乙一\n乙二\n乙三\n").unwrap();
    std::fs::write(&c, "丙一\n丙二\n丙三\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    ed.open_file(&b).unwrap();
    ed.open_file(&c).unwrap();
    // A mark in c, then a jump away from it.
    ed.goto_line(3);
    press(&mut ed, "M");
    ed.on_key(Key::Char('a'));
    // Close b — the buffers after it must not shift down by one.
    ed.open_file(&b).unwrap();
    ed.execute("buffer-close!").unwrap();
    ed.open_file(&a).unwrap();
    ed.goto_line(2);
    // The mark still means c.
    press(&mut ed, "'");
    ed.on_key(Key::Char('a'));
    assert_eq!(
        ed.current_buffer().path(),
        Some(c.as_path()),
        "{}",
        ed.status()
    );
    // …and `C-o` still means where it was pressed from.
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.current_buffer().path(), Some(a.as_path()));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn undo_reverts_an_insert_and_redo_reapplies_it() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "hello");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "hello");

    // u undoes the whole insert session back to empty.
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "");

    // U redoes it (Helix redo).
    ed.on_key(Key::Char('U'));
    assert_eq!(ed.current_buffer().text(), "hello");
}

#[test]
fn undo_belongs_to_the_buffer_it_was_taken_in() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "甲")
        .expect("the fixture buffer is writable");
    ed.execute(":new").unwrap();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "乙");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "乙");

    // Back in the first file, `u` must find nothing to undo — not pop the
    // snapshot taken in the second and write 乙's text over 甲's.
    ed.prev_buffer();
    assert_eq!(ed.current_buffer().text(), "甲");
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "甲");

    // And the second file's own history is still its own.
    ed.next_buffer();
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "");
}

#[test]
fn undo_groups_each_normal_edit_separately() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "abc");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g')); // to the start
    ed.on_key(Key::Char('d')); // delete 'a' → "bc"
    assert_eq!(ed.current_buffer().text(), "bc");

    ed.on_key(Key::Char('u')); // undo the delete
    assert_eq!(ed.current_buffer().text(), "abc");
    ed.on_key(Key::Char('u')); // undo the insert
    assert_eq!(ed.current_buffer().text(), "");
}

/// **`g;`/`g,` 在改過的地方之間走**（vim）。
#[test]
fn vim_walks_the_change_list() {
    let mut ed = typed_vim("一\n二\n三\n四\n五\n");
    // 在第 1、3、5 行各改一處。
    for line in [0usize, 2, 4] {
        ed.goto_line(line + 1);
        press(&mut ed, "A");
        press(&mut ed, "X");
        ed.on_key(Key::Esc);
    }
    let at = |ed: &Editor| ed.current_buffer().rope().char_to_line(ed.sel.head());
    assert_eq!(at(&ed), 4, "剛改完在第 5 行");
    // `g;` 往舊走。
    press(&mut ed, "g;");
    assert_eq!(at(&ed), 4, "第一下回到最後改的那一處");
    press(&mut ed, "g;");
    assert_eq!(at(&ed), 2);
    press(&mut ed, "g;");
    assert_eq!(at(&ed), 0);
    // `g,` 往新走回去。
    press(&mut ed, "g,");
    assert_eq!(at(&ed), 2);
    press(&mut ed, "g,");
    assert_eq!(at(&ed), 4);
    press(&mut ed, "g,");
    assert!(!ed.status().is_empty(), "到頭了要說一句");

    // **一行只記一條**，同 vim：在同一行上改五次，表上只多一條。
    // Warning: **比的是差，不是絕對值**——鋪固定裝置本身就是往 rope 裏打字，那幾下
    // 也記在表上（同 `reset_last_edit_for_test` 那一條註釋說的事）。
    let mut ed = typed_vim("甲\n乙\n");
    let before = ed.current_buffer().changes().len();
    press(&mut ed, "A");
    press(&mut ed, "ABCDE");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().changes().len(), before + 1, "一行一條");

    // Warning: **helix 鍵位下 `g;` 不是這個**（那一端 `g` 之後的 `;` 没有意思）。
    let mut ed = typed("甲\n乙\n");
    press(&mut ed, "ggA");
    press(&mut ed, "X");
    ed.on_key(Key::Esc);
    let was = ed.current_buffer().text().to_string();
    press(&mut ed, "g;");
    assert_eq!(ed.current_buffer().text(), was, "不動稿子");
}

/// **`C-g` 主動切一刀撤銷**（§5.12.3 的逃生口）。
///
/// 「一次插入是一次撤銷」省了寫中文的人的事，代價是一段寫得很長的時候没法主動
/// 斷。vim 的正統拼法是 `C-g u`；helix 的 `C-s` 抄不了——終端裏那是 XOFF。
///
/// Warning: **`C-g` 就斷，跟着的 `u` 吞掉**：不吞的話，vim 手打完 `C-g u` 會在稿子裏
/// 留下一個游離的「u」。
#[test]
fn ctrl_g_starts_a_new_undo_and_swallows_the_u_after_it() {
    let mut ed = typed("");
    ed.on_key(Key::Char('i'));
    for c in "前面一段".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Ctrl('g'));
    ed.on_key(Key::Char('u')); // vim 的拼法，這個 `u` 不該進稿子
    for c in "後面一段".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.current_buffer().text(),
        "前面一段後面一段",
        "那個 u 没進來"
    );

    // 一次 `u` 只撤掉後面那一段——刀切在 `C-g` 上。
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "前面一段", "斷開處之後的那一段");
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "", "再一次纔回到空的");
}

/// **`g.` 回到這一份稿子最後改動的地方**（helix 的 `goto_last_modification`）。
#[test]
fn the_goto_dot_key_comes_back_to_the_last_change() {
    let mut ed = typed("第一行\n第二行\n第三行\n第四行\n第五行\n");
    press(&mut ed, "gg");
    assert!(ed.status().is_empty() || !ed.status().contains("最後"));

    // 在第三行改一個字。
    ed.goto_line(3);
    press(&mut ed, "ll");
    press(&mut ed, "d");
    let rope = ed.current_buffer().rope().clone();
    let changed = rope.char_to_line(ed.sel.head());
    assert_eq!(changed, 2, "改的是第三行");

    // 走開，再按 `g.` 回來。
    press(&mut ed, "gg");
    let rope = ed.current_buffer().rope().clone();
    assert_eq!(rope.char_to_line(ed.sel.head()), 0, "先走到檔首");
    press(&mut ed, "g.");
    let rope = ed.current_buffer().rope().clone();
    assert_eq!(rope.char_to_line(ed.sel.head()), 2, "回到第三行");

    // Warning: `C-o` 回得去，因為 `g.` 也記一格跳轉。
    ed.on_key(Key::Ctrl('o'));
    let rope = ed.current_buffer().rope().clone();
    assert_eq!(rope.char_to_line(ed.sel.head()), 0, "C-o 退回檔首");
}

/// 還没改過的稿子按 `g.`，說一句而不是跳到第 0 個字。
#[test]
fn the_goto_dot_key_says_so_when_nothing_has_changed() {
    // Warning: `typed()` 自己就是打字打出來的，那已經算改過了——所以這一條要一個没動過的。
    let mut ed = Editor::new();
    let _ = ed.current_buffer_mut().insert(0, "第一行\n第二行\n");
    ed.current_buffer_mut().reset_last_edit_for_test();
    ed.goto_line(2);
    let before = ed.sel.head();
    press(&mut ed, "g.");
    assert_eq!(ed.sel.head(), before, "光標没動");
    assert!(!ed.status().is_empty(), "要說一句：{:?}", ed.status());
}

/// **`ga` 切回剛纔那一份稿子**（helix 的 `goto_last_accessed_file`）。
#[test]
fn the_goto_a_key_goes_back_to_the_file_before_this_one() {
    let dir = tmp().join(format!("yumete-ga-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let one = dir.join("一.md");
    let two = dir.join("二.md");
    let three = dir.join("三.md");
    std::fs::write(&one, "第一份\n").unwrap();
    std::fs::write(&two, "第二份\n").unwrap();
    std::fs::write(&three, "第三份\n").unwrap();

    let mut ed = Editor::new();
    press(&mut ed, "ga");
    assert!(
        !ed.status().is_empty(),
        "還没換過檔，要說一句：{:?}",
        ed.status()
    );

    ed.open_file(&one).unwrap();
    ed.open_file(&two).unwrap();
    ed.open_file(&three).unwrap();
    let here = ed.current_buffer().text();
    assert_eq!(here, "第三份\n");

    press(&mut ed, "ga");
    assert_eq!(ed.current_buffer().text(), "第二份\n", "回到剛纔那一份");

    // Warning: 再按一次是**又回來**，不是繼續往前翻——「剛纔那一份」現在是第三份。
    press(&mut ed, "ga");
    assert_eq!(
        ed.current_buffer().text(),
        "第三份\n",
        "ga 是來回切，不是往回走一圈"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **`gw` 記一筆，可是不把版面挪動**。
///
/// 和 helix 一致：helix 的 `jump_to_label` 跳完只有一句 `set_selection`，没有
/// `align_view`。`remember_jump()` 會置 `jumped`，版面就把落腳行挪到正中——居中是
/// 給「跳到看不見的地方」的（`n`、`gd`、搜索結果），而 `gw` 的落腳點本來就在屏幕上。
///
/// 兩件事分開：`C-o` 回得來，版面不動。
#[test]
fn a_label_jump_is_remembered_without_moving_the_page() {
    let mut ed = typed("第一行\n第二行\n第三行\n第四行\n");
    ed.note_window(80, 24);
    let n = ed.current_buffer().rope().len_chars();
    ed.set_page_span(0, n);
    press(&mut ed, "gw");
    assert!(ed.take_owed_jump(), "按了就欠着一次");
    ed.run_owed_jump();
    let labels = ed.jump_labels();
    assert!(labels.len() > 1, "不止一個落腳點：{labels:?}");
    // 走到第三個落腳點去。
    let (want, label) = (labels[2].0, labels[2].1.to_string());
    for c in label.chars() {
        ed.on_key(Key::Char(c));
    }
    assert_eq!(ed.selection().0, want, "光標去了那裏");
    assert!(!ed.jumped(), "可是版面不許挪——這一條就是那個修");

    // Warning: **`C-o` 那一半不許跟着丟。** 分開的是「記一筆」和「居中」，不是
    // 「記一筆」和「不記」。
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.selection().0, 0, "回得到原處");
}

/// 對照：跳到**看不見的地方**那一族照舊居中。
#[test]
fn a_jump_into_the_unseen_still_lands_in_the_middle() {
    let mut ed = loaded(&"一行\n".repeat(200));
    ed.note_window(80, 24);
    press(&mut ed, "150gg");
    assert!(ed.jumped(), "`150gg` 落在看不見的地方，該居中");
}

/// **`'` 那張表列的是哪幾個字母記過位置、分別在哪**（同 `"` 那一張）。
///
/// `"` 和 `'` 共用 a–z 這一套名字，存的卻是兩樣東西：`"a` 裝一段話，`' a` 記一個
/// 地方。所以這張表右邊印的是「檔名 第幾行」，不是文字。
#[test]
fn the_mark_panel_shows_where_each_one_points() {
    let mut ed = typed("第一行\n第二行\n第三行\n第四行\n");
    // 一個都没記過：要畫得出一行來，不然按了 `'` 屏幕上什麽都不出。
    press(&mut ed, "'");
    let Hint::Keys(title, keys) = ed.hint() else {
        panic!("按了 ' 那張表没出來：{:?}", ed.hint())
    };
    assert_eq!(title, "' 回到");
    assert_eq!(keys.len(), 1, "一個都没記過也要有一行：{keys:?}");
    assert_eq!(keys[0].0, "", "没有鍵可按，所以左邊是空的");
    assert_eq!(keys[0].1, crate::messages::say("hint.mark.none-yet", &[]));
    ed.on_key(Key::Esc);

    // 第一行記成 a，第四行記成 k。
    press(&mut ed, "Majjj");
    press(&mut ed, "Mk'");
    let Hint::Keys(_, keys) = ed.hint() else {
        panic!("按了 ' 那張表没出來：{:?}", ed.hint())
    };
    let rows: Vec<(&str, &str)> = keys
        .iter()
        .map(|(k, what)| (k.as_ref(), what.as_str()))
        .collect();
    assert_eq!(rows.len(), 2, "記過的那兩個，按字母排：{rows:?}");
    assert_eq!(rows[0].0, "a");
    assert_eq!(rows[1].0, "k");
    assert!(rows[0].1.ends_with("第 1 行"), "a 記的是第一行：{rows:?}");
    assert!(rows[1].1.ends_with("第 4 行"), "k 記的是第四行：{rows:?}");
}

/// **vim 的 `U` 撤完這一行，`A-u`／`A-U` 是撤銷／重做**。
#[test]
fn vim_u_undoes_a_whole_line_and_alt_u_walks_the_history() {
    // 一行上落四個命令，`U` 一次撤完；別的行一個字不動。
    let mut ed = typed_vim("甲\n乙\n");
    press(&mut ed, "ggA一");
    ed.on_key(Key::Esc);
    press(&mut ed, "A二");
    ed.on_key(Key::Esc);
    press(&mut ed, "A三");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "甲一二三\n乙\n");
    press(&mut ed, "U");
    assert_eq!(
        ed.current_buffer().text(),
        "甲\n乙\n",
        "這一行上的三筆一次撤完"
    );

    // 撤到別的行就停：第二行改過之後，第一行的 `U` 不許把它一起撤掉。
    let mut ed = typed_vim("甲\n乙\n");
    press(&mut ed, "ggjA丁");
    ed.on_key(Key::Esc);
    press(&mut ed, "ggA一");
    ed.on_key(Key::Esc);
    press(&mut ed, "A二");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "甲一二\n乙丁\n");
    press(&mut ed, "U");
    assert_eq!(ed.current_buffer().text(), "甲\n乙丁\n", "第二行那一筆留着");

    // helix 鍵位下 `U` 仍是重做。
    let mut ed = typed("甲\n");
    press(&mut ed, "ggA一");
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "甲\n");
    press(&mut ed, "U");
    assert_eq!(ed.current_buffer().text(), "甲一\n", "helix：U 是重做");

    // `A-u`／`A-U` 兩套鍵位下都是撤銷／重做。
    let mut ed = typed("甲\n");
    press(&mut ed, "ggA一");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Alt('u'));
    assert_eq!(ed.current_buffer().text(), "甲\n", "A-u 撤銷");
    ed.on_key(Key::Alt('U'));
    assert_eq!(ed.current_buffer().text(), "甲一\n", "A-U 重做");
}

/// **helix's `:earlier` and `:later`**: a number of steps, or a span of time
/// read in helix's units.
#[test]
fn earlier_and_later_walk_the_history_by_steps_and_by_time() {
    use crate::command::UndoSpan;
    use std::time::Duration;
    assert_eq!(UndoSpan::parse(None), Some(UndoSpan::Steps(1)));
    assert_eq!(UndoSpan::parse(Some("3")), Some(UndoSpan::Steps(3)));
    assert_eq!(
        UndoSpan::parse(Some("5m")),
        Some(UndoSpan::Time(Duration::from_secs(300)))
    );
    assert_eq!(
        UndoSpan::parse(Some("1h 30min")),
        Some(UndoSpan::Time(Duration::from_secs(5400)))
    );
    assert_eq!(
        UndoSpan::parse(Some("2 days")),
        Some(UndoSpan::Time(Duration::from_secs(172800)))
    );
    assert_eq!(
        UndoSpan::parse(Some("5m 3m")),
        None,
        "a unit once, as helix says"
    );
    assert_eq!(UndoSpan::parse(Some("5 weeks")), None);

    let mut ed = typed("a\n");
    ed.goto_line(1);
    for word in ["b", "c", "d"] {
        press(&mut ed, "A");
        type_keys(&mut ed, word);
        ed.on_key(Key::Esc);
    }
    assert_eq!(ed.current_buffer().text(), "abcd\n");
    ed.execute(":earlier 2").unwrap();
    assert_eq!(ed.current_buffer().text(), "ab\n");
    ed.execute(":later").unwrap();
    assert_eq!(ed.current_buffer().text(), "abc\n");
    // An hour before any of it is before the first change: the oldest state
    // there is, and an hour on is the newest.
    ed.execute(":earlier 1h").unwrap();
    assert!(
        !ed.current_buffer().text().contains('b'),
        "{:?}",
        ed.current_buffer().text()
    );
    ed.execute(":later 1h").unwrap();
    assert_eq!(ed.current_buffer().text(), "abcd\n");
    ed.execute(":later").unwrap();
    assert_eq!(ed.status(), say!("edit.redo-at-newest"));
    assert!(ed.execute(":earlier soon").is_err());
}

/// **`u` after a counted `r` or `~` puts the cursor at the start of what
/// changed** (nvim: `w3rXu` and `w3~u` stand on `d`).
#[test]
fn vim_undo_of_a_counted_r_lands_at_its_start() {
    for keys in ["w3rXuiZ", "w3~uiZ"] {
        let mut ed = typed_vim("abc def\n");
        press(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().rope().to_string(),
            "abc Zdef\n",
            "{keys}"
        );
    }
}

/// **vim's Normal `C-^` is the previous file.** While typing it switches
/// 中/英 (vim's own `i_CTRL-^`), which the front end handles; in Normal mode
/// it reaches the keymap. A terminal sends it as `C-^` or as `C-6`.
#[test]
fn vims_normal_ctrl_caret_is_the_previous_file() {
    let dir = tmp().join(format!("yumete-ctrl-caret-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("one.md"), "one\n").unwrap();
    std::fs::write(dir.join("two.md"), "two\n").unwrap();
    for key in [Key::Ctrl('^'), Key::Ctrl('6')] {
        let mut ed = Editor::new();
        ed.execute(":keymap vim").unwrap();
        ed.open_file(dir.join("one.md")).unwrap();
        ed.open_file(dir.join("two.md")).unwrap();
        ed.on_key(key);
        assert_eq!(ed.current_buffer().text(), "one\n", "{key:?} goes back");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`gm`: the file changed last**, other than the one shown.
#[test]
fn gm_goes_to_the_file_changed_last() {
    let mut ed = typed("一\n");
    let first = ed.current_buffer().id();
    ed.execute("new").unwrap();
    press(&mut ed, "gm");
    assert_eq!(ed.current_buffer().id(), first, "the typed one");
    ed.execute("new").unwrap();
    ed.current_buffer_mut().insert(0, "二").expect("writable");
    press(&mut ed, "gm");
    assert_eq!(
        ed.current_buffer().id(),
        first,
        "the newest edit is this one, so the one before"
    );
}

/// **`gD` `gy` `gi` ask the language server** (helix's keys): the same
/// question as `gd`, for the declaration, the type and an implementation; a
/// file no server serves says so.
#[test]
fn gd_capital_gy_and_gi_ask_for_their_place() {
    let dir = tmp().join(format!("yumete-goto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.rs");
    std::fs::write(&file, "fn main() {}\n").unwrap();
    for (keys, kind) in [
        ("gD", crate::lsp::Goto::Declaration),
        ("gy", crate::lsp::Goto::TypeDefinition),
        ("gi", crate::lsp::Goto::Implementation),
    ] {
        let mut ed = Editor::new();
        ed.open_file(&file).unwrap();
        press(&mut ed, keys);
        assert!(ed.definition_query().is_some(), "{keys} asked");
        assert_eq!(ed.definition_kind(), kind, "{keys}");
    }
    let mut ed = typed("prose\n");
    press(&mut ed, "gy");
    assert_eq!(ed.status(), say!("lsp.not-served"));
    assert!(
        crate::lsp::goto(1, crate::lsp::Goto::Implementation, &file, 0, 0)
            .contains("textDocument/implementation")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A mark is a vim operator's motion** (`:h '`): `'a` the lines from here
/// to the mark, `` `a `` the characters up to it, either way round.
#[test]
fn a_mark_is_an_operators_motion() {
    let cases = [
        ("a\nb\nc\nd\n", "majjd'a", "d\n"),
        ("a\nb\nc\nd\n", "jjmaggd'a", "d\n"),
        ("abcdef\n", "llmallld`a", "abf\n"),
        ("abcdef\n", "lllmahhd`a", "adef\n"),
        ("abc\ndef\n", "lmajly`aP", "abc\ndebc\ndef\n"),
    ];
    for (start, keys, end) in cases {
        let mut ed = typed_vim(start);
        press(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), end, "{keys}");
    }
    let mut ed = typed_vim("abc\n");
    press(&mut ed, "d'z");
    assert_eq!(
        ed.current_buffer().text(),
        "abc\n",
        "a mark not set takes nothing"
    );
    assert_eq!(ed.mode(), Mode::Normal);
}

/// A mark set in a saved file keeps its column, so `` d`a `` stops there.
#[test]
fn a_mark_in_a_file_keeps_its_column() {
    let (mut ed, dir) = a_markdown_note("mark-column");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg0");
    let before = ed.current_buffer().text();
    press(&mut ed, "llma0`a");
    assert_eq!(ed.cursor(), 2, "`` `a `` goes to the mark's column");
    press(&mut ed, "0d`a");
    let first: String = before.chars().skip(2).collect();
    assert_eq!(ed.current_buffer().text(), first);
    std::fs::remove_dir_all(&dir).ok();
}

/// **vim's `` `[ `` and `` `] ``**: where the last change or yank began and
/// ended. Each row is nvim 0.12's `getpos("'[")` / `getpos("']")` after the
/// keys, on the same three lines, as character offsets.
#[test]
fn the_last_change_and_yank_are_marks_as_in_vim() {
    let text = "alpha beta gamma\ndelta epsilon\nzeta eta theta\n";
    let ends = |keys: &str| -> (usize, usize) {
        let mut ed = typed_vim(text);
        press(&mut ed, "gg0");
        for c in keys.chars() {
            ed.on_key(match c {
                '\u{1b}' => Key::Esc,
                c => Key::Char(c),
            });
        }
        press(&mut ed, "`[");
        let start = ed.sel.head();
        press(&mut ed, "`]");
        (start, ed.sel.head())
    };
    for (keys, want) in [
        ("yiw", (0, 4)),
        ("wyw", (6, 10)),
        ("wdw", (6, 6)),
        ("wxxx", (6, 6)),
        ("wcwXY\u{1b}", (6, 8)),
        ("iABC\u{1b}", (0, 3)),
        // `'] ` is past the line's end (nvim's col 20 of 19); the cursor that
        // goes there stops on the last character, as vim's does.
        ("AXYZ\u{1b}", (16, 18)),
        ("yiwP", (0, 4)),
        ("yiwp", (1, 5)),
        ("yyp", (17, 32)),
    ] {
        assert_eq!(ends(keys), want, "{keys:?}");
    }
    // An operator takes them as it takes a letter's mark, exclusive as `d`a`
    // is: `d`]` from the line's start stops before the yank's last character
    // (nvim leaves `a gamma`).
    let mut ed = typed_vim(text);
    press(&mut ed, "wyiw0d`]");
    assert_eq!(
        ed.current_buffer().text(),
        "a gamma\ndelta epsilon\nzeta eta theta\n"
    );
}

/// **`'[` goes to the line's first non-blank, `` `[ `` to the place**.
#[test]
fn vims_quote_bracket_marks_take_the_first_non_blank() {
    let text = "top line\n  indented words here\n";
    assert_eq!(vim_after(text, "jwwywgg'[").cursor(), 11);
    assert_eq!(vim_after(text, "jwwywgg']").cursor(), 11);
    assert_eq!(vim_after(text, "jwwywgg`[").cursor(), 20);
}

/// **`` `] `` on the last character a change put** (measured against
/// nvim): `~`, `gu`, a Visual put, vim-surround's put, `:sort`, `J`; and
/// past what Insert typed, as before.
#[test]
fn vims_change_end_mark_sits_on_the_last_character_changed() {
    let end = |text: &str, keys: &str| vim_after(text, &format!("{keys}0`]")).cursor();
    assert_eq!(end("hello world\n", "w~"), 6);
    assert_eq!(end("hello WORLD foo\n", "wguiw"), 10);
    assert_eq!(end("hello world foo\n", "wgUiw"), 10);
    assert_eq!(end("hello world foo\n", "yiwviwp"), 4);
    assert_eq!(end("aa bb cc\n", "wysiw)"), 6);
    assert_eq!(end("hello world\nfoo bar\n", "J"), 18);
    assert_eq!(vim_after("hello world\nfoo bar\n", "J0`[").cursor(), 11);
    assert_eq!(end("call( world ) end\n", "fwds)"), 10);
    assert_eq!(end("call( world ) end\n", "fwcs)]"), 12);
    // Yanks, puts, Insert and deletes keep their own ends.
    assert_eq!(end("hello world foo\n", "wyw"), 11);
    assert_eq!(end("hello world foo\n", "wcwxy\x1b"), 8);
    assert_eq!(end("hello world foo\n", "wdw"), 6);
    assert_eq!(end("hello world foo\n", "wyiwp"), 11);
    assert_eq!(end("hello world foo\n", "wiabc\x1b"), 9);
    let sorted = vim_after("pear\nApple\nbanana\n", ":sort\ngg`]");
    assert_eq!(sorted.cursor(), 13, "`:sort`: the last line's start");
}

/// **After `u` the marks are the lines it changed, at their starts**
/// (`u_undoredo`), and **a file read is a change** from its first line to
/// its last.
#[test]
fn vims_change_marks_after_undo_and_on_a_file_read() {
    assert_eq!(vim_after("hello world foo bar\n", "wdwu0`[").cursor(), 0);
    assert_eq!(vim_after("hello world foo bar\n", "wdwu0`]").cursor(), 0);
    assert_eq!(vim_after("one\ntwo\nthree\n", "jddu`]").cursor(), 4);
    assert_eq!(vim_after("one\ntwo\nthree\n", "jyypu`]").cursor(), 8);
    let path = tmp().join(format!("yumete-read-marks-{}.txt", std::process::id()));
    std::fs::write(&path, "hello world\nfoo bar\n").unwrap();
    let buffer = crate::buffer::Buffer::open(&path).unwrap();
    assert_eq!(buffer.change_span(), Some((0, 12)));
    let mut ed = Editor::new();
    ed.execute(":keymap vim").unwrap();
    ed.open_file(&path).unwrap();
    press(&mut ed, "wd`]");
    assert_eq!(
        ed.current_buffer().text().to_string(),
        "hello \nfoo bar\n",
        "`:h exclusive`: the break stays"
    );
    let _ = std::fs::remove_file(&path);
}

/// **`d'a` keeps the column the cursor wants** (nvim's 'nostartofline',
/// measured), as `dj` does: not the first non-blank.
#[test]
fn vims_delete_to_a_mark_line_keeps_the_column() {
    let column = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let head = ed.sel.head();
        (
            rope.char_to_line(head),
            head - rope.line_to_char(rope.char_to_line(head)),
        )
    };
    let ed = vim_after("one\n    two\nthree\n  four\nfive\n", "jjjllmakkd'a");
    assert_eq!(ed.current_buffer().text().to_string(), "one\nfive\n");
    assert_eq!(column(&ed), (1, 2));
    assert_eq!(
        column(&vim_after("a\n    b\n  c\nd\n", "jjjmakd'a")),
        (1, 0)
    );
    assert_eq!(
        column(&vim_after(
            "abcdefgh\n  xy\nabcdefgh\nabcdefgh\nabcdefgh\n",
            "jlllyjjjd']"
        )),
        (2, 3)
    );
}

/// **`>` and `<` set `` `[ `` and `` `] ``** (measured in nvim): `` `[ ``
/// where the operator began, at its column before the shift, and `` `] ``
/// on the last line's last character.
#[test]
fn vims_shifts_set_the_change_marks() {
    let marks = |text: &str, keys: &str| {
        let ed = vim_after(text, keys);
        let rope = ed.current_buffer().rope();
        let (a, b) = ed.current_buffer().change_span().expect("marks");
        let at = |p: usize| {
            (
                rope.char_to_line(p),
                p - rope.line_to_char(rope.char_to_line(p)),
            )
        };
        (at(a), at(b))
    };
    let text = "one\ntwo three\nfour\nfive\n";
    assert_eq!(marks(text, "jll>>"), ((1, 2), (1, 12)));
    assert_eq!(marks(text, "jll>j"), ((1, 2), (2, 7)));
    assert_eq!(marks(text, "jll3>>"), ((1, 2), (3, 7)));
    assert_eq!(marks(text, "jllVj>"), ((1, 0), (2, 7)));
    assert_eq!(marks(text, "jll>>jj."), ((3, 2), (3, 7)));
    assert_eq!(
        marks("one\n  two three\n  four\nfive\n", "jll<k"),
        ((0, 2), (1, 8))
    );
    assert_eq!(marks("one\n    two three\n", "jll<<"), ((1, 2), (1, 8)));
    assert_eq!(
        marks("one\ntwo three\nfour five\nsix\n", "jjll>ip"),
        ((0, 0), (3, 6))
    );
}

/// **Where vim's `u` and `C-r` put the cursor** (`u_undoredo` in vim's
/// `undo.c`), every row measured in nvim 0.12 `--clean` on this text:
/// the start of what the command acted on (`oap->start`), the line's end
/// for `A`, the first non-blank for `gUU`, the line above for `o` and `p`.
#[test]
fn vims_undo_and_redo_land_where_nvim_lands() {
    let text = "Some text here and more.\n  second line is indented\nthird line\n\nlast one\n";
    let at = |ed: &Editor| {
        let rope = ed.current_buffer().rope();
        let line = rope.char_to_line(ed.sel.head());
        (line + 1, ed.sel.head() - rope.line_to_char(line) + 1)
    };
    // `⎋` Esc, `⏎` Enter, `ʳ` C-r, `ᵛ` C-v.
    let feed = |ed: &mut Editor, keys: &str| {
        for c in keys.chars() {
            ed.on_key(match c {
                '⎋' => Key::Esc,
                '⏎' => Key::Enter,
                'ʳ' => Key::Ctrl('r'),
                'ᵛ' => Key::Ctrl('v'),
                c => Key::Char(c),
            });
        }
    };
    for (keys, want) in [
        ("A more⎋u", (1, 24)),
        ("A more⎋uʳ", (1, 25)),
        ("wa more⎋u", (1, 7)),
        ("jwIx⎋u", (2, 3)),
        ("jwIx⎋uʳ", (2, 3)),
        ("w>>u", (1, 6)),
        ("w>>uʳ", (1, 6)),
        ("w2>>u", (1, 6)),
        ("jw<<u", (2, 3)),
        ("wgUUu", (1, 1)),
        ("wgUUuʳ", (1, 1)),
        ("wwguuu", (1, 1)),
        ("wccx⎋u", (1, 1)),
        ("wSx⎋u", (1, 1)),
        ("wcwnew⎋u", (1, 6)),
        ("wcwnew⎋uʳ", (1, 6)),
        ("oNew line⎋u", (1, 1)),
        ("oNew line⎋uʳ", (1, 1)),
        ("wwoabc⎋u", (1, 11)),
        ("jwOabc⎋u", (2, 3)),
        ("jJu", (2, 1)),
        ("jJuʳ", (2, 1)),
        ("jwJu", (2, 3)),
        ("jw3Ju", (2, 3)),
        ("jwgJu", (2, 3)),
        ("yyjpu", (2, 1)),
        ("yyjpuʳ", (2, 1)),
        ("yyjwpu", (2, 3)),
        ("jwyyGpu", (5, 3)),
        ("jwyyggPuʳ", (1, 3)),
        ("wwyiwjwPu", (2, 15)),
        ("jj$ddu", (3, 10)),
        ("jj$dduʳ", (3, 1)),
        ("Gddu", (5, 1)),
        ("Gdduʳ", (4, 1)),
        ("jw3ddu", (2, 3)),
        ("wwdbu", (1, 6)),
        ("wwdbuʳ", (1, 6)),
        ("jjwdku", (2, 7)),
        ("jjwdkuʳ", (2, 1)),
        ("jjwdju", (3, 7)),
        ("jjw>ku", (2, 7)),
        ("jjwgUku", (2, 7)),
        ("jj>ku", (2, 1)),
        ("jwdGu", (2, 3)),
        ("jjwdggu", (1, 7)),
        ("jjwdgguʳ", (1, 1)),
        ("jwdapu", (1, 1)),
        ("wwgUiwu", (1, 11)),
        ("wwgUiwuʳ", (1, 11)),
        ("wwDu", (1, 11)),
        ("wwCx⎋u", (1, 11)),
        ("wwXu", (1, 10)),
        ("ww3Xu", (1, 8)),
        ("ww5xuʳ", (1, 11)),
        ("wwsx⎋u", (1, 11)),
        ("wwrxuʳ", (1, 11)),
        ("ww4~u", (1, 11)),
        ("jj:s/line/LINE/⏎u", (3, 1)),
        ("G:1s/text/TXT/⏎uʳ", (1, 1)),
        ("wwvjdu", (1, 11)),
        ("wwvjduʳ", (1, 11)),
        ("jwvkdu", (1, 3)),
        ("wwVjdu", (1, 1)),
        ("jwVkdu", (1, 3)),
        ("jwVkduʳ", (1, 3)),
        ("wwvjUu", (1, 11)),
        ("wwVj>u", (1, 1)),
        ("jwVk>u", (1, 3)),
        ("wwvjJu", (1, 11)),
        ("jjwVkJu", (2, 7)),
        ("wwvecX⎋u", (1, 11)),
        ("wwviwrxu", (1, 11)),
        ("jwVkrxu", (1, 3)),
        ("jlᵛjlldu", (2, 2)),
    ] {
        let mut ed = typed_vim(text);
        assert_eq!(ed.current_buffer().text(), text);
        feed(&mut ed, keys);
        assert_eq!(at(&ed), want, "nvim: {keys}");
    }
}

/// An empty editor in Insert with `undo_steps` set, `text` typed key by key.
fn typing_by(steps: crate::editor::UndoSteps, text: &str) -> Editor {
    let mut ed = Editor::new();
    ed.set_undo_steps(steps);
    ed.on_key(Key::Char('i'));
    for c in text.chars() {
        ed.on_key(if c == '\n' { Key::Enter } else { Key::Char(c) });
    }
    ed
}

/// **`undo_steps = "sentence"`**: one `u` a sentence, `。！？` ending one
/// whatever follows; out of the box the whole run is one step.
#[test]
fn undo_steps_sentence_takes_back_one_sentence() {
    use crate::editor::UndoSteps;
    let mut ed = typing_by(UndoSteps::Sentence, "风停了。雨也停了！还走吗？好");
    ed.on_key(Key::Esc);
    let mut seen = Vec::new();
    for _ in 0..4 {
        press(&mut ed, "u");
        seen.push(ed.current_buffer().text());
    }
    assert_eq!(
        seen,
        [
            "风停了。雨也停了！还走吗？",
            "风停了。雨也停了！",
            "风停了。",
            ""
        ]
    );

    let mut ed = typing_by(UndoSteps::Insert, "风停了。雨也停了！");
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "", "one run, one step");
}

/// **A closing quote or bracket stays with its sentence**, and a run of
/// end marks is one end: one `u` never leaves half a quotation.
#[test]
fn undo_steps_sentence_keeps_the_closing_marks() {
    use crate::editor::UndoSteps;
    let undone = |text: &str| {
        let mut ed = typing_by(UndoSteps::Sentence, text);
        ed.on_key(Key::Esc);
        press(&mut ed, "u");
        ed.current_buffer().text()
    };
    assert_eq!(undone("他说：“好。”然后走了。"), "他说：“好。”");
    assert_eq!(
        undone("（这是括号里的句子。）后面"),
        "（这是括号里的句子。）"
    );
    assert_eq!(undone("真的？！好"), "真的？！");
    assert_eq!(undone("He said \"Yes.\" Then"), "He said \"Yes.\"");
}

/// **`.` `!` `?` end a sentence only before a space or a line break**:
/// `a.b` and `x!=y` are one step, commas never cut.
#[test]
fn undo_steps_sentence_needs_a_space_after_a_full_stop() {
    use crate::editor::UndoSteps;
    let mut ed = typing_by(UndoSteps::Sentence, "It rained. Then?\nNo, a.b and x!=y");
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "It rained. Then?");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "It rained.");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "");
}

/// **A sentence end inside an input-method commit cuts it too**.
#[test]
fn undo_steps_sentence_cuts_a_commit_at_its_sentence_end() {
    use crate::editor::UndoSteps;
    let mut ed = typing_by(UndoSteps::Sentence, "");
    ed.insert_committed("天黑了。灯亮");
    ed.insert_committed("了。");
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "天黑了。");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "");
}

/// **`.` and a macro replay the typing as one step**, and replay the same
/// keys, sentences or not.
#[test]
fn undo_steps_sentence_leaves_repeat_and_macros_one_step() {
    use crate::editor::UndoSteps;
    let mut ed = typing_by(UndoSteps::Sentence, "甲。乙");
    ed.on_key(Key::Esc);
    press(&mut ed, ".");
    assert_eq!(
        ed.current_buffer().text().matches("甲。乙").count(),
        2,
        "{}",
        ed.current_buffer().text()
    );
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "甲。乙",
        "the repeat is one step"
    );

    let mut ed = Editor::new();
    ed.set_undo_steps(UndoSteps::Sentence);
    press(&mut ed, "Q");
    press(&mut ed, "i");
    press(&mut ed, "丙。丁");
    ed.on_key(Key::Esc);
    press(&mut ed, "Q");
    assert_eq!(ed.current_buffer().text(), "丙。丁");
    press(&mut ed, "q");
    assert_eq!(
        ed.current_buffer().text().matches("丙。丁").count(),
        2,
        "{}",
        ed.current_buffer().text()
    );
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "丙。丁",
        "the replay is one step"
    );
}

/// **vim's `.` mark is where the last change began** (`:h '.`), every row
/// measured in nvim 0.12 `--clean` with the keys typed one at a time: after
/// typing, the last character typed; after a delete, where the text was;
/// after a linewise put, the first line put. `'.` goes to that line's first
/// non-blank, and it is a jump, so ``` `` ``` comes back.
#[test]
fn vims_dot_mark_is_where_the_last_change_began() {
    let text = "one two\nthree four\nfive six\nseven\n";
    let run = |keys: &str| {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        vim_at(&ed)
    };
    assert_eq!(run("wiXY⎋gg`."), (1, 6));
    assert_eq!(run("wiXY⎋G'."), (1, 1));
    assert_eq!(
        run("jwdwgg`."),
        (2, 6),
        "past the line's end, on its last character"
    );
    assert_eq!(run("jwcwABC⎋gg`."), (2, 9));
    assert_eq!(run("jddgg`."), (2, 1));
    assert_eq!(run("jwxgg`."), (2, 7));
    assert_eq!(run("jjAxyz⎋gg`."), (3, 11));
    assert_eq!(run("jyypgg`."), (3, 1));
    assert_eq!(run("jwiab⎋gg`.``"), (1, 7));
    let mut ed = typed_vim(text);
    feed_vim(&mut ed, "jwia⎋ggd`.");
    assert_eq!(ed.current_buffer().text(), "one twafour\nfive six\nseven\n");
}

/// **A mark jump in Visual mode moves the cursor and keeps the selection**
/// (measured in nvim 0.12): `` `a `` and `'a` under `v`, `V` and `C-v`
/// alike, and the `<` `>` marks too.
#[test]
fn a_vim_mark_jump_keeps_the_visual_selection() {
    let text = "one two\nthree four\nfive six\nseven eight\nnine ten\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("majjvl`ad", "ive six\nseven eight\nnine ten\n", (1, 1)),
        ("lmajjvl`ad", "ove six\nseven eight\nnine ten\n", (1, 2)),
        ("jjlmaggvl`ad", "ove six\nseven eight\nnine ten\n", (1, 2)),
        ("majjvl'ad", "ive six\nseven eight\nnine ten\n", (1, 1)),
        ("majjV`ad", "seven eight\nnine ten\n", (1, 1)),
        (
            "lmajj^l`ad",
            "oe two\ntree four\nfve six\nseven eight\nnine ten\n",
            (1, 2),
        ),
        (
            "lmajj^l'ad",
            "e two\nree four\nve six\nseven eight\nnine ten\n",
            (1, 1),
        ),
        (
            "jjvl\u{1b}gg0v`>d",
            "ve six\nseven eight\nnine ten\n",
            (1, 1),
        ),
        (
            "jjlmaggvl`a\u{1b}iX\u{1b}",
            "one two\nthree four\nfXive six\nseven eight\nnine ten\n",
            (3, 2),
        ),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **After `p` over a block, `` `[ ``, `` `] ``, `gv` and the `<` `>`
/// marks are the text put** (vim's `nv_put_opt`, measured in nvim 0.12):
/// `` `] `` on its last character, padding and all, and `gv` a block from
/// its first character to its last, whether a block, a word on every line,
/// lines or text over lines went in. A block's plain `p` leaves `` `] `` on
/// its last character too.
#[test]
fn a_put_over_a_vim_block_marks_what_it_put() {
    let text = "one two three\nfour five\nsix seven eight nine\nten\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "^jlyjj^jlp`[x",
            "one two three\nfour five\nnx seven eight nine\nfon\n",
            (3, 1),
        ),
        (
            "^jlyjj^jlp`]x",
            "one two three\nfour five\nonx seven eight nine\nfn\n",
            (4, 2),
        ),
        (
            "^jlyjj^jlpgvd",
            "one two three\nfour five\nx seven eight nine\nn\n",
            (3, 1),
        ),
        (
            "^jlyjj^jlP`<x",
            "one two three\nfour five\nnx seven eight nine\nfon\n",
            (3, 1),
        ),
        (
            "^jlyjj^jlgp`>x",
            "one two three\nfour five\nonx seven eight nine\nfn\n",
            (4, 2),
        ),
        (
            "^jlyjj^jl2pgvd",
            "one two three\nfour five\nx seven eight nine\nn\n",
            (3, 1),
        ),
        (
            "yiwgg8l^3jp`]x",
            "oneonhree\nfouone\nsixone eight nine\ntenone\n",
            (1, 6),
        ),
        (
            "yiwgg8l^3jpgvd",
            "onehree\nfouone\nsixone eight nine\ntenone\n",
            (1, 4),
        ),
        (
            "Gyygg^jlp`[x",
            "e two three\nur five\nen\nsix seven eight nine\nten\n",
            (3, 1),
        ),
        (
            "Gyygg^jlp`]x",
            "e two three\nur five\nte\nsix seven eight nine\nten\n",
            (3, 2),
        ),
        (
            "Gyygg^jlPgvd",
            "\ne two three\nur five\nsix seven eight nine\nten\n",
            (1, 1),
        ),
        (
            "vjyjj^jlp`]x",
            "one two three\nfour five\none two three\nx seven eight nine\nn\n",
            (4, 1),
        ),
        (
            "vjyjj^jlpgvd",
            "one two three\nfour five\nne two three\nx seven eight nine\nn\n",
            (3, 1),
        ),
        (
            "^jly$p`]x",
            "one two threeon\nfour five    f\nsix seven eight nine\nten\n",
            (2, 14),
        ),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **`` `] `` after a put or a yank stands where nvim's does** (`do_put`):
/// text over lines whose last line is one character leaves it just past
/// that character after `gp`, on it after `p`; text ending in a line break
/// leaves it at the start of the line after; lines whose last is empty
/// leave it on that empty line.
#[test]
fn a_vim_put_ends_its_last_mark_as_nvim_does() {
    let text = "sun\nx\nred moon\n\nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("vj0yjjlgp`]x", "sun\nx\nresun\nx moon\n\nend\n", (4, 2)),
        ("vj0yjjlp`]x", "sun\nx\nresun\nd moon\n\nend\n", (4, 1)),
        ("vj0yjjvgp`]x", "sun\nx\nsun\nxd moon\n\nend\n", (4, 2)),
        ("v$yjjp`]x", "sun\nx\nrsun\nd moon\n\nend\n", (4, 1)),
        ("jjyjgg`]x", text, (4, 1)),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **A vim mark moves with the lines added or taken above it**, as vim's
/// `mark_adjust` moves it (measured in nvim 0.12): `ma` then a line opened
/// above, deleted above or joined; a lowercase mark on a deleted line is
/// gone (`` `a `` stays put) and `u` brings it back, an uppercase one goes
/// to the line after; a line split before it leaves it on that line.
#[test]
fn a_vim_mark_moves_with_the_lines() {
    let text = "sun moon\nred blue\nhot cold\nup down\nend\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "jjllmaggOnew\u{1b}`ax",
            "new\nsun moon\nred blue\nho cold\nup down\nend\n",
            (4, 3),
        ),
        ("jjllmakdd`ax", "sun moon\nho cold\nup down\nend\n", (2, 3)),
        ("jjllmadd`ax", "sun moon\nred blue\nupdown\nend\n", (3, 3)),
        (
            "jjllmaddu`ax",
            "sun moon\nred blue\nho cold\nup down\nend\n",
            (3, 3),
        ),
        (
            "jjllmakJ`ax",
            "sun moon\nred blue ho cold\nup down\nend\n",
            (2, 12),
        ),
        ("jjllmAdd`Ax", "sun moon\nred blue\nupdown\nend\n", (3, 3)),
        (
            "jjllmahi\n\u{1b}`ax",
            "sun moon\nred blue\n\not cold\nup down\nend\n",
            (3, 1),
        ),
        ("jjllmakvjd`ax", "sun moon\nre cld\nup down\nend\n", (2, 5)),
        ("jjllmaggVjjjdu®`ax", "nd\n", (1, 1)),
        ("GllmAkdG`Ax", "sun moon\nred blue\nho cold\n", (3, 3)),
    ];
    for &(keys, want, at) in cases {
        let mut ed = typed_vim(text);
        for c in keys.chars() {
            ed.on_key(match c {
                '®' => Key::Ctrl('r'),
                '\n' => Key::Enter,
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

/// **``` `` ``` and `''` before any jump go to the first line's start**, as
/// vim's `'` mark stands there (measured in nvim): pressed again they come
/// back, and an operator takes them as its motion.
#[test]
fn a_vim_quote_mark_before_any_jump_is_the_first_line() {
    let text = "sun moon\nred blue\n  hot cold\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("jjll``x", "un moon\nred blue\n  hot cold\n", (1, 1)),
        ("jjll''''x", "sun moon\nred blue\n  ot cold\n", (3, 3)),
        ("jjlld``", "hot cold\n", (1, 1)),
        ("jlld''", "  hot cold\n", (1, 3)),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **After `p` over a `v` or `V` selection, `gv` and the `<` `>` marks are
/// the text put**, selected as the selection was (vim's `nv_put_opt`,
/// measured in nvim): lines put into a line begin `` `[ `` on the first of
/// them, and their `` `] `` stands on the last one's last character.
#[test]
fn a_put_over_a_vim_selection_marks_what_it_put() {
    let text = "sun moon\nred blue\nhot cold\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "yyjwvep`[x",
            "sun moon\nred \nun moon\n\nhot cold\n",
            (3, 1),
        ),
        ("yyjwvepgvd", "sun moon\nred \n\n\nhot cold\n", (3, 1)),
        ("wyiwjvjpgvrX", "sun moon\nred XXXXold\n", (2, 5)),
        ("wyiwjjVP`<x", "sun moon\nred blue\noon\n", (3, 1)),
        (
            "yyjjvhpgv\u{1b}",
            "sun moon\nred blue\n\nsun moon\not cold\n",
            (4, 8),
        ),
        ("wyiwjVp`>x", "sun moon\nmoo\nhot cold\n", (2, 3)),
    ];
    for &(keys, want, at) in cases {
        let (_, got, cursor) = vim_block_run(text, keys);
        assert_eq!((got.as_str(), cursor), (want, at), "{keys:?}");
    }
}

/// **`:s`, `~`, `U`, `u` and Visual `r` over several lines leave `gv` and
/// the marks on their lines and columns** (measured in nvim 0.12): vim
/// moves its marks through a rewrite only by the lines it adds, so a mark
/// stays on the first of the lines `:s` made of its line, and the lines
/// below move down by the rest.
#[test]
fn a_rewrite_of_lines_leaves_the_vim_marks_on_them() {
    let text = "one two\nthree four\nfive six\nseven eight\nnine ten\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        (
            "jVj⎋:%s/e/E/⏎gvd",
            "onE two\nsEven eight\nninE ten\n",
            (2, 1),
        ),
        (
            "jjvj~gvd",
            "one two\nthree four\neven eight\nnine ten\n",
            (3, 1),
        ),
        (
            "jjvjlr.gvd",
            "one two\nthree four\nven eight\nnine ten\n",
            (3, 1),
        ),
        (
            "jjjmaggVGu'ax",
            "one two\nthree four\nfive six\neven eight\nnine ten\n",
            (4, 1),
        ),
        (
            "jjjma:%s/ /\\r/⏎'ax",
            "one\ntwo\nthree\nfour\nfive\nsix\neven\neight\nnine\nten\n",
            (7, 1),
        ),
        (
            "jjjVj⎋:2s/ /\\r/⏎gvd",
            "one two\nthree\nfour\nfive six\n",
            (4, 1),
        ),
        (
            "jjllmA:%s/o/OO/g⏎`Ax",
            "OOne twOO\nthree fOOur\nfie six\nseven eight\nnine ten\n",
            (3, 3),
        ),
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
    // A redo brings the rewrite back without moving them either.
    let mut ed = typed_vim(text);
    keyed(&mut ed, "jjVjUu");
    ed.on_key(Key::Ctrl('r'));
    keyed(&mut ed, "gvd");
    assert_eq!(
        ed.current_buffer().text(),
        "one two\nthree four\nnine ten\n"
    );
}

/// **vim's `` `[ `` and `` `] `` after `o` and `O` name what was typed on
/// the new line** (measured in nvim), not the line break that opened it:
/// `` `[ `` is the new line's start, `` `] `` the end of the typing.
#[test]
fn the_change_marks_after_an_opened_line_are_on_it() {
    let text = "天地\nsea sky\n";
    let cases: &[(&str, &str, (usize, usize))] = &[
        ("Gonew⎋`[x", "天地\nsea sky\new\n", (3, 1)),
        ("G2onew⎋`[x", "天地\nsea sky\new\nnew\n", (3, 1)),
        ("ggOnew⎋`]x", "ne\n天地\nsea sky\n", (1, 2)),
        ("Go⎋`[iX⎋", "天地\nsea sky\nX\n", (3, 1)),
        ("GOab⏎cd⎋`[x", "天地\nb\ncd\nsea sky\n", (2, 1)),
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

/// **vim's `J` keeps the marks of a line of blanks it joins** (measured in
/// nvim): they go onto the joined line at the seam, a lowercase mark as
/// well as an uppercase one, and `u` puts them back on their line.
#[test]
fn a_join_keeps_the_marks_of_a_line_of_blanks() {
    let text = "sun a\n    \nfoo\n  bar baz\n";
    let cases: &[(&str, &str)] = &[
        ("0jmaggJ`aiX⎋", "sun Xa\nfoo\n  bar baz\n"),
        ("0jmaggJ'aiX⎋", "Xsun a\nfoo\n  bar baz\n"),
        ("0jlllmaggJ'aiX⎋", "Xsun a\nfoo\n  bar baz\n"),
        ("0jmAggJ`AiX⎋", "sun Xa\nfoo\n  bar baz\n"),
        ("0jmaggJu'aiX⎋", "sun a\n   X \nfoo\n  bar baz\n"),
    ];
    for &(keys, want) in cases {
        let mut ed = typed_vim(text);
        feed_vim(&mut ed, keys);
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
    }
}

/// **A rewrite compares only the lines it wrote over**: `~` on every line
/// of a long file with a mark set costs what the lines cost, not the file
/// once a line, and a rewrite that adds a line still moves the marks below.
#[test]
fn a_rewrite_with_marks_set_costs_the_lines_it_touches() {
    let dir = tmp().join(format!("yumete-rewrite-cost-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("long.txt");
    std::fs::write(&path, "pear plum\n".repeat(4000)).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggjjwma");
    let started = std::time::Instant::now();
    ed.execute(":%norm ~").unwrap();
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(3), "{took:?}");
    feed_vim(&mut ed, "ggwr⏎`a");
    assert_eq!(vim_at(&ed), (4, 6), "the mark moved down with its line");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **vim's charwise put splits the line it goes into** (measured in nvim):
/// text ending in a line break put at the first column, by `P`, `2P` or
/// Insert `C-r`, leaves the marks on that line where they were; only the
/// lines below move.
#[test]
fn a_charwise_put_from_the_first_column_keeps_the_marks_on_its_line() {
    let text = "red green blue\nlight dark grey\nend\n";
    let cases: &[(&str, &str)] = &[
        (
            "jwmaggv$yj0P`aiX⎋",
            "red green blue\neen blXue\nlight dark grey\nend\n",
        ),
        (
            "jwmaggv$yj02P`aiX⎋",
            "red green blue\neen blXue\neen blue\nlight dark grey\nend\n",
        ),
        (
            "jwmaggv$yj0iʳ\"⎋`aiX⎋",
            "red green blue\neen blXue\nlight dark grey\nend\n",
        ),
        (
            "jwmaggyyj0P`aiX⎋",
            "red green blue\nred green blue\nlight Xdark grey\nend\n",
        ),
    ];
    for &(keys, want) in cases {
        let mut ed = typed_vim(text);
        for piece in keys.split_inclusive('ʳ') {
            match piece.strip_suffix('ʳ') {
                Some(before) => {
                    feed_vim(&mut ed, before);
                    ed.on_key(Key::Ctrl('r'));
                }
                None => feed_vim(&mut ed, piece),
            }
        }
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
    }
}

/// **vim's `` `] `` after Insert `C-r C-o` of lines** (measured in nvim):
/// the lines go above, and `` `] `` ends where the Insert goes on, at the
/// cursor's line's start, or past what is typed there.
#[test]
fn the_change_mark_after_insert_put_of_lines_ends_where_the_insert_goes_on() {
    let text = "one fish
two fish
red fish
";
    let cases: &[(&str, &str)] = &[
        (
            "\"ayyjA-ʳºa⎋`]iX⎋",
            "one fish\none fish\nXtwo fish-\nred fish\n",
        ),
        (
            "\"ayyjA-ʳºaZ⎋`]iX⎋",
            "one fish\none fish\nZXtwo fish-\nred fish\n",
        ),
    ];
    for &(keys, want) in cases {
        let mut ed = typed_vim(text);
        for c in keys.chars() {
            match c {
                'ʳ' => {
                    ed.on_key(Key::Ctrl('r'));
                }
                'º' => {
                    ed.on_key(Key::Ctrl('o'));
                }
                c => feed_vim(&mut ed, &c.to_string()),
            }
        }
        assert_eq!(ed.current_buffer().text(), want, "{keys}");
    }
}

/// **vim's `''` after `C-o` goes back to where the walk began** (measured
/// in nvim): `C-o` marks the place it first leaves, and further `C-o` and
/// `C-i` leave that mark alone.
#[test]
fn the_previous_context_mark_after_jumping_back_is_where_the_walk_began() {
    let text: String = (1..=9).map(|n| format!("row {n}\n")).collect();
    for (keys, line) in [
        ("3G5G\u{f}''", 5),
        ("3G5G\u{f}\u{f}''", 5),
        ("3G5G7G\u{f}\u{f}''", 7),
        ("3G5G\u{f}''''", 3),
    ] {
        let mut ed = typed_vim(&text);
        for c in keys.chars() {
            match c {
                '\u{f}' => {
                    ed.on_key(Key::Ctrl('o'));
                }
                c => feed_vim(&mut ed, &c.to_string()),
            }
        }
        assert_eq!(vim_at(&ed).0, line, "{keys:?}");
    }
}

/// **vim's `:40` is not a jump** (measured in nvim): `''` and `C-o` after
/// it go back past it, to where the jump before it came from.
#[test]
fn a_vim_line_number_command_is_not_a_jump() {
    let text: String = (1..=9).map(|n| format!("row {n}\n")).collect();
    let mut ed = typed_vim(&text);
    feed_vim(&mut ed, "3G:5⏎''");
    assert_eq!(vim_at(&ed).0, 1, "''");
    let mut ed = typed_vim(&text);
    feed_vim(&mut ed, "3G:5⏎:7⏎");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(vim_at(&ed).0, 1, "C-o");
}

/// **vim's jump list starts at the first line of the file opened**
/// (measured in nvim): `C-o` before any jump goes back to line 1, that
/// place stays behind later jumps, and stepping back from the newest place
/// keeps one entry for its line. The list is emptied first: a file just
/// opened has noted no jump, and the helper's own `gg` has.
#[test]
fn the_jump_list_starts_at_the_first_line() {
    let mut ed = typed_vim("ash\nbay\ncedar\ndune\n");
    ed.jumps.clear();
    ed.jump_at = 0;
    ed.note_the_starting_place();
    feed_vim(&mut ed, "jjl");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(vim_at(&ed), (1, 1));
    let mut ed = typed_vim("ash\nbay\ncedar\ndune\n");
    ed.jumps.clear();
    ed.jump_at = 0;
    ed.note_the_starting_place();
    feed_vim(&mut ed, "jjG");
    ed.on_key(Key::Ctrl('o'));
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(vim_at(&ed), (1, 1));
    let mut ed = typed_vim("ash\nbay\ncedar\ndune\n");
    ed.jumps.clear();
    ed.jump_at = 0;
    ed.note_the_starting_place();
    feed_vim(&mut ed, "jjgg");
    ed.on_key(Key::Ctrl('o'));
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(vim_at(&ed), (3, 1));
}

/// **vim's `` `[ `` after Insert `C-r C-o` of lines stays where the Insert
/// began** (measured in nvim): by line and column, so on the first line put
/// above, while `` `] `` ends where the Insert goes on.
#[test]
fn the_change_start_after_putting_lines_in_insert_is_where_insert_began() {
    let mut ed = typed_vim("pine cone\nbirch bark\n");
    feed_vim(&mut ed, "yyjwiab");
    ed.on_key(Key::Ctrl('r'));
    ed.on_key(Key::Ctrl('o'));
    feed_vim(&mut ed, "\"⎋`[");
    assert_eq!(
        ed.current_buffer().text(),
        "pine cone\npine cone\nbirch abbark\n"
    );
    assert_eq!(vim_at(&ed), (2, 7));
}

/// **vim's `` `[ `` after Insert `C-u` or `C-w` is where the cursor stood
/// as the key was pressed** (measured in nvim, whose own mappings put
/// `<C-G>u` before both): the Insert starts over there, by line and
/// column, and what is typed after does not move it.
#[test]
fn the_change_start_after_insert_ctrl_u_is_where_it_was_pressed() {
    let mut ed = typed_vim("pine cone\nbirch bark\n");
    feed_vim(&mut ed, "wiab");
    ed.on_key(Key::Ctrl('u'));
    feed_vim(&mut ed, "cd⎋`[");
    assert_eq!(ed.current_buffer().text(), "pine cdcone\nbirch bark\n");
    assert_eq!(vim_at(&ed), (1, 8));
    let mut ed = typed_vim("pine cone\nbirch bark\n");
    feed_vim(&mut ed, "jwiyz");
    ed.on_key(Key::Ctrl('w'));
    feed_vim(&mut ed, "⎋`[");
    assert_eq!(ed.current_buffer().text(), "pine cone\nbirch bark\n");
    assert_eq!(vim_at(&ed), (2, 9));
    feed_vim(&mut ed, "`]");
    assert_eq!(vim_at(&ed), (2, 7));
}

/// **vim's `.` and Insert `C-o` leave `` `[ `` where the Insert began
/// after `C-u` or `C-w`** (measured in nvim): `.` plays the keys back
/// without the mappings that start the Insert over, and the Insert after
/// `C-o` is a new one.
#[test]
fn the_change_start_after_a_repeat_or_ctrl_o_is_where_the_insert_began() {
    for (erase, after) in [
        ('u', "cold teaxy\n  warm milkxy\n"),
        ('w', "cold tea xy\n  warm milk xy\n"),
    ] {
        let mut ed = typed_vim("cold tea\n  warm milk\n");
        feed_vim(&mut ed, "A ab");
        ed.on_key(Key::Ctrl(erase));
        feed_vim(&mut ed, "xy⎋j.`[");
        assert_eq!(ed.current_buffer().text(), after, "C-{erase}");
        assert_eq!(vim_at(&ed), (2, 12), "C-{erase}");
    }
    for erase in ['u', 'w'] {
        let mut ed = typed_vim("cold tea\n  warm milk\n");
        feed_vim(&mut ed, "jA ab");
        ed.on_key(Key::Ctrl(erase));
        feed_vim(&mut ed, "ᵒkz⎋`[");
        assert_eq!(vim_at(&ed), (1, 9), "C-{erase}");
    }
}

/// **vim's `u` after a change of several whole lines comes back to the
/// second of them** (measured in nvim), in the column the change began in:
/// vim's `op_change` deletes the lines after the first from the line below.
#[test]
fn vims_undo_after_changing_lines_lands_on_the_second() {
    for (keys, at) in [
        ("Vjcpq⎋u", (2, 1)),
        ("lVjcpq⎋u", (2, 1)),
        ("jjllVkcpq⎋u", (3, 3)),
        ("cjpq⎋u", (2, 1)),
        ("lcjpq⎋u", (2, 2)),
        ("l2Spq⎋u", (2, 2)),
        ("3ccpq⎋u", (2, 1)),
        ("ccpq⎋u", (1, 1)),
    ] {
        let mut ed = typed_vim("ant\nbee\ncat\ndog\nelk\n");
        feed_vim(&mut ed, keys);
        assert_eq!(
            ed.current_buffer().text(),
            "ant\nbee\ncat\ndog\nelk\n",
            "{keys}"
        );
        assert_eq!(vim_at(&ed), at, "{keys}");
    }
}

/// **vim's `u` and `C-r` forget the column wanted** (`w_set_curswant`):
/// after Insert `C-o` past a line's end, an undo landing on another line's
/// last character comes back in front of it, not past it. Where the change
/// began past a line's end, `C-o u` and `C-o C-r` come back past it.
#[test]
fn vims_undo_after_insert_ctrl_o_forgets_the_column() {
    let mut ed = typed_vim("pen\nlarch\n");
    feed_vim(&mut ed, "$xjAᵒuq⎋");
    assert_eq!(ed.current_buffer().text(), "peqn\nlarch\n");
    let mut ed = typed_vim("pen\nlarch\n");
    feed_vim(&mut ed, "Ast⎋jAᵒuq⎋");
    assert_eq!(ed.current_buffer().text(), "penq\nlarch\n");
    let mut ed = typed_vim("pen\nlarch\n");
    feed_vim(&mut ed, "$xuj$Aᵒ");
    ed.on_key(Key::Ctrl('r'));
    feed_vim(&mut ed, "q⎋");
    assert_eq!(ed.current_buffer().text(), "peq\nlarch\n");
}

/// **vim's `u` and `C-r` after a change of several whole lines carry the
/// byte column** onto the second line (measured in nvim), not the count of
/// characters.
#[test]
fn vims_undo_after_a_change_of_lines_carries_the_byte_column() {
    let mut ed = typed_vim("pq\n春夏秋冬晴雨風雪\n  山川草木花鳥蟲魚\nzz\n");
    feed_vim(&mut ed, "3G4lckX⎋u");
    assert_eq!(vim_at(&ed), (3, 5));
    // `C-r` lands on the line now second at the same byte.
    for keys in ["2GwckX⎋u", "2GwVkcX⎋u"] {
        let mut ed = typed_vim("春夏秋冬晴雨風雪\n  山川草木花鳥蟲魚\n日月星辰江河湖海\n");
        feed_vim(&mut ed, keys);
        ed.on_key(Key::Ctrl('r'));
        assert_eq!(vim_at(&ed), (2, 2), "{keys}");
    }
}

/// **vim's `u` after a change that changed nothing lands where it began**
/// (measured in nvim): `guj` on lowercase lines is still a step, and `u`
/// comes back to the cursor it was typed at, not to the file's last line.
#[test]
fn vims_undo_of_a_change_that_changed_nothing_lands_where_it_began() {
    for (keys, want) in [
        ("2G4lguju", (2, 5)),
        ("2G4lguuu", (2, 3)),
        ("3G6lguku", (2, 7)),
        ("x2G4lguju", (2, 5)),
        ("x2G4lgujuu", (1, 1)),
    ] {
        let mut ed = typed_vim("pq\n  abcdef\n    ghijklm\nlonger line\n  end\n");
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), want, "{keys}");
    }
}

/// **`C-o` after `%` comes back to where the cursor was**: helix's `%`
/// selects the whole file and the vim preset's jumps to the matching
/// bracket, and both leave the place they left on the jump list.
#[test]
fn ctrl_o_after_percent_returns_to_where_the_cursor_was() {
    let mut ed = typed("reed (heron\nstone) moss\nfern\n");
    ed.goto_line(2);
    press(&mut ed, "ll");
    let was = ed.cursor();
    press(&mut ed, "%");
    assert_eq!(ed.span(), (0, 28), "helix's % selects the file");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor(), was, "helix: back on the line it left");

    let mut ed = typed_vim("reed (heron\nstone) moss\nfern\n");
    press(&mut ed, "f(");
    let was = ed.cursor();
    press(&mut ed, "%");
    assert_ne!(ed.cursor(), was, "vim's % went to a bracket");
    assert_eq!(ed.cursor_line(), 1, "the closing one, a line down");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(ed.cursor(), was, "vim: back where % was pressed");
}

/// **A count on `C-o` counts from the place it was pressed** (measured in
/// nvim, and helix's `JumpList::backward`): after `5G10G20G`, `2 C-o` goes
/// to line 5 and `3 C-o` to line 1, the place noted on the way back not
/// counting as a step; a count on `C-i` then goes that many places forward.
#[test]
fn a_count_on_ctrl_o_and_ctrl_i_goes_that_many_places() {
    let text: String = (1..=30).map(|n| format!("row {n}\n")).collect();
    for vim in [true, false] {
        let fresh = || {
            let mut ed = if vim { typed_vim(&text) } else { typed(&text) };
            ed.jumps.clear();
            ed.jump_at = 0;
            press(&mut ed, "5G10G20G");
            ed
        };
        let line = |ed: &Editor| ed.cursor_line() + 1;
        let mut ed = fresh();
        press(&mut ed, "2");
        ed.on_key(Key::Ctrl('o'));
        assert_eq!(line(&ed), 5, "2 C-o, vim {vim}");
        let mut ed = fresh();
        press(&mut ed, "3");
        ed.on_key(Key::Ctrl('o'));
        assert_eq!(line(&ed), 1, "3 C-o, vim {vim}");
        press(&mut ed, "2");
        ed.on_key(Key::Ctrl('i'));
        assert_eq!(line(&ed), 10, "3 C-o 2 C-i, vim {vim}");
        ed.on_key(Key::Ctrl('i'));
        assert_eq!(line(&ed), 20, "and C-i, vim {vim}");
        let mut ed = fresh();
        ed.on_key(Key::Ctrl('o'));
        assert_eq!(line(&ed), 10, "C-o, vim {vim}");
    }
}

/// **vim's `g;` and `g,` take a count** (measured in nvim): after changes on
/// lines 1, 3, 5 and 7, `2g;` goes to line 5, a count past the oldest stops
/// at the oldest, and `2g,` from there goes to line 5, a count past the
/// newest stopping at the newest.
#[test]
fn a_count_on_vims_change_list_walk_goes_that_many_changes() {
    // A file opened, as in nvim: a typed fixture would leave changes of its
    // own in the list.
    let dir = tmp().join(format!("yumete-change-count-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("rows.txt");
    let text: String = (1..=9).map(|n| format!("row {n}\n")).collect();
    std::fs::write(&file, text).unwrap();
    let run = |keys: &str| {
        let mut ed = Editor::new();
        ed.open_file(&file).unwrap();
        ed.execute(":keymap vim").unwrap();
        feed_vim(&mut ed, "ggx2jx2jx2jxgg");
        feed_vim(&mut ed, keys);
        vim_at(&ed).0
    };
    assert_eq!(run("2g;"), 5);
    assert_eq!(run("9g;"), 1);
    assert_eq!(run("9g;2g,"), 5);
    assert_eq!(run("9g;9g,"), 7);
    assert_eq!(run("3g;g,"), 5);
    std::fs::remove_dir_all(&dir).ok();
}

/// **An address before line 1 is not past the end** (vim's E16, measured in
/// nvim): `:-5` from line 3 says the line it names comes before the first,
/// and the cursor stays; past the end still says how many lines there are.
#[test]
fn an_address_before_the_first_line_says_so() {
    let text: String = (1..=12).map(|n| format!("row {n}\n")).collect();
    let mut ed = typed_vim(&text);
    ed.execute(":3").unwrap();
    let _ = ed.execute(":-5");
    assert_eq!(ed.status(), crate::say!("find.line-before-the-first", -2));
    assert_eq!(vim_at(&ed).0, 3);
    let _ = ed.execute(":-5,4|");
    assert_eq!(ed.status(), crate::say!("find.line-before-the-first", -2));
    let _ = ed.execute(":3,99|");
    assert_eq!(ed.status(), crate::say!("find.no-such-line", 99, 12));
}

/// **A mark alone on the `:` line is its line, with any `+N` and `-N`**
/// (measured in nvim 0.12, `a` on line 10, from line 3): `:'a` is line 10,
/// `:'a-1` line 9, `:'a+1` 11, `:'a-2+1` 9, and with `a` on line 1 `:'a-1`
/// is line 1, as `:0` is. Before a command the `-N` is still refused.
#[test]
fn a_bare_mark_address_is_a_line() {
    let text: String = (1..=30).map(|n| format!("row {n}\n")).collect();
    for (mark, line, lands) in [
        ("10G", ":'a", 10),
        ("10G", ":'a-1", 9),
        ("10G", ":'a+1", 11),
        ("10G", ":'a-2+1", 9),
        ("1G", ":'a-1", 1),
    ] {
        let mut ed = typed_vim(&text);
        feed_vim(&mut ed, mark);
        press(&mut ed, "ma");
        ed.execute(":3").unwrap();
        let _ = ed.execute(line);
        assert_eq!(vim_at(&ed).0, lands, "{line}: {}", ed.status());
    }
}

/// **vim's `N C-o` from a line an older place shares** (measured in nvim
/// 0.12): the newest entry goes when the cursor stands on its line, and the
/// place noted on the way back keeps any older entry on its line, so after
/// `5G10G20G10k` `2 C-o` reaches line 1 and `3 C-o` is past the oldest, and
/// after `5G10G20G15kdd` `2 C-o` stays on line 5.
#[test]
fn vims_count_on_ctrl_o_from_a_line_an_older_place_shares() {
    let text: String = (1..=30).map(|n| format!("row {n}\n")).collect();
    let run = |keys: &str, count: &str| {
        let mut ed = typed_vim(&text);
        ed.jumps.clear();
        ed.jump_at = 0;
        feed_vim(&mut ed, keys);
        press(&mut ed, count);
        ed.on_key(Key::Ctrl('o'));
        vim_at(&ed).0
    };
    for (keys, lands) in [
        ("5G10G20G10k", [5, 1, 10]),
        ("5G10G20G10kll", [5, 1, 10]),
        ("5G10G20G15kdd", [9, 5, 1]),
        ("5G10G20G15k", [10, 5, 1]),
        ("5G10G20G9k", [10, 5, 1]),
    ] {
        for (count, line) in ["1", "2", "3"].into_iter().zip(lands) {
            assert_eq!(run(keys, count), line, "{keys} {count} C-o");
        }
    }
}

/// **Line 0 in a `:` address is the line before the first** (measured in
/// nvim 0.12, on line 3 of thirty): `:0+1` is line 1 and `:0-1` comes
/// before it (E16); a bare range is checked at its last end alone, so
/// `:-5,2` goes to line 2; and a range a command follows says it takes no
/// `-N` rather than that there is no such command.
#[test]
fn line_zero_in_an_address_is_before_the_first() {
    let text: String = (1..=30).map(|n| format!("row {n}\n")).collect();
    let fresh = || {
        let mut ed = typed_vim(&text);
        ed.execute(":3").unwrap();
        ed
    };
    for (line, lands) in [
        (":0+1", 1),
        (":0", 1),
        (":-5,2", 2),
        (":0-1,2", 2),
        (":5,-2", 1),
    ] {
        let mut ed = fresh();
        let _ = ed.execute(line);
        assert_eq!(vim_at(&ed).0, lands, "{line}: {}", ed.status());
    }
    let mut ed = fresh();
    let _ = ed.execute(":0-1");
    assert_eq!(ed.status(), crate::say!("find.line-before-the-first", -1));
    assert_eq!(vim_at(&ed).0, 3);
    for line in ["-3,2d", "-1d", "%-2d"] {
        let mut ed = fresh();
        let said = ed.execute(&format!(":{line}")).unwrap_err().to_string();
        assert_eq!(
            said,
            crate::say!("cmd.range-takes-no-minus", line),
            ":{line}"
        );
        assert_eq!(ed.current_buffer().text(), text);
    }
    // After `.`, `$` or a mark, `-N` is vim's count back, which the range's
    // dash would read as a line number: `:.-1,.s` on line 3 would change
    // lines 1 to 3. Refused, and nothing changes.
    for line in [".-1,.s/row/X/", "$-1s/row/X/", "'a-1d", ".-1d", ".+1-2d"] {
        let mut ed = fresh();
        press(&mut ed, "ma");
        let said = ed.execute(&format!(":{line}")).unwrap_err().to_string();
        assert_eq!(
            said,
            crate::say!("cmd.range-takes-no-minus", line),
            ":{line}"
        );
        assert_eq!(ed.current_buffer().text(), text);
    }
    // The dash between two ends stays: `3-4` and `.-$` are ranges.
    let mut ed = fresh();
    ed.execute(":3-4s/row/X/").unwrap();
    assert!(ed
        .current_buffer()
        .text()
        .starts_with("row 1\nrow 2\nX 3\nX 4\nrow 5\n"));
    let mut ed = fresh();
    ed.execute(":29").unwrap();
    ed.execute(":.-$s/row/X/").unwrap();
    assert!(ed.current_buffer().text().ends_with("row 28\nX 29\nX 30\n"));
}

/// **vim's `g;` at the oldest change says so** (nvim's E662), as `g,` at the
/// newest does; a count that runs past the oldest still lands there quietly.
#[test]
fn vims_change_list_walk_says_when_it_is_at_the_oldest() {
    let dir = tmp().join(format!("yumete-change-oldest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("rows.txt");
    let text: String = (1..=9).map(|n| format!("row {n}\n")).collect();
    std::fs::write(&file, text).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute(":keymap vim").unwrap();
    feed_vim(&mut ed, "ggx2jx2jxgg9g;");
    assert_eq!(vim_at(&ed).0, 1);
    assert_ne!(ed.status(), crate::say!("goto.oldest-change"));
    feed_vim(&mut ed, "jg;");
    assert_eq!(ed.status(), crate::say!("goto.oldest-change"));
    assert_eq!(vim_at(&ed).0, 2, "the cursor stays");
    std::fs::remove_dir_all(&dir).ok();
}
