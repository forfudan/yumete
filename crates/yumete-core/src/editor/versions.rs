//! **Local history, the editor's side**: a version kept at every save, and
//! the two commands that read them — `:history` and `:history-label`. The
//! shelves themselves are [`crate::versions`].
//!
//! **Where a file's versions go.** Inside a book — a folder with `.yumete/`
//! above the file, found the way the book's root is ([`book_root`]) — they go
//! in `<book>/.yumete/history/`, keyed by the path from the book's root, so
//! they travel with the manuscript (a copied or synced book takes its history
//! along) and a chapter opened from anywhere finds the same shelf. Asked from
//! the **file**, not from the working directory, as a language server's root
//! is: the versions belong to the chapter, whichever folder the terminal is
//! standing in. A file in no book falls back to `<data dir>/history/`, keyed
//! by its absolute path, beside the sessions and the unnamed buffers' drafts.

use super::*;
use crate::picker::Item;
use crate::versions::{self, HistoryMode, Kept, Seen, Shelf, Version};

/// Where one file's versions are kept.
pub(super) struct Place {
    /// The store: a book's `.yumete/history`, or the data directory's.
    pub(super) store: PathBuf,
    /// The file's key in it: its path from the book's root with `/` between
    /// folders, or its absolute path outside a book.
    pub(super) key: String,
    /// What a relative key is relative to — the book's root; `None` when the
    /// key is absolute.
    base: Option<PathBuf>,
}

/// **How the row under the highlight reads**, worked out once and asked by
/// everything that shows it: the preview and its heading, the painter, the
/// hint's `Enter`, and `Enter` itself. One answer, so no two of them can
/// say different things about whether there is a version before to compare
/// with, or whether the version has a text at all.
pub(crate) struct Reading {
    /// The version's own text, or the sentence said in its place: the list
    /// is of another file, the commit does not hold the file, what it holds
    /// is no text.
    pub(super) text: Result<String, String>,
    /// What stands on the old side.
    pub(super) before: Before,
    /// The preview's rows, whole.
    lines: Vec<String>,
    /// What those rows are.
    rows: Rows,
}

/// What stands before a version, in the reading that compares it with one.
pub(crate) enum Before {
    /// The reading asks for none: the version alone, or against the buffer.
    Unasked,
    /// Nothing came before it: it is the first.
    First,
    /// The version before, and its text.
    Read(Item, String),
    /// There is a version before, and it has no text to compare with — the
    /// commit before does not hold the file, or holds something that is not
    /// text.
    Unread(Item),
}

/// What a preview's rows are, which is how they are painted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rows {
    /// The version's text, coloured as the file.
    Text,
    /// A word diff.
    Diff,
    /// A sentence in the text's place, wrapped to the pane.
    Notice,
}

impl Editor {
    /// `[editor] history`: whether a save keeps a version of the file.
    pub fn set_keeping_history(&mut self, on: bool) {
        self.keeps_history = on;
    }

    /// **Hold local history's clock at `secs`**, or let it read the system
    /// clock again with `None`: the merge window and the thinning are about
    /// time, and a test cannot wait ten minutes.
    #[doc(hidden)]
    pub fn set_history_clock(&mut self, secs: Option<i64>) {
        self.history_clock = secs;
    }

    pub(super) fn history_now(&self) -> i64 {
        self.history_clock.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        })
    }

    /// **Why this run keeps no versions**, or `None` when it keeps them.
    ///
    /// `--private`, `[editor] remember = false` and `--shot` all turn
    /// [`Self::remembers`] off, and with it every read and write of history:
    /// a run that forgets where it has been does not leave copies of what it
    /// wrote either, and a shot draws the same frame on any machine.
    pub(super) fn history_refused(&self) -> Option<String> {
        match (self.keeps_history, self.remembers) {
            (false, _) => Some(say!("history.off")),
            (true, false) => Some(say!("history.private")),
            (true, true) => None,
        }
    }

    /// The store and key for `path`'s versions — see the module's note.
    /// `None` outside a book when no data directory was given, and for the
    /// store's own files.
    pub(super) fn history_place(&self, path: &Path) -> Option<Place> {
        let real = self.real_path(path).unwrap_or_else(|| path.to_path_buf());
        let root = book_root(real.parent()?);
        let book = root.join(".yumete");
        if book.is_dir() {
            if let Ok(inside) = real.strip_prefix(&root) {
                let store = book.join("history");
                return (!real.starts_with(&store)).then(|| Place {
                    store,
                    key: crate::picker::slashed(inside),
                    base: Some(root.clone()),
                });
            }
        }
        let store = self.where_data.as_ref()?.join("history");
        (!real.starts_with(&store)).then(|| Place {
            store,
            key: real.display().to_string(),
            base: None,
        })
    }

    /// **Keep a version of every file saved since the last call.**
    ///
    /// Asked after every key, every command and every tick, so whichever path
    /// a save took — `:w`, `:wa`, `:x`, `ZZ`, an encoding question answered
    /// with a save — its version is kept before the front end hears what
    /// happened. The buffer marks the save ([`crate::Buffer::take_version_due`]);
    /// this only collects.
    ///
    /// A version that cannot be written is said once a session, not on
    /// every save: the save itself went through, and a status line that
    /// repeats one complaint is a status line nobody reads.
    pub(super) fn keep_saved_versions(&mut self) {
        for i in 0..self.buffers.len() {
            let Some((rope, wrote_over)) = self.buffers[i].take_version_due() else {
                continue;
            };
            if self.history_refused().is_some() {
                continue;
            }
            let Some(path) = self.buffers[i].path().map(Path::to_path_buf) else {
                continue;
            };
            let Some(place) = self.history_place(&path) else {
                continue;
            };
            if let Err(why) = self.keep_version(&place, &rope.to_string(), wrote_over) {
                if !self.history_warned {
                    self.history_warned = true;
                    self.status = say!("history.not-kept", path.display(), why);
                }
            }
        }
    }

    /// One save's version, on its shelf.
    ///
    /// **A file with no shelf may be one that moved.** Inside a book, a shelf
    /// whose file is gone and whose newest text is what this save wrote over
    /// — the text the buffer read — is this file's, under its old name: it is
    /// renamed to the new one, so renaming a chapter outside the editor does
    /// not cost its history. Outside a book the store holds every loose file
    /// ever saved, and nothing is looked for.
    fn keep_version(&self, place: &Place, text: &str, wrote_over: u64) -> std::io::Result<Kept> {
        let mut shelf = Shelf::of(&place.store, &place.key);
        if !shelf.exists() {
            if let Some(base) = place.base.as_deref() {
                // A version holds the buffer's text; the file read back may
                // carry the line end `insert_final_newline` added on the way
                // out, so that spelling is asked too.
                let is_it = |old: &str| {
                    !old.is_empty()
                        && ["", "\n", "\r\n"].iter().any(|tail| {
                            crate::buffer::digest_of_text(&format!("{old}{tail}")) == wrote_over
                        })
                };
                if let Some(found) = versions::find_moved(&place.store, Some(base), &is_it) {
                    shelf = versions::adopt(&place.store, &found, &place.key)?;
                }
            }
        }
        shelf.keep(
            text,
            &place.key,
            self.history_now(),
            &crate::clock::local_day_hour,
        )
    }

    /// This buffer's shelf, or what to say instead.
    fn this_shelf(&self) -> Result<(Shelf, Place, String), String> {
        if let Some(why) = self.history_refused() {
            return Err(why);
        }
        let Some(path) = self.history_buffer().path().map(Path::to_path_buf) else {
            return Err(say!("history.no-file"));
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let Some(place) = self.history_place(&path) else {
            return Err(say!("history.none", name));
        };
        Ok((Shelf::of(&place.store, &place.key), place, name))
    }

    /// **The buffer a history is of**: the one with the keys — or, with the
    /// keys in a text a side-by-side view made, the file that text is a
    /// version of. The list, its previews, and what `Enter` and `A-r` do are
    /// all about that file, so a list opened from inside a view, or kept
    /// open over one, reads as it does over the file itself.
    fn history_buffer(&self) -> &Buffer {
        let id = self.diff_stand_in(self.buffers[self.current].id());
        match self.buffer_with(id) {
            Some(i) => &self.buffers[i],
            None => self.current_buffer(),
        }
    }

    /// The file whose history a list opened now would be.
    pub(super) fn file_of_the_history(&self) -> Option<PathBuf> {
        self.history_buffer().path().map(Path::to_path_buf)
    }

    /// **Whether `path` has any history to list**, asked before anything is
    /// opened for it, or what to say instead: a file that is neither on disk
    /// nor open has none, and otherwise any of the three blocks will do —
    /// the unsaved states of the buffer it is open in, the versions kept of
    /// it, the commits that changed it. The sentence for none is the one
    /// the list itself would say.
    pub(super) fn history_to_list(&self, path: &Path) -> Result<(), String> {
        let open = self.buffers.iter().find(|b| {
            b.path()
                .is_some_and(|p| super::picker_browse::same_file(p, path))
        });
        if open.is_none() && !path.is_file() {
            return Err(say!("history.no-such-file", path.display()));
        }
        if open.is_some_and(|b| !self.unsaved_rows_of(b).is_empty()) {
            return Ok(());
        }
        let refused = self.history_refused();
        let place = refused
            .is_none()
            .then(|| self.history_place(path))
            .flatten();
        if place.is_some_and(|place| {
            !saved_rows(&Shelf::of(&place.store, &place.key), self.history_now()).is_empty()
        }) {
            return Ok(());
        }
        if crate::vcs::log_of(path).is_ok_and(|commits| !commits.is_empty()) {
            return Ok(());
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Err(refused.unwrap_or_else(|| say!("history.none", name)))
    }

    /// **Whether the list on the screen is of the file the keys are in.** A
    /// list brought back in another file (`Space '`) still shows the first
    /// file's rows; none of them is read, opened or put back there.
    fn history_is_of_this_file(&self) -> bool {
        self.history_of == Some(self.history_buffer().id())
    }

    /// **`:history`, `:history-diff`, `:history-changes`: one list, read
    /// three ways.**
    ///
    /// Three blocks, each newest first, a rule between them: this session's
    /// unsaved states ([`Self::unsaved_rows`]), the versions local history
    /// kept of the file, and the commits that changed it. `mode` is how the
    /// row under the highlight is read — its text, its difference from what
    /// is being written, or what it changed — and in each the preview is a
    /// small version of what `Enter` opens. The list's name says which
    /// reading it is in, since that is the one line every width shows.
    ///
    /// **Each block is listed wherever it exists.** The unsaved states live
    /// in memory and the commits in the repository, so both are listed where
    /// saved versions are not: `--private`, `[editor] history = false`, a
    /// file never saved from here. Why there are no saved versions is said
    /// only when the other two blocks are empty as well.
    ///
    /// The list opens on the version opened last for this file
    /// ([`Self::remember_the_version`]), whichever reading opened it.
    pub(super) fn open_history_picker(&mut self, mode: HistoryMode) {
        self.list_history(mode, "", None);
    }

    /// The list, with `query` typed into it and the highlight on `stand_on`
    /// when that row is still there.
    fn list_history(&mut self, mode: HistoryMode, query: &str, stand_on: Option<Item>) {
        let unsaved = self.unsaved_rows();
        let of = self.history_buffer().id();
        let path = self.history_buffer().path().map(Path::to_path_buf);
        let now = self.history_now();
        let (saved, refused) = match self.this_shelf() {
            Ok((shelf, ..)) => (saved_rows(&shelf, now), None),
            Err(why) => (Vec::new(), Some(why)),
        };
        // Git's own refusals — no repository here, no git on this machine —
        // are a file with no commits.
        let commits = path
            .as_deref()
            .and_then(|p| crate::vcs::log_of(p).ok())
            .unwrap_or_default();
        let name = path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.history_buffer().display_name());
        if unsaved.is_empty() && saved.is_empty() && commits.is_empty() {
            self.status = refused.unwrap_or_else(|| say!("history.none", name));
            return;
        }
        let blocks = vec![unsaved.len(), unsaved.len() + saved.len()];
        let items = unsaved
            .into_iter()
            .chain(saved)
            .chain(commit_rows(&commits, now))
            .collect();
        let title = match mode {
            HistoryMode::Open => say!("history.picker-title", name),
            HistoryMode::Diff => say!("history.picker-title-diff", name),
            HistoryMode::Changes => say!("history.picker-title-changes", name),
        };
        let mut picker = crate::picker::Picker::new(&title, items);
        // A row is columns — time, ±, label — and the rows are a timeline: a
        // `/` in a label or a commit's message is no folder to sort by.
        picker.verbatim = true;
        picker.ordered = true;
        picker.blocks = blocks;
        for c in query.chars() {
            picker.push(c);
        }
        match stand_on {
            Some(row) => {
                picker.select(|item| same_version(item, &row));
            }
            None => {
                if let Some(seen) = self.history_buffer().history_seen() {
                    stand_on_the_seen(&mut picker, seen);
                }
            }
        }
        // A list made again is read again: the version before a saved copy
        // is whichever save now stands below it.
        *self.history_read.borrow_mut() = None;
        if self.show_the_picker(picker) {
            self.history_mode = mode;
            self.history_commits = commits;
            self.history_of = Some(of);
        }
    }

    /// **`A-p`: the next reading of the same list** — the version itself,
    /// against now, its own change, and round again. What was typed stays,
    /// and the highlight stays on the version it was on. Any other picker
    /// has one reading, and the key does nothing there; neither does it in
    /// a list that is of another file than the one the keys are in.
    pub(super) fn cycle_history_mode(&mut self) {
        let Some(picker) = self
            .picker
            .as_ref()
            .filter(|p| p.items().first().is_some_and(is_a_version))
        else {
            return;
        };
        if !self.history_is_of_this_file() {
            self.status = say!("history.another-file");
            return;
        }
        let (query, stand_on) = (picker.query().to_string(), picker.chosen());
        self.list_history(self.history_mode.next(), &query, stand_on);
    }

    /// How the open `:history` picker reads its rows.
    pub fn history_mode(&self) -> HistoryMode {
        self.history_mode
    }

    /// **The unsaved block of `:history`**: the states on this buffer's undo
    /// line since the last save, or since the file was read when it has not
    /// been saved this session, newest first.
    ///
    /// **One row per minute.** Undo points are made per command, so an hour
    /// of writing is hundreds of them; the row's time is written to the
    /// minute, and a minute is the finest the list can tell apart — two rows
    /// both reading `09:42` are noise. A row stands for the last state of its
    /// minute. The state the buffer is in always ends a row, so it can be
    /// marked; the oldest state listed, the one the save left (or the text as
    /// read), has a row of its own, the place to come back to.
    ///
    /// Each row: the time, the characters it added or took away against the
    /// row below, what it is — the current state, the text on disk, or
    /// unsaved — and the first line it changed, shortened.
    fn unsaved_rows(&self) -> Vec<crate::picker::Item> {
        self.unsaved_rows_of(self.history_buffer())
    }

    /// [`Self::unsaved_rows`] of any open buffer.
    fn unsaved_rows_of(&self, buffer: &Buffer) -> Vec<crate::picker::Item> {
        let (line, here) = buffer.undo_line();
        let saves = buffer.saves();
        // The state a save was made in: the newest one begun before it. After
        // an undo past the save and a new edit, the saved state is gone from
        // the line and this is where the line forked from it.
        let saved = line
            .iter()
            .rposition(|state| state.saves < saves)
            .unwrap_or(0);
        let low = saved.min(here);
        if line.len() - low < 2 {
            return Vec::new();
        }
        let minute = |i: usize| line[i].at.map(|at| secs_of(at).div_euclid(60));
        let mut shown = vec![low];
        shown.extend(
            (low + 1..line.len())
                .filter(|&i| i + 1 == line.len() || i == here || minute(i + 1) != minute(i)),
        );
        let opened = say!("history.opened");
        let rows: Vec<(usize, String, String, String, String)> = shown
            .iter()
            .enumerate()
            .rev()
            .map(|(n, &i)| {
                let state = &line[i];
                let when = state
                    .at
                    .map(|at| when_of(secs_of(at)))
                    .unwrap_or_else(|| opened.clone());
                let below = n.checked_sub(1).map(|m| &line[shown[m]].rope);
                let chars = state.rope.len_chars();
                let delta = below
                    .map(|b| delta(chars, b.len_chars()))
                    .unwrap_or_default();
                let what = match (i == here, buffer.is_the_file(&state.rope)) {
                    (true, _) => say!("history.current"),
                    (false, true) => say!("history.saved-state"),
                    (false, false) => say!("history.unsaved"),
                };
                let changed = below
                    .and_then(|b| first_changed_line(&state.rope, b))
                    .map(|(at, text)| format!("{at}: {}", shorten(&text)))
                    .unwrap_or_default();
                (i, when, delta, what, changed)
            })
            .collect();
        let width = |s: &str| yumete_cjk::width::str_width(s);
        let when_w = rows.iter().map(|r| width(&r.1)).max().unwrap_or(0);
        let delta_w = rows.iter().map(|r| width(&r.2)).max().unwrap_or(0);
        let what_w = rows.iter().map(|r| width(&r.3)).max().unwrap_or(0);
        let revision = buffer.revision();
        rows.into_iter()
            .map(|(i, when, delta, what, changed)| {
                let row = format!(
                    "{when}{}  {}{delta}  {what}{}  {changed}",
                    " ".repeat(when_w - width(&when)),
                    " ".repeat(delta_w - width(&delta)),
                    " ".repeat(what_w - width(&what)),
                );
                crate::picker::Item::UndoState(row.trim_end().to_string(), i, revision)
            })
            .collect()
    }

    /// **The text of the version a row stands for**, or what to say in its
    /// place. A row of a list that is of another file has none here.
    fn history_text(&self, row: &Item) -> Result<String, String> {
        if !self.history_is_of_this_file() {
            return Err(say!("history.another-file"));
        }
        match row {
            Item::Version(_, file, _) => {
                versions::read_text(file).map_err(|why| say!("history.cannot-read", why))
            }
            Item::UndoState(_, state, revision) => self
                .undo_state_text(*state, *revision)
                .ok_or_else(|| say!("history.undo-moved")),
            Item::Commit(_, hash) => self.commit_text(hash),
            _ => Err(say!("picker.nothing-matched")),
        }
    }

    /// **This file as a commit had it**, without a byte-order mark. A
    /// commit that does not hold the file — it was deleted there — and a
    /// blob that is no text are said in plain words, not in git's.
    fn commit_text(&self, hash: &str) -> Result<String, String> {
        let buffer = self.history_buffer();
        let Some(path) = buffer.path() else {
            return Err(say!("history.no-file"));
        };
        match crate::vcs::Changes::text_of(path, hash, buffer.encoding_on_disk()) {
            Ok(text) => Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string()),
            Err(crate::vcs::NoText::Missing) => Err(say!("history.not-in-commit")),
            Err(crate::vcs::NoText::Unreadable) => Err(say!("history.commit-unreadable")),
            Err(crate::vcs::NoText::Git(why)) => Err(say!("diff.git-said", short_of(hash), why)),
        }
    }

    /// The commit a row names, from the list the picker was made of.
    fn commit_of(&self, hash: &str) -> Option<&crate::vcs::Commit> {
        self.history_commits.iter().find(|c| c.hash == hash)
    }

    /// **The version before a row's**, as a row: for a commit, the commit
    /// git names as its first parent among those that changed this file,
    /// which with branches is not always the row below; for a saved
    /// version, the nearest save before it; for an unsaved state, the row
    /// below it. `None` for the first of each.
    pub(super) fn history_before(&self, row: &Item) -> Option<Item> {
        let below = |same_kind: fn(&Item) -> bool| -> Option<Item> {
            let rows = self.picker.as_ref()?.items();
            let at = rows.iter().position(|r| same_version(r, row))?;
            rows[at + 1..].iter().find(|r| same_kind(r)).cloned()
        };
        match row {
            Item::Commit(_, hash) => {
                let parent = self.commit_of(hash)?.parents.first()?;
                Some(Item::Commit(String::new(), parent.clone()))
            }
            Item::Version(..) => below(|r| matches!(r, Item::Version(..))),
            Item::UndoState(..) => below(|r| matches!(r, Item::UndoState(..))),
            _ => None,
        }
    }

    /// A second as a heading and the status line write it: with the year
    /// when it is not this one.
    fn version_when(&self, secs: i64) -> String {
        time_in_full(secs, self.history_now())
    }

    /// When a row's version is from, as its row writes it.
    fn history_when(&self, row: &Item) -> String {
        match row {
            Item::Version(_, _, secs) => self.version_when(*secs),
            Item::Commit(_, hash) => match self.commit_of(hash) {
                Some(commit) => self.version_when(commit.time),
                None => short_of(hash).to_string(),
            },
            Item::UndoState(_, state, _) => {
                let at = self
                    .history_buffer()
                    .undo_line()
                    .0
                    .get(*state)
                    .and_then(|s| s.at);
                at.map(|at| when_of(secs_of(at)))
                    .unwrap_or_else(|| say!("history.opened"))
            }
            _ => String::new(),
        }
    }

    /// **How a row reads in the list's reading** ([`Reading`]), kept while
    /// the highlight, the reading and the buffer's text stay what they were:
    /// a diff of a long chapter is worth not redoing per frame, and a diff
    /// against the buffer is not kept past an edit to the buffer.
    pub(super) fn history_reading(&self, row: &Item) -> std::rc::Rc<Reading> {
        let buffer = self.history_buffer();
        let key = format!(
            "{:?} {} {:?} {} {}",
            self.history_mode,
            identity_of(row),
            self.history_of,
            buffer.id(),
            buffer.revision()
        );
        let mut kept = self.history_read.borrow_mut();
        match kept.as_ref() {
            Some((at, reading)) if *at == key => reading.clone(),
            _ => {
                let reading = std::rc::Rc::new(self.read_history_row(row));
                *kept = Some((key, reading.clone()));
                reading
            }
        }
    }

    /// The reading, worked out: the version's text, then — where the
    /// reading compares it with the version before — whether there is one
    /// and whether it has a text, and last the preview's rows.
    fn read_history_row(&self, row: &Item) -> Reading {
        let text = self.history_text(row);
        let before = match (self.history_mode, &text) {
            (HistoryMode::Changes, Ok(_)) => match self.history_before(row) {
                None => Before::First,
                Some(before) => match self.history_text(&before) {
                    Ok(old) => Before::Read(before, old),
                    Err(_) => Before::Unread(before),
                },
            },
            _ => Before::Unasked,
        };
        let plain =
            |text: &str| -> Vec<String> { text.lines().map(|l| l.replace('\t', "    ")).collect() };
        let (lines, rows) = match (&text, &before, self.history_mode) {
            (Err(why), ..) => (vec![why.clone()], Rows::Notice),
            (Ok(text), _, HistoryMode::Diff) => {
                let now = self.history_buffer().rope().to_string();
                self.word_diff_rows(text, &now, (say!("history.too-far"), say!("history.same")))
            }
            (Ok(text), Before::Read(_, old), _) => self.word_diff_rows(
                old,
                text,
                (say!("history.too-far-before"), say!("history.same-before")),
            ),
            (Ok(text), ..) => (plain(text), Rows::Text),
        };
        Reading {
            text,
            before,
            lines,
            rows,
        }
    }

    /// **The preview of a `:history` row**: its heading and its rows, `rows`
    /// at most, read as the picker's reading reads — the text itself, the
    /// word diff from it to the buffer, or the word diff from the version
    /// before it to it. The heading names the two sides by their times; a
    /// version with none before it is shown as its text and headed as the
    /// first, and one whose version before has no text is shown as its text
    /// and headed so.
    /// The rows start at `from`, which is 0 until the preview is paged.
    pub(super) fn history_preview(
        &self,
        row: &Item,
        from: usize,
        rows: usize,
    ) -> (String, Vec<String>) {
        let reading = self.history_reading(row);
        let when = self.history_when(row);
        let heading = match (&reading.text, &reading.before, self.history_mode) {
            (Err(_), ..) => when,
            (_, Before::Read(before, _), _) => format!("{} → {when}", self.history_when(before)),
            (_, Before::First, _) => say!("history.first-version-heading", when),
            (_, Before::Unread(_), _) => say!("history.no-text-before-heading", when),
            (_, Before::Unasked, HistoryMode::Diff) => format!("{when} → {}", say!("history.now")),
            (_, Before::Unasked, _) => when,
        };
        (
            heading,
            reading
                .lines
                .iter()
                .skip(from)
                .take(rows)
                .cloned()
                .collect(),
        )
    }

    /// How many rows a `:history` row's preview has in all, which is where
    /// paging it stops.
    pub(super) fn history_preview_len(&self, row: &Item) -> usize {
        self.history_reading(row).lines.len()
    }

    /// **A `:history` row's preview whole, when it is the version's text**,
    /// with what tells one such text from another: the front end parses it
    /// once for its colours and keeps the answer by that.
    pub(super) fn history_text_rows<R>(
        &self,
        row: &Item,
        read: impl FnOnce(&str, &[String]) -> R,
    ) -> Option<R> {
        let reading = self.history_reading(row);
        if reading.rows != Rows::Text {
            return None;
        }
        let kept = self.history_read.borrow();
        let key = kept
            .as_ref()
            .map(|(key, _)| key.as_str())
            .unwrap_or_default();
        Some(read(key, &reading.lines))
    }

    /// Whether a `:history` row's preview is a text past the size a
    /// preview is coloured up to.
    pub(super) fn history_text_is_long(&self, row: &Item) -> bool {
        let reading = self.history_reading(row);
        reading.rows == Rows::Text
            && reading
                .text
                .as_ref()
                .is_ok_and(|t| t.len() > super::preview_paging::PREVIEW_PLAIN_PAST)
    }

    /// The word diff from `old` to `new`, as `:diff-report` lists it, or
    /// one of the two sentences for 「too far to compare」 and 「the same」.
    /// Lines are compared without a carriage return at their end, so a text
    /// git keeps with other line endings is not a text where every line
    /// changed.
    fn word_diff_rows(
        &self,
        old: &str,
        new: &str,
        (too_far, same): (String, String),
    ) -> (Vec<String>, Rows) {
        let segment = |line: &str| self.segmenter.segment(line);
        let lines = |text: &'_ str| -> Vec<String> {
            text.split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
                .collect()
        };
        let (a, b) = (lines(old), lines(new));
        let (a, b): (Vec<&str>, Vec<&str>) = (
            a.iter().map(String::as_str).collect(),
            b.iter().map(String::as_str).collect(),
        );
        match crate::diff::drafts(&a, 1, &b, 1, &segment) {
            None => (vec![too_far], Rows::Notice),
            Some(changed) if changed.is_empty() => (vec![same], Rows::Notice),
            Some(changed) => {
                let digits = changed
                    .iter()
                    .map(|r| r.line)
                    .max()
                    .unwrap_or(1)
                    .to_string()
                    .len();
                (
                    changed
                        .iter()
                        .map(|row| super::session::diff_row(row, digits))
                        .collect(),
                    Rows::Diff,
                )
            }
        }
    }

    /// A state's text, when the undo line is still the one the row was made
    /// from.
    fn undo_state_text(&self, state: usize, revision: u64) -> Option<String> {
        let buffer = self.history_buffer();
        if buffer.revision() != revision {
            return None;
        }
        buffer.undo_line().0.get(state).map(|s| s.rope.to_string())
    }

    /// The `:history` row the picker stands on, when it is one.
    fn history_row(&self) -> Option<Item> {
        self.picker
            .as_ref()
            .and_then(crate::picker::Picker::chosen)
            .filter(is_a_version)
    }

    /// Whether the picker's preview is a word diff, which the front end
    /// paints with [`crate::diff::spans`] rather than as a file's head: a
    /// `:history` row read against now, or against the version before it
    /// when that one has a text.
    pub fn picker_preview_is_diff(&self) -> bool {
        self.history_row()
            .is_some_and(|row| self.history_reading(&row).rows == Rows::Diff)
    }

    /// Whether the picker's preview is a sentence said in a text's place —
    /// this version has no text here, the two are the same — which the
    /// front end wraps to the pane rather than cutting at its edge.
    pub fn picker_preview_is_a_notice(&self) -> bool {
        self.history_row()
            .is_some_and(|row| self.history_reading(&row).rows == Rows::Notice)
    }

    /// Whether the highlighted `:history` row has a text, which is what
    /// `A-r` puts back: the hint names the key only where it does something.
    pub fn history_row_has_text(&self) -> bool {
        self.history_row()
            .is_some_and(|row| self.history_reading(&row).text.is_ok())
    }

    /// Whether the picker is a `:history` list of the file the keys are in,
    /// the only list `A-p` reads another way.
    pub fn history_list_is_live(&self) -> bool {
        self.picker
            .as_ref()
            .is_some_and(|p| p.items().first().is_some_and(is_a_version))
            && self.history_is_of_this_file()
    }

    /// **Whether `Enter` on the highlighted version opens a comparison**,
    /// and whether it opens anything: `Some(true)` for the side-by-side
    /// view, `Some(false)` for the version alone, `None` for a row that is
    /// no saved version or commit, or has no text to open.
    pub fn history_enter_compares(&self) -> Option<bool> {
        let row = self
            .history_row()
            .filter(|row| !matches!(row, Item::UndoState(..)))?;
        let reading = self.history_reading(&row);
        reading.text.as_ref().ok()?;
        Some(match self.history_mode {
            HistoryMode::Open => false,
            HistoryMode::Diff => true,
            HistoryMode::Changes => matches!(reading.before, Before::Read(..)),
        })
    }

    /// **The file a preview of plain text is coloured as**, when the
    /// preview's heading is not its name: a `:history` row read as its text
    /// is this file at another time.
    pub fn picker_preview_colours_as(&self) -> Option<String> {
        self.history_row()
            .filter(|row| self.history_reading(row).rows == Rows::Text)?;
        let buffer = self.history_buffer();
        Some(
            buffer
                .path()
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| buffer.display_name()),
        )
    }

    /// **What stands above a commit's preview**: its short hash and who
    /// wrote it, then its message whole — a `:history` commit row's, or a
    /// revision row's in the revision picker. Empty on every other row.
    pub fn picker_preview_head(&self) -> Vec<String> {
        let (commit, message) = match self.picker.as_ref().and_then(crate::picker::Picker::chosen) {
            Some(Item::Commit(_, hash)) => match self.commit_of(&hash) {
                Some(commit) => (commit, commit.message.clone()),
                None => return Vec::new(),
            },
            Some(Item::Revision(_, row)) => {
                match self.revision_commits.iter().find(|c| c.hash == row.hash) {
                    Some(commit) => (commit, self.revision_message_of(commit)),
                    None => return Vec::new(),
                }
            }
            _ => return Vec::new(),
        };
        std::iter::once(format!("{}  {}", commit.short, commit.author))
            .chain(message.lines().map(str::to_string))
            .collect()
    }

    /// **A revision row's whole message**, read from git the first time the
    /// row is previewed and kept while it stays the one previewed. Its
    /// first line stands for it when git cannot be asked.
    fn revision_message_of(&self, commit: &crate::vcs::Commit) -> String {
        if let Some((hash, message)) = self.revision_message.borrow().as_ref() {
            if *hash == commit.hash {
                return message.clone();
            }
        }
        let top = self.picker.as_ref().and_then(|p| p.root.clone());
        let message =
            crate::vcs::message_of(&top.unwrap_or_else(|| self.working_dir()), &commit.hash)
                .unwrap_or_else(|| commit.subject.clone());
        *self.revision_message.borrow_mut() = Some((commit.hash.clone(), message.clone()));
        message
    }

    /// **`Enter` on a saved version or a commit**, the picker closed:
    /// `reading` is how the row read while the list was open, which is what
    /// the preview showed and the hint promised.
    ///
    /// Read as its text, it opens alone and read-only in the other window,
    /// as `:git-show` opens a commit — a passage can be read across and
    /// yanked back without giving up anything written since. Read against
    /// now, it opens in the side-by-side view beside the buffer being
    /// written, which stays the buffer it was. Read as its own change, the
    /// view holds the version before it and the version, both read-only.
    /// The first version has nothing before it, and one whose version
    /// before has no text has nothing to stand beside: each opens alone,
    /// and which of the two it is is said.
    ///
    /// Asked with the keys in a text an open view made, the view closes
    /// first: what opens, opens over the file.
    pub(super) fn open_history_row(&mut self, row: &Item, reading: &Reading) {
        let text = match &reading.text {
            Ok(text) => text.clone(),
            Err(why) => {
                self.status.clone_from(why);
                return;
            }
        };
        self.leave_a_copy();
        let Some(path) = self.current_buffer().path().map(Path::to_path_buf) else {
            self.status = say!("history.no-file");
            return;
        };
        let when = self.history_when(row);
        let name = self.current_buffer().display_name();
        let named = |editor: &Editor, row: &Item| match row {
            Item::Commit(_, hash) => format!(
                "{name} @ {}",
                editor
                    .commit_of(hash)
                    .map_or(short_of(hash), |c| c.short.as_str())
            ),
            _ => format!("{name} @ {}", editor.history_when(row)),
        };
        let copy = named(self, row);
        self.remember_the_version(row);
        match (self.history_mode, &reading.before) {
            (HistoryMode::Diff, _) => {
                self.open_diff(
                    super::diff_view::Base::Copy { text, name: copy },
                    (when, say!("history.now")),
                );
            }
            (HistoryMode::Changes, Before::Read(before, old)) => {
                let (old_copy, old_when) = (named(self, before), self.history_when(before));
                self.open_diff_of_copies((old.clone(), old_copy), (text, copy), (old_when, when));
            }
            (HistoryMode::Changes, Before::Unread(before)) => {
                let old_when = self.history_when(before);
                self.open_read_only_beside(&path, &text, copy);
                self.status = say!("history.no-text-before", when, old_when);
            }
            (HistoryMode::Changes, _) => {
                self.open_read_only_beside(&path, &text, copy);
                self.status = say!("history.first-version", when);
            }
            (HistoryMode::Open, _) => {
                self.open_read_only_beside(&path, &text, copy);
                self.status = say!("history.shown", when);
            }
        }
    }

    /// **The version this file's list opens on next time**: the one just
    /// opened or put back. A commit is known by its hash and a saved version
    /// by its second; an unsaved state is not remembered, since the next
    /// edit moves the line it stood on.
    fn remember_the_version(&mut self, row: &Item) {
        let seen = match row {
            Item::Commit(_, hash) => Seen::Commit(hash.clone()),
            Item::Version(_, _, secs) => Seen::Saved(*secs),
            _ => return,
        };
        self.current_buffer_mut().set_history_seen(seen);
    }

    /// **`Enter` on an unsaved state: walk the undo line to it**, step by
    /// step as `:earlier` and `:later` do — not a copy beside. The states
    /// past it stay on the line, so undo and redo bring back the rest.
    ///
    /// The line walked is the file's: a row of a list that is of another
    /// file is refused, and with the keys in a text a side-by-side view
    /// made, the view closes and the file is walked.
    pub(super) fn go_to_undo_state(&mut self, state: usize, revision: u64) {
        if !self.history_is_of_this_file() {
            self.status = say!("history.another-file");
            return;
        }
        self.leave_a_copy();
        if self.refuse_readonly() {
            return;
        }
        if self.current_buffer().revision() != revision {
            self.status = say!("history.undo-moved");
            return;
        }
        let (line, here) = self.current_buffer().undo_line();
        let Some(at) = line.get(state).map(|s| s.at) else {
            self.status = say!("history.undo-moved");
            return;
        };
        if state == here {
            self.status = say!("history.same");
            return;
        }
        self.walk_the_undo_history(
            crate::command::UndoSpan::Steps(state.abs_diff(here)),
            state < here,
        );
        self.status = match at {
            Some(at) => say!("history.walked", when_of(secs_of(at))),
            None => say!("history.walked-opened"),
        };
    }

    /// **`A-r` in the picker: the highlighted version, state or commit,
    /// back into the buffer whole**, as one edit `u` takes back — the way
    /// `:recover` puts a draft in. The buffer is left unsaved: putting a
    /// version back is a decision about the text, and saving it is another.
    /// On an unsaved state this is a new edit on top, not a walk: what was
    /// undone past it is not kept for redo, and one `u` returns to the text
    /// before. A commit's text comes back with the buffer's own line
    /// endings, whichever git keeps it with.
    pub(super) fn restore_chosen_version(&mut self) {
        let Some(row) = self.history_row() else {
            return;
        };
        let found = self.history_reading(&row).text.clone();
        let when = match &row {
            Item::UndoState(_, state, _) => self
                .history_buffer()
                .undo_line()
                .0
                .get(*state)
                .and_then(|s| s.at)
                .map(|at| when_of(secs_of(at))),
            _ => Some(self.history_when(&row)),
        };
        self.close_picker();
        // What is put back, is put back into the file: a version with no
        // text here — the list is of another file, the commit holds none —
        // is said and nothing is touched.
        let text = match found {
            Ok(text) => text,
            Err(why) => {
                self.status = why;
                return;
            }
        };
        self.leave_a_copy();
        if self.refuse_readonly() {
            return;
        }
        let text = match row {
            Item::Commit(..) => self.in_the_buffers_endings(&text),
            _ => text,
        };
        self.remember_the_version(&row);
        if self.current_buffer().rope() == text.as_str() {
            self.status = say!("history.same");
            return;
        }
        self.snapshot();
        let len = self.current_buffer().char_count();
        let done = self.current_buffer_mut().rewrite(0..len, &text);
        if !self.applied(done) {
            return;
        }
        self.clamp_cursor();
        self.status = match when {
            Some(when) => say!("history.restored", when),
            None => say!("history.restored-opened"),
        };
    }

    /// `text` with every line break written the way this buffer writes one.
    fn in_the_buffers_endings(&self, text: &str) -> String {
        let plain = text.replace("\r\n", "\n");
        match self.current_buffer().ending() {
            "\r\n" => plain.replace('\n', "\r\n"),
            _ => plain,
        }
    }

    /// **`:history-label <name>`: name the newest version.**
    ///
    /// A clean buffer names what is on the screen: when the newest version
    /// is not that text (the file changed outside, or no save has been kept
    /// yet), the text is kept as a version first. A buffer with unsaved
    /// changes names the last save, and says so — the name is for a version
    /// that exists, and the unsaved text is not one yet.
    pub(super) fn label_this_version(&mut self, label: &str) {
        let (shelf, place, name) = match self.this_shelf() {
            Ok(found) => found,
            Err(why) => {
                self.status = why;
                return;
            }
        };
        let label = label.trim();
        let modified = self.history_buffer().is_modified();
        let named = match modified {
            true => shelf.label_last(label),
            false => {
                let text = self.history_buffer().rope().to_string();
                shelf
                    .label(
                        &text,
                        &place.key,
                        label,
                        self.history_now(),
                        &crate::clock::local_day_hour,
                    )
                    .map(Some)
            }
        };
        self.status = match named {
            Ok(Some(v)) if modified => say!("history.labelled-saved", label, when_of(v.secs)),
            Ok(Some(v)) => say!("history.labelled", label, when_of(v.secs)),
            Ok(None) => say!("history.none", name),
            Err(why) => say!("history.not-kept", name, why),
        };
    }
}

/// The saved versions' rows, newest first.
fn saved_rows(shelf: &Shelf, now: i64) -> Vec<Item> {
    let all = shelf.versions();
    let deltas: Vec<String> = all
        .iter()
        .enumerate()
        .map(|(i, v)| delta(v.chars, i.checked_sub(1).map(|j| all[j].chars).unwrap_or(0)))
        .collect();
    let times: Vec<String> = all.iter().map(|v| row_time(v.secs, now)).collect();
    let time_wide = times.iter().map(|t| t.chars().count()).max().unwrap_or(0);
    let wide = deltas.iter().map(|d| d.chars().count()).max().unwrap_or(0);
    all.iter()
        .zip(times.iter().zip(&deltas))
        .rev()
        .map(|(v, (time, d))| {
            Item::Version(
                row_of(v, time, time_wide, d, wide),
                shelf.path_of(v),
                v.secs,
            )
        })
        .collect()
}

/// **The commits' rows**, in git's order, newest first: the time, the short
/// hash, and the first line of the message. The hash is in the row so it
/// can be typed: its first letters find the commit.
fn commit_rows(commits: &[crate::vcs::Commit], now: i64) -> Vec<Item> {
    let times: Vec<String> = commits.iter().map(|c| row_time(c.time, now)).collect();
    let wide = times.iter().map(|t| t.chars().count()).max().unwrap_or(0);
    commits
        .iter()
        .zip(&times)
        .map(|(c, time)| {
            Item::Commit(
                commit_row(time, wide, &c.short, "", &c.subject),
                c.hash.clone(),
            )
        })
        .collect()
}

/// **One commit's row**: the time padded to `wide`, the short hash where
/// the other rows say what they are (a hash already says "commit"), the
/// names on the commit when it has any, and the first line of the message.
/// The hash is drawn quiet, so one blank either side sets it apart.
pub(super) fn commit_row(
    time: &str,
    wide: usize,
    short: &str,
    labels: &str,
    subject: &str,
) -> String {
    let subject = subject.replace('\t', " ");
    let subject = subject.trim();
    match labels.is_empty() {
        true => format!("{time:<wide$} {short} {subject}"),
        false => format!("{time:<wide$} {short} {labels}  {subject}"),
    }
}

/// Whether a picker row is one of `:history`'s.
pub(super) fn is_a_version(row: &Item) -> bool {
    matches!(
        row,
        Item::Version(..) | Item::UndoState(..) | Item::Commit(..)
    )
}

/// Whether two rows stand for the same version, whatever their text: a
/// list made again writes a row anew.
fn same_version(a: &Item, b: &Item) -> bool {
    match (a, b) {
        (Item::Version(_, file, secs), Item::Version(_, other, at)) => file == other && secs == at,
        (Item::UndoState(_, state, revision), Item::UndoState(_, other, at)) => {
            state == other && revision == at
        }
        (Item::Commit(_, hash), Item::Commit(_, other)) => hash == other,
        _ => false,
    }
}

/// What tells one row's version from another's, for the preview's memory.
fn identity_of(row: &Item) -> String {
    match row {
        Item::Version(_, file, secs) => format!("saved {secs} {}", file.display()),
        Item::UndoState(_, state, revision) => format!("undo {state} {revision}"),
        Item::Commit(_, hash) => format!("commit {hash}"),
        _ => String::new(),
    }
}

/// **The highlight onto the version opened last.** A commit is found by its
/// hash. A saved version is found by its second, or — its copy merged into
/// a later save, or thinned away — by the nearest one in time.
fn stand_on_the_seen(picker: &mut crate::picker::Picker, seen: &Seen) {
    match seen {
        Seen::Commit(hash) => {
            picker.select(|row| matches!(row, Item::Commit(_, h) if h == hash));
        }
        Seen::Saved(secs) => {
            let nearest = picker
                .items()
                .iter()
                .filter_map(|row| match row {
                    Item::Version(_, _, at) => Some(*at),
                    _ => None,
                })
                .min_by_key(|at| at.abs_diff(*secs));
            if let Some(nearest) = nearest {
                picker.select(|row| matches!(row, Item::Version(_, _, at) if *at == nearest));
            }
        }
    }
}

/// A hash cut to what a status line has room for.
fn short_of(hash: &str) -> &str {
    hash.get(..8).unwrap_or(hash)
}

/// A moment as seconds since the epoch.
fn secs_of(at: std::time::SystemTime) -> i64 {
    at.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// **The first line `new` and `old` differ on**, counted from 1, as `new`
/// has it — or as `old` had it when `new` ended before it.
fn first_changed_line(new: &Rope, old: &Rope) -> Option<(usize, String)> {
    let (mut a, mut b) = (new.lines(), old.lines());
    let mut n = 1;
    loop {
        match (a.next(), b.next()) {
            (None, None) => return None,
            (x, y) if x == y => n += 1,
            (x, y) => return x.or(y).map(|line| (n, line.to_string())),
        }
    }
}

/// A changed line as an unsaved row shows it: trimmed, and cut with `…`
/// past twenty-four cells, so the rows stay one line each.
fn shorten(line: &str) -> String {
    const CELLS: usize = 24;
    let line = line.trim();
    let mut out = String::new();
    let mut used = 0;
    for c in line.chars() {
        let w = yumete_cjk::width::char_width(c);
        if used + w > CELLS {
            out.push('…');
            return out;
        }
        used += w;
        out.push(c);
    }
    out
}

/// A second as the picker and the status line write it: `11-16 09:30`, local.
fn when_of(secs: i64) -> String {
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs.max(0) as u64);
    crate::clock::when(at)
}

/// **A second as a row writes it**: month, day, hour and minute, and year,
/// month and day when that is not the year `now` falls in. Saved versions named to be kept and
/// commits both go back years, and a day and a month alone would put last
/// year's November beside this one's. The year takes the hour's place, so
/// the column stays as narrow as it was and the row keeps its room for
/// what the version is.
pub(super) fn row_time(secs: i64, now: i64) -> String {
    match crate::clock::local_year(secs) == crate::clock::local_year(now) {
        true => when_of(secs),
        false => crate::clock::date(secs),
    }
}

/// **A second as a heading and the status line write it**: the row's time,
/// with both the year and the hour when it is from another year.
pub(super) fn time_in_full(secs: i64, now: i64) -> String {
    match crate::clock::local_year(secs) == crate::clock::local_year(now) {
        true => when_of(secs),
        false => crate::clock::date_time(secs),
    }
}

/// How many characters a version added or took away: `+120`, `-35`, `±0`.
fn delta(chars: usize, before: usize) -> String {
    match chars.cmp(&before) {
        std::cmp::Ordering::Greater => format!("+{}", chars - before),
        std::cmp::Ordering::Less => format!("-{}", before - chars),
        std::cmp::Ordering::Equal => "±0".to_string(),
    }
}

/// One picker row: the time padded to `time_wide`, the ± right-aligned to
/// `wide`, the label.
fn row_of(version: &Version, time: &str, time_wide: usize, delta: &str, wide: usize) -> String {
    let row = format!("{time:<time_wide$}  {delta:>wide$}");
    match version.label.is_empty() {
        true => row,
        false => format!("{row}  {}", version.label),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Key;
    use crate::vcs::git_at;

    /// A book: a folder with `.yumete/` in it, and one chapter.
    fn book(name: &str) -> (PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("yumete-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".yumete")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let file = dir.join("第一章.md");
        std::fs::write(&file, "第一段。\n").unwrap();
        (dir, file)
    }

    fn shelf_of(dir: &Path, key: &str) -> Shelf {
        Shelf::of(&dir.join(".yumete").join("history"), key)
    }

    /// Type `text` at the end of the buffer and leave Insert.
    fn append(ed: &mut Editor, text: &str) {
        ed.on_key(Key::Char('G'));
        ed.on_key(Key::Char('A'));
        for c in text.chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Esc);
    }

    const T0: i64 = 1_800_000_000;

    #[test]
    fn a_save_keeps_a_version_in_the_book() {
        let (dir, file) = book("save");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, "多一句。");
        ed.execute("w").unwrap();
        let shelf = shelf_of(&dir, "第一章.md");
        let all = shelf.versions();
        assert_eq!(all.len(), 1, "{}", ed.status());
        assert_eq!(shelf.text_of(&all[0]).unwrap(), ed.current_buffer().text());
        assert_eq!(all[0].path, "第一章.md");
        let ignore = dir.join(".yumete").join("history").join(".gitignore");
        assert_eq!(
            std::fs::read_to_string(ignore).unwrap(),
            "*\n",
            "git is told to leave the store alone"
        );
        // Saving the same text again keeps nothing new, even after the window.
        ed.set_history_clock(Some(T0 + 3 * versions::MERGE_WINDOW));
        ed.execute("w").unwrap();
        assert_eq!(shelf.versions().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn saves_within_ten_minutes_merge() {
        let (dir, file) = book("merge");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, "一");
        ed.execute("w").unwrap();
        ed.set_history_clock(Some(T0 + 300));
        append(&mut ed, "二");
        ed.execute("w").unwrap();
        let shelf = shelf_of(&dir, "第一章.md");
        let all = shelf.versions();
        assert_eq!(all.len(), 1, "the second save replaced the first");
        assert!(shelf.text_of(&all[0]).unwrap().contains("一二"));
        ed.set_history_clock(Some(T0 + 300 + versions::MERGE_WINDOW));
        append(&mut ed, "三");
        ed.execute("w").unwrap();
        assert_eq!(shelf.versions().len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn every_save_path_keeps_a_version() {
        let (dir, file) = book("paths");
        let other = dir.join("第二章.md");
        std::fs::write(&other, "另一章。\n").unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, "甲");
        ed.open_file(&other).unwrap();
        append(&mut ed, "乙");
        // `:wa` saves both from one command.
        ed.execute("wa").unwrap();
        assert_eq!(shelf_of(&dir, "第一章.md").versions().len(), 1);
        assert_eq!(shelf_of(&dir, "第二章.md").versions().len(), 1);
        // `:x` typed at the prompt: keys, not a call to `execute`.
        ed.set_history_clock(Some(T0 + 2 * versions::MERGE_WINDOW));
        append(&mut ed, "丙");
        for key in [Key::Char(':'), Key::Char('x'), Key::Enter] {
            ed.on_key(key);
        }
        assert_eq!(shelf_of(&dir, "第二章.md").versions().len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_in_no_book_goes_to_the_data_directory() {
        let dir = std::env::temp_dir().join(format!("yumete-history-loose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let file = dir.join("notes").join("随记.txt");
        std::fs::write(&file, "一行。\n").unwrap();
        let data = dir.join("data");
        let mut ed = Editor::new();
        ed.knows_its_paths(dir.join("config.toml"), data.clone());
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, "两行。");
        ed.execute("w").unwrap();
        let shelf = Shelf::of(&data.join("history"), &file.display().to_string());
        assert_eq!(shelf.versions().len(), 1, "{}", ed.status());
        assert_eq!(shelf.versions()[0].path, file.display().to_string());
        assert!(
            !dir.join("notes").join(".yumete").exists(),
            "no book is made for it"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn private_runs_and_history_off_keep_nothing() {
        let (dir, file) = book("private");
        for (remember, history) in [(false, true), (true, false)] {
            let mut ed = Editor::new();
            ed.set_remembering(remember);
            ed.set_keeping_history(history);
            ed.open_file(&file).unwrap();
            append(&mut ed, "不留。");
            ed.execute("w").unwrap();
            assert!(!dir.join(".yumete").join("history").exists());
            ed.execute("history").unwrap();
            assert!(ed.picker().is_none());
            let why = match history {
                false => say!("history.off"),
                true => say!("history.private"),
            };
            assert_eq!(ed.status(), why);
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn restoring_a_version_is_one_undo_step() {
        let (dir, file) = book("restore");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, "旧的一句。");
        ed.execute("w").unwrap();
        let old = ed.current_buffer().text();
        ed.set_history_clock(Some(T0 + 2 * versions::MERGE_WINDOW));
        append(&mut ed, "新的一句。");
        ed.execute("w").unwrap();
        append(&mut ed, "还没存的。");
        let unsaved = ed.current_buffer().text();
        ed.execute("history-diff").unwrap();
        assert!(ed.picker().is_some());
        // Newest first, below the unsaved block: step to the older one, then
        // put it back.
        past_unsaved(&mut ed);
        ed.on_key(Key::Down);
        assert!(ed.picker_preview_is_diff());
        let (_, preview) = ed.picker_preview(20).unwrap();
        assert!(preview.iter().any(|l| l.contains("{+")), "{preview:?}");
        ed.on_key(Key::Alt('r'));
        assert!(ed.picker().is_none());
        assert_eq!(ed.current_buffer().text(), old);
        assert!(ed.current_buffer().is_modified());
        ed.on_key(Key::Char('u'));
        assert_eq!(
            ed.current_buffer().text(),
            unsaved,
            "one `u` brings it all back"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn enter_opens_the_version_read_only_beside() {
        let (dir, file) = book("show");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, "第一版。");
        ed.execute("w").unwrap();
        let first = ed.current_buffer().text();
        append(&mut ed, "改过。");
        ed.execute("history").unwrap();
        past_unsaved(&mut ed);
        ed.on_key(Key::Enter);
        assert_eq!(
            ed.current_buffer().path(),
            Some(file.as_path()),
            "the keys stay in the chapter"
        );
        let copy = ed
            .buffers
            .iter()
            .find(|b| b.path().is_none() && b.display_name().contains(" @ "));
        let copy = copy.expect("a copy beside");
        assert!(copy.is_readonly());
        assert_eq!(copy.text(), first);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_label_names_the_newest_version_and_keeps_it() {
        let (dir, file) = book("label");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        // Nothing saved yet, and the buffer is clean: the text is kept to be named.
        ed.execute("history-label 寄给编辑").unwrap();
        let shelf = shelf_of(&dir, "第一章.md");
        let all = shelf.versions();
        assert_eq!(all.len(), 1, "{}", ed.status());
        assert_eq!(all[0].label, "寄给编辑");
        // A save a minute later does not merge into the named version.
        ed.set_history_clock(Some(T0 + 60));
        append(&mut ed, "回信以后改的。");
        ed.execute("w").unwrap();
        let all = shelf.versions();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].label, "寄给编辑");
        // Unsaved changes: the name goes on the last save, and the line says so.
        append(&mut ed, "没存。");
        ed.execute("history-label 第二稿").unwrap();
        assert_eq!(shelf.versions()[1].label, "第二稿");
        assert!(ed.status().contains("第二稿"));
        ed.execute("history").unwrap();
        let rows: Vec<String> = ed
            .picker()
            .unwrap()
            .items()
            .iter()
            .filter(|i| matches!(i, crate::picker::Item::Version(..)))
            .map(|i| i.label().to_string())
            .collect();
        assert!(
            rows[0].ends_with("第二稿") && rows[1].ends_with("寄给编辑"),
            "{rows:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_chapter_renamed_outside_keeps_its_history() {
        let (dir, file) = book("renamed");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, "改名之前。");
        ed.execute("w").unwrap();
        drop(ed);
        let moved = dir.join("序章.md");
        std::fs::rename(&file, &moved).unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 2 * versions::MERGE_WINDOW));
        ed.open_file(&moved).unwrap();
        append(&mut ed, "改名之后。");
        ed.execute("w").unwrap();
        let shelf = shelf_of(&dir, "序章.md");
        let all = shelf.versions();
        assert_eq!(all.len(), 2, "{}", ed.status());
        assert_eq!(
            (all[0].path.as_str(), all[1].path.as_str()),
            ("第一章.md", "序章.md")
        );
        assert!(!shelf_of(&dir, "第一章.md").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_renamed_file_is_found_through_the_line_end_a_save_added() {
        let (dir, file) = book("renamed-tail");
        std::fs::write(&file, "没有行尾。").unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        ed.execute("w").unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "没有行尾。\n",
            "the save finished the line"
        );
        drop(ed);
        let moved = dir.join("新名.md");
        std::fs::rename(&file, &moved).unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 2 * versions::MERGE_WINDOW));
        ed.open_file(&moved).unwrap();
        append(&mut ed, "补一句。");
        ed.execute("w").unwrap();
        assert_eq!(shelf_of(&dir, "新名.md").versions().len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_rope_and_the_string_hash_alike() {
        let text = "长一点的文字。".repeat(2000);
        let rope = ropey::Rope::from_str(&text);
        assert!(
            rope.chunks().count() > 1,
            "more than one chunk, or the test proves nothing"
        );
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for chunk in rope.chunks() {
            std::hash::Hasher::write(&mut hasher, chunk.as_bytes());
        }
        std::hash::Hasher::write(&mut hasher, b"");
        std::hash::Hasher::write_u8(&mut hasher, 0xff);
        assert_eq!(
            std::hash::Hasher::finish(&hasher),
            crate::buffer::digest_of_text(&text)
        );
    }

    /// **Keeping a version of a 300 KB chapter, thinning included** — run with
    /// `--ignored --nocapture` to see the time.
    #[test]
    #[ignore]
    fn measure_a_300_kb_save() {
        let (dir, file) = book("measure");
        // Characters drawn from the common block by a fixed sequence, a line
        // break every forty: as hard to compress as prose gets, or harder.
        let mut seed = 7u32;
        let text: String = (0..100_000)
            .map(|i| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                match i % 40 {
                    39 => '\n',
                    _ => char::from_u32(0x4e00 + (seed >> 16) % 3000).unwrap_or('字'),
                }
            })
            .collect();
        std::fs::write(&file, &text).unwrap();
        let store = dir.join(".yumete").join("history");
        let shelf = Shelf::of(&store, "第一章.md");
        // A shelf with two months of versions behind it.
        for day in 0..60 {
            for hour in 0..3 {
                let t = T0 - (60 - day) * 86_400 + hour * 3_600;
                shelf
                    .keep(
                        &format!("{text}{day}-{hour}"),
                        "第一章.md",
                        t,
                        &crate::clock::local_day_hour,
                    )
                    .unwrap();
            }
        }
        let rounds = 20;
        let started = std::time::Instant::now();
        for i in 0..rounds {
            let t = T0 + i * (versions::MERGE_WINDOW + 1);
            shelf
                .keep(
                    &format!("{text}{i}"),
                    "第一章.md",
                    t,
                    &crate::clock::local_day_hour,
                )
                .unwrap();
        }
        let each = started.elapsed() / rounds as u32;
        let size: u64 = std::fs::read_dir(shelf.dir())
            .unwrap()
            .flatten()
            .map(|e| e.metadata().unwrap().len())
            .sum();
        println!(
            "{} KB text, {} versions kept, {} KB on disk, {each:?} a save",
            text.len() / 1024,
            shelf.versions().len(),
            size / 1024
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The rows of the open picker, in the order shown.
    fn rows(ed: &Editor) -> Vec<crate::picker::Item> {
        ed.picker()
            .unwrap()
            .matches()
            .into_iter()
            .cloned()
            .collect()
    }

    /// Step the highlight past the unsaved block, onto the newest saved version.
    fn past_unsaved(ed: &mut Editor) {
        for _ in 0..states(ed).len() {
            ed.on_key(Key::Down);
        }
    }

    /// Which states the unsaved rows stand for, top first.
    fn states(ed: &Editor) -> Vec<usize> {
        rows(ed)
            .iter()
            .filter_map(|item| match item {
                crate::picker::Item::UndoState(_, state, _) => Some(*state),
                _ => None,
            })
            .collect()
    }

    /// Four edits, timed: the first two in one minute, the last two in a
    /// later one. Hands back the text after each, the text as read first.
    fn four_edits(ed: &mut Editor) -> Vec<String> {
        let mut texts = vec![ed.current_buffer().text()];
        for word in ["一", "二", "三", "四"] {
            append(ed, word);
            texts.push(ed.current_buffer().text());
        }
        let at = |s: i64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s as u64);
        let times = [at(T0), at(T0 + 10), at(T0 + 120), at(T0 + 125)];
        ed.current_buffer_mut().stamp_undo_line(&times);
        texts
    }

    #[test]
    fn unsaved_states_head_the_picker_one_row_a_minute() {
        let (dir, file) = book("unsaved-rows");
        let mut ed = Editor::new();
        ed.open_file(&file).unwrap();
        four_edits(&mut ed);
        ed.execute("history").unwrap();
        assert!(ed.picker().is_some(), "{}", ed.status());
        // The last state of each minute, and the text as read.
        assert_eq!(states(&ed), [4, 2, 0]);
        let rows = rows(&ed);
        let label = |i: usize| rows[i].label().to_string();
        assert!(label(0).contains(&say!("history.current")), "{}", label(0));
        assert!(
            label(0).contains("+2"),
            "two characters since the row below: {}",
            label(0)
        );
        assert!(label(1).contains(&say!("history.unsaved")), "{}", label(1));
        assert!(
            label(1).contains("1: 第一段。一二"),
            "the first line it changed: {}",
            label(1)
        );
        assert!(label(2).contains(&say!("history.opened")), "{}", label(2));
        assert!(
            label(2).contains(&say!("history.saved-state")),
            "the text as read is on disk: {}",
            label(2)
        );
        // Enter goes to the state; the hint row says which way.
        let Hint::Keys(_, keys) = ed.hint() else {
            panic!("{:?}", ed.hint())
        };
        assert!(
            keys.iter()
                .any(|(_, says)| *says == say!("hint.picker.go-to-state")),
            "{keys:?}"
        );
        assert!(
            keys.iter()
                .any(|(_, says)| *says == say!("hint.picker.restore-version")),
            "{keys:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn enter_on_an_unsaved_state_walks_there_and_redo_comes_back() {
        let (dir, file) = book("unsaved-walk");
        let mut ed = Editor::new();
        ed.open_file(&file).unwrap();
        let texts = four_edits(&mut ed);
        ed.execute("history-diff").unwrap();
        ed.on_key(Key::Down);
        assert!(ed.picker_preview_is_diff());
        let (_, preview) = ed.picker_preview(20).unwrap();
        assert!(
            preview.iter().any(|l| l.contains("{+三四+}")),
            "the diff from it to the buffer: {preview:?}"
        );
        ed.on_key(Key::Enter);
        assert!(ed.picker().is_none());
        assert_eq!(ed.current_buffer().text(), texts[2]);
        assert_eq!(ed.status(), say!("history.walked", when_of(T0 + 10)));
        ed.execute("redo").unwrap();
        ed.execute("redo").unwrap();
        assert_eq!(
            ed.current_buffer().text(),
            texts[4],
            "redo reaches what was walked past"
        );
        // The text as read, from the bottom row, and back up again.
        ed.execute("history").unwrap();
        ed.on_key(Key::Down);
        ed.on_key(Key::Down);
        ed.on_key(Key::Enter);
        assert_eq!(ed.current_buffer().text(), texts[0]);
        assert_eq!(ed.status(), say!("history.walked-opened"));
        assert!(!ed.current_buffer().is_modified());
        ed.execute("history").unwrap();
        assert_eq!(states(&ed), [4, 2, 0], "the line is all still there");
        ed.on_key(Key::Enter);
        assert_eq!(ed.current_buffer().text(), texts[4]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn put_back_on_an_unsaved_state_is_one_undo_step() {
        let (dir, file) = book("unsaved-restore");
        let mut ed = Editor::new();
        ed.open_file(&file).unwrap();
        let texts = four_edits(&mut ed);
        ed.execute("history").unwrap();
        ed.on_key(Key::Down);
        ed.on_key(Key::Alt('r'));
        assert!(ed.picker().is_none());
        assert_eq!(ed.current_buffer().text(), texts[2]);
        assert_eq!(ed.status(), say!("history.restored", when_of(T0 + 10)));
        ed.on_key(Key::Char('u'));
        assert_eq!(
            ed.current_buffer().text(),
            texts[4],
            "one `u` takes it back"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_unsaved_block_starts_at_the_save_and_saved_versions_follow() {
        let (dir, file) = book("unsaved-save");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, "存了。");
        ed.execute("w").unwrap();
        let saved = ed.current_buffer().text();
        append(&mut ed, "没存。");
        ed.execute("history").unwrap();
        let shown = rows(&ed);
        // The state the save left and the one after it; nothing before the save.
        assert_eq!(states(&ed), [2, 1]);
        assert!(
            shown[1].label().contains(&say!("history.saved-state")),
            "{}",
            shown[1].label()
        );
        assert!(
            matches!(shown[2], crate::picker::Item::Version(..)),
            "{shown:?}"
        );
        assert_eq!(shown.len(), 3);
        assert_eq!(
            ed.picker().unwrap().rules_after(),
            vec![2],
            "a rule between the two blocks"
        );
        // A saved version still opens beside, and the hint row says so.
        ed.on_key(Key::Down);
        ed.on_key(Key::Down);
        let Hint::Keys(_, keys) = ed.hint() else {
            panic!("{:?}", ed.hint())
        };
        assert!(
            keys.iter()
                .any(|(_, says)| *says == say!("hint.picker.open-beside")),
            "{keys:?}"
        );
        ed.on_key(Key::Esc);
        // Undone back to the save, the state ahead is still listed.
        ed.on_key(Key::Char('u'));
        assert_eq!(ed.current_buffer().text(), saved);
        ed.execute("history").unwrap();
        assert_eq!(states(&ed), [2, 1]);
        assert!(rows(&ed)[1].label().contains(&say!("history.current")));
        // Saved again with nothing new: no unsaved block, the versions alone.
        ed.on_key(Key::Esc);
        ed.execute("redo").unwrap();
        ed.execute("w").unwrap();
        ed.execute("history").unwrap();
        assert!(states(&ed).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **A save made with a redo ahead**: the states redone after it are
    /// unsaved, in both keymaps' redo.
    #[test]
    fn a_save_with_a_redo_ahead_lists_what_is_redone_as_unsaved() {
        for (preset, redo) in [
            (yumete_cjk::KeyPreset::Vim, Key::Ctrl('r')),
            (yumete_cjk::KeyPreset::Helix, Key::Char('U')),
        ] {
            let (dir, file) = book("unsaved-redo");
            let mut ed = Editor::new();
            ed.set_key_preset(preset);
            ed.set_history_clock(Some(T0));
            ed.open_file(&file).unwrap();
            append(&mut ed, "一");
            append(&mut ed, "二");
            ed.on_key(Key::Char('u'));
            ed.execute("w").unwrap();
            let saved = ed.current_buffer().text();
            ed.on_key(redo);
            assert!(ed.current_buffer().is_modified(), "{preset:?}");
            ed.execute("history").unwrap();
            assert_eq!(states(&ed), [2, 1], "{preset:?}: {}", ed.status());
            let shown = rows(&ed);
            assert!(
                shown[0].label().contains(&say!("history.current")),
                "{preset:?}: {}",
                shown[0].label()
            );
            assert!(
                shown[1].label().contains(&say!("history.saved-state")),
                "{preset:?}: {}",
                shown[1].label()
            );
            ed.on_key(Key::Down);
            ed.on_key(Key::Enter);
            assert_eq!(ed.current_buffer().text(), saved, "{preset:?}");
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn a_private_run_lists_its_unsaved_states_alone() {
        let (dir, file) = book("unsaved-private");
        let mut ed = Editor::new();
        ed.set_remembering(false);
        ed.open_file(&file).unwrap();
        append(&mut ed, "不留。");
        ed.execute("history").unwrap();
        assert_eq!(states(&ed), [1, 0], "{}", ed.status());
        assert_eq!(rows(&ed).len(), 2);
        assert!(
            !dir.join(".yumete").join("history").exists(),
            "nothing is written for it"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    // ---- Commits, and the three readings ---------------------------------

    /// A repository in a folder of its own, and git run in it at a set
    /// second, so a commit's row and its place in the list are the same on
    /// every machine.
    fn repo(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("yumete-history-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        git_at(&dir, T0, &["init", "-q", "-b", "main", "."]);
        dir
    }

    /// Write `text` to the file and commit it at `at`; the commit's hash.
    fn commit(dir: &Path, file: &Path, text: &str, at: i64, message: &str) -> String {
        std::fs::write(file, text).unwrap();
        git_at(dir, at, &["add", "-A"]);
        git_at(dir, at, &["commit", "-qm", message]);
        git_at(dir, at, &["rev-parse", "HEAD"])
    }

    /// A commit's short hash as the list writes it, asked of the list's own
    /// reader: how far git abbreviates is the machine's to say.
    fn short(file: &Path, hash: &str) -> String {
        let listed = crate::vcs::log_of(file).expect("git answers");
        listed
            .into_iter()
            .find(|c| c.hash == hash)
            .map(|c| c.short)
            .expect("the commit is listed")
    }

    fn hashes(ed: &Editor) -> Vec<String> {
        rows(ed)
            .into_iter()
            .filter_map(|row| match row {
                Item::Commit(_, hash) => Some(hash),
                _ => None,
            })
            .collect()
    }

    /// The highlight onto the commit `hash`, by `Down`.
    fn stand_on(ed: &mut Editor, hash: &str) {
        for _ in 0..rows(ed).len() {
            if matches!(ed.picker().unwrap().chosen(), Some(Item::Commit(_, h)) if h == hash) {
                return;
            }
            ed.on_key(Key::Down);
        }
        panic!("no row for {hash}");
    }

    /// The highlight onto the saved version of the second `at`, by `Down`.
    fn stand_on_saved(ed: &mut Editor, at: i64) {
        for _ in 0..rows(ed).len() {
            if matches!(ed.picker().unwrap().chosen(), Some(Item::Version(_, _, secs)) if secs == at)
            {
                return;
            }
            ed.on_key(Key::Down);
        }
        panic!("no saved version of {at}: {:?}", rows(ed));
    }

    /// The texts a side-by-side view made, still among the buffers.
    fn copies(ed: &Editor) -> Vec<String> {
        ed.buffers
            .iter()
            .filter(|b| b.path().is_none() && b.is_readonly())
            .map(|b| b.display_name())
            .collect()
    }

    #[test]
    fn the_list_is_three_blocks_with_a_rule_between() {
        let dir = repo("blocks");
        std::fs::create_dir_all(dir.join(".yumete")).unwrap();
        let file = dir.join("a.md");
        let first = commit(&dir, &file, "one\n", T0, "the first draft");
        let second = commit(
            &dir,
            &file,
            "one\ntwo\n",
            T0 + 3600,
            "notes/more: a second line",
        );
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 7200));
        ed.open_file(&file).unwrap();
        append(&mut ed, "three");
        ed.execute("w").unwrap();
        append(&mut ed, "four");
        ed.execute("history").unwrap();
        let shown = rows(&ed);
        let kinds: Vec<char> = shown
            .iter()
            .map(|row| match row {
                Item::UndoState(..) => 'u',
                Item::Version(..) => 's',
                Item::Commit(..) => 'c',
                _ => '?',
            })
            .collect();
        assert_eq!(kinds, vec!['u', 'u', 's', 'c', 'c'], "{shown:?}");
        assert_eq!(
            ed.picker().unwrap().rules_after(),
            vec![2, 3],
            "a rule under each of the first two blocks"
        );
        assert_eq!(
            hashes(&ed),
            vec![second.clone(), first],
            "newest first, a slash in the message or not"
        );
        let row = shown[3].label();
        let hash = short(&file, &second);
        assert!(
            row.contains(&format!(" {hash} ")),
            "the hash after the time: {row}"
        );
        assert!(
            row.ends_with("notes/more: a second line"),
            "the message last: {row}"
        );
        // Typing a hash leaves its commit, and no rule lies about blocks.
        for c in hash.chars() {
            ed.on_key(Key::Char(c));
        }
        assert_eq!(rows(&ed).len(), 1);
        assert!(ed.picker().unwrap().rules_after().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn commits_are_listed_where_saved_versions_are_not() {
        let dir = repo("refused");
        let file = dir.join("a.md");
        let hash = commit(&dir, &file, "one\n", T0, "first");
        for (remember, history) in [(false, true), (true, false), (true, true)] {
            let mut ed = Editor::new();
            ed.set_remembering(remember);
            ed.set_keeping_history(history);
            ed.open_file(&file).unwrap();
            ed.execute("history").unwrap();
            assert_eq!(hashes(&ed), vec![hash.clone()], "{}", ed.status());
        }
        // A file git does not track, in a run that keeps nothing: the reason
        // there are no saved versions is the thing to say.
        let other = dir.join("untracked.md");
        std::fs::write(&other, "x\n").unwrap();
        let mut ed = Editor::new();
        ed.set_keeping_history(false);
        ed.open_file(&other).unwrap();
        ed.execute("history").unwrap();
        assert!(ed.picker().is_none());
        assert_eq!(ed.status(), say!("history.off"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_row_from_another_year_says_its_year() {
        let dir = repo("year");
        let file = dir.join("a.md");
        commit(&dir, &file, "one\n", T0 - 500 * 86_400, "long ago");
        commit(&dir, &file, "two\n", T0, "this year");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 60));
        ed.open_file(&file).unwrap();
        ed.execute("history").unwrap();
        let shown = rows(&ed);
        let year = crate::clock::local_year(T0 - 500 * 86_400).to_string();
        assert!(
            shown[1].label().starts_with(&format!("{year}-")),
            "{shown:?}"
        );
        assert!(
            shown[1]
                .label()
                .starts_with(&format!("{}  ", crate::clock::date(T0 - 500 * 86_400))),
            "the date alone: {shown:?}"
        );
        ed.on_key(Key::Down);
        let (heading, _) = ed.picker_preview(20).unwrap();
        assert_eq!(
            heading,
            crate::clock::date_time(T0 - 500 * 86_400),
            "the heading has the hour too"
        );
        assert!(
            !shown[0]
                .label()
                .starts_with(&crate::clock::local_year(T0).to_string()),
            "{shown:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn open_reads_the_version_itself_and_opens_it_alone() {
        let dir = repo("open");
        let file = dir.join("a.md");
        let first = commit(&dir, &file, "one\n", T0, "first");
        commit(&dir, &file, "one\ntwo\n", T0 + 60, "second");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 120));
        ed.open_file(&file).unwrap();
        ed.execute("history").unwrap();
        stand_on(&mut ed, &first);
        assert!(!ed.picker_preview_is_diff());
        assert_eq!(ed.picker_preview_colours_as().as_deref(), Some("a.md"));
        let (heading, preview) = ed.picker_preview(20).unwrap();
        assert_eq!(heading, time_in_full(T0, T0 + 120));
        assert_eq!(preview, vec!["one".to_string()]);
        let head = ed.picker_preview_head();
        assert_eq!(
            head,
            vec![
                format!("{}  Ann Writer", short(&file, &first)),
                "first".to_string()
            ]
        );
        let Hint::Keys(_, keys) = ed.hint() else {
            panic!("{:?}", ed.hint())
        };
        assert!(
            keys.iter()
                .any(|(_, says)| *says == say!("hint.picker.open-beside")),
            "{keys:?}"
        );
        assert!(
            keys.iter()
                .any(|(_, says)| *says == say!("hint.picker.next-reading")),
            "{keys:?}"
        );
        assert_eq!(
            ed.picker().unwrap().title,
            say!("history.picker-title", "a.md"),
            "the list's name is its reading"
        );
        ed.on_key(Key::Enter);
        assert_eq!(
            ed.current_buffer().path(),
            Some(file.as_path()),
            "the keys stay in the file"
        );
        let name = format!("a.md @ {}", short(&file, &first));
        let copy = ed
            .buffers
            .iter()
            .find(|b| b.display_name() == name)
            .expect("a copy named by the short hash");
        assert!(copy.is_readonly());
        assert_eq!(copy.text(), "one\n");
        assert!(!ed.diff_is_open());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn diff_reads_against_now_and_opens_beside_the_buffer() {
        let dir = repo("diff");
        let file = dir.join("a.md");
        let first = commit(&dir, &file, "one\n", T0, "first");
        commit(&dir, &file, "one\ntwo\n", T0 + 60, "second");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 120));
        ed.open_file(&file).unwrap();
        append(&mut ed, "three");
        ed.execute("history-diff").unwrap();
        stand_on(&mut ed, &first);
        assert!(ed.picker_preview_is_diff());
        assert_eq!(ed.picker_preview_colours_as(), None);
        let (heading, preview) = ed.picker_preview(20).unwrap();
        assert_eq!(
            heading,
            format!("{} → {}", time_in_full(T0, T0 + 120), say!("history.now"))
        );
        assert!(
            preview.iter().any(|l| l.contains("two")),
            "everything since, not one commit's change: {preview:?}"
        );
        ed.on_key(Key::Enter);
        assert!(ed.diff_is_open());
        assert_eq!(
            ed.current_buffer().path(),
            Some(file.as_path()),
            "the new side is the buffer being written"
        );
        assert!(!ed.current_buffer().is_readonly());
        let columns = ed.diff_columns().unwrap();
        assert_eq!(
            (columns.left, columns.right),
            (time_in_full(T0, T0 + 120), say!("history.now"))
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn changes_reads_a_commit_against_its_parent_not_the_row_below() {
        let dir = repo("branch");
        let file = dir.join("a.md");
        let base = commit(&dir, &file, "top\nmiddle\nbottom\n", T0, "base");
        git_at(&dir, T0, &["checkout", "-q", "-b", "side"]);
        let side = commit(
            &dir,
            &file,
            "TOP on the side\nmiddle\nbottom\n",
            T0 + 100,
            "side: the top",
        );
        git_at(&dir, T0, &["checkout", "-q", "main"]);
        let main = commit(
            &dir,
            &file,
            "top\nmiddle\nBOTTOM on main\n",
            T0 + 200,
            "main: the bottom",
        );
        git_at(
            &dir,
            T0 + 300,
            &["merge", "-q", "--no-ff", "-m", "merge the side", "side"],
        );
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 400));
        ed.open_file(&file).unwrap();
        ed.execute("history-changes").unwrap();
        let listed = hashes(&ed);
        let at = |hash: &str| listed.iter().position(|h| h == hash).unwrap();
        assert_eq!(
            at(&side),
            at(&main) + 1,
            "the row below main's commit is the side's: {listed:?}"
        );
        stand_on(&mut ed, &main);
        assert!(ed.picker_preview_is_diff());
        let (heading, preview) = ed.picker_preview(20).unwrap();
        assert_eq!(
            heading,
            format!(
                "{} → {}",
                time_in_full(T0, T0 + 400),
                time_in_full(T0 + 200, T0 + 400)
            ),
            "from the base"
        );
        assert!(preview.iter().any(|l| l.contains("BOTTOM")), "{preview:?}");
        assert!(
            !preview.iter().any(|l| l.contains("side")),
            "the side's change is not main's: {preview:?}"
        );
        // `Enter`: the parent on the left, the commit on the right, both
        // read-only, neither a tab.
        ed.on_key(Key::Enter);
        assert!(ed.diff_is_open());
        assert!(ed.current_buffer().is_readonly());
        assert_eq!(ed.current_buffer().text(), "top\nmiddle\nBOTTOM on main\n");
        let columns = ed.diff_columns().unwrap();
        assert_eq!(
            (columns.left, columns.right),
            (time_in_full(T0, T0 + 400), time_in_full(T0 + 200, T0 + 400))
        );
        assert_eq!(ed.buffer_position(), (1, 1), "the two copies are no tabs");
        ed.go_to_change(true);
        assert_eq!(ed.cursor_line(), 2, "on the changed line");
        ed.execute("diff-get").unwrap();
        assert_eq!(
            ed.current_buffer().text(),
            "top\nmiddle\nBOTTOM on main\n",
            "a read-only text takes nothing"
        );
        ed.execute("diff-put").unwrap();
        assert_eq!(
            ed.status(),
            say!("diff.other-read-only"),
            "and gives nothing to the other read-only text"
        );
        ed.execute("diff").unwrap();
        assert!(!ed.diff_is_open());
        assert_eq!(
            ed.current_buffer().path(),
            Some(file.as_path()),
            "the keys go back to the file"
        );
        assert_eq!(ed.buffers.len(), 1, "both copies went with the view");
        // The first commit has nothing before it: it is said, and it opens alone.
        ed.execute("history-changes").unwrap();
        stand_on(&mut ed, &base);
        assert!(!ed.picker_preview_is_diff());
        let (heading, preview) = ed.picker_preview(20).unwrap();
        assert_eq!(
            heading,
            say!("history.first-version-heading", time_in_full(T0, T0 + 400))
        );
        assert_eq!(preview[0], "top");
        let Hint::Keys(_, keys) = ed.hint() else {
            panic!("{:?}", ed.hint())
        };
        assert!(
            keys.iter()
                .any(|(_, says)| *says == say!("hint.picker.open-beside")),
            "nothing to compare with: {keys:?}"
        );
        ed.on_key(Key::Enter);
        assert!(!ed.diff_is_open());
        assert_eq!(
            ed.status(),
            say!("history.first-version", time_in_full(T0, T0 + 400))
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn closing_the_buffer_of_a_view_of_two_versions_closes_the_view() {
        let dir = repo("close");
        let file = dir.join("a.md");
        commit(&dir, &file, "one\n", T0, "first");
        let second = commit(&dir, &file, "one\ntwo\n", T0 + 60, "second");
        let other = dir.join("b.md");
        std::fs::write(&other, "other\n").unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 120));
        ed.open_file(&other).unwrap();
        ed.open_file(&file).unwrap();
        ed.execute("history-changes").unwrap();
        stand_on(&mut ed, &second);
        ed.on_key(Key::Enter);
        assert!(ed.diff_is_open());
        assert_eq!(ed.buffers.len(), 4);
        ed.execute("buffer-close").unwrap();
        assert!(!ed.diff_is_open());
        assert_eq!(ed.current_buffer().path(), Some(file.as_path()));
        assert_eq!(ed.buffers.len(), 2);
        // Walking to another tab leaves the view, which then closes: nothing
        // lists its copies, so nothing could come back to it.
        ed.execute("history-changes").unwrap();
        stand_on(&mut ed, &second);
        ed.on_key(Key::Enter);
        ed.next_buffer();
        assert_eq!(ed.current_buffer().path(), Some(other.as_path()));
        assert_eq!(
            ed.buffers.len(),
            2,
            "the copies went when the window turned away"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_saved_version_is_read_against_the_save_before_it() {
        let (dir, file) = book("changes-saved");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, "甲。");
        ed.execute("w").unwrap();
        ed.set_history_clock(Some(T0 + 2 * versions::MERGE_WINDOW));
        append(&mut ed, "乙。");
        ed.execute("w").unwrap();
        ed.set_history_clock(Some(T0 + 4 * versions::MERGE_WINDOW));
        append(&mut ed, "丙。");
        ed.execute("w").unwrap();
        ed.execute("history-changes").unwrap();
        ed.on_key(Key::Down);
        let (heading, preview) = ed.picker_preview(20).unwrap();
        let (older, newer) = (when_of(T0), when_of(T0 + 2 * versions::MERGE_WINDOW));
        assert_eq!(heading, format!("{older} → {newer}"));
        assert!(
            preview.iter().any(|l| l.contains("{+乙。+}")),
            "{preview:?}"
        );
        assert!(
            !preview.iter().any(|l| l.contains("丙")),
            "what the next save added is not this one's: {preview:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_commit_comes_back_with_the_buffers_line_endings() {
        let dir = repo("crlf");
        let file = dir.join("a.md");
        let first = commit(&dir, &file, "one\ntwo\n", T0, "first");
        std::fs::write(&file, "one\r\ntwo\r\nthree\r\n").unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 60));
        ed.open_file(&file).unwrap();
        ed.execute("history-diff").unwrap();
        stand_on(&mut ed, &first);
        let (_, preview) = ed.picker_preview(20).unwrap();
        assert_eq!(
            preview.len(),
            1,
            "one line added, not every line changed: {preview:?}"
        );
        assert!(preview[0].contains("three"), "{preview:?}");
        ed.on_key(Key::Alt('r'));
        assert!(ed.picker().is_none());
        assert_eq!(ed.current_buffer().text(), "one\r\ntwo\r\n");
        ed.on_key(Key::Char('u'));
        assert_eq!(
            ed.current_buffer().text(),
            "one\r\ntwo\r\nthree\r\n",
            "one `u` brings it back"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_list_opens_on_the_version_opened_last() {
        let dir = repo("seen");
        std::fs::create_dir_all(dir.join(".yumete")).unwrap();
        let file = dir.join("a.md");
        let first = commit(&dir, &file, "one\n", T0, "first");
        commit(&dir, &file, "one\ntwo\n", T0 + 60, "second");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 120));
        ed.open_file(&file).unwrap();
        ed.execute("history").unwrap();
        stand_on(&mut ed, &first);
        ed.on_key(Key::Enter);
        // Any of the three commands, the same memory.
        ed.execute("history-changes").unwrap();
        assert!(matches!(ed.picker().unwrap().chosen(), Some(Item::Commit(_, h)) if h == first));
        ed.on_key(Key::Esc);
        // A saved version put back is the one remembered next.
        append(&mut ed, "three");
        ed.execute("w").unwrap();
        let newest = T0 + 120 + 2 * versions::MERGE_WINDOW;
        ed.set_history_clock(Some(newest));
        append(&mut ed, "four");
        ed.execute("w").unwrap();
        ed.execute("history").unwrap();
        stand_on_saved(&mut ed, newest);
        ed.on_key(Key::Alt('r'));
        // Saved again within the merge window, that copy is replaced by a
        // later one: the second remembered is on no row, and the nearest
        // in time stands for it — not the first row, which with an unsaved
        // edit is an unsaved state, and not the older save.
        ed.set_history_clock(Some(newest + 60));
        append(&mut ed, "five");
        ed.execute("w").unwrap();
        append(&mut ed, "six");
        ed.execute("history-diff").unwrap();
        let saved: Vec<i64> = rows(&ed)
            .iter()
            .filter_map(|row| match row {
                Item::Version(_, _, at) => Some(*at),
                _ => None,
            })
            .collect();
        assert_eq!(
            saved,
            vec![newest + 60, T0 + 120],
            "the copy remembered was merged away"
        );
        assert!(
            matches!(rows(&ed).first(), Some(Item::UndoState(..))),
            "{:?}",
            rows(&ed)
        );
        assert!(
            matches!(ed.picker().unwrap().chosen(), Some(Item::Version(_, _, at)) if at == newest + 60),
            "{:?}",
            ed.picker().unwrap().chosen()
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_long_preview_pages_and_another_reading_starts_at_its_head() {
        let (_dir, file) = book("page");
        let text: String = (0..60)
            .map(|n| format!("old {n:02} of the draft\n"))
            .collect();
        std::fs::write(&file, text).unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0));
        ed.open_file(&file).unwrap();
        append(&mut ed, " x");
        ed.execute("w").unwrap();
        ed.set_history_clock(Some(T0 + 2 * versions::MERGE_WINDOW));
        ed.execute("%s/old/new/g").unwrap();
        ed.execute("w").unwrap();
        ed.execute("history-diff").unwrap();
        past_unsaved(&mut ed);
        ed.on_key(Key::Down);
        ed.note_preview_rows(20);
        assert!(ed.picker_preview_is_diff());
        let (_, head) = ed.picker_preview(20).unwrap();
        assert_eq!(head.len(), 20);
        assert!(ed.picker_preview_pages(), "more rows than the pane");

        // The rows are worked out whole already: a page is another cut.
        ed.on_key(Key::Ctrl('f'));
        let (_, page) = ed.picker_preview(20).unwrap();
        assert_eq!(ed.picker_preview_page().map(|p| p.first), Some(19));
        assert_eq!(
            page.first(),
            head.last(),
            "the page keeps the last row of the one before"
        );
        assert_eq!(
            ed.picker_preview_page().and_then(|p| p.whole),
            None,
            "a diff is painted row by row"
        );
        assert!(ed.picker_preview_is_diff());
        // To the foot, and no further.
        for _ in 0..20 {
            ed.on_key(Key::Ctrl('f'));
        }
        let (_, foot) = ed.picker_preview(20).unwrap();
        assert_eq!(foot.len(), 20);
        let first = ed.picker_preview_page().map(|p| p.first);
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(ed.picker_preview_page().map(|p| p.first), first);

        // Another reading of the same row is another text: from its head.
        ed.on_key(Key::Alt('p'));
        assert!(ed.picker_preview_page().is_none());
        // Read as the version itself, it pages as a text does, and the
        // whole of it is there for its colours.
        ed.on_key(Key::Alt('p'));
        assert_eq!(ed.history_mode(), HistoryMode::Open);
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(
            ed.picker_preview(20).unwrap().1.first().map(String::as_str),
            Some("old 19 of the draft")
        );
        assert!(ed.picker_preview_page().and_then(|p| p.whole).is_some());
        assert_eq!(ed.with_picker_preview_whole(|lines| lines.len()), Some(60));
    }

    #[test]
    fn alt_p_changes_the_reading_and_keeps_the_query_and_the_row() {
        let dir = repo("cycle");
        let file = dir.join("a.md");
        let first = commit(&dir, &file, "one\n", T0, "first");
        commit(&dir, &file, "one\ntwo\n", T0 + 60, "second");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 120));
        ed.open_file(&file).unwrap();
        append(&mut ed, "three");
        ed.execute("history").unwrap();
        for c in "first".chars() {
            ed.on_key(Key::Char(c));
        }
        assert_eq!(hashes(&ed), vec![first.clone()]);
        // The reading is the list's name; the hint names the key that
        // changes it.
        let reading = |ed: &Editor| -> String {
            let Hint::Keys(_, keys) = ed.hint() else {
                panic!("{:?}", ed.hint())
            };
            assert!(
                keys.iter()
                    .any(|(key, says)| key.contains("A-p")
                        && *says == say!("hint.picker.next-reading")),
                "{keys:?}"
            );
            ed.picker().unwrap().title.clone()
        };
        assert_eq!(reading(&ed), say!("history.picker-title", "a.md"));
        ed.on_key(Key::Alt('p'));
        assert_eq!(ed.history_mode(), HistoryMode::Diff);
        assert_eq!(ed.picker().unwrap().query(), "first");
        assert!(matches!(ed.picker().unwrap().chosen(), Some(Item::Commit(_, h)) if h == first));
        assert_eq!(reading(&ed), say!("history.picker-title-diff", "a.md"));
        assert!(ed.picker_preview_is_diff());
        ed.on_key(Key::Alt('p'));
        assert_eq!(ed.history_mode(), HistoryMode::Changes);
        assert_eq!(reading(&ed), say!("history.picker-title-changes", "a.md"));
        ed.on_key(Key::Alt('p'));
        assert_eq!(ed.history_mode(), HistoryMode::Open);
        // In a picker of files the key is nobody's.
        ed.on_key(Key::Esc);
        ed.open_buffer_picker();
        let before = ed.history_mode();
        ed.on_key(Key::Alt('p'));
        assert_eq!(ed.history_mode(), before);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_commit_without_the_file_says_so() {
        let dir = repo("deleted");
        let file = dir.join("a.md");
        commit(&dir, &file, "one\n", T0, "first");
        std::fs::remove_file(&file).unwrap();
        git_at(&dir, T0 + 60, &["add", "-A"]);
        git_at(&dir, T0 + 60, &["commit", "-qm", "gone"]);
        let gone = git_at(&dir, T0 + 60, &["rev-parse", "HEAD"]);
        let back = commit(&dir, &file, "one again\n", T0 + 120, "back");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 180));
        ed.open_file(&file).unwrap();
        ed.execute("history").unwrap();
        assert_eq!(hashes(&ed).len(), 3);
        stand_on(&mut ed, &gone);
        let (_, preview) = ed.picker_preview(20).unwrap();
        assert_eq!(preview, vec![say!("history.not-in-commit")]);
        assert!(ed.picker_preview_is_a_notice() && !ed.picker_preview_is_diff());
        // There is nothing to open, so the hint names no `Enter`, and
        // `Enter` and `A-r` say why and touch nothing.
        let Hint::Keys(_, keys) = ed.hint() else {
            panic!("{:?}", ed.hint())
        };
        assert!(
            !keys
                .iter()
                .any(|(key, _)| key.contains("Enter") || key.contains("A-r")),
            "{keys:?}"
        );
        assert!(
            keys.iter().any(|(key, _)| key.contains("A-p")),
            "the list itself is this file's: {keys:?}"
        );
        ed.on_key(Key::Enter);
        assert_eq!(ed.status(), say!("history.not-in-commit"));
        assert!(copies(&ed).is_empty() && !ed.diff_is_open());
        ed.execute("history").unwrap();
        stand_on(&mut ed, &gone);
        ed.on_key(Key::Alt('r'));
        assert_eq!(ed.status(), say!("history.not-in-commit"));
        assert_eq!(ed.current_buffer().text(), "one again\n");
        // The commit that brought the file back has a version before it,
        // and that one holds no text: the heading, the painter, the hint
        // and `Enter` all say so, and none of them says "the first".
        ed.execute("history-changes").unwrap();
        stand_on(&mut ed, &back);
        let (when, before) = (
            time_in_full(T0 + 120, T0 + 180),
            time_in_full(T0 + 60, T0 + 180),
        );
        let (heading, preview) = ed.picker_preview(20).unwrap();
        assert_eq!(heading, say!("history.no-text-before-heading", when));
        assert_eq!(preview, vec!["one again".to_string()]);
        assert!(!ed.picker_preview_is_diff() && !ed.picker_preview_is_a_notice());
        assert_eq!(ed.picker_preview_colours_as().as_deref(), Some("a.md"));
        let Hint::Keys(_, keys) = ed.hint() else {
            panic!("{:?}", ed.hint())
        };
        assert!(
            keys.iter()
                .any(|(_, says)| *says == say!("hint.picker.open-beside")),
            "{keys:?}"
        );
        assert!(
            !keys
                .iter()
                .any(|(_, says)| *says == say!("hint.picker.compare-before")),
            "{keys:?}"
        );
        ed.on_key(Key::Enter);
        assert!(!ed.diff_is_open());
        assert_eq!(ed.status(), say!("history.no-text-before", when, before));
        assert_eq!(copies(&ed).len(), 1, "it opened alone");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// What a commit holds is text only when it holds no NUL: a binary
    /// under the file's name is not previewed, opened or put back.
    #[test]
    fn a_commit_holding_no_text_is_not_read_as_one() {
        let dir = repo("binary");
        let file = dir.join("a.md");
        std::fs::write(&file, b"one\0two\n").unwrap();
        git_at(&dir, T0, &["add", "-A"]);
        git_at(&dir, T0, &["commit", "-qm", "a picture"]);
        let binary = git_at(&dir, T0, &["rev-parse", "HEAD"]);
        commit(&dir, &file, "words\n", T0 + 60, "words");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 120));
        ed.open_file(&file).unwrap();
        for command in ["history", "history-diff", "history-changes"] {
            ed.execute(command).unwrap();
            stand_on(&mut ed, &binary);
            let (_, preview) = ed.picker_preview(20).unwrap();
            assert_eq!(
                preview,
                vec![say!("history.commit-unreadable")],
                "{command}"
            );
            assert!(ed.picker_preview_is_a_notice(), "{command}");
            ed.on_key(Key::Enter);
            assert_eq!(ed.status(), say!("history.commit-unreadable"), "{command}");
            assert!(copies(&ed).is_empty() && !ed.diff_is_open(), "{command}");
        }
        ed.execute("history").unwrap();
        stand_on(&mut ed, &binary);
        ed.on_key(Key::Alt('r'));
        assert_eq!(ed.status(), say!("history.commit-unreadable"));
        assert_eq!(
            ed.current_buffer().text(),
            "words\n",
            "nothing unreadable is put back"
        );
        assert!(!ed.current_buffer().is_modified());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The list of commits is the same whatever the repository is set to:
    /// a name is that name and no pattern, and a rename is not followed.
    #[test]
    fn the_commits_listed_do_not_depend_on_the_readers_configuration() {
        let dir = repo("config");
        let plain = dir.join("a1.md");
        let bracketed = dir.join("a[1].md");
        let only_plain = commit(&dir, &plain, "plain\n", T0, "the plain name");
        let only_bracketed = commit(
            &dir,
            &bracketed,
            "bracketed\n",
            T0 + 60,
            "the bracketed name",
        );
        let listed = |file: &Path| -> Vec<String> {
            crate::vcs::log_of(file)
                .unwrap()
                .into_iter()
                .map(|c| c.hash)
                .collect()
        };
        assert_eq!(
            listed(&bracketed),
            vec![only_bracketed.clone()],
            "`[1]` is no pattern for `1`"
        );
        assert_eq!(listed(&plain), vec![only_plain]);
        // Told to follow renames, git would list the commits of the name
        // the file had before; the list is of this name.
        git_at(&dir, T0 + 120, &["config", "log.follow", "true"]);
        git_at(&dir, T0 + 120, &["config", "log.showSignature", "true"]);
        git_at(&dir, T0 + 120, &["mv", "a[1].md", "b.md"]);
        git_at(&dir, T0 + 120, &["commit", "-qm", "renamed"]);
        let renamed = git_at(&dir, T0 + 120, &["rev-parse", "HEAD"]);
        assert_eq!(listed(&dir.join("b.md")), vec![renamed]);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A list is of one file. Brought back in another, none of its rows —
    /// saved version, unsaved state or commit — is read, opened or put back.
    #[test]
    fn a_list_of_another_file_reads_and_puts_back_nothing() {
        let dir = repo("stale");
        std::fs::create_dir_all(dir.join(".yumete")).unwrap();
        let file = dir.join("a.md");
        commit(&dir, &file, "one\n", T0, "first");
        let other = dir.join("b.md");
        std::fs::write(&other, "the other file\n").unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 60));
        ed.open_file(&file).unwrap();
        append(&mut ed, "two");
        ed.execute("w").unwrap();
        append(&mut ed, "three");
        ed.execute("history").unwrap();
        let listed = rows(&ed);
        assert!(
            listed.iter().any(|r| matches!(r, Item::UndoState(..))),
            "{listed:?}"
        );
        assert!(
            listed.iter().any(|r| matches!(r, Item::Version(..))),
            "{listed:?}"
        );
        assert!(
            listed.iter().any(|r| matches!(r, Item::Commit(..))),
            "{listed:?}"
        );
        ed.on_key(Key::Esc);
        ed.open_file(&other).unwrap();
        for at in 0..listed.len() {
            // `Space '`: the list as it was left. Nothing is being said,
            // so the hint row is the list's keys.
            ed.status = String::new();
            ed.reopen_last_picker();
            for _ in 0..at {
                ed.on_key(Key::Down);
            }
            let (_, preview) = ed.picker_preview(20).unwrap();
            assert_eq!(preview, vec![say!("history.another-file")], "row {at}");
            // No key that acts on a row is named: none of them would act.
            let Hint::Keys(_, keys) = ed.hint() else {
                panic!("{:?}", ed.hint())
            };
            assert!(
                !keys
                    .iter()
                    .any(|(key, _)| ["Enter", "A-r", "A-p"].iter().any(|k| key.contains(k))),
                "row {at}: {keys:?}"
            );
            ed.on_key(Key::Alt('p'));
            assert_eq!(ed.status(), say!("history.another-file"), "row {at}");
            ed.on_key(Key::Alt('r'));
            assert_eq!(ed.status(), say!("history.another-file"), "row {at}");
            assert_eq!(ed.current_buffer().text(), "the other file\n", "row {at}");
            ed.reopen_last_picker();
            for _ in 0..at {
                ed.on_key(Key::Down);
            }
            ed.on_key(Key::Enter);
            assert_eq!(ed.status(), say!("history.another-file"), "row {at}");
            assert_eq!(
                ed.current_buffer().path(),
                Some(other.as_path()),
                "row {at}"
            );
            assert_eq!(ed.current_buffer().text(), "the other file\n", "row {at}");
            assert!(copies(&ed).is_empty() && !ed.diff_is_open(), "row {at}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A preview against the buffer follows the buffer: the same list
    /// brought back after an edit shows the edit.
    #[test]
    fn a_preview_against_now_is_never_an_old_one() {
        let dir = repo("fresh");
        let file = dir.join("a.md");
        let first = commit(&dir, &file, "one\n", T0, "first");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 60));
        ed.open_file(&file).unwrap();
        ed.execute("history-diff").unwrap();
        stand_on(&mut ed, &first);
        let (_, preview) = ed.picker_preview(20).unwrap();
        assert_eq!(preview, vec![say!("history.same")]);
        ed.on_key(Key::Esc);
        append(&mut ed, "added since");
        ed.reopen_last_picker();
        let (_, preview) = ed.picker_preview(20).unwrap();
        assert!(
            preview.iter().any(|l| l.contains("added since")),
            "{preview:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The view of two versions, opened on the newest commit of a file
    /// with another file open beside it.
    fn in_a_view_of_two_versions(name: &str) -> (PathBuf, PathBuf, PathBuf, Editor) {
        let dir = repo(name);
        let file = dir.join("a.md");
        commit(&dir, &file, "one\n", T0, "first");
        let second = commit(&dir, &file, "one\ntwo\n", T0 + 60, "second");
        commit(&dir, &file, "one\ntwo\nthree\n", T0 + 120, "third");
        let other = dir.join("b.md");
        std::fs::write(&other, "other\n").unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 180));
        ed.open_file(&other).unwrap();
        ed.open_file(&file).unwrap();
        ed.execute("history-changes").unwrap();
        stand_on(&mut ed, &second);
        ed.on_key(Key::Enter);
        assert!(ed.diff_is_open() && ed.current_buffer().is_readonly());
        assert_eq!(copies(&ed).len(), 2);
        (dir, file, other, ed)
    }

    /// "The others" are the other files: asked from inside the view, the
    /// file the view is of is the one kept, with what is unsaved in it.
    #[test]
    fn closing_the_other_buffers_from_a_view_keeps_the_file() {
        for force in [false, true] {
            let (dir, file, _, mut ed) =
                in_a_view_of_two_versions(&format!("close-others-{force}"));
            ed.execute("diff").unwrap();
            append(&mut ed, "not saved");
            let unsaved = ed.current_buffer().text();
            ed.execute("history-changes").unwrap();
            ed.on_key(Key::Enter);
            assert!(
                ed.diff_is_open() && ed.current_buffer().is_readonly(),
                "the keys are in a copy"
            );
            ed.execute(match force {
                true => "buffer-close-others!",
                false => "buffer-close-others",
            })
            .unwrap();
            assert_eq!(
                ed.status(),
                say!("buffer.closed-many", 1),
                "one file closed, and no copy counted"
            );
            assert_eq!(ed.buffers.len(), 1);
            assert_eq!(ed.current_buffer().path(), Some(file.as_path()));
            assert_eq!(
                ed.current_buffer().text(),
                unsaved,
                "what was unsaved is still there"
            );
            assert!(ed.current_buffer().is_modified());
            assert!(!ed.diff_is_open());
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    /// A text the view made is shown in the view's window and nowhere else:
    /// whatever would show it elsewhere, or compare from inside it, closes
    /// the view and acts on the file.
    #[test]
    fn a_views_copies_never_leave_the_view() {
        // A split from inside the view is a split of the file.
        for split in ["vsplit", "hsplit"] {
            let (dir, file, _, mut ed) = in_a_view_of_two_versions(&format!("leave-{split}"));
            ed.execute(split).unwrap();
            assert!(!ed.diff_is_open(), "{split}");
            assert!(copies(&ed).is_empty(), "{split}: {:?}", copies(&ed));
            assert_eq!(ed.current_buffer().path(), Some(file.as_path()), "{split}");
            assert_eq!(ed.windows.leaves().len(), 2, "{split}");
            ed.execute("buffer-close").unwrap();
            assert!(copies(&ed).is_empty(), "{split}");
            std::fs::remove_dir_all(&dir).ok();
        }
        // Another comparison asked from inside the view is the file's, and
        // its right column is the file under the file's name.
        let (dir, file, _, mut ed) = in_a_view_of_two_versions("leave-diff");
        ed.execute("diff b.md").unwrap();
        assert!(ed.diff_is_open());
        assert_eq!(ed.current_buffer().path(), Some(file.as_path()));
        assert!(!ed.current_buffer().is_readonly());
        assert_eq!(ed.diff_columns().unwrap().right, "a.md");
        assert_eq!(
            copies(&ed).len(),
            1,
            "the one text made for the new view: {:?}",
            copies(&ed)
        );
        ed.execute("diff").unwrap();
        assert!(copies(&ed).is_empty());
        std::fs::remove_dir_all(&dir).ok();
        let (dir, file, _, mut ed) = in_a_view_of_two_versions("leave-git-diff");
        ed.execute("git-diff HEAD~1").unwrap();
        assert!(ed.diff_is_open(), "{}", ed.status());
        assert_eq!(ed.current_buffer().path(), Some(file.as_path()));
        assert_eq!(ed.diff_columns().unwrap().right, "a.md");
        assert_eq!(copies(&ed).len(), 1);
        ed.execute("git-show").unwrap();
        assert_eq!(ed.status(), say!("git.show", "HEAD"));
        assert_eq!(ed.current_buffer().path(), Some(file.as_path()));
        std::fs::remove_dir_all(&dir).ok();
        // Closing the file the view is of, from another window, closes the
        // view: no copy is left to be a tab.
        let dir = repo("leave-home");
        let file = dir.join("a.md");
        commit(&dir, &file, "one\n", T0, "first");
        let second = commit(&dir, &file, "one\ntwo\n", T0 + 60, "second");
        let other = dir.join("b.md");
        std::fs::write(&other, "other\n").unwrap();
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 120));
        ed.open_file(&other).unwrap();
        ed.open_file(&file).unwrap();
        ed.execute("vsplit").unwrap();
        ed.execute("history-changes").unwrap();
        stand_on(&mut ed, &second);
        ed.on_key(Key::Enter);
        assert!(ed.diff_is_open());
        assert!(ed.switch_pane());
        assert_eq!(
            ed.current_buffer().path(),
            Some(file.as_path()),
            "the other window shows the file"
        );
        ed.execute("buffer-close").unwrap();
        assert!(!ed.diff_is_open());
        assert!(copies(&ed).is_empty(), "{:?}", copies(&ed));
        assert_eq!(ed.buffers.len(), 1);
        assert_eq!(ed.current_buffer().path(), Some(other.as_path()));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Whichever way a copy came to stand in a window that is not the
    /// view's, the view is closed whole after the key that did it: the
    /// window turns to the file and no copy is left.
    #[test]
    fn a_copy_shown_in_another_window_ends_the_view() {
        let (dir, file, _, mut ed) = in_a_view_of_two_versions("astray");
        ed.show_in_split(0, None, "beside".to_string());
        ed.on_key(Key::Char('l'));
        assert!(!ed.diff_is_open());
        assert!(copies(&ed).is_empty(), "{:?}", copies(&ed));
        assert_eq!(ed.current_buffer().path(), Some(file.as_path()));
        let file_id = ed.current_buffer().id();
        assert!(
            ed.panes.values().all(|pane| pane.buffer == file_id),
            "the other window shows the file"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The copy a comparison with now made for its left column is closed
    /// by closing the view, as a view of two copies is.
    #[test]
    fn closing_the_copy_beside_the_file_closes_the_view() {
        let dir = repo("close-old");
        let file = dir.join("a.md");
        let first = commit(&dir, &file, "one\n", T0, "first");
        commit(&dir, &file, "one\ntwo\n", T0 + 60, "second");
        let mut ed = Editor::new();
        ed.set_history_clock(Some(T0 + 120));
        ed.open_file(&file).unwrap();
        ed.execute("history-diff").unwrap();
        stand_on(&mut ed, &first);
        ed.on_key(Key::Enter);
        assert!(ed.diff_is_open());
        ed.diff_cross();
        assert!(
            ed.current_buffer().is_readonly(),
            "the keys are in the copy on the left"
        );
        // The history asked from the copy is the file's.
        ed.execute("history").unwrap();
        assert_eq!(hashes(&ed).len(), 2, "{}", ed.status());
        ed.on_key(Key::Esc);
        ed.execute("buffer-close").unwrap();
        assert!(!ed.diff_is_open());
        assert!(copies(&ed).is_empty());
        assert_eq!(ed.current_buffer().path(), Some(file.as_path()));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// With the keys in a text the view made, the history is still the
    /// file's: the three commands list it, `Space '` brings the list back,
    /// and a list kept open over the view goes on previewing, opening and
    /// changing its reading.
    #[test]
    fn the_history_asked_from_inside_a_view_is_the_files() {
        let (dir, file, _, mut ed) = in_a_view_of_two_versions("inside");
        let all = crate::vcs::log_of(&file).unwrap();
        for command in ["history", "history-diff", "history-changes"] {
            ed.execute(command).unwrap();
            assert_eq!(hashes(&ed).len(), 3, "{command}: {}", ed.status());
            ed.on_key(Key::Esc);
            assert!(
                ed.diff_is_open(),
                "{command}: listing leaves the view as it was"
            );
        }
        ed.reopen_last_picker();
        assert_eq!(ed.history_mode(), HistoryMode::Changes);
        stand_on(&mut ed, &all[0].hash);
        assert!(ed.picker_preview_is_diff(), "{:?}", ed.picker_preview(20));
        // `A-Enter`: the view is replaced and the list stays.
        ed.on_key(Key::Alt('\n'));
        assert!(ed.picker().is_some(), "the list is kept");
        assert!(ed.diff_is_open());
        assert_eq!(
            ed.current_buffer().text(),
            "one\ntwo\nthree\n",
            "the newest commit is on the right"
        );
        assert_eq!(
            copies(&ed).len(),
            2,
            "the first view's copies went with it: {:?}",
            copies(&ed)
        );
        assert_eq!(
            ed.current_buffer().display_name(),
            format!("a.md @ {}", all[0].short)
        );
        // The list goes on reading its rows over the new view.
        stand_on(&mut ed, &all[1].hash);
        let (_, preview) = ed.picker_preview(20).unwrap();
        assert!(preview.iter().any(|l| l.contains("two")), "{preview:?}");
        assert!(ed.picker_preview_is_diff());
        ed.on_key(Key::Alt('p'));
        assert_eq!(ed.history_mode(), HistoryMode::Open);
        assert!(
            matches!(ed.picker().unwrap().chosen(), Some(Item::Commit(_, h)) if h == all[1].hash)
        );
        let (_, preview) = ed.picker_preview(20).unwrap();
        assert_eq!(preview, vec!["one".to_string(), "two".to_string()]);
        // Put back from over the view: into the file, the view closed.
        ed.on_key(Key::Alt('r'));
        assert!(!ed.diff_is_open());
        assert!(copies(&ed).is_empty());
        assert_eq!(ed.current_buffer().path(), Some(file.as_path()));
        assert_eq!(ed.current_buffer().text(), "one\ntwo\n");
        std::fs::remove_dir_all(&dir).ok();
    }
}
