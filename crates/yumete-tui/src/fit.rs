use super::*;

/// Fold `text` into lines no wider than `width` terminal columns.
///
/// Breaks between 漢字 and at ASCII spaces, and never leaves a closing mark at
/// the head of a line — the same 禁則 the page itself keeps, in the one place
/// a panel has running prose in it.
pub(crate) fn wrap_to(text: &str, width: usize) -> Vec<String> {
    const NO_START: &str = "。，、；：！？」』）〕】》〉…·";
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut wide = 0usize;
    for ch in text.chars() {
        // **換行符就在那裏換。** 中央那扇窗的正文也裝得下一張名單（「這幾個檔沒有
        // 撤銷」底下一行一個名字），所以它不當成一個要量寬度的字推進行裏去。
        if ch == '\n' {
            lines.push(std::mem::take(&mut line));
            wide = 0;
            continue;
        }
        let w = yumete_cjk::str_width(&ch.to_string());
        if wide + w > width && !line.is_empty() && !NO_START.contains(ch) {
            // **An ASCII word is not cut** (「149」, 「27.8×」, `Ln 1204` stay
            // whole). The word so far moves down with
            // its next letter, when there is somewhere before it to break.
            if ch == ' ' {
                lines.push(std::mem::take(&mut line));
                wide = 0;
                continue;
            }
            let carry_from = match ch.is_ascii_graphic() {
                true => line
                    .char_indices()
                    .rev()
                    .take_while(|(_, c)| c.is_ascii_graphic())
                    .last()
                    .map(|(at, _)| at)
                    .filter(|&at| at > 0),
                false => None,
            };
            let carry = carry_from.map(|at| line.split_off(at)).unwrap_or_default();
            lines.push(line.trim_end().to_string());
            line = carry;
            wide = yumete_cjk::str_width(&line);
        }
        line.push(ch);
        wide += w;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Cut `line` to `width` cells, marking that something was cut — **the one
/// rule for text that does not fit: it ends with a `…`**, never stops dead at
/// an edge, where it would read as the whole of it.
///
/// By display width, not by `char`s — a Chinese sentence half-cut by a `char`
/// count overruns the panel it was measured for. The mark is measured too:
/// `…` is East Asian Ambiguous, one cell for most readers and two under
/// `ambiguous_width = "wide"`, so what is kept is that much less.
pub fn elide(line: &str, width: usize) -> String {
    if yumete_cjk::str_width(line) <= width {
        return line.to_string();
    }
    let room = width.saturating_sub(yumete_cjk::str_width("…"));
    let mut kept = String::new();
    let mut wide = 0;
    for g in yumete_cjk::graphemes(line) {
        let w = yumete_cjk::grapheme_width(g).max(1);
        if wide + w > room {
            break;
        }
        kept.push_str(g);
        wide += w;
    }
    kept.push('…');
    kept
}

/// Cut `line` to `width` cells **from the left**, marking that something was cut.
///
/// The mirror of [`elide`], for text whose identity is at its **end**: a path.
/// `crates/yumete-core/src/editor/find.rs` cut the usual way is
/// `crates/yumete-core…`, and in a 項目 search five different files would come
/// out as five identical rows — with the count beside each one cut off too,
/// nothing at all would tell them apart.
pub fn elide_head(line: &str, width: usize) -> String {
    if yumete_cjk::str_width(line) <= width {
        return line.to_string();
    }
    let room = width.saturating_sub(1);
    let mut kept: Vec<&str> = Vec::new();
    let mut wide = 0;
    for g in yumete_cjk::graphemes(line)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let w = yumete_cjk::grapheme_width(g);
        if wide + w > room {
            break;
        }
        kept.push(g);
        wide += w;
    }
    let mut out = String::from("…");
    out.extend(kept.into_iter().rev());
    out
}

/// **一段話折成幾行，按顯示寬度**（說明塊用）。
///
/// Warning: **折的是格子，不是字節**：一個漢字兩格。拉丁詞之間有空格的在空格上折，
/// 中文沒有空格——所以折不動的時候就在字與字之間斷，那正是中文本來的斷法。
pub(crate) fn fold_to_width(text: &str, room: usize) -> Vec<String> {
    if room == 0 {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut wide = 0usize;
    // 記住這一行最後一個空格在哪，拉丁詞纔不會被劈開。
    let mut space: Option<(usize, usize)> = None;
    for c in text.chars() {
        let w = yumete_cjk::str_width(&c.to_string());
        if wide + w > room && !line.is_empty() {
            match space {
                // 在空格上斷，空格自己丟掉。
                Some((at, _)) if at > 0 => {
                    let rest = line[at..].trim_start().to_string();
                    out.push(line[..at].trim_end().to_string());
                    wide = yumete_cjk::str_width(&rest);
                    line = rest;
                }
                _ => {
                    out.push(std::mem::take(&mut line));
                    wide = 0;
                }
            }
            space = None;
        }
        if c == ' ' {
            space = Some((line.len(), wide));
        }
        line.push(c);
        wide += w;
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// Give every character the second cell this editor counts for it.
///
/// [`yumete_cjk::needs_a_second_cell`] names the characters this is for, and
/// says why each one needs it. Everything that measures in this editor counts
/// them two — but the manuscript body is handed to ratatui as spans, and
/// ratatui lays spans out with plain Annex #11, where they are one cell.
///
/// Warning: **The private-use area and the rest of the Ambiguous block are one
/// predicate**, so a third block of this kind cannot be fixed on one side
/// only. With `ambiguous_width = "wide"` in force, `a—b—c—d` walked with `l`
/// twice must have the status line's 列 4 · `b` and the caret's block on the
/// same cell — a row a cell short per `—` would drift. Without the second
/// cell, `A` `字根` `B` comes out `A` at 3, the 字根 at 4 and `B` at **5**,
/// where a 漢字 in the same place leaves 5 blank and puts `B` at 6: one column
/// short per 字根, while the caret, the ground and the click map all count
/// the other way.
///
/// [`put_text`] does not need this — it walks grapheme by grapheme and
/// blanks the trailing cell itself, which is why the panels, the candidate bar
/// and the vertical page need nothing.
///
/// Warning: **Every `Paragraph` on the page goes through this**, not only the body.
/// The status line's readout is laid out against `str_width`, which counts
/// the 字根 two, so without this the row is placed as if it were two cells
/// and drawn as if it were one: the glyph's ink eats the space after it and
/// the row finishes a column short of its own edge.
///
/// The space goes **inside the span the character is in**, so it carries that
/// character's own style: a selected 字根 keeps its ground across both of its
/// cells rather than half of one.
///
/// Warning: **After [`scrolled`], not before.** That one cuts the row in this editor's
/// own cells, so it has to see the text the way the rest of the layout does.
pub(crate) fn with_room_for_wide_glyphs(lines: Vec<Line<'static>>) -> Vec<Line<'static>> {
    lines.into_iter().map(room_for_wide_glyphs).collect()
}

pub(crate) fn room_for_wide_glyphs(line: Line<'static>) -> Line<'static> {
    let wants = |s: &Span<'_>| s.content.chars().any(yumete_cjk::needs_a_second_cell);
    if !line.spans.iter().any(wants) {
        return line;
    }
    let style = line.style;
    let spans: Vec<Span<'static>> = line
        .spans
        .into_iter()
        .map(|span| match wants(&span) {
            false => span,
            true => {
                let mut text = String::with_capacity(span.content.len() + 4);
                for c in span.content.chars() {
                    text.push(c);
                    if yumete_cjk::needs_a_second_cell(c) {
                        text.push(' ');
                    }
                }
                Span::styled(text, span.style)
            }
        })
        .collect();
    Line::from(spans).style(style)
}

/// A drawn row with `left` columns of **writing** taken off its left edge.
///
/// The gutter is furniture and does not scroll: line numbers that slid away
/// with the text would leave the reader with no way to say where they are. So
/// the cut is made between the two — the first `gutter` columns are kept, the
/// next `left` are dropped, and the rest moves over.
///
/// A 漢字 the cut lands in the middle of becomes air: half a 字 is not a
/// character the terminal can draw, and drawing the whole one would put a
/// column of writing where the reader is owed none.
pub(crate) fn scrolled(line: Line<'static>, gutter: usize, left: usize) -> Line<'static> {
    if left == 0 {
        return line;
    }
    let cut = gutter + left;
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut column = 0usize;
    let style = line.style;
    for span in line.spans {
        let span_style = span.style;
        let mut text = String::new();
        // Warning: **字簇，不是 `char`**（#422）。橫向捲動是按格數切的，而 `Warning: ` 的兩個
        // `char` 逐個算是一格——切點會落在它們中間，半個字簇留在頁面上。
        for g in yumete_cjk::graphemes(span.content.as_ref()) {
            let end = column + yumete_cjk::grapheme_width(g);
            if end <= gutter || column >= cut {
                text.push_str(g);
            } else if column < gutter {
                // A character straddling the gutter's edge: only the part of it
                // that is furniture survives.
                text.push_str(&" ".repeat(gutter - column));
            } else if end > cut {
                text.push_str(&" ".repeat(end - cut));
            }
            column = end;
        }
        if !text.is_empty() {
            out.push(Span::styled(text, span_style));
        }
    }
    Line::from(out).style(style)
}

/// `text` cut to `width` cells, a wide character that would straddle the
/// edge left out.
pub(crate) fn cut_to_width(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut wide = 0;
    for g in yumete_cjk::graphemes(text) {
        let w = yumete_cjk::grapheme_width(g);
        if wide + w > width {
            break;
        }
        out.push_str(g);
        wide += w;
    }
    out
}

/// **一個框裝得下的那一段，以及光標落在它的第幾個字上**。
///
/// `room` 是**格子**數。一個漢字兩格，所以「裝得下幾個字」要一個字一個字加寬度
/// 加出來——按字數算的話一句中文會多出一倍，而多出來的那一半是看不見地被牆截掉
/// 的。寬字只剩一格的時候整個不要：半個字畫不出來。
///
/// `keep_tail` 為真時窗口**貼着光標往左展**（正在打字的那幾格），否則從頭展（位
/// 置那一格裝的是一個名字，留頭纔認得出來）。
pub(crate) fn window_on(text: &str, caret: usize, room: usize, keep_tail: bool) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    if yumete_cjk::str_width(text) <= room {
        return (text.to_string(), caret.min(chars.len()));
    }
    let caret = caret.min(chars.len());
    match keep_tail {
        // **窗口含住光標，而光標後面那一截照畫。**
        //
        // 只回 `chars[from..caret]` 的話**光標後面一個字都不畫**：打完一長串再按 `h`
        // 往左走，字一個一個消失。
        //
        // 所以先往右佔滿，再把剩下的預算往左補：光標貼着右邊的時候（打字的常態）
        // 後面沒有東西，而光標退回中間的時候後面那一截還在。
        true => {
            let mut wide = 0usize;
            let mut upto = caret;
            while upto < chars.len() {
                let w = yumete_cjk::char_width(chars[upto]);
                if wide + w > room {
                    break;
                }
                wide += w;
                upto += 1;
            }
            let mut from = caret;
            while from > 0 {
                let w = yumete_cjk::char_width(chars[from - 1]);
                if wide + w > room {
                    break;
                }
                wide += w;
                from -= 1;
            }
            (chars[from..upto].iter().collect(), caret - from)
        }
        false => {
            let mut wide = 0usize;
            let mut upto = 0usize;
            while upto < chars.len() {
                let w = yumete_cjk::char_width(chars[upto]);
                if wide + w > room {
                    break;
                }
                wide += w;
                upto += 1;
            }
            (chars[..upto].iter().collect(), caret.min(upto))
        }
    }
}
