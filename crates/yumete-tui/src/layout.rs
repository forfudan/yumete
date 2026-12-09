use super::*;

/// Where each part of the window goes.
///
/// **Worked out in one place**, because three parts of this program need the
/// answer: the drawing, the mouse looking for what it landed on, and the
/// event loop settling the wrap length and the page size *before* the keys
/// that use them run. Worked out separately they disagree by the hint row,
/// the tab bar and the detail panel — so the 縱 the cursor moves on is one
/// longer than the 縱 on the screen, and a click resolves to the wrong
/// character.
#[derive(Debug, Clone)]
pub(crate) struct Areas {
    /// **The two panel slots**, indexed by [`Side`] (#293). A slot with
    /// nothing in it is zero columns wide, which is how the page stays exactly
    /// as wide as it was before there were two.
    pub(crate) panels: [Rect; 2],
    /// The windows' writing, in the tree's order (`Windows::leaves`) —
    /// always one at least. Which holds the keys is [`Editor::live_pane`],
    /// an index into this, and it is a different question on purpose:
    /// splitting must not make a window change its place under its viewport.
    pub(crate) panes: Vec<Rect>,
    /// **Each window's scrollbar**, in the same order as `panes`: the cell
    /// column right of the writing, taken off the window's width when it is
    /// laid out ([`keeps_a_bar`]), so the wrap, the drawing, a click and the
    /// grid all count from the narrower `panes` — or on a vertical page the
    /// row along its foot, inside the pane ([`vertical::Bar`]). Zero wide in
    /// a window that keeps none. Still the window's for [`window_at`].
    pub(crate) bars: Vec<Rect>,
    /// **Each window's heading path**, the row above its writing, in the
    /// same order as `panes` ([`keeps_a_heading_path`]): taken off the
    /// window's height when it is laid out, as its status line is, so the
    /// wrap, the drawing, a click and the scrollbar all count from the
    /// shorter `panes`. No rows high in a window that keeps none.
    pub(crate) paths: Vec<Rect>,
    /// **Each window's own status line**, the row under its writing, in the
    /// same order as `panes`. In a stack the upper window's line is the
    /// boundary between the two, as in helix and vim.
    pub(crate) lines: Vec<Rect>,
    /// The rules between windows side by side, running down through the
    /// status-line row so the two lines read as two.
    pub(crate) dividers: Vec<Rect>,
    pub(crate) tabs: Rect,
    /// **The sidebars' blocks at the two ends of the tab line**, by [`Side`],
    /// as wide as a click on them reaches ([`BLOCK`]); the outer cell of
    /// each is the one drawn ([`drawn_block`]). Zero wide when there is no
    /// tab line, the setting is off or the window has no room for a sidebar.
    pub(crate) blocks: [Rect; 2],
    /// **Two rows at the top of the page, or none** (#379): the column numbers
    /// and names of a table whose own head has scrolled away.
    ///
    /// A region rather than an overlay, which is the whole of why it exists at
    /// all — the page is two rows shorter and nothing else changes, the same
    /// arithmetic the tab bar and the command row already do.
    pub(crate) head: Rect,
    /// What the windows are laid out in: their writing and their status
    /// lines.
    pub(crate) text: Rect,
    /// The status line of the window with the keys.
    pub(crate) status: Rect,
    /// **The row the floating panels stand on**: menus, the picker and the
    /// candidate panel stop above it. The bottom row of the windows — their
    /// status lines — with a command row under it; without one, the line of
    /// the window with the keys, which is where a `:` is then typed.
    pub(crate) floor: u16,
    /// **The bottom row of all, or none** (#302): where `:` and `/` are typed,
    /// where a message about what just happened lands, and where the keys you
    /// can press are listed.
    ///
    /// Below the status line and not above it, which is the whole point of the
    /// order: the status line then sits against the writing and marks its
    /// bottom edge with its own ground, and this row — on the page's ground —
    /// reads as the margin it is until something is typed into it.
    pub(crate) command: Rect,
}

impl Areas {
    /// Window `i`'s writing with its scrollbar's column: where its caret may
    /// stand, after a row that fills the page.
    pub(crate) fn with_bar(&self, i: usize) -> Rect {
        let pane = self.panes.get(i).copied().unwrap_or(self.panes[0]);
        Rect {
            width: pane.width + self.bars.get(i).map_or(0, |&b| beside(pane, b)),
            ..pane
        }
    }
}

/// **How many columns a window's bar adds to its right**: a column bar's
/// one, a vertical page's row bar none, since it lies inside the pane.
fn beside(pane: Rect, bar: Rect) -> u16 {
    match bar.x >= pane.x + pane.width {
        true => bar.width,
        false => 0,
    }
}

/// Divide `area` up. Pure: it draws nothing and depends only on what the
/// editor and the config say.
/// **The window under the pointer**, by the rectangles the frame drew.
pub(crate) fn window_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<yumete_core::window::WindowId> {
    let size = size?;
    let top = seats[editor.live_pane()].top.line;
    let head_rows =
        2 * u16::from(!editor.grid_has_the_pane() && editor.table_head_is_off_the_page(top));
    let areas = page_areas(
        editor,
        config,
        Rect::new(0, 0, size.width, size.height),
        head_rows,
    );
    let leaves = editor.windows().leaves();
    // A window's status line is the window's too: a click on it goes there.
    // …and so are its scrollbar's column and its heading path's row.
    areas.panes.iter().enumerate().find_map(|(i, a)| {
        let bottom = areas
            .lines
            .get(i)
            .map_or(a.y + a.height, |l| l.y + l.height);
        let top = areas.paths.get(i).map_or(a.y, |p| p.y);
        let right = a.x + a.width + areas.bars.get(i).map_or(0, |&b| beside(*a, b));
        let inside =
            mouse.column >= a.x && mouse.column < right && mouse.row >= top && mouse.row < bottom;
        inside.then(|| leaves.get(i).copied()).flatten()
    })
}

/// **The columns a window without the keys folds its text to**: its
/// rectangle's `width` less its gutter, asked through a peek since the
/// gutter depends on its buffer. What the frame draws it at and what a
/// scroll in it steps rows by.
pub(crate) fn peeked_width(
    editor: &Editor,
    config: &Config,
    pane: &yumete_core::editor::Pane,
    width: u16,
) -> usize {
    let _look = editor.view_pane(pane);
    let gutter = gutter_in(
        width as usize,
        editor.current_buffer().line_count(),
        numbers(editor, config),
        editor.has_a_problem_lane(),
    );
    (width as usize).saturating_sub(gutter)
}

/// The page's rectangles as the last frame drew them, the table head's two
/// rows included when they were on it.
pub(crate) fn drawn_areas(
    editor: &Editor,
    config: &Config,
    size: ratatui::layout::Size,
    seats: &Seats,
) -> Areas {
    let top = seats[editor.live_pane()].top.line;
    let head_rows =
        2 * u16::from(!editor.grid_has_the_pane() && editor.table_head_is_off_the_page(top));
    page_areas(
        editor,
        config,
        Rect::new(0, 0, size.width, size.height),
        head_rows,
    )
}

/// **When the whole screen is drawn again** (`:redraw`): when it is asked
/// for, and when the windows are laid out otherwise than in the last frame
/// drawn — a window opened, closed, moved, swapped or resized, a sidebar or a
/// preview opened or closed, the terminal resized. Typing and scrolling move
/// no window, so they never come here.
///
/// **Compared a drawn frame at a time**, so a burst of changes between two
/// frames (a drag of the terminal's corner, keys queued behind a slow frame)
/// is one redraw; the first frame only notes the layout, since starting up
/// already cleared the screen.
#[derive(Default)]
pub(crate) struct Repaint {
    layout: Option<u64>,
}

impl Repaint {
    /// Whether this frame draws everything again: `asked`, or `layout` is
    /// not the last frame's.
    pub(crate) fn due(&mut self, layout: u64, asked: bool) -> bool {
        let moved = self.layout.is_some_and(|was| was != layout);
        self.layout = Some(layout);
        asked || moved
    }
}

/// **The layout, as one number**: the terminal's size, the sidebars' and
/// the tab line's places, and each window's place with the window and the
/// preview in it — enough that a swap of two windows the same size counts.
/// Laid out without a table's head rows, which come and go with the scroll.
pub(crate) fn layout_of(editor: &Editor, config: &Config, size: ratatui::layout::Size) -> u64 {
    use std::hash::{Hash, Hasher};
    let areas = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), 0);
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (size.width, size.height).hash(&mut hash);
    (
        areas.panels,
        areas.tabs,
        areas.blocks,
        &areas.dividers,
        &areas.lines,
    )
        .hash(&mut hash);
    let leaves = editor.windows().leaves();
    for (i, pane) in areas.panes.iter().enumerate() {
        let window = leaves.get(i).copied();
        (pane, window, window.and_then(|w| editor.preview_in(w))).hash(&mut hash);
    }
    hash.finish()
}

/// **Draw the whole terminal again**: the screen cleared, so whatever
/// another program left on it goes, every cell written afresh by the frame
/// about to be drawn, and every preview's picture sent again
/// ([`md_window::MdPreviews::redraw`]). The clear waits for that frame and
/// goes out with it ([`backend::Dotted`]).
pub(crate) fn redraw_everything<B: ratatui::backend::Backend>(
    terminal: &mut ratatui::Terminal<B>,
    editor: &Editor,
    markdown: &mut crate::md_window::MdPreviews,
) -> io::Result<()> {
    terminal.clear()?;
    markdown.redraw(editor);
    Ok(())
}

pub(crate) fn page_areas(editor: &Editor, config: &Config, area: Rect, head_rows: u16) -> Areas {
    // **Each window ends in its own status line; the command row under them
    // all is one.** A status line answers *where am I* for the window it
    // stands under; the row below answers *what am I typing, what just
    // happened, and what can I press*, and is blank when it is none of the
    // three. Splitting them is what lets a status line stay still: a message
    // never pushes the position along the line or takes it away, and a `:`
    // never replaces the whole row.
    let command_rows = u16::from(config.editor.command_line && area.height > 4);
    let body_h = area.height.saturating_sub(command_rows);
    let command = Rect::new(area.x, area.y + body_h, area.width, command_rows);
    // A panel takes its columns off its own side; set vertically the left is
    // still the left, because the 縱 fill from the right edge and the page
    // simply ends sooner. **Its box reaches the command row**: a sidebar is
    // no window — its frame and its name say what it is — and has no line.
    // Warning: **兩側一起算**：右側若拿 `area.width - left`，它就是「左側剩下的那點的
    // 1/3」——同一檔在右邊比在左邊窄一大截（60 欄下 20 對 13）。超了是兩邊一起按
    // 比例縮。
    let [left, right] = sidebar_columns(editor, area.width);
    let panels = [
        Rect::new(area.x, area.y, left, body_h),
        Rect::new(
            area.x + area.width.saturating_sub(right),
            area.y,
            right,
            body_h,
        ),
    ];
    let body = Rect::new(
        area.x + left,
        area.y,
        area.width.saturating_sub(left + right),
        body_h,
    );
    // The tab bar takes the row off the top of what is left — when a row of
    // writing and the status line are still left under it.
    let (tabs, page) =
        match config.editor.tabs.showing(editor.buffer_count()) && body.height > 2 && !editor.zen()
        {
            true => (
                Rect::new(body.x, body.y, body.width, 1),
                Rect::new(body.x, body.y + 1, body.width, body.height - 1),
            ),
            false => (Rect::new(body.x, body.y, body.width, 0), body),
        };
    // Two cells at each end of the tab line for the sidebars, taken from
    // the tabs and not from the text: the outer one drawn, over the first
    // window's first column and the last one's scrollbar, the inner one
    // air before the first tab and after the last.
    let blocked = config.editor.sidebar_buttons
        && tabs.height > 0
        && editor.room_for_a_panel()
        && tabs.width > 12;
    let (tabs, blocks) = match blocked {
        true => (
            Rect::new(tabs.x + BLOCK, tabs.y, tabs.width - 2 * BLOCK, 1),
            [
                Rect::new(tabs.x, tabs.y, BLOCK, 1),
                Rect::new(tabs.x + tabs.width - BLOCK, tabs.y, BLOCK, 1),
            ],
        ),
        false => (tabs, [Rect::new(tabs.x, tabs.y, 0, 0); 2]),
    };
    // …and the column bar takes its rows off what the tab bar left, for the
    // same reason and by the same arithmetic, leaving a row of writing and
    // the status line.
    let head_rows = head_rows.min(page.height.saturating_sub(2));
    let head = Rect::new(page.x, page.y, page.width, head_rows);
    let text = Rect::new(
        page.x,
        page.y + head_rows,
        page.width,
        page.height - head_rows,
    );
    // 工作區 (Feature #176). **The cut runs across the direction the text
    // advances in**: 橫排 advances downward, so the panes are 上下; 縱書
    // advances leftward, so they are 左右 and the second takes the left. That
    // is what keeps the measure untouched — both panes keep the full width in
    // 橫排 and the full height in 縱書, so not one row rewraps and not one 縱
    // is shortened.
    let text_area = yumete_core::window::Area::new(text.x, text.y, text.width, text.height);
    editor.note_text_area(text_area);
    let (placed, rules) = editor.windows().place(text_area);
    let rect = |a: yumete_core::window::Area| Rect::new(a.x, a.y, a.width, a.height);
    let mut windows: Vec<Rect> = placed.iter().map(|p| rect(p.area)).collect();
    if windows.is_empty() {
        windows.push(text);
    }
    // **The last row of every window is its status line**, and what is
    // above it is the writing — less the scrollbar's column at its right.
    let leaves = editor.windows().leaves();
    // Zen draws no status line, while there is a command row to type a `:`
    // on; with none, the status line is where it is typed, and stays.
    let status_rows = u16::from(!editor.zen() || command_rows == 0);
    editor.note_status_rows(status_rows);
    // **The first row of a Markdown or Typst window is its heading path**,
    // when that is asked for: one row whatever the path, so the writing
    // under it never moves as the caret does.
    let (paths, (panes, lines)): (Vec<Rect>, (Vec<Rect>, Vec<Rect>)) = windows
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let writing = w.height.saturating_sub(status_rows);
            let path = u16::from(keeps_a_heading_path(
                editor,
                leaves.get(i).copied(),
                writing,
            ));
            (
                Rect::new(w.x, w.y, w.width, path),
                (
                    Rect::new(w.x, w.y + path, w.width, writing - path),
                    Rect::new(w.x, w.y + writing, w.width, w.height.min(status_rows)),
                ),
            )
        })
        .unzip();
    let (panes, bars): (Vec<Rect>, Vec<Rect>) = panes
        .iter()
        .enumerate()
        .map(
            |(i, &pane)| match keeps_a_bar(editor, leaves.get(i).copied(), pane) {
                Some(BarLies::Down) => (
                    Rect {
                        width: pane.width - 1,
                        ..pane
                    },
                    Rect {
                        x: pane.x + pane.width - 1,
                        width: 1,
                        ..pane
                    },
                ),
                Some(BarLies::Along) => (
                    pane,
                    Rect {
                        y: pane.y + pane.height - 1,
                        height: 1,
                        ..pane
                    },
                ),
                None => (
                    pane,
                    Rect {
                        x: pane.x + pane.width,
                        width: 0,
                        ..pane
                    },
                ),
            },
        )
        .unzip();
    // The caret after a full row stands in that column, so the rows `j`
    // walks must know it is there before the keys run.
    let live = editor.live_pane();
    editor.note_cell_past_the_row(
        bars.get(live)
            .zip(panes.get(live))
            .is_some_and(|(&b, &p)| beside(p, b) > 0),
    );
    let dividers: Vec<Rect> = rules.iter().map(|r| rect(r.area)).collect();
    let status = lines.get(editor.live_pane()).copied().unwrap_or(lines[0]);
    let floor = match command_rows {
        0 => status.y,
        _ => command.y.saturating_sub(1).max(area.y),
    };
    Areas {
        panels,
        tabs,
        blocks,
        head,
        text,
        panes,
        bars,
        paths,
        lines,
        dividers,
        status,
        floor,
        command,
    }
}

/// **Whether a window keeps its top row for its heading path**
/// (`:view-heading-path`): a window of Markdown or Typst, the switch on, and
/// a row of writing left under it. Not a preview, which is a picture of the
/// page; not zen, which is the page alone; not a text with no headings to
/// name — plain text, a diff, a program; and not a side-by-side comparison,
/// whose window shows two texts.
pub(crate) fn keeps_a_heading_path(
    editor: &Editor,
    leaf: Option<yumete_core::window::WindowId>,
    writing: u16,
) -> bool {
    if !editor.heading_path() || editor.zen() || writing < 2 {
        return false;
    }
    if leaf.is_some_and(|id| editor.is_page_window(id)) {
        return false;
    }
    let _viewing = leaf
        .and_then(|id| editor.pane_of(id))
        .map(|p| editor.view_pane(p));
    matches!(
        editor.syntax(),
        yumete_core::syntax::Syntax::Markdown | yumete_core::syntax::Syntax::Typst
    ) && !editor.diff_in_view()
}

/// **Where the lines break** — the one answer motion and drawing have to share.
///
/// 竪排問的是一縱多長，橫排問的是折行的寬度，兩邊都是「`j` 走過的那一頁，要
/// 就是螢幕上那一頁」。[`fit_the_page`] 在按鍵之前叫它，[`frame_to`] 在畫之前
/// 叫它，所以離屏那一支量到的和拍到的是同一套格子。
pub(crate) fn settle_the_wrap(editor: &mut Editor, config: &Config, page: Rect) {
    let lines = editor.current_buffer().line_count();
    match editor.layout() == WritingLayout::Vertical {
        true => {
            let look = vertical::Look::of(editor, config);
            editor.set_zong_length(vertical::zong_length_for(config, page.height, lines, look));
        }
        false => settle_the_pages(editor, config, page),
    }
}
