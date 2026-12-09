//! New-file templates: a file opened by a name the disk does not have yet
//! starts from `new.<ext>`, and `:template` puts one in at the caret.

use super::*;

/// A folder of its own with a project in it (`book/`, with `.yumete/`) and
/// a user config folder (`config/`), and an editor working in the book
/// and told where the global `config.toml` is.
fn template_place(name: &str) -> (std::path::PathBuf, Editor) {
    let dir = tmp().join(format!("yumete-tpl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("book/.yumete/templates")).unwrap();
    std::fs::create_dir_all(dir.join("config/templates")).unwrap();
    let mut ed = Editor::new();
    assert!(ed.set_working_dir(&dir.join("book")));
    ed.set_config_file(dir.join("config/config.toml"));
    (dir, ed)
}

fn user_template(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join("config/templates").join(name), text).unwrap();
}

fn project_template(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join("book/.yumete/templates").join(name), text).unwrap();
}

/// **A file opened by a name the disk does not have yet starts from
/// `new.<ext>`**, filled, with the caret at `{{cursor}}`, clean, and
/// nothing on disk until `:w`.
#[test]
fn a_missing_file_starts_from_its_template_and_stays_clean() {
    let (dir, mut ed) = template_place("fill");
    user_template(
        &dir,
        "new.md",
        "# {{title}}\n\n{{cursor}}\n\n<!-- {{date}} {{time}} -->\n",
    );
    let path = dir.join("book/第三章 夜雨.md");
    ed.execute(&format!(":open {}", path.display())).unwrap();
    let text = ed.current_buffer().text();
    assert!(text.starts_with("# 第三章 夜雨\n\n\n\n<!-- "), "{text:?}");
    let stamp = text
        .trim_end()
        .trim_start_matches("# 第三章 夜雨\n\n\n\n<!-- ");
    let stamp = stamp.trim_end_matches(" -->");
    assert_eq!(stamp.len(), "2026-12-09 12:34".len(), "{stamp:?}");
    assert!(crate::dates::reads(&stamp[..10]), "{stamp:?}");
    assert_eq!(ed.cursor(), "# 第三章 夜雨\n\n".chars().count());
    assert!(
        !ed.current_buffer().is_modified(),
        "a template is no change"
    );
    assert!(!path.exists(), "nothing is written before :w");
    // `u` has nothing to take back.
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), text);
    ed.execute(":w").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);

    // Another extension has no template, and gets nothing.
    ed.execute(&format!(":open {}", dir.join("book/notes.txt").display()))
        .unwrap();
    assert_eq!(ed.current_buffer().text(), "");
    // No `{{cursor}}`: the caret at the top.
    user_template(&dir, "new.typ", "= {{title}}\n\nnight-rain\n");
    ed.execute(&format!(
        ":open {}",
        dir.join("book/night-rain.typ").display()
    ))
    .unwrap();
    assert_eq!(ed.current_buffer().text(), "= night-rain\n\nnight-rain\n");
    assert_eq!(ed.cursor(), 0);
    std::fs::remove_dir_all(&dir).ok();
}

/// **Only a name the disk does not have**: an existing empty file, a
/// nameless buffer and input piped in all start empty.
#[test]
fn an_empty_file_a_nameless_buffer_and_a_pipe_get_no_template() {
    let (dir, mut ed) = template_place("none");
    user_template(&dir, "new.md", "# {{title}}\n");
    let empty = dir.join("book/empty.md");
    std::fs::write(&empty, "").unwrap();
    ed.open_file(&empty).unwrap();
    assert_eq!(ed.current_buffer().text(), "");
    ed.execute(":new").unwrap();
    assert!(ed.current_buffer().path().is_none());
    assert_eq!(ed.current_buffer().text(), "");
    ed.open_piped("");
    assert_eq!(ed.current_buffer().text(), "");
    // Text given for a file is the file's, with no template under it.
    let given = dir.join("book/given.md");
    ed.open_unsaved(&given, "given text\n").unwrap();
    assert_eq!(ed.current_buffer().text(), "given text\n");
    assert!(ed.current_buffer().is_the_file(&ropey::Rope::new()));
    std::fs::remove_dir_all(&dir).ok();
}

/// **A draft brought back is never filled over**: the missing file a crash
/// left a copy of opens as itself, and the copy is offered.
#[test]
fn a_draft_of_a_file_never_written_is_not_filled_over() {
    let (dir, mut ed) = template_place("draft");
    let drafts = dir.join("drafts");
    std::fs::create_dir_all(&drafts).unwrap();
    let path = dir.join("book/unwritten.md");
    ed.keep_drafts_in(drafts.clone());
    ed.set_autosave(true);
    ed.open_file(&path).unwrap();
    press(&mut ed, "i");
    for c in "A line never saved.".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Esc);
    ed.autosave_tick();
    let copy = ed
        .current_buffer()
        .recovery_copy()
        .map(Path::to_path_buf)
        .expect("a copy was written");
    let name = copy.file_name().unwrap().to_string_lossy().into_owned();
    let crashed = drafts.join(name.replace(&format!(".{}.", std::process::id()), ".999993."));
    std::fs::rename(&copy, &crashed).unwrap();
    drop(ed);

    user_template(&dir, "new.md", "# {{title}}\n");
    let mut next = Editor::new();
    assert!(next.set_working_dir(&dir.join("book")));
    next.set_config_file(dir.join("config/config.toml"));
    next.keep_drafts_in(drafts.clone());
    next.open_file(&path).unwrap();
    assert_eq!(next.current_buffer().text(), "");
    assert!(next.current_buffer().draft_wants_asking());
    std::fs::remove_dir_all(&dir).ok();
}

/// **The project's template comes before the user's of the same name.**
#[test]
fn a_project_template_comes_before_the_users() {
    let (dir, mut ed) = template_place("project");
    user_template(&dir, "new.md", "user\n");
    project_template(&dir, "new.md", "project\n");
    ed.open_file(dir.join("book/a.md")).unwrap();
    assert_eq!(ed.current_buffer().text(), "project\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:template name` puts it in at the caret** as one step `u` takes
/// back, the caret at `{{cursor}}` or past what went in; a bare name takes
/// the buffer's kind first, and a name no template has says where they are
/// kept.
#[test]
fn template_command_puts_a_template_in_at_the_caret() {
    let (dir, mut ed) = template_place("insert");
    user_template(&dir, "letter.md", "Dear {{cursor}},\n");
    user_template(&dir, "sign.md", "-- {{title}}\n");
    user_template(&dir, "sign.typ", "// {{title}}\n");
    let path = dir.join("book/夜雨.md");
    std::fs::write(&path, "first\nlast\n").unwrap();
    ed.open_file(&path).unwrap();
    press(&mut ed, "j");
    ed.execute(":template letter").unwrap();
    assert_eq!(ed.current_buffer().text(), "first\nDear ,\nlast\n");
    assert_eq!(ed.cursor(), "first\nDear ".chars().count());
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "first\nlast\n", "one step");

    press(&mut ed, "gg");
    ed.execute(":template sign").unwrap();
    assert_eq!(ed.current_buffer().text(), "-- 夜雨\nfirst\nlast\n");
    assert_eq!(
        ed.cursor(),
        "-- 夜雨\n".chars().count(),
        "past what went in"
    );

    ed.execute(":template nothing-here").unwrap();
    assert_eq!(
        ed.status(),
        say!(
            "template.unknown",
            "nothing-here",
            format!(
                "{}, {}",
                dir.join("book/.yumete/templates").display(),
                dir.join("config/templates").display()
            )
        )
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A selection is replaced**, and a nameless buffer's `{{title}}` is
/// empty.
#[test]
fn template_command_replaces_the_selection() {
    let (dir, mut ed) = template_place("selection");
    user_template(&dir, "t.md", "[{{title}}]");
    ed.execute(":new").unwrap();
    press(&mut ed, "iabc def");
    ed.on_key(Key::Esc);
    press(&mut ed, "0vee");
    assert!(ed.has_selection());
    ed.execute(":template t.md").unwrap();
    assert_eq!(ed.current_buffer().text(), "[]");
    std::fs::remove_dir_all(&dir).ok();
}

/// **Bare `:template` opens a picker** of them all, a project's marked;
/// Enter puts the highlighted one in. With none, it says where they go.
#[test]
fn bare_template_opens_a_picker() {
    let (dir, mut ed) = template_place("picker");
    ed.execute(":template").unwrap();
    assert!(ed.picker().is_none());
    assert!(ed.status().contains("templates"), "{}", ed.status());

    user_template(&dir, "letter.md", "Dear reader,\n");
    project_template(&dir, "scene.md", "## scene\n");
    ed.execute(":template").unwrap();
    let picker = ed.picker().expect("a picker");
    let rows: Vec<(String, String)> = picker
        .items()
        .iter()
        .map(|i| (i.label().to_string(), i.blurb().to_string()))
        .collect();
    assert_eq!(
        rows,
        [
            ("scene.md".to_string(), say!("template.project-mark")),
            ("letter.md".to_string(), String::new()),
        ]
    );
    for c in "lett".chars() {
        ed.on_key(Key::Char(c));
    }
    ed.on_key(Key::Enter);
    assert!(ed.picker().is_none());
    assert_eq!(ed.current_buffer().text(), "Dear reader,\n");
    std::fs::remove_dir_all(&dir).ok();
}

/// **A CRLF template goes into an LF file with LF**, and an LF one into a
/// CRLF file with CRLF.
#[test]
fn a_template_takes_the_files_line_ending() {
    let (dir, mut ed) = template_place("crlf");
    user_template(&dir, "two.md", "one\r\ntwo\r\n");
    user_template(&dir, "lf.md", "one\ntwo\n");
    let lf = dir.join("book/lf.md");
    std::fs::write(&lf, "x\n").unwrap();
    ed.open_file(&lf).unwrap();
    ed.execute(":template two").unwrap();
    assert_eq!(ed.current_buffer().text(), "one\ntwo\nx\n");
    let crlf = dir.join("book/crlf.md");
    std::fs::write(&crlf, "x\r\n").unwrap();
    ed.open_file(&crlf).unwrap();
    ed.execute(":template lf").unwrap();
    assert_eq!(ed.current_buffer().text(), "one\r\ntwo\r\nx\r\n");
    std::fs::remove_dir_all(&dir).ok();
}
