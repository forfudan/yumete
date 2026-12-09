//! The two hints an unbound key may give, each said once per installation:
//! a symbol Option typed on macOS, and an input method's text in Normal mode.

use super::*;
use crate::editor::key_sources::OPTION_LAYER;
use crate::editor::{KeySources, OptionSetting};

const SETTING: &str = "macos-option-as-alt = true";

/// A data directory of its own for each test, empty.
fn data_dir(name: &str) -> std::path::PathBuf {
    let dir = tmp().join(format!("yumete-key-hints-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// An editor on a short text, keeping its records in `dir`, with both hints
/// possible: a terminal whose setting is known, and an input method in front
/// that `[ime] others` would switch aside.
fn hinting(dir: &std::path::Path) -> Editor {
    let mut ed = typed("那年冬天。\n");
    ed.knows_its_paths(dir.join("config.toml"), dir.to_path_buf());
    ed.knows_the_key_sources(KeySources {
        option_layer: Some(OptionSetting::Named {
            terminal: "Ghostty",
            setting: SETTING,
        }),
        other_ime: Some(|| true),
    });
    ed
}

fn hinted_option(ed: &Editor, c: char) -> bool {
    ed.status().contains(SETTING) && ed.status().contains(c)
}

fn hinted_ime(ed: &Editor) -> bool {
    ed.status().contains("[ime] others")
}

/// **Every symbol of the Option layer whose key has an `A-` binding hints
/// once, and never again**, not even in a fresh editor on the same data
/// directory; one whose key has none says nothing.
#[test]
fn an_option_symbol_hints_once_ever() {
    let mut hinted = 0;
    for &(c, key) in OPTION_LAYER {
        let dir = data_dir("option-each");
        let mut ed = hinting(&dir);
        let bound = ed.binds_alt(key);
        ed.on_key(Key::Char(c));
        assert_eq!(
            ed.current_buffer().text(),
            "那年冬天。\n",
            "{c} is no command"
        );
        assert_eq!(
            hinted_option(&ed, c),
            bound,
            "{c} (A-{key}): {}",
            ed.status()
        );
        if !bound {
            continue;
        }
        hinted += 1;
        ed.on_key(Key::Char('l'));
        ed.on_key(Key::Char(c));
        assert!(ed.status().is_empty(), "{c} again: {}", ed.status());
        let mut ed = hinting(&dir);
        ed.on_key(Key::Char(c));
        assert!(ed.status().is_empty(), "{c} next time: {}", ed.status());
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(hinted > 10, "helix binds many A- keys: {hinted}");
}

/// The terminal not known, the hint points to the manual and names no
/// setting.
#[test]
fn an_unknown_terminal_gets_the_general_hint() {
    let dir = data_dir("option-unknown");
    let mut ed = hinting(&dir);
    ed.knows_the_key_sources(KeySources {
        option_layer: Some(OptionSetting::Unknown),
        other_ime: None,
    });
    ed.on_key(Key::Char('π'));
    assert!(
        ed.status().contains('π') && ed.status().contains("Keymap"),
        "{}",
        ed.status()
    );
    assert!(!ed.status().contains(SETTING));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A symbol the reader bound runs the binding and says nothing.
#[test]
fn a_symbol_the_reader_bound_does_not_hint() {
    let dir = data_dir("option-bound");
    let mut ed = hinting(&dir);
    let mut normal: HashMap<String, Vec<String>> = HashMap::new();
    normal.insert("π".into(), vec!["move_char_right".into()]);
    ed.set_keymap_aliases(
        yumete_cjk::KeyPreset::Helix,
        normal,
        HashMap::new(),
        HashMap::new(),
    );
    ed.on_key(Key::Char('π'));
    assert_eq!(ed.cursor(), 1, "the binding ran");
    assert!(!hinted_option(&ed, 'π'), "{}", ed.status());
    assert!(!dir.join("option-key-said").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Typed where it is text, or where a key waits for a character, a symbol
/// is that text or that character, and nothing is said or recorded.
#[test]
fn a_symbol_typed_as_text_or_as_an_answer_does_not_hint() {
    let dir = data_dir("option-quiet");
    for keys in ["i", "f", "t", "r", "m", "\""] {
        let mut ed = hinting(&dir);
        press(&mut ed, keys);
        ed.on_key(Key::Char('π'));
        assert!(!hinted_option(&ed, 'π'), "after {keys}: {}", ed.status());
        assert!(!dir.join("option-key-said").exists(), "after {keys}");
    }
    let mut ed = hinting(&dir);
    press(&mut ed, "i");
    ed.on_key(Key::Char('π'));
    assert!(
        ed.current_buffer().text().starts_with('π'),
        "Insert types it"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Select mode is Normal mode extending: it hints the same.
#[test]
fn a_symbol_in_select_mode_hints() {
    let dir = data_dir("option-select");
    let mut ed = hinting(&dir);
    press(&mut ed, "v");
    ed.on_key(Key::Char('π'));
    assert!(hinted_option(&ed, 'π'), "{}", ed.status());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **An input method's text in Normal mode hints once ever**, the whole of
/// what it committed in one sentence.
#[test]
fn an_input_methods_text_hints_once_ever() {
    let dir = data_dir("ime-once");
    let mut ed = hinting(&dir);
    for c in "你好".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(
        hinted_ime(&ed) && ed.status().contains("你好"),
        "{}",
        ed.status()
    );
    assert_eq!(ed.current_buffer().text(), "那年冬天。\n");
    ed.on_key(Key::Char('l'));
    assert!(ed.status().is_empty(), "the next key ends it");
    for c in ["か", "한"] {
        ed.on_key(Key::Char(c.chars().next().unwrap()));
        assert!(ed.status().is_empty(), "{c} again: {}", ed.status());
    }
    let mut ed = hinting(&dir);
    ed.on_key(Key::Char('字'));
    assert!(ed.status().is_empty(), "next time: {}", ed.status());
    let _ = std::fs::remove_dir_all(&dir);

    // Kana and hangul are an input method's too.
    for c in ['か', 'カ', '한'] {
        let dir = data_dir("ime-kana");
        let mut ed = hinting(&dir);
        ed.on_key(Key::Char(c));
        assert!(hinted_ime(&ed), "{c}: {}", ed.status());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Not said where `[ime] others` is on or cannot help (over SSH, Windows:
/// the front end gives no `other_ime`), nor when 宇浩 is the input method
/// in front, nor for a paste, nor with nowhere to record it.
#[test]
fn an_input_methods_text_hints_only_where_it_helps() {
    let dir = data_dir("ime-quiet");
    let mut ed = hinting(&dir);
    ed.knows_the_key_sources(KeySources {
        option_layer: None,
        other_ime: None,
    });
    ed.on_key(Key::Char('字'));
    assert!(!hinted_ime(&ed), "others on: {}", ed.status());

    let mut ed = hinting(&dir);
    ed.knows_the_key_sources(KeySources {
        option_layer: None,
        other_ime: Some(|| false),
    });
    ed.on_key(Key::Char('字'));
    assert!(!hinted_ime(&ed), "宇浩 in front: {}", ed.status());

    let mut ed = hinting(&dir);
    ed.paste_text("你好");
    assert!(!hinted_ime(&ed), "a paste: {}", ed.status());

    let mut ed = hinting(&dir);
    ed.set_remembering(false);
    ed.on_key(Key::Char('字'));
    assert!(!hinted_ime(&ed), "--private: {}", ed.status());
    assert!(!dir.join("other-ime-said").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **The two records are apart**: hearing one hint leaves the other to be
/// said, whichever comes first.
#[test]
fn the_two_hints_are_recorded_apart() {
    let dir = data_dir("apart");
    let mut ed = hinting(&dir);
    ed.on_key(Key::Char('字'));
    assert!(hinted_ime(&ed));
    ed.on_key(Key::Char('π'));
    assert!(hinted_option(&ed, 'π'), "{}", ed.status());
    let _ = std::fs::remove_dir_all(&dir);

    let dir = data_dir("apart-other-way");
    let mut ed = hinting(&dir);
    ed.on_key(Key::Char('π'));
    assert!(hinted_option(&ed, 'π'));
    let mut ed = hinting(&dir);
    ed.on_key(Key::Char('字'));
    assert!(hinted_ime(&ed), "{}", ed.status());
    let _ = std::fs::remove_dir_all(&dir);
}
