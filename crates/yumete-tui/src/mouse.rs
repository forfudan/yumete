use super::*;

/// **What the left button is doing between a press and its release.**
#[derive(Default)]
pub(crate) struct Pointer {
    /// The last left press on the page, to pair a second one with
    /// ([`is_double_click`]).
    last_press: Option<(std::time::Instant, u16, u16)>,
    /// The thumb held, from a press on a scrollbar to the release: the
    /// window whose bar it is, and how many cells below the thumb's first
    /// the press took it, which the thumb keeps under the pointer as it is
    /// dragged. A drag that starts here moves the page, never a selection.
    pub(crate) bar: Option<(yumete_core::window::WindowId, usize)>,
    /// The sidebar whose inner border is held, from a press on it to the
    /// release: a drag sets the side's width step by step
    /// ([`drag_the_border`]), and a press let go where it was does nothing.
    pub(crate) border: Option<Side>,
    /// The window whose text the press put the caret in, from the press to
    /// the release: only a drag from there picks out a range, and only
    /// while that window still has the keys. A press anywhere else — a
    /// scrollbar, a sidebar, a tab — leaves it empty, so dragging on from
    /// there into the text selects nothing.
    text: Option<yumete_core::window::WindowId>,
    /// The edge between two windows held, from a press on it to the
    /// release ([`window_edge_at`]): a drag moves it to the pointer's cell
    /// ([`Editor::drag_window_edge`]), and a press let go where it was
    /// moves nothing.
    pub(crate) edge: Option<WindowEdge>,
}

/// An edge between two windows as the window tree names it: how it lies,
/// and the windows either side.
pub(crate) type WindowEdge = (
    yumete_core::window::Split,
    yumete_core::window::WindowId,
    yumete_core::window::WindowId,
);

/// **The edge between two windows under the pointer**, by the rectangles
/// the frame drew: a rule between windows side by side, any row of its
/// column, or the status line of a window that has another under it in
/// its column, any cell of it. The cell where a rule's foot crosses such a
/// line is the rule's. The lowest window's line is no edge, nor is any
/// line while the windows draw none (`:view-zen`), and a zoomed window has
/// no edge at all.
pub(crate) fn window_edge_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<WindowEdge> {
    let areas = drawn_areas(editor, config, size?, seats);
    let over = |x: u16, y: u16, width: u16, height: u16| {
        (x..x.saturating_add(width)).contains(&mouse.column)
            && (y..y.saturating_add(height)).contains(&mouse.row)
    };
    let text = yumete_core::window::Area::new(
        areas.text.x,
        areas.text.y,
        areas.text.width,
        areas.text.height,
    );
    let (_, rules) = editor.windows().place(text);
    let on_a_line = areas
        .lines
        .iter()
        .any(|line| over(line.x, line.y, line.width, line.height));
    let stacks = match on_a_line {
        true => editor.windows().stack_edges(text),
        false => Vec::new(),
    };
    rules
        .iter()
        .chain(&stacks)
        .find(|edge| over(edge.area.x, edge.area.y, edge.area.width, edge.area.height))
        .map(|edge| (edge.how, edge.first, edge.second))
}

/// **How `window` was last drawn**, for the wheel to scroll it where it
/// stands: its [`peeked_width`], the span its last frame showed and its
/// rows. `None` for the live window, whose page the editor is told before
/// every key, or before a frame.
fn drawn_window(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    window: yumete_core::window::WindowId,
) -> Option<(usize, yumete_core::editor::DrawnWindow)> {
    let pane = editor.pane_of(window)?;
    let areas = drawn_areas(editor, config, size?, seats);
    let i = editor
        .windows()
        .leaves()
        .iter()
        .position(|&w| w == window)?;
    let area = areas.panes.get(i)?;
    let width = peeked_width(editor, config, pane, area.width);
    Some((
        i,
        yumete_core::editor::DrawnWindow {
            width,
            span: seats[i].drawn_span,
            rows: area.height as usize,
        },
    ))
}

/// **Whether the mouse stops at something drawn over the page**: the open
/// picker, which stands everything behind it back and keeps the keys until
/// it closes, or a `:` or `::` menu under the pointer. A press or a drag
/// there reaches nothing at all — not the sidebar, the scrollbar or the
/// text drawn under it — and neither does the wheel, but for the picker's
/// own two panes ([`wheel_scroll`]).
pub(crate) fn mouse_held_off(
    editor: &Editor,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> bool {
    if editor.picker().is_some() {
        return true;
    }
    let menu_open = editor
        .prompt()
        .is_some_and(|(prompt, _)| prompt == ":" || prompt == "::");
    menu_open
        && seats.menus.iter().any(|m| {
            (m.x..m.x.saturating_add(m.width)).contains(&mouse.column)
                && (m.y..m.y.saturating_add(m.height)).contains(&mouse.row)
        })
}

/// **A flick of the wheel**, `notches` of it: the window under the pointer
/// scrolls ([`Editor::scroll_window`]) and the keys stay where they are,
/// wherever they are. A sidebar keeps its own place by its highlight, so
/// the wheel over one moves nothing; off every window and sidebar — the
/// tab line, the command row — the live window scrolls. Over a `:` menu
/// nothing does ([`mouse_held_off`]).
///
/// **An open picker takes the wheel for its two panes** as the last frame
/// drew them: over the preview it moves the preview by the lines the text
/// would move, over the list it moves the highlight an entry a notch and
/// stops at the list's ends. Anywhere else, and behind the picker, nothing
/// moves.
///
/// **While a code is half-typed (`composing`) the live window holds still.**
/// Its page scrolling would push the caret in at scrolloff, and the preedit
/// is drawn at the caret and committed there, so the code would land
/// somewhere the writer never put it. Scrolling the page away from the
/// caret is no better: the preedit and its candidates would go off the
/// window with it. Other windows scroll as ever: their carets are not the
/// one being written at.
pub(crate) fn wheel_scroll(
    editor: &mut Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &mut Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
    notches: usize,
    composing: bool,
) {
    let back = mouse.kind == MouseEventKind::ScrollUp;
    if editor.picker().is_some() {
        let over = |pane: Option<Rect>| {
            pane.is_some_and(|r| {
                (r.x..r.x.saturating_add(r.width)).contains(&mouse.column)
                    && (r.y..r.y.saturating_add(r.height)).contains(&mouse.row)
            })
        };
        if over(seats.picker.preview) {
            editor.scroll_picker_preview(!back, editor.wheel_step() * notches);
        } else if over(seats.picker.list) {
            editor.wheel_picker_list(!back, notches);
        }
        return;
    }
    if mouse_held_off(editor, seats, mouse) {
        return;
    }
    let amount = editor.wheel_step() * notches;
    match window_at(editor, config, size, seats, mouse) {
        Some(window) if composing && window == editor.live_window() => {}
        Some(window) => {
            let drawn = drawn_window(editor, config, size, seats, window);
            let left = editor.scroll_window(window, amount, back, drawn.map(|(_, d)| d));
            // What the window is left showing stands for its last frame till
            // the next is drawn, as the live window's guess does.
            if let (Some((i, _)), Some(span)) = (drawn, left) {
                seats[i].drawn_span = Some(span);
            }
        }
        None if composing || sidebar_row_at(editor, config, size, seats, mouse).is_some() => {}
        None => editor.scroll(amount, back),
    }
}

/// **The left button, pressed, dragged and let go.**
///
/// A press on a sidebar's block, a tab, another window or the text does
/// what it says; a press on a window's scrollbar takes its thumb — on the
/// thumb where it was pressed, off it with the thumb jumped to stand
/// centred on the press — and a drag then carries the thumb, and the page
/// with it, until the release. A press on a sidebar's inner border takes
/// the border, and a drag snaps the side from step to step.
/// A drag from the text picks out a range.
pub(crate) fn left_button(
    editor: &mut Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &mut Seats,
    pointer: &mut Pointer,
    mouse: ratatui::crossterm::event::MouseEvent,
) {
    if !matches!(mouse.kind, MouseEventKind::Up(_)) && mouse_held_off(editor, seats, mouse) {
        pointer.bar = None;
        pointer.border = None;
        pointer.text = None;
        pointer.edge = None;
        return;
    }
    if let Some(edge) = pointer.edge {
        match mouse.kind {
            // To the pointer's cell, whatever it has moved past: the edge
            // stops at the floors of the two windows it is between.
            MouseEventKind::Drag(_) => {
                // The text area as it is laid out now is what the cell is
                // read against.
                if let Some(size) = size {
                    drawn_areas(editor, config, size, seats);
                }
                let to = match edge.0 {
                    yumete_core::window::Split::Beside => mouse.column,
                    yumete_core::window::Split::Below => mouse.row,
                };
                editor.drag_window_edge(edge, to);
                return;
            }
            MouseEventKind::Up(_) => {
                pointer.edge = None;
                return;
            }
            _ => pointer.edge = None,
        }
    }
    if let Some(side) = pointer.border {
        match mouse.kind {
            MouseEventKind::Drag(_) => {
                if !drag_the_border(editor, size, side, mouse.column) {
                    pointer.border = None;
                }
                return;
            }
            MouseEventKind::Up(_) => {
                pointer.border = None;
                return;
            }
            _ => pointer.border = None,
        }
    }
    match mouse.kind {
        MouseEventKind::Up(_) => {
            pointer.bar = None;
            pointer.text = None;
        }
        MouseEventKind::Drag(_) => match pointer.bar {
            Some((window, grab)) if window == editor.live_window() => {
                if let Some(held) = held_bar(editor, config, size, seats) {
                    let y = held.cell_of(mouse).saturating_sub(grab);
                    scroll_by_the_bar(editor, seats, &held, y);
                }
            }
            Some(_) => pointer.bar = None,
            // Dragging picks out a range — the thing the terminal's own
            // selection does, given back inside the editor, where it
            // can become a yank, an edit, or the system clipboard —
            // from a press that put the caret in this window's text.
            None if pointer.text == Some(editor.live_window())
                && editor.panel_focus().is_none() =>
            {
                if let Some(at) = text_at(editor, config, size, seats, mouse) {
                    editor.drag_to(at);
                }
            }
            None => pointer.text = None,
        },
        _ => {
            pointer.bar = None;
            pointer.text = None;
            // A tab is a thing you point at; the mouse is already captured
            // for the wheel, so this costs nothing but the arithmetic.
            if let Some(side) = sidebar_border_at(editor, config, size, mouse) {
                pointer.border = Some(side);
            } else if let Some(edge) = window_edge_at(editor, config, size, seats, mouse) {
                // **A press on an edge between two windows takes hold of
                // it**, and a second one there shares its row out equally
                // again. A status line is its window's still: the press
                // gives that window the keys, as it does on a line with
                // nothing under it.
                let now = std::time::Instant::now();
                let double = is_double_click(pointer.last_press, now, mouse.column, mouse.row);
                pointer.last_press = (!double).then_some((now, mouse.column, mouse.row));
                match double {
                    true => {
                        editor.equalise_window_row(edge);
                    }
                    false => pointer.edge = Some(edge),
                }
                if edge.0 == yumete_core::window::Split::Below {
                    if let Some(window) = window_at(editor, config, size, seats, mouse)
                        .filter(|&w| w != editor.live_window() || editor.panel_focus().is_some())
                    {
                        editor.focus_window(window);
                    }
                }
            } else if let Some(side) = sidebar_block_at(editor, config, size, mouse) {
                editor.toggle_sidebar(side);
            } else if let Some((side, row)) = sidebar_row_at(editor, config, size, seats, mouse) {
                editor.click_sidebar(side, row);
            } else if let Some(i) = tab_at(editor, config, size, mouse) {
                editor.show_buffer_at(i);
            } else if let Some((window, heading)) =
                heading_path::row_at(editor, config, size, seats, mouse)
            {
                // **A click on a heading of a path row goes to it**, in the
                // window whose row it is, which takes the keys as it does
                // from a click on its text. The rest of the row is the
                // window's and no place in its text: the caret stays.
                if window != editor.live_window() || editor.panel_focus().is_some() {
                    editor.focus_window(window);
                }
                if let Some(line) = heading {
                    editor.go_to_heading(line);
                }
            } else if let Some(window) = bar_at(editor, config, size, seats, mouse) {
                // **A press on a bar gives its window the keys**, as a click
                // on its text does, and takes the thumb.
                if window != editor.live_window() || editor.panel_focus().is_some() {
                    editor.focus_window(window);
                }
                if let Some(held) = held_bar(editor, config, size, seats) {
                    let (at, cells) = held.thumb;
                    let y = held.cell_of(mouse);
                    let grab = match y >= at && y < at + cells {
                        true => y - at,
                        // Off the thumb: it jumps to stand centred on the
                        // press, and is held there.
                        false => {
                            let to = y
                                .saturating_sub(cells / 2)
                                .min(held.length().saturating_sub(cells));
                            scroll_by_the_bar(editor, seats, &held, to);
                            y.saturating_sub(to)
                        }
                    };
                    pointer.bar = Some((window, grab));
                }
            } else if let Some(window) =
                window_at(editor, config, size, seats, mouse).filter(|&w| {
                    w != editor.live_window()
                        || editor.panel_focus().is_some()
                        || editor.is_page_window(w)
                })
            {
                // **A click gives the window under it the keys**: a
                // preview takes them as it is; a text window also
                // takes the caret where it was clicked.
                editor.focus_window(window);
                if !editor.is_page_window(window) {
                    if let Some(at) = text_at(editor, config, size, seats, mouse) {
                        editor.point_at(at);
                        pointer.text = Some(editor.live_window());
                    }
                }
            } else if let Some(left) = other_diff_column_at(editor, config, size, seats, mouse) {
                // **A click in the column without the keys hands it the
                // keys**, the caret where it landed, as a click in another
                // window does. The page stays put: its top becomes the row
                // beside the one it was, before the click is read.
                let was = seats[editor.live_pane()].diff_side;
                if editor.diff_to_column(left) {
                    let width = editor.wrap_width().unwrap_or(usize::MAX / 2).max(1);
                    let seat = &mut seats[editor.live_pane()];
                    if let Some(was) = was {
                        seat.top = editor.diff_twin_top(was, seat.top, width);
                        seat.left = 0;
                    }
                    seat.diff_side = Some(match left {
                        true => yumete_core::align::Side::Old,
                        false => yumete_core::align::Side::New,
                    });
                    if let Some(at) = text_at(editor, config, size, seats, mouse) {
                        editor.point_at(at);
                    }
                    pointer.text = Some(editor.live_window());
                }
            } else if let Some(at) = text_at(editor, config, size, seats, mouse) {
                let now = std::time::Instant::now();
                let double = is_double_click(pointer.last_press, now, mouse.column, mouse.row);
                // A third press starts a new pair rather than making
                // a second double out of the second and third.
                pointer.last_press = (!double).then_some((now, mouse.column, mouse.row));
                match double {
                    true => editor.point_into(at),
                    false => editor.point_at(at),
                }
                pointer.text = Some(editor.live_window());
                // **Ctrl-click follows a link** (Feature #285) — the
                // gesture every other editor already means by it, and
                // the one modifier that survives a terminal. A bare
                // click stays a bare click: a manuscript is clicked in
                // all day, and a link that opened on one would open by
                // accident all day.
                if mouse.modifiers.contains(KeyModifiers::CONTROL) {
                    editor.follow_link_here();
                }
            }
        }
    }
}

/// **The window whose scrollbar is under the pointer**, by the rectangles
/// the frame drew; none where a window keeps no bar.
fn bar_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<yumete_core::window::WindowId> {
    let areas = drawn_areas(editor, config, size?, seats);
    let i = areas.bars.iter().position(|b| {
        b.width > 0
            && mouse.column >= b.x
            && mouse.column < b.x + b.width
            && mouse.row >= b.y
            && mouse.row < b.y + b.height
    })?;
    editor.windows().leaves().get(i).copied()
}

/// **The live window's bar as the last frame drew it**: where it is, its
/// thumb as `(first cell, cells)`, and what a dragged thumb is measured
/// against — the window and the document in rows over the spread, or in 縱
/// on a vertical page, whose bar lies along its foot.
pub(crate) struct Held {
    bar: Rect,
    pub(crate) thumb: (usize, usize),
    window: usize,
    total: usize,
    /// The 縱 length a vertical page's bar counts in; `None` for rows.
    zongs: Option<usize>,
}

impl Held {
    /// The bar's cells, along whichever way it lies.
    fn length(&self) -> usize {
        match self.zongs {
            Some(_) => self.bar.width as usize,
            None => self.bar.height as usize,
        }
    }

    /// Which cell of the bar the pointer is level with: rows down a column
    /// bar, columns leftward along a vertical page's.
    fn cell_of(&self, mouse: ratatui::crossterm::event::MouseEvent) -> usize {
        match self.zongs {
            Some(_) => vertical::along_nth(self.bar, mouse.column),
            None => (mouse.row as usize).saturating_sub(self.bar.y as usize),
        }
    }
}

/// **The live window's bar, its thumb as the last frame drew it, and the
/// rows it was measured in** — `None` while the whole file is in view, or
/// before a frame. The editor is first told the page as it is told before
/// a key, so a window that has just taken the keys scrolls at its own
/// width.
pub(crate) fn held_bar(
    editor: &mut Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &mut Seats,
) -> Option<Held> {
    let areas = drawn_areas(editor, config, size?, seats);
    let live = editor.live_pane();
    let bar = areas
        .bars
        .get(live)
        .copied()
        .filter(|b| b.width > 0 && b.height > 0)?;
    let page = areas.panes[live];
    editor.set_page_top(seats[live].top.line);
    let (a, b) = seats[live].drawn_span?;
    editor.set_page_span(a, b);
    editor.set_page_top_row(seats[live].top);
    let len = editor.current_buffer().rope().len_chars();
    if editor.layout() == WritingLayout::Vertical {
        let lines = editor.current_buffer().line_count();
        let look = vertical::Look::of(editor, config);
        let zong_len = vertical::zong_length_for(config, page.height, lines, look);
        editor.set_zong_length(zong_len);
        editor.set_page(
            page.height as usize,
            vertical::Metrics::new(config, page.height, lines, look).capacity(page.width),
        );
        if a == 0 && b >= len {
            return None;
        }
        let window = seats[live].held.max(1);
        let folds = editor.closed_folds();
        let top = seats[live].zong;
        let top = WrapAnchor {
            line: top.line,
            index_in_line: top.index_in_line,
        };
        let rows = seats.rows.zongs(editor, zong_len);
        let (above, total) = scrollbar::rows_above_and_total(rows, &folds, top);
        let thumb = scrollbar::window_thumb(bar.width as usize, window, above, total, b >= len)?;
        return Some(Held {
            bar,
            thumb,
            window,
            total,
            zongs: Some(zong_len),
        });
    }
    settle_the_pages(editor, config, page);
    if a == 0 && b >= len {
        return None;
    }
    let chain = match editor.diff_in_view() {
        true => 1,
        false => horizontal_pages(editor, config, page).len().max(1),
    };
    let folds = editor.closed_folds();
    let top = seats[live].top;
    let rows = seats.rows.rows(editor);
    let (thumb, total) = scrollbar::place(rows, &folds, top, bar.height as usize, chain, b >= len);
    Some(Held {
        bar,
        thumb: thumb?,
        window: bar.height as usize * chain,
        total,
        zongs: None,
    })
}

/// **Scroll the live window so its thumb's first cell is `at`**: the cell
/// turned into a row, the row into a line and a row in it, and the page
/// put there as `C-e` puts it — the caret stays while it is on the page
/// and is pushed in from the edge it fell past otherwise. The foot of the
/// bar is the document's end, as `G` shows it. On a vertical page the same
/// in 縱, as the wheel turns it.
fn scroll_by_the_bar(editor: &mut Editor, seats: &mut Seats, held: &Held, at: usize) {
    let length = held.length();
    let at = at.min(length.saturating_sub(held.thumb.1));
    let folds = editor.closed_folds();
    match (
        scrollbar::row_at(length, held.window, held.total, at),
        held.zongs,
    ) {
        (None, Some(_)) => {
            editor.scroll_the_zongs_to_end();
        }
        (None, None) => editor.scroll_the_page_to_end(),
        (Some(row), Some(zong_len)) => {
            let (line, zongs_in) =
                scrollbar::line_at(seats.rows.zongs(editor, zong_len), &folds, row);
            editor.scroll_the_zongs_to(line, zongs_in);
        }
        (Some(row), None) => {
            let (line, rows_in) = scrollbar::line_at(seats.rows.rows(editor), &folds, row);
            editor.scroll_the_page_to(line, rows_in);
        }
    }
}

/// Which character of the buffer a click landed on, if it landed on the page.
///
/// Worked out the same way the page was drawn — the sidebar's columns, the tab
/// bar's row, the gutter, and then the row model itself — rather than
/// remembered from the last frame, which could be a frame out of date.
/// **Does the cell the caret was painted in read back as the caret?**
///
/// The page maps a character forward to a cell, and the mouse maps a cell back
/// to a character ([`text_at`]) — two walks over one page, which have to
/// agree. When they disagree the only evidence a reader can give is a
/// photograph: the block stands a row below the character `d` would delete,
/// in a state nobody can open again, and a picture cannot say which walk is
/// wrong.
///
/// So the frame asks itself. In a build with debug assertions it is a panic,
/// which makes **every `--shot` picture and every golden frame** a test of
/// this; in a release build it is one line in the log with the keys that led
/// there, so the next sighting arrives as state instead of a screenshot.
///
/// Warning: **The caret past the last character of its line is exempt.** There
/// is no character under it to read back — `text_at` answers with the last one
/// on the row, which is the right answer to 「what did I click」 and the wrong
/// one to ask here.
///
/// One inverse walk per frame, on the page the reader is looking at.
pub(crate) fn the_caret_reads_back(
    editor: &Editor,
    config: &Config,
    area: Rect,
    seats: &Seats,
    at: (u16, u16),
    head_rows: Option<u16>,
) {
    let rope = editor.current_buffer().rope();
    let want = editor.cursor();
    // A line ending has no cell of its own, `\r\n` as much as `\n`, so the
    // end of a CRLF line does not flood the log every frame.
    if want >= rope.len_chars() || matches!(rope.char(want), '\n' | '\r') {
        return;
    }
    // **Nor is a closed fold's line**: its characters are all off the page
    // and the caret stands at its head whichever one it is on (`3Gzfj`).
    if editor.fold_head(rope.char_to_line(want)) {
        return;
    }
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: MouseEventKind::Moved,
        column: at.0,
        row: at.1,
        modifiers: KeyModifiers::NONE,
    };
    let size = ratatui::layout::Size::new(area.width, area.height);
    let Some(back) = text_at_under(editor, config, Some(size), seats, mouse, head_rows) else {
        return;
    };
    if back == want {
        return;
    }
    let line = |c: usize| rope.char_to_line(c.min(rope.len_chars()));
    let body = format!(
        "painted at ({}, {}) for char {want} on line {}, \
         but that cell reads back as char {back} on line {}\n\
         keys: {}",
        at.0,
        at.1,
        line(want) + 1,
        line(back) + 1,
        yumete_core::diag::recent_keys(),
    );
    debug_assert!(false, "{body}");
    yumete_core::diag::note("caret drawn off the character it is on", &body);
}

pub(crate) fn text_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<usize> {
    text_at_under(editor, config, size, seats, mouse, None)
}

/// **Whether a click fell in a side-by-side diff's column without the
/// keys** — `Some(true)` for the left one — by the rectangles the frame drew.
fn other_diff_column_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<bool> {
    let columns = editor.diff_columns()?;
    let size = size?;
    let top = seats[editor.live_pane()].top.line;
    let head_rows =
        2 * u16::from(!editor.grid_has_the_pane() && editor.table_head_is_off_the_page(top));
    let area = page_areas(
        editor,
        config,
        Rect::new(0, 0, size.width, size.height),
        head_rows,
    )
    .panes[editor.live_pane()];
    if mouse.row < area.y || mouse.row >= area.y + area.height {
        return None;
    }
    let strips = horizontal_pages(editor, config, area);
    let other = *strips.get(usize::from(columns.keys_left))?;
    (mouse.column >= other.x && mouse.column < other.x + other.width).then_some(!columns.keys_left)
}

/// [`text_at`], with the table head's rows the frame was drawn with when the
/// caller knows them: inside a draw the scroll has already moved on, and
/// working the rows out again from it answers for the next frame (the
/// read-back check would fire on the frame a head leaves the page).
fn text_at_under(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
    drawn_head_rows: Option<u16>,
) -> Option<usize> {
    text_hit(editor, config, size, seats, mouse, drawn_head_rows).map(|hit| hit.at)
}

/// **What the pointer is on, on the page.** A click means a character
/// wherever on the page it lands — in the gutter the row's first, past a
/// line's end its last — while the pointer resting asks about a word only
/// when it is on that word (`crate::hover`), so the walk says both.
pub(crate) struct TextHit {
    /// The character a click there means.
    pub(crate) at: usize,
    /// The pointer is on that character's own cells: not in the gutter, a
    /// margin or an indent, not past the row's end, not on text that is
    /// drawn and not in the file, not on a reading over the row.
    pub(crate) on: bool,
    /// On a 竪排 page, the cells across of the 縱 the character is in.
    pub(crate) zong: Option<(u16, u16)>,
}

/// The first cell the pointer reads as on the character `at`.
#[cfg(test)]
pub(crate) fn cell_on(
    editor: &Editor,
    config: &Config,
    size: ratatui::layout::Size,
    seats: &Seats,
    at: usize,
) -> Option<(u16, u16)> {
    (0..size.height)
        .flat_map(|row| (0..size.width).map(move |column| (column, row)))
        .find(|&(column, row)| {
            let mouse = ratatui::crossterm::event::MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            };
            text_hit(editor, config, Some(size), seats, mouse, None)
                .is_some_and(|hit| hit.on && hit.at == at)
        })
}

/// [`text_at_under`], and whether the pointer is on the character itself.
pub(crate) fn text_hit(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
    drawn_head_rows: Option<u16>,
) -> Option<TextHit> {
    let off = |at: usize| TextHit {
        at,
        on: false,
        zong: None,
    };
    let size = size?;
    // The very rectangle the page was drawn into — command row, tab bar, sidebar
    // and detail panel all already taken off. Working it out again by hand
    // lands a click a row or two from where it was pointed.
    // …and the work area it landed in, which with two of them is the one
    // question a click has to answer before any of the others.
    //
    // Warning: **包括表頭那兩行**（`the_caret_reads_back` 守着）。寫死 `0` 的話，
    // `|` 表的表頭一捲出去，整頁往下兩行而點擊照舊按没有表頭算，**每一下都落在
    // 低兩行的那一行上**。這一支和 `draw` 問的是同一句話，就要拿同一個答案。
    let top = seats[editor.live_pane()].top.line;
    let head_rows = drawn_head_rows.unwrap_or_else(|| {
        2 * u16::from(!editor.grid_has_the_pane() && editor.table_head_is_off_the_page(top))
    });
    let areas = page_areas(
        editor,
        config,
        Rect::new(0, 0, size.width, size.height),
        head_rows,
    );
    let live = editor.live_pane();
    let area = areas.panes[live];
    if mouse.column < area.x
        || mouse.column >= area.x + area.width
        || mouse.row < area.y
        || mouse.row >= area.y + area.height
    {
        return None;
    }
    let viewport = &seats[live];
    // **A grid is drawn by the grid.** Its columns are padded to line up while
    // the file behind them is ragged, and it scrolls sideways by whole columns
    // — so resolving a click as if the page were prose landed it somewhere
    // else on every table, off by the padding of every column to the left.
    if editor.grid_has_the_pane() {
        let (grid, _) = table::beside_the_bar(editor, area);
        return table::char_at(editor, config, grid, &viewport.table, mouse).map(off);
    }
    match editor.layout() {
        WritingLayout::Horizontal => {
            let buffer = editor.current_buffer();
            // **Which page of `:view-pages-horizontal` the click is in**:
            // that page is the area, and its first row is
            // where the pages before it ended.
            let strips = horizontal_pages(editor, config, area);
            // In a side-by-side diff the column with the keys is the page; a
            // click in the other column lands nowhere.
            let strips = match editor.diff_columns() {
                Some(columns) => {
                    let keyed = strips[usize::from(!columns.keys_left).min(strips.len() - 1)];
                    if mouse.column < keyed.x || mouse.column >= keyed.x + keyed.width {
                        return None;
                    }
                    vec![keyed]
                }
                None => strips,
            };
            // A click in a centred page's left margin is a click in its
            // gutter: the row's first character, as the page it stands
            // beside is the first.
            let page = strips
                .iter()
                .position(|s| mouse.column >= s.x && mouse.column < s.x + s.width)
                .or_else(|| (mouse.column < strips.first()?.x).then_some(0))?;
            let area = strips[page];
            let gutter = gutter_in(
                area.width as usize,
                editor.gutter_lines(),
                numbers(editor, config),
                editor.has_a_problem_lane(),
            );
            let width = editor.wrap_width().unwrap_or(usize::MAX / 2).max(1);
            let hide = |line: usize| editor.hidden_on_line(line);
            // The same measure the page was drawn with — the indent changes
            // where a row breaks, so a click resolved without it lands `indent`
            // cells off on every paragraph's first row.
            let fold = |line: usize| editor.line_is_folded(line);
            let drawn = |line: usize| editor.drawn_on_line(line);
            let typed = |line: usize| editor.typed_on_line(line);
            let flat = |line: usize| editor.table_row_at(line);
            // 一行的前綴寬度索引：不折行的長行上，光標的列
            // 不必每動一下就把前面那一整段逐字素走一遍。
            let widths = |rope: &yumete_core::Rope, line: usize, span: usize| {
                editor.line_widths(rope, line, span)
            };
            let pads = |line: usize| editor.diff_pads(width, line);
            let measure = wrap::Measure::new(width, &hide)
                .with_indent(editor.paragraph_indent())
                .with_folds(&fold)
                .with_drawn(&drawn)
                .with_typed_drawn(&typed)
                .with_unwrapped(&flat)
                .with_widths(&widths)
                .with_version(
                    editor.current_buffer().id(),
                    editor.current_buffer().revision(),
                )
                .with_edit(editor.current_buffer().edit())
                .with_open_line(editor.open_line())
                .with_caret(editor.caret_for_the_wrap())
                .with_pads(&pads, editor.diff_lead(width));
            // The same walk the page was drawn with: a row with a reading
            // over it takes two screen rows, so counting rows from the top
            // would land a click one row low for every reading above it.
            let mut top = viewport.top;
            for before in &strips[..page] {
                let rows =
                    rows_on_screen(editor, buffer.rope(), measure, top, before.height as usize);
                let (_, last) = rows.last()?;
                let here = WrapAnchor {
                    line: last.line,
                    index_in_line: last.index_in_line,
                };
                top = wrap::advance(buffer.rope(), here, measure, 1);
                if top == here {
                    return None;
                }
            }
            let left = match page {
                0 => viewport.left,
                k => viewport.page_left.get(k - 1).copied().unwrap_or(0),
            };
            let want_row = (mouse.row - area.y) as usize;
            let (y, row) = rows_on_screen(
                editor,
                buffer.rope(),
                measure,
                top,
                // One row further, or the row *below* a reading — the row the
                // reading belongs to — is never in the list, and the click was
                // dropped.
                want_row + 2,
            )
            .into_iter()
            // A click on a reading belongs to the row it reads: that is the
            // 字 the reader was pointing at.
            .find(|(y, _)| *y == want_row || *y == want_row + 1)?;
            // Which character of that row the column landed on, counting only
            // what is drawn — hidden markup takes no columns.
            let want = mouse.column.saturating_sub(area.x) as usize;
            let in_the_text = y == want_row && mouse.column >= area.x && want >= gutter;
            // …plus what is off the left edge, so a click on a long line that
            // the page has scrolled sideways to follow lands on the 字 under
            // the pointer and not on one a screenful back (Feature #221). A
            // click in the gutter means the first character on the page.
            let goal = want.saturating_sub(gutter) + left;
            let hidden = editor.hidden_on_line(row.line);
            let runs = editor.drawn_on_line(row.line);
            let line_start = buffer.rope().line_to_char(row.line);
            // A closed fold's line shows none of its characters: a click on
            // it means the fold, at its first.
            if editor.fold_head(row.line) {
                return Some(off(line_start));
            }
            // The row starts where it was drawn: a click anywhere in a
            // paragraph's opening indent means its first character.
            let mut column = measure.indent_of(
                row.line,
                &wrap::line_head(buffer.rope(), row.line),
                row.index_in_line,
            );
            // **A click on drawn text means the character it stands before.**
            // The cells are on the page but not in the file, so they are the
            // one thing a click cannot land *in*.
            let drawn_width = |at: usize| -> usize {
                runs.iter()
                    .filter(|&&(g, _)| g == at)
                    .map(|(_, text)| yumete_cjk::str_width(text))
                    .sum()
            };
            // Warning: **這一趟按 `char` 走，而寬度是字簇的**（#422）：走的是檔裏的字符
            // 位置（點到哪就回答哪一個 `char`），可「這個位置佔幾格」只有整個字簇答
            // 得出來。`cells_per_char` 把字簇的格數記在它第一個 `char` 上。一行的
            // 字符取一次——這是點擊那條路，不是每一幀。
            let text: Vec<char> = (row.start..row.end)
                .map(|at| buffer.rope().char(at))
                .collect();
            let cells = yumete_cjk::cells_per_char(&text);
            for (k, at) in (row.start..row.end).enumerate() {
                let g = drawn_width(at - line_start);
                if goal < column + g {
                    return Some(off(at));
                }
                column += g;
                let unseen = hidden
                    .iter()
                    .any(|&(a, b)| at - line_start >= a && at - line_start < b);
                if unseen {
                    continue;
                }
                let w = cells[k];
                if goal < column + w {
                    return Some(TextHit {
                        at,
                        on: in_the_text && goal >= column,
                        zong: None,
                    });
                }
                column += w;
            }
            Some(off(row.end.saturating_sub(1).max(row.start)))
        }
        // Vertical: the page is laid out by the vertical renderer, which knows
        // where every 縱 was put.
        WritingLayout::Vertical => {
            vertical::hit(editor, config, area, viewport.zong, mouse).map(|hit| TextHit {
                at: hit.at,
                on: hit.ink.is_some(),
                zong: hit.ink,
            })
        }
    }
}
