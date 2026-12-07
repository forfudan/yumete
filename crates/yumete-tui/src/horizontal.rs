use super::*;

/// **The width a horizontal row folds at, and how much a page holds**, with
/// `:view-pages-horizontal` in it: one page's width, wrapping
/// even with wrap off, and every page's rows for `C-f`/`C-d`.
pub(crate) fn settle_the_pages(editor: &mut Editor, config: &Config, page: Rect) {
    let lines = editor.gutter_lines();
    let strips = horizontal_pages(editor, config, page);
    let first = strips.first().copied().unwrap_or(page);
    let gutter = gutter_in(
        first.width as usize,
        lines,
        numbers(editor, config),
        editor.has_a_problem_lane(),
    );
    // The two columns of a side-by-side diff are one page: one list of rows.
    let chain = match editor.diff_in_view() {
        true => 1,
        false => strips.len(),
    };
    editor.set_pages_on_screen(chain);
    editor.set_wrap_width((first.width as usize).saturating_sub(gutter));
    editor.set_page(first.height as usize * chain, first.width.max(1) as usize);
    // The columns `zl` `zL` `ze` count, known before the keys as the wrap is.
    editor.note_side_width((first.width as usize).saturating_sub(gutter).max(1), gutter);
}

/// Where [`draw_indent_guides`] draws: the text area, the gutter beside it,
/// the columns scrolled off the left, and the cursor's line for its block.
struct Guides {
    area: Rect,
    gutter: usize,
    left: usize,
    cursor_line: Option<usize>,
}

/// The columns of a line's leading blanks, tabs to their stops; `None` for a
/// line with nothing else on it.
fn leading_columns(rope: &yumete_core::Rope, line: usize, tab: usize) -> Option<usize> {
    let mut columns = 0;
    for c in rope.line(line).chars() {
        match c {
            ' ' => columns += 1,
            '\t' => columns += tab - columns % tab,
            '\n' | '\r' => return None,
            _ => return Some(columns),
        }
    }
    None
}

/// **helix's indent guides** (`[editor] indent_guides`): a rule
/// at each level of a code line's leading blanks, `skip_levels` outer ones
/// left out, as helix's `draw_indent_guides` places them: a line indented
/// two levels has rules at columns 0 and one level. A blank line takes the
/// line above's, as helix's does. Only into blank cells.
///
/// **The cursor's block a rung darker** (`indent_guides_scope`, LazyVim's
/// snacks.indent and mini.indentscope): the rule just inside the cursor
/// line's indent, on the lines around it indented at least as far, blank
/// lines included. Read off the rows on screen only.
fn draw_indent_guides(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    rope: &yumete_core::Rope,
    rows: &[(usize, usize)],
    at: Guides,
    ink: crate::theme::Palette,
) {
    let tab = editor.tab_stop().max(1);
    let width = editor.indent_width().max(1);
    let skip = config.editor.indent_guides_skip_levels;
    let glyph = match yumete_cjk::str_width(&config.editor.indent_guides_character) {
        1 => config.editor.indent_guides_character.as_str(),
        _ => "│",
    };
    // A blank line at the top takes the indent of the line above the page.
    let above = |line: usize| {
        (line.saturating_sub(200)..line)
            .rev()
            .find_map(|l| leading_columns(rope, l, tab))
    };
    let mut carried = rows
        .first()
        .map_or(0, |&(_, line)| above(line).unwrap_or(0));
    let mut levels: Vec<(usize, usize, usize)> = Vec::with_capacity(rows.len());
    for &(y, line) in rows {
        if let Some(columns) = leading_columns(rope, line, tab) {
            carried = columns;
        }
        levels.push((y, line, carried));
    }
    // The cursor's block: its line's indent (a blank line's, the nearer of
    // the lines round it), and the lines on screen it runs over.
    let scope = at
        .cursor_line
        .filter(|_| config.editor.indent_guides_scope)
        .and_then(|cursor| {
            let deep = leading_columns(rope, cursor, tab).or_else(|| {
                let below = (cursor + 1..rope.len_lines().min(cursor + 200))
                    .find_map(|l| leading_columns(rope, l, tab));
                above(cursor).max(below)
            })?;
            let column = deep.checked_sub(width)? / width * width;
            let inside = |line: usize| leading_columns(rope, line, tab).is_none_or(|c| c >= deep);
            let first = levels.first()?.1;
            let last = levels.last()?.1;
            let from = (first..=cursor)
                .rev()
                .take_while(|&l| inside(l))
                .last()
                .unwrap_or(cursor);
            let to = (cursor..=last)
                .take_while(|&l| inside(l))
                .last()
                .unwrap_or(cursor);
            Some((column, from, to))
        });
    let plain = Style::default().fg(ink.rule());
    let dark = Style::default().fg(ink.furniture());
    // A guide stands in the leading blanks, so a whitespace mark there is
    // one of those blanks and the guide takes its cell, in the same ink.
    let blanks = BlankMarks::of(config, false, Vec::new());
    let marks: Vec<String> = match blanks.show {
        yumete_core::whitespace::Show::Off => Vec::new(),
        _ => vec![blanks.space.to_string(), blanks.tab.to_string()],
    };
    let buf = frame.buffer_mut();
    for (y, line, columns) in levels {
        let y = at.area.y + y as u16;
        for level in skip..columns / width {
            let column = level * width;
            if column < at.left {
                continue;
            }
            let x = at.area.x as usize + at.gutter + column - at.left;
            if x >= (at.area.x + at.area.width) as usize {
                break;
            }
            let Some(cell) = buf.cell_mut((x as u16, y)) else {
                continue;
            };
            if !cell.symbol().trim().is_empty() && !marks.iter().any(|m| m == cell.symbol()) {
                continue;
            }
            let style = match scope {
                Some((c, from, to)) if c == column && (from..=to).contains(&line) => dark,
                _ => plain,
            };
            cell.set_symbol(glyph);
            cell.fg = style.fg.unwrap_or(cell.fg);
        }
    }
}

/// **The narrowest a page of `:view-pages-horizontal` may be**, in cells of
/// text past its gutter: below 30 cells each it falls back to one column.
/// Thirty cells is fifteen 漢字.
const PAGE_LEAST: usize = 30;

/// **Blank cells before each page after the first**: two, as the vertical
/// pages have. The page's own gutter divides it from the
/// page before; without air a two-digit number would touch the last
/// character of the left page (「…霜金10第10段」).
pub(crate) const PAGE_GAP: u16 = 2;

/// **What stands in the column right of a page**: a row that fills the page
/// puts its `␊`, and the caret resting after it, there rather than on the
/// row's last character or on a row of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PastThePage {
    /// The window's edge: nothing of the page's goes past it.
    Nothing,
    /// The air before the next page of a spread.
    Gap,
    /// The scrollbar's column, which takes the tint of the margin it ends.
    Bar,
}

/// **The pages a horizontal pane is cut into**, left to right.
///
/// As many as `:view-pages-horizontal` asks for while each still holds
/// [`PAGE_LEAST`] cells of text; fewer when the window is too narrow, as the
/// vertical pages fall back to fewer bands when a band cannot hold a 縱. The
/// last page takes the cells the division leaves over.
pub(crate) fn horizontal_pages(editor: &Editor, config: &Config, rect: Rect) -> Vec<Rect> {
    if editor.diff_in_view() {
        return diff_columns(editor, config, rect);
    }
    let lines = editor.current_buffer().line_count();
    let mut n = editor.pages_horizontal().max(1);
    let wide = |n: usize| rect.width.saturating_sub(PAGE_GAP * (n as u16 - 1)) / n as u16;
    while n > 1 {
        let w = wide(n) as usize;
        let gutter = gutter_in(
            w,
            lines,
            numbers(editor, config),
            editor.has_a_problem_lane(),
        );
        if w.saturating_sub(gutter) >= PAGE_LEAST {
            break;
        }
        n -= 1;
    }
    let w = wide(n);
    let strips = (0..n)
        .map(|k| {
            let x = rect.x + k as u16 * (w + PAGE_GAP);
            let width = match k + 1 == n {
                true => rect.x + rect.width - x,
                false => w,
            };
            Rect::new(x, rect.y, width, rect.height)
        })
        .collect();
    centre_the_pages(editor, config, rect, strips)
}

/// **A page written to a measure stands in the middle of its window**
/// (`:view-centre`, on by default): the spare width is split into two
/// margins, the odd cell going to the right one.
///
/// What is centred is the block a page is drawn as, **its gutter with it** —
/// VS Code's centred layout and zen-mode.nvim both centre the editor with
/// its line numbers, and numbers standing off at the window's edge, a margin
/// away from the lines they count, would not read as those lines' numbers.
/// Pages side by side are one spread and are centred as one: each page as
/// narrow as its gutter and the measure, [`PAGE_GAP`] between them, as in a
/// book held open; centring each in a share of the window would part them by
/// a margin and make two windows of one text.
///
/// Only the left edge moves. The last page keeps the window's right edge, so
/// what may run past the measure — a `|` table's row, which never folds —
/// keeps the room to the window's edge, and the right margin is the page's
/// own tint past the measure. The left margin is painted to match by whoever
/// draws the pages ([`left_margin`]).
///
/// Nothing moves without a measure, with the rows not folding (`:view-wrap`
/// off on a single page), or when the window has no spare width; this runs
/// for every caller of [`horizontal_pages`], so the page drawn, the caret,
/// a click and the rows `j` walks are worked out from the same rectangles.
fn centre_the_pages(editor: &Editor, config: &Config, rect: Rect, strips: Vec<Rect>) -> Vec<Rect> {
    let folds = editor.soft_wrap() || strips.len() > 1;
    let (Some(_), true, true, Some(first)) =
        (editor.measure(), editor.centre(), folds, strips.first())
    else {
        return strips;
    };
    let lines = editor.current_buffer().line_count();
    let gutter = |w: u16| {
        gutter_in(
            w as usize,
            lines,
            numbers(editor, config),
            editor.has_a_problem_lane(),
        )
    };
    let text = editor.wrap_for((first.width as usize).saturating_sub(gutter(first.width)));
    let widths: Vec<u16> = strips
        .iter()
        .map(|s| {
            s.width
                .min(u16::try_from(gutter(s.width) + text).unwrap_or(u16::MAX))
        })
        .collect();
    let used = widths.iter().sum::<u16>() + PAGE_GAP * (strips.len() as u16 - 1);
    let mut x = rect.x + centred_margin(rect.width, used);
    let last = strips.len() - 1;
    widths
        .iter()
        .enumerate()
        .map(|(k, &w)| {
            let width = match k == last {
                true => rect.x + rect.width - x,
                false => w,
            };
            let page = Rect::new(x, rect.y, width, rect.height);
            x += w + PAGE_GAP;
            page
        })
        .collect()
}

/// **The two columns of a side-by-side diff** (#518), under the row their
/// titles stand in: each as wide as its gutter and the measure, or half the
/// window when that is narrower, both the same width so a line the two texts
/// share folds the same way on both; centred as one spread, as pages are.
/// Never one column, however narrow the window.
fn diff_columns(editor: &Editor, config: &Config, rect: Rect) -> Vec<Rect> {
    let rect = diff_body(rect);
    let lines = editor.gutter_lines();
    let half = rect.width.saturating_sub(PAGE_GAP) / 2;
    let gutter = gutter_in(
        half as usize,
        lines,
        numbers(editor, config),
        editor.has_a_problem_lane(),
    );
    let text = editor.wrap_for((half as usize).saturating_sub(gutter));
    let width = half
        .min(u16::try_from(gutter + text).unwrap_or(u16::MAX))
        .max(1);
    let used = 2 * width + PAGE_GAP;
    let x = rect.x
        + match editor.centre() {
            true => centred_margin(rect.width, used),
            false => 0,
        };
    // A window too narrow for two columns and the gap keeps both inside it,
    // the right one with whatever is left, even nothing.
    let end = rect.x + rect.width;
    let right = (x + width + PAGE_GAP).min(end);
    let width = width.min(end.saturating_sub(x));
    vec![
        Rect::new(x, rect.y, width, rect.height),
        // The right column keeps the window's right edge, as the last page
        // of a spread does: the cells past its measure are its own page, not
        // a strip of margin tint between the text and the scrollbar. Both
        // fold at the left column's width (`settle_the_pages`).
        Rect::new(right, rect.y, end.saturating_sub(right), rect.height),
    ]
}

/// A side-by-side diff's window less the row its titles stand in.
fn diff_body(rect: Rect) -> Rect {
    match rect.height > 1 {
        true => Rect {
            y: rect.y + 1,
            height: rect.height - 1,
            ..rect
        },
        false => rect,
    }
}

/// **The left margin of a block `used` cells wide centred in `room`**: half
/// the spare width, rounded down, so an odd cell goes to the right margin;
/// none when the block does not fit.
pub(crate) fn centred_margin(room: u16, used: u16) -> u16 {
    room.saturating_sub(used) / 2
}

/// **The cells left of the first page** that [`centre_the_pages`] opened,
/// as a rectangle `rect`'s height; zero wide when nothing is centred.
pub(crate) fn left_margin(rect: Rect, strips: &[Rect]) -> Rect {
    let to = strips.first().map_or(rect.x, |s| s.x);
    Rect::new(rect.x, rect.y, to.saturating_sub(rect.x), rect.height)
}

/// Whether `row` has any reading over it — which costs it a screen row.
fn row_has_reading(editor: &Editor, rope: &yumete_core::Rope, row: &wrap::Row) -> bool {
    use yumete_cjk::Margin;
    // **None in a side-by-side diff, and none on a filler row**: a row above a
    // row is drawn by the renderer alone, and one column having it and the
    // other not would put the two out of line (#518).
    if row.filler || editor.diff_in_view() {
        return false;
    }
    // A table drawn among the prose (#275) takes one row above its first line
    // for its 列號標尺 — the same mechanism, and the reason this function is
    // the one that answers: the page already knows how to give a row two.
    // **Not the margin.** The ruler is the table's own top edge, so no
    // `:view-margin` answer takes it away.
    if row.starts_line() && !editor.table_ruler_on_line(row.line).is_empty() {
        return true;
    }
    // Across the page the margin lane is **the row above** — which is what a
    // reading and 平仄 (#247) are drawn in — so `:view-margin` decides which
    // rows buy it, the same four ways it decides which 縱 do down the page.
    match editor.margin() {
        Margin::Never => false,
        // A row of air above every row: what `:view-dense off` means across
        // the page, and the only thing it means here.
        Margin::Always => editor.layout() == WritingLayout::Horizontal,
        // This row, if **it** carries something. A reading is drawn over the
        // row its base begins on, so that is the row that asks.
        Margin::Dense => {
            !readings_in_row(editor, rope, row).is_empty()
                || !meter_in_row(editor, rope, row).is_empty()
        }
        // Every row of the line, if **any** of it carries something — a
        // wrapped paragraph keeps one line spacing all the way down.
        Margin::Loose => {
            !editor.readings_on_line(row.line).is_empty()
                || (editor.meter_drawn() && !editor.meter_on_line(row.line).is_empty())
        }
    }
}

/// The readings **drawn over** `row` — the groups whose base begins on it.
///
/// The one predicate both halves ask. A ruby group is drawn over the row its
/// base *starts* on, so that is what buys the row as well: asking whether the
/// line has any readings at all made a group on the second half of a wrapped
/// paragraph claim the first half's row, which cost that half its 平仄 — and a
/// group the wrap cut in half claimed a row on the tail that nothing would
/// ever be drawn in.
fn readings_in_row(
    editor: &Editor,
    rope: &yumete_core::Rope,
    row: &wrap::Row,
) -> Vec<yumete_core::ruby::Ruby> {
    let start = row.start - rope.line_to_char(row.line);
    let end = start + (row.end - row.start);
    editor
        .readings_on_line(row.line)
        .into_iter()
        .filter(|g| g.base.0 >= start && g.base.0 < end)
        .collect()
}

/// The 平仄 marks that fall on `row`, as columns within the *line*.
///
/// Asked twice — once to buy the row and once to draw in it — and both have to
/// give the same answer or a page of poetry would gain and lose a row as it
/// scrolls. The editor caches the line's marks, so asking twice is a lookup.
fn meter_in_row(
    editor: &Editor,
    rope: &yumete_core::Rope,
    row: &wrap::Row,
) -> Vec<yumete_core::meter::Mark> {
    if !editor.meter_drawn() {
        return Vec::new();
    }
    let start = row.start - rope.line_to_char(row.line);
    let end = start + (row.end - row.start);
    editor
        .meter_on_line(row.line)
        .into_iter()
        .filter(|m| m.column >= start && m.column < end)
        .collect()
}

/// **Where each display formula drawn in place is on this page**: the
/// blocks [`Editor::maths_in_place`] names among the lines `on_screen` shows,
/// each with the screen row its first row is on and how many screen rows it
/// takes in all — counted the way `on_screen` counts them, a reading's row
/// and all, so a block the page cuts at its top keeps the picture's size and
/// shows its lower part.
fn maths_spots(
    editor: &Editor,
    rope: &yumete_core::Rope,
    measure: wrap::Measure,
    on_screen: &[(usize, wrap::Row)],
) -> Vec<crate::maths::Spot> {
    let (Some((_, top)), Some((_, bottom))) = (on_screen.first(), on_screen.last()) else {
        return Vec::new();
    };
    editor
        .maths_in_place(top.line, bottom.line)
        .into_iter()
        .filter_map(|block| {
            let most: usize = (block.first..=block.last)
                .map(|l| wrap::row_count_in_line(rope, l, measure))
                .sum();
            let head = WrapAnchor {
                line: block.first,
                index_in_line: 0,
            };
            let mut below_first = Vec::new();
            let mut y = 0usize;
            for (n, row) in wrap::rows_from(rope, head, measure, most)
                .into_iter()
                .enumerate()
            {
                if row.line > block.last {
                    break;
                }
                if n > 0 {
                    y += usize::from(row_has_reading(editor, rope, &row));
                }
                below_first.push(((row.line, row.index_in_line), y));
                y += 1;
            }
            let (at, below) = on_screen.iter().find_map(|(at, row)| {
                below_first
                    .iter()
                    .find(|(here, _)| *here == (row.line, row.index_in_line))
                    .map(|(_, below)| (*at, *below))
            })?;
            Some(crate::maths::Spot {
                maths: block.maths,
                top: at as i32 - below as i32,
                rows: y.min(u16::MAX as usize) as u16,
            })
        })
        .collect()
}

/// The rows a page of `height` screen rows holds, and where each is drawn.
///
/// **One walk, asked by three** — the drawing, the mouse, and the scroll —
/// because a row with a reading over it takes two screen rows and the three
/// would otherwise disagree about which row a given line of the terminal is.
pub(crate) fn rows_on_screen(
    editor: &Editor,
    rope: &yumete_core::Rope,
    measure: wrap::Measure,
    top: wrap::Anchor,
    height: usize,
) -> Vec<(usize, wrap::Row)> {
    let mut out = Vec::with_capacity(height);
    let mut y = 0usize;
    for row in wrap::rows_from(rope, top, measure, height) {
        // The reading sits *above* its base, so the row it belongs to moves
        // down one — and a row whose reading would be the last thing on the
        // page is not drawn at all, rather than drawn without it.
        y += usize::from(row_has_reading(editor, rope, &row));
        if y >= height {
            break;
        }
        out.push((y, row));
        y += 1;
    }
    out
}

/// One row as it is **drawn**: the characters on it, which of them reach the
/// page at all, and the text standing between them that the file has no bytes
/// for.
///
/// Three answers to one question — which cell does each thing go in — so they
/// travel together. Anything placed by column rather than by character (a
/// reading, a rule, a highlight) needs all three or it lands somewhere else.
#[derive(Clone, Copy)]
struct Drawn<'a> {
    chars: &'a [char],
    shown: &'a [bool],
    flat: &'a [(usize, String)],
}

/// Where each of a row's characters is drawn, in cells from the left edge of
/// the page — the gutter and the paragraph's indent included — with one more
/// entry past the end for where the row stops.
///
/// **The one answer to「which cell is this character in」**, for everything
/// placed above a row rather than on it: a reading over its own 字, a column
/// number over its own column. The markup that came off the page and the drawn
/// text that was never in the file have both moved every character after them.
fn drawn_columns(drawn: Drawn, lead: usize) -> Vec<usize> {
    let Drawn { chars, shown, flat } = drawn;
    let mut column = Vec::with_capacity(chars.len() + 1);
    let mut at = lead;
    let drawn_before = |i: usize| -> usize {
        flat.iter()
            .filter(|&&(g, _)| g == i)
            .map(|(_, text)| yumete_cjk::str_width(text))
            .sum()
    };
    // Warning: **字簇的格數記在它第一個 `char` 上**（#422）：這張表是按 `char` 索引的
    // ——注音畫在它自己那個字的頭上、列號畫在它自己那一欄的頭上——而「幾格」只有
    // 整個字簇答得出來。逐字加的話，一行上有一個 `Warning: `，它後面每一個注音都往左錯
    // 一格。
    let cells = yumete_cjk::cells_per_char(chars);
    for i in 0..chars.len() {
        at += drawn_before(i);
        column.push(at);
        if shown[i] {
            at += cells[i];
        }
    }
    at += drawn_before(chars.len());
    column.push(at);
    column
}

/// The 列號標尺 along a drawn table's top edge (#275), as the line above its
/// first row.
///
/// 「畫，貼在表格上緣」 — one ruler per table, numbering that table's own
/// columns, because every numeric key in a grid (`t3/`, `t20,20g`, `t1s`) asks
/// the reader to count columns and on a 拆分表 that is counting to seventeen by
/// eye. Right-aligned in each column and a rung quieter than the writing, the
/// same way the pane draws it.
/// 一行**上面**那一行是怎麼畫的。
///
/// 注音、平仄、格線、列號、表頭名——畫的東西各不相同，要知道的事卻是同五件：
/// 拿哪套顏色、底是什麼、行號欄佔幾格、它下面那一行畫成了什麼樣、從第幾格起
/// 算。五個參數一路往下傳，傳岔一個就整行偏開。
///
/// `Copy`，所以換一個底寫 `Above { ground: …, ..above }` 就是了——表頭那兩行
/// 只差一個顏色。
#[derive(Clone, Copy)]
struct Above<'a> {
    ink: crate::theme::Palette,
    ground: Style,
    gutter: usize,
    drawn: Drawn<'a>,
    lead: usize,
}

fn ruler_line(
    cells: &[(usize, usize)],
    above: Above<'_>,
    start_in_line: usize,
) -> Option<Line<'static>> {
    labels_line(cells, |i| (i + 1).to_string(), above, start_in_line)
}

/// The same, with something other than a number over each column (#379).
///
/// The bar at the top of the page wants two of these — the numbers and the
/// names — and they are the same placement problem: a label right up against
/// the wall its column ends at, never on top of the one before it. Written
/// once, because a name a cell off its column and a number a cell off its
/// column are the same mistake.
fn labels_line(
    cells: &[(usize, usize)],
    label: impl Fn(usize) -> String,
    above: Above<'_>,
    start_in_line: usize,
) -> Option<Line<'static>> {
    let Above {
        ink,
        ground,
        gutter,
        drawn,
        lead,
    } = above;
    let column = drawn_columns(drawn, lead);
    let mut out = String::new();
    let mut col = 0usize;
    for (i, &(_, end)) in cells.iter().enumerate() {
        let Some(&edge) = column.get(end.saturating_sub(start_in_line)) else {
            break;
        };
        let n = label(i);
        if n.is_empty() {
            continue;
        }
        // Right up against the wall it belongs to, and never on top of the
        // number before it — a number a cell off its column is still readable,
        // two numbers run together are not.
        let wide = yumete_cjk::str_width(&n);
        let want = edge.saturating_sub(wide).max(col + usize::from(col > 0));
        out.push_str(&" ".repeat(want - col));
        out.push_str(&n);
        col = want + wide;
    }
    // The ground may already name an ink — the pinned header's 金 — and when it
    // does that is the answer; furniture is the default for a ruler.
    let style = match ground.fg {
        Some(_) => ground,
        None => ground.fg(ink.furniture()),
    };
    if out.trim().is_empty() {
        return None;
    }
    // Warning: **The line-number gutter is not part of the table** (#481). This line
    // is built from column zero, so a ground meant for the table ran back
    // across the numbers — 「表格列号的背景色侵入了序号栏」. Every other row
    // draws its number on the page; so does this one.
    let cut = out
        .char_indices()
        .take_while(|&(i, _)| i < gutter)
        .last()
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    let (numbers, rest) = out.split_at(cut.min(out.len()));
    Some(Line::from(vec![
        Span::styled(numbers.to_string(), ink.page()),
        Span::styled(rest.to_string(), style),
    ]))
}

/// The readings over one row, as the line that is drawn above it.
///
/// Placed by *column*, not by character: a reading belongs over the base it
/// reads, and the base may be anywhere along the row once the markup that
/// wrote it has come off the page. Two readings that would collide are not
/// squeezed — the second is left out, because a reading over the wrong 字 is
/// worse than no reading at all.
fn reading_line(
    editor: &Editor,
    above: Above<'_>,
    rope: &yumete_core::Rope,
    row: &wrap::Row,
) -> Option<Line<'static>> {
    let Above {
        ink, drawn, lead, ..
    } = above;
    // **The ruler owns the row above its table** (#275), ahead of both a reading
    // and 疏排's row of air: it is the table's top edge, and a `|` header with
    // ruby over it is not a thing anybody has written.
    let ruler = editor.table_ruler_on_line(row.line);
    if !ruler.is_empty() && row.starts_line() {
        let start_in_line = row.start - rope.line_to_char(row.line);
        return ruler_line(&ruler, above, start_in_line);
    }
    let groups = readings_in_row(editor, rope, row);
    if groups.is_empty() {
        // 平仄 (#247), where no reading wants the row. A reading wins it
        // outright rather than sharing: the two would have to be interleaved
        // per character, and a 詞譜 column with holes in it says the wrong
        // thing — the missing marks would read as 輕聲 rather than as
        // 「something else is written here」.
        let marks = meter_in_row(editor, rope, row);
        if !marks.is_empty() {
            let column = drawn_columns(drawn, lead);
            let start_in_line = row.start - rope.line_to_char(row.line);
            let mut out = String::new();
            let mut col = 0usize;
            for mark in marks {
                let i = mark.column.saturating_sub(start_in_line);
                let Some(&want) = column.get(i) else { continue };
                if want < col {
                    continue;
                }
                let glyph = crate::vertical::meter_glyph(mark);
                out.push_str(&" ".repeat(want - col));
                out.push(glyph);
                col = want + yumete_cjk::char_width(glyph);
            }
            // Furniture, not writing, and the same rung the 縱書 margin sets
            // them on: this is the editor talking about the poem.
            return Some(Line::from(Span::styled(
                out,
                ink.page().fg(ink.furniture()),
            )));
        }
        // A row the margin bought with nothing in it — `always`, or a `loose`
        // row whose paragraph carries something elsewhere. Painted rather than
        // skipped, so the page keeps its ground.
        return row_has_reading(editor, rope, row)
            .then(|| Line::from(Span::styled("", ink.page())));
    }
    let line_start = rope.line_to_char(row.line);
    let start_in_line = row.start - line_start;
    // Control characters get their pictures here too (#398) — a reading is
    // text on the page like any other, and a NUL in one would draw nothing.
    let mut text: Vec<char> = yumete_core::zong::line_chars(rope, row.line)
        .into_iter()
        .map(|c| yumete_cjk::control_picture(c).unwrap_or(c))
        .collect();
    yumete_cjk::show_orphan_marks(&mut text);
    let text = text;
    let column = drawn_columns(drawn, lead);
    let mut out = String::new();
    let mut col = 0usize;
    for group in &groups {
        let i = group.base.0.saturating_sub(start_in_line);
        let Some(&want) = column.get(i) else { continue };
        // **A reading wider than its base runs on past it**, and the next one
        // then wants to start before the pen has got there. Push it right
        // rather than drop it: 「<ruby>永<rt>ㄩㄥˇ</rt></ruby><ruby>和<rt>ㄏㄜˊ</rt></ruby>」
        // is two 字 and two readings, and neither may silently go. A reading a
        // cell off its base is a misalignment the reader can see and correct
        // for; a missing one is a reading they will never know was there.
        let mut want = want.max(col + usize::from(col > 0));
        // As it reads: a reading per character (`qì|xiàng` in the brace
        // form) is drawn with a space where the bar is.
        let reading: String = match group.reading.1 <= text.len() {
            true => group
                .reading_of(&text)
                .replace(yumete_core::ruby::SPLIT, " "),
            false => String::new(),
        };
        if reading.is_empty() {
            continue;
        }
        // **Group ruby is centred over its base** (JLREQ §3.3.6): 「大阪」 read
        // 「おおさか」 is one reading of one word, and setting it flush left
        // over a four-square base leaves it pointing at the first character.
        // Only when there is room — a reading wider than its base already
        // starts where its base does.
        let base_end = group.base.1.saturating_sub(start_in_line);
        if let Some(&end) = column.get(base_end) {
            let base_width = end.saturating_sub(want);
            let reading_width = yumete_cjk::str_width(&reading);
            if base_width > reading_width {
                want += (base_width - reading_width) / 2;
            }
        }
        out.push_str(&" ".repeat(want - col));
        out.push_str(&reading);
        col = want + yumete_cjk::str_width(&reading);
    }
    (!out.trim().is_empty()).then(|| {
        // A rung back from the writing, the way the 縱書 margin sets one: a
        // reading is *about* the text, and a reading in the text's own colour
        // reads as a second line of it.
        Line::from(Span::styled(out, ink.page().fg(ink.quiet())))
    })
}

/// A paragraph's opening squares, and what is drawn in them.
///
/// White by default — that is what a book prints — with two answers for a
/// draft being edited, where 「這裏原本有個空行」 is a live question: a band,
/// or a mark in the first square. Both are set **back**, not forward: this is
/// furniture about the writing, not the writing.
fn indent_span(indent: usize, editor: &Editor, ink: crate::theme::Palette) -> Span<'static> {
    use yumete_core::zong::IndentHint;
    match editor.indent_hint() {
        IndentHint::None => Span::styled(" ".repeat(indent), ink.page()),
        IndentHint::Colour => {
            Span::styled(" ".repeat(indent), ink.ground(yumete_config::rung::BAND))
        }
        IndentHint::Symbol => {
            let mark = editor.indent_symbol().to_string();
            let width = yumete_cjk::str_width(&mark).min(indent);
            let text = format!("{mark}{}", " ".repeat(indent.saturating_sub(width)));
            Span::styled(text, ink.page().fg(ink.rule()))
        }
    }
}

/// **空手打開 `ye` 看見的那一屏。**
///
/// 不畫它的話是一片空白加一個 `[scratch]`——一個新來的人不知道可以按什麼。vim
/// 那一屏至少說了三件事：這是什麼、怎麼學、怎麼出去。
///
/// Warning: **居中，可是不佔行**：它寫進已經畫好的那些格子裏，所以窗口多高、正文
/// 將來有多少字，都和它無關。
fn draw_the_intro(frame: &mut Frame, editor: &Editor, config: &Config, area: Rect) {
    let ink = crate::theme::Palette::of(config);
    // **整串都印。** 正式版的版本號本來就是乾淨的——`build.rs` 裏
    // `YUMETE_RELEASE` 一撥，印出來就是 `0.4.0`，没有時間戳也没有提交號；用的人
    // 拿到的都是正式版。那一長串只在 dev 構建上出現，而那正是要看全的時候。
    //
    // 寬度不成問題：`0.4.0-dev.20261006140729+a2e1701.dirty` 連標籤四十六格，而
    // 開場屏放不下就整屏不畫（下面那道閘），六十格的窗口也夠。
    let short = editor.build_name();
    let rows: Vec<(String, String)> = vec![
        (":tutor".into(), say!("intro.learn")),
        (":help".into(), say!("intro.help")),
        // **語言與鍵位排在 `:help` 底下。** 它們是新來的人最先
        // 要改的兩件，而這一屏正是他看見的第一樣東西；兩者都藏在命令裏，不寫出來
        // 就只有讀過手冊的人知道。
        (":lang".into(), say!("intro.lang")),
        (":keymap".into(), say!("intro.keymap")),
        (say!("intro.space-f-key"), say!("intro.open-a-file")),
        ("::".into(), say!("intro.all-commands")),
        (":manual".into(), say!("intro.manual")),
        (":yuhao".into(), say!("intro.yuhao")),
        (":q".into(), say!("intro.leave")),
    ];
    // 鍵那一欄補齊到同一寬，說明纔對得齊。
    let widest = rows
        .iter()
        .map(|(k, _)| yumete_cjk::str_width(k))
        .max()
        .unwrap_or(0);
    // 版本與署名那兩行的標籤也補到同一寬，三欄纔對得齊。
    let label = |word: String, what: String| {
        let pad = " ".repeat(widest.saturating_sub(yumete_cjk::str_width(&word)) + 4);
        format!("{word}{pad}{what}")
    };
    let mut lines: Vec<String> = vec![
        say!("intro.title"),
        String::new(),
        label(say!("intro.version"), short.to_string()),
        label(say!("intro.by"), say!("intro.author")),
        String::new(),
    ];
    for (key, what) in &rows {
        let pad = " ".repeat(widest.saturating_sub(yumete_cjk::str_width(key)) + 4);
        lines.push(format!("{key}{pad}{what}"));
    }
    // 鍵位那一句（第 1 條）落在最底下，空一行隔開。
    let note = editor.start_note();
    if !note.is_empty() {
        lines.push(String::new());
        lines.push(note.to_string());
    }
    let wide = lines
        .iter()
        .map(|l| yumete_cjk::str_width(l))
        .max()
        .unwrap_or(0);
    if wide + 2 > area.width as usize || lines.len() + 2 > area.height as usize {
        return;
    }
    let left = area.x + (area.width - wide as u16) / 2;
    let top = area.y + (area.height.saturating_sub(lines.len() as u16)) / 3;
    let quiet = ink.page().fg(ink.quiet());
    let gold = ink.page().fg(ink.gold()).add_modifier(Modifier::BOLD);
    let buf = frame.buffer_mut();
    for (n, line) in lines.iter().enumerate() {
        let style = match n {
            0 => gold,
            _ => quiet,
        };
        put_text(buf, left, top + n as u16, area.x + area.width, line, style);
    }
}

/// **`[editor] rulers` 的那幾道底紋**（#424），`:rulers` 這一趟蓋過它。
///
/// 出廠一道都沒有；`:rulers 80 100 120` 繪製多條。
///
/// Warning: **是底紋不是綫。** 一條真的竪綫要佔一欄，而那一欄本來是寫字的；鋪底
/// 紋不佔地方，字照樣寫在上面。
///
/// Warning: **只補底色，不動已經有底色的格。** 選區、光標行、表格的間色都自帶
/// 底——蓋掉它們就成了「底紋壓過選區」。所以這一趟只給還是紙色的那些格上色。
///
/// Warning: **竪排下不畫。** 那一頭的單位是「第幾縱」不是「第幾欄」，「第 80 欄」
/// 在那裏沒有意思（#424 的第一個問題：先不畫，等真有人要）。
fn tint_the_rulers(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    text_area: Rect,
    gutter: usize,
    left: usize,
) {
    let at = editor.rulers();
    if at.is_empty() || text_area.width == 0 || text_area.height == 0 {
        return;
    }
    let ink = crate::theme::Palette::of(config);
    let paper = ink.paper();
    // 「the tint past the measure」那一檔——底紋這件事它本來就在管。
    let tint = ink.at(yumete_config::rung::BAND);
    let buf = frame.buffer_mut();
    for &column in at {
        // 第 `column` 欄是 0 起算的第 `column - 1` 格，再減掉橫向滾動。
        let Some(into) = column.checked_sub(1).and_then(|n| n.checked_sub(left)) else {
            continue;
        };
        let x = text_area.x + (gutter + into) as u16;
        if x >= text_area.x + text_area.width {
            continue;
        }
        for y in text_area.y..text_area.y + text_area.height {
            // **跱到哪個字就塗整個字。**
            //
            // Warning: **一道底紋落在漢字的後半格上，整行就沒有了。** 一個漢字佔兩
            // 格，而 ratatui 把第二格存成一個默認樣式的空格；終端畫完寬字形就
            // **跳過那一格**（`Buffer::diff` 按 `symbol().width()` 算跳幾格），於是
            // 塗在那裏的顏色寫進了緩衝區、永遠送不出去。三種樣子輪流出現：半角字
            // 上一欄寬、漢字的前半格上兩欄寬、漢字的後半格上一欄都沒有——一頁中文
            // 看着就是一道忽粗忽斷的線。
            //
            // **半格是畫不出來的**，這是格子終端的硬限制：屏幕是一張格子網，格與格
            // 之間沒有位置。所以往左退一格找到蓋住這一欄的那個字，塗它——中文行上
            // 兩欄寬，可是永遠看得見。
            //
            // Warning: **helix 有一模一樣的毛病**（`render_rulers` 那一句
            // `surface.set_style(area, ruler_theme)`，`helix-term/src/ui/editor.rs`）。
            // nvim 的 `ColorColumn` 也只是一個 `guibg`。照底色塗這個方向是對的，
            // 寬字那一步是我們自己要補的。
            let at = match buf
                .cell((x, y))
                .map(|c| c.symbol().is_empty() || c.symbol() == " ")
            {
                Some(true) if x > text_area.x => {
                    let before = buf
                        .cell((x - 1, y))
                        .map(|c| yumete_cjk::str_width(c.symbol()));
                    match before {
                        Some(2) => x - 1,
                        _ => x,
                    }
                }
                _ => x,
            };
            if let Some(cell) = buf.cell_mut((at, y)) {
                if cell.bg == ratatui::style::Color::Reset || cell.bg == paper {
                    cell.set_bg(tint);
                }
            }
        }
    }
}

/// **Draw a side-by-side diff** (#518): the column with the keys scrolls as
/// any page does, and the other is drawn from the row beside its top — the
/// alignment and the filler rows in both measures make the rows below line
/// up by themselves. A dim title over each column names its text. Answers
/// where the caret is.
pub(crate) fn draw_diff(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    rect: Rect,
    seat: &mut Viewport,
    peek: Option<&yumete_core::editor::Pane>,
    bar: Option<Rect>,
) -> (u16, u16) {
    let ink = match peek {
        None => crate::theme::Palette::of(config),
        Some(_) => crate::theme::Palette::of(config).reading(editor.focus()),
    };
    let strips = horizontal_pages(editor, config, rect);
    let (Some(columns), &[left, right]) = (editor.diff_columns(), &strips[..]) else {
        return (rect.x, rect.y);
    };
    // The page under everything; the margins either side of the spread in
    // the tint past the measure, as pages have them.
    frame.render_widget(Paragraph::new("").style(ink.page()), rect);
    let margin = ink.page().bg(ink.at(yumete_config::rung::BAND));
    let body = diff_body(rect);
    let end = right.x + right.width;
    for cells in [
        Rect::new(rect.x, body.y, left.x - rect.x, body.height),
        Rect::new(
            end,
            body.y,
            (rect.x + rect.width).saturating_sub(end),
            body.height,
        ),
    ] {
        if cells.width > 0 {
            frame.render_widget(Paragraph::new("").style(margin), cells);
        }
    }
    if body.y > rect.y {
        let title = ink.page().fg(ink.furniture());
        for (strip, name) in [(left, &columns.left), (right, &columns.right)] {
            let head = Rect::new(strip.x, rect.y, strip.width, 1);
            let text = cut_to_width(&format!(" {name}"), strip.width as usize);
            frame.render_widget(Paragraph::new(text).style(title), head);
        }
    }
    let (keyed, other) = match columns.keys_left {
        true => (left, right),
        false => (right, left),
    };
    let spill = |strip: Rect| match (strip == left, bar.is_some()) {
        (true, _) => PastThePage::Gap,
        (false, true) => PastThePage::Bar,
        (false, false) => PastThePage::Nothing,
    };
    let width = editor.wrap_width().unwrap_or(usize::MAX / 2).max(1);
    // The keys crossed to the other column: the page stays where it was, so
    // its top is the row beside the old one.
    let side = columns.side;
    if let Some(was) = seat.diff_side.filter(|&was| was != side) {
        seat.top = editor.diff_twin_top(was, seat.top, width);
        seat.left = 0;
    }
    seat.diff_side = Some(side);
    let (caret, _) = draw_horizontal(
        frame,
        editor,
        config,
        keyed,
        &mut seat.top,
        &mut seat.left,
        &mut seat.drawn_span,
        peek,
        None,
        1,
        true,
        spill(keyed),
    );
    let mut top = editor.diff_other_top(seat.top, width);
    if let Some((_viewing, pane)) = editor.view_diff_other(width) {
        let (mut left, mut span) = (0, None);
        draw_horizontal(
            frame,
            editor,
            config,
            other,
            &mut top,
            &mut left,
            &mut span,
            Some(&pane),
            None,
            1,
            false,
            spill(other),
        );
    }
    if let Some(bar) = bar {
        frame.render_widget(Paragraph::new("").style(ink.page()), bar);
    }
    caret.unwrap_or((keyed.x, keyed.y))
}

/// Patch `patch` over the styles of a row's cells `from..to`, as far as the
/// row has cells.
fn wash(styles: &mut [Style], (from, to): (usize, usize), patch: Style) {
    for style in styles.iter_mut().take(to).skip(from) {
        *style = style.patch(patch);
    }
}

/// **標籤，蓋在那個字上。** 一個漢字兩格、兩個字母也兩格，所以蓋掉的正好是那
/// 一個字，整行一格都沒挪——Warning: 而那是這個功能成立的前提：按 `gw` 之前眼睛已經
/// 鎖定了要去的地方，版面一動那個地方就跑了。
///
/// Warning: **和 helix 有意不同**：它在頭**兩個**字素上各放一個 overlay，西文剛好，
/// 中文就是拿兩格蓋掉四格、那一行當場縮短。見 `editor/labels.rs` 的開頭。
fn draw_labels(
    frame: &mut Frame,
    label_cells: Vec<(u16, u16, String)>,
    ink: crate::theme::Palette,
    text_area: Rect,
) {
    // Warning: **金，不是朱。** 金是這個倉裏「編輯器在說話」的顏色
    // ——鍵位行、模式詞、檔名都是它——而標籤正是編輯器在說話。朱是**搜索命中**
    // 的顏色，兩件事共用一個色，一屏六十個標籤下去就分不出哪個是命中、哪個是
    // 落腳點。
    let mark = ink
        .page()
        .fg(ink.paper())
        .bg(ink.gold())
        .add_modifier(Modifier::BOLD);
    let buf = frame.buffer_mut();
    for (x, y, label) in label_cells {
        // **標籤蓋住那一個字，整行一格都沒挪**：兩個字母正好兩格，也就是一個
        // 漢字的寬度。落腳點窄過兩格的（英文的 `a`）根本不給標籤，見
        // `editor/labels.rs` 的 `LABEL`。
        //
        // Warning: **標籤可以比那個字窄**（單字母標籤那一檔）：一個
        // 字母一格，而它底下那個漢字兩格。底下那一格 ratatui 存的是
        // `Cell::reset()` ——一個**默認樣式**的空格，所以行不會錯位，可它會在
        // 一串金底標籤中間露出一格頁面底色的缺口。所以寬度不夠的補上去。
        let under = buf
            .cell((x, y))
            .map_or(1, |c| yumete_cjk::str_width(c.symbol()).max(1));
        let mut wide = 0usize;
        for g in yumete_cjk::graphemes(&label) {
            let at = x + wide as u16;
            if at >= text_area.x + text_area.width {
                break;
            }
            if let Some(cell) = buf.cell_mut((at, y)) {
                cell.set_symbol(g).set_style(mark);
            }
            wide += yumete_cjk::grapheme_width(g).max(1);
        }
        for n in wide..under {
            let at = x + n as u16;
            if at >= text_area.x + text_area.width {
                break;
            }
            if let Some(cell) = buf.cell_mut((at, y)) {
                cell.set_symbol(" ").set_style(mark);
            }
        }
    }
}

/// **The bar, into its own region** (#379): two rows reserved at the top
/// (列號 ＋ 列名), standing apart, so it never intrudes on the text. A row
/// drawn *over* the text would be a screen row that does not belong to the
/// line it sits on, and the wrap, the caret and the click map would each
/// have to learn what that means. A region is just a region: the page
/// is two rows shorter, which is arithmetic this file already does twice.
fn draw_table_header(
    frame: &mut Frame,
    bar: Rect,
    bar_lines: Option<(Option<Line<'static>>, Option<Line<'static>>)>,
    ink: crate::theme::Palette,
    gutter: usize,
    left: usize,
) {
    let head_bar = match table_row_depth(0) {
        Some(depth) => Style::default().bg(ink.over(ink.paper(), depth)),
        None => ink.page(),
    };
    let (numbers, names) = bar_lines.unwrap_or((None, None));
    let blank = || Line::from(Span::styled("", ink.page()));
    // **The order the table's own top has**: the 列號標尺 above the head
    // row, and the head row's names under it. The bar is those two rows
    // brought up the page, so seeing it and seeing the table's real top
    // are the same sight. Warning: compare the bar to the ruler *and* what
    // the ruler sits above, or the numbers end up under the names.
    let rows = vec![
        scrolled(numbers.unwrap_or_else(blank), gutter, left),
        scrolled(names.unwrap_or_else(blank), gutter, left),
    ];
    frame.render_widget(
        Paragraph::new(with_room_for_wide_glyphs(rows)).style(head_bar),
        bar,
    );
}

/// The margin: everything past the measure, whether or not there is writing
/// in it. Tinting only the characters that run past says nothing at all
/// when nothing does — which is exactly the case under `:view-wrap-width 50`, where
/// the rows are folded before they can reach it. A region is what a writer
/// means by a measure: this is the paper, that is the edge of it.
///
/// Only cells nothing else has coloured, so a selection reaching into the
/// margin still reads as selected.
fn tint_the_margin(
    frame: &mut Frame,
    text_area: Rect,
    gutter: usize,
    tint_past: usize,
    left: usize,
    past: PastThePage,
    ink: crate::theme::Palette,
) {
    let edge = text_area.x + (gutter + tint_past.saturating_sub(left)) as u16;
    // The scrollbar's column ends the margin it stands in.
    let past = u16::from(past == PastThePage::Bar && edge <= text_area.x + text_area.width);
    let buf = frame.buffer_mut();
    for y in text_area.y..text_area.y + text_area.height {
        for x in edge..text_area.x + text_area.width + past {
            if let Some(cell) = buf.cell_mut((x, y)) {
                if cell.bg == Color::Reset || cell.bg == ink.paper() {
                    cell.set_bg(ink.at(yumete_config::rung::BAND));
                }
            }
        }
    }
}

/// **The page's offset sideways that keeps the caret on it**: the caret at
/// `at`, in `column`, on a page `page` columns wide that was scrolled `left`
/// columns. Scrolled by the single column that is needed and no more,
/// except vim's far jump.
fn scroll_sideways(
    rope: &yumete_core::Rope,
    at: usize,
    column: usize,
    left: usize,
    page: usize,
    past: PastThePage,
    vim: bool,
) -> usize {
    // The caret's whole character has to be in view, not its first cell:
    // a 漢字 at the edge would otherwise leave its right half off the page
    // and the caret on a blank cell.
    let wide = match at < rope.len_chars() {
        true => yumete_cjk::char_width(rope.char(at)).max(1),
        false => 1,
    };
    // vim puts a caret half a page or more off the side in the middle
    // (`curs_columns`, measured in nvim: `300|`); helix and a
    // nearer caret scroll just enough.
    // A caret after the end of its line may stand in the cell past
    // the page, where it stands after a row that fills it.
    let at_a_break = at >= rope.len_chars() || matches!(rope.char(at), '\n' | '\r');
    let room = page + usize::from(past != PastThePage::Nothing && at_a_break);
    let off = match column < left {
        true => left - column,
        false => (column + wide).saturating_sub(left + room),
    };
    if off > 0 && off >= page / 2 && vim {
        column.saturating_sub(page / 2)
    } else if column < left {
        column
    } else if column + wide > left + room {
        (column + wide).saturating_sub(room)
    } else {
        left
    }
}

/// **Scroll so the cursor's row stays on the page** with `scrolloff` rows of
/// context above and below, and answer which page of the chain of `chain`
/// pages, each `height` rows, the caret is then on. Counted from the page's
/// own anchor rather than from a global row number, which cannot be found
/// without walking the document from the top on every keystroke.
///
/// **Where the cursor sits on a page is the editor's answer** — one rule,
/// asked by this page, by 縱書 and by the grid. Off the page, helix's
/// searches and jump list land in the middle and its other moves come in
/// by `scrolloff` from the edge they crossed (see `Centring`); vim's are
/// below. Typewriter mode keeps the row being written in the middle
/// whatever it was.
fn scroll_down_to_caret(
    editor: &Editor,
    config: &Config,
    measure: wrap::Measure,
    viewport: &mut WrapAnchor,
    cursor_anchor: WrapAnchor,
    height: usize,
    chain: usize,
) -> usize {
    let rope = editor.current_buffer().rope();
    // The height the scrolling rules measure: every page of the chain.
    let reach = height * chain.max(1);
    let scrolloff = config.editor.scrolloff.min(reach.saturating_sub(1) / 2);
    let last_reach = reach.saturating_sub(1);
    let found = wrap::distance(rope, *viewport, cursor_anchor, measure, last_reach);
    let vim = editor.key_preset() == yumete_core::KeyPreset::Vim;
    editor.note_scrolloff(config.editor.scrolloff);
    let page_inset = editor.page_inset(found, cursor_anchor < *viewport, last_reach, scrolloff);
    // The file's last row, past which vim's page does not go.
    let file_end = || {
        let mut line = yumete_core::motion::last_line(rope);
        while line > 0 && measure.folded(line) {
            line -= 1;
        }
        wrap::Anchor {
            line,
            index_in_line: wrap::row_count_in_line(rope, line, measure).saturating_sub(1),
        }
    };
    // The rows the file has below the cursor, as far as the page counts.
    let rows_after = |end: wrap::Anchor| match end < cursor_anchor {
        true => 0,
        false => wrap::distance(rope, cursor_anchor, end, measure, reach).unwrap_or(reach),
    };
    // **A scrolloff over half the window pins vim's cursor to the middle
    // row, the upper of two** (nvim, six rows and scrolloff 5:
    // `j`, `k`, `zt`, `zb` and a jump all leave it on the third). From the
    // top of the file it walks down to the row below the middle before the
    // page moves; at the end, the page stops at the last line.
    let mid = last_reach / 2;
    let pin = match vim
        && 2 * config.editor.scrolloff > reach
        && !editor.aimed()
        && !editor.typewriter()
        && !editor.holds_the_page()
    {
        false => None,
        true => match found {
            Some(d) if d == mid => None,
            Some(d) if *viewport == wrap::Anchor::default() && d <= reach / 2 => None,
            Some(_) => Some(mid),
            None => Some(mid.max(last_reach.saturating_sub(rows_after(file_end())))),
        },
    };
    let cursor_row = match page_inset {
        _ if pin.is_some() => {
            let was = *viewport;
            *viewport = wrap::retreat(rope, cursor_anchor, measure, pin.unwrap_or(mid));
            let full = wrap::retreat(rope, file_end(), measure, last_reach);
            if *viewport > was && *viewport > full {
                *viewport = full.max(was);
            }
            wrap::distance(rope, *viewport, cursor_anchor, measure, reach).unwrap_or(0)
        }
        None => found.unwrap_or(0),
        // **vim's page follows a cursor off it as nvim's does**,
        // a step and a jump alike: near, it scrolls as far as scrolloff
        // asks; far, the cursor is centred (see `Editor::vim_landing_row`).
        Some(_) if vim && found.is_none() && !editor.aimed() && !editor.typewriter() => {
            let landing = match wrap::distance(rope, cursor_anchor, *viewport, measure, reach) {
                Some(n) if n > 0 => yumete_core::editor::Landing::Above(n),
                _ => yumete_core::editor::Landing::Below(wrap::distance(
                    rope,
                    *viewport,
                    cursor_anchor,
                    measure,
                    2 * reach + 1,
                )),
            };
            let end = file_end();
            // nvim's own margin, up to half the window: a clamp to (h-1)/2
            // would lose the even-height case (`17G` on ten rows, scrolloff
            // 5, would land a row low).
            let margin = config.editor.scrolloff.min(reach / 2);
            let inset = Editor::vim_landing_row(reach, margin, landing, rows_after(end));
            let was = *viewport;
            *viewport = wrap::retreat(rope, cursor_anchor, measure, inset);
            // Never past the file's end, as below.
            let full = wrap::retreat(rope, end, measure, last_reach);
            if *viewport > was && *viewport > full {
                *viewport = full.max(was);
            }
            wrap::distance(rope, *viewport, cursor_anchor, measure, reach).unwrap_or(0)
        }
        Some(inset) => {
            let was = *viewport;
            *viewport = wrap::retreat(rope, cursor_anchor, measure, inset);
            // **vim never goes past the file's end to keep scrolloff or to
            // centre a jump** (`G`, `j` on the last lines; measured in nvim):
            // the page stops where its last row is the file's.
            // helix does go past it, and so do the scrolls asked for.
            if vim && !editor.aimed() && !editor.typewriter() && *viewport > was {
                let full = wrap::retreat(rope, file_end(), measure, last_reach);
                if *viewport > full {
                    *viewport = full.max(was);
                }
            }
            wrap::distance(rope, *viewport, cursor_anchor, measure, reach).unwrap_or(0)
        }
    };

    // …and the readings push it further down: a row with one over it takes
    // two screen rows, so the cursor can be on the page by row count and off
    // it by *screen* row. Walked rather than guessed, and one row at a time,
    // because how many readings there are is a property of what is on screen.
    let mut cursor_row = cursor_row;
    while cursor_row > 0 {
        let rows = wrap::rows_from(rope, *viewport, measure, cursor_row + 1);
        let fits = match chain > 1 {
            // **Page by page**, so that with readings on and two pages the
            // caret sits on one of them. Each page drops a row
            // whose reading does not fit under it, so the chain holds fewer
            // rows than one tall page would; rows are laid out the way the
            // pages lay them, a reading taking two screen rows.
            true => {
                let (mut on_page, mut used) = (0usize, 0usize);
                for row in &rows {
                    let need = 1 + usize::from(row_has_reading(editor, rope, row));
                    if used + need > height {
                        on_page += 1;
                        used = 0;
                    }
                    used += need;
                }
                on_page < chain
            }
            false => {
                let above = rows
                    .iter()
                    .filter(|row| row_has_reading(editor, rope, row))
                    .count();
                cursor_row + above < reach
            }
        };
        if fits {
            break;
        }
        *viewport = wrap::advance(rope, *viewport, measure, 1);
        cursor_row -= 1;
    }
    // Which page the caret is on, packed as the pages pack their rows: a row
    // with a reading takes two screen rows (counted as one, a caret on page
    // two would read as on page one).
    {
        let rows = wrap::rows_from(rope, *viewport, measure, cursor_row + 1);
        let (mut page_of, mut used) = (0usize, 0usize);
        for row in &rows {
            let need = 1 + usize::from(row_has_reading(editor, rope, row));
            if used + need > height {
                page_of += 1;
                used = 0;
            }
            used += need;
        }
        page_of
    }
}

/// Draw the buffer as horizontal rows with a line-number gutter, returning the
/// cell the cursor sits on.
///
/// A row is a *wrapped piece* of a paragraph, not a paragraph (Feature #77).
/// The two coincide when soft wrap is off, and then a long paragraph runs off
/// the right edge — which is why wrapping is on by default for
/// prose, where a paragraph is routinely one line of several hundred
/// characters.
///
/// One page of the horizontal layout — the whole of it, or one of the pages
/// `:view-pages-horizontal` sets side by side.
///
/// `chain` is how many pages the text runs through, and `scrolls` whether this
/// is the first of them: the first decides where the chain starts, treating
/// the pages as one page `chain` times as tall, and the others start where the
/// page before them ended. The caret comes back only from the page it is on;
/// the second value is where the next page starts, `None` past the end.
///
/// Warning: **Eleven parameters, and `too_many_arguments` allowed.** `viewport`,
/// `left` and `span` are three fields of one
/// [`Viewport`], but that struct also holds the vertical and grid positions,
/// and passing it whole would let this function reach them; as it is, the
/// compiler keeps horizontal drawing away from where 縱書 is scrolled to.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_horizontal(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    text_area: Rect,
    viewport: &mut WrapAnchor,
    left: &mut usize,
    span: &mut Option<(usize, usize)>,
    peek: Option<&yumete_core::editor::Pane>,
    head: Option<Rect>,
    chain: usize,
    scrolls: bool,
    past: PastThePage,
) -> (Option<(u16, u16)>, Option<WrapAnchor>) {
    let buffer = editor.current_buffer();
    let total_lines = editor.gutter_lines();
    let height = text_area.height as usize;
    let mode = numbers(editor, config);
    let gutter = gutter_in(
        text_area.width as usize,
        total_lines,
        mode,
        editor.has_a_problem_lane(),
    );
    // Dropped with the gutter it lives in: there is no lane for a diagnostic
    // mark when there is no lane.
    let problem_gutter =
        match gutter > 0 && editor.has_a_problem_lane() && mode != LineNumbers::None {
            true => PROBLEM_GUTTER,
            false => 0,
        };
    let rope = buffer.rope();
    // The half that is only being read is drawn a rung back, all of it — that
    // is how you can see which half the keys are in without looking for the
    // cursor.
    let ink = match peek {
        None => crate::theme::Palette::of(config),
        Some(_) => crate::theme::Palette::of(config).reading(editor.focus()),
    };

    // Unwrapped, every paragraph is one row and anything past the right edge is
    // simply clipped, which is what the row model produces at an unreachable
    // width.
    let width = editor.wrap_width().unwrap_or(usize::MAX / 2).max(1);
    // A closed fold's line fills the row it is drawn on.
    editor.note_fold_width(
        (text_area.width as usize)
            .saturating_sub(gutter)
            .min(width)
            .max(1),
    );

    // The measure is the width *and* what is off the page: a row holds what
    // fits on the screen, so markup taken off it takes no room.
    let hide = |line: usize| editor.hidden_on_line(line);
    // 首行縮進 is part of the measure, not of this function: it changes where a
    // row breaks, so the cursor and the page have to be asking about the same
    // one. Here it is only *drawn*.
    let fold = |line: usize| editor.line_is_folded(line);
    let drawn = |line: usize| editor.drawn_on_line(line);
    let typed = |line: usize| editor.typed_on_line(line);
    // **表格所在的行不再 soft wrap** (#275): a cell folded onto the next screen
    // row is not in its column any more, so a table row is one row however long
    // it is and what runs off the right edge is reached by scrolling sideways.
    let flat = |line: usize| editor.table_row_at(line);
    // 一行的前綴寬度索引：不折行的長行上，光標的列
    // 不必每動一下就把前面那一整段逐字素走一遍。
    let widths =
        |rope: &yumete_core::Rope, line: usize, span: usize| editor.line_widths(rope, line, span);
    // The filler rows of a side-by-side diff (#518): none outside one.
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

    // A pane that is only being read has no cursor: it is drawn from the
    // place it was left at, and *that* is what the page is scrolled around.
    let at = peek.map_or_else(|| editor.cursor(), |pane| pane.cursor());
    let cursor_line = rope.char_to_line(at.min(rope.len_chars()));
    let cursor_pos = wrap::position(rope, at, measure);
    let cursor_anchor = WrapAnchor::from(cursor_pos);

    // …and sideways, by the same promise: **the caret is on the page**. With
    // soft wrap on this never moves — a row is folded before it can reach the
    // right edge, so the column is always inside the window and `left` settles
    // back to zero. With `:view-wrap` (off) a paragraph is one row of whatever length
    // it happens to be, and until this was here the window showed its first
    // screenful and nothing else: `gl` walked the cursor off the right edge and
    // the writing it landed in was never drawn (Feature #221).
    //
    // Scrolled by the single column that is needed and no more — no
    // half-screen jump — because a caret walking one 字 at a time along a long
    // line should not make the whole page slide out from under the reader.
    let page = (text_area.width as usize).saturating_sub(gutter).max(1);

    let last_row = height.saturating_sub(1);
    // The page of the chain the caret is on, once the page has been scrolled.
    let caret_page = scrolls.then(|| {
        scroll_down_to_caret(
            editor,
            config,
            measure,
            viewport,
            cursor_anchor,
            height,
            chain,
        )
    });

    // …and sideways, **by the page the caret is on**: with a table row on the
    // second page, the first page must not slide to the caret's column (its
    // prose would go blank) while the second page, where the caret is, stands
    // still. The first page keeps its offset while the caret is on it; a
    // later page works its own out each frame.
    let caret_on_this_page = match scrolls {
        true => caret_page == Some(0),
        false => wrap::distance(rope, *viewport, cursor_anchor, measure, last_row).is_some(),
    };
    // A key asked for the view sideways (`zl`, `zs`, helix's `zm`), having
    // already put the cursor inside it.
    if let Some(asked) = peek.is_none().then(|| editor.take_side_aim()).flatten() {
        *left = asked;
    }
    let vim = editor.key_preset() == yumete_core::KeyPreset::Vim;
    *left = match caret_on_this_page {
        true => scroll_sideways(rope, at, cursor_pos.column, *left, page, past, vim),
        false => 0,
    };
    let left = *left;
    if peek.is_none() {
        editor.note_sideways(left, page);
    }

    // What is marked: the live pane's selection, or the hit the other one was
    // opened to show.
    let (sel_start, sel_end) = match peek {
        None => editor.selection(),
        Some(pane) => pane.highlight.unwrap_or((at, at)),
    };
    // **The one you are standing on**, told apart from every other mark on the
    // page. A hit in the ordinary selection ground is easy to lose in a long
    // line of 漢字, so it gets 朱 washed to a highlighter's ground — the one
    // colour on the page that is not a quantity of ink — and the row it sits
    // on carries a band, the way a table bands the row the cursor is in.
    let hit = editor
        .current_hit()
        .filter(|_| peek.is_some_and(|pane| pane.highlight.is_some()) || peek.is_none());
    // **光標停在括號上的時候，另一半那一格塗成金的**（helix 的
    // `ui.cursor.match`）。
    //
    // **只畫遠那一半。** 近那一半底下已經坐着光標自己那個反白塊——再點亮一次是同
    // 一句話說兩遍，而兩個反白塊讀起來是兩個光標。vim 的 matchparen 與 VS Code
    // 都點兩半，這一條照 helix（`highlight_focused_view_elements`）。
    //
    // 金，不換底色：底色在這一頁上是**讀者的**記號（選區、朱底的命中、光標那一
    // 條帶），而金是這一頁說「你在的那個東西」用的墨色——挑候選時打中的那幾個
    // 字母、簽名裏正在填的那個參數、格子兩邊那兩道豎線，用的都是它。
    //
    // 只在自己這一半問：`peek` 那一半是只讀的一眼，它沒有光標。
    let partner = match peek {
        None => editor.matching_bracket(),
        Some(_) => None,
    };
    let hit_line = hit.map(|(from, _)| rope.char_to_line(from.min(rope.len_chars())));
    let hit_style = Style::default().bg(ink.wash());
    // **同屏別的那幾處命中，淡一層**，防止混淆。兩層各說一件事：站着的那一處說
    // 「按 `r` 它會變成這樣」，別的那幾處說「這裏也有一處」。
    //
    // Warning: **一幀問一次**：它要拿眼前這一份的真實路徑去比命中身上那個相對路徑。
    let mut search_marks = editor.search_marks();
    let faint_style = Style::default().bg(ink.faint_wash());
    let alarm_style = Style::default().bg(ink.short_wash(crate::theme::Accent::Amber));
    // Asked of the editor, not of the range: the selection always covers the
    // cursor's own grapheme, so a bare cursor would otherwise be drawn as a
    // one-character highlight and the word-tint overlay would never appear.
    let has_selection = match peek {
        None => editor.has_selection(),
        Some(pane) => pane.highlight.is_some(),
    };
    // A ground, and only a ground.
    let sel_style = Style::default().bg(ink.selection());
    // **次選區用同一塊底色**（#405）。灰梯子上沒有第三檔可退——量過十套
    // 主題，淺色模式下選區（第 63 檔）到光標行（第 73 檔）之間一共只有 1.26:1，中間插
    // 一檔兩邊各剩 1.13 上下，而兩塊平底色要分得開需要 1.24。主次的分別因此交給**光標**：
    // 主選區帶着終端自己那個墨色光標，次選區沒有。
    //
    // 只在自己這一半畫：另一半是只讀的一眼（`peek`），它沒有光標。
    let secondary = match peek {
        None => editor.secondary_selections(),
        Some(_) => Vec::new(),
    };
    // **What a yank just copied, lit for a moment** (`[editor] yank_flash`,
    // nvim's `vim.hl.on_yank`): the selection's ground, under the
    // selection as the secondaries are. It lights no line numbers: nothing
    // is selected there.
    let flashed = match peek.is_none() && config.editor.yank_flash {
        true => editor.yank_flash(),
        false => Vec::new(),
    };
    // **The lines a selection touches** carry their number in the writing's
    // ink rather than the furniture's (as Zed, VS Code and helix
    // light theirs). A run ending just past a line break does not light the
    // line after it: `x` takes the break, not the next line.
    let lit_lines: Vec<(usize, usize)> = std::iter::once((sel_start, sel_end))
        .chain(secondary.iter().copied())
        .map(|(from, to)| {
            let last = to.saturating_sub(1).max(from).min(rope.len_chars());
            (
                rope.char_to_line(from.min(rope.len_chars())),
                rope.char_to_line(last),
            )
        })
        .collect();
    let lit = |line: usize| lit_lines.iter().any(|&(a, b)| a <= line && line <= b);
    // **The cell you are standing on** (#229). Insert is confined to it, and
    // the column name in the status line is not enough of a sign — a table
    // you are editing would look exactly like a table you are not. The grid
    // renderer says this too (#118: a cursor row banded at `HEAD`, the cell
    // itself at `SELECTION`); this is the same answer for the table that is
    // drawn as part of a page.
    //
    // A rung quieter than the grid's, because here the ground is competing with
    // prose and with a real selection: the cell takes `HEAD`, so a selection
    // inside it — `SELECTION`, one rung louder and patched on afterwards — is
    // still the ground you see first.
    //
    // The **box**, not the content: a `|` table's padding is the column's own
    // width, and an empty cell has no content to tint at all.
    //
    // Asked of the **region**, not of `:table` being on. `j`, `G`, a search and
    // the mouse all walk the cursor out of a `|` table — into the prose under
    // it, or onto a table quoted inside a fence — and nothing puts `:table`
    // away when they do; `cell_position` answers「cell 0」for any line at all,
    // so the ground would be drawn on prose. The rule row goes with them: it is
    // the drawing of the alignments, `clear_cell` refuses it and
    // `move_cell_row` steps over it, so a ground saying「an edit lands here」
    // would be a lie.
    //
    // Either kind of region: a block recognised in a document (#216) stops
    // where its delimiter does, and the tint is the only thing on the page
    // that says where that is.
    let cell = match peek.is_none() && !editor.grid_has_the_pane() {
        true => editor.prose_region().and_then(|region| {
            editor
                .cell_position()
                .filter(|&(line, _)| region.holds(line) && !region.is_rule(line))
                .and_then(|(line, at)| editor.cell_box(line, at))
        }),
        // A whole-file grid draws its own cell, and the peek pane is showing
        // somebody else's buffer — the cursor is not in it.
        false => None,
    };
    let show_segmentation = editor.segmentation_visible();
    let mark = editor.word_mark();
    let show_markup = editor.markup_visible();
    // The measure is counted in *text*: `tint_past = 80` means eighty columns of
    // writing, which is what a writer means by it. The line-number gutter is
    // furniture, not text, so it does not eat into the measure — and the tint
    // moves with the gutter rather than the writing moving under it.
    // A measure set with `:view-wrap-width 50` is where the tint starts by definition — it is the width
    // the writer asked to write to — so it stands in for the configured one,
    // **but only while it is folding rows**. `:view-wrap` (off) stops the folding and
    // keeps the number, so that `:view-wrap` on its own can put it back; tinting
    // everything past fifty, while the rows run straight
    // through it, names an edge the page no longer has. A `tint_past` out of the
    // config is a mark the reader asked for and stands either way.
    let tint_past = editor
        .measure()
        .filter(|_| editor.wrap_width().is_some())
        .unwrap_or(config.editor.tint_past);

    // Word ranges are per paragraph and consecutive rows usually share one, so
    // each paragraph the page touches is segmented once. Its Markdown runs are
    // held the same way, for the same reason.
    let mut segmented: Option<(usize, Vec<(usize, usize)>)> = None;
    let mut marked: Option<(usize, Vec<yumete_core::markdown::Span>)> = None;
    // Which block each line belongs to, walked from the top of the document
    // down to the bottom of this page — a fence opened above decides what the
    // lines below it mean, and there is no way to know that from a line alone.
    let blocks = if show_markup {
        let last = wrap::rows_from(rope, *viewport, measure, height)
            .last()
            .map_or(0, |row| row.line);
        editor.blocks_through(last)
    } else {
        Vec::new()
    };

    // 焦點模式 (#246): every row but the paragraph being written stands back a
    // rung — the same `faded()` a peeked pane recedes by, a row at a time.
    // **The 段, not the row**: a wrap point is not a unit of writing, and a
    // sentence that has just wrapped is still the sentence being written.
    //
    // Not in a pane that is only being read: that half is already a rung back.
    let focus = peek.is_none() && editor.focus();
    // 檔末換行符畫出來的那一格，若有：它的號碼欄寫 `~`，不是一個行號。
    let tail = tail_row(rope);
    let stood_back = ink.stood_back();
    let mut lines: Vec<Line> = Vec::new();
    // What the bar at the top of the page will hold, taken from the first row
    // of the table this page shows (#379).
    let mut bar_lines: Option<(Option<Line<'static>>, Option<Line<'static>>)> = None;
    // **`gw` 的標籤畫在整頁畫完之後**（#406）：一行是一個 `Line` 推進 `lines`，
    // 而 `Paragraph` 是最後一次性渲染的——在循環裏往 buffer 上塗，會被它蓋掉。
    // 所以循環裏只記座標，收尾再蓋上去（同上面那條 measure 帶子的辦法）。
    let mut label_cells: Vec<(u16, u16, String)> = Vec::new();
    // The `␊` of each row that fills the page, put past it once the page is
    // drawn: the screen row, and the selection's style when it reaches over
    // the break.
    let mut breaks_past: Vec<(u16, Option<Style>)> = Vec::new();
    // **這一趟畫了哪一段**，交給核心去算 `gw` 的落腳點（#406）。畫的這一支是唯一
    // 知道的：`page_top` 只是一個行號，而一屏放得下幾個邏輯行要問 measure。
    let on_screen = rows_on_screen(editor, rope, measure, *viewport, height);
    *span = match (on_screen.first(), on_screen.last(), scrolls, *span) {
        // A later page of a chain carries the span on to its own last row.
        (_, Some((_, b)), false, Some((a, _))) => Some((a, b.end)),
        (Some((_, a)), Some((_, b)), _, _) => Some((a.start, b.end)),
        (_, _, false, kept) => kept,
        _ => None,
    };
    // **The selection's other copies on this page** (`[editor]
    // selection_highlight`), looked for in the rows drawn and nowhere else:
    // each line's rows as one span, cut where the row loop below cuts a long
    // one, so a line of a megabyte costs the window's width. This frame's
    // rows, not the span the editor was told after the last frame: a page
    // just scrolled would light its new lines a key late.
    let drawn_spans = || {
        let keep = (left + page) * 2 + 1024;
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for (_, row) in &on_screen {
            let end = row.end.min(row.start + keep);
            match spans.last_mut() {
                Some(last) if last.1 == row.start => last.1 = end,
                _ => spans.push((row.start, end)),
            }
        }
        spans
    };
    let copies = match peek.is_none() && config.editor.selection_highlight {
        true => editor.selection_copies(&drawn_spans(), copy_rule(config)),
        false => Vec::new(),
    };
    // **The other hits of `/` and `n` on this page** (#1118), in the faint
    // ground the panel gives its own, while the status line counts them.
    if peek.is_none() {
        search_marks.extend(editor.search_hits_in(&drawn_spans()));
    }
    // **Whitespace marks** (`[editor] whitespace`), asked row by row below:
    // inside a selection means under a ground the selection paints, so a bare
    // cursor marks nothing.
    let blank_marks = BlankMarks::of(
        config,
        peek.is_some(),
        BlankMarks::selections(editor, has_selection, (sel_start, sel_end), &secondary),
    );
    // Where the next page of a chain starts: the row after this page's last.
    // `None` once the text has run out, so a page past the end stays blank.
    let next_page = on_screen.last().and_then(|(_, row)| {
        let here = WrapAnchor {
            line: row.line,
            index_in_line: row.index_in_line,
        };
        let next = wrap::advance(rope, here, measure, 1);
        (next != here).then_some(next)
    });
    let caret_here = on_screen.iter().any(|(_, row)| {
        row.line == cursor_pos.line && row.index_in_line == cursor_pos.index_in_line
    });
    // **The caret's screen row is read off the list the page was drawn from.**
    // The text comes out of `on_screen`, which has already spent a screen row
    // on every row and every reading; working the row out again
    // (`wrap::distance`, `page_inset`, a correction loop, a walk counting the
    // readings above) would be two derivations of one rule — the same thing
    // the caret's *column* avoids below — and when they disagree the block is
    // painted a row below the character the editor is standing on, so `d`
    // deletes a character the caret is not drawn on.
    //
    // A row that is not on the page has no right answer — `rows_on_screen`
    // drops the last row when its reading would not fit — so the caret goes
    // to the bottom of what *was* drawn, which is where clamping would put
    // it anyway.
    let caret_row = on_screen
        .iter()
        .find(|(_, row)| {
            row.line == cursor_pos.line && row.index_in_line == cursor_pos.index_in_line
        })
        .or_else(|| on_screen.last())
        .map_or(0, |&(y, _)| y);
    // The lines the indent guides go on, by screen row (`[editor]
    // indent_guides`, code files only), read before the rows are spent:
    // a line's first row only.
    let guide_rows: Vec<(usize, usize)> = match config.editor.indent_guides && editor.writes_code()
    {
        // A wrapped line's later rows hold its words, not its indent.
        true => on_screen
            .iter()
            .filter(|(_, row)| row.starts_line())
            .map(|(y, row)| (*y, row.line))
            .collect(),
        false => Vec::new(),
    };
    // The display formulas drawn as their pictures, read before the rows are
    // spent; laid over the page once it is drawn.
    let maths_spots = match crate::maths::in_place_wanted(config) {
        true => maths_spots(editor, rope, measure, &on_screen),
        false => Vec::new(),
    };
    // **A side-by-side diff's tints** (#518): the old text's changes washed
    // with 朱, the new's with 綠, the words that changed a step louder; a
    // line moved unchanged in the quieter 藍 on both sides.
    let diff_wash = |d: &yumete_core::editor::DiffInk| match (d.moved, d.side) {
        (true, _) => crate::theme::Accent::Azure,
        (false, yumete_core::align::Side::Old) => crate::theme::Accent::Mark,
        (false, yumete_core::align::Side::New) => crate::theme::Accent::Green,
    };
    for (row_y, row) in on_screen {
        // **A filler row is page with nothing on it**: a faint ground beside
        // the lines the other column has, no number and no text.
        if row.filler {
            let band = match editor.number_fill() {
                true => ink.ground(yumete_config::rung::HEAD),
                false => ink.page(),
            };
            let ground = Style::default().bg(ink.at(yumete_config::rung::BAND));
            let room = text_area.width as usize + left;
            let line = Line::from(vec![
                Span::styled(" ".repeat(gutter), band),
                Span::styled(" ".repeat(room), ground),
            ]);
            lines.push(scrolled(line, gutter, left));
            continue;
        }
        let diff_ink = editor.diff_ink(row.line).filter(|d| d.changed);
        // The screen row it is drawn on, for a hover panel's places on it.
        let screen_y = text_area.y + row_y as u16;
        // Which palette this row is drawn off. Everything below asks `ink`, so
        // the whole of 焦點模式 is this one decision. The gutter goes with the
        // row: a line number is the row's own furniture, unlike the 縱書 number
        // band, which is the page's.
        let ink = match focus && row.line != cursor_line {
            true => stood_back,
            false => ink,
        };
        // **一行再長，一幀畫出來的也只有窗口那麼寬。**
        //
        // `:view-wrap` (off) 把一段變成一行，而一行四十兆的檔上把**整整兩千萬個
        // 字符**拷成一個 `String`、再拆成一個 `Vec<char>`，底下每一道樣式都在那上面
        // 走一遍的話，一幀要十幾秒——慢的不是檔有多大，是這一行有多長。
        //
        // 窗口右邊之外的東西本來就不畫（`scrolled` 砍掉左邊 `left` 格，右邊由
        // ratatui 截掉），所以只取夠畫的那一截。上限放得很寬——一格一個字符算，
        // 再加一千個——於是正常的稿子一行都碰不到它，碰到的只有這一種。
        let keep = (left + page) * 2 + 1024;
        let row_end = row.end.min(row.start + keep);
        // 截了的那一行就不再是「走到行尾」的那一行：行尾那一格的光標與選區在
        // 屏幕外面，畫出來會多一格反白。
        let ends_line = row.ends_line && row_end == row.end;
        let text: String = rope.slice(row.start..row_end).to_string();
        let mut spans = Vec::new();
        if gutter > 0 {
            // A continuation row carries no number: the number belongs to the
            // paragraph, and repeating it down a wrapped paragraph would read as
            // several paragraphs of the same number.
            // 診斷那一欄（若有）在最左，號碼那一條從它右邊開始。
            let numbers = gutter - problem_gutter;
            let label = if row.starts_line() {
                gutter_text(row.line, cursor_line, numbers, mode, Some(row.line) == tail)
            } else {
                " ".repeat(numbers)
            };
            // A rung, not `DIM`: several terminals ignore DIM outright, and a
            // line number that is the same colour as the writing is worse than
            // no line number.
            let band = match editor.number_fill() {
                true => ink.ground(yumete_config::rung::HEAD),
                false => ink.page(),
            };
            // 朱 on the number of the row the current hit is on. **The number
            // is kept** — an arrow in its place would take away the one thing
            // the gutter is for, which is saying *which* line; a coloured
            // number says both at once and costs no column.
            // A line pinned beside its partner (`:diff-align`) says so on its
            // number, in the marker's ink; one still waiting is underlined.
            let pinned = row
                .starts_line()
                .then(|| editor.diff_anchor_at(row.line))
                .flatten();
            let band = match (hit_line == Some(row.line), lit(row.line)) {
                _ if pinned == Some(true) => band.fg(ink.marker()).add_modifier(Modifier::BOLD),
                _ if pinned == Some(false) => band
                    .fg(ink.marker())
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                (true, _) if row.starts_line() => band.fg(ink.mark()).add_modifier(Modifier::BOLD),
                (_, true) => band.fg(ink.text()),
                _ => band.fg(ink.furniture()),
            };
            // **helix 的五欄，照它的次序**（`GutterConfig::default`）：
            // 診斷、空、號碼、空、改動條。頭尾兩欄各一格，中間兩格空氣就是
            // `GUTTER_AIR` 本來留着的——所以散文稿一格都没多。
            //
            // 診斷只畫在段首那一列：它說的是「這一行」，而折行折出來的每一列並
            // 不是一行的開頭（同 `diff_mark` 裏剪口那一條理由）。
            if problem_gutter > 0 {
                match row
                    .starts_line()
                    .then(|| editor.problem_on_line(row.line))
                    .flatten()
                {
                    None => spans.push(Span::styled(" ", band)),
                    Some(severity) => {
                        spans.push(problem_cell(severity, ink, band));
                        // **The sign has every diagnostic of its line** in a
                        // hover panel; the lane has room for one mark.
                        crate::hover::offer(
                            Rect::new(text_area.x, screen_y, problem_gutter as u16, 1),
                            false,
                            |_| {
                                crate::hover::problem_words(
                                    editor.problems_here().iter().filter(|p| p.line == row.line),
                                )
                            },
                        );
                    }
                }
                spans.push(Span::styled(" ", band));
            }
            let head: String = label.chars().take(numbers - GUTTER_AIR + 1).collect();
            spans.push(Span::styled(head, band));
            // 貼着正文的那一格歸 git（改動條，#55/#298）。
            // Not in a side-by-side diff: the wash says it there.
            match (!editor.diff_in_view())
                .then(|| diff_mark(editor, &row))
                .flatten()
            {
                None => spans.push(Span::styled(" ", band)),
                Some(change) => {
                    spans.push(diff_cell(change, ink, band));
                    // **The bar has the text from before the change** in a
                    // hover panel; the cell has room for its colour.
                    crate::hover::offer(
                        Rect::new(text_area.x + gutter as u16 - 1, screen_y, 1, 1),
                        false,
                        |_| {
                            crate::hover::change_words(
                                editor
                                    .change_on(row.line)
                                    .map_or(&[], |run| run.was.as_slice()),
                            )
                        },
                    );
                }
            }
        }
        // The paragraph opens two squares in, the way a Chinese paragraph is
        // marked — and the blank line it replaces costs a whole row.
        let indent = measure.indent_of(
            row.line,
            &wrap::line_head(rope, row.line),
            usize::from(!row.starts_line()),
        );
        if indent > 0 {
            spans.push(indent_span(indent, editor, ink));
        }

        // Three layers, composed rather than fighting: Markdown sets the ink
        // and the weight, the word overlay and the selection set the ground.
        // Not an if/else where one wins, or a bold word inside a selection
        // would lose its bold and a heading its colour the moment the overlay
        // came on.
        let row_len = row_end - row.start;
        // **A tab is drawn as the cell it occupies** (#374). The editor counts
        // a tab as one cell — `grapheme_width` gives every ASCII byte one, and
        // the space it advances over is drawn beside it — but `unicode-width`
        // answers `None` for a control character, so ratatui laid the tab out
        // in *no* cell at all and the row came up one short of the column the
        // caret was told it was in. Replaced, never taken off: one character,
        // one cell, exactly as the grid replaces a wall below.
        // …and **every other control character is drawn as its picture**
        // (#398). A NUL left alone reaches the terminal as a NUL: the cell it
        // was charged for comes out blank, so a file with one in it looks like
        // a file with nothing there. Unicode has a block for exactly this —
        // `␀` `␁` … `␡`, one cell each, which is the cell the editor already
        // measured — so the byte stays in the buffer and gets a face on the
        // page. A lone `\r` is **not** among them: `wrap::line_text` takes it
        // off with the rest of the break, so it never reaches this row at all
        // — which is #395, and a different question (is it a line?).
        // **哪幾格本來是 tab**，下面要給它們和它們拉出來的那一段同一個底色。
        let mut tabs: Vec<usize> = Vec::new();
        let mut chars: Vec<char> = text
            .chars()
            .enumerate()
            .map(|(i, c)| match c {
                '\t' => {
                    tabs.push(i);
                    ' '
                }
                _ => yumete_cjk::control_picture(c).unwrap_or(c),
            })
            .collect();
        // …and **a combining mark with nothing to combine with gets a dotted
        // circle**, for the same reason and in the same cell the
        // editor had already charged it.
        yumete_cjk::show_orphan_marks(&mut chars);
        // The block grounds the whole row; the inline runs are patched onto it.
        // **The page is painted.** Until this line, the manuscript itself was
        // drawn with no colour at all — the terminal's own ink on the
        // terminal's own ground — while 墨香 dressed five panels around it. A
        // theme that does not own its ground cannot promise anything about
        // contrast, because every tint in it is measured against a colour the
        // editor has never seen.
        let block = blocks.get(row.line).copied();
        // A table's ground stops at its last `|` — unless it is inside a
        // `:::`, where the callout's own wash carries on to the edge under it.
        use yumete_core::markdown::Block as Blk;
        let table_in = match block {
            Some(Blk::Table { inside, .. }) => Some(inside),
            _ => None,
        };
        let row_is_a_table = matches!(table_in, Some(None));
        // Which callout this row is inside, whatever kind of block it is — the
        // fill below is the callout's, so a fence or a quote in a `:::` reaches
        // the edge the way the prose around it does (#468).
        let in_callout = match block {
            Some(Blk::Table { inside, .. })
            | Some(Blk::Quote { inside })
            | Some(Blk::Code { inside }) => inside,
            _ => None,
        };
        let ground = ink
            .page()
            .patch(block.and_then(|b| block_style(b, ink)).unwrap_or_default());
        // The fill behind a table inside a callout is the **callout's**, so the
        // block still reaches the edge as a block; the table's band is only
        // under the row itself.
        let fill = match in_callout {
            Some(callout) => ink
                .page()
                .patch(block_style(Blk::Container(callout), ink).unwrap_or_default()),
            None => ground,
        };
        // The row the current hit is on, banded — 「在哪一行」 answered before
        // you have found the word itself.
        //
        // Warning: **The fill takes it too** (#469). `fill` was snapshotted from
        // `ground` above and this line shadows `ground` alone, so without this
        // the band stops at the last character instead of crossing the row —
        // and with `ground = "terminal"`, where the band is the *only* thing
        // that ever gives `fill` a background, it is not drawn past the text
        // at all.
        let (ground, fill) = match hit_line == Some(row.line) {
            true => {
                let band = ink.ground(yumete_config::rung::BAND);
                (ground.patch(band), fill.patch(band))
            }
            false => (ground, fill),
        };
        // A changed line of a side-by-side diff, washed across the row.
        let (ground, fill) = match &diff_ink {
            Some(d) => {
                let wash = Style::default().bg(ink.washed(diff_wash(d)));
                (ground.patch(wash), fill.patch(wash))
            }
            None => (ground, fill),
        };
        // 焦點模式 has to name its ink out loud on a page that has none of its
        // own. With `[theme] ground = "terminal"` the page's style is empty on
        // purpose — the reader's palette — so standing a row back by swapping
        // palettes changes nothing that ever reaches a cell, and `:view-focus`
        // would be a silent no-op for everybody who gives the ground back while
        // the status line says 「焦點：開」. The 縱書 page does the same
        // (`vertical.rs`).
        let ground = match focus && row.line != cursor_line && ground.fg.is_none() {
            true => ground.fg(ink.text()),
            false => ground,
        };
        // 所見即所得: the markup comes off the page. It is dropped from what is
        // *drawn*, not from the buffer — and never on the construct the cursor
        // is in, so the cursor is never inside text that is not on the screen.
        let hide = editor.hidden_on_line(row.line);
        let drawn_runs = editor.drawn_runs_on_line(row.line);
        let start_in_line = row.start - rope.line_to_char(row.line);
        let shown: Vec<bool> = (0..chars.len())
            .map(|i| {
                let at = start_in_line + i;
                !hide.iter().any(|&(a, b)| at >= a && at < b)
            })
            .collect();
        // **Text on the page the file has no bytes for** (Feature #210): the
        // candidate being typed, a table's padding. Anchored at a column and
        // drawn before the character there, which is exactly where the measure
        // charged it — so the caret, `j` and the mouse land on the same cells.
        let runs: Vec<yumete_core::drawn::Run> = drawn_runs
            .iter()
            .filter(|run| {
                run.column >= start_in_line
                    && (run.column < start_in_line + chars.len()
                        || (ends_line && run.column == start_in_line + chars.len()))
            })
            .map(|run| yumete_core::drawn::Run {
                column: run.column - start_in_line,
                text: run.text.clone(),
                ink: run.ink,
            })
            .collect();
        // A rung back from the writing, the way a reading is set: it is *about*
        // the text and is not in it, and drawn text in the text's own ink reads
        // as something that has already been written. A note (#248) is further
        // back still and in the marker's ink: it is not a word of the
        // manuscript at all, it is the editor pointing at one.
        // Ink and weight rather than a ground, because a ground on this page
        // is the *reader's* mark — the selection, the 朱 wash, the cursor's
        // band — and what is drawn here is the editor's.
        let run_style = |kind: yumete_core::drawn::Ink| match kind {
            yumete_core::drawn::Ink::Note => ground.fg(ink.marker()),
            // 與源碼形態的 `[^1]` 同一個墨色（`Kind::Footnote`），所以開不開
            // `:render` 看着是同一件東西，只是換了個寫法。
            yumete_core::drawn::Ink::Footnote => ground.fg(ink.mark()),
            // A tab is the one drawn thing with nothing written in it: what
            // shows it is the ground (#374).
            yumete_core::drawn::Ink::Tab => ground.bg(ink.at(yumete_config::rung::BAND)),
            // On the word marks' ground: it is one of them.
            yumete_core::drawn::Ink::DiffBreak => match &diff_ink {
                Some(d) => ground.bg(ink.vcs(diff_wash(d))),
                None => ground.fg(ink.quiet()),
            },
            _ => ground.fg(ink.quiet()),
        };
        // What the *measure* was told, which is one answer per anchor: the
        // widths have to be the ones the wrap and the click map counted.
        let flat: Vec<(usize, String)> = yumete_core::drawn::flat(&runs);

        let mut styles = vec![ground; chars.len()];
        // Warning: **A table's ground starts at its first `|` as well** (#472). The
        // right edge was trimmed to the last wall and the left was not, so a
        // table indented inside a list item wore a two-cell tab sticking out
        // to the left of it. The indent is the list's, not the table's.
        if row_is_a_table {
            // What is under a table is the page, or the callout it sits in —
            // `fill` is the table's own band here, which is the thing being
            // trimmed away.
            let under = match in_callout {
                Some(_) => fill,
                None => ink.page(),
            };
            let indent = chars.iter().take_while(|c| c.is_whitespace()).count();
            for style in styles.iter_mut().take(indent) {
                *style = under;
            }
        }
        // **一個 tab 的八格是同一塊。**
        //
        // 一個 tab 在這裏是**一格真字符 ＋ 一段畫出來的空白**（`tab_stops_on_line`），
        // 而那一段有自己的底色（`Ink::Tab`），真字符那一格若走頁面的底色，八格裏
        // 七格一個色、第八格另一個色，看着像畫錯了。
        //
        // 只給**拉出過那一段**的 tab 上色：表格拿 tab 當分隔符的時候它就是一堵牆，
        // 不拉空白，也不該有底色（見 `Editor::wall_columns`）。
        for &at in &tabs {
            let pulled = runs
                .iter()
                .any(|r| r.ink == yumete_core::drawn::Ink::Tab && r.column == at);
            if let (true, Some(style)) = (pulled, styles.get_mut(at)) {
                *style = run_style(yumete_core::drawn::Ink::Tab);
            }
        }
        // Where a `==highlight==` covers this row, in this row's own indices,
        // so the cell ground below can step around it.
        //
        // **The run, not the colour.** 「The ground here is already `wash`」
        // would be the wrong test: `wash` has three painters — a highlight, a
        // `::: danger` container, and the current search hit — so a `|` table
        // inside a callout would have every character of every row already
        // washed, the cell ground skipped on all of them, and the mode drawing
        // nothing at all.
        let mut highlighted: Vec<(usize, usize)> = Vec::new();

        if show_markup {
            let start_in_line = row.start - rope.line_to_char(row.line);
            let runs = match &marked {
                Some((line, runs)) if *line == row.line => runs,
                _ => {
                    // Inside a fence or a page's metadata nothing is markup;
                    // colouring `**` there misreports what the file says.
                    let block = blocks.get(row.line).copied().unwrap_or_default();
                    marked = Some((row.line, editor.markup_line_in(row.line, block)));
                    &marked.as_ref().unwrap().1
                }
            };
            for run in runs
                .iter()
                .filter(|r| r.kind == yumete_core::markdown::Kind::Highlight)
            {
                let a = run.start.saturating_sub(start_in_line);
                let b = run.end.saturating_sub(start_in_line).min(chars.len());
                highlighted.push((a.min(b), b));
            }
            // A Typst manuscript takes its colours from its syntax tree;
            // everything else, and Typst where the tree does not speak, from
            // the markup runs.
            let colours = tree_colours(editor, row.line, ink);
            let painted = colours.as_deref().unwrap_or(runs);
            // A line of a code body has the block's code ink under it, and
            // what the tree leaves uncoloured there is writing — the `第` of
            // `[第#n卷]` — so it starts from the page's ink.
            if colours.is_some()
                && matches!(
                    blocks.get(row.line),
                    Some(yumete_core::markdown::Block::Code { .. })
                )
            {
                for style in styles.iter_mut() {
                    *style = style.fg(ink.text());
                }
            }
            for run in painted {
                let a = run.start.saturating_sub(start_in_line);
                let b = run.end.saturating_sub(start_in_line).min(chars.len());
                // Patched onto the block's ground rather than replacing it, so
                // a bold word inside a `::: warning` keeps both.
                for (i, style) in styles.iter_mut().enumerate().take(b).skip(a.min(b)) {
                    let ch = chars.get(i).copied();
                    *style = style.patch(markup_style_at(run, painted, i + start_in_line, ch, ink));
                }
            }
            for (a, b, tag) in
                comment_tag_styles(|| rope.line(row.line).chars().collect(), painted, ink)
            {
                let (a, b) = (
                    a.saturating_sub(start_in_line),
                    b.saturating_sub(start_in_line).min(chars.len()),
                );
                wash(&mut styles, (a, b), tag);
            }
            // A list item's `-` or `3.` in the theme's colour: a borrowed
            // theme's, or 墨香's gold.
            let item = matches!(
                blocks.get(row.line),
                Some(yumete_core::markdown::Block::Item { .. })
            );
            let colour = ink
                .pinned(|p| p.list_mark)
                .or_else(|| ink.prose(|p| p.list_mark));
            if item && start_in_line == 0 {
                let line: String = chars.iter().collect();
                if let (Some(at), Some(color)) = (list_mark(&line), colour) {
                    // A task's box is part of its marker. Not in a
                    // borrowed theme, whose own rules have no colour for it.
                    let boxed: String = line.chars().skip(at.end).take(4).collect();
                    let end = match ink.borrowed() {
                        false if matches!(boxed.as_str(), " [ ]" | " [x]" | " [X]") => at.end + 4,
                        _ => at.end,
                    };
                    for style in styles.iter_mut().take(end).skip(at.start) {
                        *style = style.fg(color);
                    }
                }
            }
            // …and a quotation's `>`, which Zed colours apart from its words.
            let quoted = matches!(
                blocks.get(row.line),
                Some(yumete_core::markdown::Block::Quote { .. })
            );
            if quoted && start_in_line == 0 && ink.borrowed() {
                if let Some(color) = ink.pinned(|p| p.quote_mark) {
                    let lead = chars
                        .iter()
                        .take_while(|c| matches!(c, ' ' | '\t' | '>'))
                        .count();
                    for (c, style) in chars.iter().zip(styles.iter_mut()).take(lead) {
                        if *c == '>' {
                            *style = style.fg(color);
                        }
                    }
                }
            }
        }

        // **The input's own colours** (`ye --pager`), over the page's and
        // under everything the reader asked for since: the selection, the
        // search hits and the caret are laid after this.
        let inked = buffer.input_ink_on_line(row.line);
        if !inked.is_empty() {
            let start_in_line = row.start - rope.line_to_char(row.line);
            for run in inked {
                let a = run.start.saturating_sub(start_in_line);
                let b = run.end.saturating_sub(start_in_line).min(chars.len());
                for style in styles.iter_mut().take(b).skip(a.min(b)) {
                    *style = input_ink_style(&run.ink, *style, ink.page());
                }
            }
        }

        // **A wiki name is underlined with dots** (#287, §5.8.4): told apart
        // from a link's solid line by shape, which survives any theme. The
        // cells ask for it with a modifier bit only `backend::Dotted` reads.
        let wiki = editor.wiki_marks_on_line(row.line);
        let wiki_color = editor.wiki_mark() == yumete_core::wiki::Mark::Color;
        if !wiki.is_empty() {
            let start_in_line = row.start - rope.line_to_char(row.line);
            // Inside a link the link wins; the core leaves those names out
            // (`Editor::wiki_marks_on_line`).
            for &(a, b) in &wiki {
                let a = a.saturating_sub(start_in_line);
                let b = b.saturating_sub(start_in_line).min(chars.len());
                for style in styles.iter_mut().take(b).skip(a.min(b)) {
                    *style = match wiki_color {
                        true => style.fg(ink.gold()),
                        false => style.add_modifier(Modifier::UNDERLINED | crate::backend::DOTTED),
                    };
                }
            }
        }

        // Warning: **Not `&& !has_selection`** (#450). That would put the overlay
        // out on **every paragraph on the screen** the moment anything was
        // selected — and in this editor a motion *is* a selection, so holding
        // `w` down would make the whole page flash: 選到單字 (a bare cursor, no
        // selection) it comes back, 選到多字詞 it goes out again, once a
        // keystroke.
        //
        // There is nothing to avoid. The selection's own ground is painted
        // further down, **after** this, and patched over whatever is here — so
        // the cells it covers never show a word tint, and the cells it does
        // not cover have no reason to lose one.
        if show_segmentation {
            let page_bg = ink.page().bg;
            let page_fg = ink.page().fg;
            // Tint each word with an alternating background (Feature #24). The
            // words are the paragraph's, sliced to this row, so a word split by
            // a wrap keeps one colour across the break.
            let words = match &segmented {
                Some((line, words)) if *line == row.line => words,
                _ => {
                    segmented = Some((row.line, editor.segment_line(row.line)));
                    &segmented.as_ref().unwrap().1
                }
            };
            let start_in_line = row.start - rope.line_to_char(row.line);
            let visible =
                |&&(a, b): &&(usize, usize)| b > start_in_line && a < start_in_line + row_len;
            // Which word of the paragraph the row opens on, so the two colours
            // keep alternating across the break instead of restarting.
            // The word's index *in the paragraph* picks its colour, so the two
            // keep alternating across a wrap instead of restarting each row.
            for (n, &(a, b)) in words.iter().enumerate().filter(|(_, w)| visible(w)) {
                // One tint, every other word, and bare page between: the pair
                // of tints it replaces differed by *temperature* at 1.04 and
                // 1.07 against the ground, so one read as the ground and the
                // other as a stain.
                if n % 2 != 0 {
                    continue;
                }
                let a = a.saturating_sub(start_in_line);
                let b = (b - start_in_line).min(chars.len());
                for style in styles.iter_mut().take(b).skip(a.min(b)) {
                    match mark {
                        // Only where nothing has already claimed the ground. A
                        // word tint is the quietest of the three layers — it
                        // must not rub out a `==highlight==`, which exists *to
                        // be* a ground, nor a container's own colour. The page
                        // itself is not a claim: every style on the row starts
                        // from it since the paper is painted, and reading
                        // that as taken would leave the overlay with
                        // nowhere it is allowed to draw.
                        WordMark::Tint => {
                            if style.bg.is_none() || style.bg == page_bg {
                                *style = style.bg(ink.word());
                            }
                        }
                        // The other ink asks the opposite question: the ground
                        // is left alone — a highlight or a container keeps it —
                        // and the *writing* takes the mark.
                        //
                        // Warning: **Whatever colour it already has, stepped back**
                        // (#461). Drawing only where the writing is plain, so a
                        // link's 藍 or a heading's 金 is not rubbed out, would
                        // leave a link four lines long with no word boundaries
                        // in it at all. Stepping the colour that is there keeps
                        // the colour *and* the boundary.
                        WordMark::Ink => {
                            let from = style.fg.or(page_fg).unwrap_or(ink.text());
                            *style = style.fg(ink.marked(from, yumete_config::rung::WORD_INK));
                        }
                        // The same question again, answered with hue instead
                        // of weight (#501) — see [`Ink::word_hue`].
                        WordMark::Color => {
                            let from = style.fg.or(page_fg).unwrap_or(ink.text());
                            // `None` where the writing already has a colour of
                            // its own — a heading's 金, a link's 藍. See
                            // [`Ink::word_hue`].
                            if let Some(hue) = ink.word_hue(from) {
                                *style = style.fg(hue);
                            }
                        }
                        // **Nothing on the writing at all**: a rule under the
                        // word, and bare line between. 橫排 can underline the
                        // whole word because the break between two runs of it
                        // *is* the boundary; 縱書 cannot (there a continuous
                        // underline is one tick per character), so that page
                        // marks each word's last cell instead.
                        // Warning: **Never on a cell that is underlined already.** A
                        // link's underline is its own and it wins: 「链接就是用
                        // 链接颜色 overwrite 掉分词下划线」. Composing the two was
                        // tried (the table-band-over-a-callout trick) and came
                        // out `#002857` — a black line on a dark page.
                        WordMark::Line if !style.add_modifier.contains(Modifier::UNDERLINED) => {
                            *style = style
                                .add_modifier(Modifier::UNDERLINED)
                                .underline_color(ink.word_rule());
                        }
                        WordMark::Line => {}
                    }
                }
            }
        }

        // Past the measure, tinted. Information even with soft wrap on: it
        // says this row has run past the length the writer wants a sentence to
        // be, which is what somebody breaking long ones by hand is looking for.
        if tint_past > 0 {
            // Warning: **一個 `char` 一個樣式，而寬度是字簇的**（#422）：`cells_per_char`
            // 把字簇的格數記在它第一個 `char` 上，後面那幾個記 0。逐字加的話，一行
            // 上每有一個 `Warning: `，尺子就往後挪一格。
            let cells = yumete_cjk::cells_per_char(&chars);
            let mut column = 0;
            for i in 0..chars.len() {
                if column >= tint_past {
                    styles[i] = styles[i].bg(ink.at(yumete_config::rung::BAND));
                }
                column += cells[i];
            }
        }

        // The cell first, so that everything louder — the selection, the hit —
        // still goes over it.
        if let Some((from, to)) = cell {
            if to > row.start && from < row_end {
                let a = from.saturating_sub(row.start).min(chars.len());
                let b = to.saturating_sub(row.start).min(chars.len());
                // **The cell is the two walls, and nothing in between** (#407).
                // A `HEAD` ground under the selection's `SELECTION` is one
                // rung apart at the paper end — far enough to measure and not
                // far enough to read, so the selection made by `w` could not be
                // told from the cell. Which cell you are in is said by a
                // *mark* — the two walls, in the one colour on the page that is
                // not a quantity of ink — and the only thing using a ground is
                // the selection.
                let gold = Style::default().fg(ink.gold());
                for edge in [a.checked_sub(1), (b < styles.len()).then_some(b)] {
                    if let Some(style) = edge.and_then(|i| styles.get_mut(i)) {
                        *style = style.patch(gold);
                    }
                }
            }
        }

        // 次選區墊在主選區之前。不變式保證它們不重疊，所以這個次序眼下看不出分別；
        // 寫成這樣是因為「主選區壓在最上面」是這一族唯一不許被推翻的次序。
        let reach = row.start + row_len + usize::from(ends_line);
        let mut break_cell = "";
        // **A cursor on the line break is drawn there** (as helix
        // draws it): one blank cell after the row, as the primary selection's
        // break is. Cut off at the row's last character, `C` from the end of
        // a line would make a cursor nobody sees.
        // The end of the file is such a place too, on its last row.
        let row_end_at = row.start + row_len;
        let ends_file = row_end_at == rope.len_chars();
        for &(from, to) in secondary.iter().chain(&flashed) {
            if to > row.start && from < reach {
                let a = from.saturating_sub(row.start).min(row_len);
                let b = (to - row.start).min(row_len);
                wash(&mut styles, (a, b), sel_style);
            }
            if (ends_line || ends_file) && from <= row_end_at && to > row_end_at {
                break_cell = " ";
            }
        }

        // The selection's ground goes over everything, because it is the answer
        // to "what would an edit take" and nothing may obscure that.
        if has_selection && sel_end > row.start && sel_start < reach {
            let a = sel_start.saturating_sub(row.start).min(row_len);
            let b = (sel_end - row.start).min(row_len);
            wash(&mut styles, (a, b), sel_style);
            if ends_line && sel_end > row.start + row_len {
                break_cell = " ";
            }
            // **A flash over the selection is drawn reversed**: helix's `y`
            // leaves the text selected, and the selection's ground over the
            // selection's ground would show nothing.
            for &(from, to) in &flashed {
                let (from, to) = (from.max(sel_start), to.min(sel_end));
                if from < to && to > row.start && from < reach {
                    let a = from.saturating_sub(row.start).min(row_len);
                    let b = (to - row.start).min(row_len);
                    for style in styles.iter_mut().take(b).skip(a) {
                        *style = ink.reversed(*style);
                    }
                }
            }
        }

        // The reading goes above the row it reads — pushed after the row's
        // own spans are styled, because it is placed by the columns the row
        // is actually drawn in.
        let drawn = Drawn {
            chars: &chars,
            shown: &shown,
            flat: &flat,
        };
        // **The bar at the top of the page** (#379), filled from the *first*
        // row of the table the page is showing — the numbers and the names have
        // to stand over the columns as that row draws them, so they are placed
        // by the same `Drawn` and the same lead the row itself is placed by.
        // Anything else and the bar names one column while pointing at another.
        if head.is_some_and(|bar| bar.height > 0) && bar_lines.is_none() {
            let cells = editor.table_cells_on_line(row.line);
            if !cells.is_empty() {
                let start_in_line = row.start - rope.line_to_char(row.line);
                let lead = gutter + indent;
                let names = editor.table_headings();
                // **The pinned copy wears what the real header wears** (#477).
                // The bar is the table's own top two rows brought up the page,
                // and it was drawn on the page in furniture grey while the row
                // it stands for is banded at 第 82 檔 in 金 — so a scrolled
                // table's header read as something floating outside the table
                // rather than the top of it.
                let head_ground = match table_row_depth(0) {
                    Some(depth) => Style::default().bg(ink.over(ink.paper(), depth)),
                    None => ink.page(),
                };
                let above = Above {
                    ink,
                    ground: head_ground,
                    gutter,
                    drawn,
                    lead,
                };
                bar_lines = Some((
                    labels_line(&cells, |i| (i + 1).to_string(), above, start_in_line),
                    labels_line(
                        &cells,
                        |i| names.get(i).cloned().unwrap_or_default(),
                        Above {
                            ground: head_ground.fg(ink.gold()),
                            ..above
                        },
                        start_in_line,
                    ),
                ));
            }
        }
        // **Whether** the row is bought is `row_has_reading`'s answer and only
        // its own — `rows_on_screen` spends the screen row off that same
        // function, and the mouse, the scroll and the caret are all placed by
        // it. `reading_line` says *what* goes in the row it bought. Asking the
        // second one whether the row exists drifts the whole page up a row
        // whenever the two disagree, and they disagree twice: a ruby group the
        // wrap cut in half is drawn over the row its base **begins** on, so the
        // tail row buys a reading nobody will draw; and 疏排's row of air is
        // only reached when the line has no ruby at all, so `:view-margin always` over a
        // line that does have some loses its air row too.
        if row_has_reading(editor, rope, &row) {
            // Warning: **The row above belongs to the block below it** (#464). This
            // took the page's own ground, and a `:::` with a table in it was
            // cut in half: the 列號 row over the table came out page-coloured,
            // a bare stripe straight across the callout. A reading over a line
            // of a quote had the same hole.
            //
            // Not the table's band, though — that one belongs to the row
            // itself, and a ruler wearing it would read as another row of the
            // table.
            // A plain table's ruler sits on the page — the table's own band
            // belongs to its rows, and a ruler wearing it reads as one. Inside
            // a callout it is a line of the callout like any other, and the
            // wash has to run under the numbers as well as past them: half a
            // row of page is a notch cut in the box (#468).
            let over = match row_is_a_table {
                true => ink.page(),
                false => fill,
            };
            let above = Above {
                ink,
                ground: over,
                gutter,
                drawn,
                lead: gutter + indent,
            };
            let mut reading = reading_line(editor, above, rope, &row)
                .unwrap_or_else(|| Line::from(Span::styled("", over)));
            if over.bg.is_some() {
                reading.spans.push(Span::styled(
                    " ".repeat(text_area.width as usize + left),
                    over,
                ));
            }
            lines.push(scrolled(reading, gutter, left));
        }

        // **別的那幾處命中，墊在最底下一層**——站着的那一處畫在它之後，所以蓋
        // 在它上面。兩層的次序就是它們的要緊程度。
        //
        // The selection's copies wear the same ground: both say 「this too」.
        // None of them overlaps a selection, so this layer coming after the
        // selection's hides nothing.
        //
        // The words a side-by-side diff marks go under them all: they are
        // the page's, and the reader's marks are laid over the page.
        if let Some(d) = &diff_ink {
            // `vcs`, as the change popup's words: on a row already washed,
            // `short_wash` is too near that ground to be told from it.
            let mark = Style::default().bg(ink.vcs(diff_wash(d)));
            for range in &d.marks {
                let a = range.start.saturating_sub(start_in_line).min(chars.len());
                let b = range.end.saturating_sub(start_in_line).min(chars.len());
                wash(&mut styles, (a, b), mark);
            }
        }
        for (from, to) in search_marks.iter().chain(&copies) {
            if *to > row.start && *from < row_end {
                let a = from.saturating_sub(row.start).min(chars.len());
                let b = to.saturating_sub(row.start).min(chars.len());
                wash(&mut styles, (a, b), faint_style);
            }
        }

        // **The Unicode alarm** (#252): the cell after a hidden
        // control, and a space that is not a space. Under the hits, which
        // the reader asked for.
        if config.editor.unicode_alarm {
            for i in yumete_core::alarm::cells(&chars) {
                if let Some(style) = styles.get_mut(i) {
                    *style = style.patch(alarm_style);
                }
            }
        }

        // …and the hit itself, over everything else on the row.
        if let Some((from, to)) = hit {
            if to > row.start && from < row_end {
                let a = from.saturating_sub(row.start).min(chars.len());
                let b = (to.saturating_sub(row.start)).min(chars.len());
                wash(&mut styles, (a, b), hit_style);
            }
        }

        // …and 配對的那一半，一格金（見上面 `partner` 那一段）。擺在最後：它只改
        // 墨色，而它上面每一層改的都是底色——所以朱底的命中、選區那一塊都還在，
        // 只有那一個括號的字變成金的。
        if let Some(mate) = partner.filter(|&m| m >= row.start && m < row_end) {
            if let Some(style) = styles.get_mut(mate - row.start) {
                *style = style.fg(ink.gold());
            }
        }

        // **Whitespace marks** (`[editor] whitespace`): a blank cell takes the
        // glyph, in the indent guide's faint ink, and nothing else — its
        // ground, the caret's place, the wrap and the click map are as they
        // were. Set last, so the markup above read the row's own spaces. A
        // tab's glyph goes in the first cell of the space it opens (the
        // drawing in front of it), or in its own cell when it opens none.
        let mut marked_tabs: Vec<usize> = Vec::new();
        let mut swaps: Vec<(usize, char)> = Vec::new();
        if blank_marks.show != yumete_core::whitespace::Show::Off {
            for at in blank_marks.on(rope, row.line, row.start, row.start + chars.len()) {
                let i = at - row.start;
                if chars.get(i) != Some(&' ') || !shown[i] {
                    continue;
                }
                let pulled = || {
                    runs.iter()
                        .any(|r| r.ink == yumete_core::drawn::Ink::Tab && r.column == i)
                };
                match tabs.contains(&i) {
                    true if pulled() => {
                        marked_tabs.push(i);
                        continue;
                    }
                    true => swaps.push((i, blank_marks.tab)),
                    false => swaps.push((i, blank_marks.space)),
                }
                styles[i] = styles[i].fg(ink.rule());
            }
        }
        let chars: std::borrow::Cow<[char]> = match swaps.is_empty() {
            true => std::borrow::Cow::Borrowed(&chars),
            false => {
                let mut swapped = chars.clone();
                for (i, glyph) in swaps {
                    swapped[i] = glyph;
                }
                std::borrow::Cow::Owned(swapped)
            }
        };

        // Coalesce the per-character styles into as few spans as the row needs,
        // leaving out what is not on the page.
        let mut at = 0;
        let mut gi = 0;
        loop {
            while gi < runs.len() && runs[gi].column <= at {
                if runs[gi].ink == yumete_core::drawn::Ink::Tab
                    && marked_tabs.contains(&runs[gi].column)
                {
                    let rest: String = runs[gi].text.chars().skip(1).collect();
                    let style = run_style(runs[gi].ink).fg(ink.rule());
                    spans.push(Span::styled(format!("{}{rest}", blank_marks.tab), style));
                    gi += 1;
                    continue;
                }
                // Padding inside the cell is part of the cell. Without this the
                // tint stops at the last character the file actually holds and
                // the column it is squaring up to stays bare — the one place
                // the drawing is *about* alignment is the one place it would
                // have looked ragged.
                // 格子沒有底色了（見上面那一段），所以補白也不必另算——它從
                // 前跟着格子的底走，好讓底色鋪滿對齊出來的那一截。
                let style = run_style(runs[gi].ink);
                spans.push(Span::styled(runs[gi].text.clone(), style));
                gi += 1;
            }
            if at >= chars.len() {
                break;
            }
            let style = styles[at];
            let mut to = at + 1;
            while to < chars.len()
                && styles[to] == style
                && shown[to] == shown[at]
                && runs.get(gi).is_none_or(|run| run.column != to)
            {
                to += 1;
            }
            // Warning: **一段不許斷在一個字的中間。**
            // 這一段是按**字符**切的，而分詞的着色也是按字符給的下標；一個詞的邊
            // 界落在基字和它的組合符號之間，那個符號就自己成了一段，而一段只有一
            // 個零寬符號**畫不出任何一格**——屏幕上 `が`（か＋U+3099）成了 `か`，
            // **換了一個字**，而稿子裏那兩個碼位都在。
            //
            // 往後吞掉後面那些零寬的，一段就總是整字整字的。
            while to < chars.len()
                && shown[to] == shown[at]
                && yumete_cjk::char_width(chars[to]) == 0
                && runs.get(gi).is_none_or(|run| run.column != to)
            {
                to += 1;
            }
            if shown[at] {
                let text: String = chars[at..to].iter().filter(|c| !c.is_control()).collect();
                spans.push(Span::styled(text, style));
            }
            at = to;
        }
        // **The line break, shown** (`:view-line-breaks`): the table's own `␊`,
        // in the gutter's ink, in the cell the break already owns — the one a
        // cursor resting on the break is drawn in, so a selection reaching
        // over it lights the mark. Drawn, never measured. **A row that fills
        // its width puts it in the cell past the page** — the scrollbar's
        // column, or the gap before the next page — where the caret after
        // that row stands too; with neither, the row goes without, since the
        // mark would have to cover the row's last character or push it onto a
        // row of its own, and the writing outranks the mark.
        // Not after a last line with no break, nor on a closed fold's line,
        // whose break is the fold's.
        let mark_break = editor.line_breaks()
            && ends_line
            && row.line + 1 < rope.len_lines()
            && !editor.fold_head(row.line);
        let fills = spans
            .iter()
            .map(|s| yumete_cjk::str_width(&s.content))
            .sum::<usize>()
            >= text_area.width as usize + left;
        let mark_style = |bare: bool| {
            let quiet = fill.fg(ink.furniture());
            if bare {
                quiet
            } else {
                quiet.patch(sel_style)
            }
        };
        match (mark_break, fills, break_cell.is_empty()) {
            (true, false, bare) => {
                spans.push(Span::styled(
                    yumete_cjk::LINE_FEED_PICTURE.to_string(),
                    mark_style(bare),
                ));
            }
            (true, true, bare) if past != PastThePage::Nothing => {
                breaks_past.push((
                    text_area.y + lines.len() as u16,
                    (!bare).then_some(sel_style),
                ));
            }
            (_, _, false) => spans.push(Span::styled(break_cell, sel_style)),
            _ => {}
        }
        // **helix's end-of-line diagnostic**: the loudest message
        // of the line, two cells after its last row, in the lane's ink, cut
        // with `…` at the edge. Drawn, never measured: the caret, `j` and the
        // mouse never meet it. Not on a closed fold's line, nor in a table.
        let mut said_after_the_line = false;
        if ends_line && !row_is_a_table && !editor.fold_head(row.line) {
            if let Some((severity, message)) = editor.problem_at_end_of(row.line) {
                let used: usize = spans
                    .iter()
                    .map(|s| yumete_cjk::str_width(&s.content))
                    .sum();
                let room = (text_area.width as usize + left).saturating_sub(used + 2);
                if room >= 3 {
                    let colour = match severity {
                        yumete_core::problem::Severity::Error => ink.mark(),
                        yumete_core::problem::Severity::Warn => ink.amber(),
                        yumete_core::problem::Severity::Note => ink.azure(),
                        yumete_core::problem::Severity::Hint => ink.furniture(),
                    };
                    let said = format!("  {}", elide(&message, room));
                    // **…and so has the message drawn after the line**, which
                    // is only the loudest, and cut at the edge.
                    let from = text_area.x + used.saturating_sub(left) as u16 + 2;
                    let wide = yumete_cjk::str_width(&said).saturating_sub(2) as u16;
                    let to = (from + wide).min(text_area.x + text_area.width);
                    crate::hover::offer(
                        Rect::new(from, screen_y, to.saturating_sub(from), 1),
                        false,
                        |_| {
                            crate::hover::problem_words(
                                editor.problems_here().iter().filter(|p| p.line == row.line),
                            )
                        },
                    );
                    // On the row's own ground, or a banded row has a hole.
                    spans.push(Span::styled(said, fill.fg(colour)));
                    said_after_the_line = true;
                }
            }
        }
        // **The cursor line's blame** (`:view-blame`): who last committed
        // the line, when and why, in the furniture's ink, two cells after its
        // last row. Whole, or cut inside the summary, or not at all: it never
        // takes a row of its own and never covers a character. A diagnostic
        // on the line speaks first.
        if ends_line && !said_after_the_line && !row_is_a_table && !editor.fold_head(row.line) {
            if let Some(blamed) = editor.blame_at_end_of(row.line) {
                let used: usize = spans
                    .iter()
                    .map(|s| yumete_cjk::str_width(&s.content))
                    .sum();
                let room = (text_area.width as usize + left).saturating_sub(used + 2);
                let now = yumete_core::blame::now();
                let whole = yumete_core::blame::words(blamed, now);
                // The name and the date are the least worth drawing.
                let least = yumete_cjk::str_width(&yumete_core::say!(
                    "blame.line",
                    blamed.author,
                    yumete_core::blame::ago(blamed.time, now),
                    "…"
                ));
                if room >= least {
                    let said = format!("  {}", elide(&whole, room));
                    let from = text_area.x + used.saturating_sub(left) as u16 + 2;
                    let wide = yumete_cjk::str_width(&said).saturating_sub(2) as u16;
                    let to = (from + wide).min(text_area.x + text_area.width);
                    crate::hover::offer(
                        Rect::new(from, screen_y, to.saturating_sub(from), 1),
                        false,
                        |_| crate::hover::blame_words(blamed),
                    );
                    spans.push(Span::styled(said, fill.fg(ink.furniture())));
                }
            }
        }
        // A row's ground runs its whole width, not just under its words: an
        // aside is a block on the page because it is a block on paper, and a
        // painted page is painted to the edge.
        //
        // Warning: **A table is the exception** (#460): its edge is the last `|`, not
        // the window's. A quote or a callout is a block *of the page* and takes
        // the page's width; a table is a shape **on** the page and has a width
        // of its own, so a band carried past its last wall paints page as if it
        // were table. 「表格的底色不需要延伸到整个页宽，而是表格宽度就可以了。」
        if fill.bg.is_some() && (!row_is_a_table || hit_line == Some(row.line)) {
            // A whole width of spaces, and the page truncates them. Working out
            // where the row ends and padding *exactly* the rest is one width
            // question too many: it asks `char_width`, while the columns are
            // dealt out by ratatui, and the two disagree about every East-Asian
            // ambiguous character (`—` `…` `▓`). One `——` in a fenced line and
            // the ground would stop two cells short of the edge. Over-filling
            // cannot be wrong: nothing is drawn past the area.
            // …plus what the sideways scroll will cut off the front of it, so a
            // scrolled row is still painted to the right edge.
            spans.push(Span::styled(
                " ".repeat(text_area.width as usize + left),
                fill,
            ));
        }
        if editor.showing_labels() {
            // `drawn_columns` 是「這個字在第幾格」的唯一答案——注音、列號問的
            // 都是它，標籤問的是同一件事，只是畫在行上而不是行上面。
            let column = drawn_columns(drawn, gutter + indent);
            let y = text_area.y + lines.len() as u16;
            for (at, label) in editor.labels_on_the_page() {
                if at < row.start || at >= row.start + row_len {
                    continue;
                }
                let Some(&cell) = column.get(at - row.start) else {
                    continue;
                };
                // 捲到左邊去了、或者落在行號欄上，就不畫——`scrolled` 留着行號
                // 欄、砍掉它後面 `left` 格。
                if cell < gutter + left {
                    continue;
                }
                label_cells.push((text_area.x + (cell - left) as u16, y, label.to_string()));
            }
        }
        lines.push(scrolled(Line::from(spans), gutter, left));
    }
    // `.style` paints the **whole area**, not only the rows there is writing
    // on: past the last line of a short file the page is still the page, and
    // 墨香's light page on a dark terminal made that half of the window black.
    frame.render_widget(
        Paragraph::new(with_room_for_wide_glyphs(lines)).style(ink.page()),
        text_area,
    );

    // **A display formula drawn in place** covers its own rows, the text's
    // columns only: the gutter keeps the block's line numbers. Centred in the
    // measure, the way a display formula is set on paper.
    if !maths_spots.is_empty() {
        let text = (text_area.width as usize).saturating_sub(gutter);
        let area = Rect {
            x: text_area.x + gutter as u16,
            y: text_area.y,
            width: text.min(width) as u16,
            height: text_area.height,
        };
        crate::maths::in_place(frame.buffer_mut(), ink, area, &maths_spots);
    }

    // **空手打開的那一屏**（照 vim 的開場）。
    //
    // Warning: **畫在正文裏，可它不是正文**——同 `gw` 的標籤，整頁畫完之後蓋上去。
    // 它不攔路、沒有要按的鍵：**打一個字就沒了**（`Editor::intro` 問的是「緩衝區
    // 還空着嗎」，所以不必誰去清它）。
    if editor.intro() {
        draw_the_intro(frame, editor, config, text_area);
    }

    if !label_cells.is_empty() {
        draw_labels(frame, label_cells, ink, text_area);
    }

    if let Some(bar) = head.filter(|bar| bar.height > 0) {
        draw_table_header(frame, bar, bar_lines, ink, gutter, left);
    }

    if tint_past > 0 {
        tint_the_margin(frame, text_area, gutter, tint_past, left, past, ink);
    }

    if !guide_rows.is_empty() {
        let at = Guides {
            area: text_area,
            gutter,
            left,
            cursor_line: peek.is_none().then_some(cursor_line),
        };
        draw_indent_guides(frame, editor, config, rope, &guide_rows, at, ink);
    }

    tint_the_rulers(frame, editor, config, text_area, gutter, left);

    // The `␊` of the rows that fill the page, in the cell past it.
    if past != PastThePage::Nothing {
        let x = text_area.x + text_area.width;
        let buf = frame.buffer_mut();
        for (y, selected) in breaks_past {
            if let Some(cell) = buf.cell_mut((x, y)) {
                // On the ground the cell has — the page, the margin's tint —
                // unless the selection reaches over the break.
                let quiet = Style::default().bg(cell.bg).fg(ink.furniture());
                let style = selected.map_or(quiet, |sel| quiet.patch(sel));
                cell.set_symbol(&yumete_cjk::LINE_FEED_PICTURE.to_string())
                    .set_style(style);
            }
        }
    }

    // The caret sits where the writing is, not where the source is — and
    // `wrap::position` is where that is decided, for the caret and for `j`
    // alike. Not worked out **again** here by subtracting the hidden width
    // from a column measured over the source: two derivations of one rule
    // agree about the caret and disagree about every motion, which is exactly
    // the shape this editor keeps getting wrong.
    // Clamped to the page: a caret resting past a row that exactly fills the
    // width would otherwise be drawn in the column after the last one.
    // Saturating: on a window a few columns wide `left` can pass the caret's
    // column, and the subtraction would overflow.
    // …or, with a cell past the page, in that cell: the measure opened no
    // row for it ([`Editor::caret_for_the_wrap`]).
    let x = (gutter + cursor_pos.column).saturating_sub(left).min(
        text_area
            .width
            .saturating_sub(u16::from(past == PastThePage::Nothing)) as usize,
    );
    let caret = (
        text_area.x + x as u16,
        // …in **screen** rows, taken off `on_screen` where the page itself
        // took them: a reading spends a row of its own above the row it
        // reads, and counting those again here is what put the caret on the
        // wrong row.
        text_area.y + caret_row.min(last_row) as u16,
    );
    // The first page answers anyway, where the caret was always clamped to,
    // so a single page behaves as it did; a later page only when it has it.
    let caret = match (caret_here, scrolls) {
        (true, _) | (false, true) => Some(caret),
        (false, false) => None,
    };
    (caret, next_page)
}
