//! **PgUp and PgDn reach both ends of a text made of long paragraphs.**
//!
//! Chinese prose is one line a paragraph, each far longer than the window,
//! so a page is rows of one or two lines and never a whole line. Paged up
//! often enough the window shows the first row of the first paragraph, and
//! paged down the last row of the last, under either keymap. Driven through
//! the real binary: `--keys` draws the frame the loop would before each key,
//! which is what a page key scrolls.

use std::path::PathBuf;
use std::process::Command;

/// Four paragraphs of some sixty rows each, a blank line between them.
/// Their numbers are full-width, so no row of the text begins with an
/// ASCII digit and a line number is told from the text.
fn the_text() -> String {
    let wide = |n: usize| -> String {
        n.to_string()
            .chars()
            .map(|c| char::from_u32(c as u32 - '0' as u32 + '０' as u32).unwrap_or(c))
            .collect()
    };
    let paragraphs: Vec<String> = (1..=4)
        .map(|p| {
            (1..=60)
                .map(|s| format!("第{}段第{}句，湖面起了薄霧，船慢慢靠岸。", wide(p), wide(s)))
                .collect()
        })
        .collect();
    format!("{}\n", paragraphs.join("\n\n"))
}

/// A folder of its own holding the text.
fn a_long_text(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("yumete-paging-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    std::fs::write(dir.join("long.md"), the_text()).expect("a file");
    dir
}

/// The frame after `keys`, in a window of `size`.
fn frame(dir: &PathBuf, size: &str, keys: &str) -> Vec<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_yumete"))
        .args(["--private", "--lang=en"])
        .arg(format!("--shot={size}"))
        .arg(format!("--keys={keys}"))
        .arg(dir.join("long.md"))
        .env("HOME", dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_DATA_HOME", dir.join("data"))
        .output()
        .expect("the binary runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// The text a frame shows, its rows run together: the rows above the
/// status line, less the line numbers and the `~` rows past the file's end.
fn shown(frame: &[String]) -> String {
    frame
        .iter()
        .take_while(|row| !row.contains(" NOR "))
        .map(|row| row.trim().trim_start_matches(|c: char| c.is_ascii_digit()))
        .map(str::trim)
        .filter(|row| *row != "~")
        .collect()
}

#[test]
fn paging_reaches_the_first_row_and_the_last() {
    let dir = a_long_text("ends");
    let whole: String = the_text().lines().collect();
    // More presses than the text has pages in the smallest window.
    let down = "\\{pgdn}".repeat(45);
    let up = "\\{pgup}".repeat(45);
    for keymap in ["", ":keymap vim\\n"] {
        for size in ["40x12", "72x9"] {
            let at_the_end = frame(&dir, size, &format!("{keymap}{down}"));
            let rows = shown(&at_the_end);
            assert!(
                !rows.is_empty() && whole.ends_with(&rows),
                "PgDn ends on the last row ({size}, {keymap:?}):\n{}",
                at_the_end.join("\n")
            );
            let back = frame(&dir, size, &format!("{keymap}{down}{up}"));
            let rows = shown(&back);
            assert!(
                !rows.is_empty() && whole.starts_with(&rows),
                "PgUp comes back to the first row ({size}, {keymap:?}):\n{}",
                back.join("\n")
            );
            assert!(back[0].trim_start().starts_with('1'), "line 1 at the top");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
