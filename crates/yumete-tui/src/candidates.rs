use super::*;

/// **每頁幾個，使用者要的那個數**——窗口還沒說話之前。
///
/// 存在這裏而不是只存在 `ImeSession` 上，是因為 `set_page_size` 那一格會被窗口
/// 夾小，夾小之後就讀不回原來要的是幾個了：窗口再長高，頁就長不回去。
static PAGE_WISH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 使用者要每頁幾個——出廠配置，或者 `:menu-size`。
pub fn want_page_size(n: usize) {
    PAGE_WISH.store(n, std::sync::atomic::Ordering::Relaxed);
}

/// **上一幀留給候選面板的高度**，so that `:yume-menu-size` can answer about the
/// page it just asked for rather than the one already on screen.
///
/// The clamp lives in [`fit_the_page`], which runs before the *next* frame —
/// and the status line is written now. Keeping the height here lets the
/// command run the same clamp a frame early. 0 means no frame has been fitted
/// yet (every test that calls [`menu_size`] directly), and then there is no
/// window to clamp against.
pub(crate) static PANEL_ROOM: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// **把頁夾到上一幀畫得下的那麼大**（#516）。
///
/// 互動的循環每一幀叫一次；離屏出圖那一支（[`Offscreen`]）在每一個鍵之前的那
/// 一幀裏叫，同一個次序。高度是 `page_areas` 算出來的。**不叫的話離屏看不見
/// 這個 bug**，而這個倉審前端靠的就是離屏那張圖。
pub fn fit_the_page(
    ime: &mut ImeSession,
    editor: &mut Editor,
    config: &Config,
    width: u16,
    height: u16,
) {
    // **窗口有多大，編輯器也要知道一點**：不是視口，只夠答「這扇面板
    // 擺得下嗎」。搭在這一支上是因為它已經是「每一幀一次、離屏那一支在按鍵之前一
    // 次」的那個鉤子，而窄窗口下的行為同樣要 `--shot` 看得見。
    editor.note_window(width, height);
    let wish = match PAGE_WISH.load(std::sync::atomic::Ordering::Relaxed) {
        0 => config.panel.page_size,
        n => n,
    };
    // 面板站在正文和狀態行之間，和 [`draw`] 給它的 `room` 是同一塊。
    let area = Rect::new(0, 0, width, height);
    let areas = page_areas(editor, config, area, 0);
    let room = areas.floor.saturating_sub(area.y).max(1);
    PANEL_ROOM.store(usize::from(room), std::sync::atomic::Ordering::Relaxed);
    let fits = page_for_window(wish, room);
    // **行在哪裏斷，也要在按鍵之前答。** 只有真畫那一步答的話，動作用的是出廠的
    // 縱長 32、畫面用的是窗口算出來的那個，竪排的 `h` 在折了兩縱的段落上量到的落
    // 點與照片對不上（`gj` 同理：橫排那一側 `wrap_width` 是 `None` 的話，「視覺
    // 行」與「行文行」分不出來）。
    settle_the_wrap(editor, config, areas.panes[editor.live_pane()]);
    // **挑選器擺不下就不許開着**（見 [`picker_box`]）。問在這裏，是
    // 因為這一支是「每一幀一次、離屏那一支在按鍵之前一次」的那個鉤子——窄窗口
    // 下的行為要 `--shot` 也看得見。
    let for_a_picker = Rect::new(0, 0, width, areas.floor.saturating_sub(area.y).max(1));
    editor.note_picker_room(match picker_box(for_a_picker) {
        Some(_) => None,
        None => Some(picker_height(for_a_picker) > for_a_picker.height),
    });
    // 兩行框 ＋ 一行編碼之後還剩得下一行嗎。剩不下就一個候選都畫不出來，而數字
    // 鍵那一道閘要知道這件事（見 `ImeSession::panel_has_room`）。
    //
    // 那兩條帶子畫得下總有一個：各佔一行（一縱），而行是現成的。
    let shape = candidate_shape(editor, ime);
    let pane = areas.panes[editor.live_pane()];
    ime.set_panel_has_room(shape.is_a_strip() || usize::from(room) > 3);
    // **帶子按長度縮，框按高度縮。** 長度要量真的候選，所以先把頁
    // 開到使用者要的那麼大，問一次，再縮——縮過的頁讀不回原來要的是幾個，同
    // `PAGE_WISH` 那一段。沒在打字就不必問，省掉每一幀一次的候選複製。
    let fits = match shape.is_a_strip() && ime.is_composing() {
        false => fits,
        true => {
            ime.set_page_size(wish);
            let head = match inline_text(editor, ime).is_empty() {
                true => ime.display_buffer(),
                false => String::new(),
            };
            let cands = ime.page_candidates();
            match strip_runs_down(shape, editor.layout()) {
                // 竪排的行中是一縱，量的是這一縱有幾格。
                true => vertical::candidates_down(&head, &cands, pane.height),
                // 別的都是一條橫的：底行通到窗口兩頭，行中通到這一欄兩頭。
                false => {
                    let room = match shape {
                        PanelDisplay::Inline => pane.width,
                        _ => width,
                    };
                    candidates_across(config, &head, &cands, room)
                }
            }
        }
    };
    if ime.page_size() != fits {
        ime.set_page_size(fits);
    }
}

/// **行中那一條在竪排下是豎着的。** 底行那一條不是：它是窗飾，窗飾一律橫着。
fn strip_runs_down(shape: PanelDisplay, layout: WritingLayout) -> bool {
    shape == PanelDisplay::Inline && layout == WritingLayout::Vertical
}

/// **How many candidates a page may hold in a window this tall.**
///
/// Warning: **一頁不許比畫得下的多**（#516：把頁縮到畫得下）。
/// 面板是 2 行框 ＋ 1 行編碼 ＋ 候選，整個夾在 `room` 裏；頁是 6 個而窗口矮
/// 的時候只畫得出 1 個的話，問「這一頁有沒有第 n 個」的那道閘會讓六行的窗口上按
/// `3` 上屏一個**從沒畫出來過的字**（`wo` 之後按 3 得到 `𠂎`）。
///
/// 縮了頁，`=`/`-` 一樣翻得到後面的，所以一個候選都不會變成夠不着的。使用者設
/// 的 `[panel] page_size` 是**上限**，不是定數。
pub(crate) fn page_for_window(wish: usize, room: u16) -> usize {
    wish.min(usize::from(room).saturating_sub(3)).max(1)
}

/// Put the candidate `bare` is offering into the text, or take it away again.
///
/// Wholesale, every frame, because [`Editor::set_candidate`] is wholesale: what is
/// on the page now is exactly what this says, so a committed candidate leaves
/// nothing behind and a cancelled one disappears without anybody remembering
/// to clear it.
///
/// **Not in a prompt.** A `/` search composes on the status line, which has no
/// page to draw into; the panel comes up there whatever this setting says.
pub(crate) fn settle_inline_candidate(editor: &mut Editor, ime: &ImeSession) {
    let want = inline_text(editor, ime);
    // A page with no candidate on it pays nothing — and must not be marked
    // dirty by a `set_candidate` that changes nothing, since both layout memos are
    // keyed on the runs.
    if want.is_empty() {
        // Cleared outright, not only when there is something to clear.
        // Setting an empty list that is already empty changes no key: both
        // memos are keyed on the runs themselves.
        editor.set_candidate(Vec::new());
        return;
    }
    editor.set_candidate(vec![(editor.cursor_line(), editor.cursor_column(), want)]);
}

/// **要寫進正文的那一段**，或者空的（不內嵌，或者這一幀沒地方寫）。
///
/// Warning: **不問面板畫不畫。** 面板照畫而正文裏站着首選，是一個合法
/// 的組合——拿 `panel_is_full()` 當閘的話，「有面板 ＋ 內嵌」就按不出來。
/// 寫不寫得下由頁面答（[`page_can_hold_a_candidate`]），寫什麼由會話答
/// （`ImeSession::inline_text`）。
pub(crate) fn inline_text(editor: &Editor, ime: &ImeSession) -> String {
    if !composes_here(editor)
        || !page_can_hold_a_candidate(editor)
        || !ime.available()
        || !ime.is_composing()
        // Warning: **多選區下不畫**（#405）：多選區的時候禁止 pre-edit，用候選面板，
        // 防止一堆非確定的修改。
        //
        // 兩條理由。一、**半成品乘以 N**：一屏幾十個光標同時長出一串還沒定下來的碼，
        // 讀者分不出哪些是稿子哪些不是。二、**幽靈文本是進版面量度的**，N 處各長一串，
        // 每按一鍵就要重排 N 次——那不是新開銷，是原有開銷乘以 N。
        //
        // 候選欄照畫，而它本來就只跟主選區（終端只有一個硬件光標，候選面板要貼着它
        // 擺，§5.13.8 一）。所以多選區下「正在打什麼」由候選欄說，「會寫到哪裏」由那
        // 幾塊選區底色說，兩件事各有各的地方。
        || editor.has_many_selections()
    {
        return String::new();
    }
    ime.inline_text()
}

/// Whether what is on screen is a page that drawn text can be drawn into.
///
/// The two gates — panel or inline — are complementary, and this is the term
/// they share, so there can be no state that draws both and none that draws
/// neither. Two things on screen are not that page:
///
/// * a **prompt**, which composes on the status line;
/// * a **grid**, which `table::draw` renders cell by cell out of the cells
///   themselves and knows nothing about drawn runs. #212 did not change that:
///   what it squares up is a `|` table **on the text page**, where the runs
///   are what everything measures; a whole-file grid draws its own columns and
///   has nothing for a run to stand before.
///
/// In both, `bare` gives the panel back rather than showing nothing at all.
fn page_can_hold_a_candidate(editor: &Editor) -> bool {
    editor.prompt().is_none() && !editor.grid_has_the_pane()
}

/// **Which of the three shapes the candidates take on this frame.**
///
/// Asked in two places that have to agree: [`fit_the_page`], before the key,
/// to settle how many candidates a page may hold; and [`draw`], to settle
/// where they go. Disagreeing would put a digit under a candidate that was
/// never drawn, which is the bug #516 was about.
///
/// The box wins over the setting in three places, all of them 「there is no
/// row free, or no page to put one on」: a prompt and a grid (both
/// [`page_can_hold_a_candidate`]), a picker, and a box inside a panel.
pub(crate) fn candidate_shape(editor: &Editor, ime: &ImeSession) -> PanelDisplay {
    match ime.panel_is_full()
        || !page_can_hold_a_candidate(editor)
        || editor.picker().is_some()
        || editor.mode() == Mode::Field
    {
        true => PanelDisplay::Box,
        false => ime.panel_display(),
    }
}

/// Draw the floating candidate panel below the cursor (Feature #28).
///
/// The first line is the preedit (raw / segmented code); the rows below are the
/// current page's candidates as `n 候選 下標`, with the highlighted one on the
/// highlight's ground from border to border (see [`vertical::Skin`]). The panel
/// is clamped to stay within `area`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_candidate_panel(
    frame: &mut Frame,
    ime: &ImeSession,
    config: &Config,
    area: Rect,
    cursor_x: u16,
    cursor_y: u16,
    show_code: bool,
) {
    let candidates = ime.page_candidates();
    let highlight = ime.highlight();

    // **快捷符號 is a different panel wearing the same frame.** Nothing in it is
    // a candidate: there is no 選重, no paging, and the digits commit nothing —
    // you press the letter that is written beside the symbol. Drawn as a
    // numbered list (which is what the general candidate path made of it) it
    // told the reader to press keys that do not work.
    let shortcut = ime.shortcut_rows();
    if !shortcut.is_empty() {
        let room = area.width.saturating_sub(4).min(56);
        let head = Some(say!("ime.shortcut"));
        let rows = shortcut_lines(&shortcut, room)
            .into_iter()
            .map(PanelRow::from)
            .collect();
        let what = Floating {
            head,
            rows,
            lit: None,
            keep_off_the_caret: false,
        };
        return draw_panel_rows(frame, config, area, cursor_x, cursor_y, what);
    }

    // The preedit heads the panel, unless it stands in the text already.
    if !show_code && candidates.is_empty() {
        // 編碼在正文裏，這裏又沒有候選：一個空框沒有可說的。
        return;
    }
    let what = Floating {
        head: show_code.then(|| ime.display_buffer()),
        rows: candidate_rows(config, &candidates, area.width),
        lit: Some(highlight),
        keep_off_the_caret: true,
    };
    draw_panel_rows(frame, config, area, cursor_x, cursor_y, what);
}

/// The box's candidate rows, in a window `width` cells wide: the marker, the
/// candidate and the keys still owed, then its annotation.
pub(crate) fn candidate_rows(
    config: &Config,
    candidates: &[Candidate],
    width: u16,
) -> Vec<PanelRow> {
    // The same markers the vertical panel uses: `[panel] markers` is one
    // setting, and a reader who set 圈碼 does not want ASCII digits back the
    // moment they switch to horizontal.
    let lefts: Vec<PanelRow> = candidates
        .iter()
        .enumerate()
        .map(|(i, cand)| {
            let mut left = PanelRow::default();
            left.push(vertical::index_mark(&config.panel.markers, i), Tone::Quiet);
            left.push(format!(" {}", cand.text), Tone::Text);
            if !cand.completion.is_empty() {
                left.push(" ".to_string(), Tone::Text);
                left.push(cand.completion.clone(), Tone::Gold);
            }
            left
        })
        .collect();
    // **The annotation is a column of its own**: every one starts
    // at the same place, after the widest candidate, and the panel widens to
    // hold them. What the window cannot hold goes a field at a time, with
    // `…` (see [`yumete_ime::fit_fields`]).
    let left_wide = lefts.iter().map(PanelRow::width).max().unwrap_or(0);
    let room = (width as usize).saturating_sub(2 + left_wide + CANDIDATE_GAP);
    let mut rows = Vec::with_capacity(candidates.len());
    for (mut row, cand) in lefts.into_iter().zip(candidates) {
        let fields = cand.fields();
        if fields.is_empty() || room < 2 {
            rows.push(row);
            continue;
        }
        let pad = left_wide + CANDIDATE_GAP - row.width();
        let note = yumete_ime::fit_fields(&fields, room, yumete_cjk::str_width);
        row.push(" ".repeat(pad), Tone::Text);
        // The fields and their ` · ` are one aside, so one colour.
        row.push(note, Tone::Quiet);
        rows.push(row);
    }
    rows
}

/// **行中那一條擺在哪一行上**：光標的下一行，蓋住它。
///
/// 下面沒有行了就翻到上面去，同候選框那一扇（[`draw_panel_rows`]）——光標那一
/// 行是這一條唯一不許蓋的。整欄寬，所以行號那一格也在它底下。
pub(crate) fn under_the_caret(pane: Rect, cursor_y: u16) -> Rect {
    let below = cursor_y + 1;
    let y = match below < pane.y + pane.height {
        true => below,
        false => cursor_y.saturating_sub(1).max(pane.y),
    };
    let y = y.min((pane.y + pane.height).saturating_sub(1));
    Rect::new(pane.x, y, pane.width, 1)
}

/// 候選與候選之間，和編碼與第一個候選之間，隔這麼多格。
const CANDIDATE_GAP: usize = 2;

/// One candidate as it is written on the command row: `１ 的`.
///
/// The mark is `[panel] markers`, the same setting the box uses — a reader who
/// set 圈碼 does not want ASCII digits back because the list moved to the foot.
fn candidate_cell(config: &Config, i: usize, text: &str) -> String {
    format!(
        "{} {}",
        vertical::index_mark(&config.panel.markers, i),
        text
    )
}

/// **How many of these candidates fit on one row `width` cells wide.**
///
/// The answer moves as you type, because it is measured against the candidates
/// actually in hand. `[panel] page_size` is still the ceiling, the same
/// way it is a ceiling for a short window (#516) — this only ever shrinks the
/// page, never grows it past what the reader asked for.
///
/// At least one, like [`page_for_window`]: a candidate too wide for the whole
/// row is clipped with an ellipsis rather than left out, because a page with
/// nothing on it cannot be typed from.
fn candidates_across(config: &Config, head: &str, cands: &[Candidate], width: u16) -> usize {
    let mut used = match head.is_empty() {
        true => 0,
        false => yumete_cjk::str_width(head),
    };
    let mut fits = 0;
    for (i, cand) in cands.iter().enumerate() {
        let need = CANDIDATE_GAP + yumete_cjk::str_width(&candidate_cell(config, i, &cand.text));
        if used + need > width as usize {
            break;
        }
        used += need;
        fits += 1;
    }
    fits.max(1)
}

/// **候選欄畫在命令行那一行上**。
///
/// `:yume-panel off` 底下候選照樣看得見：橫着排在窗口最下面那一行——那一行本來
/// 就空着，`:` 與 `/` 佔的是它，所以一行稿子都不少，而九成按鍵取首選的人也不必
/// 為看一眼候選攤開九行。
///
/// **就是把那扇面板擺到了底下**：同一張 `[panel] markers`、同一塊
/// `[panel] ink`/`paper`、同一個高亮，數字鍵、`=`/`-` 翻頁、方向鍵走高亮都照舊。
/// 一條里只有編號和字，拆分與注解不進來——那些東西按 `Tab` 查字典。
///
/// 命令行那一行不在的時候（`[editor] command_line = false`，或者窗口矮到只剩一
/// 行），這一條畫在狀態行上，同 `:` 與訊息走的那條路（見 [`draw_status`]）。
pub(crate) fn draw_candidate_row(
    frame: &mut Frame,
    ime: &ImeSession,
    config: &Config,
    row: Rect,
    show_code: bool,
) {
    if row.width == 0 || row.height == 0 {
        return;
    }
    let candidates = ime.page_candidates();
    let code = match show_code {
        true => ime.display_buffer(),
        false => String::new(),
    };
    if candidates.is_empty() && code.is_empty() {
        return;
    }
    let skin = vertical::Skin::from(config);
    let ground = Style::default().bg(skin.paper()).fg(skin.text());
    let lit = ime.highlight();
    let room = row.width as usize;
    let mut spans: Vec<Span<'static>> = Vec::with_capacity(candidates.len() * 2 + 1);
    let mut used = 0usize;
    if !code.is_empty() {
        used = yumete_cjk::str_width(&code);
        spans.push(Span::styled(
            code,
            Style::default().bg(skin.paper()).fg(skin.helper()),
        ));
    }
    let chosen = Style::default()
        .bg(skin.highlight())
        .fg(skin.on_highlight());
    for (i, cand) in candidates.iter().enumerate() {
        let cell = candidate_cell(config, i, &cand.text);
        // The number a step back, as in the box; the highlighted cell is one
        // piece of 金, its number included.
        let mark = vertical::index_mark(&config.panel.markers, i);
        let parts: Vec<(String, Style)> = match i == lit {
            true => vec![(cell.clone(), chosen)],
            false => {
                let text = cell[mark.len()..].to_string();
                vec![(mark, ground.fg(skin.helper())), (text, ground)]
            }
        };
        let gap = match spans.is_empty() {
            true => 0,
            false => CANDIDATE_GAP,
        };
        // **放不下就省略號，別一聲不吭地切掉**，同 [`draw_panel_rows`]：讀者是照
        // 着畫出來的那一條按的。頁已經按寬度縮過（[`candidates_across`]），所以
        // 走到這一枝的只有「一條都放不下」那一種。
        if used + gap + yumete_cjk::str_width(&cell) > room {
            if spans.is_empty() {
                for (text, style) in crate::panel::clip_parts(parts, room) {
                    spans.push(Span::styled(text, style));
                }
            }
            break;
        }
        if gap > 0 {
            spans.push(Span::styled(" ".repeat(gap), ground));
            used += gap;
        }
        used += yumete_cjk::str_width(&cell);
        spans.extend(
            parts
                .into_iter()
                .map(|(text, style)| Span::styled(text, style)),
        );
    }
    // **先把那一行擦乾淨**：`Paragraph` 的 `style` 只改樣式不改字符（ratatui 的
    // `set_style`），於是 [`draw_command`] 已經寫在這一行上的東西——鍵位提示、
    // 右端那個簽名——留在候選中間。那一行畫過了纔輪到這一條（兩支的次序在
    // [`draw`] 裏定），所以這裏要自己抹。
    let buf = frame.buffer_mut();
    for x in row.x..row.x + row.width {
        if let Some(cell) = buf.cell_mut((x, row.y)) {
            cell.set_symbol(" ").set_style(ground);
        }
    }
    let line = room_for_wide_glyphs(Line::from(spans));
    frame.render_widget(Paragraph::new(line).style(ground), row);
}

/// 快捷符號's rows: `鍵 文本` cells packed across `room` columns.
///
/// Thirty-one entries one to a line is a panel as tall as the page, and the
/// table is read by **looking for a symbol**, not by scanning a list — so it is
/// laid out as a grid, in the table's own order (`a`–`z`, then the five fixed
/// keys). The cells are one width, taken from the widest entry, so the keys
/// line up in columns.
pub(crate) fn shortcut_lines(rows: &[(String, String)], room: u16) -> Vec<String> {
    const GAP: usize = 2;
    // **A symbol that draws as nothing is drawn as something.** `o` is 全角空格,
    // and a blank cell is indistinguishable from a letter with nothing on it —
    // the reader would conclude `o` is free and never press it.
    let shown = |text: &str| match text.trim().is_empty() {
        true => "␣".to_string(),
        false => text.to_string(),
    };
    let rows: Vec<(String, String)> = rows
        .iter()
        .map(|(key, text)| (key.clone(), shown(text)))
        .collect();
    let width = |(key, text): &(String, String)| {
        yumete_cjk::str_width(key) + 1 + yumete_cjk::str_width(text)
    };
    let Some(cell) = rows.iter().map(width).max() else {
        return Vec::new();
    };
    // At least one to a line: a panel one column wide is still a panel, and a
    // division by a cell wider than the room would be none at all.
    let per = ((room as usize + GAP) / (cell + GAP)).max(1);
    rows.chunks(per)
        .map(|chunk| {
            let mut line = String::new();
            for (i, entry) in chunk.iter().enumerate() {
                if i > 0 {
                    line.push_str(&" ".repeat(GAP));
                }
                line.push_str(&entry.0);
                line.push(' ');
                line.push_str(&entry.1);
                // The last cell on a line is not padded — a trailing run of
                // spaces would widen the panel by a cell nobody can see.
                if i + 1 < chunk.len() {
                    line.push_str(&" ".repeat(cell - width(entry)));
                }
            }
            line
        })
        .collect()
}

/// Which of the panel's colours a piece of a row is drawn in (see
/// [`vertical::Skin`]). The highlighted row ignores it: every glyph on it is
/// the paper's colour on 金.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    /// A candidate, or a row that is not a candidate at all.
    Text,
    /// The number and the annotation.
    Quiet,
    /// The keys still owed.
    Gold,
}

/// **One row of a floating panel**, in pieces that may differ in colour.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PanelRow(Vec<(String, Tone)>);

impl PanelRow {
    fn push(&mut self, text: String, tone: Tone) {
        self.0.push((text, tone));
    }
    fn width(&self) -> usize {
        self.0
            .iter()
            .map(|(text, _)| yumete_cjk::str_width(text))
            .sum()
    }
    /// The row as it reads, without its colours.
    pub(crate) fn text(&self) -> String {
        self.0.iter().map(|(text, _)| text.as_str()).collect()
    }
}

/// A row in one colour: 快捷符號, the seek list, the code.
impl From<String> for PanelRow {
    fn from(text: String) -> PanelRow {
        PanelRow(vec![(text, Tone::Text)])
    }
}

/// **一扇浮在光標旁邊的框裏裝着什麽**。
///
/// 三個呼叫方穿同一個框：候選面板、快捷符號表、多字母定位。
pub(crate) struct Floating {
    /// 打頭那一行，退一步的顏色：碼串或者標題。候選面板在碼寫進了正文的
    /// 時候沒有這一行。
    pub(crate) head: Option<String>,
    /// 一行一條，不算打頭那一行。
    pub(crate) rows: Vec<PanelRow>,
    /// `rows` 裏哪一條是選中的（候選面板的首選）。
    pub(crate) lit: Option<usize>,
    /// **這一扇不許蓋住光標那一行。**
    ///
    /// 只有候選面板是 `true`：「正在打的那個字是這扇面板唯一不許藏的東西」只是它
    /// 那一扇的規矩。快捷符號表**有意**鋪滿整個區域（它自己在末尾加一行「還有更
    /// 多」），`a_shortcut_table_taller_than_the_window_says_there_is_more` 攔過一次。
    pub(crate) keep_off_the_caret: bool,
}

/// Frame `what` in the floating panel below the caret, lighting its `lit` row.
///
/// Shared by the candidate list and 快捷符號 because the frame, the placing and
/// the clamping are the same job — only the rows and whether anything is
/// selected differ. `lit` is `None` for 快捷符號: nothing there is selected,
/// and a lit first row would read as 「press Space for this one」.
pub(crate) fn draw_panel_rows(
    frame: &mut Frame,
    config: &Config,
    area: Rect,
    cursor_x: u16,
    cursor_y: u16,
    what: Floating,
) {
    let Floating {
        mut head,
        rows,
        lit,
        keep_off_the_caret,
    } = what;
    let skin = vertical::Skin::from(config);
    // Size the panel to its content (plus borders), clamped to the text area.
    let content_w = rows
        .iter()
        .map(PanelRow::width)
        .chain(head.as_deref().map(yumete_cjk::str_width))
        .max()
        .unwrap_or(0) as u16;
    // Each wall takes the cells its stroke is counted (`chrome::wall`); with
    // two, an even inside lets the top and bottom rules meet the corners.
    let wall = crate::chrome::wall();
    let inner_w = content_w.max(4);
    let inner_w = inner_w + inner_w % wall;
    let panel_w = (inner_w + 2 * wall).min(area.width.max(1));
    let lines = rows.len() + usize::from(head.is_some());
    let panel_h = (lines as u16 + 2).min(area.height.max(1));

    // Prefer just below the cursor; flip above if it would overflow the bottom.
    let x = cursor_x.min(area.x + area.width.saturating_sub(panel_w));
    // Warning: **翻上去的時候要真的有地方。** 翻上去寫的是 `cursor_y - panel_h`，
    // 而 `saturating_sub` 在 `cursor_y < panel_h` 的時候歸零，於是框的底邊就是光標
    // 那一行——正在打的那個字被框線蓋住。行內那個小浮標守的是同一條規矩：「絕對
    // 不許蓋在它身上：正在打的那個字是這扇面板唯一不許藏的東西」。那一支的做法是
    // 乾脆不畫，候選面板不能那樣（看不見候選就打不出字），所以兩邊都裝不下整扇的
    // 時候取**寬的那一邊，縮到裝得下**。
    //
    // Warning: **只有 `keep_off_the_caret` 那一扇走這一條。** 快捷符號表有意鋪滿整個
    // 區域。`page_for_window` 已經按光標下方的餘量縮過頁，走得到那一枝的是
    // `[panel] page_size = 9` 配上 24 行的終端——這是**算得出來的那條路**。
    let below_room = (area.y + area.height).saturating_sub(cursor_y + 1);
    let above_room = cursor_y.saturating_sub(area.y);
    let (y, panel_h) = match keep_off_the_caret {
        false => {
            let below = cursor_y + 1;
            let y = match below + panel_h <= area.y + area.height {
                true => below,
                false => cursor_y.saturating_sub(panel_h).max(area.y),
            };
            (y, panel_h)
        }
        true if panel_h <= below_room => (cursor_y + 1, panel_h),
        true if panel_h <= above_room => (cursor_y - panel_h, panel_h),
        // 兩邊都擺不下一條候選（連框線算上要三行）：縮到那也沒有意思了，夾進
        // `area` 就是，底下那一句 `#387` 的夾子接着做。
        true if below_room.max(above_room) < 3 => (cursor_y + 1, panel_h),
        true if below_room >= above_room => (cursor_y + 1, below_room),
        true => (cursor_y - above_room, above_room),
    };
    // 縮過了就少畫幾條，而**選中那一條必須留着**——讀者是照着它按的。只騰得出
    // 一行的時候，打頭那一行讓給它。
    let (rows, lit) = match !keep_off_the_caret || panel_h as usize >= lines + 2 {
        true => (rows, lit),
        false => {
            let inner_h = (panel_h as usize).saturating_sub(2).max(1);
            if inner_h < 2 {
                head = None;
            }
            let keep = (inner_h - usize::from(head.is_some())).max(1);
            let first = match lit {
                Some(at) if at >= keep => at + 1 - keep,
                _ => 0,
            };
            let kept: Vec<PanelRow> = rows.into_iter().skip(first).take(keep).collect();
            (kept, lit.map(|at| at - first))
        }
    };
    // **And then clamped into `area` whatever the caret said.** Neither branch
    // above is a bound when the caret is *outside* `area`, which is exactly
    // where it stands while a `:` or `/` is being typed: the prompt lives in
    // the command row, below the status line, and `area` stops above it. The
    // flip then measures back from a row the panel may not touch and lands on
    // the status line. `panel_h` is already capped at `area.height`, so this
    // never inverts. (#387)
    let y = y
        .min((area.y + area.height).saturating_sub(panel_h))
        .max(area.y);
    let panel = Rect::new(x, y, panel_w, panel_h);

    // Warning: **放不下就加省略號，別直接切掉。** 這幾行若整條交給 `Paragraph`，
    // ratatui 到了邊上一聲不吭地剪斷：十格寬的窗口上「３ 优生优育」畫成「３ 优生」，
    // 而按 `3` 進稿子的是四個字。
    // **面板說要插什麼，和它真的插什麼，不是一回事**，而讀者是照着面板按的。
    //
    // 省略號用的是 [`elide`]，它還知道「…」在 `ambiguous_width = "wide"`
    // 底下佔兩格。
    let room = panel_w.saturating_sub(2 * wall) as usize;
    let mut head = head.map(|h| crate::elide(&h, room));
    let mut rows: Vec<PanelRow> = rows
        .into_iter()
        .map(|r| PanelRow(crate::panel::clip_parts(r.0, room)))
        .collect();
    // Warning: **高度也要加省略號，不只是寬度。** 上面那一段說的是一行太長；這裏是
    // **行太多**：`panel_h` 把面板夾到窗口那麼高，剩下的行就沒了。
    //
    // 候選那一族另有辦法（頁按窗口縮，`page_for_window`），**快捷符號沒有頁**：
    // 它是一張三十一條的定表，沒畫出來的那幾行照樣按得動。七十欄六行的窗口上
    // 只畫得出一行，而 `;z` 上屏「——」、`;x` 上屏「……」——兩個都不在屏幕上。
    //
    // Warning: **只畫一道省略號，不把那幾個鍵關掉**，和候選那一族相反。數字鍵說的是
    // 「名單上第幾個」——沒畫出來就沒有「第幾個」可言；而符號鍵說的是一個**名
    // 字**，記得住的人按下去就該出來。所以這裏要說的是「下面還有」，不是「下面
    // 沒有」。
    let fits = panel_h.saturating_sub(2) as usize;
    if rows.len() + usize::from(head.is_some()) > fits && fits > 0 {
        match fits.checked_sub(usize::from(head.is_some())) {
            Some(body) if body > 0 => {
                rows.truncate(body);
                if let Some(last) = rows.last_mut() {
                    *last = PanelRow::from("…".to_string());
                }
            }
            _ => {
                head = Some("…".to_string());
                rows.clear();
            }
        }
    }
    let ground = Style::default().bg(skin.paper()).fg(skin.text());
    let chosen = Style::default()
        .bg(skin.highlight())
        .fg(skin.on_highlight());
    let tone = |tone: Tone| match tone {
        Tone::Text => ground,
        Tone::Quiet => ground.fg(skin.helper()),
        Tone::Gold => ground.fg(skin.completion()),
    };
    let mut lines: Vec<Line> = Vec::with_capacity(rows.len() + 1);
    if let Some(head) = head {
        // The code as typed, a shade back from the candidates.
        lines.push(Line::from(Span::styled(head, ground.fg(skin.helper()))));
    }
    for (i, row) in rows.into_iter().enumerate() {
        let line = if lit == Some(i) {
            // **The highlight is a bar across the panel**, not a patch as long
            // as its own row: the rows are of every length, and a bar that
            // stops where the text stops reads as part of the text.
            let pad = room.saturating_sub(row.width());
            Line::from(Span::styled(
                format!("{}{}", row.text(), " ".repeat(pad)),
                chosen,
            ))
        } else {
            let spans: Vec<Span> = row
                .0
                .into_iter()
                .map(|(text, t)| Span::styled(text, tone(t)))
                .collect();
            Line::from(spans)
        };
        lines.push(line);
    }

    let inner = crate::chrome::draw(
        frame,
        panel,
        &crate::chrome::Ring {
            foot: None,
            rounded: config.panel.rounded,
            open_sides: false,
            border: Style::default().fg(skin.border()).bg(skin.paper()),
            ground,
            title: None,
        },
    );
    // The rows go inside the ring rather than through a `Paragraph`'s own
    // block: the ring is `chrome`'s, and one thing should draw it.
    frame.render_widget(
        Paragraph::new(with_room_for_wide_glyphs(lines)).style(ground),
        inner,
    );
}
