use super::*;

/// **How much of the tab line a sidebar's block answers a click on**: as
/// wide as one 字, an easy target. Only the outer cell of it is drawn
/// ([`drawn_block`]); the inner one is the tab line's air, so the first
/// tab keeps a cell of the bar's ground between it and the block.
pub(crate) const BLOCK: u16 = 2;

/// **The cell of a block that is drawn**: the outer one, so the left block
/// stands in the first window's first column and the right one in the last
/// window's scrollbar column, each over the edge it opens.
fn drawn_block(side: Side, hit: Rect) -> Rect {
    match side {
        Side::Left => Rect {
            width: hit.width.min(1),
            ..hit
        },
        Side::Right => Rect {
            x: hit.x + hit.width.saturating_sub(1),
            width: hit.width.min(1),
            ..hit
        },
    }
}

/// **What a block says a click does**, as an arrow the way the edge will
/// move: a closed side opens toward the page, an open one closes back to
/// the window's edge. ASCII, so one cell in every terminal however it draws
/// the ambiguous triangles.
fn block_arrow(side: Side, open: bool) -> &'static str {
    match (side, open) {
        (Side::Left, false) | (Side::Right, true) => ">",
        (Side::Left, true) | (Side::Right, false) => "<",
    }
}

/// **The sidebars' blocks**: a coloured cell at each end of the tab line,
/// the rule's grey when that side is closed, the panel's frame colour when
/// it is open, gold when the keys are in it, with the arrow of
/// [`block_arrow`] knocked out of it in the paper's colour. The other cell
/// a click answers on keeps the tab line's ground.
pub(crate) fn draw_sidebar_blocks(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    blocks: [Rect; 2],
) {
    let ink = crate::theme::Palette::of(config);
    let air = ink.ground(yumete_config::rung::CHROME);
    let buf = frame.buffer_mut();
    for side in Side::BOTH {
        let hit = blocks[side as usize];
        if hit.width == 0 || hit.height == 0 {
            continue;
        }
        let open = editor.panel(side).is_some();
        let colour = match (open, editor.panel_focus() == Some(side)) {
            (true, true) => ink.gold(),
            (true, false) => ink.quiet(),
            (false, _) => ink.at(yumete_config::rung::RULE),
        };
        let drawn = drawn_block(side, hit);
        for x in hit.x..hit.x + hit.width {
            if let Some(cell) = buf.cell_mut((x, hit.y)) {
                match x == drawn.x {
                    true => cell
                        .set_symbol(block_arrow(side, open))
                        .set_style(Style::default().bg(colour).fg(ink.paper())),
                    false => cell.set_symbol(" ").set_style(air),
                };
            }
        }
    }
}

/// The sidebar whose block the mouse is on, if it is on one.
pub(crate) fn sidebar_block_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<Side> {
    let size = size?;
    let blocks = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), 0).blocks;
    Side::BOTH.into_iter().find(|&side| {
        let r = blocks[side as usize];
        r.width > 0 && mouse.row == r.y && mouse.column >= r.x && mouse.column < r.x + r.width
    })
}

/// **每一側的邊欄佔幾欄**，兩側一起算。
///
/// One rule, asked three times — by the drawing, by the mouse looking for what
/// it landed on, and by the tab bar working out where it starts. A remembered
/// number would be a frame out of date, and a click would open the wrong file.
///
/// **整條規矩就這三行**：
///
/// ```text
/// 想要 = 窗口 × {窄 1/4, 中 1/3, 寬 1/2}     ← 檔位記在那一側上
/// 正文保底 = max(窗口/3, 24)
/// 兩側加起來超了就按比例一起縮
/// ```
///
/// Warning: **面板說不上話**：面板自身不能改變側欄的寬度，它只是借用了側欄這個
/// 容器。所以沒有「這扇面板最少要多寬」，沒有「攤開到最長那一行」，字典
/// 和表格詳情也不自己量內容——**一個格子一套規矩，不管裏面裝的是什麼**。
///
/// 這一條不要的東西：
///
/// | 不要 | 為什麼 |
/// | --- | --- |
/// | `editor.sidebar_width`（下限） | 下限正是三檔會撞在一起的原因 |
/// | `editor.detail_width` | 那是「面板說寬度」 |
/// | `SEARCH_WIDTH`（搜索要 32 欄） | 同上 |
/// | 攤開＝「讀得下最長那一行」 | 最長那行通常比 1/3 短，於是 `w` 十次有九次沒反應 |
/// | 常駐層按內容算寬、下限 12 | 同一個格子裏兩套規矩 |
/// | 右欄拿左欄剩下的再取 1/3 | 同一檔在左在右不一樣寬 |
///
/// Warning: **單調是算出來的，不是試出來的。** 一個條件分支就會跳（72 欄給 24、
/// 71 欄給 35）；這裏只有 `×`、`max` 和按比例縮，全是單調的，所以窗口變窄邊欄
/// 不可能變寬。
///
/// Warning: **檔位是意圖，寬度是結果。** 兩側都開而窗口又小時，中和寬會被保底咬成一樣；
/// 那時 `w` 照走檔位，窗口一拉大它就真的寬了。
pub(crate) fn sidebar_columns(editor: &Editor, total: u16) -> [u16; 2] {
    // **擺不下就一欄都不給**，和 `note_window` 那道閘同一個數：那邊
    // 把鍵還給正文、說「窗口過窄」，這邊若照樣畫一條四五欄寬的框，每一行只剩
    // 一個號和一個省略號——鍵已經不在它那裏了，它還佔着正文的地方。
    // **Zen keeps a sidebar only while it has the keys**: the explorer
    // opened from a zen page shows, and goes when the keys leave it.
    if !editor.room_for_a_panel() || editor.zen() && editor.panel_focus().is_none() {
        return [0, 0];
    }
    columns_for(
        total,
        Side::BOTH.map(|side| editor.panel(side).is_some().then(|| editor.width_of(side))),
    )
}

/// **[`sidebar_columns`]' arithmetic on its own**: the columns each side
/// gets of `total` when it asks for the step in `asked`, `None` for a
/// closed side. Pure, so dragging a border can ask it what every step
/// would come to before choosing one ([`snap_width`]).
pub(crate) fn columns_for(total: u16, asked: [Option<yumete_core::sidebar::Width>; 2]) -> [u16; 2] {
    let total = total as usize;
    let mut want = asked.map(|step| step.map_or(0, |step| step.of(total)));
    // **正文保底**，而這是唯一的硬約束：24 欄是十二個漢字，比那更窄的正文不成其為
    // 正文。Warning: 它也封住了「兩側都要一半」那一種——那時兩邊一起縮，而不是後算的那
    // 一邊吃虧。
    let keep = (total / 3).max(24);
    let cap = total.saturating_sub(keep);
    let sum: usize = want.iter().sum();
    if sum > cap && sum > 0 {
        for w in want.iter_mut() {
            *w = *w * cap / sum;
        }
    }
    // **An open side is never squeezed out of sight**: the 1/10 step beside
    // a wide other side in a small window comes to a column or two, which
    // draws nothing, and a side that holds the keys and draws nothing is
    // the one thing a step must not do. It keeps the least a frame can be,
    // taken from the other side while that one has more. A window with
    // room for a panel at all keeps twelve columns for the two, so both
    // fit.
    for side in [0, 1] {
        if asked[side].is_some() && want[side] < LEAST_PANEL {
            let short = LEAST_PANEL - want[side];
            want[side] = LEAST_PANEL;
            let other = 1 - side;
            if asked[other].is_some() {
                want[other] = want[other].saturating_sub(short).max(LEAST_PANEL);
            }
        }
    }
    // 三欄以下畫不出一個格子，也就不發那個矩形——發了不畫，原封不動留在那裏的
    // 矩形在淺色頁面上是一條黑帶。只有窗口本身窄過三欄時纔會走到這一支。
    want.map(|w| match (w as u16).min(total as u16) {
        got if (got as usize) < LEAST_PANEL => 0,
        got => got,
    })
}

/// The fewest columns a sidebar's frame can be drawn in: two walls and a
/// cell between them.
pub(crate) const LEAST_PANEL: usize = 3;

/// **The step a dragged border lands on**: `side` of a window `total` columns wide, the other side asking what
/// `asked` says, the pointer saying the side should be `wanted` columns.
///
/// There is no width between the steps — the width is a step, so the
/// status line, `w` and a reopened side all name it — and **each step is
/// judged by the columns it would really get**, the text's keep and the
/// other side's share included, not by its fraction: in a narrow window
/// two steps can come to the same columns, and the one already set is
/// kept among them, so the border never jumps to a step that looks the
/// same. Of two steps as near, the one nearer the step already set wins.
///
/// Past the narrowest step the border stops at it: a drag never closes the
/// side — closing is the tab line's block, or the keys, where it is meant.
pub(crate) fn snap_width(
    total: u16,
    side: Side,
    asked: [Option<yumete_core::sidebar::Width>; 2],
    now: yumete_core::sidebar::Width,
    wanted: usize,
) -> yumete_core::sidebar::Width {
    use yumete_core::sidebar::Width;
    let gets = |step: Width| {
        let mut asked = asked;
        asked[side as usize] = Some(step);
        columns_for(total, asked)[side as usize] as usize
    };
    Width::every()
        .min_by_key(|&step| {
            (
                gets(step).abs_diff(wanted),
                step.fraction().0.abs_diff(now.fraction().0),
            )
        })
        .unwrap_or(now)
}

/// **The sidebar whose inner border is under the pointer**: the whole
/// column of the frame that faces the page, any row of it. A closed side
/// has no border, so a drag only ever narrows or widens an open one.
pub(crate) fn sidebar_border_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<Side> {
    let size = size?;
    let panels = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), 0).panels;
    Side::BOTH.into_iter().find(|&side| {
        let p = panels[side as usize];
        let inside = match side {
            Side::Left => p.x + p.width.saturating_sub(1),
            Side::Right => p.x,
        };
        editor.panel(side).is_some()
            && p.width > 0
            && mouse.column == inside
            && mouse.row >= p.y
            && mouse.row < p.y + p.height
    })
}

/// **The sidebar under the pointer, and the row of its list there**: any
/// cell of an open side's frame but its inner wall (the border's, for a
/// drag), with the list's row when the pointer is on one — the rows start
/// under the title and are counted from where the list was last scrolled
/// to, as the frame drew them. `None` for the row on the title, the foot
/// or past the last row; whether the side shows a list at all is
/// [`Editor::click_sidebar`]'s to ask.
pub(crate) fn sidebar_row_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<(Side, Option<usize>)> {
    let size = size?;
    let panels = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), 0).panels;
    let side = Side::BOTH.into_iter().find(|&side| {
        let p = panels[side as usize];
        editor.panel(side).is_some()
            && p.width > 0
            && (p.x..p.x + p.width).contains(&mouse.column)
            && (p.y..p.y + p.height).contains(&mouse.row)
    })?;
    let p = panels[side as usize];
    let foot = match p.height >= 3 {
        true => p.y + p.height - 1,
        false => p.y + p.height,
    };
    let row = (mouse.row > p.y && mouse.row < foot)
        .then(|| seats.listed[usize::from(side == Side::Right)] + (mouse.row - p.y - 1) as usize);
    Some((side, row))
}

/// **A held border dragged to the pointer's column**: the side set to the
/// step [`snap_width`] chooses for the width the pointer implies — the
/// columns from the window's edge to the pointer, the border's own
/// included. `false` once there is no border left to hold.
pub(crate) fn drag_the_border(
    editor: &mut Editor,
    size: Option<ratatui::layout::Size>,
    side: Side,
    column: u16,
) -> bool {
    let Some(size) = size else { return false };
    if editor.panel(side).is_none() || !editor.room_for_a_panel() {
        return false;
    }
    let wanted = match side {
        Side::Left => column as usize + 1,
        Side::Right => (size.width as usize).saturating_sub(column as usize),
    };
    let asked = Side::BOTH.map(|s| editor.panel(s).is_some().then(|| editor.width_of(s)));
    editor.set_width_of(
        side,
        snap_width(size.width, side, asked, editor.width_of(side), wanted),
    );
    true
}

/// The file sidebar, in the columns taken off the left of the page.
///
/// A rule rather than a border: one column of `│` says "this is a different
/// thing" and costs one cell, where a box costs four and a corner.
pub(crate) fn draw_sidebar(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    side: Side,
    area: Rect,
    scrolled: &mut usize,
) -> Option<Position> {
    let sidebar = editor.panel(side)?;
    if area.width < 3 {
        return None;
    }
    // A form and a list of hits, not rows of a tree (#419).
    if sidebar.view() == View::Search {
        return draw_search(frame, editor, config, side, area, scrolled);
    }
    // **信息那一格：擺着哪一種就照那一種畫**（#426）。
    //
    // Warning: **空了也照畫一扇框**——這一扇是常駐的，不是光標停上去纔冒出來的那
    // 一種，所以它不許一開一關，空的也不關。
    // 空着的時候標題寫「信息」，不空就寫對應的標題。
    if sidebar.view() == View::Info {
        match editor.info_now() {
            // 詞條是排過版的散文，自己一支（#287）。
            Some(Info::Wiki) => draw_wiki(frame, editor, config, side, area),
            // 字典是成對的字段，文檔與診斷是成行的句子——同一張單子，差別只在
            // 要不要折行、照不照 Markdown 畫。
            one => draw_dictionary(
                frame,
                editor,
                config,
                side,
                area,
                !matches!(one, Some(Info::Dictionary)),
                // 文檔照服務器說的算；字典是拆分與編碼，診斷是編譯器的話——
                // 兩樣都不是 Markdown。
                one == Some(Info::Docs) && editor.hover_is_markdown(),
            ),
        }
        return None;
    }
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    let text = ground.fg(ink.text());
    let dir = ground.fg(ink.gold()).add_modifier(Modifier::BOLD);
    // Unfocused, the highlight is a quiet band; focused, it is inked — so which
    // half of the screen the keys are going to is never in doubt.
    // Focused, it is ink and paper changing places — the most robust 「這裏」
    // a terminal has, and it costs no colour and survives a light/dark flip.
    let on = match editor.panel_focus() == Some(side) {
        true => Style::default().bg(ink.text()).fg(ink.paper()),
        false => Style::default().bg(ink.selection()).fg(ink.text()),
    };

    frame.render_widget(Clear, area);
    // **A 漢字 cannot be covered by halves.** It owns two cells, and the
    // renderer skips whatever a wide glyph covers — so a border written into
    // the second of them is stored and then never emitted, and the panel opens
    // with its whole left wall missing. Blank the glyph; the wall gets a cell.
    vertical::clear_wide_left_edge(frame.buffer_mut(), area);
    // **The rule goes on the side facing the writing**, so the panel's own
    // columns always sit against the page and its outer edge is the window's.
    let name = yumete_core::messages::say(Panel::from(sidebar.view()).tag(), &[]);
    let shell = sidebar_shell(frame, editor, ink, ground, side, area, &name);
    let (from, to, area) = (shell.from, shell.to, shell.area);
    let buf = frame.buffer_mut();

    // **標題由框畫，這裏只接自己那一句**：文件樹接的是根目錄名（「文件樹  yumete」）。
    // 別的視圖沒有主語，什麼都不接。
    let subject = sidebar.subject();
    if !subject.is_empty() {
        put_fit(buf, shell.head_at + 2, area.y, to, &subject, shell.head);
    }
    // The tree, scrolled to keep the highlight on screen.
    let rows = sidebar.rows();
    let visible = (area.height as usize).saturating_sub(1);
    if visible == 0 {
        return None;
    }
    let first = window_start(*scrolled, sidebar.selected(), visible, rows.len());
    *scrolled = first;
    for slot in 0..visible.min(rows.len().saturating_sub(first)) {
        let i = first + slot;
        let row = &rows[i];
        let y = area.y + 1 + slot as u16;
        let picked = i == sidebar.selected();
        // **The page's folds, in the outline**: a closed
        // section gets the leader its fold line has on the page, and the
        // headings inside it go quiet.
        let in_text = match sidebar.view() {
            View::Outline => editor.outline_row_in_text(row),
            _ => None,
        };
        let style = if picked {
            on
        } else if in_text == Some(yumete_core::sidebar::InText::Hidden) {
            text.fg(ink.quiet())
        } else if row.is_dir {
            dir
        } else if row.quiet {
            // 一句關於這一扇窗的話，不是窗裏的一條內容——退一級，同浮窗那一半。
            text.fg(ink.quiet())
        } else {
            text
        };
        if picked {
            // Warning: **從 `from + 1` 起，不從 `from` 起**：`from` 那一
            // 格是外面那一堵牆，有焦點時它是金的，整條抹過去會在金線上咬掉一格。
            // 字本來也是從 `from + 1` 起的，所以底色跟着它。
            for x in from + 1..to {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_symbol(" ").set_style(style);
                }
            }
        }
        // In the tree a directory says which way it is facing, and a file is
        // indented past where that mark would be so the names line up. The flat
        // views spend `depth` on an index instead, so they get no indent — and
        // in the buffer list `expanded` marks the one being written, while in
        // the outline the pair means 「holds other headings」 and 「open」.
        //
        // **The file's type after the mark** (#1040), where `[editor] icons`
        // asks for it: `icon` is the column's text and `icon_at` how many
        // cells into the row it starts.
        let (icon, icon_at) = match sidebar.view() {
            View::Explorer if !row.quiet => {
                let what = match row.is_dir {
                    true => Iconed::Folder(row.expanded),
                    false => Iconed::File(&row.name),
                };
                (icon_cell(config.editor.icons, what), row.depth * 2 + 2)
            }
            View::Buffers => {
                let name = row
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
                let what = name.as_deref().map_or(Iconed::Blank, Iconed::File);
                (icon_cell(config.editor.icons, what), 2)
            }
            _ => (None, 0),
        };
        let icon_text = icon.as_deref().unwrap_or("");
        let line = match sidebar.view() {
            View::Explorer => {
                let mark = match (row.is_dir, row.expanded) {
                    (true, true) => "▾ ",
                    (true, false) => "▸ ",
                    (false, _) => "  ",
                };
                format!("{}{mark}{icon_text}{}", "  ".repeat(row.depth), row.name)
            }
            View::Buffers => format!(
                "{} {icon_text}{}",
                if row.expanded { "▸" } else { " " },
                row.name
            ),
            // The mark goes in front of the indent rather than after it, so
            // that 「does this fold, and is it open」 reads down one column
            // (#37). Spending two cells per level on marks instead would cost
            // a narrow sidebar the titles it exists to show.
            View::Outline => {
                let mark = match (row.is_dir, row.expanded) {
                    (true, true) => "▾ ",
                    (true, false) => "▸ ",
                    (false, _) => "  ",
                };
                format!("{mark}{}", row.name)
            }
            // The links panel keeps its marks and indent inside the name.
            View::Links => row.name.clone(),
            // Handled above: they fill no rows.
            View::Search | View::Info => row.name.clone(),
        };
        // Warning: **裁到頭要有省略號。** `put_text` 到 `to` 就
        // 停，於是一個長標題是**悄悄**斷在那裏——而「斷了」和「本來就這麼長」是
        // 兩件事，讀者得看得出是哪一件。搜索結果那邊也是這麼畫的（`elide`）。
        let room = to.saturating_sub(from + 1) as usize;
        // **A heading's count at the right edge**, quiet, the way a table of
        // contents sets its page numbers. It goes when the
        // title would be left fewer than eight cells.
        let aside = row
            .aside
            .as_deref()
            .filter(|a| room >= yumete_cjk::str_width(a) + 9);
        let room = match aside {
            Some(a) => room - yumete_cjk::str_width(a) - 1,
            None => room,
        };
        let closed = in_text == Some(yumete_core::sidebar::InText::Closed);
        // A closed row keeps two cells for at least one dot.
        let title = elide(&line, if closed { room.saturating_sub(2) } else { room });
        put_text(buf, from + 1, y, to, &title, style);
        // One ink for a file's icon: the quiet one, and the row's own on the
        // chosen row. A folder's stays in the folder's gold.
        if let Some(icon) = icon.as_deref().filter(|_| !picked && !row.is_dir) {
            if yumete_cjk::str_width(&title) >= icon_at + yumete_cjk::str_width(icon) {
                put_text(
                    buf,
                    from + 1 + icon_at as u16,
                    y,
                    to,
                    icon.trim_end(),
                    text.fg(ink.quiet()),
                );
            }
        }
        // **A row cut with `…` has its whole name in a hover panel**; a row
        // shown whole has nothing to add.
        crate::hover::offer(Rect::new(from + 1, y, room as u16, 1), false, |_| {
            crate::hover::cut_words(&line, &title)
                .map(|_| crate::hover::Said::new(String::new(), row.name.clone()))
        });
        if closed {
            let start = from as usize + 2 + yumete_cjk::str_width(&title);
            let end = from as usize + 1 + room;
            if end > start {
                let quiet = match picked {
                    true => style,
                    false => text.fg(ink.quiet()),
                };
                put_text(buf, start as u16, y, to, &"·".repeat(end - start), quiet);
            }
        }
        if let Some(a) = aside {
            let x = to.saturating_sub(yumete_cjk::str_width(a) as u16);
            let quiet = match picked {
                true => style,
                false => text.fg(ink.quiet()),
            };
            put_text(buf, x, y, to, a, quiet);
        }
    }
    // Only the search panel has a caret to report.
    None
}

/// **The grip on a sidebar's inner wall**, on the two rows at its middle
/// ([`grip_rows`]): the wall can be dragged. `⣿` fills the whole Braille
/// cell, two columns of four dots, so the two rows stack into two unbroken
/// columns of eight — the look of a handle. Warning: not `⠿`, which leaves
/// the cell's bottom row empty and shows as a gap between the two rows.
/// Braille is neutral in East Asian width, so one cell in every terminal.
pub(crate) const BORDER_GRIP: &str = "\u{28ff}";

/// **The rows of a sidebar's wall the grip stands on**: the two in the
/// middle of those between its corners, or the one there is.
fn grip_rows(area: Rect) -> std::ops::Range<u16> {
    let between = area.height.saturating_sub(2);
    let rows = between.min(2);
    let first = area.y + 1 + (between - rows) / 2;
    first..first + rows
}

/// **邊欄這個容器**：一圈框、標題、底邊，以及它說的第二件事——鍵在不在這一欄裏。
///
/// **容器歸容器，內容歸內容**：側邊欄的外框、底色、標題和底部 tab 提示都是容器，
/// 裏面是內容；各個面板調用這個容器，告訴它標題是什麼，這樣就解耦、好維護。
/// 面板遞進來一個名字，拿回一塊可以寫字的地方（[`Shell::area`]）；框怎麼畫、
/// 標題擺在哪、有焦點時什麼樣，面板一概不必知道。
///
/// 開了左右兩個邊欄之後 `空格 s` 切換，要看得出焦點在哪一欄裏。狀態欄那一行
/// （「邊欄　j k …」）說得出來，可它離面板有半屏遠。
///
/// Warning: **一圈，不是一條**：邊欄四周都是框線，焦點過去之後變成金色，被圍起來，
/// 醒目而且是個整體。四邊：
///
/// | 邊 | 沒焦點 | 有焦點 |
/// | --- | --- | --- |
/// | 上（**就是標題那一行**） | `─`，標題寫在上面 | 金色雙線，標題寫在上面 |
/// | 左右 | 細的 `│` ＋灰 | 金色雙線 |
/// | 下 | `─` ＋兩個角 | 金色雙線，寫着 `Tab` 的循環次序 |
///
/// Warning: **只多花一行**：只加底邊，標題行當頂邊。邊欄本來就窄，而頂上
/// 那一行本來就有標題——讓它兼做上邊，四邊照樣閉合，文件列表少的是一行不是兩行。
/// 底下那一行自己掙得回位子：它寫着 `Tab` 走的次序，不必按下去纔知道。
///
/// Warning: **形狀和顏色各說一遍。** 有焦點是「雙線」，沒焦點是「一圈細線」——百個
/// 男人裏有八個分不出紅綠（同診斷那一格的理由），粗細他們分得出。
///
/// Warning: **`│` `─` 在 box-drawing 那一塊**（U+2500–257F），終端按 ambiguous 算，寬度
/// 與一個半角相同。Block Elements（`▏▌█`）在中文字體裏是**兩格**，當不了這條線——
/// 那是 `cut_glyph` 的 ASCII 退路存在的同一個理由。
///
/// Warning: **標題也由這一支畫**，所有面板一致，不搞特殊化：名字當參數遞進來，
/// 畫在哪、什麼顏色、有焦點時什麼樣，只有這裏說了算。**面板自己還有話說就接在
/// `head_at` 後面**——文件樹接的是根目錄名，表格詳情接的是那張表的標題。
///
/// 回報的是**正文能用的那一段**（`from`, `to`）：`from` 是留白那一格，字從
/// `from + 1` 起；`area` 含標題那一行、不含底邊。
pub(crate) fn sidebar_shell(
    frame: &mut Frame,
    editor: &Editor,
    ink: crate::theme::Palette,
    ground: Style,
    side: Side,
    area: Rect,
    name: &str,
) -> Shell {
    // **裏面那一堵在朝着正文的那一邊**，所以邊欄自己的欄目總是貼着正文，
    // 外面那一堵就落在窗口的邊上。
    //
    // Each wall takes the cells its stroke is counted (`chrome::wall`). With
    // two, the walls stand an even number of cells apart so the rules meet
    // the corners, and an odd width leaves its spare cell at the window's
    // edge, keeping the inner wall where a drag finds it.
    let step = crate::chrome::wall();
    let spare = area.width % step;
    let (inside, outside) = match side {
        Side::Left => (area.x + area.width - step, area.x + spare),
        Side::Right => (area.x, area.x + area.width - step - spare),
    };
    let (from, to) = match side {
        Side::Left => (outside + step - 1, inside),
        Side::Right => (inside + 1, outside),
    };
    let focused = editor.panel_focus() == Some(side);
    // **有焦點：同一個框，換成雙線、金色。** 整圈刷成金底實心條太刺眼；雙線一樣
    // 說得出「鍵在這一邊」，可它是**線**不是**塊**——佔的墨少了一個數量級。
    let line = match focused {
        true => ground.fg(ink.gold()),
        false => ground.fg(ink.quiet()),
    };
    let (bar, rule) = match focused {
        true => ("║", "═"),
        false => ("│", "─"),
    };
    // 上下兩條橫線鋪在**兩堵牆之間**，不是「正文那一段」——右邊欄的正文從牆後面
    // 第二格起（留白一格），照正文起算會在角旁邊漏出一個洞。
    let (wall_a, wall_b) = (inside.min(outside), inside.max(outside));
    // 底邊那一行。窗口矮到只剩標題就不畫它——一個把正文擠沒了的框不是框。
    let floor = (area.height >= 3).then(|| area.y + area.height - 1);
    let buf = frame.buffer_mut();
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol(" ").set_style(ground);
            }
        }
        for wall in [inside, outside] {
            put_text(buf, wall, y, wall + step, bar, line);
        }
    }
    // **上邊就是標題那一行**：這裏只鋪底，字由各個面板自己寫（它們的標題各不
    // 相同），寫的時候用回報的 `head`。
    for x in (wall_a + step..wall_b).step_by(step as usize) {
        put_text(buf, x, area.y, wall_b, rule, line);
    }
    if let Some(cell) = buf.cell_mut((outside, area.y)) {
        cell.set_symbol(corner(side, true, false, focused))
            .set_style(line);
    }
    if let Some(cell) = buf.cell_mut((inside, area.y)) {
        cell.set_symbol(corner(side, true, true, focused))
            .set_style(line);
    }
    // **The wall facing the page is a handle**: the whole column drags the
    // side wider or narrower ([`sidebar_border_at`]), and two `⣿` at its
    // middle, in the wall's own ink, say so without a word. Between the
    // corners only.
    for y in grip_rows(area) {
        if let Some(cell) = buf.cell_mut((inside, y)) {
            cell.set_symbol(BORDER_GRIP).set_style(line);
        }
    }
    let head = match focused {
        true => line.add_modifier(Modifier::BOLD),
        false => ground.fg(ink.quiet()),
    };
    if let Some(y) = floor {
        for x in (wall_a + step..wall_b).step_by(step as usize) {
            put_text(buf, x, y, wall_b, rule, line);
        }
        if let Some(cell) = buf.cell_mut((outside, y)) {
            cell.set_symbol(corner(side, false, false, focused))
                .set_style(line);
        }
        if let Some(cell) = buf.cell_mut((inside, y)) {
            cell.set_symbol(corner(side, false, true, focused))
                .set_style(line);
        }
        if focused {
            {
                // **底邊上寫着 `Tab` 走的次序。** 算出來的，
                // 不是寫死的：哪個視圖歸哪一欄使用者配得動。放不下就不寫——一行
                // 擠成半句的字比沒有字更難懂（同開關那一欄的號碼）。
                let at = from + 1;
                let names: Vec<String> = editor
                    .views_on(side)
                    .into_iter()
                    .map(|v| yumete_core::messages::say(Panel::from(v).tag(), &[]))
                    .collect();
                if !names.is_empty() && at < to {
                    // Warning: **放不下就截，不是不畫**：出廠 23 欄的邊欄裝不下整條
                    // 「Tab 文件 > 緩衝區 > 大綱 > 尋找」（31 格），而截成
                    // 「Tab 文件 > 緩衝…」照樣把那件要說的事說了——`Tab` 換的是
                    // 視圖。想看全的按 `w` 放寬。
                    // **分隔符不留空**，緊湊一些：` > ` 三格一個、三個就是九格，
                    // 而這一行本來就裝不下；`>` 一格，整行 29 → 23。
                    let says = format!("Tab {}", names.join(">"));
                    // With two-cell strokes one stroke of rule is kept before
                    // the corner: words ending on a stroke's blank would
                    // leave the rule short of it.
                    let end = match step {
                        1 => to,
                        _ => to.saturating_sub(step),
                    };
                    let room = end.saturating_sub(at) as usize;
                    put_text(buf, at, y, end, &elide(&says, room), line);
                }
            }
        }
    }
    // 正文那一塊：底邊之上。上邊留在裏面，它就是標題那一行。
    let mut room = area;
    if floor.is_some() {
        room.height -= 1;
    }
    put_text(buf, from + 1, area.y, to, name, head);
    let head_at = from + 1 + yumete_cjk::str_width(name) as u16;
    // On a stroke, so what a panel adds two cells on starts on one too.
    let head_at = head_at + head_at.saturating_sub(wall_a) % step;
    let floor_ink = line;
    Shell {
        from,
        to,
        head,
        head_at,
        area: room,
        floor,
        floor_ink,
        walls: (wall_a, wall_b),
        step,
    }
}

/// **How close two presses must be to be one double click.** Terminals
/// report presses and never clicks, so the pairing is the editor's: the same
/// cell of the screen, within 400 ms — inside every desktop's default, and
/// longer than a hand takes to press twice on purpose.
pub(crate) const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(400);

/// Whether a press at (`column`, `row`) at `now` completes a double click
/// begun by `last`.
pub(crate) fn is_double_click(
    last: Option<(std::time::Instant, u16, u16)>,
    now: std::time::Instant,
    column: u16,
    row: u16,
) -> bool {
    last.is_some_and(|(at, c, r)| {
        c == column && r == row && now.saturating_duration_since(at) <= DOUBLE_CLICK
    })
}

/// 框的四個角。`top` 說上下，`inner` 說是不是朝着正文的那一邊。
///
/// `double` ＝ 有焦點那一圈。Warning: **雙線沒有圓角**——Unicode 裏就沒有這四個字
/// （`╔╗╚╝` 只有直角），所以有焦點的時候那一圈是方的，沒焦點是圓的。
fn corner(side: Side, top: bool, inner: bool, double: bool) -> &'static str {
    let left = match side {
        Side::Left => !inner,
        Side::Right => inner,
    };
    match (double, top, left) {
        (false, true, true) => "╭",
        (false, true, false) => "╮",
        (false, false, true) => "╰",
        (false, false, false) => "╯",
        (true, true, true) => "╔",
        (true, true, false) => "╗",
        (true, false, true) => "╚",
        (true, false, false) => "╝",
    }
}

/// [`sidebar_shell`] 交還給內容的那幾樣：能寫字的地方，以及標題那一行的樣式。
pub(crate) struct Shell {
    /// 留白那一格；字從 `from + 1` 起。
    pub(crate) from: u16,
    /// 正文能用到哪一欄（不含）。
    pub(crate) to: u16,
    /// **標題那一行的樣式**——上邊就是它，有焦點時金底深字。面板自己要在那一行
    /// 上再寫點什麼（根目錄名、命中數目）就用它。
    pub(crate) head: Style,
    /// 標題寫完之後的那一欄。面板自己的那句話從這裏加兩格空氣接上去。
    pub(crate) head_at: u16,
    /// 標題行加正文，**不含底邊**。
    pub(crate) area: Rect,
    /// **底邊在哪一行**，`None` ＝ 窗口矮到沒有底邊。
    ///
    /// 交出來是為了讓面板自己在上面寫「讀到第幾行」——那個數要先折過行纔算得
    /// 出來，而折多寬又要先有這個框，所以它只能在畫完之後補。
    floor: Option<u16>,
    /// 底邊那一行的墨：有焦點是金底，沒有是淡的橫線。
    pub(crate) floor_ink: Style,
    /// The two walls' columns, left one first.
    walls: (u16, u16),
    /// **How many cells one stroke of the frame takes** (`chrome::wall`): a
    /// stroke and the blank after it when ambiguous characters are wide.
    pub(crate) step: u16,
}

impl Shell {
    /// **Where words written over the top or bottom rule may start**: `x`,
    /// or the cell before it when that is where a stroke stands, so the words
    /// cover whole strokes (`chrome::on_the_rule`).
    pub(crate) fn on_the_rule(&self, x: u16) -> u16 {
        x - x.saturating_sub(self.walls.0) % self.step
    }

    /// **A rule from wall to wall on row `y`**, a tee at each end, its strokes
    /// on the same cells as the top rule's.
    pub(crate) fn rule_across(
        &self,
        buf: &mut ratatui::buffer::Buffer,
        y: u16,
        tee: (&str, &str),
        stroke: &str,
        style: Style,
    ) {
        let (a, b) = self.walls;
        put_text(buf, a, y, a + self.step, tee.0, style);
        let mut x = a + self.step;
        while x < b {
            put_text(buf, x, y, b, stroke, style);
            x += self.step;
        }
        put_text(buf, b, y, b + self.step, tee.1, style);
    }
}

/// **邊欄底邊左端：讀到第幾行 / 共幾行。**
///
/// `at >= all` ＝ 整份都在眼前，不寫——數字出現本身就是「還有沒露出來
/// 的」。和浮窗底邊逐字同形（`panel.rs`）。怎麽翻寫在命令行，問的是那幾個鍵
/// 按下去動不動（`hint.rs` 的 `the_way_back_to_the_list`）。
///
/// Warning: **數字兩邊各留一格空氣。** 貼着角寫出來的是「╰8/11───」，讀起來像
/// 被擠出去的。
pub(crate) fn count_on_the_floor(frame: &mut Frame, shell: &Shell, at: usize, all: usize) {
    let (Some(y), true) = (shell.floor, at < all) else {
        return;
    };
    put_text(
        frame.buffer_mut(),
        shell.from + 1,
        y,
        shell.to,
        &format!(" {at}/{all} "),
        shell.floor_ink,
    );
}

/// **The sidebar's 百科 page** (#287): the entry the cursor is on, kept in
/// place. The name in 金, the breadcrumb set back, sub-headings in 金 at the
/// depth they have *within* the entry, and the global entries under 「全局」.
fn draw_wiki(frame: &mut Frame, editor: &Editor, config: &Config, side: Side, area: Rect) {
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    let text = ground.fg(ink.text());
    let head = ground.fg(ink.gold()).add_modifier(Modifier::BOLD);
    let quiet = ground.fg(ink.quiet());
    frame.render_widget(Clear, area);
    vertical::clear_wide_left_edge(frame.buffer_mut(), area);
    // Warning: **百科這一扇也有標題行。** 上邊框佔着那一行，所以它也得有一個名字——
    // 五扇面板都有，剩它一扇沒有就不整齊。
    let name = yumete_core::messages::say(Info::Wiki.tag(), &[]);
    let shell = sidebar_shell(frame, editor, ink, ground, side, area, &name);
    let (from, to) = (shell.from, shell.to);
    let buf = frame.buffer_mut();
    let mut area = shell.area;
    area.y += 1;
    area.height = area.height.saturating_sub(1);
    let from_x = from + 1;
    let bottom = area.y + area.height;
    let width = to.saturating_sub(from_x).max(1) as usize;
    // Warning: **走不到這裏了**（#426）：`draw_wiki` 只在 `info_now()` 答「百科」
    // 的時候纔叫得到，而那一句本身就要求 `wiki_here()` 有東西。留着當個兜底。
    let Some(view) = editor.wiki_here() else {
        return;
    };
    // Warning: **`y` 是**這一條**裏的第幾行，不是屏幕的第幾行。** 屏幕那一行是
    // `area.y + y - scroll`——`scroll` 之前的照走不畫，這樣
    // 折行、表格、分隔綫的計算一個字都不用動，而 `j` 真的翻得動。
    let deep = bottom.saturating_sub(area.y) as usize;
    let mut scroll = editor.wiki_scroll_now().0;
    let mut rows: Vec<WikiRow> = Vec::new();
    // **走一趟，順手把底在哪帶回來。** 走完了就說明這一條
    // 的最後一行已經在眼前——這時候纔夾得出 `scroll` 的上限，而且正是需要夾的
    // 那一刻；沒走完就說明下面還有，本來也不用夾。`G` 存的是 `usize::MAX`，所以
    // 它走的是整條（一條兩萬行的詞條走一趟是二十毫秒，一次 `G` 一趟，不是一幀
    // 一趟）。
    let total = walk_wiki(
        &view, width, scroll, deep, &mut rows, head, quiet, text, ink,
    );
    if let Some(total) = total {
        let last = total.saturating_sub(deep);
        if scroll > last {
            scroll = last;
            rows.clear();
            walk_wiki(
                &view, width, scroll, deep, &mut rows, head, quiet, text, ink,
            );
        }
    }
    editor.set_wiki_scroll(scroll);
    for (y, row, style, inks) in rows {
        let y = area.y + (y - scroll) as u16;
        // **詞條是 Markdown，照 Markdown 畫**，`## 別名` 不許原樣躺在邊欄裏。
        //
        // Warning: **只有正文那一種行**。`walk_wiki` 也交標題行與分隔綫，那是面板
        // 自己的家具，各有各的墨色（同 `panel.rs` 裏那一條規矩）。
        match (inks, style == text) {
            (Some(inks), _) => put_inked(buf, from_x, y, to, &row, &inks, style),
            (None, true) => put_marked_text(buf, from_x, y, to, &row, style, ink),
            (None, false) => put_text(buf, from_x, y, to, &row, style),
        };
    }
    // **讀到第幾行 / 共幾行**，寫在底邊左端。
    //
    // Warning: **總數要再走一趟。** 上面那一趟走到屏幕滿了就停（那是它便宜的原
    // 因），所以它多半不知道總數。這一趟靠 `scroll = CAP、deep = 0` 空走：一行
    // 都不收，走過 `CAP` 行就放棄回 `None`——一條長到那個地步的詞條，每一幀重
    // 數一遍不值得，那時候就不寫數字。
    const CAP: usize = 5_000;
    let mut nothing = Vec::new();
    let all =
        total.or_else(|| walk_wiki(&view, width, CAP, 0, &mut nothing, head, quiet, text, ink));
    // What the four paging keys can move; an entry too long to count has
    // more than any of them.
    editor.note_sidebar_room(Some(all.map_or(usize::MAX, |all| all.saturating_sub(deep))));
    if let Some(all) = all {
        count_on_the_floor(frame, &shell, (scroll + deep).min(all), all);
    }
}

/// A screen row of the 百科 panel: which row, its words, its ink, and for a
/// line read as Markdown the ink of each character over that.
type WikiRow = (usize, String, Style, Option<Vec<Style>>);

/// **百科那一條攤成屏幕行**，把落在 `[scroll, scroll + deep)` 裏的收進 `rows`。
///
/// 回 `Some(總行數)` 當這一條走完了——也就是底已經在眼前；回 `None` 當它在夠了
/// 一頁的地方停下，那時候下面還有，總數既不知道也用不着。上限與畫的那一趟同一
/// 個，所以數一遍不比畫一遍貴。
#[allow(clippy::too_many_arguments)]
fn walk_wiki(
    view: &yumete_core::editor::WikiView<'_>,
    width: usize,
    scroll: usize,
    deep: usize,
    rows: &mut Vec<WikiRow>,
    head: Style,
    quiet: Style,
    text: Style,
    ink: crate::theme::Palette,
) -> Option<usize> {
    use yumete_core::editor::WikiLine;
    let stop = scroll.saturating_add(deep);
    let mut y = 0usize;
    // **The entry's own lines are Markdown, read whole and folded after**
    // (`marked_rows`). A line above the page that fits in one row is counted
    // without being read: its marks could only make it shorter.
    let read = |rows: &mut Vec<WikiRow>, y: &mut usize, s: &str| {
        if *y < scroll && yumete_cjk::str_width(s) <= width {
            *y += 1;
            return true;
        }
        for row in marked_rows(s, width, ink) {
            if *y >= stop {
                return false;
            }
            if *y >= scroll {
                rows.push((*y, row.text, text, Some(row.inks)));
            }
            *y += 1;
        }
        true
    };
    let line = |rows: &mut Vec<WikiRow>, y: &mut usize, s: &str, style: Style| {
        let chars: Vec<char> = s.chars().collect();
        for (a, b) in yumete_core::wrap::line_rows(s, width) {
            if *y >= stop {
                return false;
            }
            if *y >= scroll {
                let row: String = chars[a.min(chars.len())..b.min(chars.len())]
                    .iter()
                    .collect();
                rows.push((*y, row, style, None));
            }
            *y += 1;
        }
        true
    };
    let mixed = view.parts.iter().any(|p| p.global) && view.parts.iter().any(|p| !p.global);
    let mut global_said = false;
    for (i, part) in view.parts.iter().enumerate() {
        if i > 0 {
            y += 1;
            let mark = match mixed && part.global && !global_said {
                true => {
                    global_said = true;
                    format!("── {} ──", say!("wiki.global"))
                }
                false => "──".to_string(),
            };
            if !line(rows, &mut y, &mark, head) {
                return None;
            }
        }
        if !line(rows, &mut y, &view.name, head) {
            return None;
        }
        if !part.trail.is_empty() && !line(rows, &mut y, &part.trail.join(" › "), quiet) {
            return None;
        }
        y += 1;
        // **A table is drawn as a table here too.** Wrapped like prose a grid
        // stops being one — the tail of every row lands under the head of the
        // next — so, as in the float (`panel::table_rows`): lay it out at the
        // width there is, never wrap it, and cut what will not fit.
        let mut at = 0;
        let body: Vec<&str> = part
            .lines
            .iter()
            .map(|one| match one {
                WikiLine::Heading(_, title) => *title,
                WikiLine::Text(t) => *t,
            })
            .collect();
        while at < part.lines.len() {
            // Warning: **Stop at the foot of the page.** Walking on to the end
            // of the entry would wrap every one of its lines into row ranges it
            // then throws away — 20 ms a frame on a 20000-line entry.
            if y >= stop {
                return None;
            }
            let table = matches!(&part.lines[at], WikiLine::Text(t) if panel::is_table_row(t));
            if !table {
                let drawn = match &part.lines[at] {
                    WikiLine::Heading(depth, title) => line(
                        rows,
                        &mut y,
                        &format!("{} {title}", "#".repeat(*depth)),
                        head,
                    ),
                    WikiLine::Text(t) => read(rows, &mut y, t),
                };
                if !drawn {
                    return None;
                }
                at += 1;
                continue;
            }
            let from = at;
            while at < part.lines.len()
                && matches!(&part.lines[at], WikiLine::Text(t) if panel::is_table_row(t))
            {
                at += 1;
            }
            for row in panel::table_rows(&body[from..at], width) {
                if y >= stop {
                    return None;
                }
                // 表格的行也照同一條規矩：`scroll` 之前的照走不畫。
                if y >= scroll {
                    rows.push((y, row, text, None));
                }
                y += 1;
            }
        }
    }
    Some(y)
}
