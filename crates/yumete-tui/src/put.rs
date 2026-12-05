use super::*;

/// `text` with the characters a terminal would *obey* taken out.
///
/// **A manuscript is data, not instructions.** A file can contain `\x1b]0;…\x07`
/// as easily as it can contain 「他抬頭」, and every one of those bytes handed
/// to the terminal verbatim would mean a title bar rewritten by opening a
/// file, text hidden behind an SGR run, and on a terminal with a permissive
/// OSC 52 handler, a clipboard written by a page that was only ever
/// *displayed*.
///
/// Removing them costs nothing on the page, which is why this is the whole fix:
/// a control character measures zero cells ([`yumete_cjk::char_width`]), so
/// every column, caret, wrap and click map already places the row as though it
/// were not there. Newlines never reach a row, and tabs are expanded upstream.
///
/// Borrowed when the text is clean, which is every row of every real
/// manuscript.
pub(crate) fn drawable(text: &str) -> std::borrow::Cow<'_, str> {
    match text.contains(|c: char| c.is_control()) {
        false => std::borrow::Cow::Borrowed(text),
        true => std::borrow::Cow::Owned(text.chars().filter(|c| !c.is_control()).collect()),
    }
}

/// [`put_text`], with the line's **Markdown set in its own inks**.
///
/// One copy of a loop that the float (`panel.rs`), the 文檔 rows in the
/// sidebar, and 百科 all need, so a fix lands in all three at once.
///
/// Warning: **逐格算樣式，不是順着往下切。** `spans` 交出來的是**嵌套**的：一行
/// 標題先壓一條蓋住整行的 `Heading`，行內的構造再壓上去。順着切的話 `was` 已經
/// 走到行尾而下一段從行中開始，`chars[尾..中]` 是反向區間，Rust 當場 panic。逐格
/// 算順帶把「內層蓋外層」也畫對了——`a.patch(b)` 是 b 蓋 a，所以底色與這一行的
/// 基本墨色在前，標記的墨色蓋在上面。
pub(crate) fn put_marked_text(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    text: &str,
    base: Style,
    ink: crate::theme::Palette,
) -> u16 {
    let mut chars: Vec<char> = text.chars().collect();
    let (mut styles, shown) = read_styles(&chars, text, base, ink);
    let mut keep = shown.iter();
    chars.retain(|_| *keep.next().unwrap_or(&true));
    let mut keep = shown.iter();
    styles.retain(|_| *keep.next().unwrap_or(&true));
    put_styled(buf, x, y, limit, &chars, &styles, base)
}

/// **A line of Markdown as it is read**: the style of each character over
/// `base`, and which of the characters are drawn.
///
/// **The marks are not drawn.** This is text to read, with no cursor in it,
/// so nothing has to stay on the screen to be edited: the marks have done
/// their work once the words have their ink. A heading's hashes go too, with
/// the space after them, since its weight already says what it is.
fn read_styles(
    chars: &[char],
    text: &str,
    base: Style,
    ink: crate::theme::Palette,
) -> (Vec<Style>, Vec<bool>) {
    let spans = yumete_core::markdown::spans(text);
    let styles = run_styles(chars, &spans, base, ink);
    let mut shown = vec![true; chars.len()];
    let mut hide = |from: usize, to: usize| {
        for one in shown.iter_mut().take(to).skip(from) {
            *one = false;
        }
    };
    for (from, to) in yumete_core::markdown::hidden(&spans, None) {
        hide(from, to);
    }
    for span in spans
        .iter()
        .filter(|s| s.kind == yumete_core::markdown::Kind::HeadingMark)
    {
        let space = chars
            .iter()
            .skip(span.end)
            .take_while(|c| c.is_whitespace())
            .count();
        hide(span.start, span.end + space);
    }
    (styles, shown)
}

/// One row of a folded line of Markdown: the words of the row without their
/// marks, and the ink Markdown gives each character, to lay over the row's
/// own ([`put_inked`]).
#[derive(Default, Clone)]
pub(crate) struct ReadRow {
    pub text: String,
    pub inks: Vec<Style>,
    /// The row holds the first character of [`read_rows`]' `accent`.
    pub accent: bool,
}

/// **A line of Markdown folded to `width` for reading.**
///
/// The line is read whole and folded after: a run of code or bold that goes
/// over a fold has its ink on both rows and its marks on neither, and a
/// heading is a heading on every row it takes. The marks take no room, so a
/// row holds as many words as fit, as on the page.
pub(crate) fn marked_rows(text: &str, width: usize, ink: crate::theme::Palette) -> Vec<ReadRow> {
    read_rows(text, width, ink, None, None)
}

/// [`marked_rows`] for a line that may be a server's code
/// ([`yumete_core::lsp::CodeLine`]): such a line is not Markdown — nothing in a
/// code block is markup — but code in its grammar's colours, the colours the
/// page gives that language, with the backticks round it not drawn.
///
/// `accent` is a part of the line, in its own characters, set on the
/// selection's ground and in bold over whatever ink it has (the signature's
/// parameter being filled, [`crate::panel::Panel::accent`]).
pub(crate) fn read_rows(
    text: &str,
    width: usize,
    ink: crate::theme::Palette,
    code: Option<&yumete_core::lsp::CodeLine>,
    accent: Option<(usize, usize)>,
) -> Vec<ReadRow> {
    let chars: Vec<char> = text.chars().collect();
    let (mut styles, shown): (Vec<Style>, Vec<bool>) = match code {
        Some(code) => {
            let styles = run_styles(&chars, &code.spans, Style::default(), ink);
            (
                styles,
                (0..chars.len())
                    .map(|i| code.from <= i && i < code.to)
                    .collect(),
            )
        }
        None => read_styles(&chars, text, Style::default(), ink),
    };
    if let Some((from, to)) = accent {
        let over = Style::default()
            .bg(ink.selection())
            .add_modifier(Modifier::BOLD);
        for style in styles.iter_mut().take(to.min(chars.len())).skip(from) {
            *style = style.patch(over);
        }
    }
    let mut hidden: Vec<(usize, usize)> = Vec::new();
    for (i, _) in shown.iter().enumerate().filter(|(_, shown)| !**shown) {
        match hidden.last_mut() {
            Some((_, to)) if *to == i => *to = i + 1,
            _ => hidden.push((i, i + 1)),
        }
    }
    yumete_core::wrap::line_rows_hiding(text, width, &hidden)
        .into_iter()
        .map(|(from, to)| {
            let drawn = (from.min(chars.len())..to.min(chars.len())).filter(|&i| shown[i]);
            ReadRow {
                text: drawn.clone().map(|i| chars[i]).collect(),
                inks: drawn.map(|i| styles[i]).collect(),
                accent: accent.is_some_and(|(at, _)| from <= at && at < to),
            }
        })
        .collect()
}

/// [`put_text`] for a row of [`marked_rows`]: `inks` over `base`, one for
/// each character of `text`.
pub(crate) fn put_inked(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    text: &str,
    inks: &[Style],
    base: Style,
) -> u16 {
    let chars: Vec<char> = text.chars().collect();
    let styles: Vec<Style> = (0..chars.len())
        .map(|i| base.patch(inks.get(i).copied().unwrap_or_default()))
        .collect();
    put_styled(buf, x, y, limit, &chars, &styles, base)
}

/// **The style of each character of a line, from the line's runs**: `base`,
/// with the ink of every run the character is in laid over it, the inner
/// over the outer.
///
/// Warning: **逐格算樣式，不是順着往下切。** `spans` 是**嵌套**的：一行標題先壓一條
/// 蓋住整行的 `Heading`，行內的構造再壓上去。順着切的話上一段已經走到行尾而
/// 下一段從行中開始，那是反向區間。
pub(crate) fn run_styles(
    chars: &[char],
    spans: &[yumete_core::markdown::Span],
    base: Style,
    ink: crate::theme::Palette,
) -> Vec<Style> {
    let mut styles = vec![base; chars.len()];
    for span in spans {
        let (lo, hi) = (span.start.min(chars.len()), span.end.min(chars.len()));
        for (i, one) in styles.iter_mut().enumerate().take(hi).skip(lo) {
            *one = one.patch(markup_style_at(span, spans, i, chars.get(i).copied(), ink));
        }
    }
    styles
}

/// [`put_text`] for characters that each have a style: neighbours of one
/// style are drawn as one run.
pub(crate) fn put_styled(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    chars: &[char],
    styles: &[Style],
    base: Style,
) -> u16 {
    let mut at = x;
    let mut was = 0usize;
    while was < chars.len() {
        let one = styles[was];
        let mut end = was + 1;
        while end < chars.len() && styles[end] == one {
            end += 1;
        }
        let run: String = chars[was..end].iter().collect();
        at = put_text(buf, at, y, limit, &run, one);
        was = end;
    }
    if chars.is_empty() {
        at = put_text(buf, at, y, limit, "", base);
    }
    at
}

/// **The runs of a Markdown file's first lines, and the ink each line starts
/// from, as its page has them**: for the picker's preview.
///
/// Blocks are read from the top, as the page reads them, because a fence
/// opened above decides what a line is: a `#` inside a fence is the code's,
/// and front matter is not markup. A fence's lines get the runs of their own
/// grammar when the fence names one, and its two fence lines the ink of a
/// mark. The marks of a run are left in the line: this is the file as it is
/// written, with nothing to hide them for.
pub(crate) fn markdown_runs(
    lines: &[String],
    ink: crate::theme::Palette,
) -> Vec<(Vec<yumete_core::markdown::Span>, Style)> {
    use yumete_core::markdown::{self, Block, Kind, Span};
    let mut scanner = markdown::BlockScanner::new();
    let blocks: Vec<Block> = lines
        .iter()
        .map(|line| scanner.feed(line, line.len()))
        .collect();
    let whole = |line: &str, kind: Kind| {
        vec![Span {
            start: 0,
            end: line.chars().count(),
            kind,
            construct: 0,
            depth: 0,
        }]
    };
    // A fence line: which character it is made of, how many, and what follows.
    let fence = |line: &str| -> Option<(char, usize, String)> {
        let trimmed = line.trim_start();
        let mark = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let count = trimmed.chars().take_while(|&c| c == mark).count();
        (count >= 3).then(|| (mark, count, trimmed.chars().skip(count).collect()))
    };
    let mut runs: Vec<Vec<Span>> = vec![Vec::new(); lines.len()];
    let mut i = 0usize;
    while i < lines.len() {
        match blocks[i] {
            Block::Code { .. } => {
                let Some((mark, count, info)) = fence(&lines[i]) else {
                    i += 1;
                    continue;
                };
                runs[i] = whole(&lines[i], Kind::Marker);
                let mut close = i + 1;
                while close < lines.len() && matches!(blocks[close], Block::Code { .. }) {
                    let closes = fence(&lines[close]).is_some_and(|(m, n, rest)| {
                        m == mark && n >= count && rest.trim().is_empty()
                    });
                    if closes {
                        runs[close] = whole(&lines[close], Kind::Marker);
                        break;
                    }
                    close += 1;
                }
                if let Some(language) = yumete_core::code::Language::from_info(&info) {
                    let body = &lines[i + 1..close];
                    for (k, spans) in yumete_core::code::highlight(language, body)
                        .into_iter()
                        .enumerate()
                    {
                        runs[i + 1 + k] = spans;
                    }
                }
                // Past the closing fence, or onto the line the block ended at.
                i = match runs.get(close).is_some_and(|run| !run.is_empty()) && close > i {
                    true => close + 1,
                    false => close,
                };
                continue;
            }
            Block::Comment { close: None } => runs[i] = whole(&lines[i], Kind::Comment),
            Block::Comment { close: Some(at) } => {
                let end = (at + 3).min(lines[i].chars().count());
                runs[i] = vec![Span {
                    start: 0,
                    end,
                    kind: Kind::Comment,
                    construct: 0,
                    depth: 0,
                }];
            }
            Block::Math { first, last } => {
                runs[i] = markdown::maths_block_spans(&lines[i], first, last, false)
            }
            block if block.is_literal() => {}
            _ => runs[i] = markdown::spans(&lines[i]),
        }
        i += 1;
    }
    runs.into_iter()
        .zip(blocks)
        .map(|(spans, block)| {
            // The block's ink and weight, never its ground: the preview is
            // one pane of the picker's panel and keeps the panel's ground.
            let of_block = block_style(block, ink).unwrap_or_default();
            let base = Style {
                fg: of_block.fg.or(Some(ink.text())),
                add_modifier: of_block.add_modifier,
                ..Style::default()
            };
            (spans, base)
        })
        .collect()
}

/// [`put_text`] for a text that is read as one piece — a title, a name, a
/// sentence: what does not fit before `limit` ends with a `…` ([`elide`]).
///
/// `put_text` itself cuts at the edge, and has to: a line drawn as several
/// runs in several inks (`put_marked_text`), a scrolled row of the page, a
/// rule of box-drawing strokes are each cut by whoever knows where the piece
/// ends. This is for everything else.
pub(crate) fn put_fit(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    text: &str,
    style: Style,
) -> u16 {
    let fitted = elide(&drawable(text), limit.saturating_sub(x) as usize);
    put_text(buf, x, y, limit, &fitted, style)
}

/// Returns the first cell it did **not** write, so a caller can put something
/// after it — a note beside a row (#291) — without measuring the text twice.
pub(crate) fn put_text(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    text: &str,
    style: Style,
) -> u16 {
    let mut at = x;
    let text = drawable(text);
    for g in yumete_cjk::graphemes(&text) {
        let w = yumete_cjk::grapheme_width(g).max(1) as u16;
        if at + w > limit {
            break;
        }
        // The trailing cell first, so a wide glyph's other half is styled and
        // never left holding whatever was drawn there before.
        for n in 1..w {
            if let Some(cell) = buf.cell_mut((at + n, y)) {
                cell.set_symbol(" ").set_style(style);
            }
        }
        if let Some(cell) = buf.cell_mut((at, y)) {
            cell.set_symbol(g).set_style(style);
        }
        at += w;
    }
    at
}

pub(crate) fn box_in(
    buf: &mut ratatui::buffer::Buffer,
    at: Rect,
    shown: &str,
    caret: usize,
    typing: bool,
    ink: crate::theme::Palette,
) -> Option<Position> {
    // 一格高的一條：`at.x` 是框的左邊，`at.right()` 是它右邊的牆。
    let (box_at, y, to) = (at.x, at.y, at.right());
    // Where that character starts, in cells: everything before it, measured.
    // Warning: **Cells, not characters** — 一個漢字佔兩格, and a cursor placed by
    // character count lands half a word to the left on a line of prose.
    let before: String = shown.chars().take(caret).collect();
    let at = box_at + yumete_cjk::str_width(&before) as u16;
    if at >= to {
        return None;
    }
    if typing {
        // Warning: **不畫那根豎槓，交給終端自己的光標。** `set_symbol("▏")` 會**蓋掉
        // 那一格原來的字**——光標停在末尾時看不出來（末尾本來就是空格），可 `I`、`c`
        // 能把它停在字中間，於是「冬雪很冷」畫成「冬雪▏ 冷」，「很」被吃了。
        //
        // 下面那一句本來就把硬件光標放在這裏了，而命令行那條路（`:` 提示）也
        // 只放光標、不畫槓。一個位置一種說法就夠。
        return Some(Position { x: at, y });
    }
    // The block: the character as it stands, ink and ground swapped. A 漢字
    // covers two cells and the second one carries no symbol, so both are
    // painted or the block comes out half-width.
    //
    // Warning: **What it stands on is a cluster, not a `char`** (#422). `caret` counts
    // `char`s, so the cluster it is standing on is the one whose own `char`s
    // reach it — for `Warning: ` that is two cells, and `char_width` of the first
    // `char` alone says one, leaving the right half of the emoji un-inverted.
    let mut wide = 1u16;
    let mut seen = 0usize;
    for g in yumete_cjk::graphemes(shown) {
        let n = g.chars().count();
        if caret < seen + n {
            wide = yumete_cjk::grapheme_width(g) as u16;
            break;
        }
        seen += n;
    }
    let block = Style::default().bg(ink.text()).fg(ink.paper());
    for step in 0..wide.max(1) {
        if let Some(c) = buf.cell_mut((at + step, y)) {
            c.set_style(block);
        }
    }
    None
}
