//! Every test the editor has (#296).
//!
//! It is a child module of `editor`, so it sees the same private fields the
//! code it tests does; it is a directory of its own because none of it is
//! something you read while looking for how the editor works. This file holds
//! the helpers more than one topic uses, and the tests sit in one file per
//! topic: checks and counts, CJK words, commands, completion, diff and git,
//! drafts and sessions, files and buffers, folding, the grey guess after
//! the caret, the input method and ruby, insert, keymaps and bindings, links
//! and the wiki, language servers and docs, motions, operators and visual mode, the outline and headings,
//! the page and the view, previews, registers and macros, search,
//! selections, the sidebar and pickers, substitute, surround and text
//! objects, the three kinds of table (delimited, the grid, Markdown), Typst,
//! undo with marks and jumps, and windows and tabs.
//!
//! **The tests move with the code they are about.** As `editor.rs` is taken
//! apart by topic, each area's tests go into that module's own `mod tests`,
//! and what is left here is what has not been moved yet.

use super::*;
use crate::input::{Key, Mode};
use yumete_cjk::{CategorySegmenter, DictionarySegmenter};

/// Type `text` into a fresh editor, then return to Normal at the top.
///
/// **Typed as plain text and handed back as Markdown**, chosen the way
/// `:syntax markdown` chooses it, so a scratch's own guessing (see
/// `Editor::sniff_the_scratch`) leaves the fixture alone. The two are the
/// same document except while it is being written: `Enter` carries a list
/// marker down in Markdown (#418), so a fixture whose lines open with `- `
/// would come back with markers this helper wrote rather than the ones it was
/// given. A fixture must be the text it was handed. For the same reason a
/// line break goes in as a character, not as `Enter`, which under helix
/// breaks a line of blanks at its start.
fn typed(text: &str) -> Editor {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .set_syntax_by_hand(crate::syntax::Syntax::Text);
    // The text as given: auto-pairs would close every `(` it holds.
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.on_key(Key::Char('i'));
    for c in text.chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.set_auto_pairs(crate::editor::AutoPairs::default());
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    ed.current_buffer_mut()
        .set_syntax_by_hand(crate::syntax::Syntax::Markdown);
    ed
}

/// [`typed`] for a fixture too big to type: the text goes into the buffer in
/// one edit instead of one key at a time, which for a few hundred lines is
/// the difference between milliseconds and tens of seconds.
///
/// It leaves what `typed` leaves in the buffer: the same text, Markdown
/// chosen by hand, the caret at the top in Normal, default auto-pairs, the
/// text as one undo step and the buffer modified. **What it does not leave
/// behind is the editor's memory of an Insert session**: no last insert for
/// `".`, `.`, `gi` or `'^`, no jump recorded by `gg`, and fewer revisions.
/// A test about any of those types its fixture.
fn loaded(text: &str) -> Editor {
    let mut ed = Editor::new();
    let b = ed.current_buffer_mut();
    b.set_syntax_by_hand(crate::syntax::Syntax::Markdown);
    if !text.is_empty() {
        b.snapshot(0);
        b.insert(0, text).expect("a fresh scratch takes text");
    }
    ed
}

/// Feature #210. The core holds the runs and hands them to whatever asks
/// where a character is; it does not decide what they say.
/// **`$TMPDIR`，照編輯器的說法拼**。
///
/// `Buffer::open` 解析軟鏈接，而 macOS 的 `std::env::temp_dir()` 回的是
/// `/var/folders/…`——`/private/var/folders/…` 的鏈接。測試拿前者作比較就永遠對不
/// 上，而它對不上的正是「一份檔只許有一個名字」那一條。
fn tmp() -> std::path::PathBuf {
    let dir = std::env::temp_dir();
    std::fs::canonicalize(&dir).unwrap_or(dir)
}

fn press(ed: &mut Editor, keys: &str) {
    for c in keys.chars() {
        ed.on_key(Key::Char(c));
    }
}

/// `typed`, with the vim keys on and the cursor at the top.
fn typed_vim(text: &str) -> Editor {
    let mut ed = typed(text);
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    ed
}

/// A Markdown buffer holding `text`, cursor at the top.
fn markdown(text: &str) -> Editor {
    let mut ed = typed(text);
    ed.execute(":syntax markdown").unwrap();
    ed
}

/// A reader with a handful of characters in it, so `:ruby-auto` can be
/// tested without the 14 MB the real one comes from.
struct Toy;

impl yumete_cjk::Reader for Toy {
    fn read(&self, word: &str) -> Option<Vec<String>> {
        let one = |c: char| match c {
            '漢' => Some("hàn"),
            '字' => Some("zì"),
            '很' => Some("hěn"),
            '難' => Some("nán"),
            '龘' => Some("dá"),
            _ => None,
        };
        word.chars().map(|c| one(c).map(str::to_string)).collect()
    }

    fn is_rare(&self, ch: char) -> Option<bool> {
        Some(ch == '龘')
    }

    fn charset(&self, ch: char) -> Option<String> {
        Some(match ch {
            // In 古籍 only, so rare — but a standard does carry it.
            '龘' => "古-CJK".to_string(),
            // In nothing at all, and in a block a font may well lack.
            //
            // Warning: **`CJK-B`, with no leading `-`** — that is how yume spells a
            // row with no 字集 marks, and the hyphen inside the block name is
            // the whole reason [`split_charset`] exists. A fixture must not
            // write `-CJK擴展B`, a shape yume never produces: it hides the case
            // where `CJK-A` splits into the tags `CJK` and every 擴展A
            // character comes back 「in 字集」.
            '𠮷' => "CJK-B".to_string(),
            _ => "簡繁臺港-CJK".to_string(),
        })
    }

    fn available(&self) -> bool {
        true
    }
}

fn with_toy_reader(text: &str) -> Editor {
    let mut ed = typed(text);
    ed.set_reader(Box::new(Toy));
    // One 漢字 per word, so what the test reads is the ruby and not the
    // dictionary's opinion of where 詞 end.
    ed.set_segmenter(Box::new(CategorySegmenter));
    ed
}

/// Keys for the vim-surround tests: `\n` is Enter, `\x1b` Esc and `\x16` `C-v`.
fn press_vim_surround(ed: &mut Editor, keys: &str) {
    for c in keys.chars() {
        ed.on_key(match c {
            '\n' => Key::Enter,
            '\x1b' => Key::Esc,
            '\x16' => Key::Ctrl('v'),
            c => Key::Char(c),
        });
    }
}

/// A directory holding a small division table and the schema for it.
fn a_table(tag: &str) -> (PathBuf, PathBuf) {
    let dir = tmp().join(format!("yumete-table-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("datapackage.json"),
        r#"{"resources": [{"path": "division.csv", "schema": {"fields": [{"name": "char", "title": "字"}, {"name": "ids_y"}, {"name": "ids_g"}], "primaryKey": "char"}}]}"#,
    )
    .unwrap();
    let csv = dir.join("division.csv");
    std::fs::write(&csv, "char,ids_y,ids_g\n一,⿰木目,⿰木目\n二,土,土\n").unwrap();
    (dir, csv)
}

// ---- Markdown tables (Feature #142) -----------------------------------

/// A document with a `|` table in the middle of it, cursor on line 3.
fn with_md_table() -> Editor {
    let mut ed = typed("前文\n| 字 | 讀音 |\n| --- | --- |\n| 木 | mu |\n| 目 | mu |\n後文\n");
    ed.goto_line(4);
    ed
}

/// A book laid out the way one is: a folder, a chapter folder under it, and
/// a `.gitignore` beside them.
#[cfg(test)]
fn a_little_book(name: &str) -> std::path::PathBuf {
    let dir = tmp().join(format!("yumete-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::write(dir.join("卷一/a.md"), "霜降於石階。\n").unwrap();
    std::fs::write(dir.join("卷一/b.md"), "那一年的霜來得早。\n窗上的霜花。\n").unwrap();
    std::fs::write(dir.join("c.md"), "第二天没有霜。\n").unwrap();
    // What makes this folder 「the book」, whichever directory yumete was
    // started in — `-gd` climbs to it.
    std::fs::write(dir.join(".yumete.toml"), "").unwrap();
    dir
}

// ---- Modal editing ----------------------------------------------------

/// Feed a string of `Key::Char` presses (plus Enter for '\n').
fn type_keys(ed: &mut Editor, s: &str) {
    for ch in s.chars() {
        let key = if ch == '\n' {
            Key::Enter
        } else {
            Key::Char(ch)
        };
        ed.on_key(key);
    }
}

/// `N` costs what `n` costs (#319).
///
/// **The lowest of a few runs**, for the handful of tests that compare two costs.
///
/// Wall-clock noise on a busy machine is **one-sided**: another test thread can only
/// make a run slower, never faster. So the minimum of a few runs is a steady estimate
/// of what the code costs, while a single run is a lottery — and a *ratio* of two
/// single runs is two lotteries multiplied.
///
/// Warning: **not an average**, which moves with the load the way a single run does.
/// Warning: **it cannot help a measurement that is unrepeatable by nature** — the cold
/// half of `a_tab_on_a_very_long_line_is_measured_once_not_once_a_row` is cold exactly
/// once, and a second run of it would be measuring the cache.
fn best_of(times: usize, mut run: impl FnMut() -> std::time::Duration) -> std::time::Duration {
    (0..times.max(1))
        .map(|_| run())
        .min()
        .expect("at least one run")
}

// ---- Merge conflicts (Feature #249) ---------------------------------

/// A file in the state `git merge` leaves it in, without typing it: the
/// markers are seven characters that mean something to the segmenter and
/// to the IME, and none of that is what these tests are about.
fn merged(text: &str) -> Editor {
    let mut ed = Editor::new();
    ed.add_buffer(Buffer::from_text(text));
    ed.execute(":1").unwrap();
    ed
}

const MERGED: &str = "\
第一段
<<<<<<< HEAD
我方寫的
=======
他方寫的
>>>>>>> feature/枝
最後一段
";

fn offered(ed: &Editor) -> Vec<String> {
    ed.offers_here()
        .map(|(items, _)| items.iter().map(|o| o.label.clone()).collect())
        .unwrap_or_default()
}

/// What the command line says while the keys are in the text and the info
/// is up, or `None` when it says nothing.
fn info_row(ed: &Editor) -> Option<String> {
    match ed.hint() {
        Hint::Says(said) => Some(said),
        Hint::Quiet => None,
        other => panic!("one sentence or none: {other:?}"),
    }
}

/// **竪排的 `hjkl` 跟行文走，和橫排逐鍵相同**（行文那一套）。
///
/// 竪排若把四個鍵轉九十度——`h` 往左 ＝ 下一行、`j` 往下 ＝ 下一個字——代價量得出
/// 來：`3h` 在橫排是三個字、在竪排是三行，`3j` 反過來。**同一串按鍵在兩種排版下量
/// 的不是同一個單位**，於是數目、操作符、巨集、`[keys.normal]` 裏寫的那幾行、手冊上
/// 那張動作表，換一次排版全部改了意思。
fn walked(
    layout: crate::zong::Layout,
    way: yumete_cjk::VerticalKeys,
    keys: &str,
) -> (usize, usize) {
    let mut ed = typed(
        "第一行天地玄黃宇宙
第二行天地玄黃宇宙
第三行天地玄黃宇宙
第四行天地玄黃宇宙
",
    );
    ed.set_layout(layout);
    ed.set_vertical_keys(way);
    ed.on_key(Key::Char('g'));
    ed.on_key(Key::Char('g'));
    for key in keys.chars() {
        ed.on_key(Key::Char(key));
    }
    let rope = ed.current_buffer().rope();
    let line = rope.char_to_line(ed.cursor());
    (line, ed.cursor() - rope.line_to_char(line))
}

/// **A few words, written here**, for the tests that need a line to cut into
/// more than single 漢字. The binary carries no bundled list, and an
/// installed 宇浩 is not on every machine, so without these CI would cut one
/// 漢字 at a time.
fn some_words() -> DictionarySegmenter {
    DictionarySegmenter::from_text("今天\n天氣\n很好\n山路\n你好\n世界\n那年\n冬天\n", 0)
}

/// Keys with the named ones spelled as one character each: `⎋` Esc, `⏎`
/// Enter, `»` Tab, `«` Backspace.
fn keyed(ed: &mut Editor, keys: &str) {
    for c in keys.chars() {
        ed.on_key(match c {
            '⎋' => Key::Esc,
            '⏎' => Key::Enter,
            '»' => Key::Tab,
            '«' => Key::Backspace,
            c => Key::Char(c),
        });
    }
}

/// The reader's lines, as a config gives them.
fn lines_of(pairs: &[(&str, &str)]) -> HashMap<String, Vec<String>> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), vec![v.to_string()]))
        .collect()
}

/// A Typst book on disk, opened: `main.typ` and a chapter beside it.
fn a_typst_book(name: &str) -> (Editor, std::path::PathBuf) {
    let dir = tmp().join(format!("yumete-page-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("main.typ"),
        "= 第一章\n\n那年冬天。\n\n#include \"two.typ\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("two.typ"), "= 第二章\n\n雪。\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("main.typ")).unwrap();
    (ed, dir)
}

/// Lines for `[keys.normal]` or a place's table, written as the config writes
/// them.
fn key_lines(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// A Markdown file of its own, opened, in a folder of its own.
fn a_markdown_note(name: &str) -> (Editor, std::path::PathBuf) {
    let dir = tmp().join(format!("yumete-md-preview-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("notes.md"),
        "# 筆記\n\n那年冬天。\n\n## 第二節\n\n雪。\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("notes.md")).unwrap();
    (ed, dir)
}

/// Where each window is drawn on a nominal screen, left to right by id.
fn window_columns(ed: &Editor) -> Vec<(crate::window::WindowId, u16)> {
    let (placed, _) = ed.windows().place(crate::window::Area::new(0, 0, 81, 20));
    placed.iter().map(|p| (p.id, p.area.x)).collect()
}

/// Keys as a string, `\u{1b}` for Esc and `\n` for Enter.
fn press_keys(ed: &mut Editor, keys: &str) {
    for c in keys.chars() {
        ed.on_key(match c {
            '\u{1b}' => Key::Esc,
            '\n' => Key::Enter,
            c => Key::Char(c),
        });
    }
}

/// A folder of its own for one picture test, with the files named in it
/// made (empty is enough: nothing reads a picture's bytes).
fn chosen_fixture(name: &str, files: &[&str]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("yumete-chosen-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    for file in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            if file.ends_with(".md") || file.ends_with(".typ") || file.ends_with(".txt") {
                "a\n"
            } else {
                ""
            },
        )
        .unwrap();
    }
    dir
}

/// The 大綱's titles, with the indent and the fold mark left out.
fn outline_titles(ed: &Editor) -> Vec<String> {
    let side = ed
        .showing(crate::sidebar::View::Outline)
        .expect("the outline is open");
    ed.panel(side)
        .unwrap()
        .rows()
        .iter()
        .map(|r| r.name.trim().to_string())
        .collect()
}

/// vim, `keys` pressed from the top (`\n` Enter, `\x1b` Esc): the editor.
fn vim_after(text: &str, keys: &str) -> Editor {
    let mut ed = typed_vim(text);
    press_vim_surround(&mut ed, keys);
    ed
}

fn grid_of(ed: &Editor) -> Option<(Bounds, Separator)> {
    ed.table().map(|v| (v.bounds, v.separator))
}

/// Two windows side by side: the live one on a Markdown file with three
/// headings, the other on sixty plain lines — two files, so a step into
/// the other window and back would change file twice.
fn two_files_side_by_side() -> (Editor, crate::window::WindowId) {
    let text: String = (1..=60).map(|n| format!("line {n:02}\n")).collect();
    let mut ed = typed(&text);
    ed.execute(":vsplit").unwrap();
    ed.execute(":new").unwrap();
    ed.current_buffer_mut()
        .set_syntax_by_hand(crate::syntax::Syntax::Markdown);
    ed.on_key(Key::Char('i'));
    for c in "# One\n\nfirst\n\n# Two\n\nsecond\n\n# Three\n\nthird\n".chars() {
        ed.on_key(if c == '\n' { Key::Enter } else { Key::Char(c) });
    }
    ed.on_key(Key::Esc);
    press(&mut ed, "gg");
    let other = ed.other_window().expect("two windows");
    (ed, other)
}

/// `keys` pressed on `ed`: `⎋` Esc, `⏎` Enter, `ᵛ` C-v, `ᵗ` C-t, `ᵈ` C-d,
/// `ᵒ` C-o.
fn feed_vim(ed: &mut Editor, keys: &str) {
    for c in keys.chars() {
        ed.on_key(match c {
            '⎋' => Key::Esc,
            '⏎' => Key::Enter,
            'ᵛ' => Key::Ctrl('v'),
            'ᵗ' => Key::Ctrl('t'),
            'ᵈ' => Key::Ctrl('d'),
            'ᵒ' => Key::Ctrl('o'),
            '↑' => Key::Up,
            '↓' => Key::Down,
            c => Key::Char(c),
        });
    }
}

/// The cursor as vim reports it: line and character column, from 1.
fn vim_at(ed: &Editor) -> (usize, usize) {
    let rope = ed.current_buffer().rope();
    let line = rope.char_to_line(ed.sel.head());
    (line + 1, ed.sel.head() - rope.line_to_char(line) + 1)
}

/// Keys run under the vim preset from the top of `text`, `^` for `C-v`
/// and `\u{1b}` for Esc: the text after, and the cursor as nvim reports
/// it, line and column from 1.
fn vim_block_run(text: &str, keys: &str) -> (Editor, String, (usize, usize)) {
    let mut ed = typed_vim(text);
    for c in keys.chars() {
        ed.on_key(match c {
            '^' => Key::Ctrl('v'),
            '\u{1b}' => Key::Esc,
            c => Key::Char(c),
        });
    }
    let rope = ed.current_buffer().rope().clone();
    let head = ed.sel.head();
    let line = rope.char_to_line(head);
    let at = (line + 1, head - rope.line_to_char(line) + 1);
    let after = ed.current_buffer().text();
    (ed, after, at)
}

/// **Run `work` on a thread of its own and fail if it has not finished in
/// ten seconds**, so a regression that loops forever is a failing test, not
/// a test run that never ends.
fn in_time<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    match rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(answer) => answer,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            panic!("{what}: still running after ten seconds")
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("{what}: panicked"),
    }
}

/// A `:s` line run over `text`, in a thread of its own ([`in_time`]).
fn substituted(text: &'static str, command: &'static str) -> String {
    in_time(command, move || {
        let mut ed = Editor::new();
        ed.add_buffer(crate::Buffer::from_text(text));
        assert!(ed.execute(command).is_ok(), "{command}: {}", ed.status());
        ed.current_buffer().text()
    })
}

/// helix's keys, typed: `⏎` Enter, `⎋` Esc, `;` and `,` as themselves.
fn feed_helix(ed: &mut Editor, keys: &str) {
    for c in keys.chars() {
        ed.on_key(match c {
            '⎋' => Key::Esc,
            '⏎' => Key::Enter,
            c => Key::Char(c),
        });
    }
}

// ---- The side-by-side diff (#518) -----------------------------------------

/// A file on disk with `saved` in it, opened, its buffer then made `now`.
fn diffed(name: &str, saved: &str, now: &str) -> (Editor, std::path::PathBuf) {
    let dir = tmp().join(format!("yumete-beside-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.md");
    std::fs::write(&file, saved).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    let len = ed.current_buffer().char_count();
    ed.snapshot();
    let _ = ed.current_buffer_mut().replace(0..len, now);
    (ed, dir)
}

/// Forty numbered lines, and the same with line 21 (and with `more`, line 31
/// too) reworded.
fn forty(more: bool) -> (String, String) {
    let old: Vec<String> = (1..=40).map(|i| format!("entry {i} of the list")).collect();
    let mut new = old.clone();
    new[20] = "entry twenty-one, reworded".to_string();
    if more {
        new[30] = "entry thirty-one, reworded".to_string();
    }
    (old.join("\n") + "\n", new.join("\n") + "\n")
}

mod checks_and_counts;
mod cjk_words;
mod commands;
mod completion;
mod diff_and_git;
mod drafts_and_sessions;
mod files_and_buffers;
mod folding;
mod ghost_text;
mod ime_and_ruby;
mod insert;
mod key_hints;
mod keymap_and_bindings;
mod links_and_wiki;
mod lsp_and_docs;
mod motions;
mod operators_and_visual;
mod outline_and_headings;
mod page_and_view;
mod preview;
mod registers_and_macros;
mod search;
mod selections;
mod sidebar_and_pickers;
mod substitute;
mod surround_and_objects;
mod tables_delimited;
mod tables_grid;
mod tables_markdown;
mod templates;
mod typst;
mod undo_marks_and_jumps;
mod windows_and_tabs;
