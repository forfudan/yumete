//! **`ye 檔:12:5` and `ye +12 檔` open there** (#1121).
//!
//! The shape `ye --grep`, grep and compilers print a place in, and vim's
//! `+12`. Driven through the real binary, like
//! [`help_crib`](crate::help_crib): the status line of one `--shot` frame
//! says where the cursor stands.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A folder of its own, with a short chapter in it.
fn a_book(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("yumete-open-at-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    std::fs::write(dir.join("a.md"), "one\ntwo 二三四\nthree\n").expect("a file");
    dir
}

/// Run the binary on `args`; its exit code, and the status line of the frame.
fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_yumete"))
        .args(["--private", "--lang=en", "--shot=60x6"])
        .args(args)
        .output()
        .expect("the binary runs");
    let frame = String::from_utf8_lossy(&out.stdout);
    let status = frame
        .lines()
        .find(|l| l.contains(" NOR "))
        .unwrap_or_default()
        .to_string();
    (
        out.status.code().unwrap_or(-1),
        status,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn at(path: &Path, suffix: &str) -> String {
    format!("{}{suffix}", path.display())
}

#[test]
fn a_path_with_a_line_and_a_column_opens_there() {
    let dir = a_book("line-col");
    let file = dir.join("a.md");
    let (_, status, _) = run(&[&at(&file, ":3")]);
    assert!(status.contains("Ln 3, Col 1"), "{status}");
    // The column counts characters, as `ye --grep` prints it: the sixth of
    // `two 二三四` is 三.
    let (_, status, _) = run(&[&at(&file, ":2:6")]);
    assert!(status.contains("Ln 2,"), "{status}");
    assert!(status.contains("U+4E09"), "{status}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_whose_name_ends_in_a_number_opens_as_itself() {
    let dir = a_book("literal");
    let odd = dir.join("b.md:2");
    std::fs::write(&odd, "x\ny\n").expect("a file named with a colon");
    let (_, status, _) = run(&[&odd.display().to_string()]);
    assert!(
        status.contains("b.md:2"),
        "the whole name is the file: {status}"
    );
    assert!(status.contains("Ln 1,"), "{status}");
    // A place on a file that is not there is part of a new file's name.
    let (_, status, _) = run(&[&at(&dir.join("new.md"), ":2")]);
    assert!(status.contains("new.md:2"), "{status}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vims_plus_line_opens_the_file_after_it_or_before_it_there() {
    let dir = a_book("plus");
    let file = dir.join("a.md").display().to_string();
    let (_, status, _) = run(&["+3", &file]);
    assert!(status.contains("Ln 3,"), "{status}");
    let (_, status, _) = run(&[&file, "+2"]);
    assert!(status.contains("Ln 2,"), "{status}");
    // A bare `+` is the last line, as in vim.
    let (_, status, _) = run(&["+", &file]);
    assert!(status.contains("Ln 3,"), "{status}");
    // With no file it names nothing, and says so.
    let (code, _, said) = run(&["+2"]);
    assert_eq!(code, 2, "{said}");
    assert!(said.contains("+2 is a line in a file"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}
