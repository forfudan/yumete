//! The editor's side of 作品百科 (#287, `development.md` §5.8): when the wiki
//! is read, what its names do to the segmenter, and `:wiki`.

use super::*;
use crate::command::WikiCommand;
use crate::wiki::{Source, Wiki, WIKI_MD};
use std::collections::BTreeMap;

impl Editor {
    /// Read this book's wiki and the global one again, and put their names
    /// into the segmenter beside the book's own words.
    ///
    /// Read whenever the book's words are — opening a file of another book is
    /// what changes which wiki is this book's.
    pub(super) fn reload_wiki(&mut self) {
        let book = self.book_wiki_path();
        let global = self.global_wiki_path();
        self.wiki = Wiki::load(Some(&book), global.as_deref());
    }

    /// This project's `.yumete/wiki.md`, whether or not it is there yet.
    ///
    /// Warning: **問[項目根][`Editor::root`]，不自己再走一趟**。從當前緩衝區往上找
    /// 一個**已經存在的** `wiki.md`/`wiki.txt` 的話，走法就和項目根那一支不一樣
    /// ——「往上找 `.yumete`」只許有一份。
    ///
    /// Warning: **答哪一種拼法真的在那裏**。兩種都找、卻一律答 `wiki.md` 的話，一本
    /// 把百科寫成 `wiki.txt` 的書，`:wiki edit` 開出一個**空的** `wiki.md`，存一下
    /// 載入那一頭就改認它：寫稿人的詞條一鍵全暗。
    pub(super) fn book_wiki_path(&self) -> PathBuf {
        let there = self.root().join(".yumete");
        match there.join("wiki.txt").is_file() && !there.join(WIKI_MD).is_file() {
            true => there.join("wiki.txt"),
            false => there.join(WIKI_MD),
        }
    }

    /// The global wiki, beside the global word list.
    fn global_wiki_path(&self) -> Option<PathBuf> {
        self.data_dir.as_ref().map(|d| d.join(WIKI_MD))
    }

    /// The wiki's names, for the segmenter.
    pub(super) fn wiki_words(&self) -> yumete_cjk::WordList {
        let mut list = yumete_cjk::WordList::default();
        for name in self.wiki.words() {
            list.add(name);
        }
        list
    }

    /// Whether `path` is one of the files the wiki was read from — a save of
    /// any of them reads the whole graph again.
    pub(super) fn is_wiki_file(&self, path: &Path) -> bool {
        self.wiki.came_from(path)
            || self.wiki.in_a_folder(path)
            || (path.file_name().is_some_and(|n| n == WIKI_MD)
                && path
                    .parent()
                    .is_some_and(|d| d.file_name().is_some_and(|n| n == ".yumete")))
    }

    /// 百科那一族命令 —— **一件一個**（見 [`WikiCommand`]）。
    pub(super) fn wiki_command(
        &mut self,
        what: WikiCommand,
    ) -> Result<CommandOutcome, EditorError> {
        match what {
            WikiCommand::Edit => {
                let path = self.book_wiki_path();
                self.open_wiki_file(&path)?;
            }
            WikiCommand::Global => match self.global_wiki_path() {
                Some(path) => self.open_wiki_file(&path)?,
                None => self.status = say!("word.no-data-directory"),
            },
            // **The keys stay in the writing**. Every other view
            // is a list to walk; this page is drawn from where the cursor is,
            // so putting the keys in it would freeze what it shows.
            WikiCommand::Mark(how) => match how {
                Some(mark) => {
                    self.wiki_mark = mark;
                    // 逐個寫出來，不走 `match` 回一個 tag：文案網讀的是 `say!`
                    // 的字面量，從 match 裏回出來的 tag 它一個都看不見。
                    self.status = match mark {
                        crate::wiki::Mark::Off => say!("wiki.marks-off"),
                        crate::wiki::Mark::Color => say!("wiki.marks-color"),
                        crate::wiki::Mark::Line => say!("wiki.marks-line"),
                    };
                }
                // 不帶參數：說現在是哪一種。三態的東西，「切換」說不清要切到哪。
                None => {
                    self.status = match self.wiki_mark {
                        crate::wiki::Mark::Off => say!("wiki.marks-off"),
                        crate::wiki::Mark::Color => say!("wiki.marks-color"),
                        crate::wiki::Mark::Line => say!("wiki.marks-line"),
                    }
                }
            },
            WikiCommand::Reload => {
                self.reload_project_words();
                self.status = say!(
                    "wiki.reloaded",
                    self.wiki.entries.len(),
                    self.wiki.files().len()
                );
            }
            WikiCommand::Report => self.wiki_report(),
            WikiCommand::Find(name) => self.open_wiki_picker(&name),
        }
        Ok(CommandOutcome::Continue)
    }

    fn open_wiki_file(&mut self, path: &Path) -> Result<(), EditorError> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        self.open_file(path).map_err(EditorError::Io)?;
        // A `wiki.txt` is still Markdown: it is full of `##`.
        self.current_buffer_mut()
            .set_syntax(crate::syntax::Syntax::Markdown);
        if self.current_buffer().text().trim().is_empty() {
            self.status = say!("wiki.opened-empty", path.display());
        }
        Ok(())
    }

    /// `:wiki` — every file the wiki reached for, what each gave, and what
    /// could not be marked. **The feature's error channel**: a wiki that
    /// quietly ignores half of itself is worse than one that fails.
    fn wiki_report(&mut self) {
        let root = self.project_root();
        let shown = |p: &Path| p.strip_prefix(&root).unwrap_or(p).display().to_string();
        let mut out = format!("# {}\n\n", say!("wiki.title"));
        if self.wiki.sources.is_empty() {
            out.push_str(&say!("wiki.none", shown(&self.book_wiki_path())));
            out.push('\n');
        }
        for source in &self.wiki.sources {
            let line = match source {
                Source::Read { path, entries } => say!("wiki.read", shown(path), entries),
                Source::Missing { path } => say!("wiki.missing", shown(path)),
                Source::Unreadable { path, why } => say!("wiki.unreadable", shown(path), why),
                Source::Refused { named, from } => say!("wiki.refused", named, shown(from)),
                Source::Again { path } => say!("wiki.again", shown(path)),
                Source::TooMany { named } => say!("wiki.too-many", named),
                Source::Folder {
                    path,
                    files,
                    entries,
                } => {
                    say!("wiki.folder", shown(path), files.len(), entries)
                }
            };
            out.push_str(&format!("- {line}\n"));
        }
        let unmarkable = self.wiki.unmarkable();
        if !unmarkable.is_empty() {
            out.push_str(&format!("\n## {}\n\n", say!("wiki.unmarkable")));
            for name in unmarkable {
                out.push_str(&format!("- {name}\n"));
            }
        }
        let missed = self.wiki_missed_here();
        if !missed.is_empty() {
            out.push_str(&format!("\n## {}\n\n", say!("wiki.missed")));
            for (name, lines) in missed {
                // The first few; a name the chapter is about is on every page,
                // and the point is 「it is not marked」, not a concordance.
                let where_ = lines
                    .iter()
                    .take(5)
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join("、");
                let where_ = match lines.len() > 5 {
                    true => format!("{where_}…"),
                    false => where_,
                };
                out.push_str(&format!("- {}\n", say!("wiki.missed-at", name, where_)));
            }
        }
        self.show_listing(out, say!("wiki.title"));
    }
}

/// One entry, laid out to be read (#287, §5.8.5): the breadcrumb, then its
/// body with its own sub-headings re-levelled so the entry reads as `#`.
///
/// Warning: **It borrows the entry rather than copying it**. This is
/// built **every frame the cursor stands on a name**, and an entry may be a
/// chapter in its own right: copying every line of it costs 10 ms a frame at
/// 5000 lines and 30 ms at 20000, measured — the editor going sticky while you
/// read. Nothing here outlives the frame it is drawn in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiPart<'a> {
    /// From the global wiki rather than this book's.
    pub global: bool,
    /// The headings above it, outermost first.
    pub trail: &'a [String],
    pub lines: Vec<WikiLine<'a>>,
    /// Where the heading is written.
    pub source: &'a Path,
    pub line: usize,
}

/// A line of an entry's body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WikiLine<'a> {
    /// A sub-heading, at its depth **within the entry** (2 is the first level
    /// under the entry itself).
    Heading(usize, &'a str),
    Text(&'a str),
}

impl WikiLine<'_> {
    /// What it says, with nothing about how it is drawn.
    pub fn text(&self) -> &str {
        match self {
            WikiLine::Heading(_, text) | WikiLine::Text(text) => text,
        }
    }
}

/// Every entry of the name the cursor is standing on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiView<'a> {
    pub name: String,
    /// Book first, then global; `(depth, order)` within each.
    pub parts: Vec<WikiPart<'a>>,
}

impl WikiView<'_> {
    /// **The 章節 line** — 「辭典 › 君山」 — when the view is one entry,
    /// drawn in a quieter colour than the body.
    ///
    /// It is not part of what the entry *says*: it is where the entry was
    /// written down. So the panel draws it quietly, under the name and above
    /// the body, rather than as the body's first paragraph. Several entries of
    /// one name keep their breadcrumbs inline — each one belongs to its own
    /// entry, and there is no single line to lift out.
    pub fn lede(&self) -> Option<String> {
        match self.parts.as_slice() {
            [one] if !one.trail.is_empty() => Some(one.trail.join(" › ")),
            _ => None,
        }
    }

    /// The entry without its 章節 line — what [`Self::lede`] lifted out —
    /// and **no more of it than a panel could draw**.
    ///
    /// Warning: `upto` is not a preference, it is what keeps this off the critical
    /// path. A float is at most a third of the page deep, so
    /// `upto` lines is already more of the entry than it can use; and since
    /// every line kept is at least one row (or one 縱) drawn, a cut here can
    /// never take away a line the panel would have shown. The panel's own
    /// 「…」 still says it was cut, because it still has more than it can fit.
    /// Without it the whole entry is built **and then wrapped** every frame.
    pub fn body_prose(&self, upto: usize) -> String {
        match self.lede() {
            Some(lede) => self
                .prose(upto)
                .strip_prefix(&lede)
                .map(|rest| rest.trim_start_matches('\n').to_string())
                .unwrap_or_else(|| self.prose(upto)),
            None => self.prose(upto),
        }
    }

    /// The whole view as prose: one entry after another, a rule between, and
    /// the global ones under 「全局」.
    pub fn as_prose(&self) -> String {
        self.prose(usize::MAX)
    }

    /// …with at most `upto` lines of **body** (the furniture is never cut).
    fn prose(&self, upto: usize) -> String {
        let mut out: Vec<std::borrow::Cow<'_, str>> = Vec::new();
        let mixed = self.parts.iter().any(|p| p.global) && self.parts.iter().any(|p| !p.global);
        let mut global_said = false;
        // Blank lines are not counted: the panel drops empty paragraphs, so
        // they cost no row and cutting on them would shorten what is shown.
        let mut kept = 0usize;
        'parts: for (i, part) in self.parts.iter().enumerate() {
            if i > 0 {
                out.push("".into());
            }
            if mixed && part.global && !global_said {
                out.push(format!("── {} ──", say!("wiki.global")).into());
                global_said = true;
            } else if i > 0 {
                out.push("──".into());
            }
            if !part.trail.is_empty() {
                out.push(part.trail.join(" › ").into());
            }
            for line in &part.lines {
                if kept >= upto {
                    break 'parts;
                }
                match line {
                    WikiLine::Heading(depth, title) => {
                        out.push(format!("{} {title}", "#".repeat(*depth)).into());
                        kept += 1;
                    }
                    WikiLine::Text(text) => {
                        out.push((*text).into());
                        kept += usize::from(!text.trim().is_empty());
                    }
                }
            }
        }
        out.join("\n")
    }
}

impl Editor {
    /// The entries of the word under the cursor, if it names any (#287).
    ///
    /// The word is the one the segmenter cut — which is exactly where a wiki
    /// name was merged in — so 中國人 inside 中國人民 is not asked about. A
    /// one-character entry is never answered here: it could not be marked,
    /// and a panel over every 墨 in a novel would be a panel over the novel.
    pub fn wiki_here(&self) -> Option<WikiView<'_>> {
        // **釘住的那一條先說話**。`:wiki <詞條名>` 挑完一條之後，
        // 眼前這一條是人**指名要看的**，而光標底下那一個只是碰巧站在那裏——
        // 指名的那一個大。光標一動它就没了（`forget_a_pinned_entry`）。
        if let Some((name, at)) = &self.wiki_pinned {
            if *at == self.sel.head() {
                return self.wiki_view_of(name);
            }
        }
        if self.mode == Mode::Insert {
            return None;
        }
        let (_, name) = self.wiki_name_on(self.cursor_line(), self.sel.head())?;
        self.wiki_view_of(&name)
    }

    /// **The entry of the word at `at`, and the characters that word
    /// covers** — what [`Self::wiki_here`] answers for the cursor, asked of
    /// any place on the page: the pointer resting on a word reads it without
    /// the cursor going there (`[editor] mouse_hover_text`).
    pub fn wiki_at(&self, at: usize) -> Option<(std::ops::Range<usize>, WikiView<'_>)> {
        let rope = self.current_buffer().rope();
        let (over, name) = self.wiki_name_on(rope.char_to_line(at.min(rope.len_chars())), at)?;
        Some((over, self.wiki_view_of(&name)?))
    }

    /// The word of `line` the character `at` is in, as the segmenter cut it,
    /// when it may name an entry: two characters or more, and not inside a
    /// literal or a comment.
    fn wiki_name_on(&self, line: usize, at: usize) -> Option<(std::ops::Range<usize>, String)> {
        if self.wiki.by_name.is_empty() {
            return None;
        }
        let block = self.block_of(line);
        if block.is_literal() || matches!(block, crate::markdown::Block::Comment { .. }) {
            return None;
        }
        let rope = self.current_buffer().rope();
        let head = rope.line_to_char(line);
        let at = at.checked_sub(head)?;
        let chars = crate::zong::line_chars(rope, line);
        let &(a, b) = self
            .segment_line(line)
            .iter()
            .find(|&&(a, b)| at >= a && at < b)?;
        if b - a < 2 {
            return None;
        }
        let name: String = chars[a..b.min(chars.len())].iter().collect();
        Some((head + a..head + b, name))
    }

    /// **One name's entries, as a page.** The lookup every way in shares:
    /// the word under the cursor, and the one somebody named (`:wiki 朱宇浩`).
    ///
    /// Several entries can carry one name — this book's and the global one's —
    /// and they come back as several `parts` of one view, book first.
    pub(super) fn wiki_view_of(&self, name: &str) -> Option<WikiView<'_>> {
        let found = self.wiki.by_name.get(name)?;
        let name = name.to_string();
        let parts = found
            .iter()
            .map(|&i| {
                let entry = &self.wiki.entries[i];
                let lines = entry
                    .body
                    .iter()
                    .map(|text| {
                        let trimmed = text.trim_start();
                        let depth = trimmed.chars().take_while(|&c| c == '#').count();
                        if depth > entry.depth && trimmed[depth..].starts_with(' ') {
                            WikiLine::Heading(depth - entry.depth + 1, trimmed[depth..].trim())
                        } else {
                            WikiLine::Text(text.as_str())
                        }
                    })
                    .collect();
                WikiPart {
                    global: entry.global,
                    trail: entry.ancestors.as_slice(),
                    lines,
                    source: entry.source.as_path(),
                    line: entry.line,
                }
            })
            .collect();
        Some(WikiView { name, parts })
    }

    /// **`空格 k`/`空格 K` 在散文裏問的是百科**。
    ///
    /// 散文不是程序文件，没有文檔可問，但有百科；`空格 K` 強制畫在邊欄。
    ///
    /// Warning: **百科不必「問」**：它是現算的，光標停到一個詞條名上浮窗自己就冒出來
    /// （`wiki_floating`）。所以這兩個鍵在散文裏只管一件事——**畫在哪**，和它們
    /// 在代碼裏管的是同一件事。
    pub(super) fn show_the_wiki_here(&mut self, afloat: bool) -> bool {
        // 光標底下什麽都没有就說一句——一個按了没反應的鍵，讀者只會以為自己記
        // 錯了鍵。Warning: **大寫那一下照樣把那一格開出來**：`空格 K` 是「強制在
        // 邊欄顯示」，而「強制」是一個持續的意思——開好了等着，不是這一刻没東西就當没按過。
        if self.wiki_here().is_none() {
            self.status = say!("wiki.panel-empty");
            if !afloat {
                self.make_room_for_the_info();
            }
            return true;
        }
        self.ask_for_info(crate::sidebar::Info::Wiki, afloat);
        true
    }

    /// **釘住一條詞條**，直到光標離開這個字。
    pub(super) fn pin_wiki_entry(&mut self, name: String) {
        match self.wiki.by_name.contains_key(&name) {
            true => {
                self.wiki_pinned = Some((name, self.sel.head()));
                // 側欄的百科頁開着就畫在那裏，没開就浮窗——兩條路都走 `wiki_here`，
                // 所以這裏什麼都不必選，釘上就是了。
            }
            false => self.status = say!("wiki.no-such-entry", name),
        }
    }

    /// 光標一走，釘住的那一條當場鬆開——和字典那一份同一條規矩（#293）。
    ///
    /// Warning: **當場丟掉，不是「留着等光標回來」**：回到同一個字上再把它變出來，
    /// 是一個没人按過的按鍵做了一件事。
    pub(super) fn forget_a_pinned_entry(&mut self) {
        if self
            .wiki_pinned
            .as_ref()
            .is_some_and(|(_, at)| *at != self.sel.head())
        {
            self.wiki_pinned = None;
        }
    }

    /// The entry for the **floating** panel — only while nothing the writer
    /// typed answers first (a row, a footnote, a comment), and only while the
    /// sidebar's 百科 page is not open: one place at a time.
    pub fn wiki_floating(&self) -> Option<WikiView<'_>> {
        if self.wiki_include_here().is_some() {
            return None;
        }
        // **邊欄那一格開着就不浮，記錄壓在它上面**——「畫在哪」只有一個答案，
        // 而五種裏誰在上面由 `info_now` 一處說了算（#426）。
        (self.info_afloat() == Some(crate::sidebar::Info::Wiki))
            .then(|| self.wiki_here())
            .flatten()
    }

    /// `gd` on a wiki name: open the file the entry is written in, on its
    /// heading.
    pub(super) fn follow_wiki(&mut self) -> bool {
        // Taken out of the view before anything moves: the view borrows the
        // wiki, and opening a file is what re-reads it.
        let Some((path, line)) = self
            .wiki_here()
            .and_then(|view| view.parts.first().map(|p| (p.source.to_path_buf(), p.line)))
        else {
            return false;
        };
        self.remember_jump();
        if self.open_file(&path).is_ok() {
            self.goto_line(line + 1);
        }
        true
    }
}

impl Editor {
    /// How wiki names are marked on the page (`:wiki hide|color|line`).
    pub fn wiki_mark(&self) -> crate::wiki::Mark {
        self.wiki_mark
    }

    /// Whether wiki names are marked on the page at all.
    pub fn wiki_marks_visible(&self) -> bool {
        self.wiki_mark != crate::wiki::Mark::Off
            && !self.wiki.by_name.is_empty()
            && self.markup_visible()
    }

    /// Where on `line` a wiki name is, as char ranges (#287, §5.8.3).
    ///
    /// **Exactly where the segmenter cut one out**, which is where the name
    /// was merged in: the segmentation this reads is the cached one, so a
    /// frame costs a hash lookup per word on the drawn rows and nothing walks
    /// the document. A one-character entry is never marked.
    ///
    /// Warning: **Nothing inside a link is marked** — not the page of a
    /// `[[辭典|宗門]]`, not its alias, not a `#heading`, and not either half
    /// of a `[text](url)`. A file named like an entry is a link there, and the
    /// link's colour says so; the gold is for the name in running prose. Asked
    /// here rather than by each page that draws, so the 縱書 page and the
    /// horizontal one cannot disagree.
    pub fn wiki_marks_on_line(&self, line: usize) -> Vec<(usize, usize)> {
        if !self.wiki_marks_visible() {
            return Vec::new();
        }
        let names = self.wiki_names_on_line(line);
        if names.is_empty() {
            return names;
        }
        let linked = self.links_on_line(line);
        names
            .into_iter()
            .filter(|&(a, b)| !linked.iter().any(|&(x, y)| a < y && x < b))
            .collect()
    }

    /// Where on `line` a link stands, as char ranges: the whole construct,
    /// brackets, target and alias, since only its text is a
    /// [`crate::markdown::Kind::Link`] run.
    fn links_on_line(&self, line: usize) -> Vec<(usize, usize)> {
        let runs = self.markup_line_in(line, self.block_of(line));
        let mut out: Vec<(usize, usize)> = Vec::new();
        for link in runs.iter().filter(|r| {
            matches!(
                r.kind,
                crate::markdown::Kind::Link | crate::markdown::Kind::WikiLink
            )
        }) {
            let mine = runs.iter().filter(|r| r.construct == link.construct);
            let start = mine.clone().map(|r| r.start).min().unwrap_or(link.start);
            let end = mine.map(|r| r.end).max().unwrap_or(link.end);
            out.push((start, end));
        }
        out
    }

    /// Where the names are, whether or not the marks are being drawn — so that
    /// `:wiki` can say what it could not mark even with `:wiki hide` on.
    fn wiki_names_on_line(&self, line: usize) -> Vec<(usize, usize)> {
        if self.line_is_literal(line) {
            return Vec::new();
        }
        let chars = crate::zong::line_chars(self.current_buffer().rope(), line);
        self.segment_line(line)
            .into_iter()
            .filter(|&(a, b)| {
                b - a >= 2 && {
                    let word: String = chars[a..b.min(chars.len())].iter().collect();
                    self.wiki.by_name.contains_key(&word)
                }
            })
            .collect()
    }

    /// A fence or a comment — where a name is quoted rather than used.
    fn line_is_literal(&self, line: usize) -> bool {
        let block = self.block_of(line);
        block.is_literal() || matches!(block, crate::markdown::Block::Comment { .. })
    }

    /// **The names this chapter has and does not show**.
    ///
    /// A name joins the segmenter and the mark goes where the segmenter *cut*,
    /// which is the right rule — 中國人 inside 中國人民 is not the name — and
    /// also means a name can be in the wiki, be right there in the sentence,
    /// and never light up: 「有身體」 loses to 這裏有/身體, and a name with a
    /// space or a Latin letter is not one token at all. Left alone that happens
    /// **in silence**: the entry is written, nothing appears, and `:wiki`
    /// says nothing is wrong. So it is asked the only way it can be answered
    /// honestly — **by looking, not by predicting**: every name is searched for
    /// in the chapter that is open, and an occurrence carrying no mark is
    /// named with the lines it is on. Only this file, because only this file is
    /// known; the heading says so.
    fn wiki_missed_here(&self) -> Vec<(String, Vec<usize>)> {
        // Warning: **Only a chapter.** A listing has no path, and `:wiki` twice in a
        // row would otherwise read its own report back — 「有身體：第 12 行」
        // says nothing about the book. The wiki itself is out for the same
        // reason: every entry begins `## 名字`, so it would report all of them.
        let Some(here) = self.current_buffer().path().map(Path::to_path_buf) else {
            return Vec::new();
        };
        if self.is_wiki_file(&here) {
            return Vec::new();
        }
        // Grouped by first character so that most lines cost one scan of their
        // own characters and no search at all.
        let mut by_first: HashMap<char, Vec<&str>> = HashMap::new();
        for name in self.wiki.by_name.keys() {
            let mut cs = name.chars();
            // One-character names are reported already, as never-markable.
            if let (Some(first), Some(_)) = (cs.next(), cs.next()) {
                by_first.entry(first).or_default().push(name);
            }
        }
        if by_first.is_empty() {
            return Vec::new();
        }
        let rope = self.current_buffer().rope();
        let mut missed: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for line in 0..rope.len_lines() {
            if self.line_is_literal(line) {
                continue;
            }
            let chars = crate::zong::line_chars(rope, line);
            if !chars.iter().any(|c| by_first.contains_key(c)) {
                continue;
            }
            // **Every hit first, and only then the segmenter** — cutting a line
            // into words is the expensive half, and a first character in common
            // (人, 有) is not a hit. On a chapter where the names really are
            // everywhere this saves nothing; on a real one it skips most lines.
            let mut hits: Vec<(usize, &str)> = Vec::new();
            for (at, c) in chars.iter().enumerate() {
                let Some(names) = by_first.get(c) else {
                    continue;
                };
                for name in names {
                    let long = name.chars().count();
                    if at + long <= chars.len()
                        && chars[at..at + long].iter().collect::<String>() == **name
                    {
                        hits.push((at, name));
                    }
                }
            }
            if hits.is_empty() {
                continue;
            }
            let marked = self.wiki_names_on_line(line);
            for (at, name) in hits {
                let long = name.chars().count();
                if marked.iter().any(|&(a, b)| a == at && b == at + long) {
                    continue;
                }
                // Six is one more than the report prints: enough to say 「and
                // more」 without keeping a concordance of a name on every page.
                let seen = missed.entry(name).or_default();
                if seen.len() < 6 {
                    seen.push(line + 1);
                }
            }
        }
        missed
            .into_iter()
            .map(|(name, lines)| (name.to_string(), lines))
            .collect()
    }
}

/// What became of the file a `[yumete]` line names (#287).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiInclude {
    /// The name as written, for the title of the panel.
    pub named: String,
    /// Where it resolves to, whether or not it is there.
    pub path: PathBuf,
    /// What the last read made of it — `None` when this file is not one the
    /// wiki reached for at all (a directive in a chapter, say).
    pub state: Option<crate::wiki::Source>,
}

impl Editor {
    /// The `[yumete] 檔名` line the cursor is on, if it is on one.
    ///
    /// **Only in a wiki file**: a directive in a chapter is a note to self,
    /// and honouring it would make every file in the book a wiki source.
    pub fn wiki_include_here(&self) -> Option<WikiInclude> {
        let here = self.current_buffer().path()?.to_path_buf();
        if !self.is_wiki_file(&here) {
            return None;
        }
        let rope = self.current_buffer().rope();
        let line = rope.line(self.cursor_line()).to_string();
        // Inside a comment, and the first thing in it — the loader's own rule,
        // asked the same way so the two can never disagree.
        let named = line
            .split("[yumete]")
            .nth(1)?
            .trim_end_matches(['\n', '\r'])
            .trim_end_matches("-->")
            .trim_end_matches("%%")
            .trim()
            .to_string();
        if named.is_empty() {
            return None;
        }
        let path = here.parent().unwrap_or(Path::new(".")).join(&named);
        let same = |a: &Path| std::fs::canonicalize(a).ok() == std::fs::canonicalize(&path).ok();
        let state = self.wiki.sources.iter().find(|source| match source {
            crate::wiki::Source::Read { path: p, .. } => same(p),
            crate::wiki::Source::Missing { path: p } => same(p) || p == &path,
            crate::wiki::Source::Unreadable { path: p, .. } => same(p) || p == &path,
            crate::wiki::Source::Again { path: p } => same(p) || p == &path,
            crate::wiki::Source::Refused { named: n, .. } => *n == named,
            crate::wiki::Source::TooMany { named: n } => *n == named,
            crate::wiki::Source::Folder { path: p, .. } => same(p),
        });
        Some(WikiInclude {
            named,
            path,
            state: state.cloned(),
        })
    }

    /// `gf` on a `[yumete]` line: open the file it names, existing or not —
    /// the way `gf` opens a `#include`\'s chapter.
    pub(super) fn open_wiki_include(&mut self) -> bool {
        let Some(include) = self.wiki_include_here() else {
            return false;
        };
        if let Err(err) = self.open_file(&include.path) {
            self.status = say!("buffer.cannot-open", include.named, err);
        }
        true
    }
}
