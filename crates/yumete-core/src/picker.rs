//! The picker behind `Space f` and `Space b` — Feature #90.
//!
//! A novel is a hundred files. Cycling through them with `gn` is not a way to
//! reach chapter 63; typing its whole path is not either. Helix's answer is a
//! picker: a list, a line to narrow it with, and Enter. This is that, with the
//! matching kept deliberately plain — a **subsequence** match, scored so that
//! letters found together and letters at the start of a word count for more.
//! Nobody needs a better algorithm to find `ch63` among a hundred chapters, and
//! a scoring function nobody can predict is worse than one that is merely
//! adequate.
//!
//! Warning: **這張名單是長出來的**：流式化，和 helix 一樣不設上限。走查跑在旁邊那條線程上，每一幀收一批（`Editor::collect_picker_items`），
//! 所以 [`Picker::total`] 在走完之前一直在漲。腳注那個 `+` 與那個轉圈說的就是這
//! 件事，問的是 `Editor::still_filling_the_picker`。
//!
//! Warning: **名單没有「半截」**：條數上限砍的不是「顯示多少條」而是「能搜到多少條」
//! ——名單一次建好再打分，裝不進的那幾千條打出全名也找不着。走查也不設上限（撥
//! `Sieve::uncapped`）。

/// What a picker offers, and what choosing it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A file to open, by path.
    File(String),
    /// One of the open buffers, by index.
    Buffer(usize, String),
    /// Something to paste: which row of the editor's paste menu, and the line
    /// shown for it. `None` is the system clipboard, which only the front end
    /// can read.
    Paste(Option<usize>, String),
    /// **A wiki entry, by name** — `:wiki 朱宇浩`.
    ///
    /// The second string is the **blurb**: the head of what the entry says, so
    /// a list of names is a list you can read. Warning: **It is drawn and never
    /// matched** — typing 「冬天」 should find the entry *called* 冬天, not
    /// every entry that mentions winter.
    ///
    /// The name, not an index: the wiki is re-read whenever one of its files
    /// is saved, and an index would go stale between opening this list and
    /// choosing from it. The name is the feature's own key (`Wiki::by_name`).
    Wiki(String, String),
    /// **A directory, in the explorer** — `␣e`.
    ///
    /// Not a file with a slash on the end: choosing one does not open
    /// anything, it re-roots this same picker one level down, and that is the
    /// whole difference between browsing and picking. `..` is one of these
    /// too — the row that goes back up.
    ///
    /// The label carries the trailing `/`, because that is what a reader needs
    /// to see before pressing Enter; `path` is the name without it.
    Dir(String),
    /// **A project to carry on in** — `:recent-projects`.
    ///
    /// Not a file: choosing one means leaving this directory for that one.
    /// yumete is one process in one terminal, so it does that by **going
    /// there and starting again** — see `Editor::reopen_request`.
    Project(String),
    /// **A place in a file** — a reference `gr` found: the row
    /// shown (`file:line  text`), the file, the line and the character.
    Place(String, std::path::PathBuf, usize, usize),
    /// **A code action** `空格 a` offered, by its place in the offer, and its
    /// title.
    Action(usize, String),
    /// **A changed file** — `空格 g`: its path from the picker's
    /// root, and what git says of it, when git says anything (a buffer with
    /// unsaved changes in a file git thinks clean has none).
    Changed(String, Option<(char, crate::vcs::Staging)>),
    /// **An encoding to open a file in**: its name as shown, the
    /// file, and the name `encoding::by_name` reads back.
    Encoding(String, std::path::PathBuf, &'static str),
    /// **A version local history kept of this file** — `:history`: the row
    /// shown (time, characters ±, label), the version's file in its shelf,
    /// and the second it was saved.
    Version(String, std::path::PathBuf, i64),
    /// **A state on this session's undo line** — the unsaved block at the
    /// top of `:history`: the row shown (time, characters ±, what it is, the
    /// first line it changed), the state's place on the line, oldest first,
    /// and the buffer's revision when the row was made, so a row from a
    /// line that has moved since is refused rather than followed.
    UndoState(String, usize, u64),
    /// **A commit that changed this file** — the third block of `:history`:
    /// the row shown (time, what it is, the message's first line, the short
    /// hash last) and the commit's hash.
    Commit(String, String),
    /// **A commit of the current branch** — bare `:git-changed`: the row
    /// shown (time, what it is, the names on it, the message's first line,
    /// the short hash last) and the commit with its names.
    Revision(String, Revision),
    /// **A template to put in at the caret** — bare `:template`: its
    /// name, its file, and the mark drawn after a project's own, empty for
    /// the user's. The mark is drawn and never matched.
    Template(String, std::path::PathBuf, String),
}

/// **One commit the revision picker lists**: its hash, its short hash, and
/// the branch and tag names on it, each with whether the commit is where
/// that ref's line left the current branch's rather than its tip.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revision {
    pub hash: String,
    pub short: String,
    pub labels: Vec<(String, bool)>,
}

impl Item {
    /// The text shown in the list, and matched against.
    pub fn label(&self) -> &str {
        match self {
            Item::File(path) | Item::Project(path) | Item::Dir(path) | Item::Changed(path, _) => {
                path
            }
            Item::Buffer(_, name) | Item::Paste(_, name) | Item::Action(_, name) => name,
            Item::Encoding(name, ..) => name,
            Item::Version(row, ..)
            | Item::UndoState(row, ..)
            | Item::Commit(row, _)
            | Item::Revision(row, _) => row,
            Item::Place(label, ..) => label,
            Item::Wiki(name, _) | Item::Template(name, ..) => name,
        }
    }

    /// **Whether a branch or tag name on this row is `query`**, all of it:
    /// such a row is offered before rows that merely hold the text.
    pub fn is_named(&self, query: &str) -> bool {
        match self {
            Item::Revision(_, row) => row.labels.iter().any(|(name, _)| name == query.trim()),
            _ => false,
        }
    }

    /// **What is drawn after the label and never matched.** Empty for
    /// everything but a wiki entry, whose row is 「名字　它說的頭一句…」, and a
    /// project's template, marked as one.
    pub fn blurb(&self) -> &str {
        match self {
            Item::Wiki(_, blurb) | Item::Template(_, _, blurb) => blurb,
            _ => "",
        }
    }
}

/// What a row named by the whole query is worth above any match's own
/// score ([`Item::is_named`]).
const NAMED: i64 = 1 << 40;

/// A relative path as a picker row spells it for comparing: forward
/// slashes, as git writes them, on every system.
pub fn slashed(path: &std::path::Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// An open picker.
#[derive(Debug, Clone)]
pub struct Picker {
    /// What it is picking, for the prompt.
    ///
    /// A `String`, not a `&'static str`: the title is a message like everything
    /// else on the screen, so it arrives already translated.
    pub title: String,
    /// Everything it could offer, in the order it was gathered.
    items: Vec<Item>,
    /// What has been typed to narrow it.
    query: String,
    /// Which of the *matching* items is highlighted.
    selected: usize,
    /// How far into the query the caret is, in characters.
    caret: usize,
    /// **檔名那一列是相對哪個目錄算的**。
    ///
    /// Warning: **不和列表緩衝區共用 `Editor::listing_root` 一個槽。** 那個槽的本
    /// 業是「`檔名:行號:` 這種列表的根」，給 `gf` 用；共用的話開一次 `空格 f` 就把
    /// 它蓋掉，`:check` 出一張單子、中間按一下 `空格 f`，再回去 `gf` 就解到挑選器
    /// 的根底下去了。兩件不相干的事，各存各的。
    pub root: Option<std::path::PathBuf>,
    /// **走檔的時候跳過哪些** —— `A-h` 轉一格。
    ///
    /// `None` 是「這一扇不走磁碟」：緩衝區、百科、粘貼單子、跳轉那幾扇列的是內存
    /// 裏現成的東西，篩子對它們没有意思，`A-h` 在那裏什麼都不做，提示行上也就不
    /// 寫它——没綁的鍵不許寫進提示。只有 `Editor::open_file_picker_in` 那一支填得出它。
    pub sieve: Option<crate::editor::Sieve>,
    /// Whether this is the explorer (`空格 e`), which lists one directory:
    /// `A-h` re-lists that directory instead of walking the project.
    pub browsing: bool,
    /// **Rows a file operation took away**, a file's or a folder's: a walk
    /// still filling brings none of them, nor anything under them, back.
    kept_out: Vec<String>,
    /// **Rows a file operation put in**: a walk still filling does not list
    /// them a second time.
    put_in: Vec<String>,
    /// **What to put near the top before anything is typed**, one number per
    /// item.
    ///
    /// Alphabetical is chapter order, which is the right answer for a book and
    /// the wrong one for 「the file I was in five minutes ago」 — 137 names and
    /// the one being written is somewhere in the middle. So the caller says
    /// what it knows: an open buffer, the file last opened, the one before it.
    /// A **tie-breaker, not an override** — the numbers are small beside a
    /// match's own score, so typing still decides what matches best, and this
    /// decides which of two equally good matches is offered first.
    bonus: Vec<i64>,
    /// **散文檔排在其餘的前面**，一個 `bool` 一條。
    ///
    /// Warning: **這件事不能靠次序做**：走查在旁邊流着進來，次序由磁盤決定——所以它
    /// 是一格明寫出來的平手條件，排在分數後面、收到的次序前面。
    prose: Vec<bool>,
    /// **收不收「跳着配」和「亂序」**。缺省**收**，`空格 f` 那一扇一格没變。
    ///
    /// Warning: **只有 `ye --files` 把它關掉**。那一邊把全部印出來，
    /// 長尾就是噪音；`空格 f` 是一張排過序的單子，只看前十條，長尾不要錢——而跳着
    /// 配（`rlcrd` 找 `release_card.py`）在那裏是真有用的。命令行的 `--files` 更精確，
    /// 進了 TUI 纔五個選項都開。
    ///
    /// 關掉的是兩檔，不是五個：**大小寫、繁簡、拼音照舊**。所以 `ye --files` 比
    /// `ye --grep` 還多一條——後者的大小寫是智能的，這裏一律不分。
    loose: bool,
    /// **Rows drawn as written**, not name first and folders after:
    /// the symbol and diagnostics pickers are columns — kind,
    /// name, container, path — and moving the path's folders would break them.
    pub verbatim: bool,
    /// **The rows stand in the order they were given**: a list that is a
    /// timeline (`:history`) is read downwards, and a `/` in a commit's
    /// message is not a folder to sort by. With a query typed the best match
    /// still comes first, and equal matches keep the given order.
    pub ordered: bool,
    /// **Where the list is ruled into blocks**: a rule after this many rows,
    /// for each number, while nothing is typed ([`Picker::rules_after`]).
    /// Empty, the one rule is the one under the preferred rows.
    pub blocks: Vec<usize>,
    /// **The server is asked again as the query changes** (`空格 S`), as helix's workspace symbol picker does; the answer
    /// replaces the rows ([`Picker::replace_items`]).
    pub live: bool,
    /// **The preview put away** (helix's `C-t`, `toggle_preview`): the
    /// list takes the whole box. Shown or not, a box too narrow for both
    /// draws the list alone.
    pub preview_hidden: bool,
    /// **The commit a changed-files picker counts from**
    /// (`:git-changed <commit>`): a file chosen opens beside what git had
    /// of it there.
    pub since: Option<Since>,
    /// **The rows are the current branch's commits** (bare `:git-changed`):
    /// `Enter` with nothing matching takes the query as a revision.
    pub revisions: bool,
    /// **名單那一列有幾行**——翻一頁翻的就是這個數。
    ///
    /// 這個編輯器没有 viewport（`Editor::page_lines` 那一格同理），所以畫的那一
    /// 支每一幀量一次，告訴核心。上一幀的答案，而窗口的高度上一幀和這一幀一樣。
    rows: usize,
}

/// **What `:git-changed <commit>` compares against**: the commit as typed,
/// the hash of the commit git reads the old texts from (for `main...`, the
/// commit the branch left main at), and the names renamed files had there,
/// new name to old, both from the repository's top.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Since {
    pub commit: String,
    pub base: String,
    pub renamed: Vec<(String, String)>,
}

impl Since {
    /// The name `path` had at the commit.
    pub fn name_then<'a>(&'a self, path: &'a str) -> &'a str {
        self.renamed
            .iter()
            .find(|(now, _)| now == path)
            .map_or(path, |(_, then)| then)
    }
}

/// Where a caret is being asked to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caret {
    Left,
    Right,
    Start,
    End,
    /// helix's prompt's `A-b` and `A-f` (`crate::editor::word_step`).
    PrevWord,
    NextWord,
}

impl Picker {
    /// Open a picker over `items`.
    pub fn new(title: &str, items: Vec<Item>) -> Picker {
        let count = items.len();
        Picker {
            title: title.to_string(),
            items,
            query: String::new(),
            selected: 0,
            caret: 0,
            root: None,
            sieve: None,
            browsing: false,
            kept_out: Vec::new(),
            put_in: Vec::new(),
            bonus: vec![0; count],
            prose: vec![false; count],
            loose: true,
            verbatim: false,
            ordered: false,
            blocks: Vec::new(),
            live: false,
            preview_hidden: false,
            since: None,
            revisions: false,
            // 畫之前先按過鍵的話（`--keys`、測試），一頁就是這個數。
            rows: 10,
        }
    }

    /// 只收連在一起的那一段 —— `ye --files` 開門就撥它。
    pub fn tighten(&mut self) {
        self.loose = false;
        self.selected = 0;
    }

    /// Say what to prefer: one number per item, bigger first.
    ///
    /// Longer or shorter than the items is not a caller mistake worth a panic
    /// — the list is gathered in one place and weighted in another — so it is
    /// padded and truncated to fit.
    #[cfg(test)]
    pub fn prefer(&mut self, bonus: Vec<i64>) {
        self.bonus = bonus;
        self.bonus.resize(self.items.len(), 0);
    }

    /// **再收一批進來** —— 走查在旁邊跑，名單是長出來的。
    ///
    /// 每一條帶着它自己那兩格：加分（最近開過的排前面）和「是不是散文檔」。
    ///
    /// Warning: **高亮停在原處，不跟着名單跳。** 新來的一條可能排得比它高，於是站着不
    /// 動的那一行底下換了人——helix 流式化之後也是這樣。按過 `j` 的人至少知道自己
    /// 按過；一邊收一邊把高亮拖回第一行纔是真的按不住。
    pub fn take_more(&mut self, more: Vec<(Item, i64, bool)>) {
        for (item, bonus, prose) in more {
            if let Item::File(row) | Item::Changed(row, _) = &item {
                let under = |of: &String| {
                    row == of
                        || row
                            .strip_prefix(of.as_str())
                            .is_some_and(|rest| rest.starts_with('/'))
                };
                if self.kept_out.iter().any(under) || self.put_in.contains(row) {
                    continue;
                }
            }
            self.items.push(item);
            self.bonus.push(bonus);
            self.prose.push(prose);
        }
    }

    /// **New rows for the same picker**, the query kept: a server's answer
    /// arriving, or the headings a picker with no server falls back to.
    pub fn replace_items(&mut self, items: Vec<Item>) {
        let count = items.len();
        self.items = items;
        self.bonus = vec![0; count];
        self.prose = vec![false; count];
        self.selected = 0;
    }

    /// **The rows a file operation changed, changed where they stand**: the
    /// rows `gone` answers to are dropped, each row `renamed` gives a new
    /// one for is replaced, and `added` comes last. The query, the sieve,
    /// the reading and a walk still filling are kept, which building the
    /// picker again would lose; the highlight stays on its row, or the row
    /// after a dropped one.
    pub fn amend(
        &mut self,
        gone: impl Fn(&Item) -> bool,
        renamed: impl Fn(&Item) -> Option<Item>,
        added: Option<Item>,
    ) {
        let mut i = 0;
        while i < self.items.len() {
            if gone(&self.items[i]) {
                self.items.remove(i);
                if i < self.bonus.len() {
                    self.bonus.remove(i);
                }
                if i < self.prose.len() {
                    self.prose.remove(i);
                }
                continue;
            }
            if let Some(new) = renamed(&self.items[i]) {
                self.items[i] = new;
            }
            i += 1;
        }
        if let Some(item) = added {
            self.items.push(item);
            self.bonus.push(0);
            self.prose.push(false);
        }
        self.selected = self.selected.min(self.matches().len().saturating_sub(1));
    }

    /// **A row a file operation took away**, with everything under it:
    /// rows of it still to come from a walk are left out.
    pub fn keep_out(&mut self, row: String) {
        self.put_in.retain(|r| *r != row);
        self.kept_out.push(row);
    }

    /// **A row a file operation put in**: the same row still to come from
    /// a walk is not listed again.
    pub fn put_in(&mut self, row: String) {
        self.kept_out.retain(|r| *r != row);
        self.put_in.push(row);
    }

    /// What has been typed so far.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// How many items there are in all.
    pub fn total(&self) -> usize {
        self.items.len()
    }

    /// The items matching the query, best first.
    ///
    /// Recomputed on each call rather than cached: a picker holds a few hundred
    /// paths, and being always right about what is on screen is worth more here
    /// than saving a scan.
    /// Everything it holds, matched or not.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn matches(&self) -> Vec<&Item> {
        // 平手的第二條：散文檔在前（`false` 排前面，所以存的是「不是散文」）。
        let rest = |i: usize| !self.prose.get(i).copied().unwrap_or(false);
        let mut scored: Vec<(i64, bool, usize, &Item)> = match self.query.is_empty() {
            true => self
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| (self.bonus.get(i).copied().unwrap_or(0), rest(i), i, item))
                .collect(),
            false => self
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    matched(item.label(), &self.query, self.loose).map(|(s, _)| {
                        let named = match item.is_named(&self.query) {
                            true => NAMED,
                            false => 0,
                        };
                        (
                            s + named + self.bonus.get(i).copied().unwrap_or(0),
                            rest(i),
                            i,
                            item,
                        )
                    })
                })
                .collect(),
        };
        // Best score first; then prose before the rest; then **the shallower
        // path**, and only then the order they were gathered in.
        //
        // **根目錄在前**。收進來的次序就是完整路徑的字典序
        // （走查那一頭 `sort_by_file_path`），而那把 `misc/置闰法.txt` 排在
        // `template.typ` 前面——只因為 `m` < `t`，而根目錄那幾個檔的名字是漢字、
        // 漢字排在 ASCII 後面。
        //
        // 對着這個編輯器它是對的：稿子躺在根上，`設定/`、`misc/`、`辭典/` 是旁
        // 邊的東西。先按深淺分層，等於先給稿子、再給那些圍着它的。
        //
        // Warning: **代價是同一棵子樹會被層拆開**：`設定/a.md` 和
        // `設定/深/b.md` 不再挨着。同一層裏次序没動（還是路徑序），所以一個目錄
        // 底下的檔照舊連在一起——拆開的只有「目錄裏還有目錄」那一種。
        // Warning: **a trailing slash is not a level**. The explorer
        // writes a directory as `chapters/`, and without the trim every
        // directory counted as one level deeper than every file beside it —
        // so the first screen of `␣e` was all files and the directories were
        // pushed below them, `../` included.
        let deep = |one: &Item| match self.ordered {
            true => 0,
            false => one
                .label()
                .trim_end_matches(['/', '\\'])
                .matches(['/', '\\'])
                .count(),
        };
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then(a.1.cmp(&b.1))
                .then_with(|| deep(a.3).cmp(&deep(b.3)))
                .then(a.2.cmp(&b.2))
        });
        scored.into_iter().map(|(_, _, _, item)| item).collect()
    }

    /// **「最近開過的」排到第幾條為止**，`None` ＝ 不畫那條線。
    ///
    /// 空查詢的時候名單的頭一層是 `bonus`——開着的緩衝、最近開過的檔——而那個數
    /// 看不見，讀者看不出為什麼有幾條排得高。所以在它和其餘之間畫一條虛線：次序不動，只是把看不見的那一刀畫出來。
    ///
    /// 三種情形不畫：**打了字**（那時次序由分數定，最近開過的不再連在一起，一條
    /// 線會說謊）、一條都没開過、以及全都開過（線底下没有東西）。
    ///
    /// Warning: **數的是 `bonus > 0` 有幾個，不是走一遍 `matches()`。** 兩個答案相同
    /// ——`bonus` 遞減是排序的第一層，所以有加分的那些必然連在最前面——而這一支
    /// 每一幀都問，不該再排一次序。
    ///
    /// **A list in blocks** ([`Picker::blocks`]) is ruled between its blocks
    /// the same way, as many rules as it has boundaries: each number is how
    /// many rows stand above that rule, in rising order. A boundary with
    /// nothing above it or nothing below it is not drawn.
    pub fn rules_after(&self) -> Vec<usize> {
        if !self.query.is_empty() {
            return Vec::new();
        }
        let inside = |n: &usize| *n > 0 && *n < self.items.len();
        if !self.blocks.is_empty() {
            let mut rules: Vec<usize> = self.blocks.iter().copied().filter(inside).collect();
            rules.sort_unstable();
            rules.dedup();
            return rules;
        }
        let n = self
            .bonus
            .iter()
            .take(self.items.len())
            .filter(|&&b| b > 0)
            .count();
        Some(n).filter(inside).into_iter().collect()
    }

    /// **Put the highlight on row `at`** of the rows the query leaves, or
    /// the last of them.
    pub fn select_at(&mut self, at: usize) {
        self.selected = at.min(self.matches().len().saturating_sub(1));
    }

    /// **Put the highlight on the first row `is_it` answers to**, among the
    /// rows the query leaves; `false`, and the highlight where it was, when
    /// none does.
    pub fn select(&mut self, is_it: impl Fn(&Item) -> bool) -> bool {
        let found = self.matches().iter().position(|item| is_it(item));
        if let Some(at) = found {
            self.selected = at;
        }
        found.is_some()
    }

    /// **Which characters of `label` the query is standing on**, so the front
    /// end can light them up — the one thing that tells a reader why this name
    /// is on the list at all when the letters are scattered through it.
    ///
    /// Character positions, not bytes: the caller is measuring cells.
    pub fn hits(&self, label: &str) -> Vec<usize> {
        match self.query.is_empty() {
            true => Vec::new(),
            false => matched(label, &self.query, self.loose)
                .map(|(_, at)| at)
                .unwrap_or_default(),
        }
    }

    /// **一頁就是窗口上那一頁**，繞回去（helix 的 `Picker::page_down`）。
    ///
    /// Warning: 不是寫死的十次 [`Self::step`]：`step` 是繞回去的，一張**短過二十條**的
    /// 名單上 `PageDown` 會往回走（十二條的名單站在第六條上按下去，`(5 + 10) % 12 = 3`，
    /// 高亮退到第四條），而一頁二十八行的窗口上「翻一頁」走十步，走的不是一頁。
    ///
    /// helix 的那一支是 `move_by(completion_height)`，數目是**窗口的高度**，而且照
    /// `% len` 繞（它自己的註釋寫着「After the last page comes the first page」）。
    /// 數目由 [`Self::note_rows`] 從畫的那一支來。
    pub fn page(&mut self, down: bool) {
        let count = self.matches().len();
        if count == 0 {
            return;
        }
        let step = self.rows.max(1) % count;
        let at = self.selected();
        self.selected = match down {
            true => (at + step) % count,
            false => (at + count - step) % count,
        };
    }

    /// 告訴它名單那一列畫了幾行。畫的那一支每一幀叫一次。
    pub fn note_rows(&mut self, rows: usize) {
        self.rows = rows.max(1);
    }

    /// 名單那一列有幾行——畫的那一支上一幀量的。
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Which match is highlighted, clamped to what there is.
    pub fn selected(&self) -> usize {
        let count = self.matches().len();
        self.selected.min(count.saturating_sub(1))
    }

    /// The highlighted item, if the query matched anything.
    pub fn chosen(&self) -> Option<Item> {
        let matches = self.matches();
        matches.get(self.selected()).map(|&item| item.clone())
    }

    /// How far into the query the caret is, in characters.
    ///
    /// A query is typed text, and typed text is edited in the middle: this had
    /// `push` and `backspace` and nothing else, so a typo four characters back
    /// meant deleting everything after it.
    pub fn caret(&self) -> usize {
        self.caret.min(self.query.chars().count())
    }

    /// Take everything typed away: the list is whole again, and the
    /// highlight goes back to its top.
    pub fn clear_query(&mut self) {
        self.query.clear();
        self.caret = 0;
        self.selected = 0;
    }

    /// The caret to the end of the query, where a filter being gone on
    /// with is typed.
    pub fn caret_to_end(&mut self) {
        self.caret = self.query.chars().count();
    }

    /// Put back a query that was in force, the caret at its end, the
    /// highlight at the top of the list it leaves.
    pub fn put_back_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.caret = self.query.chars().count();
        self.selected = 0;
    }

    /// Add a character at the caret. The highlight goes back to the top,
    /// because the list under it is a different list.
    pub fn push(&mut self, c: char) {
        let at = self.byte(self.caret());
        self.query.insert(at, c);
        self.caret = self.caret() + 1;
        self.selected = 0;
    }

    /// Remove the character before the caret.
    ///
    /// Warning: **框空着的時候它什麼都不做**：挑選器只有一層，没有層可換，而「退格到頭
    /// 就把窗關掉」是另一回事——打空了接着打纔是人要的。
    pub fn backspace(&mut self) {
        self.selected = 0;
        let caret = self.caret();
        if caret == 0 {
            return;
        }
        let (from, to) = (self.byte(caret - 1), self.byte(caret));
        self.query.replace_range(from..to, "");
        self.caret = caret - 1;
    }

    /// Remove the character *under* the caret; the caret stays where it is.
    ///
    /// Warning: **末尾那一格上刪的是它前面那一個**——同搜索面板的 `Search::delete_here`。
    /// `d` 不許什麼都不發生：框裏的光標走得到文字後面那一格，而按的人想刪的是看得見
    /// 的最後那個字。
    pub fn delete(&mut self) {
        let last = self.query.chars().count();
        let caret = match self.caret() >= last {
            true => match last.checked_sub(1) {
                Some(back) => back,
                None => return,
            },
            false => self.caret(),
        };
        let (from, to) = (self.byte(caret), self.byte(caret + 1));
        self.query.replace_range(from..to, "");
        self.caret = self.caret.min(self.query.chars().count());
        self.selected = 0;
    }

    /// Move the caret: `Left`, `Right`, `Home`/`C-a`, `End`/`C-e`, `A-b`, `A-f`.
    pub fn move_caret(&mut self, to: Caret) {
        let len = self.query.chars().count();
        self.caret = match to {
            Caret::Left => self.caret().saturating_sub(1),
            Caret::Right => (self.caret() + 1).min(len),
            Caret::Start => 0,
            Caret::End => len,
            Caret::PrevWord => crate::editor::word_step(&self.query, self.caret(), false),
            Caret::NextWord => crate::editor::word_step(&self.query, self.caret(), true),
        };
    }

    /// Everything from the caret back to the start, gone (`C-u`).
    pub fn clear_before_caret(&mut self) {
        let at = self.byte(self.caret());
        self.query = self.query[at..].to_string();
        self.caret = 0;
        self.selected = 0;
    }

    /// Everything from the caret to the end, gone (`C-k`).
    pub fn clear_after_caret(&mut self) {
        let at = self.byte(self.caret());
        self.query.truncate(at);
        self.selected = 0;
    }

    /// The word before the caret and the spaces after it, gone (`C-w`), as
    /// on the `:` line.
    pub fn delete_word_before_caret(&mut self) {
        let caret = self.caret();
        let head: String = self.query.chars().take(caret).collect();
        let cut = crate::editor::word_cut(&head);
        let (from, to) = (self.byte(cut), self.byte(caret));
        self.query.replace_range(from..to, "");
        self.caret = cut;
        self.selected = 0;
    }

    /// The word after the caret and the separators after it, gone (`A-d`),
    /// as on the `:` line.
    pub fn delete_word_after_caret(&mut self) {
        let caret = self.caret();
        let to = crate::editor::word_step(&self.query, caret, true);
        let (from, to) = (self.byte(caret), self.byte(to));
        self.query.replace_range(from..to, "");
        self.selected = 0;
    }

    /// The highlight to the first match, or the last.
    pub fn go_to_end(&mut self, last: bool) {
        self.selected = match last {
            true => self.matches().len().saturating_sub(1),
            false => 0,
        };
    }

    /// Where the `at`-th character begins, in bytes.
    fn byte(&self, at: usize) -> usize {
        self.query
            .char_indices()
            .nth(at)
            .map(|(i, _)| i)
            .unwrap_or(self.query.len())
    }

    /// Move the highlight `steps` entries and stop at the first and the
    /// last: what the wheel does, where a turn too many must not throw the
    /// reader round to the other end.
    pub fn step_and_stop(&mut self, down: bool, steps: usize) {
        let count = self.matches().len();
        if count == 0 {
            return;
        }
        let at = self.selected();
        self.selected = match down {
            true => at.saturating_add(steps).min(count - 1),
            false => at.saturating_sub(steps),
        };
    }

    /// Move the highlight, wrapping at both ends.
    pub fn step(&mut self, down: bool) {
        let count = self.matches().len();
        if count == 0 {
            return;
        }
        let at = self.selected();
        self.selected = if down {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        };
    }
}

/// **How well `label` matches `query`, and where** — `None` when it does not.
///
/// A subsequence match: every character of the query must appear in the label,
/// in order. What the score rewards is what a reader's eye rewards, and what
/// every fuzzy finder from fzf onwards rewards too:
///
/// - letters found **next to each other** rather than scattered,
/// - letters at the **start of a path segment** or a word,
/// - letters in the **file's own name** rather than in the folders above it —
///   `ch63` typed at a novel means the chapter, not the folder it sits in,
/// - a **short** label over a long one holding the same letters.
///
/// Warning: **Two passes, and the second is backwards.** A single greedy pass takes
/// the *first* place each character fits, which for `ch6` in
/// `chapters/ch6.md` marks the `ch` of 「chapters」 and then the `6` far
/// away — a scatter, scored as one, and lit up in the wrong place. So the
/// forward pass only finds **where a match can end**, and a backward pass from
/// there takes the last place each character fits, which is the tightest match
/// ending at that point. fzf's v1 algorithm does the same thing for the same
/// reason.
fn matched(label: &str, query: &str, loose: bool) -> Option<(i64, Vec<usize>)> {
    // **原樣收着，大小寫交給 [`crate::nearby::alike`] 折**。
    //
    // Warning: **這裏不自己先折一遍**：那樣只能取 `to_lowercase()` 的第一個字
    // （İ 折出來是兩個），不然交回去拿來高亮的下標會點亮錯的格子。共用那一支比的
    // 是**兩個字**、不改下標，所以不必將就。
    let haystack: Vec<char> = label.chars().collect();
    let needle: Vec<char> = query.chars().collect();
    if needle.is_empty() {
        return Some((0, Vec::new()));
    }
    // **In order first, and if that fails, the same letters in any order**.
    // 改變順序很常見——a red apple 和 a apple red 相近程度很高——所以一個顛倒的
    // 查詢排在後面，不是**整條被篩掉、根本不出現**。
    //
    // Warning: **兩檔之間差着 [`IN_ORDER`] 分**，所以順序對的永遠在上面，顛倒的墊在
    // 底下——放寬不會把本來就對的那一批攪亂。門檻没有：詞條、檔名這些單子本來就
    // 不長，寧可多列。
    // **簡繁異體照樣算同一個字**：中文搜索的繁簡與拼音匹配，在挑選器、緩衝區、詞條
    // 窗口裏一樣有效。和高級搜索那一扇用的是同一張表。
    //
    // Warning: **放寬的是查詢那一邊，不是名字那一邊**，而這個方向就是那張表值錢的地方：
    // `class(发) = 发發髮`，所以打「头发」找得到「頭髮」；`class(發) = 發发`，所以
    // 打「發」不會誤中「髮」（見 [`crate::glyphs`]）。反過來折就把這個性質毀了。

    // **跨多遠算一處命中** —— 和搜索面板那一扇同一條規矩（`nearby::window`）。
    // 不限的話，`release` 七個字母散在 `crates/yumete-core/src/lib.rs` 裏也算配上，
    // `ye --files release` 在本倉吐四兆。面板限它的理由寫在 `nearby` 的檔頭上——「差不多是這幾個字」
    // 說的是**一個詞組**，不是一行；一條路徑也不是一個詞組。
    let reach = Some(crate::nearby::window(needle.len()));
    // 大小寫折、繁簡折——兩條都是 `alike` 的事，面板問的是同一支。
    let (fold_case, glyphs) = (true, true);
    // **字面找不着，就問它念作什麽**。`shuzhai` 找得到「書齋」。
    //
    // Warning: **只認全拼，和高級搜索一條規矩**：不一下子提供太多東西，直到真有人要。
    // 所以 `sz` 不中。
    //
    // Warning: **排在字面之後**：查詢全是字母的時候，`md` 既是一個後綴也是一串讀音，而
    // 讀者打 `md` 十有八九在找 `.md`。字面接得住就不必問讀音。
    //
    // 兩檔共用它：讀音配上的那一段本來就是連着的，所以收緊也不影響。
    let said_instead = || -> Option<(Vec<usize>, bool)> {
        let said = crate::pinyin::atoms(query)?;
        let (from, to) = *crate::pinyin::spans_of(label, &said, true).first()?;
        Some(((from..to).collect(), true))
    };
    let (positions, in_order) = match loose {
        true => match crate::nearby::one(&haystack, &needle, 0, reach, fold_case, glyphs) {
            Some(found) => (found, true),
            None => match anyhow(&haystack, &needle, reach, fold_case, glyphs) {
                Some(found) => (found, false),
                None => said_instead()?,
            },
        },
        // **收緊：只收連在一起的那一段。** 跳着配和亂序兩檔都不走。
        false => match run_of(&haystack, &needle, fold_case, glyphs) {
            Some(found) => (found, true),
            None => said_instead()?,
        },
    };
    // Where the name itself begins: everything before the last separator is
    // the folders, which are not what was typed at.
    let name_at = haystack
        .iter()
        .rposition(|&c| c == '/' || c == '\\')
        .map_or(0, |i| i + 1);
    let mut score = 0i64;
    for (n, &pos) in positions.iter().enumerate() {
        score += 1;
        if n > 0 && positions[n - 1] + 1 == pos {
            // Adjacent to the last match: the query is a run, not a scatter.
            score += 8;
        }
        let starts_segment = pos == 0
            || matches!(
                haystack[pos - 1],
                '/' | '\\' | '_' | '-' | '.' | ' ' | '\u{3000}'
            );
        if starts_segment {
            score += 4;
        }
        if pos >= name_at {
            score += 2;
        }
    }
    // A short label containing the query is a better answer than a long one.
    let score = score * 100 - haystack.len() as i64;
    Some((score + if in_order { IN_ORDER } else { 0 }, positions))
}

/// How much better an in-order match is than the same letters jumbled.
///
/// Bigger than any score a single label can earn: the longest name worth
/// matching is a few dozen characters, each worth at most 15 before the ×100,
/// so a few tens of thousands covers it with room to spare. The point is that
/// the two kinds never interleave — 「順序對的」 is a category, not a nudge.
const IN_ORDER: i64 = 1_000_000;

/// **連在一起的那一段**，從左往右第一處 —— 收緊那一檔。
///
/// 和 [`crate::nearby::one`] 的分別就是「跳不跳」：這一支要求每一個字緊挨着上一個。
/// 折疊規矩還是 [`crate::nearby::alike`]，所以簡繁與大小寫照舊不分。
fn run_of(haystack: &[char], needle: &[char], fold_case: bool, glyphs: bool) -> Option<Vec<usize>> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .find(|&at| {
            needle
                .iter()
                .enumerate()
                .all(|(k, &want)| crate::nearby::alike(want, haystack[at + k], fold_case, glyphs))
        })
        .map(|at| (at..at + needle.len()).collect())
}

/// **Every needle character is in there somewhere, order be damned** — 朱浩宇
/// finding 朱宇浩.
///
/// One haystack character per needle character (so 「朱朱」 needs two 朱), each
/// taken as early as it can be. The positions come back **sorted**, because
/// they are about to be drawn: a highlight has to run left to right whatever
/// order the query was typed in.
fn anyhow(
    haystack: &[char],
    needle: &[char],
    reach: Option<usize>,
    fold_case: bool,
    glyphs: bool,
) -> Option<Vec<usize>> {
    let same = |query: char, text: char| crate::nearby::alike(query, text, fold_case, glyphs);
    let mut taken = vec![false; haystack.len()];
    let mut positions = Vec::with_capacity(needle.len());
    for &want in needle {
        let found = (0..haystack.len()).find(|&i| !taken[i] && same(want, haystack[i]))?;
        taken[found] = true;
        positions.push(found);
    }
    positions.sort_unstable();
    // Warning: **這一檔也要限窗**。順序那一檔限了而它没限，放水的就
    // 全走它這一條——而它本來就是最鬆的一檔。
    let (first, last) = (positions[0], positions[positions.len() - 1]);
    reach
        .is_none_or(|reach| last - first < reach)
        .then_some(positions)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_walk_brings_back_nothing_a_file_operation_took_away() {
        let mut picker = Picker::new("files", vec![Item::File("b.txt".into())]);
        picker.keep_out("a.txt".into());
        picker.keep_out("old".into());
        picker.put_in("c.txt".into());
        let row = |name: &str| (Item::File(name.into()), 0, false);
        picker.take_more(vec![
            row("a.txt"),
            row("c.txt"),
            row("d.txt"),
            row("old/x.md"),
            row("older.md"),
        ]);
        let names: Vec<&str> = picker.items.iter().map(Item::label).collect();
        assert_eq!(names, vec!["b.txt", "d.txt", "older.md"]);
    }

    use super::*;

    fn files(paths: &[&str]) -> Picker {
        Picker::new(
            "檔案",
            paths.iter().map(|p| Item::File(p.to_string())).collect(),
        )
    }

    #[test]
    fn an_empty_query_offers_everything_in_order() {
        let picker = files(&["ch01.md", "ch02.md"]);
        assert_eq!(picker.matches().len(), 2);
        assert_eq!(picker.chosen(), Some(Item::File("ch01.md".to_string())));
    }

    /// **最近開過的和其餘之間那條虛線，畫在第幾條之後**。
    #[test]
    fn the_rule_sits_under_the_files_that_were_opened_lately() {
        let mut picker = files(&["ch01.md", "ch02.md", "ch03.md", "ch04.md"]);
        assert_eq!(
            picker.rules_after(),
            Vec::<usize>::new(),
            "一條都没開過就不畫"
        );

        // 兩條有加分：它們排在最前，線畫在第二條之後。
        picker.prefer(vec![0, 300, 0, 280]);
        assert_eq!(picker.rules_after(), vec![2]);
        let shown: Vec<String> = picker
            .matches()
            .iter()
            .map(|one| one.label().to_string())
            .collect();
        assert_eq!(
            shown[..2],
            ["ch02.md", "ch04.md"],
            "有加分的連在最前：{shown:?}"
        );

        // **打了字就不畫**：那時次序由分數定，最近開過的不再連在一起，一條線會說謊。
        picker.push('c');
        assert_eq!(picker.rules_after(), Vec::<usize>::new(), "打了字就收");
        picker.backspace();
        assert_eq!(picker.rules_after(), vec![2], "退回空的又回來");

        // 全都開過：線底下没有東西，不畫。
        picker.prefer(vec![300, 290, 280, 270]);
        assert_eq!(
            picker.rules_after(),
            Vec::<usize>::new(),
            "全都在線上面就不畫"
        );
    }

    /// **根目錄的檔排在子目錄前面**。
    ///
    /// 收進來的次序是完整路徑的字典序，而那把 `misc/置闰法.txt` 排在
    /// `template.typ` 前面——`m` < `t`，而根上那幾個檔的名字是漢字。
    #[test]
    fn what_sits_at_the_root_comes_before_what_sits_in_a_folder() {
        let picker = files(&[
            "misc/置闰法.txt",
            "template.typ",
            "初雪紀行.txt",
            "設定/人物.md",
            "設定/深/再深.md",
        ]);
        let shown: Vec<String> = picker
            .matches()
            .iter()
            .map(|one| one.label().to_string())
            .collect();
        assert_eq!(
            shown,
            [
                "template.typ",
                "初雪紀行.txt",
                "misc/置闰法.txt",
                "設定/人物.md",
                "設定/深/再深.md",
            ],
            "先按深淺，同一層裏照舊是路徑序"
        );
    }

    #[test]
    fn a_run_of_letters_beats_a_scatter() {
        let mut picker = files(&["卷二/ch63.md", "chapters/six/three.md"]);
        for c in "ch63".chars() {
            picker.push(c);
        }
        assert_eq!(
            picker.chosen(),
            Some(Item::File("卷二/ch63.md".to_string())),
            "the run should win"
        );
    }

    /// **簡繁異體在這扇窗裏也算同一個字**，和高級搜索一樣。
    #[test]
    fn the_two_ways_of_writing_a_character_find_one_file() {
        let mut picker = files(&["卷一/岳陽樓記.md", "卷二/別的.md"]);
        for c in "岳阳楼记".chars() {
            picker.push(c);
        }
        assert_eq!(
            picker.chosen(),
            Some(Item::File("卷一/岳陽樓記.md".to_string()))
        );

        // Warning: **放寬的是查詢那一邊**：`发` 含混，兩邊都中；`發` 說得清，不碰「髮」。
        let mut picker = files(&["頭髮.md", "發現.md"]);
        picker.push('發');
        assert_eq!(picker.matches().len(), 1, "「發」不該誤中「髮」");
        assert_eq!(picker.chosen(), Some(Item::File("發現.md".to_string())));
    }

    /// **拼音也找得到**（同日）。Warning: **只認全拼**，和高級搜索一條規矩。
    #[test]
    fn the_letters_a_name_is_read_as_find_it_too() {
        let mut picker = files(&["卷一/洞庭湖.md", "notes.md"]);
        for c in "dongtinghu".chars() {
            picker.push(c);
        }
        assert_eq!(
            picker.chosen(),
            Some(Item::File("卷一/洞庭湖.md".to_string()))
        );
        assert_eq!(picker.matches().len(), 1);

        // 首字母那一路不算，同高級搜索。
        let mut picker = files(&["卷一/洞庭湖.md"]);
        for c in "dth".chars() {
            picker.push(c);
        }
        assert!(picker.matches().is_empty(), "只認全拼，`dth` 不算");

        // Warning: **字面先來**：`md` 是一串讀音，可讀者打它十有八九在找 `.md`。
        let mut picker = files(&["notes.md", "馬達.txt"]);
        for c in "md".chars() {
            picker.push(c);
        }
        assert_eq!(picker.chosen(), Some(Item::File("notes.md".to_string())));
    }

    #[test]
    fn a_query_that_is_not_a_subsequence_matches_nothing() {
        let mut picker = files(&["ch01.md"]);
        for c in "zz".chars() {
            picker.push(c);
        }
        assert!(picker.matches().is_empty());
        assert_eq!(picker.chosen(), None);
    }

    #[test]
    fn the_highlight_wraps_and_survives_a_narrowing_query() {
        let mut picker = files(&["a.md", "b.md", "c.md"]);
        picker.step(true);
        assert_eq!(picker.selected(), 1);
        picker.step(false);
        picker.step(false);
        assert_eq!(picker.selected(), 2, "wraps at the top");

        // Typing narrows the list, and the highlight goes back to its head —
        // the item that was under it is not the item that is there now.
        picker.push('a');
        assert_eq!(picker.selected(), 0);
        assert_eq!(picker.chosen(), Some(Item::File("a.md".to_string())));
    }

    #[test]
    fn the_name_beats_the_folder_it_is_in() {
        // 「ch63」 typed at a novel means the chapter, not the folder the
        // chapters are in.
        let mut picker = files(&["ch63/notes.md", "卷二/ch63.md"]);
        for c in "ch63".chars() {
            picker.push(c);
        }
        assert_eq!(
            picker.chosen(),
            Some(Item::File("卷二/ch63.md".to_string()))
        );
    }

    #[test]
    fn the_hits_are_the_tightest_match_not_the_first_one() {
        // A single greedy pass marks the `ch` of 「chapters」 and then the `6`
        // eleven characters later — a scatter, and lit up in the wrong place.
        let mut picker = files(&["chapters/ch6.md"]);
        for c in "ch6".chars() {
            picker.push(c);
        }
        assert_eq!(picker.hits("chapters/ch6.md"), vec![9, 10, 11]);
        // Nothing is lit up before anything is typed.
        let quiet = files(&["chapters/ch6.md"]);
        assert!(quiet.hits("chapters/ch6.md").is_empty());
    }

    #[test]
    fn what_was_preferred_comes_first_until_something_is_typed() {
        let mut picker = files(&["a.md", "b.md", "c.md"]);
        picker.prefer(vec![0, 400, 0]);
        assert_eq!(picker.chosen(), Some(Item::File("b.md".to_string())));
        // …and it is a tie-breaker: typing decides, and `a` does not match
        // 「b.md」 at all.
        picker.push('a');
        assert_eq!(picker.chosen(), Some(Item::File("a.md".to_string())));
    }

    #[test]
    fn a_preference_shorter_than_the_list_is_padded_not_a_panic() {
        let mut picker = files(&["a.md", "b.md", "c.md"]);
        picker.prefer(vec![7]);
        assert_eq!(picker.matches().len(), 3);
        assert_eq!(picker.chosen(), Some(Item::File("a.md".to_string())));
    }

    /// **框空着的時候退格什麼都不做**。
    ///
    /// 挑選器只有一層，没有層可換，而「退格到頭就關窗」是另一回事。
    #[test]
    fn backspacing_an_empty_query_does_nothing_at_all() {
        let mut picker = files(&["a.md"]);
        picker.push('a');
        picker.backspace();
        assert_eq!(picker.query(), "");
        assert_eq!(picker.caret(), 0);
        picker.backspace();
        assert_eq!(picker.query(), "", "空着再退一下，還是空的");
        assert_eq!(picker.caret(), 0);
    }

    #[test]
    fn cjk_paths_match_by_their_own_characters() {
        let mut picker = files(&["卷一/初雪.md", "卷二/驚蟄.md"]);
        picker.push('驚');
        assert_eq!(
            picker.chosen(),
            Some(Item::File("卷二/驚蟄.md".to_string()))
        );
    }

    /// **順序反了也找得到，而順序對的排在前面**。
    ///
    /// a red apple 和 a apple red 相近程度很高，所以顛倒的查詢排在後面，不是**整條
    /// 篩掉**。
    #[test]
    fn letters_out_of_order_still_match_and_rank_below_the_ones_in_order() {
        let mut picker = files(&["朱宇浩.md"]);
        for c in "朱浩宇".chars() {
            picker.push(c);
        }
        assert_eq!(picker.matches().len(), 1, "顛倒的名字也找得到");

        // 兩條都有這幾個字，只有一條的次序對——對的那條在上面。
        let mut picker = files(&["朱宇浩.md", "朱浩宇.md"]);
        for c in "朱浩宇".chars() {
            picker.push(c);
        }
        let order: Vec<&str> = picker.matches().iter().map(|i| i.label()).collect();
        assert_eq!(order, ["朱浩宇.md", "朱宇浩.md"], "順序對的先出");

        // Warning: **缺一個字就不算**——放寬的是次序，不是「有幾個算幾個」。
        let mut picker = files(&["朱宇浩.md"]);
        for c in "朱浩甲".chars() {
            picker.push(c);
        }
        // Warning: `total()` 是「一共幾條」，不是「配上幾條」——問的是 `matches()`。
        assert_eq!(picker.matches().len(), 0, "甲 不在裏面");
    }

    /// 詞條那一行後半截只畫不比：打「冬天」找的是**叫**冬天的那一條。
    /// **管道那一邊收緊：跳着配和亂序都不收**。
    ///
    /// 命令行的 `--files` 更精確，進了 TUI 纔五個選項都開。`空格 f` 是一張排過序的單子，只看前十條，長尾不要錢；
    /// `ye --files` 把全部印出來，長尾就是噪音。
    ///
    /// 量出來的（本倉）：`ye --files lib` 從 13 行剩 **5 行**——正好那五個 `lib.rs`，
    /// 而 `build.rs`/`table.rs`/`labels.rs` 那幾條（`l`…`i`…`b` 跳着湊的）没了。
    /// 同一個查詢在 `空格 f` 裏仍是 13 條。
    #[test]
    fn the_pipe_takes_a_name_literally() {
        // 跳着配：鬆的收，緊的不收。
        assert!(matched("scripts/release_card.py", "rlcrd", true).is_some());
        assert!(matched("scripts/release_card.py", "rlcrd", false).is_none());
        // 亂序同理。
        assert!(matched("scripts/release_card.py", "saeler", true).is_some());
        assert!(matched("scripts/release_card.py", "saeler", false).is_none());
        // `l`…`i`…`b` 跳着湊出來的那一族，緊的一條都不收。
        assert!(matched("crates/yumete/build.rs", "lib", true).is_some());
        assert!(matched("crates/yumete/build.rs", "lib", false).is_none());
        // 連在一起的照舊中。
        assert!(matched("crates/yumete-core/src/lib.rs", "lib", false).is_some());

        // Warning: **關掉的是兩檔，不是五個。** 大小寫、繁簡、拼音在緊的這一檔裏
        // 一格没動——讀音配上的那一段本來就是連着的。
        assert!(
            matched("README.md", "readme", false).is_some(),
            "大小寫不分"
        );
        assert!(matched("雜記/書齋夜話.md", "书斋", false).is_some(), "繁簡");
        assert!(
            matched("朱宇浩的手稿.md", "zhuyuhao", false).is_some(),
            "拼音"
        );
        assert!(
            matched("卷01/第120章.md", "di120", false).is_some(),
            "字母與漢字混寫"
        );
    }

    /// **一處命中跨不過那個窗口** —— 和搜索面板同一條規矩。
    ///
    /// 不限的話，子序列跨多遠都算配上，`release` 七個字母散在
    /// `crates/yumete-core/src/lib.rs` 裏也中。路徑長、重複字母多，結果是幾乎
    /// 什麽都中——`ye --files release` 在本倉吐**四兆**的噪音。
    ///
    /// 面板也限（`nearby::window` ＝ 查詢長度×2＋4），理由寫在 `nearby` 的檔頭
    /// 上：「差不多是這幾個字」說的是**一個詞組**，不是一行。一條路徑也不是一個
    /// 詞組，所以同一條規矩在這裏一樣對。
    #[test]
    fn a_match_cannot_reach_across_a_whole_path() {
        // 七個字母，窗口 18 個字；這條路徑 29 個字，散着夠不着。
        assert!(matched("crates/yumete-core/src/lib.rs", "release", true).is_none());
        // 同樣七個字母，連在一起的那一條照舊中。
        assert!(matched("scripts/release_card.py", "release", true).is_some());
        // 跳着配没有被取消，只是不許跳得太遠：`rlcrd` 在 `release_card` 裏跨 11 個
        // 字，窗口是 14。
        assert!(matched("scripts/release_card.py", "rlcrd", true).is_some());
        // 亂序那一檔也限窗——它本來就是最鬆的一檔，不限就全走它那一條。
        assert!(matched("crates/yumete-core/src/lib.rs", "esaeler", true).is_none());
        assert!(
            matched("scripts/release_card.py", "saeler", true).is_some(),
            "亂序、可是挨着"
        );

        // Warning: **中文那幾路一格都没動**，窗口是按字算的，而它們本來就是連着的。
        assert!(
            matched("朱宇浩的手稿.md", "zhuyuhao", true).is_some(),
            "拼音"
        );
        assert!(
            matched("雜記/書齋夜話.md", "shuzhai", true).is_some(),
            "拼音，跨目錄"
        );
        assert!(matched("雜記/書齋夜話.md", "书斋", true).is_some(), "繁簡");
        assert!(
            matched("卷01/第120章.md", "di120", true).is_some(),
            "字母與漢字混寫"
        );
        assert!(
            matched("卷01/第120章.md", "juan01/di120", true).is_some(),
            "混寫，跨目錄"
        );
    }

    #[test]
    fn a_wiki_blurb_is_drawn_and_never_matched() {
        let mut picker = Picker::new(
            "詞條",
            vec![
                Item::Wiki("阿寧".into(), "女主角，冬天住在石階盡頭".into()),
                Item::Wiki("冬天".into(), "一年裏最冷的那一段".into()),
            ],
        );
        for c in "冬天".chars() {
            picker.push(c);
        }
        let order: Vec<&str> = picker.matches().iter().map(|i| i.label()).collect();
        assert_eq!(order, ["冬天"], "阿寧 的正文裏有「冬天」，可它不叫冬天");
    }

    /// **翻一頁翻的是窗口上那一頁**。
    ///
    /// 寫死十次 `step` 的話，`step` 繞回去，短過二十條的名單上 `PageDown` 往回走：
    /// 十二條，站在第六條上按下去，`(5 + 10) % 12 = 3`。數目是窗口的高度，一頁裝得
    /// 下整張名單的時候「翻一頁」就是繞回原地，而不是退四條。
    #[test]
    fn a_page_is_the_window_not_ten_steps() {
        let names: Vec<String> = (1..=12).map(|n| format!("ch{n:02}.md")).collect();
        let mut picker = files(&names.iter().map(String::as_str).collect::<Vec<_>>());
        picker.note_rows(28);
        for _ in 0..5 {
            picker.step(true);
        }
        assert_eq!(picker.selected(), 5, "站在第六條上");
        // 二十八行的窗口裝得下十二條：`28 % 12 = 4`，往下翻一頁落在第十條。
        // 寫死的十在這裏會算出 `(5 + 10) % 12 = 3`，高亮**往回**跳。
        picker.page(true);
        assert_eq!(picker.selected(), 9);
        picker.page(false);
        assert_eq!(picker.selected(), 5, "翻回來就是原地");
    }

    /// 繞回去是 helix 的 `move_by`（「After the last page comes the first
    /// page」），`j`/`k` 和 `PageUp`/`PageDown` 同一條規矩。
    #[test]
    fn paging_wraps_like_the_arrows_do() {
        let names: Vec<String> = (1..=40).map(|n| format!("ch{n:02}.md")).collect();
        let mut picker = files(&names.iter().map(String::as_str).collect::<Vec<_>>());
        picker.note_rows(15);
        picker.page(true);
        assert_eq!(picker.selected(), 15);
        picker.step(false);
        assert_eq!(picker.selected(), 14);
        picker.page(false);
        assert_eq!(picker.selected(), 39, "頂上再往上，繞到底");
        picker.step(true);
        assert_eq!(picker.selected(), 0, "`j` 照舊繞回去");
    }

    /// 窗口還没量過（`--keys`、測試裏按鍵在畫之前）就是十。
    #[test]
    fn a_page_before_the_first_frame_is_ten() {
        let names: Vec<String> = (1..=40).map(|n| format!("ch{n:02}.md")).collect();
        let mut picker = files(&names.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(picker.rows(), 10);
        picker.page(true);
        assert_eq!(picker.selected(), 10);
    }

    /// A list in blocks: the rows stand as given whatever their text, a rule
    /// at each boundary that has rows on both sides, none while a query is
    /// typed, and the highlight can be put on a row by what it is.
    #[test]
    fn a_list_in_blocks_keeps_its_order_and_rules_its_boundaries() {
        let rows = ["b/deep/first", "a second", "c/third", "fourth"];
        let items = rows
            .iter()
            .map(|r| Item::Commit(r.to_string(), r.to_string()))
            .collect();
        let mut picker = Picker::new("t", items);
        picker.verbatim = true;
        picker.ordered = true;
        picker.blocks = vec![0, 1, 3, 4];
        let shown: Vec<&str> = picker.matches().iter().map(|i| i.label()).collect();
        assert_eq!(shown, rows, "a slash is no folder to sort by");
        assert_eq!(
            picker.rules_after(),
            vec![1, 3],
            "an empty first block and an empty last one have no rule"
        );
        assert!(picker.select(|item| item.label() == "c/third"));
        assert_eq!(picker.selected(), 2);
        assert!(!picker.select(|item| item.label() == "nowhere"));
        assert_eq!(
            picker.selected(),
            2,
            "the highlight stays when nothing answers"
        );
        picker.push('f');
        assert!(picker.rules_after().is_empty());
    }
}
