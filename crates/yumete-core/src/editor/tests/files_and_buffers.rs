//! Files and buffers: writing, quitting, reloading, locked and read-only
//! buffers, encodings, buffers opened and closed, input piped in, and files a
//! program chose.

use super::*;

/// **寫出去的那幾個命令也按工作路徑算**。
///
/// `:open` 按工作路徑解相對路徑，不交給作業系統按**進程的 cwd** 解；寫出去的那幾
/// 個也一樣：`:cd sub` 之後 `:write-as z.md` 把檔存進 `sub`，不是上一層。同一個
/// 會話裏讀和寫對「相對於哪裏」只有一種答案。
#[test]
fn a_path_typed_into_a_write_command_is_reckoned_from_the_working_directory() {
    let dir = tmp().join(format!("yumete-writepath-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    let here = dir.join("甲.md");
    std::fs::write(&here, "那年冬天\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(&here).unwrap();
    assert!(ed.set_working_dir(&dir.join("卷一")), "挪得進去");

    ed.execute(":write-as 乙.md").unwrap();
    assert!(dir.join("卷一/乙.md").is_file(), "該落在工作路徑裏");
    assert!(!dir.join("乙.md").exists(), "不該落在上一層");

    // `~` 展開，而不是造一個叫 `~` 的檔。
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(&here).unwrap();
    assert!(ed.set_working_dir(&dir));
    let tilde = dir.join("~");
    let _ = ed.execute(":write-as ~");
    assert!(!tilde.exists(), "造出了一個叫 ~ 的檔");

    let _ = std::fs::remove_dir_all(&dir);
}

/// **鎖住的那一趟一個檔都不寫，導出也算**。
///
/// `--help` 上寫着「Open locked: nothing this run opens can be typed into」，
/// 所以 `:export!` 在 `--readonly` 的會話裏也不許把一個**不相干**的檔整個蓋掉。
#[test]
fn a_locked_session_does_not_export_either() {
    let dir = tmp().join(format!("yumete-exro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chapter.md");
    std::fs::write(&path, "# 第一章\n").unwrap();
    let bystander = dir.join("chapter.html");
    std::fs::write(&bystander, "別人的東西\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.execute(":readonly").unwrap();
    ed.execute(":export! html").unwrap();
    assert_eq!(
        std::fs::read_to_string(&bystander).unwrap(),
        "別人的東西\n",
        "鎖着的時候 :export! 蓋掉了一個不相干的檔"
    );
    assert_eq!(ed.status(), say!("readonly.refused"));

    // 解開就照常導出。
    ed.execute(":readonly").unwrap();
    ed.execute(":export! html").unwrap();
    assert!(std::fs::read_to_string(&bystander)
        .unwrap()
        .contains("第一章"));

    std::fs::remove_dir_all(&dir).ok();
}

/// **`:x` is not `:wq`** — it writes only when the file changed.
///
/// It is not an alias of `:write-quit`: what tells the two apart in vi and in
/// helix both is that a file opened, read and left alone keeps its timestamp,
/// and `make`, rsync and a sync folder all read a moved timestamp as 「this
/// changed」. `:update` is the same gate without leaving.
#[test]
fn a_file_nobody_changed_is_not_written_again() {
    let dir = tmp().join(format!("yumete-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ch01.md");
    std::fs::write(&file, "原稿一行\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    let untouched = std::fs::metadata(&file).unwrap().modified().unwrap();

    // Nothing typed, so `:update` writes nothing and says so.
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(ed.execute("update").is_ok());
    assert!(ed.status().contains("没有改動"), "{}", ed.status());
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        untouched,
        "the timestamp did not move"
    );

    // `:w` is the unconditional one, and still is.
    assert!(ed.execute("w").is_ok());
    assert!(
        std::fs::metadata(&file).unwrap().modified().unwrap() > untouched,
        "`:w` writes whether or not anything changed"
    );

    // Now something changed: `:up` writes it.
    press(&mut ed, "i");
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Esc);
    assert!(ed.execute("up").is_ok());
    assert!(
        ed.status().contains(&say!("buffer.saved", "ch01.md")),
        "{}",
        ed.status()
    );
    assert!(std::fs::read_to_string(&file).unwrap().contains('甲'));
    assert!(!ed.current_buffer().is_modified());

    // `:x` on a clean buffer leaves without writing…
    let clean = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(ed.execute("x").is_ok());
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        clean,
        "`:x` wrote a file nobody had changed"
    );

    // …and `:xit` is the same command under its other name.
    assert_eq!(
        crate::command::parse(":xit"),
        Ok(crate::command::Command::Exit {
            path: None,
            force: false
        })
    );
    // `:x` is not `:wq`, which stays unconditional.
    assert_eq!(
        crate::command::parse(":wq"),
        Ok(crate::command::Command::WriteQuit {
            path: None,
            force: false
        })
    );
    // A path is an instruction, not a convenience: it is always written.
    assert_eq!(
        crate::command::parse(":x 第二章.md"),
        Ok(crate::command::Command::Exit {
            path: Some("第二章.md".into()),
            force: false
        })
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_changed_underneath_is_not_written_over() {
    // The one silent way to lose a day's work: a file open here and changed
    // out there — by git, a sync folder, `:!sed -i`, or the same file open
    // in another editor — overwritten without a word. So it is not.
    let dir = tmp().join(format!("yumete-stamp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ch01.md");
    std::fs::write(&file, "原稿一行\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    // An ordinary save says so — the manual quotes this line as its example
    // of the command row.
    press(&mut ed, "i");
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Esc);
    assert!(ed.execute("w").is_ok());
    assert!(
        ed.status().contains(&say!("buffer.saved", "ch01.md")),
        "{}",
        ed.status()
    );

    // Now somebody else writes it. A stamp is size *and* mtime, and a test
    // is fast enough to land in the same second, so the length differs too.
    std::fs::write(&file, "別的程序寫進來的內容\n第二行\n").unwrap();
    assert!(ed.current_buffer().changed_underneath());
    press(&mut ed, "i");
    ed.on_key(Key::Char('乙'));
    ed.on_key(Key::Esc);
    assert!(ed.execute("w").is_err(), "the save is refused");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "別的程序寫進來的內容\n第二行\n",
        "and the other version is still there"
    );

    // `:w!` is "I know, and mine wins".
    assert!(ed.execute("w!").is_ok());
    assert!(std::fs::read_to_string(&file).unwrap().contains('乙'));

    // …and after it, the stamp is ours again, so the next save is quiet.
    assert!(!ed.current_buffer().changed_underneath());
    assert!(ed.execute("w").is_ok());

    // A file that was *touched* but not changed is not a conflict. Rewriting
    // the same bytes moves the mtime, and refusing a save for that is worse
    // than not checking at all: three false alarms and `:w!` becomes a
    // reflex, including at the one that matters.
    let same = std::fs::read_to_string(&file).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&file, &same).unwrap();
    assert!(
        !ed.current_buffer().changed_underneath(),
        "same bytes, so nothing changed"
    );
    assert!(ed.execute("w").is_ok(), "and the save goes through quietly");

    // `:reload!` is the other half: take what is on disk and lose what is
    // here.
    std::fs::write(&file, "外面的版本\n").unwrap();
    assert!(ed.execute("reload!").is_ok());
    assert_eq!(ed.current_buffer().text(), "外面的版本\n");
    assert!(!ed.current_buffer().is_modified());
    assert!(ed.execute("w").is_ok(), "and saving is fine again");

    std::fs::remove_dir_all(&dir).ok();
}

// ---- Read-only, and reading again (Features #213 / #214) --------------

/// #213: one gate, and everything is behind it.
///
/// The point of putting the refusal in `Buffer::insert`/`remove` rather
/// than in each command is that a path nobody thought about is still
/// refused. So this presses the ones that reach the rope by different
/// routes: Insert mode, `x`, `d`, `o` (which goes round the cell guard),
/// paste, `J`, `Ctrl-A`, `ms`, `:s` — and `u`.
#[test]
fn a_locked_buffer_refuses_every_way_in() {
    // Built with `from_text`, not by typing into it: the buffer starts
    // **clean**, so the `is_modified()` check at the end has something to
    // catch. Built by typing, it would already be dirty and the check
    // could not fail however much leaked through.
    const TEXT: &str = "一二三 1\n四五六\n";
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text(TEXT));
    ed.current_buffer_mut().set_readonly(true);
    let before = ed.current_buffer().text();
    assert!(!ed.current_buffer().is_modified(), "clean to begin with");

    press(&mut ed, "i");
    assert_eq!(ed.mode(), Mode::Normal, "Insert mode is not even entered");
    assert!(ed.status().contains("只讀"), "{}", ed.status());
    ed.on_key(Key::Char('甲'));
    assert_eq!(
        ed.current_buffer().text(),
        before,
        "{}",
        ed.current_buffer().text()
    );

    // Each of these is checked twice: once on a buffer that is *not*
    // locked, to prove the keystroke edits at all — a list of keys that do
    // nothing anywhere would pass the locked half and prove nothing — and
    // once on the locked one.
    let ways: [(&str, &[Key]); 11] = [
        ("d", &[Key::Char('d')]),
        ("yp", &[Key::Char('y'), Key::Char('p')]),
        ("o", &[Key::Char('o')]),
        ("O", &[Key::Char('O')]),
        ("a甲", &[Key::Char('a'), Key::Char('甲')]),
        ("c甲", &[Key::Char('c'), Key::Char('甲')]),
        ("i甲", &[Key::Char('i'), Key::Char('甲')]),
        ("J", &[Key::Char('J')]),
        ("ms(", &[Key::Char('m'), Key::Char('s'), Key::Char('(')]),
        ("Ctrl-A", &[Key::Char('4'), Key::Char('l'), Key::Ctrl('a')]),
        ("Ctrl-X", &[Key::Char('4'), Key::Char('l'), Key::Ctrl('x')]),
    ];
    for (name, keys) in ways {
        let mut open = Editor::new();
        open.add_buffer(crate::Buffer::from_text(TEXT));
        press(&mut open, "gg");
        for key in keys {
            open.on_key(*key);
        }
        open.on_key(Key::Esc);
        assert_ne!(
            open.current_buffer().text(),
            before,
            "`{name}` does not edit even an unlocked buffer — bad test"
        );

        ed.set_status(String::new());
        press(&mut ed, "gg");
        for key in keys {
            ed.on_key(*key);
        }
        ed.on_key(Key::Esc);
        assert_eq!(
            ed.current_buffer().text(),
            before,
            "`{name}` moved a locked buffer"
        );
    }

    // The commands go the same way, and say which file refused rather than
    // reporting a count of replacements nobody made.
    let mut open = Editor::new();
    open.add_buffer(crate::Buffer::from_text(TEXT));
    assert!(open.execute("s/一/壹/g").is_ok());
    assert_ne!(
        open.current_buffer().text(),
        before,
        "`:s` does not edit even an unlocked buffer — bad test"
    );
    assert!(ed.execute("s/一/壹/g").is_ok());
    assert_eq!(
        ed.current_buffer().text(),
        before,
        "`:s` moved a locked one"
    );
    assert!(ed.status().contains("只讀"), "{}", ed.status());

    // …and going *back* is still moving it.
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), before);
    assert!(ed.status().contains("只讀"), "{}", ed.status());
    assert!(
        !ed.current_buffer().is_modified(),
        "and nothing marked it changed"
    );

    // …and unlocking gives it all back.
    assert!(ed.execute("readonly").is_ok());
    press(&mut ed, "ggi");
    assert_eq!(ed.mode(), Mode::Insert, "unlocked, the door opens again");
    ed.on_key(Key::Char('甲'));
    assert!(
        ed.current_buffer().text().starts_with('甲'),
        "{}",
        ed.current_buffer().text()
    );
}

/// #213: `o` on a file whose last line has no newline of its own.
///
/// The refusal returns early, so everything the caller worked out about
/// where the new line would be is about a line that does not exist. This is
/// the shape that can put the cursor one past the end and panic on the next
/// frame.
#[test]
fn a_locked_buffer_refuses_the_line_that_would_have_been_added() {
    for text in ["一二三", "一二三\n"] {
        let mut ed = Editor::new();
        ed.add_buffer(crate::Buffer::from_text(text));
        ed.current_buffer_mut().set_readonly(true);
        for keys in ["Go", "ggO"] {
            press(&mut ed, keys);
            ed.on_key(Key::Esc);
            assert_eq!(ed.current_buffer().text(), text, "{keys} on {text:?}");
            assert!(
                ed.cursor() <= ed.current_buffer().char_count(),
                "{keys} on {text:?}: cursor {} past the end {}",
                ed.cursor(),
                ed.current_buffer().char_count()
            );
            // The frame is drawn from the cursor, so this is where a panic
            // would land.
            let _ = ed.render();
        }
    }
}

/// #213: `:readonly` is a switch: bare turns it round, `on` and `off` name
/// the state, and it says which way it went.
#[test]
fn readonly_says_which_way_it_is() {
    let mut ed = Editor::new();
    assert!(ed.execute("readonly").is_ok());
    assert!(ed.is_readonly());
    assert!(ed.status().contains("on"), "{}", ed.status());
    assert!(ed.execute("ro").is_ok());
    assert!(!ed.is_readonly());
    assert!(ed.status().contains("off"), "{}", ed.status());
    assert!(ed.execute("readonly on").is_ok());
    assert!(ed.is_readonly());
    assert!(ed.execute("readonly off").is_ok());
    assert!(!ed.is_readonly());
    assert!(ed.execute("readonly 也許").is_err());
}

/// §5.2.3 ⑤: a refused edit does not move the state around the text.
///
/// `d` on a locked buffer must not collapse the selection onto its start —
/// the rope untouched, the highlight gone, the reader's selection lost to an
/// edit that never happened. A silent early return in `Buffer::remove`
/// cannot prevent that, which is why the gate answers.
#[test]
fn a_refused_delete_leaves_the_selection_where_it_was() {
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text("一二三四五"));
    ed.sel.set_anchor(1);
    ed.sel.set_head(3);
    ed.current_buffer_mut().set_readonly(true);
    press(&mut ed, "d");
    assert_eq!(ed.current_buffer().text(), "一二三四五", "the text stayed");
    assert_eq!(
        (ed.sel.anchor(), ed.sel.head()),
        (1, 3),
        "so did the selection"
    );
    assert!(
        ed.status().contains("只讀"),
        "and it said so: {}",
        ed.status()
    );
}

/// #213: `--readonly` locks the ones already open *and* the next one.
#[test]
fn the_readonly_flag_is_about_the_session_not_one_file() {
    let dir = tmp().join(format!("yumete-ro-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.md");
    let b = dir.join("b.md");
    std::fs::write(&a, "甲\n").unwrap();
    std::fs::write(&b, "乙\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    ed.set_readonly_default(true);
    assert!(ed.is_readonly(), "the one already open");
    ed.open_file(&b).unwrap();
    assert!(ed.is_readonly(), "and the next one `:open` reaches for");

    std::fs::remove_dir_all(&dir).ok();
}

/// #213: the disk's own answer, read at open rather than at `:w`.
#[cfg(unix)]
#[test]
fn a_file_the_disk_calls_read_only_comes_up_locked() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp().join(format!("yumete-ro444-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("別動.md");
    std::fs::write(&file, "這一份不要改\n").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    assert!(ed.is_readonly(), "read at open, not discovered at :w");
    press(&mut ed, "i");
    ed.on_key(Key::Char('改'));
    assert_eq!(ed.current_buffer().text(), "這一份不要改\n");

    // …and a file that does not exist yet is *unwritten*, not read-only.
    ed.open_file(dir.join("還没寫.md")).unwrap();
    assert!(!ed.is_readonly());

    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).ok();
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:reload` asks the disk again whether the file can be written**: a
/// lock the disk put on goes when the disk lifts it and comes when the disk
/// sets it, until the reader has said `:readonly` either way, which then
/// stands.
#[cfg(unix)]
#[test]
fn reload_asks_the_disk_again_whether_the_file_is_read_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp().join(format!("yumete-reload-ro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.md");
    std::fs::write(&file, "reed\n").unwrap();
    let chmod = |mode| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode));
    chmod(0o444).unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    assert!(ed.is_readonly(), "locked at open");
    chmod(0o644).unwrap();
    ed.execute("reload").unwrap();
    assert!(!ed.is_readonly(), "the disk lifted it");
    chmod(0o444).unwrap();
    ed.execute("reload").unwrap();
    assert!(ed.is_readonly(), "the disk set it again");

    // What the reader said stands over the disk's answer.
    ed.execute("readonly off").unwrap();
    ed.execute("reload").unwrap();
    assert!(!ed.is_readonly(), "unlocked by hand stays unlocked");
    chmod(0o644).unwrap();
    ed.execute("readonly on").unwrap();
    ed.execute("reload").unwrap();
    assert!(ed.is_readonly(), "locked by hand stays locked");

    std::fs::remove_dir_all(&dir).ok();
}

/// **A file the user may write, in a folder that takes no new file, is
/// written in place**: the save cannot put a new file beside it to rename
/// over it, and the file itself still takes the text. It opens locked, and
/// `:readonly off` then `:w` saves it.
#[cfg(unix)]
#[test]
fn a_writable_file_in_a_folder_that_takes_no_new_file_is_saved_in_place() {
    use std::os::unix::fs::PermissionsExt;
    // SAFETY: `geteuid` reads the process's own id and cannot fail.
    if unsafe { libc::geteuid() } == 0 {
        println!("skipped: root writes into any folder");
        return;
    }
    let dir = tmp().join(format!("yumete-inplace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.md");
    std::fs::write(&file, "reed\n").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    assert!(ed.is_readonly(), "locked at open");
    ed.execute("readonly off").unwrap();
    press(&mut ed, "iheron ");
    ed.on_key(Key::Esc);
    let saved = ed.execute("w");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).ok();
    saved.expect("written in place");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "heron reed\n");
    assert!(!ed.current_buffer().is_modified());
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o640,
        "the file's own mode kept"
    );
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing left");

    std::fs::remove_dir_all(&dir).ok();
}

/// **A file that cannot be opened for writing, in a folder that takes no new
/// file, fails as any file the user may not write does**: `:w` after
/// `:readonly off` names the file and the system's reason, says nothing of
/// old contents, leaves the file as it was and no copy of it in the drafts
/// folder, however many times it is tried.
#[cfg(unix)]
#[test]
fn a_save_in_place_that_cannot_open_the_file_touches_nothing() {
    use std::os::unix::fs::PermissionsExt;
    // SAFETY: `geteuid` reads the process's own id and cannot fail.
    if unsafe { libc::geteuid() } == 0 {
        println!("skipped: root opens any file for writing");
        return;
    }
    let dir = tmp().join(format!("yumete-inplace-shut-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (shared, drafts) = (dir.join("shared"), dir.join("drafts"));
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::create_dir_all(&drafts).unwrap();
    let file = shared.join("tide.md");
    std::fs::write(&file, "low water at six\n").unwrap();
    // A write bit that is the group's alone, and a folder nobody adds to.
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o464)).unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o555)).unwrap();

    let mut ed = Editor::new();
    ed.keep_drafts_in(drafts.clone());
    ed.open_file(&file).unwrap();
    assert!(ed.is_readonly(), "locked at open");
    ed.execute("readonly off").unwrap();
    press(&mut ed, "ihigh ");
    ed.on_key(Key::Esc);
    for attempt in 0..2 {
        let said = match ed.execute("w") {
            Err(EditorError::Io(err)) => err.to_string(),
            other => panic!("attempt {attempt}: the save is refused, not {other:?}"),
        };
        assert!(said.starts_with("tide.md: "), "{said}");
        assert!(
            !said.contains(&say!("buffer.in-place-lost", "")),
            "nothing was lost: {said}"
        );
        assert!(ed.query().is_none(), "and no window says so");
    }
    assert!(ed.current_buffer().is_modified());
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).ok();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "low water at six\n"
    );
    let left: Vec<_> = std::fs::read_dir(&drafts)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(crate::buffer::TEMP_ENDING))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(std::fs::read_dir(&shared).unwrap().count(), 1);

    std::fs::remove_dir_all(&dir).ok();
}

/// **Where the one whole copy of a file's old text is, is said whole**: a
/// save that failed halfway and could not put the old text back opens the
/// central window with the copy's path in its body, which wraps where the
/// status line would cut a long path in the middle; one key closes it. Any
/// other failure opens nothing.
#[test]
fn a_save_that_kept_the_old_text_elsewhere_says_where_in_a_window() {
    let mut ed = typed("low water at six\n");
    let at = tmp()
        .join("a folder with a long name for the recovery copies of this editor")
        .join("and another under it")
        .join(".tide.md.4321-1796785608424526000.yumete-tmp");
    ed.say_where_the_old_text_is(&std::io::Error::other("the disk is full"));
    assert!(ed.query().is_none());
    let lost = std::io::Error::other(crate::buffer::OldTextKept { at: at.clone() });
    assert_eq!(lost.to_string(), say!("buffer.in-place-lost", at.display()));
    ed.say_where_the_old_text_is(&lost);
    let asked = ed.query().expect("the window is open");
    assert!(
        asked.body.contains(&at.display().to_string()),
        "the path whole: {}",
        asked.body
    );
    assert_eq!(asked.choices.len(), 1);
    // The editor waits behind it; its one key closes it.
    press(&mut ed, "x");
    assert!(ed.query().is_some());
    assert_eq!(ed.current_buffer().text(), "low water at six\n");
    press(&mut ed, "y");
    assert!(ed.query().is_none());
}

/// **`:wa` says where each kept copy is in the same window**: the status
/// line counts what was saved and what was not, and the window names every
/// copy whole, one to a line. A failure that kept none opens nothing.
#[test]
fn saving_all_says_where_each_old_text_is_in_one_window() {
    let mut ed = typed("low water at six\n");
    let folder = tmp()
        .join("a folder with a long name for the recovery copies of this editor")
        .join("and another under it");
    let at = [
        folder.join(".tide.md.4321-1796785608424526000.yumete-tmp"),
        folder.join(".ferry.md.4321-1796785608424527000.yumete-tmp"),
    ];
    let full = || EditorError::Io(std::io::Error::other("the disk is full"));
    ed.say_what_was_saved(1, &[full()]);
    assert!(ed.query().is_none());
    let kept = |at: &std::path::Path| {
        EditorError::Io(std::io::Error::other(crate::buffer::OldTextKept {
            at: at.to_path_buf(),
        }))
    };
    ed.say_what_was_saved(1, &[kept(&at[0]), full(), kept(&at[1])]);
    assert!(ed.status().contains("the disk is full"), "{}", ed.status());
    let asked = ed.query().expect("the window is open");
    let lines: Vec<&str> = asked.body.lines().collect();
    assert_eq!(
        lines,
        at.iter()
            .map(|at| say!("buffer.in-place-lost", at.display()))
            .collect::<Vec<_>>(),
        "each path whole"
    );
    press(&mut ed, "y");
    assert!(ed.query().is_none());
}

/// **A file with a write bit that is not this user's to write** opens locked
/// as well: the question is whether `:w` would work, not whether anybody at
/// all could. `/etc/hosts` is root's `0644` file on every unix.
#[cfg(unix)]
#[test]
fn a_file_this_user_cannot_write_comes_up_locked() {
    use crate::buffer::disk_refuses_writes;
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp().join(format!("yumete-rowho-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mine = dir.join("自己的.md");
    std::fs::write(&mine, "寫得動\n").unwrap();
    std::fs::set_permissions(&mine, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(!disk_refuses_writes(&mine), "the owner's own 0600 file");
    std::fs::set_permissions(&mine, std::fs::Permissions::from_mode(0o444)).unwrap();
    assert!(disk_refuses_writes(&mine), "no write bit at all");
    assert!(!disk_refuses_writes(&dir.join("還没寫.md")), "unwritten");
    std::fs::set_permissions(&mine, std::fs::Permissions::from_mode(0o644)).ok();
    // SAFETY: `geteuid` reads the process's own id and cannot fail.
    let root = unsafe { libc::geteuid() } == 0;
    // A save puts a new file in the folder, so a folder that takes none
    // refuses it whatever the file's own mode says.
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    match root {
        true => println!("skipped: root writes into any folder"),
        false => assert!(
            disk_refuses_writes(&mine),
            "a folder that takes no new file"
        ),
    }
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).ok();
    std::fs::remove_dir_all(&dir).ok();

    let hosts = std::path::Path::new("/etc/hosts");
    if root || !hosts.is_file() {
        println!("skipped: root writes /etc/hosts, or there is none");
        return;
    }
    assert!(disk_refuses_writes(hosts), "root's 0644 file");
    let mut ed = Editor::new();
    ed.open_file(hosts).unwrap();
    assert!(ed.is_readonly(), "read at open, not discovered at :w");
}

/// #213 × #214: locked is about *editing*. Taking a fresh copy of the file
/// is the one thing a reader does want.
#[test]
fn a_locked_buffer_can_still_be_re_read() {
    let dir = tmp().join(format!("yumete-rorl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("表.txt");
    std::fs::write(&file, "第一版\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.current_buffer_mut().set_readonly(true);
    std::fs::write(&file, "第二版\n").unwrap();
    assert!(ed.execute("reload").is_ok());
    assert_eq!(ed.current_buffer().text(), "第二版\n");
    assert!(ed.is_readonly(), "and it is still locked afterwards");

    std::fs::remove_dir_all(&dir).ok();
}

/// #214: `:reload` will not take your afternoon; `:reload!` will, and says
/// so in its name.
#[test]
fn reload_stops_at_unsaved_changes_and_the_bang_does_not() {
    let dir = tmp().join(format!("yumete-rl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("章.md");
    std::fs::write(&file, "原稿\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    press(&mut ed, "i");
    ed.on_key(Key::Char('改'));
    ed.on_key(Key::Esc);
    assert!(ed.current_buffer().is_modified());

    std::fs::write(&file, "外面的版本\n").unwrap();
    assert!(
        ed.execute("reload").is_err(),
        "unsaved changes are in the way"
    );
    assert!(ed.current_buffer().text().contains('改'), "and still here");

    assert!(ed.execute("reload!").is_ok());
    assert_eq!(ed.current_buffer().text(), "外面的版本\n");
    assert!(!ed.current_buffer().is_modified());

    // A buffer with no file has nothing to re-read.
    let mut scratch = Editor::new();
    assert!(scratch.execute("reload").is_err());

    // `:e!` and `:o!` are gone outright — no alias, no hint.
    assert!(ed.execute("e!").is_err());
    assert!(ed.execute("o!").is_err());
    assert!(ed.execute("edit!").is_err());
    assert!(ed.execute("open!").is_err());
    // **Not even with an argument.** `e` and `o` are `open`'s own aliases,
    // and the walk over the six commands that take a bang must not skip
    // `open` — which takes none — and land on `export`, or `:e! 第三章.md`
    // typed by a hand meaning「re-read it」 writes an export over it.
    assert!(ed.execute("e! 第三章.md").is_err());
    assert!(ed.execute("o! 第三章.md").is_err());
    assert!(!dir.join("第三章.md").exists(), "nothing was written");

    std::fs::remove_dir_all(&dir).ok();
}

/// `:reload-all` (helix's `:rla`) is `:reload` for every open file, with its
/// gate per file: unsaved ones are left and counted, `!` takes them too, a
/// buffer with no file is passed over, and the current one is read as well.
#[test]
fn reload_all_reads_every_file_and_leaves_the_unsaved_ones() {
    let dir = tmp().join(format!("yumete-rla-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, c) = (dir.join("a.md"), dir.join("b.md"), dir.join("c.md"));
    for file in [&a, &b, &c] {
        std::fs::write(file, "old\n").unwrap();
    }

    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    ed.open_file(&b).unwrap();
    press(&mut ed, "i");
    ed.on_key(Key::Char('x'));
    ed.on_key(Key::Esc);
    ed.execute("new").unwrap();
    ed.open_file(&c).unwrap();
    assert!(
        ed.buffers.iter().any(|buf| buf.path().is_none()),
        "a scratch buffer is open too"
    );
    for file in [&a, &b, &c] {
        std::fs::write(file, "new\n").unwrap();
    }

    assert_eq!(ed.execute("rla").unwrap(), CommandOutcome::Continue);
    assert_eq!(ed.status(), say!("reload.all", 2, 1));
    let text = |ed: &Editor, path: &std::path::Path| {
        ed.buffers
            .iter()
            .find(|buf| buf.path() == Some(path))
            .unwrap()
            .text()
    };
    assert_eq!(
        ed.current_buffer().text(),
        "new\n",
        "the current file is read too"
    );
    assert_eq!(text(&ed, &a), "new\n");
    assert_eq!(text(&ed, &b), "xold\n", "the unsaved file is left as it is");
    assert!(ed
        .buffers
        .iter()
        .find(|buf| buf.path() == Some(b.as_path()))
        .unwrap()
        .is_modified());

    assert_eq!(ed.execute("reload-all!").unwrap(), CommandOutcome::Continue);
    assert_eq!(ed.status(), say!("reload.all-done", 3));
    assert_eq!(text(&ed, &b), "new\n", "the bang takes it too");
    assert!(!ed.buffers.iter().any(|buf| buf.is_modified()));

    // A file gone from disk is named, and the others are read all the same.
    std::fs::remove_file(&a).unwrap();
    std::fs::write(&c, "newer\n").unwrap();
    ed.execute("reload-all").unwrap();
    assert!(ed.status().contains("a.md"), "{}", ed.status());
    assert_eq!(ed.current_buffer().text(), "newer\n");

    std::fs::remove_dir_all(&dir).ok();
}

/// `:quit-error` (helix's and vim's `:cquit`, `:cq`) leaves with an exit
/// status — 1, or the one given — so git gives up the commit. Unsaved
/// changes are discarded, as vim's `:cq` does.
#[test]
fn quit_error_leaves_with_an_exit_status() {
    let mut ed = Editor::new();
    assert_eq!(ed.exit_code(), 0);
    assert_eq!(ed.execute("cq").unwrap(), CommandOutcome::Quit);
    assert_eq!(ed.exit_code(), 1);

    let mut ed = Editor::new();
    assert_eq!(ed.execute("cquit 3").unwrap(), CommandOutcome::Quit);
    assert_eq!(ed.exit_code(), 3);

    let mut ed = Editor::new();
    press(&mut ed, "i");
    ed.on_key(Key::Char('x'));
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.execute("quit-error").unwrap(),
        CommandOutcome::Quit,
        "unsaved changes are discarded"
    );
    assert_eq!(ed.exit_code(), 1);
    assert!(ed.execute("cq 300").is_err(), "an exit status is one byte");
    assert!(ed.execute("cq x").is_err());
    assert_eq!(ed.execute("cq! 2").unwrap(), CommandOutcome::Quit);
    assert_eq!(ed.exit_code(), 2);
}

/// #214: the automatic half takes a clean buffer and never a dirty one.
#[test]
fn auto_reload_takes_a_clean_buffer_and_only_warns_about_a_dirty_one() {
    let dir = tmp().join(format!("yumete-rlauto-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("同步中.md");
    std::fs::write(&file, "第一版\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    // **出廠開着**。vim 的 `autoread` 出廠是關的，而那是 1978 年的判斷：那時「檔
    // 在你底下變了」多半是共享機器上另一個人動的。今天幾乎全是自己幹的——切分支、
    // 格式化、另一個窗口。危險的那一半由下面三條閘守着。
    std::fs::write(&file, "第二版\n").unwrap();
    ed.disk_tick();
    assert_eq!(
        ed.current_buffer().text(),
        "第二版\n",
        "on by default, and the buffer is clean"
    );
    // 找「被外部修改」而不是整句：這一句是手改的，三種語言各一份，而
    // 「外部修改」是它裏頭不會跟着措辭走的那一截。
    assert!(ed.status().contains("被外部修改"), "{}", ed.status());

    // 關得掉，關了就真的不動。
    assert!(ed.execute("reload-auto").is_ok());
    std::fs::write(&file, "第三版\n").unwrap();
    ed.disk_tick();
    assert_eq!(
        ed.current_buffer().text(),
        "第二版\n",
        "off, so it leaves it alone"
    );

    assert!(ed.execute("reload-auto").is_ok());
    ed.disk_tick();
    assert_eq!(ed.current_buffer().text(), "第三版\n", "clean, so it reads");
    // 找「被外部修改」而不是整句：這一句是手改的，三種語言各一份，而
    // 「外部修改」是它裏頭不會跟着措辭走的那一截。
    assert!(ed.status().contains("被外部修改"), "{}", ed.status());

    // Now type into it, and let the file move again.
    press(&mut ed, "i");
    ed.on_key(Key::Char('我'));
    ed.on_key(Key::Esc);
    std::fs::write(&file, "第四版\n").unwrap();
    // Turning it off and on again also resets the clock, which is what a
    // writer who just turned it on means by turning it on.
    assert!(ed.execute("reload-auto").is_ok());
    assert!(ed.execute("reload-auto").is_ok());
    assert!(ed.reload_auto());
    ed.disk_tick();
    assert!(
        ed.current_buffer().text().contains('我'),
        "a dirty buffer is never read over: {}",
        ed.current_buffer().text()
    );
    // On `:reload!`, not on the wording: these lines are hand-edited in
    // three languages and the command name is the one part of the sentence
    // that is the same in all of them.
    assert!(ed.status().contains(":reload!"), "{}", ed.status());

    assert!(ed.execute("reload-auto").is_ok());
    assert!(!ed.reload_auto());
    assert!(ed.status().contains("off"), "{}", ed.status());
    assert!(ed.execute("reload-auto on").is_ok());
    assert!(ed.reload_auto());
    assert!(
        ed.execute("reload-auto on").is_ok(),
        "naming the state it is in is no error"
    );
    assert!(ed.reload_auto());

    std::fs::remove_dir_all(&dir).ok();
}

/// **`!` 在只讀下不許把命令跑完**。
///
/// `!` 是把選區過一遍外面的程序再換回來。換回來那一下繩子會拒絕，可命令那時已經
/// 跑完了——`!sed -i`、`!git checkout` 這一類有副作用的，所以要在跑之前就攔。
#[test]
fn a_locked_buffer_does_not_even_run_the_filter() {
    let mut ed = typed("那年冬天");
    ed.current_buffer_mut().set_readonly(true);
    press(&mut ed, "%");
    ed.execute("pipe tr a-z A-Z").unwrap();
    assert_eq!(ed.status(), say!("readonly.refused"));
    assert!(ed.take_shell_request().is_none(), "命令一次都不許排出去");

    // 解了鎖就照跑——排得出去纔算真的解開了。
    ed.current_buffer_mut().set_readonly(false);
    ed.execute("pipe tr a-z A-Z").unwrap();
    assert!(ed.take_shell_request().is_some());
}

/// **The book is found from a file opened by a bare name too.**
///
/// **項目根是從工作路徑往上走出來的**（照 helix 的 `find_workspace`）。
///
/// Warning: 它不問打開了哪幾個檔（當前那個排第一）——否則 `gd` 跳進別人的源碼之
/// 後整個「項目」跟着跑，選擇器、`:grep`、詞表、百科各自在不同的時刻算，答案還互
/// 相對不上。它只是**一個目録的函數**，所以同一刻問幾遍都一樣。
#[test]
fn the_project_is_the_first_marked_folder_above_the_working_directory() {
    let dir = a_little_book("bareroot");
    // Warning: Told where 「here」 is rather than **moving** the process there:
    // every test running beside this one would see that.
    let root = crate::editor::book_root(&dir.join("卷一"));
    assert_eq!(
        std::fs::canonicalize(&root).unwrap(),
        std::fs::canonicalize(&dir).unwrap(),
        "the `.yumete.toml` two levels up is what says 「the project」"
    );

    // 從根自己問，答的還是它。
    let root = crate::editor::book_root(&dir);
    assert_eq!(
        std::fs::canonicalize(&root).unwrap(),
        std::fs::canonicalize(&dir).unwrap()
    );

    // 一個標記都没有的地方：就是那一層，不往上爬到 `/`。
    let bare = tmp().join(format!("yumete-noroot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bare);
    std::fs::create_dir_all(&bare).unwrap();
    assert_eq!(crate::editor::book_root(&bare), bare);
    let _ = std::fs::remove_dir_all(&bare);
    std::fs::remove_dir_all(&dir).ok();
}

/// **`.jj` and `.svn` mark a project too, and `.yumete` still comes first.**
#[test]
fn a_jj_or_svn_checkout_is_a_project_and_yumete_still_wins() {
    let top = tmp().join(format!("yumete-vcsroot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    for vcs in [".jj", ".svn"] {
        let repo = top.join(vcs.trim_start_matches('.'));
        std::fs::create_dir_all(repo.join(vcs)).unwrap();
        std::fs::create_dir_all(repo.join("src")).unwrap();
        assert_eq!(crate::editor::book_root(&repo.join("src")), repo, "{vcs}");
    }
    // A `.yumete` above a nearer `.git`: the `.yumete` is the project.
    let outer = top.join("outer");
    std::fs::create_dir_all(outer.join(".yumete")).unwrap();
    std::fs::create_dir_all(outer.join("drafts").join(".git")).unwrap();
    assert_eq!(crate::editor::book_root(&outer.join("drafts")), outer);
    std::fs::remove_dir_all(&top).ok();
}

/// **磁碟那一眼是鬧鐘之一，不是它自己一條路**。
///
/// `空格 k` 立刻就出來，即時文檔也不該等三到五秒。前端不許對自動重載開一條自己
/// 的路（`recv_timeout(兩秒)` 然後 `continue`），跳過算所有鬧鐘最小值那一段——否
/// 則它一開（而它是出廠默認），三百毫秒那一問要等到兩秒那一跳纔發得出去，答案再
/// 等下一跳纔收得到。
#[test]
fn the_disk_look_reports_a_deadline_like_every_other_clock() {
    let mut ed = typed("那年冬天\n");
    ed.set_reload_auto(false);
    assert_eq!(ed.disk_due_in(), None, "没開自動重載就没有這個鬧鐘");

    ed.set_reload_auto(true);
    assert_eq!(
        ed.disk_due_in(),
        Some(std::time::Duration::ZERO),
        "還没看過，那就是現在"
    );

    // 看過一眼之後，下一次是兩秒後——而不是「我自己睡兩秒」。
    ed.disk_tick();
    let left = ed.disk_due_in().expect("開着就有");
    assert!(left > std::time::Duration::ZERO, "剛看過，還早");
    assert!(
        left <= std::time::Duration::from_secs(2),
        "最多兩秒：{left:?}"
    );
}

#[test]
fn a_file_already_open_is_shown_rather_than_opened_twice() {
    let dir = tmp().join(format!("yumete-dup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chapter.md");
    std::fs::write(&path, "第一稿\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.execute(":new").unwrap();
    // Two buffers over one file means two undo histories, two dirty flags,
    // and two claims on one recovery copy.
    ed.execute(&format!(":open {}", path.display())).unwrap();
    assert_eq!(ed.buffer_count(), 2);
    assert_eq!(ed.current_buffer().text(), "第一稿\n");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_buffer_can_be_closed_and_the_last_one_is_emptied() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "甲")
        .expect("the fixture buffer is writable");
    ed.execute(":new").unwrap();
    ed.current_buffer_mut()
        .insert(0, "乙")
        .expect("the fixture buffer is writable");
    assert_eq!(ed.buffer_count(), 2);

    // Unsaved work is not closed away silently.
    assert!(matches!(
        ed.execute(":buffer-close"),
        Err(EditorError::UnsavedChanges)
    ));
    ed.execute(":buffer-close!").unwrap();
    assert_eq!(ed.buffer_count(), 1);
    assert_eq!(ed.current_buffer().text(), "甲");

    // The last buffer is emptied rather than closed: the editor always has
    // somewhere to put the cursor.
    ed.execute(":buffer-close!").unwrap();
    assert_eq!(ed.buffer_count(), 1);
    assert_eq!(ed.current_buffer().text(), "");

    // `:buffer` opens the picker: with 122 chapters open the list is
    // 1,783 characters and the status line is one row.
    ed.execute(":buffer").unwrap();
    assert_eq!(ed.mode(), Mode::Picker);
}

#[test]
fn buffers_can_be_switched_and_keep_their_place() {
    let mut ed = Editor::new();
    ed.execute(":new").unwrap();
    // Two files, each with a cursor of its own.
    ed.on_key(Key::Char('i'));
    for c in "第一篇的內容".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    let left_at = ed.cursor();
    ed.execute(":new").unwrap();
    ed.on_key(Key::Char('i'));
    for c in "第二篇".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    assert_eq!(ed.buffer_count(), 2);
    assert_eq!(ed.buffer_position(), (2, 2));

    // Back to the first, and the cursor is where it was left.
    press(&mut ed, "gg");
    ed.execute(":buffer-previous").unwrap();
    assert_eq!(ed.buffer_position(), (1, 2));
    assert_eq!(ed.current_buffer().text(), "第一篇的內容");
    assert_eq!(ed.cursor(), left_at, "back where it was left");

    // …and forward again, to where *that* one was left.
    ed.execute(":buffer-next").unwrap();
    assert_eq!(ed.current_buffer().text(), "第二篇");
    assert_eq!(ed.cursor(), 0, "gg had moved it to the top");
}

#[test]
fn gn_and_gp_switch_buffers_too() {
    // `:new` on an untouched scratch buffer replaces it rather than adding
    // one, so each needs content before the next.
    let mut ed = typed("甲");
    ed.execute(":new").unwrap();
    press(&mut ed, "i");
    ed.on_key(Key::Char('乙'));
    ed.on_key(Key::Esc);
    ed.execute(":new").unwrap();
    press(&mut ed, "i");
    ed.on_key(Key::Char('丙'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.buffer_count(), 3);
    press(&mut ed, "gn");
    assert_eq!(ed.buffer_position(), (1, 3), "wraps past the end");
    press(&mut ed, "gp");
    assert_eq!(ed.buffer_position(), (3, 3), "and back the other way");
}

#[test]
fn switching_clamps_a_cursor_past_the_end() {
    let mut ed = typed("一二三四五六七八九十");
    press(&mut ed, "gl"); // to the end of a long buffer
    let far = ed.cursor();
    ed.execute(":new").unwrap(); // a short one
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('短'));
    ed.on_key(Key::Esc);
    ed.execute(":buffer-previous").unwrap();
    ed.execute(":buffer-next").unwrap();
    assert!(
        ed.cursor() <= ed.current_buffer().char_count(),
        "a cursor from a longer buffer must not point past this one"
    );
    assert!(
        far > ed.current_buffer().char_count(),
        "the test is meaningful"
    );
}

#[test]
fn starts_with_one_scratch_buffer() {
    let ed = Editor::new();
    assert_eq!(ed.buffer_count(), 1);
    assert_eq!(ed.current_buffer().display_name(), "[scratch]");
}

#[test]
fn new_buffer_command_adds_a_buffer() {
    let mut ed = Editor::new();
    // The first :new replaces the pristine scratch buffer.
    ed.execute(":new").unwrap();
    assert_eq!(ed.buffer_count(), 1);
}

#[test]
fn open_missing_file_binds_path_without_error() {
    let mut ed = Editor::new();
    ed.execute(":open /tmp/yumete-does-not-exist-42.md")
        .unwrap();
    assert_eq!(
        ed.current_buffer().display_name(),
        "yumete-does-not-exist-42.md"
    );
    assert_eq!(ed.current_buffer().char_count(), 0);
}

/// What a path command **did** is what it says it did.
///
/// `:w copy.md` writes a copy and leaves the chapter unsaved. The caller
/// learns that from a value, not by sniffing the rendered status line for a
/// Chinese character — which in English would say 「saved ch1.md」 about a
/// chapter that had not been saved.
#[test]
fn a_path_command_says_what_it_actually_did() {
    let dir = tmp().join(format!("yumete-said-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chapter = dir.join("ch1.md");
    std::fs::write(&chapter, "第一稿\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&chapter).unwrap();
    press(&mut ed, "i");
    type_keys(&mut ed, "改");
    ed.on_key(Key::Esc);

    let copy = dir.join("copy.md");
    assert_eq!(
        ed.write_forcing(Some(&copy.display().to_string()), false)
            .unwrap(),
        Wrote::Copied(copy.clone()),
        "a copy is a copy, whatever language the line is in"
    );
    // The chapter is still unsaved, so the line may not say it is.
    assert!(ed.current_buffer().is_modified());
    assert!(!ed.status().contains("ch1.md"), "{}", ed.status());

    // …and the save that follows says so, rather than leaving the copy's
    // message standing.
    assert_eq!(ed.write_forcing(None, false).unwrap(), Wrote::Saved);
    assert!(ed.status().contains("ch1.md"), "{}", ed.status());
    assert!(!ed.current_buffer().is_modified());

    std::fs::remove_dir_all(&dir).ok();
}

/// A save that would multiply the file stops and asks first (#295).
///
/// The accident it is built for is one keystroke away in this very editor:
/// `t F` on a table with a paragraph in a cell can take a file from 425,694
/// bytes to 2,945,642 (#292). The alignment guards against that one; the
/// *class* of accident remains, and the last thing between a manuscript and
/// a generated file is the save.
#[test]
fn a_save_that_multiplies_the_file_stops_to_ask() {
    let dir = tmp().join(format!("yumete-oversize-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chapter = dir.join("ch1.md");
    let first = "第一稿。\n".repeat(2_000); // ~26 KB
    std::fs::write(&chapter, &first).unwrap();
    let was = std::fs::metadata(&chapter).unwrap().len();

    let mut ed = Editor::new();
    ed.open_file(&chapter).unwrap();
    // Two bounds, so the block has to clear both: more than double, and
    // more than 256 KB more.
    let flood = "甲乙丙丁戊己庚辛。\n".repeat(40_000); // ~1.1 MB
    ed.current_buffer_mut().insert(0, &flood).unwrap();

    ed.execute(":w").unwrap();
    let asked = ed.query().expect("a save this much bigger asks first");
    assert_eq!(asked.title, say!("write.oversize-title"));
    assert_eq!(asked.choices.len(), 3, "繼續/檢視/取消");
    // **The body says numbers.** An adjective is the part a writer cannot
    // check, and checking is the whole of what this panel is for.
    assert!(asked.body.contains("MB"), "{}", asked.body);
    assert_eq!(
        std::fs::metadata(&chapter).unwrap().len(),
        was,
        "nothing is written while the question stands"
    );

    // 取消儲存 — and Esc means the same thing.
    ed.on_key(Key::Char('n'));
    assert!(ed.query().is_none());
    assert_eq!(std::fs::metadata(&chapter).unwrap().len(), was);
    assert!(ed.current_buffer().is_modified());

    // 檢視區別 abandons the save too: it is 「let me look first」.
    ed.execute(":w").unwrap();
    assert!(ed.query().is_some());
    ed.on_key(Key::Char('d'));
    assert!(ed.query().is_none());
    assert_eq!(std::fs::metadata(&chapter).unwrap().len(), was);

    // 繼續儲存 writes it.
    ed.execute(":w").unwrap();
    assert!(ed.query().is_some());
    ed.on_key(Key::Char('y'));
    assert!(ed.query().is_none());
    assert!(std::fs::metadata(&chapter).unwrap().len() > was * 2);
    assert!(!ed.current_buffer().is_modified());

    std::fs::remove_dir_all(&dir).ok();
}

/// **Every writer passes the gate, not just `:write`** (#306).
///
/// The question (#295) is asked on every arm of the command match, not only
/// `:write`. The keystroke that multiplies a manuscript is `t F`, and the key
/// a writer reaches for after finishing a table is `:wq` — so a save that
/// skipped the gate would be the one most likely to need it. A bang answers
/// a different question: it says overwrite *this file*, not 「a 17× file is
/// what I meant」.
#[test]
fn every_writer_passes_the_oversize_gate() {
    let dir = tmp().join(format!("yumete-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chapter = dir.join("ch1.md");
    std::fs::write(&chapter, "第一稿。\n".repeat(2_000)).unwrap();
    let was = std::fs::metadata(&chapter).unwrap().len();
    let flood = "甲乙丙丁戊己庚辛。\n".repeat(40_000);

    let swollen = |ed: &mut Editor| {
        ed.current_buffer_mut().insert(0, &flood).unwrap();
    };

    // `:wq` — and **it must not quit**: taking the manuscript off the screen
    // with the question still standing is worse than the save it skipped.
    let mut ed = Editor::new();
    ed.open_file(&chapter).unwrap();
    swollen(&mut ed);
    assert_eq!(
        ed.execute(":wq").unwrap(),
        CommandOutcome::Continue,
        "a question standing is not a save, and not a reason to leave"
    );
    assert!(ed.query().is_some(), ":wq asks");
    assert_eq!(std::fs::metadata(&chapter).unwrap().len(), was);

    // `:w!` — the bang is about the file on disk, not about the size.
    let mut ed = Editor::new();
    ed.open_file(&chapter).unwrap();
    swollen(&mut ed);
    ed.execute(":w!").unwrap();
    assert!(ed.query().is_some(), ":w! asks");
    assert_eq!(std::fs::metadata(&chapter).unwrap().len(), was);

    // `:write-all` — the command a book-wide `:replace` ends with. It stops
    // **on the buffer that asked**, because the question names one file.
    let mut ed = Editor::new();
    ed.open_file(&chapter).unwrap();
    swollen(&mut ed);
    ed.execute(":write-all").unwrap();
    assert!(ed.query().is_some(), ":write-all asks");
    assert_eq!(std::fs::metadata(&chapter).unwrap().len(), was);

    // And 「yes」 still writes exactly once: the pass is spent on that save,
    // not left standing for the next one.
    ed.on_key(Key::Char('y'));
    assert!(ed.query().is_none());
    assert!(std::fs::metadata(&chapter).unwrap().len() > was * 2);
    // Three floods, not one: the file on disk is now the swollen one, so
    // doubling *it* takes more than the same insert again.
    for _ in 0..3 {
        ed.current_buffer_mut().insert(0, &flood).unwrap();
    }
    ed.execute(":w").unwrap();
    assert!(ed.query().is_some(), "the next save is a new question");

    std::fs::remove_dir_all(&dir).ok();
}

/// …and every save that is not that one is not asked about.
///
/// Three silences, and each of them is a writer this must never stop: a
/// morning's work on a short draft (doubled, but tiny), a chapter added to
/// a long book (a lot, but nowhere near double), and a **first** save,
/// which has no size on disk to have multiplied.
#[test]
fn an_ordinary_save_is_never_asked_about() {
    let dir = tmp().join(format!("yumete-ordinary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // ① A short draft that tripled overnight. 翻倍 alone would stop it.
    let small = dir.join("draft.md");
    std::fs::write(&small, "起。\n".repeat(100)).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&small).unwrap();
    ed.current_buffer_mut()
        .insert(0, &"承轉合。\n".repeat(1_000))
        .unwrap();
    ed.execute(":w").unwrap();
    assert!(
        ed.query().is_none(),
        "a morning's writing is not an accident"
    );

    // ② A long book gaining a chapter. +256 KB alone would stop it.
    let book = dir.join("book.md");
    std::fs::write(&book, "第一稿。\n".repeat(80_000)).unwrap();
    ed.open_file(&book).unwrap();
    ed.current_buffer_mut()
        .insert(0, &"新的一章。\n".repeat(30_000))
        .unwrap();
    ed.execute(":w").unwrap();
    assert!(ed.query().is_none(), "a chapter is not an accident either");

    // ③ The first save of a new file: there is no 「from」 to multiply.
    let fresh = dir.join("new.md");
    ed.new_buffer();
    ed.current_buffer_mut()
        .insert(0, &"甲乙丙丁。\n".repeat(40_000))
        .unwrap();
    ed.execute(&format!(":w {}", fresh.display())).unwrap();
    assert!(
        ed.query().is_none(),
        "a first save has nothing to compare with"
    );
    assert!(fresh.exists());

    std::fs::remove_dir_all(&dir).ok();
}

/// A key that is not one of the answers leaves the question standing.
///
/// The one thing a modal question may never do is let a stray keystroke
/// through to the manuscript behind it — `x` here would be a deletion.
#[test]
fn a_stray_key_does_not_get_past_the_question() {
    let dir = tmp().join(format!("yumete-stray-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chapter = dir.join("ch1.md");
    std::fs::write(&chapter, "第一稿。\n".repeat(2_000)).unwrap();

    let mut ed = Editor::new();
    ed.open_file(&chapter).unwrap();
    ed.current_buffer_mut()
        .insert(0, &"甲乙丙丁戊己庚辛。\n".repeat(40_000))
        .unwrap();
    let before = ed.current_buffer().rope().len_chars();
    ed.execute(":w").unwrap();
    assert!(ed.query().is_some());

    for key in [Key::Char('x'), Key::Char('u'), Key::Enter, Key::Char('j')] {
        ed.on_key(key);
        assert!(ed.query().is_some(), "{key:?} left the question standing");
    }
    assert_eq!(
        ed.current_buffer().rope().len_chars(),
        before,
        "nothing edited"
    );

    // Esc is 「no」 — the answer the last choice spells out.
    ed.on_key(Key::Esc);
    assert!(ed.query().is_none());
    assert!(ed.current_buffer().is_modified());

    std::fs::remove_dir_all(&dir).ok();
}

/// `:wq <名字>` saves the file it names and quits — it does not write a
/// copy and then refuse to leave.
#[test]
fn write_quit_with_a_name_saves_that_name() {
    let dir = tmp().join(format!("yumete-wqn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chapter = dir.join("ch1.md");
    std::fs::write(&chapter, "第一稿\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&chapter).unwrap();
    press(&mut ed, "i");
    type_keys(&mut ed, "改");
    ed.on_key(Key::Esc);
    let out = dir.join("ch1-final.md");
    assert_eq!(
        ed.execute(&format!(":wq {}", out.display())).unwrap(),
        CommandOutcome::Quit,
        "{}",
        ed.status()
    );
    assert!(std::fs::read_to_string(&out).unwrap().contains('改'));
    assert!(!ed.current_buffer().is_modified());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn no_writer_replaces_a_file_the_editor_is_holding() {
    let dir = tmp().join(format!("yumete-ident-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let book = dir.join("main.typ");
    let source = "= 第一章\n\n那年冬天，山下起了大雪。\n";
    std::fs::write(&book, source).unwrap();

    let mut ed = Editor::new();
    ed.open_file(&book).unwrap();

    // Every spelling of this buffer's own file. On Windows there is only the
    // one: a symlink there needs a privilege a test cannot assume it has.
    #[cfg(unix)]
    let spellings = {
        let link = dir.join("draft.typ");
        std::os::unix::fs::symlink(&book, &link).unwrap();
        vec![book.display().to_string(), link.display().to_string()]
    };
    #[cfg(not(unix))]
    let spellings = vec![book.display().to_string()];
    for spelling in &spellings {
        ed.execute(&format!(":export typst {spelling}")).unwrap();
        assert!(
            ed.status().contains("文件本身") || ed.status().contains("正開着"),
            "{spelling}: {}",
            ed.status()
        );
        assert_eq!(
            std::fs::read_to_string(&book).unwrap(),
            source,
            "{spelling} wrote over the manuscript"
        );
    }

    // …and another *open* buffer's file is just as much a manuscript.
    let other = dir.join("ch2.md");
    std::fs::write(&other, "第二章\n").unwrap();
    ed.open_file(&other).unwrap();
    press(&mut ed, "gp");
    assert_eq!(ed.current_buffer().path(), Some(book.as_path()));
    ed.execute(&format!(":export html {}", other.display()))
        .unwrap();
    assert!(
        ed.status()
            .contains(&say!("export.target-is-open", "ch2.md")),
        "{}",
        ed.status()
    );
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "第二章\n");

    // An export onto a file nobody is holding still asks before it
    // replaces one that is already there.
    let out = dir.join("out.html");
    std::fs::write(&out, "早就有的東西\n").unwrap();
    ed.execute(&format!(":export html {}", out.display()))
        .unwrap();
    assert!(
        ed.status()
            .contains(&say!("export.target-exists", out.display())),
        "{}",
        ed.status()
    );
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "早就有的東西\n");
    // …and `:export!` is how you say you meant it.
    ed.execute(&format!(":export! html {}", out.display()))
        .unwrap();
    assert!(
        ed.status().contains(&say!("export.wrote", out.display())),
        "{}",
        ed.status()
    );
    assert!(std::fs::read_to_string(&out).unwrap().contains("那年冬天"));

    std::fs::remove_dir_all(&dir).ok();
}

/// `:w <path>` copies and stays; `:write-as <path>` rebinds and says so.
#[test]
fn writing_a_copy_does_not_move_the_manuscript() {
    let dir = tmp().join(format!("yumete-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chapter = dir.join("ch1.md");
    std::fs::write(&chapter, "第一稿\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&chapter).unwrap();
    press(&mut ed, "i");
    type_keys(&mut ed, "改");
    ed.on_key(Key::Esc);

    let copy = dir.join("copy.md");
    ed.execute(&format!(":w {}", copy.display())).unwrap();
    assert!(std::fs::read_to_string(&copy).unwrap().contains('改'));
    // The keys are still in the chapter, and so is the next `:w`.
    assert_eq!(ed.current_buffer().path(), Some(chapter.as_path()));
    ed.execute(":w").unwrap();
    assert!(std::fs::read_to_string(&chapter).unwrap().contains('改'));

    // The copy exists now, so a second one is a decision.
    press(&mut ed, "i");
    type_keys(&mut ed, "又");
    ed.on_key(Key::Esc);
    assert!(ed.execute(&format!(":w {}", copy.display())).is_err());
    assert!(!std::fs::read_to_string(&copy).unwrap().contains('又'));

    // `:write-as` is the one that moves house.
    let renamed = dir.join("ch1-final.md");
    ed.execute(&format!(":write-as {}", renamed.display()))
        .unwrap();
    assert_eq!(ed.current_buffer().path(), Some(renamed.as_path()));
    assert!(std::fs::read_to_string(&renamed).unwrap().contains('又'));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn write_saves_the_active_buffer_and_quit_then_succeeds() {
    let mut path = tmp();
    path.push(format!("yumete-editor-write-{}.md", std::process::id()));

    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "初稿")
        .expect("the fixture buffer is writable");
    assert!(ed.current_buffer().is_modified());

    // :w to a fresh path (save-as), then the buffer is clean and :q proceeds.
    let outcome = ed
        .execute(&format!(":w {}", path.display()))
        .expect("write");
    assert_eq!(outcome, CommandOutcome::Continue);
    assert!(!ed.current_buffer().is_modified());
    // 存出去的以行尾結尾（照 vim 與 helix）。
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "初稿\n");

    assert_eq!(ed.execute(":q").unwrap(), CommandOutcome::Quit);

    std::fs::remove_file(&path).ok();
}

#[test]
fn write_without_a_name_reports_no_file_name() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "x")
        .expect("the fixture buffer is writable");
    assert!(matches!(ed.execute(":w"), Err(EditorError::NoFileName)));
}

#[test]
fn quit_is_blocked_by_unsaved_changes_but_force_quit_overrides() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "未存")
        .expect("the fixture buffer is writable");

    assert!(matches!(ed.execute(":q"), Err(EditorError::UnsavedChanges)));
    assert_eq!(ed.execute(":q!").unwrap(), CommandOutcome::Quit);
}

#[test]
fn quit_on_a_clean_buffer_proceeds() {
    let mut ed = Editor::new();
    assert_eq!(ed.execute(":q").unwrap(), CommandOutcome::Quit);
}

/// **A character typed and erased is no change**: `[+]` goes and `:q`
/// leaves, the answer `:diff` gives for the same text.
#[test]
fn typing_then_erasing_lets_quit_proceed() {
    let dir = tmp().join(format!("yumete-erase-quit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("page.md");
    std::fs::write(&path, "plain sample text\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&path).unwrap();
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('x'));
    assert!(ed.current_buffer().is_modified());
    ed.on_key(Key::Backspace);
    ed.on_key(Key::Esc);
    assert!(
        !ed.current_buffer().is_modified(),
        "the text is the one on disk"
    );
    assert_eq!(ed.execute(":q").unwrap(), CommandOutcome::Quit);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_failed_save_as_leaves_the_buffer_where_it_was() {
    let dir = tmp().join(format!("yumete-badsave-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chapter.md");
    std::fs::write(&path, "第一稿\n").unwrap();

    let mut ed = Editor::new();
    ed.execute(&format!(":open {}", path.display())).unwrap();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "改");
    ed.on_key(Key::Esc);
    ed.autosave_tick();
    let swap = dir.join(format!(".chapter.md.{}.yumete-swp", std::process::id()));
    assert!(swap.exists());

    // A save-as into a directory that does not exist must change nothing:
    // rebinding to an unwritable path would make every later save and every
    // later recovery write fail, silently.
    let nowhere = dir.join("no-such-dir").join("chapter.md");
    assert!(ed.execute(&format!(":w {}", nowhere.display())).is_err());
    assert_eq!(ed.current_buffer().path(), Some(path.as_path()));
    assert!(
        swap.exists(),
        "a failed save-as took the recovery copy with it"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn leaving_checks_every_open_file_not_just_this_one() {
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "unsaved");
    ed.on_key(Key::Esc);
    // A fresh, clean buffer is current — but the first one is still dirty.
    ed.execute(":new").unwrap();
    assert!(matches!(
        ed.execute(":qa"),
        Err(EditorError::UnsavedChanges)
    ));
    // …and the editor moves to the file that is holding the exit up.
    assert_eq!(ed.current_buffer().text(), "unsaved");
    assert_eq!(ed.execute(":qa!").unwrap(), CommandOutcome::Quit);
}

#[test]
fn write_quit_saves_where_it_is_told_and_refuses_a_nameless_buffer() {
    let dir = tmp().join(format!("yumete-wq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("saved.txt");

    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "文");
    ed.on_key(Key::Esc);
    // With no path, `:wq` neither writes nor quits.
    assert!(matches!(ed.execute(":wq"), Err(EditorError::NoFileName)));

    // `:wq <path>` is a save-as, like `:w <path>`.
    let out = ed.execute(&format!(":wq {}", path.display())).unwrap();
    assert_eq!(out, CommandOutcome::Quit);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "文\n");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_project_says_which_markup_its_files_are_in() {
    let dir = tmp().join(format!("yumete-synconf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // A chapter that is nothing but writing: there is no Typst in it to
    // find, so reading the file cannot settle it. The project can.
    std::fs::write(dir.join("ch01.txt"), "那年冬天，雪下得比往常都早。\n").unwrap();
    std::fs::write(dir.join("筆記.txt"), "那年冬天。\n").unwrap();

    let mut ed = Editor::new();
    ed.set_syntax_by_name(HashMap::from([
        ("txt".to_string(), crate::syntax::Syntax::Typst),
        ("筆記.txt".to_string(), crate::syntax::Syntax::Markdown),
    ]));
    ed.execute(&format!(":open {}", dir.join("ch01.txt").display()))
        .unwrap();
    assert_eq!(ed.syntax(), crate::syntax::Syntax::Typst, "by extension");
    // The exact name wins: "all my .txt are Typst, except that one".
    ed.execute(&format!(":open {}", dir.join("筆記.txt").display()))
        .unwrap();
    assert_eq!(ed.syntax(), crate::syntax::Syntax::Markdown, "by name");

    std::fs::remove_dir_all(&dir).ok();
}

/// `.yumete` first, `.git` second, the working directory itself last.
///
/// Warning: **問的是工作路徑，不是打開了哪幾個檔**。`open_file` 不挪根；要
/// `set_root`——而那正是命令行做的事。
#[test]
fn the_project_root_prefers_yumete_then_git_then_here() {
    let dir = tmp().join(format!("yumete-root-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("repo");
    let book = repo.join("book");
    std::fs::create_dir_all(book.join("卷一")).unwrap();
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    let chapter = book.join("卷一/一.md");
    std::fs::write(&chapter, "甲\n").unwrap();

    // `set_root` canonicalises（macOS 的 `/var` 是 `/private/var` 的符號鏈接），
    // 所以兩頭都走一遍再比。
    let same = |a: &std::path::Path, b: &std::path::Path| {
        std::fs::canonicalize(a).unwrap() == std::fs::canonicalize(b).unwrap()
    };
    let mut ed = Editor::new();
    // `set_root` 只收文件夾（照 helix：給一個檔不動工作路徑）。
    ed.set_root(&book.join("卷一"));
    ed.open_file(chapter.clone()).unwrap();
    assert!(
        same(&ed.project_root(), &repo),
        "no .yumete yet, so the repository"
    );

    std::fs::create_dir_all(book.join(".yumete")).unwrap();
    assert!(
        same(&ed.project_root(), &book),
        ".yumete wins over a .git further up"
    );

    // Neither mark anywhere: the chapter's own directory, not the repository
    // this suite is running in.
    let bare = dir.join("bare");
    std::fs::create_dir_all(&bare).unwrap();
    std::fs::write(bare.join("散.md"), "乙\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&bare);
    ed.open_file(bare.join("散.md")).unwrap();
    assert!(same(&ed.project_root(), &bare), "the file's own directory");

    // **打開別處一個檔不把根挪走**——這正是 `gd` 跳進 rustup 之後要的。
    let far = dir.join("別處");
    std::fs::create_dir_all(&far).unwrap();
    std::fs::write(far.join("x.md"), "丙\n").unwrap();
    ed.open_file(far.join("x.md")).unwrap();
    assert!(
        same(&ed.project_root(), &bare),
        "跳到別處，項目還是原來那個"
    );

    // Nothing named at all: there is nowhere else to ask.
    let ed = Editor::new();
    assert_eq!(
        ed.project_root(),
        crate::editor::book_root(&std::env::current_dir().unwrap())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`:wa` that stops to ask lands on that file properly, not halfway** (#350).
///
/// The loop moved `self.current` by hand and put it back at the end — except
/// on the one path that does not reach the end. Stopping on the file that
/// asked left the editor showing that file with the *previous* file's cursor,
/// caches and grid; one `x` afterwards indexed a 120 002-character rope at
/// character 300 000 and took the process down with it.
#[test]
fn write_all_that_stops_to_ask_stands_on_that_file_properly() {
    let dir = tmp().join(format!("yumete-wa-ask-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let long = dir.join("long.md");
    let grown = dir.join("grown.md");
    std::fs::write(&long, format!("{}\n", "雪".repeat(400_000))).unwrap();
    std::fs::write(&grown, "甲\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&long).unwrap();
    ed.open_file(&grown).unwrap();
    // What `t F` does to a chapter: far more text than the file on disk holds,
    // which is the one thing the oversize gate stops to ask about.
    let _ = ed.buffers[1].insert(0, &"乙".repeat(120_000));
    ed.show_buffer_at(0);
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('丙'));
    ed.on_key(Key::Esc);
    ed.set_cursor(300_000);

    ed.execute(":wa").unwrap();
    assert!(
        ed.query.is_some(),
        "the grown file asks before it is written"
    );
    assert_eq!(ed.current, 1, "and the question is asked standing on it");
    assert!(
        ed.sel.head() <= ed.current_buffer().char_count(),
        "cursor {} is not in a document of {} characters",
        ed.sel.head(),
        ed.current_buffer().char_count()
    );

    // `n` — do not write it — and then an ordinary keystroke, which is where
    // the old state came apart.
    press(&mut ed, "n");
    press(&mut ed, "x");

    // The chapter that was left keeps its place for when the writer goes back.
    ed.show_buffer_at(0);
    assert_eq!(ed.sel.head(), 300_000, "the chapter remembers where it was");

    let _ = std::fs::remove_dir_all(&dir);
}

/// `:wqa` (and `:xa`) saves what changed and leaves; a file it could not
/// save keeps the editor open, standing where `:wa` left it.
#[test]
fn write_quit_all_leaves_only_when_everything_is_on_disk() {
    let dir = tmp().join(format!("yumete-wqa-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.md");
    let b = dir.join("b.md");
    std::fs::write(&a, "甲\n").unwrap();
    std::fs::write(&b, "乙\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    ed.open_file(&b).unwrap();
    let _ = ed.buffers[0].insert(0, "一");
    let _ = ed.buffers[1].insert(0, "二");
    assert_eq!(ed.execute(":wqa").unwrap(), CommandOutcome::Quit);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "一甲\n");
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "二乙\n");

    // A scratch buffer has nowhere to go, so the editor stays.
    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    let _ = ed.buffers[0].insert(0, "三");
    ed.execute(":new").unwrap();
    let at = ed.current;
    let _ = ed.buffers[at].insert(0, "草");
    assert_eq!(ed.execute(":xa").unwrap(), CommandOutcome::Continue);
    assert_eq!(
        std::fs::read_to_string(&a).unwrap(),
        "三一甲\n",
        "what could be saved was"
    );
    assert!(ed.buffers.iter().any(|b| b.is_modified()));
    // `:wqa!` leaves anyway, the scratch buffer thrown away as `:qa!` would.
    assert_eq!(ed.execute(":wqa!").unwrap(), CommandOutcome::Quit);

    // A file changed outside: `:wqa` will not write over it and stays;
    // `:wqa!` writes this version over it, as `:w!` does, and leaves.
    let mut ed = Editor::new();
    ed.open_file(&b).unwrap();
    let _ = ed.buffers[0].insert(0, "四");
    std::fs::write(&b, "外面改的一行\n").unwrap();
    assert_eq!(ed.execute(":wqa").unwrap(), CommandOutcome::Continue);
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "外面改的一行\n");
    assert_eq!(ed.execute(":wqa!").unwrap(), CommandOutcome::Quit);
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "四二乙\n");

    let _ = std::fs::remove_dir_all(&dir);
}

/// `:x!` and `:wa!` (helix's `exit!` and `write-all!`) write over a file
/// changed outside, as `:wq!` and `:w!` do; without the bang they refuse.
#[test]
fn exit_and_write_all_bang_write_over_a_file_changed_outside() {
    let dir = tmp().join(format!("yumete-x-bang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.md");
    let b = dir.join("b.md");

    for bang in [":x!", ":xit!"] {
        std::fs::write(&a, "甲\n").unwrap();
        let mut ed = Editor::new();
        ed.open_file(&a).unwrap();
        let _ = ed.buffers[0].insert(0, "一");
        std::fs::write(&a, "外面改的一行\n").unwrap();
        assert!(
            !matches!(ed.execute(":x"), Ok(CommandOutcome::Quit)),
            "`:x` refuses"
        );
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "外面改的一行\n");
        assert_eq!(ed.execute(bang).unwrap(), CommandOutcome::Quit, "{bang}");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "一甲\n", "{bang}");
    }

    std::fs::write(&a, "甲\n").unwrap();
    std::fs::write(&b, "乙\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    ed.open_file(&b).unwrap();
    let _ = ed.buffers[0].insert(0, "一");
    let _ = ed.buffers[1].insert(0, "二");
    std::fs::write(&a, "外面改的一行\n").unwrap();
    std::fs::write(&b, "外面也改了\n").unwrap();
    let _ = ed.execute(":wa");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "外面改的一行\n");
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "外面也改了\n");
    ed.execute(":wa!").unwrap();
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "一甲\n");
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "二乙\n");

    let _ = std::fs::remove_dir_all(&dir);
}

/// `:wqa!` leaves past a file it could not save, and keeps that file's
/// recovery copy; a standing size question stops it, bang or not.
#[test]
fn forced_write_quit_all_keeps_what_it_could_not_save() {
    let dir = tmp().join(format!("yumete-wqa-bang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let locked = dir.join("locked.md");
    std::fs::write(&locked, "甲\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&locked).unwrap();
    let _ = ed.buffers[0].insert(0, "改");
    ed.execute(":readonly").unwrap();
    assert_eq!(ed.execute(":wqa!").unwrap(), CommandOutcome::Quit);
    assert_eq!(
        std::fs::read_to_string(&locked).unwrap(),
        "甲\n",
        "the lock held"
    );
    let copy = ed.buffers[0].recovery_copy().expect("a copy was written");
    assert!(
        copy.exists(),
        "the edit it could not save is kept for the next open"
    );
    assert!(
        std::fs::read_to_string(copy).unwrap().contains("改甲"),
        "and it holds the edit"
    );

    // The size question: `:wqa!` stops on the file that asked, and the files
    // after it are neither saved nor thrown away.
    let long = dir.join("long.md");
    let grown = dir.join("grown.md");
    let after = dir.join("after.md");
    std::fs::write(&long, format!("{}\n", "雪".repeat(400_000))).unwrap();
    std::fs::write(&grown, "甲\n").unwrap();
    std::fs::write(&after, "乙\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&long).unwrap();
    ed.open_file(&grown).unwrap();
    ed.open_file(&after).unwrap();
    let _ = ed.buffers[1].insert(0, &"乙".repeat(120_000));
    let _ = ed.buffers[2].insert(0, "丙");
    assert_eq!(ed.execute(":wqa!").unwrap(), CommandOutcome::Continue);
    assert!(ed.query.is_some(), "the grown file asks");
    assert_eq!(ed.current, 1, "standing on the file that asked");
    assert!(
        ed.buffers[2].is_modified(),
        "the file after it is still open and unsaved"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// `:wqa` on the settings panel saves every buffer and never closes the
/// editor.
#[test]
fn write_quit_all_on_the_settings_panel_saves_and_stays() {
    let dir = tmp().join(format!("yumete-wqa-panel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.md");
    std::fs::write(&file, "甲\n").unwrap();
    for line in [":wqa", ":wqa!"] {
        let mut ed = Editor::new();
        ed.open_file(&file).unwrap();
        let _ = ed.buffers[0].insert(0, "一");
        ed.set_settings_open(true);
        assert_eq!(
            ed.execute(line).unwrap(),
            CommandOutcome::Continue,
            "{line}"
        );
        assert!(
            !ed.buffers[0].is_modified(),
            "{line} saved the buffer, as :wa does here"
        );
        std::fs::write(&file, "甲\n").unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `:read` puts a file in on new lines below the cursor line (vim's `:r`),
/// under every keymap.
#[test]
fn read_puts_a_file_in_below_the_cursor_line() {
    let file = tmp().join(format!("yumete-read-{}.txt", std::process::id()));
    std::fs::write(&file, "INS\n").unwrap();
    let read = format!(":read {}", file.display());
    let helix = |keys: &str| {
        let mut ed = typed("abc\ndef\n");
        press(&mut ed, "gg");
        press(&mut ed, keys);
        ed.execute(&read).unwrap();
        ed.current_buffer().text().to_string()
    };
    assert_eq!(
        helix("l"),
        "abc\nINS\ndef\n",
        "helix's keys, below the line too"
    );
    assert_eq!(helix("x"), "abc\nINS\ndef\n");

    let mut ed = typed("abc\ndef");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggl");
    ed.execute(&read).unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "abc\nINS\ndef",
        "below the cursor line"
    );
    assert_eq!(ed.cursor_line(), 1, "on the first line read in");
    press(&mut ed, "G");
    ed.execute(&read).unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "abc\nINS\ndef\nINS\n",
        "after a last line with no break"
    );

    let mut ed = typed("abc\n");
    let why = ed.execute(":read /no/such/file").unwrap_err().to_string();
    assert!(
        why.starts_with("/no/such/file: "),
        "the error names the file: {why}"
    );
    assert_eq!(ed.current_buffer().text(), "abc\n");

    // An empty file puts nothing in; a CRLF file read into an LF one, and an
    // LF file into a CRLF one, take the receiving file's ending, and the
    // other file's byte-order mark stays behind.
    std::fs::write(&file, "").unwrap();
    let mut ed = typed("abc\ndef\n");
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "gg");
    ed.execute(&read).unwrap();
    assert_eq!(ed.current_buffer().text(), "abc\ndef\n");
    std::fs::write(&file, "\u{feff}one\r\ntwo\r\n").unwrap();
    ed.execute(&read).unwrap();
    assert_eq!(ed.current_buffer().text(), "abc\none\ntwo\ndef\n");
    std::fs::write(&file, "one\ntwo").unwrap();
    let mut ed = Editor::new();
    ed.add_buffer(crate::Buffer::from_text("abc\r\ndef"));
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "G");
    ed.execute(&read).unwrap();
    assert_eq!(ed.current_buffer().text(), "abc\r\ndef\r\none\r\ntwo\r\n");
    assert_eq!(ed.cursor_line(), 2);
    let _ = std::fs::remove_file(&file);
}

/// **vim's `:set`, `:setf` and `:ene`**: `:set` takes what a
/// modeline takes, into this buffer.
#[test]
fn vims_set_setf_ene_and_tabnew() {
    let mut ed = typed_vim("x = 1\n");
    ed.execute(":set ft=python ts=2 sw=2 et").unwrap();
    assert_eq!(
        ed.syntax().name(),
        crate::syntax::Syntax::parse("python").unwrap().name()
    );
    assert_eq!(
        (ed.tab_stop(), ed.indent_width(), ed.tab_spaces()),
        (2, 2, true)
    );
    ed.execute(":setf rust").unwrap();
    assert_eq!(
        ed.syntax().name(),
        crate::syntax::Syntax::parse("rust").unwrap().name()
    );
    // A word that is not one of vim's five is a setting's name: the panel
    // goes looking for it, and says so when there is none.
    ed.execute(":set nu").unwrap();
    assert!(ed.take_settings_request());
    assert_eq!(ed.take_settings_target().as_deref(), Some("nu"));
    // A question about any other name goes to the settings page too, which
    // says the value or that there is no such setting.
    ed.execute(":set nu?").unwrap();
    assert_eq!(ed.take_settings_target().as_deref(), Some("nu?"));
    // vim's `name=value` spelling with a name none of vim's goes there as
    // well, whole, to be read as yumete's own setting or refused there.
    ed.execute(":set key_menu_delay=-1").unwrap();
    assert!(ed.take_settings_request());
    assert_eq!(
        ed.take_settings_target().as_deref(),
        Some("key_menu_delay=-1")
    );
    ed.execute(":se tw=60").unwrap();
    assert_eq!(ed.current_buffer().local().text_width, Some(60));
    // …and `gq` fills to it, as vim's does (nvim gives these three lines on
    // `:set tw=20` and `gqq`).
    let mut tw = typed_vim("the quick brown fox jumps over the lazy dog again\n");
    tw.execute(":set tw=20").unwrap();
    press(&mut tw, "gqq");
    assert_eq!(
        tw.current_buffer().text(),
        "the quick brown fox\njumps over the lazy\ndog again\n"
    );
    tw.execute(":set tw=0").unwrap();
    press(&mut tw, "gqip");
    assert_eq!(
        tw.current_buffer().text(),
        "the quick brown fox jumps over the lazy dog again\n",
        "0 is the factory 79"
    );

    // A question is answered, and a wrong value is said to be one.
    ed.execute(":set ts? sw et?").unwrap();
    assert_eq!(ed.status(), "ts=2 sw=2 et");
    ed.execute(":set ft").unwrap();
    assert_eq!(ed.status(), "ft=rust");
    ed.execute(":set ft=nosuchlang").unwrap();
    assert_eq!(ed.status(), say!("render.no-such-markup", "nosuchlang"));
    assert_eq!(ed.syntax().name(), "rust", "nothing changed");
    ed.execute(":setf").unwrap();
    assert_eq!(ed.status(), say!("render.markup-is", "rust"));
    // vim's file type names, which `:setf` was given for.
    ed.execute(":setf typescriptreact").unwrap();
    assert_eq!(
        ed.syntax().name(),
        crate::syntax::Syntax::parse("tsx").unwrap().name()
    );
    ed.execute(":setf rust").unwrap();
    ed.execute(":set ts=4 tw?").unwrap();
    assert_eq!(
        ed.status(),
        format!("{} tw=60", say!("cmd.set-took", "ts=4"))
    );
    let Err(said) = ed.execute(":ene other.txt") else {
        panic!(":ene takes nothing")
    };
    assert!(
        said.to_string()
            .starts_with(&say!("cmd.takes-nothing-after-it", "ene", "other.txt")),
        "{said}"
    );
    let tabs = ed.buffer_count();
    ed.execute(":ene").unwrap();
    assert_eq!(ed.buffer_count(), tabs + 1, ":ene");
    // `:tabn` is vim's `:tabnext`: it opens nothing and says where the walk
    // is; vim's `:tabnew` is no spelling here, a file being `:open`'s.
    for word in [":tabn", ":tabnext", ":tabne", ":tabnew"] {
        assert!(ed.execute(word).is_err(), "{word}");
        assert_eq!(ed.buffer_count(), tabs + 1, "{word} opened nothing");
    }
}

/// **A character the file's encoding cannot hold**: the save stops and asks
/// in the central window; `u` saves as UTF-8, `w` writes `&#NNNN;` (and the
/// buffer says so, undoably), `n` writes nothing.
#[test]
fn saving_what_big5_cannot_hold_asks_what_to_do() {
    use crate::encoding::BIG5;
    let dir = tmp().join(format!("yumete-unenc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.txt");
    let text = "清晨的霧氣還沒有散去，小鎮的石板路上已經有了行人。\n";
    let bytes = BIG5.encode(text).0.into_owned();
    let open = |ed: &mut Editor| {
        std::fs::write(&path, &bytes).unwrap();
        ed.open_file(&path).unwrap();
        assert_eq!(ed.current_buffer().encoding(), BIG5);
        press(ed, "i简");
        ed.on_key(Key::Esc);
    };

    // `n`: nothing written, the buffer still holds 简 and is unsaved.
    let mut ed = Editor::new();
    open(&mut ed);
    ed.execute("w").unwrap();
    let asked = ed.query().expect("the save asks");
    assert_eq!(
        asked.choices.iter().map(|a| a.key).collect::<String>(),
        "uwn"
    );
    ed.answer_query(Key::Esc);
    assert_eq!(std::fs::read(&path).unwrap(), bytes, "untouched");
    assert!(ed.current_buffer().is_modified());

    // `w`: written as Big5 with 简 as &#31616;, and the buffer says the same;
    // `u` (undo) brings 简 back.
    ed.execute("w").unwrap();
    ed.answer_query(Key::Char('w'));
    let on_disk = BIG5.decode(&std::fs::read(&path).unwrap()).0.into_owned();
    assert!(on_disk.starts_with("&#31616;清晨"), "{on_disk}");
    assert_eq!(ed.current_buffer().text(), on_disk);
    press(&mut ed, "u");
    assert!(ed.current_buffer().text().starts_with("简清晨"));

    // `u` (the answer): saved as UTF-8 from now on.
    let mut ed = Editor::new();
    open(&mut ed);
    ed.execute("w").unwrap();
    ed.answer_query(Key::Char('u'));
    assert_eq!(ed.current_buffer().encoding(), crate::encoding::UTF_8);
    assert!(String::from_utf8(std::fs::read(&path).unwrap())
        .unwrap()
        .starts_with("简清晨"));

    // After `:wq`, an answer that saves goes on to quit.
    let mut ed = Editor::new();
    open(&mut ed);
    ed.execute("wq").unwrap();
    assert!(ed.query().is_some(), ":wq asks too, and does not leave yet");
    assert_eq!(ed.on_key(Key::Char('u')), KeyOutcome::Quit);

    std::fs::remove_dir_all(&dir).ok();
}

/// **A file too short to tell opens a picker of encodings**, each previewed;
/// the choice opens it and is remembered for the file, while it keeps its
/// size. `:open ++enc=` says it outright.
#[test]
fn a_short_legacy_file_asks_once_and_is_remembered() {
    use crate::encoding::{BIG5, GB18030};
    let dir = tmp().join(format!("yumete-encpick-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("short.txt");
    // 「第一段」 in Big5: too short to tell.
    std::fs::write(&path, b"\xb2\xc4\xa4\x40\xacq\n").unwrap();
    let paths = (dir.join("config.toml"), dir.join("data"));

    let mut ed = Editor::new();
    ed.knows_its_paths(paths.0.clone(), paths.1.clone());
    assert!(ed.open_file(&path).is_err(), "not opened yet");
    let picker = ed.picker().expect("the picker asks which encoding");
    let offered: Vec<&str> = picker.items().iter().map(|i| i.label()).collect();
    assert!(
        offered.contains(&"Big5") && offered.contains(&"GB18030"),
        "{offered:?}"
    );
    for c in "big5".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    assert_eq!(ed.current_buffer().encoding(), BIG5);
    assert_eq!(ed.current_buffer().text(), "第一段\n");
    assert!(paths.1.join("encodings.txt").is_file());

    // Remembered: the next session opens it without asking.
    let mut again = Editor::new();
    again.knows_its_paths(paths.0.clone(), paths.1.clone());
    again.open_file(&path).unwrap();
    assert!(again.picker().is_none());
    assert_eq!(again.current_buffer().encoding(), BIG5);

    // A file of another size is not the one chosen for: asked again.
    std::fs::write(&path, b"\xb2\xc4\xa4\x40\xacq\xb2\xc4\n").unwrap();
    let mut third = Editor::new();
    third.knows_its_paths(paths.0.clone(), paths.1.clone());
    assert!(third.open_file(&path).is_err());
    assert!(third.picker().is_some());

    // `:open ++enc=` says it outright, and `:open ++enc=` with no file reads
    // this one again in it.
    let mut told = Editor::new();
    told.knows_its_paths(paths.0, paths.1);
    told.execute(&format!("open ++enc=gb18030 {}", path.display()))
        .unwrap();
    assert_eq!(told.current_buffer().encoding(), GB18030);
    told.execute("open ++enc=big5").unwrap();
    assert_eq!(told.current_buffer().encoding(), BIG5);
    assert!(told.current_buffer().text().starts_with("第一段"));

    std::fs::remove_dir_all(&dir).ok();
}

/// **`:read` reads in the buffer's encoding**: a Big5 note read into a Big5
/// chapter is text.
#[test]
fn reading_a_big5_note_into_a_big5_chapter() {
    use crate::encoding::BIG5;
    let dir = tmp().join(format!("yumete-encread-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chapter = dir.join("chapter.txt");
    let note = dir.join("note.txt");
    let text = "清晨的霧氣還沒有散去，小鎮的石板路上已經有了行人。\n";
    std::fs::write(&chapter, BIG5.encode(text).0).unwrap();
    std::fs::write(&note, BIG5.encode("霧\n").0).unwrap();
    let mut ed = Editor::new();
    ed.open_file(&chapter).unwrap();
    ed.execute(&format!("read {}", note.display())).unwrap();
    let now = ed.current_buffer().text();
    assert_eq!(
        now.matches('霧').count(),
        2,
        "the note came in as 霧, not as mojibake: {now}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **The answers to the encoding question**: a copy's answer changes the
/// copy only, the `!` is kept, `:wa` goes on with the rest, and `:write-as`
/// asks too.
#[test]
fn the_encoding_answers_touch_only_what_was_being_written() {
    use crate::encoding::BIG5;
    let dir = tmp().join(format!("yumete-unenc2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.txt");
    let bytes = BIG5
        .encode("清晨的霧氣還沒有散去，小鎮的石板路上已經有了行人。\n")
        .0
        .into_owned();
    let open = |ed: &mut Editor| {
        std::fs::write(&path, &bytes).unwrap();
        ed.open_file(&path).unwrap();
        press(ed, "i简");
        ed.on_key(Key::Esc);
    };

    // `:w copy` then `u`: the copy is UTF-8, the buffer is still Big5 and
    // still holds 简.
    let copy = dir.join("copy.txt");
    let mut ed = Editor::new();
    open(&mut ed);
    ed.execute(&format!("w {}", copy.display())).unwrap();
    ed.answer_query(Key::Char('u'));
    assert!(String::from_utf8(std::fs::read(&copy).unwrap())
        .unwrap()
        .starts_with("简清晨"));
    assert_eq!(ed.current_buffer().encoding(), BIG5);
    assert!(ed.current_buffer().text().starts_with("简清晨"));

    // `:w! copy` then `w`: written over, with the reference, and the buffer
    // keeps 简.
    ed.execute(&format!("w! {}", copy.display())).unwrap();
    ed.answer_query(Key::Char('w'));
    let on_disk = BIG5.decode(&std::fs::read(&copy).unwrap()).0.into_owned();
    assert!(on_disk.starts_with("&#31616;清晨"), "{on_disk}");
    assert!(ed.current_buffer().text().starts_with("简清晨"));

    // `:wa`: the answer saves the file that asked, then the rest.
    let other = dir.join("other.md");
    std::fs::write(&other, "one\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&other).unwrap();
    press(&mut ed, "ix");
    ed.on_key(Key::Esc);
    open(&mut ed);
    ed.execute("wa").unwrap();
    ed.answer_query(Key::Char('u'));
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "xone\n");
    assert!(ed.buffers.iter().all(|b| !b.is_modified()));

    // `:write-as` asks, and `u` saves under the new name.
    let renamed = dir.join("renamed.txt");
    let mut ed = Editor::new();
    open(&mut ed);
    ed.execute(&format!("write-as {}", renamed.display()))
        .unwrap();
    assert!(ed.query().is_some(), ":write-as asks");
    ed.answer_query(Key::Char('u'));
    assert!(String::from_utf8(std::fs::read(&renamed).unwrap())
        .unwrap()
        .starts_with("简清晨"));
    assert_eq!(ed.current_buffer().path(), Some(renamed.as_path()));

    std::fs::remove_dir_all(&dir).ok();
}

/// **What is remembered of an encoding stays true**: a save keeps the size,
/// a UTF-8 file is never read in a remembered or guessed legacy encoding, and
/// two files that cannot be told are asked about one after the other.
#[test]
fn remembered_and_guessed_encodings_stay_out_of_the_way() {
    use crate::encoding::{BIG5, GB18030};
    let dir = tmp().join(format!("yumete-encmem-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let paths = (dir.join("config.toml"), dir.join("data"));
    let fresh = || {
        let mut ed = Editor::new();
        ed.knows_its_paths(paths.0.clone(), paths.1.clone());
        ed
    };

    // Told Big5, edited and saved: still Big5 next time, not asked again.
    let short = dir.join("short.txt");
    std::fs::write(&short, b"\xb2\xc4\xa4\x40\xacq\n").unwrap();
    let mut ed = fresh();
    ed.open_file_as(&short, Some(BIG5)).unwrap();
    press(&mut ed, "i第");
    ed.on_key(Key::Esc);
    ed.execute("w").unwrap();
    let mut again = fresh();
    again.open_file(&short).unwrap();
    assert_eq!(again.current_buffer().encoding(), BIG5);
    assert!(again.current_buffer().text().starts_with("第第一段"));

    // `--encoding` for a UTF-8 file opens it as UTF-8, and remembers nothing.
    let utf8 = dir.join("utf8.md");
    std::fs::write(&utf8, "清晨的雾气还没有散去\n").unwrap();
    let mut ed = fresh();
    ed.open_file_guessing(&utf8, Some(GB18030)).unwrap();
    assert_eq!(ed.current_buffer().encoding(), crate::encoding::UTF_8);
    assert_eq!(ed.current_buffer().text(), "清晨的雾气还没有散去\n");

    // …and for a file that cannot be told, it answers the question.
    let other = dir.join("other.txt");
    std::fs::write(&other, b"\xb2\xc4\xa4\x40\xacq\n").unwrap();
    let mut ed = fresh();
    ed.open_file_guessing(&other, Some(BIG5)).unwrap();
    assert!(ed.picker().is_none());
    assert_eq!(ed.current_buffer().text(), "第一段\n");

    // Two that cannot be told: the second waits for the first's picker.
    let (one, two) = (dir.join("one.txt"), dir.join("two.txt"));
    std::fs::write(&one, b"\xb2\xc4\xa4\x40\xacq\n").unwrap();
    std::fs::write(&two, b"\xb2\xc4\xa4\x40\xacq\n").unwrap();
    let mut ed = Editor::new();
    assert!(ed.open_file(&one).is_err());
    assert!(ed.open_file(&two).is_err());
    let title = |ed: &Editor| ed.picker().map(|p| p.title.clone()).unwrap_or_default();
    assert!(title(&ed).contains("one.txt"), "{}", title(&ed));
    ed.on_key(Key::Esc);
    assert!(title(&ed).contains("two.txt"), "{}", title(&ed));

    std::fs::remove_dir_all(&dir).ok();
}

/// **A file's vim modeline is its own**: the type, tab stop and indent width
/// it names hold for that file, not the next, give way to a typed
/// `:indent-width`, are read again by `:reload`, and are left alone with
/// `[editor] modeline` off.
#[test]
fn a_modeline_sets_this_file_and_no_other() {
    let dir = tmp().join(format!("yumete-modeline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let notes = dir.join("notes.txt");
    std::fs::write(
        &notes,
        "def f():\n  return 1\n# vim: set ft=python ts=2 sw=2:\n",
    )
    .unwrap();
    let plain = dir.join("plain.txt");
    std::fs::write(&plain, "一\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&notes).unwrap();
    assert_eq!(ed.current_buffer().syntax().name(), "python");
    assert!(
        !ed.current_buffer().syntax_was_guessed(),
        "the file's own word"
    );
    assert_eq!((ed.tab_stop(), ed.indent_width()), (2, 2));
    ed.open_file(&plain).unwrap();
    assert_eq!(
        (ed.tab_stop(), ed.indent_width()),
        (8, 4),
        "the other file keeps the editor's"
    );
    ed.show_buffer_at(0);
    assert_eq!(ed.indent_width(), 2);

    ed.execute("indent-width 6").unwrap();
    assert_eq!(ed.indent_width(), 6, "typed, it wins");
    ed.execute("reload").unwrap();
    assert_eq!(
        ed.indent_width(),
        2,
        "read again, the modeline says it again"
    );

    let mut off = Editor::new();
    off.set_modeline(false);
    off.open_file(&notes).unwrap();
    assert_eq!(off.tab_stop(), 8);
    assert_ne!(off.current_buffer().syntax().name(), "python");
    std::fs::remove_dir_all(&dir).ok();
}

/// A folder of its own for an EditorConfig test, and an editor that looks
/// in no folder above it.
fn editorconfig_place(name: &str) -> (std::path::PathBuf, Editor) {
    let dir = tmp().join(format!("yumete-ec-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut ed = Editor::new();
    ed.set_editorconfig_stop(dir.clone());
    (dir, ed)
}

/// **EditorConfig sits under a modeline and a typed setting, over the
/// file's own indentation**, and `:info` names the file and what it took.
#[test]
fn editorconfig_sits_between_the_modeline_and_the_guess() {
    let (dir, mut ed) = editorconfig_place("order");
    std::fs::write(
        dir.join(".editorconfig"),
        "[*]\nindent_style = space\nindent_size = 4\ntab_width = 6\n",
    )
    .unwrap();
    let lined = dir.join("lined.txt");
    std::fs::write(&lined, "a\n  b\n# vim: set sw=2:\n").unwrap();
    let guessed = dir.join("guessed.txt");
    std::fs::write(&guessed, "a\n\tb\n\t\tc\n").unwrap();

    ed.open_file(&lined).unwrap();
    assert_eq!(ed.indent_width(), 2, "the modeline over EditorConfig");
    assert_eq!(ed.tab_stop(), 6);
    ed.open_file(&guessed).unwrap();
    assert_eq!(
        (ed.indent_width(), ed.tab_spaces()),
        (4, true),
        "EditorConfig over the TABs the file shows"
    );
    let report = ed.file_report(None, false);
    assert!(report.contains(".editorconfig`"), "{report}");
    assert!(
        report.contains("indent_style=space indent_size=4 tab_width=6"),
        "{report}"
    );
    ed.execute(":set sw=3").unwrap();
    assert_eq!(ed.indent_width(), 3, "set by hand, over all");
    ed.execute("indent-width 5").unwrap();
    ed.execute("indent-tab tab").unwrap();
    assert_eq!(
        (ed.indent_width(), ed.tab_spaces()),
        (5, false),
        "typed, over all"
    );

    let mut off = Editor::new();
    off.set_editorconfig_stop(dir.clone());
    off.set_editorconfig(false);
    off.open_file(&guessed).unwrap();
    assert_eq!(
        (off.tab_stop(), off.tab_spaces()),
        (8, false),
        "off, the file is not read"
    );
    assert!(off.current_buffer().editorconfig().files.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

/// **`insert_final_newline = false` adds none and takes none away**, and
/// `true` adds one where the setting is off.
#[test]
fn editorconfig_final_newline_adds_but_never_takes_away() {
    let (dir, mut ed) = editorconfig_place("final");
    std::fs::create_dir_all(dir.join("keep")).unwrap();
    std::fs::create_dir_all(dir.join("add")).unwrap();
    std::fs::write(
        dir.join("keep/.editorconfig"),
        "[*]\ninsert_final_newline = false\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("add/.editorconfig"),
        "[*]\ninsert_final_newline = true\n",
    )
    .unwrap();
    let bare = dir.join("keep/bare.txt");
    let ended = dir.join("keep/ended.txt");
    let added = dir.join("add/bare.txt");
    std::fs::write(&bare, "one").unwrap();
    std::fs::write(&ended, "one\n").unwrap();
    std::fs::write(&added, "one").unwrap();
    for file in [&bare, &ended] {
        ed.open_file(file).unwrap();
        press(&mut ed, "ix");
        ed.on_key(Key::Esc);
        ed.execute("w").unwrap();
    }
    assert_eq!(std::fs::read_to_string(&bare).unwrap(), "xone");
    assert_eq!(std::fs::read_to_string(&ended).unwrap(), "xone\n");
    ed.set_insert_final_newline(false);
    ed.open_file(&added).unwrap();
    press(&mut ed, "ix");
    ed.on_key(Key::Esc);
    ed.execute("w").unwrap();
    assert_eq!(std::fs::read_to_string(&added).unwrap(), "xone\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A line ending and a charset are a new file's only**: a CRLF file in
/// UTF-8 is written back CRLF in UTF-8 under `end_of_line = lf` and
/// `charset = utf-16le`, and a new file under `end_of_line = crlf` starts
/// CRLF.
#[test]
fn editorconfig_line_ending_and_charset_are_a_new_files_only() {
    let (dir, mut ed) = editorconfig_place("ending");
    std::fs::create_dir_all(dir.join("lf")).unwrap();
    std::fs::create_dir_all(dir.join("crlf")).unwrap();
    std::fs::write(
        dir.join("lf/.editorconfig"),
        "[*]\nend_of_line = lf\ncharset = utf-16le\n",
    )
    .unwrap();
    std::fs::write(dir.join("crlf/.editorconfig"), "[*]\nend_of_line = crlf\n").unwrap();
    let old = dir.join("lf/old.txt");
    std::fs::write(&old, "一\r\n二\r\n").unwrap();
    ed.open_file(&old).unwrap();
    assert!(!ed.current_buffer().is_modified());
    press(&mut ed, "o");
    press(&mut ed, "三");
    ed.on_key(Key::Esc);
    ed.execute("w").unwrap();
    assert_eq!(
        std::fs::read(&old).unwrap(),
        "一\r\n三\r\n二\r\n".as_bytes()
    );

    let new = dir.join("crlf/new.txt");
    ed.open_file(&new).unwrap();
    assert_eq!(ed.current_buffer().ending(), "\r\n");
    assert!(!ed.current_buffer().is_modified(), "nothing typed yet");
    press(&mut ed, "i一");
    ed.on_key(Key::Enter);
    press(&mut ed, "二");
    ed.on_key(Key::Esc);
    ed.execute("w").unwrap();
    assert_eq!(std::fs::read(&new).unwrap(), "一\r\n二\r\n".as_bytes());
    std::fs::remove_dir_all(&dir).ok();
}

/// **A charset an empty file takes is its next save's**, and the save goes
/// through: the empty file was read as UTF-8, and that is what the disk is
/// compared with, however soon after its last write. The same for an empty
/// unnamed buffer saved under a name with `:write-as` and with `:w`.
#[test]
fn editorconfig_charset_on_an_empty_file_saves_in_it() {
    let (dir, mut ed) = editorconfig_place("empty-charset");
    std::fs::create_dir_all(dir.join("c")).unwrap();
    std::fs::write(dir.join(".editorconfig"), "[*]\ncharset = utf-16le\n").unwrap();
    let in_utf16 = |path: &std::path::Path| {
        let bytes = std::fs::read(path).unwrap();
        crate::encoding::decode_strict(crate::encoding::UTF_16LE, &bytes)
    };
    let empty = dir.join("empty.txt");
    std::fs::write(&empty, "").unwrap();
    ed.open_file(&empty).unwrap();
    assert_eq!(ed.current_buffer().encoding(), crate::encoding::UTF_16LE);
    press(&mut ed, "i一");
    ed.on_key(Key::Esc);
    ed.execute("w").unwrap();
    assert!(!ed.current_buffer().is_modified(), "{}", ed.status());
    assert_eq!(in_utf16(&empty).as_deref(), Some("一\n"));

    for (n, how) in ["write-as", "w"].into_iter().enumerate() {
        let mut ed = Editor::new();
        ed.set_editorconfig_stop(dir.clone());
        let named = dir.join(format!("c/n{n}.md"));
        ed.execute(&format!("{how} {}", named.display())).unwrap();
        assert_eq!(ed.current_buffer().encoding(), crate::encoding::UTF_16LE);
        press(&mut ed, "i二");
        ed.on_key(Key::Esc);
        ed.execute("w").unwrap();
        assert!(!ed.current_buffer().is_modified(), "{how}: {}", ed.status());
        assert_eq!(in_utf16(&named).as_deref(), Some("二\n"), "{how}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **`max_line_length` is `:hard-wrap`'s width and `gq`'s, and nothing
/// else's**: the page's measure and wrap width stay as they were.
#[test]
fn editorconfig_line_length_leaves_the_page_alone() {
    let (dir, mut ed) = editorconfig_place("length");
    std::fs::write(dir.join(".editorconfig"), "[*]\nmax_line_length = 40\n").unwrap();
    let file = dir.join("a.md");
    std::fs::write(&file, "一\n").unwrap();
    let (measure, wrap, zong) = (ed.measure(), ed.wrap_width(), ed.zong_measure());
    ed.open_file(&file).unwrap();
    assert_eq!(ed.hard_wrap(), 40);
    assert_eq!(
        (ed.measure(), ed.wrap_width(), ed.zong_measure()),
        (measure, wrap, zong)
    );
    ed.execute(":set tw?").unwrap();
    assert_eq!(ed.status(), "tw=40");
    std::fs::write(dir.join(".editorconfig"), "[*]\nmax_line_length = off\n").unwrap();
    ed.execute("reload").unwrap();
    assert_eq!(ed.text_width(), None, "off: no width of its own");
    std::fs::remove_dir_all(&dir).ok();
}

/// **`max_line_length = off` leaves the width to the settings**:
/// `:hard-wrap` fills to `[editor] hard_wrap` and `gq` to its own, and an
/// `off` closer by still takes back a number further up.
#[test]
fn editorconfig_line_length_off_leaves_the_width_to_the_settings() {
    let (dir, mut ed) = editorconfig_place("length-off");
    std::fs::create_dir_all(dir.join("in")).unwrap();
    std::fs::write(dir.join(".editorconfig"), "[*]\nmax_line_length = 20\n").unwrap();
    std::fs::write(dir.join("in/.editorconfig"), "[*]\nmax_line_length = off\n").unwrap();
    let file = dir.join("in/a.md");
    let line = "the tide comes in over the flats and the gulls go up all at once from the bar";
    std::fs::write(&file, format!("{line}\n")).unwrap();
    ed.set_hard_wrap(40);
    ed.open_file(&file).unwrap();
    assert_eq!(ed.hard_wrap(), 40);
    ed.execute("hard-wrap").unwrap();
    let text = ed.current_buffer().text();
    let widths: Vec<usize> = text.lines().map(|l| l.chars().count()).collect();
    assert!(widths.len() > 1, "{text}");
    assert!(widths.iter().all(|w| *w <= 40), "{text}");
    assert!(widths.iter().any(|w| *w > 20), "not the 20 above: {text}");
    ed.execute(":set tw?").unwrap();
    assert_eq!(ed.status(), "tw=0", "gq then fills to its own");
    std::fs::remove_dir_all(&dir).ok();
}

/// **An `.editorconfig` that cannot be read is skipped**, without a word
/// on the status line, and `:info` names it; `:reload` and a rename read
/// the files again.
#[test]
fn editorconfig_is_read_again_and_a_broken_one_skipped() {
    let (dir, mut ed) = editorconfig_place("again");
    std::fs::create_dir_all(dir.join("in/.editorconfig")).unwrap();
    std::fs::write(dir.join(".editorconfig"), "[*.md]\nindent_size = 3\n").unwrap();
    let file = dir.join("in/a.md");
    std::fs::write(&file, "一\n").unwrap();
    ed.open_file(&file).unwrap();
    assert_eq!(ed.indent_width(), 3, "the one above still counts");
    assert!(!ed.status().contains("editorconfig"), "{}", ed.status());
    let report = ed.file_report(None, false);
    let skipped = format!("in{}.editorconfig`", std::path::MAIN_SEPARATOR);
    assert!(report.contains(&skipped), "{report}");

    std::fs::write(dir.join(".editorconfig"), "[*.md]\nindent_size = 7\n").unwrap();
    assert_eq!(ed.indent_width(), 3, "not until it is read again");
    ed.execute("reload").unwrap();
    assert_eq!(ed.indent_width(), 7);
    ed.execute("file-rename a.txt").unwrap();
    assert_eq!(ed.indent_width(), 4, "a .txt is under no section");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A setting typed for a file outlasts its new name**, as a modeline's
/// does: `:write-as`, `:w` naming an unnamed buffer and `:file-rename`
/// read the `.editorconfig` files again, and `:indent-width` and
/// `:indent-tab` stay over them. `:reload` reads everything afresh, a
/// modeline included, and the typed setting gives way there.
#[test]
fn editorconfig_on_a_new_name_keeps_a_typed_setting() {
    let (dir, mut ed) = editorconfig_place("typed");
    std::fs::write(
        dir.join(".editorconfig"),
        "[*]\nindent_style = space\nindent_size = 4\n",
    )
    .unwrap();
    let file = dir.join("a.md");
    std::fs::write(&file, "一\n").unwrap();
    ed.open_file(&file).unwrap();
    assert_eq!((ed.indent_width(), ed.tab_spaces()), (4, true));
    ed.execute("indent-width 2").unwrap();
    ed.execute("indent-tab tab").unwrap();
    ed.execute(&format!("write-as {}", dir.join("c.md").display()))
        .unwrap();
    assert_eq!((ed.indent_width(), ed.tab_spaces()), (2, false), "write-as");
    ed.execute("file-rename d.md").unwrap();
    assert_eq!((ed.indent_width(), ed.tab_spaces()), (2, false), "rename");
    ed.execute("reload").unwrap();
    assert_eq!((ed.indent_width(), ed.tab_spaces()), (4, true), "reload");

    let mut ed = Editor::new();
    ed.set_editorconfig_stop(dir.clone());
    ed.execute("indent-width 2").unwrap();
    ed.execute(&format!("w {}", dir.join("e.md").display()))
        .unwrap();
    assert_eq!(ed.indent_width(), 2, "an unnamed buffer named by :w");
    assert!(ed.tab_spaces(), "what was not typed is taken");
    std::fs::remove_dir_all(&dir).ok();
}

/// **`trim_trailing_whitespace = true` trims a save the writer types and
/// nothing the editor writes by itself**: the recovery copy keeps the
/// blanks, `:w` takes them off by the Markdown rule, and `u` brings them
/// back without taking the typing before it.
#[test]
fn editorconfig_trim_trims_a_typed_save_and_no_draft() {
    let (dir, mut ed) = editorconfig_place("trim");
    std::fs::write(
        dir.join(".editorconfig"),
        "[*]\ntrim_trailing_whitespace = true\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    let md = dir.join("a.md");
    let text = "\u{6c34} \n\u{706b}   \n\u{6728}  \n\u{91d1}\t \n```\n\u{571f} \n```\n";
    std::fs::write(&md, text).unwrap();
    ed.keep_drafts_in(dir.join("drafts"));
    ed.set_autosave(true);
    ed.open_file(&md).unwrap();
    press(&mut ed, "ggA");
    press(&mut ed, "\u{7532}  ");
    ed.on_key(Key::Esc);
    let typed = text.replacen("\u{6c34} ", "\u{6c34} \u{7532}  ", 1);
    assert_eq!(ed.current_buffer().text(), typed);

    ed.autosave_tick();
    let copy = ed
        .current_buffer()
        .recovery_copy()
        .map(Path::to_path_buf)
        .expect("a recovery copy");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), typed, "the draft");
    assert_eq!(std::fs::read_to_string(&md).unwrap(), text, "not saved");
    assert_eq!(ed.current_buffer().text(), typed, "nor trimmed");

    ed.execute("w").unwrap();
    let saved = "\u{6c34} \u{7532}  \n\u{706b}  \n\u{6728}  \n\u{91d1}\n```\n\u{571f} \n```\n";
    assert_eq!(std::fs::read_to_string(&md).unwrap(), saved);
    assert_eq!(ed.current_buffer().text(), saved);
    assert!(!ed.current_buffer().is_modified());
    assert!(
        ed.cursor() <= "\u{6c34} \u{7532}  ".chars().count(),
        "{}",
        ed.cursor()
    );
    let report = ed.file_report(None, false);
    assert!(report.contains("trim_trailing_whitespace=true"), "{report}");

    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), typed, "the trim, and only it");
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text, "then the typing");

    // Every other file loses every blank, and a CRLF line keeps its CR;
    // an ideographic space is a character, not a blank.
    let crlf = dir.join("b.txt");
    std::fs::write(&crlf, "x \r\n\u{4e2d}\u{6587}\u{3000} \t\r\n  \r\n").unwrap();
    ed.open_file(&crlf).unwrap();
    ed.execute("w").unwrap();
    assert_eq!(
        std::fs::read_to_string(&crlf).unwrap(),
        "x\r\n\u{4e2d}\u{6587}\u{3000}\r\n\r\n"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:wa` trims every file it saves**, the one the cursor is not in too,
/// and `:write-as` trims under the new name's `.editorconfig`.
#[test]
fn editorconfig_trim_on_write_all_and_write_as() {
    let (dir, mut ed) = editorconfig_place("trim-all");
    std::fs::create_dir_all(dir.join("on")).unwrap();
    std::fs::write(
        dir.join("on/.editorconfig"),
        "[*]\ntrim_trailing_whitespace = true\n",
    )
    .unwrap();
    let (a, b) = (dir.join("on/a.txt"), dir.join("on/b.txt"));
    std::fs::write(&a, "a\n").unwrap();
    std::fs::write(&b, "b\n").unwrap();
    for file in [&a, &b] {
        ed.open_file(file).unwrap();
        press(&mut ed, "ggA");
        press(&mut ed, "1 \t");
        ed.on_key(Key::Esc);
    }
    ed.execute("wa").unwrap();
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "a1\n");
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "b1\n");
    assert!(ed.cursor() <= 2, "{}", ed.cursor());

    let plain = dir.join("plain.md");
    std::fs::write(&plain, "c  \n").unwrap();
    ed.open_file(&plain).unwrap();
    ed.execute(&format!("write-as {}", dir.join("on/c.md").display()))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("on/c.md")).unwrap(),
        "c  \n",
        "Markdown keeps its line break"
    );
    std::fs::write(&plain, "d \n").unwrap();
    ed.open_file(&plain).unwrap();
    ed.execute(&format!("write-as {}", dir.join("on/d.txt").display()))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("on/d.txt")).unwrap(),
        "d\n"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **No trim where none is asked for**: `false`, nothing said, or nothing
/// to take leaves the buffer unchanged, and a save that does not happen
/// (`:update` on an unchanged file) trims nothing either.
#[test]
fn editorconfig_trim_only_when_asked_and_owed() {
    let (dir, mut ed) = editorconfig_place("trim-not");
    std::fs::create_dir_all(dir.join("free")).unwrap();
    std::fs::write(
        dir.join(".editorconfig"),
        "[*]\ntrim_trailing_whitespace = true\n[off.md]\ntrim_trailing_whitespace = false\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("free/.editorconfig"),
        "root = true\n[*]\nindent_size = 2\n",
    )
    .unwrap();
    for (name, text) in [("off.md", "a \n"), ("free/b.md", "b \n")] {
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        ed.open_file(&file).unwrap();
        ed.execute("w").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text, "{name}");
    }

    let clean = dir.join("clean.md");
    std::fs::write(&clean, "c\n").unwrap();
    ed.open_file(&clean).unwrap();
    ed.execute("w").unwrap();
    assert_eq!(ed.current_buffer().undo_depth(), 0, "no step for nothing");
    assert!(!ed.current_buffer().is_modified());

    let dirty = dir.join("dirty.md");
    std::fs::write(&dirty, "d \n").unwrap();
    ed.open_file(&dirty).unwrap();
    ed.execute("update").unwrap();
    ed.execute("wa").unwrap();
    assert_eq!(std::fs::read_to_string(&dirty).unwrap(), "d \n");
    assert_eq!(ed.current_buffer().text(), "d \n");
    assert!(!ed.current_buffer().is_modified());
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:trim` trims now, with no `.editorconfig`**, as one step, and says
/// how many lines it changed or that none had anything to lose.
#[test]
fn trim_command_trims_the_buffer_now() {
    let text = "\u{6c34} \n\u{706b}   \n\n    code \n\n\u{6728}\u{3000}\n";
    let mut ed = loaded(text);
    ed.execute("trim").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "\u{6c34}\n\u{706b}  \n\n    code \n\n\u{6728}\u{3000}\n"
    );
    assert_eq!(ed.status(), say!("trim.done", 2));
    ed.execute("trim").unwrap();
    assert_eq!(ed.status(), say!("trim.nothing"));
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text);

    let mut ed = loaded("one  \ntwo\t\n");
    ed.execute(":syntax text").unwrap();
    ed.execute("trim").unwrap();
    assert_eq!(ed.current_buffer().text(), "one\ntwo\n");
}

/// **A reload keeps a syntax chosen by hand**, and an `sw=0` modeline
/// follows the tab stop.
#[test]
fn a_reload_keeps_the_syntax_chosen_by_hand() {
    let dir = tmp().join(format!("yumete-ml-hand-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let notes = dir.join("notes.txt");
    std::fs::write(
        &notes,
        "def f():\n\treturn 1\n# vim: set ft=python ts=3 sw=0:\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.open_file(&notes).unwrap();
    assert_eq!(ed.current_buffer().syntax().name(), "python");
    assert_eq!(ed.indent_width(), 3, "sw=0 is the tab stop");
    ed.execute("syntax text").unwrap();
    ed.execute("reload").unwrap();
    assert_eq!(ed.current_buffer().syntax().name(), "text");
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:wq!` is helix's `write-quit!`**: it saves this file and leaves with
/// another still unsaved, where `:wq` refuses.
#[test]
fn write_quit_bang_leaves_with_others_unsaved() {
    let dir = tmp().join(format!("yumete-wq-bang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.md"), dir.join("b.md"));
    std::fs::write(&a, "one\n").unwrap();
    std::fs::write(&b, "two\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    press(&mut ed, "ix");
    ed.on_key(Key::Esc);
    ed.open_file(&b).unwrap();
    press(&mut ed, "iy");
    ed.on_key(Key::Esc);
    assert!(
        !matches!(ed.execute("wq"), Ok(CommandOutcome::Quit)),
        ":wq stops for a.md"
    );
    assert!(matches!(ed.execute("wq!"), Ok(CommandOutcome::Quit)));
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "ytwo\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A scratch is plain text until what is written in it says otherwise**,
/// not Markdown from the start — a scratch of Typst must not have its `$…$`
/// set as LaTeX. Guessed again on leaving Insert, not between letters;
/// `:syntax` and a name end the guessing.
#[test]
fn a_scratch_is_text_until_its_writing_says_otherwise() {
    use crate::syntax::Syntax;
    let mut ed = Editor::new();
    assert_eq!(ed.syntax(), Syntax::Text, "an empty scratch says nothing");
    ed.on_key(Key::Char('i'));
    for c in "= 題\n\n== 一\n".chars() {
        ed.on_key(if c == '\n' { Key::Enter } else { Key::Char(c) });
    }
    assert_eq!(ed.syntax(), Syntax::Text, "not while typing");
    ed.on_key(Key::Esc);
    assert_eq!(ed.syntax(), Syntax::Typst, "on Esc");

    // `:syntax` settles it, and later writing does not overrule that.
    ed.execute(":syntax markdown").unwrap();
    press(&mut ed, "o");
    for c in "#let x = 1".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    assert_eq!(ed.syntax(), Syntax::Markdown);

    // A name that says is believed over the guess.
    let dir = tmp().join(format!("yumete-scratch-syntax-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut ed = Editor::new();
    ed.on_key(Key::Char('i'));
    for c in "# 題".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    assert_eq!(ed.syntax(), Syntax::Markdown);
    ed.execute(&format!(":w {}", dir.join("草稿.typ").display()))
        .unwrap();
    assert_eq!(ed.syntax(), Syntax::Typst);
    let _ = std::fs::remove_dir_all(&dir);

    // A project that names a syntax gets it in every new buffer, `:new`
    // included, and the guess does not overrule it.
    let mut ed = Editor::new();
    ed.set_default_syntax(Some(Syntax::Typst));
    press(&mut ed, ":new");
    ed.on_key(Key::Enter);
    assert_eq!(ed.syntax(), Syntax::Typst, "the project's word");
    ed.on_key(Key::Char('i'));
    for c in "# 題 **粗** **又粗**".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    assert_eq!(ed.syntax(), Syntax::Typst, "not guessed over");
}

/// **`:run-in-terminal` gives the program the terminal** in the current
/// file's directory, with nothing to choose; `:git-lazygit` and
/// `:files-yazi` say how to install what is missing, and lazygit waits for
/// unsaved text unless forced.
#[test]
fn programs_get_the_terminal_in_the_file_s_directory() {
    let dir = std::env::temp_dir().join(format!("yumete-program-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.md");
    std::fs::write(&file, "one\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.execute(":run-in-terminal htop").unwrap();
    let shell = ed.take_shell_request().expect("a request");
    assert_eq!(shell.line, "htop");
    match shell.how {
        crate::editor::How::Program { dir: at, chooser } => {
            assert_eq!(at.canonicalize().unwrap(), dir.canonicalize().unwrap());
            assert!(chooser.is_none());
        }
        other => panic!("{other:?}"),
    }
    // Unsaved text: lazygit is not opened over it, unless forced.
    press(&mut ed, "ix");
    ed.on_key(Key::Esc);
    ed.execute(":git-lazygit").unwrap();
    match crate::editor::shell::on_path("lazygit") {
        true => {
            assert!(
                ed.take_shell_request().is_none(),
                "waits for the unsaved file"
            );
            assert_eq!(ed.status(), say!("shell.lazygit-unsaved", "1"));
            ed.execute(":git-lazygit!").unwrap();
            assert_eq!(
                ed.take_shell_request().map(|s| s.line).as_deref(),
                Some("lazygit")
            );
        }
        false => assert_eq!(ed.status(), say!("shell.lazygit-missing")),
    }
    ed.execute(":yazi").unwrap();
    match crate::editor::shell::on_path("yazi") {
        true => match ed.take_shell_request().map(|s| s.how) {
            Some(crate::editor::How::Program {
                chooser: Some(_), ..
            }) => {}
            other => panic!("{other:?}"),
        },
        false => assert_eq!(ed.status(), say!("shell.yazi-missing")),
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// **What yazi chose is opened**, every file, the last one shown.
#[test]
fn the_files_a_program_chose_are_opened() {
    let dir = std::env::temp_dir().join(format!("yumete-chosen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.md"), dir.join("b.md"));
    std::fs::write(&a, "a\n").unwrap();
    std::fs::write(&b, "b\n").unwrap();
    let mut ed = Editor::new();
    ed.open_chosen(&format!("{}\n{}\n", a.display(), b.display()));
    assert_eq!(ed.current_buffer().text(), "b\n");
    assert!(ed.buffers.iter().any(|x| x.text() == "a\n"));
    assert_eq!(ed.status(), say!("shell.opened-chosen", "2"));
    std::fs::remove_dir_all(&dir).ok();
}

/// **A picture yazi chose goes into a Markdown file as `![](…)`**, relative
/// to that file's folder, at the cursor, and is not opened; one `u` takes
/// it back. The extension is matched in any case.
#[test]
fn a_chosen_picture_is_referred_to_in_markdown() {
    let dir = chosen_fixture("md", &["notes/doc.md", "notes/img/pic.JPG", "pics/up.webp"]);
    let mut ed = Editor::new();
    ed.open_file(dir.join("notes/doc.md")).unwrap();
    ed.open_chosen(&format!("{}\n", dir.join("notes/img/pic.JPG").display()));
    assert_eq!(ed.current_buffer().text(), "![](img/pic.JPG)a\n");
    assert_eq!(ed.buffers.len(), 1, "the picture is not opened");
    assert_eq!(ed.status(), say!("shell.chosen-pictures-put", 1));
    ed.on_key(Key::Char('u'));
    assert_eq!(ed.current_buffer().text(), "a\n");
    ed.open_chosen(&dir.join("pics/up.webp").display().to_string());
    assert_eq!(ed.current_buffer().text(), "![](../pics/up.webp)a\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// In Typst the reference is `#image("…")`; in a plain-text file it is the
/// path alone.
#[test]
fn a_chosen_picture_is_referred_to_in_typst_and_text() {
    let dir = chosen_fixture("typ", &["doc.typ", "note.txt", "fig/a.svg"]);
    let mut ed = Editor::new();
    ed.open_file(dir.join("doc.typ")).unwrap();
    assert_eq!(ed.current_buffer().syntax(), crate::syntax::Syntax::Typst);
    ed.open_chosen(&dir.join("fig/a.svg").display().to_string());
    assert_eq!(ed.current_buffer().text(), "#image(\"fig/a.svg\")a\n");
    ed.open_file(dir.join("note.txt")).unwrap();
    ed.current_buffer_mut()
        .set_syntax_by_hand(crate::syntax::Syntax::Text);
    ed.open_chosen(&dir.join("fig/a.svg").display().to_string());
    assert_eq!(ed.current_buffer().text(), "fig/a.svga\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A path with a space takes CommonMark's angle brackets**, which is the
/// only form of a link destination a space may stand in.
#[test]
fn a_chosen_picture_with_a_space_is_bracketed() {
    let dir = chosen_fixture("space", &["doc.md", "my pics/a b.png"]);
    let mut ed = Editor::new();
    ed.open_file(dir.join("doc.md")).unwrap();
    ed.open_chosen(&dir.join("my pics/a b.png").display().to_string());
    assert_eq!(ed.current_buffer().text(), "![](<my pics/a b.png>)a\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// **Several pictures go in one a line, as one undo step.**
#[test]
fn several_chosen_pictures_are_one_a_line_and_one_undo() {
    let dir = chosen_fixture("several", &["doc.md", "a.png", "b.gif", "c.tiff"]);
    let mut ed = Editor::new();
    ed.open_file(dir.join("doc.md")).unwrap();
    let chosen = ["a.png", "b.gif", "c.tiff"]
        .map(|f| dir.join(f).display().to_string())
        .join("\n");
    ed.open_chosen(&chosen);
    assert_eq!(
        ed.current_buffer().text(),
        "![](a.png)\n![](b.gif)\n![](c.tiff)a\n"
    );
    assert_eq!(ed.status(), say!("shell.chosen-pictures-put", 3));
    ed.on_key(Key::Char('u'));
    assert_eq!(
        ed.current_buffer().text(),
        "a\n",
        "one u takes all three back"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A mixed choice**: the pictures are referred to in the file the cursor
/// was in, and the text files open as before, the last one shown.
#[test]
fn a_mixed_choice_refers_to_pictures_and_opens_files() {
    let dir = chosen_fixture("mixed", &["doc.md", "p.avif", "other.md"]);
    let mut ed = Editor::new();
    ed.open_file(dir.join("doc.md")).unwrap();
    let chosen = format!(
        "{}\n{}\n",
        dir.join("other.md").display(),
        dir.join("p.avif").display()
    );
    ed.open_chosen(&chosen);
    assert_eq!(
        ed.current_buffer().path().unwrap().file_name().unwrap(),
        "other.md"
    );
    let doc = ed
        .buffers
        .iter()
        .find(|b| b.path().is_some_and(|p| p.ends_with("doc.md")))
        .unwrap();
    assert_eq!(doc.text(), "![](p.avif)a\n");
    assert_eq!(
        ed.status(),
        say!("shell.chosen-pictures-put-files-opened", 1, 1)
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A buffer with no file** refers to the picture from the working
/// directory.
#[test]
fn a_chosen_picture_in_a_buffer_with_no_file_is_relative_to_the_working_directory() {
    let dir = chosen_fixture("nofile", &["sub/x.bmp"]);
    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir));
    ed.current_buffer_mut()
        .set_syntax_by_hand(crate::syntax::Syntax::Markdown);
    ed.open_chosen(&dir.join("sub/x.bmp").display().to_string());
    assert_eq!(ed.current_buffer().text(), "![](sub/x.bmp)");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A read-only buffer takes no reference, and then nothing opens**: half
/// a choice carried out would be harder to notice than none.
#[test]
fn a_read_only_buffer_refuses_chosen_pictures_and_opens_nothing() {
    let dir = chosen_fixture("ro", &["doc.md", "p.png", "other.md"]);
    let mut ed = Editor::new();
    ed.open_file(dir.join("doc.md")).unwrap();
    ed.current_buffer_mut().set_readonly(true);
    ed.open_chosen(&format!(
        "{}\n{}\n",
        dir.join("p.png").display(),
        dir.join("other.md").display()
    ));
    assert_eq!(ed.current_buffer().text(), "a\n");
    assert_eq!(ed.buffers.len(), 1, "other.md is not opened");
    assert_eq!(ed.status(), say!("shell.chosen-pictures-readonly"));
    // Text files alone still open in a read-only buffer's company.
    ed.open_chosen(&dir.join("other.md").display().to_string());
    assert_eq!(
        ed.current_buffer().path().unwrap().file_name().unwrap(),
        "other.md"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:buffer-close-others` and `:buffer-close-all`, helix's `:bco` `:bca`**:
/// the clean ones close, an unsaved one stays and comes on screen, and `!`
/// closes it too.
#[test]
fn bco_and_bca_close_the_clean_buffers_and_keep_the_unsaved() {
    let three = || {
        let mut ed = Editor::new();
        ed.on_key(Key::Char('i'));
        type_keys(&mut ed, "甲");
        ed.on_key(Key::Esc);
        ed.execute(":new").unwrap();
        ed.execute(":new").unwrap();
        ed
    };
    let mut ed = three();
    assert_eq!(ed.buffers.len(), 3);
    assert_eq!(ed.execute(":bco").unwrap(), CommandOutcome::Continue);
    assert_eq!(ed.buffers.len(), 2, "the clean other one closed");
    assert_eq!(ed.current_buffer().text(), "甲", "the unsaved one is shown");
    ed.execute(":bco!").unwrap();
    assert_eq!(ed.buffers.len(), 1);
    assert_eq!(
        ed.current_buffer().text(),
        "甲",
        ":bco never closes this one"
    );

    let mut ed = three();
    ed.execute(":bca").unwrap();
    assert_eq!(ed.buffers.len(), 1);
    assert_eq!(ed.current_buffer().text(), "甲");
    ed.execute(":bca!").unwrap();
    assert_eq!(ed.buffers.len(), 1);
    assert_eq!(ed.current_buffer().text(), "", "an empty scratch is left");
    assert!(!ed.current_buffer().is_modified());

    // A window showing a closed buffer goes with it.
    let mut ed = Editor::new();
    ed.execute(":vsplit-new").unwrap();
    ed.execute(":bco").unwrap();
    assert_eq!(ed.buffers.len(), 1);
}

/// **`:write-buffer-close`, helix's `:wbc`**: saved, then closed; a save that
/// did not happen leaves it open.
#[test]
fn wbc_saves_then_closes() {
    let dir = tmp().join(format!("yumete-wbc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("一.md");
    std::fs::write(&file, "一\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.current_buffer_mut().insert(0, "零").unwrap();
    ed.execute(":new").unwrap();
    ed.execute(":bp").unwrap();
    assert_eq!(ed.execute(":wbc").unwrap(), CommandOutcome::Continue);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "零一\n");
    assert_eq!(ed.buffers.len(), 1, "closed after the save");
    // No file name: nothing saved, nothing closed.
    ed.on_key(Key::Char('i'));
    type_keys(&mut ed, "乙");
    ed.on_key(Key::Esc);
    assert!(matches!(ed.execute(":wbc"), Err(EditorError::NoFileName)));
    assert_eq!(ed.current_buffer().text(), "乙");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`:wbc path` writes the buffer under that path and closes it**, as
/// helix's does: the file on disk has the text, the buffer is gone, and its
/// own file is left as it was. A path that is already a file is refused
/// without `!`, and nothing closes.
#[test]
fn wbc_with_a_path_writes_there_and_closes() {
    let dir = tmp().join(format!("yumete-wbc-path-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("one.md");
    std::fs::write(&file, "one\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&file).unwrap();
    ed.current_buffer_mut().insert(0, "zero ").unwrap();
    ed.execute(":new").unwrap();
    ed.execute(":bp").unwrap();
    let there = dir.join("two.md");
    std::fs::write(&there, "taken\n").unwrap();
    assert!(ed.execute(&format!(":wbc {}", there.display())).is_err());
    assert_eq!(ed.buffers.len(), 2, "a refused write closes nothing");
    std::fs::remove_file(&there).unwrap();
    ed.execute(&format!(":wbc {}", there.display())).unwrap();
    assert_eq!(std::fs::read_to_string(&there).unwrap(), "zero one\n");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "one\n",
        "its own file is untouched"
    );
    assert_eq!(ed.buffers.len(), 1, "closed after the write");
    // Its own path, spelled out: an ordinary save, then closed.
    ed.open_file(&file).unwrap();
    ed.current_buffer_mut().insert(0, "again ").unwrap();
    ed.execute(&format!(":wbc {}", file.display())).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "again one\n");
    assert!(ed.buffers.iter().all(|b| b.path() != Some(file.as_path())));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`:bco` closes the windows whose files it closed**, as helix's does: a
/// window opened on a file by `:vsplit path` has shown nothing else, so it
/// goes with the file rather than turning into a second view of this one.
#[test]
fn bco_closes_the_window_of_a_file_opened_in_a_split() {
    let dir = tmp().join(format!("yumete-bco-split-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    std::fs::write(&a, "alpha\n").unwrap();
    std::fs::write(&b, "beta\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    ed.execute(&format!(":vsplit {}", b.display())).unwrap();
    assert_eq!(ed.windows().leaves().len(), 2);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('h'));
    assert_eq!(ed.current_buffer().path(), Some(a.as_path()));
    ed.execute(":bco").unwrap();
    assert_eq!(ed.buffers.len(), 1);
    assert_eq!(ed.windows().leaves().len(), 1, "b's window went with b");
    assert_eq!(ed.current_buffer().path(), Some(a.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`:read !cmd` reads the command's output in below the cursor line**,
/// the cursor on the last line read (vim's `:r !cmd`); `:0read` and
/// `:$read` put a file above the first line and after the last.
#[test]
fn vims_read_takes_a_command_and_a_line() {
    let mut ed = vim_after("one\ntwo\nthree\n", "j:read !printf 'x\\ny\\n'\n");
    let asked = ed.take_shell_request().expect("asks the shell");
    assert_eq!(asked.line, "printf 'x\\ny\\n'");
    let put = match asked.how {
        crate::editor::How::Pipe(fed, put) => {
            assert_eq!(fed, "");
            put
        }
        _ => panic!("a pipe"),
    };
    assert_eq!(put, crate::editor::Put::Lines(2));
    ed.provide_pipe_output("x\ny\n", put);
    assert_eq!(
        ed.current_buffer().text().to_string(),
        "one\ntwo\nx\ny\nthree\n"
    );
    assert_eq!(
        ed.current_buffer().rope().char_to_line(ed.sel.head()),
        3,
        "on the last line read"
    );
    let mut ed = vim_after("one\ntwo\n", "G:0read !echo hi\n");
    let put = match ed.take_shell_request().map(|s| s.how) {
        Some(crate::editor::How::Pipe(_, put)) => put,
        _ => panic!("a pipe"),
    };
    ed.provide_pipe_output("hi\n", put);
    assert_eq!(ed.current_buffer().text().to_string(), "hi\none\ntwo\n");
    let dir = std::env::temp_dir().join(format!("yumete-read-line-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("r.txt");
    std::fs::write(&file, "r1\nr2\n").unwrap();
    let path = file.to_string_lossy().into_owned();
    let read = |line: &str| {
        vim_after("one\ntwo\n", &format!("{line} {path}\n"))
            .current_buffer()
            .text()
            .to_string()
    };
    assert_eq!(read(":0read"), "r1\nr2\none\ntwo\n");
    assert_eq!(read(":$read"), "one\ntwo\nr1\nr2\n");
    assert_eq!(read(":1read"), "one\nr1\nr2\ntwo\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`:log-open` opens the log locked, on its newest entry** (helix's name);
/// before anything is written it says so instead of opening an empty file.
#[test]
fn the_log_opens_locked_at_its_newest_entry() {
    let dir = std::env::temp_dir().join(format!("yumete-log-open-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let log = dir.join("yumete.log");
    crate::diag::log_on_this_thread(Some(log.clone()));

    let mut ed = Editor::new();
    ed.execute("log-open").unwrap();
    assert_eq!(ed.status(), say!("log.nothing-yet", log.display()));
    assert!(ed.current_buffer().path().is_none(), "nothing opened");

    crate::diag::note("stall", "the kettle took its time");
    crate::diag::note("formula", "a fraction with no bottom");
    ed.execute("log-open").unwrap();
    let opened = std::fs::canonicalize(&log).unwrap();
    assert_eq!(ed.current_buffer().path(), Some(opened.as_path()));
    assert!(
        ed.current_buffer().is_readonly(),
        "a log is read, not written"
    );
    let last = crate::motion::last_line(ed.current_buffer().rope());
    assert_eq!(ed.cursor_line(), last, "the newest entry is at the bottom");
    assert_eq!(ed.status(), say!("log.opened", log.display()));

    crate::diag::log_on_this_thread(None);
    std::fs::remove_dir_all(&dir).ok();
}

/// **A command the system refuses is written in the log**; a mistyped one
/// is the reader's to fix, and is not.
#[test]
fn a_refused_save_lands_in_the_log_and_a_typo_does_not() {
    let dir = std::env::temp_dir().join(format!("yumete-log-refused-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("yumete.log");
    crate::diag::log_on_this_thread(Some(log.clone()));
    // A file where a folder is wanted: no system lets this be written.
    let blocker = dir.join("not-a-folder");
    std::fs::write(&blocker, "a plain file\n").unwrap();

    let mut ed = Editor::new();
    press(&mut ed, "ia line about rain");
    ed.on_key(Key::Esc);
    let target = blocker.join("rain.md");
    assert!(ed.execute(&format!(":w {}", target.display())).is_err());
    assert!(ed.execute(":no-such-command-here").is_err());

    let said = std::fs::read_to_string(&log).expect("the refusal was written");
    assert!(
        said.contains("rain.md"),
        "the command line is in it: {said}"
    );
    assert_eq!(said.matches("── ").count(), 1, "the typo is not: {said}");

    crate::diag::log_on_this_thread(None);
    std::fs::remove_dir_all(&dir).ok();
}

/// `ye -`: text from standard input is a nameless buffer that counts as
/// changed (vim's `readfile` with `READ_STDIN`), and in a read-only session
/// it is locked and clean.
#[test]
fn piped_text_is_a_changed_nameless_buffer_unless_the_session_is_read_only() {
    let mut ed = Editor::new();
    ed.open_piped("one line from a pipe\n");
    assert_eq!(ed.current_buffer().text(), "one line from a pipe\n");
    assert!(ed.current_buffer().path().is_none());
    assert!(ed.current_buffer().is_modified(), "it exists nowhere else");
    assert!(ed.execute(":q").is_err(), ":q asks first");

    let mut ed = Editor::new();
    ed.set_readonly_default(true);
    ed.open_piped("one line from a pipe\n");
    assert!(ed.is_readonly());
    assert!(!ed.current_buffer().is_modified());

    let mut ed = Editor::new();
    ed.open_piped("");
    assert!(!ed.current_buffer().is_modified(), "nothing came in");
}

/// `--pager`: `q` leaves at once, and only in a pager session; a `q` that a
/// count or a half-typed sequence waits for is still theirs.
#[test]
fn q_leaves_a_pager_and_nothing_else() {
    let mut ed = Editor::new();
    ed.set_readonly_default(true);
    ed.open_piped("a\nb\n");
    ed.set_pager(true);
    assert_eq!(ed.on_key(Key::Char('q')), KeyOutcome::Quit);

    let mut ed = Editor::new();
    ed.set_pager(true);
    ed.on_key(Key::Char('2'));
    assert_eq!(
        ed.on_key(Key::Char('q')),
        KeyOutcome::Continue,
        "a count is waiting"
    );

    let mut ed = Editor::new();
    ed.set_pager(true);
    ed.on_key(Key::Char('f'));
    assert_eq!(
        ed.on_key(Key::Char('q')),
        KeyOutcome::Continue,
        "`fq` finds a q"
    );

    let mut ed = Editor::new();
    ed.open_piped("a\nb\n");
    assert_eq!(
        ed.on_key(Key::Char('q')),
        KeyOutcome::Continue,
        "not a pager"
    );
}

/// `--pager`: the input's colours are laid on the text as it came in, turn
/// off the guessing of markup, and go with the first edit, which moves the
/// text under them.
#[test]
fn the_input_colours_go_with_the_first_edit() {
    use crate::ink::{Ink, InkRun, Shade};
    let red = Ink {
        fg: Some(Shade::Palette(1)),
        ..Ink::default()
    };
    let mut ed = Editor::new();
    ed.open_piped_inked(
        "# a red b\nnext\n",
        vec![(
            0,
            vec![InkRun {
                start: 4,
                end: 7,
                ink: red,
            }],
        )],
    );
    assert_eq!(
        ed.syntax(),
        crate::syntax::Syntax::Text,
        "coloured input is drawn in its own colours alone"
    );
    assert_eq!(
        ed.current_buffer().input_ink_on_line(0),
        &[InkRun {
            start: 4,
            end: 7,
            ink: red
        }]
    );
    assert!(ed.current_buffer().input_ink_on_line(1).is_empty());
    assert!(ed.current_buffer().input_ink_on_line(99).is_empty());
    for key in [Key::Char('i'), Key::Char('z'), Key::Esc] {
        ed.on_key(key);
    }
    assert!(ed.current_buffer().text().starts_with('z'));
    assert!(!ed.current_buffer().has_input_ink());
    assert!(
        ed.current_buffer().input_ink_on_line(0).is_empty(),
        "the edit moved the text under them"
    );

    let mut ed = Editor::new();
    ed.open_piped_inked("# a heading\n", Vec::new());
    assert_eq!(
        ed.syntax(),
        crate::syntax::Syntax::Markdown,
        "no colours: guessed as before"
    );
    assert!(!ed.current_buffer().has_input_ink());
}

/// `--pager` on a command still writing: what arrives goes at the end of
/// the buffer, read-only and clean, with its colours; the loop is rung once
/// for however many pieces come before it looks; the end closes the inflow.
#[test]
fn input_still_arriving_goes_at_the_end_and_keeps_the_buffer_clean() {
    use crate::ink::{Flow, Ink, InkRun, Inlet, Shade};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let red = Ink {
        fg: Some(Shade::Palette(1)),
        ..Ink::default()
    };
    let mut ed = Editor::new();
    ed.set_readonly_default(true);
    ed.set_pager(true);
    ed.open_piped_inked("first\n", Vec::new());
    let (send, heard) = std::sync::mpsc::sync_channel(8);
    let inlet = std::sync::Arc::new(Inlet::default());
    ed.take_inflow("first\n", heard, inlet.clone());
    let rings = std::sync::Arc::new(AtomicUsize::new(0));
    let counted = rings.clone();
    ed.ring_on_inflow(std::sync::Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    }));
    assert!(ed.inflow_open());

    send.send(Flow::Text("second ".to_string(), Vec::new()))
        .unwrap();
    inlet.ring();
    send.send(Flow::Text(
        "red\n".to_string(),
        vec![(
            1,
            vec![InkRun {
                start: 7,
                end: 10,
                ink: red,
            }],
        )],
    ))
    .unwrap();
    inlet.ring();
    assert_eq!(
        rings.load(Ordering::SeqCst),
        1,
        "one ring until the editor looks"
    );
    // Taken off the channel at once, put in once a short while has passed.
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert!(ed.collect_inflow());
    assert_eq!(ed.current_buffer().text(), "first\nsecond red\n");
    assert!(ed.is_readonly());
    assert!(
        !ed.current_buffer().is_modified(),
        "it is the input, not a change"
    );
    assert_eq!(
        ed.current_buffer().input_ink_on_line(1),
        &[InkRun {
            start: 7,
            end: 10,
            ink: red
        }]
    );
    assert_eq!(
        ed.syntax(),
        crate::syntax::Syntax::Text,
        "colours that come later turn the guessing off too"
    );
    send.send(Flow::Text("more\n".into(), Vec::new())).unwrap();
    inlet.ring();
    assert_eq!(
        rings.load(Ordering::SeqCst),
        2,
        "rings again once looked at"
    );
    assert!(!ed.collect_inflow(), "too soon after the last");
    assert!(ed.inflow_due_in().is_some(), "and owed a look");

    send.send(Flow::End { cut: None }).unwrap();
    assert!(ed.collect_inflow(), "the end goes in at once");
    assert_eq!(ed.current_buffer().text(), "first\nsecond red\nmore\n");
    assert!(!ed.inflow_open());
    assert!(!ed.current_buffer().is_modified());
    assert_eq!(
        ed.on_key(Key::Char('q')),
        KeyOutcome::Quit,
        "q leaves without a question"
    );
}

/// The reader taking the buffer over lets the input go: unlocked mid-stream,
/// no more text goes in, the pipe is closed, and the buffer is an ordinary
/// edited one whose undo, redo, write and quit all mean what they say.
#[test]
fn unlocking_mid_stream_lets_the_input_go() {
    use crate::ink::{Flow, Inlet};
    let dir = std::env::temp_dir().join(format!("yumete-let-go-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut ed = Editor::new();
    ed.set_readonly_default(true);
    ed.set_pager(true);
    ed.open_piped_inked("ab\n", Vec::new());
    let (send, heard) = std::sync::mpsc::sync_channel(8);
    ed.take_inflow("ab\n", heard, std::sync::Arc::new(Inlet::default()));
    send.send(Flow::Text("cd\n".into(), Vec::new())).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert!(ed.collect_inflow());
    assert_eq!(ed.current_buffer().text(), "ab\ncd\n");

    ed.execute(":readonly off").unwrap();
    send.send(Flow::Text("ef\n".into(), Vec::new())).unwrap();
    assert!(!ed.collect_inflow());
    assert!(!ed.inflow_open());
    assert_eq!(ed.status(), crate::say!("cli.pager-let-go"));
    assert!(
        send.send(Flow::Text("gh\n".into(), Vec::new())).is_err(),
        "the reading thread's sends fail"
    );
    assert_eq!(
        ed.current_buffer().text(),
        "ab\ncd\n",
        "nothing more goes in"
    );

    for key in [Key::Char('i'), Key::Char('Z'), Key::Esc] {
        ed.on_key(key);
    }
    assert_eq!(ed.current_buffer().text(), "Zab\ncd\n");
    assert!(ed.current_buffer().is_modified());
    ed.execute(":undo").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "ab\ncd\n",
        "undo keeps what arrived"
    );
    ed.execute(":redo").unwrap();
    assert_eq!(ed.current_buffer().text(), "Zab\ncd\n");
    let out = dir.join("out.txt");
    ed.execute(&format!(":w {}", out.display())).unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "Zab\ncd\n");
    assert!(!ed.current_buffer().is_modified());
    assert!(ed.execute(":q").is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Written, read again or closed while the input arrives, the buffer is
/// let go of in the same way.
#[test]
fn closing_the_buffer_mid_stream_lets_the_input_go() {
    use crate::ink::{Flow, Inlet};
    let mut ed = Editor::new();
    ed.set_readonly_default(true);
    ed.open_piped_inked("ab\n", Vec::new());
    let (send, heard) = std::sync::mpsc::sync_channel(8);
    ed.take_inflow("ab\n", heard, std::sync::Arc::new(Inlet::default()));
    ed.execute(":bd").unwrap();
    assert!(!ed.collect_inflow());
    assert!(!ed.inflow_open());
    assert!(send.send(Flow::End { cut: None }).is_err());
}

/// An input that opened before its first line arrived has its markup
/// guessed from that line, as if it had all come at once; one named with
/// `--syntax` keeps its name, coloured pieces or not.
#[test]
fn a_slow_input_is_guessed_from_its_first_line_and_a_named_syntax_stands() {
    use crate::ink::{Flow, Ink, InkRun, Inlet, Shade};
    let mut ed = Editor::new();
    ed.set_readonly_default(true);
    ed.open_piped_inked("", Vec::new());
    let (send, heard) = std::sync::mpsc::sync_channel(8);
    ed.take_inflow("", heard, std::sync::Arc::new(Inlet::default()));
    send.send(Flow::Text("# A heading\n\nsome words\n".into(), Vec::new()))
        .unwrap();
    send.send(Flow::End { cut: None }).unwrap();
    assert!(ed.collect_inflow());
    assert_eq!(ed.syntax(), crate::syntax::Syntax::Markdown);

    let red = Ink {
        fg: Some(Shade::Palette(1)),
        ..Ink::default()
    };
    let mut ed = Editor::new();
    ed.set_readonly_default(true);
    ed.open_piped_inked("", Vec::new());
    ed.set_syntax(crate::syntax::Syntax::Typst);
    let (send, heard) = std::sync::mpsc::sync_channel(8);
    ed.take_inflow("", heard, std::sync::Arc::new(Inlet::default()));
    send.send(Flow::Text(
        "= red\n".into(),
        vec![(
            0,
            vec![InkRun {
                start: 2,
                end: 5,
                ink: red,
            }],
        )],
    ))
    .unwrap();
    send.send(Flow::End { cut: None }).unwrap();
    assert!(ed.collect_inflow());
    assert_eq!(ed.syntax(), crate::syntax::Syntax::Typst, "--syntax stands");
    assert!(
        ed.current_buffer().has_input_ink(),
        "and the colours are drawn"
    );
}

/// A ring before the loop's bell was hung (the start gathered before the
/// screen opened) does not hold the latch: the next piece rings.
#[test]
fn a_piece_right_after_opening_rings() {
    use crate::ink::{Flow, Inlet};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut ed = Editor::new();
    ed.set_readonly_default(true);
    ed.open_piped_inked("ab\n", Vec::new());
    let (send, heard) = std::sync::mpsc::sync_channel(8);
    let inlet = std::sync::Arc::new(Inlet::default());
    inlet.ring();
    ed.take_inflow("ab\n", heard, inlet.clone());
    let rings = std::sync::Arc::new(AtomicUsize::new(0));
    let counted = rings.clone();
    ed.ring_on_inflow(std::sync::Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    }));
    send.send(Flow::Text("cd\n".into(), Vec::new())).unwrap();
    inlet.ring();
    assert_eq!(rings.load(Ordering::SeqCst), 1);
    // A look that finds nothing new lets the next piece ring as well.
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert!(ed.collect_inflow());
    inlet.ring();
    assert!(!ed.collect_inflow());
    send.send(Flow::Text("ef\n".into(), Vec::new())).unwrap();
    inlet.ring();
    assert_eq!(rings.load(Ordering::SeqCst), 3);
}

/// **Two tabs of one name show the folders that tell them apart**, each the
/// shortest tail of its path the other does not end in; a file whose name
/// is its own keeps the bare name, and so does the status line's.
#[test]
fn tabs_of_one_name_are_told_apart_by_their_folders() {
    let dir = tmp().join(format!("yumete-samename-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["ch01", "ch02", "a/x", "b/x"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let names = |ed: &Editor| -> Vec<String> {
        ed.buffer_tabs().into_iter().map(|(name, _)| name).collect()
    };
    let tail = |parts: &[&str]| -> String {
        parts
            .iter()
            .collect::<std::path::PathBuf>()
            .to_string_lossy()
            .into_owned()
    };

    let mut ed = Editor::new();
    ed.open_file(dir.join("ch01/index.md")).unwrap();
    ed.open_file(dir.join("notes.md")).unwrap();
    assert_eq!(names(&ed)[0], "index.md", "alone, the bare name");
    ed.open_file(dir.join("ch02/index.md")).unwrap();
    assert_eq!(
        names(&ed),
        [
            tail(&["ch01", "index.md"]),
            "notes.md".into(),
            tail(&["ch02", "index.md"])
        ]
    );
    assert_eq!(ed.current_buffer().display_name(), "index.md");

    // One folder up is not enough when both are called `x`.
    let mut ed = Editor::new();
    ed.open_file(dir.join("a/x/index.md")).unwrap();
    ed.open_file(dir.join("b/x/index.md")).unwrap();
    assert_eq!(
        names(&ed),
        [tail(&["a", "x", "index.md"]), tail(&["b", "x", "index.md"])]
    );

    // Closing one leaves the other its bare name again.
    ed.execute(":buffer-close").unwrap();
    assert_eq!(names(&ed), ["index.md"]);
    std::fs::remove_dir_all(&dir).ok();
}
