//! The mode, the selection, and the prompt line's own shape (#5).

use super::*;

impl Editor {
    // ---- Modal editing (Feature #5) ---------------------------------------

    /// The current editing mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether a half-finished key is waiting for **a character of the
    /// document** — `f`, `r`, `ms`, `mr` (§5.2.3 ②, #414).
    ///
    /// The front end asks so the IME may run for it: `f` then 中文 opens the
    /// candidate panel, and what is chosen is what `f` looks for. Which
    /// pendings those are is `Pending::wants_the_ime`'s to say; this is
    /// only the door it is asked through.
    ///
    /// Warning: **`mi`/`ma` 不在裏面**：它們等的是物件的名字。
    pub fn wants_the_ime(&self) -> bool {
        self.pending.wants_the_ime()
    }

    /// Whether the next key is read **as the key it is**, in a place that
    /// otherwise takes text: the name of a register after `C-r`, the code
    /// after vim's `C-v`. The front end asks so the IME stays out of it, on
    /// a prompt line as in Insert — composed, `C-r a` would turn `a` into the
    /// first letter of a code and never name register `a`.
    pub fn reads_the_next_key_as_it_is(&self) -> bool {
        matches!(self.pending, Pending::Register | Pending::Literal(_))
    }

    /// A status-line label for the current mode — `None` when the row below
    /// already says it ([`Mode::label`]).
    ///
    /// Three questions in one word, in this order:
    ///
    /// 1. **Where do the keys go?** `PAN.` when a side panel has them, `TBL`
    ///    or `CEL` when a grid does. That is asked first because it is the one with
    ///    teeth: `d` in the results list clears the search word, `d` in the
    ///    page deletes a line of the novel, and both must not read `NORMAL`.
    /// 2. **Is the selection being extended?** `SEL`, the way Helix writes it.
    /// 3. **Otherwise the mode's own word** — three letters.
    ///
    /// **An open picker changes nothing here.** It floats over the page with
    /// everything behind it standing back, status lines included, and its
    /// keys are on the command row; the status line under it goes on saying
    /// what it says of its window. Closing a picker lands in Normal, so
    /// Normal's word is the one that line keeps.
    pub fn mode_label(&self) -> Option<String> {
        let mode = match self.mode {
            Mode::Picker => Mode::Normal,
            mode => mode,
        };
        if mode == Mode::Normal && self.sidebar_focused() {
            return Some("PAN.NOR".to_string());
        }
        // A preview has no caret and no text to dim, so the status line is
        // what says the keys are in it.
        if mode == Mode::Normal && self.page_window_has_the_keys() {
            return Some("PRV".to_string());
        }
        // **覆寫模式報 `REP`**（vim 的 `R`）。vim 寫 `-- REPLACE --`；
        // 這一欄的詞一律三個大寫字母（`NOR` `INS` `SEL`），所以取頭三個。
        //
        // Warning: **這三支不許提前 return**。網格那一層的前綴是在底下加的——各自
        // `return` 一個詞的話，在表格裏按 `v` 報的是 `SEL` 而不是 `CEL.SEL`，鍵在
        // 哪一層那一問當場斷掉。先算出詞，
        // 最後一步統一加前綴，這樣再添一個詞也不會漏。
        // A block reads `SEL` too: it is a selection being grown.
        let growing = (self.extend || self.block.is_some()) && mode == Mode::Normal;
        let word = match (growing, self.overwriting) {
            (true, _) => Some("SEL".to_string()),
            (false, true) if mode == Mode::Insert => Some("REP".to_string()),
            _ => mode.label().map(str::to_string),
        };
        // **A grid prefixes whatever word came out above**, so
        // `REP` and `SEL` come along without this line knowing they exist, and
        // the layer answers 「where are my keys」 the way `PAN.` already
        // does. [`Layer::label`] owns the spelling, including the one
        // two prefixes: `TBL.` at the top layer, `CEL.` in a cell.
        // …and only where the layers are in force: a table drawn into a page
        // of prose is a document, and a document's mode word is the
        // document's.
        match self.layers_here() {
            true => word.map(|w| self.table_layer().label(&w)),
            false => word,
        }
    }

    /// Whether select (extend) mode is active.
    pub fn is_extending(&self) -> bool {
        self.extend
    }

    /// The cursor position in the active buffer, as a character index.
    pub fn cursor(&self) -> usize {
        self.caret()
    }

    /// The current selection as a character range `(start, end)` with
    /// `start <= end`. When `start == end` the selection is collapsed (just the
    /// cursor). Helix treats the cursor as a one-wide selection, so `d` still
    /// deletes the grapheme under a collapsed cursor.
    pub fn selection(&self) -> (usize, usize) {
        if let Some(lines) = self.visual_lines() {
            return lines;
        }
        let (start, end) = (self.mark().min(self.caret()), self.mark().max(self.caret()));
        // The grapheme the cursor sits on is *inside* the selection, as it is
        // in Helix. Without this the block cursor covers a character that an
        // edit would not touch — `f。d` left the 。 behind, `e` never reached
        // the end of its word, and what the screen showed was not what `d` took.
        //
        // Insert mode is the exception: there the cursor is a bar between two
        // graphemes and covers nothing.
        if self.mode == Mode::Insert {
            return (start, end);
        }
        (
            start,
            motion::next_grapheme(self.current_buffer().rope(), end),
        )
    }

    /// **手上有不止一段選區没有。**
    ///
    /// 前端問它是為了一件事：Warning: **多選區下不畫內嵌的 preedit**，用候選
    /// 面板：免得一堆不確定的修改同時落在幾處。
    /// 只給測試：手上等的是不是一個字符（前端問的是 `Pending` 上同名的那一支）。
    #[cfg(test)]
    pub fn wants_the_ime_for_test(&self) -> bool {
        self.wants_the_ime()
    }

    pub fn has_many_selections(&self) -> bool {
        self.sel.is_plural()
    }

    /// **`2/5`: the primary's number and how many selections there are**,
    /// as helix's status line writes it — `None` with only one, where the
    /// count would say nothing.
    pub fn selection_counter(&self) -> Option<(usize, usize)> {
        self.sel
            .is_plural()
            .then(|| (self.sel.primary_index() + 1, self.sel.len()))
    }

    /// **The heads a scrollbar marks**, as a list asked by position: how
    /// many of them stand before the character `at`. Nothing with a single
    /// selection, whose caret the page already shows, and nothing for a text
    /// drawn without the keys, which keeps one selection only. One search
    /// of the selections, never a walk of them.
    pub fn selection_heads_before(&self, at: usize) -> usize {
        match self.marks_its_selections() {
            true => self.sel.heads_before(at),
            false => 0,
        }
    }

    /// The `nth` of the heads [`Self::selection_heads_before`] counts, in
    /// the order of the text.
    pub fn selection_head(&self, nth: usize) -> Option<usize> {
        self.marks_its_selections()
            .then(|| self.sel.head_of(nth))
            .flatten()
    }

    /// Whether the text being drawn has selections to mark on its bar.
    fn marks_its_selections(&self) -> bool {
        self.sel.is_plural() && self.viewing.get().is_none()
    }

    /// **The register a macro is being recorded into**, while it is:
    /// helix's and vim's `@q` mark.
    pub fn recording_register(&self) -> Option<char> {
        self.recording.as_ref().map(|_| self.recording_into)
    }

    /// **主選區以外的那幾段**，各自照 [`Self::selection`] 的辦法撐開一個字素
    /// （#405）。
    ///
    /// Warning: **塌着的那些也要交出來。** 主選區塌着的時候有光標替它說話——橫排是終端自己
    /// 那個，竪排是畫進頁面的反白方塊——而次選區没有光標，它塌着的時候能被看見的只有
    /// 它站的那一格底色。`C` 往下複製出來的那一串空光標全靠這個。
    ///
    /// 只有一段的時候回空，所以在没有人造出第二段之前，畫面一格不動。
    pub fn secondary_selections(&self) -> Vec<(usize, usize)> {
        if !self.sel.is_plural() {
            return Vec::new();
        }
        let rope = self.current_buffer().rope();
        let len = rope.len_chars();
        let insert = self.mode == Mode::Insert;
        self.sel
            .secondaries()
            .map(|one| {
                // Warning: **畫面這一支永遠不許崩**。狀態那一頭已經在
                // `clamp_cursor` 裏收過了，可是「繪製不許 panic」不能靠別人守規矩——
                // 一個指得太遠的下標最壞是畫錯一格，而 `next_grapheme` 拿到它是整個
                // 編輯器退出。
                let (start, end) = one.span();
                let (start, end) = (start.min(len), end.min(len));
                match insert {
                    // **The cell after the gap is drawn too** (as helix draws
                    // every cursor in every mode): a caret is a place between
                    // two characters and has no width, so drawn as itself it
                    // would be nothing at all, and a second cursor would vanish
                    // the moment you pressed `i`. One past the end
                    // of the file is the cell after the last character.
                    true => {
                        let head = one.head.min(len);
                        let cell = match head < len {
                            true => motion::next_grapheme(rope, head),
                            false => len + 1,
                        };
                        (start, end.max(cell))
                    }
                    false => (start, motion::next_grapheme(rope, end)),
                }
            })
            .collect()
    }

    /// The half-open range the cursor and anchor literally span, before the
    /// cursor's own grapheme is added. What motions and the caret work in.
    pub(super) fn span(&self) -> (usize, usize) {
        (self.mark().min(self.caret()), self.mark().max(self.caret()))
    }

    /// Whether the writer has actually selected a range, rather than merely
    /// standing on a character.
    ///
    /// [`Self::selection`] is never empty — the cursor's own grapheme is always
    /// in it — so it cannot answer this. The renderer needs the difference: a
    /// bare cursor is drawn as a cursor, not as a one-character highlight.
    pub fn has_selection(&self) -> bool {
        self.mark() != self.caret() || self.visual_lines().is_some()
    }

    /// **vim's linewise Visual covers whole lines** while its two ends stand
    /// where they are: from the first line's start to the last one's last
    /// character, as the selection it shows and the one a command reads.
    /// `None` outside it.
    pub(super) fn visual_lines(&self) -> Option<(usize, usize)> {
        if !(self.extend
            && self.vim_lines
            && self.mode == Mode::Normal
            && self.block.is_none()
            && self.viewing.get().is_none()
            && self.as_vim())
        {
            return None;
        }
        let rope = self.current_buffer().rope();
        let len = rope.len_chars();
        let (a, b) = (self.mark().min(len), self.caret().min(len));
        let (first, last) = (rope.char_to_line(a.min(b)), rope.char_to_line(a.max(b)));
        let start = rope.line_to_char(first);
        let last = motion::line_last(rope, rope.line_to_char(last));
        Some((start, motion::next_grapheme(rope, last)))
    }

    /// The text typed so far in Command mode (without the leading `:`).
    pub fn command_line(&self) -> &str {
        &self.command_line
    }

    /// How far into the prompt the caret is, in characters.
    pub fn prompt_caret(&self) -> usize {
        self.command_caret.min(self.command_line.chars().count())
    }

    /// The prompt's text up to the caret — what the front end measures to put
    /// the terminal's cursor in the right cell.
    pub fn prompt_before_caret(&self) -> String {
        self.command_line
            .chars()
            .take(self.prompt_caret())
            .skip(self.prompt_hidden())
            .collect()
    }

    /// How many characters at the start of the line the label stands for: the
    /// `!` of a `:!` line, which `Shell:` says instead, so the
    /// line does not read as bash's own `!ls`.
    pub(super) fn prompt_hidden(&self) -> usize {
        match self.mode == Mode::Command && self.command_line.trim_start().starts_with('!') {
            // Characters, not bytes: a full-width space before the `!` is
            // three bytes.
            true => command::shell_start(&self.command_line)
                .map_or(0, |at| self.command_line[..at].chars().count()),
            false => 0,
        }
    }

    /// The prompt's text as it is drawn, after [`Self::prompt_label`].
    pub fn prompt_drawn(&self) -> String {
        match self.prompt() {
            Some((_, text)) => text.chars().skip(self.prompt_hidden()).collect(),
            None => String::new(),
        }
    }

    /// **The shell commands a shell line can guess, the newest first, each
    /// as it ran**, not as typed: after `:!! b` the ghost must not offer
    /// `! b`, which taken and run would be `echo a b b`. This session's last
    /// command is kept expanded and comes first; then the history's shell
    /// lines with no `!` in them.
    fn shell_lines(&self) -> impl Iterator<Item = &str> {
        let earlier = self.command_history.iter().rev().filter_map(|line| {
            let at = command::shell_start(line)?;
            Some(line[at..].trim_start()).filter(|text| !text.is_empty() && !text.contains('!'))
        });
        self.last_bang.as_deref().into_iter().chain(earlier)
    }

    /// **What the word being typed on a shell line can be finished with**
    /// and where that word starts: program names from `$PATH`
    /// for the first word and the first after `|`, `;` or `&`, file names after
    /// it — helix's shell completer. Programs are matched fuzzily and best
    /// first, as helix's are (`gt` finds `git`); files by prefix, as a shell's
    /// are. Not the picker's scorer: it keeps the letters within a short
    /// reach, and `gt` would miss `git`. A program is not offered before its
    /// first letter: the whole of `$PATH` is no list.
    fn shell_choices(&self, line: &str) -> Option<(usize, Vec<String>)> {
        let dir = self.working_dir();
        if let Some((asked, at, answer)) = self.shell_memo.borrow().as_ref() {
            if asked == line && *at == dir {
                return answer.clone();
            }
        }
        let answer = self.shell_choices_now(line);
        *self.shell_memo.borrow_mut() = Some((line.to_string(), dir, answer.clone()));
        answer
    }

    fn shell_choices_now(&self, line: &str) -> Option<(usize, Vec<String>)> {
        const MOST: usize = 200;
        let at = command::shell_start(line)?;
        let rest = &line[at..];
        // The word starts after the last blank a backslash does not keep.
        let mut start = 0;
        let mut kept = false;
        for (i, c) in rest.char_indices() {
            match (kept, c) {
                (true, _) => kept = false,
                (false, '\\') => kept = true,
                (false, c) if c.is_whitespace() => start = i + c.len_utf8(),
                _ => {}
            }
        }
        let word = &rest[start..];
        let before = rest[..start].trim_end();
        let program = before.is_empty() || before.ends_with(['|', ';', '&']);
        let mut out: Vec<String> = match (program, word.is_empty()) {
            (true, true) => Vec::new(),
            (true, false) => {
                let mut scored: Vec<(i64, &String)> = programs_on_the_path()
                    .iter()
                    .filter_map(|name| in_order(name, word).map(|score| (score, name)))
                    .collect();
                // Best first; among equals the shorter, then the alphabet.
                scored.sort_by(|a, b| {
                    b.0.cmp(&a.0)
                        .then(a.1.len().cmp(&b.1.len()))
                        .then(a.1.cmp(b.1))
                });
                scored.into_iter().map(|(_, name)| name.clone()).collect()
            }
            // **Quoted for the shell**, so `my file.txt` is one argument. A
            // backslash before
            // each character the shell would read, as a shell's own
            // completion writes it; what was typed is read the same way.
            (false, _) => self
                .files_starting(&unescape_for_the_shell(word))
                .into_iter()
                .map(|name| escape_for_the_shell(&name))
                .collect(),
        };
        out.truncate(MOST);
        Some((at + start, out))
    }

    /// The files and folders `word` is the start of, folders ending in `/`.
    /// Hidden ones only once a `.` is typed, as a shell's completion does.
    fn files_starting(&self, word: &str) -> Vec<String> {
        let (dir, base) = match word.rfind('/') {
            Some(i) => (&word[..=i], &word[i + 1..]),
            None => ("", word),
        };
        let root = match dir.is_empty() {
            true => self.working_dir(),
            false => self.here_path(dir),
        };
        let Ok(entries) = std::fs::read_dir(root) else {
            return Vec::new();
        };
        let mut out: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let shown = base.starts_with('.') || !name.starts_with('.');
                (shown && name.starts_with(base)).then(|| {
                    let slash = if entry.path().is_dir() { "/" } else { "" };
                    format!("{dir}{name}{slash}")
                })
            })
            .collect();
        out.sort();
        out
    }

    /// **The list a shell line offers**, which one Tab is on, and the drawn
    /// text before the word it completes, for the float to stand under that
    /// word while Tab rewrites it. Drawn the way code completion
    /// is. The ghost may stand beside it: Tab walks this list and never takes
    /// the ghost, which the keys that go forward take.
    pub fn shell_offers(&self) -> Option<(Vec<String>, Option<usize>, String)> {
        if self.mode != Mode::Command {
            return None;
        }
        let asked = self
            .completion
            .as_ref()
            .map_or(self.command_line.as_str(), |(p, _)| p.as_str());
        let (start, list) = self.shell_choices(asked)?;
        let lead = asked[..start].chars().skip(self.prompt_hidden()).collect();
        (!list.is_empty()).then(|| (list, self.completion.as_ref().map(|(_, i)| *i), lead))
    }

    /// Step Tab through [`Self::shell_offers`], writing each over the word.
    /// Whether there was anything to step through.
    pub(super) fn cycle_shell(&mut self, step: isize) -> bool {
        let prefix = match &self.completion {
            Some((prefix, _)) => prefix.clone(),
            None => self.command_line.clone(),
        };
        let Some((start, list)) = self.shell_choices(&prefix) else {
            return false;
        };
        if list.is_empty() {
            return false;
        }
        let n = list.len() as isize;
        let next = match &self.completion {
            Some((_, i)) => (*i as isize + step).rem_euclid(n),
            None if step > 0 => 0,
            None => n - 1,
        } as usize;
        self.command_line = format!("{}{}", &prefix[..start], list[next]);
        self.command_caret = self.command_line.chars().count();
        self.completion = Some((prefix, next));
        true
    }

    /// The ghost of a shell line: the rest of the newest earlier shell
    /// command that what is typed after the verb is a start of. With nothing
    /// typed that is the last one.
    pub(super) fn shell_ghost(&self) -> Option<String> {
        let at = command::shell_start(&self.command_line)?;
        let typed = &self.command_line[at.min(self.command_line.len())..];
        self.shell_lines()
            .find(|line| line.len() > typed.len() && line.starts_with(typed))
            .map(|line| line[typed.len()..].to_string())
    }

    /// The active prompt (Command, Search, Ruby or `::`): what is written
    /// before it and the text typed so far, or `None` when no prompt is open.
    ///
    /// A **string** rather than a character, because `::` is two of them
    /// (#224) and a prompt that drew itself as `:` would be lying about which
    /// of the two lines the next Enter belongs to.
    pub fn prompt(&self) -> Option<(&'static str, &str)> {
        match self.mode {
            Mode::Command => Some((":", &self.command_line)),
            Mode::Lookfor => Some(("::", &self.command_line)),
            // Warning: **正則那一族借這一扇**（#405 Phase 2），所以前面寫的不一定是斜槓。
            // 按下去之後屏幕上那一行要說得出它要做什麼：選出、切開、只留、去掉，四件事
            // 做完的樣子差得很遠。
            Mode::Search => Some((
                match self.sift {
                    Some(what) => what.prefix(),
                    None if self.search_forward => "/",
                    None => "?",
                },
                &self.command_line,
            )),
            Mode::Ruby => Some(("注", &self.command_line)),
            Mode::Value => Some(("", &self.command_line)),
            _ => None,
        }
    }

    /// What to **draw** before the open prompt — the label, not the key (#505).
    ///
    /// [`Self::prompt`] answers with the character that was typed, which is
    /// what the caret arithmetic and the mode checks want and what the tests
    /// read. This is what the reader sees, and for a search it says the word:
    /// helix writes `search:` there, and a lone `/` on an otherwise empty row
    /// says less than the row costs. 「Helix 按下 / 命令行出现了 search:，我們是
    /// 不是可以對齊一下？」
    ///
    /// `:` and `::` keep their colons — those *are* the words, and `:` is the
    /// one prompt whose prefix a reader retypes.
    pub fn prompt_label(&self) -> Option<String> {
        let (prefix, _) = self.prompt()?;
        Some(match self.mode {
            // **提示符自己說通配開着没有**。狀態欄這一行正
            // 被提示符佔着，所以按下 `A-j` 之後說一句是**看不見**的——量過，屏幕
            // 上一個字都不變。一個看不見的開關等於没有開關，所以狀態寫在這一行
            // 自己身上。
            // **A line for the terminal says so**: `!` and the
            // words that run a shell command put `Shell:` where `:` was.
            Mode::Command if command::shell_start(&self.command_line).is_some() => {
                say!("ui.prompt-shell")
            }
            // `s` `S` `A-k` `A-K` borrow this prompt, and say which they are in
            // the reader's language.
            Mode::Search if self.sift.is_some() => match self.sift {
                Some(crate::editor::multi::Sift::Select) => say!("ui.prompt-select"),
                Some(crate::editor::multi::Sift::Split) => say!("ui.prompt-split"),
                Some(crate::editor::multi::Sift::Keep) => say!("ui.prompt-keep"),
                _ => say!("ui.prompt-remove"),
            },
            Mode::Ruby => say!("ui.prompt-ruby"),
            Mode::Value => self.value_label.clone(),
            Mode::Search => match (self.search_forward, self.search.wild) {
                (true, false) => say!("ui.prompt-search"),
                (true, true) => say!("ui.prompt-search-wild"),
                (false, false) => say!("ui.prompt-search-back"),
                (false, true) => say!("ui.prompt-search-back-wild"),
            },
            _ => prefix.to_string(),
        })
    }

    /// What the open prompt is about to complete to — the part not yet typed,
    /// shown after the caret in a lighter ink and adopted with Tab.
    ///
    /// On the command line it is the rest of the best-matching command name; in
    /// a search it is the rest of the last pattern, so repeating a search is a
    /// keystroke rather than retyping it. Empty when there is nothing to guess,
    /// once arguments have started, or once Tab has already picked something —
    /// at that point the line *is* the completion.
    pub fn prompt_ghost(&self) -> String {
        if self.completion.is_some() {
            return String::new();
        }
        // **An empty search prompt already guesses** (#274): the last pattern,
        // in grey. `Enter` on an empty line repeats the last pattern, and the
        // guess *says so* from the first keystroke, so `/⏎` reads as
        // 「再找一次這個」 rather than as a prompt you have to remember what you
        // last put in. Typing narrows it, and the first character that does
        // not match takes it away.
        if self.mode == Mode::Search && self.command_line.is_empty() {
            return self.last_search.clone();
        }
        // **An empty `:` line guesses the last command**, as `/` guesses the
        // last pattern: `Enter` there runs it again, and the grey says which.
        // The settings panel's own line keeps no history.
        if self.mode == Mode::Command && self.command_line.is_empty() && !self.settings_open {
            return self.last_command_here.clone().unwrap_or_default();
        }
        // A shell line guesses an earlier shell command, as `/` guesses the
        // last pattern.
        if self.mode == Mode::Command && command::shell_start(&self.command_line).is_some() {
            return self.shell_ghost().unwrap_or_default();
        }
        // The guess completes the *word* being typed, so a line with arguments
        // on it can still be guessed at: `:yume sch` guesses `eme`.
        let (start, _) = command::complete_at(&self.command_line);
        let typed = &self.command_line[start.min(self.command_line.len())..];
        if typed.is_empty() {
            return String::new();
        }
        let whole = match self.mode {
            // `written()`, the same as Tab writes (`cycle_completion`). A deep
            // match carries its parent — `:sch` is answered with `yume scheme`
            // — and offering the bare `name` guessed `:scheme`, a line that
            // does not parse, while Tab on the same keystroke wrote
            // `:yume-scheme`. Where the parent is not what was typed the guess
            // is now simply not offered, and Tab still says the whole thing.
            Mode::Command => command::complete(&self.command_line)
                .first()
                .map(|e| e.written()),
            Mode::Search => Some(self.last_search.clone()),
            _ => None,
        };
        whole
            .filter(|whole| whole.len() > typed.len() && whole.starts_with(typed))
            .map(|whole| whole[typed.len()..].to_string())
            .unwrap_or_default()
    }

    /// Take the prompt's guess, if there is one.
    pub(super) fn adopt_ghost(&mut self) {
        let drawn = self.prompt_ghost();
        self.command_line.push_str(&drawn);
        self.command_caret = self.command_line.chars().count();
    }

    /// Take the next word of the prompt's guess, with the blanks before it.
    pub(super) fn adopt_ghost_word(&mut self) {
        let drawn = self.prompt_ghost();
        let lead = drawn.len() - drawn.trim_start().len();
        let end = drawn[lead..]
            .find(char::is_whitespace)
            .map_or(drawn.len(), |at| lead + at);
        self.command_line.push_str(&drawn[..end]);
        self.command_caret = self.command_line.chars().count();
    }

    /// The commands to offer for the open command line, and which one Tab has
    /// selected.
    pub fn command_menu(&self) -> (Vec<command::Choice>, Option<usize>) {
        let (rows, _) = self.command_rows();
        (rows, self.completion.as_ref().map(|(_, i)| *i))
    }

    /// **面板畫的那張單子，⇥ 走的也是它**——一張，不是兩張。
    ///
    /// 回來的第二個數是「前面幾條是前綴配中的」，後面那些是猜的。畫的時候照它
    /// 分顏色；⇥ 一路走到底，猜的那幾條也走得到，同 helix 的模糊匹配。
    ///
    /// Warning: **問的是前綴，不是命令行現在那一行**。⇥ 把挑中的寫進命令行，而那一行
    /// 一變，猜出來的就換了一套——按一下 ⇥ 模糊匹配就消失了。helix 同一個
    /// 辦法：它的 ⇥ 改行而不重算那張單子（`Prompt::change_completion_selection`）。
    pub fn command_rows(&self) -> (Vec<command::Choice>, usize) {
        let asked = match &self.completion {
            Some((prefix, _)) => prefix.as_str(),
            None => self.command_line.as_str(),
        };
        let mut rows = command::complete(asked);
        let exact = rows.len();
        // **只在還打着命令名的時候猜**（[`command::still_naming`]）。參數位置、
        // 替換那個形狀、`!`／`/`／`?` 開頭的，都不是名字打了一半。
        if !command::still_naming(asked) {
            return (rows, exact);
        }
        // **先補「名字裏有這個詞」的那幾條**：搜 `:panel` 要看得見
        // `:yume-panel`。命令名
        // 是連字符分段的路徑，打的那個詞配上哪一段都算——這件事是「有或沒有」，
        // 不該交給打分：`panel` 在這張表裏信息量太低，`yume-panel` 過不了
        // `SURE_ENOUGH` 那道門檻。排在前綴那幾條後面，所以畫出來是淡的。
        let named: Vec<&str> = rows.iter().map(|c| c.name).collect();
        rows.extend(
            command::by_segment(asked)
                .into_iter()
                .filter(|c| !named.contains(&c.name)),
        );
        // …然後纔是猜的那一層，它答的是「我忘了它叫什麼」。
        let named: Vec<&str> = rows.iter().map(|c| c.name).collect();
        rows.extend(
            crate::lookfor::guesses(asked)
                .into_iter()
                .filter(|c| !named.contains(&c.name)),
        );
        (rows, exact)
    }

    #[cfg(test)]
    pub(super) fn recorded_keys_for_test(&self) -> String {
        self.last_recorded
            .map(|name| self.held(name))
            .unwrap_or_default()
    }

    /// The current transient status message (may be empty).
    pub fn status(&self) -> &str {
        &self.status
    }

    /// Put a message on the status line (used by the shell for things the core
    /// cannot see, such as the IME's answer to `:chaifen`).
    pub fn set_status(&mut self, message: String) {
        self.status = message;
    }

    /// **一句說完就該走的話**——幾秒之後自己從命令行上下去。
    ///
    /// 不太重要的消息帶一個「顯示時間」，比如幾秒，過了就從命令行消失（比如那個
    /// 「寬度 1/4」），不遮擋按鍵提示。
    ///
    /// 誰該用它：**確認一下剛纔那個按鍵做了什麼**的那一類。邊欄寬了一檔、換了
    /// 一個區——按的人自己看得見結果，那句話只是個回聲。錯誤、問句、以及「這件事
    /// 没做成」不許用：那幾種要一直站在那裏，等人讀到。
    pub(crate) fn murmur(&mut self, message: String) {
        self.status_fades = Some((std::time::Instant::now() + Self::MURMUR, message.clone()));
        self.status = message;
    }

    /// 一句話站多久。
    const MURMUR: std::time::Duration = std::time::Duration::from_secs(3);

    /// 還有多久輪到它走。`None` ＝ 没有欠着的。
    pub fn status_due_in(&self) -> Option<std::time::Duration> {
        let (at, _) = self.status_fades.as_ref()?;
        Some(at.saturating_duration_since(std::time::Instant::now()))
    }

    /// 鐘響了：那句話真還在的話，把它拿下去。
    ///
    /// Warning: **比對過內容纔動手。** 這三秒裏狀態行可能已經被別的事寫過了，而那一句
    /// 不是這個鐘管的。
    pub fn status_tick(&mut self) {
        let Some((at, said)) = self.status_fades.as_ref() else {
            return;
        };
        if std::time::Instant::now() < *at {
            return;
        }
        if self.status == *said {
            self.status.clear();
        }
        self.status_fades = None;
    }

    /// What opening a file had to say, if it had to say anything (#380).
    ///
    /// Taken, not read: the front end clears the status on its way out of
    /// setup — deliberately, so that none of the installation chatter reaches
    /// the first frame — and this is the one line that has to survive that
    /// and be put back. Only a door that *guessed* leaves anything here.
    pub fn take_open_notice(&mut self) -> Option<String> {
        self.open_notice.take()
    }

    /// The 0-based line the cursor is on.
    pub fn cursor_line(&self) -> usize {
        let rope = self.current_buffer().rope();
        rope.char_to_line(self.caret().min(rope.len_chars()))
    }

    /// The 0-based **character** column the cursor is at within its line.
    ///
    /// Not [`Self::cursor_visual_column`], which is cells: this is the column
    /// a drawn run is anchored at, and those are counted in characters the way
    /// `hidden` is (Feature #211).
    pub fn cursor_column(&self) -> usize {
        let rope = self.current_buffer().rope();
        let at = self.caret().min(rope.len_chars());
        at - rope.line_to_char(rope.char_to_line(at))
    }

    /// **光標前面有幾個字** —— 狀態欄那個「字 N」。
    ///
    /// Warning: **這不是 [`Self::cursor_column`]。** 那一支交的是**字符下標**，而兩處
    /// 要的正是下標：內嵌 preedit 擺在第幾個字符上（`set_candidate`），和
    /// `drawn_runs_on_line` 裏那些跨度的比較。這一支交的是**讀者數出來的那個數**，
    /// 一個字素算一個——`葛`＋異體字選擇符是一個字，而 `:count` 的字數也是這麼算的
    /// （原則：嚴格意義上一個字是一個字素簇，不是一個碼位）。
    ///
    /// Warning: **不許從行首數起。** 那一行每幀都問一次，而從行首走到光標是 O(前綴)：
    /// 量過，四百萬字單行上走到行尾每幀多花 70 毫秒，1240 萬字的行按此推是
    /// 210 毫秒。所以長行上從 [`crate::wrap::Widths`] 最近的那條切點起算，剩下那一截
    /// 不到一個 `BLOCK`；短行（四千字以下）索引根本不建，整段走過去也是幾微秒。
    pub fn cursor_grapheme(&self) -> usize {
        let rope = self.current_buffer().rope();
        let at = self.caret().min(rope.len_chars());
        let line = rope.char_to_line(at);
        let head = rope.line_to_char(line);
        let (from, before) = match self.line_widths(rope, line, at - head) {
            Some(index) => {
                let (cut, seen) = index.clusters_before(at - head);
                (head + cut, seen)
            }
            None => (head, 0),
        };
        let tail: String = rope.slice(from..at).to_string();
        before + yumete_cjk::graphemes(&tail).count()
    }

    /// The cursor's visual column (summed display width within its line).
    ///
    /// **The page's column, not the text's** (#374). What is drawn before the
    /// caret is part of where the caret *is*: the space a tab advances over,
    /// the padding that squares a table up. Counting only the characters would
    /// put the readout at 3 while the screen has the caret at 8 — and a caret
    /// standing in a column the page does not have is the one thing #212 says
    /// may never happen.
    ///
    /// A closed fold's line is the exception: its whole text is off the
    /// page, so the page's column is always the first. vim's ruler says the
    /// text's column there (`~` on a fold reads `2,2-1` in nvim),
    /// as it does for a line the fold hides.
    pub fn cursor_visual_column(&self) -> usize {
        let text = motion::visual_column(self.current_buffer().rope(), self.caret());
        let line = self.cursor_line();
        if self.fold_head(line) {
            return text;
        }
        let col = self.cursor_column();
        let drawn: usize = self
            .drawn_runs_on_line(line)
            .iter()
            // A run at the caret's own anchor is the one case that splits:
            // what the writer **typed** stands before the caret, and what is
            // derived — the padding reaching on to the pipe — stands after it.
            .filter(|run| {
                run.column < col || (run.column == col && run.ink == crate::drawn::Ink::Typed)
            })
            .map(|run| yumete_cjk::str_width(&run.text))
            .sum();
        // Warning: **藏起來的那些也要減掉**。這一支加了畫出來的（註號、補齊的格寬），
        // 不減藏起來的（`**`、`(url)`、`[^1]` 的本體）的話，`:render full` 底下報出來
        // 的列號就**比那一行畫出來的還長**。
        //
        // 畫的那一邊問的是 [`crate::wrap::position`]，它**先濾掉藏起來的**再加畫
        // 出來的。兩邊是同一條規矩的兩份推導，只在「什麼都没藏」的時候自然一致
        // （`:render off`/`basic`），所以拿那兩檔試看不出分別。
        // Warning: **没藏東西就別把那一行拿出來**。`line_text` 把一整行物化成
        // `String` 再拆成 `Vec<char>`，而這一支每幀都要問一次——一行 150 萬字的
        // 檔上就是每幀兩次大拷貝（`sample` 指的就是這裏）。藏起來的那一列空著的
        // 時候這筆賬是零，而「空著」正是没開 `:render` 與長行門槛下的常態。
        let hidden = self.hidden_on_line(line);
        let gone: usize = match hidden.is_empty() {
            true => 0,
            false => match self.line_text(line) {
                Some(text) => {
                    let chars: Vec<char> = text.chars().collect();
                    hidden
                        .iter()
                        .map(|&(from, to)| (from.min(col), to.min(col)))
                        .filter(|(from, to)| to > from)
                        .map(|(from, to)| {
                            chars[from.min(chars.len())..to.min(chars.len())]
                                .iter()
                                .map(|&c| yumete_cjk::char_width(c))
                                .sum::<usize>()
                        })
                        .sum()
                }
                None => 0,
            },
        };
        (text + drawn).saturating_sub(gone)
    }

    /// The character under the cursor, for the status line to name.
    ///
    /// At the end of a line — where Insert mode spends most of its time —
    /// there is nothing under the cursor, so the character *before* it is the
    /// answer instead: what a writer wants named is the 字 they are looking at,
    /// and having just typed it counts as looking at it.
    pub fn char_at_cursor(&self) -> Option<char> {
        let rope = self.current_buffer().rope();
        let here = (self.caret() < rope.len_chars()).then(|| rope.char(self.caret()));
        match here {
            Some(c) if c != '\n' && c != '\r' => Some(c),
            _ => (self.caret() > 0)
                .then(|| rope.char(self.caret() - 1))
                .filter(|&c| c != '\n' && c != '\r'),
        }
    }

    /// **一個字簇，不是一個 `char`**——查字典問的就是這個。
    ///
    /// [`char_at_cursor`](Self::char_at_cursor) 答的是一個碼位，而屏幕上的一個
    /// 「字」可以是好幾個：`🈚️` 是 U+1F21A ＋ 變體選擇符，一個帶 IVS 的漢字是
    /// 漢字 ＋ 一個 Plane-14 的標籤。按碼位問，查出來的是那一串的頭一個，而使用
    /// 者指着的是整個。
    ///
    /// 和 `char_at_cursor` 同一條收尾規矩：行末没有字就答前面那一個。
    /// **The hidden character the tinted cell under the caret stands for**
    /// (the Unicode alarm, #252): the zero-width or bidi control just before
    /// the caret, or the odd space the caret is on.
    pub fn alarm_at_cursor(&self) -> Option<char> {
        let rope = self.current_buffer().rope();
        let at = self.sel.head().min(rope.len_chars());
        if let Some(c) = rope
            .get_char(at)
            .filter(|&c| crate::alarm::alarm(c).is_some())
        {
            return Some(c);
        }
        let start = rope.line_to_char(rope.char_to_line(at));
        (start..at)
            .rev()
            .map(|i| rope.char(i))
            .take_while(|&c| crate::alarm::alarm(c) == Some(crate::alarm::Alarm::Hidden))
            .last()
    }

    pub fn grapheme_at_cursor(&self) -> Option<String> {
        self.grapheme_here(true)
    }

    /// **The character the caret stands on, and only that**: `None` past the
    /// line's last character, on its break, where [`Self::grapheme_at_cursor`]
    /// answers the one before. What the block caret is as wide as: on a
    /// line break it is one cell, whatever came before it.
    pub fn grapheme_under_caret(&self) -> Option<String> {
        self.grapheme_here(false)
    }

    fn grapheme_here(&self, or_the_one_before: bool) -> Option<String> {
        // **An empty cell holds no character to name**. In the grid the
        // caret's position in an empty cell is the delimiter's, which would
        // read 「this cell holds `,`」. The line's own rule
        // below — 「no character at the end of the line, so answer the one
        // before it」 — is the prose page's, where the character before is on
        // the same line; here it is in the cell next door.
        if self.grid_has_the_pane() {
            if let Some((from, to)) = self.cell_here() {
                if self.caret() >= to && to <= from {
                    return None;
                }
            }
        }
        // A cursor a closed fold hides is on its own line, as the status
        // line's Ln and column already say.
        let caret = match self.viewing.get() {
            None => self.hidden_place().unwrap_or(self.caret()),
            Some(_) => self.caret(),
        };
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(caret.min(rope.len_chars()));
        let start = rope.line_to_char(line);
        let text = rope.line(line).to_string();
        let text = text.trim_end_matches(['\n', '\r']);
        // 行裏的第幾個字符 → 它落在哪一個字簇上。走過去而不是切片，因為字簇的
        // 邊界不在字符上。
        let want = caret.saturating_sub(start);
        let mut at = 0usize;
        let mut last: Option<&str> = None;
        for g in yumete_cjk::graphemes(text) {
            let n = g.chars().count();
            if want < at + n {
                return Some(g.to_string());
            }
            at += n;
            last = Some(g);
        }
        // 走到了行尾（或者空行）：答前面那一個，同 `char_at_cursor`。
        last.filter(|_| or_the_one_before).map(str::to_string)
    }
}

/// Every program on `$PATH`, read once (helix reads it once too).
fn programs_on_the_path() -> &'static [String] {
    static PROGRAMS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    PROGRAMS.get_or_init(|| {
        let Some(path) = std::env::var_os("PATH") else {
            return Vec::new();
        };
        let mut names: Vec<String> = std::env::split_paths(&path)
            .filter_map(|dir| std::fs::read_dir(dir).ok())
            .flatten()
            .flatten()
            .filter(|entry| {
                entry
                    .file_type()
                    .is_ok_and(|t| t.is_file() || t.is_symlink())
            })
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        names.dedup();
        names
    })
}

/// **How well `name` holds the letters of `typed` in order**, or `None` when it
/// does not: a plain fuzzy match, as helix's program completion is. Letters
/// next to each other, at the start, or after a `-` `_` `.` score more; a gap
/// costs two points a letter. Case folds unless `typed` has a capital (smart case).
pub(super) fn in_order(name: &str, typed: &str) -> Option<i64> {
    let fold = !typed.chars().any(char::is_uppercase);
    let same = |a: char, b: char| match fold {
        true => a.to_lowercase().eq(b.to_lowercase()),
        false => a == b,
    };
    let hay: Vec<char> = name.chars().collect();
    let mut score = 0i64;
    let mut from = 0usize;
    let mut last: Option<usize> = None;
    for want in typed.chars() {
        let at = (from..hay.len()).find(|&i| same(hay[i], want))?;
        score += match last {
            Some(prev) if at == prev + 1 => 10,
            Some(prev) => -2 * (at - prev - 1) as i64,
            None => -2 * at as i64,
        };
        if at == 0 {
            score += 15;
        } else if matches!(hay[at - 1], '-' | '_' | '.') {
            score += 8;
        }
        last = Some(at);
        from = at + 1;
    }
    Some(score)
}

/// A file name as a shell reads it back: a backslash before each character
/// the shell would otherwise take as its own. `~` and `/` are left, so a
/// typed `~/` still expands.
fn escape_for_the_shell(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_whitespace() || "\\'\"$`!*?[](){}&;|<>#".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// What [`escape_for_the_shell`] wrote, read back.
fn unescape_for_the_shell(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::in_order;

    /// Programs match the way helix's do: the letters in order, anywhere.
    #[test]
    fn program_names_match_in_order_anywhere() {
        assert!(in_order("git", "gt").is_some(), "gt finds git");
        assert!(in_order("git", "tg").is_none(), "out of order does not");
        assert!(
            in_order("gtester", "gt") > in_order("git", "gt"),
            "together beats apart"
        );
        // A long gap costs what the `-` before the `t` gains, and a tie goes
        // to the shorter name when the list is sorted.
        assert!(
            in_order("git", "gt") >= in_order("gpgme-tool", "gt"),
            "a long gap costs"
        );
        assert!(
            in_order("Git", "G").is_some() && in_order("git", "G").is_none(),
            "smart case"
        );
    }
}
