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
mod frame;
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
use scrollbar::{
    draw_the_scrollbar, keeps_a_bar, paint_the_track, span_thumb, tint_the_thumb, BarLies,
};
use frame::{caret_now, draw, NO_CARET};
#[cfg(test)]
use frame::caret_shape;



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

