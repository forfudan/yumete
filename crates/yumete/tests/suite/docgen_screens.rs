//! **The site's pictures of the editor keep the terminal's grid**, and come
//! out the same every time they are written: the docs check compares them
//! byte for byte, so a picture that moved on its own would fail it.
//!
//! Driven through the real binary, as `ye --docgen` writes them.

use std::path::Path;
use std::process::Command;

fn docgen(dir: &Path) {
    let out = Command::new(env!("CARGO_BIN_EXE_yumete"))
        .arg(format!("--docgen={}", dir.display()))
        .output()
        .expect("the binary to run");
    assert!(
        out.status.success(),
        "--docgen: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn pictures(dir: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for code in ["en", "zht", "zhs"] {
        let at = dir.join(code).join("screens");
        for entry in std::fs::read_dir(&at).expect("a screens folder") {
            let path = entry.expect("an entry").path();
            let text = std::fs::read_to_string(&path).expect("a picture");
            found.push((
                format!("{code}/{}", path.file_name().unwrap().to_string_lossy()),
                text,
            ));
        }
    }
    found.sort();
    found
}

/// **The author's rule for 字根 on the site**: every Han character on a
/// picture is in the CJK basic block. Not only the private-use area (a 字根
/// in the Yuniversus font) but the radicals blocks, the extensions and the
/// compatibility block would each want a font the site does not load.
fn outside_the_basic_block(c: char) -> bool {
    let u = c as u32;
    let han_elsewhere = (0x2E80..=0x2FDF).contains(&u) // radicals, Kangxi radicals
        || (0x31C0..=0x31EF).contains(&u) // strokes
        || (0x3400..=0x4DBF).contains(&u) // Extension A
        || (0xF900..=0xFAFF).contains(&u) // compatibility ideographs
        || (0x20000..=0x3FFFF).contains(&u); // Extensions B and on, compatibility supplement
    let private = (0xE000..=0xF8FF).contains(&u) || (0xF0000..=0x10FFFF).contains(&u);
    han_elsewhere || private
}

#[test]
fn every_picture_keeps_its_grid_and_comes_out_the_same() {
    let base = std::env::temp_dir().join(format!("yumete-docgen-screens-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (first, second) = (base.join("a"), base.join("b"));
    // A picture whose example was renamed or dropped is removed, so a page
    // still including it fails to build.
    let stale = first.join("en").join("screens").join("an-old-name.html");
    std::fs::create_dir_all(stale.parent().unwrap()).expect("a folder");
    std::fs::write(&stale, "<div></div>").expect("a stale picture");
    docgen(&first);
    docgen(&second);
    assert!(
        !stale.exists(),
        "the picture of an example that is gone is removed"
    );
    let written = pictures(&first);
    assert!(
        written.len() >= 6,
        "the pictures, in every language: {:?}",
        written.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    assert!(std::fs::read_to_string(first.join("screen.css"))
        .expect("the sheet")
        .contains(".yumete-shot"));
    for (name, html) in &written {
        let faults = yumete_tui::shot_html::faults(html);
        assert!(faults.is_empty(), "{name}:\n{}", faults.join("\n"));
        assert!(
            !html.contains("<style>"),
            "{name}: the sheet is written once, beside the pictures"
        );
        assert!(
            !html.contains("-- yumete") && !html.contains(env!("CARGO_PKG_VERSION")),
            "{name}: no build stamp"
        );
        let found: Vec<String> = html
            .chars()
            .filter(|&c| outside_the_basic_block(c))
            .map(|c| format!("U+{:04X}", c as u32))
            .collect();
        assert!(
            found.is_empty(),
            "{name}: Han characters outside U+4E00–U+9FFF: {found:?}"
        );
        // The label says what the picture shows, in a sentence, not the grid
        // read out cell by cell.
        let label = html
            .split("aria-label=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("a label");
        assert!(label.chars().count() > 20, "{name}: {label}");
        assert!(
            !label.contains("&#10;")
                && !label
                    .chars()
                    .any(|c| ('\u{2500}'..='\u{257F}').contains(&c)),
            "{name}: {label}"
        );
    }
    // Each picture of a theme is drawn in that theme: a config the shot did
    // not read would draw them all in the default, on one ground.
    let grounds: Vec<&str> = written
        .iter()
        .filter(|(name, _)| name.starts_with("en/theme-"))
        .map(|(name, html)| {
            html.split("--ground:")
                .nth(1)
                .and_then(|rest| rest.get(..7))
                .unwrap_or_else(|| panic!("{name}: a ground"))
        })
        .collect();
    let mut distinct = grounds.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert!(
        grounds.len() >= 17 && distinct.len() == grounds.len(),
        "a ground per theme and mode: {grounds:?}"
    );
    assert_eq!(
        written,
        pictures(&second),
        "written twice, the pictures are the same"
    );
    let _ = std::fs::remove_dir_all(&base);
}
