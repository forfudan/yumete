//! **The file operations**: `:file-trash` and `:file-new`, and the three
//! keys of a picker's list that run them and `:file-rename` on the entry
//! under the highlight (`d`, `a`, `r`, with `[editor] picker_browse` on).
//!
//! - **Nothing is deleted for good.** `:file-trash` moves to the system's
//!   trash, and where the system has none it refuses rather than delete.
//! - **Nothing typed is lost.** A file open with unsaved changes is not
//!   trashed; one open with none is closed with it. A renamed file's buffer
//!   takes the new name.
//! - **`d` asks first**, in the editor's question panel, naming the file
//!   (and, for a folder, how much is in it). Only `y` trashes; every other
//!   key, `Enter` among them, keeps the file. A key that deletes must never
//!   be the key that confirms it, nor a key a reader presses by reflex.
//! - **The list is changed where it stands** after each ([`crate::picker::Picker::amend`],
//!   or the folder listed again in the explorer): the query, the sieve and
//!   the highlight are kept, and the entry made or renamed is highlighted.
//!
//! **One path, decided once.** What a typed or picked path means is worked
//! out once ([`Editor::meant_path`]): absolute, `.` and `..` taken out by
//! their spelling, the folder above it resolved and the last name kept as
//! written, so a link is the link and never what it points to. Every check,
//! the buffers it touches and the operation itself are given that one path,
//! and paths are compared by the place they name ([`Editor::place_of`]),
//! however each is spelt.
//!
//! These are file-system operations only; nothing here runs git.

use super::*;
use crate::picker::Item;

/// What the value line open over a picker's list is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileAsk {
    /// `a`: a file to make, or a folder when the name ends in `/`.
    New,
    /// `r`: the new name of this file or folder, read from its folder.
    Rename(PathBuf),
}

/// How many entries a folder's question counts before it says 「more than」.
const COUNTED: usize = 10_000;

impl Editor {
    /// **A folder that stands in for the system's trash**, so a test moves
    /// files there; `None` gives the system's back.
    #[cfg(test)]
    pub fn set_trash_folder(&mut self, folder: Option<PathBuf>) {
        self.trash_folder = folder;
    }

    /// **The path a name means**: absolute against the working directory,
    /// `.` and `..` taken out by their spelling, the folder above it
    /// resolved and the last name kept as written. A link stays the link:
    /// renaming or trashing it never reaches what it points to.
    pub(super) fn meant_path(&self, path: &Path) -> PathBuf {
        let full = match path.is_absolute() {
            true => path.to_path_buf(),
            false => self.working_dir().join(path),
        };
        let full = super::rename::tidy(&full);
        match (full.parent(), full.file_name()) {
            (Some(parent), Some(name)) => std::fs::canonicalize(parent)
                .unwrap_or_else(|_| parent.to_path_buf())
                .join(name),
            _ => full,
        }
    }

    /// **The place a path names**, to compare paths however they are
    /// spelt: one that is there and is not a link as the file system spells
    /// it, with every link above it and the case of its letters resolved; a
    /// link, or a path that is not there, by its folder's place and its own
    /// name.
    pub(super) fn place_of(path: &Path) -> PathBuf {
        if path.exists() && !path.is_symlink() {
            if let Ok(real) = std::fs::canonicalize(path) {
                return real;
            }
        }
        match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) => std::fs::canonicalize(parent)
                .unwrap_or_else(|_| parent.to_path_buf())
                .join(name),
            _ => path.to_path_buf(),
        }
    }

    /// Whether `meant` is the working directory or a folder above it,
    /// which is neither trashed nor renamed: the editor would be left
    /// standing in a folder that is gone.
    pub(super) fn holds_the_working_dir(&self, meant: &Path) -> bool {
        let here = self.working_dir();
        let here = std::fs::canonicalize(&here).unwrap_or(here);
        here.starts_with(Self::place_of(meant))
    }

    /// `:file-trash [path]`: the path read from the working directory, or
    /// this buffer's file.
    pub(super) fn trash_file(&mut self, typed: Option<&str>) {
        let path = match typed.map(str::trim).filter(|t| !t.is_empty()) {
            Some(typed) => self.here_path(typed),
            None => match self.current_buffer().path() {
                Some(path) => path.to_path_buf(),
                None => {
                    self.status = say!("file.trash-no-file");
                    return;
                }
            },
        };
        self.trash_path(&path);
    }

    /// **Move `path` to the trash**, under the rules above. `true` when it
    /// went.
    pub(super) fn trash_path(&mut self, path: &Path) -> bool {
        let meant = self.meant_path(path);
        let path = meant.as_path();
        if !path.exists() && !path.is_symlink() {
            self.status = say!("file.no-such", path.display());
            return false;
        }
        if self.holds_the_working_dir(path) {
            self.status = say!("file.trash-holds-here", path.display());
            return false;
        }
        let whole = Self::place_of(path);
        let inside = |b: &Buffer| {
            b.path()
                .is_some_and(|p| Self::place_of(p).starts_with(&whole))
        };
        if let Some(unsaved) = self.buffers.iter().find(|b| inside(b) && b.is_modified()) {
            self.status = say!("file.trash-unsaved", unsaved.display_name());
            return false;
        }
        let open: Vec<u64> = self
            .buffers
            .iter()
            .filter(|b| inside(b))
            .map(Buffer::id)
            .collect();
        if let Err(why) = self.move_to_trash(path) {
            self.status = say!("file.trash-failed", why);
            return false;
        }
        for id in open {
            self.close_a_clean_buffer(id);
        }
        self.canonical.borrow_mut().clear();
        self.forget_missing_paths();
        self.refresh_vcs(true);
        self.refresh_sidebar();
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.status = say!("file.trashed", name);
        true
    }

    /// Into the stand-in folder a test set, or the system's trash.
    fn move_to_trash(&self, path: &Path) -> std::io::Result<()> {
        let Some(folder) = &self.trash_folder else {
            return system_trash(path);
        };
        std::fs::create_dir_all(folder)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut into = folder.join(&name);
        let mut n = 1;
        while into.exists() {
            n += 1;
            into = folder.join(format!("{name}.{n}"));
        }
        std::fs::rename(path, into)
    }

    /// Close the buffer `id`, which has nothing unsaved, as `:bd` would:
    /// a view of it closes with it, a preview closes as a preview, and its
    /// windows fall back to what they showed before.
    fn close_a_clean_buffer(&mut self, id: u64) {
        self.close_the_view_of(id);
        let Some(i) = self.buffer_with(id) else {
            return;
        };
        if self.buffers[i].is_preview() {
            self.close_preview(id);
            return;
        }
        if i == self.current || self.buffers.len() == 1 {
            let was = self.current;
            self.current = i;
            let _ = self.close_buffer(false);
            if was != i {
                self.current = was.min(self.buffers.len().saturating_sub(1));
            }
            return;
        }
        self.buffers[i].clear_swap();
        self.keep_marks_of(i);
        self.buffers.remove(i);
        if self.current > i {
            self.current -= 1;
        }
        let ids: Vec<u64> = self.buffers.iter().map(Buffer::id).collect();
        self.drop_windows_showing(|buffer| !ids.contains(&buffer));
        self.refresh_sidebar();
    }

    /// `:file-new <path>`: an empty file, or a folder for a name ending in
    /// `/`, with the folders above it. `Some(path made)`.
    pub(super) fn new_file(&mut self, typed: &str) -> Option<PathBuf> {
        let typed = typed.trim();
        if typed
            .trim_end_matches(['/', std::path::MAIN_SEPARATOR])
            .is_empty()
        {
            self.status = say!("file.new-no-name");
            return None;
        }
        let folder = typed.ends_with('/') || typed.ends_with(std::path::MAIN_SEPARATOR);
        let path = self.here_path(typed);
        if path.exists() || path.is_symlink() {
            self.status = say!(
                "file.new-exists",
                typed.trim_end_matches(['/', std::path::MAIN_SEPARATOR])
            );
            return None;
        }
        let made = match folder {
            true => std::fs::create_dir_all(&path),
            false => path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| {
                    std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&path)
                        .map(drop)
                }),
        };
        if let Err(why) = made {
            self.status = say!("file.new-failed", why);
            return None;
        }
        self.canonical.borrow_mut().clear();
        self.forget_missing_paths();
        self.refresh_sidebar();
        self.status = say!("file.made", typed);
        Some(path)
    }

    /// **The file or folder on disk under the highlight**, of a picker
    /// whose rows are files and folders on disk: the file picker, the
    /// explorer, recent files, changed files. `None` on `../`, on a row
    /// of any other picker, and with no row.
    pub fn picked_on_disk(&self) -> Option<PathBuf> {
        let picker = self.picker.as_ref()?;
        let whole = |name: &str| match &picker.root {
            Some(root) => root.join(name),
            None => PathBuf::from(name),
        };
        match picker.chosen()? {
            Item::File(path) | Item::Changed(path, _) => Some(whole(&path)),
            Item::Dir(name) if name != "../" => Some(whole(name.trim_end_matches('/'))),
            _ => None,
        }
    }

    /// **The folder a new entry goes into**: the explorer's folder, or the
    /// folder of the entry under the highlight. `None` where the picker is
    /// not of files on disk.
    pub fn picker_folder_for_new(&self) -> Option<PathBuf> {
        let picker = self.picker.as_ref()?;
        if picker.browsing {
            return picker.root.clone();
        }
        if picker.sieve.is_some() && picker.chosen().is_none() {
            return picker.root.clone();
        }
        self.picked_on_disk()
            .and_then(|p| p.parent().map(Path::to_path_buf))
    }

    /// `d` on the list: ask, naming the entry.
    pub(super) fn ask_to_trash_the_entry(&mut self) {
        let Some(path) = self.picked_on_disk() else {
            return;
        };
        let meant = self.meant_path(&path);
        let here = self.working_dir();
        let here = std::fs::canonicalize(&here).unwrap_or(here);
        let name = match meant.strip_prefix(&here) {
            Ok(rest) if !rest.as_os_str().is_empty() => crate::picker::slashed(rest),
            _ => meant.display().to_string(),
        };
        let body = match (meant.is_symlink(), meant.is_dir()) {
            (true, _) => say!("file.trash-sure-link", name),
            (false, true) => {
                let n = count_entries(&path);
                match n > COUNTED {
                    true => say!("file.trash-sure-big-folder", name, COUNTED),
                    false => say!("file.trash-sure-folder", name, n),
                }
            }
            (false, false) => say!("file.trash-sure", name),
        };
        self.query = Some(Query {
            title: say!("file.trash-title"),
            body,
            choices: vec![
                Answer {
                    key: 'y',
                    label: say!("file.trash-go"),
                },
                Answer {
                    key: 'n',
                    label: say!("file.trash-keep"),
                },
            ],
            what: Asking::TrashFile { path },
            about: None,
            paths: Vec::new(),
        });
    }

    /// The answer to `d`'s question: `y` trashes, and anything else, the
    /// question's own `n` and `Esc` among them, keeps the file.
    pub(super) fn answer_the_trash(&mut self, path: &Path, yes: bool) {
        if !yes {
            self.status = say!("file.trash-kept");
            return;
        }
        if self.trash_path(path) {
            let status = std::mem::take(&mut self.status);
            self.list_after(Some(path), None);
            self.status = status;
        }
    }

    /// `a` on the list: the value line, with the folder the entry goes
    /// into written for the name to follow.
    pub(super) fn ask_for_a_new_name(&mut self) {
        let Some(folder) = self.picker_folder_for_new() else {
            return;
        };
        let here = self.working_dir();
        let shown = match folder.strip_prefix(&here) {
            Ok(rest) if rest.as_os_str().is_empty() => String::new(),
            Ok(rest) => format!("{}/", crate::picker::slashed(rest)),
            Err(_) => format!("{}/", crate::picker::slashed(&folder)),
        };
        self.file_asking = Some(FileAsk::New);
        self.open_value_line(&say!("file.new-label"), &shown);
    }

    /// `r` on the list: the value line, with the entry's name written and
    /// the caret before its extension, so typing changes the name and keeps
    /// the `.md`.
    pub(super) fn ask_for_the_new_name(&mut self) {
        let Some(path) = self.picked_on_disk() else {
            return;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.file_asking = Some(FileAsk::Rename(path.clone()));
        self.open_value_line(&say!("file.rename-label"), &name);
        let stem = match path.is_dir() {
            true => name.chars().count(),
            false => match name.rfind('.') {
                Some(dot) if dot > 0 => name[..dot].chars().count(),
                _ => name.chars().count(),
            },
        };
        self.command_caret = stem;
    }

    /// **The value line's answer, when it was asked for by `a` or `r`**:
    /// `false` when the line was some other line's. The keys go back to the
    /// list either way, which is where the line was opened from.
    pub(super) fn answer_the_file_line(&mut self, answer: Option<&str>) -> bool {
        let Some(ask) = self.file_asking.take() else {
            return false;
        };
        if self.picker.is_some() {
            self.mode = Mode::Picker;
        }
        let Some(text) = answer.map(str::trim).filter(|t| !t.is_empty()) else {
            return true;
        };
        match ask {
            FileAsk::New => {
                if let Some(made) = self.new_file(text) {
                    let status = std::mem::take(&mut self.status);
                    self.list_after(None, Some(&made));
                    self.status = status;
                }
            }
            FileAsk::Rename(from) => {
                let meant = self.meant_path(&from);
                if let Some(to) = self.rename_entry(&meant, text) {
                    // The list's rows are spelt as the picker spells them.
                    let listed = match to.parent() == meant.parent() {
                        true => to
                            .file_name()
                            .map_or_else(|| to.clone(), |name| from.with_file_name(name)),
                        false => to,
                    };
                    let status = std::mem::take(&mut self.status);
                    self.list_after(Some(&from), Some(&listed));
                    self.status = status;
                }
            }
        }
        true
    }

    /// **The list after a file operation**: `gone` dropped, `new` added and
    /// highlighted (both for a rename). The explorer lists its folder again;
    /// any other picker is amended where it stands.
    fn list_after(&mut self, gone: Option<&Path>, new: Option<&Path>) {
        let Some(picker) = self.picker.as_ref() else {
            return;
        };
        if picker.browsing {
            let (Some(root), sieve) = (picker.root.clone(), picker.sieve.clone()) else {
                return;
            };
            let query = picker.query().to_string();
            let at = picker.selected();
            self.browse(&root, sieve.unwrap_or_else(Self::explorer_sieve));
            if let Some(picker) = self.picker.as_mut() {
                for c in query.chars() {
                    picker.push(c);
                }
                let found = new
                    .filter(|p| p.parent() == Some(root.as_path()))
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .is_some_and(|name| {
                        let dir = format!("{name}/");
                        picker.select(|item| {
                            matches!(item, Item::File(f) if *f == name)
                                || matches!(item, Item::Dir(d) if *d == dir)
                        })
                    });
                if !found {
                    picker.select_at(at);
                }
            }
            return;
        }
        let root = picker.root.clone();
        let row_of = |path: &Path| -> Option<String> {
            match &root {
                Some(root) => path.strip_prefix(root).ok().map(crate::picker::slashed),
                None => Some(path.display().to_string()),
            }
        };
        let gone_row = gone.and_then(row_of);
        let new_row = new.filter(|p| p.is_file()).and_then(row_of);
        let walks = picker.sieve.is_some();
        let renamed_row = gone_row.clone().zip(new_row.clone());
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        let under = |row: &str, of: &str| {
            row == of
                || row
                    .strip_prefix(of)
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        let is_gone = |item: &Item| match (&gone_row, item) {
            (Some(of), Item::File(row) | Item::Changed(row, _)) => {
                under(row, of) && renamed_row.is_none()
            }
            _ => false,
        };
        let renamed = |item: &Item| -> Option<Item> {
            let (from, to) = renamed_row.as_ref()?;
            match item {
                Item::File(row) if row == from => Some(Item::File(to.clone())),
                Item::Changed(row, said) if row == from => Some(Item::Changed(to.clone(), *said)),
                _ => None,
            }
        };
        let added = match (renamed_row.is_none(), walks, &new_row) {
            (true, true, Some(row)) => Some(Item::File(row.clone())),
            _ => None,
        };
        // A folder renamed in the file picker: its files' rows move with it.
        let folder_moved = gone
            .zip(new)
            .filter(|(_, to)| to.is_dir())
            .and_then(|(from, to)| row_of(from).zip(row_of(to)));
        // A walk still filling must not bring back what went or was
        // renamed, nor list twice what was made.
        if let Some(row) = &gone_row {
            picker.keep_out(row.clone());
        }
        if let Some(row) = &new_row {
            picker.put_in(row.clone());
        }
        match folder_moved {
            Some((from, to)) => {
                picker.keep_out(from.clone());
                picker.amend(
                    |_| false,
                    |item| match item {
                        Item::File(row) if under(row, &from) => {
                            Some(Item::File(format!("{to}{}", &row[from.len()..])))
                        }
                        Item::Changed(row, said) if under(row, &from) => {
                            Some(Item::Changed(format!("{to}{}", &row[from.len()..]), *said))
                        }
                        _ => None,
                    },
                    None,
                );
            }
            None => picker.amend(is_gone, renamed, added),
        }
        if let Some(row) = new_row {
            picker.select(|item| matches!(item, Item::File(r) | Item::Changed(r, _) if *r == row));
        }
    }
}

/// How many entries are in `dir`, all the way down, counted up to one past
/// [`COUNTED`].
fn count_entries(dir: &Path) -> usize {
    let mut n = 0;
    let mut left = vec![dir.to_path_buf()];
    while let Some(folder) = left.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            n += 1;
            if n > COUNTED {
                return n;
            }
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                left.push(entry.path());
            }
        }
    }
    n
}

/// **The system's trash.** On macOS through `NSFileManager`, which asks for
/// no permission (the Finder route asks to control the Finder from the
/// terminal, and a terminal editor is no place for that prompt).
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    all(unix, not(target_os = "android"), not(target_os = "ios"))
))]
fn system_trash(path: &Path) -> std::io::Result<()> {
    #[allow(unused_mut)]
    let mut trash = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        trash.set_delete_method(DeleteMethod::NsFileManager);
    }
    trash
        .delete(path)
        .map_err(|why| std::io::Error::other(why.to_string()))
}

/// A system with no trash yumete can reach: refused, never deleted.
#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    all(unix, not(target_os = "android"), not(target_os = "ios"))
)))]
fn system_trash(_path: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other(say!("file.no-trash")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picker::Picker;

    /// A scratch folder, emptied.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("yumete-file-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::canonicalize(&dir).unwrap()
    }

    /// Three files and a folder with one more, the first of them open, the
    /// setting on, and a stand-in trash beside the folder.
    fn on_a_folder(name: &str) -> (PathBuf, PathBuf, Editor) {
        let base = scratch(name);
        let dir = base.join("book");
        let trash = base.join("trash");
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        for file in ["alpha.txt", "beta.txt", "gamma.txt"] {
            std::fs::write(dir.join(file), format!("{file}\n")).unwrap();
        }
        std::fs::write(dir.join("notes").join("delta.txt"), "delta\n").unwrap();
        let mut ed = Editor::new();
        ed.set_root(&dir);
        ed.set_working_dir(&dir);
        ed.open_file(dir.join("alpha.txt")).unwrap();
        ed.set_picker_browse(true);
        ed.set_trash_folder(Some(trash.clone()));
        (dir, trash, ed)
    }

    fn press(ed: &mut Editor, keys: &str) {
        for c in keys.chars() {
            ed.on_key(Key::Char(c));
        }
    }

    fn label(ed: &Editor) -> String {
        ed.picker()
            .and_then(Picker::chosen)
            .map(|i| i.label().to_string())
            .unwrap_or_default()
    }

    fn labels(ed: &Editor) -> Vec<String> {
        ed.picker()
            .map(|p| p.matches().iter().map(|i| i.label().to_string()).collect())
            .unwrap_or_default()
    }

    fn stand_on(ed: &mut Editor, name: &str) {
        ed.on_key(Key::Char('g'));
        for _ in 0..64 {
            if label(ed) == name {
                return;
            }
            ed.on_key(Key::Char('j'));
        }
        panic!("no row `{name}` among {:?}", labels(ed));
    }

    fn in_the_trash(trash: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(trash)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn hint(ed: &Editor) -> String {
        format!("{:?}", ed.hint())
    }

    #[test]
    fn d_asks_and_only_y_moves_the_file_to_the_trash() {
        let (dir, trash, mut ed) = on_a_folder("d-asks");
        press(&mut ed, " e");
        stand_on(&mut ed, "beta.txt");
        for keep in [
            Key::Enter,
            Key::Esc,
            Key::Char('n'),
            Key::Char('x'),
            Key::Char('d'),
        ] {
            ed.on_key(Key::Char('d'));
            let body = ed.query().map(|q| q.body.clone()).unwrap_or_default();
            assert!(
                body.contains("beta.txt"),
                "the question names the file: {body}"
            );
            ed.on_key(keep);
            assert!(ed.query().is_none(), "{keep:?} answers the question");
            assert!(dir.join("beta.txt").is_file(), "{keep:?} keeps the file");
            assert!(in_the_trash(&trash).is_empty());
            assert_eq!(ed.mode(), Mode::Picker, "and the list is still open");
        }
        ed.on_key(Key::Char('d'));
        ed.on_key(Key::Char('y'));
        assert!(!dir.join("beta.txt").exists(), "y moves it");
        assert_eq!(
            in_the_trash(&trash),
            vec!["beta.txt"],
            "to the trash, not away"
        );
        assert!(
            !labels(&ed).contains(&"beta.txt".to_string()),
            "the list no longer has it"
        );
        assert!(ed.picker_lists(), "and the keys are on the list");
    }

    #[test]
    fn a_folders_question_counts_what_is_in_it() {
        let (dir, trash, mut ed) = on_a_folder("d-folder");
        std::fs::write(dir.join("notes").join("epsilon.txt"), "e\n").unwrap();
        press(&mut ed, " e");
        stand_on(&mut ed, "notes/");
        ed.on_key(Key::Char('d'));
        let body = ed.query().map(|q| q.body.clone()).unwrap_or_default();
        assert!(
            body.contains("notes") && body.contains('2'),
            "a folder and its two entries: {body}"
        );
        ed.on_key(Key::Char('y'));
        assert!(!dir.join("notes").exists());
        assert_eq!(in_the_trash(&trash), vec!["notes"]);
    }

    #[test]
    fn a_file_with_unsaved_changes_is_not_trashed_and_a_clean_one_is_closed() {
        let (dir, trash, mut ed) = on_a_folder("d-open");
        ed.open_file(dir.join("beta.txt")).unwrap();
        press(&mut ed, "ix");
        ed.on_key(Key::Esc);
        assert!(ed.current_buffer().is_modified());
        ed.open_file(dir.join("gamma.txt")).unwrap();
        press(&mut ed, " e");
        stand_on(&mut ed, "beta.txt");
        press(&mut ed, "dy");
        assert!(
            dir.join("beta.txt").is_file(),
            "unsaved changes keep the file"
        );
        assert!(in_the_trash(&trash).is_empty());
        stand_on(&mut ed, "gamma.txt");
        press(&mut ed, "dy");
        assert!(!dir.join("gamma.txt").exists());
        let open = |ed: &Editor, name: &str| {
            ed.buffers
                .iter()
                .any(|b| b.path().is_some_and(|p| p.ends_with(name)))
        };
        assert!(
            !open(&ed, "gamma.txt"),
            "its clean buffer is closed with it"
        );
        assert!(open(&ed, "beta.txt"), "the one with changes stays open");
    }

    #[test]
    fn a_makes_a_file_or_a_folder_and_refuses_one_that_is_there() {
        let (dir, _trash, mut ed) = on_a_folder("a-new");
        press(&mut ed, " e");
        ed.on_key(Key::Char('a'));
        assert_eq!(
            ed.value_typed(),
            Some(""),
            "the explorer's folder is the working directory"
        );
        press(&mut ed, "new.md");
        ed.on_key(Key::Enter);
        assert!(dir.join("new.md").is_file());
        assert_eq!(ed.mode(), Mode::Picker, "back on the list");
        assert_eq!(label(&ed), "new.md", "with the new file highlighted");
        ed.on_key(Key::Char('a'));
        press(&mut ed, "sub/inner/x.md");
        ed.on_key(Key::Enter);
        assert!(
            dir.join("sub/inner/x.md").is_file(),
            "the folders above it are made"
        );
        ed.on_key(Key::Char('a'));
        press(&mut ed, "drafts/");
        ed.on_key(Key::Enter);
        assert!(dir.join("drafts").is_dir(), "a closing / makes a folder");
        assert_eq!(label(&ed), "drafts/");
        ed.on_key(Key::Char('a'));
        press(&mut ed, "alpha.txt");
        ed.on_key(Key::Enter);
        assert_eq!(
            ed.status,
            say!("file.new-exists", "alpha.txt"),
            "refused for being there"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("alpha.txt")).unwrap(),
            "alpha.txt\n",
            "an existing file is left"
        );
        ed.on_key(Key::Char('a'));
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode(), Mode::Picker, "Esc gives the list back");
        // Inside a folder, the line starts with that folder.
        stand_on(&mut ed, "notes/");
        ed.on_key(Key::Char('l'));
        ed.on_key(Key::Char('a'));
        assert_eq!(ed.value_typed(), Some("notes/"));
    }

    #[test]
    fn r_renames_the_entry_and_its_open_buffer_follows() {
        let (dir, _trash, mut ed) = on_a_folder("r-rename");
        ed.open_file(dir.join("beta.txt")).unwrap();
        press(&mut ed, " e");
        stand_on(&mut ed, "beta.txt");
        ed.on_key(Key::Char('r'));
        assert_eq!(ed.value_typed(), Some("beta.txt"));
        assert_eq!(ed.command_caret, 4, "the caret before the extension");
        press(&mut ed, "2");
        ed.on_key(Key::Enter);
        assert!(dir.join("beta2.txt").is_file() && !dir.join("beta.txt").exists());
        assert_eq!(
            label(&ed),
            "beta2.txt",
            "the renamed entry stays highlighted"
        );
        let held = ed
            .buffers
            .iter()
            .any(|b| b.path().is_some_and(|p| p.ends_with("beta2.txt")));
        assert!(held, "its buffer takes the new name");
        // A folder with an open file in it is not renamed.
        ed.on_key(Key::Esc);
        ed.open_file(dir.join("notes").join("delta.txt")).unwrap();
        press(&mut ed, " e");
        stand_on(&mut ed, "notes/");
        ed.on_key(Key::Char('r'));
        press(&mut ed, "2");
        ed.on_key(Key::Enter);
        assert!(
            dir.join("notes").is_dir(),
            "a folder with an open file stays"
        );
    }

    #[test]
    fn the_way_up_and_pickers_not_of_files_have_none_of_the_three() {
        let (dir, trash, mut ed) = on_a_folder("not-here");
        press(&mut ed, " e");
        stand_on(&mut ed, "notes/");
        ed.on_key(Key::Char('l'));
        stand_on(&mut ed, "../");
        press(&mut ed, "d");
        assert!(ed.query().is_none(), "../ is not trashed");
        press(&mut ed, "r");
        assert_eq!(ed.mode(), Mode::Picker, "nor renamed");
        assert!(
            !hint(&ed).contains("TrashEntry") && !hint(&ed).contains("\"d"),
            "nor named"
        );
        ed.on_key(Key::Esc);
        press(&mut ed, " b");
        press(&mut ed, "dar");
        assert!(ed.query().is_none());
        assert_eq!(ed.mode(), Mode::Picker, "a buffer picker has none of them");
        ed.on_key(Key::Esc);
        // With the setting off the letters are typed into the query.
        ed.set_picker_browse(false);
        press(&mut ed, " e");
        press(&mut ed, "d");
        assert!(ed.query().is_none());
        assert_eq!(
            ed.picker().map(|p| p.query().to_string()),
            Some("d".to_string())
        );
        assert!(dir.join("beta.txt").is_file() && in_the_trash(&trash).is_empty());
    }

    #[test]
    fn the_three_commands_work_from_the_command_line() {
        let (dir, trash, mut ed) = on_a_folder("commands");
        ed.execute(":file-trash gamma.txt").unwrap();
        assert!(!dir.join("gamma.txt").exists());
        assert_eq!(in_the_trash(&trash), vec!["gamma.txt"]);
        ed.execute(":file-new more/one.md").unwrap();
        assert!(dir.join("more/one.md").is_file());
        std::fs::write(dir.join("more/one.md"), "kept\n").unwrap();
        ed.execute(":file-new more/one.md").unwrap();
        assert_eq!(
            ed.status,
            say!("file.new-exists", "more/one.md"),
            "a second time is refused"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("more/one.md")).unwrap(),
            "kept\n",
            "and the file is left"
        );
        ed.execute(":file-new shelf/").unwrap();
        assert!(dir.join("shelf").is_dir());
        for empty in [":file-new /", ":file-new //"] {
            ed.execute(empty).unwrap();
            assert_eq!(ed.status, say!("file.new-no-name"), "{empty} names nothing");
        }
        // The line is this buffer's new name.
        ed.execute(":file-rename first.txt").unwrap();
        assert!(dir.join("first.txt").is_file() && !dir.join("alpha.txt").exists());
        assert!(ed
            .current_buffer()
            .path()
            .is_some_and(|p| p.ends_with("first.txt")));
        // The working directory itself is never trashed.
        ed.execute(&format!(":file-trash {}", dir.display()))
            .unwrap();
        assert!(dir.is_dir());
        // A buffer with no file has nothing to trash.
        ed.execute(":new").unwrap();
        ed.execute(":file-trash").unwrap();
        assert!(dir.join("first.txt").is_file());
    }

    #[test]
    fn the_hint_names_the_three_where_they_do_something() {
        let (_dir, _trash, mut ed) = on_a_folder("hint");
        press(&mut ed, " e");
        stand_on(&mut ed, "beta.txt");
        let row = hint(&ed);
        assert!(row.contains(&say!("hint.picker.trash-rename")), "{row}");
        assert!(row.contains(&say!("hint.picker.new-entry")), "{row}");
        ed.on_key(Key::Esc);
        press(&mut ed, " b");
        let row = hint(&ed);
        assert!(
            !row.contains(&say!("hint.picker.trash-rename"))
                && !row.contains(&say!("hint.picker.new-entry")),
            "{row}"
        );
    }

    #[test]
    fn file_rename_on_the_command_line_is_this_files_new_name() {
        let (dir, _trash, mut ed) = on_a_folder("rename-line");
        std::fs::create_dir_all(dir.join("chapter")).unwrap();
        std::fs::create_dir_all(dir.join("my")).unwrap();
        ed.execute(":file-rename chapter 3.md").unwrap();
        assert!(
            dir.join("chapter 3.md").is_file(),
            "the whole line is the new name"
        );
        assert!(
            dir.join("chapter").is_dir() && !dir.join("alpha.txt").exists(),
            "and the folder `chapter` is untouched"
        );
        ed.execute(":file-rename \"my notes.md\"").unwrap();
        assert!(
            dir.join("my notes.md").is_file(),
            "a quoted name is the new name"
        );
        assert!(
            dir.join("my").is_dir() && dir.join("beta.txt").is_file(),
            "nothing else moved"
        );
    }

    #[test]
    fn a_path_with_dot_dot_is_the_folder_it_names() {
        let (dir, trash, mut ed) = on_a_folder("dot-dot");
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("a/c.txt"), "c\n").unwrap();
        ed.execute(":file-trash a/b/..").unwrap();
        assert_eq!(in_the_trash(&trash), vec!["a"], "a/b/.. is a, and a goes");
        assert!(!dir.join("a").exists());
        assert_eq!(
            ed.meant_path(Path::new("x/./y/../z.md")),
            dir.join("x/z.md")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_trashed_and_renamed_as_a_link() {
        let (dir, trash, mut ed) = on_a_folder("link");
        std::fs::create_dir_all(dir.join("real")).unwrap();
        std::fs::write(dir.join("real/f.txt"), "f\n").unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link2")).unwrap();
        ed.open_file(dir.join("real/f.txt")).unwrap();
        press(&mut ed, "ix");
        ed.on_key(Key::Esc);
        ed.open_file(dir.join("beta.txt")).unwrap();
        press(&mut ed, " e");
        stand_on(&mut ed, "link");
        ed.on_key(Key::Char('d'));
        let body = ed.query().map(|q| q.body.clone()).unwrap_or_default();
        assert_eq!(
            body,
            say!("file.trash-sure-link", "link"),
            "asked about as a link, with nothing counted"
        );
        ed.on_key(Key::Char('y'));
        assert_eq!(
            in_the_trash(&trash),
            vec!["link"],
            "the link goes, though a file it reaches is unsaved"
        );
        assert!(dir.join("real/f.txt").is_file(), "what it pointed to stays");
        assert!(
            ed.buffers
                .iter()
                .any(|b| b.path().is_some_and(|p| p.ends_with("real/f.txt"))),
            "and its buffer stays open"
        );
        stand_on(&mut ed, "link2");
        ed.on_key(Key::Char('r'));
        press(&mut ed, "x");
        ed.on_key(Key::Enter);
        assert!(
            dir.join("link2x").is_symlink() && !dir.join("link2").exists(),
            "the link is renamed"
        );
        assert!(
            dir.join("real/f.txt").is_file(),
            "and the folder behind it is not"
        );
    }

    #[test]
    fn a_folder_with_an_open_file_is_not_renamed_however_it_is_spelt() {
        let (dir, _trash, mut ed) = on_a_folder("folder-spelt");
        std::fs::create_dir_all(dir.join("real/sub")).unwrap();
        std::fs::write(dir.join("real/sub/f.txt"), "f\n").unwrap();
        ed.open_file(dir.join("real/sub/f.txt")).unwrap();
        press(&mut ed, "ix");
        ed.on_key(Key::Esc);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
            let through = ed.meant_path(Path::new("link/sub"));
            assert!(
                ed.rename_entry(&through, "sub2").is_none(),
                "through a link, the open file is found"
            );
            assert!(dir.join("real/sub/f.txt").is_file());
        }
        // A disk that ignores case: `REAL` is `real`.
        if dir.join("REAL").exists() {
            let shouted = ed.meant_path(Path::new("REAL"));
            assert!(
                ed.rename_entry(&shouted, "papers").is_none(),
                "spelt in capitals, the open file is found"
            );
            assert!(dir.join("real/sub/f.txt").is_file());
        }
    }

    #[test]
    fn the_working_directory_and_the_folders_above_it_stay() {
        let (dir, _trash, mut ed) = on_a_folder("here-stays");
        let up = ed.meant_path(Path::new(".."));
        assert!(ed.rename_entry(&up, "elsewhere").is_none());
        assert_eq!(ed.status, say!("file.rename-holds-here", up.display()));
        let here = ed.meant_path(Path::new("."));
        assert!(
            ed.rename_entry(&here, "book2").is_none(),
            "nor the working directory itself"
        );
        ed.execute(":file-trash ..").unwrap();
        assert!(dir.is_dir(), "nor sent to the trash");
        // From the list: the folder above, where the working directory is a row.
        press(&mut ed, " e");
        ed.on_key(Key::Char('h'));
        stand_on(&mut ed, "book/");
        ed.on_key(Key::Char('r'));
        press(&mut ed, "2");
        ed.on_key(Key::Enter);
        assert!(
            dir.is_dir() && !dir.with_file_name("book2").exists(),
            "r on it renames nothing"
        );
    }

    #[test]
    fn r_never_replaces_and_a_change_of_case_renames() {
        let (dir, _trash, mut ed) = on_a_folder("r-taken");
        let beta = ed.meant_path(Path::new("beta.txt"));
        assert!(
            ed.rename_entry(&beta, "gamma.txt").is_none(),
            "a file is there"
        );
        assert_eq!(ed.status, say!("file.rename-taken", "gamma.txt"));
        assert!(!ed.status.contains("!"), "and nothing offers to replace it");
        assert!(
            ed.rename_entry(&beta, "notes").is_none(),
            "a folder is there: not moved into it"
        );
        assert!(dir.join("beta.txt").is_file() && !dir.join("notes/beta.txt").exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("gamma.txt")).unwrap(),
            "gamma.txt\n"
        );
        let names = || -> Vec<String> {
            std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        };
        assert!(
            ed.rename_entry(&beta, "Beta.txt").is_some(),
            "a change of case renames"
        );
        assert!(names().contains(&"Beta.txt".to_string()), "{:?}", names());
        let notes = ed.meant_path(Path::new("notes"));
        assert!(ed.rename_entry(&notes, "Notes").is_some(), "a folder's too");
        assert!(names().contains(&"Notes".to_string()), "{:?}", names());
    }

    #[test]
    fn a_trashed_file_beside_a_view_closes_the_view() {
        let (dir, trash, mut ed) = on_a_folder("view");
        ed.open_file(dir.join("beta.txt")).unwrap();
        ed.execute(":vsplit").unwrap();
        ed.execute(&format!(":diff {}", dir.join("gamma.txt").display()))
            .unwrap();
        assert!(ed.diff_is_open(), "beta beside gamma's text");
        ed.on_key(Key::Ctrl('w'));
        ed.on_key(Key::Char('w'));
        ed.open_file(dir.join("alpha.txt")).unwrap();
        ed.execute(":file-trash beta.txt").unwrap();
        assert_eq!(in_the_trash(&trash), vec!["beta.txt"]);
        assert!(ed.diff_view.is_none(), "the view of it is closed");
        assert!(
            ed.buffers.iter().all(|b| b.path().is_some()),
            "and no text of the view is left behind"
        );
        assert!(!ed
            .buffers
            .iter()
            .any(|b| b.path().is_some_and(|p| p.ends_with("beta.txt"))));
    }

    #[test]
    fn a_list_of_changed_files_is_changed_where_it_stands() {
        let (dir, trash, mut ed) = on_a_folder("changed");
        let mut picker = Picker::new(
            "changed",
            vec![
                Item::Changed("alpha.txt".into(), None),
                Item::Changed("beta.txt".into(), None),
                Item::Changed("notes/delta.txt".into(), None),
            ],
        );
        picker.root = Some(dir.clone());
        ed.picker = Some(picker);
        ed.mode = Mode::Picker;
        ed.file_asking = Some(FileAsk::Rename(dir.join("beta.txt")));
        assert!(ed.answer_the_file_line(Some("b2.txt")));
        assert_eq!(
            labels(&ed),
            vec!["alpha.txt", "b2.txt", "notes/delta.txt"],
            "renamed in place"
        );
        assert_eq!(label(&ed), "b2.txt", "and highlighted");
        ed.file_asking = Some(FileAsk::Rename(dir.join("notes")));
        assert!(ed.answer_the_file_line(Some("papers")));
        assert_eq!(
            labels(&ed),
            vec!["alpha.txt", "b2.txt", "papers/delta.txt"],
            "a folder's rows move with it"
        );
        ed.answer_the_trash(&dir.join("b2.txt"), true);
        assert_eq!(in_the_trash(&trash), vec!["b2.txt"]);
        assert_eq!(
            labels(&ed),
            vec!["alpha.txt", "papers/delta.txt"],
            "a trashed row goes"
        );
    }

    /// The real trash, only when asked for: `YUMETE_TEST_REAL_TRASH=1`.
    #[test]
    fn the_systems_trash_takes_a_file() {
        if std::env::var_os("YUMETE_TEST_REAL_TRASH").is_none() {
            eprintln!(
                "skipped: set YUMETE_TEST_REAL_TRASH=1 to move a scratch file to the real trash"
            );
            return;
        }
        let dir = scratch("real-trash");
        let file = dir.join("yumete-trash-test.txt");
        std::fs::write(&file, "x\n").unwrap();
        system_trash(&file).unwrap();
        assert!(!file.exists());
    }
}
