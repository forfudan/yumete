//! Drawing a file as a grid — Feature #118.
//!
//! What makes twenty-eight columns of 拆分 readable is not colour, it is
//! **alignment**: the same field of every row starting in the same terminal
//! column, so the eye can run down one of them. Nothing else here matters as
//! much, and everything else here exists to serve it — the frozen header so a
//! column can be named, the frozen row numbers so a row can be, the column
//! scroll so a table wider than the window is still a grid rather than a
//! ragged edge.
//!
//! **Only what is on screen is measured.** A column is as wide as its widest
//! *visible* cell, which means a page of the file costs one pass over a page
//! of the file — not over 123,380 rows. The columns therefore breathe as you
//! scroll, which sounds worse than it is: a table of 漢字 is nearly uniform,
//! and a column that suddenly needs more room is telling you something true
//! about the rows you just reached.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Clear;
use ratatui::Frame;
use yumete_config::Config;
use yumete_core::editor::Editor;
use yumete_core::say;
use yumete_core::sidebar::Side;
use yumete_core::table::Rules;

use crate::{gutter_width, put_fit, put_text};

/// Where the grid is scrolled to.
#[derive(Debug, Clone, Copy, Default)]
pub struct Viewport {
    /// The first row on screen.
    pub top: usize,
    /// The first column on screen. The header and the row numbers do not
    /// scroll with it — they are what tells you where you are.
    pub left: usize,
}

/// The narrowest a column is ever drawn, and the widest.
///
/// A floor because a column of one character still needs its heading to be
/// recognisable; a ceiling because one long cell must not push every column
/// after it off the window.
///
/// **The ceiling is `t w`'s to lift** (#283). As a law with no key against it, a cell wider than 32
/// would be cut off with nothing to say it had been, no width the reader could ask for, and — since
/// the grid draws a cell and not a line — no way to walk into the tail even in Insert. So the cap is
/// what folding *means* in the grid, `t w` turns it off, and the cell the caret stands in is
/// measured whole whichever way the switch is set. That is
/// [`yumete_core::editor::Editor::cell_folds`]'s other half: the prose page folds by hiding
/// characters, the grid by drawing narrow.
///
/// **Under 摺起 and 折行 it is the least the cap is**: a window with room left over
/// once every column is on it gives that room back to the columns it cut
/// ([`share_spare`]).
const MIN_COLUMN: usize = 3;
const MAX_COLUMN: usize = 32;

/// The gap between two columns.
const GAP: usize = 1;

/// Measure the rows this frame draws and say how wide each column should be
/// drawn, settling `left` — where the columns start — on the way.
///
/// Warning: **The visible rows, on purpose — not a bug to fix**.
/// Measuring the whole table lets one very long cell a thousand
/// rows away widen its column on every screen, and push the other columns off
/// the right edge. The price — columns narrowing and widening as that row
/// scrolls in and out (「列寬跟着可見範圍變，滾動時整表橫跳」) — is the one
/// chosen.
///
/// **Visible means drawn**, not the next `rows` lines of the file, which is the page only while
/// every row is one line tall. Under 折行 a page of 26 lines holds six records, and twenty more
/// would vote that nobody could see: one ragged line thirteen rows below the last drawn one would
/// widen column 1 to the cap, push a column of long notes off the right edge, and collapse the rows
/// on screen from eleven lines to one — all on one `j`. So the records are taken from the top one at
/// a time, each measured, until the page is full **at the widths measured so far**. A wider column
/// only makes a row shorter, so the page can only take more; the loop ends when it is full or the
/// table is.
///
/// **A ragged row does not vote**. It is drawn — in 朱, cut at
/// its column's edge — because hiding it would hide the damage; but a line that
/// is not a record of this table says nothing about how wide its columns are.
/// The one exception is the cell being typed in, which is measured whole
/// wherever it is, so that mending a ragged row is not done blind.
///
/// `last` is the table's last row, not the file's: the widget is given `|` tables that are three
/// lines of a chapter, and measuring the chapter under them would make every column as wide as the
/// prose.
#[allow(clippy::too_many_arguments)]
fn layout(
    editor: &Editor,
    anchor: usize,
    top: usize,
    rows: usize,
    last: usize,
    room: usize,
    caret: (usize, usize),
    left: &mut usize,
) -> Vec<usize> {
    let Some((mut capped, ceiling)) = heading_widths(editor, anchor, room, editor.cell_folds())
    else {
        return Vec::new();
    };
    // **What each column would take with no cap at all**, kept beside the
    // capped widths so that room the window has over can go back to the
    // columns the cap cut. Under 摺起 and 折行 alike — 全文 has no cap to
    // lift. A wrapped column drawn wider is walked at the width it was drawn
    // at: [`draw`] tells the editor, and `j` inside the cell cuts its rows
    // with the breaker the grid draws with.
    let grow = editor.cell_folds();
    let mut natural = match grow {
        true => heading_widths(editor, anchor, room, false)
            .map(|(w, _)| w)
            .unwrap_or_default(),
        false => Vec::new(),
    };
    let mut widths = capped.clone();
    // The height of each record taken so far, recounted whole only when a
    // record moved the widths or the columns: most change nothing, and the
    // page is then the old one plus this row.
    let mut drawn: Vec<(usize, usize)> = Vec::new();
    let mut line = top;
    while line <= last {
        let before = (widths.clone(), *left);
        vote(editor, line, &mut capped, ceiling, room, caret);
        widths = match grow {
            true => {
                vote(
                    editor,
                    line,
                    &mut natural,
                    room.max(MIN_COLUMN),
                    room,
                    caret,
                );
                share_spare(&capped, &natural, room)
            }
            false => capped.clone(),
        };
        scroll_columns(&widths, room, caret.1, left);
        if editor.cell_wrap() {
            wrap_at_the_edge(&mut widths, room, *left);
        }
        if (widths.clone(), *left) != before {
            for (l, tall) in drawn.iter_mut() {
                *tall = row_height(editor, *l, caret.0, &widths, *left, room);
            }
        }
        drawn.push((
            line,
            row_height(editor, line, caret.0, &widths, *left, room),
        ));
        let used: usize = drawn.iter().map(|&(_, tall)| tall).sum();
        if used >= rows {
            break;
        }
        line += editor.record_height(line).max(1);
    }
    widths
}

/// **The room a table leaves over, given back to the columns the cap cut.**
///
/// The cap is there so that one long cell cannot push the columns after it
/// off the window; once every column is on the window at its capped width,
/// there is nothing left for it to protect, and columns cut short beside an
/// empty right half are the cap costing something for nothing. So the spare
/// width is shared among the cut columns as if the cap rose with the window:
/// the one that needs least is given all it needs when that is under an even
/// share, and what it leaves goes to the rest. No column is drawn wider than
/// its widest drawn cell.
///
/// Only a table that fits the window whole gets anything. One wider than the
/// window scrolls by whole columns, and widths that hung on which column is
/// first on screen would change under a sideways step.
///
/// Not the cursor's column first: a share that followed the caret would make
/// every `l` a new layout, which is what the cap rule already declines in
/// Normal ([`vote`]).
fn share_spare(capped: &[usize], natural: &[usize], room: usize) -> Vec<usize> {
    let mut widths = capped.to_vec();
    let used: usize = capped.iter().filter(|&&w| w > 0).map(|w| w + GAP).sum();
    let Some(mut spare) = room.checked_sub(used).filter(|&s| s > 0) else {
        return widths;
    };
    let mut cut: Vec<usize> = (0..capped.len())
        .filter(|&i| capped[i] > 0 && natural.get(i).is_some_and(|&n| n > capped[i]))
        .collect();
    cut.sort_by_key(|&i| (natural[i] - capped[i], i));
    for (k, &i) in cut.iter().enumerate() {
        let give = (natural[i] - capped[i]).min(spare / (cut.len() - k));
        widths[i] += give;
        spare -= give;
    }
    widths
}

/// The width each column starts from before a row is measured: its heading,
/// or nothing for a hidden one — and the cap a cell is measured against:
/// [`MAX_COLUMN`] when `folds`, the window otherwise.
fn heading_widths(
    editor: &Editor,
    anchor: usize,
    room: usize,
    folds: bool,
) -> Option<(Vec<usize>, usize)> {
    let view = editor.table()?;
    // How wide a column may be drawn. Folding on, that is the cap; folding
    // off, it is the window — a column wider than the window buys nothing,
    // since the grid scrolls by whole columns and the rest could never be
    // reached.
    let ceiling = match folds {
        true => MAX_COLUMN,
        false => room.max(MIN_COLUMN),
    };
    // A hidden column is drawn at no width at all — which is what `hidden`
    // buys: two of the 拆分表's twenty-eight are empty in all 123,380 rows and
    // were costing eight cells each across the whole page.
    let headings = editor.table_headings_at(anchor);
    // **This** table's columns, not the schema's: `t ]` into the next table of
    // a document lands in one with a different number of them.
    let widths = (0..editor.table_column_count_at(anchor))
        .map(
            |i| match view.schema.columns.get(i).is_some_and(|c| c.hidden) {
                true => 0,
                false => {
                    let named = view.schema.columns.get(i).map(|c| c.heading());
                    let text = headings.get(i).map(String::as_str).or(named).unwrap_or("");
                    yumete_cjk::str_width(text).clamp(MIN_COLUMN, ceiling)
                }
            },
        )
        .collect();
    Some((widths, ceiling))
}

/// Widen `widths` to what one row needs.
fn vote(
    editor: &Editor,
    line: usize,
    widths: &mut [usize],
    ceiling: usize,
    room: usize,
    caret: (usize, usize),
) {
    let Some(view) = editor.table() else {
        return;
    };
    let typing = editor.mode() == yumete_core::input::Mode::Insert;
    let ragged = editor.row_is_ragged(line);
    for (i, span) in editor.row_cells(line).into_iter().enumerate() {
        let Some(want) = widths.get_mut(i) else {
            // A ragged row has cells the schema does not know about. They
            // are drawn, because hiding them would hide the damage.
            continue;
        };
        if !view.schema.shows(i) {
            continue;
        }
        if ragged && !(typing && (line, i) == caret) {
            continue;
        }
        let text = editor.row_source(line);
        // **Measured as drawn**: the quotes are off and a line break shows
        // as `␊`, so the column is as wide as what is on the page.
        let cell = editor.cell_shown(&text, span);
        // **The cell being typed in is not folded** — the rule the prose
        // page keeps for the text under the caret, kept the same way here:
        // measure that one cell against the window instead of the cap.
        //
        // Only in Insert, as `t f` does: opening for the caret in Normal
        // too would make every `l` across a row of long cells a new width
        // for that column, so the grid would shift sideways under a key
        // that only means 「next cell」 — and reading a cell whole is what
        // the panel down the right is for, which needs no width at all.
        //
        // **And not under 折行** even then, where nothing is cut in the
        // first place: widening the column would swell it to the window to
        // show what the rows underneath already show.
        let ceiling = match typing && (line, i) == caret && !editor.cell_wrap() {
            true => room.max(MIN_COLUMN),
            false => ceiling,
        };
        // A cell the writer broke into lines is as wide as its widest
        // line, not as wide as all of them run together — **and every line
        // but the last carries the `␊` that says so**. Without
        // that column the cell was charged for 「頭一行」 and drawn as
        // 「頭一行␊」, so the page cut the writer's own last character and
        // marked it `>` as if there were more of it off to the right.
        let tail = yumete_cjk::char_width(yumete_cjk::LINE_FEED_PICTURE).max(1);
        let lines: Vec<&str> = cell.split('\n').collect();
        let wide = lines
            .iter()
            .enumerate()
            .map(|(k, line)| yumete_cjk::str_width(line) + tail * usize::from(k + 1 < lines.len()))
            .max()
            .unwrap_or(0);
        *want = (*want).max(wide.min(ceiling));
    }
}

/// How many lines of the window one row is drawn on — its tallest cell,
/// counting only the columns that are on screen, since a cell scrolled off the
/// right edge must not buy rows nobody sees.
///
/// The same rule as `tall_of` in the click map: a hard break counts whether
/// `t a` is on or not, so the two surfaces agree about how many rows a record
/// takes.
fn row_height(
    editor: &Editor,
    line: usize,
    open: usize,
    widths: &[usize],
    left: usize,
    room: usize,
) -> usize {
    let source = editor.row_source(line);
    let wrap = editor.cell_wrap();
    let mut x = 0;
    let mut tall = 1;
    for (i, span) in editor.row_cells(line).iter().enumerate().skip(left) {
        if x >= room {
            break;
        }
        let w = widths.get(i).copied().unwrap_or(MIN_COLUMN);
        tall = tall.max(
            row_cell_lines(
                editor,
                line,
                open,
                &editor.cell_shown(&source, *span),
                w,
                wrap,
            )
            .len(),
        );
        x += w + if w == 0 { 0 } else { GAP };
    }
    tall
}

/// How many lines of the window lie between the top of the page and the
/// cursor's record — or `Some(0)` when the cursor is a step above the page,
/// and `None` when it is far enough away that getting there is a jump.
#[allow(clippy::too_many_arguments)]
fn screen_distance(
    editor: &Editor,
    top: usize,
    cursor_row: usize,
    widths: &[usize],
    left: usize,
    room: usize,
    rows: usize,
) -> Option<usize> {
    let (from, to) = match cursor_row < top {
        true => (cursor_row, top),
        false => (top, cursor_row),
    };
    let mut used = 0usize;
    let mut line = from;
    while line < to {
        used += row_height(editor, line, cursor_row, widths, left, room);
        // Further than a page above, or two below, is not a step.
        if used > rows * if cursor_row < top { 1 } else { 2 } {
            return None;
        }
        line += editor.record_height(line).max(1);
    }
    Some(if cursor_row < top { 0 } else { used })
}

/// The record a page starts at when the cursor's record is to sit `inset`
/// lines down it — at least that many when `up`, at most that many otherwise.
#[allow(clippy::too_many_arguments)]
fn top_for(
    editor: &Editor,
    cursor_row: usize,
    inset: usize,
    first: usize,
    widths: &[usize],
    left: usize,
    room: usize,
    up: bool,
) -> usize {
    let mut top = cursor_row;
    let mut above = 0usize;
    while top > first {
        if up && above >= inset {
            break;
        }
        let previous = editor.table_row_start(top - 1);
        let tall = row_height(editor, previous, cursor_row, widths, left, room);
        if !up && above + tall > inset {
            break;
        }
        above += tall;
        top = previous;
    }
    top
}

/// Whether a page starting at `top` shows the cursor's cell whole, with
/// `scrolloff` lines of the table under it — or as many as the table has left.
#[allow(clippy::too_many_arguments)]
fn cell_fits(
    editor: &Editor,
    top: usize,
    cursor_row: usize,
    cursor_cell: usize,
    widths: &[usize],
    left: usize,
    room: usize,
    rows: usize,
    last: usize,
    scrolloff: usize,
) -> bool {
    let mut used = 0usize;
    let mut line = top;
    while line < cursor_row {
        used += row_height(editor, line, cursor_row, widths, left, room);
        if used >= rows {
            return false;
        }
        line += editor.record_height(line).max(1);
    }
    let source = editor.row_source(cursor_row);
    let cell = editor
        .row_cells(cursor_row)
        .get(cursor_cell)
        .map(|span| {
            let w = widths.get(cursor_cell).copied().unwrap_or(MIN_COLUMN);
            cell_lines(&editor.cell_shown(&source, *span), w, editor.cell_wrap()).len()
        })
        .unwrap_or(1)
        .max(1);
    // What is under the cell: the rest of its own record first, then the
    // records after it, counted only as far as `scrolloff` asks.
    let mut under =
        row_height(editor, cursor_row, cursor_row, widths, left, room).saturating_sub(cell);
    let mut next = cursor_row + editor.record_height(cursor_row).max(1);
    while under < scrolloff && next <= last {
        under += row_height(editor, next, cursor_row, widths, left, room);
        next += editor.record_height(next).max(1);
    }
    used + cell + under.min(scrolloff) <= rows
}

/// **A cell's drawn lines.**
///
/// One per line the writer wrote. The break that ended each of them is drawn
/// as `␊` and then honoured — a soft wrap is a consequence of a narrow window
/// and a hard newline is the writer's own, so `t a` governs the first and has
/// no say over the second. Each written line is then soft-wrapped on its own
/// when `t a` is on.
///
/// The rows are [`yumete_core::mdtable::cell_drawn_rows`]'s, the same ones
/// `j`/`k` walk inside the cell: a second breaker here would put the caret in
/// the middle of a drawn row.
pub(crate) fn cell_lines(shown: &str, width: usize, wrap: bool) -> Vec<String> {
    let chars: Vec<char> = shown.chars().collect();
    yumete_core::mdtable::cell_drawn_rows(shown, width, wrap)
        .into_iter()
        .map(|(from, to)| {
            chars[from.min(chars.len())..to.min(chars.len())]
                .iter()
                .map(|&c| match c {
                    '\n' => yumete_cjk::LINE_FEED_PICTURE,
                    c => c,
                })
                .collect()
        })
        .collect()
}

/// **A cell's drawn lines in a row of the grid**, held to
/// `[editor] table_row_lines`: past the cap the lines are cut and the last one
/// kept ends in `…`, so one cell of forty lines does not take the window. The
/// row `open` — the cursor's — is drawn whole: the caret walks every line of
/// its cell, and a line it could stand on must be on the page.
fn row_cell_lines(
    editor: &Editor,
    line: usize,
    open: usize,
    shown: &str,
    width: usize,
    wrap: bool,
) -> Vec<String> {
    let mut lines = cell_lines(shown, width, wrap);
    let cap = editor.table_row_lines();
    if cap == 0 || line == open || lines.len() <= cap {
        return lines;
    }
    lines.truncate(cap);
    if let Some(last) = lines.last_mut() {
        let mark = yumete_cjk::char_width(ROW_CUT).max(1);
        let kept = last.trim_end().to_string();
        let mut chars: Vec<char> = kept.chars().collect();
        while !chars.is_empty()
            && yumete_cjk::str_width(&chars.iter().collect::<String>()) + mark > width.max(mark)
        {
            chars.pop();
        }
        *last = chars.into_iter().chain([ROW_CUT]).collect();
    }
    lines
}

/// What ends the last line kept of a cell `table_row_lines` cut.
const ROW_CUT: char = '…';

/// **Under 折行, the column the right edge cuts wraps at the edge.** A table
/// wider than the window scrolls by whole columns, so the last one on screen
/// is often only partly there; folded, its cut is marked, but wrapped at its
/// own width its lines would run on past the edge and the end of every one of
/// them would be on no page at all. Drawn as wide as what is left of the
/// window, every character of it is on the page — unless what is left is
/// narrower than any column is drawn, which is a sliver, not a column.
fn wrap_at_the_edge(widths: &mut [usize], room: usize, left: usize) {
    let mut x = 0;
    for w in widths.iter_mut().skip(left) {
        if *w == 0 {
            continue;
        }
        if x + *w > room {
            let rest = room.saturating_sub(x);
            if rest >= MIN_COLUMN {
                *w = rest;
            }
            return;
        }
        x += *w + GAP;
    }
}

/// Scroll the columns just enough to keep the cursor's cell whole on screen.
fn scroll_columns(widths: &[usize], room: usize, cell: usize, left: &mut usize) {
    if cell < *left {
        *left = cell;
        return;
    }
    // Widen the window leftwards from the cursor's column until one more would
    // not fit; that first column is where the page starts.
    let mut used = 0;
    let mut first = cell;
    loop {
        let w = widths.get(first).copied().unwrap_or(MIN_COLUMN) + GAP;
        if used + w > room && first != cell {
            first += 1;
            break;
        }
        used += w;
        if first == 0 || used >= room {
            break;
        }
        first -= 1;
    }
    *left = (*left).max(first);
}

/// Draw the grid, returning where the terminal's caret belongs.
/// **Where a click landed, in a grid.**
///
/// A grid is not drawn the way prose is: its columns are padded to line up on
/// screen while the file behind them is ragged, and it scrolls sideways by
/// whole columns. So a click resolved as if the page were prose lands
/// somewhere else entirely — which is what it did, on every table, in a way
/// that looked random because the offset is the padding of every column to the
/// left of the pointer.
///
/// Laid out here from the same numbers `draw` lays it out from, and nothing is
/// remembered between frames: a click answered from last frame's layout is a
/// click that lands where the page *was*.
pub fn char_at(
    editor: &Editor,
    config: &Config,
    area: Rect,
    viewport: &Viewport,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<usize> {
    let view = editor.table()?;
    let (_, bottom) = editor.table_row_span()?;
    let head = u16::from(view.schema.header) + u16::from(editor.table_numbers());
    let rows = area.height.saturating_sub(head) as usize;
    if rows == 0 || mouse.row < area.y {
        return None;
    }
    // 表格視圖没有診斷那一欄：一張 CSV 不會有語言服務器。
    let gutter = crate::gutter_width(
        bottom.saturating_sub(editor.table_row_base()) + 1,
        crate::numbers(editor, config),
        false,
    ) as u16;
    // The same numbers `draw` measured with, the caret's own cell included:
    // that cell is drawn whole whatever the cap says, so a hit test that did
    // not know it lands one column out for every column to its right.
    let room = area.width.saturating_sub(gutter) as usize;
    // …and the same rows: `layout` measures what `draw` drew, from the top
    // `draw` settled, so the columns start where they were drawn.
    let (row, cell) = editor.cell_position().unwrap_or((0, 0));
    let open = editor.table_row_start(row);
    let mut left = viewport.left;
    let widths = layout(
        editor,
        editor.cursor_line(),
        viewport.top,
        rows,
        bottom,
        room,
        (open, cell),
        &mut left,
    );
    let right = area.x + area.width;
    let rope = editor.current_buffer().rope();
    // **Which row, counting the lines each one is drawn on** (`t a`). Under
    // 折行 a row of the file is as many rows of the window as its tallest
    // cell needs, so a click resolved by dividing the page into equal rows
    // lands further and further off with every wrapped row above it.
    let wrap = editor.cell_wrap();
    let lines_of = |line: usize| -> Vec<Vec<String>> {
        let source = editor.row_source(line);
        editor
            .row_cells(line)
            .iter()
            .enumerate()
            .map(|(i, span)| {
                let w = widths.get(i).copied().unwrap_or(MIN_COLUMN);
                row_cell_lines(
                    editor,
                    line,
                    open,
                    &editor.cell_shown(&source, *span),
                    w,
                    wrap,
                )
            })
            .collect()
    };
    let tall_of = |parts: &[Vec<String>]| -> usize {
        // **A hard break counts whether `t a` is on or not**: the
        // soft wrap is a consequence of a narrow window and `t a` governs it,
        // while a line break the writer typed is the writer's. With `t a` off
        // a cell written over two lines still takes two rows — dropping the
        // second was the one answer worse than either of the others, since the
        // text was then nowhere on the page.
        let mut x = area.x + gutter;
        let mut tall = 1;
        for (i, part) in parts.iter().enumerate().skip(left) {
            if x >= right {
                break;
            }
            tall = tall.max(part.len());
            let w = widths.get(i).copied().unwrap_or(MIN_COLUMN) as u16;
            x += w + if w == 0 { 0 } else { GAP as u16 };
        }
        tall
    };
    // The header row is not a row of the table: a click on it means the first
    // row under it, which is the one thing it could sensibly mean. Past the
    // last row of the table is the last row of the table — a click on the
    // empty page under a three-line table must not land in the chapter.
    let mut line = viewport.top;
    let mut top = area.y + head;
    let mut parts = lines_of(line);
    let on;
    loop {
        let tall = tall_of(&parts) as u16;
        // **The bottom row is inside the loop too**. `while line
        // < bottom` left it out, so a click anywhere in the last row of a
        // table answered 「the first of its drawn lines」 — invisible for as
        // long as a row was one line tall, and wrong for every wrapped cell of
        // a one-row table from the moment 軟折行 became what the pane opens
        // with. `the_caret_reads_back` named it: the caret painted on the 17th
        // character of a cell, and the same cell read back as its 1st.
        if mouse.row < top + tall || line >= bottom {
            on = mouse.row.saturating_sub(top).min(tall.saturating_sub(1)) as usize;
            break;
        }
        top += tall;
        line += editor.record_height(line).max(1);
        parts = lines_of(line);
    }
    let start = rope.line_to_char(line);
    let cells = editor.row_cells(line);
    if cells.is_empty() {
        return Some(start);
    }
    // Walk the columns the way they were drawn, and stop at the one the
    // pointer is in.
    let mut x = area.x + gutter;
    for (i, span) in cells.iter().enumerate().skip(left) {
        let w = widths.get(i).copied().unwrap_or(MIN_COLUMN) as u16;
        if x >= right {
            break;
        }
        let end = (x + w).min(right);
        if mouse.column < end || i + 1 == cells.len() {
            // Which character of the cell — counted in cells of the terminal,
            // because that is what was drawn, and from the line of the cell
            // the pointer is on rather than from its first.
            let want = mouse.column.saturating_sub(x) as usize;
            // **Counted inside the value**. `held` holds the
            // lines `cell_shown` drew, and a quoted field's two `"` are off
            // the page — so a click counted from the source start answered one
            // character to the left of the one it was pointed at, and
            // `the_caret_reads_back` says so for every two-line cell.
            let (a, b) = editor.value_span(start + span.0, start + span.1);
            let span = &(a - start, b - start);
            let held = parts.get(i).cloned().unwrap_or_default();
            // **…plus what the cell scrolled off its own front** ([`slid_by`]).
            let want = want + slid_by(editor, line, i, on, &held, w as usize);
            let before: usize = held.iter().take(on).map(|l| l.chars().count()).sum();
            let from = span.0 + before;
            let to = match held.get(on) {
                Some(text) => (from + text.chars().count()).min(span.1),
                // A cell with nothing on this line: the click means where its
                // writing stopped.
                None => span.1,
            };
            // Warning: **格數是字簇的，位置是 `char` 的**（#422）。走的是檔裏的字符位置
            // （點到哪就回答哪一個 `char`），而「這個位置佔幾格」只有整個字簇答得
            // 出來：`cells_per_char` 把字簇的格數記在它第一個 `char` 上。逐字加的
            // 話，一格裏有一個 `Warning: `，它後面點哪裏都偏一個字。
            let text: Vec<char> = (from..to).map(|at| rope.char(start + at)).collect();
            let cells = yumete_cjk::cells_per_char(&text);
            let mut column = 0;
            for (k, at) in (from..to).enumerate() {
                let cw = cells[k];
                if want < column + cw {
                    return Some(start + at);
                }
                column += cw;
            }
            // Past the text: the cell's last character, or its start when the
            // cell is empty — and never past the end of the document, which the
            // last cell of the last line is one character short of.
            let at = start + to.saturating_sub(1).max(span.0);
            return Some(at.min(rope.len_chars().saturating_sub(1)));
        }
        x = end + if w == 0 { 0 } else { GAP as u16 };
    }
    Some((start + cells.last().map_or(0, |&(a, _)| a)).min(rope.len_chars().saturating_sub(1)))
}

/// What a frame of the grid settles before it draws a cell: whose table, which
/// rows, where the page and the columns are scrolled to, and how wide each
/// column is drawn.
struct Settled {
    anchor: usize,
    top_row: usize,
    bottom_row: usize,
    rowless: bool,
    cursor_row: usize,
    cursor_cell: usize,
    numbers: u16,
    head: u16,
    gutter: u16,
    widths: Vec<usize>,
}

fn settle(
    editor: &Editor,
    config: &Config,
    area: Rect,
    viewport: &mut Viewport,
    peek: Option<&yumete_core::editor::Pane>,
) -> Option<Settled> {
    let view = editor.table()?;
    // **The table's own lines, not the file's**. `t t` hands
    // this widget a `|` table that is three lines of a chapter, and the rows
    // below are the chapter — measured, scrolled through and clicked on, they
    // would be the chapter drawn as a grid.
    // **Whose table**: a pane that is only being read is parked on a line of
    // its own, and every one of these questions is about the table *that* line
    // is in — its rows, its headings, how many columns it has.
    let anchor = match peek {
        None => editor.cursor_line(),
        Some(pane) => {
            let rope = editor.current_buffer().rope();
            rope.char_to_line(pane.cursor().min(rope.len_chars()))
        }
    };
    // **A table can have no rows at all** — a header and nothing under it,
    // which is what a `.csv` looks like one `␣t d` past its last row. The head
    // is still the table and still worth drawing; what is below it is empty,
    // so nothing here may scroll and the row loop must not run.
    let span = editor.table_row_span_at(anchor);
    let rowless = span.is_none() && editor.table_is_rowless();
    let (top_row, bottom_row) = span.or(rowless.then_some((1, 0)))?;
    // A pane that is only being read is scrolled around the row it was opened
    // at, and marks it — it has no cursor and no cell of its own.
    let (cursor_row, cursor_cell) = match peek {
        None => {
            let (row, cell) = editor.cell_position().unwrap_or((0, 0));
            (editor.table_row_start(row), cell)
        }
        Some(pane) => {
            let rope = editor.current_buffer().rope();
            let line = rope.char_to_line(pane.cursor().min(rope.len_chars()));
            let at = pane.cursor() - rope.line_to_char(line);
            let cell = editor
                .row_cells(line)
                .iter()
                .position(|&(from, to)| at >= from && at <= to)
                .unwrap_or(0);
            (line, cell)
        }
    };

    // The header takes the top row and never scrolls, so a page of rows is one
    // shorter than the area — and the column numbers take one more, because
    // every numeric key here (`t3/`, `t20,20g`, `t1s2S4s`) names a column by
    // number and a 28-column 拆分表 gives no other way to count to 17.
    let numbers = u16::from(editor.table_numbers());
    let head = u16::from(view.schema.header) + numbers;
    let rows = (area.height.saturating_sub(head)) as usize;
    if rows == 0 {
        return None;
    }

    // Vertical scroll: the ordinary rule, keeping the cursor's row on screen.
    let scrolloff = config.editor.scrolloff.min(rows / 2);
    let first_data = top_row;
    viewport.top = match rowless {
        // Nothing to scroll, and `first_data.min(bottom_row)` on an empty
        // table is line 0 — the header, which the clamp then drew as row 1.
        true => top_row,
        false => viewport.top.min(bottom_row).max(first_data.min(bottom_row)),
    };
    // **The page starts at a record, never inside one.** The scroll counts
    // records, so stepping down past a record that holds a line break must
    // not land `top` on its continuation line — every row from there would be
    // read from the middle of a record: the cell's second line would become
    // column 1, the detail panel would show it as the row, and the first
    // column's width would be measured against it.
    viewport.top = editor.table_row_start(viewport.top);

    // **The gutter numbers this table's rows**, not the file's lines: the
    // window is bounded (`Editor::hold_the_pane`), so inside it every number
    // — the gutter's, the status line's, `t20g`'s — means the same thing.
    let base = editor.table_row_base();
    let gutter = gutter_width(
        bottom_row.saturating_sub(base) + 1,
        crate::numbers(editor, config),
        false,
    ) as u16;
    let room = area.width.saturating_sub(gutter) as usize;
    let mut widths = layout(
        editor,
        anchor,
        viewport.top,
        rows,
        bottom_row,
        room,
        (cursor_row, cursor_cell),
        &mut viewport.left,
    );
    // **Where the cursor sits on a page is the editor's answer**, not this
    // surface's: a row off the page is a jump and lands in the middle, a step
    // off an edge scrolls by as little as it takes, and typewriter mode keeps
    // the row in the middle whatever it was. A copy of that rule here would
    // be the copy that never heard of `:view-typewriter`.
    //
    // **Asked in lines of the window, not of the file**. Under
    // 折行 a record can be eleven lines tall, and a `scrolloff` of five file
    // lines would mean five records — fifty lines of context the page does
    // not have — so a `k` that stayed well inside the page would push it down
    // nine lines. The distance, the inset and `scrolloff` are all counted on
    // the page, and the page still starts at a record.
    let distance = screen_distance(
        editor,
        viewport.top,
        cursor_row,
        &widths,
        viewport.left,
        room,
        rows,
    );
    // Asked once per drawn frame: the editor records where the page put the
    // cursor each time it answers.
    let inset = editor.page_inset(
        distance,
        cursor_row < viewport.top,
        rows.saturating_sub(1),
        scrolloff,
    );
    if !rowless {
        let from = viewport.top;
        if let Some(inset) = inset {
            // A cursor inside the top margin wants at least `scrolloff` lines
            // above it; anything else — a step down, a jump, `zz`, the
            // typewriter — at most `inset`.
            //
            // Warning: **Not 「at least whenever the cursor is above `inset`」**, or after `60G` the
            // page swaps between two tops every redraw, for as long as nobody presses a key. A jump
            // asks for the middle on every frame until the next key, and with rows two lines tall
            // the middle can be one line out of reach: 「at least」 from one top and「at most」 from
            // the other then answer each other for ever. Only the margin case may depend on where
            // the page was; every other answer is the cursor's alone.
            let up = distance.is_some_and(|d| d < scrolloff);
            let mut seen = Vec::new();
            let mut top = top_for(
                editor,
                cursor_row,
                inset,
                first_data,
                &widths,
                viewport.left,
                room,
                up,
            );
            // **Settled here, not over the next frames.** The widths are the
            // drawn rows', so a new top can lay the page out differently and
            // want another top. Asked again until it holds; a pair that keeps
            // answering each other is broken by the lower one, the same way
            // whichever of the two this frame happened to start from.
            while !seen.contains(&top) && seen.len() < 4 {
                seen.push(top);
                widths = layout(
                    editor,
                    anchor,
                    top,
                    rows,
                    bottom_row,
                    room,
                    (cursor_row, cursor_cell),
                    &mut viewport.left,
                );
                top = top_for(
                    editor,
                    cursor_row,
                    inset,
                    first_data,
                    &widths,
                    viewport.left,
                    room,
                    up,
                );
            }
            if seen.last() != Some(&top) {
                top = seen.iter().copied().min().unwrap_or(top);
            }
            viewport.top = top;
        }
        // A step off the top edge with `scrolloff` at nothing: the editor
        // says 「leave it」 and the cursor would be above the page.
        if cursor_row < viewport.top {
            viewport.top = cursor_row;
        }
        // Laid out again from where the page now starts, whichever way it got
        // there — `seen` may have settled on a top it measured first.
        if viewport.top != from || inset.is_some() {
            widths = layout(
                editor,
                anchor,
                viewport.top,
                rows,
                bottom_row,
                room,
                (cursor_row, cursor_cell),
                &mut viewport.left,
            );
        }
    }
    // **The cursor's cell is kept whole on the page**, and `scrolloff` lines
    // of what follows it. The page starts at a record, and under
    // 折行 one record can be eleven lines of the window, so the page starts
    // low enough that the cell the cursor is in still fits.
    //
    // Not the cursor's whole **record**: one `j` onto a record whose note runs
    // to eleven lines would scroll the page eight rows at once, and the row
    // would land in the middle of the window with the cursor's one-line cell
    // at its top — the page moving for a column nobody is in. A cell is
    // what this grid is walked by, so a cell is what is kept: the rest of a
    // tall record runs off the bottom edge and comes up as the walk goes on.
    //
    // Measured again from each new top: the widths are the drawn rows', so a
    // page that starts lower can be laid out differently.
    if !rowless {
        for _ in 0..4 {
            let from = viewport.top;
            while viewport.top < cursor_row {
                let fits = cell_fits(
                    editor,
                    viewport.top,
                    cursor_row,
                    cursor_cell,
                    &widths,
                    viewport.left,
                    room,
                    rows,
                    bottom_row,
                    scrolloff,
                );
                if fits {
                    break;
                }
                viewport.top += editor.record_height(viewport.top).max(1);
            }
            if viewport.top == from {
                break;
            }
            widths = layout(
                editor,
                anchor,
                viewport.top,
                rows,
                bottom_row,
                room,
                (cursor_row, cursor_cell),
                &mut viewport.left,
            );
        }
    }
    Some(Settled {
        anchor,
        top_row,
        bottom_row,
        rowless,
        cursor_row,
        cursor_cell,
        numbers,
        head,
        gutter,
        widths,
    })
}

/// **The grid's area and its scrollbar's column** (`:view-scrollbar`): the
/// rightmost column of `area`, as every window of text keeps one, while the
/// switch is on and the window keeps two columns of grid beside it. The bar
/// runs the window's whole height, the header's rows included — it is the
/// window's bar, measured in the table's lines.
pub(crate) fn beside_the_bar(editor: &Editor, area: Rect) -> (Rect, Option<Rect>) {
    if !editor.scrollbar() || area.width < 3 {
        return (area, None);
    }
    let grid = Rect {
        width: area.width - 1,
        ..area
    };
    let bar = Rect {
        x: area.x + area.width - 1,
        width: 1,
        ..area
    };
    (grid, Some(bar))
}

// Warning: **`for i in 視窗左邊..widths.len()` 不改成 `enumerate`**：
// 走的是**一段**欄（從橫向捲到的那一欄起），而 `i` 本身就是欄號——標尺與欄名
// 都要拿它去對 `cursor_cell`。`enumerate` 只會多一次 `skip` 再多一個偏移量。
#[allow(clippy::needless_range_loop)]
#[allow(clippy::too_many_arguments)]
pub fn draw(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    area: Rect,
    bar: Option<Rect>,
    viewport: &mut Viewport,
    peek: Option<&yumete_core::editor::Pane>,
) -> (u16, u16) {
    let Some(view) = editor.table() else {
        return (area.x, area.y);
    };
    let Some(Settled {
        anchor,
        top_row,
        bottom_row,
        rowless,
        cursor_row,
        cursor_cell,
        numbers,
        head,
        gutter,
        widths,
    }) = settle(editor, config, area, viewport, peek)
    else {
        return (area.x, area.y);
    };
    // **The window with the keys says how wide it drew each column**: a
    // wrapped cell's rows are cut at that width, and `j` inside the cell walks
    // them. A window only being read has no caret to move.
    if peek.is_none() {
        editor.note_drawn_columns(top_row, widths.clone());
    }
    // How many columns this table has — what a row is measured against when
    // asking whether it is ragged, and where the drawn extras start.
    let columns = editor.table_column_count_at(anchor);

    let ink = match peek {
        None => crate::theme::Palette::of(config),
        // A rung back, all of it: the half that is only being read.
        Some(_) => crate::theme::Palette::of(config).reading(editor.focus()),
    };
    let gutter_style = ink.ground(yumete_config::rung::CHROME);
    // 金 — the one warm colour on the grid, and it marks **which column and
    // which row you are in**: the column's number, the column's name, the
    // row's number.
    let head_style = gutter_style.fg(ink.gold()).add_modifier(Modifier::BOLD);
    // A column's name while it is not the one you are in. Not 金 with the
    // current one picked out by REVERSED: that makes the column name a louder
    // mark than the cell, and reads as standing in the name rather than in
    // the content.
    //
    // Reverse video is the loudest mark a terminal has, and it would be spent
    // on **furniture** while the cell the caret is in is marked by two rules
    // in a seam; and the row of numbers one line above already says the same
    // thing — it changes colour. Both rows say it the one way: quiet, and 金
    // for the one you are in. 金 on seventeen names at once is not worth looking at; on one
    // it is.
    //
    // Not `White`: the ladder's own ink, so the light mood gets black here.
    // Still a rung brighter than the ruler above it, which keeps the three
    // apart — ruler, name, 金.
    let name_style = gutter_style.fg(ink.text()).add_modifier(Modifier::BOLD);
    // A ground, and only a ground: the ink under it is left alone, so a torn
    // cell is still torn while you stand on it to mend it. Not `fg(White)`,
    // which is brighter than the ink and flattens every colour underneath at
    // the moment the writer is looking hardest.
    //
    // Warning: **This is the selection, not the cell**. Painting the whole
    // cell the caret is in with the *selection's* rung would leave a
    // selection inside that cell no colour to be drawn in: press `w` in a
    // grid and the word you just took would look exactly like the cell
    // around it. There is no room on the ladder for a
    // third ground either (`HEAD` 第 73 and `SELECTION` 第 63 measure 1.26:1
    // apart at the paper end in 莫蘭迪's light mood, and two flat grounds need
    // 1.24 between them to be told apart).
    //
    // The cell is still a box; the box stands off the ground, in the
    // seam beside it — two 金 rules, drawn further down where `here` is known.
    // Which cell the caret is in was already said twice besides (the column's
    // number and its heading are both lit at the top of the grid), while *what
    // is selected* was said nowhere.
    let on = Style::default().bg(ink.selection());
    // **A column is a band, and the page shows between them** — the seam is
    // the page itself, one cell wide, and that is the whole of the ruling.
    // Twenty-eight columns of one or two characters need it to read as a grid;
    // six wide ones do not, and there the seams are noise between the words —
    // so `:table-rules off` gives every cell the page and the columns run
    // together.
    let rules = editor.table_rules();
    let text = match rules {
        Rules::Colour => ink.ground(yumete_config::rung::BAND),
        Rules::Off | Rules::Line(_) => ink.page(),
    };
    // A drawn rule is a *rule*: the ladder's own rung for one, the same one
    // the ruler's line and the 稿紙 ticks are drawn in.
    let stroke = match rules {
        Rules::Line(stroke) => Some((stroke.glyph(), ink.rule())),
        _ => None,
    };
    // The seam, and the ground of anything that is not a cell.
    let page = ink.page();
    // Warning: **光標那一行沒有底色**。鋪一層 `rung::HEAD` 的話，選中的那一塊鋪
    // 的是它隔壁那一鬥——量出來：選中在平常那幾行上是 1.98:1，落在這一條帶子上
    // 只剩 1.37:1，而這個檔自己的註釋寫着 1.11–1.20 就是看不見。正在編輯的那一
    // 行恰恰會是看不清選中的那一行。
    //
    // 梯子上擠不出第三層（`HEAD` 第 73 檔 與 `SELECTION` 第 63 檔 在紙那一頭只差
    // 1.26:1，而兩塊平底色要分得開需要 1.24），
    // 所以照給**格**的那一刀再切一次：底色歸選中一個人，「在哪一
    // 行」挪到邊上去說——行號點成金的，和欄的標題同一種說法。試算表都是這麼
    // 分的（Excel／Numbers／Sheets：選中吃底色，當前格靠兩頭的表頭點亮）。
    // **Every other row** (#449). The columns are banded, and banding the
    // columns alone leaves nothing saying where one row ends — worst exactly
    // where this mode is most useful: with 折行 on, a cell that wraps to three
    // lines has to be tellable from the row under it.
    //
    // Warning: **Which row this is, and which ground it gets, are both somebody
    // else's to say** (#458, #478). A `|` table read in a chapter and the same
    // table read in this window are the same table, and 「to tf tb tt 的隔行底
    // 色应该是统一的参数」.
    //
    // The row number comes from the block scanner — the same count the page
    // renderer bands by — rather than from `line - base + 2`, which assumes
    // every table has a `---` rule under its header. A pipe table written
    // without one would have its parity inverted here and nowhere else.
    let banded = |line: usize, plain: Style| {
        let nth = match editor.block_of(line) {
            yumete_core::markdown::Block::Table { nth, .. } => nth,
            // Not a `|` table at all — a delimited file has no header rule and
            // no scanner to ask, so the base row is row 0 of its body.
            //
            // Warning: **the record's number, not the line's**. A record that
            // runs over three lines moves every row after it three lines down
            // and only one row down, so counting lines would put the stripes
            // out of step from there to the end of the file — and two rows in
            // a row would come out the same colour.
            _ => editor.table_row_index(line) + 2,
        };
        match crate::table_row_depth(nth) {
            // Over whatever this row sits on — in this window that is the page,
            // but the arithmetic is the same one the chapter's tables use.
            Some(depth) => {
                let beneath = plain.bg.unwrap_or(ink.paper());
                plain.bg(ink.over(beneath, depth))
            }
            None => plain,
        }
    };
    let quiet = Style::default().fg(ink.furniture());
    // A row the schema cannot account for. Not an error to be refused — this
    // is the tool for mending it — so it is marked, not blocked. 朱: the one
    // colour that is not a quantity of ink, because "wrong" is not one.
    let torn = Style::default().fg(ink.mark());

    frame.render_widget(Clear, area);
    let right = area.x + area.width;
    let buf = frame.buffer_mut();
    // The whole area, before anything is put on it. `Clear` gives the cells
    // back to the *terminal*, and a table rarely fills its area to the last
    // cell — the seams between columns, the rows past the end of the file —
    // so without this the page shows through in whatever colour the terminal
    // happens to be. Painting 墨香's light page onto a dark terminal made
    // every one of those gaps a black bar.
    for y in area.y..area.y + area.height {
        for x in area.x..right {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol(" ").set_style(page);
            }
        }
    }

    // **The column numbers**, above the header: one row of indices, so a column
    // can be *named*. Every numeric key in a grid — `t3/` for a column, `t20,20g`
    // for a cell, `t1s2S4s` for a sort — asks the reader to count columns, and
    // on the 拆分表 that is counting to seventeen by eye.
    //
    // Right-aligned in each column and a rung quieter than the heading: they
    // are a ruler, not a row — but a rung **darker than the furniture**,
    // because a ruler is read rather than glanced at (#232).
    if numbers == 1 {
        for x in area.x..right {
            if let Some(cell) = buf.cell_mut((x, area.y)) {
                cell.set_symbol(" ").set_style(gutter_style);
            }
        }
        let quiet = gutter_style.fg(ink.ruler());
        let mut x = area.x + gutter;
        for i in viewport.left..widths.len() {
            let w = widths[i] as u16;
            // **Stop where the rows stop**, not one column earlier. A column
            // wider than the room left over is still drawn — the rows clip it
            // and `t w` makes that the ordinary case — so breaking on
            // `x + w > right` took the ruler and the name off the one column
            // the reader had just asked to see whole.
            if x >= right {
                break;
            }
            if w > 0 {
                let n = (i + 1).to_string();
                let wide = n.chars().count() as u16;
                // Right-aligned in the column, or at the edge of what is left
                // of it: a number past the window is no number at all.
                let at = (x + w.saturating_sub(wide))
                    .min(right.saturating_sub(wide))
                    .max(x);
                let style = match i == cursor_cell {
                    true => quiet.fg(ink.gold()),
                    false => quiet,
                };
                put_text(buf, at, area.y, (x + w).min(right), &n, style);
            }
            x += w + if w == 0 { 0 } else { GAP as u16 };
        }
    }

    // The header: the column names, in the gutter's own colour so it reads as
    // furniture rather than as the first row of data.
    if view.schema.header {
        let head_y = area.y + numbers;
        for x in area.x..right {
            if let Some(cell) = buf.cell_mut((x, head_y)) {
                cell.set_symbol(" ").set_style(gutter_style);
            }
        }
        let headings = editor.table_headings_at(anchor);
        let mut x = area.x + gutter;
        for i in viewport.left..widths.len() {
            let w = widths[i] as u16;
            // The rows' own stop, for the reason on the number row above.
            if x >= right {
                break;
            }
            let style = match i == cursor_cell {
                true => head_style,
                false => name_style,
            };
            let named = view.schema.columns.get(i).map(|c| c.heading());
            let text = headings.get(i).map(String::as_str).or(named).unwrap_or("");
            put_text(buf, x, head_y, (x + w).min(right), text, style);
            // A hidden column takes no gap either — a column of
            // nothing is not a column with a space beside it.
            x += w + if w == 0 { 0 } else { GAP as u16 };
        }
    }

    // **A row is as tall as its tallest cell** (`t a`). 摺起 takes
    // the tail off the page and stands a `>` where it stopped; 折行 draws it
    // **underneath**, inside the cell's own column, so a row grows downwards
    // and the rows under it move down with it. Only the grid can offer this:
    // the prose page's rows come from the shared wrap layer, which has no
    // hanging indent to draw a cell's second line under the cell.
    let wrap = editor.cell_wrap();
    // One row's cells, each as the lines it is drawn on — one line each
    // unless 折行 is on.
    let lines_of = |line: usize| -> (Vec<(usize, usize)>, Vec<Vec<String>>) {
        let source = editor.row_source(line);
        let cells = editor.row_cells(line);
        let parts = cells
            .iter()
            .enumerate()
            .map(|(i, span)| {
                let w = widths.get(i).copied().unwrap_or(MIN_COLUMN);
                // **Trailing spaces do not buy a line.** A cell of a table
                // squared up in the file carries its column's whole width as
                // padding, so `短` plus thirty spaces is thirty-three cells
                // wide and wrapped to a second line holding nothing. Handled
                // inside `cell_lines`, per line the writer wrote.
                row_cell_lines(
                    editor,
                    line,
                    cursor_row,
                    &editor.cell_shown(&source, *span),
                    w,
                    wrap,
                )
            })
            .collect();
        (cells, parts)
    };
    // How tall a row is drawn — counting only the columns that are on screen,
    // since a cell scrolled off the right edge must not buy rows nobody sees.
    let height_of = |parts: &[Vec<String>]| -> usize {
        // The same rule as `tall_of` in the click map: a hard break counts
        // whether `t a` is on or not, so the two surfaces agree about how many
        // rows a record takes.
        let mut x = area.x + gutter;
        let mut tall = 1;
        for (i, part) in parts.iter().enumerate().skip(viewport.left) {
            if x >= right {
                break;
            }
            tall = tall.max(part.len());
            let w = widths.get(i).copied().unwrap_or(MIN_COLUMN) as u16;
            x += w + if w == 0 { 0 } else { GAP as u16 };
        }
        tall
    };
    let mut caret = (area.x + gutter, area.y + head);
    let floor = area.y + area.height;
    let mut y = area.y + head;
    let mut line = viewport.top;
    // `!rowless` said here rather than left to the arithmetic: an empty table's
    // pair is `(1, 0)` and every step between here and there — the clamp, the
    // 折行 scroll, `table_row_start` — could put `top` back on line 0, which is
    // the header and the one line this loop must never draw.
    while !rowless && y < floor && line <= bottom_row {
        let ragged = editor.row_is_ragged(line);
        let (cells, parts) = lines_of(line);
        let tall = height_of(&parts).min((floor - y) as usize).max(1);
        // **A record's continuation lines are not rows of their own**: a field holding a line break
        // is one record over several lines, so the step is the record's height and the gutter
        // numbers it once — the same rule a 折行 row already follows above.
        let step = editor.record_height(line).max(1);
        for k in 0..tall {
            let y = y + k as u16;
            // The row number, frozen at the left: with the columns scrolled
            // away it is the only thing left that says which row this is. A
            // wrapped row is numbered **once**, on the line it starts on —
            // the lines under it are the same row, and a second number there
            // would say they were not.
            if gutter > 0 {
                let n = match k {
                    // **Counted in records, not in lines**: a
                    // field holding a line break is one row, so the row after
                    // it is the next number and not the next line.
                    0 => crate::gutter_text(
                        editor.table_row_index(line),
                        editor.table_row_index(cursor_row),
                        gutter as usize,
                        crate::numbers(editor, config),
                        false,
                    ),
                    _ => String::new(),
                };
                let style = match (ragged, peek.is_some(), line == cursor_row) {
                    (true, ..) => gutter_style.patch(torn),
                    // The row the hit is on, so 「在哪一行」 is answered before
                    // the eye has found the cell.
                    (false, true, true) => gutter_style.fg(ink.mark()).add_modifier(Modifier::BOLD),
                    // **哪一行，和哪一欄同一種說法**：它的號和它的標題都點成
                    // 金的。底色是選中的那一塊的（見 `band` 那一段的註釋）。
                    (false, false, true) => head_style,
                    _ => gutter_style,
                };
                for x in area.x..area.x + gutter {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_symbol(" ").set_style(style);
                    }
                }
                put_text(buf, area.x, y, area.x + gutter, &n, style);
                // **The margin before the first cell belongs to the row, not to the numbers**. The
                // gutter ends in a blank column that the numbers never reach, and painting it the
                // numbers' colour would leave a sliver of chrome down the left edge of every band —
                // the row would look as though it began one column late. It is the same argument
                // #473 made about the seams between columns: the gap is *inside* the table.
                //
                // **And it carries the grid's own rule**, so the numbers are fenced off from the
                // first column the way every other column is fenced off from its neighbour. It is
                // the same `stroke` the seams use, which is what makes `:table-rules off` take this
                // line away too — one answer to「does this grid draw rules」, not two.
                if gutter > 0 {
                    if let Some(cell) = buf.cell_mut((area.x + gutter - 1, y)) {
                        let ground = banded(line, page);
                        match stroke {
                            Some((glyph, rule)) => {
                                cell.set_symbol(glyph).set_style(ground.fg(rule))
                            }
                            None => cell.set_symbol(" ").set_style(ground),
                        };
                    }
                }
            }

            let mut x = area.x + gutter;
            for (i, _) in cells.iter().enumerate().skip(viewport.left) {
                let w = widths.get(i).copied().unwrap_or(MIN_COLUMN) as u16;
                if x >= right {
                    break;
                }
                // The cell the cursor is in — or, in a pane that is only being
                // read, the cell the hit is in. A grid marked *nothing* when it
                // was the one showing a search hit, which is the one case the
                // second work area exists for.
                let here = line == cursor_row && i == cursor_cell;
                let style = if here {
                    match peek {
                        // The row's own band: the selection is painted over it
                        // below, and the lit column number says which cell.
                        None => banded(line, text),
                        // 朱's own wash, the same mark the prose page gives the
                        // hit you are standing on.
                        Some(_) => Style::default().bg(ink.wash()),
                    }
                } else if ragged && i >= columns {
                    banded(line, text).patch(torn)
                } else {
                    banded(line, text)
                };
                // The cell's ground runs the column's full width, so the
                // highlight is a *cell* — a box you are inside — and not just
                // its letters. Every line of it, when it is drawn on several.
                for cx in x..(x + w).min(right) {
                    if let Some(cell) = buf.cell_mut((cx, y)) {
                        cell.set_symbol(" ").set_style(style);
                    }
                }
                // **Where the caret stands in this cell, before the cell is
                // drawn** — because it decides *which part of it* is drawn.
                // `None` unless the caret is in this cell and on this one of
                // its lines.
                //
                // Warning: **Clamped into the cell**. The caret's file
                // offset is not always inside the cell the row says it is in:
                // `x` selects the whole line and leaves the head on the row's
                // last `|`, which is past the last cell's content. Counting
                // from the cell's start then gave a step beyond its text, and
                // `window_at` read that as 「the caret has been carried past
                // the column」 and scrolled the cell — `dog` drew as `<g` for
                // a row nobody was typing in. 全窗 is a view of the content,
                // so a caret anywhere else is drawn at the nearest place in
                // the content.
                let step_here = here
                    .then(|| caret_step_in(editor, line, i, &parts[i]))
                    .filter(|(at, _)| *at == k)
                    .map(|(_, step)| step);
                let whole = parts[i].get(k).map(String::as_str).unwrap_or("");
                // The caret's own cell scrolls inside itself ([`window_at`]).
                // A cell that merely holds the other pane's search hit does
                // not: nothing is being typed there, and its head is what a
                // reader needs to recognise the row by.
                // `slid` is how many columns the cell scrolled off its own
                // front. The caret is translated by `window_at`; the selection
                // band has to be translated by the same amount or it paints
                // the columns the selected characters *would* have been in
                // (with the caret at the end of a 36-character cell, `v` +
                // nine `h` would light `01234` and the `>` while the nine
                // selected characters are off screen).
                let mut slid = 0u16;
                let (shown, step_here) = match step_here.filter(|_| peek.is_none()) {
                    Some(step) => {
                        let (shown, moved, _) = window_at(whole, step, w as usize);
                        slid = (step as u16).saturating_sub(moved as u16);
                        (shown, Some(moved))
                    }
                    None => (whole.to_string(), step_here),
                };
                let content = shown.as_str();
                // **A cut cell says so**, in the same `>` the prose page marks
                // a folded tail with — one symbol, one meaning, whichever
                // surface the table is drawn on. Nothing is cut under 折行:
                // what would have been folded away is on the lines below.
                let mark = yumete_core::mdtable::FOLD_MARK;
                let cut = w > 0 && yumete_cjk::str_width(content) > w as usize;
                let stop = match cut {
                    true => (x + w).saturating_sub(yumete_cjk::str_width(mark) as u16),
                    false => x + w,
                };
                put_text(buf, x, y, stop.min(right), content, style);
                if cut && stop < right {
                    // 金 and bold, the ink the prose page gives it: the
                    // furniture's grey is the colour of the rules and the
                    // line numbers, which set the one mark on the grid that
                    // is *not* furniture back further than the writing it
                    // stands after.
                    put_text(
                        buf,
                        stop,
                        y,
                        (x + w).min(right),
                        mark,
                        style.fg(ink.gold()).add_modifier(Modifier::BOLD),
                    );
                }
                // **Every cell the selection reaches, not just the caret's**.
                // Testing `here` would paint a selection wider than one cell
                // on one cell: `x` would light the last cell of the row and
                // leave the rest of the record looking untouched, and a
                // selection standing on a wall would be drawn nowhere at all
                // (§5.12.69).
                // **A caret is a point, not a selection.** An empty cell is a
                // single offset, so a zero-width selection standing on it
                // satisfies 「covers this cell whole」 — and so does the cell
                // on the **other side of the wall**, which shares that offset.
                // Both would light, and 「whole」 then lights every line of the
                // row: beside a 折行 cell that is twelve rows of grey, two
                // columns wide, over a cell the reader has merely walked into.
                let bare = {
                    let (a, b) = editor.selection();
                    // Warning: **not `a == b`.** The caret here *covers* the character
                    // it is on, so standing still is a selection one character
                    // wide — and on an empty cell that one character is the
                    // wall, which is exactly how both sides of it lit up.
                    b <= a + 1
                };
                let lit = editor
                    .cell_span(line, i)
                    // **The value's span, because `parts` are the value's
                    // lines.** `cell_shown` takes a quoted field's two `"` off
                    // the page, so counting the band from the source start
                    // would paint it one character along — the caret's own
                    // block on the right character and the band on the one
                    // after it, which reads as a cursor two characters wide.
                    // The same rule holds for the caret and the hit test.
                    .map(|(a, b)| editor.value_span(a, b))
                    .filter(|_| peek.is_none())
                    // **At the top layer a standing caret lights nothing**:
                    // only the border marks it. The whole cell is the
                    // unit there and its mark is the two 金 edges; the band a
                    // caret leaves is one character wide and sits in the
                    // middle of the cell, which says the wrong thing twice —
                    // it is a ground, and it is not the cell's width.
                    .filter(|_| !(bare && editor.caret_is_the_cell()))
                    .and_then(|(from, to)| {
                        // Standing somewhere is one cell's business, and which
                        // one is `cell_position`'s answer, not an arithmetic
                        // coincidence at a wall.
                        if bare && (line, i) != (cursor_row, cursor_cell) {
                            return None;
                        }
                        let (a, b) = editor.selection();
                        // Clip the selection to this cell. An empty cell is a
                        // single offset, so it lights when the selection
                        // reaches across it rather than when it covers width.
                        // `b` is clipped below; `past` keeps the raw end,
                        // because 「does the selection go **beyond** this
                        // cell」 is a different question from 「does it reach
                        // the end of it」 — see `runs_on`.
                        let past = b > to;
                        (a <= to && from <= b).then(|| (from, to, a.max(from), b.min(to), past))
                    });
                if let Some((from, to, a, b, past)) = lit {
                    // **The selection, over the cell's own ground.** Only the
                    // background is touched: a heading inside a selection is
                    // still a heading, which is the rule everywhere else too.
                    let (la, ca) = caret_in(&parts[i], a - from);
                    let (lb, cb) = caret_in(&parts[i], b - from);
                    // **A cell the selection covers whole is lit on every
                    // line of the row**. The line test below asks which of
                    // *this cell's* lines the selection touches, and a
                    // one-line cell has no second line — so on a wrapped row
                    // the short cells would go dark while the seams between
                    // them stayed lit, and the band would come out as holes
                    // with bridges. A record is one thing on
                    // every line it occupies.
                    // …and a caret lights the cell's box on **its own line**,
                    // not on all of them: 「covers it whole」 is about a
                    // selection, which a point is not.
                    let whole_cell = a <= from && to <= b && !bare;
                    let only_line = usize::from(bare) * la;
                    if (whole_cell || (la <= k && k <= lb)) && (!bare || k == only_line) {
                        let c0 = match (la == k, whole_cell) {
                            (true, false) => (ca as u16).saturating_sub(slid),
                            _ => 0,
                        };
                        // **A cell the selection runs past is lit to its box**,
                        // not to the end of its letters — the comment above
                        // says the highlight is a cell you are inside, and a
                        // row selection that stopped at each cell's last 字
                        // came out as stripes with gaps where the padding is.
                        //
                        // Warning: **Past it, not up to it.** `b >= to` against
                        // the *clipped* end is satisfied by every selection
                        // that stops at a cell's last character — so `w` on
                        // the tail of a cell would light the padding behind it
                        // as though the selection ran on into the wall.
                        // Warning: **a caret runs past nothing**. An
                        // empty cell is a single offset, and the caret covers
                        // the character it stands on, so `b` is always one
                        // beyond it — which would read as 「the selection
                        // carries on into the next cell」 and light the whole box.
                        let runs_on = past && !bare;
                        let c1 = match (lb == k, runs_on, whole_cell) {
                            // **An empty cell under a caret is lit one column
                            // wide** — the width of the caret, not the width of
                            // the cell. It has no character to stand on, so
                            // something must be drawn; painting its whole box
                            // says 「this cell is selected」 about a cell the
                            // reader has merely walked into, and beside a
                            // second empty cell the two bands read as one.
                            (true, false, false) if bare && from == to => c0 + 1,
                            (true, false, false) => (cb as u16).saturating_sub(slid),
                            _ => w,
                        };
                        let stop = (x + c1).min(x + w).min(right);
                        for cx in (x + c0).min(stop)..stop {
                            if let Some(cell) = buf.cell_mut((cx, y)) {
                                cell.set_style(cell.style().patch(on));
                            }
                        }
                    }
                }
                if let Some(step) = step_here {
                    // Where typing would land — which is *inside* the cell, not
                    // at its start. Reading by character (`Tab`), and typing in
                    // Insert, both move the cursor within the cell, and a caret
                    // pinned to the cell's first 字 says they did not. Under
                    // 折行 it is on the line the caret's own character is on,
                    // and past the column's width it is wherever the cell has
                    // scrolled to.
                    caret = ((x + (step as u16).min(w)).min(right.saturating_sub(1)), y);
                }
                // The seam after the cell: the page's own ground, except on the
                // row the cursor is on, where the band runs unbroken so the row
                // reads as one thing. A drawn rule goes in it — and keeps the
                // row's ground, so the cursor's band is not cut into pieces.
                // Warning: **The seam takes the row's own band too** (#473). It was
                // the page, which is right when the columns are the only thing
                // banded — and wrong since the rows are: every body row came
                // out striped with page-coloured gaps where the walls are,
                // while the same table read in a chapter is banded straight
                // across. The seam is *inside* the table.
                let seam = if w == 0 { 0 } else { GAP as u16 };
                let ground = banded(line, page);
                // **And it takes the selection when the selection crosses it**,
                // for the same reason the band does: a record
                // the reader selected is one thing, and a gap of page colour
                // every few columns says it is several.
                let crossed = editor
                    .cell_span(line, i)
                    .zip(editor.cell_span(line, i + 1))
                    .is_some_and(|((_, to), (next, _))| {
                        let (a, b) = editor.selection();
                        // Warning: **a caret crosses nothing.** Two empty cells
                        // share the offset their wall sits on, so a caret
                        // standing on one of them would read as a selection
                        // reaching across the seam — and the seam would take
                        // the lit ground down **every** line of a 折行 row, a
                        // grey ribbon beside cells that are not lit.
                        peek.is_none() && !bare && a <= to && next <= b
                    });
                let ground = match crossed {
                    true => ground.patch(on),
                    false => ground,
                };
                for cx in (x + w)..(x + w + seam).min(right) {
                    if let Some(cell) = buf.cell_mut((cx, y)) {
                        match stroke {
                            Some((glyph, rule)) => {
                                cell.set_symbol(glyph).set_style(ground.fg(rule))
                            }
                            None => cell.set_symbol(" ").set_style(ground),
                        };
                    }
                }
                // **The caret's cell, bracketed** (#407). The cell's whole
                // ground painted in the *selection's* rung would leave a
                // selection inside it no colour to be drawn in. The ladder has
                // no room for a third ground (HEAD 第 73 and SELECTION 第 63 are
                // 1.26:1 apart at the paper end), so the box stands off the
                // ground, in the seam the page already
                // keeps between columns: two thin rules in 金, the one colour
                // on the grid that is not a quantity of ink. A spreadsheet's
                // active cell — and it costs the selection nothing.
                if here {
                    // **A 金 ground, and the two rules stand on it.** The mark
                    // is one block, edges included —
                    // a tint that stopped short of its own rules read as
                    // three things side by side instead of one cell.
                    //
                    // Only while the whole cell is the unit: the moment you
                    // are typing in it this goes, because then the cell is
                    // not what is selected. **It is the whole of the
                    // difference** — the edges are the same two marks in
                    // either layer, so the ground is what says
                    // 「the cell is the unit, and there is no caret because
                    // there is nothing inside it to stand on」.
                    //
                    // **The faint wash, not the wash.** `==標記==` already
                    // sits on `wash()` (1.9:1 off the page); a cell on the
                    // same ground would be the same colour saying a different
                    // thing. 1.35:1 is a ground a reader feels rather than
                    // reads, and it is the one the callouts' faint half uses.
                    //
                    // **Laid down after the rules are**: the wash is a ground
                    // only and leaves their 金 alone, and the fill
                    // (`table_cell = "fill"`) is a 金 ground that has to
                    // re-ink them to keep them visible.
                    let unit = view.layer.the_cell_is_the_unit(editor.mode());
                    // **The seam keeps its own glyph and turns 金** — the #407
                    // rule, the same in CEL mode as in NOR (dashed and golden),
                    // not a plain line. Inside a cell this is an ordinary
                    // page drawn as a grid, and at the top layer it is the
                    // same grid — so the grid looks like the one it is either
                    // way. The two blocks below stand in only where
                    // the grid draws no rule of its own.
                    let mut wall = |bx: u16, glyph: &str| {
                        if let Some(cell) = buf.cell_mut((bx, y)) {
                            if stroke.is_none() {
                                cell.set_symbol(glyph);
                            }
                            cell.set_style(cell.style().fg(ink.gold()));
                        }
                    };
                    if x > 0 {
                        wall(x - 1, yumete_core::table::layer::EDGE_BEFORE);
                    }
                    if x + w < right {
                        wall(x + w, yumete_core::table::layer::EDGE_AFTER);
                    }
                    if unit {
                        tint_the_cell(
                            buf,
                            &ink,
                            config,
                            x.saturating_sub(1),
                            (x + w + 1).min(right),
                            y,
                        );
                    }
                }
                // A hidden column takes no gap either — a column of
                // nothing is not a column with a space beside it.
                x += w + seam;
            }
            // A row with fewer cells than the schema says leaves the rest blank
            // rather than drawing columns that are not there.
            for cx in x.min(right)..right {
                if let Some(cell) = buf.cell_mut((cx, y)) {
                    cell.set_symbol(" ").set_style(banded(line, page));
                }
            }
            if ragged && cells.len() < columns && k == 0 {
                put_text(
                    buf,
                    x.min(right),
                    y,
                    right,
                    &yumete_core::say!("table.missing-cell"),
                    quiet.patch(torn),
                );
            }
        }
        y += tall as u16;
        line += step;
    }
    // **Where the page is down the table**: the lines from the top row to the
    // last one drawn, out of the table's own lines — a thumb the length of
    // the rows on screen, none while every row is.
    if let Some(bar) = bar {
        let thumb = match rowless {
            true => None,
            false => crate::span_thumb(
                bar.height as usize,
                (
                    viewport.top.saturating_sub(top_row),
                    line.saturating_sub(top_row),
                ),
                bottom_row + 1 - top_row,
            ),
        };
        let buf = frame.buffer_mut();
        crate::paint_the_track(buf, bar, ink.scrollbar_track());
        crate::tint_the_thumb(buf, bar, thumb, ink.scrollbar());
    }
    caret
}

/// The panel down the right: every field of the row the cursor is in.
///
/// The grid can only show what fits across the window; this is where the rest
/// of a twenty-eight-column row goes, along with the fields that are worked
/// out rather than stored. It is a *reading* surface — nothing here is edited,
/// and nothing here scrolls out from under you as you move along the row.
pub fn draw_detail(frame: &mut Frame, editor: &Editor, config: &Config, side: Side, area: Rect) {
    let Some(detail) = editor.detail() else {
        return;
    };
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    let name = ground.fg(ink.quiet());
    let value = ground.fg(ink.text());
    let here = ground.fg(ink.gold()).add_modifier(Modifier::BOLD);
    // A component with no row of its own — for a 拆分表 that is a finding, not
    // a blank.
    let missing = ground.fg(ink.mark());

    frame.render_widget(Clear, area);
    // **兩堵牆與底色，和常駐面板同一支**，這樣一欄不管怎麼分，讀起來都是一欄
    // （#293）；有焦點時兩邊都是塗滿的金——見 `crate::sidebar_shell`。
    let whose = yumete_core::messages::say(yumete_core::sidebar::Info::Record.tag(), &[]);
    let shell = crate::sidebar_shell(frame, editor, ink, ground, side, area, &whose);
    let (right, area) = (shell.to, shell.area);
    let buf = frame.buffer_mut();
    // 兩邊都是「離窗口邊 2 格」：左邊那一堵牆在 `area.x`，右邊那一堵在對面，
    // 而牆與字之間留一格空氣。
    let left = (area.x + 2).max(shell.from + 1);
    // **標題由框畫，這裏只接自己那一句**（同文件樹接根目錄名）：那張表叫什麼。
    //
    // Warning: **用 `shell.head`，別自己調一個**，不然標題裏的行號底色不對。有焦點的時候那一行
    // 整條是金底，而自己調的那一個帶着 CHROME 的底色——寫上去就是金條上一塊
    // 別的顏色。框交出 `head` 正是為了這件事，文件樹那一支用的也是它。
    put_fit(
        buf,
        shell.head_at + 2,
        area.y,
        right,
        &detail.title,
        shell.head,
    );
    let mut y = area.y + 2;
    // The 部件 list first, because it is what the panel is *read for* — drawn
    // last, under twenty-eight mostly-blank fields, it would on any real
    // window not be drawn at all.
    if !detail.links.is_empty() {
        put_text(buf, left, y, right, &say!("detail.components"), name);
        y += 1;
        let mut x = left;
        for (c, line) in &detail.links {
            let label = match line {
                Some(n) => format!("{c} {}", n + 1),
                None => format!("{c} —"),
            };
            let w = yumete_cjk::str_width(&label) as u16 + 2;
            if x + w > right {
                x = left;
                y += 1;
                if y >= area.y + area.height {
                    return;
                }
            }
            put_text(
                buf,
                x,
                y,
                right,
                &label,
                if line.is_some() { value } else { missing },
            );
            x += w;
        }
        y += 2;
    }
    // **Scrolled to the field you are in.** Every column is listed, empty
    // ones included, so a 28-column row is longer than the panel — and the one
    // field that must never be off the bottom is the one the cursor is in.
    // Scrolled by the panel itself, from where the cursor is, rather than by a
    // key: a reading surface with a scrollbar is a surface with a mode.
    let room = (area.y + area.height).saturating_sub(y) as usize;
    let at = detail
        .rows
        .iter()
        .position(|(field, _)| *field == detail.here)
        .unwrap_or(0);
    // **The values line up past the longest name**, rather than at a fixed
    // ten cells: the names carry their column number (「12 pinyin」), and a
    // name longer than the guess would run straight into its own value.
    // Capped, so one long name does not push every value off the panel.
    let column = detail
        .rows
        .iter()
        .map(|(field, _)| yumete_cjk::str_width(field) as u16 + 1)
        .max()
        .unwrap_or(10)
        .clamp(10, 20);
    let indent = left + column;
    // **A value too long for the panel is wrapped, not cut** (#283). This
    // panel is the way to read a cell the grid folded, so a panel that folds
    // it again answers nothing. Wrapped by the editor's own line breaker, so
    // 禁則 holds here as it does on the page.
    let width = right.saturating_sub(indent) as usize;
    let drawn: Vec<Vec<String>> = detail
        .rows
        .iter()
        .map(|(_, text)| match (text, width) {
            (Some(_), 0) => Vec::new(),
            // Broken where the writer broke it, with the same `␊` the grid
            // draws, and each written line wrapped on its own — one function
            // for both, so the panel and the cell cannot show a value two ways.
            (Some(text), _) => cell_lines(text, width, true),
            (None, _) => vec![yumete_core::say!("table.missing-cell")],
        })
        .collect();
    // Far enough up that the *last* row of the field the cursor is in is still
    // on the panel — the fields above it are as many as the rest of the room
    // holds, counted in drawn rows rather than in fields.
    // A field takes at least its own row, even when there is no room beside
    // the name to draw a value in.
    let height = |i: usize| {
        drawn
            .get(i)
            .map_or(1, |rows: &Vec<String>| rows.len().max(1))
    };
    let mut first = at;
    let mut used = height(at);
    while first > 0 && used + height(first - 1) <= room {
        first -= 1;
        used += height(first);
    }
    // **鍵進來了就換成鍵說了算**。跟着光標那一套的理由沒錯——「a reading
    // surface with a scrollbar is a surface with a mode」——可那是**鍵在正文裏**
    // 的時候：那時光標一走，這一格自己跟上。
    //
    // Warning: **鍵一進來，光標就不動了**，只跟着光標的話這一格當場凍住，而底邊
    // 提示行還寫着 `j k J K g G 上下`——一扇拿走了鍵卻不認那幾個鍵的面板。
    // 「拿走鍵的那一半有義務」。
    if editor.panel_focus() == Some(side) {
        // Warning: **最多翻到「最後一屏」**，不必翻的時候不翻。夾在 `rows.len()-1`
        // 上的話，`j` 一路按得到只剩最後一格，下面全是空的——那不是翻頁，那是
        // 把東西推出去。
        // 從最後一格往回數，數到這一屏裝不下為止——那就是翻得到的最遠一格。
        let mut fits = 0usize;
        let mut used = 0usize;
        for i in (0..detail.rows.len()).rev() {
            used += height(i);
            if used > room && fits > 0 {
                break;
            }
            fits += 1;
        }
        let last = detail.rows.len().saturating_sub(fits);
        first = editor.panel_scroll().min(last);
    }
    // 讀到第幾行 / 共幾行，寫在底邊——翻得動了纔配有這個數。
    let mut seen = 0usize;
    let mut upto = first;
    while upto < detail.rows.len() && seen + height(upto) <= room {
        seen += height(upto);
        upto += 1;
    }
    crate::count_on_the_floor(frame, &shell, upto.max(first + 1), detail.rows.len());
    let buf = frame.buffer_mut();
    for (i, (field, text)) in detail.rows.iter().enumerate().skip(first) {
        if y >= area.y + area.height {
            return;
        }
        let style = if *field == detail.here { here } else { name };
        put_fit(buf, left, y, right, field, style);
        // **A field the row does not have**, said in 朱 and in words: a blank
        // here would mean either 「this cell is empty」 or 「this row is short
        // by twenty-four columns」, and telling those apart is most of what
        // this panel is for.
        let style = match (text.is_some(), *field == detail.here) {
            (false, _) => missing,
            (true, true) => here,
            (true, false) => value,
        };
        if indent < right {
            for line in &drawn[i] {
                if y >= area.y + area.height {
                    return;
                }
                put_text(buf, indent, y, right, line, style);
                y += 1;
            }
        } else {
            y += 1;
        }
    }
}

/// **The run of `line` to draw when the caret has been carried past `room`**,
/// where the caret then stands, and whether a head was left behind.
///
/// A column is only as wide as the page can give it, and a cell can be longer.
/// Drawn always from its first character, the tail — which is where the typing
/// is — falls off the right edge and the caret with it: it would stop at the
/// column's last cell and stay there however much more was typed, so neither
/// the characters nor the cursor would move. So the cell scrolls
/// inside itself, which is what a spreadsheet's active cell does — and what
/// this editor's own query boxes already do ([`crate::window_on`]).
///
/// A cell is reserved at each end: [`HEAD_MARK`] in front, and the room
/// [`FOLD_MARK`] needs behind, so the caret is never standing on a mark.
///
/// Warning: **Both marks earn their column** — see [`HEAD_MARK`] for what `>`
/// alone cannot say.
/// **Where the caret stands inside a cell** — which of the cell's drawn lines
/// it is on, and how far into that line, in the cell's own characters.
///
/// One answer, because two things need it and they have to agree: the page
/// scrolls the caret's own cell by it ([`window_at`]), and [`char_at`] has to
/// take the same amount back off a click. A hit test that has not heard of the
/// scroll lands a click in a long cell the caret has scrolled on a character
/// that is off the left edge (`the_caret_reads_back` pins this).
///
/// Warning: **Clamped into the cell**. The caret's file offset is not
/// always inside the cell the row says it is in: `x` selects the whole line
/// and leaves the head on the row's last `|`, which is past the last cell's
/// content. Counting from the cell's start then gives a step beyond its text,
/// and `window_at` would read that as 「the caret has been carried past the
/// column」 and scroll the cell — `dog` drawn as `<g` for a row nobody is
/// typing in.
/// 全窗 is a view of the content, so a caret anywhere else is drawn at the
/// nearest place in the content.
///
/// Warning: **`to` is inside only while appending.**
/// It is the content's *exclusive* end, so in Normal a caret resting there is
/// one past the last character — `x` in a `.csv` would draw the cursor on the
/// padding after the last cell's `1` instead of on the `1`. In Insert it is
/// the place appending happens and must be drawn.
fn caret_step_in(editor: &Editor, line: usize, cell: usize, parts: &[String]) -> (usize, usize) {
    // **The value's span, because `parts` are the value's lines**.
    // `cell_shown` takes a quoted field's two `"` off the page, so counting the
    // caret from the source start put it one character further along than it
    // stands — and a field with a line break in it is always a quoted one, so
    // every cell with two lines in it drew its caret in the wrong place.
    let (from, to) = editor
        .cell_span(line, cell)
        .map(|(a, b)| editor.value_span(a, b))
        .unwrap_or((usize::MAX, usize::MAX));
    let at = editor.cursor();
    let appending = editor.mode() == yumete_core::input::Mode::Insert;
    let content = match appending || to == from {
        true => from..=to,
        false => from..=to.saturating_sub(1).max(from),
    };
    let into = match content.contains(&at) {
        true => at - from,
        false => to.saturating_sub(1).max(from) - from,
    };
    caret_in(parts, into)
}

/// **How far the caret's own cell has scrolled off its own front**, in cells.
///
/// Zero everywhere else: a cell nobody is typing in keeps its head, which is
/// what a reader recognises the row by.
fn slid_by(
    editor: &Editor,
    line: usize,
    cell: usize,
    on: usize,
    parts: &[String],
    room: usize,
) -> usize {
    if editor.cell_position() != Some((line, cell)) {
        return 0;
    }
    let (k, step) = caret_step_in(editor, line, cell, parts);
    if k != on {
        return 0;
    }
    let whole = parts.get(k).map(String::as_str).unwrap_or("");
    let (_, moved, _) = window_at(whole, step, room);
    step.saturating_sub(moved)
}

fn window_at(line: &str, caret: usize, room: usize) -> (String, usize, bool) {
    let head = yumete_cjk::str_width(yumete_core::mdtable::HEAD_MARK);
    let fold = yumete_cjk::str_width(yumete_core::mdtable::FOLD_MARK);
    // **A cell that fits is never scrolled**. The two tests
    // below are about the caret, and both say yes for a caret on the last
    // character of a cell exactly as wide as its column — so `reads` in a
    // five-wide column scrolled to `<ads` the moment the caret stood on its
    // `s`, with no tail to fold and nothing gained. Ask the cell first.
    if yumete_cjk::str_width(line) <= room {
        return (line.to_string(), caret, false);
    }
    // **The caret's own glyph is one column or two.** `caret` is where it
    // *starts*, so a 漢字 reaches `caret + 1`; measured against `caret` alone,
    // a wide glyph sitting in the last column before the mark's reserved one
    // would count as 「still inside」 and the caret would be drawn **on** the
    // `>` — which this function's own promise says can never happen. ASCII
    // alone never shows it; a 漢字 column does.
    let caret_end = caret
        + yumete_cjk::graphemes(line)
            .scan(0usize, |at, g| {
                let was = *at;
                *at += yumete_cjk::grapheme_width(g).max(1);
                Some((was, yumete_cjk::grapheme_width(g).max(1)))
            })
            .find(|&(at, _)| at == caret)
            .map(|(_, w)| w)
            .unwrap_or(1)
            .saturating_sub(1);
    // Nothing to do while the caret is still inside the room — and nothing
    // that *can* be done once the two marks would leave it no cell to stand in.
    if caret_end + fold < room || room <= head + fold {
        return (line.to_string(), caret, false);
    }
    let want = caret_end + head + fold + 1 - room;
    let (mut dropped, mut from) = (0usize, 0usize);
    for g in yumete_cjk::graphemes(line) {
        if dropped >= want {
            break;
        }
        // **A wide glyph goes whole or not at all**: half a 漢字 is not a cell
        // the terminal can draw, and charging one for two walks every column
        // after it out of line.
        dropped += yumete_cjk::grapheme_width(g).max(1);
        from += g.len();
    }
    (
        format!("{}{}", yumete_core::mdtable::HEAD_MARK, &line[from..]),
        caret + head - dropped,
        true,
    )
}

/// Which line of a wrapped cell the caret is on, and how far into it.
///
/// `into` counts the cell's own characters. A cell drawn on one line answers
/// `(0, …)`, which is what every un-wrapped grid asks for.
fn caret_in(parts: &[String], into: usize) -> (usize, usize) {
    let mut seen = 0;
    for (k, part) in parts.iter().enumerate() {
        let held = part.chars().count();
        if into < seen + held || k + 1 == parts.len() {
            let text: String = part.chars().take(into.saturating_sub(seen)).collect();
            return (k, yumete_cjk::str_width(&text));
        }
        seen += held;
    }
    (0, 0)
}

/// **The cell under the cursor at the top layer**, `from..upto` on row `y`,
/// edges included: what says the whole cell is the unit. One look for every
/// grid, the text's tables and the settings panel's, so a change here changes
/// both.
///
/// `[editor] table_cell` picks it. `"wash"`: the faint wash, a ground only,
/// so the 金 the caller gave the two rules stays theirs. `"fill"`: a 金
/// ground, and every glyph on it — the text and the rules — in the ink that
/// reads on 金 ([`crate::theme::Palette::on_gold`]); 金 rules on a 金 ground
/// would be no rules at all. Called after the rules are drawn, so the fill
/// has the last word on them.
pub(crate) fn tint_the_cell(
    buf: &mut ratatui::buffer::Buffer,
    ink: &crate::theme::Palette,
    config: &Config,
    from: u16,
    upto: u16,
    y: u16,
) {
    let style = match config.editor.table_cell.trim() == "fill" {
        true => ratatui::style::Style::default()
            .bg(ink.gold())
            .fg(ink.on_gold()),
        false => ratatui::style::Style::default().bg(ink.faint_wash()),
    };
    for cx in from..upto {
        if let Some(cell) = buf.cell_mut((cx, y)) {
            cell.set_style(cell.style().patch(style));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{share_spare, tint_the_cell, GAP, MAX_COLUMN};
    use yumete_config::Config;

    const THEMES: &[&str] = &[
        "ink",
        "bw",
        "morandi",
        "one-dark",
        "github",
        "monokai",
        "dracula",
        "tokyo-night",
        "catppuccin",
        "gruvbox",
    ];

    /// **The current cell, either way it is marked**: `"wash"` grounds the
    /// cell and leaves the rules their 金; `"fill"` grounds it in 金 and
    /// re-inks the text and the rules so both read on it, in every theme and
    /// both moods.
    #[test]
    fn the_current_cell_is_washed_or_filled_and_stays_readable() {
        use ratatui::buffer::Buffer;
        use ratatui::layout::Rect;
        use ratatui::style::Style;
        for theme in THEMES {
            for dark in [true, false] {
                let mut config = Config {
                    theme: yumete_config::ThemeConfig::named(theme).expect(theme),
                    ..Config::default()
                };
                let ink = crate::theme::Palette::in_mood(&config, dark);
                // `┆甲乙┆`: two rules in 金 around the cell's text.
                let drawn = || {
                    let mut buf = Buffer::empty(Rect::new(0, 0, 8, 1));
                    buf.set_string(0, 0, "┆", Style::default().fg(ink.gold()));
                    buf.set_string(1, 0, "甲乙", Style::default().fg(ink.text()));
                    buf.set_string(5, 0, "┆", Style::default().fg(ink.gold()));
                    buf
                };
                let mut washed = drawn();
                tint_the_cell(&mut washed, &ink, &config, 0, 6, 0);
                for x in 0..6 {
                    assert_eq!(
                        washed[(x, 0)].bg,
                        ink.faint_wash(),
                        "{theme} {dark}: washed at {x}"
                    );
                }
                assert_eq!(
                    (washed[(0, 0)].fg, washed[(5, 0)].fg),
                    (ink.gold(), ink.gold()),
                    "{theme} {dark}: rules keep 金"
                );
                assert_eq!(washed[(1, 0)].fg, ink.text());

                config.editor.table_cell = "fill".to_string();
                let mut filled = drawn();
                tint_the_cell(&mut filled, &ink, &config, 0, 6, 0);
                for x in 0..6 {
                    let cell = &filled[(x, 0)];
                    assert_eq!(
                        (cell.bg, cell.fg),
                        (ink.gold(), ink.on_gold()),
                        "{theme} {dark}: filled at {x}"
                    );
                }
                assert_eq!(
                    filled[(6, 0)].bg,
                    Buffer::empty(Rect::new(0, 0, 1, 1))[(0, 0)].bg,
                    "past the cell"
                );
                let apart = crate::theme::contrast(ink.on_gold(), ink.gold());
                // 3:1, WCAG's floor for large text and marks: the light
                // catppuccin and gruvbox put 金 in the middle of the ladder,
                // where neither end of it reaches 4.5.
                assert!(
                    apart >= 3.0,
                    "{theme} {dark}: text on the 金 fill is {apart:.2}:1"
                );
            }
        }
    }

    /// What a row of columns takes on the window, walls included.
    fn used(widths: &[usize]) -> usize {
        widths.iter().filter(|&&w| w > 0).map(|w| w + GAP).sum()
    }

    #[test]
    fn spare_width_goes_to_the_cut_columns_and_none_past_its_widest_cell() {
        let capped = [3, MAX_COLUMN, MAX_COLUMN, 4];
        let natural = [3, 70, 45, 4];
        // Room for all of it: every column at its natural width, no wider.
        assert_eq!(share_spare(&capped, &natural, 200), natural.to_vec());
        // Room for some: the one needing less is given all it needs, the
        // other takes what is left, and the window is filled exactly.
        let shared = share_spare(&capped, &natural, 102);
        assert_eq!(shared, vec![3, 46, 45, 4]);
        assert_eq!(used(&shared), 102);
        // Two cut columns both needing more than an even share split it.
        let even = share_spare(&capped, &natural, 85);
        assert_eq!(even, vec![3, 37, 37, 4]);
        assert!(even.iter().zip(natural).all(|(&w, n)| w <= n));
    }

    #[test]
    fn a_window_the_capped_table_fills_or_overflows_changes_nothing() {
        let capped = [3, MAX_COLUMN, MAX_COLUMN, 4];
        let natural = [3, 70, 45, 4];
        for room in [20, 60, used(&capped)] {
            assert_eq!(
                share_spare(&capped, &natural, room),
                capped.to_vec(),
                "room {room}"
            );
        }
    }

    #[test]
    fn hidden_and_whole_columns_are_given_nothing() {
        // A hidden column is drawn at no width and takes no wall; a column
        // already at its widest cell has nothing to be given.
        let capped = [0, 10, MAX_COLUMN];
        let natural = [0, 10, 40];
        assert_eq!(share_spare(&capped, &natural, 200), vec![0, 10, 40]);
    }
}
