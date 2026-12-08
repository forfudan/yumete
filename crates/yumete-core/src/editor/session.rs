//! Autosave, re-reading, the session, and crash recovery (#43 / #79 / #214).
//!
//! Four subjects that are one subject: what is on disk, and what is in the
//! editor, and how they are kept the same.

use super::*;

/// **那份「我在哪裏」的檔名**，放在數據目錄裏（全局一份）。
const PLACES_FILE: &str = "places.txt";
/// **What this reader chose for each table file** — delimiter, header, hidden
/// columns — one line a file: `path⇥delimiter⇥header⇥hidden`. In the data directory and never beside the data: these are ways
/// of looking at a file, not facts about it, and a project should not gain a
/// file because somebody looked.
const TABLES_FILE: &str = "tables.txt";

/// **The encoding the reader chose for each file**, one line a
/// file: `path⇥encoding⇥bytes`. Only choices, never what was detected: the
/// same bytes detect the same way every time. The size is how a file that
/// changed under the choice is told apart — converted to UTF-8 elsewhere, it
/// may still decode in the old encoding, and its size gives it away.
const ENCODINGS_FILE: &str = "encodings.txt";

/// **The `:` lines and the searches, kept from one session to the next**,
/// one a line: `:` or `/` and then what was typed. A line is added as it is
/// typed, so two yumetes open at once both keep theirs; the file is cut back
/// to the last [`super::HISTORY`] of each when it is read.
const HISTORY_FILE: &str = "history.txt";

/// **那份「我在哪些項目裏幹過活」**，同一個目錄，同一種形狀。
///
/// Warning: **為什麽不寫進會話檔自己的頭一行。** 一份數據一個地方固然好，可是有
/// 兩條理由：`restore_session` 把每一行都當
/// `路徑⇥行號` 讀，而一個真的以 `#` 開頭的路徑就會被讀成那一行的注解；而且改了
/// 會話檔的格式，舊版 yumete 讀新會話就要多一條「這一行是什麽」的判斷。這一份
/// 和 `places.txt` 形狀一模一樣（`路徑⇥次數`，新的在前），兩份一起讀、一起寫、
/// 一起封頂，是同一段代碼的兩個用法。
const PROJECTS_FILE: &str = "projects.txt";

/// **記多少個項目。** 比檔少一位數：一個人同時在手的項目是幾十個，不是幾千個。
const PROJECTS: usize = 100;

/// **記多少個檔**。vim 的 viminfo 出廠是一百；一千行純文本幾十
/// KB，一本長篇的全部章節加筆記都裝得下。
const PLACES: usize = 1000;

impl Editor {
    // ---- Crash recovery (Feature #79) --------------------------------------

    /// Whether a recovery copy is kept of each document.
    pub fn autosave(&self) -> bool {
        self.autosave
    }

    /// Set whether recovery copies are kept.
    pub fn set_autosave(&mut self, on: bool) {
        self.autosave = on;
    }

    /// How long until a recovery copy is due, if one is (#383).
    ///
    /// `None` means there is nothing a crash could take — autosave off, or
    /// every buffer's copy already holds what the buffer holds — and the event
    /// loop may then wait for a key with no timeout at all. `Some(d)` is how
    /// long the throttle still has to run; `Some(ZERO)` means now.
    ///
    /// **This is the throttle's trailing edge.** `autosave_tick` writes at
    /// most once every `SWAP_INTERVAL` — called only after a keystroke, the
    /// last few seconds of typing would only ever be written by the *next*
    /// key. Stop typing and that key never comes: the writer pauses to think,
    /// the machine dies, and the sentence they were looking at was never
    /// insured. 「Nothing is being typed, so there is nothing to insure」 is
    /// true of everything except the one window that matters.
    pub fn autosave_due_in(&self) -> Option<std::time::Duration> {
        if !self.autosave || !self.buffers.iter().any(|b| b.draft_is_stale()) {
            return None;
        }
        let Some(last) = self.last_swap else {
            return Some(std::time::Duration::ZERO);
        };
        Some(self.swap_interval().saturating_sub(last.elapsed()))
    }

    /// How long between rounds: [`SWAP_INTERVAL`], or
    /// [`SWAP_BACKLOG_INTERVAL`] while copies are still owed (#317).
    fn swap_interval(&self) -> std::time::Duration {
        if self.swap_backlog {
            SWAP_BACKLOG_INTERVAL
        } else {
            SWAP_INTERVAL
        }
    }

    /// Write a recovery copy for **every** buffer that has unsaved changes, and
    /// say how many landed.
    ///
    /// The path with no time to ask: a panic. `autosave_tick` is throttled and
    /// asks whether autosave is even on; this asks neither, because the next
    /// thing that happens is the process ending. Failures are counted rather
    /// than reported — there is nowhere left to report them to, and the ones
    /// that did land are what matters.
    pub fn rescue_drafts(&mut self) -> usize {
        self.name_scratch_drafts();
        let mut saved = 0;
        for buffer in &mut self.buffers {
            if buffer.is_modified() && buffer.write_swap().is_ok() {
                saved += 1;
            }
        }
        saved
    }

    /// One round of recovery copies: the buffer being typed into, then as many
    /// of the others as `SWAP_BUDGET` buys (#317).
    ///
    /// This runs **in the input thread**, between one keystroke and the next,
    /// so what it costs is what the writer feels. Writing every modified
    /// buffer every time, a hundred chapters left dirty by a whole-book
    /// `:replace` would be a hundred serialisations and two hundred fsyncs,
    /// 1.593 s, and then 1.367 s five seconds later, for ever — `is_modified`
    /// stays true after the copy is written, so the same hundred files would
    /// be rewritten on every round with nothing having changed in any of them.
    ///
    /// Two answers, and both are needed. `draft_is_stale` instead of
    /// `is_modified` means a buffer is copied once per edit rather than once
    /// per round, which alone empties the steady state. The budget is for the
    /// round that really does owe a hundred copies: the current buffer is
    /// never deferred — it holds the sentence being typed — and the rest take
    /// turns from `Self::swap_cursor`, one round to the next, until the
    /// backlog is gone. Rounds come every `SWAP_BACKLOG_INTERVAL` while it
    /// lasts, so a hundred chapters are all insured within a few seconds
    /// instead of the eight minutes one-per-`SWAP_INTERVAL` would take.
    pub fn autosave_tick(&mut self) {
        // Whatever door a save came in by, its version is kept by the next
        // tick at the latest.
        self.keep_saved_versions();
        if !self.autosave || self.buffers.is_empty() {
            return;
        }
        self.name_scratch_drafts();
        let now = std::time::Instant::now();
        if let Some(last) = self.last_swap {
            if now.duration_since(last) < self.swap_interval() {
                return;
            }
        }
        self.last_swap = Some(now);
        // **The session is written when the open files change**, not only on
        // a clean exit, so after a crash or a kill `-r` reopens this run's
        // files.
        let names: Vec<std::path::PathBuf> = self
            .buffers
            .iter()
            .filter_map(|b| b.path().map(std::path::Path::to_path_buf))
            .collect();
        if names != self.session_names {
            self.session_names = names;
            self.save_session();
        }
        let mut failed = None;
        if self.buffers[self.current].draft_is_stale() {
            if let Err(err) = self.buffers[self.current].write_swap() {
                failed = Some(format!(
                    "{}: {err}",
                    self.buffers[self.current].display_name()
                ));
            }
        }
        let count = self.buffers.len();
        let mut backlog = false;
        let mut wrote_another = false;
        // `from`, not `self.swap_cursor`: the cursor moves as we write, and
        // reading it each time round would make the scan skip.
        let from = self.swap_cursor;
        for step in 0..count {
            let i = (from + step) % count;
            if i == self.current || !self.buffers[i].draft_is_stale() {
                continue;
            }
            // At least one other buffer every round, whatever the clock says:
            // a budget that can refuse them all is a backlog that never
            // drains. The overrun is one buffer's worth, once.
            if wrote_another && now.elapsed() >= SWAP_BUDGET {
                self.swap_cursor = i;
                backlog = true;
                break;
            }
            if let Err(err) = self.buffers[i].write_swap() {
                failed = Some(format!("{}: {err}", self.buffers[i].display_name()));
            }
            wrote_another = true;
            self.swap_cursor = (i + 1) % count;
        }
        self.swap_backlog = backlog;

        // Said once, not on every tick: a directory that cannot be written to
        // will not start being writable, and a status line repeating itself is
        // one the writer stops reading. Silence would be worse — the manual
        // promises a copy is being kept.
        if let Some(what) = failed {
            if !self.swap_warned {
                self.swap_warned = true;
                self.status = say!("recover.no-draft-kept", what);
            }
        } else {
            self.swap_warned = false;
        }
    }

    // ---- Reading the file again (Feature #214) ----------------------------

    /// Re-read the file from disk, throwing away what is in the buffer.
    ///
    /// `force` is the `!`: without it a buffer with unsaved changes is refused,
    /// because re-reading over them is losing them and the writer has to be the
    /// one who says so.
    pub(super) fn reload(&mut self, force: bool) -> Result<(), EditorError> {
        if self.current_buffer().path().is_none() {
            return Err(EditorError::NoFileName);
        }
        if self.current_buffer().is_modified() && !force {
            return Err(EditorError::UnsavedChanges);
        }
        // Warning: **讀失敗了就不許說「重讀了」**。這一句要是無條件蓋在
        // `reread_now` 剛寫的那一則上，`:reload!` 一個不存在的檔，狀態欄就說「重讀
        // 了 ghost.md」而緩衝區還是原來那一份、還掛着 `[+]`；`reload.failed` 這一則
        // 也就**只有自動重讀那一路到得了**。而被告知「重讀了」的人會以為自己和磁碟同步了。
        if !self.reread_now() {
            return Ok(());
        }
        self.status = say!("buffer.re-read", self.current_buffer().display_name());
        Ok(())
    }

    /// `:reload-all`: [`Self::reload`] for every buffer that has a file.
    ///
    /// The same gate per file: one with unsaved changes is left as it is
    /// without `force`, and counted, so the status line says how many were
    /// kept and that `!` takes them too. A file that cannot be read is
    /// counted apart and named, and the others are still read.
    pub(super) fn reload_all(&mut self, force: bool) {
        let (mut read, mut kept) = (0usize, 0usize);
        let mut failed: Vec<String> = Vec::new();
        for i in 0..self.buffers.len() {
            if self.buffers[i].path().is_none() {
                continue;
            }
            if self.buffers[i].is_modified() && !force {
                kept += 1;
                continue;
            }
            if i == self.current {
                match self.reread_current() {
                    Ok(()) => read += 1,
                    Err(err) => failed.push(format!("{}: {err}", self.buffers[i].display_name())),
                }
                continue;
            }
            let buffer = &mut self.buffers[i];
            if let Err(err) = buffer.reread() {
                failed.push(format!("{}: {err}", buffer.display_name()));
                continue;
            }
            if self.modeline {
                buffer.read_modelines();
            }
            // The text the change bar compares with is asked again when the
            // file is next shown: what is on disk is what moved.
            let id = buffer.id();
            self.vcs_base.remove(&id);
            read += 1;
        }
        self.status = match failed.first() {
            Some(first) => say!(
                "reload.all-failed",
                read,
                kept,
                failed.len(),
                first.as_str()
            ),
            None if kept == 0 => say!("reload.all-done", read),
            None => say!("reload.all", read, kept),
        };
    }

    /// Take what is on disk, and put the editor back in step with it.
    ///
    /// Three caches answer questions *about the whole document* and every one
    /// of them is then about a document that is no longer here.
    ///
    /// Returns whether it worked — the caller may not say 「re-read」 over a
    /// failure (see [`Self::reload`]).
    fn reread_now(&mut self) -> bool {
        // A locked buffer is still re-readable: read-only is about **editing**
        // it, and taking a fresh copy of the file is the one thing a reader
        // does want.
        if let Err(err) = self.reread_current() {
            self.status = say!("reload.failed", err.to_string());
            return false;
        }
        true
    }

    /// All of [`Self::reread_now`] but the status line: the caller words the
    /// failure (`:reload-all` counts it among others).
    fn reread_current(&mut self) -> std::io::Result<()> {
        if let Err(err) = self.current_buffer_mut().reread() {
            // **Latched, or it says it every two seconds.** A file that was
            // moved or deleted out from under a `:reload-auto` session
            // answers `changed_underneath` yes for ever, and the failure
            // would stamp over whatever the reader is actually reading.
            self.reload_warned = true;
            return Err(err);
        }
        self.clamp_cursor();
        // A file read again may say something else in its modelines.
        if self.modeline {
            self.current_buffer_mut().read_modelines();
        }
        // The one list, not three caches: a re-read is
        // a new document, and `md_cache`, `fold_cache` and `key_index` all
        // described the old one. It also puts the warning latch back.
        self.forget_the_document();
        // 磁碟上那一份換了人——改動條記的是跟它比出來的，也得重問（#55）。
        self.refresh_vcs(true);
        self.refresh_blame(true);
        Ok(())
    }

    /// Notice a file that changed underneath, if `:reload-auto` (on) (Feature
    /// #214).
    ///
    /// Throttled the way [`Editor::autosave_tick`] is, so this is a clock check
    /// on most keys: `changed_underneath` costs a `stat` on the cheap path and
    /// a whole read on the expensive one, and a held-down `j` would pay it per
    /// row.
    /// **還有多久該看一眼磁碟**，`None` ＝ 没開自動重載。
    ///
    /// Warning: **磁碟這一眼不是另一條路，它就是又一個鬧鐘。** 循環要是對自動重載
    /// 開一條自己的路——`recv_timeout(兩秒)`，超時就 `continue`——那一下就**跳過
    /// 底下算所有鬧鐘最小值的那一段**，自動重載一開（它是出廠默認），別的鬧鐘全被
    /// 壓成兩秒一次：跟着光標那一問要三到五秒纔有答案。
    pub fn disk_due_in(&self) -> Option<std::time::Duration> {
        if !self.reload_auto {
            return None;
        }
        Some(match self.last_disk_check {
            Some(last) => DISK_INTERVAL.saturating_sub(last.elapsed()),
            None => std::time::Duration::ZERO,
        })
    }

    pub fn disk_tick(&mut self) {
        if !self.reload_auto {
            return;
        }
        let now = std::time::Instant::now();
        if let Some(last) = self.last_disk_check {
            if now.duration_since(last) < DISK_INTERVAL {
                return;
            }
        }
        self.last_disk_check = Some(now);
        if !self.current_buffer().changed_underneath() {
            // All is well again — so the next divergence is worth saying out
            // loud, even though this one has been said.
            self.reload_warned = false;
            return;
        }
        // Said once already about this file, and nothing has changed since:
        // the writer knows, and the status line is theirs to use.
        if self.reload_warned {
            return;
        }
        // **A dirty buffer is never re-read behind the writer's back.** The
        // whole point of the setting is convenience, and there is no
        // convenience worth an afternoon's typing: this is the one case where
        // it stops and asks.
        if self.current_buffer().is_modified() {
            self.reload_warned = true;
            self.status = say!("autoreload.both-changed");
            return;
        }
        self.reread_now();
        self.status = say!("autoreload.reread", self.current_buffer().display_name());
    }

    /// Say so, on opening a file, when a newer draft is waiting.
    ///
    /// The draft is *not* loaded on its own: silently showing text that is not
    /// what is on disk is how a writer ends up unsure which version they are
    /// reading. `:recover` 把那一問擺出來，收下還是丟掉在那三格裏。
    /// Where recovery copies are kept: every file's, and those of buffers
    /// with no file.
    ///
    /// Set by the front end, which is the only part that knows where the data
    /// directory is. Without it a file-less buffer keeps no copy at all, and a
    /// file's copy is written beside it.
    pub fn keep_drafts_in(&mut self, dir: PathBuf) {
        for buffer in &mut self.buffers {
            buffer.keep_copies_in(&dir);
        }
        self.drafts_dir = Some(dir);
    }

    /// **Whether recovery copies already on disk are looked for** — each
    /// file's, and the unnamed buffers', in the drafts directory.
    /// `--shot` turns it off: a picture is of the keys pressed, and a copy a
    /// crash left would put its question on the frame on one
    /// machine and not on another. `--private` leaves it on, as a run that
    /// forgets where it has been must still give back unsaved work.
    pub fn set_reading_drafts(&mut self, on: bool) {
        self.reads_drafts = on;
    }

    /// **哪一版**——前端告訴核心，`:version` 印它。
    pub fn knows_the_build(&mut self, version: &str) {
        self.build = version.to_string();
    }

    /// 這一份是哪一版（`:version` 和開場屏都印它）。
    pub fn build_name(&self) -> &str {
        &self.build
    }

    /// **這一次是空手打開的**——前端說的，因為只有它看得見命令行上有没有檔名。
    pub fn opened_with_nothing(&mut self) {
        self.opened_empty = true;
    }

    /// **開場屏底下那一句**（現在只有鍵位那一條）。
    pub fn says_at_the_start(&mut self, note: String) {
        self.start_note = note;
    }

    /// 那一句，空着就是没有。
    pub fn start_note(&self) -> &str {
        &self.start_note
    }

    /// **開場屏畫不畫。**
    ///
    /// Warning: **一有字就不畫了，不必誰去清它**——問的是「緩衝區還空着嗎」，所以
    /// 打第一個字它自己就没了。按 `j`
    /// 這種不改稿子的鍵它照舊在，同 vim。
    ///
    /// Warning: **改過一次就再也不回來**，同 vim：只在新開的時候畫。只問「現在空不
    /// 空」的話，打了字再全刪掉，那一屏又浮上來——而那時候人是在寫東西，不是剛
    /// 進來。nvim 量過（`--clean`，重畫一次再看）：**打一個字之後刪空不回來，
    /// undo 也不回來**。
    ///
    /// 兩個條件各問一件事，都留着：`char_count` 問「現在還空着嗎」，`revision`
    /// 問「有沒有動過」。後者蘊含前者（没動過的空緩衝自然還是空的），可是靠那層
    /// 推論不如直接寫——哪天有一條路改了文字而没撥 `revision`，這裏還擋得住。
    pub fn intro(&self) -> bool {
        self.opened_empty
            && self.current_buffer().path().is_none()
            && !self.current_buffer().is_preview()
            && self.current_buffer().char_count() == 0
            && self.current_buffer().revision() == 0
    }
    /// Keep no memory of where this editor has been (`[editor] remember =
    /// false`, `--private`): no line to go back to, no recent files or
    /// projects, no session — read or written. vim's `viminfo=`.
    pub fn set_remembering(&mut self, on: bool) {
        self.remembers = on;
        if !on {
            self.session_file = None;
            self.session_root = None;
        }
        self.read_the_history();
    }

    fn history_file(&self) -> Option<PathBuf> {
        self.where_data
            .as_ref()
            .filter(|_| self.remembers)
            .map(|d| d.join(HISTORY_FILE))
    }

    /// **The history the last sessions kept**, under what this one has
    /// typed already; the file is written again with no more than it keeps.
    fn read_the_history(&mut self) {
        let Some(file) = self.history_file() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&file) else {
            return;
        };
        let (mut commands, mut searches) = (Vec::new(), Vec::new());
        for line in text.lines() {
            match line.split_at_checked(1) {
                Some((":", rest)) => super::remember_line(&mut commands, rest),
                Some(("/", rest)) => super::remember_line(&mut searches, rest),
                _ => false,
            };
        }
        for line in std::mem::take(&mut self.command_history) {
            super::remember_line(&mut commands, &line);
        }
        for line in std::mem::take(&mut self.search_history) {
            super::remember_line(&mut searches, &line);
        }
        let mut kept = String::new();
        for line in &commands {
            kept.push_str(&format!(":{line}\n"));
        }
        for line in &searches {
            kept.push_str(&format!("/{line}\n"));
        }
        if kept != text {
            let _ = std::fs::write(&file, kept);
        }
        (self.command_history, self.search_history) = (commands, searches);
    }

    /// Add one line typed now to the kept history.
    pub(super) fn keep_in_the_history(&self, kind: char, line: &str) {
        let Some(file) = self.history_file() else {
            return;
        };
        use std::io::Write as _;
        if let Ok(mut out) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
        {
            let _ = writeln!(out, "{kind}{line}");
        }
    }

    /// **A file of the editor's own in the data directory**, or `None` when
    /// there is none or this session keeps nothing (`--private`).
    pub fn kept_file(&self, name: &str) -> Option<PathBuf> {
        self.where_data
            .as_ref()
            .filter(|_| self.remembers)
            .map(|d| d.join(name))
    }

    pub fn knows_its_paths(&mut self, config: PathBuf, data: PathBuf) {
        self.where_config = Some(config);
        self.where_data = Some(data);
    }

    // ---- The session (Feature #43) ----------------------------------------

    /// Where to remember which files are open (`<data>/sessions/<key>.txt`).
    ///
    /// Kept in the data directory rather than in the project, because a
    /// session is a fact about *you* and this afternoon, not about the book —
    /// and because an editor should not leave a file in every directory it is
    /// ever run in.
    pub fn keep_session_in(&mut self, dir: PathBuf, project: &Path) {
        if !self.remembers {
            return;
        }
        let mut hasher = DefaultHasher::new();
        project.hash(&mut hasher);
        let key = format!("{:016x}", hasher.finish());
        self.session_file = Some(dir.join(format!("{key}.txt")));
        // 名字是哈希，所以根本身也要記下來——見 `PROJECTS_FILE`。
        self.session_root = Some(project.to_path_buf());
    }

    /// **那份「我在哪裏」在哪**（`places.txt`），没有數據目錄就是没有。
    fn tables_file(&self) -> Option<PathBuf> {
        self.where_data
            .as_ref()
            .filter(|_| self.remembers)
            .map(|d| d.join(TABLES_FILE))
    }

    fn encodings_file(&self) -> Option<PathBuf> {
        self.where_data
            .as_ref()
            .filter(|_| self.remembers)
            .map(|d| d.join(ENCODINGS_FILE))
    }

    /// The encoding chosen for `path`, with the size the file had then.
    pub(super) fn remembered_encoding(
        &self,
        path: &Path,
    ) -> Option<(&'static crate::encoding::Encoding, u64)> {
        let text = std::fs::read_to_string(self.encodings_file()?).ok()?;
        let want = encoding_key(path);
        let line = text
            .lines()
            .find(|line| line.split('\t').next() == Some(&*want))?;
        let mut parts = line.split('\t').skip(1);
        let encoding = crate::encoding::by_name(parts.next()?)?;
        let bytes = parts.next()?.trim().parse().ok()?;
        Some((encoding, bytes))
    }

    /// Keep `encoding` for `path`, at the size it has now; `None` forgets it.
    pub(super) fn remember_encoding(
        &self,
        path: &Path,
        encoding: Option<&'static crate::encoding::Encoding>,
    ) {
        let Some(file) = self.encodings_file() else {
            return;
        };
        let want = encoding_key(path);
        let mut out: Vec<String> = Vec::new();
        let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if let Some(encoding) = encoding.filter(|e| *e != crate::encoding::UTF_8) {
            out.push(format!(
                "{want}\t{}\t{bytes}",
                crate::encoding::name(encoding)
            ));
        }
        if let Ok(text) = std::fs::read_to_string(&file) {
            out.extend(
                text.lines()
                    .filter(|line| {
                        line.split('\t').next() != Some(&*want) && !line.trim().is_empty()
                    })
                    .map(str::to_string),
            );
        }
        if out.is_empty() && !file.exists() {
            return;
        }
        out.truncate(PLACES);
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&file, out.join("\n") + "\n");
    }

    /// A save keeps what is remembered of the file's encoding true: the
    /// size the file has now, or nothing once it is saved as UTF-8.
    pub(super) fn encoding_saved(&mut self) {
        let Some(path) = self.current_buffer().path().map(Path::to_path_buf) else {
            return;
        };
        if self.remembered_encoding(&path).is_some() {
            let encoding = self.current_buffer().encoding();
            self.remember_encoding(&path, Some(encoding));
        }
    }

    /// What was chosen for this file last time, if anything was.
    pub(super) fn table_choice_for(&self, path: &Path) -> TableChoice {
        let Some(file) = self.tables_file() else {
            return TableChoice::default();
        };
        let Ok(text) = std::fs::read_to_string(file) else {
            return TableChoice::default();
        };
        let want = path.to_string_lossy();
        text.lines()
            .find(|line| line.split('\t').next() == Some(&*want))
            .map(TableChoice::parse)
            .unwrap_or_default()
    }

    /// Keep this file's choices; the line it had is replaced.
    pub(super) fn remember_table_choice(&self, path: &Path, choice: &TableChoice) {
        let Some(file) = self.tables_file() else {
            return;
        };
        let want = path.to_string_lossy().into_owned();
        let mut out: Vec<String> = Vec::new();
        if !choice.is_default() {
            out.push(format!("{want}\t{}", choice.spelt()));
        }
        if let Ok(text) = std::fs::read_to_string(&file) {
            out.extend(
                text.lines()
                    .filter(|line| {
                        line.split('\t').next() != Some(&*want) && !line.trim().is_empty()
                    })
                    .map(str::to_string),
            );
        }
        out.truncate(PLACES);
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&file, out.join("\n") + "\n");
    }

    fn places_file(&self) -> Option<PathBuf> {
        self.where_data
            .as_ref()
            .filter(|_| self.remembers)
            .map(|d| d.join(PLACES_FILE))
    }

    /// **What is remembered about a file goes with it when it is renamed**
    /// (`:file-rename`): its line in `places.txt` — which is also the
    /// recent-files list — and the table and encoding chosen for it. Each
    /// line keyed by the old path is rekeyed in place, keeping its rank; a
    /// line the new path already had (a file replaced by `:file-rename!`)
    /// gives way. The session needs nothing: it is written from the open
    /// buffers' paths.
    pub(super) fn carry_remembered(&self, from: &Path, to: &Path) {
        let (from, to) = (from.to_string_lossy(), to.to_string_lossy());
        for file in [
            self.places_file(),
            self.tables_file(),
            self.encodings_file(),
        ]
        .into_iter()
        .flatten()
        {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let key = |line: &str| line.split('\t').next().unwrap_or_default().to_string();
            if !text.lines().any(|line| key(line) == from) {
                continue;
            }
            let out: Vec<String> = text
                .lines()
                .filter(|line| key(line) != to)
                .map(|line| {
                    match line
                        .strip_prefix(&*from)
                        .filter(|rest| rest.starts_with('\t'))
                    {
                        Some(rest) => format!("{to}{rest}"),
                        None => line.to_string(),
                    }
                })
                .collect();
            let _ = std::fs::write(&file, out.join("\n") + "\n");
        }
    }

    /// **這個檔上次停在第幾行**，不知道就是不知道。
    ///
    /// Warning: **和會話是兩件事。** 會話按工作路徑分檔，答的是「上次開着哪幾個」；
    /// 這一份是全局一份，答的是「不管從哪裏打開，這個檔我上次停在哪」——`ye 某個檔`
    /// 要的是後者：打開檔就跳到上次光標處。
    fn where_i_was(&self, path: &Path) -> Option<usize> {
        let text = std::fs::read_to_string(self.places_file()?).ok()?;
        let want = path.to_string_lossy();
        text.lines()
            .filter_map(|line| line.split_once('\t'))
            .find(|(p, _)| *p == want)
            .and_then(|(_, n)| n.parse().ok())
    }

    /// **記下「我在這個檔的第幾行」**，最近用的排在前面。
    ///
    /// Warning: **一千個封頂，滿了把最舊的撈掉**。純文本一行一個，
    /// 一千行幾十 KB——一本長篇的全部章節都裝得下，而一個人一輩子也開不了幾萬個檔。
    fn remember_where_i_was(&self, fresh: &[(String, usize)]) {
        let Some(file) = self.places_file() else {
            return;
        };
        let mut out: Vec<String> = fresh
            .iter()
            .map(|(path, line)| format!("{path}\t{line}"))
            .collect();
        // 舊的接在後面，剛寫過的那幾個不要重複。
        if let Ok(text) = std::fs::read_to_string(&file) {
            for line in text.lines() {
                let Some((path, _)) = line.split_once('\t') else {
                    continue;
                };
                if fresh.iter().any(|(p, _)| p == path) {
                    continue;
                }
                out.push(line.to_string());
            }
        }
        out.truncate(PLACES);
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&file, out.join("\n") + "\n");
    }

    /// **The files this editor has opened, newest first**.
    ///
    /// `places.txt` is an MRU list — it is written on the way out of every
    /// session so that `ye 某個檔` can go back to the line you left. This is
    /// that list, which is why 「最近開過的檔」 needs no storage of its own.
    ///
    /// `under` keeps only what lives inside that directory: one list for this
    /// project or directory, another for every file. A file that has
    /// since been moved or deleted is left out: a list of things you cannot
    /// open is not a list.
    pub fn recent_files(&self, under: Option<&Path>) -> Vec<PathBuf> {
        let Some(file) = self.places_file() else {
            return Vec::new();
        };
        let Ok(text) = std::fs::read_to_string(file) else {
            return Vec::new();
        };
        text.lines()
            .filter_map(|line| line.split_once('\t').map(|(p, _)| PathBuf::from(p)))
            .filter(|path| under.is_none_or(|root| path.starts_with(root)))
            .filter(|path| path.is_file())
            .collect()
    }

    /// **那個項目的會話裏開着哪幾個檔** — what the project picker previews.
    ///
    /// The same hash `keep_session_in` computes, so the two cannot disagree
    /// about which file belongs to which root.
    pub fn session_files_of(&self, project: &Path) -> Vec<PathBuf> {
        let Some(dir) = self.session_file.as_ref().and_then(|f| f.parent()) else {
            return Vec::new();
        };
        let mut hasher = DefaultHasher::new();
        project.hash(&mut hasher);
        let key = format!("{:016x}", hasher.finish());
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{key}.txt"))) else {
            return Vec::new();
        };
        text.lines()
            .map(|line| PathBuf::from(line.split_once('\t').map_or(line, |(p, _)| p)))
            .collect()
    }

    /// **幹過活的那些項目，最近的在前**。
    ///
    /// 會話檔是按項目根的**哈希**命名的（`0a91fa3b….txt`），所以單看那個目錄
    /// 反推不出項目叫什麽——這一份補的就是那個名字。不存在了的目錄不列：列出
    /// 一個去不了的地方不算一條記錄。
    pub fn recent_projects(&self) -> Vec<PathBuf> {
        let Some(dir) = self.where_data.as_ref().filter(|_| self.remembers) else {
            return Vec::new();
        };
        let Ok(text) = std::fs::read_to_string(dir.join(PROJECTS_FILE)) else {
            return Vec::new();
        };
        text.lines()
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .collect()
    }

    /// 記下「這一趟是在哪個項目裏」，最近的排在前面。
    fn remember_this_project(&self) {
        let (Some(dir), Some(here)) = (
            self.where_data.as_ref().filter(|_| self.remembers),
            self.session_root.as_ref(),
        ) else {
            return;
        };
        let here = here.display().to_string();
        let mut out = vec![here.clone()];
        let file = dir.join(PROJECTS_FILE);
        if let Ok(text) = std::fs::read_to_string(&file) {
            out.extend(text.lines().filter(|l| **l != here).map(str::to_string));
        }
        out.truncate(PROJECTS);
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(&file, out.join("\n") + "\n");
    }

    /// **開檔之後回到上次那一行。** 不知道就不動。
    pub(super) fn go_back_to_where_i_was(&mut self, path: &Path) {
        if let Some(line) = self.where_i_was(path) {
            self.move_to_line(line);
            self.buffers[self.current].save_cursor(self.sel.head());
        }
    }

    /// **`ye 檔:12:5` and `ye +12 檔`** (#1121): the cursor on line `line` of
    /// the file just opened, at character `column` of that line — both
    /// counted from 1, as `ye --grep`, grep and compilers print them. With no
    /// column it is the line's first non-blank, where `:12` puts it; a
    /// column past the line's end is its last character.
    ///
    /// Called after the open, so it is said over the line the file was left
    /// on: the place named on the command line is the one asked for.
    pub fn open_at(&mut self, line: usize, column: Option<usize>) {
        self.move_to_line(line);
        if let Some(column) = column {
            let rope = self.current_buffer().rope();
            let start = rope.line_to_char(rope.char_to_line(self.sel.head()));
            let last = motion::line_end(rope, start).saturating_sub(1).max(start);
            let at = (start + column.saturating_sub(1)).min(last);
            // A column that falls inside a cluster (an emoji family's
            // joiner) is the cluster: the cursor never stands inside one.
            // Read from a short run before it, not from the line's start.
            let from = at.saturating_sub(64).max(start);
            let whole = match at < rope.len_chars() {
                true => {
                    let run: String = rope.slice(from..=at).chars().collect();
                    let inside = yumete_cjk::grapheme::prev_grapheme_boundary(&run, run.len());
                    from + run[..inside].chars().count()
                }
                false => at,
            };
            self.move_head(whole);
        }
        self.buffers[self.current].save_cursor(self.sel.head());
        self.centre_here();
    }

    /// Write down which files are open.
    ///
    /// One path per line. A plain list rather than a format, because the only
    /// thing that reads it is the next hour of this editor, and a person
    /// looking at it should be able to see what it says.
    ///
    /// **Paths only, not lines**: every line number is in `places.txt`,
    /// written by the same call a moment earlier, and two files must not say
    /// the same thing. The line is `places.txt`'s, which `open_file` already
    /// goes back to.
    pub fn save_session(&mut self) {
        let here = self.sel.head();
        self.buffers[self.current].save_cursor(here);
        // **「我在哪裏」先記，它不靠會話**。
        //
        // Warning: **這一句要排在底下那道閘前面**，不然没有會話檔的時候——`:w` 之後
        // 直接 `:q`、或者 `[editor] session` 關着——它一次都不寫。會話答的是「這個工作路徑上次開着哪幾個」，這一份答的是
        // 「這個檔我上次停在哪」，兩件事不該綁在一起。
        let places: Vec<(String, usize)> = self
            .buffers
            .iter()
            .filter_map(|buffer| {
                let path = buffer.path()?;
                let rope = buffer.rope();
                let line = rope.char_to_line(buffer.saved_cursor().min(rope.len_chars()));
                Some((path.display().to_string(), line + 1))
            })
            .collect();
        if !places.is_empty() {
            self.remember_where_i_was(&places);
            self.remember_this_project();
        }
        let Some(file) = self.session_file.clone() else {
            return;
        };
        // The file you are in first, then the rest in order — and **capped**.
        // `:replace` opens every file it changes, so a rename across a book
        // leaves 120 buffers open, and a session that remembered all of them
        // would reopen 120 files tomorrow morning.
        //
        // With the keys in a copy a side-by-side view made, the file you
        // are in is the one the copy is a version of.
        let current = self
            .buffer_with(self.diff_stand_in(self.buffers[self.current].id()))
            .unwrap_or(self.current);
        let order =
            std::iter::once(current).chain((0..self.buffers.len()).filter(|&i| i != current));
        let mut out = String::new();
        for i in order.take(SESSION_FILES) {
            let buffer = &self.buffers[i];
            let Some(path) = buffer.path() else { continue };
            out.push_str(&format!("{}\n", path.display()));
        }
        // **The preview tabs**, by the document each shows and whether it
        // is locked to it or follows: the page is made again when one is
        // shown.
        for buffer in &self.buffers {
            if let (Some(kind), Some(main)) = (buffer.preview_kind(), buffer.preview_main()) {
                let how = match buffer.preview_locked() {
                    true => "locked",
                    false => "following",
                };
                out.push_str(&format!(
                    "preview\t{}\t{how}\t{}\n",
                    kind.name(),
                    main.display()
                ));
            }
        }
        // **No file open, so the last session stays**: a run that only typed
        // into a scratch buffer and left with `:q!` must not delete it, or the
        // next `ye -r` has nothing to bring back. persistence.nvim
        // does the same with `need = 1`: fewer file buffers than that, and it
        // does not save.
        if out.is_empty() {
            return;
        }
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&file, out);
        // The windows likewise: written with the files, gone when there is
        // one window and no sidebar.
        let windows = Self::windows_file(&file);
        match self.windows_to_keep() {
            lines if lines.is_empty() => {
                let _ = std::fs::remove_file(&windows);
            }
            lines => {
                let _ = std::fs::write(&windows, lines.join("\n") + "\n");
            }
        }
        // The folds likewise, gone when there are none.
        let folds = Self::folds_file(&file);
        match self.folds_to_keep() {
            lines if lines.is_empty() => {
                let _ = std::fs::remove_file(&folds);
            }
            lines => {
                let _ = std::fs::write(&folds, lines.join("\n") + "\n");
            }
        }
        // The view goes with the files it was kept for: written when they
        // are, gone when nothing differs from the config.
        let view = Self::view_file(&file);
        match &self.session_view {
            None => {}
            Some(lines) if lines.is_empty() => {
                let _ = std::fs::remove_file(&view);
            }
            Some(lines) => {
                let _ = std::fs::write(&view, lines.join("\n") + "\n");
            }
        }
    }

    /// **The windows this session keeps**: the tree, each
    /// window's file and place, which region has the keys, and which
    /// sidebars are open. Nothing to keep — one window, no sidebar — is an
    /// empty list.
    ///
    /// One line a node, first half first: `below` or `beside` for a split
    /// (`beside⇥rtl` for one laid out from the right; a session without it
    /// reads its splits left to right), with `⇥a⇥b` after it — the weights
    /// of its two halves — when its row was sized by hand (a split without
    /// them is one of a row shared equally), then its
    /// two halves; `window⇥path⇥cursor⇥anchor` for a window, the
    /// path empty for a buffer with no file, and `⇥preview` after it for a
    /// window showing the preview of that file. Then `keys⇥n` (the n-th
    /// window) or `keys⇥left`/`keys⇥right`, and `sidebar⇥panel` for each
    /// sidebar open.
    pub(super) fn windows_to_keep(&self) -> Vec<String> {
        use crate::sidebar::Side;
        use crate::window::{Split, Step};
        let sidebars: Vec<_> = Side::BOTH
            .into_iter()
            .filter_map(|side| self.panel(side))
            .collect();
        let windows = &self.windows;
        if windows.len() < 2 && sidebars.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut shares = windows.shares().into_iter();
        for step in windows.steps() {
            match step {
                Step::Split(how, rtl) => {
                    let mut line = match (how, rtl) {
                        (Split::Below, _) => "below".to_string(),
                        (Split::Beside, false) => "beside".to_string(),
                        (Split::Beside, true) => "beside\trtl".to_string(),
                    };
                    if let Some((first, second)) = shares.next().flatten() {
                        line.push_str(&format!("\t{first}\t{second}"));
                    }
                    out.push(line);
                }
                Step::Window(id) => {
                    let (buffer, cursor, anchor) = match id == self.live {
                        true => (
                            Some(self.current_buffer()),
                            self.sel.head(),
                            self.sel.anchor(),
                        ),
                        false => match self.panes.get(&id) {
                            Some(pane) => (
                                self.buffer_with(pane.buffer).map(|i| &self.buffers[i]),
                                pane.cursor,
                                pane.anchor,
                            ),
                            None => (None, 0, 0),
                        },
                    };
                    match buffer.and_then(|b| Some((b.preview_kind()?, b.preview_main()?))) {
                        Some((kind, main)) => out.push(format!(
                            "window\t{}\t0\t0\tpreview:{}",
                            main.display(),
                            kind.name()
                        )),
                        None => {
                            let path = buffer
                                .and_then(|b| b.path())
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();
                            out.push(format!("window\t{path}\t{cursor}\t{anchor}"));
                        }
                    }
                }
            }
        }
        match self.panel_focus() {
            Some(Side::Left) => out.push("keys\tleft".to_string()),
            Some(Side::Right) => out.push("keys\tright".to_string()),
            None => out.push(format!(
                "keys\t{}",
                windows.index_of(self.live).unwrap_or(0)
            )),
        }
        for panel in sidebars {
            out.push(format!(
                "sidebar\t{}",
                crate::sidebar::Panel::from(panel.view()).key()
            ));
        }
        out
    }

    /// **The folds this session keeps**, each
    /// window's in each file, the window by its place in the tree:
    /// `manual⇥n⇥path⇥first⇥last⇥closed` for a fold made with `zf` (lines
    /// from 0), `heading⇥n⇥path⇥nth⇥text` for a closed heading fold (found
    /// again by its text), `off⇥n⇥path` for folds switched off with `zn`.
    fn folds_to_keep(&self) -> Vec<String> {
        let windows = self.windows.leaves();
        let mut out = Vec::new();
        for buffer in &self.buffers {
            let Some(path) = buffer.path() else { continue };
            let path = path.display().to_string();
            let rope = buffer.rope();
            let len = rope.len_chars();
            for (n, id) in windows.iter().enumerate() {
                let Some(set) = buffer.folds(*id) else {
                    continue;
                };
                for fold in &set.manual {
                    let (first, last) = (
                        rope.char_to_line(fold.from.min(len)),
                        rope.char_to_line(fold.to.min(len)),
                    );
                    out.push(format!(
                        "manual\t{n}\t{path}\t{first}\t{last}\t{}",
                        u8::from(fold.closed)
                    ));
                }
                // A closed heading by its text and which of the headings
                // with that text it is, so the file can change in between.
                for (at, text) in &set.closed_headings {
                    let line = rope.char_to_line((*at).min(len));
                    let nth = (0..line)
                        .filter(|&l| rope.line(l).to_string().trim_end() == text)
                        .count();
                    out.push(format!("heading\t{n}\t{path}\t{nth}\t{text}"));
                }
                if set.disabled {
                    out.push(format!("off\t{n}\t{path}"));
                }
            }
        }
        out
    }

    /// Where the folds of the session in `file` are kept: beside it.
    fn folds_file(file: &Path) -> PathBuf {
        file.with_extension("folds.txt")
    }

    /// **The folds as the session left them**, once its windows are laid
    /// out. A fold whose lines are not in the file any more is dropped, and
    /// a heading fold whose heading is gone finds nothing to close.
    fn restore_folds(&mut self) {
        let Some(file) = self.session_file.clone() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(Self::folds_file(&file)) else {
            return;
        };
        let windows = self.windows.leaves();
        let restored = std::mem::take(&mut self.windows_restored);
        for line in text.lines() {
            let fields: Vec<&str> = line.splitn(6, '\t').collect();
            let (Some(&kind), Some(n), Some(&path)) = (
                fields.first(),
                fields.get(1).and_then(|n| n.parse::<usize>().ok()),
                fields.get(2),
            ) else {
                continue;
            };
            let window = match restored.is_empty() {
                true => windows.get(n).copied(),
                false => restored
                    .iter()
                    .find(|(nth, _)| *nth == n)
                    .map(|(_, id)| *id),
            };
            let Some(window) = window else { continue };
            let Some(index) = self
                .buffers
                .iter()
                .position(|b| b.path().is_some_and(|p| p.display().to_string() == path))
            else {
                continue;
            };
            let buffer = &mut self.buffers[index];
            match (kind, &fields[3..]) {
                ("manual", [first, last, closed]) => {
                    let (Ok(first), Ok(last)) = (first.parse::<usize>(), last.parse::<usize>())
                    else {
                        continue;
                    };
                    let rope = buffer.rope();
                    if first > last || last >= rope.len_lines() {
                        continue;
                    }
                    let from = rope.line_to_char(first);
                    let to = rope.line_to_char(last) + crate::zong::line_chars(rope, last).len();
                    let set = buffer.folds_mut(window);
                    let id = set.add(from, to);
                    if let Some(fold) = set.manual.iter_mut().find(|f| f.id == id) {
                        fold.closed = *closed == "1";
                    }
                }
                ("heading", [nth, text]) => {
                    let Ok(nth) = nth.parse::<usize>() else {
                        continue;
                    };
                    let rope = buffer.rope();
                    let Some(line) = (0..rope.len_lines())
                        .filter(|&l| rope.line(l).to_string().trim_end() == *text)
                        .nth(nth)
                    else {
                        continue;
                    };
                    let place = super::folds::heading_place(rope, line);
                    let set = buffer.folds_mut(window);
                    if !set.closed_headings.contains(&place) {
                        set.closed_headings.push(place);
                    }
                }
                ("off", []) => buffer.folds_mut(window).disabled = true,
                _ => {}
            }
        }
        self.fold_generation += 1;
    }

    /// Where the windows of the session in `file` are kept: beside it.
    fn windows_file(file: &Path) -> PathBuf {
        file.with_extension("windows.txt")
    }

    /// **Lay the windows out as the session left them**, after
    /// [`Self::restore_session`] has opened its files — only on the way in,
    /// with no file named, so `:resume` adds files and leaves the windows.
    ///
    /// A window whose file is gone, or that showed a buffer with no file, is
    /// not rebuilt; its half goes to the other. A file a window showed that
    /// was not among the session's files is opened for it.
    pub fn restore_windows(&mut self) {
        self.restore_window_layout();
        self.restore_folds();
    }

    /// **Each window rebuilt without the keys reads its file as opening it
    /// would** — a `.csv` as its grid — and is drawn so before the keys
    /// ever reach it: the keys visit it and come back, and the order the
    /// windows were last in is left as it was.
    fn ask_every_window_its_grid(&mut self) {
        let home = self.live;
        let history = self.window_history.clone();
        let unasked: Vec<_> = self
            .panes
            .iter()
            .filter(|(_, pane)| matches!(pane.table, super::PaneTable::Unasked))
            .map(|(&id, _)| id)
            .collect();
        for window in unasked {
            if self.switch_to(window) {
                self.switch_to(home);
            }
        }
        self.window_history = history;
    }

    fn restore_window_layout(&mut self) {
        let Some(file) = self.session_file.clone() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(Self::windows_file(&file)) else {
            return;
        };
        if self.windows.len() > 1 {
            return;
        }
        let mut lines = text.lines();
        let Some(shape) = Shape::read(&mut lines) else {
            return;
        };
        let mut keys = None;
        let mut sidebars = Vec::new();
        for line in lines {
            match line.split_once('\t') {
                Some(("keys", at)) => keys = Some(at.to_string()),
                Some(("sidebar", name)) => sidebars.extend(crate::sidebar::Panel::parse(name)),
                _ => {}
            }
        }
        // Which window had the keys, and each one's place, marked before
        // the tree is pruned.
        let mut shape = shape;
        let n = keys
            .as_deref()
            .and_then(|k| k.parse::<usize>().ok())
            .unwrap_or(usize::MAX);
        shape.mark(n, &mut 0);
        // Every file a window showed, open, and every preview it showed;
        // the windows on nothing dropped.
        let mut found = std::collections::HashMap::new();
        for (path, preview) in shape.paths() {
            let index = match preview {
                true if path.is_file() => {
                    let id = self.add_preview_tab(path.clone());
                    self.buffer_with(id)
                }
                true => None,
                false => match self
                    .buffers
                    .iter()
                    .position(|b| b.path() == Some(path.as_path()))
                {
                    Some(i) => Some(i),
                    None if path.is_file() => self.open_file(&path).ok().map(|_| self.current),
                    None => None,
                },
            };
            if let Some(i) = index {
                found.insert((path, preview), self.buffers[i].id());
            }
        }
        if let Some(shape) =
            shape.prune(&|leaf| found.contains_key(&(leaf.path.clone(), leaf.preview)))
        {
            let mut placed = Vec::new();
            let mut shares = Vec::new();
            self.grow(self.live, shape, &mut placed, &mut shares);
            // The sizes, when the tree grown is the one they were kept for.
            self.windows.set_shares(&shares);
            let mut keys_in = None;
            // The kept folds name a window by its place in the tree as it
            // was saved; one dropped above shifts the others.
            self.windows_restored = placed.iter().map(|(id, leaf)| (leaf.nth, *id)).collect();
            for (id, leaf) in placed {
                let Some(index) = found
                    .get(&(leaf.path.clone(), leaf.preview))
                    .and_then(|&b| self.buffer_with(b))
                else {
                    continue;
                };
                let len = self.buffers[index].rope().len_chars();
                if leaf.keys {
                    keys_in = Some(id);
                }
                if id == self.live {
                    self.show_buffer(index);
                    self.sel.set_head(leaf.cursor.min(len));
                    self.sel.set_anchor(leaf.anchor.min(len));
                    self.refresh_goal_column();
                    continue;
                }
                let buffer = &self.buffers[index];
                self.panes.insert(
                    id,
                    Pane {
                        buffer: buffer.id(),
                        cursor: leaf.cursor.min(len),
                        anchor: leaf.anchor.min(len),
                        goal_column: None,
                        goal_slot: None,
                        extend: false,
                        highlight: None,
                        caption: buffer.display_name(),
                        jumps: Vec::new(),
                        jump_at: 0,
                        seen: vec![buffer.id()],
                        preview: false,
                        half_page: None,
                        table: super::PaneTable::Unasked,
                    },
                );
            }
            self.ask_every_window_its_grid();
            if let Some(id) = keys_in {
                self.switch_to(id);
            }
        }
        for panel in sidebars {
            if let Some(view) = Editor::view_of(panel) {
                self.open_panel_without_the_keys(self.side_of(panel), view);
            }
        }
        match keys.as_deref() {
            Some("left") => {
                self.go_to_region(super::sidebar::Region::Side(crate::sidebar::Side::Left))
            }
            Some("right") => {
                self.go_to_region(super::sidebar::Region::Side(crate::sidebar::Side::Right))
            }
            _ => {}
        }
        self.status = String::new();
    }

    /// Split `at` along `shape`, first halves keeping `at`, and hand back
    /// each window with what it is to show, and the weights each split
    /// made was kept with, in the order the splits were made.
    fn grow(
        &mut self,
        at: crate::window::WindowId,
        shape: Shape,
        out: &mut Vec<(crate::window::WindowId, Leaf)>,
        shares: &mut Vec<Option<(u32, u32)>>,
    ) {
        match shape {
            Shape::Split(how, rtl, weights, first, second) => {
                match self.windows.split_on(at, how, false, rtl) {
                    Some(fresh) => {
                        shares.push(weights);
                        self.grow(at, *first, out, shares);
                        self.grow(fresh, *second, out, shares);
                    }
                    None => self.grow(at, *first, out, shares),
                }
            }
            Shape::Leaf(leaf) => out.push((at, leaf)),
        }
    }

    /// **The view this session keeps**: the `:` commands, without
    /// the colon, that set the layout, the `:view-*` settings and the theme
    /// where they differ from the config. The front end works them out, since
    /// the theme is its; written by the next [`Self::save_session`].
    pub fn keep_view(&mut self, lines: Vec<String>) {
        self.session_view = Some(lines);
    }

    /// Where the view of the session in `file` is kept: beside it.
    fn view_file(file: &Path) -> PathBuf {
        file.with_extension("view.txt")
    }

    /// Run the kept view's commands. The theme ones each leave a request, and
    /// the front end answers one request, so they are folded into one:
    /// `:theme` gives the name and `:theme-mode` the mood.
    fn replay_view(&mut self, text: &str) {
        let mut theme: (Option<String>, Option<crate::command::Mood>) = (None, None);
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            self.execute_quietly(&format!(":{line}"));
            if let Some((name, mood)) = self.theme_request.take() {
                theme = (name.or(theme.0), mood.or(theme.1));
            }
        }
        if theme.0.is_some() || theme.1.is_some() {
            self.theme_request = Some(theme);
        }
        self.theme_replayed = self.theme_request.is_some() || self.fill_request.is_some();
    }

    /// Open again what was open last time, each at the line it was left on.
    ///
    /// Only when the editor was started with **no file named**: someone who
    /// said which file they wanted gets that file. Returns how many were
    /// opened, so the front end can say so — restoring five chapters silently
    /// would leave a person wondering what they were looking at.
    pub fn restore_session(&mut self) -> usize {
        let Some(file) = self.session_file.clone() else {
            return 0;
        };
        let Ok(text) = std::fs::read_to_string(&file) else {
            return 0;
        };
        // The view first, as the command line's settings go before its files:
        // a file may turn the page, and a layout set after it would be
        // refused. Only when a file will come back, so a session with nothing
        // left to open does not change how the page looks.
        let any = session_paths(&text).any(|path| path.is_file());
        if any {
            if let Ok(view) = std::fs::read_to_string(Self::view_file(&file)) {
                self.replay_view(&view);
            }
        }
        let mut opened = 0usize;
        let mut first = None;
        for path in session_paths(&text) {
            // A file that has since been moved or deleted is simply not opened:
            // the session is a convenience, and a convenience does not get to
            // put an error on the screen every morning.
            if !path.is_file() || self.open_file(&path).is_err() {
                continue;
            }
            first.get_or_insert(self.current);
            opened += 1;
        }
        // The preview tabs after the files, so the empty buffer the editor
        // starts with is the first file's to take.
        for line in text
            .lines()
            .filter_map(|line| line.strip_prefix("preview\t"))
        {
            let mut parts = line.splitn(3, '\t');
            let (Some(kind), Some(how), Some(main)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let main = PathBuf::from(main);
            if let Some(kind) = crate::buffer::PreviewKind::parse(kind).filter(|_| main.is_file()) {
                self.add_preview_tab_of(main, kind, how == "locked");
            }
        }
        if let Some(i) = first {
            self.show_buffer(i);
        }
        self.status = String::new();
        opened
    }

    /// Give every unsaved file-less buffer a name to keep its draft under.
    ///
    /// Named late, and only once there is something to lose: an empty scratch
    /// buffer that is never typed into should leave nothing behind.
    ///
    /// Warning: **按號取名，不許按它排在第幾個**（會丟字）。名字是**黏住的**
    /// （[`crate::Buffer::keep_drafts_at`] 只設一次），而下標不是——關掉前面一份，
    /// 後面的就往前挪。按下標取名的話，第一份草稿還記着 `-1` 這個名字，而新開的
    /// 那一份正好也落在下標 1 上：**兩份緩衝往同一個檔上寫**，後存的蓋掉先存的，
    /// 先打的那幾百字哪裏都不存在了。`Buffer::id` 的文檔寫着「下標會變，號不會」。
    fn name_scratch_drafts(&mut self) {
        let Some(dir) = self.drafts_dir.clone() else {
            return;
        };
        let session = std::process::id();
        for buffer in self.buffers.iter_mut() {
            // A buffer made without a file and named by `:w` later has its
            // copies kept here too.
            buffer.keep_copies_in(&dir);
            if buffer.path().is_none() && buffer.is_modified() {
                let id = buffer.id();
                buffer.keep_drafts_at(dir.join(format!(
                    "scratch-{session}-{id}{}",
                    crate::buffer::DRAFT_ENDING
                )));
            }
        }
    }

    /// The drafts left behind by a session that did not end properly.
    ///
    /// Anything in the drafts directory that is not this session's. A draft
    /// belonging to a *live* other session is listed too: offering it costs
    /// nothing, because taking it copies the text into a new buffer.
    ///
    /// Warning: **拿走孤兒那一支寫完替代的草稿會刪原件**，所以刪之前問一句
    /// `crate::buffer::owner_still_running`：一個還在跑、打了字還没存的 yumete
    /// 的唯一保險不許被別人清掉——它只要不再敲鍵就不會重寫。
    pub fn orphan_drafts(&self) -> Vec<PathBuf> {
        let Some(dir) = self.drafts_dir.as_ref().filter(|_| self.reads_drafts) else {
            return Vec::new();
        };
        let mine = format!("scratch-{}-", std::process::id());
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut found: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("scratch-") && !n.starts_with(&mine))
            })
            // **主人還開着的那一份不是孤兒**。
            //
            // 判準只是「不是我這個行程的」的話，**另一扇開着的 yumete** 裏一個
            // 没名字的緩衝，就讓這一扇在啓動時說「有 1 份没存的草稿」——那句話說
            // 的是崩潰留下的東西，而什麼都没崩，他的編輯器就開在旁邊。
            //
            // `owner_still_running` 問的是 `kill(pid, 0)`。
            // 那一扇真的崩了之後，pid 没了，這一份當場又算孤兒——話晚說，不會不說。
            .filter(|p| !crate::buffer::owner_still_running(p))
            .collect();
        found.sort();
        found
    }

    /// Open every orphaned draft as a buffer of its own.
    fn take_orphan_drafts(&mut self) -> usize {
        let orphans = self.orphan_drafts();
        let mut taken = 0;
        for path in &orphans {
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            if text.trim().is_empty() {
                let _ = std::fs::remove_file(path);
                continue;
            }
            let mut buffer = crate::Buffer::from_text(&text);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            buffer.name_as(&say!("recover.draft-name", name));
            // **It is text that exists nowhere else.** Recovered clean, it had
            // no file, no draft (the line below deletes it), and no dirty flag
            // — so `:q` threw away the crashed session's work without a word,
            // and the autosave never wrote it either.
            buffer.mark_modified();
            self.add_buffer(buffer);
            // The copy is now in a buffer the writer can see and save; leaving
            // the file behind would offer it again on the next launch — and it
            // is written again immediately, because the buffer is modified.
            //
            // Warning: **Written again by whom.** That sentence is true only with
            // `autosave` on: `autosave_tick` returns on its first line when it
            // is off, and `[editor] autosave = false` is a documented setting.
            // With it off, deleting here would delete the only copy of a crashed
            // session's work and leave the text in memory alone — one more
            // crash, or one closed terminal, and yumete would have destroyed it
            // itself.
            //
            // So the copy is written *here* before its file goes, and if that
            // write fails the old file stays. A crash between the two costs
            // nothing: the draft is still there and gets offered again.
            // Warning: `write_swap` answers `Ok(())` for a buffer with nowhere to
            // put a copy, so「没有出錯」is not「留下了一份」. The recovered
            // buffer is unnamed, and it is `name_scratch_drafts` that gives an
            // unnamed buffer somewhere to write — so that runs first, and the
            // proof is `recovery_copy()`, not the return value.
            //
            // Warning: **不許寫成 `self.autosave || { … }`**。自動存檔出廠開着，那個
            // `||` 會一路短路：**替代的那一份根本没寫，而底下照樣把舊的刪了**。靠
            // 「待會兒自動存檔那一拍會寫」不行——那一拍最遠在五秒之後
            // （`SWAP_INTERVAL`），這五秒裏那段文字一份都没有。
            let kept = {
                self.name_scratch_drafts();
                match self.buffers.last_mut() {
                    Some(b) => b.write_swap().is_ok() && b.recovery_copy().is_some(),
                    None => false,
                }
            };
            if kept && !crate::buffer::owner_still_running(path.as_path()) {
                let _ = std::fs::remove_file(path);
            }
            taken += 1;
        }
        taken
    }

    /// **開檔時那一問**：恢復/丟棄恢復文件/暫時不管。
    ///
    /// 恢復要在重新打開這個檔的時候立刻決定，不是打了 800 個字之後。
    ///
    /// Warning: **只問眼前這一個。** 面板一次只站一個問題（[`Query`] 的文檔寫着
    /// 没有隊列），而恢復上一次的會話可能一口氣開十章。所以問的是正在看的那一
    /// 章，其餘的照舊在狀態欄上排隊，翻過去的時候再問。
    pub(super) fn recover_query(&self) -> Option<Query> {
        self.current_buffer().recovered_draft()?;
        Some(Query {
            title: say!("recover.ask-title"),
            body: match self.current_buffer().draft_and_file_times() {
                Some((draft, Some(file))) => {
                    say!(
                        "recover.ask-what",
                        self.current_buffer().display_name(),
                        draft,
                        file
                    )
                }
                Some((draft, None)) => say!(
                    "recover.ask-what-no-file",
                    self.current_buffer().display_name(),
                    draft
                ),
                // 問不出時間（草稿剛被人從底下拿走）：至少別說一個錯的新舊。
                None => say!(
                    "recover.ask-what-no-file",
                    self.current_buffer().display_name(),
                    "?"
                ),
            },
            choices: vec![
                Answer {
                    key: 'y',
                    label: say!("recover.ask-take"),
                },
                Answer {
                    key: 'd',
                    label: say!("recover.ask-drop"),
                },
                Answer {
                    key: 'n',
                    label: say!("recover.ask-later"),
                },
            ],
            what: Asking::RecoverDraft,
            about: Some(self.current),
            paths: Vec::new(),
        })
    }

    /// **選了「恢復」之後再問一次**：直接恢復/打開對比/取消。
    pub(super) fn recover_confirm_query(&self) -> Option<Query> {
        self.current_buffer().recovered_draft()?;
        Some(Query {
            title: say!("recover.confirm-title"),
            body: say!("recover.confirm-what", self.current_buffer().display_name()),
            choices: vec![
                Answer {
                    key: 'y',
                    label: say!("recover.confirm-go"),
                },
                Answer {
                    key: 'd',
                    label: say!("recover.confirm-look"),
                },
                Answer {
                    key: 'n',
                    label: say!("recover.confirm-no"),
                },
            ],
            what: Asking::RecoverConfirm,
            about: Some(self.current),
            paths: Vec::new(),
        })
    }

    /// **把草稿和眼前這一份逐詞比出來** — 第二問的「打開對比」。
    ///
    /// 基準是草稿，比出來的是「我現在這一份跟它差在哪」，和 `:diff-report`、`:git-diff-report`
    /// 同一個讀法。走 [`Self::show_word_diff`] 而不是 [`Self::diff_against`]：草
    /// 稿的**文字**在手上，而那個路徑 `write_swap` 隨時會覆蓋（`:diff` 因此從來
    /// 不收它當基準）。
    pub(super) fn diff_against_draft(&mut self) {
        let Some(draft) = self.current_buffer().recovered_draft().map(str::to_string) else {
            self.status = say!("recover.no-draft-for-this-file");
            return;
        };
        let name = say!("recover.draft-name", self.current_buffer().display_name());
        self.show_word_diff(&draft, &name);
    }

    /// 真的換上去——第一問「恢復」＋第二問「直接恢復」走到的那一步。
    pub(super) fn take_the_draft(&mut self) {
        let Some(draft) = self.current_buffer().recovered_draft().map(str::to_string) else {
            self.status = say!("recover.no-draft-for-this-file");
            return;
        };
        // An ordinary, undoable edit: `u` puts the file on disk back, so
        // recovering is a decision the writer can take back.
        //
        // **Which a locked buffer cannot do at all**, and must not pretend to:
        // `adopt_draft` below takes the swap file over, and on quit it is
        // deleted — so a `:recover` that quietly changed nothing would throw
        // away the crashed session's work while saying it had opened it.
        if self.refuse_readonly() {
            return;
        }
        // **救回來的字在盤上没有第二份**（不撥髒標記會丟字）。
        //
        // 上面那句「`u` 把盤上那一份放回來，所以恢復是收得回的決定」只對了一半：
        // 底下 `adopt_draft` 會把草稿檔刪掉，而撤回一步正好退到棧底——棧底的正文
        // 和盤上一樣，按位元組比就是「乾淨」，`[+]` 不亮，`:q` 一聲不響地走人。
        // 那一刻**救回來的字只在重做棧裏**，而退出把重做棧扔了。
        // [`Buffer::mark_modified`] 讓這一份在存檔之前恆答「改過」。
        self.current_buffer_mut().mark_modified();
        self.snapshot();
        let len = self.current_buffer().char_count();
        let done = self.current_buffer_mut().rewrite(0..len, &draft);
        if !self.applied(done) {
            return;
        }
        self.current_buffer_mut().adopt_draft();
        self.clamp_cursor();
        self.status = say!("recover.draft-opened");
    }

    pub fn announce_recovery(&mut self) {
        // A session that crashed with an unnamed buffer left its work under a
        // name nobody would think to open. Nothing else will ever mention it,
        // so this does.
        let orphans = self.orphan_drafts().len();
        if orphans > 0 {
            self.status = say!("recover.drafts-waiting", orphans);
        }
        // Warning: **不列別的檔**。把每一個有草稿的檔名拼成一句話擺在狀態欄上
        // 没有用：十幾個檔名一行放不下，而每一份自己有面板：翻到它那
        // 一刻就問（[`Self::ask_about_the_draft`]），檔名後面那個 `[draft]` 一直
        // 掛着。
        self.ask_about_the_draft();
    }

    /// **翻到一份還没決定過的草稿，就在那一刻問。**
    ///
    /// 開檔、換檔走的都是這一支。說過「暫時不管」的不再自己站出來；要它回來就
    /// 打 `:recover`。
    pub(super) fn ask_about_the_draft(&mut self) {
        // Warning: **問的永遠是屏幕上那一份。** 一個還站着的草稿問題是**上一份**
        // 的——命令行上兩個檔、或者連着兩句 `:open`，第二句換了屏幕而第一句的
        // 面板還掛在那裏，於是看着 `b.md` 被問 `a.md` 要不要恢復。換掉它不丟東
        // 西：没答過的那一份不算「暫時不管」，翻回去自己會再問。
        //
        // 別的問題（`:w` 那個大小核驗）不碰——那一問問的是一條還没做完的命令。
        // Warning: **兩問都要收，不只第一問**（會丟字）。真正換掉正文的是第二問；
        // 只認 `RecoverDraft` 的話，第二問站着的時候點一下標籤，面板原封不動留着
        // 問 `b.md`，按 `y` 換掉的卻是 `a.md`。「是不是上一份的」由問題自己記的那一格答（`Query::about`），不是猜。
        let elsewhere = self
            .query
            .as_ref()
            .is_some_and(|q| q.about.is_some_and(|b| b != self.current));
        if elsewhere {
            self.query = None;
        }
        if self.query.is_none() && self.current_buffer().draft_wants_asking() {
            self.query = self.recover_query();
        }
    }

    /// `:recover` — **把開檔時那一問再擺一次**。
    ///
    /// Warning: **没有 `:recover!`**。刪草稿在面板裏是
    /// 「丟棄恢復文件」那一格，而一個不問就刪的拼法等於在那條規矩上開後門。
    pub(super) fn recover(&mut self) -> Result<CommandOutcome, EditorError> {
        if self.current_buffer().recovered_draft().is_none() {
            // No draft for *this file* — but a session that crashed with an
            // unnamed buffer left its work somewhere with no file to open it
            // by, and this is the only command that would ever go looking.
            // 開出來就看得見，看得見纔決定得了——這和那一問是同一條規矩。
            let taken = self.take_orphan_drafts();
            self.status = match taken {
                0 => say!("recover.no-draft-for-this-file"),
                n => say!("recover.drafts-opened", n),
            };
            return Ok(CommandOutcome::Continue);
        }
        // Warning: **`:recover` 自己不換，它把那一問再擺一次**。
        // 「暫時不管」之後還回得來，而回來看見的是同樣三個選項——決定没有
        // 因為拖了一會兒就變成一個無聲的鍵。真正換上去的那一步在
        // [`Self::take_the_draft`]，而它要走完兩問纔到得了。
        self.query = self.recover_query();
        Ok(CommandOutcome::Continue)
    }

    // ---- What is on disk and what is here (Feature #211) ------------------

    /// `:diff-report [檔名]` — what changed, by 詞 (Feature #235).
    ///
    /// **The grain is the point.** Every diff a writer can reach is a line
    /// diff, and a Chinese paragraph is one line: move one 的 in a 五百字 段落
    /// and `git diff` paints the whole paragraph away and back again. The
    /// answer is true and useless, because the one thing being asked — *which
    /// word* — is buried in five hundred characters. So this one runs over the
    /// 詞 the editor's own segmenter finds, the same ones `w` steps over, and
    /// answers with the line as it stands now and `[-走了-]{+來了+}` in it.
    ///
    /// **What it compares against.** With no argument, the file on disk: 「這
    /// 一坐下來我改了什麼」, which is the question with the shortest half-life.
    /// With a path, that file — yesterday's chapter, a copy kept before a
    /// rewrite. Not the recovery copy: [`crate::buffer::Buffer::write_swap`]
    /// overwrites one path with the text as it stands, so it is never a base
    /// to compare against.
    pub(super) fn diff_against(&mut self, other: Option<&str>) {
        let Some((path, old)) = self.text_to_compare(other) else {
            return;
        };
        let against = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.show_word_diff(&old, &against);
    }

    /// **The text `:diff` and `:diff-report` compare with**: this file as it
    /// is on disk, or the file `other` names (relative to this one's folder),
    /// with its path. `None`, having said why, when there is none.
    pub(super) fn text_to_compare(&mut self, other: Option<&str>) -> Option<(PathBuf, String)> {
        // Asked from a text a side-by-side view made, it is asked of the file.
        self.leave_a_copy();
        let here = self.current_buffer().path().map(Path::to_path_buf);
        let path = match other {
            Some(given) => {
                let given = Path::new(given.trim());
                match (given.is_absolute(), here.as_ref().and_then(|p| p.parent())) {
                    (false, Some(dir)) => dir.join(given),
                    _ => given.to_path_buf(),
                }
            }
            None => match here {
                Some(path) => path,
                None => {
                    self.status = say!("diff.no-file");
                    return None;
                }
            },
        };
        // This file's copy on disk is read as it is; another file as files
        // open, UTF-8 first.
        let other = self.current_buffer().path() != Some(path.as_path());
        let old = match crate::encoding::read_file(
            &path,
            self.current_buffer().encoding_on_disk(),
            other,
        ) {
            // Same byte-order mark `Buffer::decode` drops on the way in. Left
            // on, it is a token of its own on line 1 and every file a Windows
            // editor has touched reports a change it does not have.
            Ok(text) => text.strip_prefix('\u{feff}').unwrap_or(&text).to_string(),
            Err(err) => {
                self.status = say!("buffer.cannot-open", path.display(), err.to_string());
                return None;
            }
        };
        Some((path, old))
    }

    /// `:git-diff-report [提交]` — **這一份跟 git 裏那一份，逐詞**。
    ///
    /// 和 `:diff-report` 是同
    /// 一支比較、同一種報告，只換了「跟誰比」：磁碟上那一份 → `git show
    /// <提交>:<檔>`。不帶參數就是 `HEAD`。
    ///
    /// **比的是編輯器裏這一份，含還没存的**：問的是「我這次坐下來改了
    /// 什麼」，而手上還熱的那幾筆也是這次改的。所以它和 `git diff` 命令行給的
    /// 結果不一定逐字相同——那是有意的。
    ///
    /// Warning: **粒度是詞，不是行。** 一個中文段落就是一行，行級 diff 把整段塗紅再塗
    /// 綠，說的是真話卻没有用（`crate::diff` 開頭那一段）。
    pub(super) fn git_diff_against(&mut self, commit: Option<&str>) {
        self.leave_a_copy();
        let Some(path) = self.current_buffer().path().map(Path::to_path_buf) else {
            self.status = say!("diff.no-file");
            return;
        };
        let commit = commit
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .unwrap_or("HEAD");
        let encoding = self.current_buffer().encoding_on_disk();
        let old = match crate::vcs::Changes::text_at(&path, commit, encoding) {
            Ok(text) => text.strip_prefix('\u{feff}').unwrap_or(&text).to_string(),
            // git 自己那一句話就是答案：「不在倉裏」和「這個檔還没提交過」是兩件
            // 事，而編一句概括它們的話會把兩件都說不準。
            Err(why) => {
                self.status = say!("diff.git-said", commit, why);
                return;
            }
        };
        self.show_word_diff(&old, commit);
    }

    /// **`:git-show [commit]`: the committed draft, read-only, in the other
    /// work area** (#518) — vim-fugitive's `:Gsplit HEAD:%`, the
    /// "two files" way of reading a change that §5.12.66 left for later. It
    /// opens on the line the caret is on, near enough to read across; the
    /// keys stay in the draft being written. Asking again replaces the copy
    /// rather than stacking another.
    pub(super) fn show_the_committed_draft(&mut self, commit: Option<&str>) {
        self.leave_a_copy();
        let Some(path) = self.current_buffer().path().map(Path::to_path_buf) else {
            self.status = say!("diff.no-file");
            return;
        };
        let commit = commit
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .unwrap_or("HEAD");
        let encoding = self.current_buffer().encoding_on_disk();
        let old = match crate::vcs::Changes::text_at(&path, commit, encoding) {
            Ok(text) => text.strip_prefix('\u{feff}').unwrap_or(&text).to_string(),
            Err(why) => {
                self.status = say!("diff.git-said", commit, why);
                return;
            }
        };
        let name = format!("{} @ {commit}", self.current_buffer().display_name());
        self.open_read_only_beside(&path, &old, name);
        self.status = say!("git.show", commit);
    }

    /// **Another version of this file, read-only, in the other work area**:
    /// what `:git-show` and `:history`'s `Enter` both open. It opens on the
    /// caret's line, the keys stay in the file being written, and asking
    /// again under the same name replaces the copy rather than stacking one.
    pub(super) fn open_read_only_beside(&mut self, path: &Path, old: &str, name: String) {
        let mut copy = crate::Buffer::from_text(old);
        copy.name_as(&name);
        copy.set_syntax(self.current_buffer().syntax());
        copy.set_readonly(true);
        let here = self.current;
        let line = self.cursor_line();
        let had = self
            .buffers
            .iter()
            .position(|b| b.path().is_none() && b.display_name() == name);
        match had {
            Some(i) => {
                self.buffers[i] = copy;
                self.show_buffer(i);
            }
            None => self.add_buffer(copy),
        }
        let rope = self.current_buffer().rope();
        let at = rope.line_to_char(line.min(rope.len_lines().saturating_sub(1)));
        self.show_in_split(at, None, name);
        let here = self
            .buffers
            .iter()
            .position(|b| b.path() == Some(path))
            .unwrap_or(here);
        self.show_buffer(here);
    }

    /// 兩份正文，比出來，畫成那一份報告。`against` 是「跟誰比」的名字。
    ///
    /// **一條改動三行**：`檔:行:` 一行，舊稿一行，新稿一行，改了的詞亮一些。
    /// 一行兩稿的混合句不行——改得多了讀到的是一句從來沒有人寫過的話。
    ///
    /// 行頭那個 `-`/`+` 是記號，畫不出來（`diff::spans`）；留在文字裏是為了這
    /// 一份報告拿出去還是一份讀得懂的 diff。
    fn show_word_diff(&mut self, old: &str, against: &str) {
        let new = self.current_buffer().rope().to_string();
        // The editor's segmenter, handed one line at a time — which is how its
        // own cache is keyed, so most of these lines are already answered.
        let segment = |line: &str| self.segmenter.segment(line);
        let (a, b): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), new.split('\n').collect());
        let Some(rows) = crate::diff::drafts(&a, 1, &b, 1, &segment) else {
            self.status = say!("diff.too-far", against);
            return;
        };
        if rows.is_empty() {
            self.status = say!("diff.same", against);
            return;
        }
        // **檔名只在緩衝區的名字上寫一次**：整份報告說的就是這一個檔。長檔名一行吃掉二十幾
        // 格，而這幾行是長段落，讀的人正要把兩句話對着看。
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.current_buffer().display_name());
        let n = crate::diff::changed_lines(&rows);
        // **號碼靠右對齊**，所以每一行的字都從同一欄起；寬度照最大的那個號。
        let digits = rows
            .iter()
            .map(|r| r.line)
            .max()
            .unwrap_or(1)
            .to_string()
            .len();
        let mut listing = String::new();
        let mut counted = 0usize;
        // 每一行跳到現在這份檔的第幾行：新稿那一行跳它自己，舊稿那一行跳它配
        // 對的那一行——它在現在這份檔裏已經沒有了。
        let mut jumps: Vec<usize> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            // 數的是行，不是列：一對兩列算一行，而這一刀要落在一對之間。
            let ends = !row.gone || rows.get(i + 1).is_none_or(|next| next.gone);
            if counted >= LISTING_LIMIT {
                break;
            }
            listing.push_str(&diff_row(row, digits));
            listing.push('\n');
            jumps.push(match row.gone {
                false => row.line,
                // 配對的那一行就在下一列；沒有配對的話，跳到頂替它的那一行。
                true => rows
                    .get(i + 1)
                    .filter(|next| !next.gone)
                    .map_or(row.line, |n| n.line),
            });
            counted += usize::from(ends);
        }
        // **Its own syntax** (#499): the markers are drawn, not read.
        let here = self.current_buffer().path().map(Path::to_path_buf);
        self.show_listing_as(
            listing,
            say!("diff.results", name, against),
            Some(crate::syntax::Syntax::Diff),
        );
        // 跳轉的去處由這裏答，不由行上的字答——行上沒有檔名了。
        self.listing_jumps = here.map(|path| (path, jumps));
        self.keep_listing_slots();
        // The count and the listing have to agree: saying "1,200 lines differ"
        // over a buffer holding 500 of them sends the reader looking for rows
        // that were never written.
        self.status = match n > LISTING_LIMIT {
            true => say!("diff.too-many", LISTING_LIMIT, against),
            false => say!("diff.changed", n, against),
        };
    }
}

/// One row of a word-diff listing as `:diff-report` writes it: the line number
/// right-aligned to `digits`, `-` for the old draft or `+` for the new, then
/// the text with its changed runs marked ([`crate::diff::marked`]).
pub(super) fn diff_row(row: &crate::diff::DraftRow, digits: usize) -> String {
    let mark = match row.gone {
        true => '-',
        false => '+',
    };
    format!("{:>digits$}{mark}  {}", row.line, crate::diff::marked(row))
}

/// One file's choices from `tables.txt`; see [`TABLES_FILE`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableChoice {
    /// The delimiter named with `:table-delimiter`, when one was.
    pub delimiter: Option<char>,
    /// Whether the first row names the columns, when it was said.
    pub header: Option<bool>,
    /// Columns drawn at no width, 1-based.
    pub hidden: Vec<usize>,
}

impl TableChoice {
    fn is_default(&self) -> bool {
        *self == TableChoice::default()
    }

    /// `path⇥delimiter⇥header⇥hidden` after the path: `\t` and `\s` spell
    /// the tab and the space, `-` is 「not said」, hidden columns are
    /// comma-separated numbers.
    fn parse(line: &str) -> TableChoice {
        let mut parts = line.split('\t').skip(1);
        let delimiter = match parts.next().unwrap_or("-") {
            "-" | "" => None,
            word => crate::table::delimiter_named(word),
        };
        let header = match parts.next().unwrap_or("-") {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        };
        let hidden = parts
            .next()
            .unwrap_or("")
            .split(',')
            .filter_map(|n| n.parse().ok())
            .collect();
        TableChoice {
            delimiter,
            header,
            hidden,
        }
    }

    fn spelt(&self) -> String {
        let delimiter = match self.delimiter {
            None => "-".to_string(),
            Some('\t') => "\\t".to_string(),
            Some(' ') => "\\s".to_string(),
            Some(c) => c.to_string(),
        };
        let header = match self.header {
            None => "-",
            Some(true) => "on",
            Some(false) => "off",
        };
        let hidden: Vec<String> = self.hidden.iter().map(|n| n.to_string()).collect();
        format!("{delimiter}\t{header}\t{}", hidden.join(","))
    }
}

/// A kept window tree, read back ([`Editor::restore_windows`]).
enum Shape {
    /// How the halves lie, whether from the right, and the weights of the
    /// two when the row was sized by hand.
    Split(
        crate::window::Split,
        bool,
        Option<(u32, u32)>,
        Box<Shape>,
        Box<Shape>,
    ),
    Leaf(Leaf),
}

/// One kept window: its file (empty when it had none), its place, and
/// whether it had the keys.
struct Leaf {
    path: PathBuf,
    /// Whether it showed the preview of `path` rather than the file.
    preview: bool,
    cursor: usize,
    anchor: usize,
    keys: bool,
    /// Which window it was, counting first halves first: what the kept
    /// folds name it by.
    nth: usize,
}

impl Shape {
    /// One node and everything under it; `None` on anything malformed.
    fn read<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Option<Shape> {
        use crate::window::Split;
        let line = lines.next()?;
        let mut words = line.split('\t');
        match words.next() {
            Some(word @ ("below" | "beside")) => {
                let how = if word == "below" {
                    Split::Below
                } else {
                    Split::Beside
                };
                let mut rest: Vec<&str> = words.collect();
                let rtl = how == Split::Beside && rest.first() == Some(&"rtl");
                if rtl {
                    rest.remove(0);
                }
                // The two weights, or none: a line written before windows
                // had sizes is a split of an equal row.
                let weights = match rest.as_slice() {
                    [] => None,
                    [first, second] => Some((first.parse().ok()?, second.parse().ok()?)),
                    _ => return None,
                };
                let first = Shape::read(lines)?;
                let second = Shape::read(lines)?;
                Some(Shape::Split(
                    how,
                    rtl,
                    weights,
                    Box::new(first),
                    Box::new(second),
                ))
            }
            _ => {
                let mut parts = line.strip_prefix("window\t")?.split('\t');
                let path = PathBuf::from(parts.next()?);
                let cursor = parts.next()?.parse().ok()?;
                let anchor = parts.next()?.parse().ok()?;
                // Only the kind there is yet; another is a window on nothing.
                let preview = match parts.next() {
                    None => false,
                    Some(word) => match word
                        .strip_prefix("preview:")
                        .and_then(crate::buffer::PreviewKind::parse)
                    {
                        Some(
                            crate::buffer::PreviewKind::Typst
                            | crate::buffer::PreviewKind::Markdown,
                        ) => true,
                        None => {
                            return Some(Shape::Leaf(Leaf {
                                path: PathBuf::new(),
                                preview: false,
                                cursor: 0,
                                anchor: 0,
                                keys: false,
                                nth: 0,
                            }))
                        }
                    },
                };
                Some(Shape::Leaf(Leaf {
                    path,
                    preview,
                    cursor,
                    anchor,
                    keys: false,
                    nth: 0,
                }))
            }
        }
    }

    /// Mark the `n`-th window, counting first halves first.
    fn mark(&mut self, n: usize, seen: &mut usize) {
        match self {
            Shape::Split(_, _, _, first, second) => {
                first.mark(n, seen);
                second.mark(n, seen);
            }
            Shape::Leaf(leaf) => {
                leaf.keys = *seen == n;
                leaf.nth = *seen;
                *seen += 1;
            }
        }
    }

    /// Every file the windows name, and whether as a preview, empty paths
    /// left out.
    fn paths(&self) -> Vec<(PathBuf, bool)> {
        match self {
            Shape::Split(_, _, _, first, second) => [first.paths(), second.paths()].concat(),
            Shape::Leaf(leaf) if leaf.path.as_os_str().is_empty() => Vec::new(),
            Shape::Leaf(leaf) => vec![(leaf.path.clone(), leaf.preview)],
        }
    }

    /// The tree without the windows whose file is not `kept`; a split that
    /// loses one half becomes the other.
    fn prune(self, kept: &dyn Fn(&Leaf) -> bool) -> Option<Shape> {
        match self {
            Shape::Split(how, rtl, weights, first, second) => {
                match (first.prune(kept), second.prune(kept)) {
                    (Some(a), Some(b)) => {
                        Some(Shape::Split(how, rtl, weights, Box::new(a), Box::new(b)))
                    }
                    (one, other) => one.or(other),
                }
            }
            Shape::Leaf(leaf) => kept(&leaf).then_some(Shape::Leaf(leaf)),
        }
    }
}

/// The line `encodings.txt` keeps for `path`: the file itself, however it
/// was spelt (`short.txt`, `./short.txt`, the full path).
fn encoding_key(path: &Path) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// The files a session names, one a line.
///
/// An older session's line is `path\tline`; the line is dropped, since
/// `open_file` takes it from `places.txt`. **A preview tab's line is not a
/// file's**: `preview\t…` read as a path would be `preview` in the working
/// directory, and a file of that name would open on every restore.
pub(crate) fn session_paths(text: &str) -> impl Iterator<Item = PathBuf> + '_ {
    text.lines()
        .filter(|line| !line.starts_with("preview\t"))
        .map(|line| PathBuf::from(line.split_once('\t').map_or(line, |(p, _)| p)))
}
