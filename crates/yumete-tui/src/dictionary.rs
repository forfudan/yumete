use super::*;

/// 字典 asked about a character (#215). The 拆分表 is yume's, not the
/// editor's, so the question is parked in the editor and answered here —
/// before the draw, so the panel is filled on the very frame the key opened it.
pub(crate) fn answer_the_dictionary(editor: &mut Editor, ime: &ImeSession) {
    if let Some(ch) = editor.take_dictionary_query() {
        let found = ime.glosses(&ch);
        editor.set_dictionary(
            &ch,
            yumete_core::editor::Found {
                rows: found.rows,
                divided: found.divided,
            },
        );
    }
}

/// **The 字典, in the bottom layer of a slot** — Feature #215, #293.
///
/// A list of 名/值 pairs with no indent and no marks: they are lined up into
/// columns already, and a narrow slot has no cells to spend on decorating
/// them. Nothing is highlighted either — nothing here is chosen, only read —
/// so what says the keys are in it is the title, inked.
pub(crate) fn draw_dictionary(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    side: Side,
    area: Rect,
    // **這一份是文檔而不是字典**：文檔與診斷要折行，而且它們的
    // 名字是各自那扇面板的名字。
    docs: bool,
    // **照不照 Markdown 畫**，和 `docs` 是兩格：診斷是編譯器的話，不是 Markdown；
    // 而文檔照不照 Markdown 畫是**服務器自己說的**（`MarkupContent.kind`），浮窗
    // 和邊欄兩頭都問它。
    marked: bool,
) {
    if area.width < 3 || area.height == 0 {
        return;
    }
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    let text = ground.fg(ink.text());
    let head = ground.fg(ink.gold()).add_modifier(Modifier::BOLD);

    frame.render_widget(Clear, area);
    vertical::clear_wide_left_edge(frame.buffer_mut(), area);
    // Warning: **標題不反白**：上邊框就是這一行，有焦點時整行
    // 是金的，再單獨反白一次是同一句話說兩遍。
    // Warning: **hover 那一份的名字就是它那扇面板的名字**：它是一扇自己的面板
    // （`Panel::Docs`/「文檔」），浮着和進邊欄是同一件東西的
    // 兩個去處，不該有兩個名字。
    let name = match editor.info_in_this_sidebar(side) {
        Some(one) => yumete_core::messages::say(one.tag(), &[]),
        None => yumete_core::messages::say(Panel::Info.tag(), &[]),
    };
    let shell = sidebar_shell(frame, editor, ink, ground, side, area, &name);
    let (from, to, area) = (shell.from, shell.to, shell.area);

    let rows = editor.info_rows(side);
    // **邊欄窄，服務器說的話長，所以折行**，不然很多信息顯示不出來。
    //
    // Warning: **折在畫的這一頭，不在核心那一頭**：折多寬看這一欄此刻多寬，而寬度是
    // 使用者拖得動的（`空格 w` 四檔）。折完之後 `jk` 走的是**看得見的行**，這也
    // 正是讀一段長文字時想要的。
    // The ink Markdown gives each character of a row, for the rows read as
    // Markdown.
    let mut inks: Vec<Vec<Style>> = Vec::new();
    let rows = match (docs, marked) {
        // **What the server wrote as Markdown is read whole and folded
        // after** (`marked_rows`), as in the float.
        (true, true) => {
            let width = to.saturating_sub(from + 1).max(1) as usize;
            let mut folded = Vec::new();
            // A row of the answer is a line of its text, so the code lines
            // are found by the row's number.
            let code = editor.hover_code();
            for (n, row) in rows.into_iter().enumerate() {
                for read in read_rows(
                    &row.name,
                    width,
                    ink,
                    code.iter().find(|c| c.line == n),
                    None,
                ) {
                    inks.push(read.inks);
                    folded.push(yumete_core::sidebar::Row {
                        name: read.text,
                        marks: Vec::new(),
                        ..row.clone()
                    });
                }
            }
            folded
        }
        (true, false) => {
            let width = to.saturating_sub(from + 1).max(1) as usize;
            rows.into_iter()
                .flat_map(|row| {
                    let folded = match row.name.trim().is_empty() {
                        // 空行是段落之間的氣口，折行器會把它吃掉。
                        true => vec![String::new()],
                        false => wrap_to(&row.name, width),
                    };
                    // **改過的那幾段跟着折**：一段跨兩行就在兩行
                    // 上各畫一半。別的面板沒有記號，這一步對它們是空轉。
                    let mut at = 0usize;
                    folded
                        .into_iter()
                        .map(move |name| {
                            let (from, to) = (at, at + name.len());
                            at = to;
                            let marks = row
                                .marks
                                .iter()
                                .filter(|span| span.start < to && span.end > from)
                                .map(|span| span.start.max(from) - from..span.end.min(to) - from)
                                .collect();
                            yumete_core::sidebar::Row {
                                name,
                                marks,
                                ..row.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        }
        (false, _) => rows,
    };
    let visible = (area.height as usize).saturating_sub(1);
    let room = rows.len().saturating_sub(visible.max(1));
    // What the four paging keys can move, counted in the rows as folded.
    editor.note_sidebar_room(Some(room));
    let first = editor.panel_scroll().min(room);
    // 讀到第幾行，寫在底邊左端——折過行之後纔算得出，所以補在這裏。
    count_on_the_floor(frame, &shell, (first + visible).min(rows.len()), rows.len());
    let buf = frame.buffer_mut();
    for slot in 0..visible.min(rows.len().saturating_sub(first)) {
        let row = &rows[first + slot];
        // **整行鋪一層淡底**——改動那一格，色與 `:git-diff` 同一套。
        //
        // Warning: **走 `washed`，不走 `short_wash`。**
        // 響度由面積定：一整行是 1.08–1.12，幾個字纔是 3:1。浮窗那一頭也是
        // 這麽畫的（`panel.rs` 那段註釋量過），拿幾個字那一檔鋪一整行的話，
        // 同一份 diff 在兩處兩個響度。
        let style = match row.wash {
            Some(yumete_core::sidebar::Wash::Gone) => {
                text.bg(ink.washed(crate::theme::Accent::Mark))
            }
            Some(yumete_core::sidebar::Wash::Added) => {
                text.bg(ink.washed(crate::theme::Accent::Green))
            }
            None if row.is_dir => head,
            None => text,
        };
        let y = area.y + 1 + slot as u16;
        // Warning: **服務器送的是 Markdown，邊欄裏也照 Markdown 畫**——和浮窗裏那一份
        // 一個字不差。走的是正文用的那一支墨色表。
        match marked {
            true => {
                let inks = inks
                    .get(first + slot)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                put_inked(buf, from + 1, y, to, &row.name, inks, style);
            }
            // 字典那一份不是 Markdown——它是拆分與編碼，一個 `*` 就是一個 `*`。
            //
            // **切了就說一聲。** 文檔那一份折行，字典這一份是兩欄
            // 對齊的，折行會把值排到名字底下去——所以它硬切。硬切不留記
            // 號的話，「讀音　nà_nā_nuó_nuò_」看着就是一條讀完了的答案，而它
            // 後面還有。`clip` 是浮窗切標題用的那一支，連「…」在寬字體下佔兩
            // 格這件事也一起算過了。
            false => {
                let room = to.saturating_sub(from + 1) as usize;
                // **鋪底色就鋪整行**：半行底色讀起來是兩塊東西，而
                // 這一行說的是「這一整行是刪掉的／新添的」。
                let shown = match row.wash.is_some() {
                    true => {
                        let cut = elide(&row.name, room);
                        let wide = yumete_cjk::str_width(&cut);
                        format!("{cut}{}", " ".repeat(room.saturating_sub(wide)))
                    }
                    false => elide(&row.name, room),
                };
                put_text(buf, from + 1, y, to, &shown, style);
                // **真改掉的那幾段再蓋一遍，底重一檔**——和浮窗
                // 那一頭逐格相同（`panel.rs` 的 `Body::Tinted`）。只鋪整行那一層
                // 的話，說得出「這一稿」說不出「改了哪幾個字」。
                if let Some(accent) = match row.wash {
                    Some(yumete_core::sidebar::Wash::Gone) => Some(crate::theme::Accent::Mark),
                    Some(yumete_core::sidebar::Wash::Added) => Some(crate::theme::Accent::Green),
                    None => None,
                } {
                    let strong = style.bg(ink.vcs(accent));
                    for at in &row.marks {
                        let (Some(before), Some(text)) =
                            (row.name.get(..at.start), row.name.get(at.clone()))
                        else {
                            continue;
                        };
                        let x = from + 1 + yumete_cjk::str_width(before) as u16;
                        put_text(buf, x, y, to, text, strong);
                    }
                }
            }
        };
    }
}
