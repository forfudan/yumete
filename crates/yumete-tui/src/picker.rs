use super::*;

const STAND_BACK: u16 = 62;

/// **把整屏往紙的方向推一截**，好讓浮在上面的那扇窗跳出來。
///
/// Warning: **後期處理，不是重畫一遍。** 「淡」是每一個格子的事——正文、邊欄、狀態行、
/// 行號、診斷那一格、選中的底色——而它們散在十幾支繪製函數裏，各自問 `Palette`
/// 要顏色。要它們都知道「此刻有一扇窗浮着」，等於把一個旗標穿過整棵樹；而顏色都
/// 已經落在緩衝區裏了，往紙色混一截是一趟平掃。
///
/// Warning: **只動 `Color::Rgb`。** `Reset` 與調色板序號混不了——混了也不知道混向哪裏，
/// 因為那時顏色是終端說了算。原樣留着：一個沒退後的格子比一個算錯的顏色好。
pub(crate) fn stand_back(frame: &mut Frame, ink: crate::theme::Palette, area: Rect) {
    // **往紙色靠**，不往梯子中央靠。兩種都畫出來比過：
    //
    // | 靠 | 背後那一片變成 | 讀起來 |
    // | --- | --- | --- |
    // | 紙色 `#181A1D` | `#17191C` | 底色原樣，只有墨變淡 |
    // | 第 40 檔 `#575756` | `#575756` | 整片收成一塊平灰 |
    //
    // Warning: **「退後」是墨的事，不是紙的事。** 中央那一檔把**底色也拉亮了**，於是那
    // 一片反倒比原先顯眼，回過頭來跟浮着的那扇窗搶注意力。靠紙色只動墨：紙還是
    // 那張紙，字退到紙裏去。
    //
    // Warning: **亮色主題下這條要重量一次。** 那裏「紙」是白的，靠過去就是把字洗白——
    // 到那時再看是換成中央那一檔，還是按主題分兩個去處。現在不預先分，因為沒量過。
    let Color::Rgb(pr, pg, pb) = ink.paper() else {
        return;
    };
    let toward = |c: Color| match c {
        Color::Rgb(r, g, b) => {
            let mix = |from: u8, to: u8| {
                (from as u16 * (100 - STAND_BACK) / 100 + to as u16 * STAND_BACK / 100) as u8
            };
            Color::Rgb(mix(r, pr), mix(g, pg), mix(b, pb))
        }
        other => other,
    };
    let buf = frame.buffer_mut();
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                let was = cell.style();
                let style = Style::default()
                    .fg(toward(was.fg.unwrap_or(ink.text())))
                    .bg(toward(was.bg.unwrap_or(ink.paper())))
                    .add_modifier(was.add_modifier);
                cell.set_style(style);
            }
        }
    }
}

/// 挑選器那扇窗佔幾行。`area` 是它能用的那一塊（頁腳以上）。
///
/// **窗口的九成高**（寬也是九成），見 [`draw_picker`] 裏那一段。畫的那一支和主循環各要一次
/// ——主循環要它是為了告訴核心「翻一頁」是幾條——所以它在這裏，不在那個函數
/// 肚子裏。
pub(crate) fn picker_height(area: Rect) -> u16 {
    (area.height * 9 / 10).max(13).min(area.height).max(4)
}

/// The box a picker would take, or `None` when the window cannot hold one.
///
/// **One answer, two callers**: the drawing places this box, and
/// [`fit_the_page`] asks beforehand whether there is room at all. That second
/// question is the point — a picker that cannot be drawn must not **stay
/// open**, because an open picker owns every key: under six rows the reader
/// would get no box, no query line and no 「没有符合的」, type a query into
/// nothing, and `Enter` would open a file they never saw.
///
/// The two refusals are [`crate::chrome::place`]'s own: a box narrower than
/// eight cells, and one taller than the room it is given. `picker_height`
/// never goes below four rows (border, query, one name, border), so a window
/// of three rows or fewer is the short case.
pub(crate) fn picker_box(area: Rect) -> Option<(u16, u16)> {
    let rows = picker_height(area);
    let wide = (area.width * 9 / 10)
        .clamp(24, 200)
        .min(area.width.saturating_sub(2));
    (wide >= 8 && rows <= area.height).then_some((wide, rows))
}

/// **The widest picker box drawn without its preview**: helix's
/// `MIN_AREA_WIDTH_FOR_PREVIEW` (`ui/picker.rs`), so the list of a
/// picker in an 80-column terminal is not squeezed to a third of it.
pub(crate) const PICKER_PREVIEW_MIN_WIDTH: u16 = 72;

/// **The columns a picker's names take**: two fifths of its box beside a
/// preview, the whole box when there is none.
fn picker_names(wide: u16, picker: Option<&yumete_core::picker::Picker>) -> u16 {
    match wide > PICKER_PREVIEW_MIN_WIDTH && !picker.is_some_and(|p| p.preview_hidden) {
        true => (wide * 2 / 5).max(24),
        false => wide,
    }
}

/// **The filter line of a list with the keys** (`[editor] picker_browse`):
/// while a filter is typed it stands where a `:` or `/` is typed — the
/// command row, or the status line of the window with the keys where there
/// is no command row — so the caret leaves the picker and nothing over the
/// list moves. Its label is gold as `搜索:` is, the query and the code
/// being composed follow, windowed on the caret as the picker's own row
/// is; at the right end stand what `Enter` and `Esc` do here and the 中/英
/// tag. Returns where the caret stands.
pub(crate) fn draw_filter_line(
    buf: &mut ratatui::buffer::Buffer,
    editor: &Editor,
    ime: &ImeSession,
    row: Rect,
    ink: crate::theme::Palette,
    ground: Style,
) -> Option<Position> {
    let picker = editor
        .picker()
        .filter(|_| editor.picker_box_is_a_search())?;
    let right = row.x + row.width;
    for x in row.x..right {
        if let Some(cell) = buf.cell_mut((x, row.y)) {
            cell.set_symbol(" ").set_style(ground);
        }
    }
    let label = say!("picker.filter-label");
    let preedit = prompt_preedit(editor, ime);
    let said = format!("{}{preedit}", picker.query());
    let caret = picker.caret() + preedit.chars().count();
    let at = row.x + (yumete_cjk::str_width(&label) as u16).min(row.width);
    let after = right.saturating_sub(at) as usize;
    // **The row's right end: the keys of this state, then the 中/英 tag**,
    // as a `/` line stands its tag. What is typed needs its own width and a
    // cell for the caret after it; the keys give way to it first, and the
    // tag only when the row cannot hold it beside a few cells of the query.
    let need = yumete_cjk::str_width(&said) + 1;
    let tag = language_tag(editor, ime);
    let tag_cells = match tag_room(&tag) + need.min(5) <= after {
        true => tag_room(&tag),
        false => 0,
    };
    let keys = editor.filter_line_keys().unwrap_or_default();
    let keys_cells = match keys.is_empty() {
        true => 0,
        false => yumete_cjk::str_width(&keys) + 2,
    };
    let keys_cells = match need + tag_cells + keys_cells <= after {
        true => keys_cells,
        false => 0,
    };
    let room = after.saturating_sub(tag_cells + keys_cells);
    // A caret at the end of a line that fills the room stands after the last
    // character, not on it: keep a cell for it.
    let room = match caret >= said.chars().count() {
        true => room.saturating_sub(1),
        false => room,
    };
    let (shown, caret_in) = window_on(&said, caret, room, true);
    put_text(
        buf,
        row.x,
        row.y,
        right,
        &label,
        ground.fg(ink.gold()).add_modifier(Modifier::BOLD),
    );
    put_text(buf, at, row.y, right, &shown, ground.fg(ink.text()));
    if keys_cells > 0 {
        let x = right.saturating_sub((tag_cells + keys_cells - 2) as u16);
        put_text(buf, x, row.y, right, &keys, ground.fg(ink.furniture()));
    }
    if tag_cells > 0 {
        let x = right.saturating_sub(yumete_cjk::str_width(&tag) as u16);
        put_text(buf, x, row.y, right, &drawable(&tag), ground.fg(ink.text()));
    }
    let before: String = shown.chars().take(caret_in).collect();
    Some(Position::new(
        (at + yumete_cjk::str_width(&before) as u16).min(right.saturating_sub(1)),
        row.y,
    ))
}

/// 名單那一列有幾行：扣掉上下邊框、查詢框、橫線和腳注。
///
/// 矮下去的時候橫線和腳注一樣樣讓（`rows >= 6`／`rows >= 5`），見
/// [`draw_picker`]——名單一行都不讓。
///
/// `boxed` is whether the search row is drawn at the top: always with
/// `[editor] picker_browse` off ([`Editor::picker_box_shown`]), never with
/// it on, where a filter is typed on the command row
/// ([`draw_filter_line`]) and the list takes the search row. The rule is
/// drawn either way: under the search row, or, with no search row, over the
/// count row, where a kept filter is said.
pub(crate) fn picker_depth(rows: u16, boxed: bool) -> usize {
    let boxed = usize::from(boxed);
    let ruled = usize::from(rows >= 6);
    let footed = usize::from(rows >= 5);
    (rows as usize)
        .saturating_sub(2 + boxed + ruled + footed)
        .max(1)
}

/// **The mark of a filter in force**: `筛选: this · 3/340 · x 清除`, cut
/// to `room` cells — the hint goes first, then the filter's text is
/// shortened with `…`, and the count is never cut. `clear` is the key that
/// clears it as it is bound now; with none, the mark names no key.
///
/// Returns the mark and the filter's text as it stands in it (empty when
/// only the count fits), so the text can be drawn in a stronger ink than
/// the words around it.
fn filter_mark(query: &str, count: &str, clear: Option<&str>, room: usize) -> (String, String) {
    let whole = |text: &str, hint: bool| match (hint, clear) {
        (true, Some(key)) => {
            format!(
                "{} · {count} · {}",
                say!("picker.filter-mark", text),
                say!("picker.filter-clear", key)
            )
        }
        _ => format!("{} · {count}", say!("picker.filter-mark", text)),
    };
    if yumete_cjk::str_width(&whole(query, true)) <= room {
        return (whole(query, true), query.to_string());
    }
    let chars: Vec<char> = query.chars().collect();
    for keep in (0..=chars.len()).rev() {
        let text: String = match keep == chars.len() {
            true => query.to_string(),
            false => chars[..keep].iter().collect::<String>() + "…",
        };
        let mark = whole(&text, false);
        if yumete_cjk::str_width(&mark) <= room {
            return (mark, text);
        }
    }
    (count.to_string(), String::new())
}

/// The `Space f` / `Space b` picker.
pub(crate) fn draw_picker(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    area: Rect,
    seat: &mut PickerSeat,
    // Where a `:` or `/` is typed this frame, and its ground: a list with
    // the keys types its filter there.
    prompt: (Rect, Style),
) -> Option<(Position, Option<Rect>)> {
    let picker = editor.picker()?;
    // No preview pane until one is drawn below: with none, the paging keys
    // and the wheel have nothing to move and the hint does not name them.
    editor.note_no_preview_pane();
    let ink = crate::theme::Palette::of(config);
    // Warning: **底下那一整屏的退後不在這裏做**（見 `draw` 裏調它之前那一段）：
    // `area` 只到頁腳之上，而退後的要連頁腳上那幾條狀態行一起。
    let matches = picker.matches();
    // The name, and **which of its characters the query is standing on** — the
    // one thing that says why a name with scattered letters is on the list at
    // all.
    // Warning: **第三格是那一小段正文，只畫不比**（詞條面板）：打「冬天」
    // 找的是**叫**冬天的那一條，不是每一條提到冬天的。
    let items: Vec<(String, Vec<usize>, String)> = matches
        .iter()
        .map(|i| {
            (
                i.label().to_string(),
                picker.hits(i.label()),
                i.blurb().to_string(),
            )
        })
        .collect();
    // **What changed, before the name**: `+` for unsaved
    // changes, then, in the changed-files picker only, git's letter, green
    // when all of it is staged, gold when some is not, red in conflict. Git
    // is asked only by that picker; the `+` costs nothing, the editor knows
    // its buffers. The column is drawn only where something carries a mark,
    // so a picker with nothing unsaved in it does not move.
    // Every spelling of each unsaved file, against the root as given and as
    // resolved, with forward slashes: a row's path may be either.
    let roots: Vec<std::path::PathBuf> = picker
        .root
        .iter()
        .flat_map(|r| {
            [
                r.clone(),
                std::fs::canonicalize(r).unwrap_or_else(|_| r.clone()),
            ]
        })
        .collect();
    let unsaved: Vec<String> = editor
        .unsaved_paths()
        .iter()
        .flat_map(|p| {
            let mut spelled: Vec<String> = roots
                .iter()
                .filter_map(|r| p.strip_prefix(r).ok())
                .map(yumete_core::picker::slashed)
                .collect();
            spelled.push(yumete_core::picker::slashed(p));
            spelled
        })
        .collect();
    let dirty = |item: &yumete_core::picker::Item| -> bool {
        use yumete_core::picker::Item;
        match item {
            Item::Buffer(i, _) => editor.buffer_unsaved(*i),
            // Nothing unsaved is the common case, and a file picker may hold
            // a hundred thousand rows: no work per row then.
            Item::File(_) | Item::Changed(..) if unsaved.is_empty() => false,
            Item::File(path) | Item::Changed(path, _) => {
                let path = path.replace('\\', "/");
                unsaved.contains(&path)
            }
            _ => false,
        }
    };
    let lettered = picker
        .items()
        .iter()
        .any(|i| matches!(i, yumete_core::picker::Item::Changed(..)));
    let mark_wide: u16 = match (lettered, picker.items().iter().any(&dirty)) {
        (true, _) => 3,
        (false, true) => 2,
        (false, false) => 0,
    };
    // **The file's type, after the marks and before the name** (#1040), in a
    // column of its own: the query's hits are indices into the label, so the
    // icon is never part of it. Only in pickers of files, folders and
    // buffers; a picker of columns is drawn as written.
    let iconed = config.editor.icons != yumete_config::Icons::None
        && !picker.verbatim
        && picker.items().iter().any(|i| {
            use yumete_core::picker::Item;
            matches!(
                i,
                Item::File(_)
                    | Item::Dir(_)
                    | Item::Buffer(..)
                    | Item::Changed(..)
                    | Item::Project(_)
            )
        });
    let icon_of = |item: &yumete_core::picker::Item| -> Option<String> {
        use yumete_core::picker::Item;
        let buffer_name;
        let what = match item {
            Item::File(path) | Item::Changed(path, _) => Iconed::File(path),
            Item::Dir(_) | Item::Project(_) => Iconed::Folder(false),
            Item::Buffer(i, _) => match editor.buffer_file(*i).and_then(|p| p.file_name()) {
                Some(name) => {
                    buffer_name = name.to_string_lossy().into_owned();
                    Iconed::File(&buffer_name)
                }
                None => Iconed::Blank,
            },
            _ => Iconed::Blank,
        };
        icon_cell(config.editor.icons, what)
    };
    // The code being composed shows in the query, where a `/` search shows it
    // too: the reader has to see 「di3」 turn into 「第」 before choosing.
    let preedit = prompt_preedit(editor, ime);
    // Warning: **Built in three parts, because the caret is measured off the first
    // one.** One `format!` with the caret's column worked out backwards —
    // `footer.len() - query.len() - preedit.len()` — gives a byte index into
    // the footer, and anything *after* the query puts that index inside 「開」:
    // the editor panics while drawing. So nothing is sliced.
    // Warning: **分母數的是篩過的那些**，不是 `picker.total()`。數一共有幾個檔的話，
    // 打 `alpha` 之後名單上一行，底下寫着 `1/7`；打一個誰都配不上的詞，名單空着，
    // 底下寫 `0/7`。分子說的是「篩過的這些裏的第幾個」，兩個數要在同一個世界裏。
    //
    // 搜索面板那一格是 `1/3`＝第幾處/共幾處，同一個編輯器裏兩個同形的數目
    // 不該是兩種意思。
    // **走查還在跑的時候，兩個記號一起說**，因為兩個說的不完全是一件事。
    //
    // `+` 說的是「這個數還會漲」——和搜索那一頭的 `N+結果` 同一個寫法。轉圈說的是
    // 另一半：**正在做事**。
    //
    // Warning: 轉圈不轉的時候 `frame` 回的是一個空格（留位，不讓旁邊的字跳），而底下
    // 那一句 `trim_end` 正好把它收掉——走完了就只剩一個乾淨的數目。
    let plus = match editor.still_filling_the_picker() {
        true => "+",
        false => "",
    };
    let counted = format!(
        "{}/{}{}  {}",
        if items.is_empty() {
            0
        } else {
            picker.selected() + 1
        },
        items.len(),
        plus,
        spinner::frame(editor.filling_since()),
    );
    // **腳注只剩一個數目。** 查詢詞在列表上面那個框裏（和搜索面板同形），鍵位
    // 在命令行那一行上——搜索面板也是那樣，挑選器不把兩樣都寫在自己身上、讓命令行
    // 空着。
    let footer = counted.trim_end().to_string();
    // **A filter in force on a list with the keys is a mark on the count
    // row**, in reverse video, so it stands out on any theme and in a
    // terminal with no colours, and the reader never wonders where the
    // missing entries went. The filter line is gone by then; the mark is
    // the one place the filter is said.
    let filter = editor.picker_filter().map(str::to_string);
    let at = picker.selected();
    // **In the middle of the window, the list on the left and what it is
    // standing on to the right of it** (左側是文件窗口，右側是預覽). A picker
    // is the one panel that is the whole of what you are doing while it is
    // open — the writing behind it is not being read — so unlike a note it
    // takes the middle rather than a corner.
    //
    // Warning: **The box does not measure itself off the list.** Drawn by
    // [`draw_list`], which shrinks to whatever is in it, a query that matched
    // nothing would collapse the whole picker into a three-line box with no
    // preview beside it, and the one frame where a reader most needs to see
    // 「nothing matched」 would be the frame that looks broken. A picker is a
    // place on the page; it keeps its shape whether it holds one name or a
    // hundred and thirty-seven.
    // **窗口的九成高、九成寬。** 挑一個檔名是這扇面板唯一的事，而一半的高度在
    // 40 行的終端上只列得出十幾條；列表八行深在八十行的終端上就是一個鑰匙孔。
    // 四周留的那一成是它還像一扇浮在稿子上的窗、不是換了一頁的理由（helix 在
    // 200 欄以下整屏蓋住）。寬度的上限是 200：超寬顯示器上一條更長的名字要眼睛
    // 橫着掃一趟。
    let (wide, rows) = picker_box(area)?;
    let box_ = crate::chrome::place(area, (wide, rows), crate::chrome::Anchor::Centre)?;
    // Two fifths for the names, the rest for the preview — and a box no
    // wider than helix's `MIN_AREA_WIDTH_FOR_PREVIEW` (72 columns, measured
    // against the picker's own box as helix measures it), or one whose
    // preview `C-t` put away, gives the whole of itself to the names.
    let names = picker_names(box_.width, Some(picker));
    let left = Rect::new(box_.x, box_.y, names, rows);
    seat.list = Some(left);
    // Warning: **The body sets no ground of its own**: text on it is
    // transparent, whatever is beneath shows through. The ring has already
    // painted the panel; text that carried its own copy of that colour would
    // drag a patch of the *old* one behind every line whenever the panel's
    // ground moves. `Cell::set_style` patches, so a style with no `bg` keeps
    // whatever is under it.
    //
    // Warning: **the ring has to paint it, though.** `chrome::draw` opens with
    // ratatui's `Clear`, which *resets* every cell it covers — so a ground
    // with no colour in it makes the picker a hole the size of itself,
    // showing the terminal's own background rather than the theme's.
    // Invisible on a terminal dressed to match, a light rectangle over a dark
    // page on one that is not. Every panel passes `panel_ground` (#387), and
    // `every_cell_of_the_frame_is_painted` sweeps with a picker open.
    let ground = Style::default().bg(crate::chrome::panel_ground(ink));
    let inside = crate::chrome::draw(
        frame,
        left,
        &crate::chrome::Ring {
            foot: None,
            rounded: config.panel.rounded,
            open_sides: false,
            border: ground.fg(ink.rule()),
            ground,
            title: Some((picker.title.clone(), ground.fg(ink.gold()))),
        },
    );
    // One column: these are paths, long and of every length, and columns of
    // ragged paths are harder to read down than a single list.
    // **矮下去的時候一樣樣讓。** 這個形狀要六行纔擺得
    // 下：上下邊框、查詢框、橫線、至少一行名單、腳注。矮過六行先讓橫線（它只是
    // 好看），再讓腳注（那個數目比橫線有用）——名單一行都不讓，它是這扇面板的
    // 全部意義。
    //
    // Warning: **不寫死成 `rows - 5`**：那樣四行的時候腳注畫到橫線上、「沒有符合的」
    // 畫到下邊框上；五行的時候那兩句疊在同一行，短的蓋不住長的的尾巴。
    // **With the keys on the list there is no search row** (`[editor]
    // picker_browse`): a filter is typed on the command row
    // ([`draw_filter_line`]) and a kept one is said on the count row, under
    // a rule that is there with or without a filter, so the list begins
    // under the top border and ends at the same row in every state.
    let boxed = editor.picker_box_shown();
    let ruled = rows >= 6;
    let footed = rows >= 5;
    let deep = picker_depth(rows, boxed);
    let list_at = left.y + 1 + u16::from(boxed) + u16::from(ruled && boxed);
    // **一頁一頁地讓**（helix 的 `Picker::render`：`cursor - cursor % rows`）。
    //
    // Warning: 不是 `at - (deep - 1)`，也就是**高亮釘在最後一行**：那樣往下走過一屏之
    // 後，被選中的那一條永遠貼在名單的底邊，它後面還有什麼一條都看不見；往回
    // 走也一樣，名單在底下那一行上換內容。挑選器是「看一眼周圍再決定」的面板，
    // 而那個擺法把「周圍」砍掉了一半。
    //
    // 一頁一頁地讓是 helix 的答案：窗口停着不動，高亮在這一頁裏走，走出去了纔
    // 整頁翻。它還正好和 [`Picker::page`] 對上——那一支翻的就是 `deep` 條。
    // **「最近開過的」和其餘之間一條虛線。**
    //
    // 它不是一條名單裏的東西：選不中、不計進腳注那個數、不佔一個下標。可它**佔
    // 一行**，所以翻頁要按**行**算而不是按條算——不然名單跨過它那一頁會少畫一
    // 條，而選中的那一條正好可能是少掉的那一個。下面兩支把「第幾條」和「第幾行」
    // 換來換去，`first_row` 之後的每一步都在行的世界裏。
    //
    // A list in blocks has a rule at each boundary, and the same holds for
    // each: the `k`-th rule stands on the row after the items above it and
    // the rules above it.
    let rules = picker.rules_after();
    let row_of = |item: usize| item + rules.iter().filter(|&&n| item >= n).count();
    let item_of = |row: usize| {
        let mut above = 0;
        for (k, &n) in rules.iter().enumerate() {
            match row.cmp(&(n + k)) {
                std::cmp::Ordering::Equal => return None,
                std::cmp::Ordering::Greater => above = k + 1,
                std::cmp::Ordering::Less => break,
            }
        }
        Some(row - above)
    };
    let first = {
        let here = row_of(at);
        here - here % deep.max(1)
    };
    // **選中那一條畫成選中的樣子。**
    //
    // 挑選器只有一層，**光標永遠在搜索框裏**，單子不是鍵能去的地方，於是那條反白
    // 說不出「鍵在這兒」，它只剩一個意思：選中的是這一條。沒有第二個地方可誤解，
    // 就沒有要靠「淡一檔」去避的誤解，所以用正常的選中色。
    let on = Style::default()
        .bg(ink.at(yumete_config::rung::SELECTION))
        .fg(ink.text());
    let limit = inside.x + inside.width;
    // Warning: **沒有 `+ 1`**：冒號和搜索框之間一格就夠。`search.label.query` 這則本身
    // 就帶一個尾空格（`"搜: "`/`"Search: "`），再加一格就是兩格。
    let tag_at = inside.x;
    let box_at = tag_at + yumete_cjk::str_width(&say!("search.label.query")) as u16;
    // **框裝得下的那一段，按格數裁**（和搜索面板那三格同一支 [`window_on`]）。
    //
    // Warning: 這一行不能整條畫出去、光標也整條算出去：`put_text` 把越過右牆的那一截
    // 悄悄截掉（它不出聲），而光標那一格照整條算，於是**光標停在框外面**——寬到
    // 填滿那一列的查詢詞（一列二十四格，十二個漢字就滿了）就看得見。窗口貼着光
    // 標往左展：這一格正在打字，看得見的要是打的那幾個字。
    let said = format!("{}{preedit}", picker.query());
    let room = limit.saturating_sub(box_at) as usize;
    let (shown, caret_in) = window_on(&said, picker.caret() + preedit.chars().count(), room, true);
    {
        let buf = frame.buffer_mut();
        for slot in 0..deep {
            let row = first + slot;
            let y = list_at + slot as u16;
            // 那條虛線：整列一道 `┄`，和別的框綫同一支墨，所以讀起來是「這裏分了
            // 一下」而不是「這是另一塊區域」——a soft division。
            let Some(which) = item_of(row) else {
                let wide =
                    limit.saturating_sub(inside.x) as usize / yumete_cjk::str_width("┄").max(1);
                put_text(
                    buf,
                    inside.x,
                    y,
                    limit,
                    &"┄".repeat(wide),
                    ground.fg(ink.rule()),
                );
                continue;
            };
            let Some(item) = items.get(which) else {
                break;
            };
            let picked = which == at;
            let style = match picked {
                true => on,
                false => ground.fg(ink.text()),
            };
            if picked {
                for x in inside.x..limit {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_symbol(" ").set_style(style);
                    }
                }
            }
            // **The name first, the folders after it in the quiet ink.** A row
            // is forty cells and
            // `crates/yumete-core/src/editor/sidebar.rs` is forty-two, so
            // drawing the path as it is spells out the folders and cuts off
            // the one word that was typed. Every picker worth copying puts
            // the name first for this reason; the cut then falls on the
            // folder, which is the half a reader can do without.
            //
            // Character by character, so the ones the query found can be 金 —
            // and on the inked row they stay the inked row's own two colours,
            // where a third would read as a mistake.
            // Warning: **一格一格地畫的是字簇，不是 `char`**（#422）：一個 `char` 一畫，
            // `Warning: ` 的 VS16 就自己佔一格，而 `Warning: ` 只拿到一格——名字後面整條往前挪。
            // 命中 `item.1` 記的還是 `char` 下標（搜索那一頭那麽算），所以一個字簇
            // 問的是「我這幾個 `char` 裏有沒有命中的」。
            let clusters: Vec<(usize, &str)> = {
                let mut out = Vec::new();
                let mut n = 0usize;
                for g in yumete_cjk::graphemes(item.0.as_str()) {
                    out.push((n, g));
                    n += g.chars().count();
                }
                out
            };
            // Warning: **a trailing separator is not a folder boundary** (for the
            // explorer). Split on the *last* `/` and `chapters/` would have
            // an empty name and a 「folder」 half holding everything — drawn
            // two cells in, with the slash eaten, so every directory in `␣e`
            // would read as a file that had wandered right.
            let last = clusters.len().saturating_sub(1);
            // A picker of columns is drawn as written: its
            // path column moved behind the name would leave the rows ragged.
            let name_at = match picker.verbatim {
                true => 0,
                false => clusters[..last]
                    .iter()
                    .rposition(|&(_, g)| g == "/" || g == "\\")
                    .map_or(0, |i| i + 1),
            };
            // **A commit's hash, the column after its time, in the quiet
            // ink**: the row is read by its time and its message, and the
            // hash is there to be typed or copied, not read. Being quiet it
            // stands apart with one blank either side, so it is found as
            // the first word that begins the commit's full hash.
            let full = match matches[which] {
                yumete_core::picker::Item::Commit(_, hash) => Some(hash.as_str()),
                yumete_core::picker::Item::Revision(_, row) => Some(row.hash.as_str()),
                _ => None,
            };
            let hash = full
                .and_then(|full| {
                    let mut start = 0;
                    for (i, &(_, g)) in clusters
                        .iter()
                        .enumerate()
                        .chain([(clusters.len(), &(0, " "))])
                    {
                        if g != " " {
                            continue;
                        }
                        let word: String = clusters[start..i].iter().map(|&(_, g)| g).collect();
                        if word.len() >= 4 && full.starts_with(&word) {
                            return Some(start..i);
                        }
                        start = i + 1;
                    }
                    None
                })
                .unwrap_or(0..0);
            let mut x = inside.x;
            if mark_wide > 0 {
                let under = match picked {
                    true => on,
                    false => ground,
                };
                let row = matches[which];
                if dirty(row) {
                    put_text(buf, x, y, limit, "+", under.fg(ink.gold()));
                }
                if let yumete_core::picker::Item::Changed(_, Some((letter, staging))) = row {
                    use yumete_core::vcs::Staging;
                    let tint = match staging {
                        Staging::Staged => ink.green(),
                        Staging::Unstaged => ink.gold(),
                        Staging::Conflict => ink.mark(),
                    };
                    put_text(buf, x + 1, y, limit, &letter.to_string(), under.fg(tint));
                }
                x += mark_wide;
            }
            if iconed {
                if let Some(cell) = icon_of(matches[which]) {
                    // One ink: the quiet one the folders after a name are
                    // drawn in, and the text ink on the chosen row.
                    let tint = match picked {
                        true => on,
                        false => ground.fg(ink.quiet()),
                    };
                    put_text(buf, x, y, limit, cell.trim_end(), tint);
                    x += yumete_cjk::str_width(&cell) as u16;
                }
            }
            let mut ink_at = |at: Option<usize>, g: &str, x: &mut u16, quiet: bool| {
                let w = yumete_cjk::grapheme_width(g) as u16;
                if *x + w > limit {
                    return false;
                }
                let hit = at.is_some_and(|i| {
                    let (n, g) = clusters[i];
                    (n..n + g.chars().count()).any(|k| item.1.contains(&k))
                });
                let this = match (hit, picked, quiet) {
                    (true, false, _) => ground.fg(ink.gold()),
                    (true, true, _) => on.add_modifier(Modifier::BOLD),
                    (false, false, true) => ground.fg(ink.quiet()),
                    (false, _, _) => style,
                };
                put_text(buf, *x, y, limit, g, this);
                *x += w;
                true
            };
            // 走的是名字切開之後的那一段，`i` 要拿去對命中的位置。
            #[allow(clippy::needless_range_loop)]
            for i in name_at..clusters.len() {
                if !ink_at(Some(i), clusters[i].1, &mut x, hash.contains(&i)) {
                    break;
                }
            }
            if name_at > 0 {
                {
                    let g = "  ";
                    ink_at(None, g, &mut x, true);
                }
                // The folders, without the separator the name was split on.
                #[allow(clippy::needless_range_loop)]
                for i in 0..name_at - 1 {
                    if !ink_at(Some(i), clusters[i].1, &mut x, true) {
                        break;
                    }
                }
            }
            // **那一小段正文，跟在名字後面，不著色。** 和上面那一段
            // 「檔名之後的文件夾」佔同一個位子，理由也同一條：名字先畫，後面那半
            // 截是讀者可以不看的，所以裁也裁在它身上。
            if !item.2.is_empty() {
                {
                    let g = "  ";
                    ink_at(None, g, &mut x, true);
                }
                for g in yumete_cjk::graphemes(item.2.as_str()) {
                    if !ink_at(None, g, &mut x, true) {
                        break;
                    }
                }
            }
        }
        // **查詢框，畫在列表上面。** 和搜索面板那一扇同形：名字在
        // 框外面的淡墨裏，打字的時候那一段鋪到梯子的盡頭去，好和「鍵不在這裏」
        // 分得開。
        let tag = say!("search.label.query");
        if boxed {
            put_text(buf, tag_at, left.y + 1, limit, &tag, ground.fg(ink.quiet()));
        }
        // Warning: **兩種狀態都不改底色**，normal 與 insert 一樣：這一行前面寫着
        // 「搜:」，光標形狀本來就在說模態（豎線＝下一個鍵是字，方塊＝下一個鍵是
        // 命令），底色會是第三重說法。搜索面板那三格的底色是為了「沒有名字的空框
        // 看不出能打字」，這裏沒有那個問題。
        if boxed {
            put_text(
                buf,
                box_at,
                left.y + 1,
                limit,
                &shown,
                ground.fg(ink.text()),
            );
        }
        // **一道橫線，左右連到邊框上。**
        //
        // Warning: **搜索面板沒有這樣的線，這裏有**，因為情形不同：那一扇
        // 框底下是開關，形狀一眼就和框不同；這一扇框底下是一列檔名，不隔開那一行
        // 讀起來像是列表的第一條。而且挑選器是整屏居中的大面板，不像邊欄那樣一行
        // 都要省。
        if ruled {
            let rule = ground.fg(ink.rule());
            // 圓角方角共用這一對：圓的只圓在四個角上。
            let y = match boxed {
                true => left.y + 2,
                false => left.y + rows - 3,
            };
            crate::chrome::cross_rule(buf, left, y, rule);
        }
        // Nothing matched is something to say, not an empty box to puzzle over.
        if items.is_empty() {
            put_text(
                buf,
                inside.x,
                list_at,
                limit,
                &say!("picker.nothing-matched"),
                ground.fg(ink.quiet()),
            );
        }
        if footed {
            match &filter {
                Some(query) => {
                    let clear = editor.place_keys_written(
                        yumete_cjk::actions::Place::PickerList,
                        yumete_cjk::actions::PlaceCmd::ClearFilter,
                    );
                    // **Said, not lit**: the rule above sets the row apart, so
                    // the words around the filter keep the count's quiet ink
                    // and only the filter's own text is in the text ink.
                    let (mark, text) = filter_mark(
                        query,
                        &footer,
                        clear.as_deref(),
                        limit.saturating_sub(inside.x) as usize,
                    );
                    let y = left.y + rows - 2;
                    put_text(buf, inside.x, y, limit, &mark, ground.fg(ink.quiet()));
                    if !text.is_empty() {
                        let x = inside.x
                            + yumete_cjk::str_width(&say!("picker.filter-mark", "")) as u16;
                        put_text(buf, x, y, limit, &text, ground.fg(ink.text()));
                    }
                }
                None => {
                    put_text(
                        buf,
                        inside.x,
                        left.y + rows - 2,
                        limit,
                        &footer,
                        ground.fg(ink.quiet()),
                    );
                }
            }
        }
    }
    // The preview, in the columns the names left: the head of the file, or of
    // the buffer if it is already open and has unsaved writing in it.
    let over = Rect::new(
        box_.x + names,
        box_.y,
        box_.width.saturating_sub(names),
        rows,
    );
    if over.width >= 20 {
        seat.preview = Some(over);
        draw_preview(frame, editor, config, ink, over, seat);
    }
    let panels = Some(Rect::new(box_.x, box_.y, names + over.width, rows));
    // **The caret sits in the query, and the query is inside the panel** — not
    // on the status line, where a `j` would seem to be typed into the status
    // bar. The picker has only the typing layer, so the box is the caret's
    // only place.
    //
    // A list with the keys is the other way round: its filter is typed where
    // a `:` or `/` is, so the caret leaving the picker is what says the
    // letters go into the filter. The line is drawn here as well as by the
    // command row, so it is there too when the status line takes the prompt.
    let caret = match draw_filter_line(frame.buffer_mut(), editor, ime, prompt.0, ink, prompt.1) {
        Some(at) => at,
        None => Position::new(
            box_at
                + yumete_cjk::str_width(&shown.chars().take(caret_in).collect::<String>()) as u16,
            left.y + 1,
        ),
    };
    // **With the keys on the list there is no caret**: nothing is typed,
    // and the highlighted row is what says where the keys are. Nobody sets
    // the cursor this frame, so it is hidden.
    if !editor.picker_lists() {
        frame.set_cursor_position(caret);
    }
    Some((caret, panels))
}

/// How many lines past the preview's last row are read so that what opens
/// in the pane is parsed with its close ([`draw_preview`]).
pub(crate) const PREVIEW_READS_ON: usize = 300;

/// What the picker is standing on, drawn beside the list.
///
/// Plain text at the page's own ink: this is a glance at a file to say 「yes,
/// that one」, not a second window on it — the editor itself is one `Enter`
/// away, and anything more here would be a renderer in a panel.
fn draw_preview(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    ink: crate::theme::Palette,
    area: Rect,
    seat: &mut PickerSeat,
) {
    // The same ground as the list beside it: two panes of one panel must not
    // be two colours — which is also why this one carries the
    // colour rather than nothing at all, see the list's own note.
    let ground = Style::default().bg(crate::chrome::panel_ground(ink));
    // **The ring is drawn even when there is nothing to put in it** — a query
    // that matches no file would otherwise leave the writing showing through
    // the shape the preview occupied a keystroke ago, which reads as a panel
    // that broke rather than one with nothing to say.
    // **A file's head is read past the pane's last row**, for the colours
    // alone: a docstring or a fenced block that opens in the pane and closes
    // below it is a string only to a parser that sees it close. The rows
    // past the pane are parsed and not drawn.
    let shown = area.height.saturating_sub(2) as usize;
    // **A commit's preview stands under who wrote it and what they said**:
    // its short hash and author, then the message whole, in the quiet ink,
    // and a rule joined to both walls between them and the text, as the
    // list's count row is ruled off. Half the pane at most, so a long message cannot push
    // the text it describes off the pane.
    // One cell short of the pane: the wrap lets a closing mark hang one
    // cell past its measure.
    let pane = (area.width as usize)
        .saturating_sub(2 * crate::chrome::wall() as usize + 1)
        .max(8);
    let mut head: Vec<String> = editor
        .picker_preview_head()
        .into_iter()
        .flat_map(|line| match line.is_empty() {
            true => vec![line],
            false => crate::fit::wrap_to(&line, pane),
        })
        .collect();
    if head.len() > shown / 2 {
        head.truncate(shown / 2);
        if let Some(last) = head.last_mut() {
            *last = crate::fit::elide(&format!("{last} …"), pane);
        }
    }
    let head_rows = match head.is_empty() {
        true => 0,
        false => head.len() as u16 + 1,
    };
    // **A preview that has been paged is asked for the rows the pane has
    // for it, and no more**: its colours come from a parse of the whole
    // text kept in `seat`, so nothing is read on past the pane. The core is
    // told those rows, which are what a page is and where the last one
    // ends.
    let text_rows = shown.saturating_sub(head_rows as usize);
    editor.note_preview_rows(text_rows);
    let asked = match (
        editor.picker_preview_page().is_some(),
        editor.picker_preview_is_a_head(),
    ) {
        (true, _) => text_rows,
        (false, true) => shown + PREVIEW_READS_ON,
        (false, false) => shown,
    };
    let (name, lines) = editor.picker_preview(asked).unwrap_or_default();
    let page = editor.picker_preview_page();
    // **A parse is kept for as long as the text it is of stands paged in
    // the pane**: with that text gone, the parse goes with it, so it is
    // never the colours of another text.
    if page.as_ref().and_then(|p| p.whole).is_none() {
        seat.inks = None;
    }
    let inside = crate::chrome::draw(
        frame,
        area,
        &crate::chrome::Ring {
            foot: None,
            rounded: config.panel.rounded,
            open_sides: false,
            border: ground.fg(ink.rule()),
            ground,
            title: Some((name.clone(), ground.fg(ink.gold()))),
        },
    );
    // **A version of the file is previewed as its word diff**, painted as a
    // `:diff` listing is: the rows in 朱 and 綠, the changed words louder,
    // the `[-` `{+` scaffolding left off the page.
    {
        let buf = frame.buffer_mut();
        let limit = inside.x + inside.width;
        for (i, line) in head.iter().enumerate() {
            put_text(
                buf,
                inside.x,
                area.y + 1 + i as u16,
                limit,
                line,
                ground.fg(ink.quiet()),
            );
        }
        if !head.is_empty() {
            crate::chrome::cross_rule(
                buf,
                area,
                area.y + 1 + head.len() as u16,
                ground.fg(ink.rule()),
            );
        }
    }
    // **A sentence said in a text's place** — this version holds no text,
    // the two are the same — is wrapped to the pane: it is the whole of
    // what the pane has to say, and cut at the edge it says half of it.
    if editor.picker_preview_is_a_notice() {
        let buf = frame.buffer_mut();
        let limit = inside.x + inside.width;
        let rows = lines
            .iter()
            .flat_map(|line| wrap_to(line, inside.width as usize));
        for (i, row) in rows.enumerate() {
            let y = area.y + 1 + head_rows + i as u16;
            if y + 1 >= area.y + area.height {
                break;
            }
            put_text(buf, inside.x, y, limit, &row, ground.fg(ink.text()));
        }
        return;
    }
    if editor.picker_preview_is_diff() {
        let buf = frame.buffer_mut();
        let limit = inside.x + inside.width;
        for (i, line) in lines.iter().enumerate() {
            let y = area.y + 1 + head_rows + i as u16;
            if y + 1 >= area.y + area.height {
                break;
            }
            let spans = yumete_core::diff::spans(line);
            let mut x = inside.x;
            for (at, c) in line.chars().enumerate() {
                let kind = spans
                    .iter()
                    .rev()
                    .find(|s| (s.start..s.end).contains(&at))
                    .map(|s| s.kind);
                let style = match kind {
                    Some(yumete_core::markdown::Kind::Marker) => continue,
                    Some(kind) => ground.patch(markup_style(kind, ink)),
                    None => ground.fg(ink.text()),
                };
                x = put_text(buf, x, y, limit, c.encode_utf8(&mut [0; 4]), style);
                if x >= limit {
                    break;
                }
            }
        }
        return;
    }
    // **A folder's entries carry the icon column the list beside them
    // does** (#1040), in the same quiet ink, so its folders and the types
    // of its files read at a glance before it is entered.
    let folder = matches!(
        editor.picker().and_then(|p| p.chosen()),
        Some(yumete_core::picker::Item::Dir(_))
    );
    if folder && config.editor.icons != yumete_config::Icons::None {
        let buf = frame.buffer_mut();
        let limit = inside.x + inside.width;
        for (i, line) in lines.iter().enumerate() {
            let y = area.y + 1 + i as u16;
            if y + 1 >= area.y + area.height {
                break;
            }
            let what = match line.ends_with('/') {
                true => Iconed::Folder(false),
                false => Iconed::File(line),
            };
            let mut x = inside.x;
            if let Some(cell) = icon_cell(config.editor.icons, what) {
                put_text(buf, x, y, limit, cell.trim_end(), ground.fg(ink.quiet()));
                x += yumete_cjk::str_width(&cell) as u16;
            }
            put_text(buf, x, y, limit, line, ground.fg(ink.text()));
        }
        return;
    }
    // **A text past the size a preview is coloured up to is drawn as it
    // is**: not parsed, in the page's own ink.
    if editor.picker_preview_is_plain() {
        let buf = frame.buffer_mut();
        let limit = inside.x + inside.width;
        for (i, line) in lines.iter().enumerate() {
            let y = area.y + 1 + head_rows + i as u16;
            if y + 1 >= area.y + area.height {
                break;
            }
            put_text(buf, inside.x, y, limit, line, ground.fg(ink.text()));
        }
        return;
    }
    // **Coloured the way the file itself would be**: a `.py`'s keywords
    // through the same tree-sitter pass the page uses, a chapter's Markdown
    // in the page's own inks ([`markdown_runs`]). A preview in one flat ink
    // asks the reader to read it; a coloured one they can glance at, which
    // is the whole job of this pane. Writing that is no markup at all is
    // drawn plain, as its page is.
    // A version of this file is headed by its time and coloured as the file.
    let name = editor.picker_preview_colours_as().unwrap_or(name);
    let file = std::path::Path::new(&name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&name);
    let language = yumete_core::code::Language::from_extension(
        std::path::Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(""),
    );
    let colours_of = |text: &[String]| {
        // What kind of writing it is, is asked of its head, paged or not.
        let sniffed = &text[..text.len().min(shown + PREVIEW_READS_ON)];
        let coloured = language.map(|language| yumete_core::code::highlight(language, text));
        let marked = (language.is_none()
            && editor.syntax_named(file, sniffed) == yumete_core::syntax::Syntax::Markdown)
            .then(|| markdown_runs(text, ink));
        (coloured, marked)
    };
    // **A paged text is parsed whole, once**: the first frame after the
    // first paging key, and again only when another text, or the same one
    // changed, or another theme stands here. A row's colours are then its
    // line's in that parse, so a string that opened pages above is still a
    // string. An unpaged head is parsed as it is drawn, with the rows read
    // on past the pane.
    let fresh;
    let (coloured, marked, first) = match page
        .as_ref()
        .and_then(|p| p.whole.map(|whole| (whole, p.first)))
    {
        Some((whole, first)) => {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (whole, format!("{ink:?}")).hash(&mut hasher);
            let stamp = hasher.finish();
            if seat.inks.as_ref().is_none_or(|kept| kept.stamp != stamp) {
                seat.parses += 1;
                let (coloured, marked) = editor
                    .with_picker_preview_whole(colours_of)
                    .unwrap_or_default();
                seat.inks = Some(PreviewInks {
                    stamp,
                    coloured,
                    marked,
                });
            }
            match seat.inks.as_ref() {
                Some(kept) => (&kept.coloured, &kept.marked, first),
                None => return,
            }
        }
        None => {
            fresh = colours_of(&lines);
            (&fresh.0, &fresh.1, 0)
        }
    };
    let buf = frame.buffer_mut();
    let limit = inside.x + inside.width;
    for (i, line) in lines.iter().enumerate() {
        let y = area.y + 1 + head_rows + i as u16;
        if y + 1 >= area.y + area.height {
            break;
        }
        if let Some((spans, base)) = marked.as_ref().and_then(|all| all.get(first + i)) {
            let chars: Vec<char> = line.chars().collect();
            let base = ground.patch(*base);
            let styles = run_styles(&chars, spans, base, ink);
            put_styled(buf, inside.x, y, limit, &chars, &styles, base);
            continue;
        }
        match coloured.as_ref().and_then(|all| all.get(first + i)) {
            Some(spans) if !spans.is_empty() => {
                let mut x = inside.x;
                for span in spans {
                    let text: String = line
                        .chars()
                        .skip(span.start)
                        .take(span.end.saturating_sub(span.start))
                        .collect();
                    let style = ground.patch(markup_style(span.kind, ink));
                    let after = put_text(buf, x, y, limit, &text, style);
                    x = after;
                    if x >= limit {
                        break;
                    }
                }
            }
            _ => {
                put_text(buf, inside.x, y, limit, line, ground.fg(ink.text()));
            }
        }
    }
}
