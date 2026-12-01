//! **`ye -` and `ye --pager` read what is piped in.**
//!
//! `-` opens standard input as one nameless buffer; `--pager` shows it
//! read-only with the input's colours and overstrikes taken out, and hands it
//! on unchanged when its own output is not a terminal. A standard input that
//! is a terminal is refused; that decision is tested beside it, in
//! `pager.rs`, since a test cannot hand the binary a terminal.
//!
//! Driven through the real binary, like [`shot_ansi`](../shot_ansi.rs).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A scratch home and working directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("yumete-pager-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home")).expect("a scratch directory");
    dir
}

/// Run the binary in `dir` with `args`, `input` on standard input.
fn run(dir: &Path, args: &[&str], input: &[u8]) -> Output {
    let home = dir.join("home");
    let mut child = Command::new(env!("CARGO_BIN_EXE_yumete"))
        .args(args)
        .current_dir(dir)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_STATE_HOME", home.join("state"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary runs");
    // A binary that reads none of it (files named, a refusal) may be gone
    // before it is written, and that is no failure of the test.
    let _ = child.stdin.take().expect("a pipe").write_all(input);
    child.wait_with_output().expect("the binary finishes")
}

#[test]
fn the_pager_shows_piped_text_without_its_colours_or_overstrikes() {
    let dir = scratch("strip");
    let out = run(&dir, &["--pager", "--lang=en", "--shot=60x8"], b"a\x1b[31mred\x1b[0m b\x08b\nplain row\n");
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(frame.contains("ared b"), "{frame}");
    assert!(frame.contains("plain row"), "{frame}");
    assert!(!frame.contains('\x1b') && !frame.contains('\x08'), "{frame:?}");
    assert!(frame.contains("read-only"), "locked: {frame}");
    assert!(frame.contains("q quits"), "the hint: {frame}");
}

#[test]
fn the_pager_hands_the_input_on_unchanged_when_not_writing_to_a_terminal() {
    let dir = scratch("pass");
    let input = b"a\x1b[1mbold\x1b[0m and b\x08b\nsecond\n";
    let out = run(&dir, &["--pager"], input);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stdout, input);

    std::fs::write(dir.join("note.txt"), "a file\x1b[0m as it is\n").expect("a file");
    let out = run(&dir, &["--pager", "note.txt"], b"");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stdout, b"a file\x1b[0m as it is\n");
}

#[test]
fn the_pager_opens_the_files_named_read_only() {
    let dir = scratch("files");
    std::fs::write(dir.join("note.txt"), "words in a file\n").expect("a file");
    let out = run(&dir, &["--pager", "--lang=en", "--shot=60x6", "note.txt"], b"ignored\n");
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(frame.contains("words in a file"), "{frame}");
    assert!(!frame.contains("ignored"), "the files win over the pipe: {frame}");
    assert!(frame.contains("note.txt") && frame.contains("read-only"), "{frame}");
}

#[test]
fn a_dash_opens_standard_input_as_a_changed_nameless_buffer() {
    let dir = scratch("dash");
    let out = run(&dir, &["-", "--lang=en", "--shot=60x6"], b"some piped words\n");
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(frame.contains("some piped words"), "{frame}");
    assert!(frame.contains("[scratch] [+]"), "nameless and changed: {frame}");
    assert!(!frame.contains("read-only"), "{frame}");
}

#[test]
fn a_dash_takes_no_files_and_neither_takes_a_search() {
    let dir = scratch("refused");
    std::fs::write(dir.join("note.txt"), "x\n").expect("a file");
    for args in [&["-", "note.txt"][..], &["--pager", "--grep", "x"], &["-", "--export", "html"]] {
        let out = run(&dir, args, b"");
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`-R` is `--readonly`**, as in vim: `ye -R -` opens standard input
/// locked and not changed, so `:q` leaves without asking, as `vim -R -` does.
#[test]
fn dash_capital_r_opens_standard_input_read_only_and_unchanged() {
    let dir = scratch("readonly-dash");
    let out = run(&dir, &["-R", "-", "--lang=en", "--shot=60x6"], b"some piped words\n");
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(frame.contains("some piped words"), "{frame}");
    assert!(frame.contains("read-only"), "locked: {frame}");
    assert!(!frame.contains("[+]"), "not changed: {frame}");
}

#[test]
fn dash_capital_r_opens_the_files_named_read_only() {
    let dir = scratch("readonly-files");
    std::fs::write(dir.join("note.txt"), "words in a file\n").expect("a file");
    let out = run(&dir, &["-R", "--lang=en", "--shot=60x6", "note.txt"], b"");
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(frame.contains("words in a file"), "{frame}");
    assert!(frame.contains("note.txt") && frame.contains("read-only"), "{frame}");
}
