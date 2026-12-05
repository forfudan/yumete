use super::*;

/// Which tab a click landed on, if it landed on the bar at all.
///
/// The bar's rectangle is worked out the same way `draw` works it out — below
/// nothing, to the right of the sidebar — rather than remembered, so a click
/// cannot be answered from a layout that is a frame out of date.
pub(crate) fn tab_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<usize> {
    let size = size?;
    let area = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), 0).tabs;
    if area.height == 0 || mouse.row != area.y {
        return None;
    }
    tab_spans(editor, config.editor.icons, area)
        .into_iter()
        .find(|&(at, w, _)| mouse.column >= at && mouse.column < at + w)
        .map(|(_, _, i)| i)
}

/// Where each tab sits on the bar, so a click can find the one it landed on.
///
/// Recomputed from the same rule the drawing uses rather than remembered from
/// the last frame: a remembered layout is one that can be a frame out of date,
/// and a click that opens the wrong file is worse than no click at all.
pub(crate) fn tab_spans(
    editor: &Editor,
    icons: yumete_config::Icons,
    area: Rect,
) -> Vec<(u16, u16, usize)> {
    let tabs = editor.buffer_tabs();
    if tabs.is_empty() || area.width == 0 {
        return Vec::new();
    }
    let files = match icons {
        yumete_config::Icons::None => Vec::new(),
        _ => editor.buffer_tab_files(),
    };
    let widths: Vec<u16> = tabs
        .iter()
        .enumerate()
        .map(|(i, (name, dirty))| {
            let icon = tab_icon(icons, files.get(i).and_then(|f| f.as_deref()));
            yumete_cjk::str_width(&tab_label(name, *dirty, icon.as_deref())) as u16
        })
        .collect();
    let current = editor
        .buffer_position()
        .0
        .saturating_sub(1)
        .min(tabs.len() - 1);
    // **The bar scrolls to the tab you are in.** A bar that started at the
    // first file and stopped when it ran out of room would, past about eight
    // chapters, never show the one being written — and the `[n/m]` that
    // would say so is suppressed *because* the bar is up.
    //
    // Widen leftward from the current tab until one more would not fit, then
    // rightward with whatever is left — the same rule the table's columns
    // follow, and it keeps the bar still while you walk within a page of it.
    let room = area.width;
    let mut used = widths[current].min(room);
    let mut first = current;
    while first > 0 && used + widths[first - 1] <= room {
        first -= 1;
        used += widths[first];
    }
    let mut last = current;
    while last + 1 < tabs.len() && used + widths[last + 1] <= room {
        last += 1;
        used += widths[last];
    }
    let mut spans = Vec::new();
    let mut x = area.x;
    for (i, w) in widths.iter().enumerate().take(last + 1).skip(first) {
        if x + w > area.x + area.width {
            break;
        }
        spans.push((x, *w, i));
        x += w;
    }
    spans
}

/// Whether the tab bar is showing every open file.
///
/// When it is not, the status line says `[n/m]` again: the bar answers "which
/// one am I in" better than a fraction does, but only about the files it is
/// actually drawing.
pub(crate) fn tabs_show_everything(editor: &Editor, config: &Config, area: Rect) -> bool {
    if area.height == 0 || !config.editor.tabs.showing(editor.buffer_count()) {
        return false;
    }
    tab_spans(editor, config.editor.icons, area).len() == editor.buffer_count()
}

/// One tab's text, padded so the lit one reads as a tab rather than as a word,
/// with its file's icon before the name when `[editor] icons` asks for one.
///
/// [`tab_spans`] measures this same string, so a click lands where the tab
/// is drawn.
fn tab_label(name: &str, dirty: bool, icon: Option<&str>) -> String {
    format!(
        " {}{name}{} ",
        icon.unwrap_or(""),
        if dirty { " +" } else { "" }
    )
}

/// What stands in the icon column of one row (#1040).
#[derive(Clone, Copy)]
pub(crate) enum Iconed<'a> {
    /// A file, by its name or path; its type is looked up from the name.
    File(&'a str),
    /// A folder, open or not.
    Folder(bool),
    /// A row with no file behind it: the column is kept, blank.
    Blank,
}

/// **The icon column's text: three cells, or nothing.**
///
/// The tag or glyph takes two (every private-use character counts two here,
/// so a Nerd glyph has its own pad cell for the terminal to draw it into),
/// and one space keeps it off the name. `None` when `[editor] icons` is
/// off, and the row draws exactly as it would without the setting.
///
/// The letters mark files only: a folder, and a file of a type not in
/// [`yumete_core::icons::TYPES`], get three blanks, so a tag always says
/// something and the names still line up. The glyphs mark every row: a
/// folder its folder, an unknown file a plain page.
pub(crate) fn icon_cell(icons: yumete_config::Icons, what: Iconed) -> Option<String> {
    use yumete_config::Icons;
    use yumete_core::icons;
    match (icons, what) {
        (Icons::None, _) => None,
        (_, Iconed::Blank) | (Icons::Ascii, Iconed::Folder(_)) => Some("   ".to_string()),
        (Icons::Ascii, Iconed::File(name)) => {
            Some(icons::of(name).map_or_else(|| "   ".to_string(), |t| format!("{} ", t.tag)))
        }
        (Icons::Nerd, Iconed::Folder(open)) => Some(format!(
            "{} ",
            if open {
                icons::FOLDER_OPEN
            } else {
                icons::FOLDER
            }
        )),
        (Icons::Nerd, Iconed::File(name)) => Some(format!(
            "{} ",
            icons::of(name).map_or(icons::FILE, |t| t.glyph)
        )),
    }
}

/// [`icon_cell`] for a tab: its file's icon, or nothing at all where the
/// column would be blank — a tab stands alone on the bar, with no names
/// below it to line up with.
fn tab_icon(icons: yumete_config::Icons, file: Option<&std::path::Path>) -> Option<String> {
    let name = file?.file_name()?.to_string_lossy().into_owned();
    icon_cell(icons, Iconed::File(&name)).filter(|cell| !cell.trim().is_empty())
}

/// The tab bar: one row naming every open file, the one being written lit.
///
/// A terminal has tabs across the top and so does this, for the same reason —
/// how many things are open, and which one you are in, are questions that
/// should be answered by looking rather than by pressing a key.
pub(crate) fn draw_tabs(frame: &mut Frame, editor: &Editor, config: &Config, area: Rect) {
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    // The lit tab is raised off the bar and written in 金墨 — the bar itself is
    // black, so a lit tab told apart by its *ground* alone would be telling it
    // in the one register this theme keeps quiet.
    let lit = ink
        .ground(yumete_config::rung::HEAD)
        .fg(ink.gold())
        .add_modifier(Modifier::BOLD);
    let unlit = ground.fg(ink.furniture());
    // **A tab another window shows**: in the writing's ink and
    // underlined, between the lit one and the ones behind.
    let visible = ground.fg(ink.text()).add_modifier(Modifier::UNDERLINED);

    let current = editor.buffer_position().0.saturating_sub(1);
    let tabs = editor.buffer_tabs();
    let elsewhere = editor.tabs_shown_elsewhere();
    let spans = tab_spans(editor, config.editor.icons, area);
    let files = match config.editor.icons {
        yumete_config::Icons::None => Vec::new(),
        _ => editor.buffer_tab_files(),
    };
    let buf = frame.buffer_mut();
    for x in area.x..area.x + area.width {
        if let Some(cell) = buf.cell_mut((x, area.y)) {
            cell.set_symbol(" ").set_style(ground);
        }
    }
    for (x, w, i) in spans {
        let style = match (i == current, elsewhere.get(i).copied().unwrap_or(false)) {
            (true, _) => lit,
            (false, true) => visible,
            (false, false) => unlit,
        };
        for n in 0..w {
            if let Some(cell) = buf.cell_mut((x + n, area.y)) {
                cell.set_symbol(" ").set_style(style);
            }
        }
        let (name, dirty) = &tabs[i];
        let icon = tab_icon(config.editor.icons, files.get(i).and_then(|f| f.as_deref()));
        put_text(
            buf,
            x,
            area.y,
            x + w,
            &tab_label(name, *dirty, icon.as_deref()),
            style,
        );
        // **The icon in one ink**: quiet, as the folders in a picker are, and
        // the text ink on the lit tab.
        if let Some(icon) = icon.as_deref() {
            let tint = match i == current {
                true => ink.text(),
                false => ink.quiet(),
            };
            put_text(buf, x + 1, area.y, x + w, icon.trim_end(), style.fg(tint));
        }
    }
}
