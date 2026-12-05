//! `yumete-tui` — the terminal user interface for yumete.
//!
//! This is the `Renderer` layer: it translates terminal key events into
//! `yumete-core`'s backend-agnostic [`Key`]s and draws the editor. All editing
//! logic lives in `yumete-core`; this crate decides what the screen shows and
//! what a key or a click on it means.
//!
//! `lib.rs` holds the drawing of the page and the status line (Feature #19)
//! and what reads the drawing back: where a click landed, the IME's candidate
//! panel and its commands, and the off-screen frames the tests and `--shot`
//! take. Around it, each module owns one concern: `event_loop.rs` the loop
//! [`run`] drives, `terminal.rs` the terminal itself (the reader thread, the
//! mouse, hang-ups, the window title), `shell.rs` the programs a line runs,
//! `browser.rs` the browser preview, `shot.rs` the screenshot, `clipboard.rs`
//! the system clipboard and `segmenter.rs` the word list. The drawing's parts
//! have files of their own too: `gutter.rs` the line-number gutter (Feature
//! #20), `put.rs` and `fit.rs` writing text into cells and fitting it to a
//! width, `markup.rs` the styles, `tabs.rs`, `sidebar.rs`, `search.rs`,
//! `dictionary.rs`, `picker.rs`, `menu.rs`, `hud.rs`, `question.rs` and
//! `note.rs`; the pages and panels have theirs.
//!
//! The terminal stack is `ratatui` (the maintained `tui-rs` fork) over its
//! bundled `crossterm` backend, so no ANSI escapes are hand-written here.

pub mod chrome;
mod completion;
mod scrollbar;
mod hover;
mod key_menu;
pub mod panel;
pub mod table;
pub mod spinner;
pub mod theme;
pub mod vertical;
pub mod ambiguous;
pub mod backend;
pub mod graphics;
pub mod maths;
pub mod page_window;
pub mod md_window;
pub mod preview_theme;
pub mod tex;
pub mod server;
pub mod shot_html;
pub mod settings;
pub mod settings_page;
pub mod genda_page;
pub mod words_page;
pub mod system_ime;
pub mod terminal_window;
pub mod typed_ahead;
mod event_loop;
mod clipboard;
mod shot;
mod terminal;
mod shell;
mod browser;
mod segmenter;
mod gutter;
mod put;
mod fit;
mod markup;
mod tabs;
mod sidebar;
mod search;
mod dictionary;
mod picker;
mod menu;
mod hud;
mod question;
mod note;
mod status;
mod command_line;
mod language;
mod candidates;
mod ime_commands;
mod ime_keys;
mod layout;
mod mouse;
mod horizontal;
mod offscreen;
// Only the Windows reader calls into it; the rest of it is tested everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod console_shift;
#[cfg(test)]
mod tests;

use std::io::{self, stdout, Write as _};

use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture,
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags,
    ModifierKeyCode, MouseButton, MouseEventKind, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::supports_keyboard_enhancement;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use yumete_config::{Config, LineNumbers};
use yumete_cjk::{Segmenter, WordMark};
use yumete_core::command::Engagement;
use yumete_core::editor::Hud;
use yumete_core::sidebar::{Info, Panel, Side, View};
use yumete_core::wrap::{self, Anchor as WrapAnchor};
use yumete_core::zong::{Anchor, Layout as WritingLayout};
use yumete_core::{diag, say, Editor, Key, KeyOutcome, Mode, ShotJob, TextStore};
use yumete_ime::{
    Candidate, CommitStrategy, DataFault, DataProblem, FuncKey, ImeSession, InlinePreedit,
    ModifierTap, PanelDisplay, Scheme,
};

pub use event_loop::run;
pub use clipboard::CLIPBOARD_READERS;
use clipboard::{clipboard_unreadable, read_clipboard};
use shot::{photograph_the_screen, shot_runs_a_program};
pub use terminal::{hung_up, restore_terminal, terminal_width};
use terminal::{
    drain_the_flick, hold_the_mouse, name_the_window, pause_the_reader, resume_the_reader,
    spawn_reader, take_an_escape, take_what_arrived, Arrival, FRAME_CEILING, FRAME_FLOOR,
    FRAME_SLACK, MOUSE_HELD,
};
use shell::{
    failed_run, hand_over, hand_over_program, run_capturing, run_for_language, shell_command,
    shellexpand, suspend_to_the_shell,
};
#[cfg(test)]
use shell::{without_escapes, Ran};
use browser::{adopt_an_orphan, follow_in_the_browser, forget_the_server, show, Job, MdPage};
#[cfg(test)]
use browser::server_addresses;
pub use segmenter::{choose_words, Deferred};
use segmenter::{install_detected, Unlatch, DETECT_AGAIN};
pub use theme::set_theme;
use gutter::{
    diff_cell, diff_mark, gutter_in, gutter_text, gutter_width, numbers, problem_cell, tail_row,
    GUTTER_AIR, PROBLEM_GUTTER,
};
#[cfg(test)]
use gutter::{cut_glyph, CHANGE_BAR};
use put::{
    box_in, drawable, markdown_runs, marked_rows, put_fit, put_inked, put_marked_text, put_styled,
    put_text, read_rows, run_styles, ReadRow,
};
pub use fit::{elide, elide_head};
use fit::{
    cut_to_width, fold_to_width, room_for_wide_glyphs, scrolled, window_on,
    with_room_for_wide_glyphs, wrap_to,
};
use markup::{
    block_style, comment_tag_styles, copy_rule, input_ink_style, list_mark, markup_style,
    markup_style_at, markup_style_in, table_row_depth, tree_colours, BlankMarks,
};
use tabs::{draw_tabs, icon_cell, tab_at, tabs_show_everything, Iconed};
#[cfg(test)]
use tabs::tab_spans;
use sidebar::{
    count_on_the_floor, drag_the_border, draw_sidebar, draw_sidebar_blocks,
    is_double_click, sidebar_block_at, sidebar_border_at, sidebar_columns, sidebar_row_at,
    sidebar_shell, BLOCK,
};
#[cfg(test)]
use sidebar::{columns_for, snap_width, BORDER_GRIP, DOUBLE_CLICK, LEAST_PANEL};
use search::draw_search;
#[cfg(test)]
use search::fit_around;
use dictionary::{answer_the_dictionary, draw_dictionary};
use picker::{draw_filter_line, draw_picker, picker_box, picker_depth, picker_height, stand_back};
#[cfg(test)]
use picker::{PICKER_PREVIEW_MIN_WIDTH, PREVIEW_READS_ON};
use menu::{draw_command_menu, draw_lookfor_menu, draw_search_hint};
#[cfg(test)]
use menu::MENU_COLUMNS;
use hud::{draw_hud, hud_line};
use key_menu::{draw_which_key, half_pressed};
use question::{draw_query, draw_replacing};
use note::draw_note;
use status::{
    draw_other_status, draw_status, fit_said, standing_in_words, status_bar_style,
    status_bar_style_in,
};
#[cfg(test)]
use status::{char_info, position_of, position_short, server_cell, shorten_name, ServerCell};
use command_line::{draw_command, prompt_preedit, prompt_view, tag_room, value_line_tag};
use language::{
    answers_the_language, composes_here, is_language_key, language_key, language_tag,
    normalize_shift, route_a_shift_tap, standing_language_tag, Borrow, ShiftResult, ShiftTap,
};
#[cfg(test)]
use language::{answer_a_shift_tap, AtTheDoor};
pub use candidates::{fit_the_page, want_page_size};
use candidates::{
    candidate_shape, draw_candidate_panel, draw_candidate_row, draw_panel_rows, inline_text,
    page_for_window, settle_inline_candidate, under_the_caret, Floating, PANEL_ROOM, PanelRow,
};
#[cfg(test)]
use candidates::{candidate_rows, shortcut_lines};
pub use ime_commands::{
    annotation_label, charset_label, charset_sort_label, lane_label, lanes_said, settings_request,
    single_char_label,
};
use ime_commands::{
    annotate, annotation_said, loading_the_table, switch_scheme, tell_the_menus, where_report,
};
#[cfg(test)]
use ime_commands::{
    charset_method, charset_sort_method, commit_method, commit_name, data_faults, engage,
    inline_preedit_method, lanes_method, panel_method, single_char_method, source_said,
};
pub use ime_keys::offline_ime_key;
use ime_keys::{end_the_composition, ime_handle, is_actionable, map_key, moves_the_caret};
#[cfg(test)]
use ime_keys::{candidate_step, terminal_key, CandidateStep};
use hover::{ask_the_text, hear_for_the_hover, worth_a_pass, HOVER_WANTED};
use layout::{
    drawn_areas, layout_of, page_areas, peeked_width, redraw_everything, window_at, Areas, Repaint,
};
use mouse::{
    left_button, mouse_held_off, text_hit, the_caret_reads_back, wheel_scroll, Pointer,
};
#[cfg(test)]
use mouse::{cell_on, held_bar, text_at};
use horizontal::{
    draw_diff, draw_horizontal, horizontal_pages, left_margin, rows_on_screen, settle_the_pages,
    PastThePage,
};
#[cfg(test)]
use horizontal::{centred_margin, PAGE_GAP};
use layout::settle_the_wrap;
pub use offscreen::{
    frame_to_text, frame_to_text_with, room_for_the_page, set_build, Form, Offscreen, Pages,
};
#[cfg(test)]
pub use offscreen::frame_to_html;
use offscreen::{buffer_to_html, buffer_to_text, measure_for_the_keys};


thread_local! {
    /// **A picture of the page alone has no caret** ([`Form::Ansi`]): it
    /// is a preview of the file, and a block at 1:1 would sit on every one.
    static NO_CARET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}



/// How far the page is scrolled, in the unit each layout scrolls by.
///
/// Both are kept across a `:layout` switch so flipping back and forth does not
/// lose the reader's place; each is clamped to the buffer when it is used.
#[derive(Default)]
struct Viewport {
    /// The paragraph and wrapped piece the top visible row sits at, in
    /// horizontal layout. An anchor rather than a row number: see
    /// [`yumete_core::wrap`].
    top: WrapAnchor,
    /// How many columns of writing are off the **left** edge, in horizontal
    /// layout. Zero whenever the rows fit, which with soft wrap on is always;
    /// with `:view-wrap` (off) a paragraph is one row of any length, and without this
    /// the page could only ever show its first screenful (Feature #221).
    left: usize,
    /// **The sideways offset of each page after the first**, as last drawn:
    /// a page the caret is on slides to it, and a click on
    /// that page must read the cells the way they were drawn. Index `k - 1`
    /// for page `k`.
    page_left: Vec<usize>,
    /// The paragraph and piece the rightmost visible 縱 sits at, in vertical
    /// layout. An anchor rather than a 縱 number: see `vertical::draw`.
    zong: Anchor,
    /// **How many 縱 the vertical page held**, as last drawn: the window its
    /// scrollbar's thumb is measured against, and a drag of it.
    held: usize,
    /// Where the grid is scrolled to, when the file is read as one.
    table: table::Viewport,
    /// **上一幀真畫了哪一段**（字符下標），`gw` 的落腳點從這裏來（#406）。
    ///
    /// 只有畫的那一支知道——`page_top` 是一個行號，而軟折行之下一屏放得下幾個
    /// 邏輯行要問 measure，那個 measure 是在 `draw_horizontal` 裏搭的。同
    /// `set_page_top`：到核心那裏的是上一幀的答案，而按 `gw` 的那一刻上一幀就是
    /// 眼前這一幀。
    drawn_span: Option<(usize, usize)>,
    /// Which column of a side-by-side diff `top` is in, so that the keys
    /// crossing to the other column keep the page where it was.
    diff_side: Option<yumete_core::align::Side>,
}

/// Where each work area is scrolled to (Feature #176).
///
/// Two, in **screen order**, so that switching panes moves the keys and not
/// the pages: the half you were reading stays where it is on the screen.
#[derive(Default)]
struct Seats {
    /// One per window, in the tree's order (`Windows::leaves`); a window
    /// past the end gets a fresh one on first use.
    panes: Vec<Viewport>,
    /// Which window each of [`Self::panes`] belongs to, so a split or a
    /// close that shifts the order moves the scroll with its window
    /// ([`Seats::follow`]) rather than handing it to a neighbour.
    owners: Vec<yumete_core::window::WindowId>,
    /// What an index not drawn yet reads, so a lookup never panics.
    spare: Viewport,
    /// **兩扇邊欄各自捲到了第幾行**（左、右），跨幀記着。
    ///
    /// Warning: **不記就只能從選中那一行倒推**，而倒推不出來：「往上走到頂了纔翻頁」
    /// 是一件跟歷史有關的事。`selected - 可見行數 + 1` 會把選中那一行**釘在最
    /// 底下**——往上按 `k`，亮條一動不動，整張單子在它上面滑，滑到頭了亮條纔開始走。
    ///
    /// 一側只畫一扇面板，所以一格就夠；換了面板這個數是舊的，而它每一幀都先
    /// 夾一次、再讓選中那一行拉回來（[`window_start`]），下一幀就對了。
    listed: [usize; 2],
    /// **Each buffer's rows, estimated for its scrollbar**, kept from frame
    /// to frame and built again only when the text or its width changes.
    rows: scrollbar::Estimates,
    /// **The `:` and `::` menus as the last frame drew them**: a press or a
    /// wheel on one is the menu's, and the menu takes no mouse, so it goes
    /// no further — the text drawn under it is not what was pointed at.
    menus: Vec<Rect>,
    /// **The open picker as the last frame drew it**, and the colours of
    /// its preview once that has been paged.
    picker: PickerSeat,
    /// **The hover panel's timing** (`crate::hover`): about the pointer
    /// and the screen, so the front end's, beside the scroll.
    hover: crate::hover::Hover,
    /// **When a half-pressed sequence's key menu is drawn**
    /// (`crate::key_menu`, `[editor] key_menu_delay`).
    key_menu: crate::key_menu::KeyMenu,
}

/// **What the front end keeps of an open picker between frames.**
///
/// Its two panes, for the wheel: over the list it moves the highlight, over
/// the preview it moves the preview, and anywhere else it does nothing.
/// And the colours of a preview that has been paged: the whole text is
/// parsed once when it is first paged, and every frame after takes its rows'
/// colours from that parse until another text stands in the pane.
#[derive(Default)]
struct PickerSeat {
    /// The pane of names, with its query row, and the preview pane; `None`
    /// for a pane not drawn, and both `None` with no picker open.
    list: Option<Rect>,
    preview: Option<Rect>,
    /// The parse kept, by what tells its text and the theme from any other.
    inks: Option<PreviewInks>,
    /// How many whole texts have been parsed, for the tests that say a
    /// frame parses nothing again.
    parses: usize,
}

/// The colours of a paged preview's whole text, a row of spans a line.
struct PreviewInks {
    stamp: u64,
    coloured: Option<Vec<Vec<yumete_core::markdown::Span>>>,
    marked: Option<Vec<(Vec<yumete_core::markdown::Span>, Style)>>,
}

/// **一張捲動的單子，這一幀從第幾行畫起。**
///
/// 規矩只有兩條：
///
/// * 選中的那一行**在窗口上方之外**——把窗口往上挪到剛好含住它。
/// * 選中的那一行**在窗口下方之外**——往下挪到剛好含住它。
///
/// 剩下的時候窗口一動不動，所以亮條在窗口裏自己走，走到邊上纔帶着窗口走：
/// 往上按 `k` 是先往上走到頂，再往上翻。
fn window_start(stored: usize, selected: usize, room: usize, rows: usize) -> usize {
    if room == 0 {
        return 0;
    }
    let most = rows.saturating_sub(room);
    let mut first = stored.min(most);
    if selected < first {
        first = selected;
    }
    if selected >= first + room {
        first = selected + 1 - room;
    }
    first.min(most)
}

impl Seats {
    /// Put the scroll positions in this frame's order of windows: each
    /// window keeps its own, a new one starts fresh.
    fn follow(&mut self, leaves: &[yumete_core::window::WindowId]) {
        if self.owners == leaves {
            return;
        }
        let mut old: Vec<(yumete_core::window::WindowId, Viewport)> =
            self.owners.iter().copied().zip(std::mem::take(&mut self.panes)).collect();
        self.panes = leaves
            .iter()
            .map(|id| match old.iter().position(|(owner, _)| owner == id) {
                Some(at) => old.swap_remove(at).1,
                None => Viewport::default(),
            })
            .collect();
        self.owners = leaves.to_vec();
    }
}

impl std::ops::Index<usize> for Seats {
    type Output = Viewport;
    fn index(&self, which: usize) -> &Viewport {
        self.panes.get(which).unwrap_or(&self.spare)
    }
}

impl std::ops::IndexMut<usize> for Seats {
    fn index_mut(&mut self, which: usize) -> &mut Viewport {
        if self.panes.len() <= which {
            self.panes.resize_with(which + 1, Viewport::default);
        }
        &mut self.panes[which]
    }
}

/// Which way a window's scrollbar lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BarLies {
    /// Down the window's rightmost column, taken off the writing.
    Down,
    /// Along a vertical page's foot row, the spare one below a full 縱
    /// ([`vertical::Bar`]).
    Along,
}

/// **Whether a window keeps a scrollbar, and which way it lies**
/// (`:view-scrollbar`, on by default): every window of text, the switch on
/// and the window big enough. Across the page the rightmost column, kept
/// while the window keeps two columns of text, and reserved whether or not
/// the file fits, so the text never folds again when it grows past a page:
/// while it fits the column is a margin. On a 竪排 page, which scrolls
/// sideways, the foot row, kept while the page has a row below a 縱 to
/// spare.
///
/// Not a preview, which draws its bar on its own frame and keeps its picture
/// the size it was made for; not a grid, which scrolls by its own rows and
/// columns.
fn keeps_a_bar(editor: &Editor, leaf: Option<yumete_core::window::WindowId>, pane: Rect) -> Option<BarLies> {
    if !editor.scrollbar() || pane.width < 3 {
        return None;
    }
    if leaf.is_some_and(|id| editor.is_page_window(id)) {
        return None;
    }
    let _viewing = leaf.and_then(|id| editor.pane_of(id)).map(|p| editor.view_pane(p));
    if editor.grid_has_the_pane() {
        return None;
    }
    match editor.layout() {
        WritingLayout::Horizontal => Some(BarLies::Down),
        WritingLayout::Vertical => (pane.height >= 4).then_some(BarLies::Along),
    }
}

/// **The scrollbar of a horizontal pane**: its track, the thumb where the
/// keyed page stands, and the marks — read off what was drawn in `which`.
#[allow(clippy::too_many_arguments)]
fn draw_the_scrollbar(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    viewport: &mut Seats,
    which: usize,
    live: usize,
    caret: (u16, u16),
    bar: Rect,
    chain: usize,
    peek: Option<&yumete_core::editor::Pane>,
) {
    let ink = crate::theme::Palette::of(config);
    let ink = match peek {
        None => ink,
        Some(_) => ink.reading(editor.focus()),
    };
    let len = editor.current_buffer().rope().len_chars();
    // Whether the file fits, and whether the page has reached
    // its end, are read off what was drawn — exactly; how long
    // the thumb is and where, off the estimated rows.
    let (a, b) = viewport[which].drawn_span.unwrap_or((0, len));
    let top = viewport[which].top;
    // The marks are placed in the same rows, and only on a
    // bar with a thumb: while the file fits there is
    // nowhere else for a line to be.
    let placed = (a > 0 || b < len).then(|| {
        let folds = editor.closed_folds();
        let rows = viewport.rows.rows(editor);
        let (thumb, total) = scrollbar::place(rows, &folds, top, bar.height as usize, chain, b >= len);
        let marks = thumb.map(|_| scrollbar::marks(editor, rows, &folds, total, bar.height as usize));
        // **A mark under the pointer says what its cell holds**
        // (`crate::hover`); an unmarked cell says nothing.
        if let Some(marks) = &marks {
            crate::hover::offer(bar, false, |(_, y)| {
                let cell = y.saturating_sub(bar.y) as usize;
                marks.get(cell).copied().flatten()?;
                let covered = scrollbar::covered(editor, rows, &folds, total, bar.height as usize, cell);
                crate::hover::scrollbar_words(&covered)
            });
        }
        (thumb, marks)
    });
    let (thumb, marks) = placed.unwrap_or((None, None));
    paint_the_track(frame.buffer_mut(), bar, ink.scrollbar_track());
    tint_the_thumb(frame.buffer_mut(), bar, thumb, ink.scrollbar());
    if let Some(marks) = marks {
        let caret = (which == live).then_some(caret);
        scrollbar::paint_marks(frame.buffer_mut(), bar, &marks, ink, caret);
    }
}

/// **Paint a scrollbar's track** into the column `bar`: every cell of it
/// takes `tint` as its ground, under whatever the column already holds, so
/// a `␊` drawn there stays on top. Painted whether or not there is a thumb:
/// the column is the bar's while the file fits too, and a groove of its own
/// says so where a column of paper would read as a stray margin. The thumb
/// and the marks go on top of it.
pub(crate) fn paint_the_track(buf: &mut ratatui::buffer::Buffer, bar: Rect, tint: Color) {
    for y in bar.y..bar.y + bar.height {
        for x in bar.x..bar.x + bar.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_bg(tint);
            }
        }
    }
}

/// **Paint a scrollbar's thumb** into the column `bar`: `thumb` as
/// [`span_thumb`] answers it, as a ground of `tint` under whatever the column
/// already holds, so a `␊` drawn there stays on top of it. The cells
/// outside the thumb keep the ground they have, the track where the bar
/// has one ([`paint_the_track`]).
pub(crate) fn tint_the_thumb(buf: &mut ratatui::buffer::Buffer, bar: Rect, thumb: Option<(usize, usize)>, tint: Color) {
    let Some((at, cells)) = thumb else { return };
    for y in (at..at + cells).map(|n| bar.y + n as u16).take_while(|&y| y < bar.y + bar.height) {
        for x in bar.x..bar.x + bar.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_bg(tint);
            }
        }
    }
}

/// **The thumb of a scrollbar `h` cells long over `len` units, `[a, b)` in
/// view**, as `(first cell, cells)`; `None` when everything is in view. As
/// long as the view is of the whole, at least a cell; placed so the thumb
/// touches the top only at the start and the bottom only at the end —
/// helix's completion menu does the same, and so does every bar here.
///
/// For a list or a page whose span in view is known exactly. A window over
/// a document knows its rows only by estimate and asks
/// [`scrollbar::window_thumb`], which rounds the length, never fills the
/// bar, and is told when the end is reached.
pub(crate) fn span_thumb(h: usize, (a, b): (usize, usize), len: usize) -> Option<(usize, usize)> {
    let b = b.min(len);
    if h == 0 || len == 0 || (a == 0 && b >= len) {
        return None;
    }
    let seen = b.saturating_sub(a);
    let cells = (h * seen).div_ceil(len).clamp(1, h);
    let hidden = len - seen;
    let at = match hidden {
        0 => 0,
        _ => (a.min(hidden) * (h - cells) + hidden / 2) / hidden,
    };
    Some((at, cells))
}

fn draw<'a>(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    viewport: &mut Seats,
    // 那扇設置面板（或跟打頁）開着的話，它蓋在正文上（底下兩行留着）。
    pages: impl Into<Pages<'a>>,
) {
    let pages: Pages = pages.into();
    // A side-by-side diff measures each line's rows afresh each frame.
    editor.diff_new_frame();
    let settings = pages.settings;
    let genda = pages.genda.filter(|g| g.open());
    let words = pages.words.filter(|w| w.open());
    viewport.follow(&editor.windows().leaves());
    let area = frame.area();
    // **Where a hover panel is wanted**, for each place drawn below to offer
    // what it would say there (`crate::hover`). Not over a page that takes
    // the mouse itself.
    let pointed = viewport.hover.showing().filter(|_| settings.is_none() && genda.is_none() && words.is_none());
    // **Whether a half-pressed sequence's key menu is up this frame**
    // (`crate::key_menu`): asked once, for the menu and for the command
    // row, which names the group while the menu is held back.
    let now = std::time::Instant::now();
    viewport.key_menu.follow(half_pressed(editor), now);
    let menu_up = viewport.key_menu.wanted(now, config.editor.key_menu_delay);
    let word = viewport.hover.word_said().map(|(word, said)| (word.clone(), said.clone()));
    crate::hover::begin(pointed, viewport.hover.servers.clone(), word);
    // **Two rows for a table's columns, and only once its own head has gone**
    // (#379). Asked before the page is divided, because the answer is how tall
    // the page is, and answered from last frame's scroll together with this
    // frame's cursor — see `table_head_is_off_the_page`.
    let top = viewport[editor.live_pane()].top.line;
    // Warning: **不給格子模式留這兩行。** 那條頂欄是給**散文裏的 `|`
    // 表**用的：正文照常滾，表頭滾沒了就在頁頂補一條。格子模式（`.csv` 整檔進
    // 來那一種）自己就凍着表頭與標尺，補的那兩行沒有人畫，會成了兩行空白，捲過
    // 一行時整個表頭連同標尺往下掉兩行。
    let head_rows = 2
        * u16::from(!editor.grid_has_the_pane() && editor.table_head_is_off_the_page(top));
    let areas = page_areas(editor, config, area, head_rows);
    let Areas {
        panels: slots,
        panes,
        bars,
        dividers,
        tabs: tab_area,
        blocks,
        head: head_area,
        text: text_area,
        status: status_area,
        lines: status_lines,
        floor,
        command: command_area,
    } = areas.clone();
    // Where a `:` or `/` is typed. Its own row when there is one; the status
    // line of the window with the keys when the window is too short for two,
    // because a prompt with nowhere to be drawn is a prompt nobody can answer.
    let prompt_area = match command_area.height {
        0 => status_area,
        _ => command_area,
    };
    let mut panel_caret: Option<Position> = None;
    for side in Side::BOTH {
        let rect = slots[side as usize];
        if rect.width == 0 || rect.height == 0 {
            continue;
        }
        // Warning: **一個邊欄一個面板**，沒有臨時層。信息那一格裏
        // 擺哪一種是**問出來的**（`info_now`），這裏什麽都不用記——#426。
        //
        // 記錄那一種自己畫（它是一張表的一行，兩欄對齊），別的四種走
        // `draw_sidebar`。
        match editor.info_in_this_sidebar(side) {
            Some(Info::Record) => table::draw_detail(frame, editor, config, side, rect),
            // A panel with a box in it has a caret, and the candidate panel
            // has to stand under **that** one — see `draw_search`.
            _ => {
                let scrolled = &mut viewport.listed[usize::from(side == Side::Right)];
                if let Some(at) = draw_sidebar(frame, editor, config, side, rect, scrolled) {
                    panel_caret = Some(at);
                }
            }
        }
    }
    if tab_area.height > 0 {
        draw_tabs(frame, editor, config, tab_area);
        draw_sidebar_blocks(frame, editor, config, blocks);
    }

    // The text body is the one part that differs between the layouts; both
    // report back the cell the cursor landed on, which the status line and the
    // candidate panel are positioned from.
    // One work area, or two. The live one is drawn from the editor's own
    // cursor; the other from the place it was left at, with its hit marked —
    // it has no cursor at all, which is what keeps this feature from being
    // multi-cursor by the back door.
    let live = editor.live_pane();
    let leaves = editor.windows().leaves();
    let mut cursor = (text_area.x, text_area.y);
    for (which, rect) in panes.iter().enumerate() {
        if rect.width == 0 || rect.height == 0 {
            continue;
        }
        // **A window showing a preview draws the page, not text.**
        if let Some(&id) = leaves.get(which).filter(|&&id| editor.is_page_window(id)) {
            let kind = editor.preview_in(id).and_then(|p| editor.preview_kind_of(p));
            // **Its status line says which preview has the keys**, as any
            // window's does: `PRV` and a ground on the one with them. No
            // frame round the picture, only a blank cell of margin all round,
            // where the arrows pointing at the caret's paragraph stand.
            let framed = rect.width > 2 && rect.height > 2;
            let inside = match framed {
                true => {
                    let ink = crate::theme::Palette::of(config);
                    frame.render_widget(Paragraph::new("").style(ink.page()), *rect);
                    Rect::new(rect.x + 1, rect.y + 1, rect.width - 2, rect.height - 2)
                }
                false => *rect,
            };
            match kind {
                Some(yumete_core::buffer::PreviewKind::Markdown) => crate::md_window::draw(frame, editor, config, inside, id, framed),
                _ => crate::page_window::draw(frame, editor, config, inside, id),
            }
            if which == live {
                cursor = (rect.x, rect.y);
            }
            continue;
        }
        let seat = &mut viewport[which];
        let peek = (which != live)
            .then(|| leaves.get(which).and_then(|&id| editor.pane_of(id)))
            .flatten();
        // A peeked window folds to its own width less its gutter —
        // windows beside each other do not wrap at the live one's width.
        let folded = peek.map(|pane| peeked_width(editor, config, pane, rect.width));
        // **Everything below reads the file the caption names** (#281). The
        // whole dispatch is inside the scope, not only the drawing: which
        // layout a half is drawn in, and whether a grid has it, are questions
        // about *that* half's document and place.
        let _viewing = peek.map(|pane| editor.view_pane_wrapped(pane, folded.unwrap_or(rect.width as usize)));
        let at = match editor.layout() {
            // A grid is not prose and is not drawn as prose: no wrapping, no
            // markup, one row per line, columns that line up.
            // A `|` table lives inside a page of prose and is drawn by whatever
            // draws that page — the paragraph above it must not vanish because
            // the cursor landed in a cell.
            _ if editor.grid_has_the_pane() => {
                table::draw(frame, editor, config, *rect, &mut seat.table, peek)
            }
            WritingLayout::Horizontal if editor.diff_in_view() => {
                let bar = bars.get(which).copied().filter(|b| b.width > 0);
                let caret = draw_diff(frame, editor, config, *rect, seat, peek, bar);
                if let Some(bar) = bar {
                    draw_the_scrollbar(frame, editor, config, viewport, which, live, caret, bar, 1, peek);
                }
                caret
            }
            WritingLayout::Horizontal => {
                // **Pages side by side, the text running on**
                // (`:view-pages-horizontal`): the first page scrolls for the
                // whole chain, each next one starts where the last one ended.
                let strips = horizontal_pages(editor, config, *rect);
                let chain = strips.len();
                let bar = bars.get(which).copied().filter(|b| b.width > 0);
                // The air between pages is page too.
                {
                    let ink = crate::theme::Palette::of(config);
                    let ink = match peek {
                        None => ink,
                        Some(_) => ink.reading(editor.focus()),
                    };
                    for pair in strips.windows(2) {
                        let from = pair[0].x + pair[0].width;
                        let gap = Rect::new(from, rect.y, pair[1].x - from, rect.height);
                        frame.render_widget(Paragraph::new("").style(ink.page()), gap);
                    }
                    // …and the scrollbar's column, blank until the page and
                    // its thumb are drawn into it.
                    if let Some(bar) = bar {
                        frame.render_widget(Paragraph::new("").style(ink.page()), bar);
                    }
                    // …and so is the margin a centred page leaves on its
                    // left, in the tint the right one has past the measure.
                    let margin = left_margin(*rect, &strips);
                    if margin.width > 0 {
                        let tint = ink.page().bg(ink.at(yumete_config::rung::BAND));
                        frame.render_widget(Paragraph::new("").style(tint), margin);
                    }
                }
                // The table's head bar stands over the first page, so it moves
                // with it; the cells it leaves are margin.
                let head = (which == editor.live_pane()).then(|| {
                    let margin = left_margin(*rect, &strips).width.min(head_area.width);
                    if margin > 0 && head_area.height > 0 {
                        let ink = crate::theme::Palette::of(config);
                        let tint = ink.page().bg(ink.at(yumete_config::rung::BAND));
                        let cells = Rect { width: margin, ..head_area };
                        frame.render_widget(Paragraph::new("").style(tint), cells);
                    }
                    Rect { x: head_area.x + margin, width: head_area.width - margin, ..head_area }
                });
                let mut caret = (rect.x, rect.y);
                let mut next: Option<WrapAnchor> = None;
                for (k, strip) in strips.iter().enumerate() {
                    // The cell right of a page is the gap before the next one,
                    // or the scrollbar's column after the last.
                    let spill = match (k + 1 < strips.len(), bar.is_some()) {
                        (true, _) => PastThePage::Gap,
                        (false, true) => PastThePage::Bar,
                        (false, false) => PastThePage::Nothing,
                    };
                    let (at, after) = match k {
                        0 => draw_horizontal(
                            frame,
                            editor,
                            config,
                            *strip,
                            &mut seat.top,
                            &mut seat.left,
                            &mut seat.drawn_span,
                            peek,
                            // Only the pane the keys are in gets the bar, and only in
                            // the layout that reserved it.
                            head,
                            chain,
                            true,
                            spill,
                        ),
                        _ => match next {
                            Some(mut from) => {
                                let mut left = 0;
                                let drawn = draw_horizontal(
                                    frame,
                                    editor,
                                    config,
                                    *strip,
                                    &mut from,
                                    &mut left,
                                    &mut seat.drawn_span,
                                    peek,
                                    None,
                                    chain,
                                    false,
                                    spill,
                                );
                                seat.page_left.resize(k, 0);
                                seat.page_left[k - 1] = left;
                                drawn
                            }
                            // Past the end of the text: blank paper.
                            None => {
                                let ink = crate::theme::Palette::of(config);
                                let ink = match peek {
                                    None => ink,
                                    Some(_) => ink.reading(editor.focus()),
                                };
                                frame.render_widget(Paragraph::new("").style(ink.page()), *strip);
                                (None, None)
                            }
                        },
                    };
                    if let Some(at) = at {
                        caret = at;
                    }
                    next = after;
                }
                if let Some(bar) = bar {
                    draw_the_scrollbar(frame, editor, config, viewport, which, live, caret, bar, chain, peek);
                }
                caret
            }
            WritingLayout::Vertical => {
                let bar = bars.get(which).copied().filter(|b| b.width > 0 && b.height > 0);
                let _ = &mut viewport[which];
                let Seats { panes: seats, rows, .. } = &mut *viewport;
                let seat = &mut seats[which];
                let bar = bar.map(|rect| vertical::Bar { rect, rows, held: &mut seat.held });
                vertical::draw(frame, editor, config, *rect, &mut seat.zong, &mut seat.drawn_span, peek, bar)
            }
        };
        if which == live {
            cursor = at;
        }
    }
    for rule in &dividers {
        draw_divider(frame, config, *rule);
    }
    let (cursor_x, cursor_y) = cursor;

    // **Where every panel put itself**, gathered as it is drawn. `:view-hud full`
    // covers writing on purpose and so cannot tell 「有字」 from 「有面板」 by
    // reading the buffer back the way `:view-hud basic` does; a panel it covered
    // would be a panel with a hole in it.
    let mut panels: Vec<Rect> = Vec::new();

    // **One status line per window.** The window with the keys gets the
    // whole readout; the others say only which file they show. With the keys
    // in a sidebar no window has them, so every window draws the quiet kind —
    // unless there is no command row, when the sidebar's keys are listed on
    // the line of the window the keys go back to.
    let command_row = command_area.height == 1;
    let keys_in_a_window = !editor.sidebar_focused() || !command_row;
    for (which, line) in status_lines.iter().enumerate() {
        if line.width == 0 || line.height == 0 {
            continue;
        }
        match (which == live && keys_in_a_window, leaves.get(which)) {
            (true, _) | (false, None) => draw_status(frame, editor, config, ime, *line, tab_area, command_row),
            (false, Some(&id)) => draw_other_status(frame, editor, config, id, *line),
        }
    }
    // **Zen has no status line, but a mode other than Normal still says
    // itself**, at the right end of the command row: typing into the page in
    // Normal by mistake, or the reverse, is what the word is there to stop.
    let draw_command_row = |frame: &mut Frame, editor: &Editor| {
        if !command_row {
            return;
        }
        draw_command(frame, editor, config, ime, command_area, crate::theme::Palette::of(config).page(), menu_up);
        if editor.zen() {
            if let Some(word) = editor.mode_label().filter(|w| w != "NOR") {
                let wide = yumete_cjk::str_width(&word) as u16;
                let x = (command_area.x + command_area.width).saturating_sub(wide + 1).max(command_area.x);
                frame.buffer_mut().set_string(x, command_area.y, &word, crate::theme::Palette::of(config).page());
            }
        }
    };
    draw_command_row(frame, editor);
    // What the command row said of a picker's preview, which is drawn
    // after it: whether the paging keys have a page to turn.
    let pages_said = editor.picker_preview_pages();
    // The floating panels stack upward from the floor: the bottom row of the
    // windows, where their status lines are, so a menu never covers a
    // position readout or the command row a `:` is typed in.
    let footer = Rect::new(area.x, floor, area.width, 1);
    let command_menu = draw_command_menu(frame, editor, config, ime, area, footer);
    panels.extend(command_menu);
    panels.extend(draw_search_hint(frame, editor, config, area, footer));
    let lookfor_menu = draw_lookfor_menu(frame, editor, config, area, footer);
    panels.extend(lookfor_menu);
    viewport.menus = command_menu.into_iter().chain(lookfor_menu).collect();
    // Where the picker put its caret, so the candidate panel can stand under
    // the query instead of over the page the list is already covering.
    //
    // Warning: **選擇器也不許蓋頁腳**——和候選框那一條是同一個（#387）。窗口高 14 的
    // 時候它的下邊框會壓在狀態行上，畫出來是 `NOR╰────────╯ Latin`。這一行寫死
    // 在頁腳之上，往後改成什麼形狀都不會壓過去。
    let room = Rect { height: floor.saturating_sub(area.y).max(1), ..area };
    // **選擇器一開，它底下的一切都往後退一步**——正文、邊欄，連每一扇窗的狀態行
    // 一起：狀態行說的是它那扇窗，而此刻鍵不在任何一扇窗裏。只有命令行不退，
    // 選擇器的鍵寫在那一行上。
    if editor.picker().is_some() {
        let upto = match command_row {
            true => command_area.y,
            false => area.y + area.height,
        };
        let behind = Rect { height: upto.saturating_sub(area.y), ..area };
        stand_back(frame, crate::theme::Palette::of(config), behind);
    }
    viewport.picker.list = None;
    viewport.picker.preview = None;
    // A parse is of the text in an open picker's pane: with the picker
    // gone it is of nothing.
    if editor.picker().is_none() {
        viewport.picker.inks = None;
    }
    let prompt_ground = match command_area.height {
        0 => status_bar_style(config),
        _ => crate::theme::Palette::of(config).page(),
    };
    let picker = draw_picker(
        frame,
        editor,
        config,
        ime,
        room,
        &mut viewport.picker,
        (Rect { height: 1, ..prompt_area }, prompt_ground),
    );
    // **The command row names a picker's paging keys from the preview this
    // frame drew**: it is drawn before the picker and reads nothing itself,
    // so when the preview has just shown otherwise the row is drawn again.
    if editor.picker_preview_pages() != pages_said {
        draw_command_row(frame, editor);
    }
    let picker_caret = picker.map(|(caret, _)| caret);
    panels.extend(picker.and_then(|(_, list)| list));
    // One panel for every half-pressed sequence, `空格` included.
    // **The page's rectangle, not the frame's**: a menu drawn from the frame
    // covers the sidebar, which is a list the reader may be in the middle of
    // using.
    // Warning: **One float at a time, and this is the order**:
    //
    //   a `:` menu  >  the picker  >  a half-pressed sequence  >  a note
    //
    // Each of them wants the same corner, and each of them means 「the reader
    // is doing *this* right now」 — so the one they are furthest into wins and
    // the others are not drawn at all: typing a command makes a 百科 entry go
    // away. Four unconditional calls, later ones painting over earlier ones,
    // would let the note win over the which-key.
    // **要讓開的是那個詞，不是光標那一格。** 一個漢字就佔兩格，
    // 而百科那一扇講的那個詞條常常好幾個字——核心按分詞量出「光標之前幾格、從光標
    // 起算幾格」，橫排往左右攤，竪排往上下攤（見 `chrome::Spot`）。
    let spot = crate::chrome::Spot {
        at: (cursor_x, cursor_y),
        keep: editor.word_cells_here(),
    };
    let taken = !panels.is_empty() || picker_caret.is_some();
    // **A hover panel**, over the caret's floats while it is up: the
    // pointer is where the reader is looking. What it says was offered by
    // the place under the pointer as that place was drawn, above.
    let hover_panel = match taken {
        true => None,
        false => crate::hover::draw(frame, config, area),
    };
    viewport.hover.drawn(hover_panel.is_some());
    panels.extend(hover_panel);
    let taken = taken || hover_panel.is_some();
    let keys_panel = match taken || !menu_up {
        true => None,
        false => draw_which_key(frame, editor, config, text_area, footer.y, spot),
    };
    viewport.key_menu.drawn(keys_panel.is_some());
    // The footnote, the comment, or the 百科 entry the cursor is standing on
    // (#294, #287) — the quietest of the four, and the first to give way.
    //
    // Warning: **It gives way to the *sequence*, not to the panel that drew.**
    // `panel::draw` answers `None` both for 「there was nothing to show」 and
    // for 「it did not fit」, and on a small terminal the key table does not
    // fit — so asking the panel would let a half-pressed `空格` drop its menu
    // **and put a 百科 entry there instead**. What the reader is in the middle
    // of is the question, and `pending_menu` is the one that answers it.
    panel::take_room();
    let note_panel = match taken || editor.pending_menu().is_some() {
        true => None,
        false => draw_note(frame, editor, config, text_area, footer.y, spot, ime.is_composing()),
    };
    // How far the float on screen can scroll; nothing drawn, nothing to page.
    editor.note_float_room(match note_panel {
        Some(_) => panel::take_room(),
        None => Some(0),
    });
    panels.extend(keys_panel);
    panels.extend(note_panel);
    // 面板關着就不畫——要看的東西在正文裏，或者在光標下那一格浮窗裏。除非根本沒
    // 有正文可寫：見 `page_can_hold_a_candidate`。
    // A picker always gets the panel: its list is drawn over the page, so
    // there is no sentence left down there to put a bare candidate into.
    //
    // Asked here rather than at the panel's own call further down, because
    // `:view-hud full` wants the same cell — 「候選面板和釘住的 HUD 都要
    // (cursor_x, cursor_y+1)」 — and the candidate panel is the one that wins.
    // Warning: `panel_caret.is_some()` too: the inline preview writes into the
    // *manuscript's* cells, and the characters being typed are in a box in a
    // panel. Previewing them on the page would put them where they are not.
    let shape = candidate_shape(editor, ime);
    // **A value typed in its cell, in the settings panel**: the editor
    // behind the panel is in Normal, and the box stands under the cell.
    // …and the typing trainer's pad, held in Insert behind its page.
    let typing_in_a_cell = settings.and_then(|p| p.cell.as_ref()).is_some_and(|c| c.bar)
        || genda.is_some_and(|g| g.typing());
    let cell_caret: std::cell::Cell<Option<Position>> = std::cell::Cell::new(None);
    let panel = shape == PanelDisplay::Box
        || picker_caret.is_some()
        || panel_caret.is_some()
        || typing_in_a_cell;
    let composing_here = (composes_here(editor) || typing_in_a_cell) && ime.available() && ime.is_composing();
    let candidate_panel = panel && composing_here;
    // …and the same string beside the caret, where the eyes are.
    draw_hud(
        frame,
        editor,
        config,
        text_area,
        spot,
        &panels,
        candidate_panel,
    );

    // In vertical layout the cursor is a block drawn into the page: a hardware
    // cursor is one cell wide and would sit lopsided inside a two-cell 縱.
    if editor.picker().is_some() {
        // `draw_picker` put the caret in its query, which is the prompt while a
        // picker is open.
    } else if let Some(at) = panel_caret {
        // **A box inside a panel is where the keys are, so it is where the
        // cursor goes**: typing in 高級搜索 puts the cursor in the sidebar's
        // box, not also one on the page that the system IME's candidates follow.
        //
        // Warning: **這一格是給系統輸入法的，不是給眼睛的。** 我們自己的候選面板
        // 站對了位置（下面那個 `panel_caret` 分支），可 macOS 的輸入法看的是
        // 終端的硬件光標——它停在正文第一行的話，候選框畫在正文上，而 preedit
        // 的拼音串也被終端畫進了正文的格子裏。
        //
        // `panel_caret` 只在 `Mode::Field` 有值，`prompt_label()` 只在命令行與
        // 搜索行有值，兩者互斥，所以次序無關。
        frame.set_cursor_position(at);
    } else if let Some((prefix, skip)) = prompt_view(editor, ime, prompt_area.width) {
        // Measured in cells, not characters: a Chinese search pattern is twice
        // as wide as it is long — and up to the **caret**, not to the end of
        // the line, since the prompt can be edited in the middle.
        // The prefix is measured too, because `::` is two cells wide (#224)
        // and a hard-coded 1 would put the caret inside the second colon — and
        // a search says `搜索:` (#505), which is five.
        let before: String = editor.prompt_before_caret().chars().skip(skip).collect();
        let col = yumete_cjk::str_width(&prefix)
            + yumete_cjk::str_width(&before)
            + yumete_cjk::str_width(&prompt_preedit(editor, ime));
        frame.set_cursor_position(Position::new(prompt_area.x + col as u16, prompt_area.y));
    } else if editor.mode() == Mode::Field {
        // **鍵在框裏，而框裏沒有光標可放**——`空格 /` 開出來那一下整條是選中的，
        // `box_in` 於是不交位置回來（選中本身就是「這一整條在這裏」的說法）。
        // 這一支不許掉到下面去，把硬件光標放進**正文**：一根光標在稿子上閃，
        // 而打的字進的是搜索框。
        //
        // Warning: **而那一格正是 macOS 系統輸入法跟着走的那一個**（見上面
        // `panel_caret` 那一段）：候選框會畫到稿子上，preedit 的拼音串也一樣。
        // 這裏是上面那一支的另外半格。
        //
        // 什麼都不做，於是這一幀沒人設光標，ratatui 自己把它藏起來——同設置頁
        // 那一支。
    } else if settings.is_some() || words.is_some() {
        // **設置頁蓋住了正文，所以正文的光標不算數**：「設置」左側不許有光標。
        // 這一支什麼都不做，於是這一幀沒人設光標，
        // ratatui 就把它藏起來（`Terminal::draw` 裏 `None => hide_cursor()`）。
        // 打字的時候由下面那一段設回來。
    } else if editor.page_window_has_the_keys() {
        // **A page window holds no text, so it has no caret**:
        // nobody sets the cursor, and ratatui hides it.
    } else if editor.caret_is_the_cell() {
        // **The whole cell is the unit, so the cell is the mark.**
        // At a grid's top layer there is no character to stand on: `hjkl` walk
        // cells, `y` takes a cell, and what the reader needs to see is which
        // cell — which the grid widget draws as two 金 edges in the seams
        // beside it (#407), costing the cell no width and the selection no
        // colour.
        //
        // Nothing to do, so this frame nobody sets the cursor and ratatui
        // hides it — the same way the settings page and a panel field above
        // already hide it. Typing puts it back: [`Layer::caret`] is asked the
        // mode, and `i` at this layer leaves the layer alone.
    } else if NO_CARET.get() {
        // A preview of the page: nothing set, so no caret.
    } else if editor.layout() == WritingLayout::Horizontal || editor.mode() == Mode::Insert {
        the_caret_reads_back(editor, config, area, viewport, (cursor_x, cursor_y), Some(head_rows));
        // **A block is painted into the page; a bar is the terminal's.**
        //
        // Both pages paint their own block, consistent with each other, its
        // colour and size under control. The reason it is worth doing on its
        // own: a cursor the terminal draws leaves no mark in the buffer, so
        // every offscreen picture this repo reviews by would be a picture
        // with no cursor in it.
        //
        // The bar and the underscore stay the terminal's. They are one cell by
        // nature, nothing about them is wrong, and the terminal blinks and
        // shapes them the way the reader set it up to.
        let vertical = editor.layout() == WritingLayout::Vertical;
        // **竪排插入態的光標只是輸入法的錨**：那條橫線由
        // `vertical.rs` 自己畫在插入邊界上，而終端光標擺在**文字會出現的那一個
        // 字**上並藏起來，不然系統輸入法的 inline preedit 會蓋錯字。
        crate::backend::keep_the_cursor_hidden(vertical && editor.mode() == Mode::Insert);
        let shape = caret_shape(editor.mode(), vertical, editor.is_extending());
        match matches!(shape, SetCursorStyle::SteadyBlock) {
            true => paint_the_caret_block(
                frame,
                editor,
                config,
                (cursor_x, cursor_y),
                areas.with_bar(editor.live_pane()),
            ),
            false => {
                // **While `v` is on, a bare primary cursor keeps its block**:
                // after `v` `jjjj` `s2` the first `2` has a block as the four
                // others do, not only the underline. Helix
                // paints the primary's cell in select mode too, darker than
                // the others, and puts the terminal's underline over it; a
                // grown selection is painted by its own ground already.
                if editor.is_extending() && editor.mode() == Mode::Normal && !editor.has_selection() {
                    paint_the_caret_block(
                        frame,
                        editor,
                        config,
                        (cursor_x, cursor_y),
                        areas.with_bar(editor.live_pane()),
                    );
                }
                frame.set_cursor_position(Position::new(cursor_x, cursor_y))
            }
        }
    }

    // Warning: **drawn after the settings page while it is open**, or the
    // page covers the box and the strips and no candidate shows while a value
    // is typed in the panel. One body for both places, every display style
    // in it.
    let candidates = |frame: &mut Frame, over_the_page: bool| {
        if candidate_panel {
            // The panel follows the page, not the prompt: a `/` search in a
            // vertically set document still picks its candidates out of a vertical
            // list, and one panel wearing a different skin from the other reads as a
            // different program.
            let (at_x, at_y) = match editor.prompt() {
                _ if cell_caret.get().is_some() => {
                    let at = cell_caret.get().expect("just checked");
                    (at.x, at.y)
                }
                _ if picker_caret.is_some() => {
                    let at = picker_caret.expect("just checked");
                    (at.x, at.y)
                }
                // A box inside a panel — the search panel's query or replace row.
                // It is not `prompt()` (that is the command line) and not a picker,
                // so without this the panel stood over the manuscript instead of
                // under the characters being typed.
                _ if panel_caret.is_some() => {
                    let at = panel_caret.expect("just checked");
                    (at.x, at.y)
                }
                Some((_, text)) => {
                    let (label, skip) = prompt_view(editor, ime, prompt_area.width).unwrap_or_default();
                    let shown: String = text.chars().skip(skip).collect();
                    let col = yumete_cjk::str_width(&label)
                        + yumete_cjk::str_width(&shown)
                        + yumete_cjk::str_width(&prompt_preedit(editor, ime));
                    (prompt_area.x + col as u16, prompt_area.y)
                }
                None => (cursor_x, cursor_y),
            };
            // **The panel may cover the writing; it may not cover the footer.**
            // `area` here is the whole window, so on a tall terminal the panel
            // never reached the bottom and nobody noticed — but at twelve rows a
            // full page of nine candidates ran straight over the last row, and the
            // mode, the file name and the position came out as
            // `--╰──────────╯[中a 靈b明f] ch1.md   Ln 1, Col 1` (#387). Stopping at
            // the status line keeps the command row below it clear too, which it
            // has to be: the caret the panel belongs to is standing in it.
            let room = Rect {
                height: floor.saturating_sub(area.y).max(1),
                ..area
            };
            // **編碼那一列畫不畫**：這一幀沒有把它寫進正文，纔輪到面板寫。
            // 問的是這一幀真寫了沒有，不是設置說什麼——命令行開着的
            // 時候正文寫不下，那時編碼要回到面板上來。
            let show_code = inline_text(editor, ime).is_empty();
            match editor.layout() {
                WritingLayout::Horizontal => {
                    draw_candidate_panel(frame, ime, config, room, at_x, at_y, show_code)
                }
                WritingLayout::Vertical => {
                    vertical::draw_candidate_panel(frame, ime, config, room, at_x, at_y, show_code)
                }
            }
        } else if composing_here {
            // **The box is not up, so the candidates are a strip**,
            // in one of the two places the setting names.
            let show_code = inline_text(editor, ime).is_empty();
            let pane = areas.panes[editor.live_pane()];
            match shape {
                // `bottom`: the command row. One row, left to right in both
                // writing layouts — the 竪排 box runs right to left because it is
                // set the way the page is, and a single line at the foot is
                // chrome, which reads the way the status line and the `:` prompt
                // read.
                //
                // `prompt_area` rather than `command_area`: with `[editor]
                // command_line = false`, or a window too short for two rows, the
                // status line is where everything that row would have carried
                // goes, and the candidates are one of those things.
                PanelDisplay::Bottom => {
                    draw_candidate_row(frame, ime, config, prompt_area, show_code)
                }
                // `inline`: the same strip, moved up against the caret — 「the
                // candidate list will be closer to the cursor」 — at the cost of
                // the line it covers. 竪排 is 「just vertical」: the 縱 to the left
                // of the one being written, which is where 竪排's next line is.
                // Over the settings page the caret is the command row's, so the
                // strip goes on the row just above it.
                PanelDisplay::Inline if over_the_page => {
                    let at = match prompt_area.y > area.y {
                        true => Rect { y: prompt_area.y - 1, height: 1, ..prompt_area },
                        false => prompt_area,
                    };
                    draw_candidate_row(frame, ime, config, at, show_code)
                }
                PanelDisplay::Inline => match editor.layout() {
                    WritingLayout::Vertical => vertical::draw_candidate_strip(
                        frame, ime, config, pane, cursor_x, cursor_y, show_code,
                    ),
                    WritingLayout::Horizontal => draw_candidate_row(
                        frame,
                        ime,
                        config,
                        under_the_caret(pane, cursor_y),
                        show_code,
                    ),
                },
                // The box took the other branch.
                PanelDisplay::Box => {}
            }
        }
    };
    if settings.is_none() && genda.is_none() && words.is_none() {
        candidates(frame, false);
    }
    // **按「那裏寫的什麼」跳的候選面板**（`go`/`gu`，§5.73）。
    //
    // Warning: **借輸入法那一扇的框，可不經過輸入法**——`draw_panel_rows` 只吃一串
    // 字符串，快捷符號表早就借着它了（「a different panel wearing the same
    // frame」）。所以這一扇不必解挂系統輸入法，同 `mi`/`ma` 那一條。
    //
    // 核心答畫哪幾行（`Editor::seek_rows`），這裏只管擺。
    let seek_rows = editor.seek_rows();
    if !seek_rows.is_empty() {
        let room = Rect {
            height: floor.saturating_sub(area.y).max(1),
            ..area
        };
        let mut rows = seek_rows.into_iter();
        let head = rows.next();
        let rows = rows.map(PanelRow::from).collect();
        let what = Floating { head, rows, lit: None, keep_off_the_caret: false };
        draw_panel_rows(frame, config, room, cursor_x, cursor_y, what);
    }
    // **設置面板鋪滿整個窗口**：設置界面是獨佔的全屏，蓋掉下方的狀態欄和命令欄。
    //
    // Warning: **狀態行在這一頁上是一句假話**：它報的是 `development.md 行 262`——一個
    // 此刻沒人在看的緩衝區。蓋掉。
    //
    // Warning: **命令行不是「又一條狀態行」，它就是這一頁的頁腳**：命令行不說話的時候
    // 顯示快捷鍵提示，說話的時候顯示命令——所以這一頁的鍵位行落在那一行上不是補丁，
    // 是同一條規矩。於是它自己那兩行（說明、鍵位）正好接手狀態行與命令行的位子，
    // 一行不浪費，頁面高度也不會因為冒出一句話就整頁跳。
    if let Some(page) = settings {
        // **Two rows at the foot**: the
        // page's key row stays where it is, and the command row under it
        // carries what is said and the `:` being typed, so a message never
        // covers the keys. With no command row (a window too short for one)
        // the page keeps the whole window.
        let (page_area, foot) = match command_area.height {
            1 if command_area.y > area.y => (Rect { height: command_area.y - area.y, ..area }, Some(command_area)),
            // **No command row, and a line being typed**: below eight rows the
            // prompt keeps its own row, so the value is never typed under the
            // page where nobody can see it, and the page makes do with the
            // rest, down to nothing at all.
            _ if editor.prompt().is_some() && prompt_area.height == 1 && prompt_area.y >= area.y => {
                (Rect { height: prompt_area.y - area.y, ..area }, Some(prompt_area))
            }
            _ => (area, None),
        };
        // Warning: **不在打字就一個字都別設**，光標自己會藏起來。系統輸入法的候選框
        // 跟着硬件光標跑，所以光標別留在正文裏——可停在窗口左上角的話，那一格正好在
        // 「設置」左邊，看着像頁面上多了一根豎槓。**藏起來纔是那個理由要的東西**；
        // 上面那一支負責讓正文不去設它。
        if let Some(at) = settings_page::draw(frame, page, config, page_area) {
            // A vertical page in Insert keeps the terminal's cursor hidden
            // (its caret is drawn into the page); the panel's bar is shown.
            crate::backend::keep_the_cursor_hidden(false);
            frame.set_cursor_position(at);
            cell_caret.set(Some(at));
        }
        // **No command row, and something said**: with `command_line = false`
        // the status line it would fall to is under the page, so it is said
        // on the page's own bottom row, over its keys, until it goes.
        let foot = match foot {
            None if !editor.status().is_empty() && page_area.height > 2 => {
                Some(Rect { y: page_area.y + page_area.height - 1, height: 1, ..page_area })
            }
            foot => foot,
        };
        // **On the panel's ground, not the page's**: the bottom row is part
        // of the panel.
        let ink = crate::theme::Palette::of(config);
        let ground = ink.ground(yumete_config::rung::CHROME).fg(ink.text());
        if let Some(foot) = foot {
            let talking = editor.prompt().is_some() || !editor.status().is_empty();
            match talking {
                true => draw_command(frame, editor, config, ime, foot, ground, menu_up),
                // Silent, the row is blank: the editor's own key hints are
                // about the document, which is not what the keys are on.
                false => {
                    for x in foot.x..foot.x + foot.width {
                        if let Some(cell) = frame.buffer_mut().cell_mut((x, foot.y)) {
                            cell.set_symbol(" ").set_style(ground);
                        }
                    }
                }
            }
        }
        candidates(frame, true);
    }
    // **The typing trainer covers the window as the settings page does**,
    // the command row kept for what is said and for a `:` typed over it.
    if let Some(seat) = genda {
        let page_area = match command_area.height {
            1 if command_area.y > area.y => Rect { height: command_area.y - area.y, ..area },
            _ => area,
        };
        if let Some(at) = genda_page::draw(frame, seat, config, page_area) {
            crate::backend::keep_the_cursor_hidden(false);
            frame.set_cursor_position(at);
            cell_caret.set(Some(at));
        }
        let ink = crate::theme::Palette::of(config);
        let ground = ink.ground(yumete_config::rung::CHROME).fg(ink.text());
        // Silent, the row is blank: the editor's own hints are about the
        // document, which is not what the keys are on.
        if command_area.height == 1 {
            match editor.prompt().is_some() || !editor.status().is_empty() {
                true => draw_command(frame, editor, config, ime, command_area, ground, menu_up),
                false => {
                    for x in command_area.x..command_area.x + command_area.width {
                        if let Some(cell) = frame.buffer_mut().cell_mut((x, command_area.y)) {
                            cell.set_symbol(" ").set_style(ground);
                        }
                    }
                }
            }
        }
        // The page takes every `:` command, so the `:` menu is the
        // editor's own, standing on the same floor as over the text.
        draw_command_menu(frame, editor, config, ime, area, footer);
        candidates(frame, true);
    }
    // **What yumete learned covers the window too**, the command row kept for
    // what is said and for a `:` typed over it.
    if let Some(seat) = words {
        let page_area = match command_area.height {
            1 if command_area.y > area.y => Rect { height: command_area.y - area.y, ..area },
            _ => area,
        };
        words_page::draw(frame, seat, ime, config, page_area);
        let ink = crate::theme::Palette::of(config);
        let ground = ink.ground(yumete_config::rung::CHROME).fg(ink.text());
        if command_area.height == 1 {
            match editor.prompt().is_some() || !editor.status().is_empty() {
                true => draw_command(frame, editor, config, ime, command_area, ground, menu_up),
                false => {
                    for x in command_area.x..command_area.x + command_area.width {
                        if let Some(cell) = frame.buffer_mut().cell_mut((x, command_area.y)) {
                            cell.set_symbol(" ").set_style(ground);
                        }
                    }
                }
            }
        }
        draw_command_menu(frame, editor, config, ime, area, footer);
        // The `/` search composes on the command row: its candidates stand there.
        candidates(frame, true);
    }
    // Last, and over everything: the editor is stopped behind it (#295).
    draw_query(frame, editor, config, area);
    draw_replacing(frame, editor, config, area);
    // …and last of all, the sweep: whatever any of the above put on the page,
    // no cell of it is a character the terminal obeys.
    settle_control_characters(frame.buffer_mut());
}

/// Blank every cell holding a character the terminal would **act on** (#375).
///
/// **The one place nobody can forget.** [`drawable`] is the first line and it
/// works — where the drawing goes through [`put_text`]. About thirty spans do
/// not: block titles carry a file's name, the tab bar carries it again, the
/// HUD carries what has just been typed, and the status line carries the
/// character under the cursor, which on a 碼表 is a TAB (#375, #377). The
/// rule this enforces: a tab renders unstably, so apart from the text area
/// there must be no tab anywhere on the screen.
///
/// Every drawing path ends in a cell, so the cells are where the rule can be
/// kept once instead of thirty times. A control character measures nought to
/// every width this editor asks, so the layout was computed as though it were
/// not there — and a terminal handed one does something instead: TAB jumps to
/// the next stop, CR returns to the margin, BS steps back, ESC begins a
/// sequence. Blanking it is therefore not a loss of anything: the cell was
/// already spoken for, and now it holds what the measure said it held.
///
/// A space rather than nothing, because the cell exists either way and an
/// empty symbol is a hole the row behind shows through.
fn settle_control_characters(buf: &mut ratatui::buffer::Buffer) {
    let area = buf.area;
    for y in area.y..area.y.saturating_add(area.height) {
        for x in area.x..area.x.saturating_add(area.width) {
            let Some(cell) = buf.cell_mut((x, y)) else {
                continue;
            };
            // One byte is the whole test: every control character is ASCII or
            // a C1 that cannot begin a UTF-8 sequence, so anything with a
            // first byte at or above `0x20` is clean and pays nothing.
            if cell.symbol().bytes().any(|b| b < 0x20 || b == 0x7f) {
                cell.set_symbol(" ");
            }
        }
    }
}

/// The rule between two windows side by side: a `│` down the whole height,
/// the status-line row included, so the two lines read as two.
///
/// No caption: every window names its own file on its own status line.
fn draw_divider(frame: &mut Frame, config: &Config, area: Rect) {
    let ink = crate::theme::Palette::of(config);
    let rule = ink.page().fg(ink.rule());
    let buf = frame.buffer_mut();
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol("│").set_style(rule);
            }
        }
    }
}

/// **The cursor inside one of the search panel's boxes** — #419.
///
/// Two shapes, and which one it is says what pressing a letter would do:
///
/// | | shape | pressing a letter |
/// | --- | --- | --- |
/// | Normal, keys on this box | **the character reversed**, as on the page | a command |
/// | typing | a thin bar, on the sunken ground | that letter, here |
///
/// The reversed character is the same as the page's Normal caret. The block
/// is what makes `h`/`l` mean anything in a box — a bar between two
/// characters is a place to insert, a block is a place you are standing.
///
/// Warning: **The caret may sit one past the last character**, which is the append
/// position and where a box opens. The block is then drawn on the blank cell
/// after the text: it is still a cell of the box, so it still reads as 「here」.
///
/// Returns where the terminal's own cursor should go, which is only while
/// typing — a block drawn by the page does not want a second cursor on it.
#[allow(clippy::too_many_arguments)]
/// **The shape of the terminal's own caret: a bar where you are typing, a
/// block where you are pressing keys.**
///
/// One rule, two shapes. The question it asks is [`Mode::is_prompt`] —
/// 「is this a line of its own to type into」 — which is the same predicate
/// the IME, the language borrow and the composition end already ask (#351),
/// so a seventh prompt added tomorrow is right without anybody remembering
/// this function.
///
/// Six places take text typed into them and so get the bar, for one
/// consistent rule: `/`, `:`, `::`, the reading row, the picker's query and
/// the search panel's three boxes.
///
/// Warning: **A prompt is horizontal even on a 縱書 page**, so it does not take
/// Insert's vertical answer. Insert draws *into the text*, and there the bar
/// would turn with it — an underscore is the only thin **horizontal** cursor a
/// terminal offers, so that is what a vertical page gets. The command row, the
/// sidebar's boxes and the picker all run left to right whatever the page does.
///
/// Warning: **The box's own caret is this one.** `box_in` deliberately paints
/// nothing while the keys are in a field — it places the hardware cursor and
/// lets the terminal draw it (a drawn `▏` would cover the character it stands
/// on). Standing in a box in Normal is the other half and keeps its block:
/// `box_in` paints that one, and the two shapes then say the same thing
/// everywhere — **bar means the next key is a character, block means it is a
/// command**.
/// Paint the block cursor over the character it stands on, as wide as that
/// character is.
///
/// **The terminal's own block is as wide as the *terminal* thinks a character
/// is**, and on a private-use character it thinks one cell while this editor
/// and the font that carries 字根 both say two — so it would cover the left
/// half of the glyph and leave the right half page-coloured. There
/// is no asking a terminal to draw its cursor wider, so the whole block is
/// drawn here instead, which also settles three other things: it is the same
/// mechanism the vertical page uses, its colour comes off the theme
/// rather than out of the terminal's settings, and **it is in the buffer**, so
/// an offscreen picture has a cursor in it.
///
/// Warning: **Only inside the page.** A wide glyph in the last column would otherwise
/// paint its other half onto the sidebar's first cell.
fn paint_the_caret_block(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    (cursor_x, cursor_y): (u16, u16),
    page: Rect,
) {
    // A line break and a tab are not glyphs — a tab's width is where the next
    // stop is, not something the character carries, and neither is a thing the
    // block is standing *on*. One cell for both, which is what the terminal
    // drew for them.
    let wide = editor
        .grapheme_under_caret()
        .filter(|g| !matches!(g.as_str(), "\n" | "\r\n" | "\r" | "\t"))
        .map_or(1, |g| yumete_cjk::grapheme_width(&g).max(1)) as u16;
    let ink = crate::theme::Palette::of(config);
    let block = ink.reversed(Style::default());
    let end = (cursor_x + wide).min(page.x + page.width);
    for x in cursor_x..end {
        if let Some(cell) = frame.buffer_mut().cell_mut((x, cursor_y)) {
            cell.set_style(block);
        }
    }
}

/// **The mode the caret is read by this frame, and its shape**: the
/// editor's, or Insert while a value in the settings panel is typed (the
/// editor stays in Normal behind the panel).
///
/// Warning: **The panel's value is a line of horizontal text**, so its caret is
/// the bar. Asked of the page's layout, a vertical page would give its own
/// insert caret — the underline that sits under a column — to a field typed
/// left to right, where Insert is the bar.
fn caret_now(editor: &Editor, typing_a_setting: bool) -> ((Mode, bool), SetCursorStyle) {
    let shown = match typing_a_setting {
        true => (Mode::Insert, false),
        false => (editor.mode(), editor.is_extending()),
    };
    let vertical = editor.layout() == WritingLayout::Vertical && !typing_a_setting;
    (shown, caret_shape(shown.0, vertical, shown.1))
}

fn caret_shape(mode: Mode, vertical: bool, extending: bool) -> SetCursorStyle {
    // 挑選器只有打字那一層，`is_prompt()` 交出的豎線就是對的那一個。
    if mode.is_prompt() {
        return SetCursorStyle::SteadyBar;
    }
    match (mode, vertical, extending) {
        (Mode::Insert, false, _) => SetCursorStyle::SteadyBar,
        (Mode::Insert, true, _) => SetCursorStyle::SteadyUnderScore,
        // `v` is on: every motion from here widens the selection, and the caret
        // says so before the status line's tail does.
        // **Steady, not blinking.** A blink is a second signal for nothing —
        // the writer is reading their own prose while this is on, and a
        // flashing caret is the wrong thing to have on the page.
        (_, _, true) => SetCursorStyle::SteadyUnderScore,
        // Elsewhere a block, which vertically is drawn into the page instead
        // and the terminal's own cursor stays hidden.
        _ => SetCursorStyle::SteadyBlock,
    }
}

