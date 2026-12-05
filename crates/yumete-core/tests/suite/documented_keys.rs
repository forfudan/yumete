//! **What the documents teach has to be what the editor has.**
//!
//! §5.2.2 found twelve faults in one night and eight of them were a name that
//! exists twice: a command taught in the manual and in the lesson and
//! implemented in neither (`t20,20g`), a key that had moved and left its old
//! spelling behind in prose (`t o`, `t f`), an argument the built-in help
//! offered that its command refuses. None of them could be found by reading the
//! code, because the code was right — the *other* copy of the name was wrong.
//!
//! So the documents are read here as if they were source. Every `` `:命令` ``
//! the manual or the lesson prints is walked down the real command table by the
//! parser's own rule, and every `` `空格 x` ``, `` `t o` ``, `` `gd` `` is
//! looked up in the union of the menus that key actually draws. A document that
//! teaches something the editor does not have fails the build, and it fails
//! naming the word.

use yumete_core::command;
use yumete_core::editor::Editor;

use crate::site;

/// The documents this net is cast over: the site's pages and the lesson.
///
/// The Chinese pages are not read until they are written; the site keeps
/// their directories empty.
fn documents() -> Vec<(String, String)> {
    let mut out = site::pages();
    out.push(("tutor.rs".into(), yumete_core::tutor::LESSON.to_string()));
    out.push((
        "tutor.rs (English)".into(),
        yumete_core::tutor::LESSON_EN.to_string(),
    ));
    out
}

/// Every run between backticks, with the line it stands on.
fn quoted(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    // Which cells of a table row are this editor's own answer. `None` outside
    // a table that names another editor — see [`ours_cells`].
    let mut ours: Option<std::ops::Range<usize>> = None;
    for (n, line) in text.lines().enumerate() {
        let row = line.trim_start().starts_with('|');
        if !row {
            ours = None;
        } else if ours.is_none() {
            ours = ours_cells(line);
        }
        let held;
        let mut rest = match (row, &ours) {
            (true, Some(cells)) => {
                held = line
                    .split('|')
                    .skip(cells.start)
                    .take(cells.len())
                    .collect::<Vec<_>>()
                    .join("|");
                held.as_str()
            }
            _ => line,
        };
        while let Some(open) = rest.find('`') {
            let after = &rest[open + 1..];
            match after.find('`') {
                Some(close) => {
                    out.push((n + 1, after[..close].to_string()));
                    rest = &after[close + 1..];
                }
                None => break,
            }
        }
    }
    out
}

/// Which cell of a comparison row is the last one **about this editor**.
///
/// 「對照別的編輯器」 prints Helix's keys and vi's beside yumete's, and those
/// columns are exactly the keys yumete has not got — `gj`, `[p`, `(`. Reading
/// them as taught would make the manual's most useful table impossible to
/// write. So a header row that names this editor in one cell and something
/// else after it cuts the row there: everything up to and including the
/// yumete column is a promise, everything past it is somebody else's.
///
/// When another editor's column comes **before** yumete's (the site's 「Coming
/// from helix」 table: key, what helix does, what yumete does), the key column
/// holds the other editor's keys as much as ours, so only the yumete column
/// is read.
///
/// The range is of `split('|')` pieces: a row that opens with `|` has an empty
/// piece first, so a cell's piece index is one more than its place.
fn ours_cells(header: &str) -> Option<std::ops::Range<usize>> {
    let cells: Vec<&str> = header.split('|').collect();
    let name = |cell: &str| cell.trim().trim_matches('*').to_ascii_lowercase();
    let at = cells.iter().position(|cell| name(cell) == "yumete")?;
    let other = |cell: &&str| {
        matches!(
            name(cell).as_str(),
            "helix" | "vim" | "vi" | "nvim" | "neovim"
        )
    };
    match cells[..at].iter().any(other) {
        true => Some(at..at + 1),
        false => (cells.len() > at + 2).then_some(0..at + 1),
    }
}

/// The shape of a name this table can be asked about: lower-case ASCII, and a
/// `!` only at the end.
///
/// It is a **filter on the documents, not on the editor** — which is only
/// honest as long as no command is spelled any other way, and the next test
/// holds that. What it skips is the manual's own 「舊名 → 新名」 column
/// (`:ruby-on`, `:clipboard-yank`) and the line that says 「沒有 `:Q`」: names
/// printed in order to say they are *gone*, which are exactly the names this
/// test must not demand.
fn is_a_name(word: &str) -> bool {
    let word = word.strip_suffix('!').unwrap_or(word);
    // A hyphen is part of a name, not a break in one: it joins two coordinate
    // verbs (`:write-quit` — write *and* quit), where a space would have meant
    // 「a kind of write」 and would have collided with the path `:write` takes.
    !word.is_empty()
        && word.starts_with(|c: char| c.is_ascii_lowercase())
        && word
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[test]
fn no_command_is_spelled_outside_the_shape_the_documents_are_filtered_by() {
    for entry in command::COMMANDS {
        // `!command` and `s/pat/rep/` are the two the parser reaches before the
        // table — the shell escape and the substitution — and neither is looked
        // up by name.
        if entry.name == "!command" || entry.name.starts_with("s/") {
            continue;
        }
        assert!(is_a_name(entry.name), "`:{}` would be skipped", entry.name);
        for alias in entry.aliases {
            assert!(is_a_name(alias), "`:{alias}` would be skipped");
        }
    }
}

/// Names the documents print **in order to say they do not work**.
///
/// A manual that explains 「`:re` 同時是三個命令的前綴，所以它報不認識」 is
/// doing its job, and a test that demanded `:re` exist would be reading it
/// backwards. The list is short and it is checked from the other side by
/// [`each_name_the_documents_disown_really_is_missing`]: put a real command in
/// here and that test fails, so this cannot become the place a stale name goes
/// to hide.
const DISOWNED: &[&str] = &[
    // Ambiguous prefixes: `recover`, `redo`, `render` — the manual's own
    // example of 「兩個都不選」.
    ":re",
    // Ambiguous one level down, and printed for the same reason:
    // `annotation` and `autocompletion` both begin with `a`.
    ":yume-a",
    // §「沒有了」 — the names deleted when a group was made, printed beside the
    // spelling that replaced each of them. 舊名字直接刪掉 is the philosophy the
    // table is there to state, so every one of these has to stay missing.
    // #419: the search panel took its job, and the manual names it so that a
    // reader who knew it is told where the job went. Warning: `:replace` is **not**
    // here: that name is a command, with a different meaning, as `:search`
    // is — a signpost may only point away from a word nobody can type.
    // Warning: **nor is `:grep`**, an alias of `:search`, for the same reason.
    ":scheme",
    ":chaifen",
    ":cf",
    // **反過來的一次**：`:layout vertical` 是被**拆開**的那一個，
    // 兩個方向各自成了一條命令。拆開的理由在手冊 §6：`:vertical-keys` 一加，
    // `vertical` 成了它的唯一前綴，打 `:vertical` 的人會靜靜地撥到 hjkl 那個設
    // 置上去；把兩個方向定成命令，就是把那個詞佔住。
    ":layout vertical",
    ":layout horizontal",
    // vim's, named on the 「Coming from vim」 page to say they are not here.
    ":g",
    ":tabnew",
    // 連那個不帶參數的互換也一併沒了：「沒有人想互換，想的是轉成竪排」。
    ":layout",
    ":lay",
    // Warning: **`:vertical` 是命令**，和 `:grep` 一樣不在這張單子上：有了
    // `:vertical-keys`，`vertical` 就是它的唯一前綴，不是命令的話，一個想轉頁
    // 的人打 `:vertical` 會靜靜地撥到 `hjkl` 那個設置上。
    ":nowrap",
    ":markup",
    ":wysiwyg",
    ":source",
    // Hyphenated spellings the fold retired. They read as names now that a
    // hyphen is part of one (`:write-quit`), so they have to be listed as
    // gone rather than silently skipped for their shape.
    //
    // `:clipboard-yank` is not here (#368): a hyphen is how a command is
    // spelled.
    ":ruby-on",
    ":ruby-off",
    ":render-ruby-html",
    // The parents the flattening dissolved (#368): the CHANGELOG prints them
    // as the tables of the day they were made, and they are names now only in
    // the sense that `:view-wrap` begins with one.
    ":view",
    // Warning: `:clipboard` 不在這張單子上：它是**粘貼選單**，`空格 "` 開的
    // 那一扇。和上面 `:clipboard-yank` 那一條同一回事。
    ":buffers",
    ":ls",
    ":cy",
    ":cp",
    // The fold: 21 names that moved under a parent. Same rule — the old
    // spelling is gone, and §「沒有了」 prints it beside the new one.
    ":wrap",
    ":dense",
    // …and the leaf itself went a second time: `:view-margin`
    // asks the question it only half answered.
    ":view-dense",
    ":bands",
    ":sentence",
    ":hanging",
    ":numbers",
    ":typewriter",
    ":focus",
    ":meter",
    ":note",
    ":hud",
    ":progress",
    ":prog",
    ":target",
    ":wall",
    ":saveas",
    ":sav",
    ":row",
    ":conflicts",
    ":appearance",
    // A spelling the manual prints to explain why the fold renamed the child:
    // 「`:view note` 更糟」.
    //
    // Warning: **`:table search` is not on this list** and it is not an
    // oversight. `:table` makes a table and its argument is 行×欄 — free
    // text as far as [`command::names_something`] can see, so that walk
    // answers 「it names something」 for any word after it. The editor still
    // refuses `:table search` (`search` is not a number), but the refusal is
    // `build`'s and this test does not run `build`. The manual's sentence
    // about how the name reads is unaffected.
    ":view note",
    // The same kind of sentence, about the other half of the hyphen rule:
    // 「`:write all` can only guess between a sub-command and a file named
    // `all`」. Since #225 it does not guess at all, and the manual explains
    // why.
    ":write all",
];

#[test]
fn each_name_the_documents_disown_really_is_missing() {
    for line in DISOWNED {
        assert!(
            command::names_something(line).is_err(),
            "`{line}` is a command the editor has — it does not belong on the list \
             of names the documents print to say they are gone"
        );
    }
}

#[test]
fn every_command_the_documents_print_is_a_command_the_editor_has() {
    let mut asked = 0;
    let mut wrong = Vec::new();
    for (doc, text) in documents() {
        for (line, quote) in quoted(&text) {
            let Some(rest) = quote.strip_prefix(':') else {
                continue;
            };
            let mut words = rest.split_whitespace();
            let Some(head) = words.next() else { continue };
            // `:view-` is a family being named, not a command (`:view- +17`
            // is how the list folds one).
            if !is_a_name(head) || head.ends_with('-') || DISOWNED.contains(&quote.as_str()) {
                continue;
            }
            // The words below the head are checked only as far as they are
            // written out. `:ruby-render full/off`, `:view-wrap-width 24`, `:e 第三章.md` and
            // `:run <名字>` all say「一個什麼」rather than naming one, and a
            // placeholder is not a word this table could ever know.
            let mut line_to_ask = String::from(head);
            for word in words {
                if !is_a_name(word) {
                    break;
                }
                line_to_ask.push(' ');
                line_to_ask.push_str(word);
            }
            asked += 1;
            if let Err(word) = command::names_something(&line_to_ask) {
                wrong.push(format!(
                    "  {doc}:{line} teaches `{quote}`, and `{word}` is not a word it has"
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} command(s) the editor has not got:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(
        asked > 400,
        "only {asked} commands read out of the documents"
    );
}

/// A leader and the key that follows it, as the documents write the pair.
///
/// Two spellings, because both are in the documents and both are how a reader
/// says it out loud: `` `空格 f` `` and `` `t o` `` with the space, `` `gd` ``
/// and `` `mi` `` without it. Nothing longer is read — `t1a2d8as` names three
/// columns and `mi「` names a bracket, and neither is this table's vocabulary.
fn leader_and_key(quote: &str) -> Option<(char, String)> {
    let mut words = quote.split_whitespace();
    let (Some(head), rest, None) = (words.next(), words.next(), words.next()) else {
        return None;
    };
    if let Some(key) = rest {
        // `空格` is two characters and one key, and so is `Space`.
        let lead = match head {
            "空格" | "Space" => '空',
            one => one.chars().next().filter(|_| one.chars().count() == 1)?,
        };
        // Warning: **Two levels, since the table group moved**.
        // `空格 t/` is three presses — the 空 menu's `t`, then the table
        // menu's `/` — and `空格 t2-10/` puts a column range between them.
        // Asking only about the first key would stop checking the forty keys
        // the table group has, so when the first key is itself a leader the
        // question moves down a level.
        //
        // Warning: **A count stops the descent.** `空格 t1,5,9s` names three columns
        // and the menu spells that key `1s`, not `s` — pressing a bare `s`
        // there really does nothing, which is what `t s` is doing in
        // [`DISOWNED_KEYS`]. So a spelling with arithmetic in it is checked
        // one level up only: this table's vocabulary is keys, not columns.
        // **`空格 空格` 是「按兩下空格」**。手冊照人讀得懂的寫法寫；
        // 編輯器那張表裏它是 `' '`，所以這裏把那兩個漢字折回那一個字符。寫成
        // `空格 ␣` 也對得上，可那一行是給人看的。
        if lead == '空' && matches!(key, "空格" | "Space" | "␣") {
            return Some((lead, " ".to_string()));
        }
        // 同上，退格那一個：手冊寫 `空格 退格`，表裏它是那個控制字符。
        if lead == '空' && matches!(key, "退格" | "Backspace" | "⌫") {
            return Some((lead, "\u{8}".to_string()));
        }
        // An arrow after a group key (`g Down`) is a key off the menu, which
        // the generated reference lists and the menu does not offer; it is
        // not `g` then `D`.
        if matches!(key, "Up" | "Down" | "Left" | "Right") {
            return None;
        }
        // `A-c` and `C-x` are one key with a modifier (`Space A-c`), not `A`
        // then `-c`.
        if key.chars().count() == 3 && (key.starts_with("A-") || key.starts_with("C-")) {
            return Some((lead, key.to_string()));
        }
        let mut key = key.chars();
        let first = key.next()?;
        let rest: String = key.collect();
        let arithmetic = rest.starts_with(|c: char| c.is_ascii_digit());
        if lead == '空' && !arithmetic && Editor::keys_after(first).is_some() {
            if let Some(deeper) = rest.chars().next() {
                return Some((first, deeper.to_string()));
            }
        }
        return Some((lead, first.to_string()));
    }
    // Both halves ASCII: `空格` on its own is two 漢字 and one key, and read
    // as a pair it asks the 空 menu for 「格」.
    let mut chars = head.chars();
    let (Some(lead), Some(key), None) = (chars.next(), chars.next(), chars.next()) else {
        return None;
    };
    (lead.is_ascii() && key.is_ascii()).then(|| (lead, key.to_string()))
}

/// Two-letter words that are **not** key sequences at all.
///
/// `md` is a file suffix and `:markdown`'s alias, `tw` is OpenCC's 臺灣正體 in
/// the `:convert` table, and `[]` and `[^` are Markdown being shown — the
/// second one is how a footnote reference opens (#418), not `[` followed by
/// `^`. Nothing can be concluded from these in either direction — `m d` happens
/// to be a real sequence and `t w` is one too — so they are dropped before the
/// question is asked rather than answered.
// Warning: `[^` and `[[` are **characters typed into the page**, not keys pressed in
// Normal: they open a completion panel in Insert (#418 二、三), and `[` is also
// a real leader (`[c`), so without this the two would be read as one.
// Warning: `go` is a **fence tag**, not a key: the language table prints ```` ```go ```` beside `rust` and `py`, and
// `g` really is a leader — so without this the manual teaching Go reads as the
// `g` menu offering `o`. The other two-letter tags (`py`, `js`, `rs`, `js`) are
// safe only because their first letter is not a leader; this one is not.
// Warning: `[ ]` 與 `[x]` 是**一個沒勾上/勾上了的方框的畫像**，不是按鍵——搜索面板與
// 設置面板（#421）滿頁都是它。`[]` 也在這張單子上，否則中間那一格空白讓它讀成
// 「`[` 選單裏的 `]`」，同一個東西的兩種寫法一個過一個不過。
// `](` is **the middle of a Markdown link**, where a path is completed,
// not `]` followed by `(`. `[@` opens a citation,
// typed into the page as `[^` is. `]]` closes a `[[wiki link]]`.
const NOT_A_SEQUENCE: &[&str] = &[
    "md", "tw", "go", "[]", "[ ]", "[x]", "[^", "[[", "]]", "](", "[@",
];

/// Sequences the documents print **in order to say the editor has not got them**.
///
/// `t s` is printed to say 「光按 `t s` 什麼都不會發生」: the sort is real, but
/// it must be told a column first, which is why the menu spells it `1s` and not
/// `s`. Checked from the other side by
/// [`each_key_the_documents_disown_really_is_missing`], so this cannot become
/// the place a stale key goes to hide.
///
/// Warning: **a key that works must not stand on this list**, and the test on the
/// other side says so the moment one is bound (`gt`/`gc`/`gb` work, through
/// `Editor::screen_line`).
///
/// `Space .` is helix's spelling of `Space E`, named on the 「Coming from
/// helix」 page to say so.
const DISOWNED_KEYS: &[&str] = &["t s", "Space ."];

/// **Pages about keys a reader binds themselves**: the
/// 「Coming from LazyVim」 page teaches the keys its own config adds, which
/// the editor does not have until it is pasted. That config is held to the
/// editor by `yumete-tui/tests/lazyvim_page.rs`.
const YOUR_OWN_KEYS: &[&str] = &["src/from/lazyvim.md"];

/// **Keys the vim keymap has and the `g` menu does not list yet**: `gi`
/// works, and its row in the menu waits for its Chinese label.
/// Take it off this list in the commit that adds the row.
const NOT_IN_A_MENU_YET: &[&str] = &[];

/// **Keys of a preview window's own table** (`[keys.preview]`, its `g`
/// group): the generated table lists them, and the text's `g` menu, which
/// this test asks, has no `T`.
const A_PREVIEWS_OWN: &[&str] = &["gT"];

#[test]
fn every_key_sequence_the_documents_print_is_one_the_editor_offers() {
    let mut asked = 0;
    let mut wrong = Vec::new();
    for (doc, text) in documents() {
        // Forward slashes on every system: on Windows the path comes
        // with backslashes.
        if YOUR_OWN_KEYS
            .iter()
            .any(|page| doc.replace('\\', "/").ends_with(page))
        {
            continue;
        }
        for (line, quote) in quoted(&text) {
            if NOT_A_SEQUENCE.contains(&quote.as_str())
                || DISOWNED_KEYS.contains(&quote.as_str())
                || NOT_IN_A_MENU_YET.contains(&quote.as_str())
                || A_PREVIEWS_OWN.contains(&quote.as_str())
            {
                continue;
            }
            let Some((lead, key)) = leader_and_key(&quote) else {
                continue;
            };
            // A leader with no list is one that takes any character — `f`, `r`,
            // `"`, `M` — and every two-letter word in the manual would be one
            // of those if this did not stop here.
            let Some(offers) = Editor::keys_after(lead) else {
                continue;
            };
            // A vim motion after an operator (`dgE`) is not in the `g` menu;
            // vim's own motion table answers for it.
            let a_vim_motion =
                yumete_core::vim::step_for(&quote, yumete_core::motion::Grain::Word, None)
                    .is_some();
            if !offers.contains(&key) && !a_vim_motion {
                wrong.push(format!(
                    "  {doc}:{line} teaches `{quote}`, and the {lead} menu does not offer `{key}`"
                ));
            }
            asked += 1;
        }
    }
    assert!(
        wrong.is_empty(),
        "{} key(s) the editor does not offer:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(
        asked >= 150,
        "only {asked} key sequences read out of the documents"
    );
}

#[test]
fn each_key_the_documents_disown_really_is_missing() {
    for quote in DISOWNED_KEYS {
        let Some((lead, key)) = leader_and_key(quote) else {
            continue;
        };
        let Some(offers) = Editor::keys_after(lead) else {
            continue;
        };
        assert!(
            !offers.contains(&key),
            "`{quote}` is a key sequence the editor offers — it does not belong on \
             the list of pairs that only look like one"
        );
    }
}

/// **The cut takes the other editors and nothing else** (the 對照 table).
///
/// A scanner that quietly stopped reading too early would turn every test in
/// this file green by reading nothing, which is the one failure they cannot
/// report themselves. So: the yumete column is still read, the columns past it
/// are not, and an ordinary table — one that does not name another editor
/// beside this one — is read whole.
#[test]
fn the_comparison_table_hides_the_other_editors_and_no_more() {
    let doc = "| 做什麼 | yumete | Helix | vi |\n\
               | --- | --- | --- | --- |\n\
               | 一行 | `j` `k` | 同 | `gj` `gk` |\n\
               \n\
               | 鍵 | 做什麼 |\n\
               | --- | --- |\n\
               | `gj` | 隔壁的 |\n";
    let said: Vec<String> = quoted(doc).into_iter().map(|(_, q)| q).collect();
    assert!(
        said.contains(&"j".to_string()),
        "our column is read: {said:?}"
    );
    assert_eq!(
        said.iter().filter(|q| *q == "gj").count(),
        1,
        "vi's `gj` is dropped and the ordinary table's is kept: {said:?}"
    );
    assert_eq!(
        said.iter().filter(|q| *q == "gk").count(),
        0,
        "nothing from past the yumete column: {said:?}"
    );

    let doc = "| Key | helix | yumete |\n\
               | --- | --- | --- |\n\
               | `gy` | type definition | not bound |\n\
               | `H` | not bound | previous sentence, `L` the next |\n";
    let said: Vec<String> = quoted(doc).into_iter().map(|(_, q)| q).collect();
    assert_eq!(
        said,
        ["L"],
        "with helix before it, only the yumete column is read"
    );
}

/// **And every key the `空格` menu offers is a key the manual teaches.**
///
/// The tests above read the documents and ask the editor. This one asks in the
/// other direction, which is how #397 got in: `空格 P` was added to the menu
/// and the manual's 空格選單 table never heard about it, so the table quietly
/// became a subset of a list it presents as complete.
///
/// Only this menu is read backwards. The 字形組 spells its keys with doubled
/// backticks (`` `l ``) and `t1s` is written without the space, so the scanner
/// above cannot see either — demanding them from the other menus would fail on
/// how a key is spelled rather than on whether it is taught.
#[test]
fn every_key_the_space_menu_offers_is_taught_in_the_manual() {
    let taught: Vec<String> = documents()
        .iter()
        .flat_map(|(_, text)| quoted(text))
        .filter_map(|(_, quote)| leader_and_key(&quote))
        .filter(|(lead, _)| *lead == '空')
        .map(|(_, key)| key)
        .collect();
    for key in Editor::keys_after(' ').expect("the space menu") {
        assert!(
            taught.contains(&key),
            "the menu offers `空格 {key}` and the site never says so"
        );
    }
}
