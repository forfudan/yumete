//! **Which project folders may run the programs they carry themselves**
//! (`.venv/bin`, `.pixi/envs/…/bin`, `node_modules/.bin`).
//!
//! A language server is looked for in the project before `PATH`, so that a
//! tool a package manager installed into the project is found. That same
//! lookup lets a cloned folder put a program of its own under the name of the
//! reader's server. So a folder's own copy is used only once the reader has
//! said so: asked the first time it would start, and the answer kept.
//!
//! The record is `workspace-trust.txt` in the data directory, one folder a
//! line: `trust⇥<path>` or `never⇥<path>`.
//!
//! Warning: **Kept in the data directory, never in the project.** A record a
//! project could write is one it could write in its own favour.
//!
//! The filters a repository's own settings have git run wait for the same
//! word about the folder that holds those settings
//! ([`yumete_core::vcs::OwnFilters`]): git's reading calls are made in the
//! core, which is told each folder's answer as it is known here.
//!
//! Warning: **A folder is its path.** Moved or copied elsewhere it is a
//! different folder and is asked about again; nothing is matched by name or
//! by what it holds.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

/// The record's name in the data directory.
pub(crate) const FILE: &str = "workspace-trust.txt";

/// What has been said about one folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trust {
    /// Its programs run (`y`, `:workspace-trust`).
    Trusted,
    /// They never run and it is never asked about (`x`, `:workspace-exclude`).
    Never,
    /// Not in this session (`n`, `Esc`); the next session asks again.
    NotNow,
    /// Nothing yet: asked before its program would start.
    Unknown,
}

/// **This session's answers**, over what the record keeps.
///
/// Warning: **An answer is kept here as well as in the record**, because a
/// session that keeps nothing (`--private`) has no record and must still not
/// ask the same question at every file.
#[derive(Default)]
pub(crate) struct Answers {
    here: HashMap<PathBuf, Trust>,
}

impl Answers {
    /// What has been said about `folder`, here or in the record at `file`.
    pub(crate) fn of(&self, folder: &Path, file: Option<&Path>) -> Trust {
        if let Some(said) = self.here.get(folder) {
            return *said;
        }
        file.and_then(|file| read(file).remove(folder))
            .unwrap_or(Trust::Unknown)
    }

    /// Say `trust` about `folder`. `Trusted` and `Never` go into the record
    /// too, when there is one; `NotNow` lasts this session only.
    pub(crate) fn say(
        &mut self,
        folder: &Path,
        trust: Trust,
        file: Option<&Path>,
    ) -> io::Result<()> {
        self.here.insert(folder.to_path_buf(), trust);
        let Some(file) = file else {
            return Ok(());
        };
        // A path with a line break in it would be read back as two folders,
        // the second of the path's own choosing: it lasts this session only.
        if spans_lines(folder) {
            return Ok(());
        }
        let mut kept = read(file);
        match trust {
            Trust::Trusted | Trust::Never => {
                kept.insert(folder.to_path_buf(), trust);
            }
            Trust::NotNow | Trust::Unknown => return Ok(()),
        }
        write(file, &kept)
    }

    /// Forget whatever was said about `folder`, here and in the record.
    /// Whether anything had been said is the answer.
    pub(crate) fn forget(&mut self, folder: &Path, file: Option<&Path>) -> io::Result<bool> {
        let mut had = self
            .here
            .remove(folder)
            .is_some_and(|said| said != Trust::Unknown);
        if let Some(file) = file {
            let mut kept = read(file);
            if kept.remove(folder).is_some() {
                had = true;
                // A record that cannot be written still says the old answer:
                // this session asks again all the same.
                if let Err(err) = write(file, &kept) {
                    self.here.insert(folder.to_path_buf(), Trust::Unknown);
                    return Err(err);
                }
            }
        }
        Ok(had)
    }
}

/// **Every folder the record at `file` trusts**: what git's reading calls
/// are told when a session starts, so a folder trusted in an earlier one is
/// read as git means it from the first call.
pub(crate) fn trusted_in(file: &Path) -> Vec<PathBuf> {
    read(file)
        .into_iter()
        .filter(|(_, trust)| *trust == Trust::Trusted)
        .map(|(folder, _)| folder)
        .collect()
}

/// Whether a path holds a line break, which the record's one-folder-a-line
/// cannot carry.
fn spans_lines(path: &Path) -> bool {
    path.to_string_lossy().contains(['\n', '\r'])
}

/// The record, or nothing when there is none or it cannot be read.
fn read(file: &Path) -> HashMap<PathBuf, Trust> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return HashMap::new();
    };
    text.lines()
        .filter_map(|line| {
            let (word, path) = line.split_once('\t')?;
            let trust = match word {
                "trust" => Trust::Trusted,
                "never" => Trust::Never,
                _ => return None,
            };
            Some((PathBuf::from(path), trust))
        })
        .collect()
}

/// Write the record whole, sorted so that two writes of the same answers are
/// the same file.
fn write(file: &Path, kept: &HashMap<PathBuf, Trust>) -> io::Result<()> {
    let mut lines: Vec<String> = kept
        .iter()
        .filter(|(path, _)| !spans_lines(path))
        .filter_map(|(path, trust)| {
            let word = match trust {
                Trust::Trusted => "trust",
                Trust::Never => "never",
                Trust::NotNow | Trust::Unknown => return None,
            };
            Some(format!("{word}\t{}", path.display()))
        })
        .collect();
    lines.sort();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    std::fs::write(file, text)
}

/// A path as the panel and the status line write it: under the home folder
/// as `~/…`.
pub(crate) fn shown(path: &Path) -> String {
    let full = path.display().to_string();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && full.starts_with(&home) => {
            format!("~{}", &full[home.len()..])
        }
        _ => full,
    }
}

/// **Whether git keeps this file**, so it came with the repository rather
/// than being made on this machine. No git, or no repository, is no.
///
/// Warning: **Asked as the editor reads any repository**
/// ([`yumete_core::vcs::reading_git`]), with the settings that name a
/// program off: this is asked while the folder is still unanswered for, and
/// a folder must not get a program run by the question about whether its
/// programs may run.
pub(crate) fn tracked(file: &Path) -> bool {
    let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else {
        return false;
    };
    yumete_core::vcs::reading_git(dir)
        .arg("-C")
        .arg(dir)
        .args(["ls-files", "--error-unmatch", "--"])
        .arg(name)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yumete-trust-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_answer_is_kept_by_the_folders_path_and_only_yes_and_never_last() {
        let dir = scratch("kept");
        let file = dir.join(FILE);
        let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
        let mut answers = Answers::default();
        assert_eq!(
            answers.of(&a, Some(&file)),
            Trust::Unknown,
            "nothing said yet"
        );
        answers.say(&a, Trust::Trusted, Some(&file)).unwrap();
        answers.say(&b, Trust::Never, Some(&file)).unwrap();
        answers.say(&c, Trust::NotNow, Some(&file)).unwrap();
        assert_eq!(
            answers.of(&c, Some(&file)),
            Trust::NotNow,
            "this session remembers n"
        );

        // The next session reads the record alone.
        let next = Answers::default();
        assert_eq!(next.of(&a, Some(&file)), Trust::Trusted);
        assert_eq!(next.of(&b, Some(&file)), Trust::Never);
        assert_eq!(
            next.of(&c, Some(&file)),
            Trust::Unknown,
            "n asks again next time"
        );
        assert_eq!(
            next.of(&dir.join("a-moved"), Some(&file)),
            Trust::Unknown,
            "a folder somewhere else is another folder"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn forgetting_asks_again_and_says_whether_anything_was_kept() {
        let dir = scratch("forget");
        let file = dir.join(FILE);
        let a = dir.join("a");
        let mut answers = Answers::default();
        answers.say(&a, Trust::Never, Some(&file)).unwrap();
        assert!(answers.forget(&a, Some(&file)).unwrap());
        assert_eq!(Answers::default().of(&a, Some(&file)), Trust::Unknown);
        assert!(
            !answers.forget(&a, Some(&file)).unwrap(),
            "nothing left to forget"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_whose_path_holds_a_line_break_is_never_written_to_the_record() {
        let dir = scratch("lines");
        let file = dir.join(FILE);
        let other = dir.join("other");
        let forged = dir.join(format!("x\ntrust\t{}", other.display()));
        let mut answers = Answers::default();
        answers.say(&forged, Trust::Never, Some(&file)).unwrap();
        answers
            .say(&dir.join("plain"), Trust::Never, Some(&file))
            .unwrap();
        assert_eq!(
            answers.of(&forged, Some(&file)),
            Trust::Never,
            "this session"
        );
        let next = Answers::default();
        assert_eq!(
            next.of(&other, Some(&file)),
            Trust::Unknown,
            "nothing forged"
        );
        assert_eq!(next.of(&forged, Some(&file)), Trust::Unknown);
        assert_eq!(next.of(&dir.join("plain"), Some(&file)), Trust::Never);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_that_keeps_nothing_still_remembers_its_answers() {
        let a = PathBuf::from("/nowhere/a");
        let mut answers = Answers::default();
        answers.say(&a, Trust::Trusted, None).unwrap();
        assert_eq!(answers.of(&a, None), Trust::Trusted);
    }
}
