use super::*;

/// What the mark under the caret says: a half-typed command, or a half-typed
/// code (Feature #211).
///
/// Two callers with one answer — the HUD row and the command row's right end
/// (the status line's, with no command row) — so the two surfaces can never
/// disagree about what is being typed.
///
/// **編碼不走這一支。** 它站在底行那一條候選的前頭；這裏和狀態行右端再各寫一份
/// 的話，就只是同一串碼畫三次。
pub(crate) fn hud_line(editor: &Editor) -> String {
    if editor.prompt().is_some() {
        return String::new();
    }
    match editor.mode() {
        Mode::Normal => editor.typed_so_far(),
        _ => String::new(),
    }
}

/// The **HUD**: what you have typed, beside the caret.
///
/// The command row's right end is where vim's showcmd puts this, and it is
/// twenty rows from where the eyes are. So it is drawn twice: there, and here,
/// one row under the caret — small, 金 on the band, and gone the moment the
/// command completes. What it says is [`hud_line`]'s to decide.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_hud(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    page: Rect,
    caret: crate::chrome::Spot,
    panels: &[Rect],
    candidate_panel: bool,
) {
    let how = editor.hud();
    if how == Hud::Off {
        return;
    }
    let typed = hud_line(editor);
    if typed.is_empty() || page.height < 2 {
        return;
    }
    let ink = crate::theme::Palette::of(config);
    let (caret_x, caret_y) = caret.at;
    if how == Hud::Full {
        draw_hud_panel(
            frame,
            config,
            ink,
            page,
            caret,
            &typed,
            panels,
            candidate_panel,
        );
        return;
    }
    // A 藥丸, not a thread (#284): the corner still points back at the caret,
    // and a cell of ground closes the other end, so what is drawn reads as one
    // small object rather than as a line trailing off the writing. Every
    // corner is as wide as the others (two cells under
    // `ambiguous_width = "wide"`), so the width does not depend on which
    // corner the placement ends up choosing.
    let corner_w = yumete_cjk::str_width("╰") as u16;
    let width = yumete_cjk::str_width(&typed) as u16 + 2 + corner_w;
    if width >= page.width {
        return;
    }
    let right = page.x + page.width;
    // **Never over the writing.** Starting at the caret's own column would
    // paint over whatever is on the row below — 整整 covered by `╰ 30`, and
    // in 縱書 over a live 縱, with the leading `╰` swallowed by a wide
    // glyph's second cell. So it goes where nothing is drawn: the margin is
    // the only part of a page that is not somebody's writing.
    //
    // **And margin is a run of blank cells, not the column after the last
    // glyph.** The latter is the margin only on a page that fills left to
    // right. 縱書 fills right to left, so on every row that holds any writing
    // at all that column lands hard against the right edge, no candidate can
    // fit, and **the HUD would never be drawn for a vertical reader**. Runs
    // are the same answer in both directions, and they also find the gap
    // between two short 縱 that a scan for the last glyph walks straight past.
    let free_runs = |frame: &mut Frame, y: u16| -> Vec<(u16, u16)> {
        let mut free = vec![true; page.width as usize];
        {
            let buf = frame.buffer_mut();
            for i in 0..page.width {
                let Some(cell) = buf.cell((page.x + i, y)) else {
                    continue;
                };
                let symbol = cell.symbol();
                if symbol.trim().is_empty() {
                    continue;
                }
                // **The whole glyph, not the cell it starts in.** A wide
                // character's second cell reads back empty, and writing into it
                // is writing into the middle of a 漢字: the terminal never
                // receives it, so the mark simply vanishes.
                for k in 0..yumete_cjk::str_width(symbol).max(1) as u16 {
                    if let Some(slot) = free.get_mut((i + k) as usize) {
                        *slot = false;
                    }
                }
            }
        }
        let mut runs = Vec::new();
        let mut i = 0usize;
        while i < free.len() {
            if !free[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < free.len() && free[i] {
                i += 1;
            }
            runs.push((page.x + start as u16, page.x + i as u16));
        }
        runs
    };
    // **Anchor, then take the nearest — not the first that fits.**
    //
    // The old rule was 「the row below, else the row above」, and it went wrong
    // exactly where it mattered: a short line being typed with a long line of
    // prose under it put the HUD at the *far end of that prose*, half a screen
    // from the caret, while the empty margin one row up went unused. Whether
    // the mark landed near the eye was decided by how long somebody else's
    // sentence happened to be.
    //
    // This is the placement problem every floating UI has — an anchor (the
    // caret), a **flip** when the preferred side does not fit, a **shift**
    // along the other axis to stay inside the page — with one addition that
    // the usual libraries leave to the caller: the candidates are *scored*, and
    // the winner is the one whose drawn corner ends up closest to the anchor.
    // A row costs eight columns, four 漢字: a mark one row away and level with
    // the caret beats a mark on the caret's own row thirty columns to the
    // right.
    //
    // The caret's own row is a candidate too, and in 橫排 usually the winner:
    // while a sentence is being typed the caret is at the end of it, so the
    // margin immediately to its right is both empty and as near as anything
    // can be.
    let mut best: Option<(u16, u16, u32, String)> = None;
    for step in [0i32, 1, -1, 2, -2] {
        let y = caret_y as i32 + step;
        if y < page.y as i32 || y >= (page.y + page.height) as i32 {
            continue;
        }
        let y = y as u16;
        for (lo, hi) in free_runs(frame, y) {
            // On the caret's own row, stay off the caret and leave it one cell
            // of air on whichever side the mark lands — a mark butted against
            // the character being typed reads as part of it. The caret may be
            // sitting on a wide glyph, so its own cell is two, and the run is
            // cut into the piece before it and the piece after.
            let mut spans = Vec::new();
            if step == 0 {
                let shut = caret_x.saturating_sub(1);
                if lo < shut {
                    spans.push((lo, hi.min(shut)));
                }
                if hi > caret_x + 2 {
                    spans.push((lo.max(caret_x + 2), hi));
                }
            } else {
                spans.push((lo, hi));
            }
            for (lo, hi) in spans {
                if hi.saturating_sub(lo) < width {
                    continue;
                }
                let x = caret_x.clamp(lo, hi - width);
                // The mark points back at the caret, and which end it hangs
                // from depends on which side of the caret the margin turned out
                // to be: in 橫排 nearly always the right, in 縱書 nearly always
                // the left. A corner pointing away from the caret is worse than
                // no corner at all.
                let leftward = x + width <= caret_x;
                let near = if leftward { x + width - corner_w } else { x };
                let score = near.abs_diff(caret_x) as u32 + step.unsigned_abs() * 8;
                let corner = match (step.signum(), leftward) {
                    (1, false) => '╰',
                    (1, true) => '╯',
                    (-1, false) => '╭',
                    (-1, true) => '╮',
                    _ => '─',
                };
                let text = if leftward {
                    format!(" {typed} {corner}")
                } else {
                    format!("{corner} {typed} ")
                };
                if best.as_ref().is_none_or(|(_, _, was, _)| score < *was) {
                    best = Some((x, y, score, text));
                }
            }
        }
    }
    let Some((x, y, _, text)) = best else {
        return;
    };
    let style = Style::default()
        .bg(ink.at(yumete_config::rung::BAND))
        .fg(ink.gold());
    put_text(frame.buffer_mut(), x, y, right, &text, style);
}

/// `:view-hud full`: the same string in a **bordered panel, pinned under the
/// caret** — and over whatever is written there (#284).
///
/// The frame and the covering are one decision. A 藥丸 needs five blank cells
/// on one row and can nearly always find them; a panel needs a 3 × (寬+2)
/// rectangle *near the caret*, which a page of prose does not have — so the
/// frame forces the covering. And the converse: once the mark stands on the
/// same paper as the manuscript, nothing but the ring says which characters
/// are not the writer's.
///
/// What that costs is not 「some prose」. In Normal the HUD carries
/// [`Editor::typed_so_far`], so a panel two rows under the caret hides exactly
/// the characters `3`, `2t` and `d3l` are counting. `basic` is one word away
/// for anyone who would rather keep them.
///
/// It keeps off the other panels, which it cannot see: reading the
/// buffer back cannot tell a drawn 漢字 from a drawn ring, and this level
/// covers 漢字 on purpose. So every panel says where it went (`panels`), and
/// the candidate panel — which wants this same cell and is drawn after — wins
/// outright.
#[allow(clippy::too_many_arguments)]
fn draw_hud_panel(
    frame: &mut Frame,
    config: &Config,
    ink: crate::theme::Palette,
    page: Rect,
    caret: crate::chrome::Spot,
    typed: &str,
    panels: &[Rect],
    candidate_panel: bool,
) {
    if candidate_panel {
        return;
    }
    let (caret_x, caret_y) = caret.at;
    // The walls take `chrome::wall` cells each.
    let wall = crate::chrome::wall();
    let typed_w = yumete_cjk::str_width(typed) as u16;
    let width = typed_w + typed_w % wall + 2 * wall;
    if width > page.width || page.height < 3 {
        return;
    }
    // Pinned: the column is the caret's, shifted only as far as the page edge
    // makes it. 位置更固定 is what was asked for — a mark that moves with the
    // shape of somebody else's sentence is one the eye has to look for.
    let x = caret_x.min(page.x + page.width - width);
    // Under the caret, and above it when there is no room below. Never *on*
    // it: the character being typed is the one thing the panel must not hide.
    let below = caret_y + 1;
    let above = caret_y.saturating_sub(3);
    let fits = |y: u16| {
        y >= page.y
            && y + 3 <= page.y + page.height
            && !panels
                .iter()
                .any(|p| p.x < x + width && x < p.x + p.width && p.y < y + 3 && y < p.y + p.height)
    };
    let y = if fits(below) {
        below
    } else if caret_y >= page.y + 3 && fits(above) {
        above
    } else {
        // Every place it could stand is somebody else's panel, and a panel
        // with a hole punched in it is worse than one mark fewer.
        return;
    };
    let panel = Rect::new(x, y, width, 3);
    let inside = crate::chrome::draw(
        frame,
        panel,
        &crate::chrome::Ring {
            foot: None,
            rounded: config.panel.rounded,
            open_sides: false,
            // The same ring at the same rung as every other panel on the screen:
            // what separates a panel from the page is its rule and its 金墨, not a
            // lighter ground.
            border: Style::default()
                .fg(ink.rule())
                .bg(crate::chrome::panel_ground(ink)),
            ground: Style::default().bg(crate::chrome::panel_ground(ink)),
            // No name: it is one line of what you just typed, and a title over it
            // would be taller than the thing it names.
            title: None,
        },
    );
    put_text(
        frame.buffer_mut(),
        inside.x,
        inside.y,
        inside.x + inside.width,
        typed,
        Style::default().bg(ink.paper()).fg(ink.gold()),
    );
}
