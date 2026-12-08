//! The search panel's own half of the editor — Feature #419.
//!
//! Running what the box holds, and the keys of the form it sits in. The
//! panel's *state* is [`crate::search_panel`]; drawing it is the front end's.

use super::*;
use crate::search_panel::{Case, Field, Hit, Where, AROUND};
use std::path::{Path, PathBuf};
use yumete_cjk::actions::PlaceCmd;

impl Editor {
    /// The search panel, for the front end to draw.
    pub fn search(&self) -> &crate::search_panel::Search {
        &self.search
    }

    /// **這一刻的正文指紋**，見 [`crate::search_panel::Mark`]。
    fn search_mark(&self) -> crate::search_panel::Mark {
        crate::search_panel::Mark {
            buffer: self.current_buffer().id(),
            revision: self.current_buffer().revision(),
            every: self
                .buffers
                .iter()
                .map(|b| b.revision())
                .fold(0, u64::wrapping_add),
        }
    }

    /// **手上這張名單答的還是不是眼前這個問題。**
    ///
    /// 兩件事各答一半：`Search::stale` 是「框裏的詞改了、而這個範圍不邊打邊搜」，
    /// `looked_at` 是「跑完之後正文又動過」。前者存着，因為改框的路只有一條；後者
    /// 算出來，因為改正文的路有幾十條。
    ///
    /// 面板拿它畫那句「按 Enter 重新查找」，`Enter` 拿它決定先跑還是直接去。
    pub fn search_is_stale(&self) -> bool {
        self.search.stale
            || self
                .search
                .looked_at
                .is_some_and(|mark| mark != self.search_mark())
    }

    /// **同屏別的那幾處命中**，`(起, 止)` 是全文字符偏移，不含站着的那一處。
    ///
    /// 同屏別的命中底色淡一些，免得和站着的那一處混淆。只標站着的那一處的話，
    /// 同一頁上還有幾處要換、換完剩幾處，屏幕上一個字都不說。
    ///
    /// 空的時候：面板没開、名單過期了（正文改過，偏移不作數）、或者這些命中不
    /// 在眼前這一份緩衝裏。
    pub fn search_marks(&self) -> Vec<(usize, usize)> {
        if self.search_is_stale() || !self.search_panel_is_open() {
            return Vec::new();
        }
        let here = self.search.here().map(|h| (h.at, h.end));
        // **緩衝區那一檔按緩衝區認，不按路徑**。那一檔的命中身上帶的是 `buffer`，
        // `file` 裏放的是給人看的名字——草稿根本没有路徑——而它的根是空的。按路徑
        // 認的話底下那條 `h.file == mine` 拿 `None` 去比，一條都配不上：**眼前這一份
        // 的淡色標記整個不見了**，換個範圍標記就没了。
        if matches!(self.search.scope, Where::Buffers) {
            let id = self.current_buffer().id();
            return self
                .search
                .hits
                .iter()
                .filter(|h| h.buffer == Some(id))
                .map(|h| (h.at, h.end))
                .filter(|span| Some(*span) != here)
                .collect();
        }
        // **命中身上的路徑是相對搜索的根的**，所以要拿眼前這一份的路徑去比同一
        // 把尺。範圍是「本文件」的時候根是空的，那些命中身上也没有路徑。
        let mine = match &self.search.root {
            None => None,
            Some(root) => {
                let under = self
                    .current_buffer()
                    .path()
                    .and_then(|p| std::fs::canonicalize(p).ok())
                    .zip(std::fs::canonicalize(root).ok())
                    .and_then(|(full, root)| {
                        full.strip_prefix(&root)
                            .ok()
                            .map(std::path::Path::to_path_buf)
                    });
                // 眼前這一份不在那個根底下，那些命中一處都不屬於它。
                match under {
                    Some(rel) => Some(rel),
                    None => return Vec::new(),
                }
            }
        };
        self.search
            .hits
            .iter()
            .filter(|h| h.file == mine)
            .map(|h| (h.at, h.end))
            .filter(|span| Some(*span) != here)
            .collect()
    }

    /// 這一節有没有一扇搜索面板開着。
    pub(super) fn search_panel_is_open(&self) -> bool {
        crate::sidebar::Side::BOTH
            .iter()
            .any(|side| self.panel(*side).map(|p| p.view()) == Some(crate::sidebar::View::Search))
    }

    /// The pattern `n` and `N` are walking — the panel writes it too (#419).
    pub fn last_search(&self) -> &str {
        &self.last_search
    }

    /// **Open the panel and put a pattern in it, selected** — `空格 /`, #419.
    ///
    /// What goes in the box: the selection if there is one (you marked it, the
    /// intention is on the screen), otherwise the last thing searched for. It
    /// arrives selected, so typing replaces it and `Enter` keeps it — both
    /// intentions in one key, which is how VSCode's box behaves.
    /// `:search-working`/`-wd`/`-gd`/`:search <path>` — open it looking somewhere
    /// else (#419).
    pub(super) fn open_search_in(&mut self, scope: Where, replacing: bool, reshape: bool) {
        // Warning: **A folder that is not there is said out loud.** Falling back to
        // 「this file only」 would answer a question nobody asked, and answer
        // it plausibly — a short list that looks like the truth.
        if let Where::Named(path) = &scope {
            let named = path.clone();
            if self.search_root_of(&scope).is_none() {
                self.status = say!("search.no-such-folder", named.display());
                return;
            }
        }
        self.search.scope = scope;
        // Warning: **Only ever turned on here.** `:search` after a `:replace` is a
        // reader saying 「just looking」, and leaving the row up would leave
        // `r` and `R` live on a panel nobody meant to change anything with.
        self.search.replacing = replacing;
        // Warning: **written every time, so it cannot be inherited.** A `:replace!`
        // and then a plain `:replace` is the writer taking the permission back,
        // and a panel that remembered it would reshape a grid nobody meant.
        self.search.reshape = reshape;
        // Warning: **模糊 comes off when the panel starts changing things**.
        // A loose match covers characters nobody typed, so
        // 「replace them all」 would hand the manuscript a range the writer
        // cannot predict. The switch is not even in the form while replacing
        // (`Field::step`), and leaving the *flag* on would make the list loose
        // while the switch that says so is out of sight.
        if replacing {
            self.search.fuzzy = false;
        }
        self.open_search();
        // 窄到擺不下的時候 [`Self::open_search`] 已經退回行內搜索並說了一句，這裏
        // 再開一次面板就把它說的話推翻了。
        if !self.room_for_a_panel() {
            return;
        }
        // Warning: **命令進來的那一路不許開關一下就走**。`show_sidebar` 是個開關：
        // 面板開着又拿着鍵的時候它關掉面板，走它的話 `:search ../稿` 會把面板關了，
        // 而使用者說的是「去那裏找」。`空格 /`
        // 照舊是開關，那一個鍵按第二下的意思就是「收起來」。
        let side = self.side_for(crate::sidebar::View::Search);
        if self.showing(crate::sidebar::View::Search).is_none() {
            let root = self.root();
            self.open_sidebar_showing(&root, crate::sidebar::View::Search);
        }
        self.focus_slot(side);
        self.mode = Mode::Field;
    }

    /// **`ye --grep … --open`**：面板開着、搜索跑完、鍵在結果名單上。
    ///
    /// 詞在命令行上已經打過了，所以進去不該停在輸入框裏——該停在名單上，`jk`
    /// 走得了、`Enter` 跳得過去。
    ///
    /// Warning: **撥的是面板撥的那幾格、走的是面板走的那幾支**（`open_search_in` 與
    /// `stand_on_and_look`），不另開一條路——手抄一份派發，照出來的就是另一個程序。
    pub fn open_search_with(&mut self, query: &str, scope: crate::search_panel::Where) {
        self.open_search_in(scope, false, false);
        self.search.query = query.to_string();
        self.search.stale = false;
        // **欠着，讓主循環在背景裏還**。
        //
        // 走 `search_now` 那條**同步**的路（`in_the_background` 是假的）的話，
        // ① 整個啓動被走查堵住，② 同步那一條還帶着那道「最多走幾秒」的閘，到時
        // 間就收手——`0+結果` 不是「還在找」，是「没走完就停了」。
        //
        // 欠着那一條正是為這件事寫的：前端先畫一幀（表頭寫「正在找…」），再在
        // 背景裏跑，每一幀收一批。`--shot` 與 `--keys` 那兩條路自己會等到底
        // （`wait_for_the_search`），所以靜照照樣是跑完的樣子。
        self.owed_search = true;
        // **鍵落在名單上，不落在輸入框裏**：直接打開界面，進 `PAN.NOR`，開始搜索。
        // 詞已經在命令行上
        // 打過了，没有什麼要再打的；名單這一刻是空的，而它會一條一條長出來。
        self.mode = Mode::Normal;
        self.stand_on_and_look(Field::Results);
    }

    pub(super) fn open_search(&mut self) {
        // Warning: **窄到擺不下就不進面板模式**。26 欄的窗口上面板分到 2 欄，而 2 欄
        // 畫不出一個格子；照常開面板的話，狀態欄寫着 `PAN.NOR`、提示行列着鍵位，而
        // 面板那一塊是空白——人在對着一扇看不見的面板打字。版面一格不動，改的是入口：退回 `/` 那一行，並說一句
        // 窗口要多寬。
        if !self.room_for_a_panel() {
            self.status = say!("search.panel-too-narrow");
            self.mode = crate::input::Mode::Search;
            self.search_forward = true;
            self.command_line.clear();
            self.command_caret = 0;
            self.hits = None;
            return;
        }
        // Warning: A selection wins over the last pattern — but only one somebody
        // **made**. Every motion in this editor leaves a selection and the
        // cursor covers its own grapheme, so 「one character」 is where the
        // cursor is standing, not something marked; taking it would mean the
        // box never once opened holding the last pattern. And half a chapter
        // is a paste, not a search.
        let (from, to) = self.selection();
        let rope = self.current_buffer().rope();
        let marked: String = match to > from + 1 && to - from <= 64 {
            true => rope.slice(from..to.min(rope.len_chars())).chars().collect(),
            false => String::new(),
        };
        // Warning: **The box remembers what was typed, not what was compiled.**
        // `last_search` holds the pattern the engine runs — flags and all —
        // and showing `(?i)霜` to a reader who typed 霜 would be showing them
        // the plumbing. The panel's own query is that memory; `last_search` is
        // the fallback for a `/` typed on the page.
        // **剛選中的照填，記着的變灰**。你剛選中的那一段是你
        // 此刻做的動作，直接進框；上次搜過的詞只是一個猜測，所以寫成灰字，一打字
        // 它自己就没了，按 `Tab` 把它收進來。同 `/` 那一行。
        match !marked.is_empty() && !marked.contains('\n') {
            true => self.search.ask(marked),
            false => {
                // Warning: **再開一次也要記得。** `guess` 把框清空，所以「上次那個
                // 詞」第二次就不在 `query` 裏了——它在灰字裏。三處依次問：框裏
                // 的、灰着的、`/` 在正文裏搜過的。漏掉中間那一處，`空格 /` 按兩
                // 下（或者 `空格 /` 之後再 `:search 某目錄`）就把詞丟了。
                let remembered = [
                    self.search.query.as_str(),
                    self.search.ghost_now(),
                    self.last_search.as_str(),
                ]
                .into_iter()
                .find(|one| !one.is_empty())
                .unwrap_or_default()
                .to_string();
                self.search.guess(remembered);
            }
        }
        self.show_sidebar(crate::sidebar::View::Search);
        // The form is entered where a reader would start typing.
        self.mode = Mode::Field;
        // Warning: **Opened onto a folder, it looks straight away** rather than
        // waiting for an `Enter` nobody knows to press: the reader just named
        // a place, and the pattern was already in the box.
        //
        // Warning: **「已經在框裏」只有選中那一路。** 記着的那個詞是一行灰字，框是
        // 空的——於是這一趟搜的是空，名單空着，要按 `Enter`
        // （它會先把灰字收進來）。這是對的：**没人打過的詞不該讓整個項目跑一趟**。
        match self.search.scope.live() {
            true => self.run_search(),
            false => self.search_now(),
        }
    }

    /// What the box holds, as a pattern the engine understands.
    ///
    /// Four settings fold into one string here rather than into four branches
    /// at the point of use: 正則 off escapes the whole thing, 完整匹配 wraps it
    /// in `\b`, and 大小寫 puts the flag on the front. The engine sees one
    /// pattern and the panel is the only place that knows why.
    /// **換成什麽** —— 和 [`Self::search_pattern`] 同一條規矩的另一半。
    ///
    /// Warning: **正則關着的時候，右邊也要照字面。** 左邊照規矩辦（`regex::
    /// escape`）；右邊要是**無條件走展開**，「正則」那一格明明没勾，`US$100` 裏的
    /// `$100` 還是被讀成第 100 個捕獲組（空的），換出來只剩 `US`。
    ///
    /// | 查 | 換成 | 展開的話得到 |
    /// | --- | --- | --- |
    /// | `一百元` | `US$100` | `US` |
    /// | `甲` | `$x^2$` | `^2$` |
    /// | `甲` | `價$x元` | `價元` |
    ///
    /// Warning: **這不是小事**：`R` 是「每個檔每一處」，而寫 Typst 的人滿篇 `$…$`
    /// （那是數學），寫稿的人滿篇錢號。橫跨整本書靜靜刪字，而畫面上那一格寫着
    /// 「[ ] 正則」。
    ///
    /// `$$` 是 `regex` 那一頭「一個真的錢號」的寫法，所以照字面就是把 `$` 加倍。
    fn replacement(&self) -> String {
        match self.regex_on() {
            true => self.search.replace.clone(),
            false => self.search.replace.replace('$', "$$"),
        }
    }

    /// **Whether the pattern is a regex.** The search bar's own switch, and
    /// always under `s`/`S`/`K`/`A-K`: helix's
    /// select/split/keep read a regex, so `%s[a-z]+` means the words there,
    /// not those seven characters.
    pub(super) fn regex_on(&self) -> bool {
        self.search.regex || self.sift.is_some()
    }

    fn search_pattern(&self) -> String {
        // **折過字形的那一版先試，編不過就退回没折的**。
        //
        // 把一個字換成 `[…]` 是一次**合法性上的降級**，有三種式子過不去：
        //
        // | 打的是 | 改寫成 | 為什麼死 |
        // | --- | --- | --- |
        // | `(?-u)書` | `(?-u)[書书]` | 關了 unicode，類裏放不下一個多字節的字 |
        // | 249 層括號 ＋ `書` | 多一層方括號 | 超過 250 層的嵌套上限 |
        // | 六萬個漢字 | 八倍長 | 超過 10 MB 的程序上限 |
        //
        // 三種都是「本來編得過、開了中文匹配編不過」，而面板把編不過畫成**你的
        // 式子寫錯了**（灰着舊名單、`broken`）——不退回的話，一個開關會把人家對的
        // 式子說成錯的。
        // 折字形是錦上添花，添不上就不添。
        //
        // Warning: **要試的是穿好衣服的那一整條**，不是中間那一段。`(?i)` 自己就
        // 佔一層嵌套（實測：248 層括號下 `[書书]` 編得過，`(?i)` 一加就編不過），
        // 所以只驗中間那一段等於没驗。
        if self.regex_on() && self.search.glyphs {
            if let Some(wide) = crate::glyphs::widen_pattern(&self.search.query) {
                let whole = self.dressed(wide);
                if regex::Regex::new(&whole).is_ok() {
                    return whole;
                }
            }
        }
        let body = match (self.regex_on(), self.search.glyphs) {
            // **正則底下也折字形，只折「原樣打出來的那些字」**，所以正則也兼容繁簡。
            //
            // Warning: **整串改寫是不行的**：
            // 把每個字換成 `[...]` 會把使用者寫的 `.`、`*`、`[` 一起吃掉。
            // [`crate::glyphs::widen_pattern`] 先解析再動手，所以 `.`、`\d`、
            // `^$`、括號一律不碰。解析不了（打了一半）就原樣用，壞式子自有它那
            // 條路。
            //
            // 折過的那一版上面試過了，到這裏就是「没折成」或者「折了編不過」。
            (true, _) => self.search.query.clone(),
            // **「書齋」找得到「书斋」**：每個字換成它的字形集（`crate::glyphs`）。
            // 這一支自己就轉義，所以不必再 `escape` 一遍。
            (false, true) => crate::glyphs::widen(&self.search.query),
            (false, false) => regex::escape(&self.search.query),
        };
        self.dressed(body)
    }

    /// 整詞與大小寫那兩件外衣，穿在已經算好的式子身上。
    fn dressed(&self, mut body: String) -> String {
        // Warning: **`\b` is nothing between 漢字.** There is no word boundary
        // there, so this only ever bites on the Western words in a manuscript
        // — which is what it does in VSCode too, and what the manual says.
        if self.search.whole {
            body = format!(r"\b{body}\b");
        }
        // Warning: **Sensitive says so out loud** (`(?-i)`), it does not just stay
        // silent. The page's own `n` runs this pattern through smart case
        // again (`compile`), which would put `(?i)` in front of a quiet one
        // and search differently from the panel that produced it. Flags apply
        // in order, so an explicit one at the front wins.
        match self.search.case {
            Case::Sensitive => format!("(?-i){body}"),
            Case::Insensitive => format!("(?i){body}"),
            // The rule the page's own `/` follows: a capital is how you ask.
            //
            // Warning: **問 `body` 和問查詢本身是同一個答案**。`\S`、`\D`、`\B`、
            // `\p{Han}` 都帶着大寫字母，可那幾個大寫**正是讀者自己按的**——兩邊看見
            // 的是同一個 `S`。`body` 裏唯一可能多出來的字符來自 `regex::escape`（只加
            // 反斜杠）和字形折疊（那張表一個大寫都没有，逐字掃過），兩個都進不了這道
            // 問句。
            //
            // 剩下的那半句是真的：正則模式下打一個 `\S` 就等於要求區分大小寫。
            // vim 的 `smartcase` 看的同樣是打出來的那一串，所以這是照抄來的，
            // 不是我們的毛病。
            Case::Smart => match body.chars().any(char::is_uppercase) {
                true => body,
                false => format!("(?i){body}"),
            },
        }
    }

    /// **Where the search is rooted**, for a scope that is not the buffer.
    ///
    /// `None` when the answer cannot be worked out — no file open to reckon
    /// from, or a named folder that is not there.
    fn search_root(&self) -> Option<PathBuf> {
        self.search_root_of(&self.search.scope)
    }

    /// The same, for a scope that has not been adopted yet.
    fn search_root_of(&self, scope: &Where) -> Option<PathBuf> {
        match scope {
            // Warning: **內存那兩檔没有根。** 本文件與緩衝區都是一張現成的表，不走
            // 磁碟——`search_now` 走的是另一條岔路。
            Where::Buffer | Where::Buffers => None,
            Where::Working => Some(self.working_dir()),
            Where::Project => Some(self.root()),
            // **相對路徑從工作路徑算起，絕對路徑就是絕對路徑**。和 `:open`、shell、
            // 命令行補全同一條規矩——編輯器裏每一條路徑都從同一個地方算起。
            //
            // Warning: **開頭一個 `/` 不是項目根**。VS Code 的包含文件框裏開頭一個 `/`
            // 是絕對路徑，自成一個搜索根、跑到工作區外面去（`queryBuilder.ts:459-472`）；
            // 拿兩道槓說「項目根」的是 Sublime，而它同樣把單槓留給絕對路徑。當項目根的
            // 話，`strip_prefix("/")` 把**所有**絕對路徑都接到項目根後面，
            // `:search /usr/share/dict` 報「没有這個文件夾」——絕對路徑根本打不進來。
            //
            // 要搜項目根就按號碼換到「項目路徑」那一檔，本來就有。
            Where::Named(path) => {
                // **開頭那個 `~` 要展開**。當相對路徑接在根後面的話，狀態欄說「没有
                // 這個文件夾」——聽着像那個目錄不在，其實是根本没去那裏找。
                let path = Self::expand_tilde(&path.to_string_lossy());
                let full = match path.is_absolute() {
                    true => path,
                    false => self.working_dir().join(path),
                };
                // Warning: **是個檔就另說一句**。`:search 卷一.md` 指着一個真的存在的
                // 東西，說「没有這個文件夾」的話——同 `~` 那一條——聽着像它不在，其實是
                // 没去。
                if full.is_file() {
                    return None;
                }
                full.is_dir().then_some(full)
            }
        }
    }

    /// The folder the file being written is in, as an absolute path.
    ///
    /// Warning: **Resolved against the working directory first.** A buffer opened as
    /// `a.md` has a relative path, and its `parent()` is the *empty* path —
    /// which as a root walks nothing at all, so 「this folder」 quietly found
    /// only the file already open.
    pub(super) fn here_folder(&self) -> PathBuf {
        // 相對的緩衝區路徑按[工作路徑][`Editor::working_dir`]算，同 `:open`。
        let here = self.working_dir();
        match self.current_buffer().path() {
            Some(path) => here
                .join(path)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or(here),
            None => here,
        }
    }

    /// **Run what the box holds** — #419.
    ///
    /// The buffer is searched on every keystroke: it is in memory and a pass
    /// over it costs nothing worth counting. Warning: **Anything wider waits for
    /// `Enter`** — a hundred chapters read off the disk per letter typed is
    /// not a thing to do — and until then the panel says so rather than
    /// showing a list that answers an older question.
    pub(super) fn run_search(&mut self) {
        if !self.search.scope.live() {
            self.search.stale = true;
            return;
        }
        self.search_now();
    }

    /// **正在寫的那一份裏的命中**，連同它真正有幾處。
    ///
    /// `search_now` 的第一段，抽出來是因為「只重搜被改過的那一份」走的也是它
    /// （[`Editor::rescan_the_edited_one`]）。Warning: **它從內存讀**：屏幕上是什麼就搜
    /// 什麼，存没存盤不算數。
    ///
    /// `room` 是還能往名單裏放幾處；超出的只數不放，所以第二個回值纔是真數。
    fn scan_the_open_one(
        &self,
        look: &crate::editor::find::Look,
        mine: &Option<std::path::PathBuf>,
        room: usize,
    ) -> (Vec<crate::search_panel::Hit>, usize) {
        let rope = self.current_buffer().rope();
        let mut hits = Vec::new();
        let mut total = 0usize;
        let mut at = 0usize;
        for line in 0..rope.len_lines() {
            let text: String = rope.line(line).chars().collect();
            for (nth, (start, stop)) in look.spans(&text).into_iter().enumerate() {
                total += 1;
                if hits.len() < room {
                    hits.push(excerpt(mine.clone(), &text, at, start, stop, line, nth));
                }
            }
            at += text.chars().count();
        }
        (hits, total)
    }

    /// **搜每一個打開着的緩衝區** —— 緩衝區那一檔。
    ///
    /// 正在寫的那一份排在最前面，於是 `mine` 那一段還是名單開頭連續的一段，
    /// 只重搜那一份的那條快路照舊走得通。
    ///
    /// Warning: **没有名字的草稿也在裏面**。它没有路徑可以回去，所以每一處
    /// 命中身上記的是**緩衝區的號**（[`Hit::buffer`]），不是路徑。
    fn scan_every_buffer(&mut self, look: &Look) {
        let here = self.working_dir();
        let order: Vec<usize> = std::iter::once(self.current)
            .chain((0..self.buffers.len()).filter(|&i| i != self.current))
            .collect();
        let mut hits = Vec::new();
        let mut total = 0usize;
        for i in order {
            let id = self.buffers[i].id();
            // 有名字的按工作路徑縮短，縮不動就印全名；没名字的印它在狀態欄上
            // 的那個名字。
            let label = match self.buffers[i].path() {
                Some(path) => {
                    let full = here.join(path);
                    full.strip_prefix(&here).unwrap_or(&full).to_path_buf()
                }
                None => std::path::PathBuf::from(self.buffers[i].display_name()),
            };
            let rope = self.buffers[i].rope();
            let was = total;
            let mut at = 0usize;
            for line in 0..rope.len_lines() {
                let text: String = rope.line(line).chars().collect();
                for (nth, (start, stop)) in look.spans(&text).into_iter().enumerate() {
                    total += 1;
                    if hits.len() < self.search.most() {
                        let mut hit =
                            excerpt(Some(label.clone()), &text, at, start, stop, line, nth);
                        hit.buffer = Some(id);
                        hits.push(hit);
                    }
                }
                at += text.chars().count();
            }
            if total > was {
                self.search.files.push((Some(label), Some(id)));
            }
        }
        self.search.cut = false;
        self.search.root = None;
        self.search.hits = hits;
        self.search.total = total;
        self.search.looked_at = Some(self.search_mark());
    }

    /// **面板底下那三格做成一套篩子** —— `None` ＝ 有一條 glob 寫錯了。
    fn sieve(&self) -> Option<crate::editor::Sieve> {
        let sieve = crate::editor::Sieve {
            hidden: self.search.hidden,
            ignored: self.search.ignored,
            include: self.search.include.clone(),
            exclude: self.search.exclude.clone(),
            // 管道那一邊没有畫面要護——同 `Search::uncapped` 說的是一句話。
            uncapped: self.search.uncapped,
        };
        match self.search_root() {
            Some(root) => sieve.is_sound(&root).then_some(sieve),
            None => Some(sieve),
        }
    }

    /// Run it whatever the scope, walking the disk if that is what it takes.
    pub(super) fn search_now(&mut self) {
        self.search_now_into(None);
    }

    /// 搜一趟，**每找到一處就交出去一次**。
    ///
    /// `sink` 回 `false` 就收攤——管道那一邊 `ye --grep 霜 | head -2` 關掉了讀的那
    /// 一頭，接着走完整棵樹是白費。給了 `sink` 就**不留名單**：那一邊印完就不要
    /// 了，而不封頂的時候名單是會漲到没邊的。
    pub(super) fn search_now_into(&mut self, mut sink: Option<&mut dyn FnMut(&Hit) -> bool>) {
        // 上一趟要是還在跑，這一趟頂掉它——世代號加一那一步在
        // `search_in_the_background` 裏，而不走到那裏的幾條路（查詢空了、式子寫
        // 壞了）也得把它停住，不然舊的命中會滴進新的名單。
        self.stop_searching();
        self.search.broken = false;
        if !self.search.asked() {
            self.search.hits.clear();
            self.search.files.clear();
            self.search.total = 0;
            self.search.selected = 0;
            self.search.looked_at = None;
            self.search.cut = false;
            return;
        }
        let pattern = self.search_pattern();
        let Some(look) = self.looker() else {
            // Warning: The hits stay, and are drawn quiet. Typing a regular
            // expression walks through `[`, `(` and every other unfinished
            // state; emptying the list on each of them flickers, and a blank
            // list would say 「nothing found」, which is not true.
            self.search.broken = true;
            return;
        };
        self.search.hits.clear();
        self.search.files.clear();
        self.search.total = 0;
        self.search.selected = 0;
        self.search.folded.clear();
        self.search.stale = false;
        self.search.cut = false;
        self.search.bad_glob = false;
        // **The pattern hands the search to the panel, and the page follows.**
        // One 「what am I looking for」 with two ways in: the highlight and
        // `n`/`N` are the same search, which is what [^415]记 `:grep` 不寫
        // `last_search` 為缺口的那條理由.
        // Warning: **模糊 does not hand the page a pattern it cannot keep.** `n`/`N`
        // and `:s` run a regular expression, and there is no regular
        // expression for 「these characters, nearly in a row」 — so what they
        // are left with is the query *itself*, exactly. The panel lists the
        // near misses; the page walks the exact ones, which are a subset of
        // them, and neither is lying about the other.
        self.last_search = match self.search.fuzzy {
            true => regex::escape(&self.search.query),
            false => pattern,
        };
        if matches!(self.search.scope, Where::Buffers) {
            return self.scan_every_buffer(&look);
        }
        let root = self.search_root();
        // Warning: **Compared as absolute paths.** A buffer opened as `a.md` and the
        // same file coming out of the walk as `/…/卷一/a.md` are one file, and
        // the guard that failed to see that searched it twice.
        let here = self
            .current_buffer()
            .path()
            .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
        // It comes first, and it comes from memory: what is on the screen is
        // what is searched, saved or not — when it is in scope at all.
        let (mine, sifted) = self.the_open_one_in_scope();
        let (mut hits, mut total) = match sifted {
            true => self.scan_the_open_one(&look, &mine, self.search.most()),
            false => (Vec::new(), 0),
        };
        if total > 0 {
            self.search.files.push((mine, None));
        }
        // **正在編輯的那一份排在最前**，所以它的命中也先交出去。
        let keep = sink.is_none();
        let mut stop = false;
        if let Some(s) = sink.as_deref_mut() {
            for hit in &hits {
                if !s(hit) {
                    stop = true;
                    break;
                }
            }
        }
        if !keep {
            hits.clear();
        }
        if let Some(root) = root {
            let sieve = self.sieve();
            if sieve.is_none() {
                self.search.hits.clear();
                self.search.files.clear();
                self.search.total = 0;
                self.search.root = Some(root);
                self.search.looked_at = Some(self.search_mark());
                self.search.bad_glob = true;
                self.status = say!("search.bad-glob");
                return;
            }
            let most = self.search.most();
            // **哪個真名對着哪一份緩衝，一趟建好**。
            //
            // 「對每一個走到的檔，把**每一份**開着的緩衝都 canonicalize 一遍再比」
            // 平時開着三五份看不出來；`R` 換完三千個檔之後這三千份全開着，而換完要重搜
            // 一遍——九百萬次 `realpath`，27 秒的 `sys`，而屏幕一動不動。
            //
            // Warning: **它要排在走查前面**。走查的回調現在借着 `self`，
            // 而這一句也要 `self`（`real_path` 帶記憶）——先算完，它就是一份自己的
            // 東西了。
            //
            // Warning: **抄的是「改過而没存盤」那幾份的正文，不是每一份**（背景搜索的
            // 前置，§5.93）。不許只記下標、回調裏再去借 `self.buffers[i]`——借 `self`
            // 的東西一樣都不許留在回調裏，不然那一趟搬不到線程上去。
            //
            // 没改過的不抄：磁碟上那一份和内存裏這一份逐字節相同，讓走查自己讀
            // 就是了。`R` 換完三千個檔之後全開着，抄每一份就是把整個項目複製一
            // 遍；抄「改過的」在平常是一兩份，而那正是「没存盤的活也是活」要的
            // 那幾份。
            let unsaved: std::collections::HashMap<std::path::PathBuf, String> = self
                .buffers
                .iter()
                .filter(|b| b.is_modified())
                .filter_map(|b| Some((self.real_path(b.path()?)?, b.rope().to_string())))
                .collect();
            let sieve = sieve.unwrap_or_default();
            // **一趟搜索從頭數起**（§5.101）。借一份出來，因為底下兩條路一條要
            // 把它交給線程，另一條在 `self` 還借着的時候用。
            let going = std::sync::Arc::clone(&self.search_progress);
            going.start_again();
            let mut files: Vec<(Option<std::path::PathBuf>, Option<u64>)> = Vec::new();
            // 哪一條路，先問完再借 `sink`——借進閉包之後就問不了了。
            let piping = sink.is_some();
            let mut take = |found: Found| -> bool {
                match found {
                    Found::Hit(hit) => {
                        total += 1;
                        if keep && hits.len() < most {
                            hits.push(hit.clone());
                        }
                        match sink.as_mut() {
                            Some(out) => out(&hit),
                            None => true,
                        }
                    }
                    Found::File(path) => {
                        files.push((Some(path), None));
                        true
                    }
                    Found::Done { .. } => true,
                }
            };
            // **管道那一條路照舊同步**（`ye --grep`）：它印給別的程序看，印完就
            // 退，没有「界面」可以凍住。面板那一條路搬到旁邊去跑。
            match piping {
                true => {
                    let hunt = Hunt {
                        sniff: sieve.uncapped,
                        root: &root,
                        look: &look,
                        unsaved: &unsaved,
                        here: here.as_deref(),
                        going: &going,
                    };
                    let walked = walk_and_search(&hunt, &sieve, &mut stop, &mut take);
                    self.search.files.extend(files);
                    self.search.cut = walked.cut;
                    self.search.own_output = walked.own_output;
                }
                false if self.in_the_background => {
                    self.search_in_the_background(root.clone(), sieve, look, unsaved, here, going)
                }
                false => {
                    let hunt = Hunt {
                        sniff: sieve.uncapped,
                        root: &root,
                        look: &look,
                        unsaved: &unsaved,
                        here: here.as_deref(),
                        going: &going,
                    };
                    let walked = walk_and_search(&hunt, &sieve, &mut stop, &mut take);
                    self.search.files.extend(files);
                    self.search.cut = walked.cut;
                    self.search.own_output = walked.own_output;
                }
            }
            self.search.root = Some(root);
        } else {
            self.search.root = None;
        }
        self.search.hits = hits;
        self.search.total = total;
        self.search.looked_at = Some(self.search_mark());
    }

    /// One key while a field of the search panel has them (`Mode::Field`):
    /// by `[keys.field]`, then the prompt's table (step 9's field), and a key no table names types itself.
    pub(super) fn on_field_key(&mut self, key: Key) {
        let place = yumete_cjk::actions::Place::Field;
        match self.commands_in(place, key) {
            Some(commands) => self.run_in_place(place, &commands, |e, name| e.field_command(name)),
            None => {
                if let Key::Char(ch) = key {
                    self.search.type_char(ch);
                    if self.search.field != Field::Scope {
                        self.run_search();
                    }
                }
            }
        }
    }

    /// One of a field's commands, or a prompt's on the box's text.
    fn field_command(&mut self, name: PlaceCmd) {
        match name {
            // **`Enter` 只做一件事：跑一遍搜索**，不改光標位置，不改狀態——找得到、
            // 找不到，`Enter` 的行為都一樣。
            //
            // Warning: **它不兼着「把鍵交到第一條結果上」**：那會讓它在找得到和找不到
            // 的時候做兩件不同的事。去結果是 `Esc` 然後 `j`，兩個已經學過的鍵。
            PlaceCmd::Confirm => {
                // **空框加一行灰字，`Enter` 就是「再找一次它」**——同 `/`
                // （`modes.rs`：「`/⏎` 讀作『再找一次這個』」）。
                self.search.adopt_ghost();
                self.look_again();
                // **打完了，去找——然後把鍵交回面板**，回到 Normal。它因此讀成一句
                // 完整的話，而不是「跑一遍，然後你還在框裏」。
                //
                // Warning: **落在哪一格不動。** 找得到找不到都一樣，這正是這個鍵要的
                // 那份一致；去結果是接着按 `j`。
                self.mode = Mode::Normal;
            }
            // **`Tab` 在框裏是「下一格」**。在框裏什麼都不做的話，打完「搜」的詞按一下
            // Tab 再打「換」的詞，兩個詞連成了一個：`搜: 洞庭鄱陽`。而面板上方那一行
            // 正寫着 `Tab 文件 > 緩衝 > 大綱 > 搜索`——一個寫在屏幕上、在這個
            // 狀態下按了没反應的鍵。
            //
            // Warning: **只在框裏。** 出了框 `Tab` 還是走邊欄那幾個視圖，那是它在每
            // 一扇面板裏的老意思。
            PlaceCmd::NextField if self.search.adopt_ghost() => self.look_again(),
            PlaceCmd::NextField => {
                let next = self.search.walk(false);
                self.search.stand_on(next);
                // 走到名單上就不是打字了，鍵交回面板。
                if self.search.field == Field::Results {
                    self.mode = Mode::Normal;
                    self.show_hit();
                }
            }
            PlaceCmd::PrevField => {
                let back = self.search.walk(true);
                self.search.stand_on(back);
                if self.search.field == Field::Results {
                    self.mode = Mode::Normal;
                    self.show_hit();
                }
            }
            PlaceCmd::DeleteCharBackward => {
                self.search.backspace();
                if self.search.field != Field::Scope {
                    self.run_search();
                }
            }
            PlaceCmd::MoveCharLeft => {
                let to = self.search.caret.saturating_sub(1);
                self.search.move_caret(to);
            }
            PlaceCmd::MoveCharRight => {
                let to = self.search.caret + 1;
                self.search.move_caret(to);
            }
            PlaceCmd::GotoLineStart => self.search.move_caret(0),
            // The end of this box's text (it measured the query's, whichever
            // box the keys were in).
            PlaceCmd::GotoLineEnd => {
                let to = self.search.typed().chars().count();
                self.search.move_caret(to);
            }
            // The word and the line, as they are on the `:` line.
            PlaceCmd::KillToLineStart => {
                self.search.ask(String::new());
                self.run_search();
            }
            PlaceCmd::DeleteWordBackward => {
                self.search.delete_word_before_caret();
                self.after_editing_the_box();
            }
            PlaceCmd::DeleteCharForward => {
                self.search.delete_here();
                self.after_editing_the_box();
            }
            // Warning: **`Tab` is the slot's own key**: it walks the views that
            // live in this slot, in every panel, so a reader who opens 尋找 can
            // get back to the tree without closing it. The next box is `↓`, which is
            // where a form's next field is anyway.
            PlaceCmd::MoveLineDown => self.leave_field(false),
            PlaceCmd::MoveLineUp => self.leave_field(true),
            // **`Esc` 出框，打的字留着**：`Esc` 是「退回 Normal」，不是放棄編輯。
            // **`Esc` 在結果名單上是「退一步」**：vi 用戶最確定的那一個鍵，在這一格
            // 不許什麼都不做。退到搜索框上，再按一次就没有別的可退了，那時它是下面那
            // 一支。
            PlaceCmd::NormalMode
                if self.mode == Mode::Normal && self.search.field == Field::Results =>
            {
                self.search.stand_on(Field::Query);
            }
            PlaceCmd::NormalMode => {
                // 已經在 Normal 了，這一下 `Esc` 没有別的事可做——那就是「把輸入
                // 法的挂起再說一遍」，同正文與邊欄那兩處。
                if self.mode == Mode::Normal {
                    self.say_it_again = true;
                }
                self.mode = Mode::Normal;
            }
            _ => {}
        }
    }

    /// **換一個範圍**——`6`，或者在位置那一格上按左右。
    ///
    /// 本文件 → 緩衝區 → 工作路徑 → 項目路徑 → 回本文件（四檔）。
    ///
    /// Warning: **指定文件夾不在圈上**：它只能 `:search 某目錄` 進來，進來之後按一下
    /// 就回本文件，回不去。一個「下一個」走不到的值不該卡在環上。
    ///
    /// Warning: **號碼是 `6`**：位置那一格在包含/排除上面，和那三格合成「搜哪裏、
    /// 搜哪些」一組，號碼就接着往下排。
    fn step_the_scope(&mut self) {
        self.search.scope = self.search.scope.next();
        self.search.field = crate::search_panel::Field::Scope;
        self.look_again();
    }

    /// A committed string from the IME lands in the field, not in the page.
    pub(super) fn type_into_field(&mut self, text: &str) {
        self.search.type_text(text);
        self.run_search();
    }

    /// `Tab` out of a box: the next cell.
    ///
    /// Warning: **Landing on another box keeps you typing.** 找什麼 and 換成什麼 sit
    /// one above the other and are filled in one after the other; having to
    /// press `i` between them would make `Tab` the wrong key for the commonest
    /// thing anybody does in this panel.
    fn leave_field(&mut self, back: bool) {
        self.search.field = self.search.walk(back);
        match self.search.takes_text() {
            true => self.search.caret = self.search.typed().chars().count(),
            false => self.mode = Mode::Normal,
        }
    }

    /// **One of a sidebar's commands in the search panel**:
    /// its moving keys are the sidebar's, so `[keys.sidebar]` and the
    /// reader's own `[keys.normal]` lines reach them, as in every other
    /// panel. Its own verbs (`r R u / d c a i`, the numbers) are answered
    /// before, in `on_search_panel_key`.
    pub(super) fn search_panel_command(&mut self, name: PlaceCmd) {
        match name {
            // `Tab` walks the slot's views, as it does in every other panel;
            // the form's own cells are `hjkl` (below) and `↑`/`↓`.
            // **`hl` 橫着走字，`jk` 竪着走格**：光標所在的字反白，`hl` 在搜索欄中移動
            // 光標。和正文一個感覺：框裏站着一個塊光標，`h`/`l` 挪它，`i` 就從它那裏插。
            //
            // Warning: **格子之間只有 `jk`**：`hl` 在框裏挪光標。
            //
            // 結果列表是例外：那裏 `h`/`l` 是摺起/打開一個檔，和文件樹、大綱說的
            // 「少一點/多一點」是同一件事；到頂了 `h` 出去，免得困在列表裏。
            PlaceCmd::CollapseEntry if self.search.field == Field::Results => {
                if !self.search.fold(true) {
                    let back = self.search.walk(true);
                    self.stand_on_and_look(back);
                }
            }
            PlaceCmd::ExpandEntry if self.search.field == Field::Results => {
                self.search.fold(false);
            }
            // **位置那一格是個四選一，所以 `hl` 在它上面是換檔**。那一格没有字可以挪光標，`hl` 也就没有別的事可做；而「這一格
            // 能換」本來就該用左右來說。
            //
            // Warning: **它永遠打不了字**：指定文件夾只能用命令進來，進來
            // 之後面板裏改不了，所以 `takes_text()` 在這一格上恆假。
            PlaceCmd::CollapseEntry | PlaceCmd::ExpandEntry
                if self.search.field == Field::Scope && !self.search.takes_text() =>
            {
                self.step_the_scope();
            }
            PlaceCmd::CollapseEntry => {
                let to = self.search.caret.saturating_sub(1);
                self.search.move_caret(to);
            }
            PlaceCmd::ExpandEntry => {
                let to = self.search.caret + 1;
                self.search.move_caret(to);
            }
            PlaceCmd::MoveLineDown => match self.search.field {
                // **走一步就看一眼**：正文跳到那一處、選區蓋上去，
                // 而鍵留在這裏。見 [`Self::show_hit`]。
                Field::Results => {
                    self.search.step(true);
                    self.show_hit();
                }
                _ => {
                    let next = self.search.walk(false);
                    self.stand_on_and_look(next);
                }
            },
            PlaceCmd::MoveLineUp => match self.search.field {
                // Warning: **到頂了就出去**，`k` 回到選項和輸入框。`step(false)` 在第
                // 0 條上飽和的話，列表是個進得去出不來的地方——`Tab` 走得出去，可没人會
                // 想到去按它。
                Field::Results if self.search.selected == 0 => {
                    let back = self.search.walk(true);
                    self.stand_on_and_look(back);
                }
                Field::Results => {
                    self.search.step(false);
                    self.show_hit();
                }
                _ => {
                    let back = self.search.walk(true);
                    self.stand_on_and_look(back);
                }
            },
            // **`Enter` 就是「再跑一遍」**：不在結果上（包括查詢框上）都是重搜；在結果
            // 上而文檔改過，先重搜再跳。改完正文回到面板按 `Enter`，名單不許還是舊的。
            //
            // Warning: **結果那一格上，過期了先跑、不跳**。屏幕上此刻寫着「按 Enter
            // 重新查找」，那 `Enter` 就照它說的做；而且正文動過之後，那一處的行號
            // 與位置都已經不準，跳過去多半落在別的字上。跑完名單是新的，再按一次
            // 纔去。
            //
            // Warning: **進編輯不缺入口**：`i` `a` `I` `A` `c` 和 `/` 六個；開關也不缺，
            // `1`–`7` 一個號碼一行。騰出 `Enter` 没有讓誰没路走。
            //
            // Warning: **空格翻不動開關**。面板裏光禿禿的空格是開空格選單——它在
            // `keys.rs` 那一層就被收走了，根本到不了這裏。
            PlaceCmd::OpenEntry
                if self.search.field == Field::Results && !self.search_is_stale() =>
            {
                self.go_to_hit();
            }
            PlaceCmd::OpenEntry => self.look_again(),
            PlaceCmd::GotoFileStart if self.search.field == Field::Results => {
                self.search.selected = 0
            }
            // Warning: **數的是行，不是命中**。`selected` 是 `rows()` 的下標，而跨檔的
            // 名單裏夾着檔名那幾行——四處命中分在三個檔裏是七行，數命中的話 `G` 跳到
            // 第 3 行，離底下還差三行。本文件那一檔裏没有檔名行，兩種數法一樣。
            PlaceCmd::GotoLastLine if self.search.field == Field::Results => {
                self.search.selected = self.search.rows().len().saturating_sub(1)
            }
            // A page of results, as a page of any list.
            PlaceCmd::PageDown | PlaceCmd::PageUp if self.search.field == Field::Results => {
                for _ in 0..Self::PAGE_IN_A_LIST {
                    self.search.step(name == PlaceCmd::PageDown);
                }
                self.show_hit();
            }
            _ => {}
        }
    }

    /// One key while the search panel has them and the box does not
    /// (`Mode::Normal`, the keys in the panel).
    pub(super) fn on_search_panel_key(&mut self, key: Key) {
        match key {
            // **The five switches are numbered, top to bottom**: in Normal a
            // switch is chosen by its key, not by moving onto it and pressing
            // Space. The number is drawn at the end of its row, so the panel says what to
            // press rather than asking anybody to remember it.
            //
            // Warning: **模糊 while 替換 is ticked does nothing**:
            // the row is drawn quiet, and a quiet row that still flipped would
            // be saying two things at once. `flip_switch` guards it.
            // **站在一個換不動的格子上按了改字的鍵**：位置那一格平常是四選一，
            // `i`/`a`/`d` 在它上面没有東西可改。
            //
            // Warning: **挪窩和打字分成兩個鍵**：`aci` 只在那一行纔用得上，`/` 從任何
            // 位置跳到搜索行但不進插入模式——`aci` 永遠只管「就地」，跨格子是 `/` 一個人
            // 的活。
            Key::Char('i' | 'a' | 'c' | 'I' | 'A' | 'd' | 'D' | 'C')
                if self.search.field == Field::Scope && !self.search.takes_text() =>
            {
                self.status = say!("search.scope-is-a-pick");
            }
            // **號碼就是從上往下數的行次**（`1`–`9`）。位置那一行是 `8`：它在「包含/
            // 排除」上面，和那三格合成「搜哪裏、搜哪些」一組，號碼也就接着往下排。
            Key::Char(ch) if ch.is_ascii_digit() && ch != '0' => {
                let nth = ch as usize - '1' as usize;
                if let Some(&which) = Field::SWITCHES.get(nth) {
                    self.flip_switch(which);
                }
            }
            // **`r` and `R` change things**, and only while the replace row
            // is showing — `:search` is for looking, `:replace` for changing,
            // and the panel says which it is.
            // Warning: **站錯地方一聲不吭**：光標不在結果上，提示行不寫 `r`（見
            // `hint.rs`），按了 `r` 也不必說什麼。「按了没反應的鍵讀者會以為自己記錯了」
            // 的前提是提示行上寫着它；不寫，它就是一個没綁的鍵，和別的没綁的鍵一樣不必
            // 解釋。
            Key::Char('r') if self.search.replacing && self.search.field == Field::Results => {
                match self.search.row() {
                    // Warning: **整個檔也要先問一句**，不只 `R`：`r` 站在檔名那一行上一聲
                    // 不吭就換掉整個檔的話——兩個鍵差一個 Shift，兩行差一個 `j`，而不問的
                    // 那一個標籤最短、最容易被窄窗口截掉。
                    // 緩衝區那一檔要連號一起記下來，見 `replace_file`——而那個號
                    // 就寫在這一行上（`Row::File` 自己帶着它；拿名字回頭去 `hits` 裏撈第一
                    // 條的話，兩份同名的草稿就撈錯）。
                    // Warning: **整個檔全換走中央那扇窗**，同 `R`：同一類動作一種形狀。
                    // 按鍵數一樣（都是一下 `y`），差的是**會不會真的讀它**——狀態欄那一行和
                    // 「已保存」共用一個位置，一天按過十幾次，手比眼睛快。中央窗是減速帶，
                    // 不是多一步。判準是「是不是整個檔全換」，不是「動得多不多」。
                    Some(crate::search_panel::Row::File {
                        path, buffer, hits, ..
                    }) => {
                        let name = path.display().to_string();
                        self.replace_this_file = Some((path, buffer));
                        self.query = Some(self.replace_file_query(hits, &name));
                    }
                    _ => self.replace_hit(),
                }
            }
            // Warning: **Only 「all of them」 asks first.** One hit and one file are
            // changes a reader is looking straight at; every file in a book is
            // not, and that is the one where a slip costs an afternoon.
            // **`u` 撤回剛纔那一次替換**。
            //
            // 換完鍵還在面板裏，而撤回的是正文——所以這個鍵得在這裏接住，否則讀
            // 者要先 `C-w` 出去、按 `u`、再走回來，而那一路上他站在名單的哪一條
            // 早就忘了。換完再看一眼那一行，覺得不對就按 `u`：這纔是「預覽」該有
            // 的樣子。
            Key::Char('u') if self.search.replacing => self.undo_the_replacement(),
            // Warning: **`R` 也只在名單那一邊活着**（同 `r`）。提示行
            // 上不寫它的時候，它就是一個没綁的鍵；名單空着也一樣。
            Key::Char('R')
                if self.search.replacing
                    && self.search.field == Field::Results
                    && !self.search.hits.is_empty() =>
            {
                // **問句要說清楚動的是幾個檔**：工作區範圍下 8 處散在 4 個檔裏，這句話
                // 不能和只改一個檔的時候一字不差。
                // Warning: **數的是 `files`，不是名單**。名單封頂
                // 500 條，而 `R` 動的是每一個有命中的檔；兩個數一分家，問句就在
                // 替一件和它說的不一樣的事徵求同意。
                self.replace_this_file = None;
                // **全換一律走「安全核驗」那一扇中央窗**。
                self.query = Some(self.replace_everything_query());
            }
            // **`F5` runs it again**, for a scope that does not run itself.
            Key::Char('F') if !self.search.scope.live() => self.search_now(),
            // **`/` 回搜索行：光標放末尾、框裏的字留着，可是不進 insert**。
            //
            // Warning: **挪窩和打字是兩個鍵**：`aci` 只在那一行纔用得上；`/` 從任何位置
            // 跳到搜索行但不進插入模式，要再按一下 `aci`。
            //
            // **為什麼要分開**：這扇面板有四個輸入框（查詢/換成/包含/排除）。
            // 要是 `aci` 也能跨格子回查詢框，站在「包含」裏就再也按不出「在包含
            // 裏插入」了——一個鍵答不了兩個問題。於是 `aci` 只管「就地」，跨格子
            // 歸 `/` 一個人；它送你到那一行，進不進去你自己說。
            //
            // Warning: **不照選擇器那一扇進 insert**：那邊只有一個框，所以「挪窩」和
            // 「打字」本來就是同一件事；四個框的面板上這個類比不成立。
            //
            // 也不「整條選中」（`ask`）：整格白底、看不見光標，看着既不像插入模式也不像
            // 光標在末尾。
            Key::Char('/') => self.search.stand_on(Field::Query),
            // `i` opens a box — this one if the keys are on one, the query
            // otherwise. The key that means 「type here」 everywhere else.
            // **框裏的 Normal 也編輯得了**：`d` 刪光標底下那一段，不必移到末尾、`i`
            // 進插入、再從後往前刪。
            //
            // Warning: **鍵全是正文裏同名同義的那幾個，一個都没新發明**：`d` 在正文裏
            // 刪選區，框裏光標壓着一個字，那就是那一個；`c` 刪了進插入；
            // `a`/`I`/`A` 是正文的三個入口。
            //
            // Warning: **`gh`/`gl` 和 `w b e` 没有搬進來**——它們是為一長行散文準備的，
            // 而這是個兩三個字的框；`A`/`I` 本來就把行首行尾這兩個去處帶上了。
            // 再說 `g` 在結果那一格已經是「到第一條」，在框裏當引導鍵要多引一套
            // 待決狀態。
            Key::Char('d') if self.search.takes_text() => {
                self.search.delete_here();
                self.after_editing_the_box();
            }
            Key::Char('D') if self.search.takes_text() => {
                self.search.delete_to_end();
                self.after_editing_the_box();
            }
            Key::Char('c') if self.search.takes_text() => {
                self.search.delete_here();
                self.after_editing_the_box();
                self.mode = Mode::Field;
            }
            Key::Char('C') if self.search.takes_text() => {
                self.search.delete_to_end();
                self.after_editing_the_box();
                self.mode = Mode::Field;
            }
            Key::Char('a') if self.search.takes_text() => {
                let to = self.search.caret + 1;
                self.search.move_caret(to);
                self.mode = Mode::Field;
            }
            Key::Char('I') if self.search.takes_text() => {
                self.search.move_caret(0);
                self.mode = Mode::Field;
            }
            Key::Char('A') if self.search.takes_text() => {
                let end = self.search.typed().chars().count();
                self.search.move_caret(end);
                self.mode = Mode::Field;
            }
            // Warning: **站在結果上按 `i` 不許靜悄悄跳回搜索框接着打字**：`server` 會
            // 變成 `serverXX`、名單變成「無結果」，而屏幕上一個字都没說。vi 用戶站在一條命中上第一個
            // 按的就是 `i`，他想的是「去那裏改」——那是 `Enter`。
            Key::Char('i' | 'a' | 'c' | 'I' | 'A' | 'd' | 'D' | 'C')
                if self.search.field == Field::Results =>
            {
                self.status = say!("search.that-edits-the-box");
            }
            // **站在打不了字的格子上，這六個先回查詢框，再照它們在框裏的意思辦**：
            // Normal 下任何位置都能用 `aci`/`ACI` 回到搜索框進插入，光標放到對應的位置。
            //
            // Warning: **不只 `i` 有這條退路**：`a`/`c`/`I`/`A`/`C` 掛着
            // `if takes_text()` 那道閘的話，站在「位置」那一行上按下去，屏幕一點反應
            // 都没有。
            //
            Key::Char('i') => {
                // Warning: **從光標那裏插，不跳到末尾**。`hl` 挪了
                // 半天光標，一按 `i` 又回末尾，那就是挪了白挪。光標出廠就在末尾，
                // 所以不挪的人感覺不出分別。
                if !self.search.takes_text() {
                    self.search.field = Field::Query;
                    self.search.caret = self.search.typed().chars().count();
                }
                self.mode = Mode::Field;
            }
            // `C-w` `q` `:` 和光禿禿的 `Space` 是每一扇面板都有的，不是這一扇
            // 的——見 `panel_command_in_common`。最後纔試，所以這一扇自己的鍵先贏。
            //
            // Warning: **接不住就往邊欄那一層再遞一手**。把回報值丟掉的話，`w`「寬窄」
            // 和 `R`「重讀」在這一扇裏是**啞的**——而狀態欄那一行照樣寫着「`w` 寬窄」。一個寫在屏幕上、按下去没反應的鍵，讀者只會以為自己記
            // 錯了（同 §5.12.39 那一族）。
            other => self.on_sidebar_table_key(other),
        }
    }

    /// 測試要擺一條命中進去——`search` 本身不是公開的。
    #[cfg(test)]
    pub(crate) fn search_for_test(&mut self) -> &mut crate::search_panel::Search {
        &mut self.search
    }

    /// **撥搜索的那幾個開關**——給管道那一邊用（`ye --grep`）。
    ///
    /// Warning: **管道那一邊不另寫一個 grep。** 它撥的就是面板撥的那一份狀態，跑的就是
    /// 面板跑的那一支（[`Editor::run_the_search`]）。另寫一份一定會和面板分岔——
    /// 手抄一份派發，照出來的就是另一個程序。
    pub fn search_mut(&mut self) -> &mut crate::search_panel::Search {
        &mut self.search
    }

    /// 照現在那幾個開關搜一趟，當場跑完（不經過「欠着、畫一幀再跑」那條路）。
    pub fn run_the_search(&mut self) {
        self.search_now();
    }

    /// 同上，可是**每找到一處就交出去一次**，不等整棵樹走完——同 rg，一邊搜一邊印。
    ///
    /// 回 `false` 就收攤。交出去的那些**不留在名單裏**——`search().hits` 跑完是空
    /// 的，`total`、`files`、`cut`、`skipped` 照常。
    pub fn run_the_search_into(&mut self, sink: &mut dyn FnMut(&Hit) -> bool) {
        self.search_now_into(Some(sink));
    }

    /// The highlighted hit, its line number, and where the match sits in it.
    ///
    /// Warning: **「換後」那一塊要它**，同 `fit_around`：那一塊畫的是「這一處換完
    /// 長什麼樣」，而要畫得出來就得先有這一處前後的字。
    ///
    /// **The text comes back untrimmed and the row does the fitting.** How
    /// much of it fits is a question about the window, and the window is the
    /// front end's to know; what the editor knows is which characters are
    /// around the match and which ones *are* the match. The range counts
    /// characters into the text handed back, so the row can pick the word out
    /// however it likes.
    fn hit_in_context(&self) -> Option<(usize, String, std::ops::Range<usize>)> {
        if self.search.field != Field::Results || self.search.broken {
            return None;
        }
        let side = self.panel_focus()?;
        if self.panel(side).map(|p| p.view()) != Some(crate::sidebar::View::Search) {
            return None;
        }
        let hit = self.search.here()?;
        // Warning: **命中不一定在眼前這個緩衝區裏，而這裏問的是眼前這一個。**
        // `:search .` 搜的是整個文件夾，命中帶着自己的檔（`Hit::file`）；拿一條
        // 第 6496 行的命中去問一份**只有一行**的 scratch，ropey 當場 panic。
        //
        // Warning: **行號也要夾。** 就算命中真在這一份裏，搜索是那一刻跑的，而之後
        // 刪掉幾段就能讓行號指到文件外面去。
        let rope = self.current_buffer().rope();
        if hit.file.is_some() || hit.line >= rope.len_lines() {
            // 別的檔（或者已經對不上了）：搜索當時抓下來的那一小段就是答案，
            // 而它本來就是為了「一欄放得下」裁過的。
            return Some((hit.line + 1, hit.excerpt.clone(), hit.mark.clone()));
        }
        // As many characters as a window is wide, centred on the match — far
        // more than the column can hold, which is the whole point.
        let line: String = rope.line(hit.line).chars().filter(|c| *c != '\n').collect();
        let chars: Vec<char> = line.chars().collect();
        // Warning: **偏移也要夾，不只是行號。** 上面那一句夾的是 `hit.line`，而
        // `hit.at` 是**搜索那一刻**的全文字符偏移——之後在命中上面刪掉一段，行號
        // 還落在文件裏而偏移已經不在這一行裏了。兩頭各壞一種：
        //
        // | `hit.at` 在哪 | 不夾的話 |
        // | --- | --- |
        // | 這一行**之後** | `from > to`，切片反着來，**當場 panic** |
        // | 這一行**之前** | `saturating_sub` 歸零，不崩，**摘出來的是錯的一段** |
        //
        // 例：`空格 /` 搜本檔、Esc `j` 進結果、`C-w` 回正文、在命中上面 `dd`、
        // `C-w` `j` 走回結果。
        //
        // 對不上就走**上面那條退路**：搜索當時抓下的那一小段。它本來就是為這件事
        // 存的，而一個「差不多對」的摘要比一個錯的摘要還難發現。
        let head = rope.line_to_char(hit.line);
        let Some(at) = hit.at.checked_sub(head).filter(|at| *at <= chars.len()) else {
            return Some((hit.line + 1, hit.excerpt.clone(), hit.mark.clone()));
        };
        let from = at.saturating_sub(AROUND);
        let to = (at + AROUND).min(chars.len());
        let mut text = String::new();
        if from > 0 {
            text.push('…');
        }
        // 前面那個省略號也佔一個字，反白從它之後數起。
        let lead = text.chars().count();
        text.extend(&chars[from..to]);
        if to < chars.len() {
            text.push('…');
        }
        // Warning: **命中本身可能比摘出來的這一段還長**（一條 `.*` 規則能匹配整行），
        // 所以尾巴要夾在摘出來的這一段裏，不能照 `hit.end` 直接算。
        let long = (hit.end - hit.at).min(to - at.min(to));
        let mark = lead + (at - from)..lead + (at - from) + long;
        Some((hit.line + 1, text, mark))
    }

    /// **「換後」那一塊要畫的三段**：這一處前後的文字、換下來的那一段在裏面的
    /// 位置、以及換上去的那一段。
    ///
    /// 面板那一欄窄，一行摘要放不下「從什麼變成什麼」，所以那件
    /// 事挪到名單底下一塊自己的地方去說，而那裏放得下更多上下文。
    ///
    /// `None` 的時候：没在替換、没站在一處命中上、或者「換」那一格是空的——三個
    /// 條件缺一，那幾行就還給名單。
    ///
    /// Warning: **換上去的那一段是算出來的，不是框裏那幾個字**：正則那一路的 `$1` 要
    /// 展開，不然預覽寫的和 `r` 換出來的不是同一個東西。
    pub fn replace_preview(&self) -> Option<(String, std::ops::Range<usize>, String)> {
        if !self.search.replacing || self.search.replace.is_empty() {
            return None;
        }
        let (_, text, mark) = self.hit_in_context()?;
        let look = self.looker()?;
        let was: String = text
            .chars()
            .skip(mark.start)
            .take(mark.end.saturating_sub(mark.start))
            .collect();
        let now = look.expand(&was, &self.replacement());
        Some((text, mark, now))
    }

    /// Flip one of the switches, and search again.
    ///
    /// **Which one is an argument**, not 「wherever the keys are」: the cursor
    /// does not stop on a switch at all — `1`–`7` press them and `j k` walk
    /// past them.
    fn flip_switch(&mut self, which: Field) {
        match which {
            Field::Case => self.search.case = self.search.case.next(),
            // **匹配模式三選一**：字面 → 正則 → 模糊 → 回字面。不是兩個獨立的勾——
            // 那樣「兩個都關」纔是默認，而那一檔没有名字。
            Field::Matching => {
                // Warning: **替換開着的時候轉不到模糊**：鬆的匹配蓋住讀者没打的字，
                // 「把它們全換掉」交出去的範圍他預測不了。那時只在 字面 和 正則 之間轉。
                let loose = !self.search.replacing;
                let (regex, fuzzy) = match (self.search.regex, self.search.fuzzy) {
                    (false, false) => (true, false),
                    (true, _) => (false, loose),
                    (false, true) => (false, false),
                };
                self.search.regex = regex;
                self.search.fuzzy = fuzzy;
            }
            // **中文匹配四態**：繁簡+拼音 → 繁簡 → 拼音 → 無。兩者在正則和模糊底下
            // 都接得上（`glyphs::widen_pattern` 與 `nearby` 的字形折疊）。
            //
            // Warning: **有一個例外，而且是有意留着的**：正則底下的 `[^書]` 折成
            // `[^[書书]]`，於是**配得更少**——`书` 不開這個開關配得上，開了反而配不上。
            // 允許繁簡本是為了多配，可這不算錯：**關掉這個開關是現成的出路**，而「類裏不折」
            // 會做出更怪的狀態——`[書]` 配不到 `书` 而光禿禿的 `書` 配得到，同一
            // 件事兩種寫法兩個答案。實測（草堆 `书書干乾x`）：`[^書]` 剩 干乾x，
            // `[^干]` 剩 书書x。
            Field::Chinese => {
                let (glyphs, pinyin) = match (self.search.glyphs, self.search.pinyin) {
                    (true, true) => (true, false),
                    (true, false) => (false, true),
                    (false, true) => (false, false),
                    (false, false) => (true, true),
                };
                self.search.glyphs = glyphs;
                self.search.pinyin = pinyin;
            }
            // Warning: **模糊底下它不起作用，也就翻不動**——畫灰的鍵按下去該什麼都不
            // 發生，不然它是在說兩句相反的話。和正則疊得起來，所以只問模糊。
            Field::Whole if !self.search.fuzzy => self.search.whole = !self.search.whole,
            Field::Whole => return,
            Field::Replacing => return self.flip_replacing(),
            // 位置不是一個勾，是四選一；按它的號碼就是「換一檔」。
            Field::Scope => return self.step_the_scope(),
            // **`7` 轉一格，四態**。範圍不走磁碟的時候它畫灰，
            // 按下去什麼都不發生——同 模糊 在替換底下那一條。方框裏列的是不搜哪些：
            // `[隱藏+忽略]`→`[隱藏]`→`[忽略]`→`[無]`。第一步放開的是忽略那一半
            // ——想找回來的多半是 `.gitignore` 擋掉的目錄，不是點文件。
            Field::Hidden if self.search.on_disk() => {
                (self.search.hidden, self.search.ignored) =
                    match (self.search.hidden, self.search.ignored) {
                        (false, false) => (false, true),
                        (false, true) => (true, false),
                        (true, false) => (true, true),
                        (true, true) => (false, false),
                    }
            }
            Field::Hidden => return,
            _ => return,
        }
        self.run_search();
    }

    /// **勾上「替換」就長出替換行**。
    ///
    /// Warning: **和 模糊 互斥，而勾這一個的時候把那一個關掉、畫灰**。理由是：鬆的匹配蓋住讀者没打的字，「把它們全
    /// 換掉」交出去的範圍他預測不了。和 `flip_switch` 裏 正則/完整匹配 壓掉 模糊
    /// 是同一個寫法——**要一個就把打架的那個放下**，而不是留一個按了不算數的勾。
    ///
    /// Warning: **關掉替換不會自動把 模糊 打開**：它本來就是關着的那一個，替下去再彈
    /// 回來是替讀者做了他没說過的決定。
    fn flip_replacing(&mut self) {
        // **一行三態**：關 → 字面替換 → 智能大小寫 → 回關。
        // 次序是定下來的：第二檔是出廠那一種（打什麼就寫什麼），按一下到的是平常
        // 要的，再按纔是特殊的。
        let (replacing, keep) = match (self.search.replacing, self.search.preserve_case) {
            (false, _) => (true, false),
            (true, false) => (true, true),
            (true, true) => (false, false),
        };
        let opening = replacing && !self.search.replacing;
        self.search.replacing = replacing;
        self.search.preserve_case = keep;
        if opening {
            self.search.fuzzy = false;
            self.search.replace.clear();
        }
        // 走到一個此刻不存在的格子上就没地方站了——替換行剛没，焦點若在它身上。
        if !self.search.replacing && self.search.field == Field::Replace {
            self.search.field = Field::Query;
        }
        self.run_search();
    }

    /// **框裏改完一個字之後**：邊打邊搜的那一格照樣邊改邊搜。
    ///
    /// 和 `on_field_key` 裏打字那一支同一條規矩——「位置」那一格是按了纔算，別的
    /// 兩格改一個字就重找一遍。
    fn after_editing_the_box(&mut self) {
        match self.search.scope.live() {
            true => self.run_search(),
            // Warning: **改了 包含/排除 不自己重走一趟磁碟**。那兩格
            // 只在走磁碟的範圍下打得了字，而磁碟那一趟是 `Enter` 的事。改了就
            // 記成過期，面板上那句「按 Enter」自己會出來。
            false => self.search.stale = true,
        }
    }

    /// **跑一遍，該walk盤的就walk盤**——`Enter` 的全部作用。
    ///
    /// 邊打邊搜的那一種（本文件）名單已經是新的，可還是照跑：`Enter` 在兩種範圍
    /// 下要做同一件事，而「這一種其實不必跑」是一句只有寫代碼的人纔知道的話。
    fn look_again(&mut self) {
        match self.search.scope.live() {
            true => self.run_search(),
            // Warning: **走磁盤那一趟不在這裏跑**：先記一筆，讓前端畫完
            // 一幀「正在找…」再回頭跑。見 `Editor::owed_search`。
            false => self.owed_search = true,
        }
    }

    /// 欠着的那一趟搜索還欠着嗎——問一次就算還了。
    pub fn take_owed_search(&mut self) -> bool {
        std::mem::take(&mut self.owed_search)
    }

    /// 欠着的那一趟，跑掉。
    pub fn run_owed_search(&mut self) {
        // **只有這一個入口走背景那一條**（§5.93）。
        //
        // Warning: **`search_now` 自己照舊同步**。没有主循環替它收的呼叫方多着——
        // 測試、`settle_search`、`ye --grep`——它們按完就要答案，而背景那一趟
        // 交回來的東西要有人每一幀去收。欠着那一條是前端專用的（前端先畫一幀
        // 「正在找…」再還），正好就是「有人收」的那一條。
        self.in_the_background = true;
        self.search_now();
        self.in_the_background = false;
    }

    /// 屏幕上要不要寫「正在找…」。
    pub fn is_scanning(&self) -> bool {
        self.owed_search
    }

    /// **欠着就當場還掉。** 給没有主循環的測試用。
    ///
    /// Warning: 前端不要用這一支：它跑的就是那件慢事，而前端的辦法是先畫一幀說「正在
    /// 找…」再跑（見 [`Editor::owed_search`]）。
    #[cfg(test)]
    pub fn settle_search(&mut self) {
        if self.take_owed_search() {
            self.run_owed_search();
            // **還要等它跑完**（§5.93）。`run_owed_search` 把走查
            // 交給旁邊那一趟，而這一支的全部意思就是「我現在就要答案」——没有
            // 主循環替它收，就地收到底。
            self.wait_for_the_search();
            return;
        }
        self.refresh_the_edited_file();
    }

    /// 等背景那一趟跑完，邊等邊收。給没有主循環的呼叫方用。
    pub fn wait_for_the_search(&mut self) {
        while self.still_searching() {
            if !self.collect_search_results() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }

    /// **正文改過之後，把改過的那一份重搜一遍**——只有那一份，免得白搜。
    ///
    /// 在主工作區改了什麼，側欄及時跟上，不必回側欄先按一下 `Enter` 刷新纔能再按
    /// `Enter` 跳轉。
    ///
    /// 每一幀畫之前問一次。Warning: **不是每一幀都做事**：指紋對得上就立刻回來，而指紋
    /// 是三個整數的比較。
    ///
    /// Warning: **改的是哪一份都算，不只是開搜索那一刻寫着的那一份**，不然從結果裏
    /// 跳進去改了字，別的結果就指到錯的位置。從名單上按**檔名**找那一段來換，而不是認準開頭那一段，所以
    /// 從結果裏跳進去的那一份改完也跟着更新。
    ///
    /// 走這條捷徑要兩個條件都成立，否則照舊掛着「按 Enter 重新查找」：
    ///
    /// 1. **鍵没有換過稿子**（`buffer` 没變）。換了的話那一下自己不是改動，見下面
    ///    「什麼都没改」那一段：戳跟着走，改動從新的那一份算起。
    /// 2. **動的只有眼前這一份**（`every` 的增量等於 `revision` 的增量）。別處也動
    ///    了就交給整趟重搜，它知道怎麼把別人的那幾段也擺對。
    pub fn refresh_the_edited_file(&mut self) {
        let Some(was) = self.search.looked_at else {
            return;
        };
        // `stale` 是「框裏的詞改了、而這個範圍不邊打邊搜」，那件事等 Enter。
        if self.search.stale || !self.search_panel_is_open() {
            return;
        }
        let now = self.search_mark();
        if now == was {
            return;
        }
        // **什麼都没改，只是鍵走到了另一份上**——戳跟着走。
        //
        // 改動次數之和没動，就是一個字都没改：換緩衝區（面板預覽、`␣w`、挑選器）
        // 本身不是改動，而戳要是留在上一份身上，接下來真的改一個字就被讀成「兩份
        // 都動過」，於是白白整趟重搜。
        if now.every == was.every {
            self.search.looked_at = Some(now);
            return;
        }
        let only_this_one = now.buffer == was.buffer
            && now.every.wrapping_sub(was.every) == now.revision.wrapping_sub(was.revision);
        if !only_this_one {
            return;
        }
        self.rescan_the_edited_one();
    }

    /// 把名單上**這一份**的那一段命中換成新的。
    ///
    /// 命中按檔分組，所以一份檔的命中是名單上連續的一段（[`Self::the_run_of`]）。
    /// Warning: **那一段不一定在開頭**：從結果裏跳進另一個檔改字，要換的是它自己那
    /// 一段。
    fn rescan_the_edited_one(&mut self) {
        // Warning: **緩衝區那一檔不走這條快路**。這一支拿 `the_open_one_in_scope()` 給
        // 新命中貼名字，而那一支先問 `search_root()`——緩衝區那一檔没有根
        // （`scan_every_buffer` 有意設成 `None`），走這條快路的話整段換上去的命中 `file` 和 `buffer` 全是 `None`：自己那幾處的檔頭變成
        // 一個空名字，而要是只剩自己那幾處，名單還會從樹悄悄塌成平的。
        //
        // 那一檔全在內存裏，重跑一趟不碰盤，所以直接重跑——比兩處各維護一套
        // 貼名字的規矩靠得住。
        if matches!(self.search.scope, Where::Buffers) {
            return self.search_now();
        }
        let Some(look) = self.looker() else { return };
        let (mine, counts) = self.the_open_one_in_scope();
        // **不在這一趟的範圍裏，改它就不關名單的事**——戳跟上就完了。整趟重搜在
        // 這裏是純粹的浪費：它要走一遍磁碟，而答案一定和現在這一份一模一樣。
        if !counts {
            self.search.looked_at = Some(self.search_mark());
            return;
        }
        let run = self.the_run_of(&mine);
        let was = run.clone().map_or(0, |r| r.len());
        let others = self.search.hits.len() - was;
        let (fresh, total) =
            self.scan_the_open_one(&look, &mine, self.search.most().saturating_sub(others));
        // 砍過就接不回去：後面漏了哪些没人知道。整趟重跑，它自己會把數擺對。
        //
        // `self.search.total - was` 是「別人一共有幾處」：名單没被砍過的時候，每一
        // 份檔擺出來的那一段就是它的全部，所以減得出來。砍過的話上一句先攔住了。
        let most = self.search.most();
        if self.search.total > most || total + (self.search.total - was) > most {
            return self.search_now();
        }
        // **站着的那一處，按它自己認回來**。
        //
        // Warning: 不許拿 `grew = 新的處數 - 舊的處數` 加到 `selected` 上——`selected`
        // 數的是**行**，行裏還有檔名那一種。眼前這一份從「一處都没有」變成「有」的
        // 那一下多出一行檔名，高亮就整個錯一行；反過來掉到零也一樣。
        //
        // 同重搜那一支（[`Self::look_again_and_stand_still`]），不按號碼放回去：記下那一處命中本身，擺完名單再找回來。
        let standing = self.the_hit_under_the_highlight();
        // **原地換，不搬家**：一份檔和它的命中不跳到名單最上方。一份檔本來在名單
        // 第幾段，改完還在第幾段；只有原先一處都没有的那一份是新的一段，它跟着
        // 整趟重搜的規矩擺在最前——那一趟也是先搜眼前這一份、再走磁碟。
        match run {
            Some(r) => drop(self.search.hits.splice(r, fresh)),
            None => drop(self.search.hits.splice(0..0, fresh)),
        }
        self.search.total = self.search.total - was + total;
        // **那張「有命中的檔」也要跟着**（見 [`crate::search_panel::Search::files`]）。
        // 在正文裏打出第一個「霜」來，這一份就該進那張表；刪掉最後一個，就該出
        // 去。不跟的話 `R` 要麼漏掉眼前這一份，要麼為一個早就没有命中的檔白開一
        // 趟——而問句數的也是那張表。
        let me = (mine, None);
        let had = self.search.files.iter().position(|one| one == &me);
        match (had, total > 0) {
            // 本來就在表上：原來第幾個，現在還是第幾個。
            (Some(_), true) => {}
            (Some(i), false) => drop(self.search.files.remove(i)),
            (None, true) => self.search.files.insert(0, me),
            (None, false) => {}
        }
        // 站在別人那一段上的時候，那一處原封不動，找回去就是原處；站在自己這一
        // 段裏的時候，那幾處剛被這一筆改動挪過，於是落在「它或它之後」的頭一處
        // 上——和換掉一處之後接着換下一處是同一條規矩。
        // 這一支是邊打邊搜那一路，高亮本來就站在一處命中上（`standing` 答得出來），
        // 所以第二個參數只是那條回退路上的起點。
        let stood_at = self.search.selected;
        self.stand_on_that_hit(standing, stood_at);
        self.search.looked_at = Some(self.search_mark());
    }

    /// **名單上屬於這一份檔的那一段**，`None` ＝ 它一處都没有。
    ///
    /// 命中是按檔一組一組擺進名單的（先眼前這一份，再走查一個檔一個檔地加），
    /// 所以同一個檔名的那幾處永遠是連續的一段——只重搜一份就是把這一段換掉。
    fn the_run_of(&self, mine: &Option<PathBuf>) -> Option<std::ops::Range<usize>> {
        let first = self.search.hits.iter().position(|hit| &hit.file == mine)?;
        let len = self.search.hits[first..]
            .iter()
            .take_while(|hit| &hit.file == mine)
            .count();
        Some(first..first + len)
    }

    /// **眼前這一份在這一趟裏算不算**，以及它在名單上叫什麼。
    ///
    /// 兩條路都要問這一句：整趟重搜（[`Editor::search_now`]）和只重搜這一份
    /// （[`Editor::rescan_the_edited_one`]）。Warning: **問成兩份就會留洞**——整趟那一邊
    /// 「不在那個根底下就不搜」而快路不的話，`:search 一個空文件夾` 報「無結果」，回
    /// 正文打一個字，它又報出兩處來。
    ///
    /// 兩條規矩：
    ///
    /// 1. **不在那個根底下就不算。** 範圍說的是「去哪裏找」，眼前這一份不在那裏
    ///    就不在那裏——helix 的 `global_search` 也只走 cwd。剝得掉前綴纔算在裏面；
    ///    不許 `unwrap_or(here)`，把整條絕對路徑當成名字接着用。
    /// 2. **包含/排除也篩它。** 這一份不走 `walk_prose`，不在這裏篩的話：打開着
    ///    `a.md`、包含那一格寫 `*.txt`，它的命中照樣在名單上，而框上寫着「只搜
    ///    .txt」。
    ///
    /// 没有名字的草稿不在此列（它哪個根底下都不在，而它是你正在寫的那一份）。
    fn the_open_one_in_scope(&self) -> (Option<PathBuf>, bool) {
        let root = self.search_root();
        let here = self
            .current_buffer()
            .path()
            .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
        let mine = match (&root, &here) {
            (Some(root), Some(here)) => here
                .strip_prefix(std::fs::canonicalize(root).as_deref().unwrap_or(root))
                .ok()
                .map(std::path::Path::to_path_buf),
            _ => None,
        };
        let outside = root.is_some() && here.is_some() && mine.is_none();
        let counts = !outside
            && match (&root, &here) {
                (Some(root), Some(here)) => self.sieve().is_none_or(|s| s.lets_through(root, here)),
                _ => true,
            };
        (mine, counts)
    }

    // ---- Changing what was found (#419 三) --------------------------------
    //
    // **The safety is the order, and it is the whole design.** There is no
    // project-wide substitute anybody can type blind: the pattern is the one
    // already in the box, its hits are already listed, and every change is
    // made **in a buffer** — not a byte reaches the disk until `:write-all`.
    // So `u` takes any one file back, `gn` walks them, and the moment a person
    // says yes is a moment they choose.

    /// `r` on a hit: change **that one**.
    fn replace_hit(&mut self) {
        let Some(hit) = self.search.here().cloned() else {
            return;
        };
        let Some(look) = self.looker() else { return };
        let with = self.replacement();
        match self.buffer_of(&hit) {
            // A read-only file is said to be one, not taken for a line that
            // changed since it was read.
            Some(index) if self.buffers[index].is_readonly() => {
                self.status = say!("readonly.refused");
            }
            Some(index) => {
                let done =
                    self.with_buffer(index, |ed| ed.swap_one(&look, &with, hit.line, hit.nth));
                if done {
                    self.replaced_in.clear();
                    self.remember_what_was_replaced(index, hit.file.as_deref(), 1);
                }
                match done {
                    true => self.after_replacing(1, 0),
                    // The line has fewer matches than it had when it was read:
                    // somebody has edited it since. Saying so beats changing
                    // whatever is in that position now.
                    false => self.status = say!("search.moved-on"),
                }
            }
            None => self.status = say!("search.moved-on"),
        }
    }

    /// `r` on a file header, and each step of `R`: change **every hit in one
    /// file**.
    /// `rel` 是名單上那個名字，`id` 是緩衝區那一檔記下的號——**有號就認號**。
    ///
    /// Warning: **不只認路徑。** 緩衝區那一檔的「名字」是標籤不是路徑，没有名字的
    /// 草稿更是字面的 `[scratch]`；拿它去 `buffer_for`，`open_file` 會給出一份**空的
    /// 新緩衝**（`Buffer::open` 對不存在的路徑回的是 `Ok` 加一條空繩），於是 `R`
    /// 換了 0 處、一聲不吭、還多出一個叫 `[scratch]` 的空檔。
    fn replace_file(&mut self, rel: Option<&Path>, id: Option<u64>) -> usize {
        let Some(look) = self.looker() else { return 0 };
        let with = self.replacement();
        let index = match id {
            Some(id) => self.buffers.iter().position(|b| b.id() == id),
            None => self.buffer_for(rel),
        };
        let Some(index) = index else {
            return 0;
        };
        if self.buffers[index].is_readonly() {
            self.replace_skipped += 1;
            return 0;
        }
        let done = self.with_buffer(index, |ed| ed.swap_all(&look, &with));
        if done > 0 {
            self.remember_what_was_replaced(index, rel, done);
        }
        done
    }

    /// **記下這一份換完之後的樣子**，給撤回那一下用（見
    /// [`crate::editor::Undone`]）。
    fn remember_what_was_replaced(&mut self, index: usize, shown: Option<&Path>, hits: usize) {
        let one = crate::editor::Undone {
            buffer: self.buffers[index].id(),
            depth: self.buffers[index].undo_depth(),
            hits,
            // Warning: **名字要和名單上那一行一樣**，不是緩衝自己的 `display_name`。
            // 「只撤銷這一個」那顆按鈕要和讀者眼前那一行對得上號，而名單上那一行
            // 寫的是搜索交出來的拼法。
            name: match shown {
                Some(path) => path.display().to_string(),
                None => self.buffers[index].display_name(),
            },
        };
        match self
            .replaced_in
            .iter_mut()
            .find(|had| had.buffer == one.buffer)
        {
            // 同一份在一批裏換第二次（`r` 一處、再 `R` 全部）：深度記新的那個，
            // 處數**加上去**——問的是「這一份一共換掉了幾處」。
            Some(had) => {
                had.depth = one.depth;
                had.name = one.name;
                had.hits += one.hits;
            }
            None => self.replaced_in.push(one),
        }
    }

    /// `R`: change every hit there is, once the reader has said yes.
    /// 那句「換不換」得到的是別的鍵：問的那個檔忘掉。
    pub(super) fn forget_the_file_it_asked_about(&mut self) {
        self.replace_this_file = None;
    }

    /// 那句「換不換」得到了 `y`：換問的是哪一批。
    pub(super) fn replace_what_was_asked(&mut self) {
        match self.replace_this_file.take() {
            Some((path, id)) => {
                self.replaced_in.clear();
                self.replace_skipped = 0;
                let done = self.replace_file(Some(&path), id);
                let skipped = std::mem::take(&mut self.replace_skipped);
                self.after_replacing(done, skipped);
            }
            None => self.replace_all_found(),
        }
    }

    /// **一批做多久就交還一次屏幕。** 八十毫秒是「看得出在動」和「每一幀的開銷
    /// 不白花」之間的那一檔：三千個檔那一趟畫出一百多幀，數字一路往上走。
    const REPLACE_SLICE: std::time::Duration = std::time::Duration::from_millis(80);

    /// **這麼少的檔一口氣做完**，不報進度也不多畫一幀。
    const REPLACE_IN_ONE_GO: usize = 32;

    /// **還在換嗎**——前端每一幀問一次，欠着就再做一批。
    ///
    /// Warning: **停下來等人答話的時候回 `false`**。欠着的那一批還在
    /// `owed_replace` 裏；這一句答的是「這一幀要不要再做一批」，不是「做完没有」。
    pub fn replacing_a_batch(&self) -> bool {
        self.owed_replace.is_some() && !self.replace_paused
    }

    /// **走到哪了**——`(已做幾個檔, 一共幾個, 這會兒動的那一個)`，前端每一幀問
    /// 一次。`None` ＝ 没在替換。
    ///
    /// 停下來等人答話的時候照樣答得出：那扇問句上寫着的數就是這一個。
    pub fn replace_progress(&self) -> Option<(usize, usize, String)> {
        let at = self.owed_replace?;
        let name = match self.replace_queue.get(at) {
            // 只寫檔名，不寫目錄——這一行底下就是進度條，而整條路徑會把它撐寬。
            Some((Some(path), _)) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned()),
            // 没有名字的那一份草稿——它只可能是眼前這一個。
            Some((None, _)) => self.current_buffer().display_name(),
            None => String::new(),
        };
        Some((at, self.replace_queue.len(), name))
    }

    /// **`Esc` 按在替換當中：先問一句**。
    ///
    /// 手上那一個檔已經做完了——一批是整檔整檔做的，所以停在兩批之間就是停在檔
    /// 與檔之間，没有一個檔換到一半。
    pub fn ask_whether_to_stop_replacing(&mut self) {
        let Some(at) = self.owed_replace else { return };
        if self.query.is_some() {
            return;
        }
        self.replace_paused = true;
        self.query = Some(crate::editor::Query {
            // 和替換那一扇、撤回那一扇同一個標題。
            title: say!("write.oversize-title"),
            body: say!("search.abort-what", at),
            choices: vec![
                crate::editor::Answer {
                    key: 'y',
                    label: say!("search.abort-keep"),
                },
                crate::editor::Answer {
                    key: 'u',
                    label: say!("search.abort-undo"),
                },
                crate::editor::Answer {
                    key: 'n',
                    label: say!("search.abort-go-on"),
                },
            ],
            what: crate::editor::Asking::AbortTheReplace,
            about: None,
            paths: Vec::new(),
        });
    }

    /// 答了那一問之後：`keep` ＝ 留着已經換掉的，否則全撤回。
    pub(super) fn stop_replacing(&mut self, keep: bool) {
        self.replace_paused = false;
        self.owed_replace = None;
        self.replace_queue.clear();
        self.finish_replacing();
        if !keep {
            self.take_the_replacement_back(None);
        }
    }

    /// 答了「繼續替換」。
    pub(super) fn go_on_replacing(&mut self) {
        self.replace_paused = false;
    }

    /// 做一小批，做完就回來；整批做完纔收尾。
    ///
    /// Warning: **這一支裏没有取消**。所以它不讀鍵，也不必管「做了一半
    /// 被打斷」——它要麼接着做，要麼做完。
    pub fn run_a_batch_of_replacing(&mut self) {
        let Some(mut at) = self.owed_replace else {
            return;
        };
        let files = std::mem::take(&mut self.replace_queue);
        let began = std::time::Instant::now();
        while at < files.len() {
            let (file, id) = files[at].clone();
            self.replace_tally += self.replace_file(file.as_deref(), id);
            at += 1;
            if began.elapsed() >= Self::REPLACE_SLICE {
                break;
            }
        }
        if at < files.len() {
            self.owed_replace = Some(at);
            self.replace_queue = files;
            return;
        }
        self.owed_replace = None;
        self.finish_replacing();
    }

    /// 一批替換走完（或者被中止）之後的收尾，兩條路共用。
    fn finish_replacing(&mut self) {
        // **換完要回到你出發的那一份。** `replace_file` 底下的 `buffer_for` 為了
        // 動一個還没打開的檔會真的 `open_file`，那一下就把 `current` 挪走了。
        if let Some(back) = self.buffer_with(self.replace_home) {
            if back != self.current {
                self.show_buffer(back);
            }
        }
        let done = std::mem::take(&mut self.replace_tally);
        let skipped = std::mem::take(&mut self.replace_skipped);
        self.after_replacing(done, skipped);
    }

    /// 中央那一扇「安全核驗」，或者 `None`（只動一個檔，狀態欄一行就夠）。
    ///
    /// **動一個以上的檔就走中央那一扇**：改動不止一個緩衝或檔就確認，兩個檔就彈。
    ///
    /// Warning: **閘不是「超過 10 個文件**而且**超過 100 處」**。那條線底下走的是
    /// 狀態欄上一行 `y`/`n`，而那一行按順手了就過去了——三個檔和一個檔的差別，正是
    /// 「看得見的那一處」和「看不見的那一本」的差別。
    /// **`r` 站在檔名那一行上：那一扇中央窗**。
    ///
    /// 標題與 `R` 那一扇同一個（「安全核驗」），正文是狀態欄上那一句——換的是窗，
    /// 不是話。落點也同一個：`Asking::ReplaceEverywhere` 的 `y` 走
    /// `replace_what_was_asked`，而要動哪一個檔早就記在 `replace_this_file` 上了。
    fn replace_file_query(&self, hits: usize, name: &str) -> crate::editor::Query {
        crate::editor::Query {
            title: say!("write.oversize-title"),
            body: say!("search.replace-file-sure", hits, name),
            choices: vec![
                crate::editor::Answer {
                    key: 'y',
                    label: say!("search.replace-all-go"),
                },
                crate::editor::Answer {
                    key: 'n',
                    label: say!("search.replace-all-no"),
                },
            ],
            what: crate::editor::Asking::ReplaceEverywhere,
            about: None,
            paths: Vec::new(),
        }
    }

    /// **重搜之後，把檔與檔的先後擺回讀者看慣的那個樣子**。
    ///
    /// 名單的次序是 `hits` 的次序（`rows()` 把連着的同一個檔歸成一組），而重搜一趟
    /// 之後剛動過的那個檔會竄到最前面——它開在緩衝區裏，從內存搜，先跑完。
    ///
    /// 穩定排序，所以：老次序裏有的照老次序，老次序裏没有的（新冒出來的檔）排在後
    /// 面、彼此之間照發現的次序。一個檔裏那幾處的先後一格不動。
    fn keep_the_old_file_order(&mut self, order: &[(Option<PathBuf>, Option<u64>)]) {
        if order.is_empty() {
            return;
        }
        let rank = |file: &Option<PathBuf>, buffer: Option<u64>| {
            order
                .iter()
                .position(|(f, b)| f == file && *b == buffer)
                .unwrap_or(usize::MAX)
        };
        self.search
            .hits
            .sort_by_key(|hit| rank(&hit.file, hit.buffer));
        self.search
            .files
            .sort_by_key(|(file, buffer)| rank(file, *buffer));
    }

    fn replace_everything_query(&self) -> crate::editor::Query {
        let files = self.search.files.len();
        let hits = self.search.total;
        // **一個檔也走中央那扇窗**：替換的確認都在中央彈窗。回 `None` 的話，本文件
        // 那一檔的 `R` 落到狀態欄上那一行小浮框——而站在檔名那一行上按 `r`（動的是
        // 同一批字）走的是中央窗，同一類動作兩種形狀。
        //
        // 一個檔的時候連話也和 `r` 那一扇同一句（「把 X 裏的 N 處全部換掉？」）：
        // 那時「全部」就是這一個檔，說檔名比說「1 個文件」準。
        if files <= 1 {
            return self.replace_file_query(hits, &self.the_only_file());
        }
        crate::editor::Query {
            // Warning: **和 `:w` 那一扇同一個標題**，因為它們是同一件事的兩個入口：
            // 「這一下動得比你想的多」。兩個標題會讓人以為是兩種東西。
            title: say!("write.oversize-title"),
            body: say!("search.replace-all-what", files, hits),
            choices: vec![
                crate::editor::Answer {
                    key: 'y',
                    label: say!("search.replace-all-go"),
                },
                crate::editor::Answer {
                    key: 'n',
                    label: say!("search.replace-all-no"),
                },
            ],
            what: crate::editor::Asking::ReplaceEverywhere,
            about: None,
            paths: Vec::new(),
        }
    }

    /// 名單上只有一個檔的時候，它叫什麼——沒有路徑的草稿報它在標籤上的名字。
    fn the_only_file(&self) -> String {
        match self.search.files.first() {
            Some((Some(path), _)) => path.display().to_string(),
            _ => self.current_buffer().display_name(),
        }
    }

    pub(super) fn replace_all_found(&mut self) {
        self.replaced_in.clear();
        // Warning: **按（名字, 號）一對去重，不是只按名字**。
        // 緩衝區那一檔裏兩份没有名字的草稿標籤都是 `[scratch]`，只按名字去重會
        // 把第二份整個漏掉。
        // Warning: **換完要回到你出發的那一份**。`replace_file` 自己是用
        // `with_buffer` 借位的，可它底下的 `buffer_for` 為了動一個還没打開的檔會真的
        // `open_file`——那一下就把 `current` 挪走了，而 `with_buffer` 記的「原來在哪」
        // 是挪過之後的。不回去的話，在第二十章寫到一半按個 `R`，人落在書裏最後一個
        // 被改到的檔上、光標在 1 行 1 列，而那個檔你從來没打開過。
        //
        // 這一批是一件事，一件事該在它開始的地方結束。改掉的那幾份都還開着（它
        // 們有没存的改動），只是不站在那裏。
        self.replace_home = self.current_buffer().id();
        self.replace_tally = 0;
        self.replace_skipped = 0;
        self.replace_queue = self.search.files.clone();
        // **一批一批地做，中間把屏幕還回去**。一個跑到底的 `for` 在三千個檔那一趟
        // 十幾秒裏屏幕完全靜止——看不出它在做事，也看不出還剩多少。
        //
        // 進度畫在剛纔問話的那一扇窗裏（`draw_replacing`）：那裏放得下一條槽和此刻
        // 動着的那個檔名，取消也在那裏。狀態欄不再說一遍——同一個數說兩遍，其中一遍
        // 還會被別的話蓋掉。
        self.owed_replace = Some(0);
        // **少到看不出來就別分批。** 分批的代價是多畫幾幀，而幾個檔的替換是幾毫秒
        // 的事——開一扇窗說「正在替換 0/3 個文件」再立刻關掉，只是閃一下。
        if self.replace_queue.len() < Self::REPLACE_IN_ONE_GO {
            // Warning: **要繞到底**：一批是按時間切的，三十一個檔也可能跨過八十毫秒。
            while self.owed_replace.is_some() {
                self.run_a_batch_of_replacing();
            }
        }
    }

    /// Change **one match on one line** of the buffer being worked on.
    ///
    /// Found again by running the pattern over the line as it stands, rather
    /// than by the offsets the hit carries: those were counted when the file
    /// was read, and the first change in a file moves every one after it.
    /// `false` when the line no longer holds that many matches.
    fn swap_one(&mut self, look: &Look, with: &str, line: usize, nth: usize) -> bool {
        let rope = self.current_buffer().rope();
        if line >= rope.len_lines() {
            return false;
        }
        let text: String = rope.line(line).chars().collect();
        let cuts = byte_cuts(&text);
        let Some(&(a, b)) = look.spans(&text).get(nth) else {
            return false;
        };
        let (Some(&b0), Some(&b1)) = (cuts.get(a), cuts.get(b)) else {
            return false;
        };
        let grown = look.expand(&text[b0..b1], with);
        let at = rope.line_to_char(line);
        let mut rebuilt = rope.to_string();
        let here = rope.char_to_byte(at);
        rebuilt.replace_range(here + b0..here + b1, &grown);
        self.write_whole(&rebuilt)
    }

    /// Change **every match** in the buffer being worked on; how many.
    ///
    /// Warning: **一行一行地問，和找的時候同一個問法**（不然會丟字）。名單上那些
    /// 命中是 [`Editor::scan_the_open_one`] **逐行**問出來的，磁碟那一趟也是逐行
    /// （`split_inclusive('\n')`），`r` 也是逐行。把整份稿子接成一條字符串再問一次
    /// `spans` 的話，`R` 回答的根本不是名單上那個問題：
    ///
    /// | 式子 | 名單說 | 整份問的話 `R` 做了 |
    /// | --- | --- | --- |
    /// | `霜[\s\S]*三` | 1 處（第三行的「霜三」） | **整份稿子換成一個 `X`**，15 字節剩 2 |
    /// | `甲\s*乙` | 1 處 | 2 處，而且把一個換行吃掉了 |
    /// | `^霜` | 3 處 | 1 處（没有 `(?m)`，`^` 只認整份的開頭） |
    ///
    /// 第一行是真的丟字：貪婪的 `*` 跨過換行，一口吃掉三行——而 `r` 在同一處做的是
    /// 對的事，同一個名單上 `r` 和 `R` 就給兩種答案。
    fn swap_all(&mut self, look: &Look, with: &str) -> usize {
        let rope = self.current_buffer().rope();
        let mut rebuilt = String::with_capacity(rope.len_bytes());
        let mut done = 0usize;
        for line in 0..rope.len_lines() {
            let text: String = rope.line(line).chars().collect();
            let spans = look.spans(&text);
            if spans.is_empty() {
                rebuilt.push_str(&text);
                continue;
            }
            let cuts = byte_cuts(&text);
            // **從後往前換。** 換上去的那一段和換下來的那一段不一樣長，從頭往後
            // 走會把這一行後面每一處的位置都推着走；倒着走，還没動到的那幾處位
            // 置一格不變。
            let mut row = text.clone();
            for &(a, b) in spans.iter().rev() {
                let (Some(&b0), Some(&b1)) = (cuts.get(a), cuts.get(b)) else {
                    continue;
                };
                row.replace_range(b0..b1, &look.expand(&text[b0..b1], with));
                done += 1;
            }
            rebuilt.push_str(&row);
        }
        if done == 0 {
            return 0;
        }
        match self.write_whole(&rebuilt) {
            true => done,
            false => 0,
        }
    }

    /// Put a rewritten document back, with the guards a `:s` gets.
    fn write_whole(&mut self, rebuilt: &str) -> bool {
        // Warning: The grid guard, for the same reason `:s` has it: a substitution
        // that changes how many cells a row has turns a 拆分表 into rubbish,
        // and it cannot be seen happening in a file nobody is looking at.
        if !self.search.reshape {
            if let Some(why) = self.replace_breaks_the_grid(rebuilt) {
                self.status = why;
                return false;
            }
        }
        // One snapshot per file, so `u` in that file takes the whole of this
        // back — not one match at a time.
        self.snapshot();
        let len = self.current_buffer().char_count();
        let done = self.without_cell_guard(|e| e.current_buffer_mut().rewrite(0..len, rebuilt));
        if !self.applied(done) {
            return false;
        }
        self.clamp_cursor();
        self.sel.set_anchor(self.sel.head());
        self.refresh_goal_column();
        true
    }

    /// Which buffer a hit is in, opening the file if it is not open yet.
    ///
    /// Warning: **緩衝區那一檔記的是號，不是路徑**——没有名字的草稿没有路徑可以回去，
    /// 而兩個草稿的名字是同一個 `[scratch]`。
    fn buffer_of(&mut self, hit: &Hit) -> Option<usize> {
        if let Some(id) = hit.buffer {
            return self.buffers.iter().position(|b| b.id() == id);
        }
        self.buffer_for(hit.file.as_deref())
    }

    /// The same, from a path relative to the search's root.
    fn buffer_for(&mut self, rel: Option<&Path>) -> Option<usize> {
        let Some(rel) = rel else {
            return Some(self.current);
        };
        let full = match &self.search.root {
            Some(root) => root.join(rel),
            None => rel.to_path_buf(),
        };
        let full = self.real_path(&full).unwrap_or(full);
        // Warning: **這一趟對每一個已開的緩衝問一次真名，所以它必須問得起**。`R` 每個
        // 檔叫一次這支，三千個檔就是四百五十萬次 `realpath`。「先按名字比、比不中再
        // 問」省不下來——比不中正是常態。真名問一次就記住（[`Editor::real_path`]），
        // 同一個 `R` **101 秒 → 73 秒**。
        if let Some(i) = self.buffers.iter().position(|b| {
            b.path().and_then(|p| self.real_path(p)).as_deref() == Some(full.as_path())
        }) {
            return Some(i);
        }
        // Warning: **盤上没有這個檔就別開**。`Buffer::open`
        // 對不存在的路徑回的是 `Ok` 加一條空繩——那是 `:open` 要的規矩（開一個
        // 新檔），在這裏卻是「名單上那個名字解錯了」被悄悄變成一份空緩衝。
        if !full.is_file() {
            self.status = say!("search.moved-on");
            return None;
        }
        // **Opened as a buffer, not rewritten on disk.** That is the whole of
        // why a change across a book is safe here.
        match self.open_file(&full) {
            Ok(()) => Some(self.current),
            Err(err) => {
                self.status = say!("buffer.cannot-open", full.display(), err);
                None
            }
        }
    }

    /// The pattern the panel is running, compiled — `None` if it will not.
    /// **這一問怎麼問**——找的時候問一次，換的時候拿同一支再問一次。
    ///
    /// Warning: **換那一步不自己編一個正則**（`Regex::new(&self.search_pattern())`），
    /// 不然**拼音和 模糊 找到的那幾處換不了**：`search_pattern` 只折字形，不折讀音
    /// 也不管「差不多」，`sifuqi` 當正則在「伺服器」那一行一個字都配不上，`r` 按下去
    /// 只報一句「那一處已經不在那裏了」——看着像文稿被人改過，其實是兩邊問的不是
    /// 同一個問題。
    ///
    /// `None` ＝ 式子寫壞了。
    /// **`/` 那一行通配開着時的 `Look`**。
    ///
    /// 和面板那一支同一套零件，只是式子來自參數而不是 `search.query`，而兩個開關
    /// 一起算開着——那一行只有一個鍵（`A-j`），分不開也不必分。
    ///
    /// 字形在**式子裏**折（`widen_pattern` 先解析再動手，`.`、`\d`、`^$`、括號一律
    /// 不碰），讀音是**另一組跨度**掛上去的，兩者疊得起來；模糊疊不上去——它是
    /// `How` 的另一臂，不是加在正則之上的東西。
    pub(super) fn wild_look(&self, pattern: &str) -> Option<Look> {
        let widened = crate::glyphs::widen_pattern(pattern)
            .filter(|wide| regex::Regex::new(wide).is_ok())
            .unwrap_or_else(|| pattern.to_string());
        let re = self.compile(&widened).ok()?;
        Some(Look {
            marks: Marks::of(&re),
            how: How::Pattern(re),
            said: crate::pinyin::atoms(pattern),
            keep_case: false,
            doubled: false,
            shapes: true,
            // `/` 的規矩：式子裏有大寫纔分大小寫。
            fold_case: !pattern.chars().any(char::is_uppercase),
        })
    }

    /// **`:s` 的 `y`／`j` 要的那個 `Look`**。
    ///
    /// 和 [`Self::wild_look`] 同一套零件，只是兩個開關分得開——那一行只有一個鍵，
    /// 這裏有旗標。式子用的是**穿好 `i` 旗標那一版**（`cased`），因為替換不走智
    /// 能大小寫，大小寫的話已經在上游說完了。
    pub(super) fn flagged_look(&self, cased: &str, pinyin: bool, glyphs: bool) -> Option<Look> {
        let body = match glyphs {
            true => crate::glyphs::widen_pattern(cased)
                .filter(|wide| regex::Regex::new(wide).is_ok())
                .unwrap_or_else(|| cased.to_string()),
            false => cased.to_string(),
        };
        let re = self.compile_exactly(&body).ok()?;
        Some(Look {
            marks: Marks::of(&re),
            how: How::Pattern(re),
            said: match pinyin {
                true => crate::pinyin::atoms(cased),
                false => None,
            },
            keep_case: false,
            doubled: false,
            shapes: glyphs,
            fold_case: false,
        })
    }

    pub(super) fn looker(&self) -> Option<Look> {
        // **拼音那一路切成一段一段地問**。只收「整條全是字母」的查詢的話，字母和
        // 漢字混不起來——`zhongguo很大`、`zhong国`、`di120` 一個都找不着，而真實的
        // 查詢幾乎都是混的。查詢裏一個字母都没有的
        // 時候它交 `None`：那就全是字面，問讀音是白跑一趟。
        // Warning: 正則開着也照跑：它自己走一趟，不往正則裏塞東西（不像簡繁異體）。
        // Warning: **「西文整詞匹配」開着的時候拼音那一路不跑**。那個開關說的是拉丁
        // 詞的詞邊界，而拼音那一路配的是漢字——漢語没有詞邊界可言，跑的話它**一條
        // 命中都不受 `--word` 管**：`xxalpha中xx` 在 `--word` 底下照樣中。兩個開關說的不是一件事，那就別讓一個悄悄繞過
        // 另一個。
        let said = match self.search.pinyin && !self.search.whole {
            true => crate::pinyin::atoms(&self.search.query),
            false => None,
        };
        let how = match self.search.fuzzy {
            true => How::Nearby {
                needle: self.search.query.chars().collect(),
                // **模糊底下簡繁異體照樣算數**，同挑選器——同一個開關一種行為。
                shapes: self.search.glyphs,
                fold: match self.search.case {
                    Case::Insensitive => true,
                    Case::Sensitive => false,
                    // The rule the page's own `/` follows: a capital is how
                    // you ask for case to matter.
                    Case::Smart => !self.search.query.chars().any(char::is_uppercase),
                },
            },
            false => How::Pattern(regex::Regex::new(&self.search_pattern()).ok()?),
        };
        Some(Look {
            how,
            marks: None,
            said,
            keep_case: self.search.preserve_case,
            doubled: !self.regex_on(),
            shapes: self.search.glyphs,
            fold_case: match self.search.case {
                Case::Insensitive => true,
                Case::Sensitive => false,
                // 式子那一路的規矩：查詢裏有大寫纔分大小寫。
                Case::Smart => !self.search.query.chars().any(char::is_uppercase),
            },
        })
    }

    /// Look again and say how it went. The offsets are all stale now.
    /// 重搜一趟，而**眼睛停在原處**。
    ///
    /// 記的是那一處命中本身，不是它排第幾。
    //
    ///
    /// 重搜一趟會 `selected = 0` 並且 `folded.clear()`（見 `search_now`），所以
    /// 重搜之後的行號和重搜之前**根本不是同一套**：折起來的檔全展開了，而剛換掉
    /// 的那一處自己也從名單上没了。照號碼放回去，高亮就落在一處讀者没看過的命中
    /// 上——而下一下 `r` 換的就是它。這是這個倉最貴的那一類：**改了一行人没看過
    /// 的字**。
    ///
    /// 撤回那一路也走這裏：撤完那一處**回來了**，於是「它或它之後的頭一處」正好
    /// 就是它自己。
    fn look_again_and_stand_still(&mut self) {
        let was = self.the_hit_under_the_highlight();
        // **高亮站在第幾行上**——`was` 答不出來的時候（站在檔名那一行上，`r` 換掉整
        // 個檔走的就是這一條）靠它。檔與檔的先後是復原過的，所以同一個行號現在指着
        // 的正是下一個檔。
        let stood_at = self.search.selected;
        // 折起來的那幾個檔也是讀者說過的話，重搜一趟不該把它們全掀開。
        let folds = self.search.folded.clone();
        // Warning: **名單上檔與檔的先後也是**。檔之間的次序是「誰先跑完誰先到」，而
        // 剛換過的那一個**已經開在緩衝區裏**——它是從內存搜的，不再讀盤，不恢復的話
        // 每換一處它就竄到名單最上面，讀者得再往下找剛纔的位置。
        //
        // 存一次、恢復一次，同上面那一行摺疊：重搜要換的是**還有哪幾處**，不是
        // 讀者看着的這張名單怎麼排。新冒出來的檔排在後面（老次序裏没有它）。
        let order = self.search.files.clone();
        match self.search.scope.live() {
            true => self.run_search(),
            false => self.search_now(),
        }
        self.search.folded = folds;
        self.keep_the_old_file_order(&order);
        self.stand_on_that_hit(was, stood_at);
        // Warning: **高亮挪了，編輯區也要跟着挪**，和高亮一致。`stand_on_that_hit`
        // 只設 `search.selected`，而名單裏走每一步用的 `stand_on_and_look` 是
        // 「站上去 ＋ 看一眼」兩句——少了第二句的話，換掉一處之後高亮落到下一處，
        // 而右邊那一半還停在剛換掉的地方，要預覽得先走開再走回來。
        if self.search.field == Field::Results {
            self.show_hit();
        }
    }

    /// 高亮那一行說的是哪一處命中——重搜之前問一次。
    ///
    /// 檔名那一行不算一處命中，所以答 `None`：那一行没有「它之後的頭一處」可說。
    fn the_hit_under_the_highlight(&self) -> Option<(Option<PathBuf>, usize, usize)> {
        self.search.row().and_then(|row| match row {
            crate::search_panel::Row::Hit(at) => self
                .search
                .hits
                .get(at)
                .map(|h| (h.file.clone(), h.line, h.column)),
            crate::search_panel::Row::File { .. } => None,
        })
    }

    /// 從 `at` 這一行往下數的頭一處命中（檔名那一行不算）。
    ///
    /// 後面一處都沒有了就退到**最後**一處——換掉的是名單上最末那個檔的時候，往下
    /// 沒有了，而回最頂上同樣是把人丟到他沒看過的地方。
    fn first_hit_from(&self, at: usize) -> Option<usize> {
        let hit = |row: &crate::search_panel::Row| matches!(row, crate::search_panel::Row::Hit(_));
        let rows = self.search.rows();
        rows.iter()
            .skip(at)
            .position(hit)
            .map(|i| i + at)
            .or_else(|| rows.iter().rposition(hit))
    }

    /// 站回那一處命中上去。
    ///
    /// 剛換掉的那一處已經不在名單上了，所以站的是**它原來那個位置之後**的頭一處
    /// ——換完一處接着換下一處，本來就是這個手勢。
    fn stand_on_that_hit(&mut self, was: Option<(Option<PathBuf>, usize, usize)>, stood_at: usize) {
        self.search.selected = match was {
            Some((file, line, column)) => self
                .search
                .rows()
                .iter()
                .position(|row| match row {
                    crate::search_panel::Row::Hit(at) => self
                        .search
                        .hits
                        .get(*at)
                        .is_some_and(|h| h.file == file && (h.line, h.column) >= (line, column)),
                    crate::search_panel::Row::File { .. } => false,
                })
                // 那個檔一處都不剩了：從**剛纔站的那一行**往下找，別回名單最頂上。
                .or_else(|| self.first_hit_from(stood_at))
                .unwrap_or(0),
            // Warning: **高亮站在檔名那一行上**（`r` 換掉整個檔走的就是這一條）。那個
            // 檔連它那幾行一起從名單上沒了，而檔與檔的先後是復原過的——所以同一個行號
            // 指着的正是下一個檔的第一處。答 `0` 的話，高亮跳回名單最頂上，要回剛纔的
            // 地方還得自己用 `j` 移動。
            None => self.first_hit_from(stood_at).unwrap_or(0),
        };
        self.search.selected = self
            .search
            .selected
            .min(self.search.rows().len().saturating_sub(1));
    }

    fn after_replacing(&mut self, done: usize, skipped: usize) {
        self.look_again_and_stand_still();
        // Warning: **一處都没換就不說話**：`R` 只在名單上有東西的時候
        // 纔畫得出來，所以 `done == 0` 是走不到的；真走到了也不必解釋。
        //
        // **Read-only files are named**: the question counts their hits, and an
        // answer two short with no reason would read as success.
        if skipped > 0 {
            self.status = say!("search.replaced-skipping", done, skipped);
        } else if done > 0 {
            self.status = say!("search.replaced", done);
        }
    }

    /// **站到某一格上，站到的要是結果名單就順手看一眼。**
    ///
    /// 走進名單的那一下和在名單裏走的每一下是同一件事：光是
    /// `jk` 那兩支加預覽的話，**第一條命中會是唯一看不見的那一條**——`j` 從
    /// 「搜」那一格走進名單，站的就是它。
    fn stand_on_and_look(&mut self, field: Field) {
        self.search.stand_on(field);
        if self.search.field == Field::Results {
            self.show_hit();
        }
    }

    /// **面板裏按 `u`**：撤回剛纔那一次替換，而動過一個以上的檔要先問一句（見
    /// [`crate::editor::Asking::UndoTheReplace`]）。
    fn undo_the_replacement(&mut self) {
        match self.replaced_in.len() {
            // 没有記在案的那一批：撤回當前這一份，和正文裏按 `u` 一樣。
            0 => {
                self.undo();
                self.after_replacing_undone(None);
            }
            // **一個檔不問**：那時「全部撤銷」和「只撤銷這一個」是同一顆按鈕。
            1 => self.take_the_replacement_back(None),
            _ => self.query = Some(self.undo_the_replace_query()),
        }
    }

    /// 中央那一扇「撤銷全部替換？」。
    fn undo_the_replace_query(&self) -> crate::editor::Query {
        let mut choices = vec![crate::editor::Answer {
            key: 'y',
            label: say!("search.undo-all-go"),
        }];
        // 眼前這一份在這一批裏，纔給「只撤銷這一個」。
        if let Some(name) = self.this_file_in_the_batch() {
            choices.push(crate::editor::Answer {
                key: 'o',
                label: say!("search.undo-all-one", name),
            });
        }
        choices.push(crate::editor::Answer {
            key: 'n',
            label: say!("search.undo-all-no"),
        });
        crate::editor::Query {
            // 和替換那一扇、`:w` 那一扇同一個標題：「這一下動得比你想的多」。
            title: say!("write.oversize-title"),
            body: say!(
                "search.undo-all-what",
                self.replaced_in.len(),
                self.replaced_in.iter().map(|one| one.hits).sum::<usize>()
            ),
            choices,
            what: crate::editor::Asking::UndoTheReplace,
            about: None,
            paths: Vec::new(),
        }
    }

    /// **你眼前這一份，如果它在這一批裏**——「只撤銷這一個」那顆按鈕寫的名字。
    ///
    /// Warning: **不是名單上高亮那一行**。換完 `after_replacing` 會把搜索重跑一遍，
    /// 而剛換掉的那幾處再也配不上那個式子——名單是空的（`hits=0 files=0`），没有
    /// 一行可指。而且它不是一直空：替換裏還含着
    /// 式子的時候（`霜` → `霜雪`）名單又滿了，於是那顆按鈕會時有時無，而「有没
    /// 有」取決於讀者根本没在想的一件事。
    ///
    /// `R` 換完把人送回出發那一份（`replace_home`），而那一份正是最可能想單獨要
    /// 回來的——你本來就在那一章裏寫着。不在這一批裏就不給那顆按鈕。
    pub(super) fn this_file_in_the_batch(&self) -> Option<String> {
        let id = self.current_buffer().id();
        self.replaced_in
            .iter()
            .find(|one| one.buffer == id)
            .map(|one| one.name.clone())
    }

    /// **撤回記在案的那一批**——`only` ＝ 只撤名字是它的那一份。
    ///
    /// Warning: **後來又改過的那幾份不動**。撤銷棧的深度對不上，就說明那一步撤銷不再
    /// 是那次替換，而是讀者自己寫的東西——不問的話 `R` 之後手打幾個字再按 `u`，撤掉
    /// 的是那幾個字，而屏幕上寫着「撤回了剛纔那次替換」。IntelliJ 攔的是同一件事。
    ///
    /// Warning: **撤不了的那幾份從案上劃掉，没撤的留着。** 「只撤銷這一個」之後別的幾份
    /// 還撤得回來，再按一下 `u` 就是。
    pub(super) fn take_the_replacement_back(&mut self, only: Option<u64>) {
        let batch = std::mem::take(&mut self.replaced_in);
        let mut keep: Vec<crate::editor::Undone> = Vec::new();
        let mut moved: Vec<String> = Vec::new();
        let mut back = 0usize;
        for one in batch {
            if only.is_some_and(|id| id != one.buffer) {
                keep.push(one);
                continue;
            }
            let Some(index) = self.buffer_with(one.buffer) else {
                continue;
            };
            if self.buffers[index].undo_depth() != one.depth {
                moved.push(one.name);
                continue;
            }
            // 逐份撤回，光標不動——`with_buffer` 只是借那一格站一下。
            self.with_buffer(index, |ed| ed.undo());
            back += 1;
        }
        self.replaced_in = keep;
        self.after_replacing_undone(Some(back));
        if !moved.is_empty() {
            self.query = Some(crate::editor::Query {
                title: say!("write.oversize-title"),
                // 名字接在那句話後面，一行一個。Warning: **不許寫進那張表**——它交出
                // 去的是檔案本身的切片，`\n` 到讀者眼前還是兩個字符
                // （`tests/suite/messages.rs` 的 `an_escape_is_not_a_thing_this_file_understands`
                // 攔的就是這個）。
                body: format!(
                    "{}\n{}",
                    say!("search.undone-but-changed"),
                    moved.join("\n")
                ),
                choices: vec![crate::editor::Answer {
                    key: 'y',
                    label: say!("search.undone-ok"),
                }],
                what: crate::editor::Asking::ReplaceUndoneInPart,
                about: None,
                paths: Vec::new(),
            });
        }
    }

    /// 撤回一次替換之後，名單要跟着回來——被換掉的那幾處又在了。
    fn after_replacing_undone(&mut self, files: Option<usize>) {
        // `undo` 自己說過一句話，而底下重跑一趟搜索可能把它蓋掉。
        let said = self.status.clone();
        self.look_again_and_stand_still();
        // **撤回也要出聲。** `r` 說「換掉 1 處」、`R` 說「換掉 8 處」，`u` 也要說——
        // 剛按錯一次 `R` 的人最需要聽見的就是這一句。
        // Warning: **没換過就別說換過**。面板裏按 `u`、而這一輪一處都没替換過，撤掉
        // 的其實是讀者自己上一筆改動；無條件寫「撤回了剛纔那次替換」的話，按 `u` 的
        // 人——正是慌了神的那個人——聽到的是另一件事。
        // Warning: **一處都没撤回就別說撤回了**：那一批全是後來又改過的
        // 檔，說話的是那扇窗，不是這一行。
        self.status = match files {
            None | Some(0) => said,
            Some(1) => say!("search.undone"),
            Some(n) => say!("search.undone-files", n),
        };
    }

    /// `Enter` on a row: fold a file, or go to a hit and hand the keys back.
    fn go_to_hit(&mut self) {
        // On a file header, `Enter` is what `h`/`l` are: open or shut.
        if let Some(crate::search_panel::Row::File { path, folded, .. }) = self.search.row() {
            let _ = self.search.fold(!folded);
            let _ = path;
            return;
        }
        self.remember_jump();
        if self.show_hit() {
            // **`Enter` 就是「我留在這兒」**——鍵交給正文。走到這一處是 `jk` 早就
            // 做過的事（[`Self::show_hit`]），這個鍵只多做這一件。
            //
            // 順帶把那一份釘住：它不再是「路過看一眼」的那一份，下一次預覽不許
            // 把它收走。
            self.search_preview = None;
            self.panel_focus = None;
        }
    }

    /// **走到這一處，鍵留在面板裏**——`jk` 每走一步都做這件事：在結果名單裏走，
    /// 編輯區跟着跳到對應的行，不按 `Enter` 就預覽得到。
    ///
    /// 開檔、滾過去、把選區蓋在那一處上。和 [`Self::go_to_hit`] 只差最後那一下
    /// ——交不交鍵。兩件事焊在 `Enter` 上的話，「我只想看一眼要不要換」必須先離開
    /// 面板，看完再走回來。
    ///
    /// 回 `false` ＝ 站着的那一行不是一處命中（檔頭，或者名單空着）。
    fn show_hit(&mut self) -> bool {
        let Some(hit) = self.search.here().cloned() else {
            return false;
        };
        // Warning: **A hit carries a file name even when it is in the file being
        // written** (it has to, or the tree could not group it), so 「another
        // file」 is a question about the path, not about whether there is one.
        let mine = self
            .current_buffer()
            .path()
            .and_then(|p| std::fs::canonicalize(p).ok());
        // Warning: **緩衝區那一檔記的是號，不是路徑**。那一檔 `search.root` 是 `None`
        // 而每一處都帶着一個標籤，按路徑認的話下面那張表把**每一處**都判成「在別的
        // 檔裏」——連你正在寫的這一份也算——然後拿
        // `[scratch]` 這個標籤去 `open_file`，開出一份空的新緩衝給你看。
        if let Some(id) = hit.buffer {
            match self.buffers.iter().position(|b| b.id() == id) {
                Some(i) if i == self.current => {}
                Some(i) => {
                    self.show_buffer(i);
                    let now = self.current_buffer().id();
                    self.let_go_of_the_search_preview(now);
                }
                // 面板開着的時候那一份被關掉了。
                None => {
                    self.status = say!("search.moved-on");
                    return false;
                }
            }
        }
        let elsewhere = match (&hit.file, &self.search.root, hit.buffer) {
            (None, _, _) => false,
            // 號已經把人送到那一份上了，offsets 也是從同一條繩上量的。
            (Some(_), _, Some(_)) => false,
            (Some(rel), Some(root), None) => std::fs::canonicalize(root.join(rel)).ok() != mine,
            (Some(_), None, None) => true,
        };
        // Another file has to be opened first — and if it cannot be, say so
        // rather than walking the cursor to that line of the wrong file.
        if elsewhere {
            let rel = hit.file.clone().unwrap_or_default();
            let full = match &self.search.root {
                Some(root) => root.join(&rel),
                None => rel,
            };
            // **開之前先問它本來開着没有**：本來就開着的那一份不是我們開的，走
            // 開的時候不許收走。
            let was_open = self.buffer_showing(&full).is_some();
            if let Err(err) = self.open_file(&full) {
                self.status = say!("buffer.cannot-open", full.display(), err);
                return false;
            }
            let now = self.current_buffer().id();
            self.let_go_of_the_search_preview(now);
            if !was_open {
                self.search_preview = Some(now);
            }
        }
        let rope = self.current_buffer().rope();
        // Warning: **A hit is placed by its line, not by its offset.** Those
        // offsets were counted in the text as it was read; the buffer may have
        // been edited since, and a stale offset would put the cursor in the
        // middle of a word somewhere else.
        //
        // Warning: **落在行首不算「指給人看」**：一本二十章的
        // 小說，每一章的第一處命中都只把光標放在那一行的開頭，那幾個字不反白，
        // 看圖的人自己找。行號靠不住而**這一行的文字是現成的**——所以在這一行上
        // 把同一個問題再問一遍，取第 `nth` 段，指到字上。問不出來纔退回行首。
        //
        // Warning: **眼前這一份也照這條規矩放**，不按 `at`/`end` 兩個偏移放——從結果
        // 裏跳進一個檔改過字之後，那兩個偏移就是前一刻的尺，標到空的位置上，別的結果
        // 也跳錯。兩條路合成一條，對錯就只有一種。
        let (at, end) = {
            let line = hit.line.min(rope.len_lines().saturating_sub(1));
            let head = rope.line_to_char(line);
            let text: String = rope.line(line).chars().collect();
            match self
                .looker()
                .and_then(|look| look.spans(&text).get(hit.nth).copied())
            {
                Some((a, b)) => (head + a, head + b),
                None => (head, head),
            }
        };
        self.sel.set_anchor(at);
        self.sel
            .set_head(motion::prev_grapheme(self.current_buffer().rope(), end.max(at)).max(at));
        self.extend = false;
        self.refresh_goal_column();
        // A hit off the page is shown in the middle, as helix's global search.
        self.centre_off_the_page();
        // **看一眼不是改一下**。
        //
        // 「名單還算不算數」問的是 [`Editor::search_mark`]，而那裏頭帶着**當前是
        // 哪一份緩衝**——所以面板自己為了預覽打開另一個檔的那一下，會被它自己讀成
        // 「稿子動過了」：走到第二個檔的命中上，標題就從「找到 2 處」變成「按 Enter
        // 重新查找」，而一個字都没改。
        //
        // 重新蓋一次戳是誠實的：這一下是面板自己做的，它知道自己什麼都没改。
        //
        // Warning: **只有「什麼都没改」纔蓋**。無條件蓋的話，在正文裏改過字之後回名單
        // 按一下 `j`，過期那件事就被抹掉了：標題從
        // 「按 Enter 重新查找」變回處數，而 `Enter`（「過期了先跑、不跳」那一條）
        // 也就不再先跑——跳過去落在改動前的那個位置上。改動次數之和没動纔是
        // 「什麼都没改」。
        let now = self.search_mark();
        if self
            .search
            .looked_at
            .is_none_or(|was| was.every == now.every)
        {
            self.search.looked_at = Some(now);
        }
        true
    }
}

/// A few characters either side of one match, and where the match is in them.
impl Editor {
    /// **把走查交給旁邊那一趟**（§5.93）。
    ///
    /// 跑在按鍵那一下上的話編輯器會停住，所以那一條有一道「最多三到五秒」的閘
    /// （`WALK_GRACE`）；這一條不需要——`uncapped` 那一格只對這條路為真，意思是
    /// 「不看錶」。
    ///
    /// Warning: **名單只往尾巴上加。** 走查一個檔一個檔走完，所以命中照檔的次序來，
    /// `rows()` 按那個次序分組——左欄那一行你站着的位置不會在腳底下挪。
    fn search_in_the_background(
        &mut self,
        root: std::path::PathBuf,
        mut sieve: crate::editor::Sieve,
        look: Look,
        unsaved: std::collections::HashMap<std::path::PathBuf, String>,
        here: Option<std::path::PathBuf>,
        going: std::sync::Arc<crate::editor::Progress>,
    ) {
        // **那兩道閘護的是畫面那條線程，而這一趟不在它上面**（§5.93）。
        // `Sieve::uncapped` 的文檔寫着理由：「走查跑在它上面，不封頂就是凍住」。這一趟
        // 不在它上面，封頂的話命令行四處，進編輯器只剩一兩處——差的就是那三到五秒。
        //
        // Warning: **只鬆走查這一邊。** 名單仍舊只留 `MOST`（500）條，那是另一格
        // （`Search::uncapped`），說的是「名單是拿來走的，没人走兩萬行」。
        sieve.uncapped = true;
        self.stop_searching();
        self.search_generation += 1;
        let generation = self.search_generation;
        let (say, heard) = std::sync::mpsc::channel();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mine = stop.clone();
        std::thread::spawn(move || {
            let mut stopped = false;
            let hunt = Hunt {
                sniff: sieve.uncapped,
                root: &root,
                look: &look,
                unsaved: &unsaved,
                here: here.as_deref(),
                going: &going,
            };
            let walked = walk_and_search(&hunt, &sieve, &mut stopped, &mut |found| {
                if mine.load(std::sync::atomic::Ordering::Relaxed) {
                    return false;
                }
                // 收的那一頭没了（編輯器關了，或者這一趟被頂掉了）就收攤。
                say.send((generation, found)).is_ok()
            });
            let _ = say.send((
                generation,
                Found::Done {
                    cut: walked.cut,
                    own_output: walked.own_output,
                },
            ));
        });
        self.searching = Some(crate::editor::Searching {
            generation,
            heard,
            stop,
            since: std::time::Instant::now(),
        });
    }

    /// 叫停跑着的那一趟（改查詢、關面板、再搜一次）。
    pub(super) fn stop_searching(&mut self) {
        if let Some(one) = self.searching.take() {
            one.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// **背景那一趟還在跑嗎**——右上角那個加號看它。
    pub fn still_searching(&self) -> bool {
        self.searching.is_some()
    }

    /// **這一趟走查什麼時候開跑的**，`None` ＝ 没在跑。
    ///
    /// 面板那個轉圈拿它算第幾格（`spinner::frame`）。走查跑在旁邊，而主循環每
    /// 四十毫秒醒一次收結果（[`Editor::searching_due_in`]）——所以這一處的圈是
    /// 真轉得起來的。
    pub fn searching_since(&self) -> Option<std::time::Instant> {
        self.searching.as_ref().map(|one| one.since)
    }

    /// **走查走到哪了**：看過幾個檔，此刻在看哪一個（§5.101）。
    ///
    /// 路徑是相對於搜索的根的，畫的人自己決定不夠寬時從哪一頭摺。走查還没開始
    /// （或者剛從頭數起）的時候路徑是空的。
    pub fn search_progress(&self) -> (usize, String) {
        (self.search_progress.looked(), self.search_progress.at())
    }

    /// 給命令行那一支：同一個格子，它自己開一條線程按自己的節拍讀。
    pub fn search_progress_cell(&self) -> std::sync::Arc<crate::editor::Progress> {
        std::sync::Arc::clone(&self.search_progress)
    }

    /// 主循環閒着的時候隔多久醒一次來收（和 `vcs_due_in` 那幾個同一條路）。
    pub fn searching_due_in(&self) -> Option<std::time::Duration> {
        self.searching
            .as_ref()
            .map(|_| std::time::Duration::from_millis(40))
    }

    /// **收一批回來**，每一幀叫一次。
    ///
    /// 回「名單變了没有」，前端拿它決定要不要重畫。
    pub fn collect_search_results(&mut self) -> bool {
        let Some(one) = self.searching.as_ref() else {
            return false;
        };
        let generation = one.generation;
        let most = self.search.most();
        let mut moved = false;
        let mut done = false;
        let mut first_hit = false;
        // 一次收一批就走，別把一幀的時間全花在這裏。
        for _ in 0..4096 {
            let Ok((which, found)) = one.heard.try_recv() else {
                break;
            };
            // 上一趟的殘響。
            if which != generation {
                continue;
            }
            moved = true;
            match found {
                Found::Hit(hit) => {
                    self.search.total += 1;
                    if self.search.hits.len() < most {
                        self.search.hits.push(hit);
                    }
                    first_hit = true;
                }
                Found::File(path) => self.search.files.push((Some(path), None)),
                Found::Done { cut, own_output } => {
                    self.search.cut = cut;
                    self.search.own_output = own_output;
                    done = true;
                }
            }
        }
        if done {
            self.searching = None;
        }
        // **第一處命中一到，就站上去**。
        //
        // `ye -GO 詞` 答應的是「進去鍵就在第一處命中上」，而命中現在是一條一條
        // 流進來的：開面板那一刻名單是空的，站無可站。所以這件事在這裏做——只在
        // 還没有人動過（停在第 0 行）而第 0 行又是個檔名的時候做，那一行上正文
        // 那半本來就是空的，站着也看不見東西。
        if first_hit && self.search.field == Field::Results && self.search.selected == 0 {
            let at = self
                .search
                .rows()
                .iter()
                .position(|row| matches!(row, crate::search_panel::Row::Hit(_)));
            if let Some(at) = at.filter(|&at| at > 0) {
                self.search.selected = at;
                self.show_hit();
            }
        }
        moved
    }
}

/// **走一遍盤，一個檔一個檔地搜**，邊走邊交（自由函數，§5.93）。
///
/// 自由函數是因為它要**同時**給兩邊用：`ye --grep` 那條路同步跑（印完就退），而面板
/// 那條路跑在一個線程上。裏面一個 `self` 都不許碰——所有要的東西都在參數上。
///
/// `each` 對每一處命中、以及每一個有命中的檔各叫一次；回 `false` 就收攤
/// （`ye --grep 霜 | head -2` 關掉讀的那一頭，接着走完整棵樹是白費）。
#[allow(clippy::too_many_arguments)]
/// 一趟走查從頭到尾共用的那幾樣東西。
///
/// 綁成一束，因為並行那一條要把它整個借給每一個工人——而且一支函數帶八個參數，
/// clippy 自己就說不過去。
#[derive(Clone, Copy)]
struct Hunt<'a> {
    /// 二進制要不要在這裏探頭——`uncapped` 那一趟走查不探了，見 `walk_inner`。
    sniff: bool,
    root: &'a std::path::Path,
    look: &'a Look,
    unsaved: &'a std::collections::HashMap<std::path::PathBuf, String>,
    here: Option<&'a std::path::Path>,
    going: &'a crate::editor::Progress,
}

/// **一個檔看一遍**，命中逐條交出去。回 `false` ＝ 收攤。
///
/// 單獨一支，因為並行那一條要在別的線程上叫它。裏面一個
/// `self` 都没有，拿的全是共享的引用——這正是它搬得動的原因。
fn look_in_one_file(
    hunt: &Hunt<'_>,
    path: &std::path::Path,
    each: &mut dyn FnMut(Found) -> bool,
) -> bool {
    let Hunt {
        sniff,
        root,
        look,
        unsaved,
        here,
        going,
    } = *hunt;
    // 在這裏探頭（並行那一條上就是每雙手自己探自己的）。
    if sniff && crate::editor::looks_binary(path) {
        return true;
    }
    // Not twice: the one being written was searched from memory.
    //
    // Warning: **`canonicalize` 直接叫，不走 `real_path`**。那一支帶
    // 記憶而記憶掛在 `self` 上。這裏一個檔只問一次，記不記憶差得不多。
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if Some(full.as_path()) == here {
        return true;
    }
    // **Against the real root when the spelt one does not match** (CI on
    // Windows): the runner's temp dir is a short `RUNNER~1` name while the walk
    // hands back long ones, so the prefix would never match and every hit
    // would be printed absolute. Canonicalised only on that failure, so the
    // common case costs nothing.
    let shown = match path.strip_prefix(root) {
        Ok(rel) => rel.to_path_buf(),
        Err(_) => std::fs::canonicalize(root)
            .ok()
            .and_then(|real| {
                full.strip_prefix(&real)
                    .ok()
                    .map(std::path::Path::to_path_buf)
            })
            .unwrap_or_else(|| path.to_path_buf()),
    };
    // **Say where we are before reading it**, not after: the file about to
    // be read is the one the reader is waiting on.
    going.looking_at(&shown);
    let mut at = 0usize;
    let mut found = 0usize;
    let mut stopped = false;
    // Warning: **這一份永遠是空的**，而且必須是：`take_the_line` 的 `most` 給
    // `None` 它就一條都不留——命中已經從 `each` 交出去了，留在這裏是第二份。
    // 封頂歸呼叫方管（它纔知道這一趟留不留名單、留幾條）。
    let mut unkept: Vec<Hit> = Vec::new();
    let mut give = |hit: &Hit| each(Found::Hit(hit.clone()));
    let mut sink: Option<&mut dyn FnMut(&Hit) -> bool> = Some(&mut give);
    match unsaved.get(&full) {
        // **改過而没存盤的那幾份從内存裏讀。** Unsaved work is work, and a
        // search that could not see it would send a reader to a line that
        // no longer says that.
        Some(text) => {
            for (line, text) in text.split_inclusive('\n').enumerate() {
                if !take_the_line(
                    look,
                    &shown,
                    text,
                    line,
                    None,
                    &mut at,
                    &mut found,
                    &mut unkept,
                    &mut sink,
                    &mut stopped,
                ) {
                    break;
                }
            }
        }
        // **一行一行地讀，整個檔不進內存**。搜索本來就是
        // **逐行**做的（式子配不過換行），所以按行流着讀一個字的語義都不改。
        // 壞的字節當場換成替代字符，不丟整個檔；二進制那些早在走查裏按 NUL
        // 攔掉了（`looks_binary`）。
        None => {
            let Ok(file) = std::fs::File::open(path) else {
                return true;
            };
            let mut reader = std::io::BufReader::new(file);
            let mut raw = Vec::new();
            let mut line = 0usize;
            loop {
                raw.clear();
                match std::io::BufRead::read_until(&mut reader, b'\n', &mut raw) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let text = String::from_utf8_lossy(&raw);
                if !take_the_line(
                    look,
                    &shown,
                    &text,
                    line,
                    None,
                    &mut at,
                    &mut found,
                    &mut unkept,
                    &mut sink,
                    &mut stopped,
                ) {
                    break;
                }
                line += 1;
            }
        }
    }
    // **有命中就記一筆，不管名單還放不放得下**（見 `Search::files`）。
    if found > 0 && !each(Found::File(shown)) {
        return false;
    }
    !stopped
}

/// 幾雙手——**一個檔一雙**，誰先跑完誰先交。
///
/// 量出來的（一個 `-uu` 的倉，239,125 個檔、38 GB）：`rg -j1` 34.2 秒、`rg` 全核
/// 5.1 秒，單線程的走查 36 秒——**追平了 rg 的單線程**，差的七倍全在這裏。走查那一層自己留在主線程上（光走名字 2.37 秒），與工人並行地跑，所以
/// 它不是地板。
fn hands() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(16)
}

/// **頭幾個檔照舊一個一個來**，名單的次序因此是穩的。
///
/// 一部書是幾十個檔，一棵代碼樹是二十三萬個。前者走查一趟本來就不到一眨眼，拆給
/// 十四雙手省不出什麼，而**次序穩**是真金白銀：名單每回都長一個樣，測試也不必
/// 繞開「誰先跑完」。後者在這幾個檔上花的時間可以忽略不計。
///
/// 所以不是「大樹纔並行」那種要先數一遍的判準——走到第幾個就知道第幾個。
const ONE_BY_ONE_FIRST: usize = 256;

fn walk_and_search(
    hunt: &Hunt<'_>,
    sieve: &crate::editor::Sieve,
    stop: &mut bool,
    each: &mut dyn FnMut(Found) -> bool,
) -> crate::editor::Walked {
    let root = hunt.root;
    let hands = hands();
    if hands <= 1 || *stop {
        return crate::editor::walk_prose(root, sieve, &mut |path| {
            if *stop {
                return;
            }
            if !look_in_one_file(hunt, path, each) {
                *stop = true;
            }
        });
    }
    // **一個檔整批交出來**，所以同一個檔的幾處命中永遠挨在一起、按行號——名單
    // 仍舊只往尾巴上加，左欄那一行不會在腳底下挪。變的只有**檔與檔之間**的先後：
    // 過了 [`ONE_BY_ONE_FIRST`] 之後是誰先跑完誰先到（同 rg 的缺省）。
    let quit = std::sync::atomic::AtomicBool::new(*stop);
    // ⚠ **通道要在 `scope` 外面宣告**：工人借的東西得比那一圈活得久，而在閉包裏
    // 宣告的活不到那時候（借用檢查當場就說了）。
    //
    // 工作那一頭有閘：隊列滿了走查自己等一等，不然二十三萬個路徑全排在內存裏。
    let (hand_out, take) = std::sync::mpsc::sync_channel::<std::path::PathBuf>(hands * 4);
    let take = std::sync::Mutex::new(take);
    // 交回來那一頭不設閘：設了就可能主線程在發、工人在交，兩頭都等着。
    let (say, heard) = std::sync::mpsc::channel::<Vec<Found>>();
    // 筆按人數發完，原本那一支當場扔掉——不扔，收那一頭就永遠等得到下一批。
    let mut pens: Vec<std::sync::mpsc::Sender<Vec<Found>>> =
        (0..hands).map(|_| say.clone()).collect();
    drop(say);
    let walked = std::thread::scope(|team| {
        for say in pens.drain(..) {
            let take = &take;
            let quit = &quit;
            team.spawn(move || loop {
                if quit.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let Ok(path) = ({
                    let held = take.lock().expect("the queue");
                    held.recv()
                }) else {
                    break;
                };
                let mut batch = Vec::new();
                let mut keep = |one: Found| {
                    batch.push(one);
                    true
                };
                let more = look_in_one_file(hunt, &path, &mut keep);
                if !batch.is_empty() && say.send(batch).is_err() {
                    break;
                }
                if !more {
                    quit.store(true, std::sync::atomic::Ordering::Relaxed);
                    break;
                }
            });
        }
        // 主線程走查，順帶把交回來的收掉——`each` 只在這一條線程上叫，所以呼叫方
        // 那個閉包不必是 `Send`。
        // 一支明寫的函數，不是閉包：閉包會把 `each` 借走，而走查那一支也要用它。
        fn pass(
            heard: &std::sync::mpsc::Receiver<Vec<Found>>,
            wait: bool,
            each: &mut dyn FnMut(Found) -> bool,
            quit: &std::sync::atomic::AtomicBool,
        ) {
            loop {
                let got = match wait {
                    true => heard.recv().ok(),
                    false => heard.try_recv().ok(),
                };
                let Some(batch) = got else { break };
                for one in batch {
                    if !each(one) {
                        quit.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                if !wait {
                    break;
                }
            }
        }
        let mut seen = 0usize;
        let walked = crate::editor::walk_prose(root, sieve, &mut |path| {
            if quit.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            seen += 1;
            // 頭幾個就在這條線程上看完，順序與單線程逐字相同。
            if seen <= ONE_BY_ONE_FIRST {
                if !look_in_one_file(hunt, path, each) {
                    quit.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                return;
            }
            if hand_out.send(path.to_path_buf()).is_err() {
                quit.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            }
            pass(&heard, false, each, &quit);
        });
        // 走完了，隊列關上，工人自己收攤；剩下的收齊。
        drop(hand_out);
        pass(&heard, true, each, &quit);
        walked
    });
    *stop = quit.load(std::sync::atomic::Ordering::Relaxed);
    crate::editor::Walked {
        cut: walked.cut || *stop,
        own_output: walked.own_output,
    }
}

/// 背景那一趟交回來的東西（§5.93）。
#[derive(Debug, Clone)]
pub(crate) enum Found {
    /// 一處命中。
    Hit(Hit),
    /// 一個**有**命中的檔，照走到的次序。
    File(std::path::PathBuf),
    /// 走完了（或者被叫停了）。
    Done {
        cut: bool,
        own_output: Option<String>,
    },
}

/// **一行，問一遍，命中當場交出去** —— 流式搜索的那一格。
///
/// 回 `false` ＝ 收攤（讀的人走了）。`most` 是 `None` 的時候名單不留，只數數並往
/// `sink` 裏交——管道那一邊就是這一檔。
///
/// Warning: **往檔中間插函數，先看一眼插點上面是不是屬性。** 插在這幾行和 `fn`
/// 之間的話，`#[allow]` 落到新的那一支頭上，這一支一個都没有，clippy 報「10 個參數」。
#[allow(clippy::too_many_arguments)]
fn take_the_line(
    look: &Look,
    shown: &std::path::Path,
    text: &str,
    line: usize,
    most: Option<usize>,
    at: &mut usize,
    total: &mut usize,
    hits: &mut Vec<Hit>,
    sink: &mut Option<&mut dyn FnMut(&Hit) -> bool>,
    stop: &mut bool,
) -> bool {
    // 換行符不進式子，見 [`crate::editor::line_body`]：不然 `--grep 'o$' --regex` 一處
    // 都找不到，而 `grep -n 'o$'` 找得到。`at` 數的仍舊是整行。
    let (body, _) = crate::editor::line_body(text);
    for (nth, (start, end)) in look.spans(body).into_iter().enumerate() {
        *total += 1;
        let hit = excerpt(Some(shown.to_path_buf()), body, *at, start, end, line, nth);
        if let Some(s) = sink.as_deref_mut() {
            if !s(&hit) {
                *stop = true;
            }
        }
        if most.is_some_and(|most| hits.len() < most) {
            hits.push(hit);
        }
    }
    *at += text.chars().count();
    !*stop
}

fn excerpt(
    file: Option<PathBuf>,
    text: &str,
    line_at: usize,
    start: usize,
    stop: usize,
    line: usize,
    nth: usize,
) -> Hit {
    let chars: Vec<char> = text.chars().collect();
    let from = start.saturating_sub(AROUND);
    let to = (stop + AROUND).min(chars.len());
    let mut excerpt = String::new();
    if from > 0 {
        excerpt.push('…');
    }
    let lead = excerpt.chars().count();
    excerpt.extend(chars[from..to].iter().filter(|c| **c != '\n'));
    if to < chars.len() {
        excerpt.push('…');
    }
    Hit {
        file,
        line,
        column: start,
        nth,
        buffer: None,
        at: line_at + start,
        end: line_at + stop,
        mark: lead + (start - from)..lead + (stop - from),
        excerpt,
    }
}

/// **What the panel is looking for** — a pattern, or 「nearly these characters」.
///
/// One type because the two passes over the prose (the buffer in memory, then
/// the files on the disk) must ask the same question; they were two copies of
/// a `find_iter` loop, and a second way to search would have made them two
/// copies of a `match`.
pub(super) struct Look {
    /// 字面那一路：一個正則，或者「差不多是這幾個字」。
    how: How,
    /// Where vim's `\zs` and `\ze` stand in the pattern, when it has them.
    marks: Option<Marks>,
    /// 換上去的那一段要不要跟着原文的大小寫。見 [`Field::PreserveCase`]。
    keep_case: bool,
    /// **拼音那一路**，`None` ＝ 不跑（開關關着，或者查詢不全是字母）。
    ///
    /// Warning: **它是加出來的，不是替掉的**：兩種命中合並。
    /// 搜 `hello` 的人要的是文稿裏那個 `hello`，而搜 `shuzhai` 的人要的是「書齋」
    /// ——兩種都給，讀者自己認得出哪一條是他要的。
    said: Option<Vec<crate::pinyin::Atom>>,
    /// **換上去那一段裏的 `$` 被加倍過**——`replacement()` 在非正則那一路加的，
    /// 好讓 `caps.expand` 把它還原成一個。
    ///
    /// Warning: **還原不一定輪得到 `expand`**。拼音那一路的命
    /// 中不是正則配上的（`spans` 把兩路合並了），所以 `expand` 走的是「原樣用」
    /// 那一支，不還原的話加倍的 `$` 就那麼進了稿子：查 `shuzhai`、換成 `US$100`，
    /// 得到的是 `US$$100`；同一個詞打「書齋」去查卻是對的。所以那一支也要自己還原一次。
    doubled: bool,
    /// 簡繁異體算不算同一個字——拼音那一路裏那幾個漢字問的就是它（`zhong国` 配
    /// 不配得上「中國」）。字面那一路自己在式子裏折（`widen_pattern`）。
    ///
    /// Warning: **跟着面板那個開關走**，不是一律折：關掉「繁簡」的人要的就是不折。
    shapes: bool,
    /// 大小寫要不要緊——拼音那一路**照字面**配的那一段問它（`Alpha中` 中不中
    /// `alpha中`）。讀音那一半天生不分大小寫：讀音表是小寫的，而打 `ZhongGuo`
    /// 的人想的不是另一個查詢。
    ///
    /// Warning: 這一路要是一律折大小寫，`--case-sensitive` 對混着寫的查詢就是死的。
    fold_case: bool,
}

/// 字面那一路怎麼問。
pub(super) enum How {
    /// A regular expression, flags and all (`search_pattern`).
    Pattern(Regex),
    /// The 模糊 switch: [`crate::nearby`], which counts in characters.
    Nearby {
        needle: Vec<char>,
        fold: bool,
        shapes: bool,
    },
}

impl Look {
    /// **一條光禿禿的式子**——不折字形、不問讀音，就是這個正則本身。
    ///
    /// `/` 與 `:s` 在通配關着的時候拿它：**同一支掃描器、同一個 `spans`**，而答案
    /// 與拿裸正則掃的逐字相同。這一支存在的理由就是「別為關着的那一半另留一條路」
    /// ——開關彼此解耦，搜索面板、`/` 與 `:s` 一樣。
    pub(super) fn plain(re: Regex) -> Look {
        Look {
            marks: Marks::of(&re),
            how: How::Pattern(re),
            keep_case: false,
            said: None,
            doubled: false,
            shapes: false,
            fold_case: false,
        }
    }

    /// **換上去的那一段**，`matched` 是換下來的那一段。
    ///
    /// Warning: **`$1` 只有正則那一路認得。** 拼音和 模糊 没有分組可以展開，那兩路換
    /// 的就是字面——而讀者在那兩種模式下也寫不出一個有分組的式子。
    pub(super) fn expand(&self, matched: &str, with: &str) -> String {
        let grown = match &self.how {
            How::Pattern(re) => match re.captures(matched) {
                Some(caps)
                    if caps
                        .get(0)
                        .is_some_and(|m| m.start() == 0 && m.end() == matched.len()) =>
                {
                    let mut out = String::new();
                    caps.expand(with, &mut out);
                    out
                }
                // 這一處是拼音那一路配上的（`spans` 把兩路合並了），正則配不上它。
                _ => self.undoubled(with),
            },
            _ => self.undoubled(with),
        };
        match self.keep_case {
            true => follow_the_case_of(matched, &grown),
            false => grown,
        }
    }

    /// **The replacement for each match at byte spans `picks` of `line`** —
    /// [`Self::expand`], reading each match in its line, in order, walking
    /// the line once rather than once a match: on a long line with many
    /// matches the walk is what costs.
    ///
    /// A pattern with `\zs` or `\ze` matched more than the text it
    /// replaces, so its groups are found again in the line, not in the
    /// matched text alone; `$0` is the text replaced, as vim's `&` is.
    pub(super) fn expand_each(
        &self,
        line: &str,
        picks: &[(usize, usize)],
        with: &str,
    ) -> Vec<String> {
        let (How::Pattern(re), Some(marks)) = (&self.how, &self.marks) else {
            return picks
                .iter()
                .map(|&(from, to)| self.expand(&line[from..to], with))
                .collect();
        };
        let walked = marks.walk(re, line);
        let mut next = 0;
        picks
            .iter()
            .map(|&(from, to)| {
                // Both run in the order of the line, so the match a pick names
                // is at or after the last one found.
                let found = walked[next..]
                    .iter()
                    .position(|&(_, a, b)| (a, b) == (from, to));
                let Some(caps) = found.map(|i| {
                    next += i + 1;
                    &walked[next - 1].0
                }) else {
                    return self.expand(&line[from..to], with);
                };
                let mut grown = String::new();
                caps.expand(&marks.renumbered(with, &line[from..to]), &mut grown);
                match self.keep_case {
                    true => follow_the_case_of(&line[from..to], &grown),
                    false => grown,
                }
            })
            .collect()
    }

    /// `caps.expand` 没跑到的時候，自己把加倍的 `$` 還原回來。見 [`Look::doubled`]。
    fn undoubled(&self, with: &str) -> String {
        match self.doubled {
            true => with.replace("$$", "$"),
            false => with.to_string(),
        }
    }

    /// **The first match tried at or after byte `at` of `text`**, as
    /// `(tried, start, end)` in bytes: where the try began, and the text the
    /// match replaces, which `\zs` and `\ze` can set apart from it. The text
    /// before `at` is still read as context, so `^` and `\b` answer as they
    /// would in a walk from the start. A look that is not one pattern reads
    /// from `at` alone.
    pub(super) fn find_from(&self, text: &str, at: usize) -> Option<(usize, usize, usize)> {
        match (&self.how, &self.marks, &self.said) {
            (How::Pattern(re), None, None) => re
                .find_at(text, at)
                .map(|m| (m.start(), m.start(), m.end())),
            (How::Pattern(re), Some(marks), None) => {
                let caps = re.captures_at(text, at)?;
                let whole = caps.get(0)?;
                let start = marks
                    .starts
                    .iter()
                    .rev()
                    .find_map(|&i| caps.get(i))
                    .map_or(whole.start(), |m| m.start());
                let end = marks
                    .ends
                    .iter()
                    .rev()
                    .find_map(|&i| caps.get(i))
                    .map_or(whole.end(), |m| m.start());
                Some((whole.start(), start, end.max(start)))
            }
            _ => {
                let rest = &text[at..];
                let &(a, b) = self.spans(rest).first()?;
                let cut = |n: usize| at + rest.char_indices().nth(n).map_or(rest.len(), |(i, _)| i);
                let start = cut(a);
                Some((start, start, cut(b)))
            }
        }
    }

    /// Where it is found in one line, as **character** ranges within it.
    ///
    /// Warning: **兩路合並之後要排序去重**：`excerpt` 按這個次序編號（`nth`），而讀者
    /// 看見的是一行一行往下走的單子。同一段被兩路都配上，只算一條。
    pub(super) fn spans(&self, text: &str) -> Vec<(usize, usize)> {
        let mut chars = CharCount::new(text);
        let mut out = match (&self.how, &self.marks) {
            (How::Pattern(re), Some(marks)) => marks
                .walk(re, text)
                .into_iter()
                .map(|(_, a, b)| (chars.at(a), chars.at(b)))
                .collect(),
            (How::Pattern(re), None) => re
                .find_iter(text)
                .map(|m| (chars.at(m.start()), chars.at(m.end())))
                .collect(),
            (
                How::Nearby {
                    needle,
                    fold,
                    shapes,
                },
                _,
            ) => {
                let hay: Vec<char> = text.chars().collect();
                crate::nearby::spans(&hay, needle, *fold, *shapes)
            }
        };
        if let Some(said) = &self.said {
            let also = crate::pinyin::spans_cased(text, said, self.shapes, self.fold_case);
            if !also.is_empty() {
                out.extend(also);
                out.sort_unstable();
                out.dedup();
            }
        }
        out
    }
}

/// The name every group standing for vim's `\zs` begins with
/// ([`with_match_marks`]); `\ze`'s is [`END_MARK`].
const START_MARK: &str = "yumete_zs";
const END_MARK: &str = "yumete_ze";

/// **vim's `\zs` and `\ze` written as groups the regex crate reads**: each
/// becomes an empty group of its own, whose place in a match is where the
/// match starts or ends ([`Marks`]). The pattern means what it meant
/// otherwise — `\z` alone is the regex crate's end of text, so `\zs` and
/// `\ze` matched nothing before — and a `\zs` inside `[…]`, or after a
/// backslash that is itself escaped, stays as it is.
pub(super) fn with_match_marks(pattern: &str) -> std::borrow::Cow<'_, str> {
    if !pattern.contains("\\z") {
        return std::borrow::Cow::Borrowed(pattern);
    }
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::with_capacity(pattern.len() + 16);
    // How deep in `[…]` the scan is; a `]` first in a class is a literal.
    let mut class = 0usize;
    let mut class_opened_at = None;
    let mut marks = 0usize;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' if i + 1 < chars.len() => {
                let next = chars[i + 1];
                let mark = match (class, next, chars.get(i + 2)) {
                    (0, 'z', Some('s')) => Some(START_MARK),
                    (0, 'z', Some('e')) => Some(END_MARK),
                    _ => None,
                };
                match mark {
                    Some(name) => {
                        out.push_str(&format!("(?P<{name}{marks}>)"));
                        marks += 1;
                        i += 3;
                    }
                    None => {
                        out.push(c);
                        out.push(next);
                        i += 2;
                    }
                }
                continue;
            }
            '[' => {
                class += 1;
                class_opened_at = Some(out.len() + 1);
                out.push(c);
                if chars.get(i + 1) == Some(&'^') {
                    out.push('^');
                    i += 1;
                    class_opened_at = Some(out.len());
                }
            }
            ']' if class > 0 && class_opened_at != Some(out.len()) => {
                class -= 1;
                out.push(c);
            }
            _ => out.push(c),
        }
        i += 1;
    }
    std::borrow::Cow::Owned(out)
}

/// **Where a match begins and ends when the pattern says so** (vim's `\zs`
/// and `\ze`, [`with_match_marks`]): the groups that stand for them, and
/// the pattern's own groups, which a replacement numbers without them.
#[derive(Debug, Clone)]
pub(super) struct Marks {
    starts: Vec<usize>,
    ends: Vec<usize>,
    groups: Vec<usize>,
}

impl Marks {
    /// The marks in a compiled pattern; `None` when it has none.
    pub(super) fn of(re: &Regex) -> Option<Marks> {
        let mut marks = Marks {
            starts: Vec::new(),
            ends: Vec::new(),
            groups: Vec::new(),
        };
        for (i, name) in re.capture_names().enumerate().skip(1) {
            match name {
                Some(name) if name.starts_with(START_MARK) => marks.starts.push(i),
                Some(name) if name.starts_with(END_MARK) => marks.ends.push(i),
                _ => marks.groups.push(i),
            }
        }
        (!marks.starts.is_empty() || !marks.ends.is_empty()).then_some(marks)
    }

    /// **The matches in one line as vim walks them**, in bytes: each try
    /// starts where the last match ended — its end as the marks set it — or
    /// one character on from an empty one, and none starts at the line's
    /// end after a match (vim's `searchit` with `cpoptions` `c`). A mark
    /// set twice counts where it was set last.
    pub(super) fn walk<'t>(
        &self,
        re: &Regex,
        text: &'t str,
    ) -> Vec<(regex::Captures<'t>, usize, usize)> {
        let mut out = Vec::new();
        let mut at = 0;
        while at <= text.len() && (out.is_empty() || at < text.len()) {
            let Some(caps) = re.captures_at(text, at) else {
                break;
            };
            let Some(whole) = caps.get(0) else { break };
            let start = self
                .starts
                .iter()
                .rev()
                .find_map(|&i| caps.get(i))
                .map_or(whole.start(), |m| m.start());
            let end = self
                .ends
                .iter()
                .rev()
                .find_map(|&i| caps.get(i))
                .map_or(whole.end(), |m| m.start());
            let end = end.max(start);
            at = match end > start {
                true => end,
                false => match text[start..].chars().next() {
                    Some(c) => start + c.len_utf8(),
                    None => text.len() + 1,
                },
            };
            out.push((caps, start, end));
        }
        out
    }

    /// A replacement's `$1`, `${2}` renumbered past the marks' groups, and
    /// `$0` as the text the match replaces.
    pub(super) fn renumbered(&self, with: &str, replaced: &str) -> String {
        let mut out = String::with_capacity(with.len());
        let mut rest = with;
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            if let Some(after) = rest.strip_prefix('$') {
                out.push_str("$$");
                rest = after;
                continue;
            }
            let (name, after, braced) = match rest.strip_prefix('{') {
                Some(inner) => match inner.find('}') {
                    Some(close) => (&inner[..close], &inner[close + 1..], true),
                    None => ("", rest, false),
                },
                None => {
                    let len = rest
                        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .unwrap_or(rest.len());
                    (&rest[..len], &rest[len..], false)
                }
            };
            match name.parse::<usize>() {
                Ok(0) => out.push_str(&replaced.replace('$', "$$")),
                Ok(n) => {
                    if let Some(real) = self.groups.get(n - 1) {
                        out.push_str(&format!("${{{real}}}"));
                    }
                }
                Err(_) if name.is_empty() => out.push('$'),
                Err(_) if braced => out.push_str(&format!("${{{name}}}")),
                Err(_) => {
                    out.push('$');
                    out.push_str(name);
                }
            }
            rest = after;
        }
        out.push_str(rest);
        out
    }
}

/// **Characters before a byte offset of one text**, counted on from the
/// last offset asked, so the matches of a line, asked in order, cost the
/// line once rather than once a match.
pub(super) struct CharCount<'t> {
    text: &'t str,
    byte: usize,
    chars: usize,
}

impl<'t> CharCount<'t> {
    pub(super) fn new(text: &'t str) -> Self {
        CharCount {
            text,
            byte: 0,
            chars: 0,
        }
    }

    /// The characters before byte `at`, a character boundary.
    pub(super) fn at(&mut self, at: usize) -> usize {
        if at < self.byte {
            (self.byte, self.chars) = (0, 0);
        }
        self.chars += self.text[self.byte..at].chars().count();
        self.byte = at;
        self.chars
    }
}

/// 每一個字在一串文字裏的字節位置，末尾多一格（第 `n` 個字 ＝ `cuts[n]..cuts[n+1]`）。
///
/// 一次算好，省得每換一處都從頭數一遍——一本書裏幾百處，逐處數就是平方。
fn byte_cuts(text: &str) -> Vec<usize> {
    text.char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect()
}

/// **換上去的那一段，跟着換下來的那一段寫**。
///
/// 三檔，同 VS Code 的 `AB`：原文**全大寫**就全大寫、**首字母大寫**就首字母大
/// 寫、別的照打的寫。判的是換下來那一段，不是整行。
///
/// Warning: **没有一個字母就原樣交回去。** 漢字没有大小寫，所以中文那一路走到這裏
/// 什麼都不做——這個開關對它是空的，而不是會出怪事。
fn follow_the_case_of(was: &str, now: &str) -> String {
    let letters: Vec<char> = was.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return now.to_string();
    }
    if letters.iter().all(|c| c.is_uppercase()) && letters.len() > 1 {
        return now.to_uppercase();
    }
    if letters[0].is_uppercase() && letters.iter().skip(1).all(|c| !c.is_uppercase()) {
        let mut out = String::new();
        let mut chars = now.chars();
        if let Some(head) = chars.next() {
            out.extend(head.to_uppercase());
        }
        out.push_str(chars.as_str());
        return out;
    }
    now.to_string()
}
