//! **`ye -` and `ye --pager` read what is piped in.**
//!
//! `-` opens standard input as one nameless buffer; `--pager` shows it
//! read-only in the input's own colours and overstrikes, and hands it
//! on unchanged when its own output is not a terminal. A standard input that
//! is a terminal is refused; that decision is tested beside it, in
//! `pager.rs`, since a test cannot hand the binary a terminal.
//!
//! Driven through the real binary, like [`shot_ansi`](crate::shot_ansi).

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
fn the_pager_shows_piped_text_without_its_escapes_or_overstrikes() {
    let dir = scratch("strip");
    let out = run(
        &dir,
        &["--pager", "--lang=en", "--shot=60x8"],
        b"a\x1b[31mred\x1b[0m b\x08b\nplain row\n",
    );
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(frame.contains("ared b"), "{frame}");
    assert!(frame.contains("plain row"), "{frame}");
    assert!(
        !frame.contains('\x1b') && !frame.contains('\x08'),
        "{frame:?}"
    );
    assert!(frame.contains("read-only"), "locked: {frame}");
    assert!(frame.contains("q quits"), "the hint: {frame}");
}

/// The input's colours are drawn: a basic colour as the terminal's own
/// palette entry (`31`, not an RGB of yumete's), 256 colours and man's bold
/// as they were set, and text after a reset in the page's own ink.
#[test]
fn the_pager_draws_the_input_colours() {
    let dir = scratch("colours");
    let input = "plain \x1b[31mred words\x1b[0m after\nb\x08bo\x08ol\x08ld \x1b[1;38;5;208m橙色\x1b[0m end\n";
    let args = ["--pager", "--lang=en", "--shot=60x6", "--ansi"];
    let out = run(&dir, &args, input.as_bytes());
    let plain = run(&dir, &args, b"plain red words after\n");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(
        frame.contains("\x1b[0;31mred words\x1b["),
        "red, in the terminal's red: {frame:?}"
    );
    assert!(
        frame.contains("\x1b[0;1;38;5;208m橙色\x1b["),
        "256 colours and bold: {frame:?}"
    );
    // `b\bbo\bol\bl` is bold, the `d` after it is not.
    let bold = frame
        .find("mbol\x1b[")
        .map(|at| &frame[frame[..at].rfind('\x1b').unwrap_or(0)..at]);
    assert!(
        bold.is_some_and(|sgr| sgr.starts_with("\x1b[0;1;")),
        "man's bold: {frame:?}"
    );
    assert!(
        !frame.contains("31m after"),
        "a reset ends the red: {frame:?}"
    );
    // The same words with no colour in them are drawn in yumete's alone.
    let plain = String::from_utf8_lossy(&plain.stdout);
    assert!(!plain.contains("[0;31m"), "{plain:?}");
}

/// A picture of a pager is of the whole input, however slowly it comes: a
/// screen opens on what has arrived, a shot waits for the end.
#[cfg(unix)]
#[test]
fn a_shot_of_the_pager_waits_for_a_slow_input() {
    let dir = scratch("slow");
    let home = dir.join("home");
    let mut writer = Command::new("sh")
        .args(["-c", "echo first words; sleep 0.4; echo second words"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("sh runs");
    let out = Command::new(env!("CARGO_BIN_EXE_yumete"))
        .args(["--pager", "--lang=en", "--shot=60x6"])
        .current_dir(&dir)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_STATE_HOME", home.join("state"))
        .stdin(writer.stdout.take().expect("a pipe"))
        .output()
        .expect("the binary runs");
    let _ = writer.wait();
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        frame.contains("first words") && frame.contains("second words"),
        "{frame}"
    );
}

#[test]
fn the_pager_hands_the_input_on_unchanged_when_not_writing_to_a_terminal() {
    let dir = scratch("pass");
    let input = b"a\x1b[1mbold\x1b[0m and b\x08b\nsecond\n";
    let out = run(&dir, &["--pager"], input);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, input);

    std::fs::write(dir.join("note.txt"), "a file\x1b[0m as it is\n").expect("a file");
    let out = run(&dir, &["--pager", "note.txt"], b"");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"a file\x1b[0m as it is\n");
}

#[test]
fn the_pager_opens_the_files_named_read_only() {
    let dir = scratch("files");
    std::fs::write(dir.join("note.txt"), "words in a file\n").expect("a file");
    let out = run(
        &dir,
        &["--pager", "--lang=en", "--shot=60x6", "note.txt"],
        b"ignored\n",
    );
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(frame.contains("words in a file"), "{frame}");
    assert!(
        !frame.contains("ignored"),
        "the files win over the pipe: {frame}"
    );
    assert!(
        frame.contains("note.txt") && frame.contains("read-only"),
        "{frame}"
    );
}

#[test]
fn a_dash_opens_standard_input_as_a_changed_nameless_buffer() {
    let dir = scratch("dash");
    let out = run(
        &dir,
        &["-", "--lang=en", "--shot=60x6"],
        b"some piped words\n",
    );
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(frame.contains("some piped words"), "{frame}");
    assert!(
        frame.contains("[scratch] [+]"),
        "nameless and changed: {frame}"
    );
    assert!(!frame.contains("read-only"), "{frame}");
}

#[test]
fn a_dash_takes_no_files_and_neither_takes_a_search() {
    let dir = scratch("refused");
    std::fs::write(dir.join("note.txt"), "x\n").expect("a file");
    for args in [
        &["-", "note.txt"][..],
        &["--pager", "--grep", "x"],
        &["-", "--export", "html"],
    ] {
        let out = run(&dir, args, b"");
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`-R` is `--readonly`**, as in vim: `ye -R -` opens standard input
/// locked and not changed, so `:q` leaves without asking, as `vim -R -` does.
#[test]
fn dash_capital_r_opens_standard_input_read_only_and_unchanged() {
    let dir = scratch("readonly-dash");
    let out = run(
        &dir,
        &["-R", "-", "--lang=en", "--shot=60x6"],
        b"some piped words\n",
    );
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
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
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(frame.contains("words in a file"), "{frame}");
    assert!(
        frame.contains("note.txt") && frame.contains("read-only"),
        "{frame}"
    );
}

/// Reverse video shows in both layouts, as the page's ink and paper swapped,
/// and on a terminal's own ground as the terminal's reverse.
#[test]
fn reverse_video_shows_in_both_layouts_and_on_the_terminal_ground() {
    let dir = scratch("reverse");
    let reversed = b"ab \x1b[7mREV\x1b[0m cd\n";
    let plain = b"ab REV cd\n";
    for layout in ["--horizontal", "--vertical"] {
        let args = ["--pager", "--lang=en", "--shot=40x8", "--ansi", layout];
        let on = String::from_utf8_lossy(&run(&dir, &args, reversed).stdout).into_owned();
        let off = String::from_utf8_lossy(&run(&dir, &args, plain).stdout).into_owned();
        assert!(
            on.matches(";48;").count() > off.matches(";48;").count(),
            "{layout}: a paper under REV\n{on:?}\n{off:?}"
        );
    }
    let config = dir.join("home/config/yumete");
    std::fs::create_dir_all(&config).expect("a config folder");
    std::fs::write(
        config.join("config.toml"),
        "[theme]\nground = \"terminal\"\n",
    )
    .expect("a config");
    let out = run(
        &dir,
        &["--pager", "--lang=en", "--shot=40x8", "--ansi"],
        reversed,
    );
    let _ = std::fs::remove_dir_all(&dir);
    let frame = String::from_utf8_lossy(&out.stdout);
    assert!(
        frame.contains("7mREV"),
        "the terminal reverses it: {frame:?}"
    );
}

/// **vim's `+2` with `-`**: what is piped in opens at that line, whichever
/// of the two is written first, and a bare `+` is its last line.
#[test]
fn a_plus_line_opens_standard_input_at_that_line() {
    let dir = scratch("plus-line");
    let status = |args: &[&str]| {
        let mut all = vec!["--lang=en", "--shot=60x8"];
        all.extend_from_slice(args);
        let out = run(&dir, &all, b"reed\nheron\nstone\nmoss\n");
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .find(|l| l.contains(" NOR "))
            .unwrap_or_default()
            .to_string()
    };
    assert!(status(&["+2", "-"]).contains("Ln 2,"), "+2 -");
    assert!(status(&["-", "+3"]).contains("Ln 3,"), "- +3");
    assert!(status(&["+", "-"]).contains("Ln 4,"), "+ -");
    assert!(status(&["-"]).contains("Ln 1,"), "-");
    let _ = std::fs::remove_dir_all(&dir);
}
