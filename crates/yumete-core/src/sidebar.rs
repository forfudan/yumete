//! The file sidebar — Feature #94.
//!
//! A different tool from the picker, for a different question. `Space f` answers
//! "take me to the file I am thinking of"; this answers "show me the shape of
//! the book". For a novel of a hundred chapters filed under 卷一 and 卷二, the
//! tree *is* the table of contents, and a writer wants to see it while writing
//! rather than summon it and have it go away again.
//!
//! It costs columns, which in a terminal is the one thing there is never enough
//! of — and set vertically it costs them by threes, because that is what a 縱 is
//! wide. So it is off by default, its width is the slot's business (see
//! [`Width`]), and opening it is one
//! keystroke.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Which side of the page a panel is docked on — Feature #293.
///
/// The page has **two slots**, and which panel lands in which is not a fact
/// about the panel: it is a setting, and until there is one every panel goes
/// left, which is where the only panel there has ever been already is. So this
/// is a slot address and nothing more — no view, no key and no drawing may ask
/// "am I the left one" and behave differently for the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Side {
    /// Columns off the left of the page.
    #[default]
    Left,
    /// Columns off the right of it.
    Right,
}

impl Side {
    /// Both slots, in screen order — what the front end draws and what a
    /// question about "any panel" walks.
    pub const BOTH: [Side; 2] = [Side::Left, Side::Right];

    /// The other slot.
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// **What is in a slot right now** — one panel, never two: 没有臨時面板，只有左右邊欄。
///
/// 模型一句話：**邊欄是容器，面板是內容。** 容器只由人開由人關，空了就空
/// 着；內容一次一個。
///
/// **「信息」——光標底下這個東西是什麽**（#426）。
///
/// 六種內容，**一個槽**：永遠只有一種信息即時顯示，其他的都要手動觸發。右側欄就是
/// 固定的浮窗——對這幾類信息，它開着，浮窗就不用開了。
///
/// Warning: **這不是五扇面板。** 做成幾扇面板的話，「畫在哪」和「擺哪一種」各存兩份，
/// 同一族的 bug 都出在那上面（§5.44）。內容是一個 `Info`，容器是「那一格開着嗎」，
/// 兩個都問出來，不存。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Info {
    /// **字符信息**（`空格 n`／`空格 N`，`:character-info`）：碼位、名稱、
    /// UTF-8 字節、區塊，漢字另有拆分與編碼（#215）。
    Dictionary,
    /// 詞條（#287）。
    Wiki,
    /// 這一行的字段（#296）。叫「記錄」：比「表格」更說得出這一行的內容，
    /// 「數據」又太寬。
    Record,
    /// 語言服務器說這個名字是什麽（#53 ③）。
    Docs,
    /// 語言服務器說這一行哪兒不對。
    Problems,
    /// **這一段改動，`HEAD` 那一份原來寫的是什麼**（`空格 x`/`X`）。
    ///
    /// helix 沒有這一格（它只有 `]g`/`[g` 跳塊和 `空格 g` 那張改過的檔單子），
    /// vim 要靠插件；gitsigns／gitgutter／signify 三家的形狀一樣，這裏照它們做。
    Change,
}

impl Info {
    /// 六種，`PageUp`/`PageDown` 按這個次序翻。
    ///
    /// 次序是**由近及遠**：字典百科講的是眼前這個詞，記錄講這一行，文檔診斷是
    /// 服務器從整份稿子裏看出來的。
    pub const ALL: [Info; 6] = [
        Info::Dictionary,
        Info::Wiki,
        Info::Record,
        Info::Docs,
        Info::Problems,
        Info::Change,
    ];

    /// 每一種的名字，當標題用。
    pub fn tag(self) -> &'static str {
        match self {
            Info::Dictionary => "label.panel.dictionary",
            Info::Wiki => "label.panel.wiki",
            Info::Record => "label.panel.record",
            Info::Docs => "label.panel.docs",
            Info::Problems => "label.panel.problems",
            Info::Change => "label.panel.change",
        }
    }

    /// `:info <名>` 認的那個詞。
    pub fn key(self) -> &'static str {
        match self {
            Info::Dictionary => "character",
            Info::Wiki => "wiki",
            Info::Record => "record",
            Info::Docs => "docs",
            Info::Problems => "diagnostics",
            Info::Change => "change",
        }
    }

    /// 讀那個詞回來。`dictionary` is the character info's other spelling:
    /// the panel answers for every character, so the name it shows is
    /// `character`, and the older word still reaches it.
    pub fn parse(word: &str) -> Option<Info> {
        let word = word.trim().to_ascii_lowercase();
        if word == "dictionary" {
            return Some(Info::Dictionary);
        }
        Info::ALL.into_iter().find(|one| one.key() == word)
    }
}

/// **Every panel a slot can hold** — Feature #293.
///
/// One name per thing that can be put in a slot, and the only question it
/// answers is *which side is it on*. Every one of them is also a [`View`]
/// (they share a slot and `Tab` walks between them); this enum is not that
/// one — it is the address a setting writes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    /// The files on disk.
    Files,
    /// The files already open.
    Buffers,
    /// The headings of the file being written.
    Outline,
    /// Look for a pattern, and what it found.
    Search,
    /// What links to this file and what it links to (雙鏈).
    Links,
    /// **光標底下這個東西是什麽**——六種內容共用的那一格（[`Info`]，#426）。
    Info,
}

impl Panel {
    /// Every one of them, in the order a setting file lists them.
    pub const ALL: [Panel; 6] = [
        Panel::Files,
        Panel::Buffers,
        Panel::Outline,
        Panel::Search,
        Panel::Links,
        Panel::Info,
    ];

    /// Its name in the config file and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            // **`explorer`, not `files`**: it is what vscode calls the thing
            // and what the English label says.
            Panel::Files => "explorer",
            Panel::Buffers => "buffers",
            Panel::Outline => "outline",
            Panel::Search => "search",
            Panel::Links => "links",
            Panel::Info => "info",
        }
    }

    /// Read that name back.
    pub fn parse(value: &str) -> Option<Panel> {
        let value = value.trim().to_ascii_lowercase();
        Panel::ALL.into_iter().find(|p| p.key() == value)
    }

    /// **What to call it, as a message tag rather than a word.**
    ///
    /// Warning: Not a `&'static str` of Chinese like [`Info::tag`]: that one is a
    /// panel's own header, drawn as it is, while this one is dropped into
    /// sentences (`sidebar.moved`) — and a Chinese word in an English sentence
    /// is a sentence half translated.
    pub fn tag(self) -> &'static str {
        match self {
            Panel::Files => "label.panel.files",
            Panel::Buffers => "label.panel.buffers",
            Panel::Outline => "label.panel.outline",
            Panel::Search => "label.panel.search",
            Panel::Links => "label.panel.links",
            Panel::Info => "label.panel.info",
        }
    }
}

impl From<View> for Panel {
    fn from(view: View) -> Panel {
        match view {
            View::Explorer => Panel::Files,
            View::Buffers => Panel::Buffers,
            View::Outline => Panel::Outline,
            View::Search => Panel::Search,
            View::Links => Panel::Links,
            View::Info => Panel::Info,
        }
    }
}

/// What a panel is showing.
///
/// Views of one question — "what is there, and where am I in it" — at three
/// scales: the project, the files open in it, and the chapter on screen. `Tab`
/// walks between them, because they answer each other. The fifth is not a
/// fourth scale: it is [`Info`]'s one slot, and what is *in* it is a question
/// about the cursor rather than about the panel (#426).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    /// The files on disk, as a tree.
    #[default]
    Explorer,
    /// The files already open.
    Buffers,
    /// The headings of the file being written.
    Outline,
    /// Look for a pattern, and what it found — Feature #419.
    Search,
    /// The links into and out of the file being written, as sections or as
    /// the file among its neighbours (雙鏈).
    Links,
    /// **光標底下這個東西是什麽**——六種內容輪流佔着的那一格（#426）。
    ///
    /// Warning: **它不是五扇面板，是一格。** 標題是算出來的（擺着哪一種就寫哪
    /// 一種的名字，空着寫「信息」），所以 `Tab` 的環上它只佔一格，`PageUp`/
    /// `PageDown` 換的是裏面那一種，不是換面板。
    Info,
}

impl View {
    /// Every view, in the order `Tab` walks them.
    pub const ALL: [View; 6] = [
        View::Explorer,
        View::Buffers,
        View::Outline,
        View::Search,
        View::Links,
        View::Info,
    ];
}

/// **一個側欄有多寬**，五檔，分母都是十。
///
/// `1/10 → 2/10 → 3/10 → 4/10 → 5/10`，`w` 按一下走一格，到頭回到 1/10。**出廠 3/10**。
///
/// Warning: **同一個分母，次序纔一眼看得出來。** 這一檔的名字就是那個分數，寫在狀態欄
/// 上；`3/10 → 4/10` 是升一格，而 `3/10 → 2/5` 要心算。1/10 到 5/10，
/// 調節的範圍也寬（10%–50%）。1/10 是一條只露出名字頭一兩個字的窄欄：拖邊框
/// 拖到最窄就停在這裏，不會把側欄關掉——關是點標籤欄那一格或按鍵的事。
///
/// Warning: **名字不寫「窄/中/綽/寬」**。「綽」和「寬」是近義詞，狀態欄寫着
/// 「邊欄：綽」的時候讀者看不出它比「寬」窄還是寬——他得記。分數自己排序，不用學
/// 詞，而且直接說出會得到什麼；往後加一檔改一個數組就行。
///
/// Warning: **寬度是側欄的屬性，不是面板的屬性**：面板自身不能改變側欄的寬度，它只
/// 是借用了側欄這個容器。所以這個檔位記在**那一側**上，換視圖不變、
/// 關掉再開也不變——你把左欄調寬是因為你的屏幕寬，不是因為你在看文件樹。
///
/// Warning: **檔位是意圖，寬度是結果。** 兩欄都開而窗口又小的時候，靠後那幾檔會被「正文
/// 保底」咬成一樣寬；那時檔位照走，窗口一拉大它就真的寬了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Width(u8);

impl Default for Width {
    fn default() -> Width {
        Width(3)
    }
}

impl Width {
    /// 分母。五個檔位共用它，所以它們的名字排得成一列。
    pub const DEN: usize = 10;

    /// 五個分子，從窄到寬——`w` 按這個次序走。加一檔就是往這裏加一個數。
    pub const STEPS: [u8; 5] = [1, 2, 3, 4, 5];

    /// `w` 按一下走一格，到頭回到最窄。
    pub fn next(self) -> Width {
        let at = Width::STEPS.iter().position(|&n| n == self.0).unwrap_or(0);
        Width(Width::STEPS[(at + 1) % Width::STEPS.len()])
    }

    /// **Every step, narrowest first** — what dragging a sidebar's border
    /// chooses among: the width snaps to one of these, never to a column
    /// between them, so the status line, `w` and a reopened sidebar all
    /// name the width the drag left.
    pub fn every() -> impl Iterator<Item = Width> {
        Width::STEPS.iter().map(|&n| Width(n))
    }

    /// 這一檔佔窗口幾欄。
    ///
    /// Warning: **整數算，不用浮點**：一個寬度算出來差一格，畫面上就是一條縫。
    pub fn of(self, total: usize) -> usize {
        total * self.0 as usize / Width::DEN
    }

    /// 那個分數，也是它的名字。
    pub fn fraction(self) -> (usize, usize) {
        (self.0 as usize, Width::DEN)
    }
}

/// What choosing a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chosen {
    /// Open this file.
    File(PathBuf),
    /// Show the buffer with this index.
    Buffer(usize),
    /// Put the cursor on this line of the file being written.
    Line(usize),
    /// Open this file and put the cursor on this line of it.
    ///
    /// The outline of a book reaches past the file being written: a chapter
    /// pulled in with `#include` is one row here and a whole file there.
    FileLine(PathBuf, usize),
}

/// One line of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The file or directory this row stands for.
    pub path: PathBuf,
    /// Its own name, without the path above it.
    pub name: String,
    /// How deep under the root it sits, for the indent.
    pub depth: usize,
    /// Whether it is a directory.
    pub is_dir: bool,
    /// Whether it is a directory that is showing its contents.
    pub expanded: bool,
    /// **整行鋪一層淡底**——改動那一格用它（`空格 X`）。
    ///
    /// 核心不認識顏色，所以這裏說的是「哪一種」，由前端去調色板上取：
    /// `Wash::Gone` 是刪掉的、`Wash::Added` 是新添的，和 `:git-diff` 同一套。
    pub wash: Option<Wash>,
    /// **整行退一級**——它是一句關於這一扇窗的話，不是窗裏的一條內容。
    ///
    /// 字典那一扇用它說「拆分表裏沒有這個字」：那一句和上面幾行不是同一種東西，
    /// 上面是這個字的事實，它是這一次查詢的事實，所以它灰着、隔一行擺在兩行
    /// Unicode 下面。
    pub quiet: bool,
    /// **這一行裏改掉的那幾段**，相對 [`Self::name`] 的字節區間。
    ///
    /// 只有改動那一格填它（`空格 X`）：整行那一層淡底說「這是哪一稿」，這幾段
    /// 重一檔說「改的是這幾個字」。邊欄與浮窗兩半都有——同一份 diff 在兩處
    /// 不許不一樣。
    pub marks: Vec<std::ops::Range<usize>>,
    /// **A quiet figure at the right edge**: the 大綱 writes each
    /// heading's count there, the way a table of contents writes a page.
    pub aside: Option<String>,
}

/// 一行底下鋪哪一種淡底。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wash {
    /// 改之前寫的那幾行。
    Gone,
    /// 現在寫的那幾行。
    Added,
}

/// **Where a 大綱 row's section stands on the page**. The
/// outline folds its own list and the page folds the text; this says what
/// the page did, so a closed chapter does not look open in the outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InText {
    /// Its section is closed: the page shows its heading as one line.
    Closed,
    /// It is inside a closed section, so not on the page at all.
    Hidden,
}

/// One heading of the 大綱, before any of it is folded away (#37).
///
/// The rows the sidebar draws cannot answer 「what is under this one」 — a
/// [`Row`] spends `depth` on the line number and keeps the indent inside its
/// name, so the nesting is a fact about the *string*. Folding needs the
/// nesting as a number, so the editor builds these first and turns them into
/// rows afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// The file it is in, empty for the one being written.
    pub path: PathBuf,
    /// Which line of that file.
    pub line: usize,
    /// How many `#` or `=` deep, counting from one.
    pub level: usize,
    /// What it says.
    pub title: String,
}

impl Heading {
    /// What the fold set remembers it by.
    pub fn key(&self) -> (PathBuf, usize) {
        (self.path.clone(), self.line)
    }
}

/// The open sidebar.
#[derive(Debug, Clone)]
pub struct Sidebar {
    root: PathBuf,
    /// The directories showing their contents. The root is always one of them.
    open: BTreeSet<PathBuf>,
    rows: Vec<Row>,
    selected: usize,
    /// Which view is showing, and where the highlight was in each of the
    /// others — so `Tab` back and forth returns to where you were, not to the
    /// top.
    view: View,
    kept: [usize; View::ALL.len()],
    /// The headings whose contents are folded away — [`Heading::key`] of each
    /// (#37).
    ///
    /// Kept here rather than beside the outline because the outline is rebuilt
    /// from the document every time the sidebar is looked at, and a fold that
    /// did not survive that would never be seen folded.
    folded: BTreeSet<(PathBuf, usize)>,
}

/// How many entries one directory contributes before the tree gives up on it.
///
/// A directory of ten thousand files is not a manuscript, and drawing it would
/// stall the keystroke that opened the sidebar.
///
/// Warning: **砍在排序之後，不是之前**。先砍再排的話，目錄給出來的次序是**文件系統的**
/// 次序，一千個檔的目錄裏留下的是任意的五百個：`a.md` 可能不在樹上，而 `z.md` 在。
/// 整個目錄讀進來、排好、再砍，留下的是按名字數的頭五百個，而且每次都一樣。讀一層目錄是有限的活，畫一萬行不是。
const MAX_PER_DIR: usize = 500;

impl Sidebar {
    /// Open a sidebar rooted at `root`, with the root expanded.
    pub fn new(root: &Path) -> Sidebar {
        let mut sidebar = Sidebar {
            root: root.to_path_buf(),
            open: BTreeSet::from([root.to_path_buf()]),
            rows: Vec::new(),
            selected: 0,
            view: View::Explorer,
            kept: [0; View::ALL.len()],
            folded: BTreeSet::new(),
        };
        sidebar.rebuild();
        sidebar
    }

    /// Which view is showing.
    pub fn view(&self) -> View {
        self.view
    }

    /// Show a named view, keeping the place in the one being left.
    pub fn show(&mut self, view: View) {
        self.kept[self.view as usize] = self.selected;
        self.view = view;
        self.selected = self.kept[self.view as usize];
    }

    /// Fill the sidebar with rows the editor built (buffers, or headings).
    pub fn set_rows(&mut self, rows: Vec<Row>) {
        // **高亮留在它站着的那一條上，不是留在第幾行上**。
        //
        // Warning: 只夾一下數字的話，大綱在上面多出一個標題的時候——改一個字就重建
        // 一次——高亮**滑到另一條**上，而大綱上按 `Enter` 跳的就是高亮那一條；緩衝
        // 區那一扇關掉一條之後同理。文件樹那一支（[`Self::rebuild`]）按路徑認，這
        // 一支照它辦。
        //
        // 認的是「路徑＋名字」：大綱每一行的路徑都一樣（同一份稿子），而
        // `depth` 存的是行號，上面多一行它就變了，所以行號不能當身份。同名的標
        // 題挑**離原來最近**的那一條。
        let at = self.selected();
        let was = self.rows.get(at).map(|r| (r.path.clone(), r.name.clone()));
        self.rows = rows;
        self.selected = was
            .and_then(|(path, name)| {
                self.rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.path == path && r.name == name)
                    .min_by_key(|(i, _)| i.abs_diff(at))
                    .map(|(i, _)| i)
            })
            .unwrap_or(at)
            .min(self.rows.len().saturating_sub(1));
    }

    /// The rows to draw, top to bottom.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Which row is highlighted.
    pub fn selected(&self) -> usize {
        self.selected.min(self.rows.len().saturating_sub(1))
    }

    /// Put the highlight on row `i`, or on the last row if there is no such
    /// row — what folding does after the rows below have gone away.
    pub fn select(&mut self, i: usize) {
        self.selected = i.min(self.rows.len().saturating_sub(1));
    }

    /// Whether that heading's contents are folded away (#37).
    pub fn is_folded(&self, key: &(PathBuf, usize)) -> bool {
        self.folded.contains(key)
    }

    /// Fold that heading, or open it again. Whether anything changed.
    pub fn set_folded(&mut self, key: (PathBuf, usize), folded: bool) -> bool {
        match folded {
            true => self.folded.insert(key),
            false => self.folded.remove(&key),
        }
    }

    /// The folded headings of the document being written (an empty path),
    /// each moved to the line `to` gives for it.
    pub fn remap_folded_lines(&mut self, to: &dyn Fn(usize) -> usize) {
        self.folded = std::mem::take(&mut self.folded)
            .into_iter()
            .map(|(path, line)| match path.as_os_str().is_empty() {
                true => (path, to(line)),
                false => (path, line),
            })
            .collect();
    }

    /// The sidebar's header: the view's name, and for the tree the directory it
    /// is rooted at.
    /// **這一格的主語**，接在框畫的標題後面——文件樹接的是它扎根的那個目錄
    /// （「文件樹  yumete」）。別的視圖沒有主語，回空。
    ///
    /// Warning: **名字不在這裏**：面板一律一致，不搞特殊化。五扇面板的標題一律由
    /// `sidebar_shell` 畫，源頭是 `Panel::tag()` 那一張表。這裏另有一張寫死的短名表
    /// 的話，同一扇面板就有兩個名字，而英文界面上這一行照樣是中文。
    pub fn subject(&self) -> String {
        match self.view {
            View::Explorer => self
                .root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| self.root.display().to_string()),
            _ => String::new(),
        }
    }

    /// Move the highlight, stopping at the ends rather than wrapping: a tree is
    /// a shape, and wrapping from the last file to the first loses the shape.
    pub fn step(&mut self, down: bool) {
        let last = self.rows.len().saturating_sub(1);
        self.selected = if down {
            self.selected().saturating_add(1).min(last)
        } else {
            self.selected().saturating_sub(1)
        };
    }

    /// Jump to the top or the bottom of the list.
    ///
    /// `g` and `G`, as in the text: an outline of 700 chapters has two ends
    /// worth reaching in one key, and 「hold j」 is not a way to reach either.
    pub fn go_to_end(&mut self, bottom: bool) {
        self.selected = match bottom {
            true => self.rows.len().saturating_sub(1),
            false => 0,
        };
    }

    /// Enter the highlighted row.
    ///
    /// In the tree a directory opens or closes and a file is handed back to be
    /// opened; in the other two views every row is a destination.
    /// **The file under the highlight** in the file tree; none on a folder,
    /// or in any other list.
    pub fn file_under_highlight(&self) -> Option<std::path::PathBuf> {
        let row = self.rows.get(self.selected())?;
        (self.view == View::Explorer && !row.is_dir && !row.path.as_os_str().is_empty())
            .then(|| row.path.clone())
    }

    pub fn activate(&mut self) -> Option<Chosen> {
        let row = self.rows.get(self.selected())?.clone();
        match self.view {
            View::Buffers => return Some(Chosen::Buffer(row.depth)),
            View::Outline => {
                return Some(if row.path.as_os_str().is_empty() {
                    Chosen::Line(row.depth)
                } else {
                    Chosen::FileLine(row.path, row.depth)
                })
            }
            // Never reached: the search panel has a store of its own, and 信息
            // is read rather than walked into — neither fills these rows
            // (`refresh_panel`).
            View::Search | View::Info => return None,
            // A section header folds (the editor answers `h`/`l`); a
            // neighbour opens its file; a link's line goes to the line.
            View::Links => {
                if row.path.as_os_str().is_empty() {
                    return None;
                }
                return Some(match row.is_dir {
                    true => Chosen::File(row.path),
                    false => Chosen::FileLine(row.path, row.depth),
                });
            }
            View::Explorer => {}
        }
        if !row.is_dir {
            return Some(Chosen::File(row.path));
        }
        if row.expanded {
            self.open.remove(&row.path);
        } else {
            self.open.insert(row.path);
        }
        self.rebuild();
        None
    }

    /// Close the highlighted directory, or step out to the one holding this row.
    ///
    /// One key for both, because "less of this" is one intention: pressing it
    /// repeatedly walks back up the tree, which is how a reader leaves a branch.
    pub fn collapse(&mut self) {
        if self.view != View::Explorer {
            return;
        }
        let Some(row) = self.rows.get(self.selected()).cloned() else {
            return;
        };
        if row.is_dir && row.expanded {
            self.open.remove(&row.path);
            self.rebuild();
            return;
        }
        let Some(parent) = row.path.parent().map(Path::to_path_buf) else {
            return;
        };
        if parent == self.root {
            return;
        }
        self.open.remove(&parent);
        self.rebuild();
        if let Some(i) = self.rows.iter().position(|r| r.path == parent) {
            self.selected = i;
        }
    }

    /// Put the highlight on `path`, if it is on the tree — so opening a file by
    /// any other means still shows where it lives.
    pub fn reveal(&mut self, path: &Path) {
        if self.view != View::Explorer {
            return;
        }
        let path = self.in_my_world(path);
        let path = path.as_path();
        // Expand every directory between the root and the file first.
        let mut at = path.parent();
        let mut opened = false;
        while let Some(dir) = at {
            if !dir.starts_with(&self.root) {
                break;
            }
            opened |= self.open.insert(dir.to_path_buf());
            if dir == self.root {
                break;
            }
            at = dir.parent();
        }
        if opened {
            self.rebuild();
        }
        if let Some(i) = self.rows.iter().position(|r| r.path == path) {
            self.selected = i;
        }
    }

    /// Walk the tree again, descending only into the directories that are open.
    pub(crate) fn rebuild(&mut self) {
        if self.view != View::Explorer {
            return;
        }
        let keep = self.rows.get(self.selected()).map(|r| r.path.clone());
        self.rows.clear();
        let root = self.root.clone();
        self.push_dir(&root, 0);
        // Keep the highlight on whatever it was on, if that is still shown.
        self.selected = keep
            .and_then(|path| self.rows.iter().position(|r| r.path == path))
            .unwrap_or(self.selected)
            .min(self.rows.len().saturating_sub(1));
    }

    /// **把一條規範化過的路徑說成這棵樹自己那套說法**。
    ///
    /// Warning: 呼叫方交來的路徑是 `canonicalize` 過的（見 `Editor::open_sidebar_showing`
    /// ——它那樣做是對的，不然同一個檔兩種寫法認不出是一個），而根是項目自己說
    /// 的那一條。macOS 上 `/tmp` 是 `/private/tmp` 的符號連結，於是
    /// `starts_with(root)` 一上來就不成立：[`Self::reveal`] 一個目錄都不展開，高
    /// 亮也永遠落不到那一條上——打開一個檔，樹上不說你在哪。
    ///
    /// 剝掉規範根、接回項目說的那個根，兩邊就說同一種話了。認不出來就原樣交回去
    /// （根本來就不在路上，那是另一回事）。
    fn in_my_world(&self, path: &Path) -> PathBuf {
        if path.starts_with(&self.root) {
            return path.to_path_buf();
        }
        let Ok(real) = std::fs::canonicalize(&self.root) else {
            return path.to_path_buf();
        };
        match path.strip_prefix(&real) {
            Ok(rest) => self.root.join(rest),
            Err(_) => path.to_path_buf(),
        }
    }

    /// Append `dir`'s children, directories first and each sorted by name.
    ///
    /// **The same question `:grep` asks** (#362), asked of the same walker:
    /// one level of [`ignore`], which reads the `.gitignore` in the directory
    /// as well as the ones above it, not a few hard-coded names — or a
    /// repository shows its whole source next to the chapters.
    fn push_dir(&mut self, dir: &Path, depth: usize) {
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        let walker = ignore::WalkBuilder::new(dir)
            .max_depth(Some(1))
            .follow_links(false)
            .require_git(false)
            .build();
        // `depth() > 0` rather than `skip(1)`: the walker's first answer is
        // the directory itself, and it is not always there to be skipped.
        let children = walker.flatten().filter(|e| e.depth() > 0);
        for entry in children {
            let name = entry.file_name().to_string_lossy().into_owned();
            // The floor under the ignore files; see `editor::walk`.
            if name == "target" || name == "node_modules" {
                continue;
            }
            match entry.file_type() {
                Some(t) if t.is_dir() => dirs.push((name, entry.into_path())),
                Some(t) if t.is_file() => files.push((name, entry.into_path())),
                _ => {}
            }
        }
        dirs.sort();
        files.sort();
        // 文件夾先留，它們是走得進去的那一種；五百的上限數的是這一層的總數。
        dirs.truncate(MAX_PER_DIR);
        files.truncate(MAX_PER_DIR - dirs.len());
        for (name, path) in dirs {
            let expanded = self.open.contains(&path);
            self.rows.push(Row {
                path: path.clone(),
                name,
                depth,
                is_dir: true,
                expanded,
                wash: None,
                quiet: false,
                marks: Vec::new(),
                aside: None,
            });
            if expanded {
                self.push_dir(&path, depth + 1);
            }
        }
        for (name, path) in files {
            self.rows.push(Row {
                path,
                name,
                depth,
                is_dir: false,
                expanded: false,
                wash: None,
                quiet: false,
                marks: Vec::new(),
                aside: None,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A little novel on disk: two 卷, a chapter in each, and a stray note.
    fn novel() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "yumete-side-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("卷一")).unwrap();
        std::fs::create_dir_all(dir.join("卷二")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join("卷一/ch01.md"), "").unwrap();
        std::fs::write(dir.join("卷二/ch02.md"), "").unwrap();
        std::fs::write(dir.join("notes.md"), "").unwrap();
        dir
    }

    #[test]
    fn the_tree_shows_directories_first_and_hides_what_is_not_a_manuscript() {
        let dir = novel();
        let sidebar = Sidebar::new(&dir);
        let names: Vec<&str> = sidebar.rows().iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["卷一", "卷二", "notes.md"]);
        assert!(sidebar.rows().iter().all(|r| !r.expanded));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_directory_opens_and_closes_and_a_file_is_returned() {
        let dir = novel();
        let mut sidebar = Sidebar::new(&dir);

        // The first row is 卷一; entering it shows its chapter, indented.
        assert_eq!(
            sidebar.activate(),
            None,
            "a directory opens, it is not opened"
        );
        let names: Vec<&str> = sidebar.rows().iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["卷一", "ch01.md", "卷二", "notes.md"]);
        assert_eq!(sidebar.rows()[1].depth, 1);

        // Down onto the chapter, and entering it hands back the path to open.
        sidebar.step(true);
        assert_eq!(
            sidebar.activate(),
            Some(Chosen::File(dir.join("卷一/ch01.md")))
        );

        // Collapsing from inside walks back out to the directory.
        sidebar.collapse();
        assert_eq!(sidebar.rows()[sidebar.selected()].name, "卷一");
        assert_eq!(sidebar.rows().len(), 3, "and it is closed again");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Every view keeps its own place, so walking away and back does not go
    /// to the top. **Which view is next is not asked here** — that depends on
    /// which views share this slot, which is the editor's question (#293).
    #[test]
    fn each_view_keeps_its_own_place() {
        let dir = novel();
        let mut sidebar = Sidebar::new(&dir);
        sidebar.step(true);
        assert_eq!(sidebar.selected(), 1);

        sidebar.show(View::Buffers);
        // The other views' rows come from the editor; empty until it fills them.
        assert_eq!(sidebar.selected(), 0);
        sidebar.show(View::Outline);
        sidebar.show(View::Explorer);
        assert_eq!(sidebar.selected(), 1, "the tree is where it was left");
        // 標題歸容器畫（`sidebar_shell`）；這一格自己只交出主語——根目錄名。
        assert_eq!(
            sidebar.subject(),
            dir.file_name().unwrap().to_string_lossy()
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_flat_view_carries_its_index_and_is_not_a_tree() {
        let dir = novel();
        let mut sidebar = Sidebar::new(&dir);
        sidebar.show(View::Buffers);
        sidebar.set_rows(vec![
            Row {
                path: PathBuf::new(),
                name: "ch01.md".to_string(),
                depth: 0,
                is_dir: false,
                expanded: true,
                wash: None,
                quiet: false,
                marks: Vec::new(),
                aside: None,
            },
            Row {
                path: PathBuf::new(),
                name: "ch02.md +".to_string(),
                depth: 1,
                is_dir: false,
                expanded: false,
                wash: None,
                quiet: false,
                marks: Vec::new(),
                aside: None,
            },
        ]);
        sidebar.step(true);
        assert_eq!(sidebar.activate(), Some(Chosen::Buffer(1)));
        // Collapsing means nothing in a flat list, and does nothing.
        sidebar.collapse();
        assert_eq!(sidebar.rows().len(), 2);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_highlight_stops_at_the_ends_rather_than_wrapping() {
        let dir = novel();
        let mut sidebar = Sidebar::new(&dir);
        for _ in 0..10 {
            sidebar.step(true);
        }
        assert_eq!(sidebar.selected(), 2, "the last row");
        for _ in 0..10 {
            sidebar.step(false);
        }
        assert_eq!(sidebar.selected(), 0, "the first");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **符號連結上的根也認得出那一條**。
    ///
    /// 呼叫方交來的路徑是規範化過的，而根是項目說的那一條——macOS 上 `/tmp` 就是
    /// `/private/tmp` 的連結，於是 `starts_with(root)` 一上來就不成立：一個目錄都
    /// 不展開，打開一個檔樹上不說你在哪。
    #[cfg(unix)]
    #[test]
    fn revealing_works_through_a_symlinked_root() {
        let dir = novel();
        let link = dir.with_file_name(format!(
            "{}-link",
            dir.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        // 樹扎在連結上，交來的卻是規範化過的那一條——`open_sidebar_showing` 就是
        // 這麼叫的。
        let mut sidebar = Sidebar::new(&link);
        let real = std::fs::canonicalize(dir.join("卷二/ch02.md")).unwrap();
        sidebar.reveal(&real);
        assert_eq!(sidebar.rows()[sidebar.selected()].name, "ch02.md");
        assert!(sidebar
            .rows()
            .iter()
            .any(|r| r.name == "卷二" && r.expanded));
        let _ = std::fs::remove_file(&link);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn revealing_a_file_opens_the_branch_it_lives_on() {
        let dir = novel();
        let mut sidebar = Sidebar::new(&dir);
        sidebar.reveal(&dir.join("卷二/ch02.md"));
        assert_eq!(sidebar.rows()[sidebar.selected()].name, "ch02.md");
        assert!(sidebar
            .rows()
            .iter()
            .any(|r| r.name == "卷二" && r.expanded));
        std::fs::remove_dir_all(&dir).ok();
    }
}
