use super::*;

/// The **question panel**: the editor has stopped, and this is what it asked.
///
/// Drawn last and in the middle, which is the opposite of every other panel
/// here — the which-key menu, the candidate list and the command menu all dodge
/// the caret, because they are things you read *while* you write. This one is
/// not: the editor is stopped behind it (`Editor::on_key` gives it every key),
/// and a modal question that hides in a corner is one a writer answers without
/// reading. Centre, border, name in gold — #273's panel, at the middle.
/// **替換走到哪了**，畫在剛纔問話那一扇窗的位置上。
///
/// 和 [`draw_query`] 同一個殼、同一個落點：按下 `y` 的那一下窗不該跳走，它只是
/// 從一個問句變成一條進度。所以這一支是那一支去掉選項、加上一條槽和一個檔名。
///
/// Warning: **問句站着的時候不畫**——按了 `Esc` 之後擺在那裏的是那一問，兩扇疊在
/// 同一個位置上就只剩一團亂碼。
pub(crate) fn draw_replacing(frame: &mut Frame, editor: &Editor, config: &Config, area: Rect) {
    if editor.query().is_some() {
        return;
    }
    let Some((done, total, name)) = editor.replace_progress() else {
        return;
    };
    let ink = crate::theme::Palette::of(config);
    let head = say!("search.replacing-progress", done, total);
    let foot = say!("hint.replacing.stop");
    let inner = [&head, &name, &foot]
        .iter()
        .map(|line| yumete_cjk::str_width(line))
        .max()
        .unwrap_or(0)
        .max(30);
    // A cell of air inside each wall; the walls take `chrome::wall` cells each.
    let wall = crate::chrome::wall() as usize;
    let inner = inner + inner % wall;
    let width = (inner + 2 + 2 * wall).min(area.width as usize) as u16;
    // 三行正文（數字、槽、檔名）＋ 一行空＋ 一行鍵提示 ＋ 上下兩道牆。
    let height = 7u16;
    if width < 16 || height + 2 > area.height {
        return;
    }
    let Some(panel) = crate::chrome::place(area, (width, height), crate::chrome::Anchor::Centre)
    else {
        return;
    };
    let inside = crate::chrome::draw(
        frame,
        panel,
        &crate::chrome::Ring {
            foot: None,
            rounded: config.panel.rounded,
            open_sides: false,
            border: Style::default()
                .fg(ink.rule())
                .bg(crate::chrome::panel_ground(ink)),
            ground: Style::default().bg(crate::chrome::panel_ground(ink)),
            title: Some((
                say!("write.oversize-title"),
                Style::default()
                    .fg(ink.gold())
                    .bg(crate::chrome::panel_ground(ink)),
            )),
        },
    );
    let ground = Style::default();
    let limit = inside.x + inside.width;
    let left = inside.x + 1;
    let room = (inside.width as usize).saturating_sub(2);
    let buf = frame.buffer_mut();
    put_fit(buf, left, panel.y + 1, limit, &head, ground.fg(ink.text()));
    // **槽畫成兩段同一個字符，分色**——不是 `█` 配 `░`：那兩個字在不同字體下
    // 寬窄不一樣，而這一條要和上下兩行逐格對齊。
    //
    // Counted in strokes, not cells: under `ambiguous_width = "wide"` each
    // stroke takes two, and a bar counted in cells fills at half way.
    let room = room / yumete_cjk::str_width("─").max(1);
    let filled = match total {
        0 => 0,
        _ => room * done / total,
    };
    let bar: String = "─".repeat(room);
    put_text(buf, left, panel.y + 2, limit, &bar, ground.fg(ink.rule()));
    put_text(
        buf,
        left,
        panel.y + 2,
        limit,
        &"━".repeat(filled),
        ground.fg(ink.gold()),
    );
    // A file's name is its tail, so that is the half kept.
    put_text(
        buf,
        left,
        panel.y + 3,
        limit,
        &elide_head(&name, limit.saturating_sub(left) as usize),
        ground.fg(ink.quiet()),
    );
    put_fit(buf, left, panel.y + 5, limit, &foot, ground.fg(ink.quiet()));
}

thread_local! {
    /// Whether the frame being drawn put a question on the screen.
    static DRAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// **Whether a question was drawn since this was last asked.** One that
/// could not be placed was not, and no key may answer what nobody could
/// read.
pub(crate) fn was_drawn() -> bool {
    DRAWN.with(|drawn| drawn.replace(false))
}

pub(crate) fn draw_query(frame: &mut Frame, editor: &Editor, config: &Config, area: Rect) {
    let Some(asked) = editor.query() else { return };
    let ink = crate::theme::Palette::of(config);
    // Wide enough to read a sentence on, narrow enough to read as a panel: the
    // body is the only thing here that wraps, so it decides the width.
    let want = 56usize.min(area.width.saturating_sub(4 + 2 * crate::chrome::wall()) as usize);
    let mut body = wrap_to(&asked.body, want.max(16));
    // A choice wider than the window has its path shortened as the status
    // line shortens one, so the folder it names can still be read.
    let most = (area.width as usize).saturating_sub(2 + 2 * crate::chrome::wall() as usize);
    let keys: Vec<String> = asked
        .choices
        .iter()
        .map(|a| {
            crate::status::fit_said_naming(&format!("{}  {}", a.key, a.label), most, &asked.paths)
        })
        .collect();
    let inner = body
        .iter()
        .chain(keys.iter())
        .map(|l| yumete_cjk::str_width(l))
        .max()
        .unwrap_or(0)
        .max(yumete_cjk::str_width(&asked.title) + 2);
    // A cell of air inside each wall; the walls take `chrome::wall` cells each.
    let wall = crate::chrome::wall() as usize;
    let inner = inner + inner % wall;
    let width = (inner + 2 + 2 * wall).min(area.width as usize) as u16;
    // **A window too short for the whole of it gives up what is around the
    // question before the question**: first the two rows under the panel
    // (the status line and the command row, which the editor stopped
    // behind it is not using), then the blank row between the body and the
    // choices. Only then is the body cut, from its end, and the choices are
    // kept: a question that takes the keys has to be on the screen, and
    // what it asks about is its first lines.
    let rows = (area.height as usize).saturating_sub(keys.len());
    let (gap, spare, room) = [(1, 2, 5), (1, 0, 3), (0, 0, 2)]
        .into_iter()
        .map(|(gap, spare, taken)| (gap, spare, rows.saturating_sub(taken)))
        .find(|&(_, _, room)| body.len() <= room)
        .unwrap_or((0, 0, rows.saturating_sub(2)));
    if body.len() > room {
        body.truncate(room);
        if let Some(last) = body.last_mut() {
            *last = crate::fit::elide(&format!("{last}…"), want.max(16));
        }
    }
    let height = (body.len() + keys.len() + 2 + gap) as u16;
    // Nowhere to put it is not a reason to answer for the writer: the
    // question stays open, no key but `Esc` answers what nobody could read,
    // and the bottom row says that one is waiting.
    if width < 12 || height + spare > area.height {
        return draw_no_room(frame, config, area);
    }
    DRAWN.with(|drawn| drawn.set(true));
    let Some(panel) = crate::chrome::place(area, (width, height), crate::chrome::Anchor::Centre)
    else {
        return;
    };
    let inside = crate::chrome::draw(
        frame,
        panel,
        &crate::chrome::Ring {
            foot: None,
            rounded: config.panel.rounded,
            open_sides: false,
            border: Style::default()
                .fg(ink.rule())
                .bg(crate::chrome::panel_ground(ink)),
            ground: Style::default().bg(crate::chrome::panel_ground(ink)),
            title: Some((
                asked.title.clone(),
                Style::default()
                    .fg(ink.gold())
                    .bg(crate::chrome::panel_ground(ink)),
            )),
        },
    );
    // Warning: **The body sets no ground of its own**: text on it is
    // transparent, whatever is beneath shows through. The ring has already
    // painted the panel; text that carried its own copy of that colour would
    // drag a patch of the *old* one behind every line whenever the panel's
    // ground moves. `Cell::set_style` patches, so a style with no `bg` keeps
    // whatever is under it.
    let ground = Style::default();
    let limit = inside.x + inside.width;
    let left = inside.x + 1;
    let buf = frame.buffer_mut();
    let mut y = panel.y + 1;
    for line in &body {
        put_text(buf, left, y, limit, line, ground.fg(ink.text()));
        y += 1;
    }
    y += gap as u16;
    for (a, row) in asked.choices.iter().zip(&keys) {
        // The key is gold and what it does is text: the same two rungs the
        // which-key panel uses, so one glance reads the same way in both.
        put_text(
            buf,
            left,
            y,
            limit,
            &a.key.to_string(),
            ground.fg(ink.gold()),
        );
        put_text(
            buf,
            left + 3,
            y,
            limit,
            row.split_at(3).1,
            ground.fg(ink.text()),
        );
        y += 1;
    }
}

/// **A question is waiting and the window cannot show it**: said on the
/// bottom row, with the one key that still answers.
fn draw_no_room(frame: &mut Frame, config: &Config, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let ink = crate::theme::Palette::of(config);
    let style = Style::default()
        .fg(ink.gold())
        .bg(crate::chrome::panel_ground(ink));
    let y = area.y + area.height - 1;
    let limit = area.x + area.width;
    let said = crate::status::fit_said(&say!("ui.question-no-room"), area.width as usize);
    let buf = frame.buffer_mut();
    for x in area.x..limit {
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_symbol(" ").set_style(style);
        }
    }
    put_text(buf, area.x, y, limit, &said, style);
}
