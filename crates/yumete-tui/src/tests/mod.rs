//! Every test of the terminal interface that has not moved beside its code.
//!
//! It is a child module of the crate root, so it sees the same private items
//! the code it tests does; it is a directory of its own because none of it is
//! something you read while looking for how the interface works. This file
//! holds the helpers more than one topic uses, and the tests sit in one file
//! per topic: the candidate panel, carets and glyphs, diff and history,
//! frames and their costs, ghost text, the gutter and its marks, the
//! horizontal page, hover and floats, the input method, menus and the HUD,
//! pickers and search, the pointer and the wheel, ruby and the meter,
//! scrollbars, the settings panel, the shell and the browser, the status
//! line and tabs, tables and grids, themes and markup, the vertical page,
//! views and scrolling, and the window layout.

use super::*;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use yumete_cjk::grapheme_width;
use yumete_core::{DictionarySegmenter, Key};
use yumete_ime::Scheme;

/// 把一行畫出來的字裏「寬字後面那個空格」擠掉，好照字面對句子（#497）。
///
/// `row_text` 逐格取符號，而一個漢字佔兩格——第二格是空的，所以「行 1, 列 1」裏
/// 每個漢字後面都多一個空格。擠掉連續空格再比，就不必把畫面上的間距寫進斷言裏。
fn squeezed(text: &str) -> String {
    let mut out = String::new();
    let mut blank = false;
    for c in text.chars() {
        match c == ' ' {
            true if blank => {}
            true => {
                blank = true;
                out.push(c);
            }
            false => {
                blank = false;
                out.push(c);
            }
        }
    }
    out
}

/// An unavailable IME (no data), for tests that don't exercise composing.
///
/// Warning: **一份，不是一幀一份**。名字裏的「no data」是錯的，
/// 而且貴：沒有數據目錄的時候 `ImeSession::new` 退到二進制帶着的表
/// （`build_engine`），把編進去的靈明碼表（3.9 MB ＋ 符號表 0.12 MB）整個抄一
/// 份再建一遍索引。這
/// 一支在 `render`/`render_wrapped`/`render_vertical`/`render_caret`/
/// `keep_drawing` 裏頭，一幀一份的話 `"j".repeat(30)` 那幾條一條就是
/// 三十份，而量的是碼表，不是畫面（同 `what_a_frame_costs` 那一條的註釋）。
/// Warning: **一條執行緒一份，不是全進程一份**：`ImeSession` 不是 `Sync`
/// （引擎裏有 `RefCell` 與 `OnceCell`），所以 `LazyLock` 放不下它。測試跑
/// 在八條左右的執行緒上，於是八份，不是兩百五十份。漏掉的那一份留到進程
/// 結束——一個測試進程的事。
fn no_ime() -> &'static ImeSession {
    thread_local! {
        static ONE: &'static ImeSession =
            Box::leak(Box::new(ImeSession::new(Scheme::LINGMING, vec![])));
    }
    ONE.with(|one| *one)
}

/// Render `editor` with `config` and `ime` to an in-memory terminal buffer.
fn render_with(
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    // **The mood, before the first cell is painted** — the same omission
    // `:shot` once had, one floor down. `run` settles it at startup and
    // nothing else in a test does, so `MOOD` began light and turned dark
    // the first time a `:shot` test settled it: every other test that
    // compared a rendered colour against `Palette::of` was racing that one
    // flip, and about one run in four lost.
    crate::theme::settle(config, None);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, editor, config, ime, &mut viewport, None))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// Render with an unavailable IME (the common case for non-IME tests).
fn render(editor: &Editor, config: &Config, w: u16, h: u16) -> ratatui::buffer::Buffer {
    render_with(editor, config, no_ime(), w, h)
}

/// Render horizontally, settling the wrap width from the terminal width
/// first exactly as the event loop does, so `j` and the page agree on where
/// a row begins.
fn render_wrapped(editor: &mut Editor, config: &Config, w: u16, h: u16) -> ratatui::buffer::Buffer {
    // The window's writing, less the scrollbar's column when it keeps one.
    let w_text = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[0].width;
    let gutter = gutter_in(
        w_text as usize,
        editor.current_buffer().line_count(),
        config.editor.line_numbers,
        editor.has_a_problem_lane(),
    );
    editor.set_wrap_width((w_text as usize).saturating_sub(gutter));
    render(editor, config, w, h)
}

/// Render vertically, settling the 縱 length from the terminal height first
/// exactly as the event loop does, so motion and drawing agree.
fn render_vertical(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    // Ruby off: these read the slot grid itself, and the reading column
    // would step every coordinate in by a cell. `render_vertical_ruby`
    // covers the other side.
    editor.set_ruby(yumete_core::ruby::Dialects::NONE);
    render_vertical_with(editor, config, no_ime(), w, h)
}

/// Render, returning where the terminal's cursor was left.
fn render_caret(
    editor: &Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> (ratatui::buffer::Buffer, Option<Position>) {
    // **明暗要先定下來**，同 `render_with` 那一行（見那裏的說明）。Warning: 這一支
    // 漏了它，用它的測試就只有在**別的測試先定過**的時候纔綠，而紅的地方是
    // `Palette::of`，一個字都不提真正改動的東西。
    crate::theme::settle(config, None);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), &mut viewport, None))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    // **The block is painted into the page**, so the terminal is never
    // told where it is (on the vertical page as on the horizontal). Ask
    // the buffer first and fall back to the terminal, which is still where
    // a bar and an underscore live.
    let at = painted_caret(&buffer, config).or_else(|| terminal.get_cursor_position().ok());
    (buffer, at)
}

/// The whole style of the cell at `x, y`, stepping past the caret's block.
/// See [`ground_at`] — the ink is covered by it as much as the ground is.
fn style_at(buffer: &ratatui::buffer::Buffer, config: &Config, x: u16, y: u16) -> Style {
    let mut at = x;
    while under_the_caret(buffer, config, at, y) && at + 1 < buffer.area.width {
        at += 1;
    }
    buffer[(at, y)].style()
}

/// Whether the caret's block is painted over the cell at `x, y`.
///
/// Two cells wide at most, and reading one cell too many is harmless to
/// every caller: they are all asking about a run whose colour is the same
/// all the way along.
fn under_the_caret(buffer: &ratatui::buffer::Buffer, config: &Config, x: u16, y: u16) -> bool {
    painted_caret(buffer, config).is_some_and(|b| b.y == y && x >= b.x && x < b.x + 2)
}

/// Where the caret is, painted block first and the terminal's own after.
///
/// Every test that asks 「where is the caret」 goes through this: the block
/// is not the terminal's, so asking the terminal alone answers 「wherever
/// it was last left」, which is 0,0 and looks like a caret that never
/// moved.
fn caret_of(terminal: &mut Terminal<TestBackend>, config: &Config) -> Position {
    if let Some(at) = painted_caret(terminal.backend().buffer(), config) {
        return at;
    }
    terminal.get_cursor_position().expect("a caret somewhere")
}

/// Where the block cursor was painted, if it was.
///
/// The horizontal page does not hand its block to the terminal — it is
/// drawn by the editor, as on the vertical page — so a test asking
/// 「where is the caret」 reads the page, exactly as the reader does.
/// Insert's bar and 延伸's underscore are still the terminal's and paint
/// nothing, so this answers `None` for them.
fn painted_caret(buffer: &ratatui::buffer::Buffer, config: &Config) -> Option<Position> {
    // Warning: **Match the ground, not the whole style.** `Cell::set_style` patches
    // — a field the block leaves unset keeps whatever the cell had — so the
    // cell never compares equal to the style it was painted with.
    let block = crate::theme::Palette::of(config).reversed(Style::default());
    (0..buffer.area.height).find_map(|y| {
        (0..buffer.area.width)
            .find(|&x| {
                let cell = &buffer[(x, y)];
                cell.bg == block.bg.expect("the block has a ground") && Some(cell.fg) == block.fg
            })
            .map(|x| Position::new(x, y))
    })
}

/// Render vertically, returning where the terminal's cursor was left — the
/// caret, in Insert mode.
fn render_vertical_caret(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> (ratatui::buffer::Buffer, Option<Position>) {
    // **明暗要先定下來**，同 `render_caret`（見那裏的說明）：`painted_caret`
    // 問調色板，而調色板在明暗定下來之前問不得。
    crate::theme::settle(config, None);
    editor.set_layout(WritingLayout::Vertical);
    editor.set_ruby(yumete_core::ruby::Dialects::NONE);
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(editor, config);
    editor.set_zong_length(vertical::zong_length_for(config, h, lines, look));
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut viewport = Seats::default();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), &mut viewport, None))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    // **The block is painted into the page**, so the terminal is never
    // told where it is (on the vertical page as on the horizontal). Ask
    // the buffer first and fall back to the terminal, which is still where
    // a bar and an underscore live.
    let at = painted_caret(&buffer, config).or_else(|| terminal.get_cursor_position().ok());
    (buffer, at)
}

/// Render vertically with ruby layout on.
fn render_vertical_ruby(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    editor.set_ruby(yumete_core::ruby::Dialects::only(
        yumete_core::ruby::Dialect::Html,
    ));
    render_vertical_with(editor, config, no_ime(), w, h)
}

/// As [`render_vertical`], with a live IME session for the panel tests.
fn render_vertical_with(
    editor: &mut Editor,
    config: &Config,
    ime: &ImeSession,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    editor.set_layout(WritingLayout::Vertical);
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(editor, config);
    // From the page's own rectangle, exactly as the event loop does it —
    // otherwise these tests would be asking about a page nobody draws.
    let page = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[0];
    editor.set_zong_length(vertical::zong_length_for(config, page.height, lines, look));
    render_with(editor, config, ime, w, h)
}

/// A vertical-layout config with the decorations off, so tests read the
/// text grid itself.
/// The palette a test's config resolves to.
/// The palette a rendered frame will actually be painted in.
///
/// Warning: **Settles the mood first, exactly as every render helper does.**
/// `Palette::of` reads the global `MOOD`, and `render_with` sets it —
/// `settle(config, None)` with no terminal to ask means **dark**. A test
/// that took its palette *before* its first render would hold the
/// light one and compare it against a dark frame, and the failure reads
/// as「the ground is wrong」rather than「you asked two different
/// questions」— or a check like
/// `the_vertical_page_grounds_nothing_but_a_highlight` silently checks
/// nothing. Same family as `render_with`'s own Warning: , one floor
/// up: the mood is a global, so everybody who reads it has to settle it.
fn ink(config: &Config) -> crate::theme::Palette {
    crate::theme::settle(config, None);
    crate::theme::Palette::of(config)
}

/// **光標那一塊畫出來了嗎**——問底色，不問 `Modifier::REVERSED`。
///
/// 竪排的光標是**自己算出來的顏色**（`Palette::reversed`），不是交給終端的
/// 反顯屬性：一個漢字兩格，而第二格 ratatui 從來不發，顏色終端跟着頭一格走
/// 而屬性不跟，反顯在 Windows Terminal 上那一塊只亮左半格。頁面的底
/// 色是紙，光標那一塊不是，問這個就夠。
fn blocked(buffer: &ratatui::buffer::Buffer, x: u16, y: u16, ink: crate::theme::Palette) -> bool {
    buffer[(x, y)].style().bg == Some(ink.text())
}

fn vertical_config() -> Config {
    let mut config = Config::default();
    config.editor.layout = WritingLayout::Vertical;
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    config
}

/// Type `text` into a fresh editor and return to Normal mode.
///
/// As Markdown, said up front: a scratch is plain text until its writing
/// says otherwise, and these fixtures are Markdown however little of it
/// they hold.
fn editor_with(text: &str) -> Editor {
    let mut editor = Editor::new();
    editor.execute(":syntax markdown").unwrap();
    editor.on_key(Key::Char('i'));
    for c in text.chars() {
        editor.on_key(if c == '\n' { Key::Enter } else { Key::Char(c) });
    }
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('g'));
    editor.on_key(Key::Char('g'));
    editor
}

/// The symbol at a cell, for grid assertions.
fn at(buffer: &ratatui::buffer::Buffer, x: u16, y: u16) -> String {
    buffer[(x, y)].symbol().to_string()
}

/// The status line — **second from the bottom**, because the command row
/// is below it (#302).
fn status_line(buffer: &ratatui::buffer::Buffer) -> String {
    row_text(buffer, buffer.area.height - 2)
}

fn command_line(buffer: &ratatui::buffer::Buffer) -> String {
    row_text(buffer, buffer.area.height - 1)
}

/// A row of a drawn grid with **the detail pane cut off** — what the grid
/// itself says on that line.
///
/// Warning: **cut at the pane's own column, not at the first `│`.** The
/// pane down the right repeats the row's text, and the active cell's two
/// edges are drawn in that same glyph, so `split('│')` would cut the
/// cursor's row in half at its own left edge and read it as an empty row.
///
/// The pane's separator is the one that stands in the **same column on
/// every line**; a cell's edge is on one line only.
fn grid_half(frame: &ratatui::buffer::Buffer, y: u16) -> String {
    let column = (0..frame.area.width)
        .find(|&x| (0..frame.area.height).all(|row| frame[(x, row)].symbol() == "\u{2502}"));
    let row = row_text(frame, y);
    match column {
        Some(at) => row.chars().take(at as usize).collect(),
        None => row,
    }
}

fn row_text(buffer: &ratatui::buffer::Buffer, y: u16) -> String {
    let mut out = String::new();
    let mut x = 0;
    while x < buffer.area.width {
        let symbol = buffer[(x, y)].symbol();
        out.push_str(symbol);
        x += grapheme_width(symbol).max(1) as u16;
    }
    out
}

/// Which **screen column** a row's text holds `needle` at.
///
/// Not `str::find`. [`row_text`] walks the buffer by display width, so its
/// byte offsets and the buffer's columns part company at the first 漢字 on
/// the row — aiming an assertion by one lands it a cell or two to the
/// right of the character it names, which is how `assert_ne!` on a closing
/// pipe came to be inspecting the blank past the end of the row.
fn column_of(text: &str, needle: &str) -> u16 {
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is on the page: {text:?}"));
    // Warning: **`str_width`，不是逐字加**（#422）：`Warning: ` 是兩個 `char`，逐字加算
    // 出來一格而終端給兩格，於是斷言瞄的欄號比它要說的那個字少一格。這是量
    // 「一段有多寬」，而那正是 `str_width` 回答的問題。
    yumete_cjk::str_width(&text[..at]) as u16
}

/// A configuration for reading one bare row: no gutter, no word tint, no
/// measure — only the writing, so a column in the assertions is a column
/// on the page.
fn bare() -> Config {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    config.editor.tint_past = 0;
    config
}

/// One frame of `editor` at `w`×`h`, settled as the loop settles it,
/// with the caret where the frame put it.
fn centred_frame(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
    seats: &mut Seats,
) -> (ratatui::buffer::Buffer, Position) {
    let page = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[editor.live_pane()];
    settle_the_pages(editor, config, page);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
        .unwrap();
    let caret = caret_of(&mut terminal, config);
    (terminal.backend().buffer().clone(), caret)
}

/// The first column of row `y` with a character on it.
fn first_ink(buffer: &ratatui::buffer::Buffer, y: u16) -> Option<u16> {
    (0..buffer.area.width).find(|&x| !buffer[(x, y)].symbol().trim().is_empty())
}

fn left_click(x: u16, y: u16) -> ratatui::crossterm::event::MouseEvent {
    ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: x,
        row: y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    }
}

/// The left button at a cell: pressed, dragged there, or let go.
fn button(kind: &str, x: u16, y: u16) -> ratatui::crossterm::event::MouseEvent {
    use ratatui::crossterm::event::{MouseButton, MouseEventKind};
    let kind = match kind {
        "down" => MouseEventKind::Down(MouseButton::Left),
        "drag" => MouseEventKind::Drag(MouseButton::Left),
        _ => MouseEventKind::Up(MouseButton::Left),
    };
    ratatui::crossterm::event::MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    }
}

/// Two windows side by side over forty-line texts, framed: the same
/// buffer in both or a second buffer in one, the window without the keys
/// scrolled down to line 25 and the live one at the top — so a page
/// pulled along by the other's scroll has somewhere to go.
fn two_windows_framed(
    same_buffer: bool,
    config: &Config,
    (w, h): (u16, u16),
    seats: &mut Seats,
) -> Editor {
    let mut editor = two_windows(same_buffer);
    centred_frame(&mut editor, config, w, h, seats);
    let first = editor.live_window();
    editor.execute(":25").unwrap();
    centred_frame(&mut editor, config, w, h, seats);
    let second = editor
        .windows()
        .leaves()
        .into_iter()
        .find(|&id| id != first)
        .expect("two windows");
    editor.focus_window(second);
    centred_frame(&mut editor, config, w, h, seats);
    centred_frame(&mut editor, config, w, h, seats);
    editor
}

/// Two windows side by side over forty-line texts: the same buffer in
/// both, or a second buffer in the live one.
fn two_windows(same_buffer: bool) -> Editor {
    let text: String = (1..=40).map(|n| format!("line {n:02}\n")).collect();
    let mut editor = editor_with(&text);
    editor.execute(":vsplit").unwrap();
    if !same_buffer {
        editor.execute(":new").unwrap();
        editor.on_key(Key::Char('i'));
        for n in 1..=40 {
            for c in format!("row {n:02}").chars() {
                editor.on_key(Key::Char(c));
            }
            editor.on_key(Key::Enter);
        }
        editor.on_key(Key::Esc);
        editor.on_key(Key::Char('g'));
        editor.on_key(Key::Char('g'));
    }
    editor
}

/// What every window's last frame drew, in the tree's order.
fn spans(seats: &Seats, windows: usize) -> Vec<Option<(usize, usize)>> {
    (0..windows).map(|i| seats[i].drawn_span).collect()
}

/// The wheel, one notch down or up, at a cell.
fn notch(back: bool, x: u16, y: u16) -> ratatui::crossterm::event::MouseEvent {
    let kind = match back {
        true => MouseEventKind::ScrollUp,
        false => MouseEventKind::ScrollDown,
    };
    ratatui::crossterm::event::MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    }
}

// ---- 改動條（#55/#298）------------------------------------------------

/// 把一份 `git diff -U0` 的輸出直接安進編輯器，不去問 git。
fn with_diff(editor: &mut Editor, diff: &str) {
    let lines = editor.current_buffer().line_count();
    editor.set_diff_gutter(true);
    editor.set_vcs(yumete_core::vcs::Changes::from_diff(diff, lines));
}

/// 改動條那一格在第幾欄：整條號碼帶的**末一格**，貼着正文。
fn bar_column(editor: &Editor, config: &Config) -> u16 {
    let gutter = gutter_width(
        editor.current_buffer().line_count(),
        config.editor.line_numbers,
        editor.has_a_problem_lane(),
    );
    gutter as u16 - 1
}

// ---- 語言服務器那一格（#53/#54）---------------------------------------

/// **邊欄那一圈框的一格，四樣寫法都算。** 下面幾條測試問的是「牆在第幾欄」
/// ——那件事與焦點無關，而畫法跟着焦點走（[`super::sidebar_shell`]）：沒焦點
/// 是細線 `│` 與四個角，有焦點是**雙線**（`║ ═ ╔╗╚╝`）。
///
/// 金底的空格也認：有焦點的一圈也可以是整圈刷成金底的空白格。
fn is_rule(b: &ratatui::buffer::Buffer, x: u16, y: u16) -> bool {
    let cell = &b[(x, y)];
    matches!(
        cell.symbol(),
        "│" | "┃" | "╭" | "╮" | "╰" | "╯" | "║" | "╔" | "╗" | "╚" | "╝" | BORDER_GRIP
    ) || (cell.symbol() == " " && cell.style().bg == Some(ink(&Config::default()).gold()))
}

/// 診斷那一格在第幾欄：**最左**，號碼前面——helix 的次序
/// （`GutterConfig::default`）。
///
/// Warning: **這是期望值，不是算出來的。** 寫成一支兩個參數都不看的
/// `fn(&Editor, &Config)`，`assert_eq!(cell, 0, "診斷在最左")` 就成了
/// `assert_eq!(0, 0)`。真正驗「在最左」的是下面拿它去索引畫面那幾句。
const PROBLEM_COLUMN: u16 = 0;

/// 開一個真的有路徑的檔——診斷是按**路徑**存的（服務器說的是一個檔），
/// 而 `editor_with` 造出來的是一本無名的草稿。
fn editor_on_disk(name: &str, text: &str) -> (Editor, std::path::PathBuf) {
    // 每一次呼叫一個子目録：測試是並行跑的，好幾條都叫 `a.rs`，放在同一處的話，
    // 一條剛寫進去，另一條開到的可能是別人那一份。
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir()
        .join(format!("yumete-problem-{}", std::process::id()))
        .join(call.to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    let mut editor = Editor::new();
    editor.open_file(&path).unwrap();
    // **回緩衝區說的那個名字，不是我們拼的那個**。`Buffer::open`
    // 解析軟鏈接，而 `$TMPDIR` 在 macOS 上就是一條；拿我們拼的那個去
    // `set_problems`，診斷存在一個鍵上而畫的時候問的是另一個。
    let path = editor.current_buffer().path().unwrap().to_path_buf();
    (editor, path)
}

fn said(line: usize, severity: yumete_core::problem::Severity) -> yumete_core::problem::Problem {
    yumete_core::problem::Problem {
        line,
        utf16_column: 0,
        severity,
        message: "說不通".into(),
        source: Some("rust-analyzer".into()),
        code: None,
    }
}

/// The cells of row `y` from `x`, as text, and the ink of the first cell
/// of `word` in it.
fn word_ink(buffer: &ratatui::buffer::Buffer, word: &str) -> Option<ratatui::style::Color> {
    let area = buffer.area;
    for y in 0..area.height {
        let row: Vec<&str> = (0..area.width).map(|x| buffer[(x, y)].symbol()).collect();
        let line: String = row.concat();
        if let Some(at) = line.find(word) {
            let x = line[..at].chars().count() as u16;
            return buffer[(x, y)].fg.into();
        }
    }
    None
}

/// [`rested_on`] under `config`.
fn rested_on_with(
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    (w, h): (u16, u16),
    at: (u16, u16),
) -> (bool, String) {
    use ratatui::{backend::TestBackend, Terminal};
    ink(config);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut seats = Seats::default();
    let t = std::time::Instant::now();
    seats
        .hover
        .configure(true, std::time::Duration::from_millis(500));
    seats.hover.moved(Some(at), t);
    seats.hover.tick(t + std::time::Duration::from_millis(500));
    terminal
        .draw(|frame| draw(frame, editor, config, ime, &mut seats, None))
        .unwrap();
    (
        seats.hover.on_screen(),
        buffer_to_text(terminal.backend().buffer()),
    )
}

/// A vertical frame, the 縱 length and the page settled first and the
/// span drawn told after, as the loop does around a frame.
fn vertical_frame(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
    seats: &mut Seats,
) -> ratatui::buffer::Buffer {
    crate::theme::settle(config, None);
    editor.set_layout(WritingLayout::Vertical);
    editor.set_ruby(yumete_core::ruby::Dialects::NONE);
    let page = page_areas(editor, config, Rect::new(0, 0, w, h), 0).panes[editor.live_pane()];
    let lines = editor.current_buffer().line_count();
    let look = vertical::Look::of(editor, config);
    editor.set_zong_length(vertical::zong_length_for(config, page.height, lines, look));
    editor.set_page(
        page.height as usize,
        vertical::Metrics::new(config, page.height, lines, look).capacity(page.width),
    );
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
        .unwrap();
    if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
        editor.set_page_span(a, b);
    }
    terminal.backend().buffer().clone()
}

/// The rows of a horizontal page as text, the gutter included.
fn page_rows(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| row_text(buffer, y).trim_end().to_string())
        .collect()
}

/// Where `symbol` is drawn, first row first.
fn cell_of(buffer: &ratatui::buffer::Buffer, symbol: &str) -> (u16, u16) {
    (0..buffer.area.height)
        .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
        .find(|&(x, y)| buffer[(x, y)].symbol() == symbol)
        .unwrap_or_else(|| panic!("{symbol:?} is not on the screen"))
}

/// The whole page as the reader sees it, wide glyphs counted once.
fn page_text(buffer: &ratatui::buffer::Buffer) -> String {
    (0..buffer.area.height)
        .map(|y| row_text(buffer, y))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Concatenate all cell symbols of a rendered buffer (for content checks).
fn buffer_text(buffer: &ratatui::buffer::Buffer) -> String {
    let mut s = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            s.push_str(buffer[(x, y)].symbol());
        }
    }
    s
}

/// How long a book takes to open, and to draw. A measurement, not an
/// assertion — run it with
/// `cargo test -p yumete-tui --release opening_a_book -- --ignored --nocapture`.
/// `$TMPDIR`，照編輯器的說法拼——`Buffer::open` 解析軟鏈接。
fn tmp() -> std::path::PathBuf {
    let dir = std::env::temp_dir();
    std::fs::canonicalize(&dir).unwrap_or(dir)
}

/// Render horizontally with the readings laid out.
fn render_with_ruby(
    editor: &mut Editor,
    config: &Config,
    w: u16,
    h: u16,
) -> ratatui::buffer::Buffer {
    editor.set_ruby(yumete_core::ruby::Dialects::only(
        yumete_core::ruby::Dialect::Html,
    ));
    // Warning: **光標在哪一組裏，哪一組就露出源碼**（同 `**粗**` 的規
    // 矩）。這一族測的是**排版**——注音落在哪一格、哪一行買下上面那一行——
    // 而光標默認停在第 0 個字上，一篇以 `<ruby>` 開頭的稿子於是永遠在畫源
    // 碼。把它挪到第一個不在任何一組裏的字上，測的纔是要測的東西。
    let rope = editor.current_buffer().rope();
    let groups: Vec<(usize, usize)> = (0..rope.len_lines())
        .flat_map(|line| {
            let head = rope.line_to_char(line);
            editor
                .readings_on_line(line)
                .into_iter()
                .map(move |g| (head + g.start, head + g.end))
        })
        .collect();
    let inside = move |at: usize| groups.iter().any(|&(a, b)| at >= a && at < b);
    if inside(editor.cursor()) {
        // 行尾——Warning: 一步一步 `l` 走不行：從第一組走出來，正好踏進第二組。
        editor.on_key(yumete_core::input::Key::Char('g'));
        editor.on_key(yumete_core::input::Key::Char('l'));
    }
    assert!(
        !inside(editor.cursor()),
        "這一族測的是排版，光標得站在所有注音組外面"
    );
    render_wrapped(editor, config, w, h)
}

/// A reader that knows 了 two ways, and 為 one.
struct Both;

impl yumete_cjk::Reader for Both {
    fn read(&self, word: &str) -> Option<Vec<String>> {
        match word {
            // 為了 is a word, and its 了 is 輕聲 — neither 平 nor 仄.
            "為了" => Some(vec!["wèi".into(), "le".into()]),
            "為" => Some(vec!["wèi".into()]),
            "了" => Some(vec!["liǎo".into()]),
            "他" => Some(vec!["tā".into()]),
            _ => None,
        }
    }

    fn available(&self) -> bool {
        true
    }
}

/// **A jump lands in the middle; a step nudges.**
///
/// Which it was is the editor's answer, not the page's: a hit two rows
/// below the bottom edge and one two rows above it are the same act, and
/// keying the decision on「did the page have to scroll」put one of them on
/// the fourth row from the top and the other in the middle.
/// Render repeatedly **keeping the page's own scroll**, the way the event
/// loop does: a fresh `Seats` starts at the top of the document and
/// re-derives the scroll from nothing, which is not what a second keystroke
/// sees.
fn caret_over_time(
    editor: &Editor,
    config: &Config,
    viewport: &mut Seats,
    w: u16,
    h: u16,
) -> Option<Position> {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), viewport, None))
        .unwrap();
    Some(caret_of(&mut terminal, config))
}

/// The leftmost cell a name is drawn from, in rows `0..rows` — a list
/// stands left of its preview and the tree left of the page.
fn leftmost(buf: &ratatui::buffer::Buffer, name: &str, rows: u16) -> (u16, u16) {
    let width = buf.area.width;
    (0..rows)
        .filter_map(|y| {
            let row: String = (0..width)
                .map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol()))
                .collect();
            row.find(name)
                .map(|at| (row[..at].chars().count() as u16, y))
        })
        .min()
        .unwrap_or_else(|| panic!("{name} not drawn"))
}

/// The symbols of cells `from..to` on row `y`, joined.
fn cells(buf: &ratatui::buffer::Buffer, from: u16, to: u16, y: u16) -> String {
    (from..to)
        .map(|x| buf.cell((x, y)).map_or("", |c| c.symbol()))
        .collect()
}

fn icon_fixture(tag: &str) -> std::path::PathBuf {
    let dir = tmp().join(format!("yumete-icons-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("drafts")).unwrap();
    for name in ["draft.md", "notes.typ", "main.rs", "plain"] {
        std::fs::write(dir.join(name), "x\n").unwrap();
    }
    dir
}

/// One frame of `editor` at 100 by 24, with what the front end keeps
/// between frames in `seats`.
fn frame_kept(editor: &Editor, config: &Config, seats: &mut Seats) -> ratatui::buffer::Buffer {
    crate::theme::settle(config, None);
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    terminal
        .draw(|frame| draw(frame, editor, config, no_ime(), seats, None))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The folder browser open on a scratch folder holding `name`, with
/// the highlight on it.
fn browsing(tag: &str, name: &str, text: &str) -> (std::path::PathBuf, Editor) {
    let dir = icon_fixture(tag);
    std::fs::write(dir.join(name), text).unwrap();
    let mut editor = Editor::new();
    editor.set_root(&dir);
    editor.on_key(Key::Char(' '));
    editor.on_key(Key::Char('e'));
    for c in name.chars().take_while(|c| *c != '.') {
        editor.on_key(Key::Char(c));
    }
    (dir, editor)
}

fn key(code: KeyCode, kind: KeyEventKind) -> KeyEvent {
    KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind)
}

// ---- Soft wrap (Feature #77) ------------------------------------------

/// A config for the wrap tests: no gutter, no overlay, so the rows read as
/// the text grid itself.
fn wrap_config() -> Config {
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    config.editor.show_segmentation = false;
    config
}

mod candidate_panel;
mod carets_and_glyphs;
mod diff_and_history;
mod frames_and_costs;
mod ghost_text;
mod gutter_and_marks;
mod heading_path;
mod horizontal_page;
mod hover_and_floats;
mod input_method;
mod menus_and_hud;
mod pickers_and_search;
mod pointer_and_wheel;
mod ruby_and_meter;
mod scrollbars;
mod settings_panel;
mod shell_and_browser;
mod status_and_tabs;
mod tables_and_grids;
mod themes_and_markup;
mod vertical_page;
mod views_and_scrolling;
mod window_layout;
