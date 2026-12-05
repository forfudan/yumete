//! **A drawn frame as HTML that keeps the terminal's grid** (`--shot --html`,
//! `:shot html`, the docs site's examples, the release card).
//!
//! The frame is not handed to the browser as text to lay out. Each cell that
//! shows something becomes an element placed by its column and given its
//! width in cells, so the browser's font and line breaking have no say in
//! where anything goes: a 漢字 is two cells wide because the editor drew it
//! two cells wide, and a glyph the font draws wider or narrower moves nothing.
//!
//! ```html
//! <div class="yumete-shot" role="img" aria-label="the rows as text"
//!      style="--cols:64;--rows:16;--ground:#181A1D"><div>
//! <div class="row"><b style="--x:0;--w:64;background:#181A1D"></b>
//!   <span style="color:#D2CEC4"><i style="--x:3;--w:2">春</i>…</span>
//!   <span style="color:#5C5F66"><i class="bx" style="--x:20"><b class="d"></b><b class="r"></b></i></span></div>
//! …</div></div>
//! ```
//!
//! * The root carries the size (`--cols`, `--rows`), the page's ground, and
//!   the rows as plain text in `aria-label`, so a screen reader reads words.
//! * A row is a layer of background runs (`b`, consecutive cells of one
//!   colour, every column covered exactly once) under spans of one ink whose
//!   `i` are the cells: `--x` the column, `--w` the width when it is not one.
//! * A box-drawing character is not written at all: its cell is marked `bx`
//!   and holds one `b` per arm (`l` `r` `u` `d`, `h` heavy; `kx` `ky`
//!   dashed across or down with `--n` dashes; `a` with `dr` `dl` `ur` `ul`
//!   the turn of a rounded corner, before its arms), and [`CSS`] draws the
//!   arms from the middle of the cell to its edges, so lines join across cells
//!   and rows. A cell with a double line holds its bars already placed (`s`),
//!   so the two lines meet as corners and junctions. A block element
//!   (█ ▀ ▄ ▌ ▐, eighths, quadrants, shades) is marked `bk` and holds its
//!   rectangles.
//! * An East Asian Ambiguous character the editor drew in one cell (`…`,
//!   `·`) is marked `n`: a CJK font draws it two cells wide, so the sheet
//!   gives it a Latin monospace, as a terminal with a Latin font first does.
//! * A character the editor gave a second cell (a private-use 字根 always, an
//!   Ambiguous one under `ambiguous_width = "wide"`) is one cell of width two,
//!   the pad beside it left out; a private-use one is marked `p` for the font
//!   that has the 字根.
//! * Colours are the bytes the renderer produced; a cell that names an
//!   indexed colour is `var(--ansi-N, fallback)`.
//!
//! No build stamp: the picture is the page and nothing else.

use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use std::fmt::Write as _;

/// The sheet that draws the grid. One file for every place a shot is shown.
pub const CSS: &str = include_str!("shot.css");

/// The frame with the sheet in front of it: a page a browser can open alone.
pub fn standalone(buffer: &Buffer) -> String {
    format!("<style>\n{CSS}</style>\n{}", grid(buffer))
}

/// [`standalone`] without its sheet, for a page that links [`CSS`] once.
pub fn without_sheet(html: &str) -> &str {
    match html.split_once("</style>\n") {
        Some((_, rest)) if html.starts_with("<style>") => rest,
        _ => html,
    }
}

/// Arms of the box-drawing characters U+2500–257F, by code point: up, down,
/// left, right as `0` none, `1` light, `2` heavy, `3` double; then the number
/// of dashes for a dashed line, or `a` for a rounded corner. Empty for the
/// diagonals, which are left to the font.
const ARMS: [&str; 128] = [
    "0011", "0022", "1100", "2200", "00113", "00223", "11003", "22003", // U+2500
    "00114", "00224", "11004", "22004", "0101", "0102", "0201", "0202", // U+2508
    "0110", "0120", "0210", "0220", "1001", "1002", "2001", "2002", // U+2510
    "1010", "1020", "2010", "2020", "1101", "1102", "2101", "1201", // U+2518
    "2201", "2102", "1202", "2202", "1110", "1120", "2110", "1210", // U+2520
    "2210", "2120", "1220", "2220", "0111", "0121", "0112", "0122", // U+2528
    "0211", "0221", "0212", "0222", "1011", "1021", "1012", "1022", // U+2530
    "2011", "2021", "2012", "2022", "1111", "1121", "1112", "1122", // U+2538
    "2111", "1211", "2211", "2121", "2112", "1221", "1212", "2122", // U+2540
    "1222", "2221", "2212", "2222", "00112", "00222", "11002", "22002", // U+2548
    "0033", "3300", "0103", "0301", "0303", "0130", "0310", "0330", // U+2550
    "1003", "3001", "3003", "1030", "3010", "3030", "1103", "3301", // U+2558
    "3303", "1130", "3310", "3330", "0133", "0311", "0333", "1033", // U+2560
    "3011", "3033", "1133", "3311", "3333", "0101a", "0110a", "1010a", // U+2568
    "1001a", "", "", "", "0010", "1000", "0001", "0100", // U+2570
    "0020", "2000", "0002", "0200", "0012", "1200", "0021", "2100", // U+2578
];

/// The inside of a box-drawing cell, or `None` when the font draws it.
fn box_arms(symbol: &str) -> Option<String> {
    let mut chars = symbol.chars();
    let c = chars.next()?;
    if chars.next().is_some() || !('\u{2500}'..='\u{257F}').contains(&c) {
        return None;
    }
    let code = ARMS[c as usize - 0x2500].as_bytes();
    if code.is_empty() {
        return None;
    }
    let weight = |w: u8| match w {
        b'2' => " h",
        _ => "",
    };
    let mut out = String::new();
    match code.get(4) {
        Some(b'a') => {
            let corner = match (code[0], code[1], code[2], code[3]) {
                (b'0', _, b'0', _) => "dr",
                (b'0', _, _, b'0') => "dl",
                (_, b'0', b'0', _) => "ur",
                _ => "ul",
            };
            let _ = write!(out, "<b class=\"a {corner}\"></b>");
            for (arm, &w) in ["u", "d", "l", "r"].iter().zip(code) {
                if w != b'0' {
                    let _ = write!(out, "<b class=\"{arm}\"></b>");
                }
            }
        }
        Some(&n) => {
            let (way, w) = match code[0] {
                b'0' => ("kx", code[2]),
                _ => ("ky", code[0]),
            };
            let _ = write!(
                out,
                "<b class=\"{way}{}\" style=\"--n:{}\"></b>",
                weight(w),
                n as char
            );
        }
        None if code.contains(&b'3') => out = double_lines(code),
        None => {
            for (arm, &w) in ["u", "d", "l", "r"].iter().zip(code) {
                if w != b'0' {
                    let _ = write!(out, "<b class=\"{arm}{}\"></b>", weight(w));
                }
            }
        }
    }
    Some(out)
}

/// **A cell with a double line**, as bars placed one by one (`s`).
///
/// A double line is two lines a line apart either side of the middle, and
/// where two of them meet the inner and the outer line of a corner have
/// different lengths: in ╔ the outer pair runs from the far side of the
/// corner, the inner pair from its near side. Where a double line crosses
/// another (╦ ╬), the line on the side the other arrives from is cut and the
/// line opposite runs through. A single line meeting a double one reaches the
/// line on its own side when the double line passes through (╤), and the far
/// line when it turns (╒).
fn double_lines(code: &[u8]) -> String {
    let has = |i: usize| code[i] != b'0';
    let (u, d, l, r) = (has(0), has(1), has(2), has(3));
    let weight = |a: u8, b: u8| if a != b'0' { a } else { b };
    let (across, down) = (weight(code[2], code[3]), weight(code[0], code[1]));
    let mut out = String::new();
    for (offset, from, to) in lines_along(l, r, across, u, d, down) {
        // A pixel into the next cell, as every horizontal line does.
        let left = from.map_or("0".to_string(), |k| {
            format!("calc(50% + {}*var(--line))", k - 0.5)
        });
        let right = to.map_or("-1px".to_string(), |k| {
            format!("calc(50% - {}*var(--line))", k + 0.5)
        });
        let top = format!("calc(50% + {}*var(--line))", offset - 0.5);
        let _ = write!(
            out,
            "<b class=\"s\" style=\"left:{left};right:{right};top:{top};height:var(--line)\"></b>"
        );
    }
    for (offset, from, to) in lines_along(u, d, down, l, r, across) {
        let top = from.map_or("0".to_string(), |k| {
            format!("calc(50% + {}*var(--line))", k - 0.5)
        });
        // A pixel into the row below, as every vertical line does.
        let bottom = to.map_or("-1px".to_string(), |k| {
            format!("calc(50% - {}*var(--line))", k + 0.5)
        });
        let left = format!("calc(50% + {}*var(--line))", offset - 0.5);
        let _ = write!(
            out,
            "<b class=\"s\" style=\"top:{top};bottom:{bottom};left:{left};width:var(--line)\"></b>"
        );
    }
    out
}

/// The lines along one axis of a box cell: its offset from the middle and
/// where it starts and ends, in lines from the middle (`None` is the cell's
/// edge). `back` and `ahead` are the arms on this axis (left and right, or up
/// and down), `side` and `other` the arms across it, before and after.
fn lines_along(
    back: bool,
    ahead: bool,
    weight: u8,
    side: bool,
    other: bool,
    across: u8,
) -> Vec<(f64, Option<f64>, Option<f64>)> {
    if !back && !ahead {
        return Vec::new();
    }
    let crossing_double = across == b'3';
    if weight != b'3' {
        // One line, reaching into a double line across it.
        let reach = match (crossing_double, side && other) {
            (false, _) => (0.0, 0.0),
            (true, true) => (-1.0, 1.0),
            (true, false) => (1.0, -1.0),
        };
        return vec![match (back, ahead) {
            (true, true) => (0.0, None, None),
            (true, false) => (0.0, None, Some(reach.0)),
            _ => (0.0, Some(reach.1), None),
        }];
    }
    let step = if crossing_double { 1.0 } else { 0.0 };
    let mut lines = Vec::new();
    for (offset, near, far) in [(-1.0, side, other), (1.0, other, side)] {
        match (back, ahead) {
            (true, true) if near && crossing_double => {
                lines.push((offset, None, Some(-1.0)));
                lines.push((offset, Some(1.0), None));
            }
            (true, true) => lines.push((offset, None, None)),
            (true, false) => {
                let end = if near {
                    -step
                } else if far {
                    step
                } else {
                    0.0
                };
                lines.push((offset, None, Some(end)));
            }
            _ => {
                let start = if near {
                    step
                } else if far {
                    -step
                } else {
                    0.0
                };
                lines.push((offset, Some(start), None));
            }
        }
    }
    lines
}

/// The inside of a block-element cell (U+2580–259F), or `None` when the font
/// draws it. Each rectangle says what part of the cell it leaves out.
fn block_parts(symbol: &str) -> Option<String> {
    let mut chars = symbol.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let eighths = |n: u32| format!("{}%", f64::from(8 - n) * 12.5);
    const UL: &str = "right:50%;bottom:50%";
    const UR: &str = "left:50%;bottom:50%";
    const LL: &str = "right:50%;top:50%";
    const LR: &str = "left:50%;top:50%";
    let parts: Vec<String> = match c {
        '\u{2580}' => vec!["bottom:50%".into()],
        '\u{2581}'..='\u{2588}' => vec![format!("top:{}", eighths(c as u32 - 0x2580))],
        '\u{2589}'..='\u{258F}' => vec![format!("right:{}", eighths(0x2590 - c as u32))],
        '\u{2590}' => vec!["left:50%".into()],
        '\u{2591}' => vec!["opacity:.25".into()],
        '\u{2592}' => vec!["opacity:.5".into()],
        '\u{2593}' => vec!["opacity:.75".into()],
        '\u{2594}' => vec!["bottom:87.5%".into()],
        '\u{2595}' => vec!["left:87.5%".into()],
        '\u{2596}' => vec![LL.into()],
        '\u{2597}' => vec![LR.into()],
        '\u{2598}' => vec![UL.into()],
        '\u{2599}' => vec![UL.into(), LL.into(), LR.into()],
        '\u{259A}' => vec![UL.into(), LR.into()],
        '\u{259B}' => vec![UL.into(), UR.into(), LL.into()],
        '\u{259C}' => vec![UL.into(), UR.into(), LR.into()],
        '\u{259D}' => vec![UR.into()],
        '\u{259E}' => vec![UR.into(), LL.into()],
        '\u{259F}' => vec![UR.into(), LL.into(), LR.into()],
        _ => return None,
    };
    Some(
        parts
            .iter()
            .map(|p| match p.as_str() {
                "top:0%" => "<b></b>".to_string(),
                p => format!("<b style=\"{p}\"></b>"),
            })
            .collect(),
    )
}

fn hex(c: Option<Color>, fallback: &str) -> String {
    match c {
        Some(Color::Rgb(r, g, b)) => format!("#{r:02X}{g:02X}{b:02X}"),
        Some(Color::Indexed(i)) => format!("var(--ansi-{i}, {fallback})"),
        _ => fallback.to_string(),
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// How a run of cells is inked: colour, weight, slant, and the rule under it.
#[derive(PartialEq)]
struct Ink {
    fg: String,
    bold: bool,
    italic: bool,
    /// The underline's colour and whether it is dotted (a wiki name).
    under: Option<(String, bool)>,
}

impl Ink {
    fn style(&self) -> String {
        let mut s = format!("color:{}", self.fg);
        if self.bold {
            s.push_str(";font-weight:600");
        }
        if self.italic {
            s.push_str(";font-style:italic");
        }
        if let Some((colour, _)) = &self.under {
            let _ = write!(s, ";--uc:{colour}");
        }
        s
    }
}

/// The frame as the positioned grid described at the top of this module.
pub fn grid(buffer: &Buffer) -> String {
    grid_with(buffer, &yumete_cjk::needs_a_second_cell)
}

/// [`grid`], told which characters the editor gave a second cell.
fn grid_with(buffer: &Buffer, second_cell: &dyn Fn(char) -> bool) -> String {
    let (cols, rows) = (buffer.area.width, buffer.area.height);
    // The terminal's own default, for a cell that names no colour of its own.
    // A picture has no terminal, so it says what the theme's page says.
    let ground = hex(buffer[(0, rows.saturating_sub(1))].style().bg, "#111111");
    let mut lines: Vec<String> = Vec::new();
    let mut body = String::new();
    for y in 0..rows {
        let mut text = String::new();
        let mut runs: Vec<(String, u16, u16)> = Vec::new();
        let mut cells = String::new();
        let mut open: Option<Ink> = None;
        let mut x = 0;
        while x < cols {
            let cell = &buffer[(x, y)];
            let symbol = cell.symbol();
            text.push_str(symbol);
            // A wide glyph owns the cell beside it, which the backend keeps
            // as a blank; the step is the renderer's width, as in the text form.
            let mut w = (yumete_cjk::drawn_width(symbol).max(1) as u16).min(cols - x);
            let style = cell.style();
            // **The editor's own second cell**: a private-use 字根, or an
            // Ambiguous character under `ambiguous_width = "wide"`, is followed
            // by a pad the renderer does not know is part of it. Stepping by the
            // renderer's width would give the glyph one cell and a blank.
            let mut chars = symbol.chars();
            let one = chars.next().filter(|_| chars.next().is_none());
            let padded = w == 1
                && x + 1 < cols
                && one.is_some_and(second_cell)
                && buffer[(x + 1, y)].symbol() == " "
                && buffer[(x + 1, y)].style().bg == style.bg;
            if padded {
                w = 2;
            }
            let private = one.is_some_and(yumete_cjk::is_private_use);
            let fg = hex(style.fg, "#DDDDDD");
            let bg = hex(style.bg, &ground);
            let (fg, bg) = match style.add_modifier.contains(Modifier::REVERSED) {
                true => (bg, fg),
                false => (fg, bg),
            };
            match runs.last_mut() {
                Some((colour, at, width)) if *colour == bg && *at + *width == x => *width += w,
                _ => runs.push((bg, x, w)),
            }
            // The rule a 分詞 separator draws (#501) and a wiki name's dots
            // (#287) are styles, not characters, so an underlined blank is
            // still drawn.
            let under = style.add_modifier.contains(Modifier::UNDERLINED).then(|| {
                (
                    hex(style.underline_color, &fg),
                    style.add_modifier.contains(crate::backend::DOTTED),
                )
            });
            if !symbol.trim().is_empty() || under.is_some() {
                let ink = Ink {
                    fg,
                    bold: style.add_modifier.contains(Modifier::BOLD),
                    italic: style.add_modifier.contains(Modifier::ITALIC),
                    under,
                };
                if open.as_ref() != Some(&ink) {
                    if open.is_some() {
                        cells.push_str("</span>");
                    }
                    let _ = write!(cells, "<span style=\"{}\">", ink.style());
                    open = Some(ink);
                }
                let class = box_arms(symbol)
                    .map(|arms| ("bx", arms))
                    .or_else(|| block_parts(symbol).map(|parts| ("bk", parts)));
                let rule = match open.as_ref().and_then(|i| i.under.as_ref()) {
                    Some((_, true)) => "u o",
                    Some((_, false)) => "u",
                    None => "",
                };
                // An Ambiguous character in one cell: a font that draws it narrow.
                let font = match (
                    private,
                    class.is_none() && w == 1 && yumete_cjk::is_ambiguous(symbol),
                ) {
                    (true, _) => "p",
                    (false, true) => "n",
                    (false, false) => "",
                };
                let classes = [class.as_ref().map_or("", |(c, _)| *c), font, rule]
                    .iter()
                    .filter(|c| !c.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" ");
                let class_attr = match classes.is_empty() {
                    true => String::new(),
                    false => format!(" class=\"{classes}\""),
                };
                let wide = match w {
                    1 => String::new(),
                    w => format!(";--w:{w}"),
                };
                let inside = match &class {
                    Some((_, inside)) => inside.clone(),
                    None => escape(symbol),
                };
                let _ = write!(cells, "<i{class_attr} style=\"--x:{x}{wide}\">{inside}</i>");
            }
            x += w;
        }
        if open.is_some() {
            cells.push_str("</span>");
        }
        body.push_str("<div class=\"row\">");
        for (colour, at, width) in &runs {
            let _ = write!(
                body,
                "<b style=\"--x:{at};--w:{width};background:{colour}\"></b>"
            );
        }
        body.push_str(&cells);
        body.push_str("</div>\n");
        lines.push(text.trim_end().to_string());
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let label = escape(&lines.join("\n"))
        .replace('"', "&quot;")
        .replace('\n', "&#10;");
    format!(
        "<div class=\"yumete-shot\" role=\"img\" aria-label=\"{label}\" \
         style=\"--cols:{cols};--rows:{rows};--ground:{ground}\"><div>\n{body}</div></div>\n"
    )
}

/// The grid with `label` for a reader in place of its rows as text: a
/// sentence on what the picture shows, which a screen reader can use and a
/// grid of box lines read out cell by cell is not.
pub fn with_label(html: &str, label: &str) -> String {
    let key = "aria-label=\"";
    let Some(at) = html.find(key).map(|at| at + key.len()) else {
        return html.to_string();
    };
    let end = html[at..].find('"').map_or(html.len(), |n| at + n);
    format!(
        "{}{}{}",
        &html[..at],
        escape(label).replace('"', "&quot;"),
        &html[end..]
    )
}

/// **What is wrong with a shot's grid**, empty when nothing is: every row
/// covers its `--cols` exactly once with background runs, no cell runs past
/// the edge or over another, and every box-drawing character became arms
/// rather than a glyph. For the tests here and for the docs' pictures.
pub fn faults(html: &str) -> Vec<String> {
    let attr = |s: &str, name: &str| -> Option<u32> {
        let at = s.find(&format!("--{name}:"))? + name.len() + 3;
        s[at..]
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    };
    let mut faults = Vec::new();
    let (Some(cols), Some(rows)) = (attr(html, "cols"), attr(html, "rows")) else {
        return vec!["no --cols or --rows on the root".to_string()];
    };
    let drawn: Vec<&str> = html
        .lines()
        .filter(|l| l.starts_with("<div class=\"row\">"))
        .collect();
    if drawn.len() as u32 != rows {
        faults.push(format!("{} rows drawn, --rows is {rows}", drawn.len()));
    }
    for (n, row) in drawn.iter().enumerate() {
        let mut next = 0;
        for run in row.split("<b style=\"--x:").skip(1) {
            let run = format!("--x:{run}");
            let (x, w) = (attr(&run, "x").unwrap_or(0), attr(&run, "w").unwrap_or(0));
            if x != next {
                faults.push(format!("row {n}: a run starts at {x}, not {next}"));
            }
            next = x + w;
        }
        if next != cols {
            faults.push(format!("row {n}: the runs add up to {next}, not {cols}"));
        }
        let mut end = 0;
        for cell in row.split("<i").skip(1) {
            let (x, w) = (attr(cell, "x").unwrap_or(0), attr(cell, "w").unwrap_or(1));
            if x < end {
                faults.push(format!("row {n}: the cell at {x} overlaps the one before"));
            }
            if x + w > cols {
                faults.push(format!("row {n}: the cell at {x} runs past the edge"));
            }
            end = x + w;
            let inside = cell
                .split_once('>')
                .map(|(_, rest)| rest)
                .unwrap_or_default();
            if cell.contains("class=\"bx") {
                if !inside.starts_with("<b class=") {
                    faults.push(format!("row {n}: the box cell at {x} has no arms"));
                }
            } else {
                let text = inside.split("</i>").next().unwrap_or_default();
                if text.chars().any(|c| box_arms(&c.to_string()).is_some()) {
                    faults.push(format!("row {n}: {text} at {x} is left to the font"));
                }
            }
        }
    }
    faults
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ratatui::layout::Rect;
    use ratatui::style::Style;

    /// [`faults`] finds none.
    pub(crate) fn check(html: &str) {
        let found = faults(html);
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    fn buffer(rows: &[&str]) -> Buffer {
        let width = rows
            .iter()
            .map(|r| yumete_cjk::drawn_width(r))
            .max()
            .unwrap_or(0) as u16;
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, rows.len() as u16));
        for (y, row) in rows.iter().enumerate() {
            buffer.set_string(
                0,
                y as u16,
                row,
                Style::default().fg(Color::Rgb(0xD2, 0xCE, 0xC4)),
            );
        }
        buffer
    }

    #[test]
    fn a_box_of_wide_characters_keeps_its_grid() {
        let frame = buffer(&["╭─春江─╮", "│潮水 ┃│", "╰══┄┄═╯"]);
        let html = grid(&frame);
        check(&html);
        assert!(html.contains("<i style=\"--x:2;--w:2\">春</i>"), "{html}");
        assert!(
            html.contains("<b class=\"a dr\"></b>"),
            "╭ is a rounded corner"
        );
        assert!(
            html.contains("<b class=\"u h\"></b><b class=\"d h\"></b>"),
            "┃ is heavy"
        );
        assert!(html.contains("<b class=\"s\" style="), "═ is double");
        assert!(
            html.contains("<b class=\"kx\" style=\"--n:3\"></b>"),
            "┄ is three dashes"
        );
        assert!(
            html.contains("aria-label=\"╭─春江─╮&#10;│潮水 ┃│&#10;╰══┄┄═╯\""),
            "{html}"
        );
    }

    #[test]
    fn blocks_are_drawn_and_diagonals_left_to_the_font() {
        let html = grid(&buffer(&["█▄▌╱"]));
        check(&html);
        assert!(
            html.contains("<i class=\"bk\" style=\"--x:0\"><b></b></i>"),
            "{html}"
        );
        assert!(
            html.contains("<b style=\"top:50%\"></b>"),
            "▄ is the lower half"
        );
        assert!(
            html.contains("<b style=\"right:50%\"></b>"),
            "▌ is the left half"
        );
        assert!(html.contains(">╱</i>"), "a diagonal is the font's");
    }

    /// A 字根 in the private-use area and an Ambiguous character the editor
    /// set wide each come with a pad: one cell two wide, the pad left out.
    #[test]
    fn a_character_the_editor_padded_is_one_cell_two_wide() {
        let html = grid(&buffer(&["\u{F766} 江"]));
        check(&html);
        assert!(
            html.contains("<i class=\"p\" style=\"--x:0;--w:2\">\u{F766}</i>"),
            "{html}"
        );
        assert!(html.contains("<i style=\"--x:2;--w:2\">江</i>"), "{html}");
        assert!(
            html.contains("aria-label=\"\u{F766}江\""),
            "the pad is not read out"
        );
        // Under `ambiguous_width = "wide"` the editor pads `─` and `…` too.
        let wide =
            |c: char| yumete_cjk::is_private_use(c) || yumete_cjk::is_ambiguous(&c.to_string());
        let html = grid_with(&buffer(&["─ ─ … a"]), &wide);
        check(&html);
        assert!(
            html.contains("<i class=\"bx\" style=\"--x:2;--w:2\">"),
            "a rule stays one line: {html}"
        );
        assert!(
            html.contains("<i style=\"--x:4;--w:2\">…</i>"),
            "no narrow font for a wide one: {html}"
        );
        // …and by default `…` is one cell, in a font that draws it narrow.
        let html = grid(&buffer(&["… a"]));
        assert!(
            html.contains("<i class=\"n\" style=\"--x:0\">…</i>"),
            "{html}"
        );
    }

    /// The placed bars of a double-line cell, horizontal ones first.
    fn bars(c: char) -> Vec<String> {
        let inside = box_arms(&c.to_string()).expect("a box character");
        inside
            .split("style=\"")
            .skip(1)
            .map(|b| b.split('"').next().unwrap_or_default().to_string())
            .collect()
    }

    /// The two lines of a double line meet as a corner: in ╔ the outer pair
    /// starts a line before the middle, the inner pair a line after; in ╦ the
    /// top line runs through and the one below is cut; ╬ is four corners.
    #[test]
    fn double_lines_meet_as_corners_and_junctions() {
        let corner = bars('╔');
        assert_eq!(corner.len(), 4, "{corner:?}");
        let starts = |bar: &str, with: &str| {
            assert!(bar.starts_with(with), "{bar} does not start with {with}")
        };
        starts(
            &corner[0],
            "left:calc(50% + -1.5*var(--line));right:-1px;top:calc(50% + -1.5*var(--line))",
        );
        starts(
            &corner[1],
            "left:calc(50% + 0.5*var(--line));right:-1px;top:calc(50% + 0.5*var(--line))",
        );
        starts(
            &corner[2],
            "top:calc(50% + -1.5*var(--line));bottom:-1px;left:calc(50% + -1.5*var(--line))",
        );
        starts(
            &corner[3],
            "top:calc(50% + 0.5*var(--line));bottom:-1px;left:calc(50% + 0.5*var(--line))",
        );
        let tee = bars('╦');
        assert_eq!(tee.len(), 5, "one through, two cut, two down: {tee:?}");
        starts(&tee[0], "left:0;right:-1px;");
        assert_eq!(bars('╬').len(), 8, "four corners");
        assert_eq!(bars('═').len(), 2);
        assert_eq!(bars('║').len(), 2);
        assert_eq!(
            bars('╠').len(),
            5,
            "two lines out, the left line through, the right one cut"
        );
        let html = grid(&buffer(&["╔═╦═╗", "║ ║ ║", "╠═╬═╣", "╚═╩═╝"]));
        check(&html);
    }

    #[test]
    fn a_label_replaces_the_rows() {
        let html = with_label(&grid(&buffer(&["╭─╮"])), "A \"box\" & more");
        assert!(
            html.contains("aria-label=\"A &quot;box&quot; &amp; more\" style="),
            "{html}"
        );
    }

    #[test]
    fn a_page_on_its_own_carries_its_sheet() {
        let page = standalone(&buffer(&["a"]));
        assert!(page.starts_with("<style>") && page.contains("container-type: inline-size"));
        assert!(without_sheet(&page).starts_with("<div class=\"yumete-shot\""));
        assert!(
            CSS.contains("LXGW WenKai Mono") && CSS.contains("monospace"),
            "the sheet names the 2:1 fonts"
        );
    }
}
