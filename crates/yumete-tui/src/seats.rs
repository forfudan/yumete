use super::*;

/// How far the page is scrolled, in the unit each layout scrolls by.
///
/// Both are kept across a `:layout` switch so flipping back and forth does not
/// lose the reader's place; each is clamped to the buffer when it is used.
#[derive(Default)]
pub(crate) struct Viewport {
    /// The paragraph and wrapped piece the top visible row sits at, in
    /// horizontal layout. An anchor rather than a row number: see
    /// [`yumete_core::wrap`].
    pub(crate) top: WrapAnchor,
    /// How many columns of writing are off the **left** edge, in horizontal
    /// layout. Zero whenever the rows fit, which with soft wrap on is always;
    /// with `:view-wrap` (off) a paragraph is one row of any length, and without this
    /// the page could only ever show its first screenful (Feature #221).
    pub(crate) left: usize,
    /// **The sideways offset of each page after the first**, as last drawn:
    /// a page the caret is on slides to it, and a click on
    /// that page must read the cells the way they were drawn. Index `k - 1`
    /// for page `k`.
    pub(crate) page_left: Vec<usize>,
    /// The paragraph and piece the rightmost visible 縱 sits at, in vertical
    /// layout. An anchor rather than a 縱 number: see `vertical::draw`.
    pub(crate) zong: Anchor,
    /// **How many 縱 the vertical page held**, as last drawn: the window its
    /// scrollbar's thumb is measured against, and a drag of it.
    pub(crate) held: usize,
    /// Where the grid is scrolled to, when the file is read as one.
    pub(crate) table: table::Viewport,
    /// **上一幀真畫了哪一段**（字符下標），`gw` 的落腳點從這裏來（#406）。
    ///
    /// 只有畫的那一支知道——`page_top` 是一個行號，而軟折行之下一屏放得下幾個
    /// 邏輯行要問 measure，那個 measure 是在 `draw_horizontal` 裏搭的。同
    /// `set_page_top`：到核心那裏的是上一幀的答案，而按 `gw` 的那一刻上一幀就是
    /// 眼前這一幀。
    pub(crate) drawn_span: Option<(usize, usize)>,
    /// Which column of a side-by-side diff `top` is in, so that the keys
    /// crossing to the other column keep the page where it was.
    pub(crate) diff_side: Option<yumete_core::align::Side>,
    /// **The headings of the window's path row as last drawn**
    /// (`crate::heading_path`), for a click on one; empty in a frame that
    /// drew the window no such row.
    pub(crate) path: Vec<heading_path::Seat>,
}

/// Where each work area is scrolled to (Feature #176).
///
/// Two, in **screen order**, so that switching panes moves the keys and not
/// the pages: the half you were reading stays where it is on the screen.
#[derive(Default)]
pub(crate) struct Seats {
    /// One per window, in the tree's order (`Windows::leaves`); a window
    /// past the end gets a fresh one on first use.
    pub(crate) panes: Vec<Viewport>,
    /// Which window each of [`Self::panes`] belongs to, so a split or a
    /// close that shifts the order moves the scroll with its window
    /// ([`Seats::follow`]) rather than handing it to a neighbour.
    pub(crate) owners: Vec<yumete_core::window::WindowId>,
    /// What an index not drawn yet reads, so a lookup never panics.
    spare: Viewport,
    /// **兩扇邊欄各自捲到了第幾行**（左、右），跨幀記着。
    ///
    /// Warning: **不記就只能從選中那一行倒推**，而倒推不出來：「往上走到頂了纔翻頁」
    /// 是一件跟歷史有關的事。`selected - 可見行數 + 1` 會把選中那一行**釘在最
    /// 底下**——往上按 `k`，亮條一動不動，整張單子在它上面滑，滑到頭了亮條纔開始走。
    ///
    /// 一側只畫一扇面板，所以一格就夠；換了面板這個數是舊的，而它每一幀都先
    /// 夾一次、再讓選中那一行拉回來（[`window_start`]），下一幀就對了。
    pub(crate) listed: [usize; 2],
    /// **Each buffer's rows, estimated for its scrollbar**, kept from frame
    /// to frame and built again only when the text or its width changes.
    pub(crate) rows: scrollbar::Estimates,
    /// **The `:` and `::` menus as the last frame drew them**: a press or a
    /// wheel on one is the menu's, and the menu takes no mouse, so it goes
    /// no further — the text drawn under it is not what was pointed at.
    pub(crate) menus: Vec<Rect>,
    /// **The open picker as the last frame drew it**, and the colours of
    /// its preview once that has been paged.
    pub(crate) picker: PickerSeat,
    /// **The hover panel's timing** (`crate::hover`): about the pointer
    /// and the screen, so the front end's, beside the scroll.
    pub(crate) hover: crate::hover::Hover,
    /// **When a half-pressed sequence's key menu is drawn**
    /// (`crate::key_menu`, `[editor] key_menu_delay`).
    pub(crate) key_menu: crate::key_menu::KeyMenu,
}

/// **What the front end keeps of an open picker between frames.**
///
/// Its two panes, for the wheel: over the list it moves the highlight, over
/// the preview it moves the preview, and anywhere else it does nothing.
/// And the colours of a preview that has been paged: the whole text is
/// parsed once when it is first paged, and every frame after takes its rows'
/// colours from that parse until another text stands in the pane.
#[derive(Default)]
pub(crate) struct PickerSeat {
    /// The pane of names, with its query row, and the preview pane; `None`
    /// for a pane not drawn, and both `None` with no picker open.
    pub(crate) list: Option<Rect>,
    pub(crate) preview: Option<Rect>,
    /// The parse kept, by what tells its text and the theme from any other.
    pub(crate) inks: Option<PreviewInks>,
    /// How many whole texts have been parsed, for the tests that say a
    /// frame parses nothing again.
    pub(crate) parses: usize,
}

/// The colours of a paged preview's whole text, a row of spans a line.
pub(crate) struct PreviewInks {
    pub(crate) stamp: u64,
    pub(crate) coloured: Option<Vec<Vec<yumete_core::markdown::Span>>>,
    pub(crate) marked: Option<Vec<(Vec<yumete_core::markdown::Span>, Style)>>,
}

/// **一張捲動的單子，這一幀從第幾行畫起。**
///
/// 規矩只有兩條：
///
/// * 選中的那一行**在窗口上方之外**——把窗口往上挪到剛好含住它。
/// * 選中的那一行**在窗口下方之外**——往下挪到剛好含住它。
///
/// 剩下的時候窗口一動不動，所以亮條在窗口裏自己走，走到邊上纔帶着窗口走：
/// 往上按 `k` 是先往上走到頂，再往上翻。
pub(crate) fn window_start(stored: usize, selected: usize, room: usize, rows: usize) -> usize {
    if room == 0 {
        return 0;
    }
    let most = rows.saturating_sub(room);
    let mut first = stored.min(most);
    if selected < first {
        first = selected;
    }
    if selected >= first + room {
        first = selected + 1 - room;
    }
    first.min(most)
}

impl Seats {
    /// Put the scroll positions in this frame's order of windows: each
    /// window keeps its own, a new one starts fresh.
    pub(crate) fn follow(&mut self, leaves: &[yumete_core::window::WindowId]) {
        if self.owners == leaves {
            return;
        }
        let mut old: Vec<(yumete_core::window::WindowId, Viewport)> = self
            .owners
            .iter()
            .copied()
            .zip(std::mem::take(&mut self.panes))
            .collect();
        self.panes = leaves
            .iter()
            .map(|id| match old.iter().position(|(owner, _)| owner == id) {
                Some(at) => old.swap_remove(at).1,
                None => Viewport::default(),
            })
            .collect();
        self.owners = leaves.to_vec();
    }
}

impl std::ops::Index<usize> for Seats {
    type Output = Viewport;
    fn index(&self, which: usize) -> &Viewport {
        self.panes.get(which).unwrap_or(&self.spare)
    }
}

impl std::ops::IndexMut<usize> for Seats {
    fn index_mut(&mut self, which: usize) -> &mut Viewport {
        if self.panes.len() <= which {
            self.panes.resize_with(which + 1, Viewport::default);
        }
        &mut self.panes[which]
    }
}
