//! Comparing versions: the side-by-side diff, `:diff` reports, git (the change
//! bar, blame, changed files) and merge conflicts.

use super::*;

#[test]
fn diff_reports_the_word_that_changed_and_gf_goes_to_it() {
    let dir = tmp().join(format!("yumete-diff-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ch01.txt");
    std::fs::write(&file, "第一行\n那年冬天，雪下得很早。\n第三行\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();

    // Nothing typed yet: the buffer and the file agree.
    ed.execute(":diff-report").unwrap();
    assert!(
        ed.status().contains(&say!("diff.same", "ch01.txt")),
        "{}",
        ed.status()
    );
    assert_eq!(
        ed.buffer_tabs().len(),
        1,
        "no results buffer for no changes"
    );

    // One word, in the middle of a paragraph a line diff would call wholly
    // changed.
    ed.goto_line(2);
    ed.execute(":s/很早/極早/").unwrap();
    ed.execute(":diff-report").unwrap();
    let listing = ed.current_buffer().text();
    // **兩稿並排，一行一列**：號碼照它自己那一稿算，`-`/`+` 說哪一稿，兩個記號都
    // 畫不出來。檔名不在行上——整份報告說的就是這一個檔。
    // 早 is shared, because with no dictionary loaded the words are characters.
    assert_eq!(
        listing.trim_end(),
        "2-  那年冬天，雪下得[-很-]早。\n2+  那年冬天，雪下得{+極+}早。"
    );
    // **兩列都跳得走，都跳到這一處改動現在在哪。**
    for row in [0, 1] {
        ed.show_buffer_at(1);
        ed.goto_line(row + 1);
        press(&mut ed, "gf");
        assert_eq!(
            ed.current_buffer().display_name(),
            "ch01.txt",
            "第 {row} 列"
        );
        assert_eq!(ed.cursor_line(), 1, "第 {row} 列");
    }

    std::fs::remove_dir_all(&dir).ok();
}

/// **報告的行上不寫檔名，而 `gf` 照樣跳得走**。
///
/// 一份 `git-diff` 報告說的就是那一個檔，緩衝區的名字已經寫着；行頭那個號就是
/// 去處。跨檔那幾份不受影響——`:grep` 的行頭不是數字，`gf` 落回老路。
#[test]
fn a_one_file_report_drops_the_name_and_gf_still_goes() {
    let dir = tmp().join(format!("yumete-noname-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ch01.txt");
    std::fs::write(&file, "第一行。\n她說,好。\n第三行。\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute(":check-punct").unwrap();

    let out = ed.current_buffer().text();
    assert!(out.starts_with("2: "), "行頭是號碼，不是檔名：{out}");
    assert!(!out.contains("ch01.txt"), "檔名不該在行上：{out}");
    // 跳回去還是那一行。
    press(&mut ed, "gf");
    assert_eq!(ed.current_buffer().display_name(), "ch01.txt");
    assert_eq!(ed.cursor_line(), 1);

    std::fs::remove_dir_all(&dir).ok();
}

/// **一份報告是讀的，不是寫的**。
///
/// 它不顯示任何信息面板（wiki），光標站到記號上也不展開原始標記：一個渲染好、
/// 只讀、固定、乾淨的緩衝區，用來看 diff。
#[test]
fn a_report_is_rendered_to_the_end_and_says_nothing_of_its_own() {
    let dir = tmp().join(format!("yumete-clean-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ch01.txt");
    std::fs::write(&file, "那年冬天，雪下得很早。\n第二行\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute(":s/很早/極早/").unwrap();
    ed.execute(":diff-report").unwrap();
    assert!(ed.current_buffer().is_computed(), "算出來的");
    assert!(ed.current_buffer().is_readonly(), "改不了");

    // **光標走到哪兒，藏起來的都是同一批。** 站到記號上它也不露出來。
    let hidden_at = |ed: &mut Editor, at: usize| {
        ed.set_cursor(at);
        (0..ed.current_buffer().rope().len_lines())
            .map(|line| ed.hidden_on_line(line))
            .collect::<Vec<_>>()
    };
    let first = hidden_at(&mut ed, 0);
    for at in [1, 8, 14, 20] {
        assert_eq!(hidden_at(&mut ed, at), first, "光標停在 {at} 上就露出來了");
    }

    // 即時那一格不跟着走；問出來的那一種照舊答。
    ed.set_cursor(14);
    assert_eq!(ed.info_now(), None, "報告裏不自己冒出來");
    assert!(ed.look_up_afloat("極"), "按還是按得出來");
    assert_eq!(ed.info_now(), Some(crate::sidebar::Info::Dictionary));

    std::fs::remove_dir_all(&dir).ok();
}

/// **整篇重寫也比得出來**。
///
/// diff 多的時候照樣看得見。詞流若一口氣比到底，`D` 過了 `MAX_D` 就整個投降；
/// 所以先配行，`D` 以行計。
#[test]
fn a_wholesale_rewrite_still_comes_out_as_a_diff() {
    let seg: &dyn Fn(&str) -> Vec<(usize, usize)> =
        &|line: &str| (0..line.chars().count()).map(|i| (i, i + 1)).collect();
    let old: Vec<String> = (0..120)
        .map(|i| format!("那年冬天雪下得很早第{i}行。"))
        .collect();
    let new: Vec<String> = (0..120)
        .map(|i| format!("春風又綠江南岸明月何時照第{i}行。"))
        .collect();
    let (a, b): (Vec<&str>, Vec<&str>) = (
        old.iter().map(String::as_str).collect(),
        new.iter().map(String::as_str).collect(),
    );
    // 詞流那一條會投降的那一種稿子。
    let (one, two) = (old.join("\n"), new.join("\n"));
    let (wa, wb) = (
        crate::diff::tokens(&one, seg),
        crate::diff::tokens(&two, seg),
    );
    assert!(crate::diff::script(&wa, &wb).is_none(), "逐詞比不出來");
    // 配行那一條比得出來，一行一對，而號碼各照各的那一稿。
    let rows = crate::diff::drafts(&a, 1, &b, 1, seg).expect("配行比得出來");
    assert_eq!(crate::diff::changed_lines(&rows), 120);
    assert_eq!(rows.len(), 240, "一行兩列");
    assert!(rows[0].gone && !rows[1].gone, "舊的在前，新的在後");
    assert_eq!((rows[0].line, rows[1].line), (1, 1));
}

#[test]
fn diff_can_be_told_which_draft_to_compare_with() {
    let dir = tmp().join(format!("yumete-diff2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ch01.txt"), "他說好。\n").unwrap();
    std::fs::write(dir.join("昨天.txt"), "他說不好。\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("ch01.txt")).unwrap();
    // Relative to the file being read, not to wherever yumete was started.
    ed.execute(":diff-report 昨天.txt").unwrap();
    assert!(
        ed.current_buffer().text().contains("[-不-]"),
        "{}",
        ed.current_buffer().text()
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn diff_needs_something_to_compare_with() {
    let mut ed = typed("寫了一半");
    ed.execute(":diff").unwrap();
    assert!(ed.status().contains(":diff"), "{}", ed.status());
}

/// **衝突標記底下那七格，光標站上去要露出來**。
///
/// 整支 `hidden_on_line` 裏每一處都問光標。不問的後果不是看着怪，是**寫錯地方**：
/// 光標畫在 `ours` 的 `o` 上，按 `i!`，稿子裏出來的是 `!<<<<<<< ours`，而屏幕上
/// 從來没有過那七個尖括號。
#[test]
fn a_conflict_marker_shows_itself_when_the_caret_is_in_it() {
    let text = "before\n<<<<<<< ours\nmine\n=======\ntheirs\n>>>>>>> theirs\nafter\n";
    // 光標不在那一行上：七個括號和它後面那個空格藏起來，只剩 `ours`。
    let mut ed = typed(text);
    ed.execute(":render full").unwrap();
    assert_eq!(
        ed.hidden_on_line(1),
        vec![(0, 8)],
        "{:?}",
        ed.hidden_on_line(1)
    );

    // 光標走到那一行上：整行露出來，於是打出去的字落在看得見的地方。
    press(&mut ed, "2gg0");
    assert!(
        ed.hidden_on_line(1).is_empty(),
        "{:?}",
        ed.hidden_on_line(1)
    );
    press(&mut ed, "i!");
    ed.on_key(Key::Esc);
    assert!(
        ed.current_buffer()
            .rope()
            .to_string()
            .contains("!<<<<<<< ours"),
        "{}",
        ed.current_buffer().rope().to_string()
    );
}

/// **提交之後改動條自己更新**。
///
/// 檔没變，所以這不是自動重載的事，是要偵測 git HEAD 變了。
#[test]
fn committing_moves_head_so_the_gutter_catches_up() {
    let dir = tmp().join(format!("yumete-head-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| crate::vcs::git_at(&dir, 1_700_000_000, args);
    git(&["init", "-q", "."]);
    let file = dir.join("a.md");
    std::fs::write(&file, "一\n二\n三\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "one"]);

    let before = crate::vcs::Changes::head_mark(&file);
    assert!(before.is_some(), "倉裏問得出 HEAD");

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute("view-diff").unwrap();
    // 改一行（不存檔也算，改動條比的是緩衝區）。
    ed.goto_line(2);
    press(&mut ed, "A改\u{1b}");
    ed.refresh_vcs(true);
    assert!(ed.vcs_mark(1).is_some(), "改過的那一行有改動條");

    // 存檔、提交——**檔案從此和 HEAD 一樣，改動條該没了**。
    ed.execute("w").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "two"]);
    let after = crate::vcs::Changes::head_mark(&file);
    assert_ne!(before, after, "提交動了 HEAD 的指紋");

    // Warning: **`vcs_tick` 不帶 force**：它不能只看 `revision`，提交既不改檔也不改
    // `revision`。
    ed.vcs_tick();
    assert!(ed.vcs_mark(1).is_none(), "提交之後那一行不該再有改動條");

    std::fs::remove_dir_all(&dir).ok();
}

/// **`:git-changed <commit>`**: every file changed since that commit,
/// committed or not and untracked too, and a file chosen opens beside what
/// git had of it there — a renamed one by its old name, a deleted one empty
/// beside its old text. A commit git cannot read, or a range, opens nothing
/// and says git's words.
#[test]
fn changed_files_since_a_commit_lists_and_compares_against_it() {
    let dir = tmp().join(format!("yumete-changed-since-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("gone")).unwrap();
    let git = |args: &[&str]| crate::vcs::git_at(&dir, 1_700_000_000, args);
    std::fs::write(dir.join("kept.md"), "first draft\n").unwrap();
    std::fs::write(
        dir.join("old-name.md"),
        "a line that moves house\nand its neighbour\n",
    )
    .unwrap();
    std::fs::write(dir.join("gone/away.md"), "soon to be deleted\n").unwrap();
    std::fs::write(dir.join("untouched.md"), "never changes\n").unwrap();
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "one"]);
    std::fs::write(dir.join("kept.md"), "second draft\n").unwrap();
    git(&["mv", "old-name.md", "new-name.md"]);
    git(&["rm", "-q", "-r", "gone"]);
    git(&["commit", "-qm", "two"]);
    std::fs::write(dir.join("fresh.md"), "not yet tracked\n").unwrap();

    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    ed.execute("git-changed HEAD~1").unwrap();
    let picker = ed.picker().expect("a picker");
    assert!(
        picker.title.contains("HEAD~1"),
        "the title names the base: {}",
        picker.title
    );
    let mut rows: Vec<(String, char)> = picker
        .items()
        .iter()
        .map(|i| match i {
            crate::picker::Item::Changed(path, Some((letter, _))) => (path.clone(), *letter),
            other => panic!("{other:?}"),
        })
        .collect();
    rows.sort();
    let want = [
        ("fresh.md", 'U'),
        ("gone/away.md", 'D'),
        ("kept.md", 'M'),
        ("new-name.md", 'R'),
    ];
    assert_eq!(
        rows,
        want.map(|(p, l)| (p.to_string(), l)),
        "untouched.md is not among them"
    );

    let pick = |ed: &mut Editor, query: &str| {
        for c in query.chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Enter);
    };
    let old_text = |ed: &mut Editor| {
        assert!(ed.diff_in_view(), "the comparison is open: {}", ed.status());
        assert!(ed.diff_to_column(true), "the keys go to the old text");
        let text = ed.current_buffer().text();
        ed.diff_to_column(false);
        text
    };
    // Renamed: compared with the text under its old name.
    pick(&mut ed, "new-name");
    assert!(ed
        .current_buffer()
        .path()
        .is_some_and(|p| p.ends_with("new-name.md")));
    assert_eq!(
        old_text(&mut ed),
        "a line that moves house\nand its neighbour\n",
        "{}",
        ed.status()
    );
    assert!(ed.diff_columns().is_some_and(|c| c.left.contains("HEAD~1")));

    // Deleted, folder and all: opens empty, beside what it held.
    ed.execute("git-changed HEAD~1").unwrap();
    pick(&mut ed, "away");
    assert_eq!(ed.current_buffer().text(), "");
    assert_eq!(old_text(&mut ed), "soon to be deleted\n", "{}", ed.status());

    // Git's own words, and no picker.
    ed.execute("git-changed no-such-commit").unwrap();
    assert!(ed.picker().is_none());
    assert!(ed.status().contains("no-such-commit"), "{}", ed.status());
    ed.execute("git-changed HEAD~1..HEAD").unwrap();
    assert!(ed.picker().is_none(), "a range is not one commit");
    assert!(ed.status().contains("single revision"), "{}", ed.status());

    // Nothing changed since the commit: said, and no empty picker.
    git(&["add", "-A"]);
    git(&["commit", "-qm", "three"]);
    ed.execute("git-changed HEAD").unwrap();
    assert!(ed.picker().is_none(), "no empty picker");
    assert_eq!(ed.status(), crate::say!("picker.nothing-since", "HEAD"));

    // The old name still reaches it.
    ed.execute("changed-files HEAD").unwrap();
    assert_eq!(ed.status(), crate::say!("picker.nothing-since", "HEAD"));

    std::fs::remove_dir_all(&dir).ok();
}

/// **`:git-changed base...` counts from where this branch left `base`**:
/// what `base` did after the split is not listed as this branch's change,
/// while bare `base` compares with its tip and lists it.
#[test]
fn changed_files_since_a_branch_split_leaves_out_what_the_branch_did_later() {
    let dir = tmp().join(format!("yumete-changed-split-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| crate::vcs::git_at(&dir, 1_700_000_000, args);
    std::fs::write(dir.join("mine.md"), "the first draft\n").unwrap();
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "one"]);
    git(&["branch", "base"]);
    std::fs::write(dir.join("mine.md"), "the second draft\n").unwrap();
    git(&["commit", "-qam", "mine"]);
    git(&["checkout", "-q", "base"]);
    std::fs::write(dir.join("theirs.md"), "written on base later\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "theirs"]);
    git(&["checkout", "-q", "-"]);

    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    let listed = |ed: &mut Editor, base: &str| {
        ed.execute(&format!("git-changed {base}")).unwrap();
        let picker = ed.picker().expect("a picker");
        let mut rows: Vec<String> = picker
            .items()
            .iter()
            .map(|i| i.label().to_string())
            .collect();
        rows.sort();
        ed.on_key(Key::Esc);
        rows
    };
    assert_eq!(
        listed(&mut ed, "base"),
        ["mine.md", "theirs.md"],
        "the tip of base"
    );
    assert_eq!(listed(&mut ed, "base..."), ["mine.md"], "since the split");

    // Chosen, the file opens beside its text at the split.
    ed.execute("git-changed base...").unwrap();
    ed.on_key(Key::Enter);
    assert!(ed.diff_in_view(), "the comparison is open: {}", ed.status());
    assert!(
        ed.diff_columns()
            .is_some_and(|c| c.left.contains("base...")),
        "titled by the base as typed"
    );
    assert!(ed.diff_to_column(true), "the keys go to the old text");
    assert_eq!(ed.current_buffer().text(), "the first draft\n");

    std::fs::remove_dir_all(&dir).ok();
}

/// A repository for the revision picker: `one` (tagged `v1`, where `side`
/// leaves and `origin/main` stands), then `two` on `main`, whose message
/// holds the word `side`, with `merged` at it; `lone` shares no history.
/// `main` is checked out, with `two.md` changed and not committed.
fn revisions_repo(name: &str) -> (PathBuf, String, String) {
    let dir = tmp().join(format!("yumete-revisions-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |at: i64, args: &[&str]| crate::vcs::git_at(&dir, at, args);
    std::fs::write(dir.join("one.md"), "the first page\n").unwrap();
    git(1_700_000_000, &["init", "-q", "-b", "main"]);
    git(1_700_000_000, &["add", "."]);
    git(1_700_000_000, &["commit", "-qm", "one"]);
    let one = git(1_700_000_000, &["rev-parse", "HEAD"]);
    git(1_700_000_000, &["tag", "v1"]);
    git(
        1_700_000_000,
        &["update-ref", "refs/remotes/origin/main", &one],
    );
    git(
        1_700_000_000,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    git(1_700_000_100, &["checkout", "-q", "-b", "side"]);
    std::fs::write(dir.join("side.md"), "written on the side\n").unwrap();
    git(1_700_000_100, &["add", "."]);
    git(1_700_000_100, &["commit", "-qm", "side work"]);
    git(1_700_000_100, &["checkout", "-q", "--orphan", "lone"]);
    git(1_700_000_100, &["rm", "-q", "-rf", "."]);
    std::fs::write(dir.join("lone.md"), "alone\n").unwrap();
    git(1_700_000_100, &["add", "."]);
    git(1_700_000_100, &["commit", "-qm", "lone"]);
    git(1_700_000_200, &["checkout", "-q", "-f", "main"]);
    std::fs::remove_file(dir.join("lone.md")).ok();
    std::fs::write(dir.join("two.md"), "the second page\n").unwrap();
    git(1_700_000_200, &["add", "."]);
    git(1_700_000_200, &["commit", "-qm", "two, beside the side"]);
    let two = git(1_700_000_200, &["rev-parse", "HEAD"]);
    git(1_700_000_200, &["branch", "merged"]);
    std::fs::write(dir.join("two.md"), "the second page, again\n").unwrap();
    (dir, one, two)
}

/// The revision rows as `(hash, names)`.
fn revision_rows(ed: &Editor) -> Vec<(String, Vec<(String, bool)>)> {
    ed.picker()
        .expect("a picker")
        .items()
        .iter()
        .map(|row| match row {
            crate::picker::Item::Revision(_, r) => (r.hash.clone(), r.labels.clone()),
            other => panic!("{other:?}"),
        })
        .collect()
}

/// **Bare `:git-changed` lists the branch's commits, newest first, with the
/// names on them**: a ref whose tip is in the history on its tip, one whose
/// tip is not on the commit where its line left, marked as that; a remote's
/// `HEAD`, the branch checked out and a branch with no common history are
/// no name. `Space g` keeps listing what is uncommitted.
#[test]
fn bare_git_changed_lists_the_branch_s_commits_and_their_names() {
    let (dir, one, two) = revisions_repo("rows");
    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    ed.execute("git-changed").unwrap();
    let picker = ed.picker().expect("a picker");
    assert_eq!(picker.title, crate::say!("picker.revisions"));
    // The preview is headed as a `:history` commit's: hash and author,
    // then the message whole.
    let head = ed.picker_preview_head();
    assert!(head[0].starts_with(&two[..7]), "{head:?}");
    assert!(head.iter().any(|l| l == "two, beside the side"), "{head:?}");
    let picker = ed.picker().expect("a picker");
    assert_eq!(
        revision_rows(&ed),
        [
            (two.clone(), vec![("merged".to_string(), false)]),
            (
                one.clone(),
                vec![
                    ("side".to_string(), true),
                    ("origin/main".to_string(), false),
                    ("v1".to_string(), false),
                ]
            ),
        ]
    );
    let labels: Vec<&str> = picker.items().iter().map(|r| r.label()).collect();
    let split = crate::say!("vcs.split-label", "side");
    assert!(
        labels[1].contains(&format!("[{split}, origin/main, v1]")),
        "{}",
        labels[1]
    );
    assert!(labels[0].contains("[merged]") && labels[0].contains("two, beside the side"));
    assert!(
        labels[0].contains(&format!(" {} ", &two[..7]))
            && labels[0].ends_with("two, beside the side"),
        "the short hash after the time, the message last: {}",
        labels[0]
    );

    // A name typed whole comes before a message that holds the word.
    press(&mut ed, "side");
    let first = ed.picker().unwrap().chosen();
    assert!(
        matches!(&first, Some(crate::picker::Item::Revision(_, r)) if r.hash == one),
        "{first:?}"
    );
    ed.on_key(Key::Esc);

    press(&mut ed, " g");
    assert_eq!(
        ed.picker().map(|p| p.title.clone()),
        Some(crate::say!("picker.changed-files")),
        "Space g lists what is uncommitted"
    );
    ed.on_key(Key::Esc);

    std::fs::remove_dir_all(&dir).ok();
}

/// **`Enter` on a revision row lists the files changed since it**, from
/// the split point on a row that is one; `A-t` counts from that branch's
/// tip; the preview is the list `Enter` opens; `C-o` goes back to the
/// revisions; a query no row answers is a revision, and git's words when
/// it is none.
#[test]
fn a_revision_row_opens_the_files_changed_since_it() {
    let (dir, one, _) = revisions_repo("enter");
    let mut ed = Editor::new();
    ed.set_history_clock(Some(1_700_000_500));
    assert!(ed.set_working_dir(&dir));
    let when = |secs: i64| crate::editor::versions::time_in_full(secs, 1_700_000_500);
    let files = |ed: &Editor| -> Vec<String> {
        let mut rows: Vec<String> = ed
            .picker()
            .expect("a picker")
            .items()
            .iter()
            .map(|i| match i {
                crate::picker::Item::Changed(path, Some((letter, _))) => format!("{letter} {path}"),
                other => panic!("{other:?}"),
            })
            .collect();
        rows.sort();
        rows
    };

    ed.execute("git-changed").unwrap();
    press(&mut ed, "side");
    let title = crate::say!("picker.changed-since-split", "side", when(1_700_000_000));
    let (heading, lines) = ed.picker_preview(20).expect("a preview");
    assert_eq!(heading, title, "headed as the list Enter opens");
    assert_eq!(lines, ["A two.md"]);
    ed.on_key(Key::Enter);
    assert_eq!(ed.picker().unwrap().title, title);
    assert_eq!(files(&ed), ["A two.md"], "what side did is not counted");

    // Back to the revisions, on the commit the list counted from.
    ed.on_key(Key::Ctrl('o'));
    assert!(ed.picker().unwrap().revisions);
    assert!(
        matches!(ed.picker().unwrap().chosen(), Some(crate::picker::Item::Revision(_, r)) if r.hash == one)
    );

    // The tip of the branch instead.
    ed.on_key(Key::Alt('t'));
    assert_eq!(
        ed.picker().unwrap().title,
        crate::say!("picker.changed-since-tip", "side", when(1_700_000_100))
    );
    assert_eq!(files(&ed), ["A two.md", "D side.md"]);
    ed.on_key(Key::Esc);

    // A row with no branch splitting off has no tip to count from.
    ed.execute("git-changed").unwrap();
    ed.on_key(Key::Alt('t'));
    assert_eq!(ed.status(), crate::say!("vcs.no-split-here"));
    assert!(ed.picker().unwrap().revisions, "the revisions stay");

    // A plain row is named by its name.
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.picker().unwrap().title,
        crate::say!("picker.changed-since", "merged", when(1_700_000_200))
    );
    assert_eq!(files(&ed), ["M two.md"]);
    ed.on_key(Key::Esc);

    // A revision typed, and one git cannot read.
    ed.execute("git-changed").unwrap();
    press(&mut ed, "HEAD~1");
    assert!(ed.picker().unwrap().chosen().is_none(), "no row answers");
    ed.on_key(Key::Enter);
    assert_eq!(
        ed.picker().unwrap().title,
        crate::say!("picker.changed-since", "HEAD~1", when(1_700_000_000))
    );
    ed.on_key(Key::Esc);
    ed.execute("git-changed").unwrap();
    press(&mut ed, "no-such-rev");
    ed.on_key(Key::Enter);
    assert!(ed.status().contains("no-such-rev"), "{}", ed.status());
    assert!(
        ed.picker().unwrap().revisions,
        "the revisions stay to retype"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **A branch that shares no commit with this one has no split point**,
/// and `name...` says so: git answers that with no word of its own.
#[test]
fn a_split_from_a_branch_with_no_shared_history_says_so() {
    let (dir, _, _) = revisions_repo("no-shared");
    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    ed.execute("git-changed lone...").unwrap();
    assert!(ed.picker().is_none(), "nothing to list");
    assert_eq!(
        ed.status(),
        crate::say!(
            "diff.git-said",
            "lone...",
            crate::say!("vcs.no-shared-history", "lone")
        )
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **The revision picker reads each commit's first line, and a message
/// whole only for the row it previews**: a history of any length is one
/// line a commit to read.
#[test]
fn the_revision_picker_reads_a_whole_message_only_for_the_row_previewed() {
    let (dir, _, two) = revisions_repo("bodies");
    let git = |args: &[&str]| crate::vcs::git_at(&dir, 1_700_000_300, args);
    git(&[
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "three",
        "-m",
        "its second paragraph",
    ]);
    let three = git(&["rev-parse", "HEAD"]);
    let log = crate::vcs::branch_log(&dir).expect("a log");
    assert_eq!(log.commits.len(), 3);
    assert_eq!(log.commits[0].subject, "three");
    assert!(
        log.commits.iter().all(|c| c.message.is_empty()),
        "no message read with the list"
    );
    assert_eq!(
        crate::vcs::message_of(&dir, &three).as_deref(),
        Some("three\n\nits second paragraph")
    );

    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    ed.execute("git-changed").unwrap();
    let head = ed.picker_preview_head();
    assert!(head[0].starts_with(&three[..7]), "{head:?}");
    assert_eq!(head[1..], ["three", "", "its second paragraph"], "{head:?}");
    // The next row's message, then the first again.
    ed.on_key(Key::Down);
    let head = ed.picker_preview_head();
    assert!(head[0].starts_with(&two[..7]), "{head:?}");
    assert_eq!(head[1..], ["two, beside the side"]);
    ed.on_key(Key::Up);
    assert_eq!(ed.picker_preview_head()[1], "three");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A file new since the commit a list counts from opens alone**, and the
/// status line says it is new, in the editor's words and not git's.
#[test]
fn a_file_new_since_the_base_opens_alone_and_says_so() {
    let (dir, _, _) = revisions_repo("new-file");
    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    ed.execute("git-changed").unwrap();
    press(&mut ed, "side");
    ed.on_key(Key::Alt('t'));
    press(&mut ed, "two.md");
    ed.on_key(Key::Enter);
    assert!(ed.picker().is_none());
    assert!(!ed.diff_in_view(), "nothing to stand beside");
    assert_eq!(ed.current_buffer().display_name(), "two.md");
    assert_eq!(ed.status(), crate::say!("diff.new-since", "side"));
    std::fs::remove_dir_all(&dir).ok();
}

/// **`Space B` reopens the files changed since the revision compared last,
/// on the file opened from it last**, and is the revision picker before
/// anything has been compared.
#[test]
fn space_b_comes_back_to_the_last_comparison() {
    let (dir, _, _) = revisions_repo("space-b");
    std::fs::write(dir.join("one.md"), "the first page, again\n").unwrap();
    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    press(&mut ed, " B");
    assert!(
        ed.picker().is_some_and(|p| p.revisions),
        "nothing compared yet"
    );
    press(&mut ed, "merged");
    ed.on_key(Key::Enter);
    press(&mut ed, "two.md");
    ed.on_key(Key::Enter);
    assert!(ed.diff_in_view(), "{}", ed.status());
    press(&mut ed, " B");
    let picker = ed.picker().expect("a picker");
    assert!(picker.since.is_some(), "{}", picker.title);
    assert_eq!(
        picker.chosen().map(|r| r.label().to_string()),
        Some("two.md".into()),
        "listed after one.md, and the one opened last"
    );
    assert_eq!(picker.items().len(), 2, "one.md and two.md");

    std::fs::remove_dir_all(&dir).ok();
}

/// **撤回棧分了叉、而正文又回到盤上那一份**。
///
/// `:diff` 說「和《…》一個字都不差」時，`:q` 不許說「還有没存的改動」。`:diff` 比
/// 的是正文，`[+]` 不能只看撤回棧的深度——撤回幾步再改一筆，重做那一支没了，存檔
/// 那個深度從此走不回去。
#[test]
fn a_forked_history_back_at_the_file_s_own_text_is_clean() {
    let dir = std::env::temp_dir().join(format!("yumete-forked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("章.md");
    std::fs::write(&path, "一行\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    assert!(!ed.current_buffer().is_modified(), "剛開是乾淨的");

    // 改一筆、撤回去：深度認得出來。
    press(&mut ed, "i甲");
    ed.on_key(Key::Esc);
    assert!(ed.current_buffer().is_modified());
    press(&mut ed, "u");
    assert!(!ed.current_buffer().is_modified(), "走回存檔那個深度");

    // **分叉**：撤回之後再改一筆，重做那一支没了。
    press(&mut ed, "i乙");
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    press(&mut ed, "i丙");
    ed.on_key(Key::Esc);
    assert!(ed.current_buffer().is_modified(), "正文和盤上不一樣");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "一行\n", "正文又和盤上一樣了");
    assert!(!ed.current_buffer().is_modified(), "所以它是乾淨的");

    // 再改一筆照舊說髒——答案按 `revision` 存着，別存成一個永遠的「乾淨」。
    press(&mut ed, "i丁");
    ed.on_key(Key::Esc);
    assert!(ed.current_buffer().is_modified(), "改了就是改了");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **帶子在塊裏走得動，走出那幾行就收**。
///
/// 別的四種信息問的是「光標底下這個字」，一個字就是一個問題；改動問的是一塊。
#[test]
fn the_change_band_holds_while_the_cursor_walks_the_block() {
    use crate::sidebar::Info;
    use crate::vcs::Changes;
    let mut ed = typed("一\n改二\n改三\n四\n");
    let lines = ed.current_buffer().rope().len_lines();
    ed.set_vcs(Changes::from_diff(
        "@@ -2,2 +2,2 @@\n-二\n-三\n+改二\n+改三\n",
        lines,
    ));
    ed.goto_line(2);
    press(&mut ed, " x");
    assert_eq!(ed.info_afloat(), Some(Info::Change), "帶子開着");

    press(&mut ed, "j");
    assert_eq!(ed.cursor_line(), 2, "第二行，還在那一塊裏（行號從 0 數）");
    assert_eq!(ed.info_afloat(), Some(Info::Change), "塊裏走，照舊開着");

    press(&mut ed, "j");
    assert_eq!(ed.cursor_line(), 3, "出了那一塊");
    assert_eq!(ed.info_afloat(), None, "走出那幾行就收");

    // **走回去不會自己再冒出來**：那一問已經過去了，要再看就再按一次 `空格 x`。
    press(&mut ed, "k");
    assert_eq!(ed.cursor_line(), 2, "又回到那一塊裏");
    assert_eq!(ed.info_afloat(), None, "走回去也不自己開");
    press(&mut ed, " x");
    assert_eq!(ed.info_afloat(), Some(Info::Change), "再按一次纔開");
}

/// **帶子開着的時候 `u` 是「還原這一塊」，收了之後 `u` 回到撤銷**。
///
/// 底邊那一行寫着 `u 還原此處改動`，所以按下去必須是那一件；而還原本身記進歷史，
/// 所以下一下 `u` 退得回來——這一條驗的就是那個來回。
#[test]
fn u_restores_the_block_while_the_band_is_up_and_undoes_after() {
    use crate::vcs::Changes;
    let put = |ed: &mut Editor| {
        *ed = typed("一\n改二\n三\n");
        let lines = ed.current_buffer().rope().len_lines();
        ed.set_vcs(Changes::from_diff("@@ -2 +2 @@\n-二\n+改二\n", lines));
        ed.goto_line(2);
    };
    let mut ed = Editor::new();

    put(&mut ed);
    press(&mut ed, " xu");
    assert_eq!(
        ed.current_buffer().text(),
        "一\n二\n三\n",
        "`u` 還原了那一塊"
    );
    // 帶子收了（它畫的那幾行此刻是另一份文本），所以這一下是撤銷。
    press(&mut ed, "u");
    assert_eq!(
        ed.current_buffer().text(),
        "一\n改二\n三\n",
        "再按一次退得回來"
    );

    // `3u` 明說了是撤銷三步，不許被帶子搶走——還原過的那一份文本不許出現。
    put(&mut ed);
    press(&mut ed, " x");
    press(&mut ed, "3u");
    assert_ne!(
        ed.current_buffer().text(),
        "一\n二\n三\n",
        "帶子没搶數字開頭那一下"
    );

    // `y` 複製的是 `HEAD` 說的那幾行，不是選區。
    put(&mut ed);
    press(&mut ed, " xy");
    assert_eq!(
        ed.take_clipboard_request().as_deref(),
        Some("二"),
        "複製的是先前版本"
    );
}

/// **帶子逐字指出改掉的是哪幾個**：改掉的字是紅的，添的是綠的。
#[test]
fn the_change_band_marks_the_characters_that_moved() {
    use crate::vcs::Changes;
    let mut ed = typed("春風又綠江南岸\n");
    let lines = ed.current_buffer().rope().len_lines();
    ed.set_vcs(Changes::from_diff(
        "@@ -1 +1 @@\n-春風又到江南岸\n+春風又綠江南岸\n",
        lines,
    ));
    ed.goto_line(1);
    let (gone, came) = ed.change_marks();
    let cut = |text: &str, rows: &[Vec<std::ops::Range<usize>>]| -> Vec<String> {
        rows.iter()
            .flat_map(|row| row.iter().map(|at| text[at.clone()].to_string()))
            .collect()
    };
    assert_eq!(cut("春風又到江南岸", &gone), ["到"], "舊的那一行走了哪個字");
    assert_eq!(cut("春風又綠江南岸", &came), ["綠"], "新的那一行來了哪個字");

    // 純添没有「改了哪幾個字」——整行淡底已經說完了。
    let mut ed = typed("一\n新添\n");
    let lines = ed.current_buffer().rope().len_lines();
    ed.set_vcs(Changes::from_diff("@@ -1,0 +2 @@\n+新添\n", lines));
    ed.goto_line(2);
    assert_eq!(ed.change_marks(), (Vec::new(), Vec::new()), "純添不逐字指");
}

/// **`空格 x`：這一塊改之前寫的是什麼，以及 `u` 把它還原**。
///
/// 三種改動各走一遍：改過的（上下都有）、純添的（没有上半）、剪口（没有下半）。
#[test]
fn a_change_shows_what_head_said_and_u_puts_it_back() {
    use crate::vcs::Changes;
    let put = |ed: &mut Editor, text: &str, diff: &str| {
        *ed = typed(text);
        let lines = ed.current_buffer().rope().len_lines();
        ed.set_vcs(Changes::from_diff(diff, lines));
    };
    let mut ed = Editor::new();

    // ① 改過的一行：上下都畫得出來，`u` 換回舊的。
    put(
        &mut ed,
        "一\n改過的二\n三\n",
        "@@ -2 +2 @@\n-二\n+改過的二\n",
    );
    ed.goto_line(2);
    assert_eq!(
        ed.change_here().map(|run| run.was.clone()),
        Some(vec!["二".to_string()]),
        "改之前寫的"
    );
    assert_eq!(ed.change_now(), ["改過的二"], "現在寫的");
    assert!(ed.restore_the_change_here(), "還原得了");
    assert_eq!(ed.current_buffer().text(), "一\n二\n三\n");

    // ② 純添的一行：没有上半，`u` 把它拿掉。
    put(&mut ed, "一\n新添\n二\n", "@@ -1,0 +2 @@\n+新添\n");
    ed.goto_line(2);
    assert!(
        ed.change_here().is_some_and(|run| run.was.is_empty()),
        "純添没有舊文本"
    );
    assert!(ed.restore_the_change_here());
    assert_eq!(ed.current_buffer().text(), "一\n二\n");

    // ③ 剪口：没有下半，`u` 把剪掉的插回那個縫，一行都不刪。
    put(&mut ed, "一\n三\n", "@@ -2 +1,0 @@\n-二\n");
    ed.goto_line(2);
    assert_eq!(
        ed.change_now(),
        Vec::<String>::new(),
        "剪口在新檔裏不佔內容"
    );
    assert!(ed.restore_the_change_here());
    assert_eq!(ed.current_buffer().text(), "一\n二\n三\n");

    // ④ 没改過的那一行：說一句，不開面板。
    put(&mut ed, "一\n二\n", "");
    ed.goto_line(1);
    assert!(ed.change_here().is_none());
    assert!(!ed.restore_the_change_here());
    assert!(
        ed.status().contains(&say!("change.none-here")),
        "{}",
        ed.status()
    );
}

#[test]
fn every_line_of_a_conflict_knows_which_side_it_is_on() {
    use crate::conflict::Side;
    use crate::markdown::Block;
    let ed = merged(MERGED);
    assert_eq!(ed.block_of(0), Block::Prose);
    assert_eq!(ed.block_of(1), Block::Conflict(None));
    assert_eq!(ed.block_of(2), Block::Conflict(Some(Side::Ours)));
    assert_eq!(ed.block_of(3), Block::Conflict(None));
    assert_eq!(ed.block_of(4), Block::Conflict(Some(Side::Theirs)));
    assert_eq!(ed.block_of(5), Block::Conflict(None));
    assert_eq!(ed.block_of(6), Block::Prose);
}

/// The whole reason the conflicts are assembled before the labels are laid
/// on: a manual that *describes* a merge is not in one.
#[test]
fn a_paragraph_about_merges_is_not_a_merge() {
    use crate::markdown::Block;
    let ed = merged("衝突長這樣：\n<<<<<<< HEAD\n然後就没有然後了\n收筆\n");
    assert!(ed.conflicts().is_empty());
    assert_eq!(ed.block_of(2), Block::Prose);
    assert_eq!(ed.block_of(3), Block::Prose);
}

#[test]
fn the_brackets_walk_from_one_conflict_to_the_next() {
    let text = format!("{MERGED}{MERGED}");
    let mut ed = merged(&text);
    press(&mut ed, "]m");
    assert_eq!(ed.cursor_line(), 1, "{}", ed.status());
    // From inside the first one, 「next」 is the second — not this one's
    // own foot marker.
    press(&mut ed, "]m");
    assert_eq!(ed.cursor_line(), 8, "{}", ed.status());
    // And there is no third: it says so rather than wrapping round.
    press(&mut ed, "]m");
    assert_eq!(ed.cursor_line(), 8);
    assert!(ed.status().contains("後面"), "{}", ed.status());
    press(&mut ed, "[m");
    assert_eq!(ed.cursor_line(), 1, "{}", ed.status());
    press(&mut ed, "[m");
    assert_eq!(ed.cursor_line(), 1);
    assert!(ed.status().contains("前面"), "{}", ed.status());
}

#[test]
fn keeping_a_side_takes_the_markers_with_it() {
    let mut ed = merged(MERGED);
    press(&mut ed, "]m");
    press(&mut ed, " mo");
    assert_eq!(
        ed.current_buffer().text(),
        "第一段\n我方寫的\n最後一段\n",
        "{}",
        ed.status()
    );
    assert!(ed.conflicts().is_empty());

    let mut ed = merged(MERGED);
    press(&mut ed, "]m");
    press(&mut ed, " mt");
    assert_eq!(ed.current_buffer().text(), "第一段\n他方寫的\n最後一段\n");

    let mut ed = merged(MERGED);
    press(&mut ed, "]m");
    press(&mut ed, " mb");
    assert_eq!(
        ed.current_buffer().text(),
        "第一段\n我方寫的\n他方寫的\n最後一段\n"
    );
}

/// A conflict over an addition has an empty side, and keeping that side is
/// 「take it back out」 — not 「leave a blank line where it was」.
#[test]
fn keeping_an_empty_side_leaves_no_line_at_all() {
    let mut ed = merged("上\n<<<<<<< HEAD\n=======\n新加的一句\n>>>>>>> 枝\n下\n");
    press(&mut ed, "]m");
    press(&mut ed, " mo");
    assert_eq!(ed.current_buffer().text(), "上\n下\n");
}

#[test]
fn the_three_keys_say_so_when_there_is_nothing_to_resolve() {
    let mut ed = merged(MERGED);
    press(&mut ed, " mo");
    assert!(ed.status().contains("不在"), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), MERGED, "nothing was touched");
}

/// `:render full` takes markup off the page, and the seven brackets are
/// markup: what is left is the one thing a reader wants from that line.
#[test]
fn the_brackets_come_off_under_render_full_and_the_branch_stays() {
    let mut ed = merged(MERGED);
    ed.execute(":render full").unwrap();
    assert_eq!(
        ed.hidden_on_line(1),
        vec![(0, 8)],
        "「<<<<<<< 」 and nothing else"
    );
    assert_eq!(
        ed.hidden_on_line(3),
        vec![(0, 7)],
        "「=======」 leaves an empty row"
    );
    assert_eq!(ed.hidden_on_line(2), vec![], "nobody hides the writing");
    ed.execute(":render basic").unwrap();
    assert_eq!(
        ed.hidden_on_line(1),
        vec![],
        "and with the markup shown, nothing"
    );
}

/// **改動條要跟着編輯走。** 比的是緩衝區（helix 也是），不是磁碟上那一份——否則
/// 在一段上面插一行，記號還釘在磁碟那一份的行號上，下面那一段的竪綫看着就是「不
/// 見了」。記號跟着打字挪。
#[test]
fn the_change_bar_follows_the_buffer_not_the_disk() {
    let base = "一\n二\n三\n";
    // 改過第二行：記號在第 2 行（0 起算是 1）。
    let now = "一\n改過的二\n三\n";
    let changes = crate::vcs::Changes::against(base, now, 3).expect("git diff --no-index");
    assert_eq!(
        changes.at(1),
        Some(crate::vcs::Change::Changed),
        "{changes:?}"
    );
    assert_eq!(changes.at(0), None);

    // 在最上面插一行之後，那一段整個往下挪了一行，記號跟着挪。
    let now = "我\n一\n改過的二\n三\n";
    let changes = crate::vcs::Changes::against(base, now, 4).expect("git diff --no-index");
    assert_eq!(
        changes.at(0),
        Some(crate::vcs::Change::Added),
        "新插的那一行是新添"
    );
    assert_eq!(
        changes.at(2),
        Some(crate::vcs::Change::Changed),
        "改過的那一段跟着挪了"
    );
    assert_eq!(changes.at(1), None, "没動過的那一行還是没動過");
}

/// **`:git-show` opens the committed draft beside the one being written**
/// (#518): read-only, in the other work area, with the keys left where they
/// were; asking twice replaces the copy.
#[test]
fn git_show_opens_the_committed_draft_in_the_other_work_area() {
    let dir = tmp().join(format!("yumete-git-show-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| crate::vcs::git_at(&dir, 1_700_000_000, args);
    git(&["init", "-q", "."]);
    let file = dir.join("a.md");
    std::fs::write(&file, "一\n二\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "one"]);

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.goto_line(2);
    press(&mut ed, "A改");
    ed.on_key(Key::Esc);
    ed.execute(":git-show").unwrap();
    assert_eq!(
        ed.current_buffer().path(),
        Some(file.as_path()),
        "the keys stay in the draft"
    );
    assert_eq!(ed.current_buffer().text(), "一\n二改\n");
    let pane = ed.other_pane().expect("the other work area is open");
    let copy = ed
        .buffers
        .iter()
        .find(|b| b.id() == pane.buffer)
        .expect("its buffer");
    assert_eq!(copy.text(), "一\n二\n", "the committed draft");
    assert!(copy.is_readonly());
    assert_eq!(copy.display_name(), "a.md @ HEAD");

    let open = ed.buffers.len();
    ed.execute(":git-show").unwrap();
    assert_eq!(
        ed.buffers.len(),
        open,
        "asked again, replaced rather than stacked"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Outside git the change bar compares with the saved file** (#298 ②): a
/// changed line is marked until the next save clears it.
#[test]
fn outside_git_the_change_bar_compares_with_the_saved_file() {
    let dir = tmp().join(format!("yumete-saved-bar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    std::fs::write(&file, "一\n二\n三\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    // The factory turns it on from the config; a bare editor starts with it off.
    ed.set_diff_gutter(true);
    assert_eq!(ed.vcs_mark(1), None, "nothing changed yet");
    ed.goto_line(2);
    press(&mut ed, "A改");
    ed.on_key(Key::Esc);
    ed.refresh_vcs(false);
    assert_eq!(
        ed.vcs_mark(1),
        Some(crate::vcs::Change::Changed),
        "the edited line"
    );
    assert_eq!(ed.vcs_mark(0), None);
    ed.execute(":w").unwrap();
    ed.refresh_vcs(true);
    assert_eq!(ed.vcs_mark(1), None, "saved, so nothing differs");
    let _ = std::fs::remove_dir_all(&dir);
}

const SAVED: &str = "the morning was grey\nlunch was soup\nthe bus came late\nbed at ten\n";

const NOW: &str =
    "the morning was bright\nlunch was soup\na walk by the river\nthe bus came late\nbed at ten\n";

#[test]
fn diff_opens_two_columns_and_closes_with_its_copy() {
    let (mut ed, dir) = diffed("open", SAVED, NOW);
    ed.execute(":diff").unwrap();
    assert!(ed.diff_in_view());
    assert_eq!(ed.status(), say!("diff.view-opened", 2));
    assert_eq!(
        ed.buffer_tabs().len(),
        1,
        "the saved copy lives only in the view: no tab of its own"
    );
    assert_eq!(ed.buffer_position(), (1, 1));
    let columns = ed.diff_columns().unwrap();
    assert_eq!(
        (columns.left, columns.right.as_str(), columns.keys_left),
        (say!("diff.title-saved", "notes.md"), "notes.md", false)
    );
    // With the keys in the copy's column, the file's tab is the lit one,
    // and `gn` has nowhere else to go.
    assert!(ed.diff_to_column(true));
    assert_eq!(ed.buffer_position(), (1, 1));
    ed.next_buffer();
    assert_eq!(ed.status(), say!("buffer.only-one-open"));
    assert!(ed.diff_to_column(false));
    ed.execute(":diff").unwrap();
    assert!(!ed.diff_in_view());
    assert_eq!(ed.buffer_tabs().len(), 1, "the copy goes with the view");
    assert_eq!(ed.current_buffer().text(), NOW);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_report_is_diff_report_now() {
    let (mut ed, dir) = diffed("report", SAVED, NOW);
    ed.execute(":diff-report").unwrap();
    assert!(!ed.diff_in_view());
    assert!(
        ed.current_buffer().text().contains("{+bright+}"),
        "{}",
        ed.current_buffer().text()
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn next_change_stops_at_the_last_and_says_so() {
    let (mut ed, dir) = diffed("walk", SAVED, NOW);
    ed.execute(":diff").unwrap();
    ed.goto_line(1);
    assert_eq!(ed.diff_counter(), Some((1, 2)));
    press(&mut ed, "]g");
    assert_eq!(ed.cursor_line(), 2, "the added line");
    assert_eq!(ed.diff_counter(), Some((2, 2)));
    press(&mut ed, "]g");
    assert_eq!(ed.cursor_line(), 2, "no going round");
    assert_eq!(ed.status(), say!("diff.no-change-after"));
    press(&mut ed, "[g");
    assert_eq!(ed.cursor_line(), 0);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn filler_rows_stand_beside_lines_the_other_column_has() {
    let (mut ed, dir) = diffed("pads", SAVED, NOW);
    ed.execute(":diff").unwrap();
    // The right column has 「a walk by the river」 on line 2, which the saved
    // copy has not: one filler row after the left's line 1.
    assert_eq!(ed.diff_pads(80, 1), 0, "the right column pads nothing");
    ed.walk_to_region(crate::window::Direction::Left);
    assert!(ed.diff_columns().unwrap().keys_left);
    assert!(ed.current_buffer().is_readonly());
    assert_eq!(ed.diff_pads(80, 1), 1);
    assert_eq!(ed.diff_pads(80, 0), 0);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_keys_cross_to_the_line_beside() {
    let (mut ed, dir) = diffed("cross", SAVED, NOW);
    ed.execute(":diff").unwrap();
    ed.goto_line(4);
    ed.walk_to_region(crate::window::Direction::Left);
    assert_eq!(ed.cursor_line(), 2, "「the bus came late」 on both sides");
    ed.walk_to_region(crate::window::Direction::Left);
    assert!(
        ed.diff_columns().unwrap().keys_left,
        "not past the view's edge"
    );
    ed.walk_to_region(crate::window::Direction::Right);
    assert_eq!(ed.cursor_line(), 3);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn diff_get_takes_the_other_version_as_one_undo_step() {
    let (mut ed, dir) = diffed("get", SAVED, NOW);
    ed.execute(":diff").unwrap();
    ed.goto_line(1);
    ed.execute(":diff-get").unwrap();
    assert_eq!(ed.current_buffer().text(), "the morning was grey\nlunch was soup\na walk by the river\nthe bus came late\nbed at ten\n");
    ed.goto_line(3);
    ed.execute(":diff-get").unwrap();
    assert_eq!(ed.current_buffer().text(), SAVED);
    assert_eq!(ed.diff_counter(), Some((0, 0)));
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "the morning was grey\nlunch was soup\na walk by the river\nthe bus came late\nbed at ten\n");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn diff_put_refuses_a_read_only_copy() {
    let (mut ed, dir) = diffed("put", SAVED, NOW);
    ed.execute(":diff").unwrap();
    ed.goto_line(1);
    ed.execute(":diff-put").unwrap();
    assert_eq!(ed.status(), say!("diff.other-read-only"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_marked_file_goes_left_and_both_columns_can_be_edited() {
    let (mut ed, dir) = diffed("marked", SAVED, SAVED);
    ed.execute(":diff-marked").unwrap();
    assert_eq!(ed.status(), say!("diff.nothing-marked"));
    ed.execute(":select-for-compare").unwrap();
    ed.execute(":diff-marked").unwrap();
    assert_eq!(ed.status(), say!("diff.marked-is-this"));
    let other = dir.join("draft.md");
    std::fs::write(&other, NOW).unwrap();
    ed.open_file(&other).unwrap();
    ed.execute(":compare-with-selected").unwrap();
    let columns = ed.diff_columns().unwrap();
    assert_eq!(
        (columns.left.as_str(), columns.right.as_str()),
        ("notes.md", "draft.md")
    );
    // vim's `dp` on the first change sends 「bright」 to the left file.
    ed.set_key_preset(crate::KeyPreset::Vim);
    ed.goto_line(1);
    press(&mut ed, "dp");
    assert!(!ed.diff_columns().unwrap().keys_left, "the keys come back");
    ed.walk_to_region(crate::window::Direction::Left);
    assert!(
        ed.current_buffer()
            .text()
            .starts_with("the morning was bright\n"),
        "{}",
        ed.current_buffer().text()
    );
    assert!(!ed.current_buffer().is_readonly());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_vertical_page_turns_across_while_the_view_is_open() {
    let (mut ed, dir) = diffed("turn", SAVED, NOW);
    ed.execute(":vertical on").unwrap();
    assert_eq!(ed.layout(), crate::zong::Layout::Vertical);
    ed.execute(":diff").unwrap();
    assert_eq!(ed.layout(), crate::zong::Layout::Horizontal);
    assert_eq!(
        ed.status(),
        say!("diff.turned-horizontal", say!("diff.view-opened", 2))
    );
    ed.execute(":diff").unwrap();
    assert_eq!(ed.layout(), crate::zong::Layout::Vertical);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn typing_re_aligns_at_once_and_the_whole_pass_agrees() {
    let (mut ed, dir) = diffed("live", SAVED, NOW);
    ed.execute(":diff").unwrap();
    ed.goto_line(3);
    press(&mut ed, "o");
    for c in "a new line".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    let local = ed.diff_counter();
    assert_eq!(local, Some((2, 2)), "the added lines are one change");
    std::thread::sleep(std::time::Duration::from_millis(160));
    assert_eq!(ed.diff_due_in(), Some(std::time::Duration::ZERO));
    ed.diff_tick();
    assert_eq!(ed.diff_due_in(), None);
    assert_eq!(ed.diff_counter(), local);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn diff_fold_closes_unchanged_runs_as_vim_closes_folds() {
    let (saved, now) = forty(false);
    let (mut ed, dir) = diffed("fold", &saved, &now);
    ed.set_key_preset(crate::KeyPreset::Vim);
    ed.execute(":diff").unwrap();
    assert_eq!(ed.switch_state(":diff-fold"), Some(false));
    ed.execute(":diff-fold").unwrap();
    assert_eq!(ed.status(), say!("diff.fold-on"));
    assert_eq!(ed.switch_state(":diff-fold"), Some(true));
    // The change is line 21 (index 20): lines 0..=16 and 24..=40 are closed
    // folds, three lines kept either side, each drawn as its first line.
    ed.goto_line(21);
    assert_eq!(ed.closed_folds(), vec![(0, 16), (24, 40)]);
    assert!(ed.fold_head(0) && !ed.line_is_folded(0) && ed.line_is_folded(16));
    assert!(!ed.line_is_folded(17) && !ed.line_is_folded(23));
    assert!(ed.fold_head(24) && ed.line_is_folded(40));
    assert!(ed
        .fold_line(24)
        .is_some_and(|l| l.starts_with(&say!("diff.folded", 17))));
    // No filler row stands for a fold.
    assert_eq!(ed.diff_lead(80), crate::wrap::Lead::top(0));
    assert_eq!(ed.diff_pads(80, 23), 0);
    // The other column folds the same runs.
    ed.walk_to_region(crate::window::Direction::Left);
    assert_eq!(ed.cursor_line(), 20);
    assert!(ed.fold_head(0) && ed.line_is_folded(5));
    ed.walk_to_region(crate::window::Direction::Right);
    // `j` and `k` take a closed run as one line, the caret on its row.
    ed.goto_line(24);
    press(&mut ed, "j");
    assert_eq!(ed.cursor_line(), 24);
    assert!(ed.line_is_folded(25), "standing on it leaves it closed");
    press(&mut ed, "k");
    ed.goto_line(18);
    press(&mut ed, "k");
    assert_eq!(ed.cursor_line(), 0);
    // `zo` `zc` `za` open and close the run under the caret; `zR` `zM` all.
    press(&mut ed, "zo");
    assert!(!ed.line_is_folded(1) && ed.line_is_folded(25));
    press(&mut ed, "zc");
    assert!(ed.line_is_folded(1));
    press(&mut ed, "za");
    assert!(!ed.line_is_folded(1));
    press(&mut ed, "zR");
    assert!(ed.closed_folds().is_empty());
    press(&mut ed, "zM");
    assert_eq!(ed.closed_folds(), vec![(0, 16), (24, 40)]);
    // A click on a closed run opens it.
    let at = ed.current_buffer().rope().line_to_char(24);
    ed.point_at(at);
    assert!(!ed.line_is_folded(25) && ed.line_is_folded(1));
    // Off again, everything is back; on again, every run starts closed.
    ed.execute(":diff-fold off").unwrap();
    assert!(ed.closed_folds().is_empty() && !ed.line_is_folded(1));
    ed.execute(":diff-fold on").unwrap();
    assert_eq!(ed.closed_folds(), vec![(0, 16), (24, 40)]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_split_paragraph_draws_the_break_in_both_columns() {
    let (mut ed, dir) = diffed("split", "他走了。她留下。\n", "他走了。\n她留下。\n");
    ed.execute(":diff").unwrap();
    let mark = crate::drawn::Run::new(4, "␊", crate::drawn::Ink::DiffBreak);
    assert!(
        ed.drawn_runs_on_line(0).contains(&mark),
        "at the end of the line split off"
    );
    ed.walk_to_region(crate::window::Direction::Left);
    assert!(
        ed.drawn_runs_on_line(0).contains(&mark),
        "where the cut falls in the old paragraph"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn diff_align_pins_a_line_beside_one_in_the_other_column() {
    let saved = "intro\nfn parse() {\n    read the input\n}\nmiddle part\nend\n";
    let now = "intro\nmiddle part\nfn parse() {\n    read every input\n}\nend\n";
    let (mut ed, dir) = diffed("align", saved, now);
    ed.set_key_preset(crate::KeyPreset::Vim);
    ed.execute(":diff").unwrap();
    let level = |ed: &Editor, o: usize, n: usize| {
        ed.diff_alignment()
            .unwrap()
            .blocks()
            .iter()
            .any(|b| b.old.start == o && b.new.start == n)
    };
    // The old `fn parse` first: it waits, underlined in the gutter.
    ed.walk_to_region(crate::window::Direction::Left);
    ed.goto_line(2);
    ed.execute(":diff-align").unwrap();
    assert_eq!(ed.status(), say!("diff.align-waiting", 2));
    assert_eq!(ed.diff_anchor_at(1), Some(false));
    // The new one pairs it: the two stand level.
    ed.walk_to_region(crate::window::Direction::Right);
    ed.goto_line(3);
    ed.execute(":diff-align").unwrap();
    assert_eq!(ed.status(), say!("diff.align-paired", 2, 3));
    assert_eq!(ed.diff_anchor_at(2), Some(true));
    assert!(level(&ed, 1, 2));
    // A line put in above follows the point down.
    press(&mut ed, "ggOtop");
    ed.on_key(Key::Esc);
    assert_eq!(ed.diff_anchor_at(3), Some(true));
    assert_eq!(ed.diff_anchor_at(2), None);
    // Again on the pinned line takes the point away.
    ed.goto_line(4);
    ed.execute(":diff-align").unwrap();
    assert_eq!(ed.status(), say!("diff.align-removed", 4));
    assert_eq!(ed.diff_anchor_at(3), None);
    // A selection pins both its ends: its first line and the one after.
    ed.walk_to_region(crate::window::Direction::Left);
    ed.goto_line(2);
    press(&mut ed, "Vjj");
    ed.execute(":diff-align").unwrap();
    ed.on_key(Key::Esc);
    assert!(ed.diff_anchor_at(1) == Some(false) && ed.diff_anchor_at(4) == Some(false));
    ed.walk_to_region(crate::window::Direction::Right);
    ed.goto_line(4);
    press(&mut ed, "Vjj");
    ed.execute(":diff-align").unwrap();
    ed.on_key(Key::Esc);
    assert!(level(&ed, 1, 3) && level(&ed, 4, 6));
    // A pair out of order with those is refused.
    ed.goto_line(1);
    ed.execute(":diff-align").unwrap();
    ed.walk_to_region(crate::window::Direction::Left);
    ed.goto_line(6);
    ed.execute(":diff-align").unwrap();
    assert_eq!(ed.status(), say!("diff.align-crosses"));
    ed.execute(":diff-align off").unwrap();
    assert_eq!(ed.status(), say!("diff.align-cleared"));
    assert_eq!(ed.diff_anchor_at(1), None);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_moved_line_says_where_it_went() {
    let saved = "the gate creaked open\nwe walked to the well\nthe sun was low\nthe dog barked twice\nsupper was late\n";
    let now = "the gate creaked open\nthe sun was low\nthe dog barked twice\nwe walked to the well\nsupper was late\n";
    let (mut ed, dir) = diffed("moved", saved, now);
    ed.execute(":diff").unwrap();
    ed.goto_line(4);
    assert_eq!(ed.diff_moved(), Some(say!("diff.moved-from", 2)));
    let ink = ed.diff_ink(3).unwrap();
    assert!(ink.changed && ink.moved && ink.marks.is_empty());
    ed.walk_to_region(crate::window::Direction::Left);
    ed.goto_line(2);
    assert_eq!(ed.diff_moved(), Some(say!("diff.moved-to", 4)));
    ed.goto_line(1);
    assert_eq!(ed.diff_moved(), None);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn diff_swap_puts_the_old_text_on_the_right_and_read_only_goes_with_it() {
    let (mut ed, dir) = diffed("swap", SAVED, NOW);
    ed.execute(":diff-swap").unwrap();
    assert_eq!(ed.status(), say!("diff.not-in-view"));
    ed.execute(":diff").unwrap();
    ed.execute(":diff-swap").unwrap();
    assert_eq!(ed.status(), say!("diff.swapped-right"));
    let columns = ed.diff_columns().unwrap();
    assert_eq!(
        (columns.left.as_str(), columns.right, columns.keys_left),
        ("notes.md", say!("diff.title-saved", "notes.md"), true)
    );
    // The keys go right, to the old text, which is still the read-only copy.
    assert!(!ed.diff_to_column(true), "already in the left column");
    assert!(ed.diff_to_column(false));
    assert!(ed.current_buffer().is_readonly());
    assert_eq!(ed.diff_columns().unwrap().side, crate::align::Side::Old);
    ed.execute(":diff-swap").unwrap();
    assert_eq!(ed.status(), say!("diff.swapped-left"));
    assert!(
        ed.diff_columns().unwrap().keys_left,
        "the copy is on the left again, the keys with it"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn texts_that_differ_only_in_line_endings_say_so() {
    let (mut ed, dir) = diffed("endings", "one\r\ntwo\r\n", "one\ntwo\n");
    ed.execute(":diff").unwrap();
    assert_eq!(ed.status(), say!("diff.view-line-endings"));
    std::fs::remove_dir_all(&dir).ok();
    let (mut ed, dir) = diffed("same", "one\ntwo\n", "one\ntwo\n");
    ed.execute(":diff").unwrap();
    assert_eq!(ed.status(), say!("diff.view-same"));
    std::fs::remove_dir_all(&dir).ok();
}

/// **`m` and `M` in the file tree** are `:diff-mark` and `:diff-marked` on
/// the file under the highlight: the marked one need not be open, and it
/// goes on the left.
#[test]
fn the_file_tree_marks_a_file_and_compares_another_with_it() {
    let dir = tmp().join(format!("yumete-tree-compare-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    std::fs::write(dir.join("first.md"), "the kettle sang\nthe tea went cold\n").unwrap();
    std::fs::write(
        dir.join("second.md"),
        "the kettle sang\nthe tea went quite cold\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Explorer);
    let under = |ed: &Editor| {
        ed.panel(crate::sidebar::Side::Left)
            .and_then(|p| p.file_under_highlight())
    };
    let walk_to = |ed: &mut Editor, name: &str| {
        ed.on_key(Key::Char('g'));
        for _ in 0..10 {
            if under(ed).is_some_and(|p| p.ends_with(name)) {
                return;
            }
            ed.on_key(Key::Char('j'));
        }
        panic!("{name} is not in the tree");
    };
    // Folders come first: the top row is not a file, and is not marked.
    ed.on_key(Key::Char('g'));
    assert!(under(&ed).is_none());
    ed.on_key(Key::Char('m'));
    assert_eq!(ed.status(), say!("diff.tree-not-a-file"));
    walk_to(&mut ed, "first.md");
    ed.on_key(Key::Char('m'));
    assert_eq!(ed.status(), say!("diff.marked", "first.md"));
    walk_to(&mut ed, "second.md");
    ed.on_key(Key::Char('M'));
    assert!(ed.diff_in_view(), "{}", ed.status());
    let columns = ed.diff_columns().unwrap();
    assert_eq!(
        (columns.left.as_str(), columns.right.as_str()),
        ("first.md", "second.md")
    );
    assert!(
        ed.current_buffer()
            .path()
            .is_some_and(|p| p.ends_with("second.md")),
        "the keys on the one compared"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:view-blame` names the commit of the cursor's line**, follows the lines
/// as they move, calls a line typed into not committed, and stays off for a
/// file git does not know.
#[test]
fn blame_follows_the_cursor_line_and_the_edits() {
    let dir = tmp().join(format!("yumete-blame-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| crate::vcs::git_at(&dir, 1_700_000_000, args);
    git(&["init", "-q", "."]);
    let file = dir.join("orchard.md");
    std::fs::write(&file, "apples by the wall\n\npears in the shade\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "Plant the orchard"]);

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    assert!(ed.blame_at_end_of(0).is_none(), "off by default");
    ed.execute("view-blame").unwrap();
    assert!(ed.blame_on(), "{}", ed.status());
    let committed = |ed: &Editor, line: usize| {
        ed.blame_at_end_of(line)
            .map(|c| (c.author.clone(), c.summary.clone()))
    };
    let planted = Some(("Ann Writer".to_string(), "Plant the orchard".to_string()));
    assert_eq!(committed(&ed, 0), planted);
    // Only the cursor's line says it.
    assert!(ed.blame_at_end_of(2).is_none());

    // A line opened above the pears is new; the pears keep their commit.
    ed.goto_line(3);
    press(&mut ed, "Oplums");
    ed.on_key(Key::Esc);
    assert!(ed.blame_at_end_of(2).is_none(), "a new line says nothing");
    ed.goto_line(4);
    assert_eq!(committed(&ed, 3), planted);
    // Typed into, the line is not committed: nothing is said, while typing or after.
    press(&mut ed, "A ripe");
    assert!(
        ed.blame_at_end_of(3).is_none(),
        "nothing while typing in Insert"
    );
    ed.on_key(Key::Esc);
    assert!(
        ed.blame_at_end_of(3).is_none(),
        "a line typed into says nothing"
    );

    // A file git does not track: the switch says so and stays off.
    let loose = dir.join("loose.md");
    std::fs::write(&loose, "a seed\n").unwrap();
    ed.open_file(&loose).unwrap();
    ed.execute("view-blame off").unwrap();
    ed.execute("view-blame on").unwrap();
    assert!(!ed.blame_on());
    assert_eq!(ed.status(), say!("blame.not-in-git"));

    std::fs::remove_dir_all(&dir).ok();
}

/// **`C-w h` and `C-w l` cross the view's two columns before they reach a
/// window beside it**, with a window on either side of the view, under both
/// keymaps; under vim a count crosses first and goes on over the windows
/// with what is left (`2 C-w l` from the old column is the new column, then
/// the window beyond it).
#[test]
fn the_window_keys_cross_the_columns_before_a_window_beside_the_view() {
    for vim in [false, true] {
        for turn in [false, true] {
            let (mut ed, dir) = diffed("cross-beside", SAVED, NOW);
            if vim {
                ed.set_key_preset(crate::KeyPreset::Vim);
            }
            let notes = ed.live_window();
            let other = dir.join("other.md");
            std::fs::write(&other, "elsewhere\n").unwrap();
            ed.execute(&format!(":vsplit {}", other.display())).unwrap();
            if turn {
                ed.rotate_windows(true, 1);
            }
            ed.focus_window(notes);
            ed.execute(":diff").unwrap();
            assert!(ed.diff_in_view());
            let leaves = ed.windows().leaves();
            let other_on_the_right = leaves.iter().position(|&w| w == notes) == Some(0);
            let cw = |ed: &mut Editor, keys: &str| {
                let (count, key) = keys.split_at(keys.len() - 1);
                press(ed, count);
                ed.on_key(Key::Ctrl('w'));
                press(ed, key);
            };
            let what = format!("vim {vim}, other on the right {other_on_the_right}");
            cw(&mut ed, "h");
            assert_eq!(ed.live_window(), notes, "C-w h, {what}");
            assert!(ed.diff_columns().unwrap().keys_left, "C-w h, {what}");
            cw(&mut ed, "l");
            assert_eq!(ed.live_window(), notes, "C-w l, {what}");
            assert!(!ed.diff_columns().unwrap().keys_left, "C-w l, {what}");
            cw(&mut ed, "h");
            if vim {
                // From the old column, two steps: the new column, then
                // the window beyond it if there is one.
                cw(&mut ed, "2l");
                assert!(
                    !ed.diff_columns().is_some_and(|c| c.keys_left),
                    "2 C-w l, {what}"
                );
                assert_eq!(
                    ed.live_window() == notes,
                    !other_on_the_right,
                    "2 C-w l, {what}"
                );
                ed.focus_window(notes);
                cw(&mut ed, "2h");
                assert_eq!(
                    ed.live_window() == notes,
                    other_on_the_right,
                    "2 C-w h, {what}"
                );
            }
            std::fs::remove_dir_all(&dir).ok();
        }
    }
}
