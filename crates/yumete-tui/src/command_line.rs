use super::*;

/// The composition in progress, when a `/` or `:` prompt — or a picker's
/// query, which is the same thing wearing a list — is open.
pub(crate) fn prompt_preedit(editor: &Editor, ime: &ImeSession) -> String {
    let typing = editor.prompt().is_some() || editor.picker().is_some();
    if typing && ime.available() && ime.is_composing() {
        ime.display_buffer()
    } else {
        String::new()
    }
}

/// **The line as drawn, with the composition at the caret**: `text` is the
/// drawn line from character `skip` on, and what the IME is composing goes
/// where it will be committed — in the middle of `:s/的/地/g` when the caret
/// was walked back into it, not after the `g`.
pub(crate) fn with_the_preedit(
    editor: &Editor,
    ime: &ImeSession,
    text: &str,
    skip: usize,
) -> String {
    let preedit = prompt_preedit(editor, ime);
    let at = caret_in_view(editor, skip);
    let head: String = text.chars().take(at).collect();
    let tail: String = text.chars().skip(at).collect();
    format!("{head}{preedit}{tail}")
}

/// Where the caret stands in the drawn line from character `skip` on.
fn caret_in_view(editor: &Editor, skip: usize) -> usize {
    editor
        .prompt_before_caret()
        .chars()
        .count()
        .saturating_sub(skip)
}

/// **The grey guess after the line**, or nothing while a code is being
/// composed: the guess stands after the line's end, and a code is text
/// that has not been chosen yet — the two at once read as one line that
/// is neither.
pub(crate) fn prompt_guess(editor: &Editor, ime: &ImeSession) -> String {
    match prompt_preedit(editor, ime).is_empty() {
        true => editor.prompt_ghost(),
        false => String::new(),
    }
}

/// `runs` with `insert` spliced in at character `at`, in its own style.
fn splice_runs(
    runs: Vec<(String, Style)>,
    at: usize,
    insert: &str,
    style: Style,
) -> Vec<(String, Style)> {
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut seen = 0;
    let mut placed = insert.is_empty();
    for (piece, paint) in runs {
        let len = piece.chars().count();
        if !placed && at <= seen + len {
            let split = at - seen;
            let head: String = piece.chars().take(split).collect();
            let tail: String = piece.chars().skip(split).collect();
            if !head.is_empty() {
                out.push((head, paint));
            }
            out.push((insert.to_string(), style));
            if !tail.is_empty() {
                out.push((tail, paint));
            }
            placed = true;
        } else {
            out.push((piece, paint));
        }
        seen += len;
    }
    if !placed {
        out.push((insert.to_string(), style));
    }
    out
}

/// **The prompt as its row has room for it**: the label to draw
/// before the line, and how many characters of the line are scrolled off its
/// left. Only a value typed for the settings panel is fitted — its label is
/// a setting's name, and on a narrow window the value would go off the right
/// edge, drawn where nobody can see it. The label gives way first, then
/// the start of the line, so the caret and what stands just before it always
/// show. The caret and the row both ask this, so they agree.
///
/// **What the IME is composing is part of the line**, so a long reading
/// being composed does not run off the right edge of a narrow window: it is
/// drawn at the caret, and the caret after it.
///
/// **The 中/英 tag at the right has its own room**, so a long value and its
/// caret do not run under `[中 靈明]`: the line is fitted to
/// the row less the tag and a space before it ([`value_line_tag`]).
pub(crate) fn prompt_view(
    editor: &Editor,
    ime: &ImeSession,
    width: u16,
) -> Option<(String, usize)> {
    let label = editor.prompt_label()?;
    if editor.mode() != Mode::Value {
        return Some((label, 0));
    }
    let width = (width as usize).saturating_sub(tag_room(&value_line_tag(editor, ime, width)));
    let preedit = yumete_cjk::str_width(&prompt_preedit(editor, ime));
    // A cell for the caret after the line.
    let text = yumete_cjk::str_width(&editor.prompt_drawn()) + preedit + 1;
    let label = match yumete_cjk::str_width(&label) + text <= width {
        true => label,
        false => match width.saturating_sub(text) {
            room if room >= 4 => elide(&label, room),
            _ => String::new(),
        },
    };
    let room = width.saturating_sub(yumete_cjk::str_width(&label) + preedit + 1);
    let before: Vec<char> = editor.prompt_before_caret().chars().collect();
    let mut skip = 0;
    while skip < before.len()
        && yumete_cjk::str_width(&before[skip..].iter().collect::<String>()) > room
    {
        skip += 1;
    }
    Some((label, skip))
}

/// **The 中/英 tag a prompt's row stands at its right**: [`language_tag`],
/// but on a value line only while the row holds it beside the line's least
/// — a space, the caret and what stands just before it (up to four cells),
/// the reading being composed. The value's view gives way first
/// ([`prompt_view`]: the label, then the start of the line); only a row
/// too narrow for even that loses the tag.
pub(crate) fn value_line_tag(editor: &Editor, ime: &ImeSession, width: u16) -> String {
    let tag = language_tag(editor, ime);
    if tag.is_empty() || editor.mode() != Mode::Value {
        return tag;
    }
    let before = yumete_cjk::str_width(&editor.prompt_before_caret()).min(4);
    let least = before + yumete_cjk::str_width(&prompt_preedit(editor, ime)) + 1;
    match tag_room(&tag) + least <= width as usize {
        true => tag,
        false => String::new(),
    }
}

/// The cells a value line leaves for `tag`: the tag and a space before it.
pub(crate) fn tag_room(tag: &str) -> usize {
    match tag.is_empty() {
        true => 0,
        false => yumete_cjk::str_width(tag) + 1,
    }
}

/// The bottom row: what you are typing, what just happened, or what you can
/// press — in that order, because only one of them can have the row (#302).
///
/// Quieter than the status line, and deliberately: the status line is the
/// page's own footing and is always there, while this only sometimes has
/// something to say. Set on the page's own ground rather than reversed, so a
/// blank one reads as part of the margin instead of as an empty bar.
pub(crate) fn draw_command(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    area: Rect,
    ground: Style,
    // The half-pressed sequence's key menu is drawn this frame.
    menu_up: bool,
) {
    use yumete_core::editor::Hint;
    let ink = crate::theme::Palette::of(config);
    // On the page's own ground, and *painted* — this row set colours and no
    // background at all, so on a light page over a dark terminal it came out
    // as a black band with the page's dark ink on it, which is to say
    // unreadable. A blank command row is part of the margin, not a hole in it.
    // Under the settings panel the ground is the panel's.
    let page = ground;
    // News is the loud kind; keys are the quiet kind and read as furniture.
    let news = page.fg(ink.text());
    // The key is what the eye is hunting for, so it is the lit half; what it
    // does is the half you only read once.
    let key = page.fg(ink.text());
    let what = page.fg(ink.furniture());
    // 金墨: the label names what mode you are in, which is not prose either.
    let label = page.fg(ink.gold()).add_modifier(Modifier::BOLD);
    let right = area.x + area.width;
    let buf = frame.buffer_mut();
    for y in area.y..area.y + area.height {
        for x in area.x..right {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol(" ").set_style(page);
            }
        }
    }
    // **A list's filter, while it is typed, takes the row as a `/` does**
    // (`[editor] picker_browse`).
    if draw_filter_line(buf, editor, ime, Rect { height: 1, ..area }, ink, page).is_some() {
        return;
    }
    // **A `:` or `/` takes the whole row**, and takes it from its left edge
    // rather than one column in: the caret is placed by the same arithmetic in
    // `draw`, and a prompt that began a column further along than the caret
    // was told about is a prompt you cannot type into straight.
    if editor.prompt().is_some() {
        let (prefix, skip) = prompt_view(editor, ime, area.width).unwrap_or_default();
        let text = &editor.prompt_drawn().chars().skip(skip).collect::<String>();
        let typed = with_the_preedit(editor, ime, text, skip);
        let line = format!("{prefix}{typed}");
        // The guess is a rung back from what was actually typed — a colour,
        // not `DIM`, so it is still visibly *not yet* part of the line on a
        // terminal that drops the attribute.
        let guess = page.fg(ink.at(yumete_config::rung::RULE));
        let drawn = prompt_guess(editor, ime);
        // The 中/英 tag is pushed to the right edge, where it cannot be
        // mistaken for part of the pattern. A value line stops short of it,
        // so the two never overlap.
        let tag = value_line_tag(editor, ime, area.width);
        let value = editor.mode() == Mode::Value;
        let right = match value {
            true => right.saturating_sub(tag_room(&tag) as u16).max(area.x),
            false => right,
        };
        let used = yumete_cjk::str_width(&line)
            + yumete_cjk::str_width(&drawn)
            + yumete_cjk::str_width(&tag);
        let gap = (area.width as usize).saturating_sub(used);
        let mut x = area.x;
        // **`:s/找/換/g` 分三色。**
        // 支架（範圍、`s`、每一個分隔符、結尾的旗標）是金，找的那一半是朱，換上
        // 去的那一半是綠——同一對顏色在搜索面板的「替換預覽」裏已經是這兩個意思
        // （換下來的朱、換上去的綠），所以兩處說的是同一件事。
        let parts = match editor.mode() == yumete_core::input::Mode::Command {
            true => yumete_core::command::substitution_parts(text),
            false => None,
        };
        match parts {
            Some(parts) => {
                put_text(buf, x, area.y, right, &drawable(&prefix), label);
                x += yumete_cjk::str_width(&prefix) as u16;
                let runs = parts
                    .into_iter()
                    .map(|(piece, part)| {
                        let paint = match part {
                            yumete_core::command::SubstPart::Find => page.fg(ink.mark()),
                            yumete_core::command::SubstPart::Replace => page.fg(ink.green()),
                            _ => page.fg(ink.gold()),
                        };
                        (piece, paint)
                    })
                    .collect();
                let preedit = prompt_preedit(editor, ime);
                let at = caret_in_view(editor, skip);
                for (piece, paint) in splice_runs(runs, at, &preedit, news) {
                    put_text(buf, x, area.y, right, &drawable(&piece), paint);
                    x += yumete_cjk::str_width(&piece) as u16;
                }
            }
            // **搜索行照同一套分色**：除了式子（朱）與替換（綠），別的都是金。
            // `/` 那一行整行都是「找什麼」，所以提示符是金的、式子是朱的——和
            // `:%s/pat/rep/g` 上那兩截同一個意思，同一個顏色。
            //
            // 順帶它答了另一件事：`/` 在這個編輯器裏**本來就是完整的正則**（§5.80
            // 第五條），整行一種墨就看不出這件事。
            None if editor.mode() == yumete_core::input::Mode::Search => {
                put_text(buf, x, area.y, right, &drawable(&prefix), label);
                x += yumete_cjk::str_width(&prefix) as u16;
                put_text(
                    buf,
                    x,
                    area.y,
                    right,
                    &drawable(&typed),
                    page.fg(ink.mark()),
                );
                x += yumete_cjk::str_width(&typed) as u16;
            }
            // **A shell line's label is gold**, as `搜索:` is: it
            // says who the line is for, and the rest is what is typed.
            None if editor.mode() == yumete_core::input::Mode::Command
                && editor.prompt_label().is_some_and(|l| l != ":") =>
            {
                put_text(buf, x, area.y, right, &drawable(&prefix), label);
                x += yumete_cjk::str_width(&prefix) as u16;
                put_text(buf, x, area.y, right, &drawable(&typed), news);
                x += yumete_cjk::str_width(&typed) as u16;
            }
            None => {
                put_text(buf, x, area.y, right, &drawable(&line), news);
                x += yumete_cjk::str_width(&line) as u16;
            }
        }
        put_text(buf, x, area.y, right, &drawable(&drawn), guess);
        x += yumete_cjk::str_width(&drawn) as u16;
        if value {
            if !tag.is_empty() {
                let edge = area.x + area.width;
                let at = edge
                    .saturating_sub(yumete_cjk::str_width(&tag) as u16)
                    .max(area.x);
                put_text(buf, at, area.y, edge, &drawable(&tag), news);
            }
            return;
        }
        let tail = format!("{}{tag}", " ".repeat(gap));
        put_text(buf, x, area.y, right, &drawable(&tail), news);
        return;
    }
    let mut x = area.x + 1;
    let mut put = |text: &str, style: Style, x: &mut u16| {
        if *x >= right {
            return;
        }
        put_text(buf, *x, area.y, right, text, style);
        *x += yumete_cjk::str_width(text) as u16;
    };
    match editor.hint() {
        Hint::Quiet => {}
        Hint::Says(text) => {
            let room = right.saturating_sub(x) as usize;
            put(&fit_said(&text, room), news, &mut x)
        }
        // **The panel has this.** A row holds four keys and `空格` has
        // fourteen, so a half-pressed sequence is drawn as a list you can read
        // down; the row keeps what it is for — what just happened.
        Hint::Keys(..) if editor.pending_menu().is_some() && menu_up => {}
        // **The menu is held back** (`[editor] key_menu_delay`): the row
        // names the group alone, so a waiting group key is never invisible,
        // and lists none of its keys — those are what the reader chose not
        // to be shown while typing quickly. The right end still shows what
        // has been typed.
        // A title that is only what was typed (a count, `m`) is already at
        // the right end, so the left says nothing rather than say it twice.
        Hint::Keys(name, _) if editor.pending_menu().is_some() => {
            if name.trim() != editor.typed_so_far().trim() {
                put(&name, label, &mut x)
            }
        }
        Hint::Keys(name, keys) => {
            // A row of keys with no name of its own (the completion panel's)
            // starts at its first key.
            if !name.is_empty() {
                put(&name, label, &mut x);
                put("  ", what, &mut x);
            }
            // Warning: **整對整對地丟，放不下就畫一個 `…`。**
            //
            // 硬切的話，搜索那一扇在 100 欄下停在 `… aA 追加  iI`
            // ——一個**寫在屏幕上而沒有意思**的鍵，比沒畫出來更糟（§5.12.39 那一
            // 族）。`…` 說的是「還有，這裏放不下」，和候選欄、搜索面板同一條規矩。
            let mut cut = false;
            for (k, doing) in keys {
                let wide = |t: &str| yumete_cjk::str_width(t) as u16;
                let need = match k.is_empty() {
                    true => wide(&doing) + 2,
                    false => wide(&k) + 1 + wide(&doing) + 2,
                };
                if x + need > right {
                    cut = true;
                    break;
                }
                if !k.is_empty() {
                    put(&k, key, &mut x);
                    put(" ", what, &mut x);
                }
                put(&doing, what, &mut x);
                // Two spaces between pairs rather than a bullet: the gap is
                // what groups a key with its meaning, and a separator between
                // groups only competes with it.
                put("  ", what, &mut x);
            }
            if cut {
                // **擠也要擠下去**：最後那一對後面的兩個空格可能已經頂到邊，而
                // `put` 到了邊就直接回頭——於是「切了」這件事沒人說。頂到邊就蓋掉
                // 最後一格畫它。
                let at = x.min(right.saturating_sub(1));
                put_text(buf, at, area.y, right, "…", what);
            }
        }
    }
    // **The name in the corner, quiet** (#498; `[editor] signature`, on).
    // An option, and **only on an empty row**: anything the row says, it
    // says alone — any text on the command line and the name is not shown,
    // so it never reads as an advertisement. In furniture ink, as line
    // numbers and an unlit tab, so it reads as the frame rather than as
    // something said. The same in every language.
    // **The right end is the session's**: what has been typed so far (vim's
    // showcmd, helix's pending keys) and the marks that are about no one
    // window — a macro being recorded, a typesetter running. They stand
    // there while nothing is typed on the row, and step aside for a prompt,
    // which takes the whole row above. What the row says on its left wins
    // when the two would meet.
    let marks: Vec<String> = [
        hud_line(editor),
        editor
            .recording_register()
            .map(|r| format!("@{r}"))
            .unwrap_or_default(),
        match editor.preview_at().is_some() {
            true => "[preview]".to_string(),
            false => String::new(),
        },
        match editor.ghost_text_on() {
            true => say!("ui.ghost-text-tag"),
            false => String::new(),
        },
    ]
    .into_iter()
    .filter(|t| !t.is_empty())
    .collect();
    if !marks.is_empty() {
        let text = marks.join("  ");
        let wide = yumete_cjk::str_width(&text) as u16;
        if right > wide + x {
            put_text(
                buf,
                right - wide,
                area.y,
                right,
                &drawable(&text),
                page.fg(ink.gold()),
            );
        }
        return;
    }
    if config.editor.signature && x == area.x + 1 {
        const SIGNATURE: &str = "yumete";
        let wide = yumete_cjk::str_width(SIGNATURE) as u16;
        if right > wide + area.x {
            put_text(buf, right - wide, area.y, right, SIGNATURE, what);
        }
    }
}
