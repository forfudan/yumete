//! 分詞 — where a word ends (#24).
//!
//! The segmenter, the word list a book carries of its own, and the levels
//! that decide how much of it is drawn.

use super::*;

/// **認詞只認得動一本書**。認詞掃的是整份正文，而「正在寫的這一篇」
/// 再長也就幾 MB；一個語料檔走進來，掃它一遍既没有意義，又要把整份物化一次。
const BIGGEST_TO_DETECT: usize = 16 * 1024 * 1024;

impl Editor {
    /// What `:word-mark` says the page shows: `off`, or which way.
    fn word_mark_said(&self) -> String {
        match (self.show_segmentation, self.word_mark) {
            (false, _) => say!("word.tint-off"),
            (true, yumete_cjk::WordMark::Tint) => say!("word.mark-tint"),
            (true, yumete_cjk::WordMark::Ink) => say!("word.mark-ink"),
            (true, yumete_cjk::WordMark::Color) => say!("word.mark-color"),
            (true, yumete_cjk::WordMark::Line) => say!("word.mark-line"),
        }
    }

    // ---- Word segmentation (Feature #24) ----------------------------------

    /// Forget every answer that was worked out with the segmenter in force.
    ///
    /// Where a word ends is an input to two derived answers, not one: the
    /// segmentation overlay **and** the 平仄 margin, which asks the reader for
    /// a *word*'s reading (`了` is `le` in 為了 and `liǎo` in 了解). Both are
    /// kept against a hash of the line's text, and changing the dictionary
    /// changes neither the text nor the hash — so without this a `:view-meter`
    /// turned on before the IME finished loading its dictionary would keep
    /// marking the 了 in 為了 仄 until the line was edited, which is the exact
    /// mistake the feature exists to catch.
    fn forget_the_words(&mut self) {
        self.segment_memo.forget();
        self.meter_memo.forget();
        // The third one is a line further down: the segmenter's own memo of
        // what it cut (#321) is kept against the text as well, and it is what
        // both of the caches above are computed *from*.
        self.word_memo.borrow_mut().clear();
    }

    /// Install the word [`Segmenter`] used by `w`/`b`/`e` and the segmentation
    /// overlay. A [`yumete_cjk::DictionarySegmenter`] groups CJK characters into
    /// words; the default [`yumete_cjk::CategorySegmenter`] treats each as one.
    pub fn set_segmenter(&mut self, segmenter: Box<dyn Segmenter>) {
        self.forget_the_words();
        // The project's own words go on top of whatever was chosen, so the
        // book's names survive a change of dictionary; the memo of what came
        // out goes on top of both (#321), because what it has to remember is
        // the answer the reader actually gets, names merged in and all.
        self.segmenter = Box::new(yumete_cjk::Memo::new(
            Box::new(yumete_cjk::WithWords::new(
                segmenter,
                std::rc::Rc::clone(&self.project_words),
            )),
            std::rc::Rc::clone(&self.word_memo),
        ));
    }

    /// Install the [`Reader`] `:ruby-auto` generates readings from (#234).
    ///
    /// The same shape as [`set_segmenter`](Self::set_segmenter) and for the same
    /// reason: the knowledge is 宇浩's tables, which the front end owns and the
    /// editor never opens.
    pub fn set_reader(&mut self, reader: Box<dyn Reader>) {
        self.reader = reader;
        // The 平仄 in the margin were read off the reader that has just been
        // replaced, and nothing about the *text* changed — so the hash they are
        // kept against would say they are still good.
        self.meter_memo.forget();
    }

    /// Everything `:word` asks — see [`crate::command::WordCommand`].
    ///
    /// **Where one word ends is one subject.** The dictionary decides it, the
    /// colour shows it, the level tunes it; they were three unrelated things to
    /// find out about, and two of them were commands nobody would think to look
    /// for from the third.
    pub(super) fn word_command(
        &mut self,
        what: crate::command::WordCommand,
    ) -> Result<CommandOutcome, EditorError> {
        use crate::command::WordCommand;
        match what {
            WordCommand::Report | WordCommand::List => {
                self.status = say!(
                    "word.status",
                    self.words_in_force(),
                    self.word_level.name(),
                    match self.show_segmentation {
                        true => say!("cmd.on-off.on"),
                        false => say!("hint.close"),
                    }
                );
            }
            WordCommand::Mark(mark) => {
                // Warning: **線 is not on offer on a 縱書 page** (#503). A terminal
                // gives one horizontal rule per cell — the underline — and in
                // 縱書 the Insert caret is that rule (a bar turns with the text,
                // so an underscore is the only thin *horizontal* cursor there
                // is). Two things in one place: 「竖排不能用 line 分词，否则光标
                // 在 insert 模式下就看不出来了」. So it is refused rather than
                // drawn badly, and refused **out loud** — asking for a mark and
                // getting a different one silently is worse than being told.
                if mark == yumete_cjk::WordMark::Line && self.layout() == Layout::Vertical {
                    self.show_segmentation = false;
                    self.status = say!("word.mark-line-not-vertical");
                    return Ok(CommandOutcome::Continue);
                }
                self.word_mark = mark;
                self.show_segmentation = true;
                self.status = self.word_mark_said();
            }
            WordCommand::Unmark => {
                self.show_segmentation = false;
                self.status = self.word_mark_said();
            }
            // **裸的報告，帶參數的纔設**：問得出它現在是哪一種。
            WordCommand::MarkReport => self.status = self.word_mark_said(),
            WordCommand::Reload => {
                // The book's own list, here; the dictionary underneath it is
                // the front end's to build, so it is asked for one.
                //
                // 回話的是前端那一句（`word.lists-reread`）：它兩半一起說。
                self.reload_project_words();
                self.words_request = true;
            }
            WordCommand::Edit => {
                let path = self.project_words_path();
                self.open_word_list(&path)?;
            }
            WordCommand::Global => match self.global_word_list() {
                Some(path) => self.open_word_list(&path)?,
                None => self.status = say!("word.no-data-directory"),
            },
            WordCommand::Habit => {
                self.habit_words();
            }
            WordCommand::Discover(scope) => {
                self.discover_words(&scope)?;
            }
            WordCommand::Level(None) => {
                self.status = say!("word.level-set", self.word_level.name());
            }
            WordCommand::Level(Some(level)) => {
                self.set_word_level(level);
                self.status = say!("word.level-set", level.name());
            }
        }
        Ok(CommandOutcome::Continue)
    }

    /// How readily characters join into words (`:word-level`).
    ///
    /// Kept here as well as pushed into the segmenter, because a segmenter
    /// installed later — the IME finishing its load, `:word-list-reload` — has
    /// to arrive at the level the reader chose rather than at the default.
    pub fn set_word_level(&mut self, level: yumete_cjk::WordLevel) {
        self.word_level = level;
        self.segmenter.set_level(level);
        self.forget_the_words();
    }

    /// **Which grain `w` and `b` walk by** — the one place that answers it.
    ///
    /// `WordLevel::Off` is not a setting of the dictionary, it is the absence
    /// of one: a 漢字 read as a letter, so 「我們都是apple」 is one word, the way
    /// helix reads it (#304). Answered here rather than by swapping the
    /// segmenter at start-up, because the level can also change under `:word-level`
    /// and two mechanisms would have disagreed the moment it did — which is
    /// #350's pattern and this repository's most-repeated bug.
    ///
    /// Warning: **`e` does not ask.** It is coarse whatever this says: Chinese has no
    /// spaces, so an `e` that respected the dictionary would do very nearly
    /// what `w` does. Left coarse it runs to the next punctuation — `w` takes a
    /// word, `e` takes a clause.
    pub(super) fn word_grain(&self) -> crate::motion::Grain {
        match self.word_level {
            yumete_cjk::WordLevel::Off => crate::motion::Grain::Coarse,
            _ => crate::motion::Grain::Word,
        }
    }

    /// What the dictionary in force calls itself, for the status line.
    ///
    /// **The wording is here, the numbers are the segmenter's** (#494):
    /// `yumete-cjk` has no message table, so anything it spelt out would be
    /// 繁體 in an English status line.
    pub fn words_in_force(&self) -> String {
        let source = self.segmenter.source();
        let dictionary = match (source.entries, source.yume) {
            (0, _) => say!("word.source-none"),
            (n, true) => say!("word.source-yume", n),
            (n, false) => say!("word.source-builtin", n),
        };
        match source.book {
            0 => dictionary,
            n => say!("word.source-and-book", dictionary, n),
        }
    }

    /// The level in force, for the front end to keep across a rebuild.
    pub fn word_level(&self) -> yumete_cjk::WordLevel {
        self.word_level
    }

    /// Take the front end's cue to build the dictionary again.
    pub fn take_words_request(&mut self) -> bool {
        std::mem::take(&mut self.words_request)
    }

    /// Where the global word list lives — the one a reader may edit.
    ///
    /// The list compiled into the binary cannot be edited; this is the file
    /// that overrides it. **The front end says where**, as it does for the
    /// drafts directory: where the data lives is a question about the machine,
    /// and the core has no business knowing XDG from a hole in the ground.
    pub fn keep_word_list_in(&mut self, dir: PathBuf) {
        self.data_dir = Some(dir);
    }

    /// That file, or `None` when nobody said where the data directory is.
    fn global_word_list(&self) -> Option<PathBuf> {
        self.data_dir.as_ref().map(|d| d.join("segmentation.txt"))
    }

    /// Where this project's own word list lives, whether or not it is there yet.
    ///
    /// Warning: **問[項目根][`Editor::root`]，不自己再走一趟**。從**當前緩衝區**
    /// 往上找一個**已經存在的** `words.txt` 的話，走法和項目根那一支不一樣（那一支
    /// 認 `.yumete` 目録與 `.git`，這一支只認那個檔），於是 `gd` 跳進別人的源碼
    /// 之後，分詞器悄悄換了一份（通常是空的）詞表，而選擇器還顯示着原來的項目。
    fn project_words_path(&self) -> PathBuf {
        self.root().join(".yumete").join("words.txt")
    }

    /// Open a word list for editing, making the directory it belongs in.
    ///
    /// **A list that does not exist yet is opened, not refused** — the same
    /// answer `gd` gives for a note nobody has written: a page that does not
    /// exist is how one gets written.
    fn open_word_list(&mut self, path: &Path) -> Result<(), EditorError> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        self.open_file(path).map_err(EditorError::Io)?;
        if self.current_buffer().text().trim().is_empty() {
            self.status = say!("word.list-opened", path.display());
        }
        Ok(())
    }

    /// `:word-discover` — the words this book has and no dictionary does
    /// (Feature #239).
    ///
    /// **This file, unless `scope` says wider** (#452). `:word-discover` reads
    /// the buffer alone; `-cd` its folder, `-gd` the repository, `-wd` the
    /// workspace — the same four words `:search` uses. The scope is the whole
    /// question: the three statistics are ratios, so what is read decides what
    /// is found, and a repository of 拆分表 drowns the chapter being written.
    /// Unsaved buffers count as they stand, the way `:grep` reads them.
    ///
    /// **The list goes into memory, and a copy of it goes into a file that is
    /// only ever written** (#448). `.yumete/discovered_words.txt`, overwritten
    /// whole on every run and never read back — so there is nothing to accept,
    /// nothing to save, and nothing a later scan can resurrect after the writer
    /// struck it out. `.yumete/words.txt` is the writer's own and yumete only
    /// reads it. The file is opened afterwards because this command exists to
    /// be *looked at*; 自動認詞 does the same work without saying a word.
    ///
    /// Warning: **What autodetect found is cleared first and put back if this run
    /// finds nothing.** The filter below asks the segmenter 「do you already
    /// join this?」 and autodetect's own answer is *in* that segmenter, so a
    /// second look with the first still installed finds nothing at all — while
    /// a scan that genuinely finds nothing must not take away the words that
    /// were working a moment ago (#466).
    pub(super) fn discover_words(
        &mut self,
        scope: &crate::search_panel::Where,
    ) -> Result<(), EditorError> {
        // Warning: **Forget what autodetect found before looking again.** The filter
        // below is 「the segmenter already joins this」, and autodetect's own
        // words are *in* that segmenter — so a second look, with the first
        // look's answer still installed, finds nothing at all and writes an
        // empty list. This command recomputes the whole answer anyway, so the
        // right move is to start from none of it.
        //
        // Warning: …but **put them back if this look finds nothing** (#466). A scan
        // of a short file, of an ASCII file, or of a tree with no 漢字 in it
        // returns empty — and the writer, who asked a question, would have
        // watched every tinted word on the page go out while the status line
        // said only 「没有找到」. A question that finds nothing must not also
        // take away the last answer.
        let had = self.take_detected_words();
        // Warning: **這一篇，除非你說了別的** (#452). A project is usually not a
        // book: read whole, a repository's few hundred 拆分表 drown the chapter
        // the writer is actually in, and its own words never come out. The
        // statistics are ratios, so what is read *is* the question.
        let (text, files) = match self.discover_root(scope) {
            None => (self.current_buffer().text(), 1),
            Some(root) => self.text_under(&root),
        };
        let found = {
            let joins = |word: &str| self.segmenter.segment(word).len() == 1;
            crate::discover::words(&text, &joins)
        };
        if found.is_empty() {
            self.set_detected_words(had);
            self.status = say!("word.discover-none", files);
            return Ok(());
        }
        let total = found.len();
        // A share of what was read, not a constant: 200 for a chapter, a
        // thousand for a novel (`discover::cap`).
        let keep = crate::discover::cap(crate::discover::han_count(&text));
        let kept: Vec<&crate::discover::Found> = found.iter().take(keep).collect();

        // **Into memory, and into a file that is only ever written.** The list
        // the segmenter uses is the one in memory — autodetect puts the same
        // one there without anybody asking — and this file is a copy to read
        // (#448). Nothing reads it back, so there is nothing to accept and
        // nothing a later scan can resurrect.
        let mut list = yumete_cjk::WordList::default();
        for word in &kept {
            list.add(&word.word);
        }
        self.set_detected_words(list);

        let path = self.detected_words_path();
        let mut out = String::new();
        out.push_str(&say!("word.discover-heading", files));
        out.push('\n');
        out.push_str(&say!("word.discover-note"));
        out.push('\n');
        for word in &kept {
            out.push_str(&say!("word.discover-line", word.word, word.count));
            out.push('\n');
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(why) = std::fs::write(&path, &out) {
            return Err(EditorError::Io(why));
        }
        // **Opened, because this command is for reading.** Autodetect never
        // comes here: it is the `:word-discover` the writer typed that wants a
        // page, and a scan nobody asked for must not take one (#367).
        self.open_file(&path).map_err(EditorError::Io)?;
        self.status = match total > keep {
            // Warning: **Both outcomes name the file** (#479). Only the short one
            // did, so a wide scope that overflowed said how many it found and
            // never where it looked — and `-gd` in a tree with no `.git` in it
            // falls back to the nearest `.yumete`, which can be two levels up.
            // The path is the answer to 「掃了哪裏」.
            true => say!("word.discover-too-many", keep, total, path.display()),
            false => say!("word.discover-found", total, path.display()),
        };
        Ok(())
    }

    /// **Every text file under `root`, read into one string**, and how many
    /// files went in: an open buffer as it stands, a file on disk up to the
    /// budget, binaries skipped, by [`walk`]'s rules (hidden and ignored files
    /// left out). What 認詞 reads and what 跟打's 字頻 counts.
    pub(super) fn text_under(&self, root: &Path) -> (String, usize) {
        let mut text = String::new();
        let mut files = 0usize;
        walk(root, &mut |path| {
            if text.len() >= DISCOVER_MAX_BYTES {
                return;
            }
            let open = self
                .buffers
                .iter()
                .find(|b| b.path() == Some(path))
                .map(|b| b.text());
            let more = match open {
                Some(text) => text,
                // 最多讀到預算用完為止，而不是把整個檔吐進內存——見
                // `editor::read_some`。二進制也不認詞。
                None if crate::editor::looks_binary(path) => return,
                None => {
                    let room = crate::editor::DISCOVER_MAX_BYTES.saturating_sub(text.len());
                    match crate::editor::read_some(path, room) {
                        Some(text) => text,
                        None => return,
                    }
                }
            };
            files += 1;
            text.push_str(&more);
            // The join, so a word cannot be found across the seam between
            // two chapters that never touch.
            text.push('\n');
        });
        (text, files)
    }

    /// How far a 認詞 reads, as a root to walk — `None` is **this buffer**.
    ///
    /// The same scopes `:search` resolves, resolved the same way, because they
    /// are the same words.
    ///
    /// Warning: **緩衝區那一檔也回 `None`**：它和本文件一樣是內存裏的一張表，不是一
    /// 個可以走的根。認詞那一支走的是「有没有根」這條岔路，所以兩檔同形。
    fn discover_root(&self, scope: &crate::search_panel::Where) -> Option<PathBuf> {
        use crate::search_panel::Where;
        match scope {
            Where::Buffer | Where::Buffers => None,
            Where::Working => Some(self.working_dir()),
            Where::Project => Some(self.root()),
            // Warning: **同 `search_root_of`：`~` 要展開，相對路徑從工作路徑算起**。
            // 同一個範圍交給兩支代碼算，答案必須是同一個；把 `~/稿` 原樣交給 `walk`
            // 的話，`ignore` 交出一個錯誤條目、`flatten()` 把它丟掉，於是一個字都
            // 没挖到而且一聲不吭。
            Where::Named(path) => {
                let full = Self::expand_tilde(&path.to_string_lossy());
                Some(match full.is_absolute() {
                    true => full,
                    false => self.working_dir().join(full),
                })
            }
        }
    }

    /// Where the readable copy of the autodetected list goes.
    ///
    /// **Not `words.txt`.** That one is the writer's, and yumete only reads it
    /// (#448); this one yumete only writes.
    fn detected_words_path(&self) -> PathBuf {
        self.project_root()
            .join(".yumete")
            .join("discovered_words.txt")
    }

    /// Read `.yumete/words.txt` again.回的是**從哪個檔讀的**，没有就是 `None`。
    ///
    /// The name on every page of a novel is the one word no dictionary has —
    /// 阿寧 segments as `[阿][寧]`, so `w` steps through it a character at a
    /// time and the overlay tints it as two words. Found by walking **up from
    /// the file being edited**, the way a table's schema is: the list belongs
    /// to the manuscript, not to the session that opened it.
    ///
    /// Warning: **它一聲不吭**。這一支有七個呼叫方，六個是編輯器自己讀的——啓動、
    /// 輸入法的分詞器晚一秒送到、存檔之後。人什麽都没做，不該在打開一份文檔或新建
    /// 一個 buffer 時被告知一個他没在想的檔案在不在。
    ///
    /// Warning: **報結果的那一句本來就有，而且更好。** `:word-list-reload` 與
    /// 存下 `words.txt` 都會走前端那一句 `word.lists-reread`，它問的是
    /// [`Editor::words_in_force`]——「宇浩語言模型 1250000 條 ＋ 本書 312 個
    /// 詞」，兩半一起說。没有 `words.txt` 的時候後半句自己不出現，那正是「這本
    /// 書没有」的說法。這裏再說一句「没有找到 .yumete/words.txt」就是**同一件事的
    /// 第二套說法**，而且說成了抱怨。
    pub fn reload_project_words(&mut self) -> Option<PathBuf> {
        // Warning: **讀的那一頭也問[項目根][`Editor::root`]**，同
        // `project_words_path`（寫、`:word-list-edit`）。**真正裝詞表的是這一支**，
        // 它從當前緩衝區往上走的話就是讀一份、寫另一份，`gd` 跳一下分詞器就換了
        // 詞表。
        let found = Some(self.root().join(".yumete").join("words.txt")).filter(|p| p.is_file());
        let (list, where_from) = match found
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok().map(|t| (t, p.clone())))
        {
            Some((text, path)) => (yumete_cjk::WordList::from_text(&text), Some(path)),
            None => (yumete_cjk::WordList::default(), None),
        };
        self.own_words = list;
        self.reload_wiki();
        self.rebuild_words();
        where_from
    }

    /// Hand the segmenter the two halves as one list.
    ///
    /// The writer's file and what autodetect found are separate everywhere
    /// else — one is owned, one is a cache — and the segmenter wants neither
    /// distinction nor two layers to walk.
    fn rebuild_words(&mut self) {
        let mut all = self.own_words.clone();
        all.merge(&self.detected_words);
        // The wiki's names join too (#287): `w` walks 落霞鎮 in one step
        // because it has a page, as it would if it were in words.txt.
        all.merge(&self.wiki_words());
        *self.project_words.borrow_mut() = all;
        self.forget_the_words();
    }

    /// Install what autodetect found. **Memory only** (#448).
    ///
    /// 「我们 autodetect归autodetect，这个词语列表完全在内存里用来分词」 — so
    /// there is no file to save, nothing to accept, and nothing the next scan
    /// can resurrect after the writer struck it out. What the writer *keeps*
    /// goes in `.yumete/words.txt` by hand, and that file is read-only to us.
    pub fn set_detected_words(&mut self, words: yumete_cjk::WordList) {
        self.detected_words = words;
        self.rebuild_words();
    }

    /// Whether the segmenter in force already treats `word` as one word.
    ///
    /// The last filter on what autodetect found (#448): the thread that did
    /// the counting had only the bundled dictionary to compare against, and
    /// this is the one in force — 宇浩's 125 萬條 when the data is installed.
    pub fn joins_as_one(&self, word: &str) -> bool {
        self.segmenter.segment(word).len() == 1
    }

    /// Take back what autodetect installed, leaving it contributing nothing.
    ///
    /// Both callers want the same thing and for the same reason: the filter
    /// that judges a fresh scan asks the segmenter in force, and the segmenter
    /// in force contains the *last* scan — so the last one has to come out
    /// before the new one is judged, and go back in if the new one turns out
    /// to have learnt nothing.
    pub fn take_detected_words(&mut self) -> yumete_cjk::WordList {
        let had = std::mem::take(&mut self.detected_words);
        self.rebuild_words();
        had
    }

    /// How many words autodetect is contributing right now.
    #[doc(hidden)]
    pub fn detected_word_count(&self) -> usize {
        self.detected_words.len()
    }

    /// The text the front end is being asked to read, once.
    ///
    /// Taken rather than read, the way every other front-end request here is:
    /// asking twice for the same scan is a few hundred milliseconds spent
    /// arriving at the list already in hand.
    pub fn take_detect_request(&mut self) -> Option<crate::editor::DetectAsk> {
        self.detect_request.take()
    }

    /// Ask for a scan of **this file and the folder around it**. Called when a
    /// file is opened and when one is saved — the front end decides how often
    /// it actually runs, and reads the two apart (see
    /// [`DetectAsk`](crate::editor::DetectAsk)).
    pub(super) fn ask_for_detection(&mut self) {
        // **太大的檔不認詞**。認詞讀的是「正在寫的這一篇」——一本長篇
        // 也就幾 MB，而掃一遍是整份的（`discover::words`）。一個語料檔走進來，掃它
        // 一遍既没有意義，又要在工作執行緒上把整份物化成 `String`。
        if self.current_buffer().rope().len_bytes() > BIGGEST_TO_DETECT {
            self.detect_request = None;
            return;
        }
        self.detect_request = Some(crate::editor::DetectAsk {
            // Warning: **`clone` 一棵樹，別物化**：`Rope` 的 `clone` 是共享，而
            // `to_string()` 是整整一份副本，留在這個請求裏直到前端來取——而前端常常
            // 決定不跑。見 [`DetectAsk`](crate::editor::DetectAsk)。
            text: self.current_buffer().rope().clone(),
            folder: self
                .current_buffer()
                .path()
                .is_some()
                .then(|| self.here_folder()),
        });
    }

    /// Re-read the word list the save just wrote, if that is what it was.
    ///
    /// **A word list is data, and saving data is the same gesture as applying
    /// it.** `:word-discover` writes its candidates into the buffer already
    /// segmenting (they have to, or there is no way to judge them), so the
    /// save is where the writer's weeding — the lines struck out — has to
    /// reach the segmenter; and a list edited by hand had no reason to need a
    /// second command either. The global list is the front end's to load, so
    /// that one is only asked for.
    ///
    /// Answers whether it did anything, because the caller owes the status
    /// line a different sentence when it did.
    pub(super) fn note_word_list_saved(&mut self) -> bool {
        let Some(path) = self.current_buffer().path().map(Path::to_path_buf) else {
            return false;
        };
        let global = self.global_word_list().is_some_and(|g| g == path);
        let project = path.file_name().is_some_and(|n| n == "words.txt")
            && path
                .parent()
                .is_some_and(|d| d.file_name().is_some_and(|n| n == ".yumete"));
        if self.is_wiki_file(&path) {
            self.reload_project_words();
            self.status = say!(
                "wiki.reloaded",
                self.wiki.entries.len(),
                self.wiki.files().len()
            );
            return true;
        }
        if !project && !global {
            return false;
        }
        if project {
            self.reload_project_words();
        }
        self.words_request = true;
        // The global list is the front end's to load, so its count is read off
        // the text just saved rather than out of a segmenter that has not been
        // handed it yet.
        let n = match project {
            true => self.project_word_count(),
            false => yumete_cjk::WordList::from_text(&self.current_buffer().text()).len(),
        };
        self.status = say!("word.list-saved", self.current_buffer().display_name(), n);
        true
    }

    /// How many project words are in force.
    pub fn project_word_count(&self) -> usize {
        self.project_words.borrow().len()
    }

    /// Whether the segmentation overlay (word background tint) is shown.
    pub fn segmentation_visible(&self) -> bool {
        // Warning: **Never on a `:diff` listing** (#499). The tint alternates the ink
        // by word, and inside a changed run that puts *two* inks on one
        // coloured ground — the second measured 5.25:1 where the first was
        // 7.40. A changed run is one thing and has to read as one. The listing
        // is a report besides: there is no prose in it to be walked by word.
        self.show_segmentation && self.current_buffer().syntax() != crate::syntax::Syntax::Diff
    }

    /// Whether the editor is in the state `need` asks for.
    pub(super) fn meets(&self, need: command::Need) -> bool {
        match need {
            command::Need::Vertical => self.layout() == Layout::Vertical,
            command::Need::Margin => self.margin.shown(),
            command::Need::Table => self.table_here(),
            command::Need::Scheme => self.ime_available,
        }
    }

    /// Bring `need` about, for `force`.
    pub(super) fn satisfy(&mut self, need: command::Need) {
        match need {
            command::Need::Vertical => self.set_layout(Layout::Vertical),
            command::Need::Margin => self.set_margin(yumete_cjk::Margin::Dense),
            command::Need::Table => {
                self.enter_table();
            }
            // The front end is the one holding the input method, so this is a
            // request like every other one about it.
            command::Need::Scheme => self.scheme_request = Some(String::new()),
        }
    }

    /// Which of `needs` are not met — what the menu shows before a command is
    /// run.
    pub fn unmet_needs(&self, needs: &'static [command::Need]) -> Vec<command::Need> {
        needs.iter().copied().filter(|n| !self.meets(*n)).collect()
    }

    /// Tell the editor whether a 碼表 is loaded — only the front end knows.
    pub fn set_ime_available(&mut self, available: bool) {
        self.ime_available = available;
    }

    /// Whether a 碼表 is loaded. **「表裏没有這個字」和「根本没有表」是兩個
    /// answer**，出廠 `[yume] start = false`，所以剛裝好的人問哪個字都會得到
    /// 前一句——而那是假話。
    pub fn ime_available(&self) -> bool {
        self.ime_available
    }

    /// Tell the editor whether a 全息拆分表 is answering — only the front end
    /// knows, same as the 碼表 above.
    pub fn set_chaifen_available(&mut self, available: bool) {
        self.chaifen_available = available;
    }

    /// **「表裏没有這個字」和「根本没有表」是兩個答案**, and the 拆分表 is its
    /// own question: it is embedded in the binary and read without a scheme, so
    /// 「碼表没載」 is not the reason a lookup comes back empty. 一個不在表裏的字
    /// （emoji、拉丁字母）載了方案照樣不在，所以不許答「`:yume-scheme` 載一次」
    /// ——載了也没用。
    pub fn chaifen_available(&self) -> bool {
        self.chaifen_available
    }

    /// What is drawn in a paragraph's opening squares.
    pub fn indent_hint(&self) -> crate::zong::IndentHint {
        self.indent_hint
    }

    /// The character the `symbol` hint draws there.
    pub fn indent_symbol(&self) -> &str {
        &self.indent_symbol
    }

    /// Say what marks a paragraph's opening squares.
    pub fn set_indent_hint(&mut self, hint: crate::zong::IndentHint, symbol: Option<String>) {
        self.indent_hint = hint;
        if let Some(symbol) = symbol.filter(|s| !s.is_empty()) {
            self.indent_symbol = symbol;
        }
    }

    /// How the grid's columns are told apart.
    pub fn table_rules(&self) -> crate::table::Rules {
        self.table_rules
    }

    /// Say how the columns are told apart.
    ///
    /// Twenty-eight columns of one or two characters read as a grid; six wide
    /// ones read as a page, and then a rule between every column is noise
    /// between the words. Which of the two a table is, is not something the
    /// editor can tell from the file.
    pub fn set_table_rules(&mut self, rules: crate::table::Rules) {
        self.table_rules = rules;
    }

    /// How many lines a row of the grid may take before its tall cells are
    /// cut, or `0` for no cap.
    pub fn table_row_lines(&self) -> usize {
        self.table_row_lines
    }

    pub fn set_table_row_lines(&mut self, lines: usize) {
        self.table_row_lines = lines;
    }

    pub fn set_segmentation_visible(&mut self, on: bool) {
        self.show_segmentation = on;
    }

    /// How the overlay marks a word — under the writing, or in it (#278).
    pub fn word_mark(&self) -> yumete_cjk::WordMark {
        self.word_mark
    }

    /// Say how the overlay marks a word. The config's opening answer; after
    /// that it is `:word-mark tint|ink`.
    pub fn set_word_mark(&mut self, mark: yumete_cjk::WordMark) {
        self.word_mark = mark;
    }

    /// How loudly the editor draws what you have typed, beside the caret.
    pub fn hud(&self) -> Hud {
        self.hud
    }

    /// Say how loudly. `:view-hud off|basic|full`, and nothing else writes it —
    /// least of all `:render`, which is about the file (#284).
    pub fn set_hud(&mut self, how: Hud) {
        self.hud = how;
    }

    /// The word ranges within line `line`, as character columns `(start, end)`
    /// relative to the line start — **only the ones a reader cannot already
    /// see**.
    ///
    /// A word with a space, a line end or a 標點 on both sides is already
    /// bounded by something on the page, and tinting it says a second time
    /// what the text says once. That is most of an English sentence and a good
    /// deal of a Chinese one: 「今天天氣很好。」 needs to be told where 今天
    /// ends, and 「好。」 does not. What is left is exactly the run of 漢字 the
    /// eye has to cut for itself.
    ///
    /// Warning: **標點與拉丁文一個都不畫**（#446）。這道閘不許問
    /// `char::is_alphanumeric`：**拉丁字母也是 alphanumeric**——於是
    /// 「`` `w` ``（按詞移動）」裏那一組 `` `（ ``，因為前一個字符是字母 `w`
    /// 而不算邊界，**被當成一個詞塗了色**；反引號中間那個 `w` 兩邊都不是字母，
    /// 反倒被滤掉。塗出來的正好是反的，看着像 verbatim 錯了位。
    /// 所以兩件事都問 [`yumete_cjk::is_segmentable`]：能上色的必須整段都是它，
    /// 邊界則是「不是它」——一段拉丁文對眼睛來說本來就是一道界。
    /// **光標底下那個詞佔幾格**，分成「光標之前」與「從光標起算」兩段。
    ///
    /// 浮動的面板靠它讓開**整個詞**，而不只是光標站的那一格，不蓋住半個詞。一個漢字本來就是兩格，而詞條常常好幾個字。
    ///
    /// 回的是格數不是位置，所以兩種版面共用一句：橫排往左右讓，竪排往上下讓。
    /// 光標不在任何一個詞上就回它自己那一個字的寬度。
    pub fn word_cells_here(&self) -> (u16, u16) {
        let rope = self.current_buffer().rope();
        let line = self.cursor_line();
        let chars = crate::zong::line_chars(rope, line);
        let at = self.sel.head().saturating_sub(rope.line_to_char(line));
        let own = chars
            .get(at)
            .map_or(1, |&c| yumete_cjk::char_width(c))
            .max(1) as u16;
        let Some(&(a, b)) = self
            .segment_line(line)
            .iter()
            .find(|&&(a, b)| at >= a && at < b)
        else {
            return (0, own);
        };
        let cells = |from: usize, to: usize| -> u16 {
            chars[from.min(chars.len())..to.min(chars.len())]
                .iter()
                .map(|&c| yumete_cjk::char_width(c).max(1) as u16)
                .sum()
        };
        (cells(a, at), cells(at, b).max(own))
    }

    pub fn segment_line(&self, line: usize) -> Vec<(usize, usize)> {
        let rope = self.current_buffer().rope();
        if line >= rope.len_lines() {
            return Vec::new();
        }
        // **太長的一行不分詞**（`:view-long-line`）。
        //
        // 量出來的：一行 150 萬字的 CJK `.txt`，摔住標記那兩支之後每幀還要
        // 0.29 秒，`sample` 指的就是這裏（`DictionarySegmenter::segment` 與
        // `RopeSlice::to_string`）。而且付兩次：備忘的鑰匙是**整行的雜湊**，光是算
        // 那個雜湊就要把一百五十萬個字走一遍，每幀一遍。
        //
        // 詞的底紋是裝飾，與標記、語法上色同一類，所以歸同一條門槛。
        if self.line_is_too_long(line) {
            return Vec::new();
        }
        let mut text = rope.line(line).to_string();
        if text.ends_with('\n') {
            text.pop();
            if text.ends_with('\r') {
                text.pop();
            }
        }

        // The overlay asks for every paragraph on screen, every frame, and the
        // answer only changes when the paragraph does — so the stamp is a hash
        // of the text itself rather than a buffer revision. A revision would
        // invalidate all forty visible paragraphs on each keystroke; the hash
        // invalidates only the one being typed into. Ranges are relative to the
        // line, so a matching hash is a correct answer whatever else in the
        // document has moved.
        //
        // Warning: **`:view-long-line` 不在這個印記裏**。那是一個設置，
        // 門槛一動，照舊門槛算出來、按行文哈希收着的答案就過期了——攔住它的是那道
        // 閘擺在這一句**之前**（這一支開頭就問 `line_is_too_long`），不是這個印記。
        // 再加一個走這道閘的生產者，順序要照這個擺。
        let stamp = super::memo::stamp(&text);
        self.segment_memo
            .or_work_out(self.current_buffer().id(), line, stamp, || {
                let chars: Vec<char> = text.chars().collect();
                // A boundary the reader can see: whitespace, punctuation, a
                // bracket, a 、, a run of Latin — anything 分詞 is not for. The
                // ends of the line count, because a line end is the most
                // visible boundary there is.
                let visible = |at: usize| -> bool {
                    match chars.get(at) {
                        None => true,
                        Some(&c) => !yumete_cjk::is_segmentable(c),
                    }
                };
                self.segmenter
                    .segment(&text)
                    .into_iter()
                    .filter(|&(a, b)| {
                        // 標點 runs and Latin words are never words to paint.
                        if !chars[a..b.min(chars.len())]
                            .iter()
                            .all(|&c| yumete_cjk::is_segmentable(c))
                        {
                            return false;
                        }
                        let before = a == 0 || visible(a - 1);
                        let after = visible(b);
                        !(before && after)
                    })
                    .collect()
            })
    }

    /// Insert already-composed text (an IME commit) at the cursor, as if typed.
    /// Meaningful in Insert mode; grouped as one undo step (Feature #27).
    pub fn insert_committed(&mut self, text: &str) {
        // `dt` then 京 through the input method is `dt` then the key 京.
        if self.mode == Mode::Normal && self.pending.owes_a_found_character() {
            if let Some(c) = text.chars().next() {
                self.on_key(Key::Char(c));
            }
            return;
        }
        let was = self.before_a_change();
        // **Every commit goes into the macro**, as keys when its characters
        // typed would do what it does, and as one commit
        // ([`Self::record_commit`]) when they would not. Outside Normal mode
        // the characters are typed. In Normal mode a key waiting for one
        // character (`f`, `t`, `ms`) takes the commit's first, so that
        // one is what the macro plays to it, and `r` takes a single one as it
        // takes the key. Anything else in Normal mode would read the
        // characters as commands: several characters `r` writes over the
        // selection, or a commit written in with nothing waiting.
        let typed = self.mode != Mode::Normal;
        let answers = !typed
            && self.pending.takes_a_character()
            && (self.pending != Pending::Replace || text.chars().nth(1).is_none());
        if typed {
            self.record_typed_text(text);
        } else if answers {
            let first: String = text.chars().take(1).collect();
            self.record_typed_text(&first);
        } else {
            self.record_commit(text);
        }
        // A commit that answers Visual `r` ends Visual mode as the key does,
        // and `gv` reselects what it wrote over.
        let holding = self.hold_the_visual_selection();
        let borrowed = self.one_normal_key;
        let ghost = self.ghost_before_commit();
        self.insert_committed_now(text);
        self.ghost_after_commit(ghost, text);
        self.keep_the_last_selection(holding);
        // **A commit that answers `f`, `t` or `r` after Insert `C-o` ends
        // the command** as the key would, and Insert comes back.
        if answers {
            self.go_back_after_one_key(borrowed, false);
        }
        // Where redo comes back to, as for a key — `r`, `ms` and Chinese typed
        // through the input method included.
        self.settle_the_change(was);
        self.keep_the_signature_up(was);
    }

    fn insert_committed_now(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // A field of a side panel is a third place text is typed, after the
        // page and the command line (#419) — and the box a novelist searches
        // in is Chinese far more often than not.
        if self.mode == Mode::Field {
            return self.type_into_field(text);
        }
        // A `/` search or a `:` substitution is text too, and in a Chinese
        // document it is usually Chinese text. Committed characters go wherever
        // the mode is collecting them, not always into the buffer.
        if self.mode.types_into_command_line() {
            // What a change asked for on the value line (`ysiwt` and the tag
            // after it) is part of the keys `.` plays back.
            if !self.repeating_edit && !self.expanding_alias {
                self.edit_keys.extend(text.chars().map(Key::Char));
            }
            // At the caret, not at the end. The prompt has ← → Home End, and
            // committing 中文 into the middle of a
            // pattern that has already been typed is exactly what you go back
            // for.
            let len = self.command_line.chars().count();
            self.command_caret = self.command_caret.min(len);
            let at = self
                .command_line
                .char_indices()
                .nth(self.command_caret)
                .map(|(i, _)| i)
                .unwrap_or(self.command_line.len());
            self.command_line.insert_str(at, text);
            self.command_caret += text.chars().count();
            // **A commit changes the line as a typed character does**, so it
            // goes the same way afterwards: a walk through the history ends
            // (what is on the line is now this line, not that entry), and on
            // the `:` line the completion starts again from what is there and
            // the line is tried as it now stands (`:theme 墨香`).
            self.history_at = None;
            if self.mode == Mode::Command {
                self.completion = None;
                self.ask_for_a_trial();
            }
            return;
        }
        // **A picker's query is typed text too** (§5.2.2 fault 9). `空格 f`
        // offers a list of 「第三章.md」 and `空格 b` a list of open chapters,
        // and filtered only by what a keyboard puts out as ASCII they could
        // be filtered by the extension and nothing else. `score` is
        // Unicode-clean; this is how the text arrives.
        if self.mode == Mode::Picker {
            // With the keys on its list nothing is typed into a picker:
            // text that arrives there goes nowhere, as a letter does.
            if self.picker_lists() {
                return;
            }
            if let Some(picker) = self.picker.as_mut() {
                for c in text.chars() {
                    picker.push(c);
                }
            }
            return;
        }
        // `r` 打中文 (§5.2.3 ②). `r` is a top-level key because a replacement
        // has to happen the moment you ask for it — so it stays where Helix
        // put it and learns 中文 instead: press `r`, the panel opens, and
        // whatever you choose is what the selection becomes.
        // Warning: **也要落在每一段選區上**（#405 Phase 4）。底下那一支插入的走
        // `edit_each`，這兩支早退的也要：否則三個光標按 `r` 再打一個「好」，只有主
        // 選區換掉；同樣三個光標按 `r` 再敲一個字母，三段全換。**同一個鍵，中文和
        // 西文兩種答案**——而
        // `keys.rs` 那一段寫着這個字符「有兩條路進來，一個是鍵，一個是上屏」，
        // 寫在一處就是為了讓兩條路說同一件事。
        //
        // 走哪一支照 `multi` 那兩張表，和敲鍵那一路同一個判準：`r` 是編輯
        // （`edits_every_selection`），`f`/`mi` 那幾個是動作（`each_selection`）。
        if self.pending == Pending::Replace {
            let with = text.to_string();
            let each = with.clone();
            // One character goes the way a typed one does, so the vim rules —
            // a count writes over that many, Visual `r` ends Visual — answer
            // the same for 好 as for x.
            let single = {
                let mut chars = each.chars();
                chars.next().filter(|_| chars.next().is_none())
            };
            // The count goes into what `.` replays, so `3r好` then `.` writes
            // three again, as `3rx` then `.` does.
            let mut replay: Vec<Key> = match self.operator_count {
                Some(n) if n > 1 && self.keymap_rules().replace_from_caret => {
                    n.to_string().chars().map(Key::Char).collect()
                }
                _ => Vec::new(),
            };
            replay.push(Key::Char('r'));
            self.edit_each(move |e| {
                e.pending = Pending::None;
                match single {
                    Some(c) if e.keymap_rules().replace_from_caret => e.replace_by_key(c),
                    // vim's Visual `r` ends Visual with the cursor at the
                    // start (`:h v_r`), for several characters as for one.
                    _ if e.extend && e.keymap_rules().replace_from_caret => {
                        if e.vim_lines {
                            e.extend_to_line_bounds();
                            e.vim_lines = false;
                        }
                        let start = e.selection().0;
                        e.replace_str(&each);
                        e.extend = false;
                        e.sel.set_anchor(start);
                        e.sel.set_head(start);
                        e.clamp_cursor();
                    }
                    _ => e.replace_str(&each),
                }
            });
            self.pending = Pending::None;
            self.last_replacement = with;
            // A Visual `r` is repeated over as much text again, from the
            // cursor, as the typed one is (`:h visual-repeat`).
            self.last_edit_visual = self.edit_visual.is_some();
            self.last_edit_keys = match self.edit_visual.take() {
                Some(mut keys) => {
                    keys.extend(replay);
                    keys
                }
                None => replay,
            };
            self.edit_keys.clear();
            return;
        }
        // The other five that 打中文 (#414): `f`/`F` 找一個字, `mi`/`ma`
        // 選一對括號, `ms` 圍上, `mr` 換一對. `r` is answered above and not
        // here because it is the one that takes the *whole* commit — 「你好」
        // replaces the selection with two characters. These five each want
        // one character, so a commit of more than one is read by its first:
        // `f` 找的是那個字, not the phrase it arrived in.
        // **Inside a `C-v` block the character is the block's**:
        // `f` moves the block's corner, and the per-selection path below
        // would move every line's piece instead and leave the block behind.
        if self.block.is_some() && self.pending.takes_a_character() {
            if let Some(c) = text.chars().next() {
                self.on_block_key(Key::Char(c));
            }
            self.edit_keys.clear();
            return;
        }
        if self.pending.takes_a_character() {
            self.back_from_the_pair_shown();
            let waiting = self.pending;
            self.pending = Pending::None;
            if let Some(c) = text.chars().next() {
                // Warning: **清掉 `pending` 之後纔叫它，而且叫完不許再清一次**：`mr`
                // 收下第一個字符之後**自己要掛一個新的**（它要兩個：舊的那一對、
                // 新的那一對）。第一版在這一句後面又抹了一次，於是 `mr「『` 做出
                // 來的是「錢塘江『上」。
                let asks = matches!(waiting, Pending::Surround | Pending::SurroundTo(_))
                    && self.surround_asks_a_name(c);
                if asks {
                    // Asked once, whatever the number of cursors.
                    self.answer_with_char(waiting, c);
                } else if super::multi::each_selection_key(&waiting, Key::Char(c)) {
                    self.each_selection(move |e| {
                        e.pending = Pending::None;
                        e.answer_with_char(waiting, c);
                    });
                } else if super::multi::edits_every_selection(&waiting, Key::Char(c)) {
                    // `ms「` and friends through the IME, on every selection,
                    // as the same keys typed are.
                    if self.every_selection_has_its_own_pair(waiting, c) {
                        self.edit_each(move |e| {
                            e.pending = Pending::None;
                            e.answer_with_char(waiting, c);
                        });
                    }
                } else {
                    self.answer_with_char(waiting, c);
                }
            }
            if self.pending == Pending::None {
                self.operator_count = None;
            }
            // The delimiter goes into what `.` replays after `m` `s`, as a
            // typed one does: `ms「` is the whole command.
            // The commit ends the command as the key would have, so it is
            // what `.` repeats from here.
            if let Some(c) = text
                .chars()
                .next()
                .filter(|_| !self.repeating_edit && !self.expanding_alias)
            {
                self.edit_keys.push(Key::Char(c));
                self.finish_watching();
            }
            return;
        }
        // Warning: **上屏不自己開一個撤銷點——它加入正在進行的那一次插入。**
        //
        // 撤銷按「一次編輯」爲單位，不是每次上屏各自成段：一段 ASCII 只記一個點
        // （進 Insert 時記的那一個，打字本身不再記），上屏也不在這裏補一刀。
        //
        // 兩家上游都是「從 insert 到 normal 算一次」：helix 把插入期間的改動攢
        // 着，離開 Insert 時並成一條（`helix-term/src/ui/editor.rs`：「Store a
        // history state if not in insert mode. This also takes care of
        // committing changes when leaving insert mode.」）；vim 的一個 undo
        // block 也是一次 Insert。中文是**打出來的**，一句話要上屏七八次——按上屏
        // 分段等於把一句話切成八次撤銷，而那一句在寫的人心裏是一次編輯。
        //
        // Warning: **Normal 模式下還是要記。** 那時没有正在進行的插入可加入，不記就等
        // 於這段字進了文件卻回不去。
        if self.mode != Mode::Insert {
            self.snapshot();
        }
        // Warning: **上屏也要落在每一段選區上**（#405 Phase 4）。
        //
        // 這一支是**前端直接叫的**，不走 `on_key`，所以 `edit_each` 那一層路由碰不到
        // 它——不在這裏處理的話，四個光標打 `wo` 空格，「和」只落在最後一段上。中文
        // 是打出來的，多選區下不能上屏纔是真的不能用。
        // Warning: **多光標下也只在 Normal 記點**。上面那一句已經決定了「插入模式
        // 下不記」，而 `edit_each` 在選區是複數的時候**自己又記一個**——那樣四個光標
        // 下一句話上屏八次就是八下 `u`，而同一句話在一個光標下是一下。敲鍵那一路也是
        // `edit_each_from(false, …)`。
        // Warning: **上屏的字也要進 `.` 的那一串鍵**。
        //
        // `.` 重放的是**鍵**（`last_edit_keys`），而一次上屏是前端遞進來的一個**字
        // 串**，不走 `on_key`——不記的話 `wc` ＋ 上屏「紅」＋ `Esc` 之後按 `.`，重放
        // 的是 `w` `c` `Esc`：目標字被刪掉，什麽都不補回去。`r` 那一條在
        // `repeat_edit` 裏單獨補（`last_replacement`）。
        //
        // 辦法是把上屏的字當成敲進去的字記下來：重放的時候 `Key::Char('紅')` 在
        // 插入態就是插一個「紅」，和人打出來的結果逐字相同。記的條件與 `on_key` 那
        // 頭同一個（`watching`）——重放當口不許再記，不然 `.` 會自己長出字來。
        if !self.repeating_edit && !self.expanding_alias {
            self.edit_keys.extend(text.chars().map(Key::Char));
        }
        // In place of what the Windows keys selected.
        if !self.replace_the_windows_selection() {
            return;
        }
        // `undo_steps = "sentence"` cuts the commit at each sentence end in
        // it, a checkpoint between the pieces.
        let point = self.mode != Mode::Insert;
        self.type_by_sentences(text, &mut |e, piece| {
            let text = piece.to_string();
            e.edit_each_from(point, move |e| {
                e.insert_recording.push_str(&text);
                // Through the pairs a character at a time, as helix takes a
                // commit, so `.` and a count (which replay it a character at a
                // time) write what this wrote.
                match e.mode == Mode::Insert && e.auto_pairs() != super::AutoPairs::Off {
                    true => e.type_through_pairs(&text),
                    false => e.insert_str(&text),
                }
                e.maybe_ask_what_comes_next(&text);
                e.maybe_ask_for_a_signature(&text);
            });
        });
    }
}
