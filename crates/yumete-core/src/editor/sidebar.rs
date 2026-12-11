//! The sidebar, the pickers, and the clipboard (#94).
//!
//! One column down the side showing files, buffers, the outline or the
//! dictionary; the pickers that open over it; and the copy/paste that the
//! front end has to be asked for, because a terminal cannot read the
//! clipboard by itself.

use super::*;
use yumete_cjk::actions::PlaceCmd;

/// One of the screen's regions: an editing window, or a sidebar. The word
/// for either, because one key (`C-w w`) walks both kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Window(crate::window::WindowId),
    Side(crate::sidebar::Side),
}

/// **What a pushed list was built from**: the parts of the editor its rows
/// are a function of, compared to see whether they are stale.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Built {
    /// The 大綱: this buffer at this revision, read as this markup, this deep.
    Outline {
        buffer: u64,
        revision: u64,
        syntax: crate::syntax::Syntax,
        levels: Option<usize>,
    },
    /// The buffer list: which one is current, and every buffer's id, `+` and
    /// name folded into one number.
    Buffers { current: usize, roster: u64 },
}

impl Editor {
    // ---- The side panels (Feature #94, #293) -------------------------------

    /// **Which slot a panel lives in — and yumete decides, not the reader**
    /// (#293).
    ///
    /// Readers cannot move a panel to the other side: a fixed place keeps the
    /// model small and stable, with fewer ways to go wrong. So this is a fact
    /// about the panel, not a field: 文件、緩衝、大綱、搜索 on the left, 信息
    /// on the right — it is 「what is this」, and it follows the eye rather
    /// than pushing the manuscript to the right.
    ///
    /// Warning: **`Tab` walks only the views that share a slot**
    /// (`Editor::cycle_view`): the motion belongs to the column, not to the
    /// list of views.
    pub fn side_of(&self, panel: crate::sidebar::Panel) -> crate::sidebar::Side {
        use crate::sidebar::{Panel, Side};
        match panel {
            Panel::Files | Panel::Buffers | Panel::Outline | Panel::Search | Panel::Links => {
                Side::Left
            }
            Panel::Info => Side::Right,
        }
    }

    /// Which slot a view opens in.
    pub(super) fn side_for(&self, view: crate::sidebar::View) -> crate::sidebar::Side {
        self.side_of(view.into())
    }

    /// `Tab` in a slot: the next view **that lives in this slot**, wrapping.
    ///
    /// A slot with one view in it has nowhere to go, and says so rather than
    /// looking broken.
    pub(super) fn cycle_view(&mut self, side: crate::sidebar::Side, back: bool) {
        let Some(here) = self.panel(side).map(|p| p.view()) else {
            return;
        };
        let mine: Vec<crate::sidebar::View> = crate::sidebar::View::ALL
            .into_iter()
            .filter(|&v| self.side_for(v) == side)
            .collect();
        if mine.len() < 2 {
            self.status = say!("sidebar.only-view-on-this-side");
            return;
        }
        let at = mine.iter().position(|&v| v == here).unwrap_or(0);
        let n = mine.len();
        let next = mine[match back {
            true => (at + n - 1) % n,
            false => (at + 1) % n,
        }];
        if let Some(panel) = self.panel_mut(side) {
            panel.show(next);
        }
        self.refresh_sidebar();
    }

    /// The panel in that slot, for the front end to draw.
    pub fn panel(&self, side: crate::sidebar::Side) -> Option<&crate::sidebar::Sidebar> {
        self.panels[side as usize].as_ref()
    }

    /// The same, to be moved about in.
    pub(super) fn panel_mut(
        &mut self,
        side: crate::sidebar::Side,
    ) -> Option<&mut crate::sidebar::Sidebar> {
        self.panels[side as usize].as_mut()
    }

    /// **這一側的邊欄此刻擺着哪一種信息**，`None` ＝ 那一格不是信息、或者它空着。
    ///
    /// Warning: **它只問，不存**（#426）：另存一份記錄就會與那一扇面板對不上。
    /// 信息是一扇面板，裏面擺哪一種由 [`Editor::info_now`] 算，這一支只是把「那一格是
    /// 信息嗎」和「該擺哪一種」兜在一起。
    pub fn info_in_this_sidebar(&self, side: crate::sidebar::Side) -> Option<crate::sidebar::Info> {
        (self.panel(side).map(|p| p.view()) == Some(crate::sidebar::View::Info))
            .then(|| self.info_now())
            .flatten()
    }

    /// **光標走開了、鍵也不在它身上，那一份字典就不再作數**——當場丟掉。
    ///
    /// 走開再回到這個字，它不該再出現：那一則是問出來的，問題已經過去了。同
    /// [`Editor::forget_a_hover_nobody_is_looking_at`]，在派鍵**之前**掃。
    pub(super) fn forget_a_dictionary_nobody_is_reading(&mut self) {
        if self.dictionary.is_none() || self.dictionary_live() {
            return;
        }
        self.dictionary = None;
        self.dictionary_query = None;
        self.dictionary_anchor = None;
    }

    /// **字典那一問還算不算數**（#215）。
    ///
    /// 光標還在問的那個字上就算，鍵在那一格裏也算——那時光標本來就不動，而一份
    /// 二十八欄的拆分表要讀得到底。
    fn dictionary_live(&self) -> bool {
        if self.dictionary.is_none() {
            return false;
        }
        self.reading_the_info() || self.dictionary_anchor == Some(self.sel.head())
    }

    /// **信息那一格畫成一列一列的時候，那些列**（#426）。
    ///
    /// 五種裏有三種是成對的字段（字典、記錄）或成行的句子（診斷、文檔），畫法
    /// 同一個；百科走自己那一支（它是排過版的散文）。
    pub fn info_rows(&self, side: crate::sidebar::Side) -> Vec<crate::sidebar::Row> {
        match self.info_in_this_sidebar(side) {
            Some(crate::sidebar::Info::Dictionary) => self.dictionary_rows(),
            Some(crate::sidebar::Info::Docs) => self.hover_rows(),
            Some(crate::sidebar::Info::Problems) => self.problem_rows(),
            Some(crate::sidebar::Info::Change) => self.change_rows(),
            _ => Vec::new(),
        }
    }

    /// Whether the detail is the sort that wants a **panel** rather than the
    /// floating note (#294).
    ///
    /// A row has twenty-eight fields and is a tall thing wherever it is
    /// written; a footnote is one short paragraph, and taking a slot off the
    /// page for it would be paying the wrong price — it floats over the
    /// writing instead, near the cursor.
    pub(super) fn detail_is_a_panel(&self) -> bool {
        self.detail_visible()
            && (self.detail_shows_a_row() || self.table().is_some_and(|view| view.takes_the_pane()))
    }

    /// Whether that layer of that slot has anything in it to look at.
    /// **這個邊欄裏此刻有没有東西**（一個邊欄一個面板）。
    pub fn slot_showing(&self, side: crate::sidebar::Side) -> bool {
        self.panel(side).is_some()
    }

    /// Which slot and layer the keys are in, if any.
    ///
    /// `None` when they are in the text — and also when what the focus names
    /// has since gone away, so a stale focus can never be reported as a live
    /// one. That second half is what lets the bottom layer be derived: it
    /// vanishes when the cursor moves off, and the keys fall back to the text
    /// without anybody having to put them there.
    pub fn panel_focus(&self) -> Option<crate::sidebar::Side> {
        let side = self.panel_focus?;
        self.slot_showing(side).then_some(side)
    }

    /// Which slot is showing that view, if either is.
    pub(super) fn showing(&self, view: crate::sidebar::View) -> Option<crate::sidebar::Side> {
        crate::sidebar::Side::BOTH
            .into_iter()
            .find(|&side| self.panel(side).is_some_and(|p| p.view() == view))
    }

    /// What `Space f` and `Space o` do — one rule for both, so neither is the
    /// odd one out.
    ///
    /// A key that names a view answers three different intentions depending on
    /// what is already showing, and all three are what a reader means by
    /// pressing it:
    ///
    /// - nowhere → open it in its own slot, with the keys.
    /// - showing, without the keys → take the keys back.
    /// - showing, with the keys → put it away. Pressing the same key twice
    ///   undoes it, which is the one thing every toggle must do.
    /// - its slot busy with **another** view → switch that slot to this view
    ///   and take the keys. The key means "show me the outline", not "toggle
    ///   the panel".
    pub(super) fn show_sidebar(&mut self, view: crate::sidebar::View) {
        if let Some(side) = self.showing(view) {
            match self.panel_focus() == Some(side) {
                true => self.close_panel(side),
                false => self.focus_slot(side),
            }
            return;
        }
        let side = self.side_for(view);
        match self.panel_mut(side) {
            Some(panel) => {
                panel.show(view);
                self.panel_focus = Some(side);
                self.refresh_sidebar();
            }
            None => {
                let root = self.root();
                self.open_sidebar_showing(&root, view);
            }
        }
    }

    /// **開一扇面板，鍵不交過去**。
    ///
    /// Warning: 別的入口開面板都順手把焦點給它，因為那幾個是「我要去那裏看」。文檔那
    /// 一扇不是：`空格 K` 說的是「一邊寫一邊讓它跟着」，人還在正文裏，焦點
    /// 就留在正文。
    /// 要走進去就按 `空格 4`，和別的邊欄一個樣。
    pub(super) fn open_panel_without_the_keys(
        &mut self,
        side: crate::sidebar::Side,
        view: crate::sidebar::View,
    ) {
        let was = self.panel_focus;
        self.open_side_showing(side, view);
        self.panel_focus = was;
    }

    /// **Open `side` showing `view`** — `show_sidebar`'s second half, without
    /// the toggle:    /// **Open `side` showing `view`** — `show_sidebar`'s second half, without
    /// the toggle: `:sidebar-left outline` says which side, so the side is not
    /// the configured one and 「already showing」 is not a reason to close it.
    pub(super) fn open_side_showing(
        &mut self,
        side: crate::sidebar::Side,
        view: crate::sidebar::View,
    ) {
        match self.panel_mut(side) {
            Some(panel) => {
                panel.show(view);
                self.panel_focus = Some(side);
                self.refresh_sidebar();
            }
            None => {
                let root = self.root();
                let mut sidebar = crate::sidebar::Sidebar::new(&root);
                sidebar.show(view);
                if let Some(path) = self.current_buffer().path() {
                    if let Ok(full) = std::fs::canonicalize(path) {
                        sidebar.reveal(&full);
                    }
                }
                self.panels[side as usize] = Some(sidebar);
                self.panel_focus = Some(side);
                self.refresh_sidebar();
            }
        }
    }

    /// **`Tab` 在這一欄裏走的那幾個視圖，按它走的次序**，給底邊那一行寫成
    /// 「Tab 文件 > 緩衝區 > 大綱 > 搜索」。
    ///
    /// Warning: **算出來的，不是寫死的**：哪個視圖歸哪一欄是使用者配得動的
    /// （`side_for`），底邊上那一行要說的就是他這一台此刻的真話。少於兩個的時候
    /// 回空——`Tab` 那時什麼都不做，寫一行「Tab 文件」是在許一個不存在的諾。
    pub fn views_on(&self, side: crate::sidebar::Side) -> Vec<crate::sidebar::View> {
        let mine: Vec<crate::sidebar::View> = crate::sidebar::View::ALL
            .into_iter()
            .filter(|&view| self.side_for(view) == side)
            .collect();
        match mine.len() < 2 {
            true => Vec::new(),
            false => mine,
        }
    }

    /// Which view a bare `:sidebar-left` opens: the first one that side owns,
    /// and the file tree when it owns none — the same answer the key gives.
    pub(super) fn side_view(&self, side: crate::sidebar::Side) -> crate::sidebar::View {
        crate::sidebar::View::ALL
            .into_iter()
            .find(|&view| self.side_for(view) == side)
            .unwrap_or(crate::sidebar::View::Explorer)
    }

    /// The view a panel's name stands for. Every panel is one (#426), so
    /// this never answers `None` — it stays an `Option` because callers读它
    /// 的時候還不知道那一點。
    pub(super) fn view_of(panel: crate::sidebar::Panel) -> Option<crate::sidebar::View> {
        crate::sidebar::View::ALL
            .into_iter()
            .find(|&view| crate::sidebar::Panel::from(view) == panel)
    }

    /// Put that slot's resident panel away, and the keys back in the text if
    /// they were in it.
    pub(super) fn close_panel(&mut self, side: crate::sidebar::Side) {
        if let Some(panel) = &self.panels[side as usize] {
            self.last_view[side as usize] = Some(panel.view());
        }
        self.panels[side as usize] = None;
        if self.panel_focus == Some(side) && !self.slot_showing(side) {
            self.panel_focus = None;
        }
    }

    /// **`q` 在信息那一格上：把它收起來**（#426）。
    ///
    /// Warning: **連「誰叫的」一起丟，不只關容器。** 「畫在哪」是算出來的，所以
    /// 光關掉邊欄那一格，手動叫出來的那一則下一幀就浮到光標旁邊去了——讀者說的
    /// 是「我不要看這個」，不是「換個地方給我看」。
    ///
    /// Warning: **即時的那一種照樣會浮回來，那是對的。** 模型是：右側欄就是
    /// 固定的浮窗，它開着，浮窗就不用開——反過來說，關掉邊欄，浮窗就回來。即時的那一種關不掉（`:info` 纔換得動它），能收起來的只有手動叫的。
    pub(super) fn close_the_info(&mut self, side: crate::sidebar::Side) {
        if let Some(one) = self.info_in_this_sidebar(side) {
            self.stop_showing_this_info(one);
        }
        self.info_asked = None;
        self.close_panel(side);
    }

    /// Give that sidebar the keys, if it is a place they can be.
    pub(super) fn focus_slot(&mut self, side: crate::sidebar::Side) {
        if !self.slot_showing(side) {
            return;
        }
        // 常駐的單子記得自己讀到哪；光標放上去的那幾種每次都是新的，從頭讀。
        if self.panel_focus != Some(side) && self.info_in_this_sidebar(side).is_some() {
            self.panel_scroll = 0;
        }
        self.panel_focus = Some(side);
        self.refresh_sidebar();
    }

    /// How far the 信息 panel has been scrolled (#293, #426).
    pub fn panel_scroll(&self) -> usize {
        self.panel_scroll
    }

    /// One key in the 信息 panel: it is read, not walked into.
    ///
    /// No `l`/`Enter` — a reading is not a place to go. What is left is moving
    /// the eye down a long answer, spelled the way the text and the lists
    /// already spell it, and `q` to put it away.
    fn info_command(&mut self, name: PlaceCmd, side: crate::sidebar::Side) {
        let last = self.info_len(side).saturating_sub(1);
        let step = |at: usize, by: usize, down: bool| match down {
            true => at.saturating_add(by).min(last),
            false => at.saturating_sub(by),
        };
        let change = self.info_in_this_sidebar(side) == Some(crate::sidebar::Info::Change);
        match name {
            PlaceCmd::MoveLineDown => self.panel_scroll = step(self.panel_scroll, 1, true),
            PlaceCmd::MoveLineUp => self.panel_scroll = step(self.panel_scroll, 1, false),
            PlaceCmd::PageDown => {
                self.panel_scroll = step(self.panel_scroll, Self::PAGE_IN_A_LIST, true)
            }
            PlaceCmd::PageUp => {
                self.panel_scroll = step(self.panel_scroll, Self::PAGE_IN_A_LIST, false)
            }
            PlaceCmd::GotoFileStart => self.panel_scroll = 0,
            PlaceCmd::GotoLastLine => self.panel_scroll = last,
            // **改動那一格自己的兩個鍵**（照 gitsigns／gitgutter／
            // signify 三家）：`u` 把這一塊還原成 `HEAD` 那一份，`y` 複製它改之前
            // 寫的那幾行。只有那一格有。
            PlaceCmd::RestoreChange if change => {
                if self.restore_the_change_here() {
                    self.refresh_sidebar();
                }
            }
            PlaceCmd::YankOldText if change => {
                let Some(run) = self.change_here() else {
                    return;
                };
                let text = run.was.join("\n");
                self.clipboard_request = Some(text);
            }
            // **`y` in the character info copies the answer**: one key that
            // copies what the panel is showing, in either panel that has
            // something to copy.
            PlaceCmd::YankOldText
                if self.info_in_this_sidebar(side) == Some(crate::sidebar::Info::Dictionary) =>
            {
                if let Some(text) = self.character_info_text() {
                    self.clipboard_request = Some(text);
                }
            }
            _ => {}
        }
    }

    /// 大綱最多縮幾級。第四級起和第三級對齊——見 `outline_rows`。
    const INDENT_STOPS: usize = 2;

    /// **這一側此刻是哪一檔寬度**，給前端算版面用。
    pub fn width_of(&self, side: crate::sidebar::Side) -> crate::sidebar::Width {
        self.width[side as usize]
    }

    /// **Put this side at a step**, the one place its width changes: `w`
    /// walks through it and dragging the border lands on it, so the two
    /// agree on what the side is set to. A change is echoed as `w` echoes
    /// it; the same step again says nothing, so a drag that stays on one
    /// step does not repeat itself.
    pub fn set_width_of(&mut self, side: crate::sidebar::Side, width: crate::sidebar::Width) {
        if self.width[side as usize] == width {
            return;
        }
        self.width[side as usize] = width;
        let (num, den) = width.fraction();
        // 一句回聲，三秒之後自己下去——按的人眼睛已經看見邊欄寬了一檔，
        // 而這一行底下正是按鍵提示的位子。
        self.murmur(say!("sidebar.width", num, den));
    }

    /// **一扇側面板要這麼多欄纔擺得下**。
    ///
    /// 版面算術是 `正文保底 = max(窗口/3, 24)`，面板分的是剩下的（見 `yumete-tui`
    /// 的 `sidebar_columns`）。要讓面板分到十二欄——六個漢字，比那更窄的一列名字
    /// 只剩一個字加省略號——窗口就得有 24 + 12 欄。
    pub const PANEL_NEEDS: u16 = 36;

    /// **窗口擺得下一扇側面板嗎。**
    pub fn room_for_a_panel(&self) -> bool {
        self.window.0 >= Self::PANEL_NEEDS
    }

    /// **前端每一幀報一次窗口有多大**（欄、行）。
    ///
    /// 不是視口：編輯器不照着它滾動也不照着它折行，它只答「這扇面板擺得下嗎」。
    /// 離屏那一支在按鍵**之前**報，否則 `--shot` 看不見窄窗口下的行為。
    pub fn note_window(&mut self, columns: u16, rows: u16) {
        self.window = (columns, rows);
        // Warning: **這道閘要在這裏，不在那四個開面板的入口上**。
        //
        // 擺不下的時候面板若還開着，就是「拿着鍵、一個字不畫」：狀態欄寫
        // `PAN.NOR`、提示行列着鍵位，而那一塊是空的，按下去的鍵還真的生效（在一扇
        // 看不見的面板上）。[`Self::room_for_a_panel`] 若只在某一個入口問，別的入口
        // 就漏掉——規矩要放在大家都經過的一處。
        //
        // 擺在「每一幀報一次窗口」這一處，三種情形一次蓋住：窄窗口下按 `空格 w E`、
        // 開機就是窄的（`window` 出廠是 `u16::MAX`，開面板那一刻還没人報過，所以
        // 開面板那裏問永遠問不住）、以及**把終端拖窄**的那一刻。
        if !self.room_for_a_panel() && self.panel_focus.is_some() {
            self.panel_focus = None;
            self.status = say!("sidebar.too-narrow");
        }
    }

    /// **Where the keys are**: a window, or a sidebar.
    pub(super) fn which_region(&self) -> Region {
        match self.panel_focus() {
            Some(side) => Region::Side(side),
            None => Region::Window(self.live),
        }
    }

    /// Every region on the screen, in the order `C-w w` walks them: the
    /// windows in tree order, then the left sidebar, then the right.
    pub(super) fn regions_open(&self) -> Vec<Region> {
        use crate::sidebar::Side;
        let mut out: Vec<Region> = self
            .windows
            .leaves()
            .into_iter()
            .map(Region::Window)
            .collect();
        for side in [Side::Left, Side::Right] {
            if self.slot_showing(side) {
                out.push(Region::Side(side));
            }
        }
        out
    }

    /// `e`/`i`: a sidebar folded away or brought back, the keys staying put.
    ///
    /// Opened again, a side shows the panel it showed when it was closed.
    pub(super) fn toggle_region(&mut self, side: crate::sidebar::Side) {
        match self.panel(side).is_some() {
            true => self.close_panel(side),
            false => {
                let view = self.last_view[side as usize]
                    .filter(|&view| self.side_for(view) == side)
                    .unwrap_or_else(|| self.side_view(side));
                self.open_panel_without_the_keys(side, view);
            }
        }
    }

    /// **A click inside a sidebar**: the keys go to it, as a click on
    /// another window gives that window the keys, and its frame lights. On
    /// a row of a list — the tree, the buffers, the outline, the links —
    /// the highlight moves to that row, as `j` and `k` would move it, and
    /// nothing is opened: opening is `Enter`'s, as in helix's pickers and a
    /// file tree, so a click to look never leaves the page. The info panel,
    /// the search panel and a table's record take the keys only.
    ///
    /// A sidebar reads its keys in Normal mode, so typing in the text or on
    /// the command row is put down first, as `Esc` would put it down
    /// (`Self::put_the_typing_down`).
    pub fn click_sidebar(&mut self, side: crate::sidebar::Side, row: Option<usize>) {
        if self.panel(side).is_none() {
            return;
        }
        self.put_the_typing_down();
        self.go_to_region(Region::Side(side));
        let lists = |view: crate::sidebar::View| {
            use crate::sidebar::View;
            matches!(
                view,
                View::Explorer | View::Buffers | View::Outline | View::Links
            )
        };
        let is_a_list = self.info_in_this_sidebar(side).is_none()
            && self.panel(side).is_some_and(|p| lists(p.view()));
        if let (true, Some(row)) = (is_a_list, row) {
            if let Some(sidebar) = self.panel_mut(side).filter(|s| row < s.rows().len()) {
                sidebar.select(row);
            }
        }
    }

    /// **A click on a sidebar's block in the tab line**: the
    /// side opened or closed, the keys staying where they are, as `C-w e`
    /// and `C-w i` do.
    pub fn toggle_sidebar(&mut self, side: crate::sidebar::Side) {
        self.toggle_region(side);
    }

    /// `C-w w`: the next open region, wrapping. One region has nowhere to go.
    pub(super) fn next_region(&mut self) {
        // From the left column of a side-by-side view, the right one.
        if self.diff_to_column(false) {
            return;
        }
        let open = self.regions_open();
        if open.len() < 2 {
            // The view alone: round to its left column.
            self.diff_to_column(true);
            return;
        }
        let here = self.which_region();
        let at = open.iter().position(|&r| r == here).unwrap_or(0);
        self.go_to_region(open[(at + 1) % open.len()]);
    }

    /// vim's `C-w W`: the open region before this one, wrapping.
    pub(super) fn previous_region(&mut self) {
        if self.diff_to_column(true) {
            return;
        }
        let open = self.regions_open();
        if open.len() < 2 {
            return;
        }
        let here = self.which_region();
        let at = open.iter().position(|&r| r == here).unwrap_or(0);
        self.go_to_region(open[(at + open.len() - 1) % open.len()]);
    }

    /// vim's `C-w w` `W` with a count, `C-w t` and `C-w b`: the `n`th
    /// window (from 1), the last when there are fewer.
    pub(super) fn go_to_nth_window(&mut self, n: usize) {
        let windows = self.windows.leaves();
        let at = n.max(1).min(windows.len()) - 1;
        self.go_to_region(Region::Window(windows[at]));
    }

    /// vim's `C-w p`: the window the keys were in before this one; from a
    /// sidebar, the window they left.
    pub(super) fn go_to_last_accessed_window(&mut self) {
        if self.panel_focus().is_some() {
            return self.go_to_region(Region::Window(self.live));
        }
        if let Some(&window) = self.window_history.iter().find(|w| self.windows.has(**w)) {
            self.switch_to(window);
        }
    }

    /// vim's `C-w c` and `C-w q`: close this region, or with a count the
    /// `n`th window, the last when there are fewer. `C-w c` never closes the
    /// last window (vim's E444); `C-w q` there quits (`quit_last`). A number
    /// names a window wherever the keys are: from a sidebar it closes that
    /// window, and the keys stay in the sidebar.
    pub(super) fn close_region_numbered(&mut self, n: Option<usize>, quit_last: bool) {
        let windows = self.windows.leaves();
        let Some(window) = n.map(|n| windows[n.max(1).min(windows.len()) - 1]) else {
            return self.close_this_region(quit_last);
        };
        if window != self.live {
            if self.close_window(window) {
                self.status = say!("pane.closed");
            }
            return;
        }
        if self.panel_focus().is_none() {
            return self.close_this_region(quit_last);
        }
        let Some(target) = self.window_after_closing() else {
            if quit_last {
                return self.run_bound_command("quit");
            }
            self.status = say!("region.only-one-left");
            return;
        };
        if self.switch_to(target) && self.close_window(window) {
            self.status = say!("pane.closed");
        }
    }

    /// `C-w q`: close the region the keys are in. In the last window it is
    /// `:q`, as in helix and vim. `C-w c` instead stays and says so
    /// (`quit_last` false).
    pub(super) fn close_this_region(&mut self, quit_last: bool) {
        if let Some(side) = self.panel_focus() {
            if self.info_in_this_sidebar(side).is_some() {
                return self.close_the_info(side);
            }
            return self.close_panel(side);
        }
        let Some(target) = self.window_after_closing() else {
            if quit_last {
                return self.run_bound_command("quit");
            }
            self.status = say!("region.only-one-left");
            return;
        };
        let leaving = self.live;
        // The keys go to the window they were in last, then the one closed
        // behind them, so the one closed is never the one standing.
        if self.switch_to(target) && self.close_window(leaving) {
            self.status = say!("pane.closed");
        }
    }

    /// `C-w o`: keep only this window; every other window and both sidebars
    /// go, and so does whatever was floating.
    pub(super) fn close_other_regions(&mut self) {
        if self.panel_focus().is_some() {
            self.go_to_region(Region::Window(self.live));
        }
        for side in crate::sidebar::Side::BOTH {
            self.panels[side as usize] = None;
        }
        self.dictionary = None;
        self.dictionary_anchor = None;
        self.hovered = None;
        self.show_detail = Some(false);
        self.panel_focus = None;
        self.close_split();
        self.refresh_sidebar();
        self.status = say!("region.only-this-one");
    }

    /// `h j k l`: the region in that direction, by where the regions lie on
    /// the screen; nothing when there is none. From the edge of the windows
    /// a sideways step reaches a sidebar if it is open; from a sidebar the
    /// step back lands in the window nearest to it.
    pub(super) fn walk_to_region(&mut self, direction: crate::window::Direction) {
        use crate::sidebar::Side;
        use crate::window::Direction;
        // The two columns of a side-by-side view are crossed first.
        let column = match direction {
            Direction::Left => Some(true),
            Direction::Right => Some(false),
            _ => None,
        };
        if column.is_some_and(|left| self.diff_to_column(left)) {
            return;
        }
        let target = match self.which_region() {
            Region::Window(id) => match self.window_neighbour(id, direction) {
                Some(next) => Some(Region::Window(next)),
                None => match direction {
                    Direction::Left if self.slot_showing(Side::Left) => {
                        Some(Region::Side(Side::Left))
                    }
                    Direction::Right if self.slot_showing(Side::Right) => {
                        Some(Region::Side(Side::Right))
                    }
                    _ => None,
                },
            },
            Region::Side(Side::Left) => match direction {
                Direction::Right => Some(Region::Window(self.window_at_edge(Direction::Left))),
                _ => None,
            },
            Region::Side(Side::Right) => match direction {
                Direction::Left => Some(Region::Window(self.window_at_edge(Direction::Right))),
                _ => None,
            },
        };
        if let Some(target) = target {
            self.go_to_region(target);
        }
    }

    /// vim's `h j k l` with a count: that many windows over, stopping at the
    /// last there is. The two columns of a side-by-side view are crossed
    /// first, as one of the steps, as [`Self::walk_to_region`] crosses them.
    /// A sidebar is not a window, so only a single step, or one with no
    /// window that way, reaches one (as [`Self::walk_to_region`] does); from
    /// a sidebar the first step is into the windows.
    pub(super) fn walk_to_region_by(&mut self, direction: crate::window::Direction, count: usize) {
        use crate::window::Direction;
        let mut left = count.max(1);
        let column = match direction {
            Direction::Left => Some(true),
            Direction::Right => Some(false),
            _ => None,
        };
        let in_a_window = matches!(self.which_region(), Region::Window(_));
        if in_a_window && column.is_some_and(|left| self.diff_to_column(left)) {
            left -= 1;
        } else if !in_a_window {
            self.walk_to_region(direction);
            left -= 1;
        }
        let Region::Window(start) = self.which_region() else {
            return;
        };
        if left == 0 {
            return;
        }
        let mut at = start;
        for _ in 0..left {
            match self.window_neighbour(at, direction) {
                Some(next) => at = next,
                None => break,
            }
        }
        match at == start {
            // Nothing that way among the windows: what one step does.
            true if left == count.max(1) => self.walk_to_region(direction),
            true => {}
            false => self.go_to_region(Region::Window(at)),
        }
    }

    /// The window `direction` of the live one, for `C-w H` `J` `K` `L`.
    pub(super) fn window_neighbour_for_swap(
        &self,
        direction: crate::window::Direction,
    ) -> Option<crate::window::WindowId> {
        self.window_neighbour(self.live, direction)
    }

    /// The windows laid on a nominal screen — a window's share of its row
    /// is a share of whatever room there is, so which window is where does
    /// not depend on the real size.
    fn window_neighbour(
        &self,
        id: crate::window::WindowId,
        direction: crate::window::Direction,
    ) -> Option<crate::window::WindowId> {
        self.windows.neighbour(id, direction, Self::NOMINAL_SCREEN)
    }

    /// The window touching the left or right edge of the screen, nearest the
    /// top; the live one when it does.
    fn window_at_edge(&self, edge: crate::window::Direction) -> crate::window::WindowId {
        let (placed, _) = self.windows.place(Self::NOMINAL_SCREEN);
        let at_edge = |p: &crate::window::Placed| match edge {
            crate::window::Direction::Left => p.area.x == 0,
            _ => p.area.x + p.area.width == Self::NOMINAL_SCREEN.width,
        };
        if placed.iter().any(|p| p.id == self.live && at_edge(p)) {
            return self.live;
        }
        placed
            .iter()
            .filter(|p| at_edge(p))
            .min_by_key(|p| p.area.y)
            .map_or(self.live, |p| p.id)
    }

    const NOMINAL_SCREEN: crate::window::Area = crate::window::Area {
        x: 0,
        y: 0,
        width: 1000,
        height: 1000,
    };

    /// Go to a region, opening a sidebar that is not there yet.
    pub(super) fn go_to_region(&mut self, region: Region) {
        match region {
            Region::Window(id) => {
                self.panel_focus = None;
                if id != self.live {
                    self.switch_to(id);
                }
            }
            Region::Side(side) => {
                if !self.slot_showing(side) {
                    let view = self.side_view(side);
                    self.show_sidebar(view);
                }
                self.focus_slot(side);
            }
        }
    }

    /// **`:sidebar-explorer`, `:sidebar-info`, …**: `on` opens
    /// the panel where yumete keeps it, `off` puts it away, and bare does
    /// whichever it is not.
    ///
    /// The five lists take the keys, since a list is opened to pick from. The
    /// info panel leaves them in the text, as `空格 w i` does: it is read
    /// beside the text, and `空格 w I` is the way in.
    pub(super) fn switch_panel(
        &mut self,
        panel: crate::sidebar::Panel,
        want: crate::command::Switch,
    ) {
        let side = self.side_of(panel);
        let Some(view) = Editor::view_of(panel) else {
            return;
        };
        let showing = self.showing(view).is_some();
        match (want.over(showing), showing) {
            (false, true) => return self.close_panel(side),
            (false, false) | (true, true) => return,
            (true, false) => {}
        }
        match panel {
            crate::sidebar::Panel::Info => self.open_panel_without_the_keys(side, view),
            _ => self.open_side_showing(side, view),
        }
    }

    /// **What bare `:sidebar-outline-level` answers**: open or closed, how deep, and how
    /// many headings that shows.
    pub(super) fn outline_report(&self) -> String {
        let all = self.outline();
        let shown = all
            .iter()
            .filter(|(_, level, _)| self.outline_shows(*level))
            .count();
        let depth = match self.outline_levels {
            Some(n) => say!("outline.down-to", n),
            None => say!("outline.all-levels"),
        };
        match self.showing(crate::sidebar::View::Outline) {
            Some(_) => say!("outline.open", depth, shown),
            None => say!("outline.closed", depth, shown),
        }
    }

    /// Whether `:sidebar-outline-level N` lets a heading of this level into the list.
    fn outline_shows(&self, level: usize) -> bool {
        self.outline_levels.is_none_or(|n| level <= n)
    }

    /// Show the file tree rooted at `root` and give it the keys.
    pub fn open_sidebar_at(&mut self, root: &Path) {
        self.open_sidebar_showing(root, crate::sidebar::View::Explorer);
    }

    /// Show a panel rooted at `root`, opened on `view`, in that view's slot.
    pub fn open_sidebar_showing(&mut self, root: &Path, view: crate::sidebar::View) {
        let mut sidebar = crate::sidebar::Sidebar::new(root);
        sidebar.show(view);
        // Open on the file being written, so the tree says where you are rather
        // than making you find yourself in it.
        if let Some(path) = self.current_buffer().path() {
            if let Ok(full) = std::fs::canonicalize(path) {
                sidebar.reveal(&full);
            }
        }
        let side = self.side_for(view);
        self.panels[side as usize] = Some(sidebar);
        self.panel_focus = Some(side);
        self.refresh_sidebar();
    }

    /// Fill the sidebar with whatever its current view shows.
    ///
    /// The tree builds its own rows from the file system; the other two are the
    /// editor's own knowledge, so they are pushed in from here. Asked for by
    /// name when the panel is opened, focused, switched or folded; between
    /// those, [`Self::keep_the_lists_current`] rebuilds whatever the text has
    /// moved under.
    pub(super) fn refresh_sidebar(&mut self) {
        for side in crate::sidebar::Side::BOTH {
            self.refresh_panel(side);
        }
    }

    /// **The pushed lists follow what they are built from**, after every key
    /// and on every drawn frame.
    ///
    /// The 大綱 and the buffer list keep rows rather than working them out per
    /// frame, so something has to say when those rows are stale. The answer is
    /// a stamp, not a moment: each slot remembers what its rows were built
    /// from (`Built`) and is built again exactly when that differs — an
    /// edit, an undo, a reload, a save that takes the `+` away — and never on a
    /// frame where nothing moved. Saving, or walking into the panel, is not
    /// what makes a renamed heading show.
    ///
    /// Warning: **A long outline waits for the typing to stop.** Building the
    /// 大綱 walks the whole document (and a Typst master file reads every
    /// chapter it includes), a few milliseconds for a book of 2000 headings.
    /// So when the last build took longer than [`Self::OUTLINE_EVERY_KEY`] the
    /// rebuild is put off until the text has stood still for
    /// [`Self::OUTLINE_IDLE`] — the debounce aerial and outline.nvim keep — and
    /// [`Self::lists_due_in`] wakes the loop for it. A short one follows every
    /// key.
    pub fn keep_the_lists_current(&mut self) {
        // A path row still waiting says so again in the frame about to be
        // drawn ([`Self::heading_path_at`]).
        self.heading_path_owed.set(None);
        let owed = self.panel_owed.take();
        for side in crate::sidebar::Side::BOTH {
            let Some(view) = self.panel(side).map(|p| p.view()) else {
                continue;
            };
            let Some(source) = self.built_from(view) else {
                continue;
            };
            if self.panel_built[side as usize].as_ref() == Some(&source) {
                continue;
            }
            if view == crate::sidebar::View::Outline
                && self.outline_cost > Self::OUTLINE_EVERY_KEY
                && !self.outline_never_waits
            {
                let since = match &owed {
                    Some((was, since)) if *was == source => *since,
                    _ => std::time::Instant::now(),
                };
                if since.elapsed() < Self::OUTLINE_IDLE {
                    self.panel_owed = Some((source, since));
                    continue;
                }
            }
            self.refresh_panel(side);
        }
    }

    /// The longest a 大綱 build may take and still follow every key.
    pub const OUTLINE_EVERY_KEY: std::time::Duration = std::time::Duration::from_millis(2);

    /// How long the text stands still before a long 大綱 is built again.
    pub const OUTLINE_IDLE: std::time::Duration = std::time::Duration::from_millis(150);

    /// When the loop has to wake for a 大綱 rebuild that is waiting on the
    /// typing, in the sidebar or for a window's heading path; `None` when
    /// none is.
    pub fn lists_due_in(&self) -> Option<std::time::Duration> {
        let since = [
            self.panel_owed.as_ref().map(|(_, since)| *since),
            self.heading_path_owed.get(),
        ];
        since
            .into_iter()
            .flatten()
            .map(|since| Self::OUTLINE_IDLE.saturating_sub(since.elapsed()))
            .min()
    }

    /// How many times a slot's rows were built from the text.
    #[cfg(test)]
    pub(super) fn panel_builds(&self) -> u64 {
        self.panel_builds
    }

    /// What a view's rows are built from, for the views whose rows are pushed
    /// in and follow the text; `None` for the rest, which are rebuilt only when
    /// asked (the tree reads the disk, the links read the saved project) or
    /// drawn live.
    fn built_from(&self, view: crate::sidebar::View) -> Option<Built> {
        match view {
            crate::sidebar::View::Outline => {
                let buffer = self.current_buffer();
                Some(Built::Outline {
                    buffer: buffer.id(),
                    revision: buffer.revision(),
                    syntax: buffer.syntax(),
                    levels: self.outline_levels,
                })
            }
            crate::sidebar::View::Buffers => {
                let mut roster = DefaultHasher::new();
                let all: Vec<usize> = (0..self.buffers.len()).collect();
                for (buffer, name) in self.buffers.iter().zip(self.listed_names(&all)) {
                    (buffer.id(), buffer.is_modified(), name).hash(&mut roster);
                }
                Some(Built::Buffers {
                    current: self.current,
                    roster: roster.finish(),
                })
            }
            _ => None,
        }
    }

    /// Fill one slot with whatever the view in it shows.
    fn refresh_panel(&mut self, side: crate::sidebar::Side) {
        use crate::sidebar::{Row, View};
        let Some(view) = self.panel(side).map(|p| p.view()) else {
            return;
        };
        let built = self.built_from(view);
        if built.is_some() {
            self.panel_builds += 1;
            if self
                .panel_owed
                .as_ref()
                .is_some_and(|(owed, _)| Some(owed) == built.as_ref())
            {
                self.panel_owed = None;
            }
        }
        self.panel_built[side as usize] = built;
        let began = std::time::Instant::now();
        let rows = match view {
            View::Explorer => {
                if let Some(panel) = self.panel_mut(side) {
                    panel.rebuild();
                }
                return;
            }
            // `depth` carries the index the row stands for — the buffer's, or
            // the line's — since a flat list has no depth to spend.
            View::Buffers => self
                .buffers
                .iter()
                .zip(self.listed_names(&(0..self.buffers.len()).collect::<Vec<_>>()))
                .enumerate()
                .map(|(i, (b, name))| Row {
                    path: b.path().map(Path::to_path_buf).unwrap_or_default(),
                    name: format!("{name}{}", if b.is_modified() { " +" } else { "" }),
                    depth: i,
                    is_dir: false,
                    expanded: i == self.current,
                    wash: None,
                    quiet: false,
                    marks: Vec::new(),
                    aside: None,
                })
                .collect(),
            View::Outline => {
                let rows = self.outline_rows();
                self.outline_cost = began.elapsed();
                rows
            }
            // 雙鏈: sections of links, or the file among its neighbours.
            View::Links => self.links_rows(),
            // Its own store, its own shape: a form and a list of hits, not
            // rows of a tree (#419).
            View::Search => return,
            // Drawn from the cursor every frame, not from rows (#287, #426):
            // 五種內容各有各的來源，`info_rows` 現算，這裏没有一份行要存。
            View::Info => return,
        };
        if let Some(panel) = self.panel_mut(side) {
            panel.set_rows(rows);
        }
    }

    /// **百科那一頁的滾動**。
    ///
    /// 與別的視圖同一套鍵：`j`/`k` 一行，`J`/`K` 半頁，`g`/`G` 兩頭；`q` 與
    /// `C-w` 照舊由 [`Self::panel_command_in_common`] 接。
    fn scroll_wiki(&mut self, name: PlaceCmd) {
        let page = Self::PAGE_IN_A_LIST;
        let (at, _) = self.wiki_scroll_now();
        let moved = match name {
            PlaceCmd::MoveLineDown => at.saturating_add(1),
            PlaceCmd::MoveLineUp => at.saturating_sub(1),
            PlaceCmd::PageDown => at.saturating_add(page),
            PlaceCmd::PageUp => at.saturating_sub(page),
            PlaceCmd::GotoFileStart => 0,
            // Warning: **`G` 不在這裏算底在哪**——這一頭數不出來（見
            // [`Editor::wiki_scroll`]）。存一個到不了的數，畫的那一趟走到底、
            // 算出總數、把真正的那個數夾回來。
            PlaceCmd::GotoLastLine => usize::MAX,
            _ => return,
        };
        self.wiki_scroll.set((moved, self.sel.head()));
    }

    /// 百科那一條此刻讀到第幾行——光標換了詞條就從頭算。
    pub fn wiki_scroll_now(&self) -> (usize, usize) {
        let held = self.wiki_scroll.get();
        match held.1 == self.sel.head() {
            true => held,
            false => (0, self.sel.head()),
        }
    }

    /// **前端畫完那一趟，把夾好的那個數寫回來**——它是唯一折得出屏幕行的一頭。
    pub fn set_wiki_scroll(&self, at: usize) {
        self.wiki_scroll.set((at, self.sel.head()));
    }

    /// **不管這一頁是單子還是文章，這幾個鍵都算數**：提示行在百科那一頁上照樣
    /// 寫着 `Tab 換視圖`/`w 寬窄`，那兩個鍵在那裏就得管用——「拿走鍵的那一半有
    /// 義務」。
    /// **What every panel answers, wherever it sits and whatever it holds**
    /// — `R`, `w`, `Tab`/`S-Tab`, `Esc`, then `q`/`C-w`/`:`/空格. Answers
    /// whether it took the command.
    ///
    /// `Esc` does nothing to the panel (#293). It is everyone's 「get me out」
    /// key, so it is tempting — but a panel with a field in it spends `Esc` on
    /// leaving Insert, and one press too many would then put the panel away.
    /// Two doors instead, and both say so in the hint row: `q` closes this
    /// slot, `C-w` walks on to the next region and leaves it up.
    fn panel_command_in_common(&mut self, name: PlaceCmd, side: crate::sidebar::Side) -> bool {
        match name {
            PlaceCmd::RefreshSidebar => self.refresh_sidebar(),
            // **`w` 走一格：窄 → 中 → 寬 → 窄**。
            //
            // Warning: **不問這一格裏裝的是什麼**：寬度歸側欄，面板只是借它。所以字典、
            // 懸停、表格詳情按 `w` 一樣管用。
            PlaceCmd::CycleSidebarWidth => {
                self.set_width_of(side, self.width[side as usize].next())
            }
            // **Tab walks the views that live in *this* slot.** Which ones
            // those are is a setting, so the question belongs to the editor
            // rather than to the panel — with the outline moved across, this
            // slot walks two and the other one walks one (#293).
            PlaceCmd::NextSidebarView => self.cycle_view(side, false),
            PlaceCmd::PrevSidebarView => self.cycle_view(side, true),
            // **`Esc` 在邊欄裏也是「把輸入法的挂起再說一遍」**：光標在側欄時，輸入法
            // 若在別的程序裏恢復過，回到終端要能用 `Esc` 把它再挂起，否則它會在工作
            // 區的光標處開出一個輸入面板。
            //
            // 正文那一頭有同一條退路（`keys.rs` 的 `say_it_again`）：
            // 「已經挂起了」是一個**信念**，而輸入法在別的程序裏自己恢復之後，這
            // 一頭還記着舊的，於是再也不發第二次信號。抹掉信念，下一輪自己重發。
            PlaceCmd::NormalMode => self.say_it_again = true,
            // **邊欄裏 `C-w` 也是那一組的門**，和正文裏一樣是前綴——同一個和弦不許
            // 有兩個意思。走下一區是 `C-w w`，兩處一樣。
            PlaceCmd::WindowMode => {
                self.pending = Pending::Region;
                // A count typed in the sidebar names windows, as `2 C-w l` does.
                self.operator_count = self.sidebar_count.take();
            }
            // **`q` 把鍵還給正文，面板留着**。
            //
            // 關掉已經有 `C-w q` 了；「讀完了，手回去寫字」這件每天做幾十次的事要有
            // 自己的鍵：`空格 w` 是「換一個區域」，不是「回正文」。
            PlaceCmd::LeaveSidebar => self.panel_focus = None,
            // **`:` opens the command line from in here too.** Without it a
            // reader with the keys in a panel has no way to run a command at
            // all — and `:panel-left` is a command
            // *about* the panel you are standing in, which nobody could have
            // reached. The focus stays where it is while the line is typed, so
            // 「this one」 still means this one.
            PlaceCmd::CommandMode => {
                self.mode = Mode::Command;
                self.command_line.clear();
                self.command_caret = 0;
            }
            // Space still opens the menu, so the key that opened the sidebar
            // closes it again from inside it.
            PlaceCmd::SpaceMode => self.pending = Pending::Space,
            _ => return false,
        }
        true
    }

    /// The 大綱's headings, whichever way this document spells them.
    ///
    /// A typst master file is a table of contents and nothing else, so its
    /// outline reaches into the files it includes; everything else reads its
    /// own headings.
    fn outline_headings(&self) -> Vec<crate::sidebar::Heading> {
        if self.current_buffer().syntax() == crate::syntax::Syntax::Typst {
            return self.included_headings();
        }
        self.outline()
            .into_iter()
            .map(|(line, level, title)| crate::sidebar::Heading {
                path: PathBuf::new(),
                line,
                level,
                title,
            })
            .collect()
    }

    /// The 大綱's rows: its headings, with whatever is folded away left out
    /// (#37).
    ///
    /// `is_dir` says the heading has something under it and `expanded` whether
    /// that something is showing — the two fields the tree already spends on
    /// the same question, so the front end draws one mark for both views.
    fn outline_rows(&self) -> Vec<crate::sidebar::Row> {
        let headings: Vec<crate::sidebar::Heading> = self
            .outline_headings()
            .into_iter()
            .filter(|heading| self.outline_shows(heading.level))
            .collect();
        let counts = self.section_counts(&headings);
        let folded = |key: &(PathBuf, usize)| {
            self.outline_panel()
                .is_some_and(|panel| panel.is_folded(key))
        };
        let mut rows = Vec::new();
        // The level of the shallowest fold currently hiding rows. Anything
        // deeper than it is inside that fold; the first row that is not ends
        // it, and *that* row is the one asked whether it folds in turn.
        let mut hidden_under: Option<usize> = None;
        for (i, heading) in headings.iter().enumerate() {
            if hidden_under.is_some_and(|level| heading.level > level) {
                continue;
            }
            hidden_under = None;
            let has_children = headings
                .get(i + 1)
                .is_some_and(|next| next.level > heading.level);
            let shut = has_children && folded(&heading.key());
            if shut {
                hidden_under = Some(heading.level);
            }
            rows.push(crate::sidebar::Row {
                path: heading.path.clone(),
                // **每級兩格，縮到第三級封頂**。
                //
                // Warning: **深處的層級靠編號自己說**：`5.8.11` 一看就比 `5.8` 深一層，
                // 不必再花欄位重說一遍。development.md 有到五級，不封頂的話那一條
                // 縮 8 欄——24 欄的邊欄只剩 14 欄給標題，而邊欄存在就是為了給標題。
                name: format!(
                    "{}{}",
                    "  ".repeat(heading.level.saturating_sub(1).min(Self::INDENT_STOPS)),
                    heading.title
                ),
                depth: heading.line,
                is_dir: has_children,
                expanded: has_children && !shut,
                wash: None,
                quiet: false,
                marks: Vec::new(),
                aside: counts[i].map(|n| n.to_string()),
            });
        }
        rows
    }

    /// **Whether a 大綱 row's section is closed on the page**, or inside one
    /// that is: asked of the live window when the row is
    /// drawn, so it is never stale. A chapter in another file has none.
    pub fn outline_row_in_text(&self, row: &crate::sidebar::Row) -> Option<crate::sidebar::InText> {
        if !row.path.as_os_str().is_empty() {
            return None;
        }
        if self.fold_head(row.depth) {
            Some(crate::sidebar::InText::Closed)
        } else if self.fold_hides(row.depth) {
            Some(crate::sidebar::InText::Hidden)
        } else {
            None
        }
    }

    /// **Each heading's count**, its own text and the headings under it, by
    /// Word's rule — what a writer checks a chapter's length by.
    /// `None` for a code file's symbols and for a chapter in another file.
    fn section_counts(&self, headings: &[crate::sidebar::Heading]) -> Vec<Option<usize>> {
        if self.writes_code() {
            return vec![None; headings.len()];
        }
        let buffer = self.current_buffer();
        let rope = buffer.rope();
        let (id, revision) = (buffer.id(), buffer.revision());
        let mut cache = self.line_counts.borrow_mut();
        if !cache
            .as_ref()
            .is_some_and(|(i, r, _)| (*i, *r) == (id, revision))
        {
            let mut upto = Vec::with_capacity(rope.len_lines() + 1);
            upto.push(0);
            let mut line = String::new();
            for n in 0..rope.len_lines() {
                line.clear();
                line.extend(rope.line(n).chunks());
                let mut units = crate::units::Units::default();
                self.units_in_line(&line, &mut units);
                upto.push(upto[n] + units.total());
            }
            *cache = Some((id, revision, upto));
        }
        let upto = &cache.as_ref().expect("filled above").2;
        let last = upto.len() - 1;
        headings
            .iter()
            .enumerate()
            .map(|(i, heading)| {
                if !heading.path.as_os_str().is_empty() {
                    return None;
                }
                let end = headings[i + 1..]
                    .iter()
                    .find(|next| next.path.as_os_str().is_empty() && next.level <= heading.level)
                    .map_or(last, |next| next.line.min(last));
                let start = (heading.line + 1).min(end);
                Some(upto[end] - upto[start])
            })
            .collect()
    }

    /// `h` in the 大綱: fold what the highlight is on, or the heading holding
    /// it (#37).
    ///
    /// **One key for both, as in the tree**: pressing it again and again walks
    /// out of the branch rather than stopping at the first heading that has
    /// nothing to fold. A heading with nothing under it, or one already
    /// folded, has no fold of its own to close, so the one above it closes and
    /// takes the highlight.
    pub(super) fn fold_outline(&mut self) {
        let Some(here) = self.outline_row_key() else {
            return;
        };
        let headings = self.outline_headings();
        let Some(i) = headings.iter().position(|h| h.key() == here) else {
            return;
        };
        let has_children = headings
            .get(i + 1)
            .is_some_and(|next| next.level > headings[i].level);
        let shut = self
            .outline_panel()
            .is_some_and(|panel| panel.is_folded(&here));
        let target = match has_children && !shut {
            true => here,
            // The nearest heading above it that is shallower than it is.
            false => match headings[..i]
                .iter()
                .rposition(|h| h.level < headings[i].level)
            {
                Some(parent) => headings[parent].key(),
                None => return,
            },
        };
        self.set_outline_fold(target, true);
    }

    /// `l` in the 大綱: open a folded heading. Whether it was folded — if it
    /// was not, the key goes on to mean 「take me there」, as `Enter` does.
    pub(super) fn unfold_outline(&mut self) -> bool {
        let Some(here) = self.outline_row_key() else {
            return false;
        };
        if !self
            .outline_panel()
            .is_some_and(|panel| panel.is_folded(&here))
        {
            return false;
        }
        self.set_outline_fold(here, false);
        true
    }

    /// What the highlighted 大綱 row stands for: the file it is in and the
    /// line it is on, which is what the fold set remembers.
    fn outline_row_key(&self) -> Option<(PathBuf, usize)> {
        let panel = self.outline_panel()?;
        let row = panel.rows().get(panel.selected())?;
        Some((row.path.clone(), row.depth))
    }

    /// The panel showing the 大綱, whichever slot it is in.
    fn outline_panel(&self) -> Option<&crate::sidebar::Sidebar> {
        self.panel(self.showing(crate::sidebar::View::Outline)?)
    }

    /// Fold or open one heading, rebuild the rows, and keep the highlight on
    /// it — folding takes rows away, and a highlight that slid onto whatever
    /// filled the gap would be reading the wrong chapter.
    fn set_outline_fold(&mut self, key: (PathBuf, usize), folded: bool) {
        let Some(side) = self.showing(crate::sidebar::View::Outline) else {
            return;
        };
        if !self
            .panel_mut(side)
            .is_some_and(|p| p.set_folded(key.clone(), folded))
        {
            return;
        }
        self.refresh_sidebar();
        if let Some(panel) = self.panel_mut(side) {
            let at = panel
                .rows()
                .iter()
                .position(|r| (r.path.clone(), r.depth) == key);
            if let Some(at) = at {
                panel.select(at);
            }
        }
    }

    /// The 字典 panel's rows — Feature #215.
    ///
    /// The names are padded to the widest of them so the values line up down a
    /// column, and the padding is counted in **columns** rather than characters
    /// (`拆分` is two characters and four columns wide).
    ///
    /// A row with no value is a heading — the character itself at the top, and
    /// the 陸/臺/港 label above each block when the 拆分表 has more than one
    /// answer. `is_dir` is what the sidebar draws headings with; the flat views
    /// already spend the tree's fields on what they have instead of what a tree
    /// has, and this is that.
    /// 服務器說的那段話，一行一行擺進邊欄（#53 ③）。
    ///
    /// Warning: **原樣的 Markdown**，和浮窗裏那一份一個字不差——邊欄畫它的時候走的是
    /// 同一支行內標記渲染。
    /// **這一行上服務器說的那幾句**，給診斷那一扇。
    ///
    /// 診斷不必問——它是服務器自己推過來的，早就在內存裏，所以這一支和百科一樣
    /// 是現算的純函數。
    /// **這一段改動：改之前那幾行，然後現在這幾行**（`空格 x`/`X`）。
    ///
    /// 記號借 diff 自己的：`-` 是 `HEAD` 說的，`+` 是現在寫的。純添的那一段没有
    /// 上半，剪口那兩種没有下半——那正是它們和「改過」的分別。
    /// **改動那一格的兩稿**（`空格 X`）。
    ///
    /// 和浮窗（`空格 x`）、`:git-diff` 的報告同一份算出來的東西
    /// （`Editor::change_drafts`）：同一份 diff 在兩處要一樣，行號與逐字的記號
    /// 這裏也有。
    pub(super) fn change_rows(&self) -> Vec<crate::sidebar::Row> {
        let drafts = self.change_drafts();
        // 號碼靠右對齊，所以每一行的字都從同一欄起。
        let digits = drafts
            .iter()
            .map(|r| r.line)
            .max()
            .unwrap_or(1)
            .to_string()
            .len();
        drafts
            .iter()
            .map(|row| {
                let mark = match row.gone {
                    true => '-',
                    false => '+',
                };
                let head = format!("{:>digits$}{mark} ", row.line);
                let at = head.len();
                crate::sidebar::Row {
                    path: PathBuf::new(),
                    name: format!("{head}{}", row.text),
                    depth: 0,
                    is_dir: false,
                    expanded: false,
                    wash: Some(match row.gone {
                        true => crate::sidebar::Wash::Gone,
                        false => crate::sidebar::Wash::Added,
                    }),
                    quiet: false,
                    // 記號的偏移跟着前綴挪，不然逐字上色會指到行號上。
                    marks: row.marks.iter().map(|s| s.start + at..s.end + at).collect(),
                    aside: None,
                }
            })
            .collect()
    }

    pub(super) fn problem_rows(&self) -> Vec<crate::sidebar::Row> {
        let Some((loud, said)) = self.problem_here() else {
            return Vec::new();
        };
        let head = match loud {
            crate::problem::Severity::Error => say!("problem.error"),
            crate::problem::Severity::Warn => say!("problem.warn"),
            crate::problem::Severity::Note => say!("problem.note"),
            crate::problem::Severity::Hint => say!("problem.hint"),
        };
        said.into_iter()
            .map(|line| crate::sidebar::Row {
                path: PathBuf::new(),
                name: format!("{head}　{line}"),
                depth: 0,
                is_dir: false,
                expanded: false,
                wash: None,
                quiet: false,
                marks: Vec::new(),
                aside: None,
            })
            .collect()
    }

    pub(super) fn hover_rows(&self) -> Vec<crate::sidebar::Row> {
        let Some(told) = self.hover_here() else {
            return Vec::new();
        };
        told.lines()
            .map(|line| crate::sidebar::Row {
                path: PathBuf::new(),
                name: line.to_string(),
                depth: 0,
                is_dir: false,
                expanded: false,
                wash: None,
                quiet: false,
                marks: Vec::new(),
                aside: None,
            })
            .collect()
    }

    fn dictionary_rows(&self) -> Vec<crate::sidebar::Row> {
        use crate::sidebar::Row;
        let heading = |name: String| Row {
            path: PathBuf::new(),
            name,
            depth: 0,
            is_dir: true,
            expanded: false,
            wash: None,
            quiet: false,
            marks: Vec::new(),
            aside: None,
        };
        let plain = |name: String, quiet: bool| Row {
            path: PathBuf::new(),
            name,
            depth: 0,
            is_dir: false,
            expanded: false,
            wash: None,
            quiet,
            marks: Vec::new(),
            aside: None,
        };
        let Some((ch, answer)) = self.dictionary.as_ref() else {
            return Vec::new();
        };
        let mut rows = vec![heading(ch.clone())];
        let Some(found) = answer else {
            return rows;
        };
        for (line, is_heading) in Self::character_info_lines(found) {
            rows.push(match is_heading {
                true => heading(line),
                false => plain(line, false),
            });
        }
        // **「沒有拆法」寫在下面，淡的，隔一行**。上面那幾行是
        // 這個字的事實，這一句是這一次查詢的事實——擺在上面會讀成一條欄目，擺在
        // 貼着的下一行會讀成最後一欄的註腳。
        if let Some(note) = self.character_info_note(ch, found) {
            rows.push(plain(String::new(), false));
            rows.push(plain(note, true));
        }
        rows
    }

    /// **The answer's lines, as the sidebar sets them**: a field is its
    /// name padded to the widest name, then its value; a heading (a field
    /// with no value, which names the 拆法 below it) is its name alone. The
    /// `bool` says which. `y` copies the same lines, so what is pasted
    /// reads as what was on the screen.
    fn character_info_lines(found: &Found) -> Vec<(String, bool)> {
        let fields = found.said_rows();
        let width = fields
            .iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(name, _)| yumete_cjk::str_width(name))
            .max()
            .unwrap_or(0);
        fields
            .iter()
            .map(|(name, value)| match value.is_empty() {
                true => (name.clone(), true),
                false => {
                    let pad = " ".repeat(width.saturating_sub(yumete_cjk::str_width(name)));
                    (format!("{name}{pad}  {value}"), false)
                }
            })
            .collect()
    }

    /// **The quiet line under a character's info**, when there is one to
    /// say: the 拆分表 is loaded and this 漢字 is not in it, or no table is
    /// loaded at all — two sentences, because the second asks the reader to
    /// do something.
    ///
    /// Only a 漢字 has a 拆法 to miss. Under a letter, a punctuation mark or
    /// an emoji the line would say what nobody asked.
    pub fn character_info_note(&self, ch: &str, found: &Found) -> Option<String> {
        let han = ch.chars().next().is_some_and(yumete_cjk::is_han);
        (!found.divided && han).then(|| match self.chaifen_available() {
            true => say!("ui.not-in-the-table"),
            false => say!("ui.no-table-yet"),
        })
    }

    /// **The character info as plain text**, for `y`: the character on the
    /// first line, then a line to each field, its name before its value.
    /// `None` until the answer has arrived.
    pub fn character_info_text(&self) -> Option<String> {
        let (ch, found) = self.dictionary.as_ref()?;
        let found = found.as_ref()?;
        let mut lines = vec![ch.clone()];
        lines.extend(
            Self::character_info_lines(found)
                .into_iter()
                .map(|(line, _)| line),
        );
        Some(lines.join("\n"))
    }

    /// **What the text's `y` copies while the character info floats**: the
    /// answer, as `y` under the change band copies the old text. A count
    /// before it (`3y`) asks for the text's yank and gets it.
    pub(super) fn character_info_to_copy(&self, operator_count: Option<usize>) -> Option<String> {
        if operator_count.is_some() || self.info_afloat() != Some(crate::sidebar::Info::Dictionary)
        {
            return None;
        }
        self.character_info_text()
    }

    /// Look this character up in the 拆分表 — `空格 N`, and `Tab` on a
    /// candidate (#215).
    ///
    /// The editor does not hold the table: yume does, and only the front end
    /// has it. So the character is parked here and the panel is opened empty;
    /// the answer arrives on the next pass through the loop, one frame later,
    /// which is not long enough for a reader to see the gap.
    ///
    /// Warning: **The keys stay in the editor.** The panel is opened to be glanced
    /// at while the writing goes on, so nothing is gained by moving the cursor
    /// into it — the same rule `空格 K` keeps. `q` in the sidebar is still the way
    /// in, for a gloss too long to read at a glance.
    pub fn look_up(&mut self, ch: &str) -> bool {
        self.look_up_here(ch, false)
    }

    /// **`空格 n`：只浮一個窗**。
    ///
    /// 同一個問題、同一份答案，畫在光標旁邊而不是邊欄裏——而且**一點都不碰邊
    /// 欄**：邊欄是容器，只由人開由人關，看一眼字不該讓工作區變樣。
    ///
    /// 回 `false` 表示這一下是**關掉**（再按一次收起來）。
    pub fn look_up_afloat(&mut self, ch: &str) -> bool {
        self.look_up_here(ch, true)
    }

    /// 兩個問法共用的那一半（#426：它們差的只是容器）。
    fn look_up_here(&mut self, ch: &str, afloat: bool) -> bool {
        // Warning: **同一個字再問一次纔算「收起來」。** `Tab` 選候選也走這一支，
        // 問的是另一個字——那是換一份答案，不是關窗，所以它走不收起的那一支。
        let same = self.dictionary.as_ref().is_some_and(|(at, _)| at == ch);
        match same {
            true if !self.ask_for_info(crate::sidebar::Info::Dictionary, afloat) => {
                self.panel_focus = None;
                return false;
            }
            true => {}
            false => self.put_this_info_here(crate::sidebar::Info::Dictionary, afloat),
        }
        self.dictionary_query = Some(ch.to_string());
        // Asked, unanswered: what is showing until the answer arrives is the
        // character alone, which is not the same panel as 「查不到」.
        self.dictionary = Some((ch.to_string(), None));
        // **Where the question was asked from.** The answer stays up while the
        // cursor is still there and goes when it leaves — nothing has to close
        // it, which is the whole of why this slot holds no state (#293).
        self.dictionary_anchor = Some(self.sel.head());
        self.panel_scroll = 0;
        // **問的時候不交鍵。** 鍵留在原處——編輯區、檔案樹，哪兒來的還在哪兒。
        // 那一扇是給人瞥一眼的，交了鍵就得按 `q` 纔寫得下去。同 `空格 K`。
        self.refresh_sidebar();
        true
    }

    /// The character `Space d` or `Tab` asked about, for the front end to
    /// answer once (#215).
    pub fn take_dictionary_query(&mut self) -> Option<String> {
        self.dictionary_query.take()
    }

    /// The answer to [`Editor::take_dictionary_query`].
    ///
    /// Dropped if the reader has since asked about a different character —
    /// the answer to last frame's question must not overwrite this frame's.
    pub fn set_dictionary(&mut self, ch: &str, found: Found) {
        if self.dictionary.as_ref().is_some_and(|(at, _)| at != ch) {
            return;
        }
        self.dictionary = Some((ch.to_string(), Some(found)));
        self.refresh_sidebar();
    }

    /// **這一則字典該不該浮在光標旁邊**——那一格没開，而此刻擺的正是字典。
    pub fn dictionary_afloat(&self) -> Option<(&str, Option<&Found>)> {
        (self.info_afloat() == Some(crate::sidebar::Info::Dictionary))
            .then(|| self.dictionary())
            .flatten()
    }

    pub fn dictionary(&self) -> Option<(&str, Option<&Found>)> {
        self.dictionary
            .as_ref()
            .map(|(ch, answer)| (ch.as_str(), answer.as_ref()))
    }

    /// Whether the keys are in either panel.
    pub fn sidebar_focused(&self) -> bool {
        self.panel_focus().is_some()
    }

    /// What the sidebar's keys are, for the status line to say while it has
    /// them.
    ///
    /// A pane that takes the keys has to say how to give them back, in the
    /// place a reader already looks for what is going on.
    ///
    /// Warning: **百科那一頁是一段文章**，没有行可以 `l` 進去、也没有行可以 `h` 收
    /// 起，`R` 重讀的是一張單子而不是一條詞條——這一行不寫那三個鍵（「拿走鍵的
    /// 那一半有義務」說清楚）。
    pub fn sidebar_keys(&self) -> String {
        let article = self.info_now() == Some(crate::sidebar::Info::Wiki)
            && self
                .panel_focus()
                .and_then(|side| self.panel(side))
                .is_some_and(|p| p.view() == crate::sidebar::View::Info);
        // **The keys from the table, the words from the message files**:
        // each part is dropped when its keys are bound to
        // something else, and the reader's own keys join it.
        use crate::input::Key;
        let (walk, page) = match article {
            true => (
                say!("hint.sidebar.scroll"),
                say!("hint.sidebar.word.half-page"),
            ),
            false => (
                say!("hint.sidebar.word.move"),
                say!("hint.sidebar.word.page"),
            ),
        };
        let mut parts: Vec<(&[(Key, PlaceCmd)], String)> = vec![
            (
                &[
                    (Key::Char('j'), PlaceCmd::MoveLineDown),
                    (Key::Char('k'), PlaceCmd::MoveLineUp),
                ],
                walk,
            ),
            (
                &[
                    (Key::Char('J'), PlaceCmd::PageDown),
                    (Key::Char('K'), PlaceCmd::PageUp),
                ],
                page,
            ),
            (
                &[
                    (Key::Char('g'), PlaceCmd::GotoFileStart),
                    (Key::Char('G'), PlaceCmd::GotoLastLine),
                ],
                say!("hint.sidebar.word.ends"),
            ),
        ];
        if !article {
            parts.push((
                &[(Key::Char('l'), PlaceCmd::ExpandEntry)],
                say!("hint.sidebar.word.enter"),
            ));
            parts.push((
                &[(Key::Char('h'), PlaceCmd::CollapseEntry)],
                say!("hint.sidebar.word.collapse"),
            ));
        }
        parts.push((
            &[(Key::Tab, PlaceCmd::NextSidebarView)],
            say!("hint.sidebar.other-view"),
        ));
        parts.push((
            &[(Key::Char('w'), PlaceCmd::CycleSidebarWidth)],
            say!("hint.sidebar.width"),
        ));
        if !article {
            parts.push((
                &[(Key::Char('R'), PlaceCmd::RefreshSidebar)],
                say!("hint.sidebar.word.reread"),
            ));
        }
        parts.push((
            &[(Key::Ctrl('w'), PlaceCmd::WindowMode)],
            say!("hint.sidebar.word.next-region"),
        ));
        parts.push((
            &[(Key::Char('q'), PlaceCmd::LeaveSidebar)],
            say!("hint.to-the-text"),
        ));
        parts
            .into_iter()
            .filter_map(|(spec, words)| {
                let keys = self.place_hint(yumete_cjk::actions::Place::Sidebar, spec)?;
                Some(format!("{keys} {words}"))
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// How many rows `J`/`K` move in a list — a screenful of a sidebar, near
    /// enough. The sidebar does not know how tall it is drawn (the front end
    /// does), and a list moves by a *fixed* amount for the same reason `J`
    /// moves by half a page in the text: the eye keeps its place.
    pub(super) const PAGE_IN_A_LIST: usize = 12;

    /// Run one key while the sidebar has the keys.
    ///
    /// The same letters that move in the text move here — `j`/`k` down and up,
    /// `l` into, `h` out of — so there is nothing new to learn; only what they
    /// move through is different.
    pub(super) fn on_sidebar_key(&mut self, key: Key) {
        let Some(side) = self.panel_focus() else {
            self.panel_focus = None;
            return;
        };
        // The search panel's own keys come first: a form and a list of hits,
        // not rows of a tree (#419). What it does not take comes back to the
        // table, in `on_search_panel_key`.
        if self.panel(side).map(|p| p.view()) == Some(crate::sidebar::View::Search) {
            return self.on_search_panel_key(key);
        }
        self.on_sidebar_table_key(key);
    }

    /// **A sidebar's key, by its table**: the reader's `[keys.sidebar]`, then the default.
    ///
    /// Under vim a count typed here is kept for `C-w`, as one typed in the
    /// text is: `2 C-w l` goes into the windows and one further. A digit the
    /// table binds is the table's.
    pub(super) fn on_sidebar_table_key(&mut self, key: Key) {
        let place = yumete_cjk::actions::Place::Sidebar;
        let commands = self.commands_in(place, key);
        if let (None, Key::Char(digit @ '0'..='9'), true) = (&commands, key, self.vim_keymap()) {
            if digit != '0' || self.sidebar_count.is_some() {
                let digit = digit.to_digit(10).unwrap_or(0) as usize;
                self.sidebar_count = Some(
                    self.sidebar_count
                        .unwrap_or(0)
                        .saturating_mul(10)
                        .saturating_add(digit)
                        .min(1_000_000),
                );
                return;
            }
        }
        if let Some(commands) = commands {
            self.run_in_place(place, &commands, |e, name| e.sidebar_command(name));
        }
        self.sidebar_count = None;
    }

    /// **One of a sidebar's commands**, in whichever view the slot shows:
    /// what every panel answers first, then the view's own.
    fn sidebar_command(&mut self, name: PlaceCmd) {
        let Some(side) = self.panel_focus() else {
            return;
        };
        if self.panel_command_in_common(name, side) {
            return;
        }
        use crate::sidebar::View;
        match self.panel(side).map(|p| p.view()) {
            // Its own verbs were answered before the table; these are its
            // moving keys.
            Some(View::Search) => self.search_panel_command(name),
            None => {}
            // **百科是一段文章，要滾不要走**：它軟折行，只有畫的
            // 那一頭數得出屏幕行，所以它的捲軸自己存一份（`wiki_scroll`）。
            Some(View::Info) => match self.info_now() {
                Some(crate::sidebar::Info::Wiki) => self.scroll_wiki(name),
                _ => self.info_command(name, side),
            },
            // 雙鏈: `v` flips the look, `h`/`l` fold — before the list's own.
            Some(View::Links) if self.links_panel_command(name) => {}
            Some(view) => self.list_command(name, side, view),
        }
    }

    /// One of a list's commands: the tree, the buffers, the outline, the
    /// links.
    fn list_command(
        &mut self,
        name: PlaceCmd,
        side: crate::sidebar::Side,
        view: crate::sidebar::View,
    ) {
        // The 大綱's fold commands are answered before the borrow below,
        // because they need the whole editor: only it knows how deep each
        // heading sits (#37).
        if view == crate::sidebar::View::Outline && self.outline_row_key().is_some() {
            match name {
                // Out of a branch, as `h` is in the tree.
                PlaceCmd::CollapseEntry => return self.fold_outline(),
                // Into one. On a folded heading `l` opens it rather than
                // jumping — 「more of this」 is what it already means in the
                // tree. It falls through on any other row, and `Enter` never
                // folds at all: that is the key that goes, and a heading is a
                // place whether or not it is holding others.
                PlaceCmd::ExpandEntry if self.unfold_outline() => return,
                _ => {}
            }
        }
        let Some(sidebar) = self.panel_mut(side) else {
            return;
        };
        match name {
            PlaceCmd::MoveLineDown => sidebar.step(true),
            PlaceCmd::MoveLineUp => sidebar.step(false),
            // **A list pages by the same keys the page does.** `J`/`K` are
            // half a page in the text; a 700-chapter outline is the one list
            // where walking it by `j` is not walking, and `PageDown` is not on
            // every keyboard a novelist owns.
            PlaceCmd::PageDown => {
                for _ in 0..Self::PAGE_IN_A_LIST {
                    sidebar.step(true);
                }
            }
            PlaceCmd::PageUp => {
                for _ in 0..Self::PAGE_IN_A_LIST {
                    sidebar.step(false);
                }
            }
            // …and the ends, spelled as they are in the text.
            PlaceCmd::GotoFileStart => sidebar.go_to_end(false),
            PlaceCmd::GotoLastLine => sidebar.go_to_end(true),
            PlaceCmd::CollapseEntry => sidebar.collapse(),
            PlaceCmd::ExpandEntry | PlaceCmd::OpenEntry => self.open_the_entry(side),
            // `m` marks the file under the highlight to be compared with;
            // `M` opens the one under it and compares, the marked on the
            // left — VS Code's Select for Compare and Compare with Selected.
            PlaceCmd::DiffMarkEntry | PlaceCmd::DiffMarkedEntry
                if view == crate::sidebar::View::Explorer =>
            {
                let Some(path) = self.panel(side).and_then(|p| p.file_under_highlight()) else {
                    self.status = say!("diff.tree-not-a-file");
                    return;
                };
                match name {
                    PlaceCmd::DiffMarkEntry => self.diff_mark_file(path),
                    _ => {
                        if let Err(err) = self.open_file(&path) {
                            self.status = say!("buffer.cannot-open", path.display(), err);
                            return;
                        }
                        self.panel_focus = None;
                        self.diff_with_marked();
                        self.refresh_sidebar();
                    }
                }
            }
            // The outline's rows are the document's sections: `A-j`/`A-k`
            // move the highlighted one, as they do on its heading in the text.
            PlaceCmd::MoveSectionDown if view == crate::sidebar::View::Outline => {
                self.move_section_from_outline(side, true)
            }
            PlaceCmd::MoveSectionUp if view == crate::sidebar::View::Outline => {
                self.move_section_from_outline(side, false)
            }
            _ => {}
        }
    }

    /// The row under the highlight, gone into: a file opened, a buffer
    /// shown, a heading or a line gone to.
    fn open_the_entry(&mut self, side: crate::sidebar::Side) {
        let outline = self
            .panel(side)
            .is_some_and(|p| p.view() == crate::sidebar::View::Outline);
        let Some(sidebar) = self.panel_mut(side) else {
            return;
        };
        let chosen = sidebar.activate();
        match chosen {
            Some(crate::sidebar::Chosen::File(path)) => {
                if let Err(err) = self.open_file(&path) {
                    self.status = say!("buffer.cannot-open", path.display(), err);
                }
                // Entering a file means going to write in it.
                self.panel_focus = None;
                self.refresh_sidebar();
            }
            Some(crate::sidebar::Chosen::Buffer(i)) => {
                self.show_buffer(i);
                self.panel_focus = None;
                self.refresh_sidebar();
            }
            Some(crate::sidebar::Chosen::Line(line)) => {
                self.goto_line(line + 1);
                self.centre_off_the_page();
                if outline {
                    self.open_folds_over(line);
                }
                self.panel_focus = None;
            }
            Some(crate::sidebar::Chosen::FileLine(path, line)) => {
                match self.open_included_file(&path) {
                    Ok(()) => {
                        self.goto_line(line + 1);
                        self.centre_off_the_page();
                    }
                    Err(err) => self.status = say!("buffer.cannot-open", path.display(), err),
                }
                self.panel_focus = None;
                self.refresh_sidebar();
            }
            None => {}
        }
    }

    /// **How many fields the bottom layer holds** — what its scrolling is
    /// clamped to (#293).
    ///
    /// Warning: **Fields, not drawn lines.** A value too long for the column wraps,
    /// and only the front end knows how wide the column is — so scrolling by
    /// line would have to be clamped by a number the editor cannot work out.
    /// A field is also the better step: it is the thing a reader is looking
    /// for, and one press moves to the next one whether it took one row or
    /// four.
    /// **信息那一格有幾行可讀**——`j`/`k` 走到這裏為止。
    ///
    /// Warning: **和畫出來的那幾行是同一個數。** 兩邊各算一次是「滾到底之後還
    /// 能再按三下」那一族 bug 的來源，所以行是列表的一律問 [`Editor::info_rows`]。
    pub fn info_len(&self, side: crate::sidebar::Side) -> usize {
        match self.info_in_this_sidebar(side) {
            Some(crate::sidebar::Info::Record) => {
                self.detail().map_or(0, |detail| detail.rows.len())
            }
            Some(crate::sidebar::Info::Wiki) => self
                .wiki_here()
                .map_or(0, |view| view.as_prose().lines().count()),
            Some(_) => self.info_rows(side).len(),
            None => 0,
        }
    }

    /// **What the picker is standing on, to be shown beside the list** — the
    /// head of the file, the head of the buffer, or the lines around a row:
    /// the list on the left, the preview on the right.
    ///
    /// `rows` lines at most, and the answer is kept until the highlight moves
    /// off it: without that, holding `j` down would read a file per keystroke.
    ///
    /// Once the entry has been paged ([`super::preview_paging`]) the answer
    /// is the page it was paged to instead of its head.
    ///
    /// What it shows is noted for the hint row, which reads nothing itself:
    /// whether the entry has more rows than the pane. A head is asked for
    /// one row more than the pane for that, and cut to `rows`.
    pub fn picker_preview(&self, rows: usize) -> Option<(String, Vec<String>)> {
        use crate::picker::Item;
        let item = self.picker.as_ref()?.chosen()?;
        let pane = self.preview_pane_rows();
        if let Some(page) = self.paged_preview(&item, rows) {
            self.note_the_preview_has_more(&item, pane.map(|_| page.more));
            return Some((page.name, page.lines));
        }
        // The rows around a place are counted from its line, so a place is
        // asked for as it is drawn.
        let want = match (&item, pane) {
            (Item::Place(..), _) | (_, None) => rows,
            (_, Some(pane)) => rows.max(pane + 1),
        };
        let head = self.preview_head(item.clone(), want);
        let len = head.as_ref().map(|(_, lines)| lines.len());
        self.note_the_preview_has_more(
            &item,
            pane.map(|pane| self.head_has_more(&item, len, want, pane)),
        );
        let (name, mut lines) = head?;
        lines.truncate(rows);
        Some((name, lines))
    }

    /// The head of an entry's preview: `rows` rows of it from its top, or
    /// around the line a place stands on.
    pub(super) fn preview_head(
        &self,
        item: crate::picker::Item,
        rows: usize,
    ) -> Option<(String, Vec<String>)> {
        let entry = item.clone();
        let head = |text: &str| -> Vec<String> {
            text.lines()
                .take(rows)
                .map(|l| l.replace('\t', "    "))
                .collect()
        };
        match item {
            // 預覽一個項目：它的會話裏開着哪幾個檔。
            crate::picker::Item::Project(path) => {
                let files = self.session_files_of(Path::new(&path));
                let shown = match files.is_empty() {
                    true => vec![say!("recent.no-session-there")],
                    false => files
                        .iter()
                        .take(rows)
                        .map(|p| p.display().to_string())
                        .collect(),
                };
                Some((path, shown))
            }
            // 預覽一個目錄：它裝着什麽——同 helix，也同上面那一格項目。
            crate::picker::Item::Dir(name) => {
                let here = self.picker.as_ref().and_then(|p| p.root.clone())?;
                let full = match name.trim_end_matches('/') {
                    ".." => here.parent().map(Path::to_path_buf)?,
                    one => here.join(one),
                };
                let sieve = self
                    .picker
                    .as_ref()
                    .and_then(|p| p.sieve.clone())
                    .unwrap_or_default();
                self.preview_reads.folder();
                let (dirs, files) = crate::editor::list_one_level(&full, &sieve);
                let shown: Vec<String> = dirs
                    .into_iter()
                    .map(|d| d + "/")
                    .chain(files)
                    .take(rows)
                    .collect();
                Some((name, shown))
            }
            crate::picker::Item::File(path) | crate::picker::Item::Changed(path, _) => {
                let full = match self.picker.as_ref().and_then(|p| p.root.as_ref()) {
                    Some(root) => root.join(&path),
                    None => PathBuf::from(&path),
                };
                // Already open? Then the buffer is the truer answer: it holds
                // what has been typed and not saved.
                if let Some(open) = self
                    .buffers
                    .iter()
                    .find(|b| b.path() == Some(full.as_path()))
                {
                    return Some((path, head(&open.text())));
                }
                // A directory, a 14 MB 碼表, a binary: read the head and
                // nothing more, once, and say nothing rather than guess.
                //
                // Warning: **真的只讀頭上那幾行。** `fs::read_to_string`
                // 會把整個文件讀進內存再切掉 99.99%，用 `jk` 快速走過一張
                // 十幾兆的碼表就會卡死十幾二十秒。
                self.file_head(&entry, &full, rows)
                    .map(|lines| (path, lines))
            }
            crate::picker::Item::Buffer(i, name) => {
                let buffer = self.buffers.get(i)?;
                // A preview has no text to show: one line says what it is.
                if let Some(main) = buffer.preview_main() {
                    // Inside the project, from its top.
                    let root = self.project_root();
                    let root = self.real_path(&root).unwrap_or(root);
                    let shown = main.strip_prefix(&root).unwrap_or(main);
                    let note = match buffer.preview_kind() {
                        Some(crate::buffer::PreviewKind::Markdown) => {
                            say!("preview.picker-note-markdown", shown.display())
                        }
                        _ => say!("preview.picker-note", shown.display()),
                    };
                    return Some((name, vec![note]));
                }
                Some((name, head(&buffer.text())))
            }
            // A clipboard entry is already the whole of what it is.
            // **寄存器那一扇也有預覽**：畫的那一支「有没有東西都把框畫出來」，回
            // `None` 就是一個空框。名單上那一行只容得下一行（`one_line`），而取過的東西常
            // 常是好幾行：要看全的正是這裏。
            //
            // Warning: **系統剪貼板那一條没有預覽。** 只有前端讀得了系統剪貼板，而
            // 高亮每挪一格就去讀一次是一件有副作用的事。核心手上没有的東西，這
            // 一支不猜。
            crate::picker::Item::Paste(Some(which), _) => {
                let (name, text) = self.paste_menu().into_iter().nth(which)?;
                Some((name, head(&text)))
            }
            // 系統剪貼板那一條：面板開那一刻問來的那一份（`take_clipboard_peek`）。
            crate::picker::Item::Paste(None, name) => {
                Some((name, head(self.clipboard_seen.as_deref()?)))
            }
            // **A reference, with the lines around it**, the
            // way helix's reference picker previews.
            //
            // A file that is not open is read once for those rows, as far
            // as them and no further, and they are kept until the highlight
            // moves.
            crate::picker::Item::Place(label, path, line, _) => {
                let lines = match self.preview_source(&entry) {
                    Some(_) => (line.saturating_sub(rows / 2)..line + rows / 2 + 1)
                        .map_while(|n| self.line_of_file(&path, n))
                        .collect(),
                    None => self.rows_around(&entry, &path, line, rows),
                };
                Some((label, lines))
            }
            // A code action's title is the whole of what there is to show.
            crate::picker::Item::Action(..) => None,
            // **The file read in the highlighted encoding**: the
            // head of it, so the reader sees which one makes sense.
            crate::picker::Item::Encoding(name, path, word) => {
                let encoding = crate::encoding::by_name(word)?;
                let mut head_bytes = vec![0u8; 8 * 1024];
                let mut file =
                    super::preview_paging::Counted::open(Path::new(&path), &self.preview_reads)?;
                let got = std::io::Read::read(&mut file, &mut head_bytes).ok()?;
                head_bytes.truncate(got);
                let text = encoding
                    .decode_without_bom_handling(&head_bytes)
                    .0
                    .into_owned();
                Some((name, text.lines().take(rows).map(str::to_string).collect()))
            }
            // **A `:history` row, read as the picker reads**: the version's
            // text, its difference from the buffer, or what it changed.
            row @ (crate::picker::Item::Version(..)
            | crate::picker::Item::UndoState(..)
            | crate::picker::Item::Commit(..)) => Some(self.history_preview(&row, 0, rows)),
            crate::picker::Item::Revision(_, row) => Some(self.revision_preview(&row, rows)),
            // The template as it is written, placeholders and all.
            crate::picker::Item::Template(name, path, _) => self
                .file_head(&entry, &path, rows)
                .map(|lines| (name, lines)),
            // **The entry itself, beside the list of names.** The preview a
            // picker already has shows the highlighted entry — no second
            // mechanism.
            crate::picker::Item::Wiki(name, _) => {
                let view = self.wiki_view_of(&name)?;
                let lines = view
                    .parts
                    .iter()
                    .flat_map(|part| part.lines.iter().map(|l| l.text().to_string()))
                    .filter(|l| !l.trim().is_empty())
                    .take(rows)
                    .collect();
                Some((view.name, lines))
            }
        }
    }

    /// Whether the preview is the head of a file or of a buffer, which can
    /// be asked for more lines than are drawn; lines around a place are
    /// centred on it, and the other previews are whole as they are.
    pub fn picker_preview_is_a_head(&self) -> bool {
        use crate::picker::Item;
        self.picker
            .as_ref()
            .and_then(crate::picker::Picker::chosen)
            .is_some_and(|item| {
                matches!(item, Item::File(_) | Item::Changed(..) | Item::Buffer(..))
            })
            || self.picker_preview_colours_as().is_some()
    }

    /// **`C-s` `C-v`: what the picker stands on, in a new window** below or
    /// beside (helix's `Action::HorizontalSplit` and `VerticalSplit`). Only a
    /// file, a buffer or a place has a window to open in; any other entry
    /// is taken as `Enter` takes it, as helix's pickers that have no window
    /// ignore the action. A window that has no room for the split keeps the
    /// picker open, its query and highlight with it.
    fn choose_into_a_split(&mut self, how: crate::window::Split) {
        use crate::picker::Item;
        let windowed = self
            .picker
            .as_ref()
            .and_then(crate::picker::Picker::chosen)
            .is_some_and(|item| {
                matches!(
                    item,
                    Item::File(_) | Item::Changed(..) | Item::Buffer(..) | Item::Place(..)
                )
            });
        if windowed && !self.split_window(how) {
            return;
        }
        self.choose_from_picker();
    }

    /// **`A-Enter`: what the picker stands on, opened, and the picker kept**
    /// (helix's picker runs the entry's action with `Action::Replace` and
    /// does not close), its query, highlight and list as they were and its
    /// walk still filling, so the next entry is one key away. An entry
    /// that opens a picker or a prompt of its own (a folder, an action)
    /// leaves that one standing.
    fn choose_and_keep_the_picker(&mut self) {
        if self
            .picker
            .as_ref()
            .and_then(crate::picker::Picker::chosen)
            .is_none()
        {
            return self.choose_from_picker();
        }
        let filling = self.filling.take();
        self.choose_from_picker();
        if self.picker.is_none() && self.mode == Mode::Normal {
            if let Some(picker) = self.last_picker.clone() {
                self.picker = Some(picker);
                self.mode = Mode::Picker;
                self.filling = filling;
            }
        }
    }

    /// Open whatever the picker is standing on — from either layer.
    fn choose_from_picker(&mut self) {
        let chosen = self.picker.as_ref().and_then(crate::picker::Picker::chosen);
        // Warning: **篩不出東西的時候 `Enter` 不關窗**：關掉的話，打錯一個字母按了
        // `Enter`，面板和打過的那幾個字都没了，要重開一次、重打一遍。helix 的挑選
        // 器在這一步什麼都不做。那句話照說，窗留着，退一格就
        // 改得動。
        //
        // In the revision picker a query no row answers is a revision.
        let typed = self
            .picker
            .as_ref()
            .filter(|p| p.revisions)
            .map(|p| p.query().trim().to_string())
            .filter(|query| !query.is_empty());
        match (&chosen, typed) {
            (None, Some(typed)) => return self.open_typed_revision(&typed),
            (None, None) => {
                self.status = say!("picker.nothing-matched");
                return;
            }
            // The changed-files list takes this picker's place only once
            // git has answered: a revision with nothing to list leaves the
            // revisions standing.
            (Some(crate::picker::Item::Revision(_, row)), _) => {
                return self.open_revision_row(row, false);
            }
            _ => {}
        }
        // **根要在關掉挑選器之前取**：關掉就連根一起没了。The sieve too: the
        // explorer keeps what `A-h` set as it walks.
        let root = self.picker.as_ref().and_then(|p| p.root.clone());
        let sieve = self
            .picker
            .as_ref()
            .and_then(|p| p.sieve.clone())
            .unwrap_or_else(Self::explorer_sieve);
        // helix's jump list picker centres a place off the page; its other
        // pickers centre it wherever it is (`align_view`).
        let jumps = self
            .picker
            .as_ref()
            .is_some_and(|p| p.title == say!("picker.jumplist"));
        let since = self.picker.as_ref().and_then(|p| p.since.clone());
        // How a `:history` row reads is asked while its list is open: the
        // version before it is found on the list.
        let reading = chosen
            .as_ref()
            .filter(|row| {
                matches!(
                    row,
                    crate::picker::Item::Version(..) | crate::picker::Item::Commit(..)
                )
            })
            .map(|row| self.history_reading(row));
        self.close_picker();
        match chosen {
            Some(crate::picker::Item::File(path) | crate::picker::Item::Changed(path, _)) => {
                let full = match &root {
                    Some(root) => root.join(&path),
                    None => PathBuf::from(&path),
                };
                if let Err(err) = self.open_file(&full) {
                    self.status = say!("buffer.cannot-open", path, err);
                    return;
                }
                // Beside the commit the list counts from. A deleted file
                // opens empty, so its column of old text is all there is; an
                // unsaved buffer outside the repository, named by its whole
                // path, has no version there and only opens.
                if let (Some(since), Some(root)) = (since, &root) {
                    self.note_compared_file(&since, &path);
                    if Path::new(&path).is_relative() {
                        let encoding = self.current_buffer().encoding_on_disk();
                        let text = crate::vcs::Changes::text_in(
                            root,
                            since.name_then(&path),
                            &since.base,
                            encoding,
                        );
                        match text {
                            Ok(text) => self.show_git_diff(&since.commit, Ok(text)),
                            // New since the commit: nothing to stand beside.
                            Err(crate::vcs::NoText::Missing) => {
                                self.status = say!("diff.new-since", since.commit)
                            }
                            Err(crate::vcs::NoText::Unreadable) => {
                                self.status = say!("history.commit-unreadable")
                            }
                            Err(crate::vcs::NoText::Git(why)) => {
                                self.show_git_diff(&since.commit, Err(why))
                            }
                        }
                    }
                }
            }
            // **換項目＝去那裏重新開始**，由前端 `chdir` ＋ `exec`。
            Some(crate::picker::Item::Project(path)) => {
                self.reopen_request = Some(PathBuf::from(path));
            }
            // **A directory is a step, not a choice.** The picker was closed
            // two lines up because every other item closes it; this one opens
            // it again one level along, which is what browsing is.
            Some(crate::picker::Item::Dir(name)) => {
                let here = root.unwrap_or_else(|| self.working_dir());
                let there = match name.trim_end_matches('/') {
                    ".." => here.parent().map(Path::to_path_buf).unwrap_or(here),
                    name => here.join(name),
                };
                self.browse(&there, sieve);
            }
            Some(crate::picker::Item::Buffer(i, _)) => self.show_buffer(i),
            Some(crate::picker::Item::Paste(Some(which), _)) => self.paste_from_menu(which),
            // The system clipboard is the front end's to read.
            Some(crate::picker::Item::Paste(None, _)) => self.clipboard_paste(true),
            // **釘住它**，直到光標一動。面板關掉，鍵回正文——
            // 「直到光標移動」本來就要求鍵已經不在面板裏了。
            Some(crate::picker::Item::Wiki(name, _)) => self.pin_wiki_entry(name),
            Some(crate::picker::Item::Place(_, path, line, column)) => {
                self.go_to_place(&path, line, column);
                match jumps {
                    true => self.centre_off_the_page(),
                    false => self.centre_here(),
                }
            }
            Some(crate::picker::Item::Action(which, _)) => self.take_action(which),
            Some(crate::picker::Item::Encoding(_, path, word)) => {
                if let Err(err) = self.open_file_as(&path, crate::encoding::by_name(word)) {
                    self.status = say!("buffer.cannot-open", path.display(), err);
                }
            }
            Some(row @ (crate::picker::Item::Version(..) | crate::picker::Item::Commit(..))) => {
                if let Some(reading) = reading {
                    self.open_history_row(&row, &reading);
                }
            }
            Some(crate::picker::Item::UndoState(_, state, revision)) => {
                self.go_to_undo_state(state, revision)
            }
            // Taken before the picker closed.
            Some(crate::picker::Item::Revision(..)) => {}
            Some(crate::picker::Item::Template(_, path, _)) => self.insert_template(&path),
            None => self.status = say!("picker.nothing-matched"),
        }
    }

    /// **`:wiki <詞條名>` —— 一扇挑詞條的面板**，像「找命令」那一扇：每行是詞條
    /// 加一截內容（用 … 省略），`Tab`/`S-Tab` 上下走，選中的條目浮窗顯示或者在
    /// 右邊欄顯示（如果右邊欄開着），`Enter` 之後把浮窗與面板釘住，直到光標移動。
    ///
    /// 四件事這扇面板本來就有：`Tab`/`S-Tab` 走單子、右邊那半是預覽、打字就篩、
    /// `Enter` 挑中。另加的只有「釘住」。
    pub(super) fn open_wiki_picker(&mut self, name: &str) {
        if self.wiki.by_name.is_empty() {
            self.status = say!("wiki.none", self.book_wiki_path().display());
            return;
        }
        // 一個名字一行——同名的幾條（這本書的、全局的）是同一頁的幾節，不是
        // 幾行（`wiki_view_of`）。`BTreeMap` 進來的時候就是排好的。
        let items = self
            .wiki
            .by_name
            .iter()
            .map(|(name, found)| {
                let blurb = found
                    .first()
                    .and_then(|&i| self.wiki.entries.get(i))
                    .and_then(|e| e.body.iter().find(|l| !l.trim().is_empty()))
                    .map(|l| blurb_of(l.trim()))
                    .unwrap_or_default();
                crate::picker::Item::Wiki(name.clone(), blurb)
            })
            .collect();
        let mut picker = crate::picker::Picker::new(&say!("picker.wiki"), items);
        for c in name.chars() {
            picker.push(c);
        }
        self.show_the_picker(picker);
    }

    /// **Which encoding to open a file in**: the ones that read
    /// it, the likeliest first, each previewed as the file would read.
    pub(super) fn open_encoding_picker(&mut self, asked: &crate::encoding::Undecided) {
        // One at a time: a second file waits for the picker on the first.
        if self.asking_an_encoding() {
            self.encodings_to_ask.push(asked.clone());
            return;
        }
        let items = asked
            .candidates
            .iter()
            .map(|e| {
                let name = crate::encoding::name(e);
                crate::picker::Item::Encoding(name.to_string(), asked.path.clone(), name)
            })
            .collect();
        let shown = asked
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let picker = crate::picker::Picker::new(&say!("encoding.picker-title", shown), items);
        self.show_the_picker(picker);
    }

    /// Open a picker over the files of the project (`Space f`).
    //
    // (`blurb_of` 在檔尾，和別的自由函數放在一起。)
    ///
    /// **Two orders, one list.** What is gathered puts the writing
    /// first: the prose — `.md`, `.txt`, `.typ` and the rest of
    /// [`PROSE`] — comes first in path order, which for a novel is chapter
    /// order, and everything else (the build files, the code, the
    /// `Cargo.lock`) follows. What is *offered* is then that list with the
    /// files this session has been in lifted to the top
    /// ([`Editor::visited`]), because the one being written is what 「open a
    /// file」 most often means. Both are tie-breakers: once anything is typed,
    /// the match decides.
    pub(super) fn open_file_picker(&mut self) {
        self.open_file_picker_in(self.root(), crate::editor::Sieve::default());
    }

    /// **`空格 e` — the explorer**: one directory at a time (after helix's
    /// `file_explorer`).
    ///
    /// Not the file tree in the sidebar and not `空格 f` either. `空格 f` is
    /// for a name you can already half spell; this is for a book you are
    /// looking *through* — the directory you are in, `..` to go up, Enter on a
    /// directory to go down. As in helix, it is its picker widget, not a
    /// tree, with `../` as the first row and the preview pane showing
    /// whatever the highlight stands on.
    ///
    /// Warning: **the title is the path, and that is the whole of the title.**
    /// There is nothing to translate and nothing to keep in step: a reader
    /// browsing needs to know which directory this is, which no fixed word
    /// can say.
    pub(super) fn open_explorer(&mut self) {
        let root = self.root();
        self.browse(&root, Self::explorer_sieve());
    }

    /// **The explorer shows everything at first**, hidden and
    /// ignored entries included, as helix's file explorer does (its own
    /// `[editor.file-explorer]` filters all default to off, unlike the file
    /// picker's). It lists one directory, so showing more costs nothing.
    pub(super) fn explorer_sieve() -> crate::editor::Sieve {
        crate::editor::Sieve {
            hidden: true,
            ignored: true,
            ..Default::default()
        }
    }

    /// `空格 E` — the same, at the directory this file is in (helix's
    /// `file_explorer_in_current_buffer_directory`).
    ///
    /// A buffer with no file of its own has no directory, so that falls back
    /// to the working directory — the same answer `空格 F` gives.
    pub(super) fn open_explorer_here(&mut self) {
        let here = self
            .current_buffer()
            .path()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.working_dir());
        self.browse(&here, Self::explorer_sieve());
    }

    /// List one directory on the picker — the explorer, and every step of it.
    ///
    /// Re-entered on every Enter over a directory, which is what makes
    /// browsing one picker rather than a stack of them.
    pub(super) fn browse(&mut self, dir: &Path, sieve: crate::editor::Sieve) {
        // Nothing is walking: a directory is read in one breath, so the
        // explorer has no streaming half and must not leave the file picker's
        // thread running underneath it.
        self.stop_filling_the_picker();
        let (dirs, files) = crate::editor::list_one_level(dir, &sieve);
        let mut items = Vec::with_capacity(dirs.len() + files.len() + 1);
        // **`..` is a row, not a key.** It is the row a reader's eye lands on
        // first and the one helix puts there; a key would have to be taught.
        if dir.parent().is_some() {
            items.push(crate::picker::Item::Dir(String::from("../")));
        }
        items.extend(
            dirs.into_iter()
                .map(|name| crate::picker::Item::Dir(name + "/")),
        );
        items.extend(files.into_iter().map(crate::picker::Item::File));
        let mut picker = crate::picker::Picker::new(&self.browsing_title(dir), items);
        picker.root = Some(dir.to_path_buf());
        picker.sieve = Some(sieve);
        picker.browsing = true;
        self.show_the_picker(picker);
    }

    /// Which directory the explorer is standing in, written the shortest way
    /// that is still unambiguous: relative to the project while it is inside
    /// it, and in full once browsing has climbed out of it.
    fn browsing_title(&self, dir: &Path) -> String {
        let root = self.root();
        match dir.strip_prefix(&root) {
            Ok(under) if under.as_os_str().is_empty() => format!("{}/", root.display()),
            Ok(under) => format!("{}/", under.display()),
            Err(_) => format!("{}/", dir.display()),
        }
    }

    /// `空格 F` —— 同上，但搜的是[工作路徑][`Editor::working_dir`]（照 helix 的
    /// `file_picker_in_current_directory`）。
    pub(super) fn open_file_picker_here(&mut self) {
        self.open_file_picker_in(self.working_dir(), crate::editor::Sieve::default());
    }

    /// **`ye --files`**：照挑選器那一支的規矩，列出名字配得上 `query` 的檔。
    ///
    /// Warning: **不另寫一個匹配器。** 它建的就是挑選器那個 [`crate::picker::Picker`]、
    /// 問的就是它的 `matches()`——所以 `ye --files jia` 和編輯器裏 `空格 f` 打
    /// `jia` 永遠是同一份答案。管道那一邊另寫一份一定會分岔。
    ///
    /// Warning: **不封頂。** 挑選器那一頭的上限是走查自己的 `WALK_CEILING`（兩萬，
    /// 護的是畫面）；管道印給別的程序看，少印一條就是錯一條，所以它連那一道也不認。
    pub fn files_matching(
        &self,
        root: &Path,
        query: &str,
        sieve: &crate::editor::Sieve,
    ) -> Vec<String> {
        let mut names = Vec::new();
        // Warning: **篩子要傳進來**。寫死 `Sieve::default()` 的話，
        // `ye --files md --hidden`、`--glob=`、`--exclude=` 三個開關**全是死的**，
        // 而 `--help` 說它們都管用。
        crate::editor::walk_with(root, sieve, &mut |path| {
            names.push(
                path.strip_prefix(root)
                    .unwrap_or(path)
                    .display()
                    .to_string(),
            );
        });
        let items = names.into_iter().map(crate::picker::Item::File).collect();
        let mut picker = crate::picker::Picker::new("", items);
        // **管道那一邊收緊**：跳着配和亂序都不收，因為它把全部印
        // 出來，長尾就是噪音。`空格 f` 不撥它——那是一張排過序的單子，只看前十條。
        picker.tighten();
        for c in query.chars() {
            picker.push(c);
        }
        picker
            .matches()
            .iter()
            .map(|item| item.label().to_string())
            .collect()
    }

    /// **`ye --files … --open`**：挑選器開着、字已經打好、單子已經篩過。
    ///
    /// Warning: **打進去，不是塞進去**：一個字一個字走 `Picker::push`，和人敲鍵盤走的
    /// 是同一支，所以篩選、評分、第一條預覽都和手打出來的一模一樣。
    ///
    /// Warning: **篩子要傳進來**。寫死 `Sieve::default()` 的話，
    /// `ye --files --hidden --open` 的 `--hidden`、`--no-ignore`、`--glob=`、
    /// `--exclude=` 四個開關**印出來那條路管用、進編輯器那條路全是死的**，而
    /// `--help` 說它們都管用。它也是 `A-h` 轉一格之後重走
    /// 那一趟走的同一支。
    pub fn open_file_picker_with(
        &mut self,
        query: &str,
        root: PathBuf,
        sieve: crate::editor::Sieve,
    ) {
        self.open_file_picker_in(root, sieve);
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        for c in query.chars() {
            picker.push(c);
        }
    }

    /// **`A-h` 轉一格：跳過哪些，然後照新的篩子重走一趟**。
    ///
    /// 四態的次序照搜索面板那個 `7` 鍵（`find.rs` 的 `Field::Hidden`）：
    /// `(隱藏, 忽略)` 走 `(f,f) → (f,t) → (t,f) → (t,t) → (f,f)`。那邊記下的理由
    /// 是「第一步放開的是忽略那一半——想找回來的多半是 `.gitignore` 擋掉的目錄，
    /// 不是點文件」，兩扇一個答案。
    ///
    /// Warning: **鍵是 `A-h`，不是 `C-h`**：`C-h` 在很多終端裏就是退格，而 helix 的挑選
    /// 器已經把 `C-t` 用在切預覽上了（它那一扇只用 Alt 做 `A-Enter`）。
    ///
    /// 打過的字留着：重走完一趟，那幾個字一個一個再 `push` 回去（`open_file_picker_with`）。
    /// 不走磁碟的那幾扇（緩衝區、百科…）没有篩子，這一下什麼都不做。
    fn cycle_what_the_picker_skips(&mut self) {
        let Some(picker) = self.picker.as_ref() else {
            return;
        };
        let (Some(root), Some(sieve)) = (picker.root.clone(), picker.sieve.clone()) else {
            return;
        };
        let query = picker.query().to_string();
        let browsing = picker.browsing;
        let mut sieve = sieve;
        (sieve.hidden, sieve.ignored) = match (sieve.hidden, sieve.ignored) {
            (false, false) => (false, true),
            (false, true) => (true, false),
            (true, false) => (true, true),
            (true, true) => (false, false),
        };
        // **The explorer stays the explorer**: it lists the same directory
        // again with the new sieve, not the project's file picker.
        if browsing {
            self.browse(&root, sieve);
            if let Some(picker) = self.picker.as_mut() {
                for c in query.chars() {
                    picker.push(c);
                }
            }
            return;
        }
        self.open_file_picker_with(&query, root, sieve);
    }

    /// 一批送幾條。送一條一則消息，二十三萬個檔就是二十三萬則。
    const FILL_BATCH: usize = 512;

    /// **開一扇空的挑選器，把走查交給旁邊那條線程**：流式，和 helix 一樣不設上限
    /// （見 [`crate::editor::Filling`]）。
    ///
    /// Warning: **`uncapped` 在這裏是撥上的。** 走查那兩道閘（兩萬條封頂、五秒硬停）
    /// 護的是畫面那條線程，而這一趟不在它上面——同搜索面板的走查（§5.93）。停得下它的是 `Filling::stop`：面板一關就撥。
    ///
    /// Warning: **「這裏没有檔」要等走完纔說得出來。** 開面板的那一刻還不知道，
    /// 所以面板照開（helix 也是開一扇空的），那
    /// 句話挪到收完最後一批的時候說（[`Self::collect_picker_items`]）。
    fn open_file_picker_in(&mut self, root: PathBuf, sieve: crate::editor::Sieve) {
        self.stop_filling_the_picker();
        let mut picker = crate::picker::Picker::new(&say!("picker.files"), Vec::new());
        // 挑選器的根存在挑選器身上，不借 `listing_root` 那個槽——見 `Picker::root`。
        picker.root = Some(root.clone());
        // 篩子也存在它身上：`A-h` 轉一格要知道此刻跳過的是哪些，提示行要寫出來。
        picker.sieve = Some(sieve.clone());
        if !self.show_the_picker(picker) {
            return;
        }

        let sieve = crate::editor::Sieve {
            uncapped: true,
            ..sieve
        };
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (say, heard) = std::sync::mpsc::channel();
        let flag = std::sync::Arc::clone(&stop);
        std::thread::spawn({
            let stop = std::sync::Arc::clone(&stop);
            move || {
                let mut batch: Vec<(PathBuf, String)> = Vec::with_capacity(Self::FILL_BATCH);
                crate::editor::walk_until_told(&root, &sieve, &stop, &mut |path| {
                    let shown = path
                        .strip_prefix(&root)
                        .unwrap_or(path)
                        .display()
                        .to_string();
                    batch.push((path.to_path_buf(), shown));
                    // 收的那一頭走了（面板關了），自己叫停。
                    if batch.len() >= Self::FILL_BATCH
                        && say.send(std::mem::take(&mut batch)).is_err()
                    {
                        flag.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                });
                // 最後那一截，空的也送——送完 `say` 一落地，收的那一頭就知道走完了。
                let _ = say.send(batch);
            }
        });
        self.filling = Some(crate::editor::Filling {
            heard,
            stop,
            since: std::time::Instant::now(),
        });
    }

    /// **叫停正在長的那張名單。** 面板一關、`A-h` 轉一格再走一趟，都撥它。
    pub(super) fn stop_filling_the_picker(&mut self) {
        // 撥那一格是 `Filling` 落地時自己做的事，見它的 `Drop`。
        self.filling = None;
    }

    /// 走查還在跑嗎 —— 轉圈和「等到底」那兩支問它。
    pub fn still_filling_the_picker(&self) -> bool {
        self.filling.is_some()
    }

    /// 這一趟什麼時候開跑的，`None` ＝ 没在跑（轉圈那一支照它算第幾格）。
    pub fn filling_since(&self) -> Option<std::time::Instant> {
        self.filling.as_ref().map(|one| one.since)
    }

    /// 主循環閒着的時候隔多久醒一次來收（同 `searching_due_in`）。
    pub fn filling_due_in(&self) -> Option<std::time::Duration> {
        self.filling
            .as_ref()
            .map(|_| std::time::Duration::from_millis(40))
    }

    /// **收一批回來**，每一幀叫一次。回「名單變了没有」。
    pub fn collect_picker_items(&mut self) -> bool {
        let Some(one) = self.filling.as_ref() else {
            return false;
        };
        let mut got: Vec<(PathBuf, String)> = Vec::new();
        let mut done = false;
        // 一次收一批就走，別把一幀的時間全花在這裏。
        for _ in 0..64 {
            match one.heard.try_recv() {
                Ok(batch) => got.extend(batch),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }
        if done {
            self.filling = None;
        }
        // Newest first, so the head of `visited` is worth the most. The step is
        // small beside a match's own score (a run of two adjacent letters is
        // worth 800), which is what keeps this a tie-breaker.
        let more: Vec<(crate::picker::Item, i64, bool)> = got
            .into_iter()
            .map(|(full, shown)| {
                let bonus = self
                    .visited()
                    .iter()
                    .position(|seen| *seen == full)
                    .map_or(0, |n| (VISITED_BONUS - n as i64 * 20).max(20));
                let prose = full
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| PROSE.contains(&&*e.to_lowercase()));
                (crate::picker::Item::File(shown), bonus, prose)
            })
            .collect();
        let moved = !more.is_empty();
        if let Some(picker) = self.picker.as_mut() {
            picker.take_more(more);
        }
        // 走完了而一條都没有——那句話只有這時候說得出來。
        if done && self.picker.as_ref().is_some_and(|p| p.total() == 0) {
            self.status = say!("picker.no-files-here");
        }
        moved || done
    }

    /// 等背景那一趟走完，邊等邊收。給没有主循環的呼叫方用（同
    /// `wait_for_the_search`）。
    pub fn wait_for_the_picker(&mut self) {
        while self.still_filling_the_picker() {
            if !self.collect_picker_items() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }

    /// Open a picker over the buffers already open (`Space b`).
    pub(super) fn open_buffer_picker(&mut self) {
        let listed = self.listed();
        let names = self.listed_names(&listed);
        let items = listed
            .into_iter()
            .zip(names)
            .map(|(i, name)| crate::picker::Item::Buffer(i, name))
            .collect();
        self.show_the_picker(crate::picker::Picker::new(&say!("picker.buffers"), items));
    }

    /// **最近開過的檔** — `:recent-files` / `:recent-files-global`.
    ///
    /// Two pickers rather than one with a switch, because **a picker is in
    /// its query from the moment it opens**: a digit typed in there
    /// is a digit in the query, not a key, so number keys cannot be
    /// shortcuts there: `空格 f` then `2` puts 「搜: 2」 in the box.
    pub(super) fn open_recent_picker(&mut self, here: bool) {
        let root = match here {
            true => Some(self.project_root()),
            false => None,
        };
        let items: Vec<crate::picker::Item> = self
            .recent_files(root.as_deref())
            .into_iter()
            .map(|p| crate::picker::Item::File(p.display().to_string()))
            .collect();
        if items.is_empty() {
            self.status = say!("recent.nothing-yet");
            return;
        }
        let title = match here {
            true => say!("picker.recent-here"),
            false => say!("picker.recent-everywhere"),
        };
        self.show_the_picker(crate::picker::Picker::new(&title, items));
    }

    /// **存在改動文件** — `空格 g`, helix's key.
    ///
    /// Every file git reports for the repository holding the working
    /// directory — staged ones too, which helix's picker leaves out — and
    /// every open buffer with unsaved changes, whether git sees a change in
    /// it or not. So it also answers vim's `:ls +`. One `git status`, asked
    /// now. Outside a repository it lists the unsaved buffers alone.
    pub(super) fn open_changed_picker(&mut self) {
        let here = self.working_dir();
        let (root, items) = match crate::vcs::status(&here) {
            Some((top, files)) => {
                let items: Vec<crate::picker::Item> = files
                    .into_iter()
                    .map(|f| crate::picker::Item::Changed(f.path, Some((f.letter, f.staging))))
                    .collect();
                (top, items)
            }
            None => (here, Vec::new()),
        };
        self.show_changed_picker(say!("picker.changed-files"), root, items, None);
    }

    /// The changed-files picker over git's `items`, with every unsaved
    /// buffer git did not name added.
    pub(super) fn show_changed_picker(
        &mut self,
        title: String,
        root: PathBuf,
        mut items: Vec<crate::picker::Item>,
        since: Option<crate::picker::Since>,
    ) {
        let root = self.add_unsaved(&root, &mut items);
        let mut picker = crate::picker::Picker::new(&title, items);
        picker.root = Some(root);
        picker.since = since;
        self.show_the_picker(picker);
    }

    /// **Every unsaved buffer git did not name, added to `items`**: by its
    /// path from `root` inside the repository, by its whole path outside.
    /// Gives `root` resolved, which is what the rows are counted from.
    pub(super) fn add_unsaved(&self, root: &Path, items: &mut Vec<crate::picker::Item>) -> PathBuf {
        // Git spells the top `C:/Users/…` on Windows and a buffer's path may be
        // `\\?\C:\Users\…`: both resolved, and compared with forward slashes,
        // which is how git writes the paths it lists.
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        for path in self.unsaved_paths() {
            let Ok(inside) = path.strip_prefix(&root) else {
                continue;
            };
            let shown = crate::picker::slashed(inside);
            if !items.iter().any(|i| i.label() == shown) {
                items.push(crate::picker::Item::Changed(shown, None));
            }
        }
        // An unsaved buffer outside the repository, by its whole path.
        for path in self
            .buffers
            .iter()
            .filter(|b| b.is_modified())
            .filter_map(|b| b.path())
        {
            let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let shown = full.display().to_string();
            if full.strip_prefix(&root).is_err() && !items.iter().any(|i| i.label() == shown) {
                items.push(crate::picker::Item::Changed(shown, None));
            }
        }
        root
    }

    /// **Which open files have unsaved changes**, by every spelling of their
    /// path a picker row may use: as opened, and resolved. For the `+` the
    /// pickers draw beside a name.
    pub fn unsaved_paths(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for path in self
            .buffers
            .iter()
            .filter(|b| b.is_modified())
            .filter_map(|b| b.path())
        {
            out.push(path.to_path_buf());
            if let Ok(full) = std::fs::canonicalize(path) {
                if full != path {
                    out.push(full);
                }
            }
        }
        out
    }

    /// Whether open buffer `i` has unsaved changes.
    pub fn buffer_unsaved(&self, i: usize) -> bool {
        self.buffers.get(i).is_some_and(|b| b.is_modified())
    }

    /// The file behind open buffer `i`; `None` for a buffer with none.
    pub fn buffer_file(&self, i: usize) -> Option<&Path> {
        self.buffers.get(i).and_then(|b| b.path())
    }

    /// **最近開過的項目** — `:recent-projects`.
    pub(super) fn open_project_picker(&mut self) {
        let here = self.session_root.clone();
        let items: Vec<crate::picker::Item> = self
            .recent_projects()
            .into_iter()
            // 這一個就在眼前，列它等於列一條「原地不動」。
            .filter(|p| Some(p) != here.as_ref())
            .map(|p| crate::picker::Item::Project(p.display().to_string()))
            .collect();
        if items.is_empty() {
            self.status = say!("recent.nothing-yet");
            return;
        }
        self.show_the_picker(crate::picker::Picker::new(
            &say!("picker.recent-projects"),
            items,
        ));
    }

    /// **Where the front end should start again**, taken once.
    pub fn take_reopen_request(&mut self) -> Option<PathBuf> {
        self.reopen_request.take()
    }

    /// **The exit status the process should leave with**: 0, or the one
    /// `:quit-error` left with.
    pub fn exit_code(&self) -> u8 {
        self.exit_code
    }

    /// The open picker, for the front end to draw.
    pub fn picker(&self) -> Option<&crate::picker::Picker> {
        self.picker.as_ref()
    }

    /// **告訴挑選器名單畫了幾行**，`PageUp`/`PageDown` 翻的就是這個數。
    ///
    /// 和 [`Editor::set_page`] 同一個理由：視口住在 TUI 那一側，這裏只收它量出
    /// 來的數。没開挑選器就没人要知道。
    pub fn note_picker_rows(&mut self, rows: usize) {
        if let Some(picker) = self.picker.as_mut() {
            picker.note_rows(rows);
        }
    }

    /// Run one key while a picker is open.
    ///
    /// **A picker is typed into, and `Esc` closes it in one press.** helix,
    /// VS Code, Zed and nvim's pickers all open ready to type and close on
    /// one `Esc` (helix's `helix-term/src/ui/picker.rs` matches
    /// `Tab`/`Down`/`ctrl-n`, `shift-Tab`/`Up`/`ctrl-p` and `Esc | ctrl-c`
    /// in one place, and every other key falls to the query). A Normal
    /// layer and an Insert layer over that one query would cost a second
    /// `Esc` to close, and buy nothing a `Tab` does not do.
    ///
    /// **With `[editor] picker_browse` on, the list has the keys instead**
    /// (`picker_browse.rs`): one layer still, where letters walk and act and
    /// `/` opens the filter line. `Esc` closes in one press from the list,
    /// which is where a reader who does not search always is.
    pub(super) fn on_picker_key(&mut self, key: Key) {
        let Some(picker) = self.picker.as_mut() else {
            self.mode = Mode::Normal;
            return;
        };
        let before = picker.live.then(|| picker.query().to_string());
        self.picker_key(key);
        // A live picker asks its server again when the query changed.
        if let Some(before) = before {
            let now = self.picker.as_ref().map(|p| p.query().to_string());
            if let Some(now) = now.filter(|now| *now != before) {
                self.ask_symbols_again(&now);
            }
        }
    }

    fn picker_key(&mut self, key: Key) {
        if self.picker_lists() {
            self.picker_list_key(key);
            self.keep_the_page_of_this_entry();
            return;
        }
        if self.register_into_the_line(key) {
            return;
        }
        let place = yumete_cjk::actions::Place::Picker;
        match self.commands_in(place, key) {
            Some(commands) => self.run_in_place(place, &commands, |e, name| e.picker_command(name)),
            None => {
                if let (Key::Char(c), Some(picker)) = (key, self.picker.as_mut()) {
                    picker.push(c);
                }
            }
        }
        self.keep_the_page_of_this_entry();
    }

    /// One of a picker's commands, or a prompt's on its query.
    pub(super) fn picker_command(&mut self, name: PlaceCmd) {
        if self.leave_the_filter_line(name) {
            return;
        }
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        use crate::picker::Caret;
        match name {
            // **一下就關。**
            PlaceCmd::NormalMode => self.close_picker(),
            // Warning: **框空着的時候退格什麼都不做**。「退格到頭就關窗」是另一回
            // 事——打空了接着打纔是人要的。
            PlaceCmd::DeleteCharBackward => picker.backspace(),
            // **往前三個鍵，往後三個鍵**，照 helix 那一行。`Tab`/`S-Tab` 先說：
            // 它們最順手。
            PlaceCmd::NextEntry => picker.step(true),
            PlaceCmd::PrevEntry => picker.step(false),
            PlaceCmd::PageDown => picker.page(true),
            PlaceCmd::PageUp => picker.page(false),
            PlaceCmd::FirstEntry => picker.go_to_end(false),
            PlaceCmd::LastEntry => picker.go_to_end(true),
            PlaceCmd::Confirm => self.choose_from_picker(),
            // 跳過哪些，轉一格——見 [`Editor::cycle_what_the_picker_skips`]。
            PlaceCmd::CycleHiddenFiles => self.cycle_what_the_picker_skips(),
            // 只在歷史版本那一扇有意思：別的挑選器裏没有「一版」可以放回去。
            PlaceCmd::RestoreVersion => self.restore_chosen_version(),
            // 同上：三種讀法只有歷史版本那一扇有。
            PlaceCmd::CycleHistoryMode => self.cycle_history_mode(),
            PlaceCmd::OpenEntryHsplit => self.choose_into_a_split(crate::window::Split::Below),
            PlaceCmd::OpenEntryVsplit => self.choose_into_a_split(crate::window::Split::Beside),
            PlaceCmd::TogglePreview => picker.preview_hidden = !picker.preview_hidden,
            // 預覽翻一頁：頭一次按下纔把全文讀進來（見 `preview_paging`）。
            PlaceCmd::PagePreviewDown => self.page_picker_preview(true),
            PlaceCmd::PagePreviewUp => self.page_picker_preview(false),
            // A query is typed text, and typed text is edited in the middle.
            PlaceCmd::DeleteCharForward => picker.delete(),
            PlaceCmd::MoveCharLeft => picker.move_caret(Caret::Left),
            PlaceCmd::MoveCharRight => picker.move_caret(Caret::Right),
            PlaceCmd::GotoLineStart => picker.move_caret(Caret::Start),
            PlaceCmd::GotoLineEnd => picker.move_caret(Caret::End),
            PlaceCmd::KillToLineStart => picker.clear_before_caret(),
            PlaceCmd::DeleteWordBackward => picker.delete_word_before_caret(),
            PlaceCmd::DeleteWordForward => picker.delete_word_after_caret(),
            PlaceCmd::KillToLineEnd => picker.clear_after_caret(),
            PlaceCmd::MovePrevWordStart => picker.move_caret(Caret::PrevWord),
            PlaceCmd::MoveNextWordStart => picker.move_caret(Caret::NextWord),
            PlaceCmd::InsertRegister => self.pending = Pending::Register,
            PlaceCmd::OpenEntryKeepPicker => self.choose_and_keep_the_picker(),
            // Only the revision picker and a changed-files list for a
            // revision have a branch's tip and a list of revisions.
            PlaceCmd::OpenEntryFromTip => self.open_revision_from_tip(),
            PlaceCmd::BackToRevisions => self.back_to_the_revisions(),
            _ => {}
        }
    }

    /// **Whether the window can draw a picker**, reported once a frame.
    ///
    /// `None` is 「there is room」, which is also how it starts: nothing is
    /// refused before the front end has had a chance to measure. `Some(true)`
    /// is too short, `Some(false)` too narrow — the geometry is the drawing
    /// side's (see `picker_box` there), the words are here.
    ///
    /// **A picker the window cannot draw must not be open**:
    /// it owns every key while it is, so an invisible one is worse than a
    /// cramped one — the query goes nowhere the reader can see, and `Enter`
    /// opens whatever happened to be highlighted. Reported from the same hook
    /// the sidebar's own too-narrow gate hangs on, and for the same three
    /// reasons (see [`Self::note_window`]): a window narrow from the start, a
    /// key pressed in one, and the moment the terminal is dragged smaller.
    pub fn note_picker_room(&mut self, lacking: Option<bool>) {
        self.no_picker_room = lacking;
        if let Some(too_short) = lacking {
            if self.picker.is_some() {
                self.close_picker();
                self.status = self.no_room_said(too_short);
            }
        }
    }

    /// Which way the room ran out, in words.
    fn no_room_said(&self, too_short: bool) -> String {
        match too_short {
            true => say!("picker.window-too-short"),
            false => say!("picker.window-too-narrow"),
        }
    }

    /// **Every door into a picker comes through here** — so the refusal above
    /// cannot be fitted to one of the six and forgotten on the other five.
    ///
    /// `false` when the window has no room and nothing was opened; the caller
    /// stops there rather than starting a walk whose answers have nowhere to
    /// go.
    pub(super) fn show_the_picker(&mut self, picker: crate::picker::Picker) -> bool {
        if let Some(too_short) = self.no_picker_room {
            self.status = self.no_room_said(too_short);
            return false;
        }
        let over_another = self.picker.is_some();
        self.picker = Some(picker);
        self.mode = Mode::Picker;
        self.a_picker_is_shown(over_another);
        true
    }

    /// Shut the picker and go back to Normal.
    pub(super) fn close_picker(&mut self) {
        if self.pending == Pending::Register {
            self.pending = Pending::None;
        }
        let was_asking = self.asking_an_encoding();
        self.stop_filling_the_picker();
        if let Some(picker) = self.picker.take() {
            self.last_picker = Some(picker);
        }
        self.picker_box = false;
        self.forget_the_previews();
        self.mode = Mode::Normal;
        // The next file the command line could not tell.
        if was_asking && !self.encodings_to_ask.is_empty() {
            let next = self.encodings_to_ask.remove(0);
            self.open_encoding_picker(&next);
        }
    }

    /// Whether the picker open is the one asking a file's encoding.
    fn asking_an_encoding(&self) -> bool {
        self.mode == Mode::Picker
            && self.picker.as_ref().is_some_and(|p| {
                matches!(p.items().first(), Some(crate::picker::Item::Encoding(..)))
            })
    }

    /// Insert text that arrived from outside — the system clipboard, by way of
    /// the terminal's bracketed paste (Feature #108).
    ///
    /// It is *writing*, whatever mode the editor is in. Without this a paste is
    /// a stream of keystrokes, and in Normal mode every character of the pasted
    /// paragraph runs as a command: that is not a paste going wrong so much as
    /// the editor running a macro nobody wrote.
    pub fn paste_text(&mut self, text: &str) {
        self.paste_text_now(text);
        self.sniff_the_scratch();
    }

    fn paste_text_now(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // **A spreadsheet's clipboard becomes rows** (Feature #226). Excel,
        // Numbers, LibreOffice and a browser table all put tab-separated lines
        // on the clipboard, and a table editor exists to accept that paste
        // rather than refuse it for holding a tab. `t p` reads a block out of
        // the register; this is the same block arriving by the other door, and
        // it lands the same way.
        if (self.mode == Mode::Insert || self.mode == Mode::Normal) && self.table_here() {
            if let Some(grid) = sniff_grid(text.trim_end_matches(['\n', '\r'])) {
                self.paste_grid(&grid);
                return;
            }
        }
        // **Judged before anything happens**, in Insert as well as in Normal:
        // `insert_str` silently drops what a cell refuses, so handing it the
        // text would report 「貼了 8 個字」 about a paste that had not happened,
        // and spend an undo point on it.
        if self.mode == Mode::Insert || self.mode == Mode::Normal {
            if let Some(why) = self.cell_refuses_text(text) {
                self.status = why;
                return;
            }
        }
        // **vim's paste arrives as keys, so a macro keeps it** as what it
        // typed: where the keys would type the same text, which is Insert and
        // the prompts. A paste in Normal replaces the selection, and no keys
        // say that, so it is not recorded. In Insert it is part of what `.`
        // repeats too, and both keep it as written ([`Self::literal_keys`]):
        // typed, `" (x` would come back as `" (x)"`.
        let literal = self.mode == Mode::Insert && self.keymap_rules().records_paste;
        if literal {
            self.record_pasted_text(text);
            self.insert_recording.push_str(text);
        } else if self.recording.is_some() && self.keymap_rules().records_paste {
            let typed: Option<String> = match self.mode {
                Mode::Value => Some(value_paste(text)),
                Mode::Field => Some(text.chars().filter(|c| !c.is_control()).collect()),
                mode if mode.types_into_command_line() => {
                    Some(text.chars().filter(|c| !c.is_control()).collect())
                }
                _ => None,
            };
            if let Some(typed) = typed {
                self.record_typed_text(&typed);
            }
        }
        self.snapshot();
        match self.mode {
            // In Insert it lands where the caret is, like anything typed,
            // and in place of what the Windows keys selected.
            Mode::Insert => {
                if self.replace_the_windows_selection() {
                    self.insert_str(text);
                }
            }
            // In Normal it replaces the selection, which is what `p` over a
            // selection does — and what a writer means by pasting over
            // something they have just picked out.
            Mode::Normal => {
                // **Both halves judged before either runs**, the way `r` and
                // `R` do it: otherwise pasting a comma into a cell deletes what
                // was selected and *then* refuses the paste, so the cell comes
                // back short and the message only talks about the refusal.
                self.delete_selection();
                let at = self.sel.head();
                if !self.edit_insert(at, text) {
                    return;
                }
                let rope = self.current_buffer().rope();
                let end = at + text.chars().count();
                let head = motion::prev_grapheme(rope, end).max(at);
                self.sel.set_anchor(at);
                self.sel.set_head(head);
                self.refresh_goal_column();
            }
            // A prompt takes it as typing, minus the line breaks that would
            // submit it — asked of the mode rather than listed here (#351).
            // The picker is a prompt too, but its query has a store of its
            // own and nothing here reaches it.
            // A panel's field has a store of its own, like the picker's.
            Mode::Field => {
                let text: String = text.chars().filter(|c| !c.is_control()).collect();
                self.type_into_field(&text);
            }
            // A value lands at the caret, as committed 中文 does:
            // a font list is pasted into the middle of one.
            Mode::Value => self.insert_committed_now_in_prompt(&value_paste(text)),
            mode => {
                if mode.types_into_command_line() {
                    for c in text.chars().filter(|c| !c.is_control()) {
                        self.command_line.push(c);
                    }
                    self.completion = None;
                }
            }
        }
        self.status = say!("edit.pasted-characters", text.chars().count());
    }

    /// Put the selection on the system clipboard (`Space y`).
    ///
    /// Through OSC 52, the terminal's own copy escape: it needs no library, and
    /// it is the only way that works over ssh and inside tmux, which is where a
    /// terminal editor is often run from. The terminal may refuse — many do by
    /// default — so this says what it asked for rather than claiming success.
    /// **`Space y` / `Space Y`** (helix's `yank_to_clipboard` and
    /// `yank_main_selection_to_clipboard`): every selection,
    /// one to a line, or the primary alone.
    pub(super) fn copy_to_clipboard(&mut self, every: bool) {
        // **At the cell layer the cell is the unit, not the character the caret
        // sits on**, as with `y`. There is no character selection there —
        // the selection is one character wide while the whole cell is lit — so
        // this copies what `y` takes: the value of this cell, the run of cells
        // standing, or the records selected.
        if self.cell_is_the_unit() {
            if let Some(text) = self.yank_cell() {
                let n = text.chars().count();
                self.clipboard_request = Some(text);
                self.status = say!("edit.copied-to-clipboard", n);
            }
            return;
        }
        let text = match every && self.sel.is_plural() {
            true => {
                let mut spans: Vec<(usize, usize)> =
                    self.sel.iter().map(|one| self.drawn(*one)).collect();
                spans.sort();
                let rope = self.current_buffer().rope();
                let ending = self.current_buffer().ending();
                spans
                    .iter()
                    .map(|&(start, end)| rope.slice(start..end).to_string())
                    .collect::<Vec<_>>()
                    .join(ending)
            }
            false => {
                let (start, end) = self.selection();
                self.current_buffer().rope().slice(start..end).to_string()
            }
        };
        if text.is_empty() {
            self.status = say!("edit.nothing-selected");
            return;
        }
        // Into the editor's own register too: having copied something, `p` is
        // the next thing a hand reaches for.
        self.store(text.clone());
        let n = text.chars().count();
        self.clipboard_request = Some(text);
        self.status = say!("edit.copied-to-clipboard", n);
    }

    /// Put the cursor at char index `pos`, starting a selection there
    /// (Feature #109).
    pub fn point_at(&mut self, pos: usize) {
        let pos = pos.min(self.current_buffer().char_count());
        self.extend = false;
        self.windows_selecting = false;
        self.sel.set_anchor(pos);
        self.sel.set_head(pos);
        self.refresh_goal_column();
        // A click puts a guess away even where it lands on its own anchor.
        self.ghost = None;
        // **The mouse leaves a guessed block too** (#275). Walking out of one
        // with `j` drops it at the end of `on_key`; a click does not go
        // through `on_key`, so without this the mode would stay on until the
        // next keystroke, with the cursor in the paragraph and `hjkl` still
        // walking cells.
        self.forget_a_guessed_table();
        self.find_the_table_here();
        // …and the row a scroll pinned the caret to is a key's alone, as
        // `on_key` clears it: kept, the page would carry the clicked line
        // to that row.
        self.aim = None;
        self.pane_aims.clear();
        self.open_a_clicked_diff_fold();
    }

    /// Drag the selection's head to char index `pos`, keeping its anchor.
    pub fn drag_to(&mut self, pos: usize) {
        self.sel
            .set_head(pos.min(self.current_buffer().char_count()));
        self.refresh_goal_column();
        self.aim = None;
        self.a_drag_selects_as_windows_does();
    }

    /// **Text a front end wants on the system clipboard**, sent the way
    /// `Space y` sends it.
    pub fn send_to_clipboard(&mut self, text: String) {
        self.clipboard_request = Some(text);
    }

    /// Take a pending clipboard copy, for the front end to send to the terminal.
    pub fn take_clipboard_request(&mut self) -> Option<String> {
        self.clipboard_request.take()
    }

    /// Ask for the system clipboard, to be pasted after (or before) the
    /// selection once the front end has fetched it.
    pub(super) fn clipboard_paste(&mut self, after: bool) {
        self.clipboard_read = Some(crate::editor::Pasting::AsIs { after });
    }

    /// Ask for the system clipboard, to replace the selection with once the
    /// front end has fetched it (`空格 R`, helix's).
    pub(super) fn clipboard_replace(&mut self) {
        self.clipboard_read = Some(crate::editor::Pasting::Replace);
    }

    /// `:paste-table <格式>` — 剪貼板裏那張表，轉成這一種再貼。
    pub(super) fn paste_table(
        &mut self,
        to: crate::table::Shape,
        from: Option<crate::table::Shape>,
    ) {
        self.clipboard_read = Some(crate::editor::Pasting::AsTable { to, from });
    }

    /// Take a pending clipboard read, and what to do with what comes back.
    /// **前端，去讀一次系統剪貼板**——粘貼面板開着要畫它。
    pub fn take_clipboard_peek(&mut self) -> bool {
        std::mem::take(&mut self.clipboard_peek)
    }

    /// 讀來的那一份。讀不着就交 `None`，那一格照舊空着。
    pub fn set_clipboard_seen(&mut self, text: Option<String>) {
        self.clipboard_seen = text.filter(|one| !one.is_empty());
    }

    pub fn take_clipboard_read(&mut self) -> Option<crate::editor::Pasting> {
        self.clipboard_read.take()
    }

    /// Hand over what the system clipboard held, and paste it.
    pub fn provide_clipboard(&mut self, text: &str, how: crate::editor::Pasting) {
        use crate::editor::Pasting;
        if text.is_empty() {
            self.status = say!("edit.clipboard-empty");
            return;
        }
        let after = match how {
            Pasting::Typed => return self.paste_text(text),
            Pasting::AsIs { after } => after,
            Pasting::Replace => {
                self.store(text.to_string());
                self.replace_with_register();
                return;
            }
            Pasting::AsTable { to, from } => {
                let Some(text) = self.as_a_table(text, to, from) else {
                    return;
                };
                self.snapshot();
                self.store(text);
                self.paste(true);
                return;
            }
        };
        self.snapshot();
        // Whole lines go back as whole lines, and the selection is replaced
        // when there is one — the same rules `p` follows, because this is `p`
        // with the text coming from somewhere else.
        self.store(text.to_string());
        self.paste(after);
    }

    /// 剪貼板那幾行寫成 `to` 那一種——看不出它是張表就說一聲，什麼都不貼。
    fn as_a_table(
        &mut self,
        text: &str,
        to: crate::table::Shape,
        from: Option<crate::table::Shape>,
    ) -> Option<String> {
        let lines: Vec<String> = text
            .trim_end_matches(['\n', '\r'])
            .lines()
            .map(str::to_string)
            .filter(|l| !l.trim().is_empty())
            .collect();
        let Some(from) = from.or_else(|| crate::table::shape_of(&lines)) else {
            self.status = say!("table.no-delimiter-in-sight");
            return None;
        };
        Some(format!(
            "{}\n",
            crate::table::recast(&lines, from, to).join("\n")
        ))
    }

    /// Move to the first non-blank character of line `n`, counting from 1 and
    /// clamped to the end of the buffer (`10gg`, `:10`, `:goto 10`).
    pub(super) fn goto_line(&mut self, n: usize) {
        self.remember_jump();
        self.move_to_line(n);
    }

    /// The same, without noting a jump.
    ///
    /// For the callers that have already noted one — a mark, `:table-jump` — where a
    /// second note would be of the place *after* the file switch, and `C-o`
    /// would then take you to the file you had just arrived in.
    pub(super) fn move_to_line(&mut self, n: usize) {
        let rope = self.current_buffer().rope();
        let last = motion::last_line(rope);
        // Warning: **`n` is a 1-based line of the file, and every caller means that.**
        // Do not translate a grid *row* here, which is what `:40` means: the
        // other callers mean a line (`hold_the_pane` hands it `line + 1`), and
        // `gg` would land a row low in every table. The translation belongs on
        // the command whose number is a row (`Command::GotoLine`), not here.
        let line = n.saturating_sub(1).min(last);
        let at = rope.line_to_char(line);
        let pos = motion::line_first_non_blank(rope, at);
        self.move_head(pos);
    }
}

/// A paste into a value line: a break is a space, so a list copied over two
/// lines reads `a, b`.
fn value_paste(text: &str) -> String {
    let lines: Vec<&str> = text
        .split(['\n', '\r'])
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

/// **The first `rows` lines of a file, and not one byte more.**
///
/// The picker walks files as fast as `j` repeats, and it previews whatever it
/// is standing on. Reading the whole file to show twenty lines of it would make
/// one keystroke cost as much as opening the file — which on a 14 MB 碼表 is a
/// freeze of ten or twenty seconds.
///
/// Warning: **`lines()` stops where it is told**, so a huge file costs the head and
/// the buffering, not its length. `None` for what cannot be read as text at
/// all — a directory, a binary — which is what the caller shows nothing for.
///
/// Warning: **Invalid UTF-8 ends the preview, it does not fail it.** A `.ytab` that
/// is text for the first megabyte and binary after is still worth showing the
/// head of, and `read_to_string` would have refused the whole file.
pub(super) fn head_of_file(
    path: &Path,
    rows: usize,
    reads: &super::preview_paging::Reads,
) -> Option<Vec<String>> {
    use std::io::BufRead;
    let file = super::preview_paging::Counted::open(path, reads)?;
    let mut out = Vec::with_capacity(rows.min(64));
    for line in std::io::BufReader::new(file).lines().take(rows) {
        match line {
            Ok(line) => out.push(line.replace('\t', "    ")),
            // **Not UTF-8: perhaps one of the three.** The head of the file,
            // read as it plainly is, so a Big5 chapter does not preview as an
            // empty pane.
            Err(_) if out.is_empty() => return head_in_another_encoding(path, rows, reads),
            // 讀到這裏爲止——前面那些照樣是正文。
            Err(_) => break,
        }
    }
    Some(out)
}

/// The head of a file that is not UTF-8, when its first few kilobytes read
/// plainly as GB18030, Big5 or Shift-JIS; nothing for a binary.
fn head_in_another_encoding(
    path: &Path,
    rows: usize,
    reads: &super::preview_paging::Reads,
) -> Option<Vec<String>> {
    let mut bytes = vec![0u8; 8 * 1024];
    let mut file = super::preview_paging::Counted::open(path, reads)?;
    let got = std::io::Read::read(&mut file, &mut bytes).ok()?;
    bytes.truncate(got);
    // A head cut short may end inside a character, and a strict reading
    // of it then fails in the right encoding: end it at a line break,
    // which no trailing byte of the three can be.
    if got == 8 * 1024 {
        if let Some(end) = bytes.iter().rposition(|&b| b == b'\n') {
            bytes.truncate(end + 1);
        }
    }
    let encoding = match crate::encoding::detect(&bytes) {
        crate::encoding::Detected::Sure(encoding, _) => encoding,
        crate::encoding::Detected::Ask(candidates) => *candidates.first()?,
        crate::encoding::Detected::No => return None,
    };
    let text = encoding.decode_without_bom_handling(&bytes).0.into_owned();
    Some(
        text.lines()
            .take(rows)
            .map(|l| l.replace('\t', "    "))
            .collect(),
    )
}

/// **一條詞條說的頭一句，裁到一行放得下**——挑詞條那扇面板每一行的後半截。
///
/// 詞條加一截內容，用 … 省略。裁的是**字**不是字節，而且只在這裏
/// 裁一次：名字有多長、窗口有多寬是前端的事，這裏給的是「一句話的量」。
fn blurb_of(line: &str) -> String {
    const BLURB: usize = 40;
    let mut out: String = line.chars().take(BLURB).collect();
    if line.chars().count() > BLURB {
        out.push('…');
    }
    out
}
