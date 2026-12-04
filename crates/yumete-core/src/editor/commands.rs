//! `execute` — every command, and where it goes (#296).
//!
//! One 800-line `match` on `Command`, plus the two things that hang off
//! saving: the 安全核驗 question (#295) and the write that answers it.

use super::*;

impl Editor {
    /// Create a new, empty scratch buffer and make it active.
    pub fn new_buffer(&mut self) {
        self.add_buffer(Buffer::scratch());
    }

    /// Put a report in a buffer of its own, under a name.
    ///
    /// The shape `:check` already uses: a report that is *text* can be searched
    /// with `/`, walked with `gf` where it names paths, and kept open beside
    /// the manuscript while it is acted on. A status line holds one sentence;
    /// this is for the answers that do not fit on one.
    pub fn open_report(&mut self, name: &str, text: &str) {
        let mut buffer = Buffer::from_text(text);
        buffer.name_as(name);
        // **生成出來的頁面是只讀的**。它没有檔案，改了存不到任何
        // 地方，而改一下就掛上「改過没存」那個 `+`，`:q` 於是攔着不讓走——為一份
        // 編輯器自己算出來的東西。`:readonly` (off) 照舊解得開。
        buffer.set_readonly(true);
        buffer.set_computed(true);
        self.add_buffer(buffer);
        self.set_cursor(0);
    }

    /// Run a `:` command line.
    ///
    /// Returns [`CommandOutcome::Quit`] when a `:q` / `:q!` should end the
    /// session, and [`CommandOutcome::Continue`] otherwise.
    pub fn execute(&mut self, line: &str) -> Result<CommandOutcome, EditorError> {
        let outcome = self.execute_now(line);
        // **A command the system refused goes in the log** (`:log-open`): a
        // save that could not be written, a file that could not be read. The
        // status line says it once and the next key wipes it. Only the I/O
        // kind: a mistyped name or argument is the reader's to fix, not
        // something that went wrong.
        if let Err(EditorError::Io(why)) = &outcome {
            crate::diag::note("error", &format!("{}\n{why}", line.trim()));
        }
        // Every save a command made is kept as a version before the command
        // answers — `:wq` answers by leaving.
        self.keep_saved_versions();
        self.keep_the_view_whole();
        outcome
    }

    /// The line a [`crate::command::LineAddress`] names, counted from 1 and
    /// not yet held within the file.
    fn address_line(&self, address: &crate::command::LineAddress) -> isize {
        use crate::command::Bound;
        let base = match address.from {
            Bound::Line(n) => n.saturating_sub(1),
            Bound::Last => motion::last_line(self.current_buffer().rope()),
            _ => self.cursor_line(),
        };
        base as isize + 1 + address.offset
    }

    /// **A range written backwards asks before it runs** (vim's 「Backwards
    /// range given, OK to swap」): `first` and `second` are the line numbers
    /// as written. Answers whether it asked; `y` runs `line` again with the
    /// question answered, and the range consumer then takes its ends in order.
    ///
    /// 不許默默 `a.min(b)..a.max(b)` 就做：「我寫反了」和「我故意寫反」在屏幕上
    /// 長得一樣。
    pub(super) fn asks_to_swap(&mut self, first: isize, second: isize, line: &str) -> bool {
        if first <= second || std::mem::take(&mut self.swapping_is_fine) {
            return false;
        }
        self.swap_asked = Some(line.to_string());
        self.pending = Pending::SwapRange;
        self.status = say!("find.range-runs-backwards", first, second);
        // The rest of the line does not run past the question.
        self.command_failed = true;
        true
    }

    /// [`Self::asks_to_swap`] for a range of [`crate::command::Rows`].
    fn asks_to_swap_rows(&mut self, rows: Option<&crate::command::Rows>, line: &str) -> bool {
        let Some((first, second)) = rows.and_then(|rows| self.a_backwards_range(rows)) else {
            return false;
        };
        self.asks_to_swap(first as isize, second as isize, line)
    }

    fn execute_now(&mut self, line: &str) -> Result<CommandOutcome, EditorError> {
        // **The line belongs to this command.** A command that fails says so
        // through its error, and the status is where the *last* command's
        // answer was: a failed `:export` must not leave 「存了 ch1.md」
        // standing, which reads as an export that worked.
        self.status.clear();
        self.command_failed = false;
        // Warning: **`:/` 和 `:?` 這裏一個字都不做**。做成 `/` 和 `?` 的別名的話
        // **它和 vim 不是同一件事**，而像到足以讓人以為是——vim 的 `:/式子` 是一個
        // **行地址**（`:/foo/d` 是「跳到配得上的那一行，刪掉它」），別名做的是
        // 「跳到匹配那一格」。vim 有的就對齊它；寧可没有，也不讓人有錯誤的預期。
        //
        // 所以 `:/foo` 答的是「没有這條命令」，和別的打錯的名字一樣。行地址
        // 那一套（`:/a/,/b/s/…`）要整套 Ex 文法，記在 §5.80 第 5 條底下。
        // What this command needs before it can mean anything (Feature #170).
        // A setting whose prerequisite is missing must not be *set* and then
        // read by nobody: `:view-hanging on` on a horizontal page turning a flag
        // on, changing nothing, and saying 「標點旁置：開」 is three kinds of
        // wrong at once.
        // **「前提一併補上」就是那一下 `!`**：強制是命令的一部分，不是一個參數。
        //
        // Warning: 不許是行末一個 `force` 字：那個字要**無條件**削掉，於是任何
        // 末一格吃整行的命令都會把它丟掉——`:open force` 開的會是挑選器而不是那個叫
        // `force` 的檔，`:run`、`:sh`、`:grep`、`:table-jump` 同病。一個參數位不許
        // 被另一件事徵用。
        //
        // 行**原樣**往下傳：`!` 在名字上，`parse` 自己認得，所以 `:convert!` 讀
        // 得到它自己的那一格 `p.force`，不必再有人把它接回去。
        let force = command::forced(line);
        let unmet: Vec<command::Need> = command::needs_of(line)
            .iter()
            .copied()
            .filter(|need| !self.meets(*need))
            .collect();
        if !unmet.is_empty() && !self.quiet_view {
            if !force {
                let what: Vec<String> = unmet.iter().map(|n| n.says()).collect();
                self.status = say!(
                    "cmd.needs-these-first",
                    what.join(&say!("label.comma"))
                );
                return Ok(CommandOutcome::Continue);
            }
            // Satisfied until they stay satisfied: turning the page 縱書 can
            // make a second prerequisite start mattering, and a `force` that
            // half-worked would be worse than one that did not.
            for _ in 0..3 {
                let left: Vec<command::Need> = command::needs_of(line)
                    .iter()
                    .copied()
                    .filter(|need| !self.meets(*need))
                    .collect();
                if left.is_empty() {
                    break;
                }
                for need in left {
                    self.satisfy(need);
                }
            }
        }
        match command::parse(line)? {
            // `:open` with nothing to open is the picker — the command line
            // takes no 中文, and a chapter's name is 中文.
            Command::OpenPicker => {
                self.open_file_picker();
                Ok(CommandOutcome::Continue)
            }
            // **`:cd`/`:pwd`**。照 helix 與 vim：不帶參數回家目
            // 錄，`-` 回上一個。改的是[工作路徑][`Editor::working_dir`]這一格，
            // **不是進程的 cwd**——真去 `chdir` 會悄悄改掉別處七八個讀
            // `current_dir()` 的地方。
            Command::ChangeDir(where_to) => {
                let asked = match where_to.as_deref() {
                    Some("-") => match self.working_dir_back() {
                        Some(back) => back,
                        None => {
                            self.status = say!("cd.no-previous");
                            return Ok(CommandOutcome::Continue);
                        }
                    },
                    Some(path) => {
                        let full = Self::expand_tilde(path);
                        if !self.set_working_dir(&full) {
                            self.status = say!("search.no-such-folder", path.to_string());
                            return Ok(CommandOutcome::Continue);
                        }
                        self.working_dir()
                    }
                    None => {
                        let home = Self::home_dir().unwrap_or_else(|| self.working_dir());
                        if !self.set_working_dir(&home) {
                            self.status = say!("search.no-such-folder", home.display().to_string());
                            return Ok(CommandOutcome::Continue);
                        }
                        self.working_dir()
                    }
                };
                // Warning: **換了工作路徑就換了項目，跟着項目走的那幾樣要重算**。
                // `root()` 是當
                // 場算的，所以**問**它的地方自動對；而詞表與百科是**裝在手上
                // 的**，文件樹記的是開樹那一刻的根——不重算就還是上一個項目的。
                self.reload_project_words();
                if let Some(side) = crate::sidebar::Side::BOTH
                    .into_iter()
                    .find(|&s| self.panel(s).map(|p| p.view()) == Some(crate::sidebar::View::Explorer))
                {
                    let root = self.root();
                    self.open_sidebar_showing(&root, crate::sidebar::View::Explorer);
                    let _ = side;
                }
                self.status = say!("cd.working-dir", asked.display().to_string());
                Ok(CommandOutcome::Continue)
            }
            Command::ShowDir => {
                self.status = say!("cd.working-dir", self.working_dir().display().to_string());
                Ok(CommandOutcome::Continue)
            }
            Command::Open(path) => {
                // **`++enc=big5` first, as vim writes it**: open
                // in that encoding; with no file, read this one again in it.
                let (told, path) = match path.strip_prefix("++enc=") {
                    Some(rest) => {
                        let (word, file) = rest.split_once(' ').unwrap_or((rest, ""));
                        let Some(encoding) = crate::encoding::by_name(word) else {
                            self.status = say!("encoding.no-such", word);
                            return Ok(CommandOutcome::Continue);
                        };
                        (Some(encoding), file.trim().to_string())
                    }
                    None => (None, path),
                };
                if path.is_empty() {
                    if let Some(encoding) = told {
                        // As `:reload` refuses: unsaved work is not read over.
                        if self.current_buffer().is_modified() {
                            return Err(EditorError::UnsavedChanges);
                        }
                        self.current_buffer_mut().reread_as(encoding).map_err(EditorError::Io)?;
                        if let Some(at) = self.current_buffer().path().map(|p| p.to_path_buf()) {
                            self.remember_encoding(&at, Some(encoding));
                        }
                        self.status = say!("encoding.read-as", crate::encoding::name(encoding));
                    }
                    return Ok(CommandOutcome::Continue);
                }
                // **相對路徑按[工作路徑][`Editor::working_dir`]算**。原樣交給
                // `Buffer::open` 的話，作業系統按**進程的 cwd** 解——`:pwd` 報的那個
                // 目録 `:open` 不認，`:cd` 改了也没用。
                self.open_file_as(self.here_path(path.as_ref()), told).map_err(EditorError::Io)?;
                // A file opened mid-session can carry a draft just as one named
                // on the command line can.
                self.announce_recovery();
                Ok(CommandOutcome::Continue)
            }
            Command::NewBuffer => {
                self.new_buffer();
                Ok(CommandOutcome::Continue)
            }
            // **A preview has no file**: the saves say so and
            // write nothing, as in a sidebar; `:x` and `ZZ` are `:q` there.
            Command::Write(_) | Command::WriteForce(_) | Command::Update | Command::SaveAs { .. } | Command::FileRename { .. }
                if !self.settings_open && self.page_window_has_the_keys() =>
            {
                self.status = say!("preview.nothing-to-write");
                Ok(CommandOutcome::Continue)
            }
            Command::Write(path) => {
                // **設置面板開着的時候，`:w` 說的是它。** 不分這一下，面板上按
                // 存盤會把眼前那一章寫一遍——看起來像没反應，而動的是別的東西。
                if self.settings_open {
                    self.settings_save = true;
                    return Ok(CommandOutcome::Continue);
                }
                self.write_current(path.as_deref())?;
                Ok(CommandOutcome::Continue)
            }
            Command::Settings(target) => {
                self.settings_target = target;
                // 核心只記一筆；那扇面板歸前端（它讀得到設置表）。
                self.settings_request = true;
                Ok(CommandOutcome::Continue)
            }
            Command::SaveAs { path, force } => self.write_as(&path, force),
            Command::FileRename { path, force } => {
                self.rename_file(&path, force);
                Ok(CommandOutcome::Continue)
            }
            Command::FileTrash(path) => {
                self.trash_file(path.as_deref());
                Ok(CommandOutcome::Continue)
            }
            Command::FileNew(path) => {
                self.new_file(&path);
                Ok(CommandOutcome::Continue)
            }
            Command::Genda(ask) => {
                self.ask_the_typing_page(ask);
                Ok(CommandOutcome::Continue)
            }
            // `:w!` 與 `:up` 同 `:w`：面板開着的時候它們說的也是面板。Warning: 不接的
            // 話，在設置頁上打 `:w!` 會**存眼前那一章**——看起來像設定存下去了。
            Command::WriteForce(_) | Command::Update if self.settings_open => {
                self.settings_save = true;
                Ok(CommandOutcome::Continue)
            }
            Command::WriteForce(path) => {
                self.write_forcing(path.as_deref(), true)?;
                Ok(CommandOutcome::Continue)
            }
            Command::Reload { force } => {
                self.reload(force)?;
                Ok(CommandOutcome::Continue)
            }
            Command::ReloadAll { force } => {
                self.reload_all(force);
                Ok(CommandOutcome::Continue)
            }
            Command::Encoding(word) => {
                if let Some(word) = word {
                    // The parser takes only the four words, so this is never
                    // `None`; said rather than unwrapped all the same.
                    let Some(encoding) = crate::encoding::by_name(&word) else {
                        self.status = say!("encoding.is", word);
                        return Ok(CommandOutcome::Continue);
                    };
                    self.current_buffer_mut().set_encoding(encoding);
                    let name = crate::encoding::name(encoding);
                    self.status = say!("encoding.set", name);
                } else {
                    let name = crate::encoding::name(self.current_buffer().encoding());
                    self.status = say!("encoding.is", name);
                }
                Ok(CommandOutcome::Continue)
            }
            Command::ConfigOpen { workspace } => {
                let path = match workspace {
                    // As the loader looks (`yumete_config::local_config_path`):
                    // `.yumete/config.toml`, or a flat `.yumete.toml` already
                    // there. A file not there yet opens empty, as helix's does.
                    true => {
                        let root = self.root();
                        let flat = root.join(".yumete.toml");
                        match flat.is_file() && !root.join(".yumete").join("config.toml").is_file() {
                            true => flat,
                            false => root.join(".yumete").join("config.toml"),
                        }
                    }
                    false => match self.config_file.clone() {
                        Some(path) => path,
                        None => {
                            self.status = say!("config.no-file");
                            return Ok(CommandOutcome::Continue);
                        }
                    },
                };
                self.open_file_as(path, None).map_err(EditorError::Io)?;
                Ok(CommandOutcome::Continue)
            }
            Command::ReloadConfig => {
                // 核心只記一筆；重讀那件事歸前端（它知道配置檔在哪）。
                self.config_reload = true;
                self.config_back = true;
                Ok(CommandOutcome::Continue)
            }
            Command::ReloadAuto(how) => {
                let on = how.over(self.reload_auto);
                self.reload_auto = on;
                // Asked now, not at the next keystroke: turning it on
                // is usually a writer who already suspects the file
                // moved.
                self.last_disk_check = None;
                self.reload_warned = false;
                self.status = say!("autoreload.set", if on { "on" } else { "off" });
                Ok(CommandOutcome::Continue)
            }
            Command::SetReadonly(how) => {
                let on = how.over(self.current_buffer().is_readonly());
                self.current_buffer_mut().set_readonly(on);
                // **`off` lifts `-R` too.** The flag locks every file
                // the session opens, and a writer who has just said
                // 「no, I do mean to edit this」 should not find the
                // next `:open` locked again with no way to say it.
                if !on {
                    self.readonly_default = false;
                }
                let word = if on { "on" } else { "off" };
                // Locking a buffer that has unsaved changes takes `u` away
                // with everything else, so say so once rather than let it be
                // discovered at the worst moment.
                self.status = match on && self.current_buffer().is_modified() {
                    true => say!("readonly.on-with-unsaved"),
                    false => say!("readonly.set", word),
                };
                Ok(CommandOutcome::Continue)
            }
            // Warning: **面板開着時 `:q` 關的是面板，不是編輯器。** 一個人在設置頁上
            // 按 `:q`，想關的永遠是眼前這一扇；把整個編輯器帶走是不可逆的。
            // Warning: **`:qa` 和 `:q` 走同一條。** 不接的話它會把整個編輯器帶走，而
            // 面板攢的改動一聲不吭全丟——`Quit` 那一條的注釋寫着「不可逆」，而
            // `:qa` 正好從旁邊繞過去。關掉這一扇之後再按一次 `:qa` 纔是離開。
            // The typing page, like the settings page, is what `:q` closes.
            Command::Quit { .. } | Command::QuitAll { .. } | Command::QuitError { .. } if self.genda_open => {
                self.genda_asks.push(crate::genda::Ask::Close);
                Ok(CommandOutcome::Continue)
            }
            // The words page too: `:q` closes the page in front.
            Command::Quit { .. } | Command::QuitAll { .. } | Command::QuitError { .. } if self.word_page_open => {
                self.word_page_close = true;
                Ok(CommandOutcome::Continue)
            }
            Command::Quit { force } | Command::QuitAll { force } | Command::QuitError { force, .. }
                if self.settings_open =>
            {
                self.settings_close = Some(force);
                Ok(CommandOutcome::Continue)
            }
            Command::Quit { force } => self.quit(force),
            Command::QuitWindow => {
                self.close_this_region(false);
                Ok(CommandOutcome::Continue)
            }
            Command::QuitOthers => {
                self.close_other_regions();
                Ok(CommandOutcome::Continue)
            }
            Command::QuitAll { force } => self.quit_all(force),
            // Unsaved changes do not hold it up: it is the way to say 「no」.
            Command::QuitError { code, .. } => {
                let out = self.quit_all(true)?;
                self.exit_code = code;
                Ok(out)
            }
            Command::Substitute {
                pattern,
                replacement,
                global,
                ignore_case,
                literal,
                confirm,
                count_only,
                reshape,
                pinyin,
                glyphs,
                rows,
            } => {
                if self.asks_to_swap_rows(Some(&rows), line) {
                    return Ok(CommandOutcome::Continue);
                }
                // **An empty pattern is the last one searched for**, as in
                // vim (`:s//X/`); under vim a pattern written here is the
                // one `n` and `:s//` take next.
                let pattern = match pattern.is_empty() {
                    true => self.last_search.clone(),
                    false => pattern,
                };
                if pattern.is_empty() {
                    self.status = say!("find.nothing-searched-yet");
                    self.command_failed = true;
                    return Ok(CommandOutcome::Continue);
                }
                if self.as_vim() && !literal && !pinyin && !glyphs && self.last_search != pattern {
                    self.last_search = pattern.clone();
                    self.hits = None;
                }
                let flags: String = [(global, 'g'), (ignore_case, 'i'), (literal, 'f'), (confirm, 'c'), (count_only, 'n'), (reshape, 't'), (pinyin, 'y'), (glyphs, 'j')]
                    .iter()
                    .filter(|(on, _)| *on)
                    .map(|(_, c)| *c)
                    .collect();
                self.last_substitution = Some((pattern.clone(), replacement.clone(), flags));
                self.substitute(Substitution {
                    pattern: &pattern,
                    replacement: &replacement,
                    global,
                    ignore_case,
                    literal,
                    confirm,
                    count_only,
                    reshape,
                    pinyin,
                    glyphs,
                    rows,
                });
                Ok(CommandOutcome::Continue)
            }
            Command::Undo => {
                self.undo();
                Ok(CommandOutcome::Continue)
            }
            Command::Redo => {
                self.redo();
                Ok(CommandOutcome::Continue)
            }
            Command::Earlier(span) => {
                self.walk_the_undo_history(span, true);
                Ok(CommandOutcome::Continue)
            }
            Command::Later(span) => {
                self.walk_the_undo_history(span, false);
                Ok(CommandOutcome::Continue)
            }
            Command::SetLayout(direction) => {
                let direction = direction.unwrap_or(match self.layout() {
                    Layout::Vertical => Layout::Horizontal,
                    _ => Layout::Vertical,
                });
                // A grid runs across and down; a 縱書 page runs down and to the
                // left. There is no honest way to draw one as the other, so the
                // command is refused rather than quietly doing something else —
                // and it says which key gets you out.
                let wants_vertical = direction == Layout::Vertical;
                if self.grid_is_drawn() && wants_vertical {
                    self.status = say!("table.vertical-not-allowed");
                    return Ok(CommandOutcome::Continue);
                }
                // **程序文件不竪排**。Refused here rather than in
                // `set_layout`, because the setting itself is not the problem:
                // the reader may well be 竪排 in the novel in the next buffer,
                // and switching it off for them would be answering a question
                // nobody asked. See `Editor::layout`.
                if self.writes_code() && wants_vertical && !self.quiet_view {
                    self.status = say!("layout.code-is-horizontal");
                    return Ok(CommandOutcome::Continue);
                }
                self.set_layout(direction);
                let layout = direction;
                // Not `layout.label()`: that is the config's spelling, in
                // English, and it was being read out inside a Chinese
                // sentence to a reader who had just switched to 竪排.
                self.status = match layout {
                    Layout::Vertical => say!("layout.vertical"),
                    Layout::Horizontal => say!("layout.horizontal"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetVerticalKeys(way) => {
                let way = match way {
                    Some(way) => way,
                    None => self.vertical_keys().toggled(),
                };
                self.set_vertical_keys(way);
                // **橫排下撥它也算數，只是現在看不見**。說一句，否則一個在橫排
                // 裏試這個命令的人會以為它壞了。
                self.status = match (way, self.layout() == Layout::Vertical) {
                    (yumete_cjk::VerticalKeys::Logical, true) => say!("vertical-keys.logical"),
                    (yumete_cjk::VerticalKeys::Visual, true) => say!("vertical-keys.visual"),
                    (yumete_cjk::VerticalKeys::Logical, false) => {
                        say!("vertical-keys.logical-later")
                    }
                    (yumete_cjk::VerticalKeys::Visual, false) => say!("vertical-keys.visual-later"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::Ruby => {
                self.enter_ruby_mode();
                Ok(CommandOutcome::Continue)
            }
            Command::RenderRuby { dialect, on } => {
                // Turned round from whether the spelling is read, as a
                // switch typed alone turns its setting round: at 中階, where
                // nothing is drawn, a spelling that is read is turned off.
                self.render_ruby(dialect, on.over(self.ruby_configured().contains(dialect)));
                let listed_names: Vec<String> =
                    self.ruby_configured().iter().map(|d| d.name().to_string()).collect();
                self.status = if listed_names.is_empty() {
                    say!("ruby.layout-off")
                } else {
                    say!("ruby.layout-on", listed(&listed_names))
                };
                Ok(CommandOutcome::Continue)
            }
            Command::AutoRuby { rare } => {
                self.auto_ruby(rare);
                Ok(CommandOutcome::Continue)
            }
            Command::FormatRuby(dialect) => {
                self.format_ruby(dialect);
                Ok(CommandOutcome::Continue)
            }
            // `:wq` 在面板上是「存了再關」，兩張條子一起放。
            Command::WriteQuit { .. } if self.settings_open => {
                self.settings_save = true;
                self.settings_close = Some(false);
                Ok(CommandOutcome::Continue)
            }
            // Warning: **`:x` 也要接住。** 它本來是 `write_then_quit`——面板開着的時候
            // 那一支會存眼前那一章、**再把整個編輯器關掉**，而按的人以為自己只是
            // 關了一扇設置頁。存了再關，同 `:wq`。
            Command::Exit { .. } if self.settings_open => {
                self.settings_save = true;
                self.settings_close = Some(false);
                Ok(CommandOutcome::Continue)
            }
            // `:wqa` on the panel is `:wa` and then `:wq` on the panel: every
            // buffer saved, the panel saved and closed, and the editor left
            // standing, for the reason `:qa` gives above. **Not a forced
            // close, bang or not**: a panel whose own save fails has to stay
            // open with its message, not close and take the edits with it.
            Command::WriteQuitAll { .. } if self.settings_open => {
                self.settings_save = true;
                self.settings_close = Some(false);
                self.write_all()
            }
            Command::WriteQuit { path, force } => self.write_then_quit(path, false, force),
            Command::WriteQuitAll { force } => self.write_quit_all(force),
            // `:x` and `:xit`: the same, and the save is skipped when nothing
            // was changed. A path is an instruction, so it is always written.
            Command::Exit { path, force } => self.write_then_quit(path, true, force),
            Command::Update => {
                if !self.current_buffer().is_modified() {
                    self.status = say!("buffer.unchanged-not-written");
                    return Ok(CommandOutcome::Continue);
                }
                self.write_current(None)?;
                Ok(CommandOutcome::Continue)
            }
            // Warning: **`:wa` 也要存面板。** 「全都存」而設定一個字節没落盤，狀態行
            // 還報存成功——同 `:w` 那條的理由逐字相同。緩衝區照舊存。
            Command::WriteAll { force } if self.settings_open => {
                self.settings_save = true;
                self.write_all_forcing(force)
            }
            Command::WriteAll { force } => self.write_all_forcing(force),
            Command::Search { pattern, by } => {
                match by {
                    crate::command::Axis::Row => {
                        self.last_search = pattern;
                        // A row search takes `n` back from a column search's
                        // answers, the way `/` does.
                        self.hits = None;
                        let forward = self.search_forward;
                        self.remember_jump();
                        self.repeat_search(forward);
                    }
                    // A column search is a table's; a document has no columns
                    // to run down.
                    crate::command::Axis::Column if self.table_here() => {
                        // Shown in the other work area, which is what a column
                        // search is for: 卵's own row and a row that uses 卵
                        // are two places, and the question is about both.
                        self.definition_preview = true;
                        self.search_columns(&pattern)
                    }
                    crate::command::Axis::Column => {
                        self.status = say!("table.not-in-a-table")
                    }
                }
                Ok(CommandOutcome::Continue)
            }
            Command::Word(what) => self.word_command(what),
            Command::Wiki(what) => self.wiki_command(what),
            Command::Links(what) => self.links_command(what),
            Command::KeymapYumeteFlavor(level) => {
                if let Some(level) = level {
                    self.set_flavor_level(level);
                }
                self.status = self.flavor_report();
                Ok(CommandOutcome::Continue)
            }
            Command::SetPagesVertical(n) => {
                match n {
                    Some(n) => self.set_pages_vertical(n),
                    None => self.status = self.pages_vertical_report(),
                }
                Ok(CommandOutcome::Continue)
            }
            Command::SetPagesHorizontal(n) => {
                match n {
                    Some(n) => self.set_pages_horizontal(n),
                    None => self.status = self.pages_horizontal_report(),
                }
                Ok(CommandOutcome::Continue)
            }
            Command::SetNumberFill(on) => {
                self.number_fill = on.over(self.number_fill);
                self.status = match self.number_fill {
                    true => say!("layout.line-numbers-on-a-band"),
                    false => say!("layout.line-numbers-on-the-page"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetLineBreaks(on) => {
                self.line_breaks = on.over(self.line_breaks);
                self.status = match self.line_breaks {
                    true => say!("layout.line-breaks-on"),
                    false => say!("layout.line-breaks-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetZen(on) => {
                self.zen = on.over(self.zen);
                // The keys come back to the page, which is all there is.
                if self.zen {
                    self.panel_focus = None;
                }
                self.status = match self.zen {
                    true => say!("layout.zen-on"),
                    false => say!("layout.zen-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetCentre(on) => {
                self.centre = on.over(self.centre);
                self.status = match (self.centre, self.measure.is_some()) {
                    (true, true) => say!("layout.centre-on"),
                    (true, false) => say!("layout.centre-on-no-measure"),
                    (false, _) => say!("layout.centre-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetScrollbarMarks(change) => {
                if let Some((kind, on)) = change {
                    let now = self.scrollbar_marks.get(&kind).unwrap_or(false);
                    self.scrollbar_marks.set(&kind, on.over(now));
                }
                let words = self.scrollbar_marks.words();
                self.status = match words.is_empty() {
                    true => say!("layout.scrollbar-marks-none"),
                    false => say!("layout.scrollbar-marks", words.join(" ")),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetScrollbar(on) => {
                self.scrollbar = on.over(self.scrollbar);
                self.status = match self.scrollbar {
                    true => say!("layout.scrollbar-on"),
                    false => say!("layout.scrollbar-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetEolDiagnostics(word) => {
                if let Some(level) = word.as_deref().and_then(crate::problem::level_from_word) {
                    self.end_of_line_diagnostics = level;
                }
                self.status = match crate::problem::level_word(self.end_of_line_diagnostics) {
                    "off" => say!("layout.eol-diagnostics.off"),
                    "basic" => say!("layout.eol-diagnostics.basic"),
                    _ => say!("layout.eol-diagnostics.full"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetDiffGutter(on) => {
                // Asking must not call the setter: turning the bands on walks
                // git, and turning them off throws the answer away.
                self.set_diff_gutter(on.over(self.diff_gutter));
                self.status = match self.diff_gutter {
                    // 開了卻什麼都没有的情形太容易被當成「壞了」：這個檔不在
                    // git 倉裏，或者倉裏還没有第一個提交，當場說出來。
                    true => match self.vcs.contains_key(&self.current_buffer().id()) {
                        true => say!("layout.diff-gutter-on"),
                        false => say!("layout.diff-gutter-not-in-git"),
                    },
                    false => say!("layout.diff-gutter-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetBlame(on) => {
                let want = on.over(self.blame_on);
                self.status = match (want, self.set_blame(want)) {
                    (false, _) => say!("blame.off"),
                    (true, true) => say!("blame.on"),
                    (true, false) => say!("blame.not-in-git"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetTabInserts(want) => {
                if let Some(spaces) = want {
                    // A typed setting is this buffer's too: a modeline's
                    // `et`, and what the file's indentation showed, give way
                    // to it.
                    self.set_tab_spaces(spaces);
                    self.current_buffer_mut().local_mut().tab_spaces = None;
                    self.current_buffer_mut().guessed_mut().tab_spaces = None;
                }
                self.status = match self.tab_spaces() {
                    true => say!("layout.tab-spaces", self.indent_width()),
                    false => say!("layout.tab-tab", self.indent_width()),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetIndentWidth(want) => {
                if let Some(width) = want {
                    self.set_indent_width(width);
                    self.current_buffer_mut().local_mut().indent_width = None;
                    self.current_buffer_mut().guessed_mut().indent_width = None;
                }
                self.status = say!("layout.indent-width", self.indent_width());
                Ok(CommandOutcome::Continue)
            }
            Command::SetAutoPairs(level) => {
                if let Some(level) = level {
                    self.auto_pairs = level;
                }
                self.status = say!("edit.auto-pairs", self.auto_pairs.name());
                Ok(CommandOutcome::Continue)
            }
            Command::SetIndentHint(hint) => {
                // 没給就只回答「現在是哪一檔」，用的是同一句話。
                let hint = hint.unwrap_or(self.indent_hint);
                self.indent_hint = hint;
                self.status = say!("layout.indent-hint", hint.name());
                Ok(CommandOutcome::Continue)
            }
            Command::SetIndent(n) => {
                self.set_indent(n);
                Ok(CommandOutcome::Continue)
            }
            Command::CheckTable => {
                self.check_table();
                Ok(CommandOutcome::Continue)
            }
            Command::CheckPunct => {
                self.check_punct();
                Ok(CommandOutcome::Continue)
            }
            Command::CheckCharset => {
                self.check_charset();
                Ok(CommandOutcome::Continue)
            }
            // **前端去查**：規矩在 `yumete-config` 裏，而核心看不見那個兄弟。
            Command::CheckConfig => {
                self.config_check = true;
                Ok(CommandOutcome::Continue)
            }
            Command::CheckUsage => {
                self.check_usage();
                Ok(CommandOutcome::Continue)
            }
            Command::CheckNames { book } => {
                self.check_names(book);
                Ok(CommandOutcome::Continue)
            }
            Command::CheckSpelling { book } => {
                self.check_spelling(book);
                Ok(CommandOutcome::Continue)
            }
            Command::CheckTypo { book } => {
                self.check_typos(book);
                Ok(CommandOutcome::Continue)
            }
            Command::CheckCode => {
                self.list_problems();
                Ok(CommandOutcome::Continue)
            }
            Command::Progress => {
                self.progress_report();
                Ok(CommandOutcome::Continue)
            }
            Command::Target(target) => {
                self.set_target(target);
                Ok(CommandOutcome::Continue)
            }
            Command::GotoRow(key) => {
                self.goto_row(&key);
                Ok(CommandOutcome::Continue)
            }
            Command::Recover => self.recover(),
            Command::History(mode, path) => {
                let asked = path.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(|p| self.here_path(p));
                self.history_of_a_file(mode, asked);
                Ok(CommandOutcome::Continue)
            }
            Command::HistoryLabel(name) => {
                self.label_this_version(&name);
                Ok(CommandOutcome::Continue)
            }
            Command::HardWrap(width) => {
                self.hard_wrap_lines(width);
                Ok(CommandOutcome::Continue)
            }
            Command::SplitWindow { how, file } => {
                if !self.split_window(how) {
                    return Ok(CommandOutcome::Continue);
                }
                if let Some(file) = file {
                    // **A window opened on a file has shown only that file**,
                    // as helix's `:vsplit path`: closing the file closes the
                    // window rather than turning it into a second view of the
                    // one it was split from.
                    self.seen_here.clear();
                    self.open_file(self.here_path(file.as_ref())).map_err(EditorError::Io)?;
                }
                Ok(CommandOutcome::Continue)
            }
            Command::NewWindow(how) => {
                self.new_window(how);
                Ok(CommandOutcome::Continue)
            }
            Command::Align(sign) => {
                self.align_lines(&sign);
                Ok(CommandOutcome::Continue)
            }
            Command::SortSections { order, rows } => {
                if self.asks_to_swap_rows(rows.as_ref(), line) {
                    return Ok(CommandOutcome::Continue);
                }
                self.sort_sections(order, rows);
                Ok(CommandOutcome::Continue)
            }
            Command::HeadingNumbering { on } => {
                self.heading_numbering(on);
                Ok(CommandOutcome::Continue)
            }
            Command::HeadingLevel(change) => {
                self.heading_level(change);
                Ok(CommandOutcome::Continue)
            }
            Command::Sort { how, rows } => {
                if self.asks_to_swap_rows(rows.as_ref(), line) {
                    return Ok(CommandOutcome::Continue);
                }
                self.sort(how, rows);
                Ok(CommandOutcome::Continue)
            }
            Command::Normal { keys, plain, rows } => {
                if self.asks_to_swap_rows(rows.as_ref(), line) {
                    return Ok(CommandOutcome::Continue);
                }
                if let Err(said) = self.run_normal_command(&keys, plain, rows) {
                    self.status = said;
                }
                Ok(CommandOutcome::Continue)
            }
            Command::SplitJoin => {
                self.edit_each(|e| e.split_join_here());
                Ok(CommandOutcome::Continue)
            }
            Command::Reflow(width) => {
                let width = width.unwrap_or(super::verbs::HELIX_TEXT_WIDTH);
                self.edit_each(|e| e.reflow_selection(width));
                Ok(CommandOutcome::Continue)
            }
            Command::GotoLine(n) => {
                // Warning: **`:40` is the file's line 40, in a grid as anywhere
                // else**. The rule at `table_row_base` — 「inside the window the
                // gutter, the status line and `␣t20g` all mean one number」 —
                // does not cover it (`a_quoted_field_is_read_as_the_one_field_it_is`
                // uses `:3` for the third **line**).
                self.fold_stays_closed = true;
                // **Not a jump under vim** (measured in nvim): `''` and `C-o`
                // after `:40` go back past it, to where the jump before it
                // came from. The page still treats the move as a jump.
                // The cursor keeps its column, as vim's `nostartofline` does.
                match self.as_vim() {
                    true => {
                        self.jumped = true;
                        match self.line_jump_keeps() {
                            Some(want) => self.land_at_column(n.saturating_sub(1), want),
                            None => self.move_to_line(n),
                        }
                    }
                    false => self.goto_line(n),
                }
                Ok(CommandOutcome::Continue)
            }
            Command::Then(first, then) => {
                self.snapshot();
                let id = self.current_buffer().id();
                let was = self.current_buffer_mut().begin_undo_group();
                let mut outcome = self.execute_now(&first);
                // **A `c` walk holds the rest of the line until it ends**, as
                // vim's does: the walk's matches were found in the text as it
                // stood, so nothing may write before its answers are in. The
                // line's undo point is already announced, and the walk's
                // writes and the rest join it.
                if let Some(walk) = self.confirming.as_mut().filter(|_| matches!(outcome, Ok(CommandOutcome::Continue))) {
                    walk.rest = Some(then);
                    walk.snapped = true;
                } else if matches!(outcome, Ok(CommandOutcome::Continue)) && !(self.command_failed && self.as_vim()) {
                    let said = std::mem::take(&mut self.status);
                    outcome = self.execute_now(&then);
                    if self.status.is_empty() {
                        self.status = said;
                    }
                }
                if let Some(i) = self.buffer_with(id) {
                    self.with_buffer(i, |e| e.current_buffer_mut().end_undo_group(was));
                }
                outcome
            }
            // **vim's bare range is a line** (`:h :range`), the cursor kept
            // in its column as vim's `nostartofline` keeps it, and the line
            // held within the file. The other keymap reads the line as it
            // read it before: `:+3` as line 3, the rest as no command.
            Command::GotoAddress(address) => {
                if !self.as_vim() {
                    let Some(n) = address.typed.strip_prefix('+').and_then(|n| n.parse::<usize>().ok()) else {
                        return Err(EditorError::Command(CommandError::Unknown(address.typed)));
                    };
                    self.fold_stays_closed = true;
                    self.goto_line(n);
                    return Ok(CommandOutcome::Continue);
                }
                let last = motion::last_line(self.current_buffer().rope());
                // **Before line 0 is no line** (vim's E16), and the cursor
                // stays; line 0 is the first, and past the last is the last,
                // as in vim.
                let typed = self.address_line(&address);
                if typed < 0 {
                    self.status = say!("find.no-such-line", typed, last + 1);
                    self.command_failed = true;
                    return Ok(CommandOutcome::Continue);
                }
                let line = (typed.max(1) as usize - 1).min(last);
                self.fold_stays_closed = true;
                self.jumped = true;
                match self.line_jump_keeps() {
                    Some(want) => self.land_at_column(line, want),
                    None => self.move_to_line(line + 1),
                }
                Ok(CommandOutcome::Continue)
            }
            // Before a `|` past the last line is no line either (vim's
            // E16), and the rest of the line does not run.
            Command::RangeThen { first, line: address, then, typed } => {
                if !self.as_vim() {
                    return Err(EditorError::Command(CommandError::Unknown(typed)));
                }
                let last = motion::last_line(self.current_buffer().rope());
                // A mark not set is no line either (vim's E20).
                let marked = |e: &Self, one: &crate::command::LineAddress| match one.from {
                    crate::command::Bound::Mark(name) => e.mark_line(name).map(|at| at as isize + 1 + one.offset),
                    _ => Ok(e.address_line(one)),
                };
                let ends: Result<Vec<isize>, String> = first.iter().chain([&address]).map(|one| marked(self, one)).collect();
                let ends = match ends {
                    Ok(ends) => ends,
                    Err(why) => {
                        self.status = why;
                        self.command_failed = true;
                        return Ok(CommandOutcome::Continue);
                    }
                };
                // **Written backwards, nothing asks**, as in vim: alone it
                // goes to its last end as written; before a `|` it is an
                // invalid range (vim's E16) and nothing after it runs.
                if let ([first, second], Some(_)) = (&ends[..], &then) {
                    if first > second {
                        self.status = say!("find.range-backwards-before-bar", first, second);
                        self.command_failed = true;
                        return Ok(CommandOutcome::Continue);
                    }
                }
                let line = ends[ends.len() - 1];
                // Either end of `:99,3|` past the file is no line; `:3,99`
                // alone goes to the last line, as vim's does.
                let wrong = match &then {
                    Some(_) => ends.iter().find(|&&at| at < 0 || at > last as isize + 1),
                    None => ends.iter().find(|&&at| at < 0),
                };
                if let Some(&wrong) = wrong {
                    self.status = say!("find.no-such-line", wrong, last + 1);
                    self.command_failed = true;
                    return Ok(CommandOutcome::Continue);
                }
                let line = (line.max(1) as usize - 1).min(last);
                self.fold_stays_closed = true;
                self.jumped = true;
                match self.line_jump_keeps() {
                    Some(want) => self.land_at_column(line, want),
                    None => self.move_to_line(line + 1),
                }
                match then {
                    Some(then) if !then.is_empty() => self.execute_now(&then),
                    _ => Ok(CommandOutcome::Continue),
                }
            }
            Command::Count => {
                self.status = self.count_report();
                Ok(CommandOutcome::Continue)
            }
            Command::NextBuffer => {
                self.next_buffer();
                Ok(CommandOutcome::Continue)
            }
            Command::PreviousBuffer => {
                self.prev_buffer();
                Ok(CommandOutcome::Continue)
            }
            Command::CloseBuffer { force } => self.close_buffer(force),
            Command::CloseOtherBuffers { force } => self.close_buffers(false, force),
            Command::CloseAllBuffers { force } => self.close_buffers(true, force),
            // On the settings panel it is `:wq` there: the panel saved and shut,
            // the chapter behind it left alone.
            Command::WriteBufferClose { .. } if self.settings_open => {
                self.settings_save = true;
                self.settings_close = Some(false);
                Ok(CommandOutcome::Continue)
            }
            Command::WriteBufferClose { .. } if self.page_window_has_the_keys() => {
                self.status = say!("preview.nothing-to-write");
                Ok(CommandOutcome::Continue)
            }
            // **With a path, the buffer is written under it and closed**, as
            // helix's `:wbc path`: the file it is written to becomes its own,
            // the way `:write-as` makes it, so nothing is left unsaved when it
            // goes. A refusal or a question asked first leaves it open.
            Command::WriteBufferClose { path: Some(path), force }
                if self.buffer_holding(&self.here_path(&path)) != Some(self.current) =>
            {
                self.write_as(&path, force)?;
                let target = self.here_path(&path);
                let written = self.query.is_none()
                    && !self.current_buffer().is_modified()
                    && self.current_buffer().path().is_some_and(|p| p == target);
                match written {
                    true => self.close_buffer(false),
                    false => Ok(CommandOutcome::Continue),
                }
            }
            Command::WriteBufferClose { path, force } => {
                // Only a save of the buffer's own file closes it: a question
                // asked first leaves it open to be answered.
                match self.write_forcing(path.as_deref(), force)? {
                    Wrote::Saved if !self.current_buffer().is_modified() => self.close_buffer(false),
                    _ => Ok(CommandOutcome::Continue),
                }
            }
            Command::Export { format, words, force } => self.export(&format, &words, force),
            Command::ExportAsPreview { words, force } => self.export_as_preview(&words, force),
            Command::Conflicts => {
                self.list_conflicts();
                Ok(CommandOutcome::Continue)
            }
            Command::Diff(against) => {
                self.toggle_diff(against.as_deref());
                Ok(CommandOutcome::Continue)
            }
            Command::GitDiff(commit) => {
                self.toggle_git_diff(commit.as_deref());
                Ok(CommandOutcome::Continue)
            }
            Command::DiffReport(against) => {
                self.diff_against(against.as_deref());
                Ok(CommandOutcome::Continue)
            }
            Command::GitDiffReport(commit) => {
                self.git_diff_against(commit.as_deref());
                Ok(CommandOutcome::Continue)
            }
            Command::DiffMark => {
                self.diff_mark();
                Ok(CommandOutcome::Continue)
            }
            Command::DiffMarked => {
                self.diff_with_marked();
                Ok(CommandOutcome::Continue)
            }
            Command::DiffGet => {
                self.diff_get();
                Ok(CommandOutcome::Continue)
            }
            Command::DiffPut => {
                self.diff_put();
                Ok(CommandOutcome::Continue)
            }
            Command::DiffFold(want) => {
                self.switch_diff_fold(want);
                Ok(CommandOutcome::Continue)
            }
            Command::DiffSwap => {
                self.diff_swap();
                Ok(CommandOutcome::Continue)
            }
            Command::DiffAlign(off) => {
                self.diff_align(off);
                Ok(CommandOutcome::Continue)
            }
            Command::LspRename(name) => {
                self.ask_rename(&name);
                Ok(CommandOutcome::Continue)
            }
            Command::Lsp(control) => {
                self.lsp_control = Some(control);
                Ok(CommandOutcome::Continue)
            }
            Command::LogOpen => {
                self.open_the_log().map_err(EditorError::Io)?;
                Ok(CommandOutcome::Continue)
            }
            Command::GitShow(commit) => {
                self.show_the_committed_draft(commit.as_deref());
                Ok(CommandOutcome::Continue)
            }
            Command::PasteMenu => {
                self.open_paste_picker();
                Ok(CommandOutcome::Continue)
            }
            Command::Outline(levels) => {
                if self.outline().is_empty() {
                    self.status = say!("goto.no-headings");
                    return Ok(CommandOutcome::Continue);
                }
                match levels {
                    // `:sidebar-outline-level 0` closes it…
                    Some(0) => {
                        if let Some(side) = self.showing(crate::sidebar::View::Outline) {
                            self.close_panel(side);
                        }
                    }
                    // …`:sidebar-outline-level 2` shows headings down to level 2, and opens
                    // the outline with the keys if it is not up…
                    Some(n) => {
                        self.outline_levels = Some(n);
                        match self.showing(crate::sidebar::View::Outline) {
                            Some(_) => self.refresh_sidebar(),
                            None => self.open_side_showing(
                                self.side_for(crate::sidebar::View::Outline),
                                crate::sidebar::View::Outline,
                            ),
                        }
                    }
                    // …and bare reports, the rule for a command that takes an
                    // argument.
                    None => {}
                }
                self.status = self.outline_report();
                Ok(CommandOutcome::Continue)
            }
            // **`:resume` — 把這個目錄上次開着的那幾個加進來**。只加不關，所以按下去丟不了任何東西。
            Command::Resume => {
                let opened = self.restore_session();
                self.status = match opened {
                    0 => say!("recent.nothing-to-resume"),
                    n => say!("cli.picked-up-where-you-left-off", n),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::RecentFiles => {
                self.open_recent_picker(true);
                Ok(CommandOutcome::Continue)
            }
            Command::RecentFilesGlobal => {
                self.open_recent_picker(false);
                Ok(CommandOutcome::Continue)
            }
            Command::RecentProjects => {
                self.open_project_picker();
                Ok(CommandOutcome::Continue)
            }
            Command::ChangedFiles(since) => {
                match since.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                    Some(commit) => self.open_changed_since(commit),
                    None => self.open_changed_picker(),
                }
                Ok(CommandOutcome::Continue)
            }
            Command::Tutor => {
                self.open_tutor();
                Ok(CommandOutcome::Continue)
            }
            Command::Help(topic) => {
                self.open_help(topic.as_deref());
                Ok(CommandOutcome::Continue)
            }
            Command::ListBuffers => {
                // The picker, not the status line: with 122 chapters open the
                // list is 1,783 characters and the status line is one row. A
                // list you cannot read is not a list — and the picker is the
                // same list, searchable, which is what you wanted anyway.
                self.open_buffer_picker();
                Ok(CommandOutcome::Continue)
            }
            Command::SetHanging(want) => {
                let on = want.over(self.hanging);
                self.set_hanging_punctuation(on);
                self.status = if on {
                    say!("layout.hung-punctuation-on")
                } else {
                    say!("layout.hung-punctuation-off")
                };
                Ok(CommandOutcome::Continue)
            }
            Command::Clipboard { yank } => {
                if yank {
                    self.copy_to_clipboard(true);
                } else {
                    self.clipboard_paste(true);
                }
                Ok(CommandOutcome::Continue)
            }
            Command::SetKeymap(want) => {
                if let Some(preset) = want {
                    self.set_key_preset(preset);
                }
                // The flavour rides along: what the keys do is the keymap
                // and what yumete lays over it, and one line names both.
                let keymap = match self.key_preset {
                    yumete_cjk::KeyPreset::Helix => say!("keys.preset-helix"),
                    yumete_cjk::KeyPreset::Vim => say!("keys.preset-vim"),
                };
                self.status = format!("{keymap} · {}", self.flavor_report());
                Ok(CommandOutcome::Continue)
            }
            // **What a key may be bound to** (#429): the name to write, what
            // it does, and which key does it today. The third column is the
            // one a reader coming from a preset needs — 「`x` is
            // `select_line`? then that is what I am rebinding」.
            Command::Version => {
                self.show_the_build();
                Ok(CommandOutcome::Continue)
            }
            // **`:yuhao` 開官網**。走的是跟着鏈接那條路
            // （`open_request`），所以它和 `gx` 同一個機制：前端把網址當**一個
            // 參數**交給 `open`/`xdg-open`，這一側從不拼命令行。
            Command::Manual => {
                let url = "https://yumete.shurufa.app/";
                self.status = say!("link.opening", url);
                self.open_request = Some(url.to_string());
                Ok(CommandOutcome::Continue)
            }
            Command::Yuhao => {
                let url = "https://shurufa.app/";
                self.status = say!("link.opening", url);
                self.open_request = Some(url.to_string());
                Ok(CommandOutcome::Continue)
            }
            Command::ListActions => {
                let mut listing = String::new();
                listing.push_str(&say!("keys.actions-head"));
                // **helix | vim | yours**: each keymap's keys at
                // the flavour in force, the one in force in bold, the
                // flavour's own marked `*`; then the reader's own lines.
                let vim_now = self.vim_keymap();
                let column = |name: &str, now: bool| match now {
                    true => format!("**{name}**"),
                    false => name.to_string(),
                };
                listing.push_str(&format!(
                    "\n\n| {} | {} | {} | {} | {} |\n| --- | --- | --- | --- | --- |\n",
                    say!("keys.actions-name"),
                    say!("keys.actions-what"),
                    column("helix", !vim_now),
                    column("vim", vim_now),
                    say!("keys.actions-yours"),
                ));
                let with = Self::commands_with(self.flavor());
                let off = Self::commands_with(&yumete_cjk::Flavor {
                    level: yumete_cjk::FlavorLevel::Off,
                    items: Default::default(),
                });
                // The reader's own lines; a key of theirs no longer does what
                // the keymap gave it, and neither does a key they made a group
                // (`[keys.normal.space.f]`), so each column drops both, as the
                // palette does — under that column's keymap, since a
                // `[keys.vim.normal]` line changes nothing under helix.
                let own = self.normal_lines_in_force();
                let keymap_of = |vim: bool| match vim {
                    true => yumete_cjk::KeyPreset::Vim,
                    false => yumete_cjk::KeyPreset::Helix,
                };
                let other = keymap_of(!vim_now);
                let (own_other, tree_other) = (self.normal_lines_of(other), self.normal_tree_of(other));
                let taken = |run: &str, vim: bool| match vim == vim_now {
                    true => own.contains_key(run) || self.normal_tree.opens(run),
                    false => own_other.contains_key(run) || tree_other.opens(run),
                };
                let keys_of = |docs: &[DocCommand], name: &str, vim: bool| -> Vec<Vec<String>> {
                    docs.iter()
                        .find(|(n, ..)| *n == name)
                        .map(|(_, _, helix, vim_keys, _)| {
                            let keys = if vim { vim_keys } else { helix };
                            keys.iter().filter(|k| !taken(&k.concat(), vim)).cloned().collect()
                        })
                        .unwrap_or_default()
                };
                // One key at a time, a space between: `z C-d`, `Space Space`.
                let spelt = |keys: &[String]| -> String {
                    keys.iter().map(|k| yumete_cjk::actions::spell(k).trim().to_string()).collect::<Vec<_>>().join(" ")
                };
                // A key with a backtick in it needs a longer fence.
                let code = |text: String| match text.contains('`') {
                    true => format!("`` {text} ``"),
                    false => format!("`{text}`"),
                };
                let cell = |keys: Vec<Vec<String>>, plain: Vec<Vec<String>>| -> String {
                    keys.iter()
                        .map(|k| {
                            let mark = if plain.contains(k) { "" } else { "*" };
                            format!("{}{mark}", code(spelt(k)))
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                for action in yumete_cjk::actions::ALL {
                    let (helix, vim) = match action.how {
                        yumete_cjk::actions::How::Command(line) => {
                            let line = format!("`:{line}`");
                            (line.clone(), line)
                        }
                        yumete_cjk::actions::How::Normal => (
                            cell(keys_of(&with, action.name, false), keys_of(&off, action.name, false)),
                            cell(keys_of(&with, action.name, true), keys_of(&off, action.name, true)),
                        ),
                    };
                    let mut yours: Vec<String> = own
                        .iter()
                        .filter(|(_, run)| run.len() == 1 && run[0] == action.name)
                        .map(|(key, _)| code(yumete_cjk::actions::spell(key).trim().to_string()))
                        .collect();
                    yours.sort();
                    listing.push_str(&format!(
                        "| `{}` | {} | {helix} | {vim} | {} |\n",
                        action.name,
                        crate::messages::say(action.help, &[]),
                        yours.join(" "),
                    ));
                }
                listing.push_str(&format!("\n{}\n", say!("keys.actions-flavour-note")));
                let head = format!(
                    "| {} | {} | {} |\n| --- | --- | --- |\n",
                    say!("keys.actions-name"),
                    say!("keys.actions-what"),
                    say!("keys.actions-key")
                );
                // A prompt's, a picker's and a sidebar's, each
                // under the name of its table.
                for place in yumete_cjk::actions::Place::ALL {
                    listing.push_str(&format!("\n### [keys.{}]\n\n{head}", place.name()));
                    for action in place.actions() {
                        let now: Vec<String> = self
                            .keys_in_place(place, action.name)
                            .iter()
                            .map(|keys| format!("`{}`", yumete_cjk::actions::spell(keys)))
                            .collect();
                        listing.push_str(&format!(
                            "| `{}` | {} | {} |\n",
                            action.name,
                            crate::messages::say(action.help, &[]),
                            now.join(" "),
                        ));
                    }
                }
                // **The rules**, the editing model each keymap brings.
                let (helix_rules, vim_rules) = (yumete_cjk::Rules::HELIX.list(), yumete_cjk::Rules::VIM.list());
                listing.push_str(&format!(
                    "\n### {}\n\n{}\n\n| {} | {} | {} | {} |\n| --- | --- | --- | --- |\n",
                    say!("keys.rules-head"),
                    say!("keys.rules-note"),
                    say!("keys.rules-name"),
                    say!("keys.actions-what"),
                    column("helix", !vim_now),
                    column("vim", vim_now),
                ));
                let tick = |on: bool| if on { "✓" } else { "" };
                for ((name, help, helix), (_, _, vim)) in helix_rules.iter().zip(vim_rules.iter()) {
                    listing.push_str(&format!(
                        "| `{name}` | {} | {} | {} |\n",
                        crate::messages::say(help, &[]),
                        tick(*helix),
                        tick(*vim),
                    ));
                }
                self.show_listing(listing, say!("keys.actions-title"));
                Ok(CommandOutcome::Continue)
            }
            // **vim's `:set` words**, after `:settings` or `:settings-buffer`: read as a
            // modeline is read, so they take exactly what a modeline takes (`ft`, `ts`,
            // `sw`, `et`, `tw`) into this buffer, and the file type as one set by hand.
            //
            // **A question is answered**: `:set ts?`, and
            // `:set ts` bare for an option with a value, says `ts=4`, as vim
            // does. A file type nobody knows is said to be one, not an option
            // `:set` does not take.
            Command::VimSet(options) => {
                let mut answers = Vec::new();
                let mut sets = Vec::new();
                for word in options.split_whitespace() {
                    let asked = word.strip_suffix('?');
                    let name = asked.unwrap_or(word);
                    let local = self.current_buffer().local();
                    let answer = match name {
                        "ft" | "filetype" => Some(self.syntax().name().to_string()),
                        "ts" | "tabstop" => Some(self.tab_stop().to_string()),
                        "sw" | "shiftwidth" => Some(self.indent_width().to_string()),
                        "tw" | "textwidth" => Some(local.text_width.unwrap_or(0).to_string()),
                        "et" | "expandtab" | "noet" | "noexpandtab" if asked.is_some() => {
                            let long = name.trim_start_matches("no").len() > 2;
                            answers.push(match (self.tab_spaces(), long) {
                                (true, false) => "et".to_string(),
                                (false, false) => "noet".to_string(),
                                (true, true) => "expandtab".to_string(),
                                (false, true) => "noexpandtab".to_string(),
                            });
                            continue;
                        }
                        _ if asked.is_some() => {
                            self.status = say!("cmd.set-takes", name);
                            return Ok(CommandOutcome::Continue);
                        }
                        _ => None,
                    };
                    match answer {
                        Some(value) => answers.push(format!("{name}={value}")),
                        None => sets.push(word),
                    }
                }
                if sets.is_empty() {
                    self.status = answers.join(" ");
                    return Ok(CommandOutcome::Continue);
                }
                let typed_type = sets.iter().find_map(|w| w.strip_prefix("ft=").or_else(|| w.strip_prefix("filetype=")));
                match typed_type {
                    Some("") if sets.len() == 1 => {
                        self.status = say!("render.markup-is", self.syntax().name());
                        return Ok(CommandOutcome::Continue);
                    }
                    Some(name) if crate::modeline::scan(&[&format!("vim: set ft={name}:")]).syntax.is_none() => {
                        self.status = say!("render.no-such-markup", name);
                        return Ok(CommandOutcome::Continue);
                    }
                    _ => {}
                }
                let options = sets.join(" ");
                let read = crate::modeline::scan(&[&format!("vim: set {options}:")]);
                // **`name=value` that is none of vim's is yumete's to read**:
                // the front end holds the settings, so the word goes there as
                // `:set name value` would, and is refused there as vim's
                // `:set` refuses it when it names no setting either.
                if read.is_empty() && answers.is_empty() && sets.len() == 1 && sets[0].contains('=') {
                    self.settings_target = Some(sets[0].to_string());
                    self.settings_request = true;
                    return Ok(CommandOutcome::Continue);
                }
                if read.is_empty() {
                    self.status = say!("cmd.set-takes", options.trim());
                    return Ok(CommandOutcome::Continue);
                }
                let local = self.current_buffer_mut().local_mut();
                local.tab_stop = read.tab_stop.or(local.tab_stop);
                local.indent_width = read.indent_width.or(local.indent_width);
                local.tab_spaces = read.tab_spaces.or(local.tab_spaces);
                local.text_width = read.text_width.or(local.text_width);
                if let Some(syntax) = read.syntax {
                    self.set_syntax(syntax);
                }
                self.status = say!("cmd.set-took", read.said.join(" "));
                if !answers.is_empty() {
                    self.status = format!("{} {}", self.status, answers.join(" "));
                }
                Ok(CommandOutcome::Continue)
            }
            Command::SetSyntax(name) => {
                match name {
                    // vim's file types too (`typescriptreact`, `markdown.pandoc`),
                    // `:setf` being one of this command's spellings.
                    Some(name) => match crate::syntax::Syntax::parse(&name).or_else(|| crate::modeline::syntax_named(&name)) {
                        Some(syntax) => {
                            self.set_syntax(syntax);
                            self.status = say!("render.markup-is", syntax.name());
                        }
                        None => {
                            self.status = say!("render.no-such-markup", name)
                        }
                    },
                    None => {
                        self.status = say!("render.markup-is", self.syntax().name());
                    }
                }
                Ok(CommandOutcome::Continue)
            }
            // Both are questions only the front end can answer — it is the one
            // holding the IME — so they go out as requests, like `:yume-scheme`.
            Command::YumeStatus => {
                self.scheme_request = Some(String::from("?"));
                Ok(CommandOutcome::Continue)
            }
            // Same channel as `?`, for the same reason: the answer is about
            // the session the front end holds, and only the front end can see
            // it. It comes back as a **buffer** rather than a status line —
            // six layers with their paths do not fit on one row, and a reader
            // chasing 「why is my 宇浩 not being used」 wants to search it and
            // follow the paths with `gf`.
            Command::YumeWhere => {
                self.scheme_request = Some(String::from("where"));
                Ok(CommandOutcome::Continue)
            }
            // The page reads and deletes through the IME the front end holds.
            Command::YumeWords => {
                self.word_page_request = true;
                Ok(CommandOutcome::Continue)
            }
            Command::FileInfo => {
                self.file_info_request = true;
                Ok(CommandOutcome::Continue)
            }
            Command::CharacterInfo => {
                self.show_character_info();
                Ok(CommandOutcome::Continue)
            }
            Command::BuiltinScheme => {
                self.scheme_request = Some(String::from("!"));
                Ok(CommandOutcome::Continue)
            }
            // 上屏方式 is the engine's, so it rides the same channel: a word
            // rather than a sigil, because there is no scheme called `commit:`
            // and a request one can read is worth the four characters.
            Command::YumeCommit(mode) => {
                self.scheme_request = Some(format!("commit:{}", mode.unwrap_or_default()));
                Ok(CommandOutcome::Continue)
            }
            // 字集過濾、排序與整句字集軌 are the engine's too.
            Command::YumeCharset(word) => {
                self.scheme_request = Some(format!("charset:{}", word.unwrap_or_default()));
                Ok(CommandOutcome::Continue)
            }
            Command::YumeCharsetSort(word) => {
                self.scheme_request = Some(format!("charset-sort:{}", word.unwrap_or_default()));
                Ok(CommandOutcome::Continue)
            }
            // 單字派 too; bare is `next`, the step ⌃⇧D takes.
            Command::YumeSingleChar(word) => {
                let word = word.unwrap_or_else(|| "next".to_string());
                self.scheme_request = Some(format!("single-char:{word}"));
                Ok(CommandOutcome::Continue)
            }
            Command::YumeLanes(word) => {
                self.scheme_request = Some(format!("lanes:{}", word.unwrap_or_default()));
                Ok(CommandOutcome::Continue)
            }
            // 候選面板 rides it too, for the same reason: the front end is the
            // one that draws a panel, so it is the one that can be asked not
            // to (Feature #211).
            Command::YumePanel(mode) => {
                self.scheme_request = Some(format!("panel:{}", mode.unwrap_or_default()));
                Ok(CommandOutcome::Continue)
            }
            // 正在打的那一段寫在哪，同上。
            Command::YumeInlinePreedit(mode) => {
                self.scheme_request =
                    Some(format!("inline-preedit:{}", mode.unwrap_or_default()));
                Ok(CommandOutcome::Continue)
            }
            // 每頁幾條 and 輸入預測 ride the same channel as the two above, and
            // for the same reason: the session belongs to the front end.
            Command::YumeMenuSize(n) => {
                self.scheme_request = Some(match n {
                    Some(n) => format!("menu:{n}"),
                    None => String::from("menu:"),
                });
                Ok(CommandOutcome::Continue)
            }
            Command::YumeAutocompletion(on) => {
                self.scheme_request = Some(format!("predict:{}", on.word()));
                Ok(CommandOutcome::Continue)
            }
            // Taken by the front end **after the next frame**: the command
            // line is still open on this one, and a picture of the thing you
            // are debugging with the debugger's own prompt across it is not a
            // picture of the thing.
            Command::Screenshot { shot, force } => self.take_a_picture(shot, force),
            Command::InstalledScheme => {
                self.scheme_request = Some(String::from("~"));
                Ok(CommandOutcome::Continue)
            }
            Command::Yume(want) => {
                // `lang:` for the same reason `commit:` and `panel:` have a
                // prefix: the front end holds the session, and only it knows
                // whether yume holds the keys now (#290), so turning it round
                // is its to do too.
                self.scheme_request = Some(String::from(match want {
                    command::Switch::To(true) => "lang:chinese",
                    command::Switch::To(false) => "lang:off",
                    _ => "lang:toggle",
                }));
                Ok(CommandOutcome::Continue)
            }
            Command::UserTable(path) => {
                // The `=` marks it as a path rather than a scheme tag: the
                // front end holds the IME, and this is the third thing to ask
                // it about the same session.
                self.scheme_request = Some(format!("={path}"));
                Ok(CommandOutcome::Continue)
            }
            Command::Shell { line, interactive } => {
                // `:!` reads `!` as the previous command, as vim's does.
                let line = match interactive {
                    true => match command::expand_bang(&line, self.last_bang.as_deref()) {
                        Some(line) => {
                            self.last_bang = Some(line.clone());
                            line
                        }
                        None => {
                            self.status = say!("shell.no-previous");
                            return Ok(CommandOutcome::Continue);
                        }
                    },
                    // Every shell verb's command is the previous one for the
                    // next `!`: after `:sh make`, `:!!` runs `make`, as the
                    // ghost offers.
                    false => {
                        self.last_bang = Some(line.clone());
                        line
                    }
                };
                self.shell_request = Some(Shell {
                    line,
                    how: if interactive { How::Terminal } else { How::Capture },
                });
                Ok(CommandOutcome::Continue)
            }
            Command::Pipe(line) => {
                // Warning: **鎖住就別跑那條命令**。`!` 是把選區
                // 過一遍外面的程序再**換回來**，而換回來那一下繩子會拒絕——可
                // 命令那時已經跑完了。`!sed -i`、`!git checkout` 這一類有副作用
                // 的，鎖着也照樣生效，而屏幕上寫的是「只讀」。
                //
                // `:sh`/`:!` 不在此列：那兩個是「跑一下給我看」，不碰這一份。
                if self.current_buffer().is_readonly() {
                    self.status = say!("readonly.refused");
                    return Ok(CommandOutcome::Continue);
                }
                self.last_bang = Some(line.clone());
                self.ask_the_shell(line, crate::editor::Put::Replace);
                Ok(CommandOutcome::Continue)
            }
            // **helix 那四個裏的另外三個**：`!` 插在前面、`A-!` 接在
            // 後面、`A-|` 不收輸出。
            Command::Fold => {
                self.fold_selection();
                Ok(CommandOutcome::Continue)
            }
            Command::KeepPipe(line) => {
                self.last_bang = Some(line.clone());
                self.ask_the_shell_to_keep(line);
                Ok(CommandOutcome::Continue)
            }
            Command::PipeInto(line, put) => {
                // Warning: **只有「不收輸出」那一個也要擋只讀**——它不改稿子，可是
                // `:pipe-to` 之外那兩個要往稿子裏插字。鎖住就別跑那條命令，理由
                // 同上面那一段。
                if put != crate::editor::Put::Nowhere && self.current_buffer().is_readonly() {
                    self.status = say!("readonly.refused");
                    return Ok(CommandOutcome::Continue);
                }
                self.last_bang = Some(line.clone());
                self.ask_the_shell(line, put);
                Ok(CommandOutcome::Continue)
            }
            Command::RunInTerminal(line) => {
                self.run_a_program(line, None);
                Ok(CommandOutcome::Continue)
            }
            Command::Lazygit { force } => {
                if !crate::editor::shell::on_path("lazygit") {
                    self.status = say!("shell.lazygit-missing");
                    return Ok(CommandOutcome::Continue);
                }
                // lazygit sees what is on disk: unsaved text would be missing
                // from what it stages and commits.
                let unsaved = self.buffers.iter().filter(|b| b.is_modified() && b.path().is_some()).count();
                if unsaved > 0 && !force {
                    self.status = say!("shell.lazygit-unsaved", unsaved.to_string());
                    return Ok(CommandOutcome::Continue);
                }
                self.run_a_program("lazygit".to_string(), None);
                Ok(CommandOutcome::Continue)
            }
            Command::Yazi => {
                if !crate::editor::shell::on_path("yazi") {
                    self.status = say!("shell.yazi-missing");
                    return Ok(CommandOutcome::Continue);
                }
                // yazi writes what Enter chose to this file and leaves, rather
                // than opening it in an editor of its own.
                //
                // In a folder made for this run and nobody else's: in a temp
                // folder other users share, a file whose name they can guess
                // could be put there, or linked, before yazi writes it.
                let chooser = match crate::editor::shell::own_temp_dir("yazi") {
                    Ok(dir) => dir.join("chosen.txt"),
                    Err(err) => {
                        self.status = say!("shell.cannot-run", err);
                        return Ok(CommandOutcome::Continue);
                    }
                };
                // Opened on the current file, which yazi then has selected.
                let start = match self.current_buffer().path() {
                    Some(path) => path.to_path_buf(),
                    None => self.working_dir(),
                };
                let line = format!(
                    "yazi --chooser-file={} {}",
                    crate::editor::shell::quoted(&chooser.to_string_lossy()),
                    crate::editor::shell::quoted(&start.to_string_lossy())
                );
                self.run_a_program(line, Some(chooser));
                Ok(CommandOutcome::Continue)
            }
            Command::Decimo { args, put } => {
                use crate::editor::Put;
                if self.current_buffer().is_readonly() {
                    self.status = say!("readonly.refused");
                    return Ok(CommandOutcome::Continue);
                }
                let (written, options) = crate::editor::shell::decimo_words(&args);
                let name = match put {
                    Put::Replace => "decimo-replace",
                    Put::Equation => "decimo-append",
                    _ => "decimo",
                };
                // `:decimo` evaluates what is written; the other two the
                // selection, so a written expression there is a mistake.
                let expression = match put {
                    Put::Value => written,
                    _ if !written.is_empty() => {
                        self.status = say!("shell.decimo-selection-only", name);
                        return Ok(CommandOutcome::Continue);
                    }
                    _ => {
                        let (start, end) = self.selection();
                        self.current_buffer().rope().slice(start..end).to_string().trim().to_string()
                    }
                };
                if expression.is_empty() {
                    return Err(EditorError::Command(CommandError::MissingArgument(name)));
                }
                if !crate::editor::shell::on_path("decimo") {
                    self.status = say!("shell.decimo-missing");
                    return Ok(CommandOutcome::Continue);
                }
                let line = format!("decimo {} {options}", crate::editor::shell::quoted(&expression));
                self.ask_the_shell(line.trim_end().to_string(), put);
                Ok(CommandOutcome::Continue)
            }
            Command::Read { what: path, shell, after } => {
                if self.current_buffer().is_readonly() {
                    self.status = say!("readonly.refused");
                    return Ok(CommandOutcome::Continue);
                }
                if self.asks_to_swap_rows(after.as_ref(), line) {
                    return Ok(CommandOutcome::Continue);
                }
                // **Below which line**: the cursor's, or the last one a range
                // named, `0` being above the first (vim's `:0r`). A range
                // written backwards was asked about and swapped, so its last
                // line is its larger end.
                let rope = self.current_buffer().rope();
                let lines = motion::last_line(rope) + 1;
                let below_end = |e: &Self, end: command::Bound| match end {
                    command::Bound::Cursor => Ok(e.cursor_line() + 1),
                    command::Bound::Last => Ok(lines),
                    command::Bound::Mark(name) => e.mark_line(name).map(|line| line + 1),
                    command::Bound::Line(n) if n <= lines => Ok(n),
                    command::Bound::Line(n) => Err(say!("find.no-such-line", n, lines)),
                };
                let below = match after {
                    None | Some(command::Rows::Selection) => Ok(self.cursor_line() + 1),
                    Some(command::Rows::All) => Ok(lines),
                    Some(command::Rows::Span(a, b)) => below_end(self, a).and_then(|a| Ok(a.max(below_end(self, b)?))),
                };
                let below = match below {
                    Ok(below) => below,
                    Err(why) => {
                        self.status = why;
                        return Ok(CommandOutcome::Continue);
                    }
                };
                if shell {
                    self.last_bang = Some(path.clone());
                    self.ask_the_shell(path, crate::editor::Put::Lines(below));
                    return Ok(CommandOutcome::Continue);
                }
                // The name goes into the error, as vim's E484 has it: a bare
                // "No such file or directory" does not say which.
                // In this buffer's encoding first, then as it looks: a Big5 note read into a Big5 chapter.
                let encoding = self.current_buffer().encoding();
                let text = crate::encoding::read_file(&self.here_path(&path), encoding, true).map_err(|e| {
                    EditorError::Io(std::io::Error::new(e.kind(), format!("{path}: {e}")))
                })?;
                // An empty file puts nothing in, not an empty line (vim).
                if text.is_empty() {
                    return Ok(CommandOutcome::Continue);
                }
                // Lines take this file's ending and lose the other file's
                // byte-order mark, as vim reads them: a CRLF file read into an
                // LF one does not leave it with two kinds of line.
                let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
                let ending = self.current_buffer().ending();
                let text = text.replace("\r\n", "\n");
                let text = match ending {
                    "\n" => text,
                    _ => text.replace('\n', ending),
                };
                self.read_in(&text, below, false);
                Ok(CommandOutcome::Continue)
            }
            Command::SubstituteAgain { bare: true, rows: None, .. } if !self.as_vim() => {
                self.execute_now("search")
            }
            Command::SubstituteAgain { bare: true, .. } if !self.as_vim() => Err(EditorError::Command(CommandError::Unknown(line.trim().trim_start_matches(':').to_string()))),
            Command::SubstituteAgain { keep_flags, flags, rows, .. } => {
                if self.asks_to_swap_rows(rows.as_ref(), line) {
                    return Ok(CommandOutcome::Continue);
                }
                self.substitute_again(keep_flags, &flags, rows.unwrap_or(command::Rows::Selection), false);
                Ok(CommandOutcome::Continue)
            }
            Command::Put { register, above, at } => {
                if self.asks_to_swap_rows(at.as_ref(), line) {
                    return Ok(CommandOutcome::Continue);
                }
                self.put_lines_command(register, above, at);
                Ok(CommandOutcome::Continue)
            }
            Command::Delete { register, count, rows } => {
                if self.asks_to_swap_rows(rows.as_ref(), line) {
                    return Ok(CommandOutcome::Continue);
                }
                self.delete_lines_command(register, count, rows);
                Ok(CommandOutcome::Continue)
            }
            Command::Convert(ask) => {
                self.convert(ask);
                Ok(CommandOutcome::Continue)
            }
            // **The preview switches**, read by the state of this
            // document's preview (`page_preview.rs`): `:preview` beside the
            // text with the browser behind it, `-window` without the
            // browser, `-lock` locked or following, `-browser` in the
            // browser.
            Command::Preview(how) => {
                self.preview_switch(how, true);
                Ok(CommandOutcome::Continue)
            }
            Command::PreviewWindow(how) => {
                self.preview_switch(how, false);
                Ok(CommandOutcome::Continue)
            }
            Command::PreviewLock(how) => {
                self.preview_lock(how);
                Ok(CommandOutcome::Continue)
            }
            Command::PreviewBrowser(how) => {
                self.preview_browser(how);
                Ok(CommandOutcome::Continue)
            }
            Command::Redraw => {
                self.redraw = true;
                Ok(CommandOutcome::Continue)
            }
            Command::PreviewVertical(how) => {
                self.preview_vertical = how.over(self.preview_vertical);
                self.status = match self.preview_vertical {
                    true => say!("preview.vertical-on"),
                    false => say!("preview.vertical-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::PreviewTheme(how) => {
                self.preview_theme = how.over(self.preview_theme);
                self.status = match self.preview_theme {
                    true => say!("preview.theme-on"),
                    false => say!("preview.theme-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::PreviewFit(fit) => {
                if let Some(fit) = fit {
                    self.preview_fit = fit;
                }
                self.status = match self.preview_fit {
                    crate::editor::PreviewFit::Width => say!("preview.fit-width"),
                    crate::editor::PreviewFit::Page => say!("preview.fit-page"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetRender(how) => {
                self.set_render(how);
                self.status = match how {
                    Render::Off => say!("render.source"),
                    Render::Basic => say!("render.full"),
                    Render::Full => say!("render.wysiwyg"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::ReportRender => {
                let word = |level: TableLevel| match level {
                    TableLevel::Off => say!("level.off"),
                    TableLevel::Basic => say!("level.basic"),
                };
                // **The three it writes**, not four. `:indent` reports itself
                // — it is not `:render`'s to set, so saying its level here
                // would read as a claim that it is. All three have three
                // levels, ruby too: its middle one is the one the law asks for
                // — know a reading without drawing it.
                let level = |how: Render| match how {
                    Render::Off => TableLevel::Off,
                    Render::Basic => TableLevel::Basic,
                    Render::Full => TableLevel::Basic,
                };
                self.status = say!(
                    "render.is",
                    word(level(self.render)),
                    word(self.table_level),
                    word(level(self.ruby_level()))
                );
                Ok(CommandOutcome::Continue)
            }
            // `:view-hud` sets and reports with the same three sentences: what the
            // level *is* and what it was just changed to are the same fact,
            // and two wordings of it would be two things to keep true.
            Command::SetHud(how) => {
                self.hud = how;
                self.status = hud_says(how);
                Ok(CommandOutcome::Continue)
            }
            Command::ReportHud => {
                self.status = hud_says(self.hud);
                Ok(CommandOutcome::Continue)
            }
            // A measure is only a measure if the rows honour it, so setting
            // one turns wrapping on: `:view-wrap-width 50` says "write to fifty", and
            // fifty columns of text running off the edge is not that.
            Command::SetMargin(want) => {
                match want {
                    Some(margin) => self.set_margin(margin),
                    None => self.status = self.margin_report(),
                }
                Ok(CommandOutcome::Continue)
            }
            Command::SetSentences(how) => {
                self.set_sentences(how.over(self.sentences()));
                Ok(CommandOutcome::Continue)
            }
            // The palette lives in the front end — the core does not know a
            // colour exists — so the request is left here and answered there,
            // the same way `:yume-scheme` reaches the input method.
            Command::Theme { name, mood } => {
                self.theme_request = Some((name, mood));
                Ok(CommandOutcome::Continue)
            }
            Command::Rulers(at) => {
                self.set_rulers(at);
                self.status = match self.rulers.is_empty() {
                    true => say!("rulers.off"),
                    false => say!(
                        "rulers.on",
                        self.rulers.iter().map(usize::to_string).collect::<Vec<_>>().join(" ")
                    ),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::Info(which) => {
                self.set_info_live(which);
                Ok(CommandOutcome::Continue)
            }
            // Rides the same channel, for the same reason: the colours are the
            // front end's and the core does not know one exists.
            Command::ThemeFill(on) => {
                self.fill_request = Some(on);
                Ok(CommandOutcome::Continue)
            }
            // **Takes effect on the next thing said, including this one**
            // (#494), so the confirmation is already in the new language —
            // which is the only way a reader who asked for `en` because they
            // could not read 繁體 gets an answer they can read.
            Command::SayIn(want) => {
                if let Some(language) = want {
                    crate::messages::set_language(language);
                }
                self.status = say!(
                    "ui.language-now",
                    match crate::messages::language() {
                        crate::messages::Language::Traditional => "zht",
                        crate::messages::Language::Simplified => "zhs",
                        crate::messages::Language::English => "en",
                    }
                );
                Ok(CommandOutcome::Continue)
            }
            Command::PasteTable { to, from } => {
                self.paste_table(to, from);
                Ok(CommandOutcome::Continue)
            }
            Command::ConvertTable { to, from } => {
                self.convert_table(to, from);
                Ok(CommandOutcome::Continue)
            }
            Command::SortTable(keys) => {
                self.sort_table(&keys);
                Ok(CommandOutcome::Continue)
            }
            Command::ShowDetail(want) => {
                // Warning: **Flip what the reader said, not what is drawn.**
                // `!self.detail_visible()` also asks whether this cell has a
                // record to draw: on the header or the `| --- |` row it has
                // none, so it is always false there and the switch would only
                // ever go one way.
                //
                // So it turns round what the reader said (`show_detail`), and
                // with nothing said, whether this cell opens it by itself.
                let now = self.show_detail.unwrap_or_else(|| self.detail_opens_here());
                let want = want.over(now);
                self.show_detail = Some(want);
                self.status = match want {
                    true => say!("ui.detail-panel-on"),
                    false => say!("ui.detail-panel-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::Language(verb) => {
                let Some(path) = self.current_buffer().path().map(Path::to_path_buf) else {
                    self.status = say!("language.save-first");
                    return Ok(CommandOutcome::Continue);
                };
                self.language_run = Some(LanguageRun {
                    verb,
                    language: self.current_buffer().syntax().name().to_string(),
                    path,
                });
                Ok(CommandOutcome::Continue)
            }
            Command::Markdown(bit) => {
                self.write_markdown(bit);
                Ok(CommandOutcome::Continue)
            }
            Command::SetTypewriter(want) => {
                self.typewriter = want.over(self.typewriter);
                self.status = match self.typewriter {
                    true => say!("layout.typewriter-on"),
                    false => say!("layout.typewriter-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetFocus(want) => {
                self.focus = want.over(self.focus);
                self.status = match self.focus {
                    true => say!("layout.focus-on"),
                    false => say!("layout.focus-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetMeter(want) => {
                self.meter = want.over(self.meter);
                self.status = match (self.meter, self.reader.available()) {
                    // 平仄 come out of the 拆分表, and an editor without one
                    // would turn the mode on and draw an empty margin. Say
                    // which of the two it is, rather than letting the writer
                    // conclude their poem has no tones in it.
                    (true, false) => say!("layout.meter-no-readings"),
                    (true, true) => say!("layout.meter-on"),
                    (false, _) => say!("layout.meter-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetNote(want) => {
                self.notes = want.over(self.notes);
                self.status = match (self.notes, self.markup_visible()) {
                    // A note is drawn on the page, and `:render off` is the one
                    // setting that says 「draw nothing the file does not
                    // contain」. Turning notes on under it would leave the
                    // writer waiting for a mark that is never coming.
                    (true, false) => say!("layout.note-no-render"),
                    (true, true) => say!("layout.note-on"),
                    (false, _) => say!("layout.note-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetLongLine(want) => {
                // 裸的**報告**，同 `:view-code`：一個數目的「我現在多少」比再一種寫法有用。
                if let Some(upto) = want {
                    self.set_long_line(upto);
                }
                self.status = match self.long_line() {
                    Some(upto) => say!("layout.long-line-on", upto),
                    None => say!("layout.long-line-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetCode(want) => {
                self.code_colours = want.over(self.code_colours);
                let known = crate::code::Language::ALL
                    .iter()
                    .map(|l| l.name())
                    .collect::<Vec<_>>()
                    .join(" ");
                self.status = match self.code_colours {
                    true => say!("layout.code-on", known),
                    false => say!("layout.code-off"),
                };
                // Warning: **A cap that says nothing reads as a broken feature.** A
                // block past it keeps one colour, and 「the colours stop here」
                // is what the reader sees; this is the one place that answers.
                if let Some((lines, most)) = self.code_too_long_here() {
                    self.status =
                        format!("{} — {}", self.status, say!("layout.code-too-long", lines, most));
                }
                Ok(CommandOutcome::Continue)
            }
            Command::OpenSearch(scope) => {
                self.open_search_in(scope, false, false);
                Ok(CommandOutcome::Continue)
            }
            Command::OpenReplace { scope, reshape } => {
                self.open_search_in(scope, true, reshape);
                Ok(CommandOutcome::Continue)
            }
            Command::Sidebar(panel, want) => {
                self.switch_panel(panel, want);
                Ok(CommandOutcome::Continue)
            }
            Command::SetTableNumbers(want) => {
                let on = want.over(self.table_numbers);
                self.table_numbers = on;
                self.status = match on {
                    true => say!("table.column-numbers-on"),
                    false => say!("table.column-numbers-off"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetTableHeader(want) => {
                let now = self.table().map(|view| view.schema.header);
                self.set_table_header(now.map(|now| want.over(now)));
                Ok(CommandOutcome::Continue)
            }
            Command::TableSchema { write } => {
                match write {
                    true => self.write_schema(),
                    false => self.report_schema(),
                }
                Ok(CommandOutcome::Continue)
            }
            Command::TableDelimiter(delimiter) => {
                match delimiter {
                    Some(delimiter) => self.set_table_delimiter(delimiter),
                    None => self.forget_table_delimiter(),
                }
                Ok(CommandOutcome::Continue)
            }
            Command::HideTableColumn { column, hide } => {
                self.hide_table_column(column, hide);
                Ok(CommandOutcome::Continue)
            }
            Command::NewTable { rows, columns } => {
                self.new_table(rows, columns);
                Ok(CommandOutcome::Continue)
            }
            Command::SetTableRules(rules) => {
                if let Some(rules) = rules {
                    self.table_rules = rules;
                }
                self.status = say!("table.column-rules", self.table_rules.name());
                Ok(CommandOutcome::Continue)
            }
            Command::SetTableLevel(level) => {
                // The same body `空格 t o|b|f` runs: the keys are this command
                // with its argument already typed.
                self.ask_for_table_level(level);
                Ok(CommandOutcome::Continue)
            }
            Command::TableWindow => {
                // The same body `空格 t t` runs.
                self.ask_for_the_table_window();
                Ok(CommandOutcome::Continue)
            }
            Command::ReportTableLevel => {
                // **The four 「already …」 sentences are the report.** Each one
                // already says which view this is and which keys the others
                // are on — 「已經是基本表格了——t f 完整，t t 全窗，t o 源碼」 —
                // so asking 「which am I now」 wants exactly them. 全窗 is asked
                // first because it is not a level: it is drawn over whichever
                // one the reader came from.
                self.status = match self.table().is_some_and(|v| v.pane) {
                    true => say!("table.already-the-window"),
                    false => match self.table_level {
                        TableLevel::Off => say!("table.already-off"),
                        TableLevel::Basic => say!("table.already-operated"),
                    },
                };
                Ok(CommandOutcome::Continue)
            }
            Command::ReportIndent => {
                self.status = self.indent_report();
                Ok(CommandOutcome::Continue)
            }
            Command::SetIndentLevel(how) => {
                self.set_indent_level(how);
                self.status = self.indent_report();
                Ok(CommandOutcome::Continue)
            }
            Command::SetRubyLevel(how) => {
                self.set_ruby_level(how);
                self.status = self.ruby_level_report();
                Ok(CommandOutcome::Continue)
            }
            Command::ReportRubyLevel => {
                self.status = self.ruby_level_report();
                Ok(CommandOutcome::Continue)
            }
            Command::SetWheelStep(step) => {
                match step {
                    // Asking is a use of its own: the number is in a config
                    // file the reader may never have written.
                    None => self.status = say!("wheel.is", self.wheel_step),
                    Some(step) => {
                        self.set_wheel_step(step);
                        self.status = say!("wheel.set", self.wheel_step);
                    }
                }
                Ok(CommandOutcome::Continue)
            }
            Command::SetMeasure(None) => {
                self.status = match self.measure() {
                    Some(m) => say!("layout.measure-columns", m),
                    None => say!("layout.measure-window"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetMeasure(Some(measure)) => {
                // **給一個寬度就是折，`0` 也算**。
                //
                // Warning: **不是 `if measure.is_some()`**：那樣 `0`（＝按窗口寬折）
                // 是唯一一個「給了寬度卻可能什麼都不發生」的參數——從不折出發給 `0`，
                // 屏幕一點反應都没有，像是不能禁止折行。
                //
                // **給一個寬度就是折（`0` ＝ 窗口寬）**；`:view-wrap` 翻折與不折，
                // 接着用上次那個寬度。
                self.set_soft_wrap(true);
                self.set_measure(measure);
                self.refresh_goal_column();
                Ok(CommandOutcome::Continue)
            }
            // **竖排那一個自己一條命令**：一個數不許有兩個意思（橫排的行寬、竖排的
            // 一列幾個字）。`view-wrap` 只在橫排生效，`view-wrap-vertical` 只在竖排生效。
            Command::SetZongMeasure(None) => {
                self.status = match self.zong_measure() {
                    Some(m) => say!("layout.zong-measure", m),
                    None => say!("layout.zong-measure-window"),
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetZongMeasure(Some(measure)) => {
                self.set_zong_measure(measure);
                self.refresh_goal_column();
                Ok(CommandOutcome::Continue)
            }
            // **裸寫報現狀**，同別的開關。
            Command::WhichWrap(None) => {
                let now = match self.which_wrap().is_empty() {
                    true => say!("cmd.which-wrap.none"),
                    false => self.which_wrap().to_string(),
                };
                self.status = say!("cmd.which-wrap.now", now);
                Ok(CommandOutcome::Continue)
            }
            Command::WhichWrap(Some(written)) => {
                // 校驗和配置檔那一邊是同一句（`yumete_cjk::read_which_wrap`）。
                // **`off` 清空。** vim 那邊是 `:set whichwrap=`，而一條命令的參數
                // 寫不出空串。
                let (kept, bad) = match written.trim() {
                    "off" => (String::new(), Vec::new()),
                    word => yumete_cjk::read_which_wrap(word),
                };
                if bad.contains(&'s') {
                    self.status = say!("cmd.which-wrap.space");
                    return Ok(CommandOutcome::Continue);
                }
                if !bad.is_empty() {
                    self.status = say!("cmd.which-wrap.bad");
                    return Ok(CommandOutcome::Continue);
                }
                self.set_which_wrap(kept);
                let now = match self.which_wrap().is_empty() {
                    true => say!("cmd.which-wrap.none"),
                    false => self.which_wrap().to_string(),
                };
                self.status = say!("cmd.which-wrap.now", now);
                Ok(CommandOutcome::Continue)
            }
            Command::LineNumbers(mode) => {
                if let Some(mode) = mode {
                    self.line_numbers_chosen = Some(mode);
                }
                let now = self.line_numbers();
                self.status = say!("view.line-numbers", crate::messages::say(match now {
                    crate::editor::LineNumbers::Absolute => "label.line-numbers.absolute",
                    crate::editor::LineNumbers::Relative => "label.line-numbers.relative",
                    crate::editor::LineNumbers::None => "label.line-numbers.none",
                }, &[]));
                Ok(CommandOutcome::Continue)
            }
            Command::SetSoftWrap(want) => {
                // **縱書 has nothing to turn off.** A 縱 is broken by the
                // height of the window, and that is not the writer's to set —
                // `:view-wrap-height` sets the 縱 length, but the switch does
                // not reach it. Taking it anyway and answering
                // 「長段落跑出右邊」 named a right edge this page does not
                // have, and left the reader looking for a change that had not
                // been made.
                if self.layout() == Layout::Vertical {
                    self.status = say!("wrap.vertical-has-no-wrap");
                    return Ok(CommandOutcome::Continue);
                }
                let on = want.over(self.soft_wrap());
                self.set_soft_wrap(on);
                self.refresh_goal_column();
                self.status = if on {
                    say!("wrap.on")
                } else {
                    say!("wrap.off")
                };
                Ok(CommandOutcome::Continue)
            }
            Command::SetScheme(tag) => {
                self.scheme_request = Some(tag);
                Ok(CommandOutcome::Continue)
            }
            Command::YumeAnnotation(word) => {
                self.annotation_request = Some(word);
                Ok(CommandOutcome::Continue)
            }

        }
    }

    /// The question the editor has stopped to ask, if it has (#295).
    ///
    /// The front end draws it and stops drawing everything that answers keys.
    pub fn query(&self) -> Option<&Query> {
        self.query.as_ref()
    }

    /// Answer the open question. Every key comes here while one stands.
    ///
    /// A key that is not one of the choices **leaves the question standing**
    /// rather than falling through to the manuscript: the one thing a modal
    /// question may never do is let a stray keystroke edit the file behind it.
    /// `Esc` is 「no」 — the same answer the last choice spells out, because a
    /// reader who wants out of a dialog reaches for `Esc` before reading it.
    pub(super) fn answer_query(&mut self, key: Key) {
        let Some(asked) = self.query.take() else { return };
        // **Trashing is the one question every other key answers no to**:
        // the key that asked is a letter a reader may press twice, and
        // `Enter` is pressed by reflex, so nothing but `y` may trash.
        if let Asking::TrashFile { path } = asked.what {
            return self.answer_the_trash(path, key == Key::Char('y'));
        }
        let answer = match key {
            Key::Esc => 'n',
            Key::Char(c) => c.to_ascii_lowercase(),
            _ => {
                self.query = Some(asked);
                return;
            }
        };
        if !asked.choices.iter().any(|a| a.key == answer) {
            self.query = Some(asked);
            return;
        }
        match asked.what {
            // **`R` 動得太多那一問**。没有「看一眼」那一格：
            // 要看的名單就在旁邊，人正站在上面。
            Asking::ReplaceEverywhere => match answer {
                'y' => self.replace_what_was_asked(),
                _ => {
                    self.forget_the_file_it_asked_about();
                    self.status = say!("search.replace-all-stopped");
                }
            },
            // **撤回一次跨檔替換，也要先問**：改動不止一個緩衝或檔，就要確認。
            Asking::UndoTheReplace => match answer {
                'y' => self.take_the_replacement_back(None),
                // 「只撤銷這一個」＝眼前這一份（`Editor::this_file_in_the_batch`）。
                'o' => {
                    let one = self.current_buffer().id();
                    self.take_the_replacement_back(Some(one));
                }
                // 不撤銷：那一批留在案上，下一下 `u` 還撤得回來。
                _ => {}
            },
            // **替換做到一半按了 `Esc`**。三條路：留着、全撤回、
            // 接着做。`Esc` 本身在這裏是「不中止」——`answer_query` 把 `Esc` 讀成
            // `n`，而這一扇的 `n` 正是「繼續替換」，所以按順手了也不會把一趟做了
            // 一半的替換丟在那裏。
            Asking::AbortTheReplace => match answer {
                'y' => self.stop_replacing(true),
                'u' => self.stop_replacing(false),
                _ => self.go_on_replacing(),
            },
            // 一顆按鈕的窗，按了就關——它不問什麼，只是不讓那句話從狀態欄滑過去。
            Asking::ReplaceUndoneInPart => {}
            // Answered before the choices are read, above.
            Asking::TrashFile { .. } => {}
            // **A character the file's encoding cannot hold**: three answers,
            // `u` UTF-8, `w` write anyway, `n` not.
            Asking::Unencodable { how, force, then } => {
                let references = match answer {
                    'u' => false,
                    'w' => true,
                    _ => {
                        self.status = say!("encoding.not-saved");
                        return;
                    }
                };
                match self.answer_unencodable(how, force, references) {
                    Ok(Wrote::Asked) => {}
                    Ok(_) => {
                        let went = match then {
                            Some(Then::Quit(force)) => self.quit(force),
                            Some(Then::WriteAll(force)) => self.write_all_forcing(force),
                            Some(Then::WriteQuitAll(force)) => self.write_quit_all(force),
                            None => Ok(CommandOutcome::Continue),
                        };
                        match went {
                            Ok(CommandOutcome::Quit) => self.quit_from_binding = true,
                            Ok(_) => {}
                            Err(err) => self.status = err.to_string(),
                        }
                    }
                    Err(err) => self.status = err.to_string(),
                }
            }
            Asking::OversizeWrite { path } => match answer {
                // Yes: the same save, with the gate already answered.
                'y' => {
                    // One write, with the gate already answered. Scoped to this
                    // call: leaving it set would wave through the *next* save
                    // too, and the next save is a different question.
                    self.oversize_answered = true;
                    let _ = self.write_forcing(path.as_deref(), false);
                    self.oversize_answered = false;
                }
                // 檢視區別 **abandons the save**. Nothing is written, and the
                // buffer is left exactly as it was — which is the point: the
                // reader is going to look at what changed and decide again.
                'd' => self.diff_with_file(None),
                _ => self.status = say!("write.oversize-stopped"),
            },
            // **恢復分兩問**。第一問在開檔那一刻擺出來，
            // 「暫時不管」之後 `:recover` 再擺一次同樣三個；選了「恢復」就接第
            // 二問——`answer_query` 已經 `take()` 走了第一問，所以這裏直接把第
            // 二問放上去就接得上，不必另加機關。
            Asking::RecoverDraft => match answer {
                'y' => self.query = self.recover_confirm_query(),
                // Warning: **鎖住的時候這一格也不許按**。`y` 那一條路有
                // `refuse_readonly`，這一條也要問，不然鎖着的那一趟裏**唯一按得動的是
                // 毀掉那一格**——被告知「只讀，撿不
                // 了」的人去按 `d` 清掉那個提醒，是很順的一步。§5.61 把「鎖住」定
                // 成「這一趟不寫盤」，而刪一個檔比寫一個檔更算。
                'd' if self.refuse_readonly() => {}
                'd' => {
                    self.current_buffer_mut().discard_swap();
                    self.status = say!("recover.draft-dropped");
                }
                // 暫時不管：草稿原封不動。**不重說一遍「有草稿」**——面板剛
                // 說過，而人家正是答了那一句（選了 `n`）纔到這裏的。只說怎麼回得去。
                _ => {
                    self.current_buffer_mut().leave_the_draft_alone();
                    self.status = say!("recover.left-for-now");
                }
            },
            Asking::RecoverConfirm => match answer {
                'y' => self.take_the_draft(),
                // 看完再決定——對比開在另一個緩衝裏，稿子一個字没動。
                'd' => self.diff_against_draft(),
                _ => {
                    self.current_buffer_mut().leave_the_draft_alone();
                    self.status = say!("recover.left-for-now");
                }
            },
        }
    }

    /// Whether this `:write` would make the file on disk very much bigger, and
    /// the two sizes if it would (Feature #295).
    ///
    /// **Never on a first save.** A file that is not there yet has no size to
    /// have multiplied, and a writer saving a new chapter is the one person
    /// this must not stop. The buffer is measured in bytes off the rope rather
    /// than by rendering it: the question is about an order of magnitude, and
    /// a line-ending pass would cost a copy of the manuscript to sharpen a
    /// number that is about to be rounded to 「MB」 anyway.
    fn oversize_write(&self, path: Option<&str>) -> Option<(u64, u64)> {
        let target = match path {
            Some(p) => self.here_path(p),
            None => self.current_buffer().path()?.to_path_buf(),
        };
        let was = std::fs::metadata(&target).ok()?.len();
        let now = self.current_buffer().rope().len_bytes() as u64;
        let doubled = was > 0 && now / 2 >= was;
        let jumped = now >= was.saturating_add(OVERSIZE_JUMP);
        (doubled && jumped).then_some((was, now))
    }

    /// **The answer to [`Asking::Unencodable`].** A copy is written in UTF-8
    /// or with references and the buffer is left alone; the buffer's own
    /// file changes the buffer first, so the screen says what the disk will,
    /// and the change is taken back when the save then fails.
    fn answer_unencodable(&mut self, how: Saving, force: bool, references: bool) -> Result<Wrote, EditorError> {
        if let Saving::Copy(path) = &how {
            let target = self.here_path(path);
            let finish = self.insert_final_newline();
            self.current_buffer()
                .write_copy_spilling(&target, force, finish, references)
                .map_err(EditorError::Io)?;
            self.status = say!("buffer.copied-to", target.display());
            return Ok(Wrote::Copied(target));
        }
        let was = self.current_buffer().encoding();
        let revision = self.current_buffer().revision();
        match references {
            // The characters become `&#NNNN;` in one undoable edit, or the
            // next read of the disk would differ from the screen.
            true => {
                let text = self.current_buffer().text();
                self.replace_everything(&crate::encoding::with_references(was, &text));
            }
            false => self.current_buffer_mut().set_encoding(crate::encoding::UTF_8),
        }
        let saved = match &how {
            Saving::As(path) => self.write_as(path, force).map(|_| Wrote::Saved),
            _ => self.write_forcing(None, force),
        };
        if saved.is_err() {
            match references {
                true if self.current_buffer().revision() != revision => self.undo(),
                true => {}
                false => self.current_buffer_mut().set_encoding(was),
            }
        }
        saved
    }

    /// **A save refused for a character its encoding cannot hold** asks what
    /// to do, in the central window; `false` for any other failure.
    fn asked_about_encoding(&mut self, err: &std::io::Error, how: Saving, force: bool) -> bool {
        let Some(found) = err
            .get_ref()
            .and_then(|e| e.downcast_ref::<crate::encoding::Unencodable>())
            .cloned()
        else {
            return false;
        };
        self.status = found.to_string();
        self.query = Some(self.unencodable_query(&found, how, force));
        true
    }

    /// `:write-as <path>`: save under a new name, and stay bound to it.
    fn write_as(&mut self, path: &str, force: bool) -> Result<CommandOutcome, EditorError> {
        let target = self.here_path(path);
        // The same one rule: a file another buffer is holding may only
        // be written by that buffer.
        if let Some(which) = self.buffer_holding(&target) {
            if which != self.current {
                let name = self.buffers[which].display_name();
                self.status = say!("buffer.already-open-elsewhere", name);
                return Ok(CommandOutcome::Continue);
            }
        }
        let self_finish = self.insert_final_newline();
        let before = self.current_buffer().path().map(|p| self.real(p));
        if let Err(err) = self.current_buffer_mut().save_as(target.clone(), force, self_finish) {
            if self.asked_about_encoding(&err, Saving::As(path.to_string()), force) {
                return Ok(CommandOutcome::Continue);
            }
            return Err(EditorError::Io(err));
        }
        // The preview of the file goes with it to its new name.
        self.forget_missing_paths();
        if let Some(before) = before {
            self.carry_previews(&before, &target);
        }
        // 改了名就是換了一份磁碟上的東西，改動條要重問一次（#55）。
        self.refresh_vcs(true);
        self.refresh_blame(true);
        self.status = say!("buffer.saved", self.current_buffer().display_name());
        Ok(CommandOutcome::Continue)
    }

    /// The question a save asks when the file's encoding cannot hold some of
    /// its characters.
    fn unencodable_query(&self, found: &crate::encoding::Unencodable, how: Saving, force: bool) -> Query {
        let name = crate::encoding::name(found.encoding);
        let (line, col, c) = found.first;
        let sample: String = found.sample.iter().map(|c| format!("{c} ")).collect();
        let file = self.current_buffer().display_name();
        Query {
            title: say!("encoding.ask-title", name),
            // One character is named once, not counted and listed again.
            body: match found.count {
                1 => say!("encoding.ask-what-one", file, name, found.count, c, line, col, ""),
                _ => say!("encoding.ask-what", file, name, found.count, c, line, col, sample.trim_end()),
            },
            choices: vec![
                Answer { key: 'u', label: say!("encoding.ask-utf8") },
                Answer { key: 'w', label: say!("encoding.ask-anyway") },
                Answer { key: 'n', label: say!("encoding.ask-no") },
            ],
            what: Asking::Unencodable { how, force, then: None },
            about: None,
        }
    }

    /// The question `:write` asks when [`Self::oversize_write`] says to.
    fn oversize_query(&self, path: Option<&str>) -> Option<Query> {
        let (was, now) = self.oversize_write(path)?;
        let times = now as f64 / was as f64;
        Some(Query {
            title: say!("write.oversize-title"),
            body: say!(
                "write.oversize-what",
                self.current_buffer().display_name(),
                human_size(was),
                human_size(now),
                format!("{times:.1}")
            ),
            choices: vec![
                Answer { key: 'y', label: say!("write.oversize-go") },
                Answer { key: 'd', label: say!("write.oversize-look") },
                Answer { key: 'n', label: say!("write.oversize-no") },
            ],
            what: Asking::OversizeWrite { path: path.map(str::to_string) },
            about: None,
        })
    }

    /// `:wq [path]` and `:x [path]` — save, then leave.
    ///
    /// **`:wq <名字>` means 「save it as this, I am done」.** As `:w <path>`
    /// it would write a *copy* and then refuse to quit, because the chapter
    /// itself would still be unsaved — and a writer with vi's muscle memory reads
    /// that refusal and reaches for `:q!`. So it rebinds, exactly as
    /// `:write-as` does, and the file that is saved is the one the name says.
    ///
    /// `only_if_changed` is what tells `:x` from `:wq`, and it is the whole
    /// difference: a file opened, read and left alone keeps its timestamp.
    /// **A path overrides it** — naming a file is an instruction to write it.
    fn write_then_quit(
        &mut self,
        path: Option<String>,
        only_if_changed: bool,
        force: bool,
    ) -> Result<CommandOutcome, EditorError> {
        // **A sidebar has no file** (vim's, measured): `:x` and `ZZ` close
        // it, writing nothing; `:wq` refuses, as vim's E32. None of them saves
        // the window's file behind it, unseen.
        if self.panel_focus().is_some() {
            if only_if_changed && path.is_none() {
                self.close_this_region(false);
            } else {
                self.status = say!("region.nothing-to-write");
            }
            return Ok(CommandOutcome::Continue);
        }
        // A preview likewise, except that `:x` is `:q` there, and so leaves
        // when no text window is left.
        if self.page_window_has_the_keys() {
            if only_if_changed && path.is_none() {
                return self.quit(false);
            }
            self.status = say!("preview.nothing-to-write");
            return Ok(CommandOutcome::Continue);
        }
        match path.as_deref() {
            Some(path) => {
                let target = self.here_path(path);
                if let Some(which) = self.buffer_holding(&target) {
                    if which != self.current {
                        let name = self.buffers[which].display_name();
                        self.status = say!("buffer.already-open-elsewhere", name);
                        return Ok(CommandOutcome::Continue);
                    }
                }
                // `save_as` does not go through the funnel, so the gate is
                // asked for here too — `:wq 第二章.md` over an existing chapter
                // multiplies it exactly as `:wq` does.
                if !self.oversize_answered {
                    if let Some(ask) = self.oversize_query(Some(path)) {
                        self.query = Some(ask);
                        return Ok(CommandOutcome::Continue);
                    }
                }
                let self_finish = self.insert_final_newline();
                let before = self.current_buffer().path().map(|p| self.real(p));
                if let Err(err) = self.current_buffer_mut().save_as(target.clone(), force, self_finish) {
                    if self.asked_about_encoding(&err, Saving::As(path.to_string()), force) {
                        self.then_after_the_answer(Then::Quit(force));
                        return Ok(CommandOutcome::Continue);
                    }
                    return Err(EditorError::Io(err));
                }
                self.forget_missing_paths();
                if let Some(before) = before {
                    self.carry_previews(&before, &target);
                }
                self.status = say!("buffer.saved", self.current_buffer().display_name());
            }
            None if only_if_changed && !self.current_buffer().is_modified() => {
                self.status = say!("buffer.unchanged-not-written");
            }
            None => {
                // A question standing is not a save, and `:wq` on a save that
                // did not happen would take the manuscript off the screen with
                // the answer still unanswered.
                if matches!(self.write_forcing(None, force)?, Wrote::Asked) {
                    // Asked about the encoding: an answer that saves goes on
                    // to leave, as `:wq` meant.
                    self.then_after_the_answer(Then::Quit(force));
                    return Ok(CommandOutcome::Continue);
                }
            }
        }
        // Saving *this* buffer is not saving the session: another open file may
        // still be dirty, and `:wq` reads as "everything is safe now", so it is
        // held to the same check `:q` is; `:wq!` leaves as `:q!` does.
        self.quit(force)
    }

    /// What the command goes on to do once an encoding question standing
    /// now is answered with a save.
    pub(super) fn then_after_the_answer(&mut self, then: Then) {
        if let Some(Query { what: Asking::Unencodable { then: slot, .. }, .. }) = &mut self.query {
            *slot = Some(then);
        }
    }

    /// Save the active buffer, optionally to a new `path` (save-as).
    pub(super) fn write_current(&mut self, path: Option<&str>) -> Result<Wrote, EditorError> {
        self.write_forcing(path, false)
    }

    /// The same, and `force` writes over a file that changed on disk (`:w!`).
    ///
    /// Returns **what it did**, because the three are different things and the
    /// caller has to be able to tell them apart — not by sniffing the rendered
    /// status line, which differs by language and can be stale.
    pub(super) fn write_forcing(&mut self, path: Option<&str>, force: bool) -> Result<Wrote, EditorError> {
        // **The gate belongs on the path every write takes**, not on one arm of
        // the command match (#306). It was built on `:write` alone and left
        // there deliberately — `:w!` already says 「over whatever is there」 and
        // the other two were 「one line each」 — but the line that multiplies a
        // manuscript is `t F`, and the key a writer reaches for after it is
        // `:wq`. A bang answers a different question anyway: it says overwrite
        // *this file*, not 「a 17× file is what I meant」.
        if !self.oversize_answered {
            if let Some(ask) = self.oversize_query(path) {
                self.query = Some(ask);
                return Ok(Wrote::Asked);
            }
        }
        // 缺的那個行尾補不補（`[editor] insert_final_newline`）——在借出可變那一份
        // 之前先問一次。
        let self_finish = self.insert_final_newline();
        // A buffer with no name of its own takes the one `:w` gives it.
        let how = match path {
            None => Saving::Here,
            Some(p) if self.current_buffer().path().is_some() => Saving::Copy(p.to_string()),
            Some(p) => Saving::As(p.to_string()),
        };
        let saved: Result<Wrote, EditorError> = match path {
            // `:w path` writes a **copy** and stays here; `:w! path` writes it
            // over whatever is already there. Rebinding this buffer to another
            // name is `:write-as`, which says so — `:w chapter-copy.md` must not
            // rebind silently, or every save after it goes to the copy while
            // the chapter itself stays at the version before.
            Some(p) => {
                let target = self.here_path(p);
                match self.buffer_holding(&target) {
                    // Its own file, spelled another way: an ordinary save.
                    Some(which) if which == self.current => {
                        return self.write_forcing(None, force)
                    }
                    // Somebody else's file, and that somebody is holding it in
                    // memory: a copy written here is text they will overwrite
                    // from a buffer that still believes it is clean.
                    Some(which) => {
                        let name = self.buffers[which].display_name();
                        self.status = say!("buffer.already-open-elsewhere", name);
                        return Err(EditorError::Io(std::io::Error::other(
                            self.status.clone(),
                        )));
                    }
                    // A buffer with no name of its own takes this one, as vi
                    // does: there is no manuscript here for the copy to be a
                    // copy *of*, and a scratch buffer that stayed nameless
                    // after `:w 第一章.md` would ask again at the next save.
                    None if self.current_buffer().path().is_none() => self
                        .current_buffer_mut()
                        .save_as(target, force, self_finish)
                        .map(|()| Wrote::Saved)
                        .map_err(EditorError::Io),
                    None => self
                        .current_buffer()
                        .write_copy(&target, force, self_finish)
                        .map(|()| Wrote::Copied(target))
                        .map_err(EditorError::Io),
                }
            }
            None => {
                if self.current_buffer().path().is_none() {
                    return Err(EditorError::NoFileName);
                }
                self.current_buffer_mut()
                    .save_forcing(force, self_finish)
                    .map(|()| Wrote::Saved)
                    .map_err(EditorError::Io)
            }
        };
        // **A character the encoding cannot hold**: nothing was
        // written; ask what to do, in the central window.
        if let Err(EditorError::Io(err)) = &saved {
            if self.asked_about_encoding(err, how, force) {
                return Ok(Wrote::Asked);
            }
        }
        // A save that said nothing was a save you could not tell from a save
        // that did not happen — and the manual has been quoting this line as
        // its example of the command row all along.
        // 寫作進度 is kept from the save, not from the keystroke: what a day
        // holds is what the writer committed to disk that day (Feature #244).
        self.forget_missing_paths();
        let word_list = matches!(saved, Ok(Wrote::Saved)) && self.note_word_list_saved();
        if matches!(saved, Ok(Wrote::Saved)) {
            self.encoding_saved();
            // 改動條：存檔是喊 git 的三個時刻之一（#55）。`force`，因為變的是
            // **磁碟上那一份**而 revision 没動——存檔不是一次編輯。
            self.refresh_vcs(true);
            self.refresh_blame(true);
            self.note_progress();
            // 雙鏈: this file's links read again from the text in memory.
            self.links_note_saved();
            // **A save is when new prose exists** (#448), so it is when 自動認詞
            // is worth asking about again — the front end still holds it to
            // once every few minutes, so saving twice in a row costs nothing.
            self.ask_for_detection();
        }
        match &saved {
            // A saved word list says so itself, and says how many words are in
            // force now — 「存了 words.txt」 alone would leave the reader
            // wondering whether the weeding took effect.
            Ok(Wrote::Saved) if word_list => {}
            Ok(Wrote::Saved) => {
                self.status = say!("buffer.saved", self.current_buffer().display_name())
            }
            Ok(Wrote::Copied(to)) => self.status = say!("buffer.copied-to", to.display()),
            // Unreachable — the gate returns before anything is written — and
            // spelled out rather than lumped in with `Err` so that adding a
            // second question later cannot make this quietly claim a save.
            Ok(Wrote::Asked) => {}
            Err(_) => {}
        }
        saved
    }
}

impl Editor {
    /// **What a switch command would turn round**, for the line under `:` that
    /// says 「現在：開」 before Enter is pressed.
    ///
    /// The line is read the way Enter would read it, so the answer comes from
    /// the same field the command flips and a switch cannot be listed under one
    /// name and looked up under another. `None` for a line that is not a switch,
    /// for a switch with nothing to switch here (a table command away from a
    /// table), and for the two the front end keeps: `:theme-fill` and
    /// `:yume-autocompletion`.
    pub fn switch_state(&self, line: &str) -> Option<bool> {
        let head = line.strip_prefix(':').unwrap_or(line).split_whitespace().next()?;
        Some(match command::parse(head).ok()? {
            Command::ReloadAuto(_) => self.reload_auto,
            Command::SetReadonly(_) => self.current_buffer().is_readonly(),
            Command::SetLayout(None) => self.layout() == Layout::Vertical,
            Command::RenderRuby { dialect, .. } => self.ruby_configured().contains(dialect),
            Command::SetNumberFill(_) => self.number_fill,
            Command::SetDiffGutter(_) => self.diff_gutter,
            Command::SetBlame(_) => self.blame_on,
            Command::DiffFold(_) => self.diff_fold,
            Command::SetHanging(_) => self.hanging,
            Command::Preview(_) | Command::PreviewWindow(_) => self.preview_state_here() != PreviewState::None,
            Command::PreviewLock(_) => self.preview_state_here() == PreviewState::Locked,
            Command::PreviewBrowser(_) => self.browser_shows_here(),
            Command::PreviewVertical(_) => self.preview_vertical,
            Command::PreviewTheme(_) => self.preview_theme,
            Command::SetSentences(_) => self.sentences(),
            Command::SetSoftWrap(_) => self.soft_wrap(),
            Command::ShowDetail(_) => {
                self.table()?;
                self.show_detail.unwrap_or_else(|| self.detail_opens_here())
            }
            Command::SetTypewriter(_) => self.typewriter,
            Command::SetFocus(_) => self.focus,
            Command::SetMeter(_) => self.meter,
            Command::SetNote(_) => self.notes,
            Command::SetCode(_) => self.code_colours,
            Command::SetLineBreaks(_) => self.line_breaks,
            Command::SetCentre(_) => self.centre,
            Command::SetZen(_) => self.zen,
            Command::SetScrollbar(_) => self.scrollbar,
            // The switch is a kind's, so the kind is read too: with none
            // typed yet there is nothing to say.
            Command::SetScrollbarMarks(_) => {
                let kind = line.strip_prefix(':').unwrap_or(line).split_whitespace().nth(1)?;
                match command::parse(&format!("{head} {kind}")).ok()? {
                    Command::SetScrollbarMarks(Some((kind, _))) => self.scrollbar_marks.get(&kind)?,
                    _ => return None,
                }
            }
            Command::SetTableNumbers(_) => self.table_numbers,
            Command::SetTableHeader(_) => self.table()?.schema.header,
            Command::Sidebar(panel, _) => self.showing(Editor::view_of(panel)?).is_some(),
            Command::Genda(crate::genda::Ask::Hint(_)) => self.genda_switches.hint,
            Command::Genda(crate::genda::Ask::Auto(_)) => self.genda_switches.auto,
            Command::Genda(crate::genda::Ask::GoalClean(_)) => self.genda_switches.clean,
            Command::Genda(crate::genda::Ask::Whole(_)) => self.genda_switches.whole,
            _ => return None,
        })
    }
}
