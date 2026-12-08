use super::*;

/// How many rows a menu takes when the window is small, and how many a picker
/// takes always.
///
/// Helix caps its completion popup and scrolls it, and the reason is not screen
/// real estate but reading: a list you have to search is not a list you can
/// glance at. Twenty-odd commands laid out across the whole page would hide
/// the very document the command is about to act on.
///
/// How many columns the `:` menu may spread into.
///
/// The width is what the columns fill (#372), but not without end: past a
/// half-dozen the eye has to find its way back across too far a page, and a
/// menu that has to be *searched* is no longer glanced at.
pub(crate) const MENU_COLUMNS: usize = 6;

/// The picker's height, and only the picker's: the `:` menu is laid out from
/// the width it has (#372).
const MENU_ROWS: usize = 8;

/// The widest a menu gets. Past this the eye stops reading a row as one thing.
const MENU_WIDTH: u16 = 56;

/// The widest the `::` panel gets (Feature #224).
///
/// Wider than [`MENU_WIDTH`], because a row there is not a name — it is a
/// sentence saying what the command does, and that sentence is the whole
/// reason the panel is open. At 56 cells 「段組：把竪排的頁面橫着分成幾條，右上
/// 讀到左上，」 stops there, on a comma. This is about a printed line's
/// measure: long enough for most of the corpus to land whole, short enough
/// that the eye still comes back to the left edge without hunting.
const LOOKFOR_WIDTH: u16 = 78;

struct List<'a> {
    items: &'a [Row],
    /// Which entry has to stay on screen.
    focus: usize,
    /// Which entry is inked, if any.
    highlight: Option<usize>,
    /// The line under it: a count, and what the inked entry means.
    footer: &'a str,
    /// Whether it may spread across the window.
    columns: bool,
    /// **說明寫在單子上面，橫線隔開**（照 helix 的命令面板）。
    ///
    /// 一段一行，太長的自己折，可以多行，隨內容高矮。空的就是沒有說明塊，也沒有
    /// 那道橫線。
    about: &'a [String],
    /// **What a switch is now**, the last line of the block, with the word
    /// inked: gold for on, quiet for off. `None` for every list but the `:`
    /// panel on a switch command.
    state: Option<bool>,
    /// **撑滿終端的寬度**，右邊空着也認：那片空白是留給說明的。
    wide: bool,
    /// **下邊框壓在狀態欄那一行上**（同 helix）：命令行和它之間
    /// 不隔着一行別的東西。
    over_status: bool,
    /// **深到和命令面板一樣**：窗口的三分之二，不是挑選器那個寫死
    /// 的八行。
    ///
    /// `::` 那一張單子兩樣都不是：它不分欄（每一行是一句話，欄會把句子切碎），
    /// 可是它也不是挑選器那種「幾百條路徑，怎麼擺都擺不下」——它是一張**排過序
    /// 的短名單**，而讀者要的正是多看幾條，所以借命令面板的高度那一套。
    deep_as_the_page: bool,
    /// The name in the top-left of the ring, the way a which-key panel is
    /// named — a floating rectangle with no edge and no name is a thing that
    /// appeared, not a panel that opened.
    title: &'a str,
    /// The widest one entry may be, padding and all.
    ///
    /// [`MENU_WIDTH`] for a list of names; [`LOOKFOR_WIDTH`] for the one list
    /// whose rows are sentences.
    cap: usize,
    /// **The whole list, and its widest entry** — what the shape is measured
    /// from, whatever is being shown right now (#372).
    ///
    /// Not `items`, which is what is left after what has been typed. A shape
    /// worked out from the *filtered* list moves under the reader's hands:
    /// the panel that was six columns of eight when they pressed `:` would be
    /// two of eight by the time they had typed `view`, and a place on the page
    /// is only worth learning if it stays where it was. `None` for a list with
    /// no unfiltered form — a picker's paths, a search's answers.
    whole: Option<(usize, usize)>,
}

/// One line of a list panel: what to type, and — for the rows that need it —
/// a word beside it in the quiet ink (#291).
///
/// **The note is dropped before the text is.** It explains the row; it is not
/// the row, and a column too narrow for both has to keep the half you would
/// type.
struct Row {
    text: String,
    note: Option<String>,
    /// **淡一點**：這一行是猜的，不是打出來的那幾個字母開頭的。
    ///
    /// `:` 那一行上 ⇥ 走的是前綴配中的那些；模糊猜出來的只是說「你要的也許是
    /// 這個」，走不到。顏色說的就是這件事。
    dim: bool,
}

impl Row {
    fn plain(text: String) -> Self {
        Row {
            text,
            note: None,
            dim: false,
        }
    }

    /// How wide the row wants to be, note and all.
    fn width(&self) -> usize {
        let mut w = yumete_cjk::str_width(&self.text);
        if let Some(note) = &self.note {
            w += NOTE_GAP + yumete_cjk::str_width(note);
        }
        w
    }
}

/// The air between a row's name and its note.
const NOTE_GAP: usize = 2;

/// Draw a compact list just above `bottom`, scrolled so `selected` is on it.
///
/// One column, capped, with a footer naming where you are in the list and what
/// the highlighted row means. Both the `:` menu and the pickers use it, so they
/// look like one idea rather than two.
///
/// Returns the rectangle it covered, so a pinned HUD can keep off it (#284).
///
/// Reading the drawn buffer back answers 「is anything there」 for every kind
/// of thing at once — writing, this menu, the picker, a panel's ring — and
/// that is not enough for the HUD's collision avoidance: `:view-hud full`
/// covers writing on purpose, so 「有字」 and 「有面板」 stop reading alike and
/// every panel has to say where it put itself.
fn draw_list(
    frame: &mut Frame,
    ink: crate::theme::Palette,
    rounded: bool,
    area: Rect,
    bottom: u16,
    list: List,
) -> Option<Rect> {
    let List {
        items,
        focus,
        highlight,
        footer,
        columns,
        about,
        state,
        wide,
        over_status,
        deep_as_the_page,
        title,
        cap,
        whole,
    } = list;
    if items.is_empty() && footer.is_empty() && about.is_empty() {
        return None;
    }
    // Twenty-six commands down one column is three screenfuls with the rest of
    // the page standing empty beside it; in three columns it is one glance.
    // Column-major, so reading runs *down* and then across — the way a list of
    // files does, and the way the numbers on it stay in order.
    //
    // **Each column is as wide as its own longest entry**, not as the longest
    // entry anywhere in the list. Otherwise one long entry widens the six
    // columns beside it by two cells each and costs the list a whole column
    // — the seventh, the one it needs to be shown whole.
    //
    // The walls take `chrome::wall` cells each, and the list keeps a cell of
    // air inside each.
    let wall = crate::chrome::wall() as usize;
    let room = (area.width as usize).saturating_sub(2 + 2 * wall);
    let lay = |deep: usize, from: usize| -> Vec<usize> {
        let mut widths = Vec::new();
        let mut used = 0;
        for chunk in items[from.min(items.len())..].chunks(deep.max(1)) {
            let one = chunk
                .iter()
                .map(|i| i.width())
                .max()
                .unwrap_or(0)
                .saturating_add(2)
                .min(cap);
            if !widths.is_empty() && (used + one > room || widths.len() == MENU_COLUMNS) {
                break;
            }
            used += one;
            widths.push(one);
        }
        widths
    };
    //
    // **The shape is two caps and nothing else**: as deep as
    // the whole list needs, or **two thirds of the window** when that is
    // shorter; and as many columns as the width holds, up to six. The
    // entries fill it downwards and then across, so nine commands on eight
    // rows are eight and one.
    //
    // Not worked out from the number of entries — the fewest columns that
    // show them all — or the shape moves as the list does: a menu that is
    // three columns of eighteen at one moment and eight of six at the next.
    // Two caps say the same thing about every list, which is what makes a
    // place on the page worth learning.
    let (mut widths, deep) = if columns {
        // **Two thirds of the window, rings included** —— 半扇窗在
        // 24 行的窗口下是 10 行 × 6 欄 ＝ 60 格，裝不下所有命令：
        //
        // | 窗口高 | 單子 | 容量 | 正文還剩 |
        // | --- | --- | --- | --- |
        // | 12 | 6 | 36 | 4 |
        // | 24 | **14** | **84** | 8 |
        // | 36 | 22 | 132 | 12 |
        //
        // Warning: **那個 2 不許拿掉**：上下兩道框綫是真佔地方的（計數寫在下邊框
        // 上，不佔行），面板高 ＝ 行數 ＋ 2。拿掉它等於讓面板高過說好的那個比例，
        // 而矮窗口上「還剩幾行正文」正是這條規矩在守的東西。要更寬就動比例，別動它。
        let half = (area.height as usize * 2 / 3).saturating_sub(2);
        // **How many columns the width holds**, measured off the widest entry
        // the whole list has rather than off the ones left after typing — a
        // column is only as wide as its own longest row, so this is the
        // careful answer, and the careful answer is the one that does not move.
        let (total, widest) = whole.unwrap_or((items.len(), cap));
        let across = (room / widest.saturating_add(2).max(1)).clamp(1, MENU_COLUMNS);
        // …and then as deep as those columns need to be to hold the whole
        // list, up to half the window. Eight rows was a number that happened
        // to suit forty-seven commands; this is the rule that number was
        // standing in for, and it goes on being right as the list grows.
        let deep = total.div_ceil(across).clamp(1, half.max(1));
        // …and never deeper than there is anything to put in it. The whole
        // list is what the shape is measured from, not what is padded out to:
        // six blank rows under `:t`'s four commands would be a panel drawn
        // around nothing.
        let deep = deep.min(items.len().max(1));
        // …and never taller than the page will actually take. The cap above
        // is a taste rule; this one is arithmetic, and it is load-bearing:
        // the panel is `deep + 2` rows, and one row too many does not clip —
        // the guard below returns `None` and **nothing is drawn at all**.
        let deep = deep
            .min((area.height.min(bottom.saturating_sub(area.y)) as usize).saturating_sub(2))
            .max(1);
        (lay(deep, 0), deep)
    } else {
        // A picker is paths — hundreds of them, and no arrangement shows them
        // all — so it stays the glanceable eight and scrolls. A ranked list
        // asks for the page's own rule instead.
        let tall = match deep_as_the_page {
            true => (area.height as usize * 2 / 3).saturating_sub(2).max(1),
            false => MENU_ROWS,
        };
        let deep = items.len().clamp(1, tall);
        // 同上面那一支：框綫兩道是真佔地方的，高一行就整扇不畫。
        let deep = deep
            .min((area.height.min(bottom.saturating_sub(area.y)) as usize).saturating_sub(2))
            .max(1);
        (lay(deep, 0).into_iter().take(1).collect(), deep)
    };
    let across = widths.len().max(1);
    // The entries and the ring above and below them; the count is on the ring.
    let height = (deep + 2) as u16;
    if height > area.height || bottom < height {
        return None;
    }
    // Scrolled just enough: the selection stays on the list, and a list that
    // fits never scrolls at all.
    //
    // A scrolled list is measured off the rows actually on screen, not off the
    // ones above them: the column is as wide as what is *in* it.
    //
    // Warning: **the window and the columns settle each other, so one pass is not
    // enough.** Re-measuring from a scrolled row can put a long name at the head
    // of a column and cost the list a whole column — which shrinks the window
    // the first row was worked out from, and the focus falls off the end of it:
    // at 100 columns (the commonest width, and `--shot`'s default) `:` with the
    // focus on the last entry would draw entries 15..59 of 71 with **nothing
    // highlighted at all**, while the footer says `71/71`. Slide the window
    // down until it holds the focus; each pass moves it strictly further, so
    // this settles.
    let mut first = 0;
    let mut visible = (deep * across).min(items.len());
    while focus >= first + visible {
        let want = (focus + 1)
            .saturating_sub(visible)
            .min(items.len().saturating_sub(visible));
        if want <= first {
            break;
        }
        first = want;
        widths = lay(deep, first);
        visible = (deep * widths.len().max(1)).min(items.len() - first);
    }

    let inner = widths
        .iter()
        .sum::<usize>()
        .max(yumete_cjk::str_width(footer) + 2)
        .max(yumete_cjk::str_width(title) + 2);
    let inner = inner + inner % wall;
    // **撑滿終端**：右邊那片空白不是浪費，是說明塊的地方。
    let width = match wide {
        true => area.width - area.width % wall as u16,
        false => (inner + 2 * wall).min(area.width as usize) as u16,
    };
    // 說明折到框裏那麼寬，一段一段地折。
    let mut said: Vec<String> = about
        .iter()
        .flat_map(|p| fold_to_width(p, width.saturating_sub(1 + 2 * wall as u16) as usize))
        .collect();
    // 「現在：」 and the word apart, so that only the word takes the colour.
    let now = state.map(|on| {
        let word = match on {
            true => say!("label.on"),
            false => say!("label.off"),
        };
        (say!("ui.switch-now"), word, on)
    });
    if let Some((head, word, _)) = &now {
        said.push(format!("{head}{word}"));
    }
    // **Never over the row a line is typed on.** The panel's foot is on
    // `bottom`, or just above it, so a window too short for the list and
    // all of the words above it keeps the list and cuts the words from
    // their end, the cut said with an ellipsis.
    let ceiling = match over_status {
        true => bottom + 1,
        false => bottom,
    }
    .saturating_sub(area.y) as usize;
    let beside = match items.is_empty() {
        true => 2,
        // The list between its walls, and the rule above it.
        false => height as usize + 1,
    };
    let now = match said.len() + beside > ceiling {
        true => {
            said.truncate(ceiling.saturating_sub(beside));
            if let Some(last) = said.last_mut() {
                let room = width.saturating_sub(1 + 2 * wall as u16) as usize;
                *last = crate::fit::elide(&format!("{last}…"), room);
            }
            None
        }
        false => now,
    };
    // 說明塊 ＋ 一道橫線，兩樣一起加在高度上（定下來的是「panel grows」）。
    //
    // 橫線隔的是說明和單子；單子空着就不畫它，也不佔那一行。
    let ruled = !said.is_empty() && !items.is_empty();
    let block = match said.is_empty() {
        true => 0usize,
        false => said.len() + usize::from(ruled),
    };
    let height = match (said.is_empty(), items.is_empty()) {
        (true, _) => height,
        // 單子空着：整扇面板就是上下兩道框夾着那一段話。
        (false, true) => said.len() as u16 + 2,
        (false, false) => height + block as u16,
    };
    if height > area.height {
        return None;
    }
    // **下邊框壓在狀態欄上**，所以最後一行是 `bottom` 本身。
    let top = match over_status {
        true => (bottom + 1).saturating_sub(height),
        false => bottom.saturating_sub(height),
    };
    let menu = Rect::new(area.x, top, width, height);
    // The same ring, at the same rung, with its name in the same corner as the
    // which-key panel's: two panels that open in the same place and do the
    // same kind of thing should not look like two different programs.
    let inside = crate::chrome::draw(
        frame,
        menu,
        &crate::chrome::Ring {
            open_sides: false,
            // 計數寫在下邊框上，省一行——標題寫在上邊框上，同一個辦法。
            foot: match footer.is_empty() {
                true => None,
                false => Some((
                    footer.to_string(),
                    Style::default()
                        .fg(ink.quiet())
                        .bg(crate::chrome::panel_ground(ink)),
                )),
            },
            rounded,
            border: Style::default()
                .fg(ink.rule())
                .bg(crate::chrome::panel_ground(ink)),
            ground: Style::default().bg(crate::chrome::panel_ground(ink)),
            title: Some((
                title.to_string(),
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
    let text = ground.fg(ink.text());
    let quiet = ground.fg(ink.quiet());
    let on = Style::default()
        .bg(ink.text())
        .fg(crate::chrome::panel_ground(ink));

    let buf = frame.buffer_mut();
    let limit = inside.x + inside.width;
    // **說明塊，然後一道橫線。** 說明在上、單子在下，中間隔開——
    // 一句話讀得完整，而單子還是一眼掃得過去的那張單子。
    if !said.is_empty() {
        for (n, line) in said.iter().enumerate() {
            // 和單子上那幾行同一個左邊：框內一格，再一格。
            let y = menu.y + 1 + n as u16;
            match &now {
                Some((head, word, on)) if n + 1 == said.len() => {
                    let x = put_text(buf, inside.x + 1, y, limit, head, text);
                    let lit = match on {
                        true => ground.fg(ink.gold()),
                        false => quiet,
                    };
                    put_text(buf, x, y, limit, word, lit);
                }
                _ => {
                    put_text(buf, inside.x + 1, y, limit, line, text);
                }
            }
        }
        if ruled {
            let y = menu.y + 1 + said.len() as u16;
            let rule = Style::default()
                .fg(ink.rule())
                .bg(crate::chrome::panel_ground(ink));
            // 圓角方角共用這一對：圓的只圓在四個角上。
            crate::chrome::cross_rule(buf, menu, y, rule);
        }
    }
    for slot in 0..visible {
        let i = first + slot;
        if i >= items.len() {
            break;
        }
        let (column, row) = (slot / deep, slot % deep);
        let x = inside.x + widths[..column].iter().sum::<usize>() as u16;
        let end = (x + widths[column] as u16).min(limit);
        let y = menu.y + 1 + block as u16 + row as u16;
        let picked = highlight == Some(i);
        let style = match (picked, items[i].dim) {
            (true, _) => on,
            (false, true) => quiet,
            (false, false) => text,
        };
        if picked {
            for cx in x..end {
                if let Some(cell) = buf.cell_mut((cx, y)) {
                    cell.set_symbol(" ").set_style(style);
                }
            }
        }
        let after = put_fit(buf, x + 1, y, end, &items[i].text, style);
        // The note in the quiet ink — except on the inked row, where the whole
        // line is one ground and a second colour on it reads as a mistake.
        if let Some(note) = &items[i].note {
            let at = after + NOTE_GAP as u16;
            if at < end {
                let note_style = if picked { style } else { quiet };
                put_fit(buf, at, y, end, note, note_style);
            }
        }
    }
    Some(menu)
}

/// **`/` 與 `?` 那一扇：收的是什麼，大小寫怎麼算。**
///
/// `/` 放寬了智能大小寫，必須說明。替換是正則、默認嚴格
/// （[`yumete_core::editor`] 那頭的 `compile_exactly`），搜索放寬了一格——而放寬的
///那一格不說出來，讀者就無從知道 `/the` 為什麽把 `The` 也找了出來。
///
/// Warning: **只有 `/` 和 `?`。** 篩選那一族（`s`／`S`／`&`／`_`）借的是同一扇提示行，
/// 可它們各自的前綴說的是另一件事（選出、切開、只留、去掉），那幾句不歸這裏。
pub(crate) fn draw_search_hint(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    area: Rect,
    status: Rect,
) -> Option<Rect> {
    let (prefix, _) = editor.prompt()?;
    if !matches!(prefix, "/" | "?") {
        return None;
    }
    let ink = crate::theme::Palette::of(config);
    // `A-j` is the prompt's `toggle_wide_search`, named as it is bound.
    let wide = editor.place_keys_written(
        yumete_core::actions::Place::Prompt,
        yumete_core::actions::PlaceCmd::ToggleWideSearch,
    );
    let about: Vec<String> = [
        Some(say!("ui.search-is-a-regex")),
        Some(say!("ui.search-smart-case")),
        wide.map(|k| say!("ui.search-wild", k)),
    ]
    .into_iter()
    .flatten()
    .collect();
    // 面板的名字不帶提示行那個冒號：`ui.prompt-search` 是**畫在打的字前面**的那一
    // 截（「搜索:」），而環上那個名字和「命令」並排，不帶標點。
    let label = editor.prompt_label().unwrap_or_else(|| prefix.to_string());
    let title = label.trim_end_matches([':', '：', ' ']).to_string();
    draw_list(
        frame,
        ink,
        config.panel.rounded,
        area,
        status.y,
        List {
            deep_as_the_page: false,
            about: &about,
            state: None,
            wide: true,
            over_status: true,
            // 沒有單子——整扇面板就是那兩句話，底下那道橫線不必畫。
            items: &[],
            focus: 0,
            highlight: None,
            footer: "",
            columns: false,
            title: &title,
            cap: MENU_WIDTH as usize,
            whole: None,
        },
    )
}

/// The float of programs and files a shell line offers, standing on the status
/// line under the word being typed: the completion panel's look
/// (`completion.rs`), `›` on the one Tab is on.
fn draw_shell_offers(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    area: Rect,
    status: Rect,
    panel: Option<Rect>,
) -> Option<Rect> {
    let (items, picked, lead) = editor.shell_offers()?;
    let rows: Vec<yumete_core::editor::completion::CompletionRow> = items
        .iter()
        .map(|item| yumete_core::editor::completion::CompletionRow {
            label: item.clone(),
            note: None,
            folder: item.ends_with('/'),
            deprecated: false,
        })
        .collect();
    let label = editor.prompt_label().unwrap_or_default();
    // Under the word being completed, not the caret: Tab rewrites the word,
    // and a float that followed the caret would jump with every candidate.
    // Two cells back for the `› `, so the names line up with it.
    let x = (area.x + (yumete_cjk::str_width(&label) + yumete_cjk::str_width(&lead)) as u16)
        .saturating_sub(2);
    // **Above the 命令 panel**, whose words say what the line's keys do and
    // stay readable under the list; the panel keeps its place whatever the
    // list holds. Where the panel leaves too few rows above it, or is not
    // up, the list's last row is just above the status line, which stays in
    // sight.
    let wanted = config.editor.completion_page_size.max(1).min(rows.len());
    let above = panel
        .map(|panel| Rect {
            height: panel.y.saturating_sub(area.y),
            ..area
        })
        .filter(|above| above.height as usize >= wanted.min(LEAST_ABOVE));
    let (room, floor) = match above {
        Some(above) => (above, above.y + above.height),
        None => (area, status.y),
    };
    crate::completion::draw_rows(
        frame,
        config,
        room,
        floor,
        crate::chrome::Spot::cell((x, floor)),
        false,
        &rows,
        picked,
    )
}

/// The fewest rows above the 命令 panel that a shell line's list of names
/// is worth standing in: with fewer, the list stands over the panel.
const LEAST_ABOVE: usize = 3;

/// The `:` command menu — Helix's completion popup, not a wall.
pub(crate) fn draw_command_menu(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    area: Rect,
    status: Rect,
) -> Option<Rect> {
    let Some((":", _)) = editor.prompt() else {
        return None;
    };
    let ink = crate::theme::Palette::of(config);
    // **A shell line's programs and files float over the word being
    // completed**, drawn the way code completion is. The 命令 panel keeps
    // its place and keeps only what the line will do; the float is drawn
    // after it and above it, so the panel does not move as the list grows
    // and shrinks.
    let offering = editor.shell_offers().is_some();
    let float =
        |frame: &mut Frame, menu| draw_shell_offers(frame, editor, config, area, status, menu);
    let joined = |frame: &mut Frame, menu: Option<Rect>| match (menu, float(frame, menu)) {
        (Some(menu), Some(over)) => Some(menu.union(over)),
        (menu, over) => menu.or(over),
    };
    let (matches, selected) = editor.command_menu();
    let matches = match offering {
        true => Vec::new(),
        false => matches,
    };
    // Tab's pick is inked; without one nothing is, because the drawn text on
    // the command line is already saying what the guess is.
    let highlight = selected
        .filter(|_| !matches.is_empty())
        .map(|i| i.min(matches.len() - 1));
    let focus = highlight.unwrap_or(0);
    // **猜出來的那幾條跟在後面，淡一點。** 前綴配中的那些是 ⇥
    // 走得到的；這幾條只是說「你要的也許是這個」，走不到，所以顏色也不一樣。
    //
    // Warning: **門檻比 `::` 高**（`lookfor::SURE_ENOUGH`）：這裏是正在打名字的人，
    // 猜錯五條就蓋住了他真正在打的那幾條。
    // 前面幾條是前綴配中的，後面那些是猜的——同一張單子，⇥ 一路走得到。
    let exact = editor.command_rows().1;
    let items: Vec<Row> = matches
        .iter()
        // **The whole row is composed in one place** — `Choice::shown` — so
        // that what a menu draws and what the rules say it draws cannot come
        // apart: the name, the spellings worth printing beside it, and how
        // many the fold is standing in front of.
        .enumerate()
        .map(|(i, e)| Row {
            // 猜出來的那幾條淡一點：它們不是打出來的那幾個字母開頭的。
            dim: i >= exact,
            text: format!("{}{}", e.leading, e.shown()),
            // 「冰雪清韻」 beside `custom.6947b838`, for the rows whose name is
            // an identifier and not a word (#291).
            note: e.note.map(str::to_string),
        })
        .collect();
    // Only the highlighted command's help, on one line. Every command's help at
    // once would cover the page.
    // Its `help` is written in Chinese and is the key it is translated by, the
    // same as every other thing this editor says.
    // …and what it is waiting for, when it is waiting for something. A
    // prerequisite belongs *here*, before the command is run, not found out by
    // pressing Enter on `:view-hanging` on a horizontal page and watching
    // nothing happen.
    // **說的是按下 Enter 會發生什麼**，不是單子上第一條的事：在命令行打任何東西的
    // 時候，上方的說明都忠實反應按下 Enter 時會發生什麼。剛按下 `:` 的那一瞬什麼
    // 都沒打——那時候整塊不畫（no block, no rule），單子自己還在。
    // Warning: **只管「還在打命令名」那一段**。有空格之後挑的是**參數**——`:ruby ` 底下
    // 那三個 `off`／`basic`／`full`——而那時候要讀的正是挑中的那個詞是什麼意思。
    // 名字那一段不許剛按下 `:` 就說 `cd` 的事、打錯了說別人的事。
    let typed = editor.prompt().map(|(_, t)| t).unwrap_or_default();
    let about: Vec<String> = {
        match yumete_core::command::about_the_line(typed) {
            // 什麼都沒打：不畫說明，也不畫那道橫線。
            Err(None) => Vec::new(),
            // 打了一個不存在的命令：照編輯器按下 Enter 時說的那一句說。
            Err(Some(name)) => vec![say!("cmd.no-such-command", &name)],
            Ok(what) => {
                // 一支函數，它的一個參數，哪裏不對——三句話，由上而下。
                let mut lines = vec![yumete_core::messages::say(what.help, &[])];
                if let Some(word) = what.word {
                    lines.push(yumete_core::messages::say(word, &[]));
                }
                if let Some(wrong) = &what.wrong {
                    lines.push(wrong.clone());
                }
                if let Some(spelt) = &what.spelt {
                    lines.push(say!("ui.command-aliases", spelt));
                }
                // 跑不動的理由也在這裏，自成一行：它說的是**這一條**，不是單子。
                let unmet: Vec<String> = editor
                    .unmet_needs(what.needs)
                    .iter()
                    .map(|need| need.says())
                    .collect();
                if !unmet.is_empty() {
                    lines.push(say!(
                        "ui.needs-these-first",
                        unmet.join(&say!("label.comma"))
                    ));
                }
                // **A shell line says its own keys, a line apiece**: two things
                // can be on it at once, the list and the grey guess, and each
                // has its key. The panel may be this deep: whoever is on this
                // line is reading here, not the page.
                if yumete_core::command::shell_start(typed).is_some() {
                    lines.push(say!("ui.shell-line-keys.complete"));
                    lines.push(say!("ui.shell-line-keys.take"));
                    lines.push(say!("ui.shell-line-keys.history"));
                    lines.push(say!("ui.shell-line-keys.run"));
                }
                lines
            }
        }
    };
    // **一條都配不中、可是有話要說**：`:view-wrap-width 10` 的 `10` 不在
    // 任何一張詞表上，而按下 Enter 它確實會把寬度定成 10。那時候整扇面板就是那
    // 一段話，底下那道橫線不必畫——橫線隔的是說明和單子，而單子是空的。
    if matches.is_empty() && about.is_empty() {
        return joined(frame, None);
    }
    let footer = match matches.is_empty() {
        true => String::new(),
        false => format!("{}/{}", focus + 1, matches.len()),
    };
    // Spread across the window: the command list is short entries and there
    // are a couple of dozen of them, which is exactly the shape that wants
    // columns.
    // **A switch says what it is now**, before Enter turns it round. Only for
    // a line that names a command, not one still empty or misspelt.
    let state = match about.is_empty() {
        true => None,
        false => editor
            .switch_state(typed)
            .or_else(|| switch_held_here(typed, config, ime)),
    };
    let title = say!("ui.commands");
    let menu = draw_list(
        frame,
        ink,
        config.panel.rounded,
        area,
        status.y,
        List {
            deep_as_the_page: false,
            about: &about,
            state,
            wide: true,
            over_status: true,
            items: &items,
            focus,
            highlight,
            footer: &footer,
            columns: true,
            title: &title,
            cap: MENU_WIDTH as usize,
            // **The list as it stands with nothing typed** — what the shape is
            // measured from, so that typing narrows the panel without moving
            // its rows.
            whole: Some(whole_menu()),
        },
    );
    joined(frame, menu)
}

/// **The switches the front end keeps**, for the `:` panel's 「現在」 line:
/// the core cannot see the theme's fill or the input method.
fn switch_held_here(line: &str, config: &Config, ime: &ImeSession) -> Option<bool> {
    use yumete_core::command::Command;
    let head = line
        .strip_prefix(':')
        .unwrap_or(line)
        .split_whitespace()
        .next()?;
    match yumete_core::command::parse(head).ok()? {
        Command::ThemeFill(_) => Some(crate::theme::fill_in_force(config)),
        Command::Yume(_) => Some(ime.holding_the_keys()),
        Command::YumeAutocompletion(_) => Some(ime.prediction_enabled()),
        _ => None,
    }
}

/// How many entries the `:` menu holds with nothing typed, and how wide the
/// widest of them is (#372).
fn whole_menu() -> (usize, usize) {
    let rows: Vec<Row> = yumete_core::command::complete("")
        .iter()
        .map(|e| Row::plain(format!("{}{}", e.leading, e.shown())))
        .collect();
    (rows.len(), rows.iter().map(Row::width).max().unwrap_or(0))
}

/// The `::` search's answers (Feature #224).
///
/// One command a row, name first and then what it does, because *what it
/// does* is what was asked about — a column of bare names would be the
/// command menu again, and the reader who opened this line is the one who
/// could not remember a name. The score is not shown: a number beside every
/// row invites reading it as a ranking to argue with, and the order already
/// says everything it has to say.
pub(crate) fn draw_lookfor_menu(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    area: Rect,
    status: Rect,
) -> Option<Rect> {
    let Some(("::", query)) = editor.prompt() else {
        return None;
    };
    let ink = crate::theme::Palette::of(config);
    let (found, focus) = editor.lookfor_menu();
    // An empty line has nothing to answer yet, and a panel listing every
    // command in the editor is not an answer — it is the whole table.
    if found.is_empty() {
        let footer = match query.is_empty() {
            true => say!("ui.lookfor-empty"),
            false => say!("ui.lookfor-nothing", query),
        };
        draw_list(
            frame,
            ink,
            config.panel.rounded,
            area,
            status.y,
            List {
                deep_as_the_page: true,
                about: &[],
                state: None,
                wide: false,
                over_status: true,
                items: &[],
                focus: 0,
                highlight: None,
                footer: &footer,
                columns: false,
                title: &say!("ui.lookfor"),
                cap: LOOKFOR_WIDTH as usize,
                whole: None,
            },
        );
        return None;
    }
    // A row is cut with a mark rather than at the panel edge: a sentence that
    // simply stops at the ring reads as the panel being too narrow, and 「…」
    // says instead that the sentence goes on — which is what the reader has to
    // know to decide whether this is the command they meant.
    // **和窗口一樣寬**，好顯示更多說明。[`LOOKFOR_WIDTH`] 那個 78 不是這裏的上限：
    // 不然說明到一半就是 `…`——而說明正是這張單子存在的理由。
    let room = (area.width as usize).saturating_sub(4);
    // **說明寫在淡墨裏**，命令/鍵和說明一眼分得開。`Row` 的 `note` 本來就是這個——
    // 命令面板那一邊也這麼畫；把兩截拼成一個字串就成了同一種墨。
    let items: Vec<Row> = found
        .iter()
        .map(|hit| {
            let name = format!(
                "{}{}",
                hit.leading(),
                hit.written_with(|n| editor.keys_now(n))
            );
            let said = yumete_core::messages::say(hit.help(), &[]);
            let left = room.saturating_sub(yumete_cjk::str_width(&name) + NOTE_GAP);
            Row {
                text: name,
                note: Some(elide(&said, left)),
                dim: false,
            }
        })
        .collect();
    // What ⇥ will do with the highlighted row, spelled out. The one thing a
    // reader has to know here is that nothing on this line runs anything.
    // 腳注只說怎麼走這張單子。Enter 做什麼跟着挑中的那
    // 一行走——命令寫回 `:`，鍵就按下去——而那一行自己看得見，不必在這裏重說。
    let count = format!("{}/{}", focus + 1, found.len());
    let footer = say!("ui.lookfor-take", &count);
    // **挑中的那一條，說明寫全**（和 `:` 那一扇同一個形狀）。行裏那
    // 一截是截過的——`…` 收尾的正是最值得讀完的那幾條，所以塊裏寫整句。
    let about: Vec<String> = vec![yumete_core::messages::say(found[focus].help(), &[])];
    let title = say!("ui.lookfor");
    draw_list(
        frame,
        ink,
        config.panel.rounded,
        area,
        status.y,
        List {
            deep_as_the_page: true,
            about: &about,
            state: None,
            wide: true,
            over_status: true,
            items: &items,
            focus,
            // Always inked, unlike the command menu: there is no drawn on the
            // `::` line saying what ⇥ would take, so the highlight is the only
            // thing that says it.
            highlight: Some(focus),
            footer: &footer,
            // A row is a name **and** a sentence — wide, and long lists of
            // them read down, not across.
            columns: false,
            title: &title,
            cap: room + 2,
            whole: None,
        },
    )
}

// Warning: **測試模組一律擺在檔尾。** `messages.rs` 那張「每個標籤都有條目」的網把源碼
// 切在**第一個**頂格的 `#[cfg(test)]\nmod ` 處——擺在檔案中間，它後面**所有的
// `say!` 都從網裏消失**，於是測試轉而報「messages.toml 裏有一堆沒人說」。那一條
// 就寫在 `messages.rs::source` 的註釋裏。
#[cfg(test)]
mod fit_tests {
    use super::*;

    fn row(buf: &ratatui::buffer::Buffer, y: u16) -> String {
        buffer_to_text(buf)
            .lines()
            .nth(y as usize)
            .unwrap_or_default()
            .trim_end()
            .to_string()
    }

    /// **What does not fit ends with a `…`**, inside the room it was given.
    #[test]
    fn elide_ends_a_cut_with_the_mark_and_stays_inside_the_room() {
        assert_eq!(
            elide("雪下得早", 8),
            "雪下得早",
            "it fits: nothing is cut, nothing is said"
        );
        for room in 3..12 {
            let cut = elide("山路斷了，她在門口站着", room);
            assert!(cut.ends_with('…'), "{room}: {cut:?}");
            assert!(
                yumete_cjk::str_width(&cut) <= room,
                "{room}: {cut:?} runs past the room"
            );
        }
        // A wide character that would straddle the edge goes whole, not half.
        assert_eq!(elide("山路斷了", 6), "山路…");
        assert_eq!(elide("a long row of words", 10), "a long ro…");
    }

    #[test]
    fn put_fit_marks_the_cut_where_put_text_stops_dead() {
        let text = "a sentence longer than its room";
        let mut cut = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 16, 1));
        let mut fit = cut.clone();
        put_text(&mut cut, 0, 0, 12, text, Style::default());
        let after = put_fit(&mut fit, 0, 0, 12, text, Style::default());
        assert_eq!(
            row(&cut, 0),
            "a sentence l",
            "put_text cuts at the edge, unmarked"
        );
        assert_eq!(row(&fit, 0), "a sentence …");
        assert_eq!(after, 12, "and it hands back the cell after the mark");
        // What fits is drawn exactly as put_text draws it.
        let mut a = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 16, 1));
        let mut b = a.clone();
        assert_eq!(
            put_text(&mut a, 2, 0, 12, "冬天", Style::default()),
            put_fit(&mut b, 2, 0, 12, "冬天", Style::default())
        );
        assert_eq!(a, b);
    }

    /// A list row and its note, too long for the panel, say that they go on.
    #[test]
    fn a_list_row_too_long_for_its_panel_ends_with_the_mark() {
        let config = Config::default();
        crate::theme::settle(&config, None);
        let ink = crate::theme::Palette::of(&config);
        let items = [Row {
            text: "a-command-whose-name-goes-on-and-on".to_string(),
            note: Some("and a note that says much more than the panel holds".to_string()),
            dim: false,
        }];
        let backend = ratatui::backend::TestBackend::new(30, 8);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                draw_list(
                    frame,
                    ink,
                    false,
                    area,
                    area.height,
                    List {
                        deep_as_the_page: true,
                        about: &[],
                        state: None,
                        wide: true,
                        over_status: false,
                        items: &items,
                        focus: 0,
                        highlight: None,
                        footer: "",
                        columns: false,
                        title: "list",
                        cap: 30,
                        whole: None,
                    },
                );
            })
            .unwrap();
        let text = buffer_to_text(terminal.backend().buffer());
        let line = text
            .lines()
            .find(|l| l.contains("a-command"))
            .unwrap_or_default();
        assert!(line.contains('…'), "the cut is not marked:\n{text}");
        assert!(!line.contains("on-and-on"), "{text}");
    }
}
