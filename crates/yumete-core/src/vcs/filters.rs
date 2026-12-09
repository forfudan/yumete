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
//! word about what that folder holds. Likewise a git directory of a work
//! tree's own can name any repository as the one it shares: what it brings
//! itself is the folder's that holds the `.git` pointing at it, unless the
//! shared repository lists it as one of its own work trees ([`learn`]).
//!
//! The hooks the configuration names are learnt here too, from the same
//! listing: every reading call turns each of them off by its name, whoever's
//! configuration names it and whatever has been said about the folder.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

/// What a repository's own settings have git run as filters, of the
/// settings one folder answers for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnFilters {
    /// **The folder that answers for those settings**, spelled as the path
    /// asked about spells it ([`learn`]): the folder of the `.git` they lie
    /// in, which for a submodule or a second work tree is the main
    /// repository's. A repository kept in no `.git` is its own folder.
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

/// **What the settings git reads for one directory name**, of what a
/// reading call must keep from running.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Learnt {
    /// The repository's own filters, one entry for each folder that
    /// answers for some of them.
    filters: Vec<OwnFilters>,
    /// **Every hook the configuration names** ([`HOOK_EVENTS`]), whoever's
    /// configuration it is: a reading call runs none, whatever the trust.
    hooks: Vec<OsString>,
}

/// What was learnt about one directory, and what it was read from.
struct Known {
    stamp: Stamp,
    learnt: Learnt,
}

/// **What an answer was read from**: asked again when any of it differs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    /// Every `.git` and `HEAD` from the directory up, the two names git
    /// finds a repository by, so a repository made or removed is seen.
    marks: Vec<PathBuf>,
    /// The files the answer was read from, each with its time and length
    /// when it is there: every settings file git read and every file they
    /// name, the reader's own where they would be, and the git directory's
    /// `HEAD` and pointers, which say which branch a condition sees and
    /// which repository is shared.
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

/// **Say whether the filters whose settings `folder` answers for may run**
/// ([`OwnFilters::folder`]). Whether that changed anything is the answer,
/// so what was read under the old word can be read again.
pub fn let_filters_run(folder: &Path, may: bool) -> bool {
    let home = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut state = state();
    match may {
        true => state.trusted.insert(home),
        false => state.trusted.remove(&home),
    }
}

/// **The filters the repository holding `dir` defines itself**, one entry
/// for each folder that answers for some of them: none when `dir` is in no
/// repository or the repository defines none.
///
/// Asked of git the first time, then kept for the directory until the
/// settings it was read from change: every reading call asks this first,
/// and a second process before each would double them.
pub fn own_filters(dir: &Path) -> Vec<OwnFilters> {
    learnt(dir).filters
}

/// What the settings git reads for `dir` name, kept as [`own_filters`]
/// keeps it.
fn learnt(dir: &Path) -> Learnt {
    let dir = match dir.is_absolute() {
        true => dir.to_path_buf(),
        false => match std::env::current_dir() {
            Ok(here) => here.join(dir),
            Err(_) => return Learnt::default(),
        },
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
            return known.learnt.clone();
        }
    }
    // Git is asked with the lock let go: two directories are two answers.
    #[cfg(test)]
    {
        *state().asked.entry(dir.clone()).or_default() += 1;
    }
    let (files, learnt) = learn(&dir);
    let stamp = Stamp { marks, files };
    let known = Known {
        stamp,
        learnt: learnt.clone(),
    };
    state().known.insert(dir, known);
    learnt
}

/// **Turn off, for this one call, every hook the configuration names, and
/// the repository's own filters of each folder not trusted.**
pub(super) fn hold_back(git: &mut std::process::Command, dir: &Path) {
    let learnt = learnt(dir);
    let filters: Vec<OsString> = {
        let state = state();
        learnt
            .filters
            .iter()
            .filter(|own| !state.trusted.contains(&own.home))
            .flat_map(|own| own.names.iter().cloned())
            .collect()
    };
    let settings = turned_off(&filters, &learnt.hooks);
    if settings.is_empty() {
        return;
    }
    let by_environment = settings.iter().all(|(key, _)| on_the_command_line(key))
        || git_reads_settings_from_its_environment();
    blank(git, &settings, by_environment);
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

/// **The events a reading call could reach**, each turned off whatever
/// hook stands for it ([`super::settled_git`]): writing the index back after
/// a comparison is `post-index-change`; the other two are a ref moved and
/// a repository tidied, which no reading call means to do and none may
/// start a program for if git ever does them on its own.
pub(super) const HOOK_EVENTS: [&str; 3] =
    ["post-index-change", "reference-transaction", "pre-auto-gc"];

/// **The settings that turn off the filters `filters` and the hooks
/// `hooks`**, each a whole key and its value.
fn turned_off(filters: &[OsString], hooks: &[OsString]) -> Vec<(OsString, &'static str)> {
    let key = |section: &str, name: &OsStr, var: &str| {
        let mut full = OsString::from(section);
        full.push(".");
        full.push(name);
        full.push(".");
        full.push(var);
        full
    };
    let mut settings: Vec<(OsString, &'static str)> = Vec::new();
    for name in filters {
        settings.extend(OFF.map(|(var, value)| (key("filter", name, var), value)));
    }
    for name in hooks {
        settings.push((key("hook", name, "enabled"), "false"));
    }
    settings
}

/// Whether a setting of this key can be given with `-c`, which cuts what
/// it is given at the first `=`.
fn on_the_command_line(key: &OsStr) -> bool {
    !key.as_encoded_bytes().contains(&b'=')
}

/// **Give `git` the settings `settings`.**
///
/// Twice over: on the command line (`-c`), which every git reads but which
/// cannot carry a key with an `=` in it, and in the environment
/// (`GIT_CONFIG_COUNT`, after whatever the environment already holds
/// there), which carries any key but which an older git does not read.
///
/// A key only the environment can carry, for a git that does not read it
/// (`by_environment` false), cannot be given at all: the call is then
/// pointed at no repository, and reads nothing rather than run what the
/// setting would have turned off.
fn blank(
    git: &mut std::process::Command,
    settings: &[(OsString, &'static str)],
    by_environment: bool,
) {
    if !by_environment {
        git.env("GIT_DIR", "/dev/null/no-repository");
        return;
    }
    let mut count = std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0);
    for (key, value) in settings {
        if on_the_command_line(key) {
            let mut setting = key.clone();
            setting.push("=");
            setting.push(value);
            git.arg("-c").arg(setting);
        }
        git.env(format!("GIT_CONFIG_KEY_{count}"), key)
            .env(format!("GIT_CONFIG_VALUE_{count}"), value);
        count += 1;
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

/// One setting git listed: whose it is (`local`, `worktree`, `global`,
/// `system`, `command`), the file it stands in, its key, its value.
struct Setting {
    scope: Vec<u8>,
    origin: Option<PathBuf>,
    key: Vec<u8>,
    value: Vec<u8>,
}

/// **Where the reader's own settings would be**, there or not: a file
/// written there later is seen.
fn the_readers_own() -> Vec<PathBuf> {
    if let Some(file) = std::env::var_os("GIT_CONFIG_GLOBAL") {
        return vec![PathBuf::from(file)];
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".config")));
    [
        home.map(|home| home.join(".gitconfig")),
        config.map(|dir| dir.join("git/config")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// **Ask git what the settings it reads for `dir` define**: the files the
/// answer hangs on, the repository's own filters, and every hook.
///
/// Two questions, neither of which runs anything: where the repository
/// keeps its settings, and every setting git reads there, each with whose
/// it is and the file it stands in, the files they include followed.
///
/// Warning: **Every setting, and no pattern.** A pattern is matched in the
/// reader's locale, where a name that is no UTF-8 matches nothing: a
/// filter so named would be neither held back nor asked about. The keys
/// are read here as the bytes they are.
///
/// Warning: **Settings are answered for by where they are kept.** The
/// repository's (`local`) lie in the shared git directory, and so do a
/// work tree's own (`worktree`) when that work tree is one the shared
/// directory lists (`worktrees/<name>`): both wait for the folder of the
/// `.git` holding them. A git directory of its own, outside that list,
/// can name any repository as the one it shares, a trusted one included,
/// and still bring settings of its own: those wait for the folder that was
/// opened, the one holding the `.git` that points at it.
fn learn(dir: &Path) -> (Vec<Seen>, Learnt) {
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
        return (Vec::new(), Learnt::default());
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
    // The `.git` that led here, when it is a file pointing elsewhere.
    let pointer = dir
        .ancestors()
        .map(|step| step.join(".git"))
        .find(|mark| mark.exists())
        .filter(|mark| mark.is_file());
    // **Each file is looked at before it is read**, so one written while
    // git reads it is seen as changed at the next call, not kept as read.
    let mut files: Vec<Seen> = [
        common.join("config"),
        git_dir.join("config.worktree"),
        git_dir.join("HEAD"),
        git_dir.join("commondir"),
    ]
    .into_iter()
    .chain(pointer.clone())
    .chain(the_readers_own())
    .map(|file| {
        let now = stat(&file);
        (file, now)
    })
    .collect();

    let raw = ask(&[
        "config",
        "--list",
        "--includes",
        "--show-scope",
        "--show-origin",
        "-z",
    ])
    .unwrap_or_default();
    let mut fields = raw.split(|&b| b == 0);
    let mut settings = Vec::new();
    while let (Some(scope), Some(origin), Some(pair)) =
        (fields.next(), fields.next(), fields.next())
    {
        // A key with no value is printed with no line break after it.
        let cut = pair.iter().position(|&b| b == b'\n');
        let (key, value) = match cut {
            Some(at) => (&pair[..at], &pair[at + 1..]),
            None => (pair, &pair[pair.len()..]),
        };
        settings.push(Setting {
            scope: scope.to_vec(),
            origin: origin
                .strip_prefix(b"file:")
                .map(|origin| stands.join(os(origin))),
            key: key.to_vec(),
            value: value.to_vec(),
        });
    }

    // Who answers for each scope the repository brings.
    let shared = home_of(&common);
    let registered = {
        let real = |at: &Path| std::fs::canonicalize(at).unwrap_or_else(|_| at.to_path_buf());
        let (common, git_dir) = (real(&common), real(&git_dir));
        git_dir == common || git_dir.parent() == Some(common.join("worktrees").as_path())
    };
    let opened = match (registered, &pointer) {
        (true, _) => shared.clone(),
        (false, Some(pointer)) => pointer
            .parent()
            .map(|folder| std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf()))
            .unwrap_or_else(|| home_of(&git_dir)),
        (false, None) => home_of(&git_dir),
    };
    let answers_for = |scope: &[u8]| match scope {
        b"local" => Some(shared.clone()),
        b"worktree" => Some(opened.clone()),
        _ => None,
    };

    // The last word on a key is the one git keeps: for each filter, its
    // command for one file and its process, each with who answers for it.
    type Said = Option<(Vec<u8>, PathBuf)>;
    let mut commands: Vec<(Vec<u8>, Said, Said)> = Vec::new();
    let mut hooks: Vec<OsString> = Vec::new();
    // Files known only once the settings are read.
    let mut named: Vec<PathBuf> = Vec::new();
    for setting in &settings {
        named.extend(setting.origin.clone());
        let key = setting.key.as_slice();
        if key == b"include.path" || (key.starts_with(b"includeif.") && key.ends_with(b".path")) {
            // An included file, named from the file that includes it.
            let included = PathBuf::from(os(&setting.value));
            let at = match included.strip_prefix("~") {
                Ok(under_home) => {
                    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(under_home))
                }
                Err(_) => setting
                    .origin
                    .as_ref()
                    .and_then(|origin| origin.parent())
                    .map(|beside| beside.join(&included)),
            };
            named.extend(at);
            continue;
        }
        if let Some(rest) = key.strip_prefix(b"hook.") {
            let name = [&b".command"[..], b".event"]
                .into_iter()
                .find_map(|var| rest.strip_suffix(var));
            if let Some(name) = name.filter(|name| !hooks.contains(&os(name))) {
                hooks.push(os(name));
            }
            continue;
        }
        let Some(rest) = key.strip_prefix(b"filter.") else {
            continue;
        };
        let Some(home) = answers_for(&setting.scope) else {
            continue;
        };
        let (name, process) = match rest {
            _ if rest.ends_with(b".clean") => (&rest[..rest.len() - 6], false),
            _ if rest.ends_with(b".process") => (&rest[..rest.len() - 8], true),
            _ => continue,
        };
        let at = match commands.iter().position(|(known, _, _)| known == name) {
            Some(at) => at,
            None => {
                commands.push((name.to_vec(), None, None));
                commands.len() - 1
            }
        };
        let said = Some((setting.value.clone(), home));
        match process {
            true => commands[at].2 = said,
            false => commands[at].1 = said,
        }
    }
    for file in named {
        if !files.iter().any(|(known, _)| *known == file) {
            let now = stat(&file);
            files.push((file, now));
        }
    }

    let mut filters: Vec<OwnFilters> = Vec::new();
    for (name, clean, process) in commands {
        // Git runs the process when there is one, and a filter whose
        // programs are left empty runs nothing.
        let run = [process, clean]
            .into_iter()
            .flatten()
            .find(|(command, _)| !command.is_empty());
        let Some((command, home)) = run else {
            continue;
        };
        let at = match filters.iter().position(|own| own.home == home) {
            Some(at) => at,
            None => {
                let folder = dir
                    .ancestors()
                    .find(|step| std::fs::canonicalize(step).is_ok_and(|real| real == home))
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| home.clone());
                filters.push(OwnFilters {
                    folder,
                    programs: Vec::new(),
                    home,
                    names: Vec::new(),
                });
                filters.len() - 1
            }
        };
        filters[at].names.push(os(&name));
        filters[at]
            .programs
            .push(String::from_utf8_lossy(&command).into_owned());
    }
    (files, Learnt { filters, hooks })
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
    use crate::vcs::{
        branch_log, changed_since, git_at, log_of, message_of, status, Changes, NoText,
    };

    const T0: i64 = 1_700_000_000;

    /// The first folder answering for the filters `dir`'s repository
    /// defines, the only one there is in a repository of one folder.
    fn one(dir: &Path) -> Option<OwnFilters> {
        own_filters(dir).into_iter().next()
    }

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

        let own = one(&repo).expect("the repository defines a filter");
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

        let own = one(&repo).expect("three filters");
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
        let names = turned_off(&one(&repo).expect("a filter of its own").names, &[]);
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
        blank(
            &mut git,
            &turned_off(&[OsString::from("two words.x")], &[]),
            true,
        );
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

        let own = one(&repo).expect("both files are read");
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
        assert_eq!(one(&repo), None, "the repository defines none");
        look();
        assert!(left(&marks, "mine"), "the reader's filter runs unasked");

        settings(
            &repo,
            &format!(
                "[filter \"sample\"]\n\tprocess = \"{}\"\n",
                leaves(&marks, "theirs")
            ),
        );
        assert!(one(&repo).is_some(), "the same name, defined again");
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
        assert_eq!(one(&repo), None);
        assert_eq!(asked(), 1);
        read_all(&repo);
        assert_eq!(one(&repo), None);
        assert_eq!(asked(), 1, "every call after the first reads what is kept");

        settings(&repo, "[include]\n\tpath = more.cfg\n");
        assert_eq!(one(&repo), None, "the file it names is not there yet");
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
            one(&repo).is_some(),
            "an included file written later is seen"
        );
        assert_eq!(asked(), 3);
        touched(&repo.join("a.txt"));
        read_all(&repo);
        assert!(!left(&marks, "late"), "and held back from then on");
        assert_eq!(asked(), 3);

        std::fs::write(repo.join(".git/more.cfg"), "").unwrap();
        assert_eq!(one(&repo), None, "taken out again");

        // A folder that becomes a repository is one from then on.
        let plain = repo.parent().unwrap().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(one(&plain), None);
        git_at(&plain, T0, &["init", "-q", "-b", "main", "."]);
        settings(&plain, "[filter \"sample\"]\n\tclean = cat\n");
        assert!(one(&plain).is_some());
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
        let own = one(&repo).expect("a filter of its own");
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
        let own = one(&inner).expect("the submodule's own filter");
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
        assert_eq!(one(&repo), None);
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

    /// **What a commit holds at a file's path is read only as a file**: a
    /// submodule's entry there names a commit, which `git show` would print
    /// with its patch through the repository's text conversion and with a
    /// format of the settings' that checks its signature. It is no text,
    /// and nothing runs.
    #[test]
    fn a_submodules_entry_where_a_file_was_is_no_text_and_runs_nothing() {
        let (repo, marks) = repo("gitlink");
        let tree = git_at(&repo, T0, &["rev-parse", "HEAD^{tree}"]);
        let who = "Ann Writer <ann@example.org> 1700000100 +0000";
        let raw = marks.join("commit");
        std::fs::write(
            &raw,
            format!(
                "tree {tree}\nauthor {who}\ncommitter {who}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n iQEzBAABCAAdFiEE\n -----END PGP SIGNATURE-----\n\nsigned\n"
            ),
        )
        .unwrap();
        let signed = git_at(
            &repo,
            T0,
            &["hash-object", "-t", "commit", "-w", raw.to_str().unwrap()],
        );
        let entry = |at: &str, name: &str| format!("160000,{at},{name}");
        git_at(
            &repo,
            T0,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &entry(&signed, "link.txt"),
            ],
        );
        let gone = "1".repeat(40);
        git_at(
            &repo,
            T0,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &entry(&gone, "gone.txt"),
            ],
        );
        git_at(&repo, T0, &["commit", "-qm", "links"]);
        // Two entries no file stands for, by the names of files.
        let names = ["link", "gone"].map(|stem| format!("{stem}.txt"));
        for name in &names {
            std::fs::write(repo.join(name), "plain words\n").unwrap();
        }
        let pretty = ["format:%", "G?"].concat();
        settings(
            &repo,
            &format!(
                "[diff \"sample\"]\n\ttextconv = \"{}\"\n[format]\n\tpretty = \"{pretty}\"\n[gpg]\n\tprogram = {}\n",
                leaves(&marks, "textconv"),
                program(&marks, "gpg").display()
            ),
        );
        let _ = std::process::Command::new("git")
            .args(["show", "HEAD:./link.txt"])
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", marks.join("none"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(left(&marks, "textconv"), "git show converts the patch");
        assert!(left(&marks, "gpg"), "and checks the signature");

        let utf8 = crate::encoding::UTF_8;
        for name in &names {
            let file = repo.join(name);
            assert_eq!(Changes::head_text(&file, utf8), None, "{name}");
            assert_eq!(
                Changes::text_at(&file, "HEAD", utf8),
                Err(crate::say!("history.commit-unreadable")),
                "{name}"
            );
            assert_eq!(
                Changes::text_of(&file, "HEAD", utf8),
                Err(NoText::Unreadable)
            );
            assert_eq!(
                Changes::text_in(&repo, name, "HEAD", utf8),
                Err(NoText::Unreadable)
            );
        }
        // A file is still read, and a path the commit does not hold is
        // still git's own refusal.
        let file = repo.join("a.txt");
        assert_eq!(
            Changes::head_text(&file, utf8).as_deref(),
            Some("a line of the sample\n")
        );
        assert_eq!(
            Changes::text_in(&repo, "nowhere.txt", "HEAD", utf8),
            Err(NoText::Missing)
        );
        assert!(!left(&marks, "textconv"));
        assert!(!left(&marks, "gpg"));
    }

    /// **A commit's subject cannot add a commit to the list**: what the
    /// list keeps is handed back to git as a revision, so a row whose
    /// "hash" a subject wrote could be an option.
    #[test]
    fn a_subject_holding_the_lists_separators_adds_no_commit() {
        let (repo, marks) = repo("subject");
        let file = repo.join("a.txt");
        std::fs::write(&file, "a second line of the sample\n").unwrap();
        git_at(&repo, T0, &["add", "-A"]);
        let written = marks.join("written");
        let message = marks.join("message");
        std::fs::write(
            &message,
            format!(
                "x\u{1e}--output={}\u{1f}abc1234\u{1f}\u{1f}1700000000\u{1f}Ann\u{1f}a quiet subject\u{1f}body\n\n{}\nabcd\n\n1700000000\nAnn\nforged\nforged\n",
                written.display(),
                "f".repeat(40)
            ),
        )
        .unwrap();
        git_at(
            &repo,
            T0,
            &["commit", "-q", "-F", message.to_str().unwrap()],
        );
        settings(
            &repo,
            &format!(
                "[diff \"sample\"]\n\ttextconv = \"{}\"\n",
                leaves(&marks, "textconv")
            ),
        );
        let commits = log_of(&file).unwrap();
        assert_eq!(commits.len(), 2, "{commits:?}");
        assert!(commits[0].subject.starts_with("x\u{1e}--output="));
        assert!(commits[0].message.ends_with("forged\nforged"));
        let listed = branch_log(&repo).unwrap().commits;
        assert_eq!(listed.len(), 2);
        for commit in commits.iter().chain(&listed) {
            assert_eq!(commit.hash.len(), 40, "{commit:?}");
            let _ = Changes::text_of(&file, &commit.hash, crate::encoding::UTF_8);
            let _ = message_of(&repo, &commit.hash);
        }
        assert!(!written.exists());
        assert!(!left(&marks, "textconv"));
    }

    /// **A filter's name need not be UTF-8**: the settings are listed
    /// whole and read as bytes, with no pattern for the reader's locale to
    /// fail to match, so the name is held back and asked about like any.
    #[test]
    fn a_filter_named_in_bytes_that_are_no_utf8_is_held_back() {
        let (repo, marks) = repo("bytes");
        let file = repo.join("a.txt");
        let mut attributes = b"*.txt filter=".to_vec();
        attributes.extend(b"\xff\xfe\n");
        std::fs::write(repo.join(".gitattributes"), attributes).unwrap();
        let settings_file = repo.join(".git/config");
        let mut text = std::fs::read(&settings_file).unwrap();
        text.extend(b"[filter \"\xff\xfe\"]\n\tclean = \"");
        text.extend(leaves(&marks, "clean").as_bytes());
        text.extend(b"\"\n");
        std::fs::write(&settings_file, text).unwrap();
        touched(&file);
        git_at(&repo, T0, &["status", "--porcelain"]);
        assert!(left(&marks, "clean"), "git runs the filter so named");

        let own = one(&repo).expect("a filter of its own");
        assert_eq!(own.names, [os(b"\xff\xfe")]);
        touched(&file);
        read_all(&repo);
        assert!(!left(&marks, "clean"), "held back");
        let_filters_run(&repo, true);
        touched(&file);
        status(&repo).unwrap();
        assert!(left(&marks, "clean"), "trusted, it runs");
        let_filters_run(&repo, false);
    }

    /// **A hook the configuration names runs for no reading call**, under
    /// any word about the folder: a comparison that writes the index back
    /// would start it as `post-index-change`. It is off by its event, and
    /// by its name for a git that knows such hooks but not the switch for
    /// an event.
    #[test]
    fn a_hook_the_configuration_names_runs_for_no_reading_call() {
        let (repo, marks) = repo("named-hooks");
        let file = repo.join("a.txt");
        settings(
            &repo,
            &format!(
                "[hook \"sample\"]\n\tevent = post-index-change\n\tcommand = \"{}\"\n[hook \"a=b\"]\n\tevent = post-index-change\n\tcommand = \"{}\"\n",
                leaves(&marks, "hook"),
                leaves(&marks, "other")
            ),
        );
        let quiet = ["--no-optional-locks", "-c", "core.hooksPath=/dev/null"];
        let both = [file.clone(), repo.join(".gitattributes")];
        both.iter().for_each(|file| touched(file));
        git_at(&repo, T0, &[&quiet[..], &["diff", "HEAD"]].concat());
        assert!(left(&marks, "hook"), "git runs it after a comparison");
        assert!(left(&marks, "other"));

        assert_eq!(learnt(&repo).hooks, [os(b"sample"), os(b"a=b")]);
        for trusted in [false, true] {
            let_filters_run(&repo, trusted);
            both.iter().for_each(|file| touched(file));
            read_all(&repo);
            assert!(!left(&marks, "hook"), "trusted: {trusted}");
            assert!(!left(&marks, "other"));
        }
        let_filters_run(&repo, false);
        // By their names alone, as a git with no switch for an event reads it.
        both.iter().for_each(|file| touched(file));
        let mut git = std::process::Command::new("git");
        git.args(quiet);
        hold_back(&mut git, &repo);
        let out = git
            .arg("-C")
            .arg(&repo)
            .args(["diff", "HEAD"])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(!left(&marks, "hook"));
        assert!(!left(&marks, "other"));
    }

    /// A repository whose work trees may keep settings of their own, with
    /// `a.txt` and its attributes committed, in a folder beside `marks`.
    fn with_settings_per_work_tree(name: &str) -> (PathBuf, PathBuf) {
        let (repo, marks) = repo(name);
        git_at(&repo, T0, &["config", "extensions.worktreeConfig", "true"]);
        (repo, marks)
    }

    /// **A git directory of its own answers to the folder that was
    /// opened**, though it names a trusted repository as the one it
    /// shares: the settings it brings wait for that folder's word.
    #[test]
    fn a_git_directory_borrowing_a_trusted_repository_waits_for_its_own_folder() {
        let (trusted, marks) = with_settings_per_work_tree("borrowing");
        let opened = trusted.parent().unwrap().join("opened");
        let private = opened.join("g");
        std::fs::create_dir_all(&private).unwrap();
        std::fs::write(opened.join(".git"), "gitdir: ./g\n").unwrap();
        std::fs::write(private.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(
            private.join("commondir"),
            format!("{}\n", trusted.join(".git").display()),
        )
        .unwrap();
        std::fs::write(
            private.join("config.worktree"),
            format!(
                "[filter \"sample\"]\n\tclean = \"{}\"\n",
                leaves(&marks, "clean")
            ),
        )
        .unwrap();
        let file = opened.join("a.txt");
        for name in ["a.txt", ".gitattributes"] {
            std::fs::copy(trusted.join(name), opened.join(name)).unwrap();
        }
        git_at(&opened, T0, &["read-tree", "HEAD"]);
        touched(&file);
        git_at(&opened, T0, &["status", "--porcelain"]);
        assert!(left(&marks, "clean"), "git runs what it brings");

        let_filters_run(&trusted, true);
        let own = own_filters(&opened);
        assert_eq!(own.len(), 1, "{own:?}");
        assert_eq!(own[0].folder, opened, "not the repository it shares");
        touched(&file);
        assert!(status(&opened).is_some());
        assert!(Changes::read(&file, 1).is_some());
        assert!(
            !left(&marks, "clean"),
            "the trusted folder's word is not its"
        );
        let_filters_run(&opened, true);
        touched(&file);
        status(&opened).unwrap();
        assert!(left(&marks, "clean"), "its own folder's word is");
        let_filters_run(&opened, false);
        let_filters_run(&trusted, false);
    }

    /// **A work tree the repository made itself is the repository's**: its
    /// own settings lie in the repository's `.git` and run once that
    /// folder is trusted.
    #[test]
    fn a_work_tree_the_repository_lists_is_trusted_with_it() {
        let (repo, marks) = with_settings_per_work_tree("worktree");
        let tree = repo.parent().unwrap().join("second");
        git_at(
            &repo,
            T0,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "side",
                tree.to_str().unwrap(),
            ],
        );
        git_at(
            &tree,
            T0,
            &[
                "config",
                "--worktree",
                "filter.sample.clean",
                &leaves(&marks, "clean"),
            ],
        );
        let file = tree.join("a.txt");
        touched(&file);
        git_at(&tree, T0, &["status", "--porcelain"]);
        assert!(left(&marks, "clean"));

        let own = own_filters(&tree);
        assert_eq!(own.len(), 1, "{own:?}");
        assert_eq!(own[0].folder, repo);
        touched(&file);
        status(&tree).unwrap();
        assert!(!left(&marks, "clean"), "held back until the word");
        let_filters_run(&repo, true);
        touched(&file);
        status(&tree).unwrap();
        assert!(left(&marks, "clean"), "the repository's word covers it");
        let_filters_run(&repo, false);
    }
}
