//! **New-file templates**: plain text files a new file starts from, and
//! `:template` puts in at the caret.
//!
//! A template is a file in the project's `.yumete/templates/` or in the
//! `templates/` folder beside the global `config.toml`, and its name is its
//! file name. The project's folder comes first: a project template shadows
//! the user's one of the same file name. `new.<ext>` is the one a file of
//! that extension starts from when it is opened by a name the disk does not
//! have yet.
//!
//! Four placeholders are filled, and nothing else is read — no code, no tab
//! stops, nothing to run, so a template from a project needs no question
//! first:
//!
//! - `{{title}}`: the file's name without its extension, as written.
//! - `{{date}}`: the local date, `YYYY-MM-DD`; `{{date:FORMAT}}` writes it in
//!   `FORMAT`, whose tokens are `YYYY` `YY` `MM` `M` `DD` `D` `HH` `mm` and
//!   whose every other character is copied as it is.
//! - `{{time}}`: the local time, `HH:MM`.
//! - `{{cursor}}`: where the caret lands. Only the first counts; any later
//!   one is taken out.
//!
//! Anything else between `{{` and `}}`, and a `{{` never closed, is left as
//! written.

use std::path::{Path, PathBuf};

/// The folder of templates in a project, under its root.
pub const PROJECT_FOLDER: &str = ".yumete/templates";

/// The folder of templates beside the global `config.toml`.
pub const USER_FOLDER: &str = "templates";

/// A local date and time to the minute: what `{{date}}` and `{{time}}` read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

impl Moment {
    /// The local wall clock now.
    pub fn now() -> Self {
        let (year, month, day, hour, minute) = crate::clock::local_minute();
        Moment {
            year,
            month,
            day,
            hour,
            minute,
        }
    }
}

/// A template filled in: its text, and where in it the caret lands, as a
/// byte offset, when it said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filled {
    pub text: String,
    pub cursor: Option<usize>,
}

/// Fill `template`'s placeholders for a file called `title` at `at`.
pub fn fill(template: &str, title: &str, at: Moment) -> Filled {
    let mut text = String::with_capacity(template.len());
    let mut cursor = None;
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        text.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        let inner = after.find("}}").map(|close| &after[..close]);
        let put = inner.and_then(|inner| match inner {
            "title" => Some(title.to_string()),
            "date" => Some(format_date("YYYY-MM-DD", at)),
            "time" => Some(format_date("HH:mm", at)),
            "cursor" => {
                cursor.get_or_insert(text.len());
                Some(String::new())
            }
            _ => inner
                .strip_prefix("date:")
                .filter(|form| !form.is_empty())
                .map(|form| format_date(form, at)),
        });
        match (put, inner) {
            (Some(put), Some(inner)) => {
                text.push_str(&put);
                rest = &after[inner.len() + 2..];
            }
            // Not one of ours: the first brace goes out as written, and the
            // look starts again at the second, so `{{{title}}}` still fills.
            _ => {
                text.push('{');
                rest = &rest[open + 1..];
            }
        }
    }
    text.push_str(rest);
    Filled { text, cursor }
}

/// `form` with its date tokens written for `at`.
fn format_date(form: &str, at: Moment) -> String {
    const TOKENS: [&str; 8] = ["YYYY", "YY", "MM", "M", "DD", "D", "HH", "mm"];
    let mut out = String::new();
    let mut rest = form;
    while let Some(c) = rest.chars().next() {
        let Some(token) = TOKENS.iter().find(|t| rest.starts_with(**t)) else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        let piece = match *token {
            "YYYY" => format!("{:04}", at.year),
            "YY" => format!("{:02}", at.year.rem_euclid(100)),
            "MM" => format!("{:02}", at.month),
            "M" => at.month.to_string(),
            "DD" => format!("{:02}", at.day),
            "D" => at.day.to_string(),
            "HH" => format!("{:02}", at.hour),
            _ => format!("{:02}", at.minute),
        };
        out.push_str(&piece);
        rest = &rest[token.len()..];
    }
    out
}

/// What `{{title}}` is for a file at `path`: its name without the
/// extension, as written. Empty for a buffer with no name.
pub fn title_of(path: Option<&Path>) -> String {
    path.and_then(Path::file_stem)
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The text of a template written with `ending` between its lines,
/// whatever it was written with on disk.
pub fn with_ending(text: &str, ending: &str) -> String {
    let lf = text.replace("\r\n", "\n");
    match ending {
        "\n" => lf,
        other => lf.replace('\n', other),
    }
}

/// One template on offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    /// Its file name, which is its name.
    pub name: String,
    pub path: PathBuf,
    /// Whether it is the project's rather than the user's.
    pub project: bool,
}

/// Every template in `folders`, each with whether it is the project's: the
/// project's first, then the user's, each in name order. A name found
/// twice is the first one's; hidden files and folders are passed over.
pub fn list(folders: &[(PathBuf, bool)]) -> Vec<Template> {
    let mut found: Vec<Template> = Vec::new();
    for (folder, project) in folders {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        let mut here: Vec<Template> = entries
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                (!name.starts_with('.')).then(|| Template {
                    name,
                    path: e.path(),
                    project: *project,
                })
            })
            .filter(|t| found.iter().all(|f| f.name != t.name))
            .collect();
        here.sort_by(|a, b| a.name.cmp(&b.name));
        found.extend(here);
    }
    found
}

/// The template `name` names among `all`.
///
/// A whole file name names that file. A name with no extension names the
/// one template whose name is it and an extension (`new` for `new.md`);
/// when several are, the one of `kind`, the current buffer's markup, is
/// taken, and after that the first in the list.
pub fn find<'a>(
    all: &'a [Template],
    name: &str,
    kind: crate::syntax::Syntax,
) -> Option<&'a Template> {
    if let Some(whole) = all.iter().find(|t| t.name == name) {
        return Some(whole);
    }
    let stemmed: Vec<&Template> = all
        .iter()
        .filter(|t| {
            t.name
                .rsplit_once('.')
                .is_some_and(|(stem, ext)| stem == name && !ext.is_empty())
        })
        .collect();
    stemmed
        .iter()
        .find(|t| crate::syntax::from_extension(&t.name) == Some(kind))
        .or_else(|| stemmed.first())
        .copied()
}

/// The template a new file called `file_name` starts from: `new.` and its
/// extension, as written.
pub fn for_new_file<'a>(all: &'a [Template], file_name: &str) -> Option<&'a Template> {
    let (stem, ext) = file_name.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    let want = format!("new.{ext}");
    all.iter().find(|t| t.name == want)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Moment = Moment {
        year: 2026,
        month: 3,
        day: 7,
        hour: 9,
        minute: 5,
    };

    #[test]
    fn each_placeholder_is_filled() {
        let filled = fill(
            "# {{title}}\n{{date}} {{time}}\n{{cursor}}\n",
            "第三章 夜雨",
            AT,
        );
        assert_eq!(filled.text, "# 第三章 夜雨\n2026-03-07 09:05\n\n");
        assert_eq!(
            filled.cursor,
            Some("# 第三章 夜雨\n2026-03-07 09:05\n".len())
        );
    }

    #[test]
    fn a_date_format_writes_its_tokens_and_copies_the_rest() {
        let filled = fill("{{date:YYYY年M月D日}}", "", AT);
        assert_eq!(filled.text, "2026年3月7日");
        let filled = fill("{{date:YY/MM/DD HH:mm}} {{date:D.M.YYYY}}", "", AT);
        assert_eq!(filled.text, "26/03/07 09:05 7.3.2026");
        let late = Moment {
            month: 12,
            day: 9,
            ..AT
        };
        assert_eq!(fill("{{date:M月D日}}", "", late).text, "12月9日");
    }

    #[test]
    fn what_is_not_a_placeholder_is_left_as_written() {
        for text in [
            "{{name}} {{ title }} {{date:}} {{title",
            "{{}} {{{x}}} }} {",
            "{{Title}} {{DATE}}",
        ] {
            assert_eq!(fill(text, "t", AT).text, text);
        }
        assert_eq!(fill("{{{title}}}", "夜雨", AT).text, "{夜雨}");
    }

    #[test]
    fn only_the_first_cursor_counts() {
        let filled = fill("a{{cursor}}b{{cursor}}c", "", AT);
        assert_eq!(filled.text, "abc");
        assert_eq!(filled.cursor, Some(1));
        assert_eq!(fill("abc", "", AT).cursor, None);
    }

    #[test]
    fn the_title_is_the_name_without_its_extension_as_written() {
        assert_eq!(
            title_of(Some(Path::new("/b/第三章 夜雨.md"))),
            "第三章 夜雨"
        );
        assert_eq!(title_of(Some(Path::new("night-rain.md"))), "night-rain");
        assert_eq!(title_of(Some(Path::new("Notes"))), "Notes");
        assert_eq!(title_of(None), "");
    }

    #[test]
    fn a_template_takes_the_buffers_line_ending() {
        assert_eq!(with_ending("a\r\nb\r\n", "\n"), "a\nb\n");
        assert_eq!(with_ending("a\nb\r\n", "\r\n"), "a\r\nb\r\n");
    }

    #[test]
    fn a_bare_name_takes_the_buffers_kind_first() {
        let t = |name: &str, project| Template {
            name: name.to_string(),
            path: PathBuf::from(name),
            project,
        };
        let all = [
            t("new.typ", true),
            t("new.md", false),
            t("letter.md", false),
        ];
        let md = crate::syntax::Syntax::Markdown;
        let typst = crate::syntax::Syntax::Typst;
        assert_eq!(find(&all, "new", md).unwrap().name, "new.md");
        assert_eq!(find(&all, "new", typst).unwrap().name, "new.typ");
        assert_eq!(
            find(&all, "new", crate::syntax::Syntax::Text).unwrap().name,
            "new.typ"
        );
        assert_eq!(find(&all, "new.typ", md).unwrap().name, "new.typ");
        assert_eq!(find(&all, "letter", typst).unwrap().name, "letter.md");
        assert!(find(&all, "ne", md).is_none());
        assert_eq!(for_new_file(&all, "第三章.md").unwrap().name, "new.md");
        assert!(for_new_file(&all, "第三章.txt").is_none());
        assert!(for_new_file(&all, "README").is_none());
    }
}
