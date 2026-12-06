//! The status line, the command row and the tab line: their fields, readouts
//! and messages, and what gives way when the row is narrow.

use super::*;

/// **One window looks as it always did**: the writing, then its status
/// line, then the command row — no row more and none less.
#[test]
fn one_window_keeps_one_status_line_above_the_command_row() {
    let editor = editor_with("那年冬天\n");
    let config = Config::default();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 60, 8), 0);
    // The writing, and the scrollbar's column at its right; the status
    // line keeps the whole width.
    assert_eq!(areas.panes, [Rect::new(0, 0, 59, 6)]);
    assert_eq!(areas.bars, [Rect::new(59, 0, 1, 6)]);
    assert_eq!(areas.lines, [Rect::new(0, 6, 60, 1)]);
    assert_eq!(areas.command, Rect::new(0, 7, 60, 1));
    assert!(areas.dividers.is_empty());
    let buffer = render(&editor, &config, 60, 8);
    let line = status_line(&buffer);
    assert!(
        line.starts_with(" NOR   [scratch] [+]   行 1, 列 1, 字 1"),
        "{line:?}"
    );
    assert!(line.trim_end().ends_with("U+90A3"), "{line:?}");
}

/// **Two windows side by side, each with its own line**: the one with
/// the keys has the readout, the other only its file name, its mode's
/// place blank; the rule runs down through the line row between them.
#[test]
fn two_windows_side_by_side_have_a_line_each_and_the_rule_between() {
    let mut editor = editor_with("那年冬天\n");
    let config = Config::default();
    editor.execute(":vsplit").unwrap();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 81, 10), 0);
    assert_eq!(areas.lines.len(), 2);
    assert!(
        areas.lines.iter().all(|l| l.y == 8),
        "both lines at the windows' foot: {:?}",
        areas.lines
    );
    assert_eq!(areas.dividers.len(), 1);
    let rule = areas.dividers[0];
    assert_eq!(
        (rule.y, rule.height),
        (0, 9),
        "the rule runs through the line row"
    );
    let buffer = render(&editor, &config, 81, 10);
    assert_eq!(at(&buffer, rule.x, 8), "│");
    let live = areas.lines[editor.live_pane()];
    let other = areas.lines[1 - editor.live_pane()];
    let text = |r: Rect| {
        (r.x..r.x + r.width)
            .map(|x| at(&buffer, x, r.y))
            .collect::<String>()
    };
    assert!(text(live).starts_with(" NOR"), "{:?}", text(live));
    let quiet = text(other);
    assert!(
        quiet.starts_with("       [scratch] [+]"),
        "the mode's place is blank: {quiet:?}"
    );
    assert!(
        !quiet.contains("行") && !quiet.contains("U+"),
        "only the name: {quiet:?}"
    );
    // Same ground as the live line, fainter ink.
    let bar = status_bar_style(&config);
    assert_eq!(buffer[(other.x + 7, other.y)].style().bg, bar.bg);
    assert_ne!(
        buffer[(other.x + 7, other.y)].style().fg,
        buffer[(live.x + 7, live.y)].style().fg
    );
    // No rule carries a window's name.
    assert!(
        (0..10).all(|y| !row_text(&buffer, y).contains("──")),
        "no caption row"
    );
}

/// **Three windows, two of them stacked**: no row between the stacked
/// two — the upper one's status line is the boundary — and the screen
/// spends exactly the rows one window does.
#[test]
fn a_stack_has_no_rule_row_the_upper_line_is_the_boundary() {
    let mut editor = editor_with("那年冬天\n");
    let config = Config::default();
    editor.execute(":vsplit").unwrap();
    editor.execute(":hsplit").unwrap();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 81, 20), 0);
    assert_eq!(areas.dividers.len(), 1, "only the beside rule");
    let mut ys: Vec<u16> = areas.lines.iter().map(|l| l.y).collect();
    ys.sort();
    assert_eq!(ys.len(), 3);
    assert_eq!(ys[2], 18, "two lines at the foot");
    assert_eq!(ys[1], 18);
    let upper = ys[0];
    let stacked: Vec<usize> = (0..3)
        .filter(|&i| areas.panes[i].x == areas.panes[editor.live_pane()].x)
        .collect();
    assert_eq!(stacked.len(), 2);
    let below = stacked
        .iter()
        .map(|&i| areas.panes[i])
        .max_by_key(|p| p.y)
        .unwrap();
    assert_eq!(
        below.y,
        upper + 1,
        "the lower window starts right under the upper line"
    );
    let rows: u16 = stacked.iter().map(|&i| areas.panes[i].height + 1).sum();
    assert_eq!(
        rows, 19,
        "the two windows and their lines fill the column: {areas:?}"
    );
}

/// **縱書 windows stand side by side**, each with its line at the foot.
#[test]
fn vertical_windows_have_their_lines_at_the_foot() {
    let mut editor = editor_with("那年冬天\n");
    editor.set_layout(WritingLayout::Vertical);
    let config = vertical_config();
    editor.execute(":vsplit").unwrap();
    let buffer = render_vertical(&mut editor, &config, 100, 16);
    let line = row_text(&buffer, 14);
    assert!(line.contains("NOR") && line.contains("縱 1"), "{line:?}");
    assert!(line.contains('│'), "the rule runs through it: {line:?}");
    assert_eq!(
        line.matches("[scratch]").count(),
        2,
        "a name on each: {line:?}"
    );
}

/// **Zen leaves the page alone**: no sidebar, tab bar, status line or
/// line numbers, the page centred at the writing width; a mode other
/// than Normal still says itself on the command row.
#[test]
fn zen_leaves_the_page_alone_and_says_a_mode_other_than_normal() {
    let mut editor = editor_with("那年冬天\n");
    let config = Config::default();
    assert!(
        config.editor.command_line,
        "the command row is where the mode goes"
    );
    editor.toggle_sidebar(Side::Left);
    editor.execute(":view-zen").unwrap();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 120, 12), 0);
    assert_eq!(areas.panels.map(|p| p.width), [0, 0], "no sidebar");
    assert_eq!(areas.tabs.height, 0, "no tab bar");
    assert_eq!(areas.lines[0].height, 0, "no status line");
    assert_eq!(
        areas.panes[0].height, 11,
        "the page down to the command row"
    );
    assert_eq!(
        numbers(&editor, &config),
        LineNumbers::None,
        "no line numbers"
    );
    assert_eq!(
        (editor.measure(), editor.centre()),
        (Some(yumete_core::editor::ZEN_MEASURE), true)
    );
    let buffer = render(&editor, &config, 120, 12);
    assert!(
        !(0..12).any(|y| row_text(&buffer, y).contains("NOR")),
        "Normal says nothing"
    );
    editor.on_key(Key::Char('i'));
    let buffer = render(&editor, &config, 120, 12);
    assert!(
        row_text(&buffer, 11).contains("INS"),
        "{:?}",
        row_text(&buffer, 11)
    );
    editor.on_key(Key::Esc);
    editor.execute(":view-zen off").unwrap();
    let buffer = render(&editor, &config, 120, 12);
    assert!(
        status_line(&buffer).contains("NOR"),
        "the status line is back"
    );
}

/// **A sidebar keeps its frame and gets no line**: its box reaches the
/// row above the command row, and the window's line starts beside it.
/// With the keys in the sidebar the window's line is the quiet kind.
#[test]
fn a_sidebar_reaches_the_command_row_and_has_no_line() {
    let mut editor = editor_with("那年冬天\n");
    let config = Config::default();
    editor.toggle_sidebar(Side::Left);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 100, 12), 0);
    let panel = areas.panels[Side::Left as usize];
    assert_eq!(panel.y + panel.height, 11, "down to the command row");
    assert_eq!(
        areas.lines[0].x,
        panel.x + panel.width,
        "the line starts beside it"
    );
    let buffer = render(&editor, &config, 100, 12);
    let corner = at(&buffer, panel.x, 10);
    assert!(
        ["╚", "└", "╰", "┗"].contains(&corner.as_str()),
        "the box's corner on the line row: {corner:?}"
    );
    assert!(status_line(&buffer).contains("NOR"));
    // The keys into the sidebar: no window has them.
    editor.on_key(Key::Ctrl('w'));
    editor.on_key(Key::Char('w'));
    assert!(editor.sidebar_focused());
    let buffer = render(&editor, &config, 100, 12);
    let line = status_line(&buffer);
    assert!(
        !line.contains("NOR") && line.contains("[scratch]"),
        "{line:?}"
    );
}

/// **A grid in one window and prose in another** each get a line; the
/// grid's says where in the table the caret is.
#[test]
fn a_table_window_has_its_own_line() {
    let dir = tmp().join(format!("yumete-status-csv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.csv"), "名,數\n甲,1\n乙,2\n").unwrap();
    let mut editor = Editor::new();
    editor
        .execute(&format!(":open {}", dir.join("t.csv").display()))
        .unwrap();
    editor.execute(":vsplit").unwrap();
    let config = Config::default();
    let buffer = render(&editor, &config, 81, 10);
    let line = status_line(&buffer);
    assert!(
        line.contains("TBL.NOR") && line.contains("[名]"),
        "{line:?}"
    );
    assert_eq!(
        line.matches("t.csv").count(),
        2,
        "both windows name the file: {line:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// **A narrow window's line gives way in order**: the position outlasts
/// the file name, `[+]` outlasts it too, and a long name is cut from the
/// left with its extension kept.
#[test]
fn a_narrow_window_gives_way_in_order() {
    assert_eq!(shorten_name("第三章集市初稿.md", 12), "…集市初稿.md");
    assert_eq!(shorten_name("plan.md", 20), "plan.md");
    assert_eq!(shorten_name("plan.md", 3), "");
    let mut editor = editor_with("那年冬天\n");
    let config = Config::default();
    let line = status_line(&render(&editor, &config, 30, 8));
    assert!(squeezed(&line).contains("行 1, 列 1"), "{line:?}");
    assert!(line.contains("[+]"), "{line:?}");
    assert!(!line.contains("U+"), "the code point went first: {line:?}");
    // The other window, narrow: the blank place goes, then the name is
    // cut; `[+]` stays.
    editor.execute(":vsplit").unwrap();
    let buffer = render(&editor, &config, 31, 8);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 31, 8), 0);
    let other = areas.lines[1 - editor.live_pane()];
    let quiet = (other.x..other.x + other.width)
        .map(|x| at(&buffer, x, other.y))
        .collect::<String>();
    assert!(quiet.contains("[+]"), "{quiet:?}");
    assert!(
        quiet.trim_start().starts_with("[scr") || quiet.trim_start().starts_with('…'),
        "{quiet:?}"
    );
}

/// **A long message keeps its point**: a path in it is shortened in the
/// middle, its file name whole, and the sentence after it survives; what
/// still does not fit is cut at the end with a `…`, never silently.
#[test]
fn a_long_message_shortens_its_path_before_its_sentence() {
    let path = "/private/var/folders/zr/somewhere/deep/a-long-folder-name/book.pdf";
    let said = format!("{path} already exists; `:export-as-preview!` overwrites it");
    assert_eq!(fit_said(&said, 200), said, "room enough: as it is");
    let fitted = fit_said(&said, 80);
    assert!(yumete_cjk::str_width(&fitted) <= 80, "{fitted:?}");
    assert!(
        fitted.starts_with("/priv"),
        "where it starts from: {fitted:?}"
    );
    assert!(
        fitted.contains("…") && fitted.contains("/book.pdf already exists"),
        "{fitted:?}"
    );
    assert!(
        fitted.ends_with("overwrites it"),
        "the sentence is whole: {fitted:?}"
    );
    let quoted = format!("exported `{path}`");
    let fitted = fit_said(&quoted, 40);
    assert!(
        fitted.ends_with("/book.pdf`") && yumete_cjk::str_width(&fitted) <= 40,
        "{fitted:?}"
    );
    // `up/down` is not a path: nothing to shorten, so the end is cut.
    let plain = "jk up/down, hl list, / search, d delete, u put back, q close";
    let fitted = fit_said(plain, 30);
    assert!(
        fitted.contains("up/down") && fitted.ends_with('…'),
        "{fitted:?}"
    );
    assert!(yumete_cjk::str_width(&fitted) <= 30, "{fitted:?}");
    // On the command row, through the editor.
    let mut editor = editor_with("");
    editor.set_status(said.clone());
    let row = command_line(&render(&editor, &Config::default(), 80, 6));
    assert!(row.trim_end().ends_with("overwrites it"), "{row:?}");
}

/// **The language tag outlasts every field but the mode**, the scheme's
/// name going first (`[中]`), and nothing taken away for room leaves
/// blank cells behind: a line without its code point has no run of
/// spaces the code point would have fitted into.
#[test]
fn the_language_tag_is_the_last_field_to_give_way() {
    let config = Config::default();
    let mut editor = editor_with("筆記本\n");
    editor.on_key(Key::Up);
    let ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    let mut bare = false;
    for w in 14..=90u16 {
        let line = status_line(&render_with(&editor, &config, &ime, w, 6));
        let line = line.trim_end();
        assert!(line.contains("[中"), "{w} columns: the tag went: {line:?}");
        bare |= line.contains("[中]");
        if !line.contains("U+") && line.contains("1, ") {
            let run = line.split(|c| c != ' ').map(str::len).max().unwrap_or(0);
            assert!(
                run < "U+7B46".len() + 3,
                "{w} columns: room left blank: {line:?}"
            );
        }
        if line.contains("[中]") {
            assert!(
                !line.contains("U+") && !line.contains("字 1"),
                "{w}: the name went before these: {line:?}"
            );
        }
    }
    assert!(bare, "some width shows the tag without the scheme's name");
}

/// **`inactive_status = "rule"`**: the other window draws a thin rule
/// with its name and `[+]` in it, on the page's ground.
#[test]
fn the_rule_setting_draws_other_windows_as_a_thin_rule() {
    let mut editor = editor_with("那年冬天\n");
    let mut config = Config::default();
    config.editor.inactive_status = "rule".to_string();
    editor.execute(":vsplit").unwrap();
    let buffer = render(&editor, &config, 81, 10);
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 81, 10), 0);
    let other = areas.lines[1 - editor.live_pane()];
    let quiet = (other.x..other.x + other.width)
        .map(|x| at(&buffer, x, other.y))
        .collect::<String>();
    assert!(quiet.starts_with("── [scratch] [+] ──"), "{quiet:?}");
    assert_eq!(
        buffer[(other.x, other.y)].style().bg,
        ink(&config).page().bg,
        "on the page's ground"
    );
    assert!(
        status_line(&buffer).contains("NOR"),
        "the live line is the full one"
    );
}

/// **`2/5`, `[CRLF]` and `[3/17]` appear only when they say something**:
/// more than one selection, a line ending that is not LF, and the caret
/// standing in a match a search just found.
#[test]
fn the_line_shows_selections_line_ending_and_search_index_when_they_matter() {
    let config = Config::default();
    let mut editor = editor_with("甲乙\n甲乙\n甲乙\n");
    let line = status_line(&render(&editor, &config, 100, 8));
    assert!(
        !line.contains("1/1") && !line.contains("CRLF") && !line.contains("/3]"),
        "{line:?}"
    );
    // Two selections: `C` copies the caret down.
    editor.on_key(Key::Char('C'));
    assert!(editor.has_many_selections());
    let line = status_line(&render(&editor, &config, 100, 8));
    assert!(line.contains("   2/2"), "{line:?}");
    editor.on_key(Key::Char(','));
    // A search: the caret stands in the second of three matches.
    editor.on_key(Key::Char('/'));
    editor.on_key(Key::Char('乙'));
    editor.on_key(Key::Enter);
    editor.on_key(Key::Char('n'));
    let line = status_line(&render(&editor, &config, 100, 8));
    let (n, of) = editor.search_index().expect("standing in a match");
    assert_eq!(of, 3);
    assert!(line.contains(&format!("[{n}/3]")), "{line:?}");
    // …until the caret leaves it.
    editor.on_key(Key::Char('h'));
    editor.on_key(Key::Char('h'));
    assert_eq!(editor.search_index(), None);
    assert!(!status_line(&render(&editor, &config, 100, 8)).contains("/3]"));
    // A CRLF file says so.
    let dir = tmp().join(format!("yumete-status-crlf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("w.txt"), "a\r\nb\r\n").unwrap();
    let mut editor = Editor::new();
    editor
        .execute(&format!(":open {}", dir.join("w.txt").display()))
        .unwrap();
    let line = status_line(&render(&editor, &config, 100, 8));
    assert!(line.contains("w.txt [CRLF]"), "{line:?}");
    std::fs::remove_dir_all(&dir).ok();
}

/// **The session's marks and the keys typed so far stand at the command
/// row's right end**, not on any window's line; a prompt takes the row
/// and they step aside. With no command row they come back to the line.
#[test]
fn recording_and_pending_keys_stand_on_the_command_row() {
    let mut editor = editor_with("那年冬天\n");
    editor.set_key_preset(yumete_cjk::KeyPreset::Vim);
    let mut config = Config::default();
    config.editor.signature = false;
    editor.on_key(Key::Char('q'));
    editor.on_key(Key::Char('a'));
    assert_eq!(editor.recording_register(), Some('a'));
    let buffer = render(&editor, &config, 80, 8);
    assert!(
        command_line(&buffer).trim_end().ends_with("@a"),
        "{:?}",
        command_line(&buffer)
    );
    assert!(!status_line(&buffer).contains("@a"));
    // A half-typed `g` stands beside it.
    editor.on_key(Key::Char('g'));
    let buffer = render(&editor, &config, 80, 8);
    assert!(
        command_line(&buffer).trim_end().ends_with("g  @a"),
        "{:?}",
        command_line(&buffer)
    );
    assert!(!status_line(&buffer).trim_end().ends_with('g'));
    editor.on_key(Key::Esc);
    // A prompt takes the whole row.
    editor.on_key(Key::Char(':'));
    assert!(!command_line(&render(&editor, &config, 80, 8)).contains("@a"));
    editor.on_key(Key::Esc);
    // No command row: the line carries them.
    config.editor.command_line = false;
    editor.on_key(Key::Char('g'));
    let line = row_text(&render(&editor, &config, 80, 8), 7);
    assert!(
        line.contains(" @a") && line.trim_end().ends_with('g'),
        "{line:?}"
    );
}

/// **The sidebars' blocks**: two cells at each end of the
/// tab line, taken from the tabs; a click on one opens or closes that
/// side, and its colour says which; off, or with no tab line, none.
#[test]
fn the_tab_line_ends_open_and_close_the_sidebars() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mut editor = editor_with("那年冬天。\n");
    editor.execute(":new").unwrap();
    let mut config = Config::default();
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 100, 20), 0);
    assert_eq!(areas.blocks.map(|r| r.width), [BLOCK, BLOCK]);
    assert_eq!(
        areas.tabs.x,
        areas.blocks[0].x + BLOCK,
        "the tabs start after the left block"
    );
    let click = |r: Rect| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: r.x,
        row: r.y,
        modifiers: KeyModifiers::NONE,
    };
    let size = Some(ratatui::layout::Size::new(100, 20));
    let left = areas.blocks[Side::Left as usize];
    assert_eq!(
        sidebar_block_at(&editor, &config, size, click(left)),
        Some(Side::Left)
    );
    let closed = render(&editor, &config, 100, 20)[(left.x, left.y)]
        .style()
        .bg;
    editor.toggle_sidebar(Side::Left);
    assert!(
        editor.panel(Side::Left).is_some(),
        "the click opens the left sidebar"
    );
    let left =
        page_areas(&editor, &config, Rect::new(0, 0, 100, 20), 0).blocks[Side::Left as usize];
    let open = render(&editor, &config, 100, 20)[(left.x, left.y)]
        .style()
        .bg;
    assert_ne!(closed, open, "open and closed look different");
    config.editor.sidebar_buttons = false;
    let areas = page_areas(&editor, &config, Rect::new(0, 0, 100, 20), 0);
    assert_eq!(areas.blocks.map(|r| r.width), [0, 0], "off");
}

/// #375/#377: the status line never hands the terminal a character it
/// would **act on**.
///
/// The readout names the character under the cursor, and on a TAB it put
/// the tab itself there: nought cells to every width this editor asks, a
/// jump to the next stop to the terminal. Measured as exactly filling the
/// line and drawn wider than it, so it overflowed, wrapped, and made the
/// frame a row taller than the screen — which scrolls the terminal and
/// leaves the previous frame standing on the page.
#[test]
fn the_status_line_holds_nothing_the_terminal_would_act_on() {
    let mut editor = editor_with("ch\t錐\n");
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Char('l'));
    assert_eq!(editor.char_at_cursor(), Some('\t'), "standing on the tab");
    for w in [40u16, 60, 61, 80, 99, 120] {
        let buffer = render_with(&editor, &Config::default(), no_ime(), w, 8);
        let row = status_line(&buffer);
        assert!(
            !row.chars().any(char::is_control),
            "w={w}: a control character on the status line: {row:?}"
        );
        // What the terminal will consume is what the line was measured at;
        // the two must not differ by the width of a tab stop.
        assert_eq!(yumete_cjk::drawn_width(&row), w as usize, "w={w}: {row:?}");
        // Narrow, the readout gives way altogether — that is the two
        // stages of giving way doing their job, not this bug.
        if w >= 60 {
            assert!(
                row.contains("U+0009"),
                "w={w}: and it still names it: {row:?}"
            );
        }
    }
}

/// **狀態欄的兩半永遠不許貼在一起**。
///
/// 「還放得下嗎」那一句裏的 `+ 2` 算的是行首那一格和行尾那一格，不是兩半之間
/// 的空隙。只算這個的話，算到頭剛好用完的那幾個寬度上，位置和字符說明中間一格都
/// 沒有：36 欄畫出來是 `行 1, 列 1, 字 1U+0023`，38 欄是 `字 1# U+0023`——而那個
/// `#` 正是它要說明的那個字，讀起來像位置欄裏多了一個井號。
#[test]
fn the_two_halves_of_the_status_line_never_touch() {
    let config = Config::default();
    for width in 24u16..=120 {
        let mut editor = editor_with("#abc\n");
        let shot = frame_to_text(
            &mut editor,
            &config,
            &ImeSession::empty(Scheme::LINGMING),
            width,
            8,
            None,
        );
        let Some(line) = shot.lines().find(|l| l.contains("行 1")) else {
            continue;
        };
        // 位置那一段是左半的末尾——照着它自己那兩種寫法找。
        let long = position_of(&editor);
        let short = position_short(&editor);
        let Some((at, what)) = line
            .find(&long)
            .map(|i| (i, long.len()))
            .or_else(|| line.find(&short).map(|i| (i, short.len())))
        else {
            continue;
        };
        let after = &line[at + what..];
        if after.trim().is_empty() {
            continue; // 右半整個讓掉了，沒什麼可撞的
        }
        let spaces = after.len() - after.trim_start().len();
        assert!(
            spaces >= 1,
            "{width} 欄下兩半之間只有 {spaces} 格：{line:?}"
        );
    }
}

/// The first latch on its own: the readout names a formless character
/// rather than showing it.
#[test]
fn the_readout_names_a_character_it_cannot_show() {
    let config = Config::default();
    let mut editor = editor_with("ch\t錐\n");
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Char('l'));
    let said = char_info(&editor, &config);
    assert!(said.iter().all(|t| !t.contains('\t')), "{said:?}");
    assert_eq!(said, ["U+0009"]);
}

/// **狀態欄右端說的是一個字簇，不是一個碼位**，而且只寫碼位：
///
/// `㐂󠄁` 是 U+3402 ＋ 一個異體字選擇符，這一欄要寫兩個碼位，不只 `U+3402`——同一
/// 幀裏 `空格 n` 那一扇也寫着兩個碼位。字本身與區塊名都不寫：字就在光標底下，
/// 區塊名在一扇窗一條狀態行上擺不下。
#[test]
fn the_readout_names_every_code_point_of_a_cluster() {
    let config = Config::default();
    let mut editor = editor_with("\u{3402}\u{E0101}a\n");
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('0'));
    assert_eq!(char_info(&editor, &config), ["U+3402 U+E0101"]);
    // 走過整個字簇之後是下一個字，不是那個選擇符。
    editor.on_key(Key::Char('l'));
    assert_eq!(char_info(&editor, &config), ["U+0061"]);
}

/// The second latch on its own, which is the one that does not depend on
/// anybody remembering: whatever reaches the status line, a character the
/// terminal would act on does not.
#[test]
fn the_status_line_strips_what_it_is_handed() {
    assert_eq!(drawable("a\tb"), "ab");
    assert_eq!(drawable("a\rb\u{8}c"), "abc");
    // The common case pays nothing and is handed straight back — borrowed,
    // not rebuilt, which is every line of every real page.
    assert!(matches!(
        drawable("NOR  file.txt"),
        std::borrow::Cow::Borrowed(_)
    ));
}

/// **The readout is the code point alone**: the character is on the page
/// under the cursor already, and its block name has no room on a line
/// that each window has its own of.
#[test]
fn the_readout_is_the_code_point_alone() {
    let editor = editor_with("錐\n");
    let buffer = render_with(&editor, &Config::default(), no_ime(), 80, 8);
    let row = status_line(&buffer);
    assert!(row.trim_end().ends_with("  U+9310"), "{row:?}");
    assert!(
        !row.contains("錐 U+9310") && !row.contains("CJK"),
        "{row:?}"
    );
}

/// **Whole fields give way; the line is never cut through a word** (#394).
///
/// Slicing the end off the left half on a narrow window would lose the
/// position first, the one thing the status line exists to answer.
#[test]
fn a_narrow_status_line_drops_fields_rather_than_cutting_one() {
    let mut editor = editor_with("第一段。\n");
    editor.current_buffer_mut().name_as("long.csv");
    let config = Config::default();
    let status = |w: u16| {
        let buffer = render(&editor, &config, w, 6);
        status_line(&buffer).trim_end().to_string()
    };

    // Wide: everything, and the three-space gaps.
    let wide = status(70);
    assert!(wide.contains("long.csv"), "{wide:?}");
    assert!(wide.contains("行 1, 列 1"), "{wide:?}");

    // Narrow: **the position outlives the file name**, and what is left is
    // whole — no `Ln 1, C`, no `long.c`.
    // Warning: **Twenty-two** is the width at which something has to go:
    // the mode word is `NOR`, the line has a cell of margin on the left so
    // it lines up with the row under it, and a cell after `NOR` for the
    // spinner (which holds its place even when nothing is turning).
    let narrow = status(22);
    assert!(
        narrow.contains("行 1, 列 1"),
        "the position stays: {narrow:?}"
    );
    assert!(
        !narrow.contains("long.csv"),
        "the name gave way: {narrow:?}"
    );
    assert!(narrow.contains("NOR"), "{narrow:?}");
    assert!(
        yumete_cjk::str_width(&narrow) <= 22,
        "and it fits: {narrow:?}"
    );
}

/// #213: a locked buffer says so standing, not once.
#[test]
fn a_locked_buffer_wears_it_on_the_status_line() {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "讀一讀\n")
        .expect("the fixture buffer is writable");
    let config = Config::default();

    let rows = |editor: &Editor| -> String {
        let buffer = render(editor, &config, 60, 6);
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
            // A wide 字 fills two cells, so the second is a blank the
            // renderer owns; squeezing them out is how you ask what the
            // line *says*.
            .replace(' ', "")
    };
    assert!(!rows(&editor).contains("只讀"));
    editor.current_buffer_mut().set_readonly(true);
    assert!(rows(&editor).contains("[只讀]"), "{}", rows(&editor));
}

/// Laid out vertically the coordinates are named for the directions they
/// run in — "Ln" and "Col" would each mean two things.
#[test]
fn the_vertical_status_line_names_its_directions() {
    let mut editor = editor_with("上山\n下海");
    let config = vertical_config();
    editor.set_layout(WritingLayout::Vertical);
    // 走字用方向鍵，理由同 `the_cursor_is_drawn_as_a_block_over_its_slot`。
    editor.on_key(Key::Down); // down the 縱
                              // Wide enough for all three fields **and** the readout — narrower, 字
                              // gives way to it on purpose (#500).
    let buffer = render_vertical(&mut editor, &config, 80, 12);

    // A wide glyph leaves its continuation cell blank in the test backend,
    // so the run of spaces after 橫 is an artefact of reading the grid.
    let raw: String = (0..buffer.area.width)
        .map(|x| buffer[(x, buffer.area.height - 2)].symbol())
        .collect();
    let status = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    // **縱橫字 ＝ 行列字 轉了個身** (#500). 「竖排的纵＝横排的行，竖排的横＝
    // 横排的列」 — so 縱 is the absolute line, 橫 is how far along it, and
    // 字 is how far along in characters.
    assert!(status.contains("縱 1"), "which line: {status:?}");
    assert!(status.contains("横 2"), "how far down it: {status:?}");
    assert!(status.contains("字 2"), "and in characters: {status:?}");
    assert!(!status.contains("Ln"), "no ambiguous line number");

    // Warning: **A wrapped paragraph keeps one 縱 number**, exactly as a wrapped
    // line on a horizontal page keeps one 行 number — 一段折成幾列時，幾列
    // 同一個縱號. Not `2-2`, naming the piece: the piece is a *visual* fact
    // and this coordinate is not.
    let mut editor = editor_with(&format!("一\n{}", "字".repeat(20)));
    editor.set_layout(WritingLayout::Vertical);
    // Into the long paragraph, then far enough down it to be past the first
    // 縱's worth of characters. `Left` 換縱、`Down` 走字，兩個都不隨出廠值翻
    // （第一段只有一個字，所以一縱就是一段）。
    editor.on_key(Key::Left);
    for _ in 0..12 {
        editor.on_key(Key::Down);
    }
    let buffer = render_vertical(&mut editor, &config, 60, 12);
    let raw: String = (0..buffer.area.width)
        .map(|x| buffer[(x, buffer.area.height - 2)].symbol())
        .collect();
    let status = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(status.contains("縱 2,"), "still the one line: {status:?}");
    assert!(!status.contains("2-2"), "and no piece number: {status:?}");
    assert!(status.contains("横 13"), "thirteen slots down: {status:?}");
}

#[test]
fn the_tab_bar_scrolls_to_the_file_you_are_in() {
    // A bar that started at the first file and stopped when it ran out of
    // room would, past about eight chapters, never show the one being
    // written — and the `[n/m]` that would say so is suppressed *because*
    // the bar is up. With 122 buffers neither would say it.
    let mut editor = Editor::new();
    for n in 1..=20 {
        editor.execute("new").unwrap();
        // A buffer with nothing in it is the one `:new` reuses.
        editor.on_key(Key::Char('i'));
        editor.on_key(Key::Char('字'));
        editor.on_key(Key::Esc);
        editor
            .current_buffer_mut()
            .name_as(&format!("第{n:02}章.md"));
    }
    let config = Config::default();
    let buffer = render(&editor, &config, 40, 10);
    let bar: String = (0..40u16).map(|x| at(&buffer, x, 0)).collect();
    assert!(
        bar.contains("20"),
        "the tab you are in is on the bar: {bar:?}"
    );
    // …and the status line says the fraction again, because the bar cannot
    // show them all.
    let status: String = (0..40u16).map(|x| at(&buffer, x, 8)).collect();
    assert!(status.contains("/20]"), "{status:?}");

    // Walk back to the first and the bar comes with you.
    for _ in 0..19 {
        editor.execute("buffer-previous").unwrap();
    }
    let buffer = render(&editor, &config, 40, 10);
    let bar: String = (0..40u16).map(|x| at(&buffer, x, 0)).collect();
    assert!(bar.contains("01"), "{bar:?}");
}

#[test]
fn a_message_never_takes_away_where_you_are() {
    let mut editor = editor_with("那年冬天");
    let config = Config::default();
    let row = |b: &ratatui::buffer::Buffer, w: u16| -> String {
        let y = b.area.height - 2;
        (0..w).map(|x| at(b, x, y)).collect::<String>()
    };

    editor.on_key(Key::Char('l'));
    let quiet = row(&render(&editor, &config, 100, 10), 100);
    assert!(squeezed(&quiet).contains("行 1, 列 3"), "{quiet:?}");

    // A yank says something, and it says it on the row below — the status
    // line goes on answering "where am I" while it does.
    editor.on_key(Key::Char('y'));
    let buffer = render(&editor, &config, 100, 10);
    let hint = command_line(&buffer);
    assert!(
        hint.contains(&say!("edit.yanked-characters", 1)),
        "the message is below: {hint:?}"
    );
    let status = row(&buffer, 100);
    assert!(
        squeezed(&status).contains("行 1, 列 3"),
        "position kept: {status:?}"
    );
    assert!(
        !status.contains(&say!("edit.yanked-characters", 1)),
        "and not repeated: {status:?}"
    );

    // With the command row off the message comes back to the status line —
    // a message nobody can see is not a message. And the status line is
    // then the bottom row, there being no row under it.
    let mut plain = config.clone();
    plain.editor.command_line = false;
    let status = row_text(&render(&editor, &plain, 100, 10), 9);
    assert!(
        status.contains(&say!("edit.yanked-characters", 1))
            && squeezed(&status).contains("行 1, 列 3"),
        "{status:?}"
    );
}

#[test]
fn the_status_line_names_the_character_under_the_cursor() {
    let mut editor = editor_with("那年冬天");
    let config = Config::default();
    // A scheme that can type, so the standing 中 tag is drawn: the test
    // binaries carry no tables, and `no_ime` has none.
    let ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    let row = |b: &ratatui::buffer::Buffer, w: u16| -> String {
        let y = b.area.height - 2;
        (0..w).map(|x| at(b, x, y)).collect::<String>()
    };

    // The cursor opens on the first 字.
    // **A hundred cells, not ninety** (#500). The position has a third
    // field, and ninety cells with an IME tag on them cannot hold the
    // block name as well — which is the readout's own third stage of
    // giving way working correctly, not this test's subject.
    let buffer = render_with(&editor, &config, &ime, 100, 10);
    let line = row(&buffer, 100);
    assert!(
        line.trim_end().ends_with("U+90A3") && !line.contains("CJK Unified Ideographs"),
        "the 字 is named at the right edge, by its code point: {line:?}"
    );
    // Warning: **左邊留一格**，和下面的命令行對齊——底下那一行本來就從第二
    // 格起。那一格同時是轉圈那八個點的位子——見
    // `the_spinner_turns_in_the_slot_beside_the_mode`。
    assert!(line.starts_with(" NOR  "), "and the left is untouched");

    // Moving names a different one.
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Char('l'));
    let buffer = render_with(&editor, &config, &ime, 90, 10);
    assert!(row(&buffer, 90).contains("U+51AC"), "冬");

    // A narrow line gives up the count, then the code point, before the
    // language tag says less, and the position readout is never squeezed.
    for width in 44u16..=90 {
        let line = row(&render_with(&editor, &config, &ime, width, 10), width);
        if line.contains("U+51AC") {
            assert!(
                line.contains("靈"),
                "{width}: the code point goes before the tag: {line:?}"
            );
        }
        assert!(line.contains("[中"), "{width}: the tag stays: {line:?}");
        if line.contains("U+51AC") {
            assert!(
                squeezed(&line).contains("行 1, 列 5"),
                "{width}: position kept: {line:?}"
            );
        }
    }
    let buffer = render_with(&editor, &config, &ime, 60, 10);
    let line = row(&buffer, 60);
    assert!(line.contains("U+51AC"), "the code point survives: {line:?}");
    assert!(
        squeezed(&line).contains("行 1, 列 5"),
        "position kept: {line:?}"
    );

    // Narrower still and it says nothing rather than truncating.
    let buffer = render_with(&editor, &config, &ime, 44, 10);
    assert!(
        !row(&buffer, 44).contains("U+"),
        "nothing rather than a stub"
    );
}

#[test]
fn the_tabs_name_the_open_files_and_light_the_one_being_written() {
    let mut editor = Editor::new();
    editor
        .current_buffer_mut()
        .insert(0, "第一篇")
        .expect("the fixture buffer is writable");
    editor.execute(":new").unwrap();
    editor
        .current_buffer_mut()
        .insert(0, "第二篇")
        .expect("the fixture buffer is writable");
    assert_eq!(editor.buffer_count(), 2);
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);

    let buffer = render_with(&editor, &config, no_ime(), 40, 8);
    let bar = row_text(&buffer, 0);
    assert!(bar.contains("[scratch]"), "both files named: {bar:?}");
    // The one being written is dirty and says so.
    assert!(bar.contains('+'), "{bar:?}");
    // It is lit against the bar's own ground, so which one you are in is a
    // thing you can see rather than a key you have to press.
    // The bar is black like the page; the lit tab is raised off it.
    let lit = (0..40)
        .any(|x| buffer[(x, 0)].style().bg == Some(ink(&config).at(yumete_config::rung::HEAD)));
    let unlit = (0..40).any(|x| buffer[(x, 0)].style().bg == Some(ink(&config).chrome()));
    assert!(lit && unlit, "the current tab is not told apart");

    // The page starts below the bar, not under it.
    assert_eq!(at(&buffer, 0, 1), "第");

    // …and with one file open the bar costs nothing.
    let mut alone = Editor::new();
    alone
        .current_buffer_mut()
        .insert(0, "第一篇")
        .expect("the fixture buffer is writable");
    let buffer = render_with(&alone, &config, no_ime(), 40, 8);
    assert_eq!(at(&buffer, 0, 0), "第", "no bar for a single file");
}

/// **The status line's readout lines up on a 字根 too**.
///
/// For a non-PUA character the row ends in its code point; a 字根 must end
/// on the same column, with nothing left over at the end — the row is
/// placed against `str_width`.
#[test]
fn the_status_readout_lines_up_on_a_private_use_character() {
    let config = Config::default();
    // Warning: **Read it as cells, not as a string.** A wide glyph leaves the cell
    // beside it holding a blank, so collecting symbols gives a row with
    // gaps in it that are not in the writing.
    let readout = |text: &str| -> (Vec<String>, u16) {
        let editor = editor_with(text);
        let buffer = render(&editor, &config, 80, 6);
        let cells: Vec<String> = (0..80)
            .map(|x| buffer[(x, 4)].symbol().to_string())
            .collect();
        let last = (0..80)
            .rev()
            .find(|&x| !cells[x as usize].trim().is_empty())
            .expect("the readout is on the status line");
        (cells, last)
    };
    let (han, han_end) = readout("\u{9fb4}");
    let (root, root_end) = readout("\u{f860}");
    // Both run to the same last column: neither finishes one short of the
    // edge.
    assert_eq!(han_end, root_end, "both readouts end on the same column");
    // The code point alone, the same shape for either kind.
    for (cells, end, point) in [(&han, han_end, "U+9FB4"), (&root, root_end, "U+F860")] {
        let from = end as usize + 1 - point.len();
        assert_eq!(
            cells[from..=end as usize].concat(),
            point,
            "{:?}",
            &cells[from - 3..=end as usize]
        );
        assert_eq!(cells[from - 1].trim(), "", "a blank before it");
    }
}

/// **A path is identified by its tail**.
///
/// In a 項目 search of this repo, a path cut from the right would give five
/// rows all reading 「▾ crates/yumete-core」 — the same eighteen cells for
/// five different files, with the hit count cut off the end as well.
#[test]
fn a_path_too_long_for_the_row_keeps_the_end_that_names_it() {
    let long = "crates/yumete-core/src/editor/find.rs";
    // Short enough to fit: handed straight back, no mark.
    assert_eq!(elide_head(long, 40), long);
    // Cut: the file's own name survives, the leading directories do not.
    let cut = elide_head(long, 18);
    assert!(cut.ends_with("find.rs"), "{cut:?}");
    assert!(cut.starts_with('…'), "and it says it was cut: {cut:?}");
    assert_eq!(
        yumete_cjk::str_width(&cut),
        18,
        "and it fills the room: {cut:?}"
    );
    // Warning: **By display width.** A 漢字 is two cells, so cutting by `char`
    // count overruns the panel it was measured for — the same Warning: `elide`
    // carries.
    let wide = elide_head("稿/卷一/第三章.md", 10);
    assert_eq!(yumete_cjk::str_width(&wide), 10, "{wide:?}");
    assert!(wide.ends_with(".md"), "{wide:?}");
    // Two different files under one long directory read differently.
    let a = elide_head("crates/yumete-core/src/editor/find.rs", 18);
    let b = elide_head("crates/yumete-core/src/editor/hint.rs", 18);
    assert_ne!(a, b, "five identical rows is the bug this fixes");
}

/// **語言服務器在忙的時候，狀態行左邊那一格轉起來**。
///
/// 不是一整句「rust-analyzer 正在讀這個項目……」佔滿整條命令行：它說的只是
/// 「在忙」——那件事一格就夠了，命令行空着纔放得下別的話。
///
/// Warning: **不忙的時候那一格是空格，不是沒有。** 位子一直佔着，`NOR` 和它
/// 右邊的每一個字纔不會每八十毫秒跳一次（同 helix 的
/// `ui/statusline.rs`：「reserve its space to avoid elements frequently
/// shifting」）。這一條兩頭都驗。
#[test]
fn the_spinner_turns_in_the_slot_beside_the_mode() {
    let config = Config::default();
    let mut editor = Editor::new();

    // 不忙：那一格是空格——`NOR` 之後三格空白（留白＋點的位子＋空氣）。
    let quiet = status_line(&render(&editor, &config, 60, 6));
    assert!(quiet.starts_with(" NOR   "), "不忙的時候是空格：{quiet:?}");

    // 忙：點在 `NOR` **後面**（helix 的次序也是 Mode → Spinner →
    // FileName）。而 `NOR` 一格都沒挪。
    editor.note_the_server_is_busy(Some(std::time::Instant::now()));
    let busy = status_line(&render(&editor, &config, 60, 6));
    assert!(busy.starts_with(" NOR "), "NOR 一格都沒挪：{busy:?}");
    let mark: String = busy.chars().nth(5).into_iter().collect();
    assert!(
        spinner::FRAMES.contains(&mark.as_str()),
        "點在 NOR 後面：{busy:?}"
    );
    assert_eq!(busy.chars().nth(6), Some(' '), "點的右邊也留一格：{busy:?}");

    // Warning: **換不換格這裏不驗。** 畫一幀要幾百毫秒，兩次 render 之
    // 間那八個點本來就轉過去了——拿它當證據是在賭時鐘。走一格的規矩由
    // `spinner::it_turns_one_step_per_tick_and_comes_round` 釘着，那一
    // 支不畫東西，時間是它自己給的。

    // 而且要有人叫醒主循環，不然畫一格就睡着了。
    assert!(
        spinner::due_in(editor.server_busy_since()).is_some(),
        "給了鬧鐘"
    );
    editor.note_the_server_is_busy(None);
    assert_eq!(
        spinner::due_in(editor.server_busy_since()),
        None,
        "不忙就不叫"
    );
}
