//! **The site's pictures of the editor**, drawn by the editor: each example is
//! a file, the keys pressed on it and a size, photographed with
//! `ye --shot --html` and written as one HTML fragment per language. A page
//! includes its picture (`<!--@include: ../generated/en/screens/vertical.html-->`)
//! and the site loads the sheet written beside them (`screen.css`) once, so a
//! picture on a page is the editor as it is today, and the docs check fails
//! when it is not.
//!
//! The shot is taken by running this binary again, so it goes down the same
//! road `--shot` does. It runs in a home of its own, with no configuration
//! and no data from the disk (`$YUMETE_NO_INSTALLED_DATA`), and prints no build
//! stamp, so the picture is the same on every machine and in every build.
//!
//! Warning: **no picture may need the 宇浩 tables.** What the binary carries
//! is whichever Yume release its build fetched — CI takes the current one, a
//! machine keeps the one it fetched first — so a picture of a 拆分 or a reading
//! would differ between the two and fail the docs check with nothing changed
//! in yumete.

use std::path::Path;
use std::process::Command;

/// One picture.
pub struct Example {
    /// The fragment's file name, and what a page includes it by.
    pub name: &'static str,
    /// The file opened, as the status line shows it.
    pub file: &'static str,
    /// What is in it.
    pub text: &'static str,
    /// The keys pressed before the picture, written as `--keys` takes them.
    pub keys: &'static str,
    /// Columns and rows.
    pub size: (u16, u16),
    /// What the picture shows, for a screen reader, in `en`, `zht`, `zhs`.
    pub label: [&'static str; 3],
    /// The theme and mode the picture is drawn in, written as `[theme] name`
    /// and `mode` in the config of the shot's own home. None is the default
    /// theme in its dark mode, as every other setting is the default.
    pub theme: Option<(&'static str, &'static str)>,
}

/// **The themes page's sample**: one short file holding what the page's
/// colour tables describe, the same in every theme, so two pictures can be
/// compared line for line.
const THEME_SAMPLE: &str = "\
# Tides
## The harbour
### Notes
The **spring** tide is *high* today.
See [the chart](https://example.org)
and `tides.toml`.

> The sea keeps its own time.

```rust
// the next tide, in minutes
let port = \"Northwick\";
let wait = 42;
```
";

/// The picture of one theme in one mode, named `theme-<name>-<mode>`.
macro_rules! theme {
    ($name:literal, dark) => {
        theme!(@ $name, "dark", "深色", "深色")
    };
    ($name:literal, light) => {
        theme!(@ $name, "light", "淺色", "浅色")
    };
    (@ $name:literal, $mode:literal, $zht:literal, $zhs:literal) => {
        Example {
            name: concat!("theme-", $name, "-", $mode),
            file: "tides.md",
            text: THEME_SAMPLE,
            keys: "",
            size: (44, 16),
            label: [
                concat!(
                    "A short Markdown file in the ", $name, " theme, ", $mode,
                    ": three levels of heading, bold, italic, a link, inline code, a quotation, and a code block with a comment, keywords, a string and a number."
                ),
                concat!(
                    $name, " 主題", $zht,
                    "模式下的一個短 Markdown 文件：三級標題、粗體、斜體、鏈接、行內代碼、引用，和一段帶註釋、關鍵字、字符串與數字的代碼。"
                ),
                concat!(
                    $name, " 主题", $zhs,
                    "模式下的一个短 Markdown 文件：三级标题、粗体、斜体、链接、行内代码、引用，和一段带注释、关键字、字符串与数字的代码。"
                ),
            ],
            theme: Some(($name, $mode)),
        }
    };
}

/// The languages written, in the order of [`Example::label`].
pub const LANGUAGES: [&str; 3] = ["en", "zht", "zhs"];

/// The pictures. A sample is invented or in the public domain.
///
/// Warning: **a 字根 on a picture must be in the CJK basic block**
/// (U+4E00–U+9FFF). A root in the private-use area needs the Yuniversus font,
/// which the site does not load, so it would show as a box.
pub const EXAMPLES: &[Example] = &[
    Example {
        name: "space-menu",
        file: "spring-river.md",
        text: "# Spring river\n\n春江潮水連海平，海上明月共潮生。\n灩灩隨波千萬里，何處春江無月明。\n\nThe tide of the spring river is level with the sea.\n",
        // `ge` first, so the box beside the cursor that says what was typed
        // sits below the last line instead of over the text.
        keys: "ge ",
        size: (88, 24),
        label: [
            "The editor with the Space menu open: a table of every key that can follow Space, each with what it does.",
            "按下空格後的編輯器：空格菜單列出可以接着按的每一個鍵，每個鍵附有說明。",
            "按下空格后的编辑器：空格菜单列出可以接着按的每一个键，每个键附有说明。",
        ],
        theme: None,
    },
    Example {
        name: "vertical",
        file: "spring-river.md",
        text: "# 春江花月夜\n\n春江潮水連海平，\n海上明月共潮生。\n灩灩隨波千萬里，\n何處春江無月明。\n\n江流宛轉遶芳甸，\n月照花林皆似霰。\n",
        keys: ":vertical\\n",
        size: (48, 14),
        label: [
            "The opening lines of 春江花月夜 set vertically: characters run from top to bottom, columns from right to left, the title in the rightmost column.",
            "豎排的《春江花月夜》開頭幾句：字從上到下排，列從右到左排，標題在最右邊一列。",
            "竖排的《春江花月夜》开头几句：字从上到下排，列从右到左排，标题在最右边一列。",
        ],
        theme: None,
    },
    theme!("ink", dark),
    theme!("ink", light),
    theme!("bw", dark),
    theme!("bw", light),
    theme!("morandi", dark),
    theme!("morandi", light),
    theme!("github", dark),
    theme!("github", light),
    theme!("tokyo-night", dark),
    theme!("tokyo-night", light),
    theme!("catppuccin", dark),
    theme!("catppuccin", light),
    theme!("gruvbox", dark),
    theme!("gruvbox", light),
    theme!("one-dark", dark),
    theme!("monokai", dark),
    theme!("dracula", dark),
];

/// The note at the top of every written file.
const NOTE: &str =
    "Written by `ye --docgen`. Do not edit: change the editor or the example and regenerate.";

/// Write `screen.css` into `dir`, and each example into `dir/<code>/screens/`
/// for every language, removing the pictures of examples that are gone.
pub fn write(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join("screen.css"),
        format!("/* {NOTE} */\n\n{}", yumete_tui::shot_html::CSS),
    )?;
    for (n, code) in LANGUAGES.iter().enumerate() {
        let at = dir.join(code).join("screens");
        std::fs::create_dir_all(&at)?;
        // A picture renamed or dropped leaves its old file behind otherwise,
        // and the docs check would not see that a page includes a stale one.
        for entry in std::fs::read_dir(&at)? {
            let path = entry?.path();
            let known = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| EXAMPLES.iter().any(|e| e.name == stem));
            if path.extension().is_some_and(|x| x == "html") && !known {
                std::fs::remove_file(&path)?;
            }
        }
        for example in EXAMPLES {
            let html = yumete_tui::shot_html::with_label(&shot(example, code)?, example.label[n]);
            std::fs::write(
                at.join(format!("{}.html", example.name)),
                format!("<!-- {NOTE} -->\n{html}"),
            )?;
        }
    }
    Ok(())
}

/// One example photographed in one language: the grid, without its sheet.
pub fn shot(example: &Example, code: &str) -> std::io::Result<String> {
    let home = std::env::temp_dir().join(format!(
        "yumete-docgen-{}-{}-{code}",
        std::process::id(),
        example.name
    ));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home)?;
    let taken = take(example, code, &home);
    let _ = std::fs::remove_dir_all(&home);
    taken
}

fn take(example: &Example, code: &str, home: &Path) -> std::io::Result<String> {
    let work = home.join("work");
    std::fs::create_dir_all(&work)?;
    std::fs::write(work.join(example.file), example.text)?;
    let (width, height) = example.size;
    let mut run = Command::new(std::env::current_exe()?);
    run.current_dir(&work)
        .arg(example.file)
        .arg(format!("--lang={code}"))
        .arg(format!("--shot={width}x{height}"))
        .arg("--html");
    if !example.keys.is_empty() {
        run.arg(format!("--keys={}", example.keys));
    }
    if let Some((name, mode)) = example.theme {
        let config = home.join("config").join("yumete");
        std::fs::create_dir_all(&config)?;
        std::fs::write(
            config.join("config.toml"),
            format!("[theme]\nname = \"{name}\"\nmode = \"{mode}\"\n"),
        )?;
    }
    // Nothing of this machine's: no configuration, no session, and no data
    // from the disk, not even what is installed system-wide.
    for name in [
        "YUMETE_DATA_DIR",
        "YUME_DATA_DIR",
        "YUME_DATADIR",
        "APPDATA",
        "LOCALAPPDATA",
        "HOMEBREW_PREFIX",
    ] {
        run.env_remove(name);
    }
    run.env("YUMETE_NO_INSTALLED_DATA", "1")
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_DATA_DIRS", home.join("shared"));
    let out = run.output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!(
            "the shot of {} failed: {}",
            example.name,
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    let html = String::from_utf8_lossy(&out.stdout);
    Ok(yumete_tui::shot_html::without_sheet(&html).to_string())
}
