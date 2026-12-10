//! Previews: the Typst and Markdown preview tabs, their windows and keys, and
//! the browser preview.

use super::*;

/// **The browser shows this document's preview**: the one it has, or a
/// following one opened for it without a window; `on` again asks where the
/// page is; it moves with the following preview and onto another
/// document's when asked there; `off` stops it and leaves the tab; closing
/// the preview stops it too.
#[test]
fn the_browser_shows_this_document_s_preview() {
    let dir = tmp().join(format!("yumete-prev-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("b")).unwrap();
    let a = dir.join("a/book.typ");
    let b = dir.join("b/book.typ");
    std::fs::write(&a, "= 甲\n").unwrap();
    std::fs::write(&b, "= 乙\n").unwrap();

    let mut ed = Editor::new();
    ed.open_file(&a).unwrap();
    ed.execute(":preview-browser").unwrap();
    assert_eq!(
        ed.take_preview_request(),
        None,
        "nothing for the front end to open"
    );
    let id = ed
        .preview_of(&a)
        .expect("a following preview, opened for the browser");
    assert!(!ed.preview_is_locked(id));
    assert!(!ed.has_a_page_window(), "and no window");
    assert_eq!(
        ed.browser_preview(),
        Some((id, crate::buffer::PreviewKind::Typst, a.clone()))
    );
    assert_eq!(ed.switch_state(":preview-browser"), Some(true));
    // The front end says where it put the page.
    ed.set_preview_at(Some("http://127.0.0.1:23625".to_string()));
    ed.execute(":preview-browser on").unwrap();
    assert_eq!(
        ed.take_preview_request(),
        Some(Preview::Show),
        "`on` again asks for the address"
    );
    // The following preview moves to the other book, and the browser with it.
    ed.open_file(&b).unwrap();
    ed.steer_previews();
    assert_eq!(
        ed.browser_preview(),
        Some((id, crate::buffer::PreviewKind::Typst, b.clone()))
    );
    // Locked there, the browser stays on it from the first book, which has
    // no preview of its own until asked.
    ed.execute(":preview-lock on").unwrap();
    ed.execute(&format!(":open {}", a.display())).unwrap();
    ed.steer_previews();
    assert_eq!(ed.switch_state(":preview-browser"), Some(false));
    ed.execute(":preview-browser").unwrap();
    let here = ed.preview_of(&a).expect("a new following preview");
    assert_ne!(here, id);
    assert_eq!(
        ed.browser_preview().map(|(i, ..)| i),
        Some(here),
        "bare moves the browser here"
    );
    // `off` stops it and leaves the tabs.
    ed.execute(":preview-browser off").unwrap();
    assert_eq!(ed.browser_preview(), None);
    assert_eq!(ed.previews().len(), 2);
    // Closing the preview stops it too.
    ed.execute(":preview-browser on").unwrap();
    assert!(ed.close_preview(here));
    assert_eq!(ed.browser_preview(), None);
    std::fs::remove_dir_all(&dir).ok();
}

/// **The preview commands by the state of the document's preview** — none
/// (无), the following preview showing it (跟), or a preview locked to it
/// (锁): every cell of `:preview` and `:preview-lock`, on, off and bare.
#[test]
fn the_preview_commands_go_by_the_document_s_preview() {
    use crate::buffer::PreviewKind::Typst;
    let (mut ed, dir) = a_typst_book("commands");
    let main = dir.join("main.typ");
    let (_, dir_b) = a_typst_book("commands-b");
    let b = dir_b.join("main.typ");
    let window = |path: &std::path::Path, fallback: bool, locked: bool| {
        Some(Preview::Window {
            path: path.to_path_buf(),
            syntax: crate::syntax::Syntax::Typst,
            fallback,
            locked,
        })
    };
    let state = |ed: &Editor| {
        ed.switch_state(":preview")
            .zip(ed.switch_state(":preview-lock"))
    };
    // 无: `on` opens a following preview; `off` and unlocking do nothing.
    assert_eq!(state(&ed), Some((false, false)));
    ed.execute(":preview off").unwrap();
    assert_eq!(ed.take_preview_request(), None);
    assert_eq!(ed.status(), say!("preview.not-open"));
    ed.execute(":preview-lock off").unwrap();
    assert_eq!(ed.take_preview_request(), None);
    assert_eq!(ed.status(), say!("preview.not-locked"));
    ed.execute(":preview on").unwrap();
    assert_eq!(ed.take_preview_request(), window(&main, true, false));
    ed.execute(":preview-window on").unwrap();
    assert_eq!(
        ed.take_preview_request(),
        window(&main, false, false),
        "`-window`: no browser behind it"
    );
    ed.execute(":preview").unwrap();
    assert_eq!(
        ed.take_preview_request(),
        window(&main, true, false),
        "bare is on"
    );
    // The front end opened it: 跟.
    ed.open_page_window(main.clone()).unwrap();
    let id = ed.preview_of(&main).unwrap();
    assert_eq!(state(&ed), Some((true, false)));
    // 跟: `on` brings it up — on the screen, it says so; unlocking does
    // nothing.
    for asked in [":preview on", ":preview-window on"] {
        ed.execute(asked).unwrap();
        assert_eq!(ed.take_preview_request(), None, "{asked}");
        assert_eq!(ed.status(), say!("preview.window-open"), "{asked}");
    }
    ed.execute(":preview-lock off").unwrap();
    assert_eq!(ed.status(), say!("preview.not-locked"));
    // …from a chapter of the book too, whose preview it is.
    ed.execute(&format!(":open {}", dir.join("two.typ").display()))
        .unwrap();
    ed.execute(":preview on").unwrap();
    assert_eq!(ed.take_preview_request(), None);
    assert_eq!(ed.status(), say!("preview.window-open"));
    // 跟: locking locks it in place — the same tab, no new window, nothing
    // asked of the front end.
    ed.execute(":preview-lock").unwrap();
    assert_eq!(ed.take_preview_request(), None);
    assert_eq!(ed.status(), say!("preview.locked"));
    assert_eq!(ed.previews(), vec![(id, main.clone())]);
    assert!(ed.preview_is_locked(id));
    assert_eq!(ed.page_windows().len(), 1);
    assert_eq!(
        ed.buffers[ed.buffer_with(id).unwrap()].display_name(),
        say!("preview.tab-locked", "main.typ")
    );
    assert_eq!(state(&ed), Some((true, true)));
    // 锁: locking again does nothing; `on` brings it up.
    ed.execute(":preview-lock on").unwrap();
    assert_eq!(ed.status(), say!("preview.already-locked"));
    ed.execute(":preview on").unwrap();
    assert_eq!(ed.take_preview_request(), None);
    assert_eq!(ed.status(), say!("preview.window-open"));
    // Off the screen, `on` asks for its window, locked still.
    let page = ed.page_windows()[0].0;
    assert!(ed.switch_to(page));
    ed.execute(":q").unwrap();
    assert!(!ed.has_a_page_window());
    assert_eq!(
        ed.previews().len(),
        1,
        "`:q` closed the window, not the tab"
    );
    ed.execute(":preview on").unwrap();
    assert_eq!(ed.take_preview_request(), window(&main, true, true));
    // A following preview of another book; back here, it stays there.
    ed.execute(&format!(":open {}", b.display())).unwrap();
    ed.execute(":preview").unwrap();
    assert_eq!(ed.take_preview_request(), window(&b, true, false));
    ed.open_page_window(b.clone()).unwrap();
    let following = ed.preview_of(&b).unwrap();
    ed.execute(&format!(":open {}", main.display())).unwrap();
    ed.steer_previews();
    assert_eq!(
        ed.previews(),
        vec![(id, main.clone()), (following, b.clone())],
        "no document shown twice"
    );
    // 锁: `off` closes it, and the following preview comes here (跟).
    ed.execute(":preview off").unwrap();
    assert_eq!(ed.status(), say!("preview.window-closed"));
    assert_eq!(ed.previews(), vec![(following, main.clone())]);
    assert_eq!(state(&ed), Some((true, false)));
    // 跟: bare closes it (无).
    ed.execute(":preview").unwrap();
    assert_eq!(ed.status(), say!("preview.window-closed"));
    assert!(ed.previews().is_empty());
    assert_eq!(ed.windows().len(), 1);
    // 无: bare `-lock` opens a locked preview.
    ed.execute(":preview-lock").unwrap();
    assert_eq!(ed.take_preview_request(), window(&main, true, true));
    ed.open_page_window_of(main.clone(), Typst, true).unwrap();
    let locked = ed.preview_of(&main).unwrap();
    assert!(ed.preview_is_locked(locked));
    // 锁: unlocking makes it the following preview, and the old following
    // preview closes.
    ed.execute(&format!(":open {}", b.display())).unwrap();
    ed.open_page_window(b.clone()).unwrap();
    let old = ed.preview_of(&b).unwrap();
    ed.execute(&format!(":open {}", main.display())).unwrap();
    ed.execute(":preview-lock").unwrap();
    assert_eq!(ed.status(), say!("preview.unlocked"));
    assert_eq!(ed.previews(), vec![(locked, main.clone())]);
    assert!(!ed.preview_is_locked(locked));
    assert!(ed.buffer_with(old).is_none());
    assert_eq!(
        ed.buffers[ed.buffer_with(locked).unwrap()].display_name(),
        say!("preview.tab", "main.typ")
    );
    // A buffer never saved has nothing to typeset; a plain file nothing to
    // preview.
    let mut scratch = Editor::new();
    scratch.execute(":preview-window").unwrap();
    assert_eq!(scratch.take_preview_request(), None);
    assert_eq!(scratch.status(), say!("preview.save-first"));
    std::fs::write(dir.join("notes.txt"), "字\n").unwrap();
    ed.execute(&format!(":open {}", dir.join("notes.txt").display()))
        .unwrap();
    ed.execute(":preview-lock").unwrap();
    assert_eq!(ed.status(), say!("preview.nothing-to-preview"));
    // The fit: bare says, a word sets.
    ed.execute(":preview-fit").unwrap();
    assert_eq!(ed.status(), say!("preview.fit-width"));
    ed.execute(":preview-fit page").unwrap();
    assert_eq!(ed.preview_fit(), PreviewFit::Page);
    assert_eq!(ed.status(), say!("preview.fit-page"));
    assert!(ed.execute(":preview-fit tall").is_err());
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&dir_b).ok();
}

/// **A preview is a tab**: opened beside the text with the keys left there,
/// it is in the tab line under its own name, in the buffer picker, and `gn`
/// and `gp` reach it like any file. `C-w w` walks into it, its keys scroll
/// the page, and `:q` in it closes the window and leaves the tab.
#[test]
fn a_preview_is_a_tab_shown_in_a_window() {
    let (mut ed, dir) = a_typst_book("tab");
    let main = dir.join("main.typ");
    let text = ed.live_window();
    press(&mut ed, "jj");
    let page = ed.open_page_window(main.clone()).expect("room enough");
    let preview = ed.preview_of(&main).expect("a tab");
    assert_eq!(ed.live_window(), text, "the keys stay in the text");
    assert_eq!(ed.windows().leaves(), [text, page], "to the right");
    let (placed, _) = ed.windows().place(crate::window::Area::new(0, 0, 81, 20));
    assert!(placed[1].area.x > placed[0].area.x, "beside: {placed:?}");
    assert_eq!(
        ed.page_windows(),
        vec![(
            page,
            PageWindow {
                preview,
                main: main.clone()
            }
        )]
    );
    assert!(ed.is_page_window(page) && !ed.is_page_window(text));
    assert_eq!(ed.preview_in(page), Some(preview));
    // In the tab line, under its own name, after the file; shown elsewhere.
    let label = say!("preview.tab", "main.typ");
    assert_eq!(
        ed.buffer_tabs(),
        vec![("main.typ".to_string(), false), (label.clone(), false)]
    );
    assert_eq!(ed.tabs_shown_elsewhere(), vec![false, true]);
    assert_eq!(
        ed.buffer_position(),
        (1, 2),
        "the tab line says the keys are in the file"
    );
    // In the buffer picker.
    ed.execute(":buffer").unwrap();
    let listed: Vec<String> = ed
        .picker()
        .expect("the buffer picker")
        .items()
        .iter()
        .map(|i| i.label().to_string())
        .collect();
    assert!(listed.contains(&label), "{listed:?}");
    ed.on_key(Key::Esc);
    // It follows the text window's cursor, and moves with it.
    let target = ed.page_target(preview).unwrap();
    assert_eq!(
        (target.path.as_deref(), target.line, target.character),
        (Some(main.as_path()), 2, 0)
    );
    press(&mut ed, "jjll");
    let moved = ed.page_target(preview).unwrap();
    assert_eq!((moved.line, moved.character), (4, 2));

    // `C-w w` walks in; the keys scroll the page and touch no text.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.live_window(), page);
    assert!(ed.page_window_has_the_keys());
    assert_eq!(ed.preview_with_the_keys(), Some(preview));
    assert_eq!(
        ed.buffer_position(),
        (2, 2),
        "the tab line says the keys are in the preview"
    );
    assert_eq!(
        ed.page_target(preview),
        None,
        "keys in the preview: it keeps its place"
    );
    for key in [
        Key::Char('j'),
        Key::Ctrl('d'),
        Key::Char('k'),
        Key::Char('x'),
        Key::Char('i'),
        Key::Char('d'),
        Key::Char('G'),
    ] {
        ed.on_key(key);
    }
    assert_eq!(ed.mode(), Mode::Normal, "`i` opens no Insert here");
    assert_eq!(
        ed.take_page_steps(),
        vec![
            PageStep::Rows(1),
            PageStep::Halves(1),
            PageStep::Rows(-1),
            PageStep::Bottom
        ]
    );
    assert_eq!(ed.take_page_steps(), Vec::new(), "taken once");
    // A PDF reader's keys under vim: `gg`, `J` and `K` a whole page, and a
    // count before `G` or `gg` the page of that number. `0` on its own is no
    // count.
    for key in "gg5GJ2K12gg0G".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(
        ed.take_page_steps(),
        vec![
            PageStep::Top,
            PageStep::Goto(5),
            PageStep::Pages(1),
            PageStep::Pages(-2),
            PageStep::Goto(12),
            PageStep::Bottom
        ]
    );
    // A `g` not followed by another is dropped with its count.
    for key in "3gj".chars() {
        ed.on_key(Key::Char(key));
    }
    assert_eq!(ed.take_page_steps(), vec![PageStep::Rows(1)]);
    // `Space` goes on to the key groups: `Space w w` walks out, and back.
    press(&mut ed, " ww");
    assert_eq!(ed.live_window(), text, "Space w w walked out");
    press(&mut ed, " ww");
    assert_eq!(ed.live_window(), page);
    // The text window's cursor stayed where it was.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.live_window(), text);
    assert_eq!(
        ed.page_target(preview).map(|t| (t.line, t.character)),
        Some((4, 2))
    );
    // `gn` from the file reaches the preview, `gp` comes back.
    press(&mut ed, "gn");
    assert!(
        ed.page_window_has_the_keys(),
        "gn shows the preview in this window"
    );
    press(&mut ed, "gp");
    assert_eq!(ed.current_buffer().path(), Some(main.as_path()));
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.live_window(), page);

    // `:q` in it closes the window, the keys go back to the text, and the
    // tab stays.
    assert_eq!(ed.execute(":q").unwrap(), CommandOutcome::Continue);
    assert_eq!(ed.windows().leaves(), [text]);
    assert_eq!(ed.live_window(), text);
    assert!(!ed.has_a_page_window());
    assert_eq!(ed.previews(), vec![(preview, main.clone())]);
    std::fs::remove_dir_all(&dir).ok();
}

/// **A one-key line of the reader's naming a command a preview has follows
/// them into it** (`[keys] inherit`, as into a sidebar): `C-h` to
/// `jump_view_left` leaves the preview's window, a `<tab>` to
/// `goto_next_buffer` leaves its tab, and a flat line of theirs
/// (`<space>j`) finishes instead of the page eating its second key. The
/// keys no line of theirs names still scroll.
#[test]
fn a_key_the_reader_bound_is_theirs_in_a_page_window() {
    let (mut ed, dir) = a_typst_book("reader-keys");
    let main = dir.join("main.typ");
    let text = ed.live_window();
    let page = ed.open_page_window(main.clone()).unwrap();
    ed.set_key_aliases(key_lines(&[
        ("C-h", "jump_view_left"),
        ("<tab>", "goto_next_buffer"),
        (" j", "goto_next_buffer"),
    ]));
    press(&mut ed, " ww");
    assert_eq!(ed.live_window(), page);
    assert!(ed.page_window_has_the_keys());
    // **`C-h` is the reader's**, so it leaves, and scrolls nothing.
    ed.on_key(Key::Ctrl('h'));
    assert_eq!(ed.live_window(), text, "C-h went to the window on the left");
    assert!(!ed.page_window_has_the_keys());
    assert_eq!(
        ed.take_page_steps(),
        Vec::new(),
        "a key of theirs is no scroll"
    );
    // **`<tab>` is the reader's**: it shows the next tab in the preview's
    // window, the file the preview typesets.
    press(&mut ed, " ww");
    assert!(ed.page_window_has_the_keys());
    ed.on_key(Key::Tab);
    assert!(!ed.page_window_has_the_keys(), "Tab left the preview's tab");
    assert_eq!(ed.current_buffer().path(), Some(main.as_path()));
    // **A flat line of theirs** (`<space>j`): the second key is the line's,
    // not the page's.
    press(&mut ed, "gn");
    assert!(ed.page_window_has_the_keys(), "gn shows the preview again");
    press(&mut ed, " j");
    assert!(!ed.page_window_has_the_keys(), "<space>j ran: the next tab");
    assert_eq!(
        ed.take_page_steps(),
        Vec::new(),
        "and the `j` scrolled nothing"
    );
    // The page keeps the keys no line of theirs names.
    press(&mut ed, "gn");
    press(&mut ed, "kgg");
    assert_eq!(
        ed.take_page_steps(),
        vec![PageStep::Rows(-1), PageStep::Top]
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **helix's names for the caret's moves mean the page's own scroll**:
/// `j = "move_visual_line_down"` still scrolls a row, a Colemak `n` bound to
/// it scrolls too, and `C-d`'s `page_cursor_half_down` is the page's half
/// page.
#[test]
fn the_texts_names_scroll_a_preview() {
    let (mut ed, dir) = a_typst_book("visual");
    let main = dir.join("main.typ");
    ed.open_page_window(main.clone()).unwrap();
    ed.set_key_aliases(key_lines(&[
        ("j", "move_visual_line_down"),
        ("n", "move_visual_line_down"),
        ("e", "move_visual_line_up"),
        ("m", "page_cursor_half_down"),
    ]));
    press(&mut ed, " ww");
    assert!(ed.page_window_has_the_keys());
    press(&mut ed, "jn2em");
    assert_eq!(
        ed.take_page_steps(),
        vec![
            PageStep::Rows(1),
            PageStep::Rows(1),
            PageStep::Rows(-2),
            PageStep::Halves(1)
        ]
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A `[keys.normal]` line wins over the preview's default, and
/// `[keys.preview]` over both**: `J = "goto_next_buffer"` switches tab in a
/// preview too, and `[keys.preview] J = "next_page"` gives the page its `J`
/// back. `[keys] inherit = false` keeps the text's lines out.
#[test]
fn the_previews_own_table_comes_first() {
    let (mut ed, dir) = a_typst_book("own-table");
    let main = dir.join("main.typ");
    let text = ed.live_window();
    let page = ed.open_page_window(main.clone()).unwrap();
    ed.set_key_aliases(key_lines(&[
        ("J", "goto_next_buffer"),
        ("C-h", "jump_view_left"),
    ]));
    press(&mut ed, " ww");
    press(&mut ed, "J");
    assert!(!ed.page_window_has_the_keys(), "J went to the next tab");
    assert_eq!(ed.take_page_steps(), Vec::new());
    press(&mut ed, "gn");
    assert!(ed.page_window_has_the_keys());
    ed.set_place_bindings(
        yumete_cjk::actions::Place::Preview,
        key_lines(&[
            ("J", "next_page"),
            ("n", "move_line_down"),
            ("C-l", "jump_view_right"),
        ]),
    );
    press(&mut ed, "J2n");
    assert_eq!(
        ed.take_page_steps(),
        vec![PageStep::Pages(1), PageStep::Rows(2)],
        "the preview's own lines"
    );
    assert!(ed.page_window_has_the_keys());
    // **Off**: the text's `C-h` is not the preview's any more, and does
    // nothing here.
    ed.set_place_inheritance(false);
    ed.on_key(Key::Ctrl('h'));
    assert_eq!(ed.live_window(), page, "C-h did not leave");
    assert!(ed.page_window_has_the_keys());
    assert_eq!(ed.take_page_steps(), Vec::new());
    // A line of the preview's own still holds.
    ed.set_place_bindings(
        yumete_cjk::actions::Place::Preview,
        key_lines(&[("C-h", "jump_view_left")]),
    );
    ed.on_key(Key::Ctrl('h'));
    assert_eq!(ed.live_window(), text, "[keys.preview] C-h left");
    std::fs::remove_dir_all(&dir).ok();
}

/// **Esc lets go of a half-typed line in a page window**: the page does not
/// answer the Esc itself while a line of the reader's is held, and the line
/// can be typed again from its first key.
#[test]
fn esc_lets_go_of_a_half_typed_line_in_a_page_window() {
    let (mut ed, dir) = a_typst_book("let-go");
    let main = dir.join("main.typ");
    ed.open_page_window(main.clone()).unwrap();
    ed.set_key_aliases(key_lines(&[(" zq", ":preview-fit page")]));
    press(&mut ed, " ww");
    assert!(ed.page_window_has_the_keys());
    ed.on_key(Key::Char(' '));
    assert!(ed.pending_keys().is_some(), "the line is being typed");
    ed.on_key(Key::Esc);
    assert!(ed.pending_keys().is_none(), "Esc let go of what was held");
    // The whole line again, from its first key.
    press(&mut ed, " zq");
    assert_eq!(ed.preview_fit(), PreviewFit::Page, "the line ran");
    assert_eq!(
        ed.take_page_steps(),
        Vec::new(),
        "and the page did not take its keys"
    );
    assert_eq!(ed.mode(), Mode::Normal);
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:keymap-actions` lists a preview's keys as they are**: the defaults,
/// the runs its `g` begins, and a line of the reader's.
#[test]
fn a_previews_keys_are_listed() {
    let mut ed = Editor::new();
    ed.set_place_bindings(
        yumete_cjk::actions::Place::Preview,
        key_lines(&[("n", "move_line_down")]),
    );
    let keys = ed.keys_in_place(yumete_cjk::actions::Place::Preview, "move_line_down");
    assert!(
        keys.contains(&"j".to_string()) && keys.contains(&"n".to_string()),
        "{keys:?}"
    );
    assert!(ed
        .keys_in_place(yumete_cjk::actions::Place::Preview, "goto_file_start")
        .contains(&"gg".to_string()));
    assert!(ed
        .keys_in_place(yumete_cjk::actions::Place::Preview, "goto_next_buffer")
        .contains(&"gn".to_string()));
    ed.set_place_bindings(
        yumete_cjk::actions::Place::Preview,
        key_lines(&[("g", "goto_file_start")]),
    );
    let keys = ed.keys_in_place(yumete_cjk::actions::Place::Preview, "goto_next_buffer");
    assert!(
        !keys.contains(&"gn".to_string()),
        "`g` bound to something else: no `gn` {keys:?}"
    );
}

/// **Nothing in a preview is text**: no Insert, no edit, no save, no draft,
/// no file for a language server, nothing for `:wa` or `:q` to stop on, and
/// `:readonly off` does not unlock it.
#[test]
fn a_preview_cannot_be_edited_or_written() {
    let (mut ed, dir) = a_typst_book("locked");
    let main = dir.join("main.typ");
    ed.open_page_window(main.clone()).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.page_window_has_the_keys());
    press(&mut ed, "iabc");
    ed.on_key(Key::Esc);
    press(&mut ed, "ox");
    ed.on_key(Key::Esc);
    let _ = ed.execute(":readonly off");
    assert!(
        ed.current_buffer().is_readonly(),
        "a preview has no text to unlock"
    );
    let _ = ed.execute(":normal ihello");
    let _ = ed.execute(":s/^/x/");
    assert_eq!(ed.current_buffer().text(), "", "nothing written into it");
    assert!(!ed.current_buffer().is_modified());
    let copy = dir.join("copy.typ");
    let _ = ed.execute(&format!(":w {}", copy.display()));
    let _ = ed.execute(&format!(":write-as {}", copy.display()));
    assert!(!copy.exists(), "a preview is never written");
    assert_eq!(ed.current_buffer().path(), None);
    assert!(ed.current_buffer().is_computed());
    // No file for the language servers, and nothing unsaved.
    assert_eq!(ed.buffer_paths(), vec![main.clone()]);
    assert!(ed.unsaved_paths().is_empty());
    ed.execute(":wa").unwrap();
    assert_eq!(ed.status(), say!("buffer.saved-many", 0));
    std::fs::remove_dir_all(&dir).ok();
}

/// **Opening a file in a preview's window shows the file there**: the
/// preview stays a tab, off the screen, and `ga`, `C-o`, `:b` and `:preview`
/// bring it back. The tab line tells the truth throughout.
#[test]
fn a_file_opened_in_a_preview_window_shows_there() {
    let (mut ed, dir) = a_typst_book("open-in");
    let main = dir.join("main.typ");
    let two = dir.join("two.typ");
    let page = ed.open_page_window(main.clone()).unwrap();
    let preview = ed.preview_of(&main).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.live_window(), page);
    ed.execute(&format!(":open {}", two.display())).unwrap();
    assert_eq!(ed.live_window(), page, "the same window");
    assert_eq!(
        ed.current_buffer().path(),
        Some(two.as_path()),
        "shows the file"
    );
    assert!(!ed.is_page_window(page));
    assert!(!ed.has_a_page_window(), "the preview is off the screen");
    assert_eq!(
        ed.previews(),
        vec![(preview, main.clone())],
        "and still a tab"
    );
    let (at, total) = ed.buffer_position();
    assert_eq!(
        ed.buffer_tabs()[at - 1].0,
        "two.typ",
        "the tab line names what the keys are in"
    );
    assert_eq!(total, 3);
    // `ga` brings it back, and the file again.
    press(&mut ed, "ga");
    assert!(
        ed.is_page_window(page) && ed.page_window_has_the_keys(),
        "ga"
    );
    ed.on_key(Key::Esc);
    ed.execute(&format!(":open {}", two.display())).unwrap();
    // `C-o` too.
    ed.on_key(Key::Ctrl('o'));
    assert!(ed.page_window_has_the_keys(), "C-o back to the preview");
    // `C-o` goes on out of it to the file before.
    ed.on_key(Key::Ctrl('i'));
    assert_eq!(
        ed.current_buffer().path(),
        Some(two.as_path()),
        "C-i forward again"
    );
    // `:preview on` shows it beside, being off the screen.
    ed.execute(":preview on").unwrap();
    assert_eq!(
        ed.take_preview_request(),
        Some(Preview::Window {
            path: main.clone(),
            syntax: crate::syntax::Syntax::Typst,
            fallback: true,
            locked: false
        })
    );
    ed.open_page_window(main.clone()).unwrap();
    assert!(ed.has_a_page_window());
    assert_eq!(ed.previews().len(), 1, "the same tab, not a second");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn bc_closes_the_preview_and_q_closes_its_window() {
    let (mut ed, dir) = a_typst_book("close");
    let main = dir.join("main.typ");
    let text = ed.live_window();
    ed.open_page_window(main.clone()).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    ed.execute(":bc").unwrap();
    assert!(ed.previews().is_empty(), "the preview is closed");
    assert_eq!(ed.status(), say!("preview.window-closed"));
    assert_eq!(
        ed.windows().leaves(),
        [text],
        "its window showed nothing else and went"
    );
    assert_eq!(ed.live_window(), text);
    assert_eq!(
        ed.current_buffer().path(),
        Some(main.as_path()),
        "the file stays open"
    );
    assert_eq!(ed.buffer_count(), 1);
    // In the only window, by `gn`: `:bc` shows the file again.
    ed.open_page_window(main.clone()).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('o'));
    assert_eq!(ed.windows().len(), 1);
    press(&mut ed, "gn");
    assert!(ed.page_window_has_the_keys());
    ed.execute(":bc").unwrap();
    assert!(!ed.page_window_has_the_keys());
    assert_eq!(ed.current_buffer().path(), Some(main.as_path()));
    assert!(ed.previews().is_empty());
    // `:q` in the last text window closes it and leaves the preview…
    ed.open_page_window(main.clone()).unwrap();
    assert_eq!(ed.live_window(), text);
    assert_eq!(ed.mode_label().as_deref(), Some("NOR"));
    assert_eq!(ed.execute(":q").unwrap(), CommandOutcome::Continue);
    assert_eq!(ed.windows().len(), 1);
    assert!(ed.page_window_has_the_keys(), "the keys go to the preview");
    assert_eq!(
        ed.mode_label().as_deref(),
        Some("PRV"),
        "the status line says the keys are in the preview"
    );
    // …and `:q` there, the last window, leaves.
    assert_eq!(ed.execute(":q").unwrap(), CommandOutcome::Quit);
    // `␣wq` is the same.
    let (mut ed, dir3) = a_typst_book("close-space");
    ed.open_page_window(dir3.join("main.typ")).unwrap();
    press(&mut ed, " w");
    assert_eq!(
        ed.on_key(Key::Char('q')),
        KeyOutcome::Continue,
        "beside a preview, only the window closes"
    );
    assert_eq!(ed.windows().len(), 1);
    press(&mut ed, " w");
    assert_eq!(
        ed.on_key(Key::Char('q')),
        KeyOutcome::Quit,
        "the last window leaves"
    );
    std::fs::remove_dir_all(&dir3).ok();
    // `:q` in a preview with no text window left leaves too.
    let (mut ed, dir2) = a_typst_book("close-last");
    ed.open_page_window(dir2.join("main.typ")).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('o'));
    assert_eq!(ed.windows().len(), 1);
    press(&mut ed, "gn");
    assert!(ed.page_window_has_the_keys());
    assert_eq!(ed.execute(":q").unwrap(), CommandOutcome::Quit);
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&dir2).ok();
}

/// **A preview follows its own book only**: the cursor in the main file or a
/// chapter under its folder; not in a Typst file elsewhere, which never
/// becomes its main file.
#[test]
fn a_preview_follows_its_own_book_only() {
    let (mut ed, dir) = a_typst_book("book");
    let main = dir.join("main.typ");
    let elsewhere = tmp().join(format!("yumete-page-elsewhere-{}", std::process::id()));
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("other.typ"), "= 別處\n").unwrap();
    ed.open_page_window(main.clone()).unwrap();
    let preview = ed.preview_of(&main).unwrap();
    assert!(ed.page_target(preview).is_some(), "the main file");
    ed.execute(&format!(":open {}", dir.join("two.typ").display()))
        .unwrap();
    assert_eq!(
        ed.page_target(preview).and_then(|t| t.path),
        Some(dir.join("two.typ")),
        "a chapter"
    );
    ed.execute(&format!(":open {}", elsewhere.join("other.typ").display()))
        .unwrap();
    assert_eq!(
        ed.page_target(preview),
        None,
        "another book: it keeps its place"
    );
    assert_eq!(
        ed.previews(),
        vec![(preview, main.clone())],
        "and its main file"
    );
    assert!(crate::editor::in_the_book(
        &main,
        &dir.join("two.typ"),
        crate::syntax::Syntax::Typst
    ));
    assert!(!crate::editor::in_the_book(
        &main,
        &dir.join("notes.md"),
        crate::syntax::Syntax::Markdown
    ));
    assert!(!crate::editor::in_the_book(
        &main,
        &elsewhere.join("other.typ"),
        crate::syntax::Syntax::Typst
    ));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&elsewhere).ok();
}

/// **Two previews at once**: a locked one and the following one, each a
/// tab of its own with a task of its own in tinymist; `off` from one leaves
/// the other.
#[test]
fn a_locked_preview_and_the_following_one_are_two() {
    let (mut ed, dir) = a_typst_book("two-a");
    let a = dir.join("main.typ");
    let (_, dir_b) = a_typst_book("two-b");
    let b = dir_b.join("main.typ");
    ed.open_page_window(a.clone()).unwrap();
    ed.execute(":preview-lock").unwrap();
    ed.execute(&format!(":open {}", b.display())).unwrap();
    ed.steer_previews();
    ed.execute(":preview").unwrap();
    assert_eq!(
        ed.take_preview_request(),
        Some(Preview::Window {
            path: b.clone(),
            syntax: crate::syntax::Syntax::Typst,
            fallback: true,
            locked: false
        }),
        "the other document's own, though one is on the screen"
    );
    ed.open_page_window(b.clone()).unwrap();
    let previews = ed.previews();
    assert_eq!(
        previews.iter().map(|(_, m)| m.clone()).collect::<Vec<_>>(),
        vec![a.clone(), b.clone()]
    );
    assert_eq!(ed.page_windows().len(), 2, "both on the screen");
    let tasks: Vec<String> = previews
        .iter()
        .map(|(id, _)| crate::preview::task_id(*id))
        .collect();
    assert_ne!(tasks[0], tasks[1]);
    // `off` from b closes b's, and a's stays.
    ed.execute(":preview off").unwrap();
    assert_eq!(ed.previews(), vec![previews[0].clone()]);
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&dir_b).ok();
}

/// **The following preview follows the focus**: to another document of its
/// kind, its name with it; not into a file of another kind or one with
/// nothing to preview; not onto a document with a locked preview, which is
/// never shown twice. **A document's last buffer closed**: the following
/// preview moves to another open document of its kind, or closes when
/// there is none; a locked preview closes with its document.
#[test]
fn the_following_preview_follows_the_focus() {
    use crate::buffer::PreviewKind::Markdown;
    let dir = tmp().join(format!("yumete-follow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let [one, two, three] = ["one.md", "two.md", "three.md"].map(|n| dir.join(n));
    for (path, text) in [(&one, "# 一\n"), (&two, "# 二\n"), (&three, "# 三\n")] {
        std::fs::write(path, text).unwrap();
    }
    std::fs::write(dir.join("page.typ"), "= 頁\n").unwrap();
    std::fs::write(dir.join("plain.txt"), "字\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(&one).unwrap();
    let page = ed
        .open_page_window_of(one.clone(), Markdown, false)
        .unwrap();
    let id = ed.preview_in(page).unwrap();
    let go = |ed: &mut Editor, path: &std::path::Path| {
        ed.execute(&format!(":open {}", path.display())).unwrap();
        ed.steer_previews();
    };
    go(&mut ed, &two);
    assert_eq!(
        ed.previews(),
        vec![(id, two.clone())],
        "to another document"
    );
    assert_eq!(
        ed.buffers[ed.buffer_with(id).unwrap()].display_name(),
        say!("preview.tab", "two.md")
    );
    assert_eq!(
        ed.panes[&page].caption,
        say!("preview.tab", "two.md"),
        "the window's name too"
    );
    go(&mut ed, &dir.join("page.typ"));
    assert_eq!(
        ed.previews(),
        vec![(id, two.clone())],
        "a file of another kind: it keeps its document"
    );
    go(&mut ed, &dir.join("plain.txt"));
    assert_eq!(
        ed.previews(),
        vec![(id, two.clone())],
        "nothing to preview: likewise"
    );
    // One locked to its document; the following preview stays off it.
    go(&mut ed, &one);
    ed.execute(":preview-lock").unwrap();
    go(&mut ed, &two);
    ed.execute(":preview").unwrap();
    ed.open_page_window_of(two.clone(), Markdown, false)
        .unwrap();
    let following = ed.preview_of(&two).unwrap();
    go(&mut ed, &one);
    assert_eq!(
        ed.previews(),
        vec![(id, one.clone()), (following, two.clone())],
        "no document shown twice"
    );
    // Its last buffer closed: the following preview moves to another open
    // document without a lock of its own…
    go(&mut ed, &three);
    go(&mut ed, &two);
    ed.execute(":bc").unwrap();
    go(&mut ed, &dir.join("plain.txt"));
    assert_eq!(
        ed.previews(),
        vec![(id, one.clone()), (following, three.clone())]
    );
    // …or closes, when there is none.
    go(&mut ed, &three);
    ed.execute(":bc").unwrap();
    ed.steer_previews();
    assert_eq!(ed.previews(), vec![(id, one.clone())]);
    // The locked one closes with its document.
    go(&mut ed, &one);
    ed.execute(":bc").unwrap();
    ed.steer_previews();
    assert!(ed.previews().is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

/// **Steering the previews works nothing out while nothing it reads
/// changed**, however many files are open; after a change, each open file's
/// document once, and once more after the preview moved.
#[test]
fn steering_the_previews_works_each_document_out_once() {
    use crate::buffer::PreviewKind::Markdown;
    let dir = tmp().join(format!("yumete-steer-cost-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let files: Vec<std::path::PathBuf> = (0..40).map(|n| dir.join(format!("{n}.md"))).collect();
    for path in &files {
        std::fs::write(path, "# 題\n").unwrap();
    }
    let mut ed = Editor::new();
    for path in &files {
        ed.open_file(path).unwrap();
    }
    ed.open_page_window_of(files[39].clone(), Markdown, false)
        .unwrap();
    ed.steer_previews();
    ed.documents_asked.set(0);
    for _ in 0..10 {
        ed.steer_previews();
    }
    assert_eq!(ed.documents_asked.get(), 0, "unchanged turns");
    ed.execute(&format!(":open {}", files[3].display()))
        .unwrap();
    ed.documents_asked.set(0);
    ed.steer_previews();
    assert_eq!(
        ed.previews()
            .into_iter()
            .map(|(_, m)| m)
            .collect::<Vec<_>>(),
        vec![ed.real(&files[3])]
    );
    let open = ed.buffers.iter().filter(|b| !b.is_preview()).count();
    assert!(
        ed.documents_asked.get() <= 2 * open,
        "{} for {open} files",
        ed.documents_asked.get()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A path found missing is not asked about again at once**, until a save
/// or a rename may have made it, or a moment has passed.
#[test]
fn a_missing_path_is_remembered_until_a_save() {
    let dir = tmp().join(format!("yumete-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("new.md");
    let mut ed = Editor::new();
    assert_eq!(ed.real_path(&path), None);
    std::fs::write(&path, "x").unwrap();
    assert_eq!(ed.real_path(&path), None, "remembered missing");
    ed.forget_missing_paths();
    assert!(ed.real_path(&path).is_some(), "asked again");
    let other = dir.join("other.md");
    assert_eq!(ed.real_path(&other), None);
    ed.execute(&format!(":w {}", other.display())).unwrap();
    assert!(ed.real_path(&other).is_some(), "a save forgets it");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A chapter's preview typesets its book**: the file nobody names above
/// it, found among the open files and on the disk alike; a file beside the
/// book that nobody names is a document of its own; a file saved with a new
/// `#include` changes the answer.
#[test]
fn a_chapter_s_preview_typesets_its_book() {
    let (mut ed, dir) = a_typst_book("chapter");
    let main = dir.join("main.typ");
    let two = dir.join("two.typ");
    let letter = dir.join("letter.typ");
    std::fs::write(&letter, "= 信\n").unwrap();
    let window = |path: &std::path::Path, fallback: bool| {
        Some(Preview::Window {
            path: path.to_path_buf(),
            syntax: crate::syntax::Syntax::Typst,
            fallback,
            locked: false,
        })
    };
    ed.execute(&format!(":open {}", two.display())).unwrap();
    ed.execute(":preview").unwrap();
    assert_eq!(
        ed.take_preview_request(),
        window(&main, true),
        "the book that includes it"
    );
    // The book not open: found on the disk.
    let mut alone = Editor::new();
    alone.open_file(&two).unwrap();
    alone.execute(":preview-window").unwrap();
    assert_eq!(alone.take_preview_request(), window(&main, false));
    // A file beside the book that nobody names is its own document, though
    // the book's preview is open.
    alone.open_page_window(main.clone()).unwrap();
    alone.open_file(&letter).unwrap();
    assert_eq!(
        alone.document_here(),
        Some((crate::buffer::PreviewKind::Typst, letter.clone()))
    );
    // The book saved naming it: its book now.
    alone.execute(&format!(":open {}", main.display())).unwrap();
    alone.set_auto_pairs(crate::editor::AutoPairs::Off);
    alone.on_key(Key::Char('i'));
    press(&mut alone, "#include \"letter.typ\"");
    alone.on_key(Key::Enter);
    alone.on_key(Key::Esc);
    alone.execute(":w").unwrap();
    alone
        .execute(&format!(":open {}", letter.display()))
        .unwrap();
    assert_eq!(
        alone.document_here(),
        Some((crate::buffer::PreviewKind::Typst, main.clone()))
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A file renamed or saved under another name takes its preview along**,
/// locked or following, its name with it.
#[test]
fn a_renamed_file_takes_its_preview_along() {
    let (mut ed, dir) = a_markdown_note("rename");
    let main = dir.join("notes.md");
    let page = ed
        .open_page_window_of(main.clone(), crate::buffer::PreviewKind::Markdown, false)
        .unwrap();
    let id = ed.preview_in(page).unwrap();
    ed.execute(":file-rename moved.md").unwrap();
    assert_eq!(ed.previews(), vec![(id, dir.join("moved.md"))]);
    assert_eq!(
        ed.buffers[ed.buffer_with(id).unwrap()].display_name(),
        say!("preview.tab", "moved.md")
    );
    ed.execute(":preview-lock").unwrap();
    ed.execute(&format!(":write-as {}", dir.join("saved.md").display()))
        .unwrap();
    assert_eq!(ed.previews(), vec![(id, dir.join("saved.md"))]);
    assert!(ed.preview_is_locked(id));
    assert_eq!(
        ed.buffers[ed.buffer_with(id).unwrap()].display_name(),
        say!("preview.tab-locked", "saved.md")
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **Saving and leaving from a preview**: `:w`, `:wq`, `:up` and `:write-as`
/// write nothing and say why; `:x` and vim's `ZZ` are `:q`, closing the
/// window or, from the last one, leaving. A preview tab off the screen
/// changes nothing for `:w`, `:wa` and `:qa`.
#[test]
fn saving_in_a_preview_writes_nothing_and_leaving_works() {
    let (mut ed, dir) = a_typst_book("save");
    let main = dir.join("main.typ");
    let text = ed.live_window();
    ed.open_page_window(main.clone()).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    let copy = dir.join("copy.typ");
    for line in [
        ":w".to_string(),
        ":wq".to_string(),
        ":up".to_string(),
        ":w!".to_string(),
        format!(":write-as {}", copy.display()),
    ] {
        assert_eq!(
            ed.execute(&line).unwrap(),
            CommandOutcome::Continue,
            "{line}"
        );
        assert_eq!(ed.status(), say!("preview.nothing-to-write"), "{line}");
    }
    assert!(!copy.exists());
    assert!(ed.page_window_has_the_keys(), "still there");
    // `:x` closes the window and keeps the tab.
    assert_eq!(ed.execute(":x").unwrap(), CommandOutcome::Continue);
    assert_eq!(ed.windows().leaves(), [text]);
    assert_eq!(ed.previews().len(), 1);
    // A tab off the screen: `:w` writes the file, `:wa` and `:qa` pass it by.
    press(&mut ed, "ggix");
    ed.on_key(Key::Esc);
    ed.execute(":w").unwrap();
    assert!(std::fs::read_to_string(&main).unwrap().starts_with('x'));
    ed.execute(":wa").unwrap();
    assert_eq!(ed.status(), say!("buffer.saved-many", 0));
    assert_eq!(
        ed.execute(":qa").unwrap(),
        CommandOutcome::Quit,
        "nothing unsaved, nothing asked"
    );
    // vim's `ZZ` in a preview window closes it; in the last window it leaves.
    let (mut ed, dir2) = a_typst_book("save-zz");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.open_page_window(dir2.join("main.typ")).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert_eq!(ed.on_key(Key::Char('Z')), KeyOutcome::Continue);
    assert_eq!(ed.on_key(Key::Char('Z')), KeyOutcome::Continue);
    assert_eq!(ed.windows().len(), 1, "ZZ closed the preview's window");
    assert!(!ed.page_window_has_the_keys());
    ed.show_buffer_at(1);
    assert!(ed.page_window_has_the_keys());
    ed.on_key(Key::Char('Z'));
    assert_eq!(
        ed.on_key(Key::Char('Z')),
        KeyOutcome::Quit,
        "ZZ from the last window leaves"
    );
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&dir2).ok();
}

/// **The buffer picker says what a preview is** rather than showing its
/// empty text.
#[test]
fn the_buffer_picker_says_what_a_preview_is() {
    let (mut ed, dir) = a_typst_book("picker");
    let main = dir.join("main.typ");
    ed.open_page_window(main.clone()).unwrap();
    ed.execute(":buffer").unwrap();
    ed.on_key(Key::Down);
    let (name, lines) = ed.picker_preview(10).expect("a preview pane");
    assert_eq!(name, say!("preview.tab", "main.typ"));
    let real = std::fs::canonicalize(&main).unwrap();
    assert_eq!(lines, vec![say!("preview.picker-note", real.display())]);
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:preview-theme` is a switch**: the page in the
/// theme's colours or as printed; bare flips it, and each says which.
#[test]
fn the_preview_theme_is_a_switch() {
    let mut ed = Editor::new();
    assert!(!ed.preview_theme(), "as printed at first");
    ed.execute(":preview-theme").unwrap();
    assert!(ed.preview_theme());
    assert_eq!(ed.status(), say!("preview.theme-on"));
    ed.execute(":preview-theme").unwrap();
    assert!(!ed.preview_theme());
    assert_eq!(ed.status(), say!("preview.theme-off"));
    ed.execute(":preview-theme on").unwrap();
    ed.execute(":preview-theme on").unwrap();
    assert!(ed.preview_theme(), "`on` stays on");
    ed.execute(":preview-theme off").unwrap();
    assert!(!ed.preview_theme());
    assert!(ed.execute(":preview-theme dark").is_err());
}

/// **`:preview-vertical` is a switch**, on at first; the
/// Markdown preview is vertical only while it is on and the page is.
#[test]
fn the_vertical_preview_is_a_switch_and_follows_the_page() {
    let mut ed = Editor::new();
    assert!(ed.preview_vertical(), "on at first");
    assert!(!ed.markdown_preview_vertical(), "the page runs across");
    ed.execute(":vertical").unwrap();
    assert!(
        ed.markdown_preview_vertical(),
        "the page runs down, and so does the preview"
    );
    ed.execute(":preview-vertical").unwrap();
    assert!(!ed.preview_vertical());
    assert_eq!(ed.status(), say!("preview.vertical-off"));
    assert!(
        !ed.markdown_preview_vertical(),
        "switched off, the preview runs across"
    );
    ed.execute(":preview-vertical on").unwrap();
    assert_eq!(ed.status(), say!("preview.vertical-on"));
    assert!(ed.markdown_preview_vertical());
    ed.execute(":vertical off").unwrap();
    assert!(!ed.markdown_preview_vertical());
    assert!(ed.execute(":preview-vertical sideways").is_err());
}

/// **A session keeps the preview tabs**, and which window showed one; the
/// page is made again when it is shown.
#[test]
fn a_session_keeps_the_preview_tabs() {
    let (mut ed, dir) = a_typst_book("session");
    let main = dir.join("main.typ");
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
    ed.open_page_window(main.clone()).unwrap();
    let kept = ed.windows_to_keep();
    assert!(
        kept.contains(&format!("window\t{}\t0\t0\tpreview:typst", main.display())),
        "{kept:?}"
    );
    assert!(kept.contains(&"keys\t0".to_string()), "{kept:?}");
    ed.save_session();

    let mut back = fresh();
    assert_eq!(back.restore_session(), 1);
    back.restore_windows();
    assert_eq!(back.previews().len(), 1, "the tab");
    assert_eq!(back.previews()[0].1, main);
    assert_eq!(back.windows().len(), 2);
    assert!(back.has_a_page_window(), "and the window that showed it");
    assert!(!back.page_window_has_the_keys(), "the keys where they were");
    assert_eq!(back.current_buffer().path(), Some(main.as_path()));
    // A tab off the screen is kept too.
    back.on_key(Key::Ctrl('w'));
    back.on_key(Key::Char('w'));
    back.execute(":q").unwrap();
    back.save_session();
    let mut again = fresh();
    again.restore_session();
    again.restore_windows();
    assert_eq!(again.previews().len(), 1);
    assert!(!again.has_a_page_window());
    std::fs::remove_dir_all(&dir).ok();
}

/// **A Markdown file's preview is a tab of its own**: `:preview` asks for it
/// beside the text, a Markdown preview and not a typeset page; on the screen
/// `on` says so, bare and `off` close the tab, `:q` in its window closes only
/// the window; the picker says what it is.
#[test]
fn a_markdown_file_has_a_preview_tab_of_its_own() {
    let (mut ed, dir) = a_markdown_note("tab");
    let main = dir.join("notes.md");
    ed.execute(":preview").unwrap();
    assert_eq!(
        ed.take_preview_request(),
        Some(Preview::Window {
            path: main.clone(),
            syntax: crate::syntax::Syntax::Markdown,
            fallback: true,
            locked: false
        })
    );
    ed.execute(":preview-window").unwrap();
    assert_eq!(
        ed.take_preview_request(),
        Some(Preview::Window {
            path: main.clone(),
            syntax: crate::syntax::Syntax::Markdown,
            fallback: false,
            locked: false
        })
    );
    // The front end opened it.
    let text = ed.live_window();
    let page = ed
        .open_page_window_of(main.clone(), crate::buffer::PreviewKind::Markdown, false)
        .expect("room");
    let id = ed.preview_in(page).unwrap();
    assert_eq!(
        ed.preview_kind_of(id),
        Some(crate::buffer::PreviewKind::Markdown)
    );
    assert_eq!(ed.live_window(), text, "the keys stay in the text");
    assert_eq!(
        ed.buffers[ed.buffer_with(id).unwrap()].display_name(),
        say!("preview.tab", "notes.md")
    );
    ed.execute(":preview on").unwrap();
    assert_eq!(ed.take_preview_request(), None);
    assert_eq!(ed.status(), say!("preview.window-open"));
    // It follows this file's cursor, by line.
    press(&mut ed, "jjjj");
    assert_eq!(ed.page_target(id).map(|t| t.line), Some(4));
    // `:q` in its window closes the window and leaves the tab.
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.page_window_has_the_keys());
    ed.execute(":q").unwrap();
    assert_eq!(ed.previews().len(), 1);
    assert!(!ed.has_a_page_window());
    // `on` shows it again; `off` closes the tab.
    ed.execute(":preview on").unwrap();
    assert!(
        ed.take_preview_request().is_some(),
        "`on` brings up a tab off the screen"
    );
    ed.open_page_window_of(main.clone(), crate::buffer::PreviewKind::Markdown, false)
        .unwrap();
    assert_eq!(ed.previews().len(), 1, "the same tab");
    ed.execute(":preview off").unwrap();
    assert!(ed.previews().is_empty());
    assert_eq!(ed.status(), say!("preview.window-closed"));
    // `:bc` in it closes it too, and the picker says what it is.
    ed.open_page_window_of(main.clone(), crate::buffer::PreviewKind::Markdown, false)
        .unwrap();
    ed.execute(":buffer").unwrap();
    ed.on_key(Key::Down);
    let (name, lines) = ed.picker_preview(10).expect("a preview pane");
    assert_eq!(name, say!("preview.tab", "notes.md"));
    let real = std::fs::canonicalize(&main).unwrap();
    assert_eq!(
        lines,
        vec![say!("preview.picker-note-markdown", real.display())]
    );
    ed.on_key(Key::Esc);
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    ed.execute(":bc").unwrap();
    assert!(ed.previews().is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

/// **Its keys scroll, and `J`, `K` and `5G` are the page reader's**: the
/// scroll keys reach the front end as steps; `:` goes on to the command
/// line; writing writes nothing.
#[test]
fn a_markdown_preview_s_keys_scroll_and_nothing_is_text() {
    let (mut ed, dir) = a_markdown_note("keys");
    let main = dir.join("notes.md");
    ed.open_page_window_of(main.clone(), crate::buffer::PreviewKind::Markdown, false)
        .unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    press(&mut ed, "jk");
    ed.on_key(Key::Ctrl('d'));
    ed.on_key(Key::Ctrl('u'));
    ed.on_key(Key::Ctrl('f'));
    ed.on_key(Key::Ctrl('b'));
    ed.on_key(Key::PageDown);
    ed.on_key(Key::PageUp);
    press(&mut ed, "ggG");
    assert_eq!(
        ed.take_page_steps(),
        vec![
            PageStep::Rows(1),
            PageStep::Rows(-1),
            PageStep::Halves(1),
            PageStep::Halves(-1),
            PageStep::Screens(1),
            PageStep::Screens(-1),
            PageStep::Screens(1),
            PageStep::Screens(-1),
            PageStep::Top,
            PageStep::Bottom,
        ]
    );
    // Nothing here is text: `x`, `i` and `dd` do nothing, and `:w` writes
    // nothing.
    press(&mut ed, "xidd");
    ed.on_key(Key::Esc);
    assert!(ed.page_window_has_the_keys());
    ed.execute(":w").unwrap();
    assert_eq!(ed.status(), say!("preview.nothing-to-write"));
    assert_eq!(
        std::fs::read_to_string(&main).unwrap(),
        "# 筆記\n\n那年冬天。\n\n## 第二節\n\n雪。\n"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A Typst preview and a Markdown one at once**: each a tab of its own
/// kind, each following only its own file; a Typst chapter beside a Markdown
/// file is not the Markdown file's.
#[test]
fn a_typst_preview_and_a_markdown_one_side_by_side() {
    let (mut ed, dir) = a_typst_book("with-md");
    let main = dir.join("main.typ");
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "# 筆記\n").unwrap();
    ed.open_page_window(main.clone()).unwrap();
    ed.execute(&format!(":open {}", notes.display())).unwrap();
    ed.open_page_window(notes.clone()).unwrap();
    let typst = ed.preview_of(&main).unwrap();
    let markdown = ed.preview_of(&notes).unwrap();
    assert_ne!(typst, markdown);
    assert_eq!(
        ed.preview_kind_of(typst),
        Some(crate::buffer::PreviewKind::Typst)
    );
    assert_eq!(
        ed.preview_kind_of(markdown),
        Some(crate::buffer::PreviewKind::Markdown),
        "by its name"
    );
    assert_eq!(ed.page_windows().len(), 2);
    assert!(ed.page_target(markdown).is_some());
    assert!(
        ed.page_target(typst).is_none(),
        "the cursor is in the Markdown file"
    );
    ed.execute(&format!(":open {}", dir.join("two.typ").display()))
        .unwrap();
    assert!(ed.page_target(typst).is_some(), "a chapter of the book");
    assert!(
        ed.page_target(markdown).is_none(),
        "nothing is a chapter of a Markdown file"
    );
    // `off` from the Markdown file closes only its own.
    ed.execute(&format!(":open {}", notes.display())).unwrap();
    ed.execute(":preview off").unwrap();
    assert_eq!(ed.previews().len(), 1);
    assert_eq!(ed.previews()[0].0, typst);
    std::fs::remove_dir_all(&dir).ok();
}

/// **A session keeps a Markdown preview**, by its kind, tab and window
/// alike, and whether it is locked or follows.
#[test]
fn a_session_keeps_a_markdown_preview() {
    let (mut ed, dir) = a_markdown_note("session");
    let main = dir.join("notes.md");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    ed.knows_its_paths(dir.join("config"), data.clone());
    ed.keep_session_in(data.join("sessions"), &dir);
    ed.open_page_window_of(main.clone(), crate::buffer::PreviewKind::Markdown, false)
        .unwrap();
    ed.execute(":preview-lock").unwrap();
    let kept = ed.windows_to_keep();
    assert!(
        kept.contains(&format!(
            "window\t{}\t0\t0\tpreview:markdown",
            main.display()
        )),
        "{kept:?}"
    );
    ed.save_session();
    let mut back = Editor::new();
    back.knows_its_paths(dir.join("config"), data.clone());
    back.keep_session_in(data.join("sessions"), &dir);
    assert_eq!(back.restore_session(), 1);
    back.restore_windows();
    assert_eq!(back.previews().len(), 1);
    let id = back.previews()[0].0;
    assert_eq!(
        back.preview_kind_of(id),
        Some(crate::buffer::PreviewKind::Markdown)
    );
    assert!(back.preview_is_locked(id), "locked still");
    assert!(back.has_a_page_window());
    // Following again, it is kept following.
    back.execute(":preview-lock off").unwrap();
    back.save_session();
    let mut again = Editor::new();
    again.knows_its_paths(dir.join("config"), data.clone());
    again.keep_session_in(data.join("sessions"), &dir);
    again.restore_session();
    assert!(!again.preview_is_locked(again.previews()[0].0));
    std::fs::remove_dir_all(&dir).ok();
}

/// **The text a Markdown preview renders** is the open buffer's, unsaved
/// edits and all, with a revision that moves with each edit.
#[test]
fn a_markdown_preview_reads_the_open_buffer() {
    let (mut ed, dir) = a_markdown_note("text");
    let main = dir.join("notes.md");
    let (_, before, _) = ed.text_of(&main).unwrap();
    press(&mut ed, "ggA改");
    ed.on_key(Key::Esc);
    let (_, after, text) = ed.text_of(&main).unwrap();
    assert_ne!(before, after);
    assert!(text.starts_with("# 筆記改"), "{text}");
    assert_eq!(ed.revision_of(&main).map(|r| r.1), Some(after));
    assert!(ed.text_of(&dir.join("other.md")).is_none());
    std::fs::remove_dir_all(&dir).ok();
}

/// **Esc in a preview asks the system's input method aside again**, as
/// Esc in Normal mode in the text does.
#[test]
fn esc_in_a_preview_asks_the_system_input_method_aside() {
    let (mut ed, dir) = a_markdown_note("esc-ime");
    let main = dir.join("notes.md");
    let page = ed
        .open_page_window_of(main, crate::buffer::PreviewKind::Markdown, false)
        .expect("room");
    ed.focus_window(page);
    assert_eq!(ed.live_window(), page);
    let _ = ed.take_say_it_again();
    ed.on_key(Key::Esc);
    assert!(ed.take_say_it_again(), "Esc in the preview says it again");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A preview with the keys has no text to refer from**: nothing goes in
/// and nothing opens.
#[test]
fn a_preview_refuses_chosen_pictures_and_opens_nothing() {
    let dir = chosen_fixture("preview", &["doc.md", "p.png", "other.md"]);
    let mut ed = Editor::new();
    ed.open_file(dir.join("doc.md")).unwrap();
    ed.open_page_window(dir.join("doc.md")).unwrap();
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.page_window_has_the_keys());
    let before = ed.buffers.len();
    ed.open_chosen(&format!(
        "{}\n{}\n",
        dir.join("p.png").display(),
        dir.join("other.md").display()
    ));
    assert_eq!(ed.buffers.len(), before, "other.md is not opened");
    assert!(ed.buffers.iter().all(|b| b.text() != "![](p.png)a\n"));
    assert_eq!(ed.status(), say!("shell.chosen-pictures-in-preview"));
    std::fs::remove_dir_all(&dir).ok();
}

/// **The wheel over a preview moves that preview or nothing**: with the
/// keys in it, the rows go to its page as its own scroll keys send them;
/// without, the text window with the keys does not scroll in its place.
#[test]
fn the_wheel_over_a_preview_never_scrolls_the_text_instead() {
    let (mut ed, dir) = a_typst_book("wheel");
    let main = dir.join("main.typ");
    let page = ed.open_page_window(main).expect("room enough");
    assert!(!ed.page_window_has_the_keys());
    let head = ed.sel.head();
    ed.scroll_window(page, 3, false, None);
    assert_eq!(ed.sel.head(), head, "the text with the keys stays");
    assert!(
        ed.take_page_steps().is_empty(),
        "a preview without the keys is not moved"
    );
    ed.on_key(Key::Ctrl('w'));
    ed.on_key(Key::Char('w'));
    assert!(ed.page_window_has_the_keys());
    ed.scroll_window(page, 3, false, None);
    ed.scroll_window(page, 2, true, None);
    assert_eq!(
        ed.take_page_steps(),
        vec![PageStep::Rows(3), PageStep::Rows(-2)],
        "the preview with the keys takes the rows"
    );
}

/// **vim's twin of `jump_view_left` follows the reader into a page window
/// too**: an import from Neovim writes `C-h = "vim_jump_view_left"`, and
/// that line leaves the preview's window as `jump_view_left` does.
#[test]
fn vims_window_twin_bound_by_the_reader_leaves_a_page_window() {
    let (mut ed, dir) = a_typst_book("reader-vim-keys");
    let main = dir.join("main.typ");
    let text = ed.live_window();
    let page = ed.open_page_window(main.clone()).unwrap();
    ed.set_key_aliases(key_lines(&[("C-h", "vim_jump_view_left")]));
    press(&mut ed, " ww");
    assert_eq!(ed.live_window(), page);
    ed.on_key(Key::Ctrl('h'));
    assert_eq!(ed.live_window(), text);
    let _ = std::fs::remove_dir_all(&dir);
}
