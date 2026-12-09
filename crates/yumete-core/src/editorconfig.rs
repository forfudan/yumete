//! **EditorConfig**: the `.editorconfig` files in a file's folder and the
//! folders above it say how that file is indented and saved.
//!
//! Read as the specification (0.17.2) reads them, by the `ec4rs` crate,
//! which runs the official core test suite: the folders are walked up to
//! the first file that says `root = true`, a closer file wins over one
//! further up, a later section over an earlier one, and `unset` takes a
//! value back. Keys are read in any case, and so are the values taken.
//!
//! Only formatting values are **taken** — indent style and size, tab
//! width, line length, final newline, trailing whitespace, and, for a file
//! with no text yet, line ending and charset — and nothing is ever run, so
//! a file saying them needs no question first. Every other key is passed over in silence. A
//! file that cannot be read, or stops being one EditorConfig reads, is
//! skipped whole and named in `:info`, never in a popup.

use std::path::{Path, PathBuf};

use ec4rs::property::{
    Charset, EndOfLine, FinalNewline, IndentSize, IndentStyle, MaxLineLen, TabWidth, TrimTrailingWs,
};
use ec4rs::PropertiesSource;

/// The tab stop and indent width taken, as a modeline's `ts=` and `sw=`.
const WIDTHS: std::ops::RangeInclusive<usize> = 1..=16;
/// The line length taken, as a modeline's `tw=`.
const LINE: std::ops::RangeInclusive<usize> = 1..=400;

/// What the `.editorconfig` files over a file say, as far as yumete takes
/// it: under a modeline and a setting typed for the file, over what the
/// file's own indentation shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    /// `tab_width`.
    pub tab_stop: Option<usize>,
    /// `indent_size`; `0` follows the tab stop (`indent_size = tab`).
    pub indent_width: Option<usize>,
    /// `indent_style`: whether Tab types spaces.
    pub tab_spaces: Option<bool>,
    /// `max_line_length`: the width `:hard-wrap` and `gq` fill to. `off`
    /// is none, the editor's own then standing, as it is where nothing is
    /// said; written closer by, it still takes back a number further up.
    pub text_width: Option<usize>,
    /// `insert_final_newline`: `true` adds one on save, `false` adds none.
    /// Neither takes one away.
    pub final_newline: Option<bool>,
    /// `trim_trailing_whitespace`: `true` trims the line ends a save the
    /// writer types writes, never one the editor makes by itself.
    pub trim_trailing: Option<bool>,
    /// `end_of_line`, for a file with no text yet.
    pub ending: Option<&'static str>,
    /// `charset`, with whether it is written behind a byte-order mark, for a
    /// file with no text yet.
    pub charset: Option<(&'static crate::encoding::Encoding, bool)>,
    /// The files read, outermost first.
    pub files: Vec<PathBuf>,
    /// The files skipped: unreadable, or not EditorConfig.
    pub skipped: Vec<PathBuf>,
    /// The pairs taken, as `key=value`, for `:info`.
    pub pairs: Vec<String>,
}

/// **Read what the `.editorconfig` files say about `path`**, from its
/// folder up to the first `root = true`. `stop` is the last folder looked
/// in, when there is one; without it the walk goes on to the top of the
/// disk, as the specification says.
pub fn read(path: &Path, stop: Option<&Path>) -> Said {
    let mut said = Said::default();
    let mut found = Vec::new();
    let mut folder = path.parent();
    while let Some(dir) = folder {
        let file = dir.join(".editorconfig");
        match ec4rs::ConfigFile::open(&file) {
            Ok(config) => {
                let root = config.reader.is_root;
                found.push(config);
                if root {
                    break;
                }
            }
            Err(ec4rs::ParseError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => said.skipped.push(file),
        }
        if stop == Some(dir) {
            break;
        }
        folder = dir.parent();
    }
    let mut props = ec4rs::Properties::new();
    // Outermost first, so a closer file writes over it. A file that fails
    // halfway is not half taken.
    for mut config in found.into_iter().rev() {
        let mut trial = props.clone();
        match (&mut config).apply_to(&mut trial, path) {
            Ok(()) => {
                if trial != props {
                    said.files.push(config.path.clone());
                }
                props = trial;
            }
            Err(_) => said.skipped.push(config.path.clone()),
        }
    }
    said.skipped.sort();
    take(&mut said, props);
    said
}

/// Take what yumete takes out of the merged pairs.
fn take(said: &mut Said, mut props: ec4rs::Properties) {
    // `unset` is no value at all, so the fallbacks below stand in for it.
    for (_, value) in props.iter_mut() {
        value.filter_unset_mut();
    }
    let mut pair = |key: &str, value: &dyn std::fmt::Display| {
        said.pairs.push(format!("{key}={value}"));
    };
    let mut style = None;
    match props.get::<IndentStyle>() {
        Ok(IndentStyle::Tabs) => style = Some(false),
        Ok(IndentStyle::Spaces) => style = Some(true),
        Err(_) => {}
    }
    if let Some(spaces) = style {
        pair("indent_style", &if spaces { "space" } else { "tab" });
    }
    // What was written, before the two widths stand in for each other.
    let mut size = None;
    match props.get::<IndentSize>() {
        Ok(IndentSize::UseTabWidth) => {
            size = Some(0);
            pair("indent_size", &"tab");
        }
        Ok(IndentSize::Value(n)) if WIDTHS.contains(&n) => {
            size = Some(n);
            pair("indent_size", &n);
        }
        _ => {}
    }
    let mut tab = None;
    if let Ok(TabWidth::Value(n)) = props.get::<TabWidth>() {
        if WIDTHS.contains(&n) {
            tab = Some(n);
            pair("tab_width", &n);
        }
    }
    // **Each stands in for the other**, as the specification says: a tab
    // width not given is the indent size, an indent size not given is the
    // tab width, and `indent_style = tab` alone indents by the tab width.
    props.use_fallbacks();
    if tab.is_none() {
        if let Ok(TabWidth::Value(n)) = props.get::<TabWidth>() {
            tab = Some(n).filter(|n| WIDTHS.contains(n));
        }
    }
    if size.is_none() {
        match props.get::<IndentSize>() {
            Ok(IndentSize::UseTabWidth) => size = Some(0),
            Ok(IndentSize::Value(n)) if WIDTHS.contains(&n) => size = Some(n),
            _ => {}
        }
    }
    match props.get::<MaxLineLen>() {
        Ok(MaxLineLen::Off) => pair("max_line_length", &"off"),
        Ok(MaxLineLen::Value(n)) if LINE.contains(&n) => {
            said.text_width = Some(n);
            pair("max_line_length", &n);
        }
        _ => {}
    }
    if let Ok(FinalNewline::Value(on)) = props.get::<FinalNewline>() {
        said.final_newline = Some(on);
        pair("insert_final_newline", &on);
    }
    if let Ok(TrimTrailingWs::Value(on)) = props.get::<TrimTrailingWs>() {
        said.trim_trailing = Some(on);
        pair("trim_trailing_whitespace", &on);
    }
    match props.get::<EndOfLine>() {
        Ok(EndOfLine::Lf) => {
            said.ending = Some("\n");
            pair("end_of_line", &"lf");
        }
        Ok(EndOfLine::CrLf) => {
            said.ending = Some("\r\n");
            pair("end_of_line", &"crlf");
        }
        // A lone CR ends no line yumete reads.
        _ => {}
    }
    let charset = match props.get::<Charset>() {
        Ok(Charset::Utf8) => Some((crate::encoding::UTF_8, false, "utf-8")),
        Ok(Charset::Utf8Bom) => Some((crate::encoding::UTF_8, true, "utf-8-bom")),
        Ok(Charset::Utf16Le) => Some((crate::encoding::UTF_16LE, false, "utf-16le")),
        Ok(Charset::Utf16Be) => Some((crate::encoding::UTF_16BE, false, "utf-16be")),
        // Latin-1 is not one yumete writes.
        _ => None,
    };
    if let Some((encoding, marked, name)) = charset {
        said.charset = Some((encoding, marked));
        pair("charset", &name);
    }
    said.tab_spaces = style;
    said.indent_width = size;
    said.tab_stop = tab;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own under the temporary one, empty.
    fn place(name: &str) -> PathBuf {
        let dir = std::env::temp_dir();
        let dir = std::fs::canonicalize(&dir)
            .unwrap_or(dir)
            .join(format!("yumete-ec-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn root_stops_the_walk_and_the_closer_file_wins() {
        let dir = place("walk");
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(
            dir.join(".editorconfig"),
            "[*]\nindent_size = 8\nmax_line_length = 60\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("a/.editorconfig"),
            "[*]\nindent_style = space\nindent_size = 4\n",
        )
        .unwrap();
        std::fs::write(dir.join("a/b/.editorconfig"), "[*.md]\nindent_size = 2\n").unwrap();
        let file = dir.join("a/b/notes.md");
        let said = read(&file, Some(&dir));
        assert_eq!(said.indent_width, Some(2), "the closest says");
        assert_eq!(said.tab_spaces, Some(true));
        assert_eq!(said.text_width, Some(60), "the furthest still counts");
        assert_eq!(said.files.len(), 3);

        std::fs::write(
            dir.join("a/.editorconfig"),
            "root = true\n[*]\nindent_size = 4\n",
        )
        .unwrap();
        let said = read(&file, Some(&dir));
        assert_eq!(said.text_width, None, "nothing above the root");
        assert_eq!(
            said.files,
            vec![dir.join("a/.editorconfig"), dir.join("a/b/.editorconfig")]
        );

        // `off` closer by takes the number further up back, and gives none.
        std::fs::write(dir.join("a/.editorconfig"), "[*]\nmax_line_length = off\n").unwrap();
        let said = read(&file, Some(&dir));
        assert_eq!(said.text_width, None, "off over 60");
        assert!(said.pairs.contains(&"max_line_length=off".to_string()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_later_section_wins_and_unset_takes_a_value_back() {
        let dir = place("sections");
        std::fs::write(
            dir.join(".editorconfig"),
            "root = true\n[*]\nindent_size = 3\ntab_width = 5\n[*.txt]\nINDENT_SIZE = 6\nTab_Width = unset\nspelling_language = en-US\nnot_a_key = 1\n",
        )
        .unwrap();
        let said = read(&dir.join("a.txt"), Some(&dir));
        assert_eq!(
            said.indent_width,
            Some(6),
            "the later section, in upper case"
        );
        assert_eq!(
            said.tab_stop,
            Some(6),
            "unset, so the indent size stands in"
        );
        assert_eq!(said.pairs, vec!["indent_size=6".to_string()]);
        let said = read(&dir.join("a.md"), Some(&dir));
        assert_eq!((said.indent_width, said.tab_stop), (Some(3), Some(5)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn globs_read_ranges_and_alternatives() {
        let dir = place("globs");
        std::fs::write(
            dir.join(".editorconfig"),
            "root = true\n[ch{1..9}.{md,typ}]\nindent_style = tab\n",
        )
        .unwrap();
        let said = read(&dir.join("ch7.typ"), Some(&dir));
        assert_eq!(said.tab_spaces, Some(false));
        assert_eq!(
            said.indent_width,
            Some(0),
            "indent_style = tab alone follows the tab"
        );
        assert_eq!(read(&dir.join("ch10.md"), Some(&dir)).tab_spaces, None);
        assert_eq!(read(&dir.join("ch3.txt"), Some(&dir)).tab_spaces, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_broken_file_is_skipped_whole() {
        let dir = place("broken");
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join(".editorconfig"), "[*]\nindent_size = 4\n").unwrap();
        std::fs::write(
            dir.join("in/.editorconfig"),
            "[*]\nindent_size = 2\nthis line is not a pair\n",
        )
        .unwrap();
        let said = read(&dir.join("in/a.md"), Some(&dir));
        assert_eq!(said.indent_width, Some(4));
        assert_eq!(said.skipped, vec![dir.join("in/.editorconfig")]);
        // Nor one the disk will not let us read…
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = dir.join("in/.editorconfig");
            std::fs::write(&file, "[*]\nindent_size = 2\n").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
            let readable = std::fs::read(&file).is_ok();
            let said = read(&dir.join("in/a.md"), Some(&dir));
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
            // Under root every file reads.
            if !readable {
                assert_eq!(said.indent_width, Some(4));
                assert_eq!(said.skipped, vec![file]);
            }
        }
        // …and a folder where the file would be cannot be read either.
        std::fs::remove_file(dir.join("in/.editorconfig")).unwrap();
        std::fs::create_dir_all(dir.join("in/.editorconfig")).unwrap();
        let said = read(&dir.join("in/a.md"), Some(&dir));
        assert_eq!(said.indent_width, Some(4));
        assert_eq!(said.skipped, vec![dir.join("in/.editorconfig")]);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **A key with no value is a pair**, as the core library reads it,
    /// not a broken line: the file is read, and the key takes no value.
    #[test]
    fn a_key_with_no_value_is_read_as_one() {
        let dir = place("empty");
        std::fs::write(
            dir.join(".editorconfig"),
            "root = true\n[*]\nindent_size =\ntab_width = 3\n",
        )
        .unwrap();
        let said = read(&dir.join("a.md"), Some(&dir));
        assert!(said.skipped.is_empty(), "{:?}", said.skipped);
        assert_eq!(said.tab_stop, Some(3));
        assert!(!said.pairs.iter().any(|p| p.starts_with("indent_size")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn line_ending_charset_and_final_newline_are_read() {
        let dir = place("saving");
        std::fs::write(
            dir.join(".editorconfig"),
            "root = true\n[*]\nend_of_line = CRLF\ncharset = utf-8-bom\ninsert_final_newline = false\nmax_line_length = off\ntrim_trailing_whitespace = TRUE\n[*.lat]\ncharset = latin1\nend_of_line = cr\ntrim_trailing_whitespace = unset\n",
        )
        .unwrap();
        let said = read(&dir.join("a.md"), Some(&dir));
        assert_eq!(said.ending, Some("\r\n"));
        assert_eq!(said.charset, Some((crate::encoding::UTF_8, true)));
        assert_eq!(said.final_newline, Some(false));
        assert_eq!(said.text_width, None, "off is no width of its own");
        assert_eq!(said.trim_trailing, Some(true));
        assert!(said
            .pairs
            .contains(&"trim_trailing_whitespace=true".to_string()));
        let said = read(&dir.join("a.lat"), Some(&dir));
        assert_eq!(said.trim_trailing, None, "unset takes it back");
        assert_eq!(
            (said.ending, said.charset),
            (None, None),
            "neither is one yumete writes"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
