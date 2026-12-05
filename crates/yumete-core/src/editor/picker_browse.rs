//! **A picker whose list has the keys** — `[editor] picker_browse`.
//!
//! Off, a picker is a box that is typed into: every letter narrows the list,
//! and `Esc` closes it. That is the right door for a project of a thousand
//! files. For a folder of forty chapters in order it is the wrong one: the
//! reader walks down to the one wanted and seldom types anything, and a
//! picker that takes letters as a query has no letter left to act with.
//!
//! On, the picker is **one layer of keys**: the letters walk the list and
//! act on the entry under the highlight, and a filter is typed on the
//! command row, where a `:` or `/` is typed, once `/` or `c` opens it. It is
//! not a Normal mode and an Insert mode over one query. The list is the
//! place; the filter line is a tool beside it, as a file manager's is, and
//! the caret leaving the picker for that row is what says the letters go
//! into the filter. A filter kept is a mark on the count row.
//!
//! - On the list `Esc` or `q` closes the picker, in one press, with a
//!   filter in force or not.
//! - On the filter line, typing narrows the list as it does with the
//!   setting off.
//!   `Enter` keeps the narrowed list and goes back to it; `Esc` gives the
//!   whole list back and goes back to it. Neither closes the picker, so
//!   the one press that closes is always pressed on the list.
//! - A file is opened by `Enter` alone. `l` enters a folder and does
//!   nothing on a file, so walking right through a tree never opens one by
//!   overshooting; `h` goes to the folder above.
//!
//! The list's keys are a table of their own (`[keys.picker_list]`), read
//! before the picker's (`Tab`, `C-n`, `C-s`, `A-Enter`… go on working) and
//! never the prompt's: nothing is being typed, so a letter no line names
//! does nothing and goes nowhere. The input method does not compose on the
//! list, since it would take `j` and `k`; on the filter line it does.
//!
//! **A key of the picker that runs a command line hands it the file under
//! the highlight** ([`Editor::picked_file`]): a command that works on 「this
//! file」 and is given no path asks for it and works on that file, so
//! `H = ":history"` is the whole of what a reader writes to see the
//! highlighted file's history. The three history commands ask; a command
//! that does not is run as it would be from the `:` line.

use super::*;
use crate::picker::Item;
use crate::versions::HistoryMode;
use yumete_cjk::actions::{Place, PlaceCmd};

impl Editor {
    /// `[editor] picker_browse`.
    pub fn set_picker_browse(&mut self, on: bool) {
        self.picker_browse = on;
    }

    /// **Whether an open picker's list has the keys**: the setting is on
    /// and no filter is being typed.
    pub fn picker_lists(&self) -> bool {
        self.picker_browse && self.picker.is_some() && !self.picker_box
    }

    /// **Whether the picker's search row is drawn at its top**: always with
    /// the setting off, where the picker is a box being typed into. With the
    /// keys on the list it never is: a filter is typed on the command row
    /// while it is open ([`Self::picker_box_is_a_search`]), and a filter in
    /// force is a mark on the count row ([`Self::picker_filter`]), so the
    /// list stands in the same rows in every state.
    pub fn picker_box_shown(&self) -> bool {
        !self.picker_browse || self.picker.is_none()
    }

    /// Whether a filter is being typed on the filter line of a list that
    /// otherwise has the keys: its `Enter` and `Esc` go back to the list.
    pub fn picker_box_is_a_search(&self) -> bool {
        self.picker_browse && self.picker.is_some() && self.picker_box
    }

    /// A picker has just been shown. One shown over another (a list built
    /// again with another sieve or another reading) keeps the keys where
    /// they were; a new one starts on its list.
    pub(super) fn a_picker_is_shown(&mut self, over_another: bool) {
        if !over_another {
            self.picker_box = false;
        }
    }

    /// One key on the list: the list's table, then the picker's. A key
    /// neither names does nothing.
    pub(super) fn picker_list_key(&mut self, key: Key) {
        let place = Place::PickerList;
        if let Some(commands) = self.commands_in(place, key) {
            self.run_in_place(place, &commands, |e, name| e.picker_list_command(name));
        }
    }

    /// One of the list's commands; the picker's own are the picker's.
    fn picker_list_command(&mut self, name: PlaceCmd) {
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        match name {
            PlaceCmd::MoveLineDown => picker.step(true),
            PlaceCmd::MoveLineUp => picker.step(false),
            PlaceCmd::GotoFileStart => picker.go_to_end(false),
            PlaceCmd::GotoLastLine => picker.go_to_end(true),
            PlaceCmd::FilterEntries => self.open_the_filter_line(false),
            PlaceCmd::NewFilter => self.open_the_filter_line(true),
            // Nothing to clear leaves the highlight where it is.
            PlaceCmd::ClearFilter if !picker.query().is_empty() => picker.clear_query(),
            PlaceCmd::ClearFilter => {}
            PlaceCmd::NormalMode => self.close_picker(),
            PlaceCmd::ParentFolder => self.picker_goes_up(),
            PlaceCmd::EnterFolder => {
                if self.picker_stands_on_a_folder() {
                    self.picker_command(PlaceCmd::Confirm);
                }
            }
            PlaceCmd::EntryHistoryChanges => self.history_of_the_entry(HistoryMode::Changes),
            PlaceCmd::EntryHistoryDiff => self.history_of_the_entry(HistoryMode::Diff),
            PlaceCmd::TrashEntry => self.ask_to_trash_the_entry(),
            PlaceCmd::NewEntry => self.ask_for_a_new_name(),
            PlaceCmd::RenameEntry => self.ask_for_the_new_name(),
            other => self.picker_command(other),
        }
    }

    /// **The filter line's `Enter` and `Esc`**, which with the setting on do
    /// not open and close: `Enter` keeps what the query left of the list,
    /// `Esc` gives the whole list back, and both hand the keys to the list.
    /// `false` when the picker is only typed into and the key is its own.
    pub(super) fn leave_the_filter_line(&mut self, name: PlaceCmd) -> bool {
        if !self.picker_box_is_a_search() {
            return false;
        }
        match name {
            PlaceCmd::Confirm => {}
            PlaceCmd::NormalMode => {
                let (was, on) = std::mem::take(&mut self.picker_box_was);
                if let Some(picker) = self.picker.as_mut() {
                    picker.put_back_query(&was);
                    // The entry highlighted before `/`, or the row it stood
                    // on when it is no longer listed.
                    if let Some((item, at)) = on {
                        if !picker.select(|i| *i == item) {
                            picker.select_at(at);
                        }
                    }
                }
            }
            _ => return false,
        }
        self.picker_box = false;
        true
    }

    /// **`/` and `c`: the filter line opens**, keeping the filter in force
    /// to go on with it (`/`, the caret at its end) or empty for a new one
    /// (`c`). What was in force is kept, for the line's `Esc` to put back:
    /// the query, and the entry highlighted with the row it stood on.
    fn open_the_filter_line(&mut self, empty: bool) {
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        let on = picker.chosen().map(|item| (item, picker.selected()));
        self.picker_box_was = (picker.query().to_string(), on);
        match empty {
            true => picker.clear_query(),
            false => picker.caret_to_end(),
        }
        self.picker_box = true;
    }

    /// **The filter in force on the list** — what the query keeps once the
    /// filter line is closed; `None` when the list is whole or a filter is
    /// being typed. The front end shows it as a mark on the count row.
    pub fn picker_filter(&self) -> Option<&str> {
        match self.picker_lists() {
            true => self
                .picker
                .as_ref()
                .map(crate::picker::Picker::query)
                .filter(|q| !q.is_empty()),
            false => None,
        }
    }

    /// `h`: the folder above the one the explorer lists, with the highlight
    /// on the folder just left, so `h` then `l` comes back to where it was.
    /// Other pickers, and the root of the disk, have no folder to leave.
    fn picker_goes_up(&mut self) {
        let Some(picker) = self.picker.as_ref().filter(|p| p.browsing) else {
            return;
        };
        let Some(here) = picker.root.clone() else {
            return;
        };
        let Some(above) = here.parent().map(Path::to_path_buf) else {
            return;
        };
        let sieve = picker.sieve.clone().unwrap_or_else(Self::explorer_sieve);
        self.close_picker();
        self.browse(&above, sieve);
        let left = here
            .file_name()
            .map(|name| format!("{}/", name.to_string_lossy()));
        if let (Some(left), Some(picker)) = (left, self.picker.as_mut()) {
            picker.select(|item| matches!(item, Item::Dir(name) if *name == left));
        }
    }

    /// **Whether `l` has a folder to enter**: the highlight is on a folder
    /// of the explorer's list, and not on `../`, which is the way up and
    /// `h`'s.
    pub fn picker_stands_on_a_folder(&self) -> bool {
        self.picker
            .as_ref()
            .filter(|p| p.browsing)
            .and_then(crate::picker::Picker::chosen)
            .is_some_and(|item| matches!(item, Item::Dir(name) if name != "../"))
    }

    /// Whether `h` has a folder to go up to.
    pub fn picker_can_go_up(&self) -> bool {
        self.picker
            .as_ref()
            .filter(|p| p.browsing)
            .and_then(|p| p.root.as_deref())
            .and_then(Path::parent)
            .is_some()
    }

    /// **The file under the highlight**, whole: a file or a changed file
    /// from the picker's root, or the file of an open buffer. `None` on a
    /// folder, a place, a version, and every row that is not one file.
    pub(super) fn picked_file(&self) -> Option<PathBuf> {
        let picker = self.picker.as_ref()?;
        match picker.chosen()? {
            Item::File(path) | Item::Changed(path, _) => Some(match &picker.root {
                Some(root) => root.join(&path),
                None => PathBuf::from(&path),
            }),
            Item::Buffer(i, _) => self
                .buffers
                .get(i)
                .and_then(|b| b.path())
                .map(Path::to_path_buf),
            _ => None,
        }
    }

    /// Whether the entry under the highlight is one file, for the hint.
    pub fn picker_stands_on_a_file(&self) -> bool {
        self.picked_file().is_some()
    }

    /// `v` and `V` on the list: the highlighted file's history.
    fn history_of_the_entry(&mut self, mode: HistoryMode) {
        if let Some(file) = self.picked_file() {
            self.history_of_a_file(mode, Some(file));
        }
    }

    /// **`:history [path]` and its two sisters.** With no path it is the
    /// history of the file the keys are in, listed as it always was (over
    /// an open picker, in place of it).
    ///
    /// With a path, or run from a key of a picker's list standing on a file,
    /// the history is that file's. **Whether it has any is asked first**
    /// ([`Self::history_to_list`]): with none, that is said and nothing
    /// changes — no buffer is made or switched to, and a picker the key was
    /// pressed in stays open. With some, the file is opened, as `:open`
    /// would, and the list takes the picker's place, of the buffer the file
    /// is in. So everything the list does — the previews against what is
    /// being written, the comparison `Enter` opens, putting a version back —
    /// is about a text on the screen behind it, and none of it reaches into
    /// a file nobody is looking at.
    pub(super) fn history_of_a_file(&mut self, mode: HistoryMode, asked: Option<PathBuf>) {
        let Some(file) = asked.or_else(|| self.picked_for_commands.clone()) else {
            return self.open_history_picker(mode);
        };
        if let Err(why) = self.history_to_list(&file) {
            self.status = why;
            return;
        }
        if self.picker.is_some() {
            self.close_picker();
        }
        let here = self
            .file_of_the_history()
            .is_some_and(|open| same_file(&open, &file));
        if !here {
            if let Err(err) = self.open_file(&file) {
                self.status = say!("buffer.cannot-open", file.display(), err);
                return;
            }
        }
        self.open_history_picker(mode);
    }
}

/// Whether two spellings name one file.
pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use crate::vcs::git_at;

    /// A scratch folder, emptied.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "yumete-picker-browse-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::canonicalize(&dir).unwrap()
    }

    /// Three files and a folder with one more, the first of them open, and
    /// the setting on.
    fn on_a_folder(name: &str) -> (PathBuf, Editor) {
        let dir = scratch(name);
        for file in ["alpha.txt", "beta.txt", "gamma.txt"] {
            std::fs::write(dir.join(file), format!("{file}\n")).unwrap();
        }
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        std::fs::write(dir.join("notes").join("delta.txt"), "delta\n").unwrap();
        let mut ed = Editor::new();
        ed.set_root(&dir);
        ed.set_working_dir(&dir);
        ed.open_file(dir.join("alpha.txt")).unwrap();
        ed.set_picker_browse(true);
        (dir, ed)
    }

    fn press(ed: &mut Editor, keys: &str) {
        for c in keys.chars() {
            ed.on_key(Key::Char(c));
        }
    }

    /// The file picker, with its walk done.
    fn files(ed: &mut Editor) {
        press(ed, " f");
        ed.wait_for_the_picker();
    }

    fn label(ed: &Editor) -> String {
        ed.picker()
            .and_then(|p| p.chosen())
            .map(|i| i.label().to_string())
            .unwrap_or_default()
    }

    fn labels(ed: &Editor) -> Vec<String> {
        ed.picker()
            .map(|p| p.matches().iter().map(|i| i.label().to_string()).collect())
            .unwrap_or_default()
    }

    fn query(ed: &Editor) -> String {
        ed.picker()
            .map(|p| p.query().to_string())
            .unwrap_or_default()
    }

    /// Walk the list with `j` until the highlight is on `name`.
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

    fn lines(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn hint(ed: &Editor) -> String {
        format!("{:?}", ed.hint())
    }

    #[test]
    fn the_letters_walk_the_list_and_none_is_typed() {
        let (_dir, mut ed) = on_a_folder("walk");
        files(&mut ed);
        assert!(ed.picker_lists(), "a picker opens on its list");
        let all = labels(&ed);
        assert!(all.len() >= 4, "{all:?}");
        let at = |ed: &Editor| ed.picker().map(|p| p.selected()).unwrap();
        assert_eq!(at(&ed), 0);
        ed.on_key(Key::Char('j'));
        assert_eq!(at(&ed), 1, "j is the entry below");
        ed.on_key(Key::Down);
        assert_eq!(at(&ed), 2, "and so is the arrow");
        ed.on_key(Key::Char('k'));
        assert_eq!(at(&ed), 1, "k is the entry above");
        ed.on_key(Key::Up);
        assert_eq!(at(&ed), 0);
        ed.on_key(Key::Char('G'));
        assert_eq!(at(&ed), all.len() - 1, "G is the last entry");
        ed.on_key(Key::Char('g'));
        assert_eq!(at(&ed), 0, "g is the first");
        // The picker's own keys go on working there.
        ed.on_key(Key::Tab);
        assert_eq!(at(&ed), 1, "Tab still walks");
        ed.on_key(Key::Ctrl('n'));
        assert_eq!(at(&ed), 2, "and C-n");
        // A letter no line names does nothing and is typed nowhere.
        for c in ['w', 'z', '1', ' ', ':'] {
            ed.on_key(Key::Char(c));
        }
        assert_eq!(
            (at(&ed), query(&ed).as_str(), labels(&ed)),
            (2, "", all),
            "nothing typed, nothing moved"
        );
        assert_eq!(ed.mode(), Mode::Picker);
    }

    #[test]
    fn esc_and_q_close_the_picker_in_one_press() {
        let (_dir, mut ed) = on_a_folder("close");
        for key in [Key::Esc, Key::Char('q'), Key::Ctrl('c')] {
            files(&mut ed);
            ed.on_key(key);
            assert_eq!(ed.mode(), Mode::Normal, "{key:?} closes from the list");
            assert!(ed.picker().is_none());
        }
        // With a filter in force too.
        files(&mut ed);
        press(&mut ed, "/gam");
        ed.on_key(Key::Enter);
        assert!(ed.picker_lists());
        assert_eq!(
            (query(&ed).as_str(), labels(&ed)),
            ("gam", vec!["gamma.txt".to_string()])
        );
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode(), Mode::Normal, "one press, filter or no filter");
    }

    #[test]
    fn the_filter_line_narrows_and_its_enter_and_esc_go_back_to_the_list() {
        let (_dir, mut ed) = on_a_folder("box");
        files(&mut ed);
        let all = labels(&ed);
        assert!(
            !ed.picker_box_shown(),
            "no row at the top, whatever the state"
        );
        assert_eq!(
            ed.picker_filter(),
            None,
            "and no filter while the list is whole"
        );
        ed.on_key(Key::Char('/'));
        assert!(!ed.picker_lists() && ed.picker_box_is_a_search() && !ed.picker_box_shown());
        press(&mut ed, "bet");
        assert_eq!(
            labels(&ed),
            ["beta.txt"],
            "typing narrows as it does with the setting off"
        );
        assert_eq!(
            ed.picker_filter(),
            None,
            "a filter being typed is not yet one in force"
        );
        // The box's own editing keys are the prompt's.
        ed.on_key(Key::Backspace);
        assert_eq!(query(&ed), "be");
        ed.on_key(Key::Enter);
        assert!(ed.picker_lists(), "Enter hands the keys back to the list");
        assert_eq!(ed.mode(), Mode::Picker, "and opens nothing");
        assert_eq!(
            ed.picker_filter(),
            Some("be"),
            "what narrowed the list is kept, and said"
        );
        // The letters are the list's again.
        ed.on_key(Key::Char('j'));
        assert_eq!(query(&ed), "be");
        // `/` goes back into the box on the filter, the caret at its end;
        // Esc there puts back the filter that was in force.
        ed.on_key(Key::Char('/'));
        ed.on_key(Key::Char('t'));
        assert_eq!(query(&ed), "bet", "typed at the end of the filter kept");
        ed.on_key(Key::Esc);
        assert_eq!(
            ed.mode(),
            Mode::Picker,
            "Esc in the box does not close the picker"
        );
        assert!(ed.picker_lists());
        assert_eq!(
            ed.picker_filter(),
            Some("be"),
            "the filter before `/` is back"
        );
        // `c` opens the box empty, for a new filter; Esc there too puts
        // back what was in force.
        ed.on_key(Key::Char('c'));
        assert!(ed.picker_box_is_a_search());
        assert_eq!(query(&ed), "", "a new filter starts empty");
        press(&mut ed, "gam");
        assert_eq!(labels(&ed), ["gamma.txt"]);
        ed.on_key(Key::Esc);
        assert_eq!(ed.picker_filter(), Some("be"));
        // `x` clears the filter: the list is whole again, and the keys stay
        // on it.
        ed.on_key(Key::Char('x'));
        assert!(ed.picker_lists());
        assert_eq!(
            (query(&ed).as_str(), labels(&ed)),
            ("", all.clone()),
            "the list is whole again"
        );
        assert_eq!(ed.picker_filter(), None);
        // With nothing to clear, `x` does nothing, not even move the
        // highlight; a box opened on a whole list and left with Esc leaves
        // it whole.
        ed.on_key(Key::Char('j'));
        ed.on_key(Key::Char('x'));
        assert_eq!(
            (labels(&ed), ed.picker().map(|p| p.selected())),
            (all.clone(), Some(1))
        );
        ed.on_key(Key::Char('/'));
        press(&mut ed, "al");
        ed.on_key(Key::Esc);
        assert_eq!((query(&ed).as_str(), labels(&ed)), ("", all));
    }

    #[test]
    fn enter_opens_and_only_enter() {
        let (dir, mut ed) = on_a_folder("enter");
        files(&mut ed);
        stand_on(&mut ed, "gamma.txt");
        ed.on_key(Key::Char('l'));
        assert_eq!(ed.mode(), Mode::Picker, "l does not open a file");
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("alpha.txt").as_path())
        );
        ed.on_key(Key::Enter);
        assert_eq!(ed.mode(), Mode::Normal);
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("gamma.txt").as_path()),
            "Enter does"
        );
    }

    #[test]
    fn h_and_l_walk_folders_where_there_are_folders() {
        let (dir, mut ed) = on_a_folder("folders");
        press(&mut ed, " e");
        assert!(ed.picker().is_some_and(|p| p.browsing), "the explorer");
        let root = |ed: &Editor| ed.picker().and_then(|p| p.root.clone()).unwrap();
        assert_eq!(root(&ed), dir);
        stand_on(&mut ed, "alpha.txt");
        ed.on_key(Key::Char('l'));
        assert_eq!(
            (root(&ed), label(&ed)),
            (dir.clone(), "alpha.txt".to_string()),
            "l on a file does nothing"
        );
        stand_on(&mut ed, "notes/");
        ed.on_key(Key::Char('l'));
        assert_eq!(root(&ed), dir.join("notes"), "l enters the folder");
        assert!(ed.picker_lists(), "and the keys are still on the list");
        assert!(labels(&ed).contains(&"delta.txt".to_string()));
        // `l` on `../` is not the way up: that is `h`'s.
        stand_on(&mut ed, "../");
        ed.on_key(Key::Char('l'));
        assert_eq!(root(&ed), dir.join("notes"), "l on ../ does nothing");
        ed.on_key(Key::Char('h'));
        assert_eq!(root(&ed), dir, "h goes to the folder above");
        assert_eq!(
            label(&ed),
            "notes/",
            "with the highlight on the folder just left"
        );
        assert!(ed.picker_lists());
        // So `h` and `l` go back and forth.
        ed.on_key(Key::Char('l'));
        assert_eq!(root(&ed), dir.join("notes"));
        ed.on_key(Key::Char('h'));
        assert_eq!((root(&ed), label(&ed)), (dir.clone(), "notes/".to_string()));
        ed.on_key(Key::Esc);

        // A picker with no folders: the two keys do nothing.
        press(&mut ed, " b");
        let before = (label(&ed), ed.picker().map(|p| p.title.clone()));
        ed.on_key(Key::Char('h'));
        ed.on_key(Key::Char('l'));
        assert_eq!((label(&ed), ed.picker().map(|p| p.title.clone())), before);
        assert_eq!(ed.mode(), Mode::Picker);
    }

    #[test]
    fn v_and_capital_v_are_the_highlighted_files_history() {
        let (dir, mut ed) = on_a_folder("history");
        git_at(&dir, 1_700_000_000, &["init", "-q", "-b", "main", "."]);
        git_at(&dir, 1_700_000_000, &["add", "-A"]);
        git_at(&dir, 1_700_000_000, &["commit", "-qm", "First"]);
        std::fs::write(dir.join("beta.txt"), "beta, again\n").unwrap();
        git_at(&dir, 1_700_000_600, &["add", "-A"]);
        git_at(&dir, 1_700_000_600, &["commit", "-qm", "Beta again"]);

        for (key, mode) in [('v', HistoryMode::Changes), ('V', HistoryMode::Diff)] {
            ed.open_file(dir.join("alpha.txt")).unwrap();
            files(&mut ed);
            stand_on(&mut ed, "beta.txt");
            assert!(ed.picker_stands_on_a_file());
            ed.on_key(Key::Char(key));
            assert_eq!(
                ed.mode(),
                Mode::Picker,
                "{key}: the history list took the picker's place"
            );
            assert_eq!(
                ed.current_buffer().path(),
                Some(dir.join("beta.txt").as_path()),
                "the file is opened first"
            );
            assert_eq!(ed.history_mode(), mode);
            let rows = labels(&ed);
            assert!(
                rows.iter().any(|r| r.contains("Beta again"))
                    && rows.iter().any(|r| r.contains("First")),
                "{rows:?}"
            );
            assert!(ed.picker_lists(), "and it too opens on its list");
            ed.on_key(Key::Esc);
        }

        // On a folder there is no file to ask about.
        press(&mut ed, " e");
        stand_on(&mut ed, "notes/");
        assert!(!ed.picker_stands_on_a_file());
        ed.on_key(Key::Char('v'));
        assert!(
            ed.picker().is_some_and(|p| p.browsing),
            "v does nothing on a folder"
        );
    }

    #[test]
    fn the_history_commands_take_a_path() {
        let (dir, mut ed) = on_a_folder("path");
        git_at(&dir, 1_700_000_000, &["init", "-q", "-b", "main", "."]);
        git_at(&dir, 1_700_000_000, &["add", "-A"]);
        git_at(&dir, 1_700_000_000, &["commit", "-qm", "First"]);
        ed.execute(":history-diff gamma.txt").unwrap();
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("gamma.txt").as_path()),
            "a path from the working folder"
        );
        assert_eq!(ed.history_mode(), HistoryMode::Diff);
        assert!(labels(&ed).iter().any(|r| r.contains("First")));
        ed.on_key(Key::Esc);
        // With none it is the history of the file the keys are in.
        ed.execute(":history").unwrap();
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("gamma.txt").as_path())
        );
        assert_eq!(ed.history_mode(), HistoryMode::Open);
        ed.on_key(Key::Esc);
        // A file that cannot be opened says so and lists nothing.
        ed.execute(":history notes").unwrap();
        assert!(ed.picker().is_none());
    }

    #[test]
    fn a_reader_binds_the_lists_keys() {
        let (dir, mut ed) = on_a_folder("bind");
        git_at(&dir, 1_700_000_000, &["init", "-q", "-b", "main", "."]);
        git_at(&dir, 1_700_000_000, &["add", "-A"]);
        git_at(&dir, 1_700_000_000, &["commit", "-qm", "First"]);
        ed.set_place_bindings(
            Place::PickerList,
            lines(&[
                ("n", "move_line_down"),
                ("j", "no_op"),
                ("x", "@jj"),
                ("H", ":history"),
                ("C-o", "open_entry_keep_picker"),
            ]),
        );
        files(&mut ed);
        let at = |ed: &Editor| ed.picker().map(|p| p.selected()).unwrap();
        ed.on_key(Key::Char('n'));
        assert_eq!(at(&ed), 1, "a command of the list, by name");
        ed.on_key(Key::Char('j'));
        assert_eq!(at(&ed), 1, "a default key unbound");
        // Keys a line plays are the list's default keys: the reader's own
        // lines are not read for them, so `j` walks here.
        ed.on_key(Key::Char('x'));
        assert_eq!(at(&ed), 3, "keys played into the list");
        // A command line is handed the file under the highlight.
        stand_on_with(&mut ed, "gamma.txt", 'n');
        ed.on_key(Key::Char('H'));
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("gamma.txt").as_path())
        );
        assert_eq!(ed.history_mode(), HistoryMode::Open);
        assert!(labels(&ed).iter().any(|r| r.contains("First")));
        ed.on_key(Key::Esc);
        // A picker's command bound on the list.
        files(&mut ed);
        stand_on_with(&mut ed, "beta.txt", 'n');
        ed.on_key(Key::Ctrl('o'));
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("beta.txt").as_path())
        );
        assert!(ed.picker_lists(), "opened, and the picker kept on its list");
        // The hint row names the reader's key for moving.
        assert!(hint(&ed).contains("\"k n\""), "{}", hint(&ed));
    }

    /// As [`stand_on`], walking with the reader's own key.
    fn stand_on_with(ed: &mut Editor, name: &str, down: char) {
        ed.on_key(Key::Char('g'));
        for _ in 0..64 {
            if label(ed) == name {
                return;
            }
            ed.on_key(Key::Char(down));
        }
        panic!("no row `{name}` among {:?}", labels(ed));
    }

    /// With the setting off a picker's keys run as they always did: a
    /// history line bound in `[keys.picker]` lists the history of the file
    /// the keys are in, over the picker, and not the highlighted file's.
    #[test]
    fn with_the_setting_off_a_bound_history_line_is_the_current_files() {
        let (dir, mut ed) = on_a_folder("typed");
        ed.set_picker_browse(false);
        git_at(&dir, 1_700_000_000, &["init", "-q", "-b", "main", "."]);
        git_at(&dir, 1_700_000_000, &["add", "-A"]);
        git_at(&dir, 1_700_000_000, &["commit", "-qm", "First"]);
        ed.set_place_bindings(
            Place::Picker,
            lines(&[("C-y", ":history-changes"), ("C-h", ":history")]),
        );
        files(&mut ed);
        press(&mut ed, "gam");
        let buffers = ed.buffer_count();
        ed.on_key(Key::Ctrl('y'));
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("alpha.txt").as_path()),
            "the file the keys are in"
        );
        assert_eq!(ed.buffer_count(), buffers, "nothing opened");
        assert_eq!(ed.history_mode(), HistoryMode::Changes);
        assert!(
            ed.picker().is_some_and(|p| p.title.contains("alpha.txt")),
            "{:?}",
            ed.picker().map(|p| p.title.clone())
        );
        // `:history` from inside a history list builds it again in place.
        ed.on_key(Key::Ctrl('h'));
        assert_eq!(ed.history_mode(), HistoryMode::Open);
        assert!(ed.picker().is_some_and(|p| p.title.contains("alpha.txt")));
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("alpha.txt").as_path())
        );
    }

    #[test]
    fn text_that_arrives_on_the_list_goes_nowhere() {
        let (_dir, mut ed) = on_a_folder("text");
        files(&mut ed);
        let all = labels(&ed);
        ed.insert_committed("中文");
        assert_eq!(
            (query(&ed).as_str(), labels(&ed)),
            ("", all),
            "a commit is typed nowhere on the list"
        );
        ed.on_key(Key::Char('/'));
        ed.insert_committed("al");
        assert_eq!(query(&ed), "al", "in the box they are");
    }

    #[test]
    fn with_the_setting_off_a_picker_is_typed_into() {
        let (_dir, mut ed) = on_a_folder("off");
        ed.set_picker_browse(false);
        files(&mut ed);
        assert!(!ed.picker_lists() && ed.picker_box_shown() && !ed.picker_box_is_a_search());
        assert_eq!(
            ed.picker_filter(),
            None,
            "no mark: the query is the box itself"
        );
        press(&mut ed, "jk/q");
        assert_eq!(ed.picker_filter(), None);
        assert_eq!(query(&ed), "jk/q", "every letter is the query's");
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode(), Mode::Normal, "and Esc closes");
        // `[keys.picker_list]` is not read there.
        ed.set_place_bindings(Place::PickerList, lines(&[("C-j", "move_line_down")]));
        files(&mut ed);
        ed.on_key(Key::Ctrl('j'));
        assert_eq!(ed.picker().map(|p| p.selected()), Some(0));
    }

    #[test]
    fn the_command_palette_and_the_prompts_are_as_they_were() {
        let (_dir, mut ed) = on_a_folder("prompts");
        press(&mut ed, "::jk");
        assert_eq!(ed.prompt(), Some(("::", "jk")), "the palette is typed into");
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode(), Mode::Normal);
        press(&mut ed, ":jq");
        assert_eq!(ed.prompt(), Some((":", "jq")));
        ed.on_key(Key::Esc);
        press(&mut ed, "/jk");
        assert_eq!(
            ed.prompt().map(|(_, typed)| typed.to_string()).as_deref(),
            Some("jk")
        );
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode(), Mode::Normal);
    }

    #[test]
    fn a_picker_reopened_or_kept_is_on_its_list() {
        let (dir, mut ed) = on_a_folder("again");
        files(&mut ed);
        press(&mut ed, "/gam");
        ed.on_key(Key::Enter);
        ed.on_key(Key::Esc);
        // `Space '`: the picker closed last, with what narrowed it.
        press(&mut ed, " '");
        assert!(ed.picker_lists());
        assert_eq!(
            (query(&ed).as_str(), label(&ed).as_str()),
            ("gam", "gamma.txt")
        );
        // `A-Enter` opens the entry and keeps the picker, keys on the list.
        ed.on_key(Key::Alt('\n'));
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("gamma.txt").as_path())
        );
        assert!(ed.picker_lists());
        ed.on_key(Key::Esc);
        // Closed from inside the box, it comes back on its list.
        files(&mut ed);
        press(&mut ed, "/be");
        ed.on_key(Key::Ctrl('c'));
        assert_eq!(
            ed.mode(),
            Mode::Picker,
            "C-c in the box cancels the search, as Esc does"
        );
        ed.on_key(Key::Esc);
        // The setting now off, the same picker comes back to be typed into.
        ed.set_picker_browse(false);
        press(&mut ed, " '");
        assert!(!ed.picker_lists());
        press(&mut ed, "j");
        assert_eq!(query(&ed), "j");
    }

    #[test]
    fn the_keys_are_the_same_under_vim() {
        let (_dir, mut ed) = on_a_folder("vim");
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        files(&mut ed);
        assert!(ed.picker_lists());
        ed.on_key(Key::Char('j'));
        assert_eq!(ed.picker().map(|p| p.selected()), Some(1));
        press(&mut ed, "/gam");
        ed.on_key(Key::Enter);
        assert_eq!(label(&ed), "gamma.txt");
        ed.on_key(Key::Char('q'));
        assert_eq!(ed.mode(), Mode::Normal);
    }

    #[test]
    fn the_hint_names_the_keys_of_where_the_keys_are() {
        let (_dir, mut ed) = on_a_folder("hint");
        files(&mut ed);
        stand_on(&mut ed, "beta.txt");
        let said = hint(&ed);
        for cell in ["\"/\"", "j k", "Esc q", "v V", "Enter"] {
            assert!(said.contains(cell), "`{cell}` in {said}");
        }
        assert!(!said.contains("h l"), "no folders here: {said}");
        assert!(
            !said.contains("Tab"),
            "the list's own keys, not the box's: {said}"
        );
        assert!(
            !said.contains("\"x\"") && !said.contains("\"c\""),
            "no filter, nothing to clear or redo: {said}"
        );
        // With a filter in force, `x` clears it and `c` starts a new one.
        press(&mut ed, "/ta");
        ed.on_key(Key::Enter);
        let said = hint(&ed);
        assert!(
            said.contains(&say!("hint.picker.clear-filter")) && said.contains("\"x\""),
            "{said}"
        );
        assert!(
            said.contains(&say!("hint.picker.new-filter")) && said.contains("\"c\""),
            "{said}"
        );
        ed.on_key(Key::Char('x'));
        stand_on(&mut ed, "beta.txt");
        // In the box, Enter and Esc by what they do there.
        ed.on_key(Key::Char('/'));
        let said = hint(&ed);
        assert!(said.contains(&say!("hint.picker.keep-filter")), "{said}");
        assert!(said.contains(&say!("hint.picker.cancel-search")), "{said}");
        assert!(!said.contains("v V"), "{said}");
        ed.on_key(Key::Esc);
        ed.on_key(Key::Esc);
        // The explorer names the folder keys, and `v V` only on a file.
        press(&mut ed, " e");
        stand_on(&mut ed, "notes/");
        let said = hint(&ed);
        assert!(said.contains("h l"), "{said}");
        assert!(!said.contains("v V"), "{said}");
        // On a file `l` enters nothing, and on `../` neither: only `h` is named.
        for row in ["alpha.txt", "../"] {
            stand_on(&mut ed, row);
            let said = hint(&ed);
            assert!(
                said.contains("\"h\"") && !said.contains("h l"),
                "{row}: {said}"
            );
            assert!(
                said.contains(&say!("hint.picker.folder-up"))
                    && !said.contains(&say!("hint.picker.folders")),
                "{said}"
            );
        }
        // The ways out come right after `Enter`, ahead of every cell a narrow
        // row would cut.
        let said = hint(&ed);
        let (enter, out, walk) = (
            said.find("Enter").unwrap(),
            said.find("Esc q").unwrap(),
            said.find("j k").unwrap(),
        );
        assert!(enter < out && out < walk, "{said}");
        ed.on_key(Key::Char('/'));
        let said = hint(&ed);
        let cancel = said.find(&say!("hint.picker.cancel-search")).unwrap();
        assert!(
            cancel < said.find(&say!("hint.sidebar.move")).unwrap_or(usize::MAX),
            "{said}"
        );
    }

    #[test]
    fn the_readers_normal_lines_follow_them_onto_the_list() {
        let (_dir, mut ed) = on_a_folder("inherit");
        let mut normal = HashMap::new();
        normal.insert("n".to_string(), "move_line_down".to_string());
        normal.insert("e".to_string(), "move_line_up".to_string());
        ed.set_key_aliases(normal);
        files(&mut ed);
        let at = |ed: &Editor| ed.picker().map(|p| p.selected()).unwrap();
        ed.on_key(Key::Char('n'));
        ed.on_key(Key::Char('n'));
        ed.on_key(Key::Char('e'));
        assert_eq!(
            at(&ed),
            1,
            "a Colemak reader's n and e walk the list as they walk the text"
        );
        ed.on_key(Key::Esc);
        ed.set_place_inheritance(false);
        files(&mut ed);
        ed.on_key(Key::Char('n'));
        assert_eq!(at(&ed), 0, "with [keys] inherit off they do not");
    }

    #[test]
    fn capital_j_and_k_page_the_preview() {
        let (dir, mut ed) = on_a_folder("page");
        let text: String = (0..300).map(|n| format!("row {n:05}\n")).collect();
        std::fs::write(dir.join("long.txt"), text).unwrap();
        files(&mut ed);
        stand_on(&mut ed, "long.txt");
        ed.note_preview_rows(20);
        let first = |ed: &Editor| {
            ed.picker_preview(20)
                .expect("a preview")
                .1
                .first()
                .cloned()
                .unwrap_or_default()
        };
        assert_eq!(first(&ed), "row 00000");
        ed.on_key(Key::Char('J'));
        assert_eq!(first(&ed), "row 00019");
        ed.on_key(Key::Char('K'));
        assert_eq!(first(&ed), "row 00000");
        // The picker's own two keys still do.
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first(&ed), "row 00019");
    }

    /// **`v`, `V` and the path form ask before they open**: with no history
    /// to list they say so and leave everything as it was.
    #[test]
    fn the_history_of_a_file_with_none_opens_nothing() {
        let (dir, mut ed) = on_a_folder("none");
        let still = |ed: &Editor, buffers: usize| {
            assert_eq!(
                ed.current_buffer().path(),
                Some(dir.join("alpha.txt").as_path()),
                "no switch"
            );
            assert_eq!(ed.buffer_count(), buffers, "no buffer made");
        };
        let buffers = ed.buffer_count();
        // A path that names no file.
        ed.execute(":history-diff nosuch.txt").unwrap();
        still(&ed, buffers);
        assert!(ed.picker().is_none());
        assert_eq!(
            ed.status(),
            say!("history.no-such-file", dir.join("nosuch.txt").display())
        );
        // A file outside any repository, never saved from here: the picker
        // the key was pressed in stays open.
        files(&mut ed);
        stand_on(&mut ed, "beta.txt");
        ed.on_key(Key::Char('v'));
        still(&ed, buffers);
        assert_eq!(label(&ed), "beta.txt", "the file picker stays");
        assert_eq!(ed.status(), say!("history.none", "beta.txt"));
        ed.on_key(Key::Esc);
        // Local history off, and no commits: why there is none.
        ed.set_keeping_history(false);
        files(&mut ed);
        stand_on(&mut ed, "beta.txt");
        ed.on_key(Key::Char('V'));
        still(&ed, buffers);
        assert_eq!(ed.status(), say!("history.off"));
        ed.on_key(Key::Esc);
        // A private run with commits: the commits are history enough.
        ed.set_keeping_history(true);
        ed.set_remembering(false);
        git_at(&dir, 1_700_000_000, &["init", "-q", "-b", "main", "."]);
        git_at(&dir, 1_700_000_000, &["add", "-A"]);
        git_at(&dir, 1_700_000_000, &["commit", "-qm", "First"]);
        files(&mut ed);
        stand_on(&mut ed, "beta.txt");
        ed.on_key(Key::Char('v'));
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("beta.txt").as_path())
        );
        assert!(
            labels(&ed).iter().any(|r| r.contains("First")),
            "{:?}",
            labels(&ed)
        );
    }

    /// A file git still lists but that is gone from the disk has nothing to
    /// open: `v` on it in the changed-files picker makes no empty buffer.
    #[test]
    fn a_file_deleted_from_the_disk_is_not_made_again() {
        let (dir, mut ed) = on_a_folder("deleted");
        git_at(&dir, 1_700_000_000, &["init", "-q", "-b", "main", "."]);
        git_at(&dir, 1_700_000_000, &["add", "-A"]);
        git_at(&dir, 1_700_000_000, &["commit", "-qm", "First"]);
        std::fs::remove_file(dir.join("gamma.txt")).unwrap();
        let buffers = ed.buffer_count();
        press(&mut ed, " g");
        ed.wait_for_the_picker();
        assert!(
            labels(&ed).iter().any(|l| l == "gamma.txt"),
            "{:?}",
            labels(&ed)
        );
        stand_on(&mut ed, "gamma.txt");
        ed.on_key(Key::Char('v'));
        assert_eq!(ed.buffer_count(), buffers, "no empty buffer");
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("alpha.txt").as_path())
        );
        assert_eq!(
            ed.status(),
            say!("history.no-such-file", dir.join("gamma.txt").display())
        );
        assert_eq!(label(&ed), "gamma.txt", "the picker stays");
    }

    /// **Every line of the reader's comes before any default on the list**,
    /// and a line that followed from Normal mode never takes its ways out.
    #[test]
    fn the_readers_lines_win_and_none_takes_the_ways_out() {
        let (dir, mut ed) = on_a_folder("doors");
        ed.set_place_bindings(
            Place::Picker,
            lines(&[("<enter>", "open_entry_keep_picker")]),
        );
        files(&mut ed);
        stand_on(&mut ed, "beta.txt");
        ed.on_key(Key::Enter);
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("beta.txt").as_path())
        );
        assert!(
            ed.picker_lists(),
            "[keys.picker]'s Enter, ahead of the list's default"
        );
        ed.on_key(Key::Esc);
        ed.set_place_bindings(Place::Picker, lines(&[]));
        let mut normal = HashMap::new();
        for (key, name) in [
            ("<enter>", "move_line_down"),
            ("q", "move_line_down"),
            ("/", "move_line_down"),
            ("n", "move_line_down"),
        ] {
            normal.insert(key.to_string(), name.to_string());
        }
        ed.set_key_aliases(normal);
        files(&mut ed);
        ed.on_key(Key::Char('n'));
        assert_eq!(
            ed.picker().map(|p| p.selected()),
            Some(1),
            "a followed line walks"
        );
        ed.on_key(Key::Char('/'));
        assert!(ed.picker_box_is_a_search(), "but `/` still opens the box");
        ed.on_key(Key::Esc);
        stand_on(&mut ed, "gamma.txt");
        ed.on_key(Key::Enter);
        assert_eq!(
            ed.current_buffer().path(),
            Some(dir.join("gamma.txt").as_path()),
            "and Enter still opens"
        );
        files(&mut ed);
        ed.on_key(Key::Char('q'));
        assert_eq!(ed.mode(), Mode::Normal, "and q still closes");
    }
}
