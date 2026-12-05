//! **A command that reads words aloud works in a `--shot`** (#1073).
//!
//! A shot puts off loading the input method, so the readings `:check-typo`,
//! `:ruby-auto` and the meter ask for are read when one of them asks. A
//! picture of any of the three is otherwise a picture of 「the tables are not
//! installed」 on a machine that has them.
//!
//! Driven through the real binary, like [`shot_drafts`](crate::shot_drafts),
//! with a home of its own so only the tables the binary carries are found.
//! Skipped, with a note, when the binary was built without them.

use std::process::Command;

fn shot(path: &std::path::Path, home: &std::path::Path, keys: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_yumete"))
        .arg(path)
        .arg("--lang=en")
        .arg("--shot=88x12")
        .arg(format!("--keys={keys}"))
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .output()
        .expect("the binary to run");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn check_typo_and_ruby_auto_read_in_a_shot() {
    if !yumete_tables::has("data/chaifen.ydiv") || !yumete_tables::has("data/pinyin.yflb") {
        eprintln!("skipping: this build carries no 拆分表 or 讀音表");
        return;
    }
    let dir = std::env::temp_dir().join(format!("yumete-shot-readings-{}", std::process::id()));
    let home = dir.join("home");
    std::fs::create_dir_all(&home).expect("a directory");
    let slip = dir.join("slip.md");
    std::fs::write(&slip, "要再接再勵把活做好。\n").expect("a file to open");
    let checked = shot(&slip, &home, ":check-typo\\n");
    assert!(checked.contains("1 possible homophone slip"), "{checked}");
    assert!(!checked.contains("not loaded"), "{checked}");

    let read = dir.join("read.md");
    std::fs::write(&read, "行人\n").expect("a file to open");
    let ruby = shot(&read, &home, ":ruby-auto\\n");
    assert!(ruby.contains("<rt>xíng</rt>"), "{ruby}");
    let _ = std::fs::remove_dir_all(&dir);
}
