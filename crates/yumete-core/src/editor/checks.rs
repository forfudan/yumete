//! `:check` — the four questions a person cannot answer by eye (#296).
//!
//! Five commands that all do the
//! same thing in five subjects: walk the whole document, and hand back a
//! **results buffer** in the shape `gf` already reads — the 拆分表
//! (`:table-check`), the 用詞 groups (#233), the crutch words (`:word-habit`,
//! #242), the 標點 nothing closes (#238), and the 字集 a typesetter will not
//! have (#240).
//!
//! A child module of `editor`, so `Editor`'s private fields and the free
//! functions beside it are reachable here.

use super::*;

impl Editor {
    /// Look the whole table over and list what is wrong (`:table-check`).
    ///
    /// Four questions a person asks of a 拆分表 and cannot answer by eye at
    /// 123,380 rows: is any row's name used twice, does every component named
    /// have a row, is any row the wrong width, and is any character outside the
    /// declared code space. The answer is a **results buffer** in the shape
    /// `gf` already reads, because that is the shape every answer in this
    /// editor has.
    pub(super) fn check_table(&mut self) {
        let Some(view) = self.table() else {
            self.status = say!("table.not-in-a-table");
            return;
        };
        let separator = view.separator;
        // **The table the cursor is in** (#283). A `.csv` is one table and the
        // file's bounds are its bounds; a document is as many tables as
        // somebody typed, and checking the file meant reading every paragraph
        // in it as a row 「寬度不對」. The schema comes from the same place as
        // the bounds do, so the two can never disagree.
        let (first_line, last_line) = match view.bounds {
            Bounds::WholeFile => (0, motion::last_line(self.current_buffer().rope())),
            _ => match self.prose_region() {
                Some(region) => (region.first, region.last),
                None => {
                    self.status = say!("table.not-in-a-table");
                    return;
                }
            },
        };
        let Some(schema) = self.schema_here().map(|s| s.into_owned()) else {
            self.status = say!("table.not-in-a-table");
            return;
        };
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.current_buffer().display_name());
        let key_at = schema.key.as_deref().and_then(|k| schema.index_of(k));
        let want = schema.columns.len();
        let rope = self.current_buffer().rope();
        // The rule row is punctuation, not a row — it is the one line in a
        // Markdown table that is *meant* to hold nothing but dashes.
        let rule = self.table().and_then(|v| match v.bounds {
            Bounds::WholeFile => None,
            _ => self.prose_region().and_then(|r| r.rule),
        });
        let last = last_line;
        let first = first_line + usize::from(schema.header);
        let mut found: Vec<String> = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut keys: Vec<String> = Vec::new();
        for line in first..=last {
            let text = rope.line(line).to_string();
            let spans = match separator {
                Separator::Pipe => crate::mdtable::cells(&text),
                Separator::Delimiter(d) => crate::table::cells(&text, d),
            };
            if text.trim().is_empty() || Some(line) == rule {
                continue;
            }
            let cell = |i: usize| {
                spans
                    .get(i)
                    .map(|&s| crate::table::cell_text(&text, s))
                    .unwrap_or_default()
            };
            // **Why the count is wrong, when that is the reason** (#391). A
            // record whose quote runs on is two lines to this grid, and both
            // of them then have the wrong number of columns — reporting that
            // twice and calling it a column count sends its writer looking at
            // the commas. `field_runs_on` knows, so the listing says so too, not
            // only the door the file did not get through.
            let runs_on = match separator {
                Separator::Pipe => false,
                Separator::Delimiter(d) => crate::table::field_runs_on(&text, d),
            };
            if runs_on {
                found.push(say!("chaifen.field-runs-on", line + 1));
            } else if spans.len() != want {
                found.push(say!(
                    "chaifen.wrong-column-count",
                    line + 1,
                    spans.len(),
                    want
                ));
            }
            if let Some(at) = key_at {
                let k = cell(at);
                if !k.is_empty() {
                    if let Some(&was) = seen.get(&k) {
                        found.push(say!("chaifen.duplicate-row-name", line + 1, k, was + 1));
                    } else {
                        seen.insert(k.clone(), line);
                        keys.push(k);
                    }
                }
            }
        }
        // The components second, because answering them needs every key first.
        if found.is_empty() {
            // The rule row was walked past, so it is not one of the rows the
            // count reports either.
            let rows = last + 1 - first - usize::from(rule.is_some());
            self.status = say!("table.check-clean", name, rows);
            return;
        }
        found.sort_by_key(|l| {
            l.split(':')
                .nth(1)
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(0)
        });
        let n = found.len();
        let mut listing = String::new();
        for line in &found {
            listing.push_str(line);
            listing.push('\n');
        }
        let mut buffer = Buffer::from_text(&listing);
        buffer.name_as(&say!("chaifen.lint-results", name));
        self.listing_root = self
            .current_buffer()
            .path()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf);
        self.add_buffer(buffer);
        self.set_cursor(0);
        self.status = say!("table.check-problems", n);
    }

    /// The reader's own 用字 groups, from the config (#233).
    pub fn set_usage_groups(&mut self, groups: Vec<String>) {
        self.usage_groups = groups;
    }

    /// `:check-usage` — where the manuscript wrote the other spelling (#233).
    ///
    /// **Not spelling, consistency.** 裏 four hundred times and 裡 three is not
    /// three mistakes — both are correct 漢字 — it is one manuscript that has
    /// not settled, and nothing tells the writer: Word checks 病句, Grammarly
    /// is English, and every spell-checker there is tokenizes on spaces and
    /// sees a chapter as one word. So the question is asked of the document
    /// rather than of a dictionary: a group is reported only when both
    /// spellings are written here, and the one written more is the one it
    /// meant.
    ///
    /// The answer is a jumpable listing, the shape `:grep` and `:table-check`
    /// already use — three hundred slips are not a status line, and `gf` on a
    /// row is how a reader goes and fixes one.
    pub(super) fn check_usage(&mut self) {
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.current_buffer().display_name());
        let text = self.current_buffer().rope().to_string();
        let slips = crate::usage::check(&text, &self.usage_groups);
        if slips.is_empty() {
            self.status = say!("check.usage-clean", name);
            return;
        }
        let n = slips.len();
        let mut listing = String::new();
        for slip in slips.iter().take(LISTING_LIMIT) {
            listing.push_str(&say!(
                "check.usage-slip",
                slip.line + 1,
                slip.written,
                slip.instead,
                slip.written_count,
                slip.instead_count
            ));
            listing.push('\n');
        }
        self.show_listing(listing, say!("check.usage-results", name));
        // The listing stops at `LISTING_LIMIT`; the count must say so, or the
        // status line reports 八百處 over a buffer holding five hundred and the
        // reader believes they have seen them all. `:grep` has always said it.
        self.status = match n > LISTING_LIMIT {
            true => say!("check.usage-too-many", LISTING_LIMIT),
            false => say!("check.usage-found", n),
        };
    }

    /// `:check-names [file|book]` — a name written another way.
    ///
    /// **The other half of [`Self::check_usage`].** That one settles 裏 against
    /// 裡, and it works because both spellings are in a list. A proper name is
    /// in nobody's list — 醉翁亭 is this book's — so the one place it came out
    /// 醉翁停 is invisible to every checker there is. The book *does* know its
    /// names: the wiki's entries and `.yumete/words.txt`, every word of it (the
    /// `# People` and `# Places` headings in that file are comments to the
    /// reader, not sections to the parser). What counts as 「another way」 —
    /// 同音 in one character, 繁简/异体/兼容字 in any — is [`crate::names`].
    ///
    /// **Only when asked, all at once.** Nothing is underlined while typing
    /// and nothing runs behind: a whole book is one walk and one pass, which
    /// is cheap enough to wait for and too much to repeat on every key.
    ///
    /// `book` reads the files the project index reads ([`super::links`]):
    /// open buffers as they stand, the rest from disk, the wiki's own pages
    /// left out — an entry is where a variant is written down on purpose.
    pub(super) fn check_names(&mut self, book: bool) {
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.current_buffer().display_name());
        let mut listed: Vec<String> = self.wiki.by_name.keys().cloned().collect();
        listed.extend(self.own_words.iter().map(str::to_string));
        let names = crate::names::Names::new(&listed);
        if names.is_empty() {
            self.status = say!("check.names-none");
            return;
        }
        // (where it is shown from, text): one entry for this file, one per
        // file of the book.
        let root = self.root();
        let texts: Vec<(Option<String>, String)> = match book {
            false => vec![(None, self.current_buffer().rope().to_string())],
            true => self.book_texts(&root),
        };
        // Warning: **No reading table, no 同音.** Without it the sound rule
        // would be 「one character different」, which in Chinese is most of the
        // vocabulary. The other three reasons need no readings and still run;
        // the status line says which half is skipped.
        let hears = self.reader.available();
        // One lookup per character, not per comparison: the same handful of
        // characters is asked about all the way down a book.
        let sounds: std::cell::RefCell<std::collections::HashMap<char, Option<String>>> =
            Default::default();
        let alike = |a: char, b: char| {
            if !hears {
                return false;
            }
            let say = |c: char| {
                sounds
                    .borrow_mut()
                    .entry(c)
                    .or_insert_with(|| {
                        self.reader
                            .read(&c.to_string())
                            .and_then(|r| r.first().cloned())
                    })
                    .clone()
            };
            match (say(a), say(b)) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            }
        };
        let mut found: Vec<(String, crate::names::Slip)> = Vec::new();
        for (path, text) in &texts {
            for slip in names.check(text, alike) {
                let at = match path {
                    Some(path) => format!("{path}:{}", slip.line + 1),
                    None => (slip.line + 1).to_string(),
                };
                found.push((at, slip));
            }
        }
        let scope = match book {
            true => say!("check.names-book"),
            false => name.clone(),
        };
        let heard = |status: String| match hears {
            true => status,
            false => say!("check.names-without-readings", status),
        };
        if found.is_empty() {
            self.status = heard(say!("check.names-clean", scope));
            return;
        }
        let n = found.len();
        let mut listing = String::new();
        for (at, slip) in found.iter().take(LISTING_LIMIT) {
            let pairs: Vec<String> = slip.pairs.iter().map(|(w, r)| format!("{w}→{r}")).collect();
            let reasons = slip
                .reasons
                .iter()
                .map(|r| {
                    use crate::names::Reason;
                    match r {
                        Reason::Sound => say!("check.names-reason-sound"),
                        Reason::Script => say!("check.names-reason-script"),
                        Reason::Variant => say!("check.names-reason-variant"),
                        Reason::Compat => say!("check.names-reason-compat"),
                    }
                })
                .reduce(|a, b| say!("check.names-and", a, b))
                .unwrap_or_default();
            listing.push_str(&say!(
                "check.names-slip",
                at,
                slip.written,
                slip.name,
                pairs.join(" "),
                reasons
            ));
            listing.push('\n');
        }
        match book {
            true => self.show_listing_under(listing, say!("check.names-results-book"), root),
            false => self.show_listing(listing, say!("check.names-results", name)),
        }
        self.status = heard(match n > LISTING_LIMIT {
            true => say!("check.names-too-many", LISTING_LIMIT),
            false => say!("check.names-found", n),
        });
    }

    /// `:check-spelling [file|book]` — the English words no dictionary has.
    ///
    /// **The Latin half of a Chinese manuscript.** A title, a name, a quoted
    /// line: a typo in them reads past as easily as 醉翁停 does, and no
    /// checker made for Chinese looks at them. What counts as a word, and
    /// what is left alone (code, addresses, acronyms), is [`crate::spell`].
    ///
    /// **Only when asked, all at once**, as [`Self::check_names`]: the
    /// dictionary is unpacked for the one run and dropped after it. The words
    /// of `.yumete/words.txt` are accepted, so a name the book means is
    /// listed there once and is let through from then on; this never writes to it.
    pub(super) fn check_spelling(&mut self, book: bool) {
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.current_buffer().display_name());
        let Some(dict) = crate::spell::dictionary() else {
            self.status = say!("check.spelling-no-dictionary");
            return;
        };
        let accepted = crate::spell::accepted(self.own_words.iter());
        let root = self.root();
        let texts: Vec<(Option<String>, String)> = match book {
            false => vec![(None, self.current_buffer().rope().to_string())],
            true => self.book_texts(&root),
        };
        let words = texts.iter().flat_map(|(path, text)| {
            crate::spell::words(text)
                .into_iter()
                .map(move |(line, word)| {
                    let at = match path {
                        Some(path) => format!("{path}:{}", line + 1),
                        None => (line + 1).to_string(),
                    };
                    (at, word)
                })
        });
        let found = crate::spell::misses(words, |w| {
            crate::spell::is_accepted(&accepted, w) || crate::spell::knows(&dict, w)
        });
        let scope = match book {
            true => say!("check.spelling-book"),
            false => name.clone(),
        };
        if found.is_empty() {
            self.status = say!("check.spelling-clean", scope);
            return;
        }
        let n = found.len();
        let mut listing = String::new();
        for miss in found.iter().take(LISTING_LIMIT) {
            listing.push_str(&say!("check.spelling-miss", miss.at, miss.word, miss.count));
            listing.push('\n');
        }
        match book {
            true => self.show_listing_under(listing, say!("check.spelling-results-book"), root),
            false => self.show_listing(listing, say!("check.spelling-results", name)),
        }
        self.status = match n > LISTING_LIMIT {
            true => say!("check.spelling-too-many", LISTING_LIMIT),
            false => say!("check.spelling-found", n),
        };
    }

    /// `:check-typo [file|book]` — a homophone slip the word list can confirm.
    ///
    /// **[`Self::check_names`] asked of the language instead of the book.**
    /// 再接再勵 is in no word list, and swapping 勵 for 厲, read the same,
    /// gives a 成語 every list has. What counts, and what is left alone by
    /// decision (的/地/得, 在/再, look-alikes, two spellings that are both
    /// words), is [`crate::typo`].
    ///
    /// **It needs 宇浩's tables, both of them**: the 詞頻表 says what is a
    /// common word, the 讀音表 what sounds alike. Without either it says so
    /// and lists nothing, as `:word-habit` does. Only when asked, all at
    /// once, as `:check-names`: the common words are indexed for the one run
    /// and dropped after it.
    pub(super) fn check_typos(&mut self, book: bool) {
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.current_buffer().display_name());
        let root = self.root();
        let texts: Vec<(Option<String>, String)> = match book {
            false => vec![(None, self.current_buffer().rope().to_string())],
            true => self.book_texts(&root),
        };
        let mut listed: Vec<String> = self.wiki.by_name.keys().cloned().collect();
        listed.extend(self.own_words.iter().map(str::to_string));
        let found = {
            let read = |c: char| {
                self.reader
                    .read(&c.to_string())
                    .and_then(|r| r.into_iter().next())
            };
            let words = crate::typo::Segmented(self.segmenter.as_ref());
            let typos = match self.reader.available() {
                true => crate::typo::Typos::new(&words, &read),
                false => None,
            };
            let Some(typos) = typos else {
                self.status = say!("check.typo-no-table", self.words_in_force());
                return;
            };
            let bodies: Vec<&str> = texts.iter().map(|(_, text)| text.as_str()).collect();
            typos.check(&bodies, &listed)
        };
        let scope = match book {
            true => say!("check.typo-book"),
            false => name.clone(),
        };
        if found.is_empty() {
            self.status = say!("check.typo-clean", scope);
            return;
        }
        let n = found.len();
        let mut listing = String::new();
        for (which, typo) in found.iter().take(LISTING_LIMIT) {
            let at = match &texts[*which].0 {
                Some(path) => format!("{path}:{}", typo.line + 1),
                None => (typo.line + 1).to_string(),
            };
            let wanted = typo
                .wanted
                .iter()
                .map(|w| format!("「{w}」"))
                .reduce(|a, b| format!("{a}{}{b}", say!("label.comma")))
                .unwrap_or_default();
            listing.push_str(&say!("check.typo-slip", at, typo.written, wanted));
            listing.push('\n');
        }
        match book {
            true => self.show_listing_under(listing, say!("check.typo-results-book"), root),
            false => self.show_listing(listing, say!("check.typo-results", name)),
        }
        self.status = match n > LISTING_LIMIT {
            true => say!("check.typo-too-many", LISTING_LIMIT),
            false => say!("check.typo-found", n),
        };
    }

    /// Every file of the book, as `(path from the root, text)` in path order.
    ///
    /// The set is the project index's ([`super::links::read_project`]), so
    /// 「the book」 means one thing to `[[…]]`, the links panel and this. An
    /// open buffer is read as it stands, unsaved edits and all, the way `:grep`
    /// reads one.
    fn book_texts(&self, root: &Path) -> Vec<(Option<String>, String)> {
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let here = self.working_dir();
        let open: Vec<(PathBuf, String)> = self
            .buffers
            .iter()
            .filter_map(|b| {
                let path = b.path()?;
                let full = match path.is_absolute() {
                    true => path.to_path_buf(),
                    false => here.join(path),
                };
                Some((real(&full), b.text()))
            })
            .collect();
        // A folder of entries that is the project itself names every chapter
        // an entry; leaving those out would leave out the book.
        let whole = real(root);
        let wiki: Vec<PathBuf> = self
            .wiki
            .sources
            .iter()
            .flat_map(|s| match s {
                crate::wiki::Source::Read { path, .. } => vec![real(path)],
                crate::wiki::Source::Folder { path, files, .. } if real(path) != whole => {
                    files.iter().map(|f| real(f)).collect()
                }
                _ => Vec::new(),
            })
            .collect();
        let mut texts = super::links::read_project(root);
        texts.sort_by(|a, b| a.0.cmp(&b.0));
        texts
            .into_iter()
            .filter_map(|(path, text)| {
                let canon = real(&path);
                if wiki.contains(&canon) {
                    return None;
                }
                let text = open
                    .iter()
                    .find(|(p, _)| *p == canon)
                    .map(|(_, t)| t.clone())
                    .unwrap_or(text);
                let shown = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                Some((Some(shown), text))
            })
            .collect()
    }

    /// `:diagnostics-all` — everything the language servers have said (#53/#54).
    ///
    /// **The sixth member of a family of five**, and it earns the shape without
    /// doing any of the work: the other five walk the document and find things
    /// out, this one only writes down what somebody else already said. What
    /// makes it belong here is the *answer* — a `path:line:` listing `gf`
    /// walks, which is the shape every answer in this editor has.
    ///
    /// Warning: **Every file, not this one.** A server watches a crate and complains
    /// about files nobody has opened; a listing that showed only the current
    /// buffer would hide exactly the errors a person cannot see by scrolling.
    pub(super) fn list_problems(&mut self) {
        // Warning: **響度的名字在這裏寫成四個字面量**，不在 [`crate::problem`] 裏——
        // 那個模組是純數據，而「哪一則文案」是說話這一層的事。文案自檢也只認得
        // `say!` 底下的字面量：寫成一支 `fn tag()` 的話，四則文案在它眼裏是没有
        // 人說過的死條目。
        let loud = |severity: crate::problem::Severity| {
            use crate::problem::Severity;
            match severity {
                Severity::Error => say!("problem.error"),
                Severity::Warn => say!("problem.warn"),
                Severity::Note => say!("problem.note"),
                Severity::Hint => say!("problem.hint"),
            }
        };
        // Owned, because the listing that comes out of this is written back
        // into the editor the list was read from.
        // Warning: **Short paths, or the listing is unreadable.** A server names
        // files absolutely, and an absolute path in a temporary directory is
        // ninety characters that wrap onto a second line — drawn, four
        // complaints fill a page and not one of them can be read at a glance. `gf` still finds them because
        // [`Self::show_listing_under`] tells it which root they are under.
        let root = self.project_root();
        let all: Vec<(String, usize, String, String)> = self
            .problems_listed()
            .into_iter()
            .map(|(path, said)| {
                let short = path.strip_prefix(&root).unwrap_or(path);
                (
                    short.display().to_string(),
                    said.line + 1,
                    loud(said.severity),
                    said.message.replace('\n', " "),
                )
            })
            .collect();
        // **哪個服務器在答，在哪**——頂上一行。
        //
        // Warning: 「乾淨」和「根本没人說過話」在這張單子上長得一模一樣，而這一行
        // 正是分得開它們的那一句：有它就是有人在聽，没有它就是没人在聽。
        let head = self.the_server_line().map(str::to_string);
        let n = all.len();
        if n == 0 {
            // Warning: 「乾淨」和「根本没人說過話」是兩回事，而在第一步裏它們長得一
            // 模一樣：這裏只敢說後一句。等服務器真接上了（L2），開着服務器而一
            // 句話都没有纔說得出「乾淨」。
            self.status = say!("problem.none");
            return;
        }
        let mut listing = String::new();
        if let Some(head) = &head {
            listing.push_str(head);
            listing.push('\n');
        }
        for (path, line, loud, message) in all.iter().take(LISTING_LIMIT) {
            listing.push_str(&say!("problem.one", path, line, loud, message));
            listing.push('\n');
        }
        self.show_listing_under(listing, say!("problem.results"), root);
        self.status = match n > LISTING_LIMIT {
            true => say!("problem.too-many", LISTING_LIMIT),
            false => say!("problem.found", n),
        };
    }

    /// `:word-habit` — the words this manuscript leans on (Feature #242).
    ///
    /// **Sorting a word count says 的.** Every manuscript in the language gives
    /// that answer, and a writer learns nothing from it. So the words are
    /// ranked by how much *more* often this chapter says them than ordinary
    /// prose does — 然後 forty-seven times where prose would have said it
    /// eleven — which is the writer's own tic and is invisible from inside the
    /// draft. The arithmetic, and the three things it deliberately stays quiet
    /// about, are in [`crate::words`].
    ///
    /// **It needs a 詞頻表, and says so when it has none.** The fallback
    /// segmenter gives every 漢字 a word of its own and knows no rates; asked
    /// this question it would either say nothing or report every proper noun in
    /// the book. The answer to 「為什麼一個字都没有」 has to be a sentence, not
    /// an empty listing.
    pub(super) fn habit_words(&mut self) {
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.current_buffer().display_name());
        let text = self.current_buffer().rope().to_string();
        let segment = |line: &str| self.segmenter.segment(line);
        let log_prob = |word: &str| self.segmenter.log_prob(word);
        // 的 is in every table there is, so if the commonest word in the
        // language has no rate then no word does.
        if log_prob("的").is_none() {
            self.status = say!("words.no-table", self.words_in_force());
            return;
        }
        let found = crate::words::habits(&text, &segment, &log_prob);
        if found.is_empty() {
            self.status = say!("words.clean", name);
            return;
        }
        let n = found.len();
        let mut listing = String::new();
        for word in found.iter().take(LISTING_LIMIT) {
            listing.push_str(&say!(
                "words.habit",
                word.line + 1,
                word.word,
                word.count,
                format!("{:.1}", word.ratio)
            ));
            listing.push('\n');
        }
        self.show_listing(listing, say!("words.results", name));
        self.status = match n > LISTING_LIMIT {
            true => say!("words.too-many", LISTING_LIMIT),
            false => say!("words.found", n),
        };
    }

    /// Put a `檔名:行號: …` listing in a buffer of its own and go to it.
    ///
    /// The shape `:grep`, `:table-check` and both `:check` share: `gf` on a row
    /// is how a reader goes and fixes one, and that needs `listing_root` to be the
    /// directory the file it was run on lives in.
    /// **`:version` —— 這一版是哪一版，以及東西都放在哪。**
    ///
    /// Warning: **重點是路徑，不是版本號**。人裝完軟件第一個問題是「我該去改哪個
    /// 文件」。四個地方
    /// 各答一個問題：全局配置「我的設定在哪」、項目配置「這本書自己的設定在哪」、
    /// 數據目錄「我没存的稿子跑哪去了」、日誌「報 bug 要貼哪個檔」。
    ///
    /// **不存在的標「（没有）」**：他要知道那個檔是不是該自己建。
    pub(super) fn show_the_build(&mut self) {
        let shown = |path: Option<std::path::PathBuf>| match path {
            Some(path) => format!("`{}`", path.display()),
            None => say!("version.no-such-file"),
        };
        let global = self.where_config.clone().filter(|p| p.is_file());
        // 項目那一份：核心自己認得 `.yumete` 這個記號，照 `project_root` 同一條規矩。
        let root = self.project_root();
        let local = [
            root.join(".yumete").join("config.toml"),
            root.join(".yumete.toml"),
        ]
        .into_iter()
        .find(|p| p.is_file());
        let data = self.where_data.clone();
        let mut out = format!("# {} {}\n\n", say!("version.title"), self.build);
        out.push_str(&super::files::name_value_table(&[
            (say!("version.keymap"), self.key_preset().name().to_string()),
            (say!("version.config-global"), shown(global)),
            (say!("version.config-local"), shown(local)),
            (say!("version.data"), shown(data.clone())),
            (
                say!("version.log"),
                shown(data.map(|d| d.join("yumete.log"))),
            ),
        ]));
        self.show_listing(out, say!("version.title"));
    }

    pub(super) fn show_listing(&mut self, listing: String, name: String) {
        self.show_listing_as(listing, name, None)
    }

    /// The same, for a listing whose paths are relative to **the project**
    /// rather than to the file the reader was looking at.
    ///
    /// Every other listing is about one manuscript, so 「the directory that
    /// file is in」 is the right root. `:diagnostics-all` is about a whole crate,
    /// and a server names files three directories away — so the root is the
    /// project's, and `gf` has to be told that or it looks in the wrong place.
    pub(super) fn show_listing_under(&mut self, listing: String, name: String, root: PathBuf) {
        self.show_listing_as(listing, name, None);
        self.listing_root = Some(root);
        self.keep_listing_slots();
    }

    /// The same, with a syntax of its own (#499).
    ///
    /// Only `:diff` uses it: its listing carries `[-走了-]{+來了+}`, which is
    /// markup in exactly one place in the program. The other listings are read
    /// as Markdown, which is what they are — a `:check-punct` report quotes the
    /// manuscript's own lines.
    pub(super) fn show_listing_as(
        &mut self,
        listing: String,
        name: String,
        syntax: Option<crate::syntax::Syntax>,
    ) {
        let mut buffer = Buffer::from_text(&listing);
        buffer.name_as(&name);
        // 同 [`Editor::open_report`]：算出來的單子没有檔案，改它改不到任何地方。
        buffer.set_readonly(true);
        buffer.set_computed(true);
        if let Some(syntax) = syntax {
            buffer.set_syntax(syntax);
        }
        self.listing_root = self
            .current_buffer()
            .path()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf);
        // **每一份報告自己說跳到哪**。
        //
        // 一份報告說的是哪一個檔，緩衝區的名字已經寫着，所以行上不抄一遍。行頭那個數字就是去處，這一句把它們收成一張表。
        //
        // Warning: **跨檔的那幾份不受影響**：`:grep` 的行是 `路徑:行:`，行頭不是數
        // 字，這裏記 `0`，`gf` 就落回「讀行上那個檔名」那條老路。`:git-diff`
        // 另有一張（舊稿那一行要跳到它配對的那一行），寫在它自己那一支裏。
        self.listing_jumps = self.current_buffer().path().map(|path| {
            let jumps = listing
                .lines()
                .map(|line| {
                    let digits: String = line
                        .trim_start()
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect();
                    match line.trim_start().chars().nth(digits.len()) {
                        Some(':') => digits.parse().unwrap_or(0),
                        _ => 0,
                    }
                })
                .collect();
            (path.to_path_buf(), jumps)
        });
        let id = buffer.id();
        self.add_buffer(buffer);
        self.set_cursor(0);
        self.keep_as_last_listing(id);
    }

    /// `:check-punct` — the marks a manuscript cannot see (Feature #238).
    ///
    /// **The one that matters is the third.** A half-width comma is ugly and a
    /// `...` is wrong, and both are caught by a careful read. A 「 that never
    /// closes is not: it does not look wrong on the line it is on, and from
    /// there to the end of the chapter every quotation mark means the opposite
    /// of what it says. Nobody proofreading a page finds it, because the page
    /// is fine.
    ///
    /// **Only where it is Chinese.** `3.14`, `1,000`, `README.md` and an
    /// English sentence are full of half-width marks and every one of them is
    /// right; what makes a mark wrong is the 漢字 beside it. See
    /// [`crate::punct`] for the rest of that rule, and for why a 「 left open
    /// at the end of a paragraph may be perfectly correct.
    pub(super) fn check_punct(&mut self) {
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.current_buffer().display_name());
        let text = self.current_buffer().rope().to_string();
        let slips = crate::punct::check(&text);
        if slips.is_empty() {
            self.status = say!("check.punct-clean", name);
            return;
        }
        let n = slips.len();
        let mut listing = String::new();
        for slip in slips.iter().take(LISTING_LIMIT) {
            let at = slip.line + 1;
            listing.push_str(&match slip.kind {
                crate::punct::Kind::HalfWidth => {
                    say!("check.punct-half", at, slip.written, slip.wanted)
                }
                crate::punct::Kind::Ellipsis => {
                    say!("check.punct-ellipsis", at, slip.written)
                }
                crate::punct::Kind::Unclosed => {
                    say!("check.punct-unclosed", at, slip.written, slip.wanted)
                }
                crate::punct::Kind::Unopened => {
                    say!("check.punct-unopened", at, slip.written, slip.wanted)
                }
            });
            listing.push('\n');
        }
        self.show_listing(listing, say!("check.punct-results", name));
        self.status = match n > LISTING_LIMIT {
            true => say!("check.punct-too-many", LISTING_LIMIT),
            false => say!("check.punct-found", n),
        };
    }

    /// `:check-charset` — the characters that are in no standard (#240).
    ///
    /// **The failure this exists to prevent happens after the manuscript
    /// leaves.** A character outside 通用規範/臺灣/香港/古籍 reads perfectly
    /// on the screen it was typed on, because the editor has a font with it;
    /// the typesetter's does not, and it comes back as a box, or as a
    /// substituted glyph in a face that does not match, three weeks later and
    /// once per printing. Nothing in the writing tools asks the question, and
    /// the data to answer it — the 字集 column of the 拆分表 — has been sitting
    /// in the editor since `:yume-scheme`.
    ///
    /// **One line per character, not per occurrence.** A 名字 with a rare 字 in
    /// it appears four hundred times and is *one* decision: keep it, or change
    /// it everywhere. Four hundred rows would bury the other three characters
    /// that are the actual finding. So the listing gives each character its
    /// first place, its count, and the Unicode block it lives in — the block
    /// being the part that predicts whether a font will have it.
    pub(super) fn check_charset(&mut self) {
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.current_buffer().display_name());
        if !self.reader.available() {
            self.status = say!("check.charset-no-data");
            return;
        }
        let text = self.current_buffer().rope().to_string();
        // First line, count, block — keyed by the character, with `order`
        // keeping the sequence they were first written in so that the listing
        // reads down the page the way every other results buffer does.
        let mut seen: std::collections::HashMap<char, (usize, usize, String)> =
            std::collections::HashMap::new();
        let mut order: Vec<char> = Vec::new();
        for (line, body) in text.lines().enumerate() {
            for ch in body.chars() {
                if !is_han(ch) || EVERY_FONT_HAS.contains(&ch) {
                    continue;
                }
                if let Some(entry) = seen.get_mut(&ch) {
                    entry.1 += 1;
                    continue;
                }
                let Some(field) = self.reader.charset(ch) else {
                    // The reader answers 「I have no 字集 data」 the same way for
                    // every character; one no is the whole answer.
                    self.status = say!("check.charset-no-data");
                    return;
                };
                let (tags, block) = split_charset(&field);
                if !tags.is_empty() {
                    continue;
                }
                let block = block.to_string();
                order.push(ch);
                seen.insert(ch, (line, 1, block));
            }
        }
        if order.is_empty() {
            self.status = say!("check.charset-clean", name);
            return;
        }
        let n = order.len();
        let mut listing = String::new();
        for ch in order.iter().take(LISTING_LIMIT) {
            let (line, count, block) = &seen[ch];
            listing.push_str(&say!("check.charset-outside", line + 1, ch, block, count));
            listing.push('\n');
        }
        self.show_listing(listing, say!("check.charset-results", name));
        self.status = match n > LISTING_LIMIT {
            true => say!("check.charset-too-many", LISTING_LIMIT),
            false => say!("check.charset-found", n),
        };
    }
}
