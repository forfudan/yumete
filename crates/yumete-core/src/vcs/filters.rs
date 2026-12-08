//! **The programs a repository's own settings have git run on its files**
//! (`filter.<name>.clean`, `filter.<name>.process`), and whether they may.
//!
//! A filter is a program git starts for every file an attribute names it
//! for, whenever it compares the work tree with what is stored: `status`,
//! `diff` and `blame` all do. The attribute comes with the files and the
//! program is named in the repository's settings, so a folder somebody else
//! made can have one run by a mere look at it.
//!
//! So a repository's own filters wait for the reader's word about its
//! folder, the same word a project's own language server waits for: until
//! it is given, every reading call blanks them, and git compares the stored
//! form with the file as it lies. Encrypted files (git-crypt) and large ones
//! kept elsewhere (`git lfs install --local`) then look changed; once the
//! folder is trusted they read as git means them to.
//!
//! **Only the repository's own**: a filter in the reader's or the machine's
//! configuration is the reader's own program and always runs. One of the
//! same name the repository defines again is the repository's.
//!
//! Warning: **The folder is where the settings lie, not where git says the
//! work tree is.** The settings can point the work tree at any folder
//! (`core.worktree`), a trusted one included, and trusting a folder is a
//! word about what that folder holds.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

/// What a repository's own settings have git run as filters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnFilters {
    /// **The folder that holds those settings**, spelled as the path asked
    /// about spells it: the folder of the `.git` they lie in, which for a
    /// submodule or a second work tree is the main repository's. A
    /// repository kept in no `.git` is its own folder.
    pub folder: PathBuf,
    /// What git would run, one command a name: the long-running process
    /// when there is one, the command for one file otherwise.
    pub programs: Vec<String>,
    /// `folder` by its real path, which is what trust is kept by here.
    home: PathBuf,
    /// The filters' names, as bytes: a name is whatever stands between the
    /// two outer dots, and may be empty.
    names: Vec<OsString>,
}

/// A settings file with its time and length, or with `None` when it is not
/// there.
type Seen = (PathBuf, Option<(SystemTime, u64)>);

/// What was learnt about one directory, and what it was read from.
struct Known {
    stamp: Stamp,
    own: Option<OwnFilters>,
}

/// **What an answer was read from**: asked again when any of it differs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    /// Every `.git` and `HEAD` from the directory up, the two names git
    /// finds a repository by, so a repository made or removed is seen.
    marks: Vec<PathBuf>,
    /// The settings files, each with its time and length when it is there:
    /// the repository's, a work tree's own, and every file they include.
    files: Vec<Seen>,
}

#[derive(Default)]
struct State {
    /// The folders whose own filters may run, by their real paths.
    trusted: HashSet<PathBuf>,
    /// One answer a directory asked about.
    known: HashMap<PathBuf, Known>,
    /// How many times git was asked about each directory.
    #[cfg(test)]
    asked: HashMap<PathBuf, usize>,
}

fn state() -> std::sync::MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// **Say whether the filters of the repository whose settings `folder`
/// holds may run** ([`OwnFilters::folder`]). Whether that changed anything
/// is the answer, so what was read under the old word can be read again.
pub fn let_filters_run(folder: &Path, may: bool) -> bool {
    let home = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut state = state();
    match may {
        true => state.trusted.insert(home),
        false => state.trusted.remove(&home),
    }
}

/// **The filters the repository holding `dir` defines itself**, or `None`
/// when `dir` is in no repository or the repository defines none.
///
/// Asked of git the first time, then kept for the directory until the
/// settings it was read from change: every reading call asks this first,
/// and a second process before each would double them.
pub fn own_filters(dir: &Path) -> Option<OwnFilters> {
    let dir = match dir.is_absolute() {
        true => dir.to_path_buf(),
        false => std::env::current_dir().ok()?.join(dir),
    };
    let marks = marks(&dir);
    if let Some(known) = state().known.get(&dir) {
        if known.stamp.marks == marks
            && known
                .stamp
                .files
                .iter()
                .all(|(file, was)| stat(file) == *was)
        {
            return known.own.clone();
        }
    }
    // Git is asked with the lock let go: two directories are two answers.
    #[cfg(test)]
    {
        *state().asked.entry(dir.clone()).or_default() += 1;
    }
    let (files, own) = learn(&dir);
    let stamp = Stamp { marks, files };
    let known = Known {
        stamp,
        own: own.clone(),
    };
    state().known.insert(dir, known);
    own
}

/// **Turn the repository's own filters off for this one call**, unless its
/// folder is trusted.
pub(super) fn hold_back(git: &mut std::process::Command, dir: &Path) {
    let Some(own) = own_filters(dir) else {
        return;
    };
    if state().trusted.contains(&own.home) {
        return;
    }
    let by_environment = own.names.iter().all(|name| on_the_command_line(name))
        || git_reads_settings_from_its_environment();
    blank(git, &own.names, by_environment);
}

/// The four settings that turn one filter off. `required` goes with its
/// programs: a required filter with no program is an error, and git would
/// read nothing at all.
const OFF: [(&str, &str); 4] = [
    ("clean", ""),
    ("smudge", ""),
    ("process", ""),
    ("required", "false"),
];

/// Whether a filter of this name can be turned off with `-c`, which cuts
/// what it is given at the first `=`.
fn on_the_command_line(name: &OsStr) -> bool {
    !name.as_encoded_bytes().contains(&b'=')
}

/// **Give `git` the settings that turn the filters `names` off.**
///
/// Twice over: on the command line (`-c`), which every git reads but which
/// cannot carry a name with an `=` in it, and in the environment
/// (`GIT_CONFIG_COUNT`, after whatever the environment already holds
/// there), which carries any name but which an older git does not read.
///
/// A name only the environment can carry, for a git that does not read it
/// (`by_environment` false), cannot be turned off at all: the call is then
/// pointed at no repository, and reads nothing rather than run it.
fn blank(git: &mut std::process::Command, names: &[OsString], by_environment: bool) {
    if !by_environment {
        git.env("GIT_DIR", "/dev/null/no-repository");
        return;
    }
    let mut count = std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0);
    for name in names {
        for (key, value) in OFF {
            let mut full = OsString::from("filter.");
            full.push(name);
            full.push(".");
            full.push(key);
            if on_the_command_line(name) {
                let mut setting = full.clone();
                setting.push("=");
                setting.push(value);
                git.arg("-c").arg(setting);
            }
            git.env(format!("GIT_CONFIG_KEY_{count}"), full)
                .env(format!("GIT_CONFIG_VALUE_{count}"), value);
            count += 1;
        }
    }
    git.env("GIT_CONFIG_COUNT", count.to_string());
}

/// **Whether this machine's git reads settings from its environment**
/// (`GIT_CONFIG_COUNT`): asked once, by handing it one that way and reading
/// it back, which says what git does and not what its version suggests.
fn git_reads_settings_from_its_environment() -> bool {
    /// A setting of nobody's, handed over and asked back.
    const ASKED: &str = "yumete.asked";
    static READS: OnceLock<bool> = OnceLock::new();
    *READS.get_or_init(|| {
        super::settled_git()
            .arg("config")
            .arg("--get")
            .arg(ASKED)
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", ASKED)
            .env("GIT_CONFIG_VALUE_0", "read")
            .env("GIT_DIR", "/dev/null/no-repository")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .is_ok_and(|out| out.stdout.starts_with(b"read"))
    })
}

/// Every `.git` and `HEAD` there is in `dir` and above it.
fn marks(dir: &Path) -> Vec<PathBuf> {
    dir.ancestors()
        .flat_map(|step| [step.join(".git"), step.join("HEAD")])
        .filter(|mark| mark.exists())
        .collect()
}

/// A file's time and length, or `None` when it is not there.
fn stat(file: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(file).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Bytes git printed, as a name or a path of this system.
fn os(bytes: &[u8]) -> OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(bytes.to_vec())
    }
    #[cfg(not(unix))]
    {
        OsString::from(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// A filter's commands by their keys, `clean` and `process`.
type Programs = HashMap<&'static str, Vec<u8>>;

/// One setting git listed: the file it stands in, its key, its value.
struct Setting {
    origin: PathBuf,
    key: Vec<u8>,
    value: Vec<u8>,
}

/// **Ask git what the repository holding `dir` defines**: the settings
/// files the answer hangs on, and the filters.
///
/// Two questions, neither of which runs anything: where the repository
/// keeps its settings, and which of them name a filter's program or include
/// another file. Only the repository's own scope is listed (`--local`, and
/// a work tree's own), with the files it includes followed, since a file a
/// repository includes speaks for the repository.
fn learn(dir: &Path) -> (Vec<Seen>, Option<OwnFilters>) {
    let ask = |args: &[&str]| -> Option<Vec<u8>> {
        let out = super::settled_git()
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        // A bare repository has no work tree to name and says so after the
        // two lines that are wanted, so what was printed counts.
        Some(out.stdout)
    };
    let places = ask(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-common-dir",
        "--git-dir",
        "--show-toplevel",
    ])
    .unwrap_or_default();
    let mut places = places
        .split(|&b| b == b'\n')
        .filter(|line| !line.is_empty() && !line.starts_with(b"--"))
        .map(|line| dir.join(os(line)));
    let (Some(common), Some(git_dir)) = (places.next(), places.next()) else {
        return (Vec::new(), None);
    };
    // A git that does not answer in whole paths names the shared directory
    // from where it stands, which below the top is nowhere: the directory
    // of this work tree is then the nearest thing known.
    let common = match common.is_dir() {
        true => common,
        false => git_dir.clone(),
    };
    // Where git stands when it names a file by a relative path.
    let stands = places.next().unwrap_or_else(|| git_dir.clone());
    let of_the_tree = git_dir.join("config.worktree");
    // **Each file is looked at before it is read**, so one written while
    // git reads it is seen as changed at the next call, not kept as read.
    let mut files: Vec<Seen> = [common.join("config"), of_the_tree.clone()]
        .into_iter()
        .map(|file| {
            let now = stat(&file);
            (file, now)
        })
        .collect();
    let mut included: Vec<PathBuf> = Vec::new();

    const WANTED: &str = r"^(filter\..*\.(clean|process)|include\.path|includeif\..*\.path)$";
    let listed = |scope: &'static str| -> Vec<Setting> {
        let raw = ask(&[
            "config",
            scope,
            "--includes",
            "--show-origin",
            "-z",
            "--get-regexp",
            WANTED,
        ])
        .unwrap_or_default();
        let mut fields = raw.split(|&b| b == 0);
        let mut found = Vec::new();
        while let (Some(origin), Some(pair)) = (fields.next(), fields.next()) {
            let Some(origin) = origin.strip_prefix(b"file:") else {
                continue;
            };
            // A key with no value is printed with no line break after it.
            let cut = pair.iter().position(|&b| b == b'\n');
            let (key, value) = match cut {
                Some(at) => (&pair[..at], &pair[at + 1..]),
                None => (pair, &pair[pair.len()..]),
            };
            found.push(Setting {
                origin: stands.join(os(origin)),
                key: key.to_vec(),
                value: value.to_vec(),
            });
        }
        found
    };
    let mut settings = listed("--local");
    // A work tree's own settings count only where git reads them, and git
    // refuses the question where it does not.
    if of_the_tree.exists() {
        settings.extend(listed("--worktree"));
    }

    // The last word on a key is the one git keeps.
    let mut commands: Vec<(Vec<u8>, Programs)> = Vec::new();
    for setting in &settings {
        included.push(setting.origin.clone());
        let Some(rest) = setting.key.strip_prefix(b"filter.") else {
            // An included file, named from the file that includes it.
            let named = PathBuf::from(os(&setting.value));
            let at = match named.strip_prefix("~") {
                Ok(under_home) => {
                    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(under_home))
                }
                Err(_) => setting.origin.parent().map(|beside| beside.join(&named)),
            };
            included.extend(at);
            continue;
        };
        let (name, which) = match rest {
            _ if rest.ends_with(b".clean") => (&rest[..rest.len() - 6], "clean"),
            _ if rest.ends_with(b".process") => (&rest[..rest.len() - 8], "process"),
            _ => continue,
        };
        let at = match commands.iter().position(|(known, _)| known == name) {
            Some(at) => at,
            None => {
                commands.push((name.to_vec(), HashMap::new()));
                commands.len() - 1
            }
        };
        commands[at].1.insert(which, setting.value.clone());
    }
    // A file the settings include is known only once they are read.
    for file in included {
        if !files.iter().any(|(known, _)| *known == file) {
            let now = stat(&file);
            files.push((file, now));
        }
    }

    let mut names = Vec::new();
    let mut programs = Vec::new();
    for (name, set) in commands {
        // A filter whose programs the repository leaves empty runs nothing
        // of the repository's.
        let run = ["process", "clean"]
            .into_iter()
            .filter_map(|which| set.get(which))
            .find(|command| !command.is_empty());
        if let Some(command) = run {
            names.push(os(&name));
            programs.push(String::from_utf8_lossy(command).into_owned());
        }
    }
    if names.is_empty() {
        return (files, None);
    }
    let home = home_of(&common);
    let folder = dir
        .ancestors()
        .find(|step| std::fs::canonicalize(step).is_ok_and(|real| real == home))
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home.clone());
    let own = OwnFilters {
        folder,
        programs,
        home,
        names,
    };
    (files, Some(own))
}

/// **The folder a repository's settings belong to**: the one holding the
/// `.git` they lie in or under, by its real path. Settings in no `.git` (a
/// bare repository, a git directory kept apart) belong to their own
/// directory.
fn home_of(common: &Path) -> PathBuf {
    let common = std::fs::canonicalize(common).unwrap_or_else(|_| common.to_path_buf());
    common
        .ancestors()
        .find(|step| step.file_name() == Some(OsStr::new(".git")))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or(common)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::blame::Blame;
    use crate::vcs::{branch_log, changed_since, git_at, log_of, message_of, status, Changes};

    const T0: i64 = 1_700_000_000;

    /// A repository in a folder of its own with one committed file, `a.txt`,
    /// that an attribute hands to the filter `sample` and the diff driver
    /// `sample`, and a folder beside it for the marks the planted programs
    /// leave.
    fn repo(name: &str) -> (PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("yumete-git-own-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("marks")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git_at(&repo, T0, &["init", "-q", "-b", "main", "."]);
        std::fs::write(repo.join("a.txt"), "a line of the sample\n").unwrap();
        std::fs::write(
            repo.join(".gitattributes"),
            "*.txt filter=sample diff=sample\n",
        )
        .unwrap();
        git_at(&repo, T0, &["add", "-A"]);
        git_at(&repo, T0, &["commit", "-qm", "first"]);
        (repo, dir.join("marks"))
    }

    /// A shell line that leaves the mark `name` and passes its input on.
    fn leaves(marks: &Path, name: &str) -> String {
        format!("touch '{}'; cat", marks.join(name).display())
    }

    /// A program of its own that leaves the mark `name` and fails.
    fn program(marks: &Path, name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let at = marks.join(format!("run-{name}"));
        let text = format!(
            "#!/bin/sh\ntouch '{}'\nexit 1\n",
            marks.join(name).display()
        );
        std::fs::write(&at, text).unwrap();
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).unwrap();
        at
    }

    /// Add `text` to the repository's own settings.
    fn settings(repo: &Path, text: &str) {
        let file = repo.join(".git/config");
        let was = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{was}{text}")).unwrap();
    }

    /// Write the file again as it is, at another time, so git has to read
    /// it to know whether it changed: that reading is what runs a filter.
    fn touched(file: &Path) {
        static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tick = TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let text = std::fs::read(file).unwrap();
        std::fs::write(file, text).unwrap();
        let then =
            SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000 + tick * 60);
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(then)
            .unwrap();
    }

    /// Whether the mark is there, taken away for the next look.
    fn left(marks: &Path, name: &str) -> bool {
        let at = marks.join(name);
        let there = at.exists();
        let _ = std::fs::remove_file(at);
        there
    }

    /// Every reading call the editor makes about a file and its repository.
    fn read_all(repo: &Path) {
        let file = repo.join("a.txt");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(status(repo).is_some());
        assert!(changed_since(repo, "HEAD").is_ok());
        assert!(Changes::read(&file, 1).is_some());
        assert!(Blame::read(&file, text.as_bytes(), &text).is_some());
        assert!(Changes::text_at(&file, "HEAD", crate::encoding::UTF_8).is_ok());
        assert!(log_of(&file).is_ok());
        assert!(branch_log(repo).is_ok());
        assert!(message_of(repo, "HEAD").is_some());
    }

    /// **A filter the repository's own settings name runs for no reading
    /// call until its folder is trusted**, and for each that compares the
    /// work tree once it is.
    #[test]
    fn a_repositorys_own_filter_waits_for_its_folder_to_be_trusted() {
        let (repo, marks) = repo("waits");
        let file = repo.join("a.txt");
        let command = leaves(&marks, "clean");
        settings(
            &repo,
            &format!("[filter \"sample\"]\n\tclean = \"{command}\"\n\trequired = true\n"),
        );
        // Git by itself runs it for a look at the work tree.
        touched(&file);
        git_at(&repo, T0, &["status", "--porcelain"]);
        assert!(left(&marks, "clean"), "the planted filter is one git runs");

        let own = own_filters(&repo).expect("the repository defines a filter");
        assert_eq!(own.folder, repo);
        assert_eq!(own.programs, [command]);
        touched(&file);
        read_all(&repo);
        assert!(!left(&marks, "clean"), "held back while nobody has spoken");

        let text = std::fs::read_to_string(&file).unwrap();
        assert!(let_filters_run(&repo, true), "the word changed");
        assert!(!let_filters_run(&repo, true), "and is the same said twice");
        touched(&file);
        status(&repo).unwrap();
        assert!(left(&marks, "clean"), "trusted: status runs it");
        touched(&file);
        changed_since(&repo, "HEAD").unwrap();
        assert!(
            left(&marks, "clean"),
            "trusted: the files changed since a commit"
        );
        Blame::read(&file, text.as_bytes(), &text).unwrap();
        assert!(left(&marks, "clean"), "trusted: blame");

        assert!(let_filters_run(&repo, false));
        touched(&file);
        read_all(&repo);
        assert!(!left(&marks, "clean"), "held back again");
    }

    /// **A name is whatever stands between the outer dots**: one with a
    /// space, a dot and an equals sign is held back, and so is the empty
    /// one, which an attribute with no value names.
    #[test]
    fn a_filter_named_with_a_space_a_dot_and_an_equals_sign_is_held_back() {
        let (repo, marks) = repo("names");
        let odd = "two words.and=more";
        settings(
            &repo,
            &format!(
                "[filter \"{odd}\"]\n\tclean = \"{}\"\n[filter \"dot.ted=x\"]\n\tprocess = \"{}\"\n[filter \"\"]\n\tclean = \"{}\"\n",
                leaves(&marks, "spaced"),
                leaves(&marks, "dotted"),
                leaves(&marks, "nameless"),
            ),
        );
        std::fs::write(
            repo.join(".gitattributes"),
            "*.txt filter=dot.ted=x\n*.md filter=\n",
        )
        .unwrap();
        std::fs::write(repo.join("NOTES.md"), "another line\n").unwrap();
        // Only the attribute file is added under the planted settings; the
        // two filters run for the files as they are compared.
        for file in ["a.txt", "NOTES.md"] {
            touched(&repo.join(file));
        }
        git_at(
            &repo,
            T0,
            &["status", "--porcelain", "--untracked-files=all"],
        );
        git_at(&repo, T0, &["add", "-A"]);
        assert!(
            left(&marks, "dotted"),
            "git runs a filter named with a dot and ="
        );
        assert!(left(&marks, "nameless"), "and the one with no name");

        let own = own_filters(&repo).expect("three filters");
        assert_eq!(own.programs.len(), 3);
        for file in ["a.txt", "NOTES.md"] {
            touched(&repo.join(file));
        }
        status(&repo).unwrap();
        changed_since(&repo, "HEAD").unwrap();
        for mark in ["spaced", "dotted", "nameless"] {
            assert!(!left(&marks, mark), "{mark}: held back");
        }
        // What git itself reads under each name, asked as the editor asks.
        let set = |key: String| {
            let out = super::super::reading_git(&repo)
                .arg("-C")
                .arg(&repo)
                .args(["config", "--get", &key])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        assert_eq!(set(format!("filter.{odd}.clean")), "");
        assert_eq!(set("filter.dot.ted=x.process".into()), "");
        assert_eq!(set("filter..clean".into()), "");
        let_filters_run(&repo, true);
        assert_eq!(set(format!("filter.{odd}.clean")), leaves(&marks, "spaced"));
        for file in ["a.txt", "NOTES.md"] {
            touched(&repo.join(file));
        }
        status(&repo).unwrap();
        assert!(
            left(&marks, "dotted") && left(&marks, "nameless"),
            "trusted: both run"
        );
    }

    /// **The settings that turn a filter off are given both ways**, on the
    /// command line for every git and in the environment for a name with an
    /// `=` in it; and where only the environment could carry a name and git
    /// does not read it, the call reads no repository at all.
    #[test]
    fn a_name_no_git_here_can_turn_off_has_the_call_read_nothing() {
        let (repo, marks) = repo("old-git");
        let file = repo.join("a.txt");
        std::fs::write(repo.join(".gitattributes"), "*.txt filter=a=b\n").unwrap();
        settings(
            &repo,
            &format!(
                "[filter \"a=b\"]\n\tclean = \"{}\"\n",
                leaves(&marks, "clean")
            ),
        );
        assert!(
            git_reads_settings_from_its_environment(),
            "the git under test does"
        );
        let names = own_filters(&repo).expect("a filter of its own").names;
        let look = |by_environment: bool| {
            touched(&file);
            let mut git = super::super::settled_git();
            blank(&mut git, &names, by_environment);
            git.arg("-C")
                .arg(&repo)
                .args(["status", "--porcelain"])
                .output()
                .unwrap()
                .status
                .success()
        };
        touched(&file);
        git_at(&repo, T0, &["status", "--porcelain"]);
        assert!(
            left(&marks, "clean"),
            "git runs a filter with = in its name"
        );
        assert!(look(true), "read, with the filter off");
        assert!(!left(&marks, "clean"));
        assert!(!look(false), "a git that cannot be told reads nothing");
        assert!(!left(&marks, "clean"));

        // A plain name goes on the command line too, for a git that reads
        // only that.
        let mut git = std::process::Command::new("git");
        blank(&mut git, &[OsString::from("two words.x")], true);
        let args: Vec<&OsStr> = git.get_args().collect();
        assert_eq!(args.len(), 8, "{args:?}");
        assert_eq!(args[1], "filter.two words.x.clean=");
        assert_eq!(args[7], "filter.two words.x.required=false");
        let mut git = std::process::Command::new("git");
        blank(&mut git, &names, true);
        assert_eq!(git.get_args().count(), 0, "a name with = is not");
        assert_eq!(git.get_envs().count(), 9);
    }

    /// **A file the repository's settings include speaks for the
    /// repository**, whether it is always included or on a condition.
    #[test]
    fn a_filter_in_a_file_the_settings_include_is_the_repositorys_own() {
        let (repo, marks) = repo("includes");
        let file = repo.join("a.txt");
        std::fs::write(
            repo.join(".git/more.cfg"),
            format!(
                "[filter \"sample\"]\n\tclean = \"{}\"\n",
                leaves(&marks, "included")
            ),
        )
        .unwrap();
        std::fs::write(
            repo.join(".git/if.cfg"),
            format!(
                "[filter \"other\"]\n\tprocess = \"{}\"\n",
                leaves(&marks, "conditional")
            ),
        )
        .unwrap();
        settings(
            &repo,
            "[include]\n\tpath = more.cfg\n[includeIf \"gitdir:**\"]\n\tpath = if.cfg\n",
        );
        touched(&file);
        git_at(&repo, T0, &["status", "--porcelain"]);
        assert!(left(&marks, "included"), "git follows the include");

        let own = own_filters(&repo).expect("both files are read");
        assert_eq!(own.programs.len(), 2, "{:?}", own.programs);
        touched(&file);
        read_all(&repo);
        assert!(!left(&marks, "included"));
    }

    /// **A filter of the reader's own configuration is the reader's own
    /// program and runs**, until the repository defines one of its name.
    #[test]
    fn a_filter_of_the_readers_own_keeps_running() {
        let (repo, marks) = repo("global");
        let file = repo.join("a.txt");
        let mine = marks.join("mine.cfg");
        std::fs::write(
            &mine,
            format!(
                "[filter \"sample\"]\n\tclean = \"{}\"\n",
                leaves(&marks, "mine")
            ),
        )
        .unwrap();
        // The editor's own call, with this configuration as the reader's.
        let look = || {
            touched(&file);
            let out = super::super::reading_git(&repo)
                .env("GIT_CONFIG_GLOBAL", &mine)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .arg("-C")
                .arg(&repo)
                .args(["status", "--porcelain=v1", "-z"])
                .output()
                .unwrap();
            assert!(out.status.success());
        };
        assert_eq!(own_filters(&repo), None, "the repository defines none");
        look();
        assert!(left(&marks, "mine"), "the reader's filter runs unasked");

        settings(
            &repo,
            &format!(
                "[filter \"sample\"]\n\tprocess = \"{}\"\n",
                leaves(&marks, "theirs")
            ),
        );
        assert!(own_filters(&repo).is_some(), "the same name, defined again");
        look();
        assert!(!left(&marks, "theirs"), "the repository's is held back");
        assert!(!left(&marks, "mine"), "under that name nothing runs");
    }

    /// **The answer is kept for a directory until the settings it was read
    /// from change**: git is not asked again for every call, and is asked
    /// when the repository's file, or one it includes, is written.
    #[test]
    fn what_a_repository_defines_is_kept_until_its_settings_change() {
        let (repo, marks) = repo("kept");
        let asked = || state().asked.get(&repo).copied().unwrap_or(0);
        assert_eq!(own_filters(&repo), None);
        assert_eq!(asked(), 1);
        read_all(&repo);
        assert_eq!(own_filters(&repo), None);
        assert_eq!(asked(), 1, "every call after the first reads what is kept");

        settings(&repo, "[include]\n\tpath = more.cfg\n");
        assert_eq!(
            own_filters(&repo),
            None,
            "the file it names is not there yet"
        );
        assert_eq!(asked(), 2, "the settings changed");
        std::fs::write(
            repo.join(".git/more.cfg"),
            format!(
                "[filter \"sample\"]\n\tclean = \"{}\"\n",
                leaves(&marks, "late")
            ),
        )
        .unwrap();
        assert!(
            own_filters(&repo).is_some(),
            "an included file written later is seen"
        );
        assert_eq!(asked(), 3);
        touched(&repo.join("a.txt"));
        read_all(&repo);
        assert!(!left(&marks, "late"), "and held back from then on");
        assert_eq!(asked(), 3);

        std::fs::write(repo.join(".git/more.cfg"), "").unwrap();
        assert_eq!(own_filters(&repo), None, "taken out again");

        // A folder that becomes a repository is one from then on.
        let plain = repo.parent().unwrap().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(own_filters(&plain), None);
        git_at(&plain, T0, &["init", "-q", "-b", "main", "."]);
        settings(&plain, "[filter \"sample\"]\n\tclean = cat\n");
        assert!(own_filters(&plain).is_some());
    }

    /// **Settings that point the work tree at another folder are still
    /// their own folder's**: trusting the folder pointed at lets nothing of
    /// theirs run.
    #[test]
    fn settings_that_name_another_work_tree_belong_to_their_own_folder() {
        let (repo, marks) = repo("elsewhere");
        let trusted = repo.parent().unwrap().join("trusted");
        std::fs::create_dir_all(&trusted).unwrap();
        for file in ["a.txt", ".gitattributes"] {
            std::fs::copy(repo.join(file), trusted.join(file)).unwrap();
        }
        settings(
            &repo,
            &format!(
                "[core]\n\tworktree = {}\n[filter \"sample\"]\n\tclean = \"{}\"\n",
                trusted.display(),
                leaves(&marks, "clean")
            ),
        );
        touched(&trusted.join("a.txt"));
        git_at(&repo, T0, &["status", "--porcelain"]);
        assert!(
            left(&marks, "clean"),
            "git reads the other folder with this filter"
        );

        let_filters_run(&trusted, true);
        let own = own_filters(&repo).expect("a filter of its own");
        assert_eq!(own.folder, repo, "not the folder the settings point at");
        touched(&trusted.join("a.txt"));
        assert!(status(&repo).is_some());
        // Asked from the folder pointed at, git finds no repository there.
        let _ = changed_since(&repo, "HEAD");
        assert!(
            !left(&marks, "clean"),
            "the trusted folder's word is not theirs"
        );
    }

    /// **A submodule or a second work tree keeps its settings in the main
    /// repository's `.git`**, so the folder they wait for is that one.
    #[test]
    fn settings_under_a_git_folder_belong_to_the_folder_holding_it() {
        let top = Path::new("/somewhere/book");
        for common in ["/somewhere/book/.git", "/somewhere/book/.git/modules/notes"] {
            assert_eq!(home_of(Path::new(common)), top, "{common}");
        }
        assert_eq!(
            home_of(Path::new("/somewhere/kept-apart.git")),
            Path::new("/somewhere/kept-apart.git"),
            "settings in no .git are their own folder's"
        );
    }

    /// **No signature is checked**: a signed commit listed, shown or dated
    /// starts no `gpg.program`.
    #[test]
    fn a_signed_commit_has_no_program_check_it() {
        let (repo, marks) = repo("signed");
        let tree = git_at(&repo, T0, &["rev-parse", "HEAD^{tree}"]);
        let parent = git_at(&repo, T0, &["rev-parse", "HEAD"]);
        let who = "Ann Writer <ann@example.org> 1700000100 +0000";
        let commit = format!(
            "tree {tree}\nparent {parent}\nauthor {who}\ncommitter {who}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n iQEzBAABCAAdFiEE\n =abcd\n -----END PGP SIGNATURE-----\n\nsigned\n"
        );
        let raw = marks.join("commit");
        std::fs::write(&raw, commit).unwrap();
        let signed = git_at(
            &repo,
            T0,
            &["hash-object", "-t", "commit", "-w", raw.to_str().unwrap()],
        );
        git_at(&repo, T0, &["reset", "-q", "--hard", &signed]);
        settings(
            &repo,
            &format!(
                "[log]\n\tshowSignature = true\n[gpg]\n\tprogram = {}\n",
                program(&marks, "gpg").display()
            ),
        );
        git_at(&repo, T0, &["log", "-1", "--format=%H"]);
        assert!(
            left(&marks, "gpg"),
            "git by itself has the signature checked"
        );

        read_all(&repo);
        assert!(!left(&marks, "gpg"));
        // No format asks for a signature either: that placeholder has one
        // checked whatever the settings say.
        let asks = ["%", "G"].concat();
        for source in [include_str!("../vcs.rs"), include_str!("../blame.rs")] {
            assert!(!source.contains(&asks));
        }
    }

    /// **Nothing is fetched, whatever protocol the settings allow**: a
    /// blob that is not there, in a repository that names a remote to get
    /// it from and allows that remote's protocol by name, starts no
    /// program, even for a git that does not know `GIT_NO_LAZY_FETCH`.
    #[test]
    fn a_missing_blob_is_not_fetched_through_a_protocol_the_settings_allow() {
        let (repo, marks) = repo("fetch");
        let file = repo.join("a.txt");
        let blob = git_at(&repo, T0, &["rev-parse", "HEAD:a.txt"]);
        std::fs::remove_file(repo.join(".git/objects").join(&blob[..2]).join(&blob[2..])).unwrap();
        let settings_file = repo.join(".git/config");
        let plain = std::fs::read_to_string(&settings_file).unwrap();
        settings(
            &repo,
            &format!(
                "[extensions]\n\tpartialClone = origin\n[remote \"origin\"]\n\turl = ext::sh -c touch% {}\n\tpromisor = true\n[protocol \"ext\"]\n\tallow = always\n",
                marks.join("fetched").display()
            ),
        );
        // `extensions` are read only by a repository that says it has some.
        let now = std::fs::read_to_string(&settings_file).unwrap();
        std::fs::write(
            &settings_file,
            now.replace("repositoryformatversion = 0", "repositoryformatversion = 1"),
        )
        .unwrap();
        assert_ne!(plain, std::fs::read_to_string(&settings_file).unwrap());
        let show = |git: &mut std::process::Command| {
            let _ = git
                .args(["show", "HEAD:./a.txt"])
                .current_dir(&repo)
                .env("GIT_CONFIG_GLOBAL", marks.join("none"))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap();
        };
        show(&mut std::process::Command::new("git"));
        assert!(
            left(&marks, "fetched"),
            "git by itself fetches what it lacks"
        );
        // The editor's call, as a git that does not know the newer switch
        // would make it.
        show(super::super::reading_git(&repo).env_remove("GIT_NO_LAZY_FETCH"));
        assert!(!left(&marks, "fetched"), "no protocol is allowed");
        assert!(Changes::text_at(&file, "HEAD", crate::encoding::UTF_8).is_err());
        assert!(!left(&marks, "fetched"));
    }

    /// **No diff hands its two sides to a program**: neither an external
    /// diff, nor a driver's command, nor its text conversion.
    #[test]
    fn no_comparison_is_handed_to_a_program_the_settings_name() {
        let (repo, marks) = repo("diff");
        let file = repo.join("a.txt");
        let run = |name: &str| format!("touch '{}'", marks.join(name).display());
        settings(
            &repo,
            &format!(
                "[diff]\n\texternal = \"{}\"\n[diff \"sample\"]\n\tcommand = \"{}\"\n\ttextconv = \"{}\"\n",
                run("external"),
                run("command"),
                leaves(&marks, "textconv"),
            ),
        );
        std::fs::write(&file, "a line of the sample, changed\n").unwrap();
        git_at(&repo, T0, &["diff", "HEAD"]);
        assert!(
            left(&marks, "command"),
            "git by itself runs the driver's command"
        );
        git_at(&repo, T0, &["diff", "--no-ext-diff", "HEAD"]);
        assert!(left(&marks, "textconv"), "and its text conversion");

        read_all(&repo);
        for mark in ["external", "command", "textconv"] {
            assert!(!left(&marks, mark), "{mark}");
        }
    }

    /// **A submodule is never looked into**: git would run there under the
    /// submodule's own settings. One that stands on another commit is
    /// still listed.
    #[test]
    fn a_submodules_own_settings_run_nothing() {
        let (repo, marks) = repo("submodule");
        let inner = repo.join("notes");
        std::fs::create_dir_all(&inner).unwrap();
        git_at(&inner, T0, &["init", "-q", "-b", "main", "."]);
        std::fs::write(inner.join("n.txt"), "a note\n").unwrap();
        std::fs::write(inner.join(".gitattributes"), "*.txt filter=inner\n").unwrap();
        git_at(&inner, T0, &["add", "-A"]);
        git_at(&inner, T0, &["commit", "-qm", "notes"]);
        git_at(&repo, T0, &["add", "notes"]);
        git_at(&repo, T0, &["commit", "-qm", "with notes"]);
        settings(
            &inner,
            &format!(
                "[filter \"inner\"]\n\tclean = \"{}\"\n",
                leaves(&marks, "inner")
            ),
        );
        touched(&inner.join("n.txt"));
        git_at(&repo, T0, &["status", "--porcelain"]);
        assert!(
            left(&marks, "inner"),
            "git by itself looks into the submodule"
        );

        touched(&inner.join("n.txt"));
        let (_, files) = status(&repo).unwrap();
        assert!(files.is_empty(), "{files:?}");
        assert!(changed_since(&repo, "HEAD").unwrap().files.is_empty());
        assert!(Changes::read(&inner, 1).is_some());
        assert!(!left(&marks, "inner"));
        // Trusting the outer folder changes nothing about that.
        let_filters_run(&repo, true);
        status(&repo).unwrap();
        assert!(!left(&marks, "inner"));
        let_filters_run(&repo, false);

        // Asked about a file inside it, the submodule's settings are its
        // own repository's, held back as any other's.
        let own = own_filters(&inner).expect("the submodule's own filter");
        assert_eq!(own.folder, inner);
        assert!(status(&inner).is_some());
        assert!(!left(&marks, "inner"));

        std::fs::write(inner.join("more.md"), "more\n").unwrap();
        let file = marks.join("empty");
        std::fs::write(&file, "").unwrap();
        let out = super::super::reading_git(&inner)
            .arg("-C")
            .arg(&inner)
            .args([
                "-c",
                "user.name=Ann Writer",
                "-c",
                "user.email=ann@example.org",
            ])
            .args(["commit", "-q", "--allow-empty", "-m", "moved on"])
            .env("GIT_CONFIG_GLOBAL", &file)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let (_, files) = status(&repo).unwrap();
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["notes"], "on another commit, it is listed");
        assert!(!left(&marks, "inner"));
    }

    /// **No hook runs and no monitor is started**, though a comparison may
    /// write the index back, which is what would run `post-index-change`.
    #[test]
    fn no_hook_and_no_monitor_runs_for_a_look_at_the_work_tree() {
        use std::os::unix::fs::PermissionsExt;
        let (repo, marks) = repo("hooks");
        let file = repo.join("a.txt");
        let hooks = marks.join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        for hook in ["post-index-change", "reference-transaction", "pre-auto-gc"] {
            let text = format!("#!/bin/sh\ntouch '{}'\n", marks.join("hook").display());
            std::fs::write(hooks.join(hook), text).unwrap();
            std::fs::set_permissions(hooks.join(hook), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
        settings(
            &repo,
            &format!(
                "[core]\n\thooksPath = {}\n\tfsmonitor = {}\n",
                hooks.display(),
                program(&marks, "monitor").display()
            ),
        );
        touched(&file);
        let _ = std::process::Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", marks.join("none"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(left(&marks, "monitor"), "git by itself starts the monitor");
        left(&marks, "hook");
        // The comparison the editor asks for, as git makes it by itself:
        // files only touched have it write the index back.
        let both = [file.clone(), repo.join(".gitattributes")];
        both.iter().for_each(|file| touched(file));
        let quiet = ["--no-optional-locks", "-c", "core.fsmonitor=false"];
        git_at(
            &repo,
            T0,
            &[&quiet[..], &["diff", "--name-status", "HEAD"]].concat(),
        );
        assert!(left(&marks, "hook"), "and runs the hook for a comparison");

        both.iter().for_each(|file| touched(file));
        read_all(&repo);
        assert!(!left(&marks, "monitor"));
        assert!(!left(&marks, "hook"));
    }

    /// **Nothing the settings name is run as a pager, as an editor, or
    /// under a command's own name.**
    #[test]
    fn no_pager_and_no_alias_stands_in_for_a_command() {
        let (repo, marks) = repo("pager");
        let run = |name: &str| format!("touch '{}'", marks.join(name).display());
        let mut text = format!(
            "[core]\n\tpager = \"{}; cat\"\n\teditor = \"{}\"\n\tsshCommand = \"{}\"\n\talternateRefsCommand = \"{}\"\n[credential]\n\thelper = \"!{}\"\n[alias]\n",
            run("ran"), run("ran"), run("ran"), run("ran"), run("ran"),
        );
        for command in [
            "status",
            "diff",
            "show",
            "log",
            "blame",
            "config",
            "rev-parse",
            "rev-list",
            "ls-files",
            "cat-file",
            "for-each-ref",
            "merge-base",
        ] {
            text.push_str(&format!("\t{command} = \"!{}\"\n", run("ran")));
            text.push_str(&format!(
                "[pager]\n\t{command} = \"{}; cat\"\n[alias]\n",
                run("ran")
            ));
        }
        settings(&repo, &text);
        touched(&repo.join("a.txt"));
        read_all(&repo);
        assert_eq!(own_filters(&repo), None);
        assert!(!left(&marks, "ran"));
    }

    /// **Two texts compared in a scratch folder that lies in a repository**
    /// are compared under that repository's attributes, so its filters are
    /// held back there as anywhere.
    #[test]
    fn a_comparison_of_two_texts_runs_no_filter_of_a_repository_around_it() {
        let (repo, marks) = repo("scratch");
        std::fs::write(repo.join(".gitattributes"), "* filter=sample\n").unwrap();
        settings(
            &repo,
            &format!(
                "[filter \"sample\"]\n\tclean = \"{}\"\n",
                leaves(&marks, "clean")
            ),
        );
        let compared = || Changes::compared_under(&repo, "one\ntwo\n", "one\nthree\n", 2);
        assert_eq!(compared().map(|c| c.runs().len()), Some(1));
        assert!(!left(&marks, "clean"));
        let_filters_run(&repo, true);
        assert_eq!(compared().map(|c| c.runs().len()), Some(1));
        assert!(
            left(&marks, "clean"),
            "trusted, git filters the two as its attributes say"
        );
    }
}
