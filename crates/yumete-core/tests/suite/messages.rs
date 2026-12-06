//! Every tag the editor says has an entry in `messages/*.toml`, and nothing else
//! does.
//!
//! **Both halves matter, and for opposite reasons.** A tag with no entry is
//! said as itself: the status line reads `readonly.refuzed` instead of a
//! sentence — visibly wrong, but only to whoever happens to hit that condition,
//! which for a message about a rare failure may be nobody for months. An entry
//! no tag names is the other way round: it looks perfectly well from inside the
//! file, and is dead weight a translator spends time on. Neither can be seen by
//! reading either the code or the table on its own, so this reads both.
//!
//! There is a third check here that is older than the tags and unaffected by
//! them: **a Chinese sentence built at a call site and handed to a message as
//! an argument** stays Chinese in an English session, so the line reads
//! 「table: 6 columns, 照首行（已轉橫排）」. The template switches language and
//! the value does not.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// The workspace root, from this crate's manifest.
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/yumete-core is two below the root")
        .to_path_buf()
}

/// Every messages file: its name without `.toml`, and what it says.
fn message_files() -> Vec<(String, String)> {
    let dir = root().join("crates/yumete-core/messages");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .expect("crates/yumete-core/messages")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .map(|p| {
            let stem = p
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            (stem, std::fs::read_to_string(&p).expect("a messages file"))
        })
        .collect();
    out.sort();
    out
}

/// All of them, one after another.
fn all_messages() -> String {
    message_files()
        .into_iter()
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every file that says anything: **every `.rs` under `crates/*/src/`**.
///
/// Not a list of paths, which is exactly the wrong shape for this: moving
/// tags into a new module would make this test report them as 「in the table,
/// said by nothing」 — the entries fine, the *list* stale, and the way that
/// reads is 「delete these messages」. A walk cannot go stale.
///
/// A file whose name is `tests.rs` is skipped whole, and so is a directory
/// named `tests` (a test module split into one file per topic, such as
/// `editor/tests/`); an inline `#[cfg(test)] mod tests` is cut off by
/// [`source`]: a tag a test makes up is an example, not something the editor
/// says.
fn speakers() -> Vec<String> {
    fn walk(dir: &std::path::Path, into: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "tests") {
                    walk(&path, into);
                }
            } else if path.extension().is_some_and(|e| e == "rs")
                && path.file_name().is_some_and(|n| n != "tests.rs")
            {
                into.push(path);
            }
        }
    }
    let root = root();
    let mut found = Vec::new();
    for crate_dir in std::fs::read_dir(root.join("crates"))
        .expect("crates/")
        .flatten()
    {
        walk(&crate_dir.path().join("src"), &mut found);
    }
    assert!(found.len() > 5, "the walk found almost nothing: {found:?}");
    found.sort();
    found
        .into_iter()
        .map(|p| {
            p.strip_prefix(&root)
                .expect("under the root")
                .display()
                .to_string()
        })
        .collect()
}

/// A source file as this test reads it: **no tests, and no comments**.
///
/// Two cuts, and each one is a place the openers below would otherwise find a
/// tag nobody says.
///
/// **Tests** go at the first `#[cfg(test)]` **in column zero**, not at
/// `#[cfg(test)] mod tests`: `yumete-config` calls one of its two test modules
/// `runner_tests`, and a tag invented inside it is an example exactly like one
/// from a module that took the usual name. The column matters — `editor.rs`
/// carries three `#[cfg(test)]` helper *methods* inside `impl Editor`, and
/// cutting at the first of those would drop most of the file and report every
/// message it says as unused.
///
/// **Comments** go because one of the openers is `", "`, which is how a key
/// table declares 「the key, and what it does」 — and is also how a doc comment
/// writes `["a.csv", "b.csv"]`. The editor says none of its comments, so
/// dropping them costs nothing and stops the heuristic from reading prose.
fn source(relative: &str) -> String {
    let text = std::fs::read_to_string(root().join(relative))
        .unwrap_or_else(|e| panic!("{relative}: {e}"));
    // Warning: **末尾那個測試模組，不是任何一個 `#[cfg(test)]`。** 判準若是第一個
    // `#[cfg(test)]`，一個只給測試用的小函數擺在檔案中間，就把它**後面所有的
    // `say!` 從這張網裏抹掉**——測試轉而報「messages.toml 裏有幾則沒人說」，
    // 而那幾則明明在下面說着。
    //
    // Warning: **模組的名字不限**：`yumete-config` 有兩個（`runner_tests` 與 `tests`），
    // 而釘死 `mod tests` 會把前一個整段當成生產代碼掃進來，於是 `r.argv("x.md")`
    // 裏那個 `x.md` 被讀成一個沒有條目的標籤。
    //
    // Warning: **帶身子的那個模組**：`#[cfg(test)] mod user_words_tests;` 只是宣告
    // 一個別的檔（`yumete-ime` 的第二十幾行），切在那裏就把整個 `lib.rs` 丟了。
    let opener = "\n#[cfg(test)]\nmod ";
    let body = text.match_indices(opener).map(|(at, _)| at).find(|&at| {
        let line = text[at + opener.len()..].lines().next().unwrap_or("");
        line.trim_end().ends_with('{')
    });
    let text = match body {
        Some(at) => &text[..at],
        None => &text[..],
    };
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every plain string literal in `text`, escapes left as written.
fn quoted(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    // A quote as a character (`'"'`, `'\\"'`) is not the start of a string.
    let text = text.replace("'\\\"'", "' '").replace("'\"'", "' '");
    let mut rest = text.as_str();
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let mut end = None;
        let mut escaped = false;
        for (i, c) in after.char_indices() {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => {
                    end = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let Some(end) = end else { break };
        out.insert(after[..end].to_string());
        rest = &after[end + 1..];
    }
    out
}

/// Every string literal `opener` is applied to, in `text`.
fn literals(text: &str, opener: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut at = 0;
    while let Some(found) = text[at..].find(opener) {
        let mut i = at + found + opener.len();
        // Whitespace and newlines between the opener and its literal: a call
        // with several arguments is written across lines.
        while text[i..].starts_with([' ', '\n', '\r', '\t']) {
            i += 1;
        }
        at = i;
        if !text[i..].starts_with('"') {
            continue;
        }
        let mut literal = String::new();
        let mut chars = text[i + 1..].chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    literal.push('\\');
                    if let Some(n) = chars.next() {
                        literal.push(n);
                    }
                }
                '"' => break,
                _ => literal.push(c),
            }
        }
        out.insert(literal);
    }
    out
}

/// The literal written right after an enum variant and a comma
/// (`NormalCmd::Foo, "the.tag"`), for a table whose rows name the command
/// first and the line it says second.
fn after_a_variant(text: &str, prefix: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for piece in text.split(prefix).skip(1) {
        // …or after the last variant of a list (`&[NormalCmd::Foo]], "…"`).
        let rest = piece.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
        let rest = rest.trim_start_matches(|c: char| c == ']' || c.is_whitespace());
        let Some(rest) = rest.strip_prefix(',') else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('"') else {
            continue;
        };
        if let Some(end) = rest.find('"') {
            out.insert(rest[..end].to_string());
        }
    }
    out
}

/// Whether a literal is shaped like a tag.
///
/// The openers this scans are not used *only* for messages — `help:` is also a
/// struct field somewhere, `('c', "…")` is also `replace('|', "\\|")` — so the
/// shape is what tells a tag from a passer-by. It is deliberately strict: a
/// leftover Chinese sentence at one of these openers is not tag-shaped, and
/// falls out here rather than being reported as a missing entry.
fn is_tag(literal: &str) -> bool {
    // A tag is `group.what-it-says`, so it never opens with the dot — which is
    // what tells it from a file suffix (`.docx`, `.epub`), the one other thing
    // written as the second half of a pair of strings.
    !literal.starts_with('.')
        && literal.contains('.')
        && literal
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

/// Every tag the editor says, and where it says it.
fn said() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for file in &speakers() {
        let text = source(file);
        let mut tags = literals(&text, "say!(");
        // A command's `help` is a tag too: the `:` menu translates it as it
        // draws it. So is the label beside a key in a key table: the last
        // string of a group's row (`ch('c', "comment_line", "…")` in
        // `groups.rs`), and the second of a pair (`("g", "…")`) in the few
        // tables of waiting keys that sit beside them.
        tags.extend(literals(&text, "help:"));
        // A key group's menu title, and the line it says when a key it does
        // not have is pressed (`groups.rs`).
        tags.extend(literals(&text, "title:"));
        tags.extend(literals(&text, "SayKeys("));
        // **那張設置表的名字與說明也是標籤**（`yumete-config/src/settings_ui.rs`）。
        // Warning: 它們是**結構體字段**，不經過 `say!`——面板畫的時候纔翻譯。所以這張網
        // 不多開這兩個口子的話，一張三十個標籤的表可以一條條目都沒有而全樹皆綠，
        // 而面板上會逐行寫着 `settings.editor.zong-length` 這樣的東西。
        tags.extend(literals(&text, "label:"));
        tags.extend(literals(&text, "hint:"));
        // `Kind::Count { zero: Some("settings.zero.off") }` —— `0` 另有意思時說的
        // 那一句。開口寫足 `zero: Some(` 而不是光一個 `Some(`：後者會把全樹每一個
        // `Some("…")` 都掃進來，而那裏面躺着檔名、擴展名、命令名。
        tags.extend(literals(&text, "zero: Some("));
        // 同一行的 `off: Some("settings.below-zero.never")`：負數那一檔說的那一句。
        tags.extend(literals(&text, "off: Some("));
        // `Described { word: Some("cmd.substitute.flags") }` —— 命令的說明之外那一行。
        // 同上一條，開口寫足 `word: Some(` 而不是光一個 `Some(`。
        tags.extend(literals(&text, "word: Some("));
        // `Wants::Said("cmd.takes.sort")` —— 拒收一個參數時，說它收什麼的那一句。
        tags.extend(literals(&text, "Wants::Said("));
        // A parameter's placeholder (`Param::Free("cmd.arg.line")`, the `or:` of
        // a `Param::WordsOr`), said through `command::placeholder` wherever it
        // is shown.
        tags.extend(literals(&text, "Param::Free("));
        tags.extend(literals(&text, "or: "));
        tags.extend(literals(&text, "placeholder("));
        // A generated page's own words (`yumete/src/docgen.rs`): a heading,
        // and the first column of a header row (the others follow `", `).
        tags.extend(literals(&text, "word("));
        tags.extend(literals(&text, "header(&["));
        // A place's command and its description (`place("action.confirm",
        // PlaceCmd::Confirm)` in `yumete-cjk/src/actions.rs`).
        tags.extend(literals(&text, "place("));
        // A Normal command's (`normal("action.move-char-left", NormalCmd::…)`).
        tags.extend(literals(&text, "normal("));
        // A group row's line, after the command it runs
        // (`ch('N', NormalCmd::DictionaryPanel, "hint.space.dictionary-panel")`).
        tags.extend(after_a_variant(&text, "NormalCmd::"));
        tags.extend(literals(&text, "', "));
        tags.extend(literals(&text, "\", "));
        // `Err("table.no-further")` —— a pure function hands back the tag,
        // and the editor says it (`mdtable.rs`).
        tags.extend(literals(&text, "Err("));
        // A tag a `match` arm hands back (`Panel::tag`, `Info::tag` in
        // `sidebar.rs`): the panels' names lost their last other mention when
        // `:sidebar <panel>` became one command a panel.
        // Only labels: a match arm hands back file names and key names too.
        tags.extend(
            literals(&text, "=> ")
                .into_iter()
                .filter(|t| t.starts_with("label.")),
        );
        // A row name the character lookup hands back (`yumete-ime`'s
        // `glosses`): that crate has no message table, so the tag rides along
        // as the first of a pair and the panel says it as it draws.
        let lookup = |t: &String| t.starts_with("ime.lookup.");
        tags.extend(literals(&text, "(").into_iter().filter(lookup));
        tags.extend(literals(&text, "=> ").into_iter().filter(lookup));
        for tag in tags.into_iter().filter(|t| is_tag(t)) {
            out.entry(tag).or_insert_with(|| file.to_string());
        }
    }
    out
}

/// One entry of the table, as written.
#[derive(Default)]
struct Entry {
    note: bool,
    /// Simplified is what every message is written in; the
    /// Traditional is made from it at build time unless written by hand.
    zhs: bool,
    /// The words a reader might look the entry up by but never sees (#224):
    /// the other script's spelling, the manual's word, the English name.
    find: String,
}

/// The table: tag → what was written under it.
fn table() -> BTreeMap<String, Entry> {
    let text = all_messages();
    let unquote = |v: &str| Some(v.trim().strip_prefix('"')?.strip_suffix('"')?.to_string());
    let mut out = BTreeMap::new();
    let mut note = false;
    let mut key: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if line == "[[message]]" {
            (note, key) = (false, None);
        } else if line.starts_with('#') && key.is_none() {
            note = line.len() > 1;
        } else if let Some(rest) = line.strip_prefix("key = ") {
            if let Some(k) = unquote(rest) {
                out.insert(
                    k.clone(),
                    Entry {
                        note,
                        zhs: false,
                        find: String::new(),
                    },
                );
                key = Some(k);
            }
        } else if let Some(rest) = line
            .strip_prefix("zhs = ")
            .or_else(|| line.strip_prefix("sc = "))
        {
            if let Some(entry) = key.as_ref().and_then(|k| out.get_mut(k)) {
                entry.zhs = unquote(rest).is_some_and(|v| !v.is_empty());
            }
        } else if let Some(rest) = line.strip_prefix("find = ") {
            if let Some(entry) = key.as_ref().and_then(|k| out.get_mut(k)) {
                entry.find = unquote(rest).unwrap_or_default();
            }
        }
    }
    out
}

#[test]
fn every_tag_the_editor_says_has_an_entry() {
    let (said, table) = (said(), table());
    let missing: Vec<String> = said
        .iter()
        .filter(|(tag, _)| !table.contains_key(*tag))
        .map(|(tag, file)| format!("  {tag}  ({file})"))
        .collect();
    assert!(
        missing.is_empty(),
        "said but not in messages/ — the editor will say the tag itself:\n{}",
        missing.join("\n")
    );
}

#[test]
fn the_table_holds_no_entry_the_editor_never_says() {
    let (said, table) = (said(), table());
    // This direction asks only whether anything names the tag, so a tag
    // written as a literal anywhere in the code counts, wherever it stands
    // in the call: the openers above read where a tag is *said*, and a row
    // written one argument to a line puts some tags where they look.
    let named: BTreeSet<String> = speakers()
        .iter()
        .flat_map(|file| quoted(&source(file)))
        .collect();
    let stale: Vec<&String> = table
        .keys()
        .filter(|k| !said.contains_key(*k) && !named.contains(*k))
        .collect();
    assert!(
        stale.is_empty(),
        "in messages/ but said by nothing — a renamed or deleted tag, and \
         work for whoever translates it next:\n{}",
        stale
            .iter()
            .map(|m| format!("  {m}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn every_entry_says_when_it_is_said_and_has_its_simplified() {
    let table = table();
    let bad: Vec<String> = table
        .iter()
        .filter(|(_, e)| !e.note || !e.zhs)
        .map(|(k, e)| match e.zhs {
            false => format!("  {k}  — no zhs"),
            true => format!("  {k}  — no `#` line saying when it is said"),
        })
        .collect();
    assert!(
        bad.is_empty(),
        "an entry is a `# when it is said` line, a key, and at least `zhs`:\n{}",
        bad.join("\n")
    );
}

#[test]
fn an_escape_is_not_a_thing_this_file_understands() {
    // `messages::unquote` hands back a **slice of the file** — the strings are
    // `&'static str` cut out of the source, which is what lets the table be
    // built once with no allocation, and which means no `\t` in it is ever
    // decoded. `word.discover-line` was written `"{0}\t# {1} 次"` and wrote a
    // literal backslash-t into `.yumete/words.txt`, so every word it mined read
    // back as 「阿寧\t」 and none of them ever segmented anything. Put a real
    // tab in the file instead.
    let text = all_messages();
    let bad: Vec<String> = text
        .lines()
        .filter(|l| {
            let l = l.trim_start();
            [
                "zht = ", "zhs = ", "sc = ", "tc = ", "zh = ", "en = ", "find = ",
            ]
            .iter()
            .any(|k| l.starts_with(k))
                && l.contains('\\')
        })
        .map(|l| format!("  {}", l.trim()))
        .collect();
    assert!(
        bad.is_empty(),
        "a backslash in a value reaches the reader as a backslash:\n{}",
        bad.join("\n")
    );
}

#[test]
fn every_command_can_be_looked_up_by_a_word_it_is_not_named_with() {
    // #224: the `::` menu ranks a query against `find` as well as the
    // description, so that 折行 finds `:view-wrap` and 竖排 finds `:layout
    // vertical` — neither word appears in either description, and a reader
    // who knows only one script would otherwise search and be told nothing.
    //
    // Every command, by the tag its entry points at — not only the ones whose
    // tag is spelt `cmd.commands.`: a command described by a word list's tag
    // (`cmd.wikis.edit`, `cmd.sidebar.outline`) is a row of the `::` menu too.
    let table = table();
    let commands: BTreeSet<&str> = yumete_core::command::COMMANDS
        .iter()
        .map(|c| c.help)
        .collect();
    let bare: Vec<&String> = table
        .iter()
        .filter(|(k, e)| {
            (k.starts_with("cmd.commands.") || commands.contains(k.as_str())) && e.find.is_empty()
        })
        .map(|(k, _)| k)
        .collect();
    assert!(
        commands.iter().all(|c| table.contains_key(*c)),
        "a command's description is not in the table"
    );
    assert!(
        bare.is_empty(),
        "a command with no `find` line can only be found by its own name:\n{}",
        bare.iter()
            .map(|m| format!("  {m}"))
            .collect::<Vec<_>>()
            .join("\n")
    );

    // A `find` line anywhere else is never read.
    //
    // Warning: **`action.` and `cmd.`**, because `::` looks for shortcuts as
    // well as commands, and the few commands described by another tag (a
    // setting's hint) for the same reason; **`settings.`**, because the
    // settings page's search reads the line of a setting's name and of its
    // description. Everything else is dead weight: a `find` line on a status
    // message is words nobody can ever type at.
    let stray: Vec<&String> = table
        .iter()
        .filter(|(k, e)| {
            !k.starts_with("cmd.")
                && !k.starts_with("action.")
                && !k.starts_with("settings.")
                && !commands.contains(k.as_str())
                && !e.find.is_empty()
        })
        .map(|(k, _)| k)
        .collect();
    assert!(
        stray.is_empty(),
        "`find` is only searched under `cmd.`, `action.` and `settings.`, so these lines are dead:\n{}",
        stray
            .iter()
            .map(|m| format!("  {m}"))
            .collect::<Vec<_>>()
            .join("\n")
    );

    // A word written twice in one line is a slip, and weighs nothing extra.
    let twice: Vec<String> = table
        .iter()
        .filter_map(|(k, e)| {
            let words: Vec<&str> = e.find.split_whitespace().collect();
            let once: BTreeSet<&str> = words.iter().copied().collect();
            (once.len() < words.len()).then(|| format!("  {k}  — {}", e.find))
        })
        .collect();
    assert!(
        twice.is_empty(),
        "a `find` word is written twice:\n{}",
        twice.join("\n")
    );
}

#[test]
fn no_message_is_handed_a_chinese_argument() {
    // A `say!` whose arguments include a Chinese string literal produces a
    // sentence that is half translated: the template switches language and the
    // value does not.
    let mut leaks = Vec::new();
    for file in &speakers() {
        let text = source(file);
        let mut at = 0;
        while let Some(found) = text[at..].find("say!(") {
            let start = at + found;
            // The call's own parentheses.
            let mut depth = 0usize;
            let mut end = start + "say!".len();
            for (i, c) in text[end..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end += i + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let call = &text[start..end.min(text.len())];
            // Past the tag: everything after the first literal.
            if let Some(after) = call.find("\",").map(|i| &call[i + 2..]) {
                for literal in literals(&format!("x({after}"), "x(") {
                    if literal
                        .chars()
                        .any(|c| ('\u{3000}'..='\u{9fff}').contains(&c))
                    {
                        leaks.push(format!(
                            "{file}: {literal}  in  {}",
                            call.replace('\n', " ")
                        ));
                    }
                }
                // A join separator is an argument too.
                for sep in ["join(\"、\")", "join(\"；\")", "join(\"，\")"] {
                    if after.contains(sep) {
                        leaks.push(format!("{file}: {sep}"));
                    }
                }
            }
            at = end.max(start + 1);
        }
    }
    assert!(
        leaks.is_empty(),
        "a message is given a value that is Chinese whatever language it is \
         speaking — say! the value too, or split the message in two:\n{}",
        leaks.join("\n")
    );
}

#[test]
fn the_table_is_in_order() {
    // 678 entries in one file: the only way to find out whether a tag is
    // already written is to look it up, and the only way to look it up by hand
    // is for the file to be in order. It was, all the way through, until nine
    // entries went in beside the ones they were *about* rather than where the
    // alphabet puts them — `cmd.table.csv` under `cmd.table.detail` because
    // that is where the CSV work was, and the next person to add a
    // `cmd.table.c…` finds neither.
    //
    // The section rules (`# ── table ──`) are the file's own headings and stay
    // put; this asks only that the keys read in order from top to bottom, which
    // they do across the rules as well, the sections being alphabetical too.
    // Each file (one per area) is in order on its own.
    let mut out_of_order: Vec<String> = Vec::new();
    for (file, text) in message_files() {
        let keys: Vec<&str> = text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("key = \""))
            .filter_map(|l| l.strip_suffix('"'))
            .collect();
        out_of_order.extend(
            keys.windows(2)
                .filter(|pair| pair[1] < pair[0])
                .map(|pair| format!("{file}.toml: {} comes before {}", pair[1], pair[0])),
        );
    }
    assert!(
        out_of_order.is_empty(),
        "each messages file is sorted by key (python3 scripts/sort_messages.py):\n{}",
        out_of_order.join("\n")
    );
}

/// **A tag lives in the file of its prefix**: each file's
/// first line names its prefixes (`# prefixes: cmd`), and a prefix belongs
/// to one file only, so a tag is found by its name and a file stays about
/// one area.
#[test]
fn each_tag_lives_in_the_file_of_its_prefix() {
    let mut owner: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut wrong: Vec<String> = Vec::new();
    let files = message_files();
    for (file, text) in &files {
        let first = text.lines().next().unwrap_or_default();
        let prefixes = first
            .strip_prefix("# prefixes:")
            .unwrap_or_else(|| panic!("{file}.toml: first line names its prefixes"));
        for prefix in prefixes.split_whitespace() {
            if let Some(other) = owner.insert(prefix.to_string(), file.clone()) {
                wrong.push(format!(
                    "`{prefix}` is named by both {other}.toml and {file}.toml"
                ));
            }
        }
    }
    for (file, text) in &files {
        for key in text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("key = \""))
            .filter_map(|l| l.strip_suffix('"'))
        {
            let prefix = key.split('.').next().unwrap_or_default();
            match owner.get(prefix) {
                Some(home) if home == file => {}
                Some(home) => wrong.push(format!(
                    "{key} is in {file}.toml; its prefix is {home}.toml's"
                )),
                None => wrong.push(format!("{key}: no file names the prefix `{prefix}`")),
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
