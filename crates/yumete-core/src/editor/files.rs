//! The buffers, the files behind them, and going between them (#296).
//!
//! Opening, closing, naming, counting, grepping, following a link, exporting.
//! The 字數 report and the progress log sit here because they are questions
//! about the document as a file, not about the text under the cursor.

use super::*;

/// **A PDF being typeset for `:export-as-preview`**: the
/// compiler's answer to come, the compiler itself, the file it writes, the
/// one that file becomes, and how many open files of the book had unsaved
/// changes when it began.
pub(super) struct Typesetting {
    answer: std::sync::mpsc::Receiver<Typeset>,
    child: std::sync::Arc<std::sync::Mutex<std::process::Child>>,
    draft: PathBuf,
    target: PathBuf,
    unsaved: usize,
    /// `:export`'s words on the line, which the Typst file's own settings
    /// stand in for ([`left_out`]).
    left_out: Vec<String>,
}

/// What the compiler's thread sends the loop: each package Typst starts to
/// download, as it starts, and then the end.
enum Typeset {
    Downloading(String),
    Done(Result<(), String>),
}

/// **Listen to the compiler's stderr**, passing on each package it
/// downloads; what it said, for its complaint.
fn listen(stderr: impl std::io::Read, tell: &std::sync::mpsc::Sender<Typeset>) -> String {
    crate::export::read_typst_stderr(stderr, |spec| {
        let _ = tell.send(Typeset::Downloading(spec));
    })
}

/// The compiler's complaint: its first `error:` line, or else its first line
/// that says anything and is not a download.
fn complaint(said: &str) -> String {
    let lines = || said.lines().map(str::trim).filter(|l| !l.is_empty());
    lines()
        .find(|l| l.starts_with("error"))
        .or_else(|| lines().find(|l| crate::export::downloading_package(l).is_none()))
        .unwrap_or("")
        .to_string()
}

/// `said`, and the words of `:export` the line held that this export does
/// not take, with the reason: a Typst file sets its own page, fonts and the
/// rest; a Markdown preview is exported as it is drawn. Passing them on to
/// the compiler would mean a wrapper file around the reader's own, whose
/// `#set` rules would win over the wrapper's anyway — so they are said
/// rather than half-honoured.
fn left_out(said: String, left_out: &[String], typst: bool) -> String {
    match (left_out.is_empty(), typst) {
        (true, _) => said,
        (false, true) => say!("export.left-out-typst", said, left_out.join(", ")),
        (false, false) => say!("export.left-out-preview", said, left_out.join(", ")),
    }
}

/// **A typesetting given up ends with nothing left behind**: the compiler
/// stopped, if it still runs, and the file it was writing removed — not
/// `typst` running on its own and a hidden `.book.pdf.yumete-<pid>.pdf` that
/// nobody would rename or delete.
/// Once the answer is taken the draft is the target already, and removing
/// it finds nothing.
impl Drop for Typesetting {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        let _ = std::fs::remove_file(&self.draft);
    }
}

/// **The draft a typesetting writes**, `.<name>.yumete-<pid>.pdf` beside
/// the target, and whose it is: the pid in its name.
fn draft_of(target: &Path, pid: u32) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    target.with_file_name(format!(".{name}.yumete-{pid}.pdf"))
}

/// **Drafts of `target` that a yumete no longer running left**:
/// one that crashed or was killed mid-typeset never removed its draft. The
/// next export to the same file removes those whose pid is gone; one
/// another yumete is still writing is left to it.
fn remove_abandoned_drafts(target: &Path) {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let prefix = format!(".{name}.yumete-");
    let folder = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let pid = file
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(".pdf"))
            .and_then(|pid| pid.parse::<u32>().ok());
        if let Some(pid) = pid {
            if pid != std::process::id() && !crate::buffer::pid_is_running(pid) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// **拆注音只拆得動一本書**。拆是逐行的，而注音是稿子裏的東西——一份
/// 語料檔裏偶爾出現的兩行 `<ruby` 不值那一趟。
const BIGGEST_TO_COUNT_RUBY: usize = 16 * 1024 * 1024;

impl Editor {
    /// A count of what has been written, for `:count`.
    ///
    /// Reported three ways, because "how long is it" has three answers in
    /// Chinese: a publisher counts **字** — the 漢字 themselves — while a word
    /// processor counts every character including punctuation, and in dialogue the
    /// two differ by ten per cent or more. With a selection it counts that
    /// instead of the whole file, which is how a scene gets measured rather
    /// than a book.
    ///
    /// Ruby markup is not writing: `<ruby>永和<rt>えいわ</rt></ruby>` is two 字
    /// and two 字符, not the twenty-odd characters the tags take on disk.
    /// **The live count**: the selection's, when one was made, and the whole
    /// buffer's, by Word's rule ([`crate::units`]). `None` for a buffer past
    /// `super::edits::BIGGEST_TO_LOG`, which is a corpus rather than a chapter and would
    /// cost a recount on every key.
    pub fn live_count(&self) -> Option<(Option<usize>, usize)> {
        let buffer = self.current_buffer();
        let rope = buffer.rope();
        if rope.len_bytes() > super::edits::BIGGEST_TO_LOG {
            return None;
        }
        let (id, revision) = (buffer.id(), buffer.revision());
        let mut cache = self.count_cache.borrow_mut();
        // **Counted again back in Normal mode**: in Insert mode the count
        // stands as it was, so a key typed in a long book does not count the
        // book.
        let whole = match cache.0 {
            Some((i, r, n))
                if i == id && (r == revision || self.mode == crate::input::Mode::Insert) =>
            {
                n
            }
            _ => {
                let n = self.units_in_rope(rope);
                cache.0 = Some((id, revision, n));
                n
            }
        };
        let picked = (self.span().0 != self.span().1).then(|| {
            let (start, end) = self.selection();
            match cache.1 {
                Some((i, r, s, e, n)) if (i, r, s, e) == (id, revision, start, end) => n,
                _ => {
                    let n = self.units_in_text(&rope.slice(start..end).to_string());
                    cache.1 = Some((id, revision, start, end, n));
                    n
                }
            }
        });
        Some((picked, whole))
    }

    pub(super) fn count_report(&self) -> String {
        let rope = self.current_buffer().rope();
        let (start, end) = self.selection();
        // Whether the writer *made* a selection is a question about the span
        // they dragged, not about the range an edit would take — that one is
        // never empty, since it always holds the cursor's own grapheme.
        let (text, what) = if self.span().0 != self.span().1 {
            (
                rope.slice(start..end).to_string(),
                say!("count.of-selection"),
            )
        } else {
            (rope.to_string(), say!("count.whole-file"))
        };
        let (han, chars, paragraphs) = self.counts_of(&text);
        say!(
            "count.report",
            what,
            self.units_in_text(&text),
            han,
            chars,
            paragraphs
        )
    }

    /// **`:info`：這份檔案是什麼**。
    ///
    /// 這個名字歸真正回答「這個文檔的信息」的一頁；即時信息那一條叫 `:instant-info`。
    ///
    /// `servers` 是**前端填的那一行**——哪幾個語言服務器在看着這一份，只有它知道
    /// （`Servers::watching`）。核心這一頭把整張表排好，留那一格給它，於是表的形
    /// 狀只有一處說得算。
    /// `:info` 問出去了没有——前端每輪取一次。
    pub fn take_file_info_request(&mut self) -> bool {
        std::mem::take(&mut self.file_info_request)
    }

    /// **Where the current file is and how it is written**: the rows of
    /// `:info` that the status line's file name cannot hold, for its hover
    /// as for the report — one reading of each, so the two never disagree.
    pub fn file_facts(&self) -> FileFacts {
        let buffer = self.current_buffer();
        let path = buffer.path().map(|p| p.to_path_buf());
        let modified = path
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|it| it.modified().ok())
            .map(when_was);
        FileFacts {
            path,
            root: self.project_root(),
            encoding: crate::encoding::name(buffer.encoding()).to_string(),
            // 換行符：檔案自己那一種（`\r\n` 的檔存回去還是 `\r\n`，#309）。
            ending: match buffer.ending() {
                "\r\n" => "CRLF",
                _ => "LF",
            },
            modified,
        }
    }

    /// **The indent `>`, Tab and Enter write**, for `:info`: so many spaces
    /// or a TAB, and whether the file's own indentation said so.
    fn indent_unit_report(&self) -> String {
        let width = self.indent_width();
        let unit = match self.tab_spaces() {
            true => say!("file.indent-spaces", width),
            false => say!("file.indent-tab", width),
        };
        let local = self.current_buffer().local();
        let said = self.current_buffer().editorconfig();
        let guessed = self.current_buffer().guessed();
        let from_the_text = (local.indent_width.is_none()
            && said.indent_width.is_none()
            && guessed.indent_width.is_some())
            || (local.tab_spaces.is_none()
                && said.tab_spaces.is_none()
                && guessed.tab_spaces.is_some());
        match from_the_text {
            true => say!("file.indent-guessed", unit),
            false => unit,
        }
    }

    pub fn file_report(&self, servers: Option<String>, checking: bool) -> String {
        let buffer = self.current_buffer();
        let facts = self.file_facts();
        let path = facts.path.clone();
        let text = buffer.rope().to_string();
        let (han, chars, _) = self.counts_of(&text);
        let yes_no = |yes: bool| match yes {
            true => say!("file.yes"),
            false => say!("file.no"),
        };
        let mut out = format!("# {}  {}\n\n", say!("file.title"), buffer.display_name());
        let mut rows: Vec<(String, String)> = Vec::new();
        let mut row = |name: String, what: String| rows.push((name, what));
        match &path {
            Some(path) => row(
                say!("file.where"),
                format!("`{}`", crate::buffer::plain_spelling(path)),
            ),
            None => row(say!("file.where"), say!("file.never-saved")),
        }
        let on_disk = path.as_ref().and_then(|p| std::fs::metadata(p).ok());
        row(
            say!("file.size"),
            match &on_disk {
                Some(it) => how_big(it.len()),
                None => say!("file.never-saved"),
            },
        );
        row(say!("file.unsaved"), yes_no(buffer.is_modified()));
        row(say!("file.readonly"), yes_no(buffer.is_readonly()));
        row(say!("file.lines"), buffer.line_count().to_string());
        row(say!("file.chars"), chars.to_string());
        row(say!("file.han"), han.to_string());
        row(say!("file.language"), buffer.syntax().name().to_string());
        row(say!("file.ending"), facts.ending.to_string());
        row(say!("file.encoding"), facts.encoding);
        if let Some(said) = &buffer.local().said {
            row(say!("file.modeline"), format!("`{said}`"));
        }
        // **Which `.editorconfig` files counted, and what was taken from
        // them**, the closest last as they were read.
        let said = buffer.editorconfig();
        if !said.files.is_empty() {
            let files: Vec<String> = said
                .files
                .iter()
                .map(|f| format!("`{}`", crate::buffer::plain_spelling(f)))
                .collect();
            let pairs = match said.pairs.is_empty() {
                true => say!("file.editorconfig-nothing"),
                false => format!("`{}`", said.pairs.join(" ")),
            };
            row(
                say!("file.editorconfig"),
                format!("{}: {pairs}", files.join(", ")),
            );
        }
        if !said.skipped.is_empty() {
            let files: Vec<String> = said
                .skipped
                .iter()
                .map(|f| format!("`{}`", crate::buffer::plain_spelling(f)))
                .collect();
            row(say!("file.editorconfig-skipped"), files.join(", "));
        }
        row(say!("file.indent-unit"), self.indent_unit_report());
        if let Some(when) = facts.modified {
            row(say!("file.modified-at"), when);
        }
        row(say!("file.root"), format!("`{}`", facts.root.display()));
        // The diagnostics beside the servers that said them: the same three
        // numbers the status line's cell is drawn from. Said whenever a server
        // is `checking` the file or anything has been said, so a clean file
        // under a running server reads 「0, 0, 0」 rather than nothing — and a
        // server that was not found, having checked nothing, gets no zeros.
        let [errors, warnings, info] = self.problem_counts();
        let counted = errors + warnings + info > 0;
        if let Some(servers) = servers {
            row(say!("file.servers"), servers);
        }
        if checking || counted {
            row(
                say!("file.problems"),
                say!("file.problem-counts", errors, warnings, info),
            );
        }
        out.push_str(&name_value_table(&rows));
        out
    }

    /// **一段文字有幾個漢字、幾個字、幾段**——`:count` 和 `:info` 共用這一支。
    ///
    /// 「字」不含空白，而且**不含標記**（見 [`Self::without_markup`]：注音那一族
    /// 算它注的那幾個字，不算標籤）。兩處各數一遍就是兩個答案，而它們說的是同一
    /// 件事。
    pub(super) fn counts_of(&self, text: &str) -> (usize, usize, usize) {
        let paragraphs = text.lines().filter(|l| !l.trim().is_empty()).count();
        let prose = self.without_markup(text);
        // **一個字是一個字簇，不是一個碼位**。
        //
        // `葛`＋U+E0100（異體字選擇符）是**一個**字；按碼位數的話 `:count` 報「漢字 1
        // 字數 2」，而列數按字簇算，同一幀裏兩個數說的就不是一件事。
        //
        // 漢字那一格不用改：選擇符不是漢字，`is_han` 本來就只數到基字那一個。
        let whole: String = prose.iter().collect();
        let chars = yumete_cjk::graphemes(&whole)
            .filter(|g| !g.chars().all(char::is_whitespace))
            .count();
        let han = prose.iter().filter(|&&c| is_han(c)).count();
        (han, chars, paragraphs)
    }

    /// `text` with every ruby group reduced to the base it annotates — what a
    /// reader would see on the page, which is what a word count is of.
    fn without_markup(&self, text: &str) -> Vec<char> {
        let dialects = self.ruby;
        if dialects.is_empty() {
            return text.chars().collect();
        }
        let mut out = Vec::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            let chars: Vec<char> = line.chars().collect();
            let groups = crate::ruby::groups(&chars, dialects);
            let mut at = 0;
            for group in groups {
                out.extend_from_slice(&chars[at..group.start]);
                // The base as it reads, not as it is written: a Typst call
                // holds `\"` where the sentence has a quote (#332).
                let base: String = group.base_text(&chars).iter().collect();
                out.extend(group.dialect.unescape(&base).chars());
                at = group.end;
            }
            out.extend_from_slice(&chars[at..]);
        }
        out
    }

    /// **一行裏的 字** — the publisher's count, ruby markup reduced to its base,
    /// counted by Word's rule ([`crate::units`]).
    ///
    /// The same rule [`Editor::count_report`] answers with, so 進度 and `:count`
    /// can never disagree about how long a chapter is. `n` carries a word that
    /// runs on from the line's last piece into the next.
    pub(super) fn units_in_line(&self, line: &str, n: &mut crate::units::Units) {
        let dialects = self.ruby;
        // 這一行裏不可能有注音組的話，走和「沒有方言」一樣的那一趟（見
        // [`crate::ruby::might_be_in`]）。没有注音方言就没有標記要還原。
        if dialects.is_empty() || !crate::ruby::might_be_in(line, dialects) {
            return n.feed(line);
        }
        let chars: Vec<char> = line.chars().collect();
        let mut at = 0;
        for group in crate::ruby::groups(&chars, dialects) {
            chars[at..group.start].iter().for_each(|&c| n.feed_char(c));
            // The base as it reads, not as it is written: a Typst call
            // holds `\"` where the sentence has a quote (#332).
            let base: String = group.base_text(&chars).iter().collect();
            n.feed(&group.dialect.unescape(&base));
            at = group.end;
        }
        chars[at..].iter().for_each(|&c| n.feed_char(c));
    }

    /// **一整份稿子有幾個字，不抄一份出來數**（#343）。
    ///
    /// Warning: 不許 `han_in(&rope.to_string())`——那是**每一次存檔**一次。八 MB 的
    /// 稿子每存一次先抄一份八 MB 的 `String`，`without_markup` 再抄一份
    /// `Vec<char>`（一個 `char` 四字節，三十二 MB）。這一支按行走，峯值是最長
    /// 那一行；没有注音方言的時候連行都不抄。
    /// The same count over a piece of text, a selection's.
    fn units_in_text(&self, text: &str) -> usize {
        let mut n = crate::units::Units::default();
        text.split_inclusive('\n')
            .for_each(|line| self.units_in_line(line, &mut n));
        n.total()
    }

    pub(super) fn units_in_rope(&self, rope: &ropey::Rope) -> usize {
        // **先問一句「這份正文裏到底有沒有注音」**。出廠的 `ruby` 是
        // `Dialects::only(Html)`——**不是空的**——不先問的話每一份稿子都走底下那一支：
        // 逐行 `to_string()` 再逐行 `Vec<char>`，412 萬行就是 824 萬次分配。量過，
        // 3.91 GB 的檔上 7.9 秒，而開一個檔必付一次（`add_buffer` 要記下「這一天從
        // 哪裏開始」）。
        //
        // Warning: **一塊一塊地數，別走 `rope.chars()`**：答案逐字相同，而每個字過一
        // 次樹要多付三倍（5.18 秒對 1.54 秒）。
        let plain = || {
            let mut n = crate::units::Units::default();
            rope.chunks().for_each(|c| n.feed(c));
            n.total()
        };
        if self.ruby.is_empty() {
            return plain();
        }
        // **大過這個就不拆注音**：逐行拆是整份的（412 萬行就是 412 萬趟），而注音是
        // 稿子裏的東西。一個 3.91 GB 的語料檔整份只有**兩行**帶 `<ruby` 的話，為那
        // 兩行付 6.7 秒；不拆的代價是那兩行裏注音自己的那幾個漢字也算進字數，而這個
        // 數是「今天寫了多少」的起點，不是稿費。
        if rope.len_bytes() > BIGGEST_TO_COUNT_RUBY {
            return plain();
        }
        // 有沒有注音，先一趟便宜的掃描問一句——沒有就不必逐行拆。
        if !rope
            .chunks()
            .any(|c| crate::ruby::might_be_in(c, self.ruby))
        {
            return plain();
        }
        // Warning: **一個緩衝重複用，別一行一個 `String`**。一個檔 412 萬行，而
        // 整份裏只有**兩行**帶注音——真的要逐行拆的時候，貴的不是拆，是那 412 萬次
        // 分配。`units_in_line` 自己也先問一句 `might_be_in`，所以其餘那 412 萬行走的
        // 是和「沒有方言」一樣的那一趟。
        let mut line = String::new();
        let mut n = crate::units::Units::default();
        for i in 0..rope.len_lines() {
            line.clear();
            line.extend(rope.line(i).chunks());
            self.units_in_line(&line, &mut n);
        }
        n.total()
    }

    /// Today, as the writer's own calendar has it (Feature #244).
    ///
    /// The offset is asked of the system **once** and kept: it costs a process,
    /// and a session that outlives a daylight-saving change is a session where
    /// one day's rows are an hour out — which no writing log has ever cared
    /// about.
    fn today(&mut self) -> String {
        let offset = match self.time_offset {
            Some(offset) => offset,
            None => {
                let offset = crate::progress::local_offset();
                self.time_offset = Some(offset);
                offset
            }
        };
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        crate::progress::today(secs, offset)
    }

    /// Where this book keeps its 寫作進度, whether or not it is there yet.
    ///
    /// The log belongs to the **book**, not to the chapter, so the search walks
    /// up for an existing log or for the `.yumete/` a book already has — a
    /// novel written as twenty files in one directory gets one ledger, and
    /// `第一章.md` opened from anywhere finds it.
    /// Warning: **問[項目根][`Editor::root`]，不自己再走一趟**。自己按緩衝區走、認
    /// 「已經有 `progress.tsv`」或「有一個 `.yumete/` 目録」的話，就和項目根那一支的
    /// 走法不一樣（那一支還認 `.git`）。清單没有自己的檔名，而項目根本來就不問
    /// 緩衝區。
    fn progress_path(&self) -> Option<PathBuf> {
        Some(self.root().join(".yumete").join("progress.tsv"))
    }

    /// The directory a project-wide command should walk — this book, not this
    /// shell (#361).
    ///
    /// `:grep`, `Space f`, the sidebar and `:word-discover` all mean 「every
    /// file in this book」, and the book is where the manuscript is, not where
    /// the terminal happened to be standing when it started. Rooting them at
    /// the working directory holds only by coincidence — the coincidence that a
    /// reader `cd`s to the book before opening a chapter. Opened from anywhere
    /// else it would search the wrong tree, silently and plausibly: a `:grep`
    /// over sixty chapters in a temporary directory would answer out of
    /// whatever repository the shell stood in.
    ///
    /// The walk goes up from the file for a `.yumete` first — that is where a
    /// book already keeps its config, its `words.txt` and its `tables/` — then
    /// for a `.git`, and settles for the directory the file itself is in. Only
    /// a session with no named file left in it falls back to the working
    /// directory.
    ///
    /// **Public because a language server needs it.** A server is started
    /// *in* the project (#53/#54) — asked to analyse a crate from anywhere
    /// else it finds no `Cargo.toml` and answers about nothing, silently.
    /// **這一節坐在哪個項目上。**
    ///
    /// 文件樹的根、`空格 f`、「項目」這個搜索範圍、詞表、百科、表格規格、語言
    /// 服務器的 `rootUri` 問的都是這一支——屏幕上那幾處說的必須是同一個地方，
    /// 否則樹裏看得見的和搜得到的不是一批檔。
    ///
    /// Warning: **它是[工作路徑][`Editor::working_dir`]的函數，不存**（照 helix）。
    /// 不許有三個答案（一格釘死的根、一支按打開的緩衝區現算的根、再加工作路徑）。
    /// helix 只有一個可變的東西（cwd），工作區是 `find_workspace()` 當場從它往上
    /// 算出來的；這裏照辦。
    ///
    /// 於是：`gd` 跳進別人的源碼它**不動**（工作路徑没動），`:cd` 一改它**跟着
    /// 改**。
    pub fn root(&self) -> PathBuf {
        self.project_root()
    }

    /// 家目錄——`:cd` 不帶參數去的地方（照 helix 與 vim）。
    ///
    /// Warning: **`yumete-core` 不依賴 `yumete-config`**，所以那一頭那支
    /// `home_dir` 借不過來。同 `downloads_dir`（`editor.rs`）的那幾行。
    pub(super) fn home_dir() -> Option<PathBuf> {
        std::env::var("HOME")
            .ok()
            .filter(|h| !h.is_empty())
            .or_else(|| std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty()))
            .map(PathBuf::from)
    }

    /// 開頭那個 `~` 換成家目錄；没有 `~` 就原樣。
    ///
    /// Warning: **只認 `~` 自己和 `~/`**。剝掉任何開頭的 `~` 的話，
    /// `~notyou/x.md`（別人的家目錄，shell 的寫法）成了 `$HOME/notyou/x.md`，而一個
    /// 真的叫 `~草稿.md` 的檔成了 `$HOME/草稿.md`。`yumete_config::expand_tilde` 是
    /// 同一條規矩（有一條測試釘着）。
    /// **一個打進來的路徑，解成實在的那一個**——`~` 展開，相對的按
    /// [工作路徑][`Editor::working_dir`]算。
    ///
    /// Warning: **一條規矩，一處寫**。讀的（`:open`）和寫出去的（`:write-as` 等）
    /// 要是各算各的，`:cd sub` 之後 `:write-as z.md` 會把檔存進上一層，而狀態欄說
    /// 「存了 z.md」——同一個會話裏讀和寫對「相對於哪裏」給出兩種答案。
    ///
    /// `~` 也是這裏展開的，所以 `:write-as ~` 不會造出一個**叫 `~` 的檔**。
    pub(super) fn here_path(&self, path: &str) -> PathBuf {
        let full = Self::expand_tilde(path.trim());
        match full.is_absolute() {
            true => full,
            false => self.working_dir().join(full),
        }
    }

    pub(super) fn expand_tilde(path: &str) -> PathBuf {
        let rest = match path {
            "~" => Some(""),
            _ => path.strip_prefix("~/"),
        };
        match (rest, Self::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(path),
        }
    }

    /// **工作路徑**——`空格 F` 搜的那個目錄。
    ///
    /// 和[項目路徑][`Editor::root`]是兩件事：項目路徑是**從打開的那個檔往上找
    /// `.git`/`.yumete` 找到的那一層**，啓動時定一次；工作路徑是**你敲 `ye`
    /// 的那個目錄**，`:cd` 改得動。在項目根上敲 `ye` 的話兩者相同，從子目錄
    /// 進去纔分得開。
    pub fn working_dir(&self) -> PathBuf {
        self.working_dir
            .clone()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }

    /// `:cd <路徑>`。回 `false` ＝ 那裏没有這個目錄。
    pub fn set_working_dir(&mut self, at: &Path) -> bool {
        let full = match at.is_absolute() {
            true => at.to_path_buf(),
            false => self.working_dir().join(at),
        };
        if !full.is_dir() {
            return false;
        }
        let now = std::fs::canonicalize(&full).unwrap_or(full);
        self.working_dir_before = Some(self.working_dir());
        self.working_dir = Some(now);
        true
    }

    /// `:cd -`。回 `None` ＝ 還没有上一個。
    pub fn working_dir_back(&mut self) -> Option<PathBuf> {
        let back = self.working_dir_before.take()?;
        self.working_dir_before = Some(self.working_dir());
        self.working_dir = Some(back.clone());
        Some(back)
    }

    /// **`:cd`/`:pwd`**。照 helix 與 vim：不帶參數回家目
    /// 錄，`-` 回上一個。改的是[工作路徑][`Editor::working_dir`]這一格，
    /// **不是進程的 cwd**——真去 `chdir` 會悄悄改掉別處七八個讀
    /// `current_dir()` 的地方。
    pub(super) fn change_dir(
        &mut self,
        where_to: Option<&str>,
    ) -> Result<CommandOutcome, EditorError> {
        let asked = match where_to {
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

    /// **`:open <path>`**, with vim's `++enc=` before it.
    pub(super) fn open_command(&mut self, path: String) -> Result<CommandOutcome, EditorError> {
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
                self.current_buffer_mut()
                    .reread_as(encoding)
                    .map_err(EditorError::Io)?;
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
        self.open_file_as(self.here_path(path.as_ref()), told)
            .map_err(EditorError::Io)?;
        // A file opened mid-session can carry a draft just as one named
        // on the command line can.
        self.announce_recovery();
        Ok(CommandOutcome::Continue)
    }

    /// **命令行給的是一個文件夾，那就定[工作路徑][`Editor::working_dir`]。**
    ///
    /// 給一個**檔**不動——照 helix（`helix-term/src/main.rs`：只有目錄參數與
    /// `-w` 設 cwd）。項目路徑不另存，[`Editor::root`] 當場從工作路徑往上算。
    ///
    /// Warning: **給一個檔不讓工作路徑動一格。** 那樣只在「從項目外面敲一個項目裏
    /// 的檔」時有用（`ye 卷一/一.md` 從 `/tmp` 敲時 `空格 f` 不列 `/tmp`），**對項目
    /// 路徑毫無幫助**：`cd /repo && ye docs/manual.md` 兩種規矩算出來的項目都是
    /// `/repo`（往上走本來就會走過 `docs/`）。而代價是每一次從子目録啓動都要付：
    /// `:pwd` 報一個你没打過的目録、`:open README.md` 解到 `docs/` 底下去（那個檔
    /// 不在就**一聲不吭地**開一個空緩衝，`:w` 在錯的地方造檔）、`!cargo test` 跑在
    /// `docs/` 裏。
    pub fn set_root(&mut self, at: &Path) {
        let full = match at.is_absolute() {
            true => at.to_path_buf(),
            false => std::env::current_dir().unwrap_or_default().join(at),
        };
        let Some(here) = full.is_dir().then_some(full) else {
            return;
        };
        self.working_dir = Some(std::fs::canonicalize(&here).unwrap_or(here));
    }

    pub fn project_root(&self) -> PathBuf {
        self.project_root_from(&self.working_dir())
    }

    /// The same, told where 「here」 is.
    ///
    /// Warning: **不看打開了哪幾個檔**（照 helix 的 `find_workspace`）。按緩衝區
    /// 算的話，`gd` 跳進 rustup 的源碼之後整個「項目」跟着跑。
    fn project_root_from(&self, here: &Path) -> PathBuf {
        book_root(here)
    }

    /// **這個檔屬於哪個項目**——從它自己往上找，不從 cwd 找。
    ///
    /// 語言服務器要的是這一個：它既是 `rootUri`，也是子進程的工作目錄。用
    /// [`Self::project_root`]（＝從 cwd 往上找）的話，**在別的目錄裏打開一個項目的
    /// 檔，服務器被起在錯的根上**，一條診斷都不回。helix 分得很清楚：
    /// `find_workspace` 看 cwd，而 `find_lsp_workspace` 從那個檔往上爬。
    ///
    /// 没有檔名的緩衝回 `project_root()` —— 那時候 cwd 是唯一的線索。
    pub fn lsp_root(&self) -> PathBuf {
        let Some(dir) = self.current_buffer().path().and_then(|p| p.parent()) else {
            return self.project_root();
        };
        self.lsp_root_of(dir)
    }

    /// [`Self::lsp_root`] of a file in `dir`: the root a language server
    /// would be started on for it.
    pub(super) fn lsp_root_of(&self, dir: &Path) -> PathBuf {
        // **語言自己的根記號先問**（照 helix 的 `roots`）。
        //
        // `book_root` 只認 `.yumete` 和 `.git`——那是**這本書**的根，而服務器要的
        // 是**這個項目**的根。不先問的話，一個没有 `.git` 的 crate（`cargo new`
        // 之後還没 `git init`，測試的固定裝置也是）把 `src/` 本身當成根交出去，
        // rust-analyzer 找不到 `Cargo.toml`，`gd` 答「未查到定義位置」——而診斷和
        // hover 照樣有，因為那兩樣單檔也答得出來，所以看着像只有 `gd` 壞了。
        //
        // Warning: **最外面那一個贏**。工作區裏一個 crate 的 `Cargo.toml` 和倉根
        // 的那一個都在，要的是倉根那一個（`cargo` 自己也是這麼找工作區的）。
        const ROOTS: [&str; 6] = [
            "Cargo.toml",
            "go.mod",
            "pyproject.toml",
            "package.json",
            "pixi.toml",
            "compile_commands.json",
        ];
        let outermost = dir
            .ancestors()
            .filter(|step| ROOTS.iter().any(|mark| step.join(mark).exists()))
            .last()
            .map(Path::to_path_buf);
        match outermost {
            Some(root) => root,
            None => self.project_root_from(dir),
        }
    }

    /// This book's log as it stands on disk. Missing is empty, not an error.
    fn progress_log(&self, path: &Path) -> crate::progress::Log {
        std::fs::read_to_string(path)
            .map(|text| crate::progress::Log::from_text(&text))
            .unwrap_or_default()
    }

    /// Write the log back, answering with what went wrong.
    ///
    /// Warning: **Atomically, like every other write to a reader's file.** This one
    /// rewrites the *whole* ledger on every successful save, and `fs::write`
    /// truncates before it writes: a full disk, a power cut or a `kill` inside
    /// that window leaves months of `:count-progress` history as an empty file
    /// or half a line — silently, because the caller drops the error on
    /// purpose. `write_file_atomically` writes a temporary beside it and
    /// renames, so the old ledger survives every failure intact.
    fn write_progress_log(&self, path: &Path, log: &crate::progress::Log) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        crate::buffer::write_file_atomically(path, &log.to_text())
    }

    /// Record what this file holds now, after a save (Feature #244).
    ///
    /// **It is silent, and it makes nothing.** A save must not fail, or even
    /// say anything, because a progress log could not be written — and a
    /// manuscript is not the only thing an editor saves. A ledger appears when
    /// the writer asks for one (`:count-target`, `:count-progress`), never because a
    /// config file was edited in a directory that had never heard of yumete;
    /// after that every save keeps it up to date.
    pub(super) fn note_progress(&mut self) {
        let Some(path) = self.progress_path() else {
            return;
        };
        if !path.is_file() {
            return;
        }
        let Some(name) = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
        else {
            return;
        };
        let full = self.current_buffer().path().map(Path::to_path_buf);
        // Warning: **只記這本書自己的檔**。只問「有没有這本賬」、不問「這一份在不在
        // 這本書裏」的話，**在書開着的時候隨手存一個別處的檔，那個檔名就進了寫稿人
        // 的寫作進度**——`cargo test` 在 `$TMPDIR` 裏存臨時檔而 cwd 在倉裏，
        // `.yumete/progress.tsv` 就會攢下臨時檔名，混在真的章節中間。
        //
        // 上面那段註釋防的是「這本賬不存在」（「a config file was edited in a
        // directory that had never heard of yumete」），這一句防的是「這一份不屬於
        // 這本書」。和搜索那邊同一條規矩（`the_open_one_in_scope`）。
        let here = full
            .as_deref()
            .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
        let book = std::fs::canonicalize(self.root()).unwrap_or_else(|_| self.root());
        if !here.is_some_and(|p| p.starts_with(&book)) {
            return;
        }
        let now = self.units_in_rope(self.current_buffer().rope());
        let opened = full
            .as_ref()
            .and_then(|p| self.opened_with.get(p).copied())
            .unwrap_or(now);
        let date = self.today();
        let mut log = self.progress_log(&path);
        log.note(&date, &name, opened, now);
        let _ = self.write_progress_log(&path, &log);
    }

    /// `:count-progress` — 寫作進度: today against the target, and every day before.
    pub(super) fn progress_report(&mut self) {
        let Some(path) = self.progress_path() else {
            self.status = say!("progress.no-file");
            return;
        };
        let mut log = self.progress_log(&path);
        // Asking is enough to open the ledger: `:count-progress` on a book that has
        // never been counted answers 「還没有記錄」 *and* starts today's row, so
        // that the next save has somewhere to go. Nothing else in this editor
        // asks a writer to say 「yes, really」 twice.
        let name = self
            .current_buffer()
            .path()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let here = self.units_in_rope(self.current_buffer().rope());
        let date = self.today();
        if let Some(name) = name {
            let full = self.current_buffer().path().map(Path::to_path_buf);
            let opened = full
                .as_ref()
                .and_then(|p| self.opened_with.get(p).copied())
                .unwrap_or(here);
            log.note(&date, &name, opened, here);
            if let Err(why) = self.write_progress_log(&path, &log) {
                self.status = say!("progress.cannot-write", path.display(), why);
                return;
            }
        }
        let days = log.days();
        let today = log.written_on(&date);
        let streak = log.streak(&date);
        if days.iter().all(|(_, written)| *written == 0) && days.len() <= 1 {
            self.status = say!("progress.nothing-yet");
            return;
        }
        // The bar is measured against the target when there is one, and against
        // the best day there has been when there is not — a writer without a
        // target still wants to see Tuesday next to Wednesday.
        let scale = log
            .target
            .unwrap_or_else(|| days.iter().map(|(_, w)| *w).max().unwrap_or(0).max(1) as usize);
        let mut listing = String::new();
        for (day, written) in &days {
            let row = say!(
                "progress.day",
                day,
                written,
                crate::progress::bar(*written, scale)
            );
            // A day with no bar yet would otherwise end in the 全角 space the
            // row is spelled with, and a results buffer full of trailing
            // whitespace is one `:w` away from being a diff.
            listing.push_str(row.trim_end());
            listing.push('\n');
        }
        // 本書 comes from the **ledger**, not from the buffer in front of the
        // reader: `:count-progress` opens a listing, and a second one read from
        // inside that listing must not report the listing's own length.
        let book = log.book();
        self.show_listing(listing, say!("progress.results"));
        self.status = match log.target {
            Some(target) => say!(
                "progress.report-target",
                today,
                target,
                today.max(0) * 100 / target.max(1) as i64,
                book,
                streak
            ),
            None => say!("progress.report", today, book, streak),
        };
    }

    /// `:count-target <字>` — how many 字 a day, or `off`.
    pub(super) fn set_target(&mut self, target: Option<usize>) {
        let Some(path) = self.progress_path() else {
            self.status = say!("progress.no-file");
            return;
        };
        let mut log = self.progress_log(&path);
        log.target = target;
        if let Err(why) = self.write_progress_log(&path, &log) {
            self.status = say!("progress.cannot-write", path.display(), why);
            return;
        }
        self.status = match target {
            Some(target) => say!("progress.target-set", target, path.display()),
            None => say!("progress.target-cleared"),
        };
    }

    /// How many buffers are open, and which one is showing (both 1-based, for
    /// the status line).
    pub fn buffer_position(&self) -> (usize, usize) {
        let listed = self.listed();
        (self.listed_position(&listed) + 1, listed.len())
    }

    /// **The buffers a person sees and walks**, in order: all but the
    /// copies a side-by-side diff made for its columns ([`Self::diff_made`]).
    pub(super) fn listed(&self) -> Vec<usize> {
        (0..self.buffers.len())
            .filter(|&i| !self.diff_made(self.buffers[i].id()))
            .collect()
    }

    /// Where the current buffer stands in `listed`, the copy counted as the
    /// text it is compared with.
    fn listed_position(&self, listed: &[usize]) -> usize {
        let id = self.diff_stand_in(self.buffers[self.current].id());
        listed
            .iter()
            .position(|&i| self.buffers[i].id() == id)
            .unwrap_or(0)
    }

    /// Show the next buffer, wrapping (Helix `gn`, `:buffer-next`).
    pub fn next_buffer(&mut self) {
        if self.only_one_buffer() {
            return;
        }
        let listed = self.listed();
        let next = (self.listed_position(&listed) + 1) % listed.len();
        self.show_buffer(listed[next]);
    }

    /// Say so when there is nowhere to switch to, rather than swallowing the
    /// key: a `gn` that does nothing silently reads as a broken keymap.
    fn only_one_buffer(&mut self) -> bool {
        if self.listed().len() <= 1 {
            self.status = say!("buffer.only-one-open");
            return true;
        }
        false
    }

    /// **切回剛纔那一份**（`ga`，helix 的 `goto_last_accessed_file`）。
    ///
    /// Warning: **`gn`/`gp` 答不了這件事。** 它們按順序走一圈，而正文和筆記、這一章和上一章
    /// 之間來回切是最常做的一件事——開着五個檔的時候 `gp` 未必回得到剛纔那一個。
    ///
    /// Warning: **只記 `Self::show_buffer` 那一條路。** 換面板（`switch_to`）和關檔都是直接
    /// 動 `current` 的，它們不算「看過」：前者兩半同時在屏幕上，後者那一份已經不在了。
    pub fn goto_last_file(&mut self) {
        let Some(id) = self.last_file else {
            self.status = say!("goto.no-last-file");
            return;
        };
        let Some(index) = self.buffer_with(id) else {
            self.last_file = None;
            self.status = say!("goto.last-file-was-closed");
            return;
        };
        self.show_buffer(index);
    }

    /// **`gm`: the file changed last**, other than this one (helix's
    /// `goto_last_modified_file`).
    pub fn goto_last_modified_file(&mut self) {
        let here = self.current;
        let last = (0..self.buffers.len())
            .filter(|i| *i != here && self.buffers[*i].edited() > 0)
            .max_by_key(|i| self.buffers[*i].edited());
        match last {
            Some(index) => self.show_buffer(index),
            None => self.status = say!("goto.no-modified-file"),
        }
    }

    /// Show the previous buffer, wrapping (Helix `gp`, `:buffer-previous`).
    pub fn prev_buffer(&mut self) {
        if self.only_one_buffer() {
            return;
        }
        let listed = self.listed();
        let count = listed.len();
        let previous = (self.listed_position(&listed) + count - 1) % count;
        self.show_buffer(listed[previous]);
    }

    /// Switch to buffer `index`, putting the cursor back where it was left.
    pub(super) fn show_buffer(&mut self, index: usize) {
        if index == self.current || index >= self.buffers.len() {
            return;
        }
        // **Every switch is a jump** (helix's `Editor::switch`):
        // `C-o` comes back from a file reached by `ga`, a picker or a link.
        if !self.walking_jumps {
            self.note_where_we_came_from();
        }
        let at = self.sel.head();
        self.buffers[self.current].save_cursor(at);
        // **剛纔看的是哪一份**（`ga`，helix 的 `goto_last_accessed_file`）。
        // Warning: **記的是 id，不是下標**：關掉一個檔會把後面每一個的下標往前挪，記下標的話
        // `ga` 會帶你去另一章。`Pane` 為同一個理由也記 id。
        self.last_file = Some(self.current_buffer().id());
        self.current = index;
        // **翻到一份還没決定過的草稿，就在那一刻問**。開檔
        // 是一條路，換檔是另一條——而「第一次看見這一份」在兩條路上是同一件事。
        self.ask_about_the_draft();
        let restored = self.current_buffer().saved_cursor();
        self.set_cursor(restored);
        self.just_switched = true;
        self.extend = false;
        // Everything that was about the *other* document goes — one list, in
        // one place. Whether this file is a grid is asked again there, so a
        // chapter opened next to a table cannot inherit the table's columns.
        //
        // Warning: **the layer goes with it**. 「How you were reading it is a
        // fact about you」 is right about a preference, but a layer is not a
        // preference, it is where you are standing: every grid opens at the
        // top of its own, and arriving in a new table already inside a cell is
        // the stale state the layers are drawn to remove.
        self.forget_the_document();
        // The `[n/total]` indicator is already on the status line; repeating it
        // here would print it twice on every switch.
        self.status = self.current_buffer().display_name();
        // The buffer list and the outline are both about *this* file.
        self.refresh_sidebar();
        self.mark_visited();
        self.forget_a_diff_left_behind();
    }

    /// **Remember that this is the file being written now** — the head of the
    /// list `空格 f` offers.
    ///
    /// Newest first, and one entry per file: coming back to a chapter moves it
    /// up rather than adding it again. Bounded, because a long afternoon would
    /// otherwise grow it without end and only the first handful is ever read.
    pub(super) fn mark_visited(&mut self) {
        const KEPT: usize = 32;
        // This window's own history of tabs, for when one is closed.
        let id = self.current_buffer().id();
        self.seen_here.retain(|&b| b != id);
        self.seen_here.push(id);
        if self.seen_here.len() > KEPT {
            self.seen_here.remove(0);
        }
        let Some(path) = self.current_buffer().path().map(Path::to_path_buf) else {
            return;
        };
        self.visited.retain(|seen| seen != &path);
        self.visited.insert(0, path);
        self.visited.truncate(KEPT);
    }

    /// The files this session has been in, newest first.
    pub(super) fn visited(&self) -> &[PathBuf] {
        &self.visited
    }

    /// The active buffer — or, while the other half of a split is being drawn,
    /// the buffer *that* half is showing (#281).
    pub fn current_buffer(&self) -> &Buffer {
        &self.buffers[self.viewing.get().map_or(self.current, |v| v.buffer)]
    }

    /// The active buffer, mutably.
    ///
    /// **Never the peeked one.** [`Self::view_pane`] is a reading override and
    /// this is the one door that ignores it: the keys belong to the live half,
    /// and an edit that landed in the half you were only looking at would be a
    /// worse bug than the misdraw the override is there to fix.
    pub fn current_buffer_mut(&mut self) -> &mut Buffer {
        &mut self.buffers[self.current]
    }

    /// Answer every question about `pane`'s file and place until the guard is
    /// dropped (#281).
    ///
    /// The other half of a split keeps a buffer id and a cursor of its own, and
    /// the divider above it prints that buffer's name — but the renderer reads
    /// the *current* buffer, so the half captioned 「第二章」 drew whatever
    /// chapter the keys were in. One scope around the draw puts all of it —
    /// text, folds, markup, tables, the caret the wrap is measured from — on
    /// the file the caption names.
    ///
    /// Reading only: see [`Self::current_buffer_mut`]. A pane whose buffer has
    /// been closed overrides nothing and the live half is drawn twice, which is
    /// what the page did before this existed.
    /// [`Self::view_pane`], with the text folded to `available` cells — the
    /// peeked window's own width less its gutter.
    pub fn view_pane_wrapped(&self, pane: &Pane, available: usize) -> Viewed<'_> {
        let viewed = self.view_pane(pane);
        self.viewing_wrap.set(Some(self.wrap_for(available)));
        viewed
    }

    pub fn view_pane(&self, pane: &Pane) -> Viewed<'_> {
        let previous = self.viewing.get();
        let previous_wrap = self.viewing_wrap.get();
        if let Some(buffer) = self.buffers.iter().position(|b| b.id() == pane.buffer) {
            // Clamped **here**, once: the live half can have deleted the text
            // the pane was left standing in, and a stale offset walked into a
            // rope is a panic, not a misdraw.
            let at = pane.cursor().min(self.buffers[buffer].rope().len_chars());
            let window = self
                .panes
                .iter()
                .find(|(_, p)| std::ptr::eq(*p, pane))
                .map_or(self.live, |(&id, _)| id);
            self.viewing.set(Some(Viewing { buffer, at, window }));
        }
        Viewed {
            editor: self,
            previous,
            previous_wrap,
            code: None,
        }
    }

    /// Where the caret is for the purpose of *drawing* — the pane's own place
    /// while [`Self::view_pane`] is open, and the live cursor otherwise.
    ///
    /// Every immutable reader of the caret goes through this. The mutable ones
    /// read the field, because an override is only ever open during a draw.
    pub(super) fn caret(&self) -> usize {
        self.viewing.get().map_or(self.sel.head(), |v| v.at)
    }

    /// The other end of the selection, by the same rule. A peeked pane has no
    /// selection of its own — what it marks is the hit it was opened to show —
    /// so both ends are its caret and [`Self::has_selection`] is false there.
    pub(super) fn mark(&self) -> usize {
        self.viewing.get().map_or(self.sel.anchor(), |v| v.at)
    }

    /// The number of open buffers.
    pub fn buffer_count(&self) -> usize {
        self.listed().len()
    }

    /// Every open buffer's name and whether it has unsaved changes — what the
    /// tab bar draws (Feature #95). Two files of one name are told apart by
    /// their folders ([`Buffer::names_told_apart`]).
    pub fn buffer_tabs(&self) -> Vec<(String, bool)> {
        let listed = self.listed();
        let names = self.listed_names(&listed);
        listed
            .into_iter()
            .zip(names)
            .map(|(i, name)| (name, self.buffers[i].is_modified()))
            .collect()
    }

    /// The names of the buffers at `which`, told apart from one another.
    pub(super) fn listed_names(&self, which: &[usize]) -> Vec<String> {
        let buffers: Vec<&Buffer> = which.iter().map(|&i| &self.buffers[i]).collect();
        Buffer::names_told_apart(&buffers)
    }

    /// **The file behind each tab**, in [`Self::buffer_tabs`]' order;
    /// `None` for a buffer with no file, which has no type to mark.
    pub fn buffer_tab_files(&self) -> Vec<Option<PathBuf>> {
        self.listed()
            .into_iter()
            .map(|i| self.buffers[i].path().map(Path::to_path_buf))
            .collect()
    }

    /// **Which tabs another window is showing**: a tab is
    /// current (the live window's), visible (on screen in another window)
    /// or in the background, as bufferline.nvim and barbar draw them.
    pub fn tabs_shown_elsewhere(&self) -> Vec<bool> {
        let listed = self.listed();
        let mut shown = vec![false; listed.len()];
        for window in self.windows.leaves() {
            if window == self.live {
                continue;
            }
            let Some(pane) = self.panes.get(&window) else {
                continue;
            };
            let id = self.diff_stand_in(pane.buffer);
            if let Some(i) = listed.iter().position(|&i| self.buffers[i].id() == id) {
                shown[i] = true;
            }
        }
        shown
    }

    /// **Every open buffer's path**, for whoever has to know when one closed.
    ///
    /// The language server does: it keeps analysing a file it was told about
    /// and keeps pushing diagnostics for it, and `Problems` are kept by path —
    /// so `:diagnostics-all` goes on listing a file that was closed an hour ago.
    /// `textDocument/didClose` is what ends that, and this is how the front
    /// end works out which one to send it for.
    pub fn buffer_paths(&self) -> Vec<PathBuf> {
        self.buffers
            .iter()
            .filter_map(|b| b.path().map(Path::to_path_buf))
            .collect()
    }

    /// Show the `index`th tab's buffer, for a front end that can point at one.
    pub fn show_buffer_at(&mut self, index: usize) {
        if let Some(&i) = self.listed().get(index) {
            self.show_buffer(i);
        }
    }

    /// Open `path` as a new buffer and make it active.
    pub fn open_file<P: AsRef<Path>>(&mut self, path: P) -> io::Result<()> {
        self.open_file_as(path, None)
    }

    /// **Open `path` holding `text`, not yet written**: the buffer is the
    /// file as it would be, marked changed, so `:w` writes it and `:q` asks
    /// first. What the file holds now, if it is there, is what an undo goes
    /// back to. Refused, and nothing opened in its place, when the session
    /// opens everything read-only.
    pub fn open_unsaved<P: AsRef<Path>>(&mut self, path: P, text: &str) -> io::Result<()> {
        // The text given is the file's, so no template is put under it.
        self.open_file_with(path.as_ref(), None, None, false)?;
        let len = self.current_buffer().rope().len_chars();
        if self.current_buffer_mut().replace(0..len, text).is_err() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        self.set_cursor(0);
        Ok(())
    }

    /// **Open text read from standard input** (`ye -`) as a buffer with no
    /// name. Like vim's, it counts as changed when there is text in it, since
    /// it exists nowhere else, so `:q` asks and `:w` wants a name; in a
    /// read-only session it is locked and not changed. Its markup is the
    /// project's word for a nameless buffer, else guessed from the text.
    pub fn open_piped(&mut self, text: &str) {
        let mut buffer = Buffer::from_text(text);
        let syntax = self
            .configured_syntax(&buffer.display_name())
            .unwrap_or_else(|| crate::syntax::sniff_rope(buffer.rope()));
        buffer.set_syntax(syntax);
        match self.readonly_default {
            true => buffer.set_readonly(true),
            false if !text.is_empty() => buffer.mark_modified(),
            false => {}
        }
        self.add_buffer(buffer);
        self.set_cursor(0);
    }

    /// [`Editor::open_piped`], with the colours the input wrote into it
    /// (`ye --pager`). Coloured input is drawn in its own colours alone, so
    /// no markup is guessed under them; input with none is guessed as any.
    pub fn open_piped_inked(&mut self, text: &str, ink: crate::ink::InkLines) {
        self.open_piped(text);
        if !ink.is_empty() {
            self.set_syntax(crate::syntax::Syntax::Text);
            self.current_buffer_mut().set_input_ink(ink);
        }
    }

    /// **Go on taking input as it arrives** into the buffer
    /// [`Editor::open_piped_inked`] just opened, with `arrived` the text it
    /// was opened with: the pieces come on `heard`, and the thread sending
    /// them rings `inlet`, whose bell is the loop's ([`Editor::ring_on_inflow`]).
    pub fn take_inflow(
        &mut self,
        arrived: &str,
        heard: std::sync::mpsc::Receiver<crate::ink::Flow>,
        inlet: std::sync::Arc<crate::ink::Inlet>,
    ) {
        use std::hash::Hasher;
        let buffer = self.current_buffer_mut();
        // Colours may come in a later piece: held, empty, from the start.
        if !buffer.has_input_ink() {
            buffer.set_input_ink(Vec::new());
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        hasher.write(arrived.as_bytes());
        // A ring before the loop had hung its bell woke nobody; the first
        // turn takes what came, and the next piece rings.
        inlet.taken();
        let buffer = self.current_buffer();
        self.inflow = Some(Inflow {
            buffer: buffer.id(),
            revision: buffer.revision(),
            saves: buffer.saves(),
            guess_again: !arrived.contains('\n'),
            heard,
            inlet,
            queue: Vec::new(),
            applied: std::time::Instant::now(),
            hasher,
        });
    }

    /// Wake the front end's loop this way when input arrives.
    pub fn ring_on_inflow(&self, bell: crate::ink::Bell) {
        if let Some(inflow) = &self.inflow {
            inflow.inlet.hang(bell);
        }
    }

    /// **Take what has arrived on the input**, once a turn of the front
    /// end's loop; whether the text changed.
    ///
    /// Everything that has arrived is taken off the channel at once, so the
    /// reading thread is not held up by a loop that is drawing. It is put
    /// into the buffer at most every `INFLOW_EVERY`: each piece put in is a
    /// new revision, and what is worked out per revision (the wrap, the
    /// blocks) is not worked out a thousand times a second for a fast
    /// command. The end of the input goes in at once.
    ///
    /// **Input only goes into a buffer the reader has not taken over.** Once
    /// it is unlocked, written, read again, changed or closed, the input is
    /// let go: the reading thread ends, the command writing it meets a
    /// closed pipe, and the status line says so. No piece of input ever
    /// meets an edit, an undo or a save.
    pub fn collect_inflow(&mut self) -> bool {
        use std::hash::Hasher;
        let Some(inflow) = self.inflow.as_mut() else {
            return false;
        };
        let id = inflow.buffer;
        let untouched = self.buffers.iter().find(|b| b.id() == id).is_some_and(|b| {
            b.is_readonly() && b.revision() == inflow.revision && b.saves() == inflow.saves
        });
        if !untouched {
            self.inflow = None;
            self.set_status(crate::say!("cli.pager-let-go"));
            return false;
        }
        // Said before the channel is emptied, so a piece sent after the
        // emptying rings.
        inflow.inlet.taken();
        let mut ended = false;
        loop {
            match inflow.heard.try_recv() {
                Ok(flow) => {
                    ended |= matches!(flow, crate::ink::Flow::End { .. });
                    inflow.queue.push(flow);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    ended = true;
                    break;
                }
            }
        }
        if inflow.queue.is_empty() && !ended {
            return false;
        }
        if !ended && inflow.applied.elapsed() < INFLOW_EVERY {
            return false;
        }
        inflow.applied = std::time::Instant::now();
        let mut text = String::new();
        let mut ink = Vec::new();
        let mut cut = None;
        for flow in std::mem::take(&mut inflow.queue) {
            match flow {
                crate::ink::Flow::Text(piece, runs) => {
                    text.push_str(&piece);
                    ink.extend(runs);
                }
                crate::ink::Flow::End { cut: at } => cut = at,
            }
        }
        inflow.hasher.write(text.as_bytes());
        let mut whole = inflow.hasher.clone();
        whole.write_u8(0xff);
        let digest = whole.finish();
        // The first whole line of an input that opened with none: what the
        // markup was guessed from was nothing.
        let guess_again = inflow.guess_again && text.contains('\n');
        inflow.guess_again &= !guess_again;
        if let Some(at) = cut {
            self.set_status(crate::say!("cli.pager-cut", at / (1024 * 1024)));
        }
        let name_says = {
            let buffer = self
                .buffers
                .iter()
                .find(|b| b.id() == id)
                .expect("found above");
            self.configured_syntax(&buffer.display_name()).is_some()
        };
        let Some(buffer) = self.buffers.iter_mut().find(|b| b.id() == id) else {
            return false;
        };
        let mut changed = false;
        if !text.is_empty() {
            let first_colours = !buffer.has_input_ink() && !ink.is_empty();
            buffer.append_arrived(&text, ink, digest);
            changed = true;
            // A syntax named on the command line, or by hand, stands; else
            // colours that come only after the first piece are the input's
            // own and no markup is guessed under them, and a first line is
            // guessed from as the whole input would have been.
            if !buffer.syntax_set_by_hand() {
                if first_colours && buffer.has_input_ink() {
                    buffer.set_syntax_by_hand(crate::syntax::Syntax::Text);
                } else if guess_again && !name_says && !buffer.has_input_ink() {
                    buffer.set_syntax(crate::syntax::sniff_rope(buffer.rope()));
                }
                self.markup_memo.forget();
                *self.block_cache.borrow_mut() = None;
            }
        }
        let revision = buffer.revision();
        match (ended, self.inflow.as_mut()) {
            (true, _) => self.inflow = None,
            (false, Some(inflow)) => inflow.revision = revision,
            (false, None) => {}
        }
        changed || cut.is_some()
    }

    /// When [`Editor::collect_inflow`] next has text to put in, if it has.
    pub fn inflow_due_in(&self) -> Option<std::time::Duration> {
        let inflow = self.inflow.as_ref().filter(|i| !i.queue.is_empty())?;
        Some(INFLOW_EVERY.saturating_sub(inflow.applied.elapsed()))
    }

    /// Whether input is still arriving.
    #[cfg(test)]
    pub fn inflow_open(&self) -> bool {
        self.inflow.is_some()
    }

    /// Open `path`, in `told` when the reader said which encoding
    /// (`:open ++enc=big5`, `--encoding=`, the picker), else as it looks.
    ///
    /// A choice is remembered for the file, and a remembered one is used
    /// while the file keeps the size it had. A file whose encoding cannot be
    /// told opens the picker that asks, and the error says so.
    pub fn open_file_as<P: AsRef<Path>>(
        &mut self,
        path: P,
        told: Option<&'static crate::encoding::Encoding>,
    ) -> io::Result<()> {
        self.open_file_with(path.as_ref(), told, None, true)
    }

    /// Open `path`, in `guess` only when it cannot be told what the file
    /// is in (`--encoding`). A file in UTF-8, or one that says plainly what
    /// it is, opens as it is.
    pub fn open_file_guessing<P: AsRef<Path>>(
        &mut self,
        path: P,
        guess: Option<&'static crate::encoding::Encoding>,
    ) -> io::Result<()> {
        self.open_file_with(path.as_ref(), None, guess, true)
    }

    /// The one way a file is opened; `fill` lets a file the disk does not
    /// have yet start from its template ([`Editor::fill_new_file`]).
    fn open_file_with(
        &mut self,
        path: &Path,
        told: Option<&'static crate::encoding::Encoding>,
        guess: Option<&'static crate::encoding::Encoding>,
        fill: bool,
    ) -> io::Result<()> {
        // A file already open is *shown*, not opened again. Two buffers over
        // one file means two undo histories, two dirty flags, and two claims on
        // one recovery copy — a way to lose work, not a way to open a file.
        if let Some(i) = self.buffer_showing(path) {
            self.show_buffer(i);
            return Ok(());
        }
        let remembered = match told {
            Some(_) => None,
            None => self.remembered_encoding_still_true(path),
        };
        let opened = match told.or(remembered) {
            Some(encoding) => Buffer::open_as(path, Some(encoding)).or_else(|err| match told {
                Some(_) => Err(err),
                // The remembered one no longer reads it: forget it, say so,
                // and look again.
                None => {
                    self.remember_encoding(path, None);
                    self.status = say!(
                        "encoding.forgot",
                        path.display(),
                        crate::encoding::name(encoding)
                    );
                    Buffer::open(path)
                }
            }),
            None => {
                let mut guessed = false;
                let opened = Buffer::open(path).or_else(|err| {
                    let undecided = err
                        .get_ref()
                        .is_some_and(|e| e.is::<crate::encoding::Undecided>());
                    match guess {
                        Some(guess) if undecided => {
                            guessed = true;
                            Buffer::open_as(path, Some(guess)).map_err(|_| err)
                        }
                        _ => Err(err),
                    }
                });
                if guessed && opened.is_ok() {
                    self.remember_encoding(path, guess);
                }
                opened
            }
        };
        let mut buffer = match opened {
            Ok(buffer) => buffer,
            Err(err) => {
                let asked = err
                    .get_ref()
                    .and_then(|e| e.downcast_ref::<crate::encoding::Undecided>())
                    .cloned();
                if let Some(asked) = asked {
                    self.open_encoding_picker(&asked);
                }
                return Err(err);
            }
        };
        if let Some(dir) = &self.drafts_dir {
            buffer.keep_copies_in(dir);
        }
        // A draft found is the writer's text: a template never goes under
        // it, offered or passed over.
        let mut drafted = buffer.recovered_draft().is_some();
        match self.reads_drafts {
            true => buffer.look_for_copies(),
            false => buffer.pass_over_the_draft(),
        }
        drafted |= buffer.recovered_draft().is_some();
        // Nothing to remember of a file that is not there yet.
        if told.is_some() && path.exists() {
            self.remember_encoding(path, told);
        }
        // `--readonly` is about the *session*, so it locks what the session
        // opens — not only the file named on the command line. The disk's own
        // answer is already in there and is never overruled by this.
        if self.readonly_default {
            buffer.set_readonly(true);
        }
        // A file whose name does not say what it is takes the project's word
        // for it — by extension, or by that exact name.
        if buffer.syntax_was_guessed() {
            let name = buffer.display_name();
            if let Some(syntax) = self.configured_syntax(&name) {
                buffer.set_syntax(syntax);
            }
        }
        // **The file's own word, over the name's and the project's**:
        // a vim modeline. `--syntax` is applied after this.
        if self.modeline {
            buffer.read_modelines();
        }
        // Under it, the `.editorconfig` files over the file.
        if let Some(path) = buffer.path() {
            let said = self.editorconfig_of(path);
            buffer.take_editorconfig(said);
        }
        // After EditorConfig, whose line ending a new file takes, and with
        // the template's own modeline read.
        let landed = match fill && !drafted {
            true => self.fill_new_file(&mut buffer),
            false => None,
        };
        if landed.is_some() && self.modeline {
            buffer.read_modelines();
        }
        self.add_buffer(buffer);
        // **Its grammar's queries compile on a thread**, so
        // the first page does not wait for them.
        match self.current_buffer().syntax() {
            crate::syntax::Syntax::Typst => crate::code::warm(crate::code::Language::Typst),
            crate::syntax::Syntax::Code(language) => crate::code::warm(language),
            _ => {}
        }
        // **回到上次停的那一行**。不知道就不動。
        //
        // Warning: **擺在這裏，所以誰都蓋得過它**：會話還原、`:open 檔:30`、`:replace`
        // 跳到命中——那些都在開檔之後纔挪光標，後說的算。
        let went = self.current_buffer().path().map(Path::to_path_buf);
        if let Some(path) = went {
            self.go_back_to_where_i_was(&path);
        }
        if let Some(at) = landed {
            self.set_cursor(at);
        }
        self.mark_visited();
        self.table_on_open();
        // 改動條：開檔是喊 git 的三個時刻之一（#55）。關着的話這一句是個空操作。
        self.refresh_vcs(true);
        self.refresh_blame(true);
        // **開文件就順手認一遍這本書自己的詞** (#448). Nothing happens here —
        // the scan is three hundred milliseconds of counting and it belongs on
        // a thread — so this only leaves the request where the front end will
        // find it, and the front end decides how often it is worth honouring.
        self.ask_for_detection();
        Ok(())
    }

    /// How long a path found missing is taken as missing without asking the
    /// disk again ([`Editor::canonical_missing`]).
    pub(super) const MISSING_FOR: std::time::Duration = std::time::Duration::from_secs(1);

    /// **一個路徑的真名**，問過一次就記住——見 [`Editor::canonical`]。
    ///
    /// Warning: **問不出來就回 `None`，只記一會兒。** 盤上還没有那個檔是常事
    /// （`:w` 寫一個新檔），永遠記下來就永遠當它没有；所以只記
    /// [`Self::MISSING_FOR`] 那麼久，存檔或改名就忘掉（[`Self::forget_missing_paths`]）。
    pub(super) fn real_path(&self, path: &Path) -> Option<std::path::PathBuf> {
        if let Some(found) = self.canonical.borrow().get(path) {
            return Some(found.clone());
        }
        if self
            .canonical_missing
            .borrow()
            .get(path)
            .is_some_and(|at| at.elapsed() < Self::MISSING_FOR)
        {
            return None;
        }
        let Ok(real) = std::fs::canonicalize(path) else {
            self.canonical_missing
                .borrow_mut()
                .insert(path.to_path_buf(), std::time::Instant::now());
            return None;
        };
        self.canonical_missing.borrow_mut().remove(path);
        self.canonical
            .borrow_mut()
            .insert(path.to_path_buf(), real.clone());
        Some(real)
    }

    /// **Ask the disk again about every path found missing**: a save or a
    /// rename may have made it.
    pub(super) fn forget_missing_paths(&self) {
        self.canonical_missing.borrow_mut().clear();
    }

    /// **這個文件開着没有**，按真實路徑比，不按拼法。
    pub(super) fn buffer_showing(&self, path: &Path) -> Option<usize> {
        let same = self.real_path(path);
        self.buffers.iter().position(|b| match (b.path(), &same) {
            (Some(open), Some(want)) => self.real_path(open).as_ref() == Some(want),
            (Some(open), None) => open == path,
            _ => false,
        })
    }

    /// **把搜索面板為「看一眼」開出來的那一份還回去。**
    ///
    /// 真打開，但標成預覽。在結果名單裏 `jk` 走一遍一本
    /// 書，走一步開一份，走完緩衝區列表就滿了——所以同一時間只留一份，走到下一處
    /// 就把上一處那一份收走。`Enter` 把它釘住（`search_preview` 清空），從此它就
    /// 是一份普通的緩衝。
    ///
    /// Warning: **改過的不收。** 那是人幹的活，不許無聲無息地關掉；它就此不再是預覽。
    /// `keep` 是剛剛開出來的那一份，同一份就什麼都不做。
    pub(super) fn let_go_of_the_search_preview(&mut self, keep: u64) {
        let Some(id) = self.search_preview else {
            return;
        };
        if id == keep || self.buffers.len() <= 1 {
            return;
        }
        let Some(i) = self.buffer_with(id) else {
            self.search_preview = None;
            return;
        };
        if i == self.current || self.buffers[i].is_modified() {
            self.search_preview = None;
            return;
        }
        self.buffers[i].clear_swap();
        self.keep_marks_of(i);
        self.buffers.remove(i);
        if self.current > i {
            self.current -= 1;
        }
        // A window naming a buffer that is gone is not a window.
        self.drop_windows_showing(|buffer| buffer == id);
        self.search_preview = None;
    }

    /// Open a file this one *pulls in* — a `#include`d chapter.
    ///
    /// It inherits the syntax, because a chapter included into a Typst book is
    /// Typst whatever its name says and whatever is in it: a chapter that is
    /// nothing but writing has no Typst in it to find, and reading it as
    /// Markdown would make `*很早*` mean nothing. Only files reached *through*
    /// an include inherit — opening an unrelated file is not a claim about it.
    pub(super) fn open_included_file(&mut self, path: &Path) -> io::Result<()> {
        let from = self.current_buffer().syntax();
        self.open_file(path)?;
        if self.current_buffer().syntax_was_guessed() && from == crate::syntax::Syntax::Typst {
            self.current_buffer_mut().set_syntax(from);
            self.markup_memo.forget();
            *self.block_cache.borrow_mut() = None;
        }
        Ok(())
    }

    /// Close the active buffer (`:bd`), refusing while it has unsaved changes.
    ///
    /// The last buffer is not closed but emptied: an editor with no buffer has
    /// nowhere to put the cursor.
    pub(super) fn close_buffer(&mut self, force: bool) -> Result<CommandOutcome, EditorError> {
        // **A text a side-by-side view made is closed by closing the view**:
        // the keys go back to the file, and the copies go with the view.
        if self.diff_made(self.buffers[self.current].id()) {
            self.close_diff();
            return Ok(CommandOutcome::Continue);
        }
        // **A preview closes as a preview**: its window goes
        // back to what it showed before, and the front end stops its task.
        if self.buffers[self.current].is_preview() {
            let id = self.buffers[self.current].id();
            self.close_preview(id);
            self.status = say!("preview.window-closed");
            return Ok(CommandOutcome::Continue);
        }
        if !force && self.current_buffer().is_modified() {
            return Err(EditorError::UnsavedChanges);
        }
        // A view of this file, open in another window, closes with it.
        self.close_the_view_of(self.buffers[self.current].id());
        self.current_buffer_mut().clear_swap();
        if self.buffers.len() == 1 {
            self.keep_marks_of(0);
            self.buffers[0] = Buffer::scratch();
            self.set_cursor(0);
            self.forget_the_document();
            // Warning: **關掉一個緩衝區也要重畫那張單子**，同換緩衝區那條路
            // （[`Self::show_buffer`]）——緩衝區那一扇面板的行是推進去存着的，不是
            // 每幀現算。不重畫的話 `:bd` 之後單子上那一條還在，上面還標着「你在這裏」；按下去打開
            // 的是一個已經不在的號碼。
            self.refresh_sidebar();
            self.status = say!("buffer.closed");
            return Ok(CommandOutcome::Continue);
        }
        // **The window goes back to the tab it showed before** (helix's
        // `docs_access_history`); with none left in its history, to the tab
        // beside it in the list, a text rather than a preview where there is one.
        let closing = self.buffers[self.current].id();
        self.keep_marks_of(self.current);
        let closed = self.buffers.remove(self.current).display_name();
        let back = self
            .seen_here
            .iter()
            .rev()
            .copied()
            .find(|&b| b != closing)
            .and_then(|b| self.buffer_with(b));
        let beside = self.current.min(self.buffers.len() - 1);
        self.current = back.unwrap_or_else(|| {
            (beside..self.buffers.len())
                .chain((0..beside).rev())
                .find(|&i| !self.buffers[i].is_preview())
                .unwrap_or(beside)
        });
        let restored = self.current_buffer().saved_cursor();
        self.set_cursor(restored);
        self.forget_the_document();
        self.refresh_sidebar();
        let (n, total) = self.buffer_position();
        self.status = say!(
            "buffer.closed-now-showing",
            closed,
            self.buffer_name(),
            n,
            total
        );
        Ok(CommandOutcome::Continue)
    }

    /// `:buffer-close-others` and, with `all`, `:buffer-close-all` — helix's
    /// `:bco` and `:bca`.
    ///
    /// As helix's `buffer_close_by_ids_impl`: **what can be closed is closed,
    /// and a buffer with unsaved changes stays** unless `force`. With some
    /// left, the screen goes to the first of them when the one on it has
    /// nothing unsaved, so `!` is a decision about a file in view, as `:qa`
    /// shows the file holding the exit up.
    ///
    /// **"This buffer" is a file.** With the keys in a text a side-by-side
    /// view made, the buffer kept is the file that text is a version of,
    /// and the view's copies are on no list to be counted: the view is
    /// closed before anything is.
    pub(super) fn close_buffers(
        &mut self,
        all: bool,
        force: bool,
    ) -> Result<CommandOutcome, EditorError> {
        self.close_a_view_with_copies();
        let here = self.buffers[self.current].id();
        let others: Vec<u64> = self
            .buffers
            .iter()
            .map(|b| b.id())
            .filter(|&id| id != here)
            .collect();
        let mut kept: Vec<u64> = Vec::new();
        let mut closed = 0;
        for id in others {
            let Some(i) = self.buffer_with(id) else {
                continue;
            };
            if self.buffers[i].is_preview() {
                closed += usize::from(self.close_preview(id));
                continue;
            }
            if !force && self.buffers[i].is_modified() {
                kept.push(id);
                continue;
            }
            self.buffers[i].clear_swap();
            self.keep_marks_of(i);
            self.buffers.remove(i);
            if self.current > i {
                self.current -= 1;
            }
            closed += 1;
        }
        let ids: Vec<u64> = self.buffers.iter().map(|b| b.id()).collect();
        self.drop_windows_showing(|buffer| !ids.contains(&buffer));
        self.refresh_sidebar();
        if all && self.buffer_with(here).is_some() {
            let current = self.current_buffer();
            if force || current.is_preview() || !current.is_modified() {
                self.close_buffer(force)?;
                closed += 1;
            } else {
                kept.insert(0, here);
            }
        }
        if kept.is_empty() {
            self.status = say!("buffer.closed-many", closed);
            return Ok(CommandOutcome::Continue);
        }
        if !self.current_buffer().is_modified() {
            if let Some(i) = self.buffer_with(kept[0]) {
                self.show_buffer(i);
            }
        }
        self.status = say!(
            "buffer.unsaved-kept",
            closed,
            kept.len(),
            self.buffer_name()
        );
        Ok(CommandOutcome::Continue)
    }

    /// Let go of everything that was about the document you were just in.
    ///
    /// **One list, called from every place the document changes** — closing a
    /// buffer, switching to another. Three sibling functions clearing three
    /// different subsets of this would leave a grid on after its table was
    /// closed and a hit list answering `n` in a file it had never seen.
    pub(super) fn forget_the_document(&mut self) {
        self.forget_the_document_but_its_grid();
        self.table_on_open();
    }

    /// [`Self::forget_the_document`], all but whether the file is a grid —
    /// for a window that already knows how it reads its file.
    pub(super) fn forget_the_document_but_its_grid(&mut self) {
        // What was said about the last document's file, and when its disk was
        // last looked at, are not facts about this one: a warning latched on
        // buffer A must not silence the warning buffer B has coming (#214).
        self.last_disk_check = None;
        self.reload_warned = false;
        self.forget_what_was_asked();
        self.forget_the_text();
        // The hits are *not* thrown away: they name their own buffer and
        // revision now, so they are simply not an answer while you are
        // elsewhere — and they are one again when you come back to the file
        // and the text they were found in.
        // A window naming a buffer that is gone is not a window.
        let ids: Vec<u64> = self.buffers.iter().map(|b| b.id()).collect();
        self.drop_windows_showing(|buffer| !ids.contains(&buffer));
    }

    /// **問服務器的那幾句，和它答的那一則**。
    ///
    /// 它們記的是**字元下標**，而下標只在它自己那一份文檔裏有意思：`signature_on`
    /// 指着上一份裏那個左括號，換了檔之後拿它到這一份的 rope 上算坐標
    /// （[`Editor::a_hover_on_the_callee`]），問出去的就是一句問在別處的話。
    ///
    /// Warning: **開檔與換檔是兩條路，所以這是一張單子而不是幾行**。
    /// [`Self::forget_the_document`] 走換檔與關檔，`Editor::add_buffer` 走開新檔，
    /// 那一支清的是另一個子集——`forget_the_document` 的註釋說了「三支姊妹函數各清
    /// 一個子集」會怎樣。兩條路都叫這一支。
    ///
    /// 那張補全單子不在裏面：`Offering::stands_here` 自己認緩衝區與下標，同搜索的
    /// 命中表——不在眼前就不算答案，回來還算。
    pub(super) fn forget_what_was_asked(&mut self) {
        self.signature = None;
        self.signature_query = None;
        self.signature_asked_at = None;
        self.signature_on = None;
        self.signature_doc_query = None;
        self.completion_query = None;
        self.completion_at = None;
        self.completion_sent = None;
    }

    /// Let go of everything derived from **the text**, the document staying the
    /// document.
    ///
    /// The half of [`Self::forget_the_document`] that an edit too big for the
    /// ordinary revision check needs — a sort rebuilds the file out of its own
    /// lines — and **only** that half. Calling the whole thing after a sort
    /// would put the grid away: `forget_the_document` ends by asking the file
    /// what table it is, and a `.csv` with no schema beside it is not one, so
    /// `t1s` would sort the rows and drop the reader back into the source.
    pub(super) fn forget_the_text(&mut self) {
        self.segment_memo.forget();
        self.markup_memo.forget();
        *self.md_cache.borrow_mut() = None;
        *self.md_tables.borrow_mut() = None;
        *self.block_cache.borrow_mut() = None;
        *self.fold_cache.borrow_mut() = None;
        *self.key_index.borrow_mut() = None;
    }

    /// The active buffer's short name.
    pub(super) fn buffer_name(&self) -> String {
        self.current_buffer().display_name()
    }

    /// Work on the `index`th buffer as though it were the active one, and put
    /// the editor back where it was (#350).
    ///
    /// `self.current` is what every verb reads, so a job that goes through the
    /// buffers has to move it — and [`Self::show_buffer`] is far too much
    /// machinery to run per file: it re-reads the outline, the grid and the
    /// sidebar for a document nobody is looking at. What is dangerous is not
    /// the switch but **the way out of it**. A loop that breaks in the middle
    /// leaves `current` on a buffer whose cursor, whose caches and whose grid
    /// all still belong to another document, and the next keystroke indexes
    /// this file's rope with the other file's offset — `:wa` stopping on the
    /// oversize question did exactly that, and `x` afterwards took the process
    /// down. So the switch and its undoing are one call, and landing somewhere
    /// else **on purpose** is `show_buffer`, through the front door.
    pub(super) fn with_buffer<T>(&mut self, index: usize, work: impl FnOnce(&mut Self) -> T) -> T {
        let was = self.current;
        self.current = index;
        let out = work(self);
        self.current = was.min(self.buffers.len().saturating_sub(1));
        out
    }

    /// Save every buffer that has changed (`:write-all`).
    pub(super) fn write_all(&mut self) -> Result<CommandOutcome, EditorError> {
        self.write_all_forcing(false)
    }

    /// The same, and `force` writes over files changed outside (`:wqa!`).
    pub(super) fn write_all_forcing(&mut self, force: bool) -> Result<CommandOutcome, EditorError> {
        let mut saved = 0usize;
        let mut asked = None;
        let mut failed: Vec<EditorError> = Vec::new();
        for i in 0..self.buffers.len() {
            if !self.buffers[i].is_modified() {
                continue;
            }
            // Trimmed here, where it is known whether the cursor is in it;
            // the save's own trim then finds nothing left to take.
            let shown = i == self.current;
            if self.buffers[i].path().is_some() {
                self.with_buffer(i, |e| e.trim_for_save(None, shown));
            }
            match self.with_buffer(i, |e| e.write_forcing(None, force)) {
                Ok(Wrote::Asked) => {
                    // An answer that saves goes on with the rest.
                    self.then_after_the_answer(super::Then::WriteAll(force));
                    asked = Some(i);
                    break;
                }
                Ok(_) => saved += 1,
                Err(err) => failed.push(err),
            }
        }
        if let Some(i) = asked {
            // **Stop on the file that asked, standing on it.** The question
            // names one buffer, so the reader has to be looking at that one;
            // carrying on through the rest would put the answer against
            // whichever file the loop reached. Through `show_buffer`, so the
            // cursor and the caches come with it.
            self.show_buffer(i);
            return Ok(CommandOutcome::Continue);
        }
        self.say_what_was_saved(saved, &failed);
        Ok(CommandOutcome::Continue)
    }

    /// **What `:wa` saved and what it could not**, on the status line, and a
    /// save that kept a file's old text elsewhere in the central window, as
    /// `:w`'s does: every such copy named whole in the one window.
    pub(super) fn say_what_was_saved(&mut self, saved: usize, failed: &[EditorError]) {
        self.status = if failed.is_empty() {
            say!("buffer.saved-many", saved)
        } else {
            let said: Vec<String> = failed.iter().map(ToString::to_string).collect();
            say!(
                "buffer.saved-some-not-all",
                saved,
                failed.len(),
                listed(&said)
            )
        };
        let whys: Vec<&std::io::Error> = failed
            .iter()
            .filter_map(|err| match err {
                EditorError::Io(why) => Some(why),
                _ => None,
            })
            .collect();
        self.say_where_the_old_texts_are(&whys);
    }

    /// Save every file that changed, then leave (`:wqa`, `:xa`).
    ///
    /// **Leaves only when everything is on disk.** A save that stopped to ask
    /// is standing on its file, and a file that failed is still modified;
    /// either way `:wa`'s own status line says what happened, and the editor
    /// stays open for it to be read.
    ///
    /// `force` (`:wqa!`) writes over a file changed outside, as `:w!` does,
    /// and leaves with whatever could still not be saved, as `:qa!` does. A
    /// standing question stops it all the same: the bang says 「use my
    /// version」, not 「a file many times its size is what I meant」.
    ///
    /// **Unlike `:qa!`, it keeps the recovery copy of what it could not save**.
    /// `:qa!` is the writer saying 「not these changes」; `:wqa!`
    /// says 「save them」, and a save that failed — a locked file, a full
    /// disk, a folder that went away — is not a change the writer threw away.
    /// The copy is written fresh first, so it holds the last keystroke, and
    /// the next open offers it back. **A buffer with no file is let go**: there
    /// was never anywhere to save it, and
    /// the bang is the writer saying so.
    pub(super) fn write_quit_all(&mut self, force: bool) -> Result<CommandOutcome, EditorError> {
        self.write_all_forcing(force)?;
        self.then_after_the_answer(super::Then::WriteQuitAll(force));
        let unsaved = self.buffers.iter().any(|b| b.is_modified());
        if self.query.is_some() || (unsaved && !force) {
            return Ok(CommandOutcome::Continue);
        }
        if !unsaved {
            return self.quit_all(false);
        }
        for buffer in &mut self.buffers {
            match buffer.is_modified() && buffer.path().is_some() {
                true => {
                    let _ = buffer.write_swap();
                }
                false => buffer.clear_swap(),
            }
        }
        Ok(CommandOutcome::Quit)
    }

    /// Open the `path:line:` named on the cursor's line (`gf`).
    ///
    /// The shape a grep result has, and the shape every compiler and every
    /// other grep prints — so it also works on a line pasted in from a shell.
    pub(super) fn goto_file_under_cursor(&mut self) {
        // A row followed in the listing `]q` walks is where that walk is.
        self.note_listing_followed();
        // **A link to a file, or a web address, as helix's `gf`**:
        // `[附錄](fu.md)` opens the chapter, an address goes to the browser.
        // A `[[page]]` and a `#heading` are `gd`'s.
        if let Some(link) = self
            .link_under_cursor()
            .filter(|l| !l.wiki && !l.target.is_empty())
        {
            if !self.open_web_link(&link) {
                self.follow_in_the_book(link);
            }
            return;
        }
        if let Some(url) = self.url_under_cursor() {
            return self.open_url(url);
        }
        // A `[yumete] 檔名` line names a file too (#287), and it is the one
        // line in a wiki where `gf` has something to open.
        if self.open_wiki_include() {
            return;
        }
        // **And so does a 百科 name**. `gd` opens the file an entry is written
        // in — but 「open the file this names」 is exactly what `gf` is for, and
        // a name on the page names one. Standing on 滕子京, 「這一行没寫文件名」
        // would be true of the line and false of the word under the cursor.
        // This is `gd`'s door with the other handle.
        if self.follow_wiki() {
            return;
        }
        // **一份報告自己說跳到哪**。`:git-diff` 的行上沒有檔名
        // ——整份報告說的就是那一個檔，每一行再寫一遍是把緩衝區的名字抄幾十
        // 遍。舊稿那一行印的是它在 `HEAD` 裏的號，而那一行已經不在了，所以跳
        // 的是「這一處改動現在在哪」（同 magit／fugitive）。
        if let Some((path, jumps)) = self.listing_jumps.clone() {
            let rope = self.current_buffer().rope();
            let row = rope.char_to_line(self.sel.head());
            if let Some(&at) = jumps.get(row).filter(|at| **at > 0) {
                if let Err(err) = self.open_file(&path) {
                    self.status = say!("buffer.cannot-open", path.display(), err);
                    return;
                }
                self.goto_line(at);
                self.centre_off_the_page();
                return;
            }
        }
        let rope = self.current_buffer().rope();
        let line = rope.line(rope.char_to_line(self.sel.head())).to_string();
        let text = line.trim();

        // `#import "ch01.typ": chapter` / `#include "ch01.typ"` — a main file
        // that pulls its chapters in *is* the table of contents, so `gf` on one
        // of those lines opens the chapter.
        if let Some(quoted) = quoted_path(text) {
            let here = self
                .current_buffer()
                .path()
                .and_then(|p| p.parent().map(Path::to_path_buf));
            let full = match here {
                Some(dir) => dir.join(&quoted),
                None => PathBuf::from(&quoted),
            };
            if let Err(err) = self.open_included_file(&full) {
                self.status = say!("buffer.cannot-open", quoted, err);
            }
            return;
        }

        // **A path written in the text**, as helix's `gf` finds one around
        // the cursor: `~/a.txt`, `/etc/hosts`, `notes/b.md`,
        // with `:12` after it for the line. Only a file that is there: a
        // word of prose is not a new file to make.
        if let Some((full, at)) = self.path_under_cursor() {
            if let Err(err) = self.open_file(&full) {
                self.status = say!("buffer.cannot-open", full.display(), err);
                return;
            }
            if let Some(n) = at {
                self.goto_line(n);
                self.centre_off_the_page();
            }
            return;
        }

        let Some((path, rest)) = text.split_once(':') else {
            self.status = say!("buffer.no-file-named-on-this-line");
            return;
        };
        let at = rest
            .split_once(':')
            .and_then(|(n, _)| n.trim().parse::<usize>().ok());
        // Relative to the directory the results were gathered from, which is
        // the one yumete was started in.
        let path = Path::new(path.trim());
        let full = match (&self.listing_root, path.is_absolute()) {
            (Some(root), false) => root.join(path),
            _ => path.to_path_buf(),
        };
        if let Err(err) = self.open_file(&full) {
            self.status = say!("buffer.cannot-open", path.display(), err);
            return;
        }
        if let Some(n) = at {
            self.goto_line(n);
            self.centre_off_the_page();
        }
    }

    /// The link the cursor is standing in, if it is standing in one.
    ///
    /// Only Markdown writes links this way; Typst spells them `#link(…)`,
    /// which is code and is read as code.
    pub(super) fn link_under_cursor(&self) -> Option<crate::markdown::Link> {
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head());
        let at = self.sel.head() - rope.line_to_char(line);
        let text = rope.line(line).to_string();
        let text = text.trim_end_matches(['\n', '\r']);
        match self.current_buffer().syntax() {
            crate::syntax::Syntax::Markdown => crate::markdown::link_at(text, at),
            _ => None,
        }
    }

    /// Follow the link under the cursor (`gx`) — Feature #285.
    ///
    /// A link in a manuscript points at one of three things, and they are not
    /// opened the same way:
    ///
    /// - **A page on the web** goes to whatever the reader browses with. Only
    ///   `http` and `https` do. 「A scheme we do not handle goes to the OS」 is
    ///   the rule this deliberately does **not** follow: handing an unknown scheme to `open` hands a file
    ///   in the manuscript the power to start any program registered for any
    ///   scheme on the machine, and a manuscript is a file that arrives by
    ///   email. What is not `http` or `https` is named and refused.
    /// - **Another file of the book** — `[附錄](fu.md)`, `[[第三章]]` — opens
    ///   as a buffer, which is 「用窗口打开」 answered by the window already
    ///   here. Read where the link is written from: a chapter names its
    ///   neighbours the way it sits beside them on the disk. An absolute path
    ///   is refused for the same reason as an unknown scheme — `/etc/…` is not
    ///   the name of a chapter.
    /// - **A place in a page** — the `#雪` half — is a heading, looked up in
    ///   the outline after the file it belongs to is open.
    ///
    /// Nothing here goes through a shell. `open`/`xdg-open` are handed the URL
    /// as one argument by the front end (see `yumete_tui::show`), and this side
    /// never builds a command line at all.
    ///
    /// Warning: **`gd` follows one too** (#454), by the same route: a link is a
    /// definition, and the one a manuscript has most of.
    ///
    /// **`gL` hands the work to the others**: a web page is
    /// `gx`'s ([`Self::open_web_link`]), a file, a `[[page]]` or a heading is
    /// what `gf` and `gd` follow ([`Self::follow_in_the_book`]). One code
    /// path each, so the catch-all cannot drift from the keys it stands for.
    pub(super) fn follow_link(&mut self) {
        if let Some(link) = self.link_under_cursor() {
            if !self.open_web_link(&link) {
                self.follow_in_the_book(link);
            }
            return;
        }
        match self.url_under_cursor() {
            Some(url) => self.open_url(url),
            None => self.status = say!("link.none-here"),
        }
    }

    /// **`gx`, vim's: the web address under the cursor, handed to the
    /// browser** — in a Markdown link or written bare, in any
    /// file. Only `http` and `https` leave the editor (see
    /// [`Self::follow_link`]'s first paragraph for why); a link to a file of
    /// the book is not a web address, and is said so.
    pub(super) fn open_link(&mut self) {
        if let Some(link) = self.link_under_cursor() {
            if !self.open_web_link(&link) {
                self.status = say!("link.not-a-web-address");
            }
            return;
        }
        match self.url_under_cursor() {
            Some(url) => self.open_url(url),
            None => self.status = say!("link.none-here"),
        }
    }

    /// A link with a scheme: `http`/`https` to the browser, any other named
    /// and refused. `false` when it has no scheme, so it is the book's.
    pub(super) fn open_web_link(&mut self, link: &crate::markdown::Link) -> bool {
        match link_scheme(&link.target).as_deref() {
            Some("http") | Some("https") => {
                // The fragment is the page's own business, so it goes back on.
                let url = match &link.anchor {
                    Some(a) => format!("{}#{a}", link.target),
                    None => link.target.clone(),
                };
                self.open_url(url);
                true
            }
            Some(other) => {
                self.status = say!("link.scheme-refused", other.to_string());
                true
            }
            None => false,
        }
    }

    fn open_url(&mut self, url: String) {
        self.status = say!("link.opening", url);
        self.open_request = Some(url);
    }

    /// **The file a path around the cursor names**, and the line after a
    /// `:` if one is written. The path's characters are helix's (`gf`):
    /// letters, digits and `@.-+#$%?!,;~&=_/`, so a colon ends it. Relative
    /// to this file's folder, then to where a report was gathered, then to
    /// the working path; `~/` is the home folder.
    pub(super) fn path_under_cursor(&self) -> Option<(PathBuf, Option<usize>)> {
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head());
        let at = self.sel.head() - rope.line_to_char(line);
        let chars: Vec<char> = rope.line(line).chars().collect();
        // Windows also writes `\` between folders, as helix reads it there.
        let part = |c: char| {
            c.is_alphanumeric() || "@.-+#$%?!,;~&=_/".contains(c) || (cfg!(windows) && c == '\\')
        };
        let at = at.min(chars.len());
        // The cursor on the path, or just after it (helix's rule).
        let at = match chars.get(at) {
            Some(c) if part(*c) => at,
            _ if at > 0 && part(chars[at - 1]) => at - 1,
            _ => return None,
        };
        let mut start = at;
        while start > 0 && part(chars[start - 1]) {
            start -= 1;
        }
        let mut end = at;
        while end < chars.len() && part(chars[end]) {
            end += 1;
        }
        // A drive (`C:\…`) is the one colon inside a path, on Windows.
        if cfg!(windows) {
            let drive_after = |at: usize| {
                chars.get(at) == Some(&':')
                    && chars.get(at + 1).is_some_and(|c| matches!(c, '\\' | '/'))
            };
            if end == start + 1 && chars[start].is_ascii_alphabetic() && drive_after(end) {
                end += 1;
                while end < chars.len() && part(chars[end]) {
                    end += 1;
                }
            } else if start >= 2
                && chars[start - 2].is_ascii_alphabetic()
                && drive_after(start - 1)
                && (start < 3 || !part(chars[start - 3]))
            {
                start -= 2;
            }
        }
        let word: String = chars[start..end].iter().collect();
        let line_no = chars[end..]
            .strip_prefix(&[':'])
            .map(|rest| {
                rest.iter()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
            })
            .and_then(|n| n.parse::<usize>().ok());
        // Prose runs into a path (`見~/草稿/一.md。`): from the `~/`, and
        // without the sentence's own stop.
        let mut tries = vec![word.clone()];
        if let Some(home) = word.find("~/").filter(|&n| n > 0) {
            tries.push(word[home..].to_string());
        }
        for one in tries.clone() {
            let bare = one.trim_end_matches(['.', ',', ';', '!', '?']);
            if bare != one {
                tries.push(bare.to_string());
            }
        }
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(dir) = self
            .current_file_path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
        {
            dirs.push(dir);
        }
        dirs.extend(self.listing_root.clone());
        dirs.push(self.working_dir());
        tries.iter().filter(|t| !t.is_empty()).find_map(|one| {
            let named = Self::expand_tilde(one);
            dirs.iter()
                .map(|dir| dir.join(&named))
                .find(|full| full.is_file())
                .map(|full| (full, line_no))
        })
    }

    /// **A web address written bare** around the cursor, `http://` or
    /// `https://` up to the first space, less the punctuation a sentence puts
    /// after it.
    pub(super) fn url_under_cursor(&self) -> Option<String> {
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head());
        let at = self.sel.head() - rope.line_to_char(line);
        let chars: Vec<char> = rope.line(line).chars().collect();
        // `(` is not a stop: `…/wiki/Rust_(language)` keeps its brackets,
        // and a `)` after a URL in brackets goes below, by counting.
        let blank =
            |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '（' | '「' | '『');
        let mut start = at.min(chars.len());
        while start > 0 && !blank(chars[start - 1]) {
            start -= 1;
        }
        let mut end = at.min(chars.len());
        while end < chars.len() && !blank(chars[end]) {
            end += 1;
        }
        let word: String = chars[start..end].iter().collect();
        let from = word.find("https://").or_else(|| word.find("http://"))?;
        let mut url = &word[from..];
        loop {
            let trimmed = url.trim_end_matches([
                '.', ',', ';', ':', ']', '}', '>', '。', '，', '；', '：', '）', '」', '』', '、',
            ]);
            // A `)` the URL did not open closes the text around it.
            let unopened = trimmed.ends_with(')')
                && trimmed.matches(')').count() > trimmed.matches('(').count();
            url = match unopened {
                true => &trimmed[..trimmed.len() - 1],
                false => trimmed,
            };
            if !unopened {
                break;
            }
        }
        (url.len() > "https://".len()).then(|| url.to_string())
    }

    /// **A link that stays in the book** — a file, a `[[page]]`, a heading —
    /// followed: what `gf` does to a file link and `gd` to all three.
    pub(super) fn follow_in_the_book(&mut self, link: crate::markdown::Link) {
        // `[雪](#雪)` — a place in this same file, so nothing is opened.
        if link.target.is_empty() {
            let Some(anchor) = link.anchor else {
                self.status = say!("link.none-here");
                return;
            };
            return self.goto_heading_named(&anchor);
        }
        // `~/a.txt` and `/Users/…/a.txt` are followed as helix's `gf` follows
        // them: opening a file is a buffer, never a program, so
        // a path outside the project is no more than `../` already reached.
        let named = Self::expand_tilde(&link.target);
        let named = named.as_path();
        let here = self
            .current_buffer()
            .path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        // A `[[wiki]]` names a page, it does not spell a file: the suffix is
        // this manuscript's, not the writer's to type again. The page is
        // looked for across the whole project, nearest first — the same
        // resolver the links panel and completion use.
        let tries = match link.wiki {
            true => {
                let resolved = self.resolve_link(&link.target);
                self.wiki_page_tries(&link.target, resolved)
            }
            false => vec![here.join(named)],
        };
        let Some(full) = tries.into_iter().find(|p| p.is_file()) else {
            self.status = say!("link.no-such-file", link.target);
            return;
        };
        if let Err(err) = self.open_included_file(&full) {
            self.status = say!("buffer.cannot-open", link.target, err);
            return;
        }
        match link.anchor {
            Some(anchor) => self.goto_heading_named(&anchor),
            None => self.status = say!("link.opened", link.target),
        }
    }

    /// **The files `[[target]]` may be, in the order `gd` tries them**: this
    /// folder's page with this file's suffix, then with `.md`, then the
    /// project's nearest (`resolved`, from [`Self::resolve_link`]), then the
    /// name as a path. Completing `[[page#` asks the same list, so the
    /// headings it offers are the ones `gd` lands on.
    pub(super) fn wiki_page_tries(&self, target: &str, resolved: Option<PathBuf>) -> Vec<PathBuf> {
        let here = self
            .current_buffer()
            .path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let suffix = self
            .current_buffer()
            .path()
            .and_then(|p| p.extension().map(|e| e.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "md".to_string());
        let mut tries = vec![
            here.join(format!("{target}.{suffix}")),
            here.join(format!("{target}.md")),
        ];
        tries.extend(resolved);
        tries.push(here.join(Self::expand_tilde(target)));
        tries
    }

    /// Follow the link the cursor is on, for a front end that has just put the
    /// cursor there — Ctrl-click (Feature #285).
    ///
    /// The same answer `gx` gives, because it is the same question: the mouse
    /// only decides *where*, and where is already the cursor by the time this
    /// is called.
    pub fn follow_link_here(&mut self) {
        self.follow_link();
    }

    /// Go to the heading a link's `#雪` names, in the file now shown.
    fn goto_heading_named(&mut self, anchor: &str) {
        // An anchor is written two ways and means one thing: the web spells
        // 「The Snow」 as `the-snow`, and a manuscript in 漢字 spells 雪 as 雪.
        // Comparing what is left after the punctuation an anchor drops reads
        // both without having to know which one this file was written for.
        let key = |title: &str| -> String {
            title
                .to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect()
        };
        let want = key(anchor);
        match self.outline().into_iter().find(|(_, _, t)| key(t) == want) {
            Some((line, _, _)) => self.goto_line(line + 1),
            None => self.status = say!("link.no-such-heading", anchor.to_string()),
        }
    }

    /// Which open buffer a write to `target` would land in, if any.
    ///
    /// **Identity, not spelling** — see [`crate::buffer::write_target`]. Every
    /// writer that is handed a path by the reader asks this before it writes:
    /// a file that is open in this editor may only be replaced by the buffer
    /// that is bound to it, stamps and all. Anything else replaces text the
    /// editor is still holding, and the buffer goes on saying it is clean.
    ///
    /// Returns the buffer's index, so the caller can name it in the message.
    pub(super) fn buffer_holding(&self, target: &Path) -> Option<usize> {
        let resolved = crate::buffer::write_target(target);
        self.buffers.iter().position(|b| {
            let Some(path) = b.path() else {
                return false;
            };
            crate::buffer::write_target(path) == resolved
                // …**or the same file under another name**: a hard link is one
                // file with two directory entries, and canonicalizing tells
                // them apart because there is nothing to tell.
                || crate::buffer::same_file(path, target)
        })
    }

    /// Whether writing `target` is refused, having said why if it is.
    ///
    /// **Never onto a manuscript.** `:export typst` on a `.typ` chapter must
    /// not name its own source — an export keeps 標題、段落、注音 and nothing
    /// else, so the figures, the tables and the raw Typst would be gone from
    /// the file on disk, and `:e!` throws the good copy in memory away too.
    ///
    /// The guard compares resolved paths, not *strings*, since the writer
    /// resolves them: `main.typ` against `/…/main.typ`, or a symlink against
    /// what it points at, would walk straight past a string compare. And the chapter in danger is
    /// not only this one — any file open in this editor is being held in memory
    /// and will be saved from there.
    ///
    /// **An existing file is replaced only when you say so**, which is the rule
    /// `:w` keeps. The exporter is the other writer, and keeps it too.
    ///
    /// Every writer that is not `:w` asks this: `:export`, `:export csv`, and
    /// `:shot` — one function, not three copies for the next fix to miss two
    /// of.
    fn refuse_to_overwrite(&mut self, target: &Path, force: bool) -> bool {
        self.refuse_to_overwrite_as(target, force, "export")
    }

    /// [`Self::refuse_to_overwrite`], naming `command` as the one whose `!`
    /// overwrites.
    fn refuse_to_overwrite_as(&mut self, target: &Path, force: bool, command: &str) -> bool {
        if let Some(which) = self.buffer_holding(target) {
            self.status = match which == self.current {
                true => say!("export.same-as-the-manuscript"),
                false => say!("export.target-is-open", self.buffers[which].display_name()),
            };
            return true;
        }
        if !force && target.exists() {
            self.status = match command {
                "export" => say!("export.target-exists", target.display()),
                command => say!("export.target-exists-for", target.display(), command),
            };
            return true;
        }
        false
    }

    /// Write the manuscript out for somebody else to typeset (`:export`).
    ///
    /// The default name is the document's own with the extension swapped, which
    /// is what a writer means by "export this chapter"; a path given explicitly
    /// wins. A scratch buffer has no name to derive one from and must be told.
    /// `:export FORMAT [WORDS…] [PATH]`: the `[export]` settings, with the
    /// words given for this one export over them.
    pub(super) fn export(
        &mut self,
        format: &str,
        words: &str,
        force: bool,
    ) -> Result<CommandOutcome, EditorError> {
        let mut settings = self.export.clone();
        match settings.read_line(words) {
            Ok(path) => self.export_with(format, settings, path.as_deref(), force),
            Err(why) => {
                self.status = why;
                Ok(CommandOutcome::Continue)
            }
        }
    }

    fn export_with(
        &mut self,
        format: &str,
        settings: crate::export::Settings,
        path: Option<&str>,
        force: bool,
    ) -> Result<CommandOutcome, EditorError> {
        // Warning: **鎖住的那一份一個檔都不寫**：鎖住就不導出。`--help` 上寫着
        // 「Open locked: nothing this run opens can be typed into」，而 `:export!`
        // 在 `--readonly` 的會話裏不許把一個**不相干**的檔整個蓋掉。保護的是「這一趟
        // 寫出去的字」，不只是「這一趟開着的檔」——鎖住就什麼都不寫。
        if self.refuse_readonly() {
            return Ok(CommandOutcome::Continue);
        }
        // **`csv` is the one export that is a region, not the document.** A
        // manuscript has no rows; the table under the cursor does. So it is
        // answered here, from the same machinery `:table-csv` uses, rather than
        // by `export::export`, which is handed whole texts and answers with
        // whole texts (Feature #227).
        if let Some(delimiter) = crate::export::delimiter_of(format) {
            return self.export_delimited(delimiter, format, path, force);
        }
        let Some(format) = crate::export::Format::parse(format) else {
            self.status = say!("export.no-such-format", format);
            return Ok(CommandOutcome::Continue);
        };
        let target = match path {
            Some(path) => self.here_path(path),
            None => match self.current_buffer().path() {
                Some(source) => source.with_extension(format.extension()),
                None => return Err(EditorError::NoFileName),
            },
        };
        // Warning: **nothing of the editing window's**: not
        // `:vertical`, `:view-hanging`, the 縱 length nor `:ruby-html`. An
        // export is publication; how the writer sees the draft is theirs.
        let style = crate::export::Style {
            settings,
            title: self.current_buffer().display_name(),
            // Warning: **讀的是這一份稿子的語法**，不是要寫成的格式。
            source: self.current_buffer().syntax(),
            base: self
                .current_buffer()
                .path()
                .and_then(|p| p.parent())
                .map(std::path::Path::to_path_buf),
            painter: self.formula_painter,
            look: None,
        };
        if self.refuse_to_overwrite(&target, force) {
            return Ok(CommandOutcome::Continue);
        }
        let written = crate::export::export_file(&self.current_buffer().text(), format, &style);
        // Written the way a save is written: whole, or not at all.
        crate::buffer::write_binary_atomically(&target, &written).map_err(EditorError::Io)?;
        // What Typst cannot set is said, not left to be found in the PDF.
        // And what a Word file does not set, as plainly.
        self.status = match format {
            crate::export::Format::Typst => match crate::export::typst_ignores(&style.settings) {
                ignored if ignored.is_empty() => say!("export.wrote", target.display()),
                ignored => say!(
                    "export.wrote-not-for-typst",
                    target.display(),
                    ignored.join(", ")
                ),
            },
            crate::export::Format::Docx => match crate::docx::ignores(&style.settings) {
                ignored if ignored.is_empty() => say!("export.wrote", target.display()),
                ignored => say!(
                    "export.wrote-not-for-docx",
                    target.display(),
                    ignored.join(", ")
                ),
            },
            _ => say!("export.wrote", target.display()),
        };
        Ok(CommandOutcome::Continue)
    }

    /// **`:export-as-preview [FORMAT] [PATH]`**: the file the
    /// way its preview draws it — see what you get. A Markdown file as the
    /// HTML page of its preview ([`crate::as_preview`]) or as its PDF, the
    /// preview's own layout in long pages; a Typst file as the PDF of the
    /// document its preview typesets. The format is the one this kind of
    /// preview has first when it is left off; the path, the rules and the
    /// messages are `:export`'s.
    pub(super) fn export_as_preview(
        &mut self,
        words: &str,
        force: bool,
    ) -> Result<CommandOutcome, EditorError> {
        use crate::as_preview::Format;
        use crate::buffer::PreviewKind;
        if self.refuse_readonly() {
            return Ok(CommandOutcome::Continue);
        }
        let crate::as_preview::Line {
            format,
            path,
            left_out: unused,
        } = match crate::as_preview::read_line(words) {
            Ok(read) => read,
            Err(why) => {
                self.status = why;
                return Ok(CommandOutcome::Continue);
            }
        };
        // The document: this file, or the one the preview tab the keys are
        // in shows.
        let here = self.current_buffer();
        let kind = match (here.preview_kind(), here.syntax()) {
            (Some(kind), _) => kind,
            (None, crate::syntax::Syntax::Markdown) => PreviewKind::Markdown,
            (None, crate::syntax::Syntax::Typst) => PreviewKind::Typst,
            _ => {
                self.status = say!("export.as-preview-no-preview");
                return Ok(CommandOutcome::Continue);
            }
        };
        let available = Format::for_preview(kind);
        let names = available
            .iter()
            .map(|f| f.name())
            .collect::<Vec<_>>()
            .join(", ");
        let format = match format {
            None => available[0],
            Some(word) => match Format::parse(&word) {
                Some(format) if available.contains(&format) => format,
                Some(_) => {
                    self.status = say!("export.as-preview-not-this-kind", word, names);
                    return Ok(CommandOutcome::Continue);
                }
                None => {
                    self.status = say!("export.as-preview-no-such-format", word, names);
                    return Ok(CommandOutcome::Continue);
                }
            },
        };
        match (format, kind) {
            (Format::Html, _) => self.export_markdown_as_preview(path.as_deref(), force, &unused),
            (Format::Pdf, PreviewKind::Markdown) => {
                self.export_markdown_as_pdf(path.as_deref(), force, &unused)
            }
            (Format::Pdf, PreviewKind::Typst) => {
                self.export_typst_as_preview(path.as_deref(), force, unused)
            }
        }
    }

    /// **The Markdown document an `:export-as-preview` writes**: this file,
    /// or the one the preview tab the keys are in shows — its path if it
    /// has one, and its text, the open buffer's where one holds it.
    fn markdown_document_here(&self) -> Result<(Option<PathBuf>, String), EditorError> {
        let here = self.current_buffer();
        Ok(match here.preview_main() {
            Some(main) => {
                let main = main.to_path_buf();
                let text = match self.text_of(&main) {
                    Some((_, _, text)) => text,
                    None => std::fs::read_to_string(&main).map_err(EditorError::Io)?,
                };
                (Some(main), text)
            }
            None => (here.path().map(Path::to_path_buf), here.text()),
        })
    }

    /// The file `:export-as-preview` writes: the path given, else the
    /// document's own with `format`'s extension.
    fn as_preview_target(
        &self,
        path: Option<&str>,
        source: Option<&Path>,
        format: crate::as_preview::Format,
    ) -> Result<PathBuf, EditorError> {
        match (path, source) {
            (Some(path), _) => Ok(self.here_path(path)),
            (None, Some(source)) => Ok(source.with_extension(format.extension())),
            (None, None) => Err(EditorError::NoFileName),
        }
    }

    /// The title an exported page is given: the document's file name, else
    /// the buffer's.
    fn as_preview_title(&self, source: Option<&Path>) -> String {
        match source.and_then(Path::file_name) {
            Some(name) => name.to_string_lossy().into_owned(),
            None => self.current_buffer().display_name(),
        }
    }

    /// **The Markdown preview as a PDF**: its own layout, drawn by the front
    /// end into long pages ([`crate::as_preview::PdfMaker`]), in the fonts,
    /// colours and direction of the preview on the screen, as wide as the
    /// preview's window when one shows the document.
    fn export_markdown_as_pdf(
        &mut self,
        path: Option<&str>,
        force: bool,
        unused: &[String],
    ) -> Result<CommandOutcome, EditorError> {
        let Some(maker) = self.preview_pdf.clone() else {
            self.status = say!("export.as-preview-no-look");
            return Ok(CommandOutcome::Continue);
        };
        let (source, text) = self.markdown_document_here()?;
        let format = crate::as_preview::Format::Pdf;
        let target = self.as_preview_target(path, source.as_deref(), format)?;
        if self.refuse_to_overwrite_as(&target, force, "export-as-preview") {
            return Ok(CommandOutcome::Continue);
        }
        // The preview tab showing the document: the one the keys are in, or
        // any whose file it is.
        let here = self.current_buffer();
        let preview = match here.preview_main() {
            Some(_) => Some(here.id()),
            None => source.as_deref().and_then(|s| {
                self.previews()
                    .into_iter()
                    .find(|(_, main)| main == s)
                    .map(|(id, _)| id)
            }),
        };
        let title = self.as_preview_title(source.as_deref());
        let job = crate::as_preview::PdfJob {
            text: &text,
            title: &title,
            fonts: self.preview_fonts(),
            base: source.as_deref().and_then(Path::parent),
            ruby: self.export.dialects(),
            vertical: self
                .markdown_preview_vertical()
                .then_some((self.export.latin, self.export.hanging)),
            preview,
        };
        let written = match maker(&job) {
            Ok(bytes) => bytes,
            Err(why) => {
                self.status = say!("export.as-preview-pdf-failed", why);
                return Ok(CommandOutcome::Continue);
            }
        };
        crate::buffer::write_binary_atomically(&target, &written).map_err(EditorError::Io)?;
        self.status = left_out(say!("export.wrote", target.display()), unused, false);
        Ok(CommandOutcome::Continue)
    }

    /// The Markdown preview as an HTML page: the export's page, in the
    /// preview's look — its fonts and colours as the front end says they are
    /// now, vertical when the preview is.
    fn export_markdown_as_preview(
        &mut self,
        path: Option<&str>,
        force: bool,
        unused: &[String],
    ) -> Result<CommandOutcome, EditorError> {
        let Some(looker) = self.preview_look.clone() else {
            self.status = say!("export.as-preview-no-look");
            return Ok(CommandOutcome::Continue);
        };
        let (source, text) = self.markdown_document_here()?;
        let target =
            self.as_preview_target(path, source.as_deref(), crate::as_preview::Format::Html)?;
        if self.refuse_to_overwrite_as(&target, force, "export-as-preview") {
            return Ok(CommandOutcome::Continue);
        }
        let mut settings = self.export.clone();
        // Vertical exactly when the preview is; 標點旁置 is drawn only down
        // a vertical page.
        settings.vertical = self.markdown_preview_vertical();
        settings.hanging = settings.vertical && settings.hanging;
        // In the preview's fonts, which are the export's until
        // `[editor] preview_font_family` names others.
        settings.fonts = self.preview_fonts().to_string();
        let look = looker(&text, &settings.fonts);
        let title = self.as_preview_title(source.as_deref());
        let style = crate::export::Style {
            settings,
            title,
            source: crate::syntax::Syntax::Markdown,
            base: source
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf),
            painter: self.formula_painter,
            look: Some(look),
        };
        let written = crate::as_preview::html(&text, &style);
        crate::buffer::write_binary_atomically(&target, written.as_bytes())
            .map_err(EditorError::Io)?;
        self.status = left_out(say!("export.wrote", target.display()), unused, false);
        Ok(CommandOutcome::Continue)
    }

    /// The Typst preview's document as a PDF: the file the preview typesets
    /// (for a chapter, the book that includes it), compiled by `typst` on
    /// the root a language server would be started on for it, as tinymist
    /// typesets it. Without `typst`, nothing is written.
    ///
    /// **In the background**: a book takes seconds to typeset,
    /// and the editor goes on meanwhile. The compiler runs on a thread of its
    /// own, its input, output and errors its own and never the terminal's;
    /// the status line says it is typesetting, and the loop collects the
    /// answer ([`Editor::collect_typesetting`]). One at a time.
    fn export_typst_as_preview(
        &mut self,
        path: Option<&str>,
        force: bool,
        unused: Vec<String>,
    ) -> Result<CommandOutcome, EditorError> {
        let Some(main) = self.typst_main_here() else {
            return Err(EditorError::NoFileName);
        };
        if let Some(running) = &self.typesetting {
            self.status = say!("export.typesetting-busy", running.target.display());
            return Ok(CommandOutcome::Continue);
        }
        if !crate::export::typst_is_installed() {
            self.status = say!("export.no-typst");
            return Ok(CommandOutcome::Continue);
        }
        let target = match path {
            Some(path) => self.here_path(path),
            None => main.with_extension(crate::as_preview::Format::Pdf.extension()),
        };
        if self.refuse_to_overwrite_as(&target, force, "export-as-preview") {
            return Ok(CommandOutcome::Continue);
        }
        let (root, mut command) = self.typst_compile(&main);
        // Written whole or not at all: into a file beside the target, then
        // renamed over it.
        remove_abandoned_drafts(&target);
        let draft = draft_of(&target, std::process::id());
        command
            .arg(&draft)
            .current_dir(&root)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        // The compiler is held here, not by its thread, so that quitting can
        // stop it ([`Typesetting`]'s drop); the thread reads what it says
        // and waits for it.
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                self.status = crate::messages::could_not_start("typst", &err)
                    .unwrap_or_else(|| say!("export.typst-failed", err.to_string()));
                return Ok(CommandOutcome::Continue);
            }
        };
        let stderr = child.stderr.take();
        let child = std::sync::Arc::new(std::sync::Mutex::new(child));
        let held = std::sync::Arc::clone(&child);
        let (tell, answer) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("typst-export".to_string())
            .spawn(move || {
                let err = stderr
                    .map(|stderr| listen(stderr, &tell))
                    .unwrap_or_default();
                let status = held
                    .lock()
                    .map_err(|_| String::new())
                    .and_then(|mut child| child.wait().map_err(|e| e.to_string()));
                let said = match status {
                    Ok(status) if status.success() => Ok(()),
                    Ok(_) => Err(complaint(&err)),
                    Err(err) => Err(err),
                };
                let _ = tell.send(Typeset::Done(said));
            });
        if let Err(err) = spawned {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Err(EditorError::Io(err));
        }
        let name = main
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.status = left_out(say!("export.typesetting", name), &unused, true);
        self.typesetting = Some(Typesetting {
            answer,
            child,
            draft,
            target,
            unsaved: self.unsaved_in_the_book(&main),
            left_out: unused,
        });
        Ok(CommandOutcome::Continue)
    }

    /// **Give up the PDF being typeset, if one is**: the
    /// compiler stopped and its draft removed. Called on the way out, so
    /// quitting mid-typeset leaves neither behind.
    pub fn stop_typesetting(&mut self) {
        self.typesetting = None;
    }

    /// **Take the PDF the compiler made, if it is done**:
    /// renamed over the target, or the compiler's first line of complaint
    /// on the status line; meanwhile, any package Typst is downloading.
    /// Asked every frame; `true` when something was said.
    pub fn collect_typesetting(&mut self) -> bool {
        let mut told = false;
        let said = loop {
            let Some(running) = &self.typesetting else {
                return told;
            };
            match running.answer.try_recv() {
                Ok(Typeset::Downloading(spec)) => {
                    self.typst_downloading(&spec);
                    told = true;
                }
                Ok(Typeset::Done(said)) => break said,
                Err(std::sync::mpsc::TryRecvError::Empty) => return told,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break Err(String::new()),
            }
        };
        let Some(done) = self.typesetting.take() else {
            return false;
        };
        let renamed = said
            .and_then(|()| std::fs::rename(&done.draft, &done.target).map_err(|e| e.to_string()));
        self.status = match renamed {
            Ok(()) if done.unsaved == 0 => left_out(
                say!("export.wrote", done.target.display()),
                &done.left_out,
                true,
            ),
            Ok(()) => left_out(
                say!(
                    "export.wrote-from-disk",
                    done.target.display(),
                    done.unsaved
                ),
                &done.left_out,
                true,
            ),
            Err(why) => {
                let _ = std::fs::remove_file(&done.draft);
                say!("export.typst-failed", why)
            }
        };
        true
    }

    /// **Typst went online**: a `typst` yumete runs has started to download
    /// a package it had not cached (`@preview/cetz:0.3.1`). Typst's own
    /// default is followed, so the package is fetched; the status line says
    /// so, so that going online is never silent.
    pub fn typst_downloading(&mut self, spec: &str) {
        self.status = say!("export.typst-downloading", spec);
    }

    /// **That `typst` is done**: when the status line still says it is
    /// downloading `spec`, it says the package was downloaded and fades
    /// (`ok`), or clears (the run failed, which says so where it was asked
    /// for). Anything said since is left alone.
    pub fn typst_downloaded(&mut self, spec: &str, ok: bool) {
        if self.status != say!("export.typst-downloading", spec) {
            return;
        }
        match ok {
            true => self.murmur(say!("export.typst-downloaded", spec)),
            false => self.status.clear(),
        }
    }

    /// How soon the loop should look for the compiler's answer: while one
    /// runs, ten times a second.
    pub fn typesetting_due_in(&self) -> Option<std::time::Duration> {
        self.typesetting
            .as_ref()
            .map(|_| std::time::Duration::from_millis(100))
    }

    /// Whether a PDF is being typeset for `:export-as-preview`.
    pub fn typesetting(&self) -> bool {
        self.typesetting.is_some()
    }

    /// **How `main` is compiled as the preview typesets it**: the root a
    /// language server is started on for it, which is where tinymist reads
    /// the book from, and `typst compile --root <it> <main>`, the output
    /// still to be added.
    pub(super) fn typst_compile(&self, main: &Path) -> (PathBuf, std::process::Command) {
        let root = self.lsp_root_of(main.parent().unwrap_or(Path::new(".")));
        let mut command = crate::export::typst_command();
        command.arg("compile").arg("--root").arg(&root).arg(main);
        (root, command)
    }

    /// `:shot` — a picture of the page or of the screen (#189).
    ///
    /// The whole of the decision is made here, a frame early: which file, and
    /// what draws it. What is left is the cells, which only the front end
    /// holds — so the answer is parked in `screenshot_request` and
    /// [`Editor::take_screenshot_request`] hands it over **after** the next
    /// frame is drawn, which is the one with no command line across it.
    ///
    /// **The word says which format**, not the extension: `:shot txt` is a
    /// picture you can ask for without spelling out a path, and
    /// `:shot html 給編輯.md` writes the coloured one under the name it was
    /// given rather than silently changing what was asked for.
    ///
    /// A name that is not given is `downloads_dir` plus the document's own
    /// stem and the second it was taken —
    /// `驚蟄_20260906143012.png`. Two reasons: a picture is a thing you send someone and then forget, so
    /// it has no business landing in the folder the manuscript lives in; and a
    /// dated name never collides, which is a better answer than asking about
    /// overwriting. The bang is kept for the name you spell out yourself,
    /// where a collision is still possible and still yours.
    /// **`ye --export`**: the same export as `:export!`, for the
    /// command line — writing over an existing target, as a compiler does,
    /// since a script runs it again and again. The answer is the status line
    /// the editor would have shown, or why nothing was written.
    pub fn export_from_the_command_line(
        &mut self,
        format: &str,
        target: Option<&str>,
    ) -> Result<String, String> {
        // `:export csv` wants the table under the cursor; a file opened from
        // the command line stands on line 1, so enter the grid first.
        if crate::export::delimiter_of(format).is_some() && self.table().is_none() {
            self.enter_table();
        }
        // Cleared first: two files in one run say the same words, and the
        // second must not read as silence.
        self.status.clear();
        let settings = self.export.clone();
        match self.export_with(format, settings, target, true) {
            Ok(_) => {
                let said = self.status.clone();
                match !said.is_empty() {
                    true => Ok(said),
                    false => Err(say!("export.no-such-format", format)),
                }
            }
            Err(err) => Err(err.to_string()),
        }
    }

    pub(super) fn take_a_picture(
        &mut self,
        shot: crate::command::Shot,
        force: bool,
    ) -> Result<CommandOutcome, EditorError> {
        let (how, path) = match shot {
            crate::command::Shot::Screen => {
                // Nothing is written, so there is nothing for the bang to
                // force — and a bang that quietly does nothing is how a person
                // comes to believe it did something.
                if force {
                    self.status = say!("shot.the-bang-is-for-a-file");
                    return Ok(CommandOutcome::Continue);
                }
                self.screenshot_request = Some(ShotJob::Screen);
                return Ok(CommandOutcome::Continue);
            }
            crate::command::Shot::File { how, path } => (how, path),
        };
        let target = match path {
            Some(path) => self.here_path(&path),
            None => match self.current_buffer().path() {
                Some(source) => {
                    let stem = source
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let when = crate::clock::stamp();
                    downloads_dir().join(format!("{stem}_{when}.{}", how.extension()))
                }
                None => return Err(EditorError::NoFileName),
            },
        };
        if self.refuse_to_overwrite(&target, force) {
            return Ok(CommandOutcome::Continue);
        }
        self.screenshot_request = Some(match how {
            crate::command::ShotFormat::Png => ShotJob::Png { target },
            crate::command::ShotFormat::Html => ShotJob::Page {
                target,
                text: false,
            },
            crate::command::ShotFormat::Text => ShotJob::Page { target, text: true },
        });
        Ok(CommandOutcome::Continue)
    }

    /// `:export csv` / `:export tsv` — the table under the cursor, as a file.
    ///
    /// The buffer is not touched: this is the difference between `:table-csv`,
    /// which converts the table in place because that is what the writer wants
    /// to go on editing, and this, which hands a copy to whatever else is going
    /// to read it.
    fn export_delimited(
        &mut self,
        delimiter: char,
        format: &str,
        path: Option<&str>,
        force: bool,
    ) -> Result<CommandOutcome, EditorError> {
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head().min(rope.len_chars()));
        let region = match self.md_row_in_a_fence() {
            true => None,
            false => crate::mdtable::region(|i| self.line_text(i), line),
        };
        // A file that is already a grid exports as itself — reading a `.csv`
        // and writing a `.tsv` is a conversion, and it is the same one.
        let lines = match region.as_ref() {
            Some(region) => Ok::<_, (usize, usize)>(crate::mdtable::to_delimited(
                &self.md_lines(region),
                delimiter,
            )),
            None if self.table().is_some_and(|v| v.bounds == Bounds::WholeFile) => {
                let from = self.table().map(|v| v.schema.delimiter).unwrap_or(',');
                let text = self.current_buffer().text();
                let mut out = Vec::new();
                for source in text.lines() {
                    let row: Vec<String> = crate::table::cells(source, from)
                        .into_iter()
                        // **Read it out of the file's quoting and back into
                        // the target's.** A comma inside a field needs quotes
                        // in a `.csv` and none in a `.tsv`; carrying the
                        // quotes across would hand the next program a value
                        // with quotation marks in its name.
                        .map(|span| {
                            let value =
                                crate::table::unquote(&crate::table::cell_text(source, span));
                            crate::table::quote_for(&value, delimiter)
                        })
                        .collect();
                    out.push(row.join(&delimiter.to_string()));
                }
                Ok(out)
            }
            None => {
                self.status = say!("table.not-in-a-pipe-table");
                return Ok(CommandOutcome::Continue);
            }
        };
        let lines = match lines {
            Ok(lines) => lines,
            Err((row, column)) => {
                self.status = say!(
                    "table.cell-holds-the-delimiter",
                    row + 1,
                    column + 1,
                    delimiter
                );
                return Ok(CommandOutcome::Continue);
            }
        };
        let target = match path {
            Some(path) => self.here_path(path),
            None => match self.current_buffer().path() {
                Some(source) => source.with_extension(format.trim().to_ascii_lowercase()),
                None => return Err(EditorError::NoFileName),
            },
        };
        if self.refuse_to_overwrite(&target, force) {
            return Ok(CommandOutcome::Continue);
        }
        // **導出的那一份跟着源文件走**：它帶 BOM 就寫 BOM，它是 CRLF 就寫 CRLF。
        // 寫死 `\n`、不寫 BOM 的話，一份 BOM ＋ CRLF 的 `.csv` 導出來兩樣都没了，
        // Excel 打開就是亂碼。那三個字節正是
        // `tests/suite/byte_fidelity.rs` 存在的理由之一，它的註釋寫着「the thing Excel
        // reads to decide a `.csv` is UTF-8」。
        let ending = self.current_buffer().ending();
        let mut written = match self.current_buffer().marked() {
            true => String::from("\u{feff}"),
            false => String::new(),
        };
        written.push_str(&lines.join(ending));
        written.push_str(ending);
        crate::buffer::write_file_atomically(&target, &written).map_err(EditorError::Io)?;
        self.status = say!("export.wrote", target.display());
        Ok(CommandOutcome::Continue)
    }
}

/// **What [`Editor::file_facts`] reads off the current file.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFacts {
    /// Where it is on disk; `None` before its first save.
    pub path: Option<PathBuf>,
    /// The project it belongs to.
    pub root: PathBuf,
    /// The encoding it is read and written in, by its usual name.
    pub encoding: String,
    /// `LF` or `CRLF`.
    pub ending: &'static str,
    /// When the file on disk last changed; `None` when there is none.
    pub modified: Option<String>,
}

/// **多大**，給人看的那一種：`812 B`、`12.4 KB`、`3.1 MB`。
///
/// 一千零二十四進一位，小數點後一位——`:info` 那一頁上這個數是拿來估量的，不是
/// 拿來對賬的（要準的那個數在 `ls -l` 那裏）。
fn how_big(bytes: u64) -> String {
    const STEP: f64 = 1024.0;
    let names = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut which = 0;
    while size >= STEP && which + 1 < names.len() {
        size /= STEP;
        which += 1;
    }
    match which {
        0 => format!("{bytes} B"),
        _ => format!("{size:.1} {}", names[which]),
    }
}

/// **什麼時候改的**，`2026-10-08 13:02`。
///
/// 自己從 Unix 紀元算起，不拉一個日期庫進來：這一處是整個倉裏唯一要把時刻寫成
/// 字的地方（`:yume-where` 那個版本號是編譯時戳好的字串）。閏年認，閏秒不認——
/// 一份稿子的修改時間差一秒没有人會發現，而多一條依賴是要養的。
fn when_was(when: std::time::SystemTime) -> String {
    let secs = match when.duration_since(std::time::UNIX_EPOCH) {
        Ok(it) => it.as_secs() as i64,
        Err(_) => return String::new(),
    };
    // 本地時區：拿 `localtime` 那一套要麼拉庫、要麼走 libc，所以這裏報的是 UTC
    // 偏移之前的那個數——⚠ 它是 **UTC**，不是本地時間。
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let (hour, minute) = (rest / 3600, (rest % 3600) / 60);
    let (mut year, mut left) = (1970, days);
    loop {
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let in_year = if leap { 366 } else { 365 };
        if left < in_year {
            break;
        }
        left -= in_year;
        year += 1;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 0;
    while month < 12 && left >= lengths[month] {
        left -= lengths[month];
        month += 1;
    }
    format!(
        "{year:04}-{:02}-{:02} {hour:02}:{minute:02} UTC",
        month + 1,
        left + 1
    )
}

impl Editor {
    /// The encoding remembered for `path`, while the file keeps the size it
    /// had when it was chosen. A file whose size changed is one
    /// that may have been converted elsewhere: the memory goes, and it says
    /// so once.
    ///
    /// A file that reads as UTF-8 with more than ASCII in it is in UTF-8,
    /// whatever was chosen for it once.
    fn remembered_encoding_still_true(
        &mut self,
        path: &Path,
    ) -> Option<&'static crate::encoding::Encoding> {
        let (encoding, bytes) = self.remembered_encoding(path)?;
        let now = std::fs::metadata(path).map(|m| m.len()).ok()?;
        let utf8 =
            || std::fs::read(path).is_ok_and(|b| !b.is_ascii() && std::str::from_utf8(&b).is_ok());
        if now == bytes && !utf8() {
            return Some(encoding);
        }
        self.remember_encoding(path, None);
        self.status = say!(
            "encoding.forgot",
            path.display(),
            crate::encoding::name(encoding)
        );
        None
    }
}

/// **Names and values as a Markdown table, with no empty heading**: the
/// first pair is the heading row. A table with nothing to head its columns
/// would otherwise begin with a blank row and a rule under it.
pub(super) fn name_value_table(rows: &[(String, String)]) -> String {
    let mut out = String::new();
    for (i, (name, what)) in rows.iter().enumerate() {
        out.push_str(&format!("| {name} | {what} |\n"));
        if i == 0 {
            out.push_str("| --- | --- |\n");
        }
    }
    out
}

/// How often text still arriving is put into its buffer.
const INFLOW_EVERY: std::time::Duration = std::time::Duration::from_millis(50);

/// Input still arriving, and the buffer it goes to ([`Editor::take_inflow`]).
pub(crate) struct Inflow {
    buffer: u64,
    /// The buffer's revision and saves as the input last left it: any other
    /// is the reader's doing, and the input is let go.
    revision: u64,
    saves: u64,
    /// The input opened with no whole line, so its markup is guessed again
    /// from the first one.
    guess_again: bool,
    heard: std::sync::mpsc::Receiver<crate::ink::Flow>,
    inlet: std::sync::Arc<crate::ink::Inlet>,
    /// What has been taken off the channel and not yet put in.
    queue: Vec<crate::ink::Flow>,
    /// When text was last put in.
    applied: std::time::Instant,
    /// All the text that has arrived, hashed as it came: what the buffer is
    /// clean against.
    hasher: std::collections::hash_map::DefaultHasher,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own under the system's temporary one.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yumete-eap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::canonicalize(&dir).unwrap()
    }

    /// **A buffer opened unsaved is the file as it would be**: at its path,
    /// holding the text, changed and not yet on disk; `:w` writes exactly
    /// that text, over a file that was there or where none was.
    #[test]
    fn a_buffer_opened_unsaved_is_written_by_w() {
        let dir = folder("unsaved");
        for (name, was) in [("new.toml", None), ("there.toml", Some("old = 1\n"))] {
            let path = dir.join(name);
            if let Some(was) = was {
                std::fs::write(&path, was).unwrap();
            }
            let mut ed = Editor::new();
            ed.open_unsaved(&path, "[editor]\nscrolloff = 3\n").unwrap();
            assert_eq!(ed.current_buffer().path(), Some(path.as_path()), "{name}");
            assert_eq!(
                ed.current_buffer().text(),
                "[editor]\nscrolloff = 3\n",
                "{name}"
            );
            assert!(
                ed.current_buffer().is_modified(),
                "{name}: changed, not written"
            );
            assert_eq!(
                std::fs::read_to_string(&path).ok().as_deref(),
                was,
                "{name}: the disk untouched"
            );
            ed.execute(":w").unwrap();
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                "[editor]\nscrolloff = 3\n",
                "{name}"
            );
            assert!(!ed.current_buffer().is_modified(), "{name}");
        }
        let mut ed = Editor::new();
        ed.set_readonly_default(true);
        assert!(
            ed.open_unsaved(dir.join("locked.toml"), "x = 1\n").is_err(),
            "a read-only session refuses it"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **Typst going online is said**: a `downloading` line on the
    /// compiler's stderr reaches the loop as the package's name, and the
    /// status line names it; the complaint is still Typst's `error:` line,
    /// not the download.
    #[test]
    fn a_package_typst_downloads_is_said_on_the_status_line() {
        let (tell, heard) = std::sync::mpsc::channel();
        let stderr = "downloading @preview/cetz:0.3.1\n\n  0 B /  11.7 KiB (  0 %), 117.1 KiB/s, ETA: 0 s\n\
                      11.7 KiB /  11.7 KiB (100 %), 117.1 KiB/s, ETA: 0 s\nerror: unknown variable: x\n";
        let said = listen(stderr.as_bytes(), &tell);
        let specs: Vec<String> = heard
            .try_iter()
            .map(|news| match news {
                Typeset::Downloading(spec) => spec,
                Typeset::Done(_) => panic!("only the compiler's thread says it is done"),
            })
            .collect();
        assert_eq!(specs, ["@preview/cetz:0.3.1"]);
        assert_eq!(complaint(&said), "error: unknown variable: x");
        let mut ed = Editor::new();
        ed.typst_downloading(&specs[0]);
        assert_eq!(
            ed.status(),
            say!("export.typst-downloading", "@preview/cetz:0.3.1")
        );
        // Done: the downloaded package is said, and fades.
        ed.typst_downloaded("@preview/cetz:0.3.1", true);
        assert_eq!(
            ed.status(),
            say!("export.typst-downloaded", "@preview/cetz:0.3.1")
        );
        assert!(ed.status_due_in().is_some(), "it fades");
        // A failed run clears it; something said since is left standing.
        ed.typst_downloading("@preview/a:1.0.0");
        ed.typst_downloaded("@preview/a:1.0.0", false);
        assert_eq!(ed.status(), "");
        ed.typst_downloading("@preview/a:1.0.0");
        ed.set_status("other".to_string());
        ed.typst_downloaded("@preview/a:1.0.0", true);
        assert_eq!(ed.status(), "other");
    }

    /// **Nothing downloaded, nothing said**: a run that only complains
    /// sends no download, and its complaint is its first line.
    #[test]
    fn no_download_no_word_of_one() {
        let (tell, heard) = std::sync::mpsc::channel();
        let said = listen("error: file not found\n  ┌─ main.typ\n".as_bytes(), &tell);
        assert!(heard.try_iter().next().is_none());
        assert_eq!(complaint(&said), "error: file not found");
        assert_eq!(complaint("warning: odd\n"), "warning: odd");
        for line in [
            "downloading release",
            "downloading",
            "compiled successfully",
            "  downloading @preview/x:1.0.0 now",
        ] {
            assert_eq!(crate::export::downloading_package(line), None, "{line}");
        }
        assert_eq!(
            crate::export::downloading_package(
                "\x1b[1;32mdownloading\x1b[0m @preview/cetz:0.3.1\n"
            )
            .as_deref(),
            Some("@preview/cetz:0.3.1")
        );
    }

    /// **The words are translated**: simplified Chinese and English.
    #[test]
    fn the_download_words_are_translated() {
        let table = crate::messages::table();
        let going = table.get("export.typst-downloading").expect("an entry");
        assert_eq!(going.zhs, "正在下载 Typst 包 {0}…");
        assert_eq!(going.en, "downloading Typst package {0}…");
        let done = table.get("export.typst-downloaded").expect("an entry");
        assert_eq!(done.zhs, "已下载 Typst 包 {0}");
        assert_eq!(done.en, "downloaded Typst package {0}");
    }

    /// The ink the last formula was drawn in.
    static INK: std::sync::Mutex<Option<[u8; 3]>> = std::sync::Mutex::new(None);

    fn painter(_: &str, _: bool, _: bool, ink: [u8; 3]) -> Result<crate::export::Formula, String> {
        *INK.lock().unwrap() = Some(ink);
        Ok(crate::export::Formula {
            png: vec![1, 2, 3],
            width: 2.0,
            height: 1.0,
            depth: 0.2,
        })
    }

    fn editor_on(path: &Path) -> Editor {
        let mut ed = Editor::new();
        ed.execute(&format!(":open {}", path.display())).unwrap();
        ed.set_preview_look(std::sync::Arc::new(|_: &str, _: &str| {
            crate::as_preview::test_look()
        }));
        ed.set_formula_painter(painter);
        ed
    }

    /// **`:export-as-preview` writes the preview's look**: the
    /// colours and faces the front end says the preview is drawn in, a
    /// formula in the preview's ink, beside the file as `.html`; and it is
    /// refused over an existing file as `:export` is, naming its own `!`.
    #[test]
    fn the_page_carries_the_preview_s_colours_fonts_and_ink() {
        let dir = folder("look");
        let path = dir.join("樣張.md");
        std::fs::write(&path, "# 一章\n\n圓的面積是 $\\pi r^2$。\n").unwrap();
        let mut ed = editor_on(&path);
        ed.execute(":export-as-preview").unwrap();
        let out = std::fs::read_to_string(dir.join("樣張.html")).unwrap();
        assert!(
            out.contains("background: #123456") && out.contains("'Test Sans'"),
            "{out}"
        );
        assert!(
            out.contains("<h1 id=\"一章\">一章</h1>") && out.contains("img class=\"math\""),
            "{out}"
        );
        assert_eq!(
            *INK.lock().unwrap(),
            Some([0xfe, 0xdc, 0xba]),
            "a formula in the writing's ink"
        );
        assert_eq!(
            ed.status(),
            say!("export.wrote", dir.join("樣張.html").display())
        );
        ed.execute(":export-as-preview html").unwrap();
        assert_eq!(
            ed.status(),
            say!(
                "export.target-exists-for",
                dir.join("樣張.html").display(),
                "export-as-preview"
            )
        );
        ed.execute(":export-as-preview! html").unwrap();
        assert_eq!(
            ed.status(),
            say!("export.wrote", dir.join("樣張.html").display())
        );
        ed.execute(&format!(
            ":export-as-preview \"{}\"",
            dir.join("另一 頁.html").display()
        ))
        .unwrap();
        assert!(dir.join("另一 頁.html").is_file(), "{}", ed.status());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **Vertical by the preview's rule, not by `[export] vertical`**: the
    /// page is vertical exactly when the text window is and
    /// `[editor] preview_vertical` is on.
    #[test]
    fn vertical_follows_the_preview_not_the_export_setting() {
        let dir = folder("vertical");
        let path = dir.join("章.md");
        std::fs::write(&path, "一段話。\n").unwrap();
        let mut ed = editor_on(&path);
        let mut settings = ed.export_settings().clone();
        settings.vertical = true;
        settings.hanging = true;
        ed.set_export_settings(settings);
        let page = |ed: &mut Editor| {
            ed.execute(":export-as-preview!").unwrap();
            std::fs::read_to_string(dir.join("章.html")).unwrap()
        };
        let out = page(&mut ed);
        assert!(
            !out.contains("writing-mode: vertical-rl"),
            "the text window is horizontal: {out}"
        );
        assert!(!out.contains("hanging-punctuation"), "{out}");
        ed.set_layout(crate::zong::Layout::Vertical);
        let out = page(&mut ed);
        assert!(
            out.contains("writing-mode: vertical-rl") && out.contains("hanging-punctuation"),
            "{out}"
        );
        ed.set_preview_vertical(false);
        let out = page(&mut ed);
        assert!(
            !out.contains("writing-mode: vertical-rl"),
            "preview_vertical is off: {out}"
        );
        // And `[export] vertical` off changes nothing while the preview is vertical.
        ed.set_preview_vertical(true);
        let mut settings = ed.export_settings().clone();
        settings.vertical = false;
        ed.set_export_settings(settings);
        assert!(page(&mut ed).contains("writing-mode: vertical-rl"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **`:export-as-preview` is in the preview's fonts, `:export` in the
    /// export's**: with `[editor] preview_font_family` empty
    /// the front end is asked for a look in `[export] font_family`; with a
    /// list it is asked in that list, and a plain `:export` of the same file
    /// still names only the export's fonts.
    #[test]
    fn the_preview_fonts_go_to_export_as_preview_and_not_to_export() {
        static ASKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let dir = folder("fonts");
        let path = dir.join("字.md");
        std::fs::write(&path, "一段試排的話。\n").unwrap();
        let mut ed = editor_on(&path);
        ed.set_preview_look(std::sync::Arc::new(|_: &str, fonts: &str| {
            ASKED.lock().unwrap().push(fonts.to_string());
            crate::as_preview::test_look()
        }));
        let mut settings = ed.export_settings().clone();
        settings.fonts = "'Print Serif', serif".to_string();
        ed.set_export_settings(settings);
        assert_eq!(
            ed.preview_fonts(),
            "'Print Serif', serif",
            "empty follows the export"
        );
        ed.execute(":export-as-preview!").unwrap();
        assert_eq!(
            ASKED.lock().unwrap().pop().as_deref(),
            Some("'Print Serif', serif")
        );
        ed.set_preview_fonts("  'Screen Sans', sans-serif ");
        assert_eq!(ed.preview_fonts(), "'Screen Sans', sans-serif");
        ed.execute(":export-as-preview!").unwrap();
        assert_eq!(
            ASKED.lock().unwrap().pop().as_deref(),
            Some("'Screen Sans', sans-serif")
        );
        let printed = dir.join("印.html");
        ed.execute(&format!(":export html {}", printed.display()))
            .unwrap();
        let out = std::fs::read_to_string(&printed).unwrap();
        assert!(
            out.contains("'Print Serif', serif") && !out.contains("Screen Sans"),
            "{out}"
        );
        assert!(
            ASKED.lock().unwrap().is_empty(),
            "a plain export asks the preview nothing"
        );
        ed.set_preview_fonts(" ");
        assert_eq!(
            ed.preview_fonts(),
            "'Print Serif', serif",
            "only spaces is empty"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **`:export-as-preview pdf` of a Markdown file** asks the front end
    /// for the PDF of its preview, with the preview's fonts and the file's
    /// folder, and writes what comes back beside the file as `.pdf`, under
    /// `:export`'s rules; what the front end could not draw is said, and
    /// nothing is written. Without the front end's word, nothing is either.
    #[test]
    fn a_markdown_preview_is_written_as_the_pdf_the_front_end_draws() {
        static ASKED: std::sync::Mutex<Vec<(String, String, Option<PathBuf>)>> =
            std::sync::Mutex::new(Vec::new());
        let dir = folder("md-pdf");
        let path = dir.join("頁.md");
        std::fs::write(
            &path,
            "# 題

一段話。
",
        )
        .unwrap();
        let mut ed = editor_on(&path);
        ed.execute(":export-as-preview pdf").unwrap();
        assert_eq!(ed.status(), say!("export.as-preview-no-look"));
        ed.set_preview_pdf(std::sync::Arc::new(|job: &crate::as_preview::PdfJob| {
            ASKED.lock().unwrap().push((
                job.title.to_string(),
                job.fonts.to_string(),
                job.base.map(Path::to_path_buf),
            ));
            match job.text.contains("壞") {
                true => Err("broken".to_string()),
                false => Ok(format!("%PDF-1.7 {}", job.text).into_bytes()),
            }
        }));
        ed.set_preview_fonts("'Screen Sans'");
        ed.execute(":export-as-preview pdf").unwrap();
        let target = dir.join("頁.pdf");
        assert_eq!(ed.status(), say!("export.wrote", target.display()));
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "%PDF-1.7 # 題\n\n一段話。\n"
        );
        assert_eq!(
            ASKED.lock().unwrap().pop(),
            Some((
                "頁.md".to_string(),
                "'Screen Sans'".to_string(),
                Some(dir.clone())
            ))
        );
        ed.execute(":export-as-preview pdf").unwrap();
        assert_eq!(
            ed.status(),
            say!(
                "export.target-exists-for",
                target.display(),
                "export-as-preview"
            )
        );
        let broken = dir.join("壞.md");
        std::fs::write(&broken, "壞了。\n").unwrap();
        ed.execute(&format!(":open {}", broken.display())).unwrap();
        ed.execute(":export-as-preview pdf").unwrap();
        assert_eq!(ed.status(), say!("export.as-preview-pdf-failed", "broken"));
        assert!(!dir.join("壞.pdf").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **A format word the file's preview does not have is said so**, with
    /// the ones it has; a word that is no format at all is said so too; a
    /// file with no preview has nothing to export this way.
    #[test]
    fn a_format_the_preview_does_not_have_is_said_so() {
        let dir = folder("formats");
        let md = dir.join("a.md");
        let typ = dir.join("b.typ");
        let txt = dir.join("c.txt");
        std::fs::write(&md, "話。\n").unwrap();
        std::fs::write(&typ, "話。\n").unwrap();
        std::fs::write(&txt, "話。\n").unwrap();
        let mut ed = editor_on(&md);
        ed.execute(":export-as-preview docx").unwrap();
        assert_eq!(
            ed.status(),
            say!("export.as-preview-no-such-format", "docx", "html, pdf")
        );
        ed.execute(&format!(":open {}", typ.display())).unwrap();
        ed.execute(":export-as-preview html").unwrap();
        assert_eq!(
            ed.status(),
            say!("export.as-preview-not-this-kind", "html", "pdf")
        );
        ed.execute(&format!(":open {}", txt.display())).unwrap();
        ed.execute(":export-as-preview").unwrap();
        assert_eq!(ed.status(), say!("export.as-preview-no-preview"));
        // Without the front end's word on the look, nothing is written.
        let mut bare = Editor::new();
        bare.execute(&format!(":open {}", md.display())).unwrap();
        bare.execute(":export-as-preview").unwrap();
        assert_eq!(bare.status(), say!("export.as-preview-no-look"));
        assert!(!dir.join("a.html").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **A chapter exports the book its preview typesets**: the open file
    /// that includes it, or the main file of the preview tab open on its
    /// book; a file nobody includes is its own main file. With `typst` on
    /// the `PATH`, the PDF is the book's, beside it.
    #[test]
    fn a_chapter_exports_the_book_its_preview_typesets() {
        let dir = folder("typst");
        let book = dir.join("book.typ");
        let chapter = dir.join("chapters").join("one.typ");
        std::fs::create_dir_all(chapter.parent().unwrap()).unwrap();
        std::fs::write(
            &book,
            "#set page(width: 10cm, height: 10cm)\n#include \"chapters/one.typ\"\n",
        )
        .unwrap();
        std::fs::write(&chapter, "= 第一章\n\n一段話。\n").unwrap();
        let lone = dir.join("lone.typ");
        std::fs::write(&lone, "獨自一頁。\n").unwrap();

        let mut ed = Editor::new();
        ed.execute(&format!(":open {}", lone.display())).unwrap();
        assert_eq!(ed.typst_main_here(), Some(lone.clone()));
        ed.execute(&format!(":open {}", book.display())).unwrap();
        ed.execute(&format!(":open {}", chapter.display())).unwrap();
        assert_eq!(
            ed.typst_main_here(),
            Some(book.clone()),
            "the open file that includes it"
        );
        // A preview tab open on another main file of the book wins.
        let other = dir.join("other.typ");
        std::fs::write(&other, "#include \"chapters/one.typ\"\n").unwrap();
        ed.add_preview_tab(other.clone());
        assert_eq!(
            ed.typst_main_here(),
            Some(other.clone()),
            "the preview tab's main file"
        );
        ed.close_preview(ed.preview_of(&other).unwrap());

        if crate::export::typst_is_installed() {
            ed.execute(":export-as-preview").unwrap();
            // In the background: the status says so, a second one waits.
            assert_eq!(ed.status(), say!("export.typesetting", "book.typ"));
            assert!(ed.typesetting());
            ed.execute(":export-as-preview! other.pdf").unwrap();
            assert_eq!(
                ed.status(),
                say!(
                    "export.typesetting-busy",
                    book.with_extension("pdf").display()
                )
            );
            for _ in 0..600 {
                if ed.collect_typesetting() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            assert!(!ed.typesetting(), "typst answered");
            assert_eq!(
                ed.status(),
                say!("export.wrote", book.with_extension("pdf").display())
            );
            assert!(!dir.join("other.pdf").exists());
            let pdf = std::fs::read(book.with_extension("pdf")).unwrap();
            assert!(pdf.starts_with(b"%PDF"), "a PDF");
            assert!(
                !chapter.with_extension("pdf").exists(),
                "the book, not the chapter"
            );
            ed.execute(":export-as-preview pdf").unwrap();
            assert_eq!(
                ed.status(),
                say!(
                    "export.target-exists-for",
                    book.with_extension("pdf").display(),
                    "export-as-preview"
                )
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **`page=` and `font=` on an `:export-as-preview` line are said to be
    /// left out**, with the reason, and never taken for the file to write:
    /// a Markdown preview is exported as it is drawn, and a Typst file sets
    /// its own page and fonts.
    #[test]
    fn the_export_words_are_said_to_be_left_out() {
        let dir = folder("left-out");
        let path = dir.join("樣張.md");
        std::fs::write(&path, "一段話。\n").unwrap();
        let mut ed = editor_on(&path);
        ed.execute(":export-as-preview html page=A5 font=Songti")
            .unwrap();
        let wrote = dir.join("樣張.html");
        assert!(
            wrote.exists() && !dir.join("page=A5").exists(),
            "{}",
            ed.status()
        );
        assert_eq!(
            ed.status(),
            say!(
                "export.left-out-preview",
                say!("export.wrote", wrote.display()),
                "page=A5, font=Songti"
            )
        );

        let book = dir.join("book.typ");
        std::fs::write(&book, "#set page(width: 8cm, height: 8cm)\n一頁。\n").unwrap();
        ed.execute(&format!(":open {}", book.display())).unwrap();
        if crate::export::typst_is_installed() {
            ed.execute(":export-as-preview page=A5").unwrap();
            assert_eq!(
                ed.status(),
                say!(
                    "export.left-out-typst",
                    say!("export.typesetting", "book.typ"),
                    "page=A5"
                )
            );
            for _ in 0..600 {
                if ed.collect_typesetting() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let pdf = book.with_extension("pdf");
            assert_eq!(
                ed.status(),
                say!(
                    "export.left-out-typst",
                    say!("export.wrote", pdf.display()),
                    "page=A5"
                )
            );
            assert!(pdf.exists() && !dir.join("page=A5").exists());
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **Quitting mid-typeset leaves nothing behind**: the
    /// compiler is stopped and its draft removed; and a draft a yumete that
    /// is gone left is removed by the next export to the same file, while
    /// one of a running yumete's is left.
    #[test]
    fn a_typesetting_given_up_leaves_no_compiler_and_no_draft() {
        let dir = folder("typst-quit");
        let book = dir.join("book.typ");
        let target = book.with_extension("pdf");
        // A draft a crash left: the pid of a process that has ended.
        let mut ended = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let dead = ended.id();
        ended.wait().unwrap();
        let left = draft_of(&target, dead);
        std::fs::write(&left, b"%PDF half").unwrap();
        let mine = draft_of(&target, std::process::id());
        std::fs::write(&mine, b"%PDF mine").unwrap();
        remove_abandoned_drafts(&target);
        assert!(!left.exists(), "the draft of a yumete that is gone");
        assert!(mine.exists(), "a running yumete's draft is its own");
        std::fs::remove_file(&mine).unwrap();

        if crate::export::typst_is_installed() {
            std::fs::write(
                &book,
                "#for n in range(6000) [第 #n 段，写得长一些，好让排版花一点时间。\\ ]\n",
            )
            .unwrap();
            let mut ed = Editor::new();
            ed.execute(&format!(":open {}", book.display())).unwrap();
            std::fs::write(&left, b"%PDF half").unwrap();
            ed.execute(":export-as-preview").unwrap();
            assert!(ed.typesetting(), "{}", ed.status());
            assert!(!left.exists(), "the export cleared what a crash left");
            let pid = ed.typesetting.as_ref().unwrap().child.lock().unwrap().id();
            ed.stop_typesetting();
            assert!(!ed.typesetting());
            assert!(!crate::buffer::pid_is_running(pid), "typst was stopped");
            assert!(!mine.exists(), "its draft is gone");
            assert!(!target.exists(), "and nothing was written");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
