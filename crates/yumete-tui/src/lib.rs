//! `yumete-tui` — the terminal user interface for yumete.
//!
//! This is the `Renderer` layer: it translates terminal key events into
//! `yumete-core`'s backend-agnostic [`Key`]s and draws the editor. All editing
//! logic lives in `yumete-core`; this crate decides what the screen shows and
//! what a key or a click on it means.
//!
//! `lib.rs` holds no code of its own: it declares the modules, names what
//! the crate exports, and gathers the imports the modules share through
//! `use super::*`. Each module owns one concern:
//!
//! * the loop and the terminal: `event_loop.rs` the loop [`run`] drives,
//!   `terminal.rs` the terminal itself (the reader thread, the mouse,
//!   hang-ups, the window title), `shell.rs` the programs a line runs,
//!   `browser.rs` the browser preview, `shot.rs` the screenshot,
//!   `clipboard.rs` the system clipboard and `segmenter.rs` the word list;
//! * the frame: `frame.rs` draws it, `layout.rs` cuts the screen into areas,
//!   `seats.rs` keeps where each window is scrolled, `horizontal.rs` and
//!   `vertical.rs` draw the page in each layout, `gutter.rs` the
//!   line-number gutter (Feature #20), `scrollbar.rs` the scrollbar,
//!   `status.rs` the status line (Feature #19) and `command_line.rs` the
//!   prompt;
//! * the frame's parts: `put.rs` and `fit.rs` writing text into cells and
//!   fitting it to a width, `markup.rs` the styles, `tabs.rs`, `sidebar.rs`,
//!   `search.rs`, `dictionary.rs`, `picker.rs`, `menu.rs`, `hud.rs`,
//!   `question.rs` and `note.rs`; the pages and panels have theirs;
//! * reading the frame back: `mouse.rs` where a click, a drag or the wheel
//!   landed, and `hover.rs` what the resting pointer brings up;
//! * the input method: `language.rs` Shift taps and the language keys,
//!   `ime_keys.rs` handing it keys, `ime_commands.rs` its commands and
//!   settings, `candidates.rs` the candidate panel;
//! * `offscreen.rs` the off-screen frames the tests and `--shot` take.
//!
//! The terminal stack is `ratatui` (the maintained `tui-rs` fork) over its
//! bundled `crossterm` backend, so no ANSI escapes are hand-written here.

pub mod ambiguous;
pub mod backend;
mod browser;
mod candidates;
pub mod chrome;
mod clipboard;
mod command_line;
mod completion;
mod dictionary;
mod event_loop;
mod fit;
mod frame;
pub mod genda_page;
pub mod graphics;
mod gutter;
mod heading_path;
mod horizontal;
mod hover;
mod hud;
mod ime_commands;
mod ime_keys;
mod key_menu;
mod language;
mod layout;
mod markup;
pub mod maths;
pub mod md_window;
mod menu;
mod mouse;
mod note;
mod offscreen;
pub mod page_window;
pub mod panel;
mod picker;
pub mod preview_theme;
mod put;
mod question;
mod scrollbar;
mod search;
mod seats;
mod segmenter;
pub mod server;
pub mod settings;
pub mod settings_page;
mod shell;
mod shot;
pub mod shot_html;
mod sidebar;
pub mod spinner;
mod status;
pub mod system_ime;
pub mod table;
mod tabs;
mod terminal;
pub mod terminal_window;
pub mod tex;
pub mod theme;
mod trust;
pub mod typed_ahead;
pub mod vertical;
pub mod words_page;
// Only the Windows reader calls into it; the rest of it is tested everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod console_shift;
#[cfg(test)]
mod tests;

use std::io::{self, stdout, Write as _};

use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
    KeyboardEnhancementFlags, ModifierKeyCode, MouseButton, MouseEventKind,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::supports_keyboard_enhancement;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

use yumete_cjk::{Segmenter, WordMark};
use yumete_config::{Config, LineNumbers};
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

#[cfg(test)]
use browser::server_addresses;
use browser::{adopt_an_orphan, follow_in_the_browser, forget_the_server, show, Job, MdPage};
#[cfg(test)]
use candidates::{candidate_rows, shortcut_lines};
use candidates::{
    candidate_shape, draw_candidate_panel, draw_candidate_row, draw_panel_rows, inline_text,
    page_for_window, settle_inline_candidate, under_the_caret, Floating, PanelRow, PANEL_ROOM,
};
pub use candidates::{fit_the_page, want_page_size};
pub use clipboard::CLIPBOARD_READERS;
use clipboard::{clipboard_unreadable, read_clipboard};
use command_line::{
    draw_command, prompt_guess, prompt_preedit, prompt_view, tag_room, value_line_tag,
    with_the_preedit,
};
use dictionary::{answer_the_dictionary, draw_dictionary};
pub use event_loop::run;
use fit::{
    cut_to_width, fold_to_width, room_for_wide_glyphs, scrolled, window_on,
    with_room_for_wide_glyphs, wrap_to,
};
pub use fit::{elide, elide_head};
#[cfg(test)]
use frame::caret_shape;
use frame::{caret_now, draw, NO_CARET};
#[cfg(test)]
use gutter::{cut_glyph, CHANGE_BAR};
use gutter::{
    diff_cell, diff_mark, gutter_in, gutter_text, gutter_width, numbers, problem_cell, tail_row,
    GUTTER_AIR, PROBLEM_GUTTER,
};
#[cfg(test)]
use horizontal::{centred_margin, PAGE_GAP};
use horizontal::{
    draw_diff, draw_horizontal, horizontal_pages, left_margin, rows_on_screen, settle_the_pages,
    PastThePage,
};
use hover::{ask_the_text, hear_for_the_hover, worth_a_pass, HOVER_WANTED};
use hud::{draw_hud, hud_line};
pub use ime_commands::settings_request;
use ime_commands::{
    annotate, annotation_label, annotation_said, loading_the_table, switch_scheme, tell_the_menus,
    where_report,
};
#[cfg(test)]
use ime_commands::{
    charset_method, charset_sort_method, commit_method, commit_name, data_faults, engage,
    inline_preedit_method, lanes_method, panel_method, single_char_method, source_said,
};
pub use ime_keys::offline_ime_key;
#[cfg(test)]
use ime_keys::{candidate_step, terminal_key, CandidateStep};
use ime_keys::{end_the_composition, ime_handle, is_actionable, map_key, moves_the_caret};
use key_menu::{draw_which_key, half_pressed};
#[cfg(test)]
use language::keys_are_yumetes;
#[cfg(test)]
use language::{answer_a_shift_tap, AtTheDoor};
use language::{
    answers_the_language, command_line_holds_text, composes_here, english_again_when_emptied,
    is_language_key, language_key, language_tag, normalize_shift, route_a_shift_tap,
    standing_language_tag, system_ime_aside, through_the_door, Borrow, ShiftResult, ShiftTap,
};
use layout::settle_the_wrap;
use layout::{
    drawn_areas, layout_of, page_areas, peeked_width, redraw_everything, window_at, Areas, Repaint,
};
use markup::{
    block_style, comment_tag_styles, copy_rule, input_ink_style, list_mark, markup_style,
    markup_style_at, markup_style_in, table_row_depth, tree_colours, BlankMarks,
};
#[cfg(test)]
use menu::MENU_COLUMNS;
use menu::{draw_command_menu, draw_lookfor_menu, draw_search_hint};
#[cfg(test)]
use mouse::{cell_on, held_bar, text_at};
use mouse::{left_button, mouse_held_off, text_hit, the_caret_reads_back, wheel_scroll, Pointer};
use note::draw_note;
#[cfg(test)]
pub use offscreen::frame_to_html;
use offscreen::{buffer_to_html, buffer_to_text, measure_for_the_keys};
pub use offscreen::{
    frame_to_text, frame_to_text_with, room_for_the_page, set_build, Form, Offscreen, Pages,
};
use picker::{draw_filter_line, draw_picker, picker_box, picker_depth, picker_height, stand_back};
#[cfg(test)]
use picker::{PICKER_PREVIEW_MIN_WIDTH, PREVIEW_READS_ON};
use put::{
    box_in, drawable, markdown_runs, marked_rows, put_fit, put_inked, put_marked_text, put_styled,
    put_text, read_rows, run_styles, ReadRow,
};
use question::{draw_query, draw_replacing};
use scrollbar::{
    draw_the_scrollbar, keeps_a_bar, paint_the_track, span_thumb, tint_the_thumb, BarLies,
};
use search::draw_search;
#[cfg(test)]
use search::fit_around;
use seats::{window_start, PickerSeat, PreviewInks, Seats, Viewport};
pub use segmenter::{choose_words, Deferred};
use segmenter::{install_detected, Unlatch, DETECT_AGAIN};
use shell::{
    failed_run, hand_over, hand_over_program, run_capturing, run_for_language, shell_command,
    shellexpand, suspend_to_the_shell,
};
#[cfg(test)]
use shell::{without_escapes, Ran};
use shot::{photograph_the_screen, shot_runs_a_program};
#[cfg(test)]
use sidebar::{columns_for, snap_width, BORDER_GRIP, DOUBLE_CLICK, LEAST_PANEL};
use sidebar::{
    count_on_the_floor, drag_the_border, draw_sidebar, draw_sidebar_blocks, is_double_click,
    sidebar_block_at, sidebar_border_at, sidebar_columns, sidebar_row_at, sidebar_shell, BLOCK,
};
#[cfg(test)]
use status::{char_info, position_of, position_short, server_cell, shorten_name, ServerCell};
use status::{
    draw_other_status, draw_status, fit_said, standing_in_words, status_bar_style,
    status_bar_style_in,
};
#[cfg(test)]
use tabs::tab_spans;
use tabs::{draw_tabs, icon_cell, tab_at, tabs_show_everything, Iconed};
use terminal::{
    drain_the_flick, hold_the_mouse, name_the_window, pause_the_reader, resume_the_reader,
    spawn_reader, take_an_escape, take_what_arrived, Arrival, FRAME_CEILING, FRAME_FLOOR,
    FRAME_SLACK, MOUSE_HELD,
};
pub use terminal::{hung_up, restore_terminal, terminal_width};
pub use theme::set_theme;
