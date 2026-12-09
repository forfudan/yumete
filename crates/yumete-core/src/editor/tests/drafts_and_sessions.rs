//! Recovery copies and drafts, and sessions: what is opened again, and what is
//! remembered between runs.

use super::*;

/// **The throttle grows a trailing edge** (#383).
///
/// `autosave_tick` writes at most once every `SWAP_INTERVAL`. Called only
/// after a keystroke, the last few seconds of typing would wait for the
/// *next* key — and when the writer pauses to think, there is no next key.
/// `autosave_due_in` is what lets the event loop wait with a deadline instead
/// of forever, and it must answer `None` whenever there is nothing a crash
/// could take, or the loop would wake for the rest of the session on a buffer
/// it has nothing to do for.
#[test]
fn the_editor_says_when_a_recovery_copy_is_owed() {
    let dir = tmp().join(format!("yumete-owed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ch1.md");
    std::fs::write(&path, "第一章\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    ed.set_autosave(true);
    assert_eq!(ed.autosave_due_in(), None, "nothing typed, nothing owed");

    // One keystroke, and a copy is owed — at once, because none has been
    // written in this session yet.
    press(&mut ed, "i甲");
    assert_eq!(
        ed.autosave_due_in(),
        Some(std::time::Duration::ZERO),
        "owed, and the throttle has not started"
    );

    // Writing it settles the debt, and the loop may block again. **This is the
    // part that stops the wake-up repeating**: `is_modified` is still true —
    // the document is still unsaved — but the copy now holds what the buffer
    // holds.
    ed.autosave_tick();
    assert!(
        ed.current_buffer().is_modified(),
        "still unsaved, as it should be"
    );
    assert_eq!(ed.autosave_due_in(), None, "the copy is up to date");

    // The next edit owes another one, and now the throttle is running, so it
    // is owed *later* rather than now.
    press(&mut ed, "乙");
    let owed = ed.autosave_due_in().expect("owed again");
    assert!(
        owed > std::time::Duration::ZERO,
        "the throttle has started: {owed:?}"
    );
    assert!(
        owed <= std::time::Duration::from_secs(5),
        "and it is bounded: {owed:?}"
    );

    // Autosave off is the one way to owe nothing while unsaved.
    ed.set_autosave(false);
    assert_eq!(ed.autosave_due_in(), None, "off means off");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **開上次的那一組**：最近的檔、最近的項目、接着上次。
///
/// 最近打開的命令與檔要一下找得到；`:resume` 把上次關掉時的緩衝區全部恢復——
/// 寫到一半要退出更新 yumete 時，這一條最用得上。
#[test]
fn the_recent_lists_are_written_and_read_back() {
    let dir = tmp().join(format!("yumete-recent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (data, work) = (dir.join("data"), dir.join("work"));
    std::fs::create_dir_all(work.join("卷一")).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let one = work.join("卷一").join("初雪.md");
    let two = work.join("後記.md");
    std::fs::write(&one, "那年冬天。\n").unwrap();
    std::fs::write(&two, "後來又下了一場。\n").unwrap();

    let mut ed = Editor::new();
    ed.knows_its_paths(dir.join("config"), data.clone());
    ed.keep_session_in(data.join("sessions"), &work);
    ed.open_file(&one).unwrap();
    ed.open_file(&two).unwrap();
    ed.save_session();

    // **兩份清單都寫出來了**，而且都没有新格式：一行一個。
    assert!(data.join("places.txt").is_file(), "最近的檔");
    assert!(data.join("projects.txt").is_file(), "最近的項目");

    // 最近的檔：全部，與這個項目底下的。
    let all = ed.recent_files(None);
    assert!(all.contains(&two) && all.contains(&one), "{all:?}");
    let here = ed.recent_files(Some(&work.join("卷一")));
    assert_eq!(here, vec![one.clone()], "只列那個子目錄底下的");

    // 最近的項目：這一個就在眼前，所以它自己不在單子上。
    assert_eq!(ed.recent_projects(), vec![work.clone()]);

    // 那個項目的會話裏開着哪幾個——挑選器右邊預覽的就是它。
    let files = ed.session_files_of(&work);
    assert!(files.contains(&two), "{files:?}");

    // **`:resume` 只加不關。** 先關到只剩一個，再 resume，兩個都回來了。
    let mut ed = Editor::new();
    ed.knows_its_paths(dir.join("config"), data.clone());
    ed.keep_session_in(data.join("sessions"), &work);
    ed.open_file(&one).unwrap();
    let before = ed.buffer_count();
    assert!(ed.execute("resume").is_ok(), "{}", ed.status());
    assert!(ed.buffer_count() > before, "加進來了：{}", ed.status());
    assert!(
        (0..ed.buffer_count()).any(|i| {
            ed.show_buffer(i);
            ed.current_buffer().path() == Some(two.as_path())
        }),
        "後記.md 也在"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// #213: a locked buffer must not *take over* a crashed session's draft.
///
/// `:recover` loads the draft as an undoable edit and adopts the swap
/// file, which is deleted on quit. A refusal that only skipped the edit
/// would still have adopted — and thrown the work away.
#[test]
fn a_locked_buffer_keeps_the_draft_it_cannot_open() {
    let dir = tmp().join(format!(
        "yumete-lock-rec-{}-{}",
        std::process::id(),
        "a_locked_buffer_keeps_the_draft_it_cannot_open"
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chapter.md");
    let swap = dir.join(".chapter.md.yumete");
    std::fs::write(&path, "第一稿\n").unwrap();
    std::fs::write(&swap, "第一稿，還有三千字没存的\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.current_buffer_mut().set_readonly(true);
    ed.execute(":recover").unwrap();
    ed.on_key(Key::Char('y'));
    ed.on_key(Key::Char('y'));
    assert!(ed.status().contains("只讀"), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "第一稿\n", "nothing was loaded");
    assert!(
        swap.exists(),
        "and the draft is still there to be recovered"
    );

    // Unlock, and it is all still waiting.
    assert!(ed.execute("readonly").is_ok());
    ed.execute(":recover").unwrap();
    ed.on_key(Key::Char('y'));
    ed.on_key(Key::Char('y'));
    assert!(ed.current_buffer().text().contains("三千字"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_unnamed_buffer_leaves_a_crash_copy_too() {
    // `yumete` with no argument and an hour of typing is an ordinary way to
    // start a scene, so that buffer has a safety net too: recovery copies
    // live beside the file, and there is no file.
    let dir = tmp().join(format!("yumete-drafts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut ed = Editor::new();
    ed.keep_drafts_in(dir.clone());
    ed.set_autosave(true);
    press(&mut ed, "i");
    for c in "那年冬天，山下起了大雪。".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.autosave_tick();
    let draft = ed.current_buffer().scratch_draft().map(|p| p.to_path_buf());
    let draft = draft.expect("an unnamed buffer gets somewhere to keep a copy");
    assert!(draft.exists(), "and the copy is really there");
    assert!(std::fs::read_to_string(&draft).unwrap().contains("大雪"));

    // The session that wrote it does not offer it back to itself.
    assert!(ed.orphan_drafts().is_empty());

    // The next session finds it — nothing else ever would, since there is
    // no file whose name would lead you to it.
    let mut next = Editor::new();
    next.keep_drafts_in(dir.clone());
    // Pretend it was another session's.
    let orphan = dir.join("scratch-1-0.yumete");
    std::fs::rename(&draft, &orphan).unwrap();
    assert_eq!(next.orphan_drafts(), vec![orphan.clone()]);
    next.announce_recovery();
    assert!(
        next.status().contains(&say!("recover.drafts-waiting", 1)),
        "{}",
        next.status()
    );

    // `:recover` opens it as a buffer of its own, and takes the file away
    // so the next launch does not offer it again.
    next.execute("recover").unwrap();
    assert!(next.status().contains("1 份"), "{}", next.status());
    // An empty scratch buffer is replaced rather than added to, which is
    // what makes the very first launch of a recovering session land
    // straight on the draft.
    assert!(next.current_buffer().text().contains("大雪"));
    assert!(next.current_buffer().display_name().starts_with("草稿"));
    assert!(!orphan.exists());
    assert!(next.orphan_drafts().is_empty());

    std::fs::remove_dir_all(&dir).ok();
}

/// `:recover` with `autosave = false` keeps a copy before it deletes one.
///
/// The old comment said the file could go because「it is written again
/// immediately, because the buffer is modified」— true only with autosave on.
/// `autosave_tick` returns on its first line when it is off, and
/// `[editor] autosave = false` is a documented setting. So `:recover` deleted
/// the only copy of a crashed session's work and left the text in memory
/// alone: one closed terminal and yumete had destroyed it itself.
#[test]
fn recovering_with_autosave_off_still_leaves_a_copy() {
    let dir = tmp().join(format!("yumete-recover-off-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let orphan = dir.join("scratch-1-0.yumete");
    std::fs::write(&orphan, "那年冬天，山下起了大雪。\n").unwrap();

    let mut ed = Editor::new();
    ed.keep_drafts_in(dir.clone());
    ed.set_autosave(false);
    assert_eq!(ed.orphan_drafts(), vec![orphan.clone()]);
    ed.execute("recover").unwrap();
    assert!(ed.current_buffer().text().contains("大雪"));

    // The text is now in exactly one place on disk — a different name, but a
    // place, never none.
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            std::fs::read_to_string(p)
                .map(|t| t.contains("大雪"))
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(left.len(), 1, "one copy, not zero and not two: {left:?}");
    // …and it is not the file it was offered from, so the next launch does
    // not offer the same work twice.
    assert!(!orphan.exists());
    assert!(ed.orphan_drafts().is_empty());

    std::fs::remove_dir_all(&dir).ok();
}

/// **自動存檔開着的時候也一樣**。
///
/// Warning: 判斷不許寫成 `self.autosave || { 寫一份 }`——自動存檔出廠開着，那個
/// `||` 一路短路，**替代的那一份根本不寫，而舊的照樣刪了**。「待會兒自動存檔那一
/// 拍會寫」靠不住：那一拍最遠在五秒之後，這五秒裏那段文字一份都没有。
#[test]
fn recovering_with_autosave_on_leaves_a_copy_too() {
    let dir = tmp().join(format!("yumete-recover-on-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let orphan = dir.join("scratch-1-0.yumete");
    std::fs::write(&orphan, "那年冬天，山下起了大雪。\n").unwrap();

    let mut ed = Editor::new();
    ed.keep_drafts_in(dir.clone());
    ed.set_autosave(true);
    assert_eq!(ed.orphan_drafts(), vec![orphan.clone()]);
    ed.execute("recover").unwrap();
    assert!(ed.current_buffer().text().contains("大雪"));

    // 盤上**當場**就有一份——不是等那一拍。
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            std::fs::read_to_string(p)
                .map(|t| t.contains("大雪"))
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(left.len(), 1, "一份，不是零份：{left:?}");
    assert!(!orphan.exists());
    assert!(ed.orphan_drafts().is_empty());

    std::fs::remove_dir_all(&dir).ok();
}

/// **鎖住的那一趟裏，連「丟棄恢復文件」也按不動**。
///
/// `y` 那一條路有 `refuse_readonly`，`d` 也要有——否則唯一按得動的是毀掉那一格。
#[test]
fn a_readonly_run_cannot_throw_the_draft_away_either() {
    let dir = tmp().join(format!("yumete-rodrop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("r.md");
    std::fs::write(&file, "r text\n").unwrap();
    let draft = dir.join(".r.md.yumete.900001");
    std::fs::write(&draft, "draft of r\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute("readonly").unwrap();
    // 離屏這一支不走 `announce_recovery`，`:recover` 擺的是同一問。
    ed.execute("recover").unwrap();
    assert!(ed.query().is_some(), "那一問該在：{}", ed.status());
    ed.answer_query(Key::Char('d'));
    assert!(draft.exists(), "鎖住的時候不許刪草稿");
    assert!(ed.status().contains("只讀"), "{}", ed.status());

    // 解開之後照舊刪得掉。
    ed.execute("readonly").unwrap();
    ed.execute("recover").unwrap();
    ed.answer_query(Key::Char('d'));
    assert!(!draft.exists(), "解開之後該刪得動");

    std::fs::remove_dir_all(&dir).ok();
}

/// **一個站着的草稿問題跟着緩衝走，不跟着屏幕走**（否則會丟字）。
///
/// 第二問站着的時候換一份檔，面板不許原封不動留着問 `b.md`，而按 `y` 換掉的是屏
/// 幕上那一份 `a.md`。
#[test]
fn a_standing_recover_question_is_dropped_when_the_buffer_changes() {
    let dir = tmp().join(format!("yumete-askwho-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.md"), dir.join("b.md"));
    std::fs::write(&a, "A disk text\n").unwrap();
    std::fs::write(&b, "B disk text\n").unwrap();
    std::fs::write(dir.join(".a.md.yumete.900001"), "AAAA draft of a\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    ed.open_file(&b).unwrap();
    // b.md 没有草稿，所以翻到它的時候没有問題站着。
    assert!(ed.query().is_none(), "b.md 没草稿，不該有問題");

    // 翻回 a.md：第一問擺出來，按 `y` 進第二問。
    ed.show_buffer_at(0);
    assert!(ed.query().is_some(), "a.md 有草稿，該問");
    ed.answer_query(Key::Char('y'));
    assert!(ed.query().is_some(), "第二問");

    // 第二問還站着就換到 b.md——問題要跟着走掉。
    ed.show_buffer_at(1);
    assert!(ed.query().is_none(), "問 a.md 的面板不許留在 b.md 的屏幕上");
    // 而且 b.md 一個字没動。
    ed.answer_query(Key::Char('y'));
    assert_eq!(ed.current_buffer().text(), "B disk text\n");

    std::fs::remove_dir_all(&dir).ok();
}

/// **A preview tab's line names no file**: `preview\tmarkdown\t…` is not
/// the path `preview`, so a file of that name in the working directory is
/// not opened on a restore.
#[test]
fn a_session_s_preview_line_is_not_a_file_named_preview() {
    let text = "/書/ch01.md\n/書/ch02.md\t7\npreview\tmarkdown\t/書/ch01.md\n";
    let paths: Vec<_> = super::session::session_paths(text).collect();
    assert_eq!(
        paths,
        [
            std::path::PathBuf::from("/書/ch01.md"),
            std::path::PathBuf::from("/書/ch02.md")
        ]
    );
}

#[test]
fn the_session_opens_again_what_was_open() {
    // Five `:open`s every morning is five too many.
    let dir = tmp().join(format!("yumete-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("state")).unwrap();
    let one = dir.join("ch01.md");
    let two = dir.join("ch02.md");
    std::fs::write(&one, "一\n二\n三\n四\n").unwrap();
    std::fs::write(&two, "甲\n乙\n丙\n").unwrap();

    // The line each file was left on is `places.txt`'s, in the data
    // directory; the session holds only which files.
    let fresh = |dir: &std::path::Path| {
        let mut ed = Editor::new();
        ed.knows_its_paths(dir.join("config.toml"), dir.join("state"));
        ed.keep_session_in(dir.join("sessions"), dir);
        ed
    };
    let mut ed = fresh(&dir);
    ed.open_file(&one).unwrap();
    ed.goto_line(3);
    ed.open_file(&two).unwrap();
    ed.goto_line(2);
    ed.save_session();
    let written: Vec<_> = std::fs::read_dir(dir.join("sessions"))
        .unwrap()
        .flatten()
        .collect();
    let session = std::fs::read_to_string(written[0].path()).unwrap();
    assert!(
        !session.contains('\t'),
        "paths only, the lines are places.txt's: {session:?}"
    );

    // A new morning.
    let mut ed = fresh(&dir);
    assert_eq!(ed.restore_session(), 2);
    assert_eq!(ed.buffer_count(), 2);
    // Each at the line it was left on.
    ed.open_file(&one).unwrap();
    assert_eq!(ed.cursor_line(), 2, "ch01 was left on line 3");
    ed.open_file(&two).unwrap();
    assert_eq!(ed.cursor_line(), 1, "ch02 on line 2");

    // A run with only a scratch buffer, typed into and left with `:q!`,
    // keeps the last session rather than wiping it.
    let mut ed = fresh(&dir);
    press(&mut ed, "ihello");
    ed.on_key(Key::Esc);
    ed.save_session();
    let mut ed = fresh(&dir);
    assert_eq!(
        ed.restore_session(),
        2,
        "the session before the scratch run"
    );

    // A file that has since been deleted is simply not opened — a
    // convenience does not get to put an error on the screen every morning.
    std::fs::remove_file(&two).unwrap();
    let mut ed = fresh(&dir);
    assert_eq!(ed.restore_session(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

/// The view a session keeps is written beside it and run again before its
/// files come back; the theme lines fold into one request.
#[test]
fn the_session_brings_back_how_the_page_looked() {
    let dir = tmp().join(format!("yumete-session-view-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("state")).unwrap();
    let one = dir.join("ch01.md");
    std::fs::write(&one, "一\n二\n").unwrap();
    let fresh = |dir: &std::path::Path| {
        let mut ed = Editor::new();
        ed.knows_its_paths(dir.join("config.toml"), dir.join("state"));
        ed.keep_session_in(dir.join("sessions"), dir);
        ed
    };
    let mut ed = fresh(&dir);
    ed.open_file(&one).unwrap();
    ed.keep_view(vec![
        "view-focus on".into(),
        "view-pages-vertical 3".into(),
        "theme heibai".into(),
        "theme-mode light".into(),
    ]);
    ed.save_session();

    let mut ed = fresh(&dir);
    assert!(!ed.focus());
    assert_eq!(ed.restore_session(), 1);
    assert!(ed.focus());
    assert_eq!(ed.pages_vertical(), 3);
    assert!(
        ed.take_theme_replayed(),
        "answered without a word over the resume's"
    );
    assert_eq!(
        ed.take_theme_request(),
        Some((
            Some("heibai".to_string()),
            Some(crate::command::Mood::Light)
        )),
        "one request, the name and the mood"
    );

    // `:theme` typed is answered aloud.
    ed.execute(":theme heibai").unwrap();
    assert!(!ed.take_theme_replayed());

    // Nothing differs from the config: the view file goes.
    let mut ed = fresh(&dir);
    ed.open_file(&one).unwrap();
    ed.keep_view(Vec::new());
    ed.save_session();
    let mut ed = fresh(&dir);
    ed.restore_session();
    assert!(!ed.focus());

    // No file left to bring back: the view is not run either.
    let mut ed = fresh(&dir);
    ed.open_file(&one).unwrap();
    ed.keep_view(vec!["view-focus on".into()]);
    ed.save_session();
    std::fs::remove_file(&one).unwrap();
    let mut ed = fresh(&dir);
    assert_eq!(ed.restore_session(), 0);
    assert!(
        !ed.focus(),
        "a session with nothing to open leaves the page alone"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// `[editor] remember = false` / `--private`: nothing about where this
/// editor has been is written, and nothing from before is read.
#[test]
fn an_editor_that_does_not_remember_leaves_nothing_behind() {
    let dir = tmp().join(format!("yumete-private-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let one = dir.join("ch01.md");
    std::fs::write(&one, "一\n二\n三\n").unwrap();
    // What an earlier, remembering run left: line 3, and a session.
    let mut ed = Editor::new();
    ed.knows_its_paths(dir.join("config.toml"), dir.join("state"));
    ed.keep_session_in(dir.join("sessions"), &dir);
    ed.open_file(&one).unwrap();
    ed.goto_line(3);
    ed.save_session();
    let before = std::fs::read_to_string(dir.join("state").join("places.txt")).unwrap();

    let mut ed = Editor::new();
    ed.knows_its_paths(dir.join("config.toml"), dir.join("state"));
    ed.set_remembering(false);
    ed.keep_session_in(dir.join("sessions"), &dir);
    assert_eq!(ed.restore_session(), 0, "the old session is not read");
    ed.open_file(&one).unwrap();
    assert_eq!(ed.cursor_line(), 0, "nor the old line");
    assert!(ed.recent_files(None).is_empty() && ed.recent_projects().is_empty());
    ed.goto_line(2);
    ed.save_session();
    assert_eq!(
        std::fs::read_to_string(dir.join("state").join("places.txt")).unwrap(),
        before,
        "and nothing new is written"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **兩份没有名字的草稿不許共用一個檔**（否則會丟字）。
///
/// 草稿的名字不按緩衝**排在第幾個**取：那個名字是黏住的、下標不是——關掉前面一
/// 份，後面的往前挪，新開的那一份正好落在空出來的下標上，兩份緩衝往同一個檔上
/// 寫，後存的蓋掉先存的。`Buffer::id` 自己的文檔寫着「下標會變，號不會」。
#[test]
fn two_unnamed_drafts_never_share_a_file() {
    let dir = tmp().join(format!("yumete-two-drafts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut ed = Editor::new();
    ed.keep_drafts_in(dir.clone());

    // 兩份没有名字的草稿，中間關掉一份別的——下標會動。
    ed.on_key(Key::Char('i'));
    for c in "甲甲甲".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.execute(":new").unwrap();
    ed.on_key(Key::Char('i'));
    for c in "乙乙乙".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    // 名字是在「要存草稿了」那一刻取的。
    ed.rescue_drafts();

    // 這一支在 `mod tests` 裏，和 `Editor` 同一個 crate——直接看那張單子。
    let names: Vec<String> = ed
        .buffers
        .iter()
        .filter_map(|b| b.scratch_draft().map(|p| p.display().to_string()))
        .collect();
    assert_eq!(names.len(), 2, "兩份草稿各有一個名字：{names:?}");
    assert_ne!(names[0], names[1], "兩份不許共用一個檔：{names:?}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn recover_loads_the_draft_and_undo_takes_it_back() {
    let dir = tmp().join(format!("yumete-rec-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chapter.md");
    std::fs::write(&path, "第一稿\n").unwrap();
    std::fs::write(dir.join(".chapter.md.yumete"), "第一稿，寫了更多\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    // The draft is not loaded on its own — the writer is asked about it.
    assert_eq!(ed.current_buffer().text(), "第一稿\n");
    ed.announce_recovery();
    assert!(ed.query().is_some(), "開檔就問");
    // 暫時不管，然後再用 `:recover` 把它叫回來。
    ed.on_key(Key::Esc);
    assert_eq!(ed.status(), say!("recover.left-for-now"));

    // **兩問纔換得了**：恢復 → 直接恢復。
    ed.execute(":recover").unwrap();
    assert!(ed.query().is_some(), ":recover 擺出那一問");
    assert_eq!(
        ed.current_buffer().text(),
        "第一稿\n",
        "問的時候一個字都還没動"
    );
    ed.on_key(Key::Char('y'));
    assert!(ed.query().is_some(), "選了恢復，再問一次");
    assert_eq!(ed.current_buffer().text(), "第一稿\n");
    ed.on_key(Key::Char('y'));
    assert!(ed.query().is_none());
    assert_eq!(ed.current_buffer().text(), "第一稿，寫了更多\n");
    // Recovering is an ordinary edit, so it can be taken back.
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "第一稿\n");
    // **可是撤回之後這一份不許報「乾淨」**（否則會丟字）。
    //
    // `adopt_draft` 剛剛把草稿檔刪了，而撤回一步正好退到棧底——棧底的正文和盤上
    // 一樣，報乾淨的話 `[+]` 不亮、`:q` 一聲不響地走人，崩掉那一輪寫的
    // 東西哪裏都没有了。盤上那一份和緩衝裏這一份一樣不一樣是另一回事：**那份草稿
    // 已經不在了**，所以在存檔之前這一份就是唯一的一份。
    assert!(
        ed.current_buffer().is_modified(),
        "草稿已經刪了，這一份就是唯一的一份——不許說乾淨"
    );

    // Loading it takes it over: there is nothing left waiting — and with
    // no drafts from a crashed session either, it says so about this file.
    ed.execute(":recover").unwrap();
    assert!(
        ed.status()
            .contains(&say!("recover.no-draft-for-this-file")),
        "{}",
        ed.status()
    );
    assert!(ed.query().is_none(), "没有草稿就没有那一問");

    // 丟掉草稿走的是面板那一格（没有 `:recover!`）。
    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.execute(":recover").unwrap();
    ed.on_key(Key::Char('d'));
    assert!(!dir.join(".chapter.md.yumete").exists());

    std::fs::remove_dir_all(&dir).ok();
}

/// A draft this session did not write is somebody's unrecovered work. Three
/// things must not touch it: quitting, `:q!`, and the next keystroke.
#[test]
fn an_untaken_draft_survives_quitting_and_typing() {
    let dir = tmp().join(format!("yumete-keep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chapter.md");
    let swap = dir.join(".chapter.md.yumete");
    std::fs::write(&path, "第一稿\n").unwrap();
    std::fs::write(&swap, "第一稿加上三千字没存的\n").unwrap();

    // Typing does not write over it.
    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "X");
    ed.on_key(Key::Esc);
    ed.autosave_tick();
    assert_eq!(
        std::fs::read_to_string(&swap).unwrap(),
        "第一稿加上三千字没存的\n",
        "one keystroke erased the draft the crash left behind"
    );

    // Neither does going to look at the file somewhere else.
    assert_eq!(ed.execute(":q!").unwrap(), CommandOutcome::Quit);
    assert!(swap.exists(), "quitting deleted an unrecovered draft");

    // Only saying so does — 面板上的「丟棄恢復文件」那一格。
    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.execute(":recover").unwrap();
    ed.on_key(Key::Char('d'));
    assert!(!swap.exists());

    std::fs::remove_dir_all(&dir).ok();
}

/// **恢復要在開檔那一刻決定，而且要答兩次**。
///
/// 恢復必須在使用者重新打開這個檔的時候立刻決定——打了 800 個字之後再按恢復是不
/// 對的，它一按就把屏幕上的正文整個換掉。所以開檔不只在狀態欄寫一句，也没有一個
/// 永遠按得下去的 `:recover`。
#[test]
fn a_draft_is_decided_when_the_file_is_opened_and_takes_two_answers() {
    let dir = tmp().join(format!("yumete-ask-rec-{}", std::process::id()));
    let fresh = |dir: &std::path::Path| {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join("chapter.md");
        std::fs::write(&path, "第一稿\n").unwrap();
        std::fs::write(dir.join(".chapter.md.yumete"), "第一稿，還有三千字\n").unwrap();
        path
    };

    // 開檔就問，而問的時候一個字都還没動。
    let path = fresh(&dir);
    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.announce_recovery();
    let asked = ed.query().expect("開檔就把那一問擺出來");
    assert_eq!(asked.title, say!("recover.ask-title"));
    assert_eq!(asked.choices.len(), 3);
    assert_eq!(ed.current_buffer().text(), "第一稿\n");

    // 暫時不管：草稿留着，:recover 回來問同樣三個。
    ed.on_key(Key::Esc);
    assert!(ed.query().is_none());
    assert!(dir.join(".chapter.md.yumete").exists());
    ed.execute(":recover").unwrap();
    assert_eq!(
        ed.query().expect("再問一次").title,
        say!("recover.ask-title")
    );

    // 丟棄恢復文件。
    ed.on_key(Key::Char('d'));
    assert!(ed.query().is_none());
    assert!(!dir.join(".chapter.md.yumete").exists(), "草稿丟掉了");
    assert_eq!(ed.current_buffer().text(), "第一稿\n", "正文一個字没動");

    // 恢復 → 打開對比：看得見差別，而稿子和草稿都原封不動。
    let path = fresh(&dir);
    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.execute(":recover").unwrap();
    ed.on_key(Key::Char('y'));
    assert_eq!(
        ed.query().expect("第二問").title,
        say!("recover.confirm-title")
    );
    ed.on_key(Key::Char('d'));
    assert!(ed.query().is_none());
    assert!(dir.join(".chapter.md.yumete").exists(), "對比不動草稿");
    assert!(
        ed.current_buffer().text().contains("三千字"),
        "對比開在自己那一個緩衝裏：{}",
        ed.current_buffer().text()
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// **一次只問眼前這一個，翻過去再問那一個**。
///
/// 開檔時狀態欄不把每一個有草稿的檔名拼成一句話：別的檔不關眼前的事，十幾個檔一
/// 行放不下，而每一份自己有面板。
#[test]
fn each_file_with_a_draft_is_asked_about_when_you_turn_to_it() {
    // Its own folder: `two_unnamed_drafts_never_share_a_file` has the same
    // name, and each run would remove the other's drafts.
    let dir = tmp().join(format!("yumete-draft-per-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for n in ["a", "b"] {
        std::fs::write(dir.join(format!("{n}.md")), format!("{n} 第一稿\n")).unwrap();
        std::fs::write(
            dir.join(format!(".{n}.md.yumete")),
            format!("{n} 還有三千字\n"),
        )
        .unwrap();
    }

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", dir.join("a.md").display()))
        .unwrap();
    ed.execute(&format!(":open {}", dir.join("b.md").display()))
        .unwrap();
    // 眼前是 b，問的就是 b；狀態欄不去列 a。
    let asked = ed.query().expect("眼前這一個要問");
    assert!(asked.body.contains("b.md"), "{}", asked.body);
    assert!(!asked.body.contains("a.md"), "{}", asked.body);

    // 暫時不管，翻到 a，a 自己的那一問站出來。
    ed.on_key(Key::Esc);
    assert!(ed.query().is_none());
    ed.execute(":buffer-previous").unwrap();
    let asked = ed.query().expect("翻過去就問那一個");
    assert!(asked.body.contains("a.md"), "{}", asked.body);

    // 說過「暫時不管」的不再自己站出來——翻回 b 不再問。
    ed.on_key(Key::Esc);
    ed.execute(":buffer-next").unwrap();
    assert!(ed.query().is_none(), "答過一次就別每翻一回問一回");
    // 但明打 `:recover` 就是在要那一問。
    ed.execute(":recover").unwrap();
    assert!(ed.query().is_some(), ":recover 不看那一格");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn quitting_takes_the_recovery_copies_with_it() {
    let dir = tmp().join(format!("yumete-recq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("draft.md");
    std::fs::write(&path, "初稿\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "改");
    ed.on_key(Key::Esc);
    ed.current_buffer_mut().write_swap().unwrap();
    let swap = dir.join(format!(".draft.md.{}.yumete-swp", std::process::id()));
    assert!(swap.exists());

    // `:q!` is the writer discarding these changes; offering them back on
    // the next open would undo that decision for them.
    assert_eq!(ed.execute(":q!").unwrap(), CommandOutcome::Quit);
    assert!(!swap.exists());

    std::fs::remove_dir_all(&dir).ok();
}

/// **An editor that does not read drafts (`--shot`) passes over a recovery
/// copy left on disk** and leaves it there: no question on opening, no
/// unnamed drafts counted, and the copy still waiting for an editor that
/// reads them.
#[test]
fn an_editor_not_reading_drafts_passes_over_a_left_copy() {
    let dir = tmp().join(format!("yumete-shotdraft-{}", std::process::id()));
    let drafts = dir.join("drafts");
    std::fs::create_dir_all(&drafts).unwrap();
    let path = dir.join("a.md");
    std::fs::write(&path, "one\n").unwrap();
    let swap = dir.join(".a.md.999991.yumete-swp");
    std::fs::write(&swap, "one\nunsaved\n").unwrap();
    std::fs::write(drafts.join("scratch-999991-1.yumete-swp"), "lost\n").unwrap();
    for reads in [true, false] {
        let mut ed = Editor::new();
        ed.keep_drafts_in(drafts.clone());
        ed.set_reading_drafts(reads);
        ed.open_file(&path).unwrap();
        assert_eq!(
            ed.current_buffer().draft_wants_asking(),
            reads,
            "reads {reads}"
        );
        assert_eq!(
            ed.orphan_drafts().len(),
            usize::from(reads),
            "reads {reads}"
        );
        assert!(swap.exists(), "reads {reads}: the copy stays on disk");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **A hundred dirty chapters do not stop the typing** (#317).
///
/// `autosave_tick` runs in the input thread. Writing a recovery copy of every
/// modified buffer on every round would mean, after a whole-book `:replace`,
/// a hundred serialisations and two hundred fsyncs between one keystroke and
/// the next — measured at 1.593 s. So the round is budgeted, and what it
/// cannot get to waits for the next one; the buffer being typed into is the
/// one that never waits.
#[test]
fn a_round_of_recovery_copies_is_bounded_and_the_backlog_drains() {
    let dir = tmp().join(format!("yumete-swap-budget-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let body = "雪".repeat(23_000); // a 70 KB chapter, at the small end
    let mut ed = Editor::new();
    for i in 0..100 {
        let path = dir.join(format!("ch{i:03}.md"));
        std::fs::write(&path, format!("{body}\n")).unwrap();
        ed.execute(&format!(":open {}", path.display())).unwrap();
    }
    ed.set_autosave(true);
    for i in 0..100 {
        ed.show_buffer_at(i);
        ed.on_key(Key::Char('i'));
        ed.on_key(Key::Char('甲'));
        ed.on_key(Key::Esc);
    }
    let drafts = || {
        std::fs::read_dir(&dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains(".yumete")
            })
            .count()
    };

    // Warning: **What a round may cost is measured, not assumed** (#511). The budget
    // is 30 ms, but a round is *guaranteed* one other buffer whatever the clock
    // says — otherwise a backlog never drains — so its floor is one write of
    // one chapter, and how long that takes is the disk's business: a CI
    // runner can take 329 ms for it, so a hard 250 ms bound would go red with
    // the code doing exactly what it is written to do. The invariant this test is
    // for is 「a round costs about one chapter, not a hundred」, so one chapter
    // is what it is weighed against.
    let one = {
        let path = dir.join("yardstick.md");
        std::fs::write(&path, format!("{body}\n")).unwrap();
        ed.execute(&format!(":open {}", path.display())).unwrap();
        ed.on_key(Key::Char('i'));
        ed.on_key(Key::Char('乙'));
        ed.on_key(Key::Esc);
        let at = ed.buffers.len() - 1;
        let t = std::time::Instant::now();
        ed.buffers[at]
            .write_swap()
            .expect("the yardstick is writable");
        t.elapsed()
    };
    // Twenty chapters, not six: a Windows release runner can take over a
    // second for one round against a 117 ms yardstick, a disk stall the
    // yardstick does not see. A round that wrote all hundred would cost a
    // hundred, so twenty still tells the two apart.
    let bound = (one * 20).max(std::time::Duration::from_millis(500));

    ed.show_buffer_at(7);
    let started = std::time::Instant::now();
    ed.autosave_tick();
    let first = started.elapsed();
    assert!(
        first < bound,
        "one round held up the keyboard for {first:?} (one chapter costs {one:?})"
    );
    assert!(
        dir.join(format!(".ch007.md.{}.yumete-swp", std::process::id()))
            .exists(),
        "the chapter being typed into is never the one that waits"
    );
    if ed.swap_backlog {
        let due = ed.autosave_due_in().expect("copies are still owed");
        assert!(
            due <= std::time::Duration::from_millis(150),
            "a backlog is not five seconds away: {due:?}"
        );
    }

    // Round by round, and every one of them cheap. `last_swap` is what the
    // clock would otherwise make this test sit and wait for.
    let mut rounds = 1;
    while ed.swap_backlog {
        ed.last_swap = None;
        let t = std::time::Instant::now();
        ed.autosave_tick();
        let took = t.elapsed();
        assert!(
            took < bound,
            "round {rounds} held up the keyboard for {took:?} \
             (one chapter costs {one:?})"
        );
        rounds += 1;
        assert!(rounds < 400, "the backlog is not draining");
    }
    // 101: the hundred chapters and the yardstick.
    assert_eq!(drafts(), 101, "every chapter is insured by the end");
    assert_eq!(ed.autosave_due_in(), None, "and nothing is owed after that");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **A copy that already holds what the buffer holds is not written again**
/// (#317).
///
/// The old round asked `is_modified`, which stays true until the document is
/// *saved* — so a book left unsaved was rewritten in full every five seconds
/// for the rest of the session, with nothing having changed in any of it. The
/// question is `draft_is_stale`: has anything happened since the copy.
#[test]
fn a_recovery_copy_that_is_current_is_not_written_again() {
    let dir = tmp().join(format!("yumete-swap-idle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut ed = Editor::new();
    for i in 0..8 {
        let path = dir.join(format!("ch{i}.md"));
        std::fs::write(&path, "第一章\n").unwrap();
        ed.execute(&format!(":open {}", path.display())).unwrap();
    }
    ed.set_autosave(true);
    for i in 0..8 {
        ed.show_buffer_at(i);
        ed.on_key(Key::Char('i'));
        ed.on_key(Key::Char('甲'));
        ed.on_key(Key::Esc);
    }
    while {
        ed.last_swap = None;
        ed.autosave_tick();
        ed.swap_backlog
    } {}
    for i in 0..8 {
        assert!(dir
            .join(format!(".ch{i}.md.{}.yumete-swp", std::process::id()))
            .exists());
        std::fs::remove_file(dir.join(format!(".ch{i}.md.{}.yumete-swp", std::process::id())))
            .unwrap();
    }

    // Nothing has been typed since, so nothing is owed and nothing is written
    // — the deleted copies stay deleted.
    assert_eq!(ed.autosave_due_in(), None, "unsaved, but nothing has moved");
    for _ in 0..3 {
        ed.last_swap = None;
        ed.autosave_tick();
    }
    for i in 0..8 {
        assert!(
            !dir.join(format!(".ch{i}.md.{}.yumete-swp", std::process::id()))
                .exists(),
            "chapter {i} was written again with nothing having changed in it"
        );
    }

    // One keystroke in one chapter, and that one alone is written.
    ed.show_buffer_at(5);
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('乙'));
    ed.on_key(Key::Esc);
    ed.last_swap = None;
    ed.autosave_tick();
    for i in 0..8 {
        assert_eq!(
            dir.join(format!(".ch{i}.md.{}.yumete-swp", std::process::id()))
                .exists(),
            i == 5,
            "chapter {i}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// The session keeps the windows: the tree, each window's file and place,
/// which window has the keys, the sidebars open. A window whose file has gone
/// is not rebuilt, and its half goes to its neighbour.
#[test]
fn a_session_brings_the_windows_back() {
    use crate::sidebar::Side;
    use crate::window::{Split, Step};
    let dir = tmp().join(format!("yumete-session-windows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (data, work) = (dir.join("data"), dir.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let a = work.join("a.md");
    let b = work.join("b.md");
    std::fs::write(&a, "first line\nsecond line\n").unwrap();
    std::fs::write(&b, "other file\nwith two lines\n").unwrap();
    let fresh = || {
        let mut ed = Editor::new();
        ed.knows_its_paths(dir.join("config"), data.clone());
        ed.keep_session_in(data.join("sessions"), &work);
        ed
    };

    let mut ed = fresh();
    ed.open_file(&a).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    ed.execute(&format!(":open {}", b.display())).unwrap();
    ed.on_key(Key::Char('j'));
    let at_b = ed.cursor();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('k'));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('e'));
    assert!(ed.panel(Side::Left).is_some());
    assert_eq!(ed.panel_focus(), None);
    let steps = ed.windows().steps();
    let keys_at = ed.windows().index_of(ed.live_window());
    ed.save_session();

    let mut back = fresh();
    assert!(back.restore_session() > 0);
    back.restore_windows();
    let shape = |ed: &Editor| {
        ed.windows()
            .steps()
            .into_iter()
            .map(|s| match s {
                Step::Window(_) => None,
                Step::Split(how, _) => Some(how),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shape(&back),
        [Some(Split::Beside), None, Some(Split::Below), None, None]
    );
    assert_eq!(
        back.windows().len(),
        steps
            .iter()
            .filter(|s| matches!(s, Step::Window(_)))
            .count()
    );
    assert_eq!(
        back.windows().index_of(back.live_window()),
        keys_at,
        "the keys where they were"
    );
    assert!(back
        .current_buffer()
        .path()
        .is_some_and(|p| p.ends_with("b.md")));
    assert_eq!(back.cursor(), at_b, "and at the same place");
    let first = back.windows().leaves()[0];
    let shown = back
        .pane_of(first)
        .and_then(|p| back.buffer_with(p.buffer))
        .unwrap();
    assert!(
        back.buffers[shown]
            .path()
            .is_some_and(|p| p.ends_with("a.md")),
        "the first window shows a.md"
    );
    assert!(back.panel(Side::Left).is_some(), "the sidebar is open");
    assert_eq!(back.panel_focus(), None);

    // The keys in the sidebar come back there.
    back.on_key(Key::Ctrl('w'));
    back.on_key(Key::Char('E'));
    assert_eq!(back.panel_focus(), Some(Side::Left));
    back.save_session();
    let mut side = fresh();
    assert!(side.restore_session() > 0);
    side.restore_windows();
    assert_eq!(side.panel_focus(), Some(Side::Left));
    assert_eq!(side.windows().len(), 3);

    // b.md gone: both of its windows go, and a.md has the page.
    std::fs::remove_file(&b).unwrap();
    let mut gone = fresh();
    assert!(gone.restore_session() > 0);
    gone.restore_windows();
    assert_eq!(gone.windows().len(), 1);
    assert!(gone
        .current_buffer()
        .path()
        .is_some_and(|p| p.ends_with("a.md")));

    // One window and no sidebar: nothing kept.
    let mut one = fresh();
    one.open_file(&a).unwrap();
    one.save_session();
    assert!(!std::fs::read_dir(data.join("sessions")).unwrap().any(|e| e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .ends_with(".windows.txt")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The session keeps the folds**: each window's, a fold made with `zf` by
/// its lines, a closed heading by its text.
#[test]
fn the_session_keeps_the_folds() {
    let dir = tmp().join(format!("yumete-session-folds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (work, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let a = work.join("a.md");
    std::fs::write(&a, "# 一\n\n甲。\n\n# 二\n\n乙。\n丙。\n丁。\n").unwrap();
    let fresh = || {
        let mut ed = Editor::new();
        ed.knows_its_paths(dir.join("config"), data.clone());
        ed.keep_session_in(data.join("sessions"), &work);
        ed.execute(":keymap vim").unwrap();
        ed
    };
    let mut ed = fresh();
    ed.open_file(&a).unwrap();
    press(&mut ed, "ggzc7Gzfj");
    assert!(ed.fold_head(0) && ed.fold_head(6));
    ed.save_session();

    let mut back = fresh();
    assert!(back.restore_session() > 0);
    back.restore_windows();
    assert!(back.fold_head(0), "the closed heading");
    assert!(back.fold_head(6) && back.line_is_folded(7), "the zf fold");
    assert!(!back.fold_head(4), "the open heading stays open");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A window dropped on the way back takes no folds with it**: the folds are
/// kept by each window's place in the tree, and the window above whose file
/// went must not hand its place, and the next window's folds, to the wrong
/// one.
#[test]
fn the_session_gives_each_window_its_own_folds_when_one_is_dropped() {
    let dir = tmp().join(format!(
        "yumete-session-folds-dropped-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let (work, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let (a, b) = (work.join("a.txt"), work.join("b.txt"));
    std::fs::write(&a, "a1\na2\na3\na4\n").unwrap();
    std::fs::write(&b, "b1\nb2\nb3\nb4\n").unwrap();
    let fresh = || {
        let mut ed = Editor::new();
        ed.knows_its_paths(dir.join("config"), data.clone());
        ed.keep_session_in(data.join("sessions"), &work);
        ed.execute(":keymap vim").unwrap();
        ed
    };
    let mut ed = fresh();
    ed.open_file(&b).unwrap();
    press(&mut ed, "jzfj");
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('s'));
    // The new window below has b's fold too, as a split copies them; open
    // there, and then it shows a.txt.
    press(&mut ed, "zo");
    ed.open_file(&a).unwrap();
    assert_eq!(ed.windows().index_of(ed.live_window()), Some(1));
    ed.save_session();
    std::fs::remove_file(&a).unwrap();

    let mut back = fresh();
    assert!(back.restore_session() > 0);
    back.restore_windows();
    assert_eq!(back.windows().len(), 1);
    assert_eq!(back.current_buffer().path(), Some(b.as_path()));
    assert!(
        back.fold_head(1) && back.line_is_folded(2),
        "b's fold, in b's window"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **A session keeps the side of a split**: a split from the right is
/// written `beside⇥rtl` and comes back on the same side; a plain `beside`
/// line is read left to right.
#[test]
fn a_session_keeps_the_side_of_a_split() {
    let (mut ed, dir) = a_markdown_note("session-sides");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let fresh = || {
        let mut ed = Editor::new();
        ed.knows_its_paths(dir.join("config"), data.clone());
        ed.keep_session_in(data.join("sessions"), &dir);
        ed
    };
    ed.knows_its_paths(dir.join("config"), data.clone());
    ed.keep_session_in(data.join("sessions"), &dir);
    let one = ed.live_window();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('v'));
    assert_eq!(window_columns(&ed), [(one, 0), (ed.live_window(), 41)]);
    let kept = ed.windows_to_keep();
    assert_eq!(kept[0], "beside", "{kept:?}");
    ed.save_session();
    // A split laid out from the right, as a session may hold one, is read back
    // on the same side.
    let file = std::fs::read_dir(data.join("sessions"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.to_string_lossy().ends_with(".windows.txt"))
        .expect("the windows file");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replacen("beside\n", "beside\trtl\n", 1)).unwrap();

    let mut back = fresh();
    assert_eq!(back.restore_session(), 1);
    back.restore_windows();
    assert_eq!(back.windows().len(), 2);
    let leaves = back.windows().leaves();
    assert_eq!(
        window_columns(&back),
        [(leaves[0], 41), (leaves[1], 0)],
        "the same sides"
    );
    assert_eq!(back.live_window(), leaves[1], "the keys where they were");

    // `beside` alone is left to right.
    std::fs::write(&file, text).unwrap();
    let mut old = fresh();
    old.restore_session();
    old.restore_windows();
    assert_eq!(old.windows().len(), 2);
    let leaves = old.windows().leaves();
    assert_eq!(window_columns(&old), [(leaves[0], 0), (leaves[1], 41)]);
    std::fs::remove_dir_all(&dir).ok();
}

/// **A file's recovery copy is kept in the drafts directory**, not beside
/// the file: written there under the file's whole path, offered to the next
/// session, and taken over by `:recover`.
#[test]
fn a_files_recovery_copy_is_kept_in_the_drafts_directory() {
    let dir = tmp().join(format!("yumete-copies-in-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (book, drafts) = (dir.join("book"), dir.join("drafts"));
    std::fs::create_dir_all(&book).unwrap();
    std::fs::create_dir_all(&drafts).unwrap();
    let path = book.join("a.md");
    std::fs::write(&path, "The first line.\n").unwrap();

    let mut ed = Editor::new();
    ed.keep_drafts_in(drafts.clone());
    ed.set_autosave(true);
    ed.open_file(&path).unwrap();
    press(&mut ed, "Go");
    for c in "An unsaved line.".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.autosave_tick();
    let copy = ed
        .current_buffer()
        .recovery_copy()
        .map(Path::to_path_buf)
        .expect("a copy was written");
    assert_eq!(copy.parent(), Some(drafts.as_path()), "{copy:?}");
    let name = copy.file_name().unwrap().to_string_lossy().into_owned();
    let full = std::fs::canonicalize(&path)
        .unwrap()
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace(['/', '\\', ':'], "%");
    assert_eq!(name, format!("{full}.{}.yumete-swp", std::process::id()));
    let beside: Vec<_> = std::fs::read_dir(&book)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(beside.len(), 1, "nothing beside the file: {beside:?}");
    assert!(
        ed.orphan_drafts().is_empty(),
        "a file's copy is not an unnamed buffer's"
    );

    // A crash: the copy stays, under another session's number.
    let crashed = drafts.join(format!("{full}.999993.yumete-swp"));
    std::fs::rename(&copy, &crashed).unwrap();
    drop(ed);
    let mut next = Editor::new();
    next.keep_drafts_in(drafts.clone());
    next.open_file(&path).unwrap();
    assert!(next.current_buffer().draft_wants_asking());
    next.execute(":recover").unwrap();
    next.on_key(Key::Char('y'));
    next.on_key(Key::Char('y'));
    assert!(next.current_buffer().text().contains("An unsaved line."));
    assert!(!crashed.exists(), "taken over, so not offered again");

    std::fs::remove_dir_all(&dir).ok();
}

/// **Copies older versions left beside the file are still offered** with a
/// drafts directory given, in both older spellings, and `d` still removes
/// them.
#[test]
fn copies_left_beside_the_file_are_still_offered_and_discarded() {
    let dir = tmp().join(format!("yumete-copies-beside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let drafts = dir.join("drafts");
    std::fs::create_dir_all(&drafts).unwrap();
    let path = dir.join("b.md");
    std::fs::write(&path, "Saved text.\n").unwrap();
    for left in [".b.md.999994.yumete-swp", ".b.md.yumete.999995"] {
        let at = dir.join(left);
        std::fs::write(&at, "Saved text.\nLost text.\n").unwrap();
        let mut ed = Editor::new();
        ed.keep_drafts_in(drafts.clone());
        ed.open_file(&path).unwrap();
        assert_eq!(
            ed.current_buffer().recovered_draft(),
            Some("Saved text.\nLost text.\n"),
            "{left}"
        );
        ed.execute(":recover").unwrap();
        ed.on_key(Key::Char('d'));
        assert!(!at.exists(), "{left}: discarded");
        assert!(ed.current_buffer().recovered_draft().is_none());
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **A session keeps the sizes of windows sized by hand** and brings them
/// back to the cell on the same screen; a zoom is not kept. A split's line
/// carries its two weights only in a row that was sized, so a session of
/// windows nobody sized reads as it always did — and one written before
/// windows had sizes opens with its rows shared equally.
#[test]
fn a_session_keeps_the_sizes_of_windows_and_not_the_zoom() {
    let dir = tmp().join(format!("yumete-session-sizes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (data, work) = (dir.join("data"), dir.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let note = work.join("note.md");
    std::fs::write(&note, "a pond\nand a frog\n").unwrap();
    let fresh = || {
        let mut ed = Editor::new();
        ed.knows_its_paths(dir.join("config"), data.clone());
        ed.keep_session_in(data.join("sessions"), &work);
        ed
    };
    let area = crate::window::Area::new(0, 0, 120, 40);
    let sizes = |ed: &Editor| {
        let (placed, _) = ed.windows().place(area);
        placed
            .iter()
            .map(|p| (p.area.width, p.area.height))
            .collect::<Vec<_>>()
    };
    let kept = || {
        let file = std::fs::read_dir(data.join("sessions"))
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .find(|p| p.to_string_lossy().ends_with("windows.txt"))
            .expect("the windows are kept");
        (file.clone(), std::fs::read_to_string(file).unwrap())
    };

    // 1 | 2 | (3 / 4), nobody having sized a thing.
    let mut ed = fresh();
    ed.note_text_area(area);
    ed.open_file(&note).unwrap();
    ed.execute(":vsplit").unwrap();
    ed.execute(":vsplit").unwrap();
    ed.execute(":hsplit").unwrap();
    ed.save_session();
    let (file, plain) = kept();
    let splits = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|l| l.starts_with("be"))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(splits(&plain), ["beside", "beside", "below"]);

    // The first 20 wide, the last column 39, the lowest window 11 high
    // with its status line.
    ed.execute(":window-width 39").unwrap();
    ed.execute(":window-height 10").unwrap();
    let first = ed.windows().leaves()[0];
    ed.focus_window(first);
    ed.execute(":window-width 20").unwrap();
    let sized = sizes(&ed);
    assert_eq!(sized, [(20, 40), (59, 40), (39, 29), (39, 11)]);
    ed.execute(":window-zoom on").unwrap();
    assert!(ed.zoomed());
    ed.save_session();
    let (_, text) = kept();
    assert_eq!(
        splits(&text),
        ["beside\t20\t98", "beside\t59\t39", "below\t29\t11"]
    );

    let mut back = fresh();
    back.note_text_area(area);
    assert!(back.restore_session() > 0);
    back.restore_windows();
    assert!(!back.zoomed(), "a zoom is not kept");
    assert_eq!(sizes(&back), sized);
    // Opened in a terminal a third the size, no window is under its floor,
    // and the sizes are the kept ones when the room is back.
    let (small, _) = back.windows().place(crate::window::Area::new(0, 0, 40, 10));
    let small: Vec<_> = small
        .iter()
        .map(|p| (p.area.width, p.area.height))
        .collect();
    assert_eq!(small, [(8, 10), (18, 10), (12, 7), (12, 3)]);
    assert_eq!(sizes(&back), sized);

    // The same windows as 0.32 wrote them: no weights, every row equal.
    std::fs::write(&file, &plain).unwrap();
    let mut old = fresh();
    assert!(old.restore_session() > 0);
    old.restore_windows();
    assert_eq!(sizes(&old), [(39, 40), (39, 40), (40, 20), (40, 20)]);

    // A line that is neither is no tree, and the session opens in one window.
    std::fs::write(&file, text.replace("below\t29\t11", "below\t29")).unwrap();
    let mut broken = fresh();
    assert!(broken.restore_session() > 0);
    broken.restore_windows();
    assert_eq!(broken.windows().len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}
