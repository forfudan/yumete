//! Folds: the fold keys under both keymaps, folded headings, and what edits,
//! motions and undo do to a closed fold.

use super::*;

/// The 大綱 folds — Feature #37.
///
/// A book of a hundred chapters filed under 卷 is unreadable as one flat list,
/// and the panel is narrow: the fold is what makes it a table of contents
/// rather than a wall.
#[test]
fn a_heading_in_the_outline_folds_what_is_under_it() {
    let dir = tmp().join(format!("yumete-fold-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("book.md"),
        "# 卷一\n序\n## 第一章\n一\n## 第二章\n二\n# 卷二\n三\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("book.md")).unwrap();
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);

    let names = |ed: &Editor| -> Vec<String> {
        ed.panel(crate::sidebar::Side::Left)
            .unwrap()
            .rows()
            .iter()
            .map(|r| r.name.trim().to_string())
            .collect()
    };
    let marks = |ed: &Editor| -> Vec<(bool, bool)> {
        ed.panel(crate::sidebar::Side::Left)
            .unwrap()
            .rows()
            .iter()
            .map(|r| (r.is_dir, r.expanded))
            .collect()
    };
    assert_eq!(names(&ed), ["卷一", "第一章", "第二章", "卷二"]);
    // Only 卷一 holds anything, and it is open.
    assert_eq!(
        marks(&ed),
        [(true, true), (false, false), (false, false), (false, false)]
    );

    // `h` on it folds its chapters away and keeps the highlight where it is.
    ed.on_key(Key::Char('h'));
    assert_eq!(names(&ed), ["卷一", "卷二"]);
    assert_eq!(marks(&ed)[0], (true, false));
    assert_eq!(ed.panel(crate::sidebar::Side::Left).unwrap().selected(), 0);

    // `l` opens it again.
    ed.on_key(Key::Char('l'));
    assert_eq!(names(&ed), ["卷一", "第一章", "第二章", "卷二"]);

    // `h` on a chapter has no fold of its own to close, so the 卷 above it
    // closes and takes the highlight — pressing it again walks out of the
    // branch, which is what `h` does in the tree.
    ed.on_key(Key::Char('j'));
    assert_eq!(ed.panel(crate::sidebar::Side::Left).unwrap().selected(), 1);
    ed.on_key(Key::Char('h'));
    assert_eq!(names(&ed), ["卷一", "卷二"]);
    assert_eq!(
        ed.panel(crate::sidebar::Side::Left).unwrap().selected(),
        0,
        "up on the 卷"
    );

    // A heading with nothing above it and nothing under it folds nothing.
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Char('h'));
    assert_eq!(names(&ed), ["卷一", "卷二"]);
    // …and `l` on it is 「take me there」, as on any row that is not folded.
    ed.on_key(Key::Char('l'));
    assert_eq!(ed.cursor_line(), 6);
    assert!(!ed.sidebar_focused());

    // A folded heading is still a place: `Enter` goes to it rather than
    // opening it. Re-opening the panel builds a new one, so the folds are
    // gone with it — the same as the tree's open directories.
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    assert_eq!(names(&ed), ["卷一", "第一章", "第二章", "卷二"]);
    ed.on_key(Key::Char('h'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.cursor_line(), 0);
    assert!(!ed.sidebar_focused());

    std::fs::remove_dir_all(&dir).ok();
}

/// **vim's folds** (each measured in nvim): `zf{motion}` makes a closed
/// fold; `j` `k` step over it as one line; `zo` `zc` open and close it with
/// the cursor kept; an operator takes it whole and `u` brings it back; `G`
/// into it leaves it closed and `zo` then finds the place; a search into it
/// opens it; `o` opens a line after it.
#[test]
fn vims_folds_are_one_line_and_open_as_vim_opens_them() {
    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    let line = |ed: &Editor| ed.cursor_line();
    let mut ed = vim("a\nb\nc\nd\ne\nf\n");
    press(&mut ed, "jzf2j");
    assert!(ed.fold_head(1), "{}", ed.status());
    assert!(ed.line_is_folded(2) && ed.line_is_folded(3));
    assert!(!ed.line_is_folded(4));
    assert_eq!(line(&ed), 1);
    press(&mut ed, "j");
    assert_eq!(line(&ed), 4, "j steps over the fold");
    press(&mut ed, "k");
    assert_eq!(line(&ed), 1, "k lands on its line");
    press(&mut ed, "k");
    assert_eq!(line(&ed), 0);
    press(&mut ed, "jzo");
    assert!(!ed.line_is_folded(2), "zo opens it");
    press(&mut ed, "jzc");
    assert_eq!(line(&ed), 1, "zc puts the cursor on the fold's line");
    assert!(ed.line_is_folded(2));
    // An operator takes it whole, and `u` brings back text and fold.
    press(&mut ed, "dd");
    assert_eq!(ed.current_buffer().text(), "a\ne\nf\n");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "a\nb\nc\nd\ne\nf\n");
    assert!(ed.line_is_folded(2), "the fold is back");
    // `x` too.
    press(&mut ed, "gg");
    press(&mut ed, "j");
    press(&mut ed, "x");
    assert_eq!(
        ed.current_buffer().text(),
        "a\ne\nf\n",
        "x on a fold takes it"
    );
    press(&mut ed, "u");
    // `G` into a fold leaves it closed; `zo` finds the place.
    let mut ed = vim("a\nb\nc\nd\n");
    press(&mut ed, "jzfG");
    press(&mut ed, "ggG");
    assert_eq!(line(&ed), 1, "G stops on the fold's line");
    assert!(ed.line_is_folded(3));
    press(&mut ed, "zo");
    assert_eq!(line(&ed), 3, "zo: where G was going");
    // A search into it opens it.
    let mut ed = vim("a\nb\nc\nd\ne\n");
    press(&mut ed, "jzf2jgg/d");
    ed.on_key(Key::Enter);
    assert_eq!(line(&ed), 3);
    assert!(!ed.line_is_folded(3), "the search opened it");
    // `o` on a fold opens a line after it, the fold still closed.
    let mut ed = vim("a\nb\nc\nd\n");
    press(&mut ed, "jzfjoX");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "a\nb\nc\nX\nd\n");
    assert!(ed.line_is_folded(2));
    // `p` puts after it.
    let mut ed = vim("a\nb\nc\nd\n");
    press(&mut ed, "yyjzfjp");
    assert_eq!(ed.current_buffer().text(), "a\nb\nc\na\nd\n");
}

/// **A closed fold under vim, as nvim keeps it** (typed keys): a cursor it
/// hides keeps its line, a sideways move opens it, a word motion steps past
/// it, `j` in `zfj` goes on from its end, `>>` opens it, and `J` above it
/// pulls its first line out.
#[test]
fn a_closed_fold_under_vim_is_as_nvim_keeps_it() {
    let lines: String = (1..=20).map(|n| format!("a{n}\n")).collect();
    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    let mut ed = vim(&lines);
    press(&mut ed, "jzf2jG:3");
    ed.on_key(Key::Enter);
    let hidden = ed
        .hidden_place()
        .map(|at| ed.current_buffer().rope().char_to_line(at));
    assert_eq!(
        (ed.cursor_line(), hidden),
        (1, Some(2)),
        "drawn on the fold, Ln 3"
    );
    press(&mut ed, "zo");
    assert_eq!((ed.cursor_line(), ed.hidden_place()), (2, None));
    let mut ed = vim(&lines);
    press(&mut ed, "jzf2jlx");
    assert!(
        ed.current_buffer().text().starts_with("a1\na\na3\n"),
        "l opened it"
    );
    let mut ed = vim(&lines);
    press(&mut ed, "jzf2jx");
    assert!(
        ed.current_buffer().text().starts_with("a1\na5\n"),
        "x takes it whole"
    );
    let mut ed = vim(&lines);
    press(&mut ed, "jzf2jwx");
    assert!(
        ed.current_buffer()
            .text()
            .starts_with("a1\na2\na3\na4\n5\n"),
        "w steps past it"
    );
    assert!(ed.fold_head(1));
    let mut ed = vim(&lines);
    press(&mut ed, "jzf2j>>");
    assert!(!ed.fold_head(1), ">> opened it");
    let mut ed = vim(&lines);
    press(&mut ed, "jzf2jkJ");
    assert!(ed.current_buffer().text().starts_with("a1 a2\na3\n"));
    assert!(
        ed.fold_head(1) && ed.line_is_folded(2) && !ed.line_is_folded(3),
        "now a3 a4"
    );
    let mut ed = vim("p1a\np1b\np1c\n\np2a\np2b\n\np3a\n");
    press(&mut ed, "zfapzfj");
    assert!(
        ed.fold_head(0) && ed.line_is_folded(4) && !ed.line_is_folded(5),
        "zfj from the fold reaches line 5"
    );
}

/// **The column on a closed fold is the text's** (nvim): `~` and `J` move
/// the cursor along the fold's first line and the ruler says where (`2,2-1`,
/// `2,10-1`), though the fold is drawn from column 1.
#[test]
fn the_column_on_a_closed_fold_is_the_texts() {
    let text = "one\ntwo alpha\nthree beta\nfour gamma\nfive\n";
    let mut ed = typed_vim(text);
    press(&mut ed, "jzf2j~");
    assert!(ed.fold_head(1));
    assert!(ed.current_buffer().text().starts_with("one\nTwo alpha\n"));
    assert_eq!(
        (ed.cursor_line(), ed.cursor_visual_column()),
        (1, 1),
        "nvim: 2,2"
    );
    let mut ed = typed_vim(text);
    press(&mut ed, "jzf2jJ");
    assert!(ed.fold_head(1));
    assert!(ed
        .current_buffer()
        .text()
        .starts_with("one\ntwo alpha three beta\nfour"));
    assert_eq!(ed.cursor_visual_column(), 9, "nvim: 2,10");
}

/// **`zR` and `zr` leave a hidden cursor on its own line**, as `zo` does and
/// nvim's do, not on the fold's first line.
#[test]
fn opening_every_fold_keeps_a_hidden_cursors_line() {
    for keys in ["zR", "zr"] {
        let mut ed = typed_vim("one\ntwo\nthree\nfour\nfive\n");
        press(&mut ed, "jzf2j:3");
        ed.on_key(Key::Enter);
        press(&mut ed, keys);
        assert_eq!(ed.cursor_line(), 2, "{keys}: on line 3");
    }
    // Before it opens, the readout names the hidden line's character.
    let mut ed = typed_vim("one\ntwo\nthree\nfour\nfive\n");
    press(&mut ed, "jzf2j:3");
    ed.on_key(Key::Enter);
    assert_eq!(ed.grapheme_at_cursor().as_deref(), Some("t"));
    press(&mut ed, "~");
    assert_eq!(
        ed.grapheme_at_cursor().as_deref(),
        Some("h"),
        "line 3's second character"
    );
}

/// **An edit at a cursor a closed fold hides acts on its own line** (nvim,
/// the cursor `:3` in a fold of lines 2 to 4): `~`, `J`, `gJ` and `r` change
/// line 3 and leave the fold closed, `a` and `A` type there; `x` and `dd`
/// still take the fold whole.
#[test]
fn an_edit_at_a_hidden_cursor_acts_on_its_line() {
    let text = "one\ntwo alpha\nthree beta\nfour gamma\nfive\nsix\n";
    let hidden = |ed: &Editor| {
        ed.hidden_place().map(|at| {
            let rope = ed.current_buffer().rope();
            let line = rope.char_to_line(at);
            (line + 1, at - rope.line_to_char(line) + 1)
        })
    };
    for (keys, after, place) in [
        ("~", "one\ntwo alpha\nThree beta\n", Some((3, 2))),
        ("3~", "one\ntwo alpha\nTHRee beta\n", Some((3, 4))),
        (
            "J",
            "one\ntwo alpha\nthree beta four gamma\nfive\n",
            Some((3, 11)),
        ),
        (
            "gJ",
            "one\ntwo alpha\nthree betafour gamma\nfive\n",
            Some((3, 11)),
        ),
        ("rX", "one\ntwo alpha\nXhree beta\n", Some((3, 1))),
        ("x", "one\nfive\n", None),
        ("dd", "one\nfive\n", None),
    ] {
        let mut ed = typed_vim(text);
        press(&mut ed, "jzf2j:3");
        ed.on_key(Key::Enter);
        press(&mut ed, keys);
        assert!(
            ed.current_buffer().text().starts_with(after),
            "{keys}: {:?}",
            ed.current_buffer().text()
        );
        assert_eq!(hidden(&ed), place, "{keys}: nvim's cursor");
        if place.is_some() {
            assert!(ed.fold_head(1), "{keys}: the fold stays closed");
        }
    }
    for (keys, after) in [
        ("aX", "one\ntwo alpha\ntXhree beta\n"),
        ("AX", "one\ntwo alpha\nthree betaX\n"),
    ] {
        let mut ed = typed_vim(text);
        press(&mut ed, "jzf2j:3");
        ed.on_key(Key::Enter);
        press(&mut ed, keys);
        ed.on_key(Key::Esc);
        assert!(
            ed.current_buffer().text().starts_with(after),
            "{keys}: {:?}",
            ed.current_buffer().text()
        );
    }
}

/// **Typing opens the folds every cursor is in**: a second cursor on a line
/// a closed fold hides must not type into it unseen.
#[test]
fn typing_opens_the_fold_any_cursor_is_in() {
    let mut ed = typed("a1\na2\na3\na4\na5\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggjzf2j");
    assert!(ed.fold_head(1) && ed.line_is_folded(2));
    ed.execute(":keymap helix").unwrap();
    press(&mut ed, "%sa[13]");
    ed.on_key(Key::Enter);
    assert_eq!(ed.sel.len(), 2);
    press(&mut ed, "iX");
    assert!(!ed.fold_head(1), "the fold the second cursor is in opened");
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_buffer().text(), "Xa1\na2\nXa3\na4\na5\n");
}

/// The rest of vim's fold keys, and a fold's line.
#[test]
fn vims_fold_keys_and_a_folds_line() {
    let vim = |text: &str| {
        let mut ed = typed(text);
        ed.execute(":keymap vim").unwrap();
        press(&mut ed, "gg");
        ed
    };
    let line = |ed: &Editor| ed.cursor_line();
    // Nested: lines 0–9 hold 1–3 and 5–6 (`7j` counts each closed fold as
    // one line, so from line 0 it reaches the last, as in nvim).
    let mut ed = vim("0\n1\n2\n3\n4\n5\n6\n7\n8\n9\n");
    press(&mut ed, "6Gzfj2Gzf2j1Gzf7jzR");
    assert!(!ed.line_is_folded(3));
    press(&mut ed, "gg");
    press(&mut ed, "zj");
    assert_eq!(line(&ed), 1);
    press(&mut ed, "zj");
    assert_eq!(line(&ed), 5);
    press(&mut ed, "zk");
    assert_eq!(line(&ed), 3, "zk: the end of the fold before");
    press(&mut ed, "6G[z");
    assert_eq!(
        line(&ed),
        0,
        "[z at a fold's start: the start of the one holding it"
    );
    press(&mut ed, "]z");
    assert_eq!(line(&ed), 9);
    // `zc` from all open closes the innermost; again, the next out.
    press(&mut ed, "3Gzc");
    assert!(ed.fold_head(1) && ed.line_is_folded(2) && !ed.line_is_folded(5));
    assert_eq!(line(&ed), 1);
    press(&mut ed, "zc");
    assert!(ed.fold_head(0) && ed.line_is_folded(5));
    // `zM` closes all, `zn` shows them, `zN` puts them back.
    press(&mut ed, "zR");
    press(&mut ed, "zM");
    assert!(ed.fold_head(0));
    press(&mut ed, "zn");
    assert!(!ed.line_is_folded(3));
    press(&mut ed, "zN");
    assert!(ed.line_is_folded(3));
    // `zd` deletes the fold, not the text; `zE` all of them.
    press(&mut ed, "zRggjzd");
    assert_eq!(ed.fold_view().spans.len(), 2);
    assert_eq!(ed.current_buffer().text(), "0\n1\n2\n3\n4\n5\n6\n7\n8\n9\n");
    press(&mut ed, "zE");
    assert!(ed.fold_view().spans.is_empty());
    // A fold's line: in a text file the first words and the 字 in it.
    let mut ed = vim("甲\n乙乙\n丙丙丙\n丁\n");
    ed.note_fold_width(30);
    press(&mut ed, "jzfj");
    let said = ed.fold_line(1).expect("a fold's line");
    assert!(
        said.starts_with("乙乙 ·") && said.ends_with(&say!("ui.count", 5)),
        "{said:?}"
    );
    assert_eq!(yumete_cjk::str_width(&said), 30);
}

/// **Heading folds** (the flavour's `heading_folds`, basic): a Markdown
/// heading folds its section, every one open at first; the keys close and
/// open them, each window keeps its own, a split copies them, and with the
/// item off there are only `zf`'s folds, as in vim.
#[test]
fn headings_fold_their_sections_per_window() {
    let doc = "# 一\n\n甲。\n\n## 二\n\n乙。\n\n# 三\n\n丙。\n";
    let mut ed = markdown(doc);
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    assert!(!ed.line_is_folded(2), "open at first");
    press(&mut ed, "zM");
    assert!(ed.fold_head(0) && ed.fold_head(8));
    assert!(ed.line_is_folded(4), "## 二 is inside # 一");
    let said = ed.fold_line(0).expect("a fold's line");
    // The 字 under the heading, not the heading's own: what the outline counts.
    assert!(
        said.starts_with("# 一 ") && said.ends_with(&say!("ui.count", 3)),
        "{said:?}"
    );
    press(&mut ed, "zo");
    assert!(
        ed.fold_head(4) && !ed.line_is_folded(2),
        "zo opens one level"
    );
    // A split copies them; then each window has its own.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    assert!(ed.fold_head(4));
    press(&mut ed, "zR");
    assert!(!ed.fold_head(4));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.fold_head(4), "the other window's are its own");
    {
        // …and drawn with its own: the half the keys are not in.
        let other = ed
            .windows()
            .leaves()
            .into_iter()
            .find(|&w| w != ed.live_window())
            .expect("two windows");
        let _look = ed.view_pane(ed.pane_of(other).expect("its pane"));
        assert!(
            !ed.fold_head(4) && !ed.line_is_folded(6),
            "drawn with its own folds"
        );
    }
    assert!(ed.fold_head(4));
    // The flavour has no say in it; `[editor] heading_folds = false` leaves
    // only `zf`'s.
    ed.execute(":keymap-yumete-flavor off").unwrap();
    assert!(ed.fold_head(4), "flavour off, setting on");
    ed.set_heading_folds(false);
    assert!(!ed.fold_head(4) && !ed.line_is_folded(6));
    press(&mut ed, "zc");
    assert_eq!(ed.status(), say!("fold.none-here"));
}

/// **A closed heading is the one at its place**: a heading with the same
/// text typed above it closes nothing, it moves with what is put in above
/// it, and `u` keeps it closed.
#[test]
fn a_closed_heading_is_the_one_at_its_place() {
    let doc = "# 甲\n\n一。\n\n# 乙\n\n二。\n";
    let mut ed = markdown(doc);
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "5Gzc");
    assert!(ed.fold_head(4) && ed.line_is_folded(6));
    // The same heading typed above it.
    press(&mut ed, "ggO# 乙");
    ed.on_key(Key::Esc);
    ed.on_key(Key::Esc);
    assert!(!ed.fold_head(0), "the new one is open");
    assert!(
        ed.fold_head(5) && ed.line_is_folded(7),
        "the closed one moved down with its text"
    );
    press(&mut ed, "u");
    assert!(ed.fold_head(4) && ed.line_is_folded(6), "u keeps it closed");
}

/// **`zm` and `zr`**: one level more folded or less, vim's 'foldlevel'
/// worked out from the folds as they stand. With the headings, `zM` then `zr`
/// is the chapters with their sections folded.
#[test]
fn zm_and_zr_fold_by_levels() {
    let doc = "# 一\n## 甲\n子\n## 乙\n丑\n# 二\n## 丙\n寅\n";
    let mut ed = markdown(doc);
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    press(&mut ed, "zm");
    assert!(
        ed.fold_head(1) && ed.fold_head(3) && !ed.fold_head(0),
        "zm: the sections fold"
    );
    assert_eq!(ed.status(), say!("fold.level", 1));
    press(&mut ed, "zm");
    assert!(ed.fold_head(0) && ed.fold_head(5));
    press(&mut ed, "zr");
    assert!(!ed.fold_head(0) && ed.fold_head(1) && ed.fold_head(6));
    press(&mut ed, "zr");
    assert!(!ed.fold_head(1) && !ed.line_is_folded(2));
}

/// **`:view-fold`**: the helix keymap's way to make a fold, and `::` its way
/// to open and close one.
#[test]
fn fold_commands_work_under_helix() {
    let mut ed = typed("a\nb\nc\nd\n");
    press(&mut ed, "ggxx");
    ed.execute(":view-fold").unwrap();
    assert!(ed.fold_head(0) && ed.line_is_folded(1));
    assert!(ed.run_normal("open_fold"));
    assert!(!ed.line_is_folded(1));
    assert!(ed.run_normal("close_fold"));
    assert!(ed.line_is_folded(1));
    // helix's `zc` `zj` are still its view keys.
    press(&mut ed, "G");
    let line = ed.cursor_line();
    press(&mut ed, "zj");
    assert_eq!(ed.cursor_line(), line, "zj scrolls under helix");
}

/// **The outline shows the page's folds**: a closed section's row is marked
/// and the headings inside it are hidden; `Enter` on it goes there and leaves
/// it closed, opening only what hides it.
#[test]
fn the_outline_shows_which_sections_the_page_folded() {
    use crate::sidebar::InText::{Closed, Hidden};
    let dir = tmp().join(format!("yumete-outline-folds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("book.md"),
        "# 卷一\n序\n## 第一章\n一\n### 一節\n甲\n## 第二章\n二\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("book.md")).unwrap();
    ed.execute(":keymap vim").unwrap();
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    let in_text = |ed: &Editor| -> Vec<Option<crate::sidebar::InText>> {
        ed.panel(crate::sidebar::Side::Left)
            .unwrap()
            .rows()
            .iter()
            .map(|r| ed.outline_row_in_text(r))
            .collect()
    };
    assert_eq!(in_text(&ed), [None, None, None, None]);
    ed.panel_focus = None;
    press(&mut ed, "zM");
    assert_eq!(
        in_text(&ed),
        [Some(Closed), Some(Hidden), Some(Hidden), Some(Hidden)]
    );
    press(&mut ed, "zr");
    assert_eq!(
        in_text(&ed),
        [None, Some(Closed), Some(Hidden), Some(Closed)]
    );
    // From the outline to 第一章 with everything closed: 卷一 opens, 第一章
    // stays closed with the cursor on its line.
    press(&mut ed, "zM");
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    ed.on_key(Key::Char('j'));
    ed.on_key(Key::Enter);
    assert_eq!(ed.cursor_line(), 2);
    assert_eq!(
        in_text(&ed),
        [None, Some(Closed), Some(Hidden), Some(Closed)]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The flavour's fold keys under helix**: `za` `zR` `zM` as vim's, `zf` the
/// selection's lines; off, the keys are unbound.
#[test]
fn helix_flavour_fold_keys() {
    let doc = "# 一\n\n甲。\n\n## 二\n\n乙。\n\n# 三\n\n丙。\n";
    let mut ed = markdown(doc);
    press(&mut ed, "ggza");
    assert!(ed.fold_head(0), "za closes the heading's fold");
    press(&mut ed, "za");
    assert!(!ed.fold_head(0), "and opens it");
    press(&mut ed, "zM");
    assert!(ed.fold_head(0) && ed.fold_head(8));
    press(&mut ed, "zR");
    assert!(!ed.fold_head(0) && !ed.fold_head(8));
    press(&mut ed, "10Gxxzf");
    assert!(
        ed.fold_head(9) && ed.line_is_folded(10),
        "zf folds the selected lines"
    );
    ed.execute(":keymap-yumete-flavor off").unwrap();
    press(&mut ed, "ggza");
    assert!(!ed.fold_head(0), "off: za is not a key");
}

/// **A page is counted in rows**: a paragraph wrapped over many rows is
/// paged through, not jumped over, and a closed fold's hidden lines take
/// none, so a scroll or `gc` never lands inside one.
#[test]
fn a_page_is_rows_so_wrapped_paragraphs_and_folds_are_not_skipped() {
    let long = "字".repeat(300);
    let text = format!("短。\n{long}\n後。\n");
    let mut ed = loaded(&text);
    ed.set_wrap_width(20);
    press(&mut ed, "gg");
    // Ten rows on the page: the short line and nine of the long one.
    let rope = ed.current_buffer().rope().clone();
    let start = rope.line_to_char(1);
    ed.set_page_span(0, start + 9 * 10);
    ed.on_key(Key::Ctrl('f'));
    let line = ed.current_buffer().rope().char_to_line(ed.sel.head());
    assert_eq!(line, 1, "the page turned into the paragraph, not past it");

    let text: String = (1..=40).map(|n| format!("line {n}\n")).collect();
    let mut ed = loaded(&text);
    press(&mut ed, "gg");
    ed.execute(":2").unwrap();
    press(&mut ed, "xxxxxxxxx");
    ed.execute(":view-fold").unwrap();
    assert!(ed.fold_head(1) && ed.line_is_folded(5));
    press(&mut ed, "gg");
    let rope = ed.current_buffer().rope().clone();
    ed.set_page_span(0, rope.line_to_char(31));
    ed.page_inset(Some(0), false, 20, 3);
    press(&mut ed, "zj");
    assert!(ed.fold_head(1), "zj next to a closed fold leaves it closed");
    press(&mut ed, "gg");
    ed.set_page_span(0, rope.line_to_char(31));
    press(&mut ed, "gc");
    assert!(
        ed.fold_head(1),
        "the middle of the page is not inside the fold"
    );
    assert!(!ed.line_is_folded(ed.cursor_line()));
}

/// **`u` and the folds made or deleted since**: a fold made after the undone
/// edit stays, moved with the text; one deleted with `zE` stays deleted; and
/// taking a fold's empty last line does not pull the next line in.
#[test]
fn undo_keeps_later_folds_and_deletions_and_an_empty_last_line_goes() {
    let mut ed = typed_vim("one\ntwo\nthree\nfour\nfive\n");
    press(&mut ed, "ggxjzfj");
    assert!(ed.fold_head(1) && ed.line_is_folded(2));
    press(&mut ed, "u");
    assert!(
        ed.fold_head(1) && ed.line_is_folded(2),
        "the fold made after x is still there"
    );
    assert!(ed.current_buffer().text().starts_with("one\n"));

    let mut ed = typed_vim("one\ntwo\nthree\nfour\nfive\n");
    press(&mut ed, "ggzfjzo5GxzE");
    press(&mut ed, "uggzc");
    assert!(!ed.fold_head(0), "zE's fold does not come back with u");

    let mut ed = typed_vim("one\n\n\n\nfive\nsix\n");
    press(&mut ed, "ggjzfjzojddddkzc");
    let five = ed
        .current_buffer()
        .text()
        .lines()
        .position(|l| l == "five")
        .unwrap();
    assert!(!ed.line_is_folded(five), "five stays out of the fold");
}

/// **`j`/`k` onto a closed fold keep the column wanted** (nvim): not the end
/// of the fold's first line, where `x` would then take its last character.
#[test]
fn j_and_k_onto_a_closed_fold_keep_the_column() {
    let lines: String = (1..=10)
        .map(|n| format!("w{n}_0 w{n}_1 w{n}_2\n"))
        .collect();
    let mut ed = typed_vim(&lines);
    press(&mut ed, "3Gzf2jjk");
    assert_eq!((ed.cursor_line(), ed.cursor_column()), (2, 0));
    let mut ed = typed_vim(&lines);
    press(&mut ed, "3Gzf2jj3lk");
    assert_eq!((ed.cursor_line(), ed.cursor_column()), (2, 3));
    press(&mut ed, "zox");
    assert!(
        ed.current_buffer().text().contains("\nw3_ w3_1"),
        "x takes the character under the cursor"
    );
    // After `zf` the column wanted is the closed fold's first (measured in
    // nvim), so `k` and `j` come back in column 1.
    let mut ed = typed_vim(&lines);
    press(&mut ed, "3G5lzf2jkj");
    assert_eq!((ed.cursor_line(), ed.cursor_column()), (2, 0));
}

/// **vim's operator on a closed fold begins in the fold's first column**
/// (`oap->start.col = 0`), which is where `u` comes back to.
#[test]
fn vims_undo_after_an_operator_on_a_closed_fold_lands_in_column_one() {
    for (keys, want) in [
        ("3G3lzfkccX⎋u", (3, 1)),
        ("3G3lzfkcjX⎋u", (3, 1)),
        ("3G3lzfkddu", (2, 1)),
    ] {
        let mut ed = typed_vim("pq\nabcdef\nghijklm\nzz\n");
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), want, "{keys}");
    }
}

/// **vim's `zF` is `zfzf`** (`nv_zet`): the doubled fold operator over
/// `count` lines, beginning at the first non-blank of the last line or at
/// the cursor when that comes first (measured in nvim).
#[test]
fn vims_zf_capital_begins_at_the_first_non_blank_as_zf_doubled() {
    for (keys, want) in [
        ("2G4lzF", (2, 3)),
        ("2G$zF", (2, 3)),
        ("2G0zF", (2, 1)),
        ("2G4l2zF", (2, 5)),
        ("2G4l2zFj", (4, 1)),
        ("2G4lzFj", (3, 3)),
    ] {
        let mut ed = typed_vim("pq\n  abcdef\n  ghijklm\nlonger line\nend\n");
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), want, "{keys}");
    }
}

/// **vim's operator on a closed fold lands in the fold's first column**,
/// and after one the column wanted there is the first (`curs_columns`): `yy`,
/// `yj`, `yw` and `gUU` on a fold, and `zfj` then `j`, `k` or `zo` `j`. `d`,
/// `>` and `<` go on to the column wanted instead (measured in nvim).
#[test]
fn vims_operator_on_a_closed_fold_lands_in_column_one() {
    for (keys, want) in [
        ("2G4lzfjjkyy", (2, 1)),
        ("2G4lzfjjkyj", (2, 1)),
        ("2G4lzfjjkyw", (2, 1)),
        ("2G4lzfjjkgUU", (2, 1)),
        ("2G4lzfjzolzcyy", (2, 1)),
        ("2G4lzfjjyyk", (2, 1)),
        ("2G4lzfjj", (4, 1)),
        ("2G4lzfjk", (1, 1)),
        ("2G4lzfjzoj", (3, 1)),
        ("2G4lzfjzolzcdd", (2, 6)),
    ] {
        let mut ed = typed_vim("pq\n  abcdef\n  ghijklm\nlonger line\nend\n");
        feed_vim(&mut ed, keys);
        assert_eq!(vim_at(&ed), want, "{keys}");
    }
}

#[test]
fn a_search_opens_a_folded_run_and_jumps_leave_one_closed() {
    let (saved, now) = forty(true);
    let (mut ed, dir) = diffed("fold-open", &saved, &now);
    ed.set_key_preset(crate::KeyPreset::Vim);
    ed.execute(":diff").unwrap();
    ed.execute(":diff-fold on").unwrap();
    ed.goto_line(21);
    // Three unchanged lines between the two changes are a run of their own.
    assert_eq!(ed.closed_folds(), vec![(0, 16), (24, 26), (34, 40)]);
    // A search that lands in a closed run opens it, and it stays open.
    press(&mut ed, "/entry 6 ");
    ed.on_key(Key::Enter);
    assert_eq!(ed.cursor_line(), 5);
    assert!(!ed.line_is_folded(5));
    ed.goto_line(21);
    assert!(!ed.line_is_folded(5));
    // `gg` and `G` stop on the closed runs at either end, leaving them closed.
    press(&mut ed, "zMgg");
    assert!(ed.cursor_line() == 0 && ed.line_is_folded(5));
    press(&mut ed, "G");
    assert!(ed.cursor_line() == 34 && ed.line_is_folded(40));
    // `]g` walks the changes, folded or not.
    press(&mut ed, "gg]g");
    assert_eq!(ed.cursor_line(), 20);
    press(&mut ed, "]g");
    assert_eq!(ed.cursor_line(), 30);
    std::fs::remove_dir_all(&dir).ok();
}
