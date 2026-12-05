use super::*;

/// **The width a horizontal row folds at, and how much a page holds**, with
/// `:view-pages-horizontal` in it: one page's width, wrapping
/// even with wrap off, and every page's rows for `C-f`/`C-d`.
pub(crate) fn settle_the_pages(editor: &mut Editor, config: &Config, page: Rect) {
    let lines = editor.gutter_lines();
    let strips = horizontal_pages(editor, config, page);
    let first = strips.first().copied().unwrap_or(page);
    let gutter = gutter_in(first.width as usize, lines, numbers(editor, config), editor.has_a_problem_lane());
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
pub(crate) struct Guides {
    pub(crate) area: Rect,
    pub(crate) gutter: usize,
    pub(crate) left: usize,
    pub(crate) cursor_line: Option<usize>,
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
pub(crate) fn draw_indent_guides(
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
    let above = |line: usize| (line.saturating_sub(200)..line).rev().find_map(|l| leading_columns(rope, l, tab));
    let mut carried = rows.first().map_or(0, |&(_, line)| above(line).unwrap_or(0));
    let mut levels: Vec<(usize, usize, usize)> = Vec::with_capacity(rows.len());
    for &(y, line) in rows {
        if let Some(columns) = leading_columns(rope, line, tab) {
            carried = columns;
        }
        levels.push((y, line, carried));
    }
    // The cursor's block: its line's indent (a blank line's, the nearer of
    // the lines round it), and the lines on screen it runs over.
    let scope = at.cursor_line.filter(|_| config.editor.indent_guides_scope).and_then(|cursor| {
        let deep = leading_columns(rope, cursor, tab).or_else(|| {
            let below = (cursor + 1..rope.len_lines().min(cursor + 200)).find_map(|l| leading_columns(rope, l, tab));
            above(cursor).max(below)
        })?;
        let column = deep.checked_sub(width)? / width * width;
        let inside = |line: usize| leading_columns(rope, line, tab).is_none_or(|c| c >= deep);
        let first = levels.first()?.1;
        let last = levels.last()?.1;
        let from = (first..=cursor).rev().take_while(|&l| inside(l)).last().unwrap_or(cursor);
        let to = (cursor..=last).take_while(|&l| inside(l)).last().unwrap_or(cursor);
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
            let Some(cell) = buf.cell_mut((x as u16, y)) else { continue };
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
        let gutter = gutter_in(w, lines, numbers(editor, config), editor.has_a_problem_lane());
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
    let (Some(_), true, true, Some(first)) = (editor.measure(), editor.centre(), folds, strips.first()) else {
        return strips;
    };
    let lines = editor.current_buffer().line_count();
    let gutter = |w: u16| gutter_in(w as usize, lines, numbers(editor, config), editor.has_a_problem_lane());
    let text = editor.wrap_for((first.width as usize).saturating_sub(gutter(first.width)));
    let widths: Vec<u16> = strips
        .iter()
        .map(|s| s.width.min(u16::try_from(gutter(s.width) + text).unwrap_or(u16::MAX)))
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
    let gutter = gutter_in(half as usize, lines, numbers(editor, config), editor.has_a_problem_lane());
    let text = editor.wrap_for((half as usize).saturating_sub(gutter));
    let width = half.min(u16::try_from(gutter + text).unwrap_or(u16::MAX)).max(1);
    let used = 2 * width + PAGE_GAP;
    let x = rect.x + match editor.centre() {
        true => centred_margin(rect.width, used),
        false => 0,
    };
    let right = x + width + PAGE_GAP;
    vec![
        Rect::new(x, rect.y, width, rect.height),
        // The right column keeps the window's right edge, as the last page
        // of a spread does: the cells past its measure are its own page, not
        // a strip of margin tint between the text and the scrollbar. Both
        // fold at the left column's width (`settle_the_pages`).
        Rect::new(right, rect.y, (rect.x + rect.width).saturating_sub(right).max(width), rect.height),
    ]
}

/// A side-by-side diff's window less the row its titles stand in.
pub(crate) fn diff_body(rect: Rect) -> Rect {
    match rect.height > 1 {
        true => Rect { y: rect.y + 1, height: rect.height - 1, ..rect },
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
pub(crate) fn row_has_reading(editor: &Editor, rope: &yumete_core::Rope, row: &wrap::Row) -> bool {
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
pub(crate) fn maths_spots(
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
            let most: usize = (block.first..=block.last).map(|l| wrap::row_count_in_line(rope, l, measure)).sum();
            let head = WrapAnchor { line: block.first, index_in_line: 0 };
            let mut below_first = Vec::new();
            let mut y = 0usize;
            for (n, row) in wrap::rows_from(rope, head, measure, most).into_iter().enumerate() {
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
pub(crate) struct Drawn<'a> {
    pub(crate) chars: &'a [char],
    pub(crate) shown: &'a [bool],
    pub(crate) flat: &'a [(usize, String)],
}

/// Where each of a row's characters is drawn, in cells from the left edge of
/// the page — the gutter and the paragraph's indent included — with one more
/// entry past the end for where the row stops.
///
/// **The one answer to「which cell is this character in」**, for everything
/// placed above a row rather than on it: a reading over its own 字, a column
/// number over its own column. The markup that came off the page and the drawn
/// text that was never in the file have both moved every character after them.
pub(crate) fn drawn_columns(drawn: Drawn, lead: usize) -> Vec<usize> {
    let Drawn {
        chars,
        shown,
        flat,
    } = drawn;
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
pub(crate) struct Above<'a> {
    pub(crate) ink: crate::theme::Palette,
    pub(crate) ground: Style,
    pub(crate) gutter: usize,
    pub(crate) drawn: Drawn<'a>,
    pub(crate) lead: usize,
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
pub(crate) fn labels_line(
    cells: &[(usize, usize)],
    label: impl Fn(usize) -> String,
    above: Above<'_>,
    start_in_line: usize,
) -> Option<Line<'static>> {
    let Above { ink, ground, gutter, drawn, lead } = above;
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
pub(crate) fn reading_line(
    editor: &Editor,
    above: Above<'_>,
    rope: &yumete_core::Rope,
    row: &wrap::Row,
) -> Option<Line<'static>> {
    let Above { ink, drawn, lead, .. } = above;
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
            true => group.reading_of(&text).replace(yumete_core::ruby::SPLIT, " "),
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
pub(crate) fn indent_span(indent: usize, editor: &Editor, ink: crate::theme::Palette) -> Span<'static> {
    use yumete_core::zong::IndentHint;
    match editor.indent_hint() {
        IndentHint::None => Span::styled(" ".repeat(indent), ink.page()),
        IndentHint::Colour => Span::styled(
            " ".repeat(indent),
            ink.ground(yumete_config::rung::BAND),
        ),
        IndentHint::Symbol => {
            let mark = editor.indent_symbol().to_string();
            let width = yumete_cjk::str_width(&mark).min(indent);
            let text = format!("{mark}{}", " ".repeat(indent.saturating_sub(width)));
            Span::styled(text, ink.page().fg(ink.rule()))
        }
    }
}
