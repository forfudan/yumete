//! `yumete-tui` — the terminal user interface for yumete.
//!
//! This is the `Renderer` layer: it drives the interactive loop, translates
//! terminal key events into `yumete-core`'s backend-agnostic [`Key`]s, and
//! draws the buffer with a line-number gutter (Feature #20) and a status line
//! (Feature #19). It is a thin shell over the tested editor core — all editing
//! logic lives in `yumete-core`.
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

/// How wide the terminal is, or `None` when there is no terminal to ask — a
/// pipe into `less`, or output redirected to a file.
///
/// Lives here because this is the crate that owns the terminal; the preview
/// wraps at the same width the editor would.
pub fn terminal_width() -> Option<usize> {
    ratatui::crossterm::terminal::size()
        .ok()
        .map(|(w, _)| w as usize)
        .filter(|&w| w > 0)
}

/// The reading a launch puts off until the page is on the screen.
///
/// The language data is 14 MB and, read cold, is most of what「開個檔案要幾
/// 秒」 was: none of it is needed to *draw* the first page — it is needed by
/// `w`, by the word overlay, and by typing 漢字, all of which are at least one
/// keystroke away. It cannot be read on another thread (yume's engine holds
/// `Rc`s and is not `Send`), so it is read here, after the first frame, where
/// the wait is something the reader watches finish rather than something they
/// wait through in front of a blank terminal.
pub type Deferred = Box<dyn FnOnce(&mut ImeSession) -> String>;

/// The dictionary that decides where one word ends and the next begins.
///
/// **Best first**, and one copy of the answer: the start-up path and
/// `:word-list reload` both ask here, so both know about the language model.
///
/// 1. Yume's own language model — over a million weighted entries in both
///    scripts, already loaded with the IME and shared by reference. The
///    binary carries it, so this is the answer everywhere but in a build
///    that could not fetch the tables.
/// 2. A `segmentation.txt` the reader wrote, in the data directory.
/// 3. One 漢字 at a time (there is no compact bundled list).
///
/// `level` is `:word-level`, applied to whichever of the three it settled on.
pub fn choose_words(ime: &ImeSession, level: yumete_cjk::WordLevel) -> Box<dyn Segmenter> {
    let yume = ime.segmenter();
    let mut words: Box<dyn Segmenter> = if yume.is_available() {
        Box::new(yume)
    } else if let Some(written) = read_word_list() {
        Box::new(written)
    } else {
        Box::new(yumete_core::DictionarySegmenter::one_character_at_a_time())
    };
    words.set_level(level);
    words
}

/// Install what a 自動認詞 worker found, or leave what is installed alone.
///
/// Its own function because the invariant is one a reader of the loop cannot
/// see: **a worker sends twice** — the answer, then the empty message
/// `Unlatch` posts as the thread ends — so this is called a second time, with
/// nothing, on the turn after every successful scan.
fn install_detected(
    editor: &mut yumete_core::Editor,
    found: &[yumete_core::discover::Found],
) {
    // Warning: **Nothing found, nothing touched** (#491). Every worker
    // sends **twice**: its answer, and then the empty one `Unlatch`
    // posts as the thread ends. The receiver takes one message per
    // turn, so the empty one landed on the turn *after* the answer —
    // and the clear below wiped the two hundred words that had just
    // gone in, one keystroke after they went in. 自動認詞 installed
    // nothing that outlived a single key, and 「宇夢」 in `yume.md`
    // never tinted however often it was scanned for.
    //
    // So the clear belongs **inside** the branch that has something to
    // put back, which is also the shape `discover_words` already uses.
    if !found.is_empty() {
        // Warning: **Forget the last scan before judging this one** (#466).
        // The filter below asks the segmenter in force 「do you already
        // join this?」 — and the segmenter in force **contains the
        // previous scan's own answer**. The worker has its own
        // dictionary and finds 阿寧 every time; the editor then threw it
        // away because run 1 had taught it, and `set_detected_words`
        // replaces rather than merges, so run 2 installed almost
        // nothing. The tint came and went on alternate saves.
        let had = editor.take_detected_words();
        let mut list = yumete_cjk::WordList::default();
        // The worker has already capped the list to a share of what it
        // read; everything it sends is meant to be used.
        for word in found.iter() {
            if !editor.joins_as_one(&word.word) {
                list.add(&word.word);
            }
        }
        // Warning: **A scan whose every word was already known is not an
        // answer either** (#466). `:word-discover` ends by *opening*
        // the listing it wrote, and opening a file asks for a scan —
        // of the listing, in `.yumete/`, where every word occurs once
        // and `MIN_COUNT` is five. So the command that had just
        // installed two hundred words watched them vanish on the next
        // keystroke. A scan that learns nothing must not unteach.
        editor.set_detected_words(match list.is_empty() {
            true => had,
            false => list,
        });
    }
}

/// Sends an empty answer when a 自動認詞 worker ends, however it ends.
///
/// The receiver clears `detecting` on anything it takes and installs nothing
/// for an empty list, so this costs one channel message and buys the guarantee
/// that a dead worker cannot switch the feature off for the session.
struct Unlatch(std::sync::mpsc::Sender<(Vec<yumete_core::discover::Found>, usize)>);

impl Drop for Unlatch {
    fn drop(&mut self) {
        let _ = self.0.send((Vec::new(), 0));
    }
}

/// How long before 自動認詞 scans a project again (#448).
///
/// 「其实我觉得 discover 可以过一段时间触发一次（不用太密集）」 — and a scan
/// answers a question that changes at the speed of writing, not of typing. Five
/// minutes of prose is a few hundred characters; the names in it were already
/// in the chapters the last scan read.
const DETECT_AGAIN: std::time::Duration = std::time::Duration::from_secs(5 * 60);


/// A `word<TAB>weight` list the reader wrote, from the first data directory
/// that has one.
fn read_word_list() -> Option<yumete_core::DictionarySegmenter> {
    for dir in yumete_config::data_search_dirs() {
        if let Ok(text) = std::fs::read_to_string(dir.join("segmentation.txt")) {
            return Some(yumete_core::DictionarySegmenter::from_text(&text, 0));
        }
    }
    None
}

/// **One frame, drawn into a string** — the page as it would appear, with no
/// terminal involved.
///
/// `:shot` hands the screen to the platform's own screenshot program, which
/// needs a window, a GUI session and a person to look at the result. This is
/// the same picture for everyone else: a reviewer on a headless machine, a
/// regression that has to be *seen* rather than asserted about, a bug report
/// that can carry the page it is about.
///
/// Text only. Colour is what the theme tests already check cell by cell; what
/// a picture is wanted for is where things are — the wrap, the caret, the
/// gutter, the panel, the 縱 that the page is laid out in.
#[doc(hidden)]
pub fn frame_to_text(
    editor: &mut Editor,
    config: &Config,
    ime: &ImeSession,
    width: u16,
    height: u16,
    /* 那扇設置面板，`--keys` 開過的話 */ settings: Option<&yumete_config::panel::Panel>,
) -> String {
    frame_to(editor, config, ime, width, height, Form::Text, Pages { settings, genda: None, words: None })
}

/// [`frame_to_text`] with every page `--keys` may have opened over the text.
pub fn frame_to_text_with(editor: &mut Editor, config: &Config, ime: &ImeSession, width: u16, height: u16, pages: Pages) -> String {
    frame_to(editor, config, ime, width, height, Form::Text, pages)
}

/// **The frame whose window has `width × height` of writing**: the size to
/// draw, fit and press keys at for [`Form::Ansi`].
///
/// What surrounds the writing depends on the frame (the command row comes in
/// above four rows, the scrollbar with two columns of text, a sidebar takes a
/// share of the width), so the answer is found by growing the frame by what
/// is missing until the window comes out right — two rounds in practice.
pub fn room_for_the_page(editor: &Editor, config: &Config, width: u16, height: u16) -> (u16, u16) {
    let (mut w, mut h) = (width.max(1), height.max(1));
    for _ in 0..4 {
        let areas = page_areas(editor, config, Rect::new(0, 0, w, h), 0);
        let pane = areas.panes[editor.live_pane()];
        if pane.width == width && pane.height == height {
            break;
        }
        let grow = |at: u16, want: u16, got: u16| (i32::from(at) + i32::from(want) - i32::from(got)).clamp(1, i32::from(u16::MAX / 4)) as u16;
        (w, h) = (grow(w, width, pane.width), grow(h, height, pane.height));
    }
    (w, h)
}

thread_local! {
    /// **A picture of the page alone has no caret** ([`Form::Ansi`]): it
    /// is a preview of the file, and a block at 1:1 would sit on every one.
    static NO_CARET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What a picture of the frame is written as.
#[derive(Clone, Copy)]
pub enum Form {
    Text,
    Html,
    /// **The live window's writing only, at most this much of it, coloured
    /// with terminal escapes** — for a preview pane such as fzf's
    /// `--preview`, which reads SGR colours and nothing else.
    ///
    /// The status line, command row, tab bar, sidebars and scrollbar are left
    /// out, so every row printed is the file; the frame is drawn at
    /// [`room_for_the_page`] so the wrap stays at `width`. Laid out the way
    /// `bat --color=always --style=plain` lays a file out: the page's own
    /// ground is left to the terminal, trailing blanks and the blank rows past
    /// the end are dropped, and every styled row ends in a reset, so fzf can
    /// cut a row anywhere. No cursor, no screen switching, no build footer.
    Ansi { width: u16, height: u16 },
}

/// **The pages that cover the text while they are open**: the settings
/// panel and the typing trainer, each drawn over the whole window.
#[derive(Clone, Copy, Default)]
pub struct Pages<'a> {
    pub settings: Option<&'a yumete_config::panel::Panel>,
    pub genda: Option<&'a genda_page::Seat>,
    pub words: Option<&'a words_page::Seat>,
}

impl<'a> From<Option<&'a yumete_config::panel::Panel>> for Pages<'a> {
    fn from(settings: Option<&'a yumete_config::panel::Panel>) -> Self {
        Pages { settings, genda: None, words: None }
    }
}

/// The same frame **with its colours**, as one self-contained piece of HTML.
///
/// Text answers 「where is everything」; this answers 「what does it look
/// like」, which is the other half of a screenshot and the half a theme is
/// judged on. Every cell carries its own ink and ground, so what a browser
/// shows is what the terminal would show — no palette, no approximation, the
/// actual bytes the renderer produced — and every cell is placed by its
/// column, so the browser's font cannot move it ([`shot_html`]).
#[cfg(test)]
pub fn frame_to_html(
    editor: &mut Editor,
    config: &Config,
    ime: &ImeSession,
    width: u16,
    height: u16,
    /* 那扇設置面板，`--keys` 開過的話 */ settings: Option<&yumete_config::panel::Panel>,
) -> String {
    frame_to(editor, config, ime, width, height, Form::Html, Pages { settings, genda: None, words: None })
}

fn frame_to(
    editor: &mut Editor,
    config: &Config,
    ime: &ImeSession,
    width: u16,
    height: u16,
    form: Form,
    pages: Pages,
) -> String {
    let Offscreen { mut terminal, mut seats } = Offscreen::new(width, height);
    frame_into(&mut terminal, &mut seats, editor, config, ime, form, pages)
}

/// **A terminal over a buffer, kept from frame to frame** — what `--keys`
/// draws into between two keys, so the keys see the page a person's keys see.
///
/// The loop draws a frame between every two keys, and drawing is where the
/// view follows the caret, where `C-e` and `zt` leave the page, and where the
/// page span `C-f` `C-d` `zj` scroll from is measured. Pressed with no frame
/// between them, a page key has no view to scroll and moves the caret
/// instead, and a review against nvim or helix reports a difference that
/// no reader would ever see. So the screen and its [`Seats`] live as long as
/// the keys do, and each key gets the frame [`run`] would have drawn before it.
pub struct Offscreen {
    terminal: ratatui::Terminal<ratatui::backend::TestBackend>,
    seats: Seats,
}

impl Offscreen {
    pub fn new(width: u16, height: u16) -> Offscreen {
        let backend = ratatui::backend::TestBackend::new(width, height);
        Offscreen {
            terminal: ratatui::Terminal::new(backend).expect("a terminal over a buffer"),
            seats: Seats::default(),
        }
    }

    fn size(&self) -> (u16, u16) {
        size_of(&self.terminal)
    }

    /// **The frame the loop draws before the next key**, in the loop's own
    /// order: measured for the keys, the page fitted, drawn, the span it drew
    /// handed back — and a `gw` or `go` owed by the last key run against
    /// that frame and drawn again, as the loop's `continue` does.
    pub fn between_keys(&mut self, editor: &mut Editor, config: &Config, ime: &mut ImeSession, pages: Pages) {
        let (width, height) = self.size();
        loop {
            measure_for_the_keys(editor, config, ime, width, height, &self.seats);
            editor.keep_the_lists_current();
            fit_the_page(ime, editor, config, width, height);
            editor.move_the_problems();
            offscreen_frame(&mut self.terminal, &mut self.seats, editor, config, ime, pages);
            if editor.take_owed_jump() {
                editor.run_owed_jump();
                continue;
            }
            if let Some(only_han) = editor.take_owed_seek() {
                editor.run_owed_seek(only_han);
                continue;
            }
            break;
        }
    }

    /// **The frame to hand out**: the loop's frame before the next key, as
    /// [`Self::between_keys`] draws it, then everything a still picture
    /// must settle that the loop would leave to a later frame.
    pub fn shot(&mut self, editor: &mut Editor, config: &Config, ime: &mut ImeSession, form: Form, pages: Pages) -> String {
        let (width, height) = self.size();
        measure_for_the_keys(editor, config, ime, width, height, &self.seats);
        fit_the_page(ime, editor, config, width, height);
        frame_into(&mut self.terminal, &mut self.seats, editor, config, ime, form, pages)
    }
}

fn size_of(terminal: &ratatui::Terminal<ratatui::backend::TestBackend>) -> (u16, u16) {
    let area = terminal.backend().buffer().area;
    (area.width, area.height)
}

/// One frame drawn into the offscreen buffer, and the span it showed told
/// to the editor for the keys that come next — said after the draw, as the
/// loop says it.
fn offscreen_frame(
    terminal: &mut ratatui::Terminal<ratatui::backend::TestBackend>,
    seats: &mut Seats,
    editor: &mut Editor,
    config: &Config,
    ime: &ImeSession,
    pages: Pages,
) {
    tell_the_menus(editor, config, ime);
    terminal
        .draw(|frame| draw(frame, editor, config, ime, seats, pages))
        .expect("one frame into a buffer");
    if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
        editor.set_page_span(a, b);
    }
}

/// **The picture**, settled for a still frame: what the loop would answer on
/// a later frame — the owed search, the picker's walk, a `gw` — answered
/// before this one is drawn, since a picture has no later frame.
fn frame_into(
    terminal: &mut ratatui::Terminal<ratatui::backend::TestBackend>,
    seats: &mut Seats,
    editor: &mut Editor,
    config: &Config,
    ime: &ImeSession,
    form: Form,
    pages: Pages,
) -> String {
    let (width, height) = size_of(terminal);
    let settings = pages.settings;
    // **The mood, before the first cell is painted.** `run` settles this and
    // the shot did not, so every picture came out in the theme's default mood
    // however loudly the config said `mode = "dark"` — 48 frames of a
    // light/dark comparison, all of them light. There is no terminal here to
    // ask, so `auto` takes the same answer an unanswering terminal gets: dark.
    crate::theme::settle(config, None);
    // **The page is settled the way the loop settles it**, or the picture is
    // not of the page: without the wrap width a paragraph runs off the right
    // edge and the shot shows a book with no second line in it. The 縱 length
    // is the same question asked the other way round.
    // …and 字典 gets its answer, the same way the loop answers it (see `run`).
    // Warning: **Without this `空格 d` and `空格 D` are unphotographable**: the
    // panel comes out saying 「查着……」 for ever, which reads exactly like a
    // broken feature — and a picture is how this repo reviews the front end.
    //
    // Warning: **而且要在量這一頁**之前**答。** 側欄有多寬是按字典**已經查到的那幾行**
    // 算的（`sidebar_columns`），答在後面，這一支就用「空字典」的寬度算折行、用
    // 「滿字典」的寬度畫——**每一個續行開頭少掉一截字，畫面上毫無痕跡**：
    //
    // ```text
    // 3  0二三四五六七八九十1二三四五六七八九十2二三四五六七八九十┃ 字典
    //    三四五六七八九十5二三四五六七八九十6二三四五六七八九十7二┃   ← 「3二」沒了
    // ```
    //
    // 真的編輯器裏不會：那邊字典是**上一輪**答的，量和畫用的是同一個寬度。只有
    // 這一支是一幀一趟。而這個倉審前端就是靠拍照，一張會吞字的照片比沒有照片壞。
    if let Some(ch) = editor.take_dictionary_query() {
        let found = ime.glosses(&ch);
        editor.set_dictionary(&ch, yumete_core::editor::Found {
            rows: found.rows,
            divided: found.divided,
        });
    }
    // …and the search that is owed, for the same reason and with the same
    // Warning: : **before the page is measured**, because the sidebar's width is
    // computed from the rows it already has.
    //
    // The loop does this *after* a frame, deliberately: that frame is the one
    // whose header says 「正在找…」, so the seconds spent walking a book are
    // visible. A still picture has no second frame, so the interesting one is
    // the one with the results in it — and without this line
    // `--shot --keys=':s…'` on any scope but 本文件 would photograph 「正在找…」
    // for ever, which reads exactly like a hung editor.
    if editor.take_owed_search() {
        editor.run_owed_search();
        // **而且等它跑完**（§5.93）。走查跑在旁邊，主循環每一幀
        // 收一批——而一張靜照没有第二幀。不等就拍到一張空名單。
        editor.wait_for_the_search();
    }
    // …and the picker's own walk, which runs off this thread too. `press`
    // waits for it, and so must this: otherwise
    // `ye --files PAT --open --shot` — the picker opened by the command line
    // rather than by a key — photographs 「没有符合的」 and `0/0+` with the
    // spinner still turning, on a tree the pipe walks in eleven milliseconds.
    // The same family as the two waits above: the loop collects a batch per
    // frame, and a still picture has no second frame.
    editor.wait_for_the_picker();
    editor.refresh_the_edited_file();
    let areas = page_areas(editor, config, Rect::new(0, 0, width, height), 0);
    let page = areas.panes[editor.live_pane()];
    let lines = editor.current_buffer().line_count();
    settle_the_wrap(editor, config, page);
    if editor.layout() == WritingLayout::Vertical {
        let look = vertical::Look::of(editor, config);
        let metrics = vertical::Metrics::new(config, page.height, lines, look);
        editor.set_page(page.height as usize, metrics.capacity(page.width));
    } else {
        settle_the_pages(editor, config, page);
    }
    // …and the candidate goes into the text, the same last step the loop takes
    // before it draws. Without it `--shot` cannot photograph `bare` at all —
    // and a picture is how this repo reviews anything that touches the front
    // end.
    settle_inline_candidate(editor, ime);
    // …和那扇設置面板。Warning: **不接這一句，`--shot --keys=':settings\\n'` 拍到的是
    // 正文**——面板住在主循環裏，而這一支不是主循環。看起來像 `:settings` 沒做，
    // 而這個倉審前端就是靠拍照（同字典那一格）。
    // Warning: 呼叫方沒給就自己開一扇：`--keys` 那條路把它交過來（那一頭走得動面板），
    // 而別的呼叫方只按了 `:settings` 就直接畫。
    let mine = editor.take_settings_request().then(|| {
        editor.set_settings_open(true);
        yumete_config::panel::Panel::open(
            Some(yumete_config::config_dir().join("config.toml")),
            // 本項目那一頁跟着**工作路徑**走，同啓動那一趟與 `:reload-config`。
            // 問進程的 cwd 的話，面板改的會是另一個項目的 `config.toml`。
            Some(yumete_config::panel::local_sheet_path(&editor.root())),
        )
    });
    let pages = Pages { settings: settings.or(mine.as_ref()), ..pages };
    // **欠着的那一次 `gw` 要先畫一幀纔算得出來**（#406）：落腳點只算屏幕上的，而
    // 哪一段在屏幕上是畫的時候量的。主循環是「畫完 `continue` 再畫一幀」，這一支
    // 沒有下一幀，所以自己先畫一幀丟掉。
    if editor.take_owed_jump() {
        offscreen_frame(terminal, seats, editor, config, ime, pages);
        editor.run_owed_jump();
    }
    // `go`/`gu` 同病，同一道門（§5.73）。
    if let Some(only_han) = editor.take_owed_seek() {
        offscreen_frame(terminal, seats, editor, config, ime, pages);
        editor.run_owed_seek(only_han);
    }
    NO_CARET.set(matches!(form, Form::Ansi { .. }));
    offscreen_frame(terminal, seats, editor, config, ime, pages);
    NO_CARET.set(false);
    let buffer = terminal.backend().buffer();
    match form {
        Form::Html => buffer_to_html(buffer),
        Form::Text => buffer_to_text(buffer),
        Form::Ansi { width: most_w, height: most_h } => {
            let pane = page_areas(editor, config, Rect::new(0, 0, width, height), 0).panes[editor.live_pane()];
            let pane = Rect { width: pane.width.min(most_w), height: pane.height.min(most_h), ..pane };
            buffer_to_ansi(buffer, pane)
        }
    }
}

/// **What the loop tells the editor before the next key**, from the frame it
/// last drew: where the page starts and what it showed, how long a 縱 is and
/// how much a page holds, the candidate in the text and the 字典 answered.
///
/// One function for the loop and for [`Offscreen`], so the keys `--keys`
/// presses see the same page the keys a person presses do: `C-f` `C-e` `zt`
/// read the page span from here, and without it they have no view to scroll.
fn measure_for_the_keys(editor: &mut Editor, config: &Config, ime: &ImeSession, width: u16, height: u16, seats: &Seats) {
    // The page's own rectangle, not the terminal's: the command row, the
    // tab bar and the detail panel are not writing, and a 縱 measured
    // against them is one longer than the 縱 on the screen.
    // …and the half of it the **keys** are in: with a split open the
    // whole text area is twice the page, so `C-f` turned two pages and
    // `C-d` moved a whole pane instead of half of one.
    let areas = page_areas(editor, config, Rect::new(0, 0, width, height), 0);
    let page = areas.panes[editor.live_pane()];
    let lines = editor.current_buffer().line_count();
    // **Where the page starts**, from the scroll this loop already
    // keeps (#378): a table's columns are measured against the rows on
    // the screen, and this is the only place that knows which those
    // are. Last frame's, necessarily — it is settled while drawing.
    editor.set_page_top(seats[editor.live_pane()].top.line);
    // **挑選器的「一頁」也是這裏量的**：那扇窗的高度只有
    // 畫的那一支算得出來，而 `PageUp`/`PageDown` 跑在核心裏。同上一句，
    // 上一幀的答案——窗口沒改大小的話兩幀一樣。
    editor.note_picker_rows(picker_depth(
        picker_height(Rect { height: areas.floor.max(1), ..Rect::new(0, 0, width, height) }),
        editor.picker_box_shown(),
    ));
    // **…以及這一頁真畫了哪一段**（#406）：`gw` 的落腳點只算屏幕上的，而
    // 「屏幕上」是畫的那一支上一幀量出來的。同上一句，上一幀的答案。
    if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
        editor.set_page_span(a, b);
    }
    if editor.layout() == WritingLayout::Vertical {
        let look = vertical::Look::of(editor, config);
        editor.set_zong_length(vertical::zong_length_for(config, page.height, lines, look));
        // How much a page is, for `C-f`/`C-d`: how many 縱 actually fit,
        // which with 段組 is a band's worth times the number of bands.
        let metrics = vertical::Metrics::new(config, page.height, lines, look);
        editor.set_page(page.height as usize, metrics.capacity(page.width));
    } else {
        // The width paragraphs soft-wrap at depends on the gutter as
        // well; `j` and `k` walk those rows, so it too is settled
        // before the keys that use it — a page's width, with
        // `:view-pages-horizontal`.
        settle_the_pages(editor, config, page);
    }
    // …and what the input method is offering, in the text, before anybody
    // measures the page. `draw` only holds the editor by reference, and
    // the caret, `j`, the mouse and 折行 all have to agree that the
    // candidate is on the page — which is the whole reason #210 made drawn
    // text an input to the layout rather than something painted over it.
    settle_inline_candidate(editor, ime);
    answer_the_dictionary(editor, ime);
}

/// 字典 asked about a character (#215). The 拆分表 is yume's, not the
/// editor's, so the question is parked in the editor and answered here —
/// before the draw, so the panel is filled on the very frame the key opened it.
fn answer_the_dictionary(editor: &mut Editor, ime: &ImeSession) {
    if let Some(ch) = editor.take_dictionary_query() {
        let found = ime.glosses(&ch);
        editor.set_dictionary(&ch, yumete_core::editor::Found {
            rows: found.rows,
            divided: found.divided,
        });
    }
}

/// Which build drew the pictures — set once, by the binary, at start-up.
///
/// A shot pasted into a bug report is useless if nobody can say what it is a
/// picture *of*: 「面板畫錯了」 about a binary three days old is a different
/// conversation from the same sentence about HEAD. The binary knows its own
/// stamp ([`env!("YUMETE_VERSION")`]) and hands it over here; a caller that
/// never does — every test in this crate — gets frames with no footer, which
/// is what a frame compared against an expected picture needs.
static BUILD: std::sync::OnceLock<String> = std::sync::OnceLock::new();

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
static PANEL_ROOM: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);



/// **Where the lines break** — the one answer motion and drawing have to share.
///
/// 竪排問的是一縱多長，橫排問的是折行的寬度，兩邊都是「`j` 走過的那一頁，要
/// 就是螢幕上那一頁」。[`fit_the_page`] 在按鍵之前叫它，[`frame_to`] 在畫之前
/// 叫它，所以離屏那一支量到的和拍到的是同一套格子。
fn settle_the_wrap(editor: &mut Editor, config: &Config, page: Rect) {
    let lines = editor.current_buffer().line_count();
    match editor.layout() == WritingLayout::Vertical {
        true => {
            let look = vertical::Look::of(editor, config);
            editor.set_zong_length(vertical::zong_length_for(config, page.height, lines, look));
        }
        false => settle_the_pages(editor, config, page),
    }
}

/// **The width a horizontal row folds at, and how much a page holds**, with
/// `:view-pages-horizontal` in it: one page's width, wrapping
/// even with wrap off, and every page's rows for `C-f`/`C-d`.
fn settle_the_pages(editor: &mut Editor, config: &Config, page: Rect) {
    let lines = editor.gutter_lines();
    let strips = horizontal_pages(editor, config, page);
    let first = strips.first().copied().unwrap_or(page);
    let gutter = gutter_in(first.width as usize, lines, numbers(editor, config), editor.has_a_problem_lane());
    // The two columns of a side-by-side diff are one page: one list of rows.
    let chain = match editor.diff_in_view() {
        true => 1,
        false => strips.len(),
    };
    editor.set_pages_on_screen(chain);
    editor.set_wrap_width((first.width as usize).saturating_sub(gutter));
    editor.set_page(first.height as usize * chain, first.width.max(1) as usize);
    // The columns `zl` `zL` `ze` count, known before the keys as the wrap is.
    editor.note_side_width((first.width as usize).saturating_sub(gutter).max(1), gutter);
}

/// **把頁夾到上一幀畫得下的那麼大**（#516）。
///
/// 互動的循環每一幀叫一次；離屏出圖那一支（[`Offscreen`]）在每一個鍵之前的那
/// 一幀裏叫，同一個次序。高度是 [`page_areas`] 算出來的。**不叫的話離屏看不見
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
fn page_for_window(wish: usize, room: u16) -> usize {
    wish.min(usize::from(room).saturating_sub(3)).max(1)
}

/// Tell the shot machinery which build it is drawing for.
pub fn set_build(version: &str) {
    let _ = BUILD.set(version.to_string());
}

/// The footer line, or nothing when no build was declared.
fn build_footer() -> Option<String> {
    BUILD.get().map(|version| format!("-- yumete {version}"))
}

/// One drawn frame as plain text — the cells, with the blanks a wide glyph
/// owns left out.
///
/// The build stamp goes **under** the frame, not in it: a picture of the page
/// has to stay a picture of the page, and a reviewer counting columns must not
/// find a column that the editor never drew.
pub(crate) fn buffer_to_text(buffer: &ratatui::buffer::Buffer) -> String {
    let mut out = String::new();
    for y in 0..buffer.area.height {
        let mut row = String::new();
        let mut x = 0;
        while x < buffer.area.width {
            let symbol = buffer[(x, y)].symbol();
            row.push_str(symbol);
            // A wide glyph owns the cell beside it, which the backend keeps as
            // a blank. Copying that blank out puts a space between every two
            // 漢字 — the one thing a picture of a Chinese page must not do.
            //
            // **`drawn_width`, not `str_width`**: the cells were laid out by
            // ratatui, which counts Ambiguous characters narrow whatever the
            // editor was told. With `ambiguous_width = "wide"` the editor's
            // own width says `—` owns two cells; the renderer put the next
            // character in the second one, and stepping by the editor's answer
            // silently dropped it — one character per em dash, on a page of
            // Chinese prose.
            x += yumete_cjk::drawn_width(symbol).max(1) as u16;
        }
        out.push_str(row.trim_end());
        out.push('\n');
    }
    if let Some(footer) = build_footer() {
        out.push_str(&footer);
        out.push('\n');
    }
    out
}

/// One rectangle of a drawn frame as text with SGR colours: truecolor for
/// the theme's own colours, the 256 and 16 colour codes for a cell that
/// names one of those. See [`Form::Ansi`] for what is left out.
fn buffer_to_ansi(buffer: &ratatui::buffer::Buffer, area: Rect) -> String {
    use ratatui::style::{Color, Modifier, Style};
    let right = area.x + area.width;
    // **The page's ground is the one most cells stand on**, not the colour of
    // some cell picked by position: the caret, the current line or a
    // selection may sit on any row.
    let mut grounds: Vec<(Option<Color>, usize)> = Vec::new();
    for y in area.y..area.y + area.height {
        for x in area.x..right {
            let bg = buffer[(x, y)].style().bg;
            match grounds.iter_mut().find(|(c, _)| *c == bg) {
                Some((_, n)) => *n += 1,
                None => grounds.push((bg, 1)),
            }
        }
    }
    let ground = grounds.iter().max_by_key(|(_, n)| *n).and_then(|(c, _)| *c);
    let colour = |c: Option<Color>, base: u8| -> Option<String> {
        let named = |n: u8| Some((base - 8 + n).to_string());
        let bright = |n: u8| Some((base + 52 + n).to_string());
        match c? {
            Color::Reset => None,
            Color::Rgb(r, g, b) => Some(format!("{base};2;{r};{g};{b}")),
            Color::Indexed(i) => Some(format!("{base};5;{i}")),
            Color::Black => named(0),
            Color::Red => named(1),
            Color::Green => named(2),
            Color::Yellow => named(3),
            Color::Blue => named(4),
            Color::Magenta => named(5),
            Color::Cyan => named(6),
            Color::Gray => named(7),
            Color::DarkGray => bright(0),
            Color::LightRed => bright(1),
            Color::LightGreen => bright(2),
            Color::LightYellow => bright(3),
            Color::LightBlue => bright(4),
            Color::LightMagenta => bright(5),
            Color::LightCyan => bright(6),
            Color::White => bright(7),
        }
    };
    // Every run starts from a reset and says all of its style, so a reader
    // that drops or reorders a run never inherits the one before it.
    let sgr = |style: Style| -> String {
        let mut codes = vec!["0".to_string()];
        for (bit, code) in [
            (Modifier::BOLD, "1"),
            (Modifier::DIM, "2"),
            (Modifier::ITALIC, "3"),
            (Modifier::UNDERLINED, "4"),
            (Modifier::REVERSED, "7"),
            (Modifier::CROSSED_OUT, "9"),
        ] {
            if style.add_modifier.contains(bit) {
                codes.push(code.to_string());
            }
        }
        codes.extend(colour(style.fg, 38));
        if style.bg != ground {
            codes.extend(colour(style.bg, 48));
        }
        format!("\x1b[{}m", codes.join(";"))
    };
    // A blank shows nothing unless it is painted or ruled.
    let shows = |cell: &ratatui::buffer::Cell| {
        let style = cell.style();
        cell.symbol().trim() != ""
            || style.bg != ground
            || style.add_modifier.intersects(Modifier::REVERSED | Modifier::UNDERLINED | Modifier::CROSSED_OUT)
    };
    let mut rows: Vec<String> = Vec::new();
    for y in area.y..area.y + area.height {
        // The cells of the row, a wide glyph's spare cell left out, cut at
        // the last one that shows.
        let mut cells = Vec::new();
        let mut x = area.x;
        while x < right {
            let cell = &buffer[(x, y)];
            let wide = yumete_cjk::drawn_width(cell.symbol()).max(1) as u16;
            if x + wide > right {
                break;
            }
            cells.push(cell);
            x += wide;
        }
        let end = cells.iter().rposition(|c| shows(c)).map_or(0, |i| i + 1);
        let mut row = String::new();
        let mut was: Option<Style> = None;
        for cell in &cells[..end] {
            let style = cell.style();
            if was != Some(style) {
                row.push_str(&sgr(style));
                was = Some(style);
            }
            row.push_str(cell.symbol());
        }
        if was.is_some() {
            row.push_str("\x1b[0m");
        }
        rows.push(row);
    }
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    let mut out = String::new();
    for row in rows {
        out.push_str(&row);
        out.push('\n');
    }
    out
}

/// Run the interactive editor until the user quits.
///
/// Sets up the alternate screen and raw mode (via `ratatui::init`), runs the
/// draw/read loop, and always restores the terminal on the way out. In Insert
/// mode the built-in Yume IME (`ime`) intercepts keystrokes when it is available
/// and engaged; otherwise keys go straight to the editor.
///
/// When the terminal supports the Kitty keyboard protocol it is enabled so a
/// lone-Shift tap toggles 中/英 (mirroring the GUI frontends). Terminals without
/// that support (e.g. Apple Terminal) cannot report a bare Shift, so the toggle
/// is unavailable there — use a Kitty-protocol terminal (kitty, WezTerm, foot,
/// Ghostty, Alacritty, Konsole, …).
pub fn run(
    editor: &mut Editor,
    config: &mut Config,
    ime: &mut ImeSession,
    mut deferred: Option<Deferred>,
) -> io::Result<()> {
    // Which mood 墨香 is in, settled before the first frame — and before the
    // alternate screen, because the question is put to the terminal and read
    // back off the descriptor.
    crate::theme::settle_at_startup(config);
    // The theme a resumed session kept is a request left by the
    // replay, answered here before the first frame rather than at the first key.
    editor.take_theme_replayed();
    if let Some((name, mood)) = editor.take_theme_request() {
        let _ = set_theme(config, name, mood);
    }
    if let Some(on) = editor.take_fill_request() {
        crate::theme::set_fill(on, config);
    }
    // `ratatui::init` for the raw mode, the alternate screen and the panic hook
    // that undoes both — and then a terminal of our own over it, so a wiki
    // name can be underlined with dots (#287, `backend.rs`).
    //
    // **Not `ratatui::init`**: its panic hook restores with
    // `restore()`, which prints any failure with `eprintln!` — and when the
    // window has closed, stderr is gone, that print panics inside the hook and
    // the process aborts before a single recovery copy is written. The same
    // three steps by hand, with a hook that cannot print.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A panic RaTeX's render catches leaves the screen as it is: it is
        // said as the formula's error (`tex.rs`).
        if !crate::tex::panicking_quietly() {
            let _ = ratatui::try_restore();
        }
        previous(info);
    }));
    ratatui::crossterm::terminal::enable_raw_mode()?;
    execute!(stdout(), ratatui::crossterm::terminal::EnterAlternateScreen)?;
    let mut terminal = ratatui::Terminal::new(crate::backend::Dotted::new(stdout()))?;

    // Enable the Kitty keyboard protocol — the base level, which every session
    // holds: unambiguous escape codes, and press told from release.
    //
    // **`REPORT_ALL_KEYS_AS_ESCAPE_CODES` is not in the base level** (#271).
    // With it on, a text key is no longer sent as text: it arrives as
    // `CSI <key> ; <mods> ; <text> u`, and the text is in the third parameter —
    // which crossterm parses and throws away (`REPORT_ASSOCIATED_TEXT` is a
    // commented-out line in its `event.rs`, in 0.28 and 0.29 alike, and its
    // `KeyCode::Char` could not carry a two-character commit anyway). For an
    // ASCII key that costs nothing, because the key *is* the text. For the
    // **system** input method it costs everything: 中文 committed with the
    // space bar arrives as `KeyCode::Char(' ')` — the commit key — and the
    // sentence is a row of spaces.
    //
    // **And it is the only flag that reports a bare Shift** ("Additionally,
    // with this mode, events for pressing modifier keys are reported" — the
    // protocol says it of that flag and of no other), so leaving it out
    // costs the lone-Shift tap, silently (#290). It is pushed and popped in
    // the loop, held exactly while yume has the keyboard, which is exactly
    // when the system's input method is not composing anyway.
    let enhanced = matches!(supports_keyboard_enhancement(), Ok(true));
    if enhanced {
        let _ = execute!(
            stdout(),
            PushKeyboardEnhancementFlags(
                KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                    | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
                    | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
            )
        );
    }

    // Take the mouse, so the wheel can turn the page and text can be selected
    // by dragging. The cost, which Helix pays too: the terminal's *own*
    // click-and-drag selection stops working and needs whatever modifier that
    // terminal reserves for it (Option, on macOS) — which is still the way to
    // copy something that is not in the buffer, such as the status line.
    // `[editor] mouse = false` leaves it to the terminal.
    hold_the_mouse(config.editor.mouse);
    // Bracketed paste, so text arriving from the system clipboard is *text*.
    // Without it a paste is a stream of keystrokes: in Normal mode every
    // character of the pasted paragraph runs as a command, which is not a
    // paste going wrong so much as an editor running a macro nobody wrote.
    let _ = execute!(stdout(), EnableBracketedPaste);

    let mut viewport = Seats::default();
    let mut shift = ShiftTap::default();
    // What the left button is doing between a press and its release.
    let mut pointer = Pointer::default();
    // Whether the extra enhancement level — the one with
    // `REPORT_ALL_KEYS_AS_ESCAPE_CODES` in it — is on the terminal's stack.
    // Pushed and popped as the input method takes and gives back the keyboard,
    // so it has to be counted: popping one that was never pushed takes the
    // base level away with it.
    let mut all_keys = false;
    // What Insert's 中/英 was when a prompt borrowed it (#225). See [`Borrow`].
    let mut borrowed = Borrow::default();
    // **預覽開始之前主題是什麼樣。** 外面那一層是「有沒有預覽在場」，
    // 裏面那一層是「開始的時候選着誰」——誰都沒選過也要記得，放回去纔放得準。
    let mut was_themed: Option<Option<yumete_config::ThemeConfig>> = None;
    // A typesetter started with `:preview`, if one is running — and one left
    // behind by a session that ended badly, which is stopped before this one
    // can start another.
    let mut job: Option<Job> = None;
    // **The browser's Markdown preview**, when the browser shows one: the
    // export, written again as the document changes.
    let mut md_page: Option<MdPage> = None;
    // Why a window could not be drawn, said once the browser shows the
    // preview in its place.
    let mut browser_why: Option<String> = None;
    // **那扇設置面板**（`:settings`），開着的時候鍵歸它。它住在前端而不是核心，
    // 因為它讀 `yumete_config::settings_ui` 那張表，而核心不依賴 `yumete-config`。
    // Warning: 開、收鍵、存、關那一整圈在 `settings_page::Seat` 裏，**`--keys` 走的是
    // 同一支**：兩份抄本會分岔。
    let mut settings = crate::settings_page::Seat::default();
    // **跟打** (`:genda`), the same shape: its keys, its pad, its page.
    let mut genda = crate::genda_page::Seat::default();
    // **What yumete learned** (`:yume-words`), the same shape again.
    let mut words = crate::words_page::Seat::default();
    if let Some(said) = adopt_an_orphan() {
        editor.set_status(said);
    }
    // **Say once that the lone-Shift tap is not coming** (#339). Without the
    // Kitty protocol a bare Shift never arrives, so the gesture a writer
    // uses dozens of times an hour does nothing at all — and says nothing
    // either, which reads as yumete being broken rather than as the terminal
    // having no way to tell us. Said at start-up and not repeated: it is a
    // fact about the terminal, and it will not change while this session runs.
    // It gives way to an adopted orphan and to whatever opening the files had
    // to say — those are about this run, and this is about the whole session.
    // The Windows console hears the tap without the protocol (`console_shift`).
    if !enhanced && !crate::console_shift::available() && editor.status().is_empty() {
        editor.set_status(match language_key(config) {
            Some(_) => say!("ime.no-lone-shift", config.editor.language_key.trim()),
            None => say!("ime.no-lone-shift-off"),
        });
    }
    let mut last_mode = None;
    // Whether the last frame was typing — the edges are when the word lists
    // are looked at again and when what was learned is written.
    let mut was_composing = false;
    // **讓開** — the system's own input method, held aside while yumete wants
    // the keys (see [`system_ime`]). Its `Drop` puts the input source back, so
    // leaving this function restores it however it is left, a panic included.
    let mut system_ime = crate::system_ime::SystemIme::new(config.ime.system, config.ime.others);
    // The colour the terminal draws its own cursor in — ours to set, and the
    // one thing on the screen the palette could not reach (#493).
    let mut last_caret: Option<(theme::Rgb, theme::Rgb)> = None;
    // An event read ahead of its turn and handed back — see [`drain_the_flick`].
    // The queue is the terminal's, not ours, and this is the one place anything
    // is ever taken out of order: the rest of a wheel gesture, read early so it
    // can be drawn once instead of once a notch.
    // **Read on a thread of its own** (#360). See `spawn_reader`.
    let (events, doorbell) = spawn_reader();
    let mut inbox: std::collections::VecDeque<Event> = std::collections::VecDeque::new();
    let mut painted = std::time::Instant::now();
    // What the last frame cost — the terminal's answer to how fast it can be fed.
    let mut last_frame = std::time::Duration::ZERO;
    // 上一次寫進終端標題欄的那一句，見 `name_the_window`。
    let mut window_name = String::new();
    // The layout of the last frame drawn, for `:redraw`'s own turns.
    let mut repaint = Repaint::default();
    // The frame `:shot` will photograph, kept only when one was asked for.
    let mut drawn: Option<ratatui::buffer::Buffer> = None;
    // **自動認詞** (#448): the book's own names, found without being asked.
    // The counting runs on a thread and the answer arrives here; nothing waits
    // for it, and until it lands the page is segmented by the language model
    // alone. **This file only** (#452) — the wider reads are the three
    // `:word-discover-*` spellings, asked for by hand.
    // The words, and how many 漢字 were read to find them — the cap is a share
    // of the second, not a constant (`discover::cap`).
    let (found_tx, found_rx) =
        std::sync::mpsc::channel::<(Vec<yumete_core::discover::Found>, usize)>();
    let mut detecting = false;
    let mut detected: Option<(String, std::time::Instant)> = None;
    // **語言服務器**（#53/#54）: nothing is started until a file of a language
    // that has one is really opened, and everything it says arrives through
    // `collect` below without anything here ever waiting on it.
    let mut servers = crate::server::Servers::default();
    // **The first frame knows whether this file's server is installed.** It
    // stays up while the language data loads (`deferred`), and `follow` runs
    // only after that, so without this the cell beside the mode word is blank
    // there and turns `?` a moment later. A look on the path, nothing started.
    servers.find(editor, config);
    editor.note_the_server_is_missing(servers.standing(editor, config).is_missing());
    // **公式浮窗**: the same bell, rung when a picture lands;
    // and whether this terminal can show one at all, asked once.
    crate::maths::ring_on_answers(doorbell.clone());
    crate::graphics::set_support(crate::graphics::detect());
    // **The page window**: its talk with tinymist, and the same
    // bell for where the cursor is on the page.
    let mut pages = crate::page_window::PagePreview::default();
    crate::page_window::ring_on_news(doorbell.clone());
    // **The Markdown preview**: a worker a tab, which rings the
    // same bell when a picture is ready.
    let mut markdown = crate::md_window::MdPreviews::default();
    crate::md_window::ring_on_news(doorbell.clone());
    // **A pager's input still arriving**: the same bell, rung by the thread
    // reading it after each piece.
    editor.ring_on_inflow(doorbell.clone());
    servers.ring_on_answers(doorbell);
    // **配置檔開着的時候，現查現說。** 和上面那一行一樣是
    // 「一轉問一次」，只是它問的是 yumete 自己的設定檔，而且不開進程。
    let mut config_watch = crate::settings::ConfigWatch::default();

    // A pass that only heard the pointer move, and draws nothing for it;
    // and whether a pass skipped the frame it had to draw.
    let mut pointer_only = false;
    let mut frame_owed = false;
    let result = loop {
        // **Extend is a mode as far as the cursor is concerned.**
        // helix's `[editor.cursor-shape]` has three slots — normal, insert and
        // **select** — and its default theme paints the select cursor its own
        // colour (`ui.cursor.primary.select`). yumete's ladder cannot spare a
        // rung for it: HEAD 第 73 and SELECTION 第 63 are already only 1.26:1
        // apart, so
        // a third ground between them would be a difference nobody can see. The
        // shape is free, and the terminal draws it.
        // Warning: **The terminal's cursor is not painted by the palette** (#493).
        // Horizontally the caret *is* the terminal's own — we only choose its
        // shape — and its colour comes from the reader's terminal profile,
        // which does not know the page turned light. A white block on cream is
        // invisible, and it is invisible exactly where the reader is typing.
        // So the page says what colour its caret is (OSC 12), the way it
        // already says what is on the clipboard (OSC 52) — and puts the
        // profile's own colour back on the way out (OSC 112), because the
        // cursor outlives the process.
        //
        // 縱書 does not need this: there the block is drawn *into* the page
        // with `REVERSED`, which takes its two colours from the cell it covers
        // and is therefore right in both moods by construction.
        //
        // Warning: **And the page has to say its own two colours as well** (#502).
        // A terminal draws the character *under* a block cursor in its own
        // configured background, not in the cell's — so a dark profile under a
        // light page would give a black block with a black character in it,
        // and the 字 the caret is standing on could not be read at all: an ink
        // caret needs a paper character. There is no per-cell control over
        // that, and no need for one: OSC 10 and 11 tell the terminal what this
        // page's ink and paper *are*, and then every answer it works out for
        // itself — the character under the cursor, the padding round the grid
        // — agrees with the page. Put back on the way out (110/111/112),
        // because all three outlive the process.
        let ink = crate::theme::Palette::of(config);
        let colours = (ink.caret(), ink.paper_bytes());
        if last_caret != Some(colours) {
            last_caret = Some(colours);
            let ((ir, ig, ib), (pr, pg, pb)) = colours;
            let _ = write!(
                stdout(),
                "\x1b]10;#{ir:02X}{ig:02X}{ib:02X}\x07\
                 \x1b]11;#{pr:02X}{pg:02X}{pb:02X}\x07\
                 \x1b]12;#{ir:02X}{ig:02X}{ib:02X}\x07"
            );
        }
        // **Is yumete going to read this key itself?** Wherever 中文 does not
        // belong the key is a command and the answer is always yes; where it
        // does, only if yume can actually type it — which is the same pair the
        // status line stands on (`standing_language_tag`) and the same pair
        // the keyboard flags are pushed for, two lines apart on purpose.
        //
        // Warning: **`composes_here`, not `mode != Normal`.** `[ime] start` is
        // `false` out of the box, so a fresh session is engaged with **no
        // 碼表**: asking only `engaged` would take the system's input method
        // away from a writer whose yumete cannot type 漢字 either, leaving
        // nothing to type with in Insert. Handing the keyboard back in *every*
        // mode that is not Normal would include the command line, where the
        // command **name** is ASCII, so `:w` would have its `w` composed by the
        // system's input method and the file would never be written.
        // `composes_here` is the one gate that already knows all of this: the
        // preedit, the candidate panel and the lone-Shift tap light up
        // together with it, and so does this.
        let yume_has_the_keys = ime.holding_the_keys();
        // **The word lists follow the typing**: read again on the way in if the
        // app saved since, and what was learned written on the way out.
        let composing = composes_here(editor) && yume_has_the_keys;
        if composing != was_composing {
            match composing {
                true => {
                    ime.refresh_user_words();
                }
                false => ime.save_learning(),
            }
            was_composing = composing;
        }
        // **Normal 下按過 Esc 而它没別的事可做**：把挂起再說一遍。
        // 抹掉信念，下面那一句自己會重發——它本來就是冪等的。
        if editor.take_say_it_again() {
            system_ime.say_it_again();
        }
        // A value typed in the settings panel's cell is typing too.
        let typing_in_a_cell =
            settings.panel.as_ref().and_then(|p| p.cell.as_ref()).is_some_and(|c| c.bar) || genda.typing();
        system_ime.want(!(composes_here(editor) || typing_in_a_cell) || yume_has_the_keys);
        // **The hover panel's settings, and never while composing.** The
        // reader passes the pointer's motion on only while one may be wanted.
        let hover_on = config.editor.mouse && config.editor.mouse_hover;
        HOVER_WANTED.store(hover_on, std::sync::atomic::Ordering::Relaxed);
        viewport.hover.configure(hover_on, std::time::Duration::from_millis(config.editor.mouse_hover_delay as u64));
        viewport.hover.configure_text(hover_on && config.editor.mouse_hover_text);
        viewport.hover.composing(ime.is_composing());
        viewport.key_menu.configure(config.editor.key_menu_delay);
        // 挑選器只有打字這一層，走的是 `is_prompt()` 那條路，豎線是對的。
        // **Typing a value in the settings panel is typing**: the
        // editor stays in Normal behind the panel, so its mode alone would
        // leave a block over the value being typed.
        let typing_a_setting = settings.panel.as_ref().is_some_and(|p| {
            p.typing.is_some() || p.cell.as_ref().is_some_and(|c| c.bar)
        }) || genda.typing();
        let (shown, shape) = caret_now(editor, typing_a_setting);
        if last_mode != Some(shown) {
            let (mode, _) = shown;
            // A block in Normal, a bar in Insert — the shape a modal editor is
            // read by. Only sent on a change, so the terminal is not asked to
            // reset its cursor on every keystroke.
            let _ = execute!(stdout(), shape);

            // Leaving the command line gives Insert its 中/英 back (#225) —
            // *its* state, not 中文 unconditionally. Forcing 中文 back on would
            // put the borrow only one way round: a command line opened from 英,
            // during which something turned 中 on, would hand Insert a language
            // it never had.
            // `:` and `::` are one prompt for this purpose (#224): stepping
            // between them is not leaving the command line, and handing Insert
            // its language back on the way *in* to `::` would put 中文 on a
            // line that is about to be typed in 英.
            // **Asked, not listed** (#351). `/`, the ruby reading and the
            // picker are prompt lines too, and a list written out here would
            // leave some out (#340): `/` typed straight after a 中文 name
            // would keep the composition running, and give nothing back on
            // the way out either.
            if ime.available() {
                let door = borrowed.crossing_into(
                    last_mode.map(|(m, _)| m),
                    mode,
                    editor.prompt_opens_in_english(),
                    ime.is_chinese(),
                );
                if door.escape && ime.is_composing() {
                    ime.escape();
                }
                if door.toggle {
                    ime.toggle_language();
                }
            }
            last_mode = Some(shown);
        }
        // Where the loop is, for the watchdog (#359). Two relaxed stores.
        diag::beat(diag::Stage::Measuring, 0);
        // The 縱 wrap length depends on the terminal height, and the motions
        // that cross 縱 run before the next draw, so settle it up front.
        if let Ok(size) = terminal.size() {
            measure_for_the_keys(editor, config, ime, size.width, size.height, &viewport);
        } else {
            settle_inline_candidate(editor, ime);
            answer_the_dictionary(editor, ime);
        }
        // The frame is drawn **and kept**: `draw` hands back the buffer it just
        // filled, and that is the only honest way to reach it — see the picture
        // below. The copy costs one walk of the screen per drawn frame, which
        // is what ratatui already spends diffing the two buffers.
        //
        // **A frame per queued keystroke is a frame nobody sees** (#314). The
        // wheel has coalesced its notches since #282 (`drain_the_flick`, below);
        // keys never did, so once a keystroke costs more than the interval
        // between repeats the redraws queue up behind the finger and the cursor
        // goes on moving after it lifts. Nothing here is dropped — the events
        // are still read and still handled — it is only the *picture* between
        // two of them that nobody was going to see. `FRAME_FLOOR` keeps a held
        // key from holding the page still.
        take_what_arrived(&events, &mut inbox);
        // **What a pager's input has brought since**, taken every turn: the
        // ring that woke the loop may have been swallowed just above, and the
        // frame below should show it.
        editor.collect_inflow();
        // **The flag, not the message**: the one wake-up the watcher sends
        // can be swallowed while the loop is busy (a save, a shell command),
        // and then a SIGTERM would go unheard for the rest of the run.
        if hung_up() {
            break Ok(());
        }
        let waiting = !inbox.is_empty();
        // The picture is wanted only when somebody asked for one, and the copy
        // is a walk of the whole screen: 24 µs at 120×40, 94 µs at 400×100,
        // every frame, for a `:shot` almost nobody presses. Asked before the
        // draw and used after it — the request was made a keystroke ago, so
        // this frame is the one it means either way.
        let wants_picture = editor.take_screenshot_request();
        // A frame somebody is about to photograph is never the frame to skip:
        // skipping it hands `:shot` a blank page.
        // What the last frame cost, and how long that buys the backlog.
        let floor = (last_frame * FRAME_SLACK).clamp(FRAME_FLOOR, FRAME_CEILING);
        // Warning: **一批替換做完的那一刻不許跳過這一幀。**
        // 一批是 80 毫秒，而 `FRAME_FLOOR` 是 100——所以每做完一批，`painted` 纔走了
        // 80 毫秒，沒到那道閘。只要收件箱裏躺着一個鍵（`waiting`），這一整塊就會被跳
        // 過：**那一批不往前走，而鍵落到了下面**，而此刻 `self.current` 是
        // `buffer_for` 剛為了改某一章打開的那一份——`x` 會砍進一個你沒打開過的檔。
        // **The pointer passing over the screen changes nothing on it** unless
        // a hover panel comes or goes: that pass draws no frame — unless one
        // is owed from a pass that skipped its own.
        let still = std::mem::take(&mut pointer_only) && !frame_owed;
        let draws = !still
            && (wants_picture.is_some()
                || !waiting
                || painted.elapsed() >= floor
                || editor.replacing_a_batch());
        frame_owed = !draws && (frame_owed || !still);
        if draws {
            // **正文改過的話，把改過的那一份重搜一遍，就在畫之前。**
            // Warning: **不能放在畫完之後**：那樣這一幀畫的還是舊名單，讀者要等
            // 到下一次按鍵纔看得見側欄跟上。指紋對得上它立刻回來，所以每一幀問
            // 一次不花什麼。
            editor.refresh_the_edited_file();
            // The 大綱 and the buffer list, rebuilt when the text under them
            // moved — a stamp compare on every other frame.
            editor.keep_the_lists_current();
            // The detail is the last frame's cost in milliseconds: if the loop
            // stalls here, the stall line says whether drawing was already
            // expensive before it stopped (#359).
            diag::beat(diag::Stage::Drawing, last_frame.as_millis() as u64);
            // **一頁不許比畫得下的多**（#516）。
            let size = terminal.size()?;
            fit_the_page(ime, editor, config, size.width, size.height);
            // **The whole screen, when asked or when the windows moved** —
            // once for the event, in the frame that shows it.
            if repaint.due(layout_of(editor, config, size), editor.take_redraw()) {
                redraw_everything(&mut terminal, editor, &mut markdown)?;
            }
            name_the_window(editor, &mut window_name);
            // **背景那一趟交回來的，每一幀收一批**（§5.93）。收完就畫，所以名單
            // 是在長的，而右上角那個「N+」跟着跳。
            editor.collect_search_results();
            // `:export-as-preview` on a Typst file: the PDF typeset on a
            // thread, collected here.
            editor.collect_typesetting();
            // A package typst downloads for a formula, said on the status
            // line while it comes.
            crate::maths::tell_downloads(editor);
            // Diagnostics follow what was edited since the last frame: a
            // paste, a formatter, a rename in another file.
            editor.move_the_problems();
            // **挑選器的名單也是長出來的**：`空格 f` 的走查跑在旁邊，
            // 每一幀收一批，所以面板立刻就開得出來，不凍着等走完。
            editor.collect_picker_items();
            // 雙鏈: the project's links, read on a thread, land here.
            editor.collect_links_index();
            // How big a cell is in pixels, for the formula float — asked
            // every frame, so a font made bigger is followed.
            if crate::graphics::support() != crate::graphics::Support::None {
                if let Ok(window) = ratatui::backend::Backend::window_size(terminal.backend_mut()) {
                    crate::graphics::note_window(
                        window.columns_rows.width,
                        window.columns_rows.height,
                        window.pixels.width,
                        window.pixels.height,
                    );
                }
            }
            // **The hover panel's clock**, and what it would say of the
            // servers — worded only while a panel is wanted, here, since the
            // loop holds the servers and the drawing does not.
            viewport.hover.tick(std::time::Instant::now());
            viewport.hover.servers = viewport.hover.showing().and_then(|_| {
                crate::hover::server_words(&servers.standing(editor, config), &servers.facts(editor), editor.problem_counts())
            });
            // **The word of the text under the rested pointer**, asked once
            // the rest is long enough (`[editor] mouse_hover_text`).
            ask_the_text(editor, config, Some(size), &mut viewport, &mut servers);
            tell_the_menus(editor, config, ime);
            let began = std::time::Instant::now();
            let completed = match terminal
                .draw(|frame| draw(frame, editor, config, ime, &mut viewport, Pages { settings: settings.panel.as_ref(), genda: Some(&genda), words: Some(&words) }))
            {
                Ok(completed) => completed,
                Err(err) => break Err(err),
            };
            last_frame = began.elapsed();
            painted = std::time::Instant::now();
            // **The page as just drawn, for the keys that come next.** Said
            // only before the draw, it would be the frame before this one:
            // `C-e C-e` would scroll once and `Z jjjj` skip steps.
            if let Some((a, b)) = viewport[editor.live_pane()].drawn_span {
                editor.set_page_span(a, b);
            }
            drawn = wants_picture.is_some().then(|| completed.buffer.clone());
            // **欠着的那一趟搜索，畫完這一幀再跑**，掃描期間屏幕不許完全靜止。
            // 剛畫的那一幀表頭寫着「正在找…」，所以走一本書的那幾
            // 秒裏，屏幕上說得出它在幹什麼。跑完 `continue` 回去再畫一幀，那一幀
            // 上是結果。
            //
            // 同載入碼表那一處的辦法（`loading_the_table`）：先畫一幀說話，再做
            // 那件慢事。
            if editor.take_owed_search() {
                editor.run_owed_search();
                continue;
            }
            // **全部替換一批一批地做**：不給取消，只給進度。
            // 同一個辦法：剛畫的那一幀寫着「正在替換… 1200/3000 個檔」，然後做
            // 八十毫秒，再回來畫一幀。一口氣做完的話，三千個檔是十幾秒的死屏。
            if editor.replacing_a_batch() {
                // **Esc 從隊列裏挑出來，別的鍵照舊排着。** 一批
                // 做完就 `continue`，所以替換期間鍵一個都沒派出去——攢到做完纔
                // 一起落下。中止是唯一一件「現在就要」的事，所以只挑它一個。
                match take_an_escape(&mut inbox) {
                    true => editor.ask_whether_to_stop_replacing(),
                    false => editor.run_a_batch_of_replacing(),
                }
                continue;
            }
            // **欠着的那一次 `gw`，同一個辦法**（#406）：剛畫完的這一幀量出了這一頁
            // 畫了哪一段，落腳點只算那一段裏的。跑完 `continue` 回去再畫一幀，那一
            // 幀上是標籤。
            if editor.take_owed_jump() {
                if let Some((a, b)) = viewport[editor.live_pane()].drawn_span {
                    editor.set_page_span(a, b);
                }
                editor.run_owed_jump();
                continue;
            }
            // `go`/`gu` 同病，同一道門（§5.73）。
            if let Some(only_han) = editor.take_owed_seek() {
                if let Some((a, b)) = viewport[editor.live_pane()].drawn_span {
                    editor.set_page_span(a, b);
                }
                editor.run_owed_seek(only_han);
                continue;
            }
        }
        // …and the picture is of *this* frame, which is the one with no
        // command line across it.
        if let Some(job) = wants_picture {
            let drawn = drawn.take().unwrap_or_default();
            // **Drawn again whole afterwards**: the command's own output is
            // kept off the screen, but a program is free to open the window
            // system's prompts or `/dev/tty` itself, and a cell ratatui does
            // not know was overwritten stays wrong under every later frame.
            let repaint = shot_runs_a_program(&job);
            let said = match job {
                ShotJob::Screen => photograph_the_screen(config, None, &editor.working_dir()),
                // Not the frame: the same program `:shot` uses, told where to
                // put the picture instead of filling the clipboard.
                ShotJob::Png { target } => {
                    photograph_the_screen(config, Some(&target), &editor.working_dir())
                }
                // **The buffer `draw` handed back**, not `current_buffer_mut`.
                // ratatui swaps its two buffers at the end of every `draw` and
                // resets the one it swaps in, so the *current* buffer here is
                // blank paper — which is exactly what `:shot txt` wrote from
                // #189 until this line: a page of empty rows and a footer.
                // Drawing a second time is no answer either: that picture is of
                // the state *after* this frame, and waiting a frame was the
                // whole point.
                ShotJob::Page { target, text } => {
                    let written = match text {
                        true => buffer_to_text(&drawn),
                        false => buffer_to_html(&drawn),
                    };
                    match yumete_core::buffer::write_file_atomically(&target, &written) {
                        Ok(()) => say!("ui.shot-drawn", target.display()),
                        Err(err) => say!("ui.shot-failed", err),
                    }
                }
            };
            editor.set_status(said);
            if repaint {
                terminal.clear()?;
            }
            continue;
        }
        // The page is up; now the 14 MB. Nothing between these two lines is
        // spent before showing something.
        if let Some(load) = deferred.take() {
            let said = load(ime);
            if !said.is_empty() {
                editor.set_status(said);
            }
            editor.set_ime_available(ime.available());
            editor.set_chaifen_available(ime.chaifen_available());
            let words = ime.segmenter();
            if words.is_available() {
                editor.set_segmenter(Box::new(words));
                // The book's own words sit on top of whichever dictionary it
                // turned out to be.
                editor.reload_project_words();
            }
            // The 拆分表 arrives with that same 14 MB, so `:ruby-auto` has
            // something to say only from here on.
            editor.set_reader(Box::new(ime.reader()));
            continue;
        }
        // **`:reload-auto` needs a clock, not a keystroke.** `event::read`
        // blocks, so the case the setting is for — alt-tab away, run a script,
        // come back and look — would produce nothing at all until a key was
        // pressed (Feature #214). Only while it is on: an editor that wakes up
        // twice a second for nobody is an editor that flattens a battery.
        // **The flag that reports a bare Shift is held exactly while yume has
        // the keyboard** (#290). It is the same flag that stops the *system's*
        // input method from composing (#271), so it cannot simply stay on; and
        // a lone Shift is invisible without it, so it cannot simply stay off.
        // Engagement is the line between those two, which is the whole reason
        // 「ABC」 and 「關」 are two states and not one.
        //
        // **Crossing that line is a command, not a gesture**: a space chord is
        // too precious. No chord either: `C-Space` is spent twice over by
        // macOS, and `Shift+Space` is 全/半角 in most system input methods,
        // which are the ones holding the keyboard while yume is 關 —
        // so the one direction that matters most is the one it could not
        // be relied on for. `:yume` says it, and the lone-Shift
        // tap — the switch a writer actually reaches for — needs no key of
        // its own at all.
        if enhanced {
            let want = ime.holding_the_keys();
            if want != all_keys {
                let _ = match want {
                    true => execute!(
                        stdout(),
                        PushKeyboardEnhancementFlags(
                            KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                                | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
                                | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
                                | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES
                        )
                    ),
                    false => execute!(stdout(), PopKeyboardEnhancementFlags),
                };
                all_keys = want;
            }
        }
        // **自動認詞, off the front of the loop** (#448). Opening a file
        // asks for a scan; whether one actually runs is decided here,
        // because only this side knows one is already running and how
        // long ago the last one finished.
        //
        // Warning: **Nothing is said and nothing is opened.** The whole point
        // is that the writer's own words work without being asked for,
        // and a scan nobody asked for must not take the screen, the
        // status line or a tab. `:word-discover` is the one that talks.
        if let Some(ask) = editor.take_detect_request() {
            // Warning: **The path, not the name** (#466). `display_name()` is the
            // file name alone, so a novel laid out as `卷一/ch01.md` and
            // `卷二/ch01.md` gave both volumes one key: opening the second
            // within five minutes of the first counted as 「already scanned」
            // and kept the first volume's words. Every unnamed buffer shared
            // `[scratch]` too.
            let name = editor
                .current_buffer()
                .path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| editor.current_buffer().display_name());
            let due = match &detected {
                // Another file is always due: its words are not the ones in
                // hand, and 自動認詞 reads the file being written.
                Some((was, _)) if *was != name => true,
                Some((_, when)) => when.elapsed() >= DETECT_AGAIN,
                None => true,
            };
            if !detecting && due {
                detecting = true;
                detected = Some((name, std::time::Instant::now()));
                let tx = found_tx.clone();
                // 宇浩's own word list, shared by reference: the thread reads
                // it and touches nothing else the editor owns.
                let seg = ime.segmenter();
                std::thread::spawn(move || {
                    // Warning: **The flag is cleared by this guard, not by the
                    // send** (#476). `found_tx` is held by the main loop, so a
                    // worker that panicked would never disconnect the channel:
                    // `try_recv` would answer `Empty` for ever and 自動認詞
                    // would be off for the rest of the session with nothing
                    // said. Dropping this sends an empty answer, which the
                    // receiver ignores and which unlatches the flag.
                    let _guard = Unlatch(tx.clone());
                    let joins =
                        |w: &str| yumete_cjk::Segmenter::segment(&seg, w).len() == 1;
                    // **This file first, and it keeps its half whatever the
                    // folder says** (#453). Two passes rather than one corpus:
                    // read together, a folder's commonest strings take the cap
                    // and its longer ones absorb this file's — measured, 「宇夢」
                    // goes from 8th of 60 to gone. The words of the chapter
                    // being written are the ones the writer is looking at.
                    // **物化在這條執行緒上，而且只在真的要掃的時候。**
                    // 請求裏帶的是一棵 `Rope`（共享，近乎免費）；帶 `String`
                    // 的話，開一個檔就複製一份整本書，不管這一趟掃不掃。
                    let text = ask.text.to_string();
                    let mine = yumete_core::discover::han_count(&text);
                    let mut out = yumete_core::discover::words(&text, &joins);
                    // **Half the list is this file's, and the list is a share
                    // of what was read** — 200 for a chapter, a thousand for a
                    // novel (`discover::cap`).
                    let mut han = mine;
                    out.truncate(yumete_core::discover::cap(mine));
                    if let Some(folder) = &ask.folder {
                        let (near, _, near_han) =
                            yumete_core::editor::detect_words_in(folder, &joins);
                        han += near_han;
                        let room = yumete_core::discover::cap(han);
                        for found in near {
                            if out.len() >= room {
                                break;
                            }
                            if !out.iter().any(|f| f.word == found.word) {
                                out.push(found);
                            }
                        }
                    }
                    let _ = tx.send((out, han));
                });
            }
        }
        // …and the answer, whenever it turns up. **Not waited for**: the loop
        // blocks on the terminal, so a scan that finishes while nobody is
        // typing lands on the next turn — the next key, click or resize — and
        // that is the first moment it could have mattered anyway.
        if let Ok((found, _han)) = found_rx.try_recv() {
            detecting = false;
            install_detected(editor, &found);
        }
        // **語言服務器**（#53/#54）: start what this file needs, tell it what
        // changed, and take whatever has come back. Both halves are
        // non-blocking; what is not here yet lands on the next turn round.
        servers.follow(editor, config);
        servers.forget_closed_files(editor);
        // `:lsp-restart`, `:lsp-stop`, `:lsp-info`: after `follow`, so a
        // restart starts the new one on this same turn.
        if let Some(control) = editor.take_lsp_control() {
            servers.obey(control, editor, config);
        }
        // **yumete 自己的設定檔，也要有人挑毛病。** 同一個鉤子，不開服務器：
        // 查的規矩本來就在手上，畫的地方（槽邊的標記、診斷面板）也是現成的。
        config_watch.follow(editor);
        crate::settings::answer_config_check(editor);
        // **`:info`：這份檔案是什麼。** 核心把那張表排好，這一頭只填
        // 「哪幾個服務器在看着它」那一行——同 `:yume-where`，答案是一頁，而那一
        // 行只有前端知道。擺在 `follow` 後面：剛打開的那一份要先起得了服務器，
        // 這一行纔不是空的。
        if editor.take_file_info_request() {
            let standing = servers.standing(editor, config);
            let checking = matches!(standing, crate::server::Standing::Serving(_));
            let report = editor.file_report(standing_in_words(&standing), checking);
            editor.open_report(&say!("file.title"), &report);
            editor.set_status(say!("file.opened"));
        }
        // `gd` 的問題跟在 `follow` 後面——服務器得先知道這個檔（見 `ask`）。
        servers.ask(editor, config);
        servers.ask_what(editor, config);
        // The signature's 120 ms re-ask, if it has come round (helix's rule).
        editor.signature_tick();
        servers.ask_signature(editor, config);
        servers.ask_next(editor, config);
        let mut server_said_something = servers.collect(editor);
        // What a server said of the word the pointer rests on; dropped when
        // the pointer has left that word.
        if let Some(told) = servers.take_pointed() {
            // A code block that names no language is written in the page's.
            viewport.hover.text_answered(told.map(|told| told.coloured(editor.code_language())));
        }
        // **回退那一句要在同一趡發出去。** `collect` 才是「服務器說沒有
        // 簽名」落地的地方（`show_signature(None)`），而排在它前面的話那一句要等下一輪
        // 循環——下一輪往往是下一次按鍵，而那時候正文已經改了。
        servers.ask_signature_doc(editor, config);
        // **The page window**: after `collect`, where tinymist's
        // answers land. A window that cannot be drawn after all, opened by
        // `:preview`, becomes the browser's preview.
        // The previews moved to where they belong first: the following
        // ones to the document the keys are in, those of a document closed
        // to another, or closed.
        editor.steer_previews();
        if markdown.follow(editor, config) {
            server_said_something = true;
        }
        match pages.follow(editor, &mut servers, config) {
            crate::page_window::Outcome::Nothing => {}
            crate::page_window::Outcome::Redraw => server_said_something = true,
            crate::page_window::Outcome::Browser { preview, path, why } => {
                let locked = editor.preview_is_locked(preview);
                editor.close_preview(preview);
                editor.show_in_the_browser(path, yumete_core::buffer::PreviewKind::Typst, locked);
                browser_why = Some(why);
                server_said_something = true;
            }
        }
        // **在等回話就讓那八個點轉起來**（#426）。`Servers` 住在前端這一側，核心
        // 看不見它，所以每一輪說一聲——同 `note_the_server` 那一條。
        let spinning = editor.server_busy_since().is_some();
        let missing = editor.server_is_missing();
        editor.note_the_server_is_busy(servers.busy_since(editor));
        editor.note_the_server_is_missing(servers.standing(editor, config).is_missing());
        if spinning != editor.server_busy_since().is_some() || missing != editor.server_is_missing() {
            server_said_something = true;
        }
        if std::mem::take(&mut servers.filled) {
            server_said_something = true;
        }
        if let Some(word) = servers.says.take() {
            editor.set_status(word);
            // **這一句也要當場畫出來**：打開 `.py` 就要收到那句「找不到 ty、ruff…」，
            // 不必按一下鍵纔冒出來。
            //
            // Warning: **同一族。** `follow`/`ask_*`/`collect` 全排在
            // 畫之後，所以它們寫進狀態欄的任何一句都要等下一次按鍵。`says` 是
            // **另一條路**——它由 `follow` 寫，`collect` 回 `false` 的那些輪次照樣有話說。
            server_said_something = true;
        }
        // **服務器說了話就回頭再畫一幀。**
        //
        // Warning: **這一輪的畫早就畫完了**：畫在上面（`Stage::Drawing`），問答在這
        // 裏，順序是死的。答案落進編輯器的時候屏幕上是問之前那一幀，而答案一
        // 落，`due_in()` 就說「沒什麽欠着的了」——底下那一句 `recv` 於是一直
        // 等，等到下一次按鍵纔畫。症狀：`空格 k` 按下去定義不出來，隨手挪一下
        // 光標再挪回來它纔出來（挪回來那一下正好把光標送回問的那一格）。
        //
        // `collect` 回的是「這一輪有沒有東西來」，這裏接住它。
        // Warning: 同一族還有「循環醒不醒」（`server.rs` 的 `waiting` 那段註釋），那是
        // 另一半。
        if server_said_something {
            continue;
        }
        diag::beat(diag::Stage::Reading, 0);
        let arrived = match inbox.pop_front() {
            Some(event) => Ok(event),
            // **Wait with a deadline when, and only when, something is owed.**
            // `autosave_due_in` is `None` unless a crash right now would take
            // writing the recovery copy does not have — so an idle editor with
            // nothing unsaved still blocks forever and costs nothing, and one
            // that has just been typed in wakes once, writes, and goes back to
            // blocking. That one wake is the throttle's trailing edge (#383):
            // without it the last few seconds of typing would be written only
            // by the *next* keystroke, and pausing to think means there is no
            // next keystroke.
            //
            // **The 改動條 owes one too.** It is compared against
            // the *buffer*, so it has to be worked out again after an edit
            // — and 「after」 is 「when the typing stops」: any key restarts this
            // wait, so a 300 ms deadline is a debounce with no clock of its own
            // to keep. Whichever deadline is nearer wins; both ticks are asked
            // on the way round and each is a no-op unless it is really owed.
            None => match [
                editor.autosave_due_in(),
                editor.vcs_due_in(),
                // A side-by-side diff's whole-text pass, once the typing stops.
                editor.diff_due_in(),
                editor.status_due_in(),
                // A lit yank goes out on time, with no key to wake the loop.
                editor.yank_flash_due_in().filter(|_| config.editor.yank_flash),
                // 跟着光標的那一問（`空格 K`）：光標停穩三百毫秒就該問一句。
                editor.docs_due_in(),
                // The signature asked again once the typing has been still.
                editor.signature_due_in(),
                // A long 大綱, rebuilt once the typing has been still.
                editor.lists_due_in(),
                // The settings panel's files, changed outside while it is open.
                settings.due_in(),
                // The typing trainer's clock, shown running.
                genda.due_in(),
                // Warning: **磁碟那一眼是鬧鐘之一，不是它自己一條路。** 自動重載若在這一段
                // **之前**自己 `recv_timeout(兩秒)` 然後 `continue`，它一開——而它是出廠
                // 默認——底下這張鬧鐘表整個算不到：跟着光標那一問的三百毫秒要等到兩秒
                // 那一跳纔發得出去，答案再等下一跳纔收得到，即時文檔要等三到五秒。
                editor.disk_due_in(),
                // 搜索在旁邊跑的時候要醒過來收（同上面那幾個鬧鐘）。
                editor.searching_due_in(),
                // The PDF of `:export-as-preview`, typeset on a thread.
                editor.typesetting_due_in(),
                // 挑選器的走查在旁邊跑的時候同理。四十毫秒比轉圈那一格（八十）還
                // 密，所以腳注那個圈靠它就轉得起來，不必另加一個鬧鐘。
                editor.filling_due_in(),
                servers.due_in(),
                // The page window: the typing still long enough, the cursor
                // settled long enough to be followed.
                pages.due_in(),
                // The Markdown preview: the typing still long enough.
                markdown.due_in(),
                // The browser's Markdown page, likewise.
                md_page.as_ref().and_then(MdPage::due_in),
                // A scrollbar over a very long book, counted again once the
                // typing has been still.
                viewport.rows.due_in(),
                // 轉圈那八個點：不給這個數，它畫一格就睡着了，於是那八個點成
                // 了一個不動的點（同上面那幾個鬧鐘）。
                spinner::due_in(editor.server_busy_since()),
                // The pointer resting long enough for a hover panel.
                viewport.hover.due_in(std::time::Instant::now()),
                // A half-pressed sequence waiting long enough for its key menu.
                viewport.key_menu.due_in(std::time::Instant::now()),
                // A pager's input that has arrived and is not shown yet.
                editor.inflow_due_in(),
            ]
                .into_iter()
                .flatten()
                .min()
            {
                None => match events.recv() {
                    Ok(Arrival::Terminal(outcome)) => outcome,
                    // Back to the top, where `collect` takes the answer.
                    Ok(Arrival::Answer) => continue,
                    Ok(Arrival::HungUp) => break Ok(()),
                    // The reader is gone, which is the terminal saying it is done.
                    Err(_) => break Ok(()),
                },
                Some(wait) => match events.recv_timeout(wait) {
                    Ok(Arrival::Terminal(outcome)) => outcome,
                    Ok(Arrival::Answer) => continue,
                    Ok(Arrival::HungUp) => break Ok(()),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        editor.vcs_tick();
                        editor.diff_tick();
                        editor.autosave_tick();
                        editor.status_tick();
                        editor.yank_flash_tick();
                        // 自動重載那一眼和別的鬧鐘一起排隊，所以也要在這裏問一句。
                        // 自己節流，所以不到兩秒按幾次都不花什麽。
                        editor.disk_tick();
                        settings.watch(editor);
                        // One frame is redrawn on the way round — the loop
                        // draws at its head — and exactly one, because writing
                        // the copy makes the draft no longer stale and the next
                        // pass goes back to blocking with no deadline at all.
                        continue;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
                },
            },
        };
        // **One place, on the way in.** Anything that is not a key and is not a
        // wheel notch is about to move the caret — a click, a drag, a paste —
        // and a half-typed word must be ended *before* it does (#336). Put at
        // the branches instead, this was three call sites and two of them were
        // missing; put here, an event kind added tomorrow is covered the day it
        // is added. (#350 is the general form of that.)
        if let Ok(event) = &arrived {
            if moves_the_caret(event, editor.picker().is_some()) {
                end_the_composition(ime, editor);
            }
            // **The hover panel hears everything first**: the pointer coming
            // to a cell, and whatever puts a panel away.
            let pages = settings.open() || genda.open() || words.open();
            let before = viewport.hover.on_screen();
            // The page's size is wanted only to tell whether the pointer
            // is still on the word a rest is about.
            let size = viewport.hover.word().and_then(|_| terminal.size().ok());
            hear_for_the_hover(editor, config, size, &mut viewport, event, pages, std::time::Instant::now());
            pointer_only = matches!(event, Event::Mouse(m) if m.kind == MouseEventKind::Moved)
                && !before
                && viewport.hover.showing().is_none();
        }
        match arrived {
            Ok(Event::Key(key)) => {
                // A lone-Shift tap answers 中/ABC; other Shift activity is
                // swallowed so it never reaches the editor.
                match shift.update(&key) {
                    ShiftResult::Tap(tapped) => {
                        route_a_shift_tap(ime, editor, &mut settings, &mut genda, &mut borrowed, tapped);
                        continue;
                    }
                    ShiftResult::Consumed => continue,
                    ShiftResult::Pass => {}
                }
                if !is_actionable(key.kind) {
                    continue;
                }
                let (code, mods) = normalize_shift(key.code, key.modifiers);
                // 設置面板開着：鍵歸它；它打字的時候（一項的值、搜索）鍵還給命令行。
                // **Not `continue`**: a key the panel takes may write a
                // change, and the reload below has to run for it to take effect.
                settings.composing = ime.is_composing();
                let taken = settings.took(editor, map_key(code, mods))
                    || genda.took(editor, ime, map_key(code, mods), code == KeyCode::F(3))
                    || words.took(editor, ime, map_key(code, mods));
                // **A value in its cell is typed with its own editor**: the
                // keys the panel gives back, and the IME, go to it as they go
                // to the text, and it goes back to the panel after the key.
                let mut lent = match taken {
                    false => settings.lend_cell(),
                    true => None,
                };
                // …and so is the typing trainer's pad.
                let mut pad = match taken || lent.is_some() {
                    false => genda.lend_pad(),
                    true => None,
                };
                let main = &mut *editor;
                let (quit, answered) = {
                    let editor: &mut Editor = match (lent.as_deref_mut(), pad.as_deref_mut()) {
                        (Some(cell), _) => cell,
                        (None, Some(pad)) => pad,
                        (None, None) => main,
                    };
                    // The stand-in for a Shift this terminal cannot report (#339).
                    // It asks yume the same question the tap does, so a rebound
                    // Shift is rebound here too; outside a place that composes
                    // there is nothing to commit, so it is only the switch.
                    // Warning: **`C-^` is vim's in vim's Normal mode**: the
                    // previous file, so the key goes to the keymap even when it
                    // is the one named. While typing it is vim's own
                    // `i_CTRL-^`, the language switch, whatever key is named.
                    let caret = editor.key_preset() == yumete_core::KeyPreset::Vim
                        && mods.contains(KeyModifiers::CONTROL)
                        && matches!(code, KeyCode::Char('^' | '6'));
                    let vims_own = caret && !composes_here(editor) && editor.mode() == Mode::Normal;
                    let vims_switch = caret && composes_here(editor);
                    if !taken && ime.available()
                        && ime.engaged()
                        && !vims_own
                        && (vims_switch || language_key(config).is_some_and(|k| is_language_key(k, code, mods)))
                    {
                        borrowed.answered_in(editor.mode());
                        match composes_here(editor) {
                            true => {
                                if ime.press_modifier(FuncKey::ShiftL) {
                                    editor.insert_committed(&ime.take_committed());
                                }
                            }
                            false => ime.toggle_language(),
                        }
                        (false, true)
                    } else {
                        let consumed = !taken && composes_here(editor)
                            && ime.available()
                            && ime.engaged()
                            && ime_handle(ime, editor, code, mods);
                        let mut quit = false;
                        if !consumed && !taken {
                            if let Some(k) = map_key(code, mods) {
                                // Shift with an arrow, Home or End is a key of
                                // its own only where the editor selects with it.
                                let k = match mods.contains(KeyModifiers::SHIFT) && editor.selects_with_shift() {
                                    true => k.shifted().unwrap_or(k),
                                    false => k,
                                };
                                // Kept for the crash report, and for nothing else: a
                                // push of a `Copy` enum into a ring of 64 (#300).
                                diag::note_key(k);
                                diag::beat(diag::Stage::Key, 0);
                                quit = editor.on_key(k) == KeyOutcome::Quit;
                            }
                        }
                        (quit, false)
                    }
                };
                // The cell's editor never ends the session: a `ZZ` in a cell
                // is nothing.
                match (lent, pad) {
                    (Some(cell), _) => settings.take_back_cell(cell),
                    (None, Some(pad)) => genda.take_back_pad(editor, pad),
                    (None, None) if quit => break Ok(()),
                    (None, None) => {}
                }
                genda.settle(editor, ime);
                words.settle(editor, ime);
                // The key menu's clock hears of every key, not only of the
                // frames drawn: a sequence ended and begun again between two
                // frames is a new sequence (`crate::key_menu`).
                viewport.key_menu.follow(half_pressed(editor), std::time::Instant::now());
                if answered {
                    continue;
                }
                // `:scheme` and `:chaifen` configure the IME, which the core
                // cannot reach; each leaves a request here and the answer goes
                // back, so the next toggle starts from what the engine did.
                // `Space y` reaches the system clipboard through the terminal
                // itself (OSC 52) — no library, and the only route that
                // survives ssh and tmux, which is where this editor is often
                // run. A terminal may refuse it; nothing here can tell.
                // `:word-list reload` — the dictionary is the front end's to
                // build (it holds the IME and knows the data directory), and
                // the level the reader chose survives the rebuild.
                if editor.take_words_request() {
                    let level = editor.word_level();
                    editor.set_segmenter(choose_words(ime, level));
                    editor.set_status(say!("word.lists-reread", editor.words_in_force()));
                }

                if let Some(text) = editor.take_clipboard_request() {
                    let _ = write!(io::stdout(), "\x1b]52;c;{}\x07", graphics::base64(text.as_bytes()));
                    let _ = io::stdout().flush();
                }
                // …and reading it needs the platform, because almost every
                // terminal refuses an OSC 52 read.
                // **粘貼面板開了：讀一次剪貼板給它畫。**
                // 讀不着就交 `None`，那一格照舊空着——一句「讀不了」擺在狀態欄上
                // 是錯的，開那扇面板的人問的不是剪貼板。
                if editor.take_clipboard_peek() {
                    editor.set_clipboard_seen(read_clipboard());
                }
                if let Some(how) = editor.take_clipboard_read() {
                    match read_clipboard() {
                        Some(text) => editor.provide_clipboard(&text, how),
                        None => editor.set_status(clipboard_unreadable()),
                    }
                }
                        // `:preview` — the real typesetter, in the background. Its
                // address arrives on a later turn of the loop.
                // `C-z` (helix's `suspend`): the terminal goes back to the
                // shell as it would on the way out, and comes back on `fg`.
                if editor.take_suspend_request() {
                    system_ime.release();
                    match suspend_to_the_shell(&mut terminal, enhanced, all_keys) {
                        Ok(true) => last_caret = None,
                        Ok(false) => editor.set_status(say!("shell.cannot-suspend")),
                        Err(err) => editor.set_status(say!("shell.cannot-run", err)),
                    }
                }
                // `:sh` brings the answer back; `:!` hands over the screen.
                if let Some(want) = editor.take_shell_request() {
                    use yumete_core::editor::How;
                    match want.how {
                        How::Terminal => {
                            // The screen is about to belong to somebody
                            // else's program, which may well want a person to
                            // type into it. Give the system's input method
                            // back first; the next turn of the loop, which is
                            // after that program has finished, takes it again.
                            system_ime.release();
                            match hand_over(&mut terminal, &want.line, &events, &editor.working_dir(), enhanced, all_keys, &mut system_ime) {
                                Ok(status) => editor.set_status(
                                    failed_run(&want.line, &status).unwrap_or_else(|| say!("shell.finished", want.line)),
                                ),
                                Err(err) => editor.set_status(say!("shell.cannot-run", err)),
                            }
                            editor.check_the_disk_now();
                            last_caret = None;
                        }
                        // A program that draws the whole screen: back to the
                        // editor the moment it ends, the files it chose
                        // opened and the disk looked at again.
                        How::Program { dir, chooser } => {
                            system_ime.release();
                            match hand_over_program(&mut terminal, &want.line, &dir, enhanced, all_keys) {
                                Ok(status) => {
                                    if let Some(file) = chooser {
                                        if let Ok(chosen) = std::fs::read_to_string(&file) {
                                            editor.open_chosen(&chosen);
                                        }
                                        let _ = std::fs::remove_file(&file);
                                        if let Some(dir) = file.parent() {
                                            let _ = std::fs::remove_dir(dir);
                                        }
                                    } else if let Some(said) = failed_run(&want.line, &status) {
                                        editor.set_status(said);
                                    }
                                }
                                Err(err) => editor.set_status(say!("shell.cannot-run", err)),
                            }
                            editor.check_the_disk_now();
                            last_caret = None;
                        }
                        // Showing you the run: the complaints belong with the
                        // answer, since between them they are what happened.
                        How::Capture => match run_capturing(
                            &want.line,
                            None,
                            &editor.working_dir(),
                        ) {
                            Ok(ran) => {
                                let mut text = ran.said;
                                text.push_str(&ran.complained);
                                editor.provide_shell_output(&want.line, &text);
                            }
                            Err(err) => editor.set_status(say!("shell.cannot-run", err)),
                        },
                        // Editing your text: a command that failed does not get
                        // to touch it. `tr -D ' '` is a typo, and its answer is
                        // an error message — replacing a paragraph with that is
                        // an edit nobody asked for, undoable or not.
                        How::Pipe(input, put) => match run_capturing(&want.line, Some(&input), &editor.working_dir()) {
                            Ok(ran) if ran.ok => {
                                // `A-|`（`Put::Nowhere`）是「送出去就算了」：命令
                                // 跑過了，稿子一個字不動。
                                if put != yumete_core::editor::Put::Nowhere {
                                    editor.provide_pipe_output(&ran.said, put);
                                }
                                if !ran.complained.trim().is_empty() {
                                    editor.set_status(say!("shell.replaced-with-complaints", ran.why()));
                                }
                            }
                            Ok(ran) => editor.set_status(say!("shell.left-alone", ran.why())),
                            Err(err) => editor.set_status(say!("shell.cannot-run", err)),
                        },
                        // Same rule as `Pipe`, for the same reason and with
                        // more riding on it: opencc exiting non-zero means the
                        // conversion did not happen, and a manuscript is not
                        // overwritten with an error message. Judged by the
                        // **exit code alone** — a converter that complains on
                        // stderr while succeeding is still a converter that
                        // succeeded.
                        // helix's `$`: one run for each selection, judged by
                        // its exit code alone.
                        How::Keep(inputs) => {
                            let mut kept = Vec::new();
                            for input in &inputs {
                                match run_capturing(&want.line, Some(input), &editor.working_dir()) {
                                    Ok(ran) => kept.push(ran.ok),
                                    Err(err) => {
                                        editor.set_status(say!("shell.cannot-run", err));
                                        break;
                                    }
                                }
                            }
                            if kept.len() == inputs.len() {
                                editor.provide_kept(&kept);
                            }
                        }
                    }
                }
                // **What a language was told to run** (Feature #197): the
                // editor says which verb and which file, the config says what
                // to run, and the front end is the only one that can run it.
                if let Some(want) = editor.take_language_run() {
                    let said = run_for_language(editor, config, &want);
                    editor.set_status(said);
                }
                // **A link the reader followed** (Feature #285). The editor
                // has already decided this is `http` or `https` and refused
                // everything else; all that is left is handing it over, as one
                // argument, with no shell anywhere in the path.
                if let Some(url) = editor.take_open_request() {
                    show(&url);
                }
                if let Some(want) = editor.take_preview_request() {
                    use yumete_core::editor::Preview;
                    match want {
                        // **The page window**: opened when this terminal
                        // draws pictures and tinymist is new enough;
                        // otherwise said why, or, from `:preview`, the
                        // preview shown in the browser instead.
                        Preview::Window { path, syntax, fallback, locked } => {
                            // A Markdown file's own preview: drawn here, so
                            // only the terminal can refuse it.
                            let markdown = syntax == yumete_core::syntax::Syntax::Markdown;
                            let why = match markdown {
                                true => crate::md_window::why_not(),
                                false => crate::page_window::why_not(syntax, &servers, config, editor),
                            };
                            let main = crate::page_window::absolute(&path);
                            let kind = yumete_core::buffer::PreviewKind::for_syntax(syntax);
                            match why {
                                None => {
                                    if editor.open_page_window_of(main.clone(), kind, locked).is_some() && !markdown {
                                        if let Some(id) = editor.preview_of(&main) {
                                            pages.opened(id, fallback);
                                        }
                                    }
                                }
                                Some(why) if fallback => {
                                    editor.show_in_the_browser(main, kind, locked);
                                    browser_why = Some(why);
                                }
                                Some(why) => editor.set_status(say!("preview.or-the-browser", why)),
                            }
                        }
                        // Already in the browser: hand back the address and
                        // open the page again. Starting it afresh is a fresh
                        // compile of the whole book to answer 「where was that
                        // page?」.
                        Preview::Show => {
                            if let Some(url) = editor.preview_at().map(str::to_string) {
                                show(&url);
                                editor.set_status(say!("preview.running", url));
                            }
                        }
                    }
                }
                // **The browser shows what the editor says it shows**: the
                // following preview moved, another preview put there, or
                // none — what serves it is started, moved or stopped to match.
                follow_in_the_browser(editor, config, &mut job, &mut md_page, &mut browser_why);
                if let Some(running) = job.as_mut() {
                    if let Ok(said) = running.said.try_recv() {
                        if let Some(url) = said.page {
                            // A page already open at this address
                            // reconnects by itself: tinymist's page dials
                            // its server again every second.
                            if running.shown.as_deref() != Some(url.as_str()) {
                                show(&url);
                            }
                            // Remembered, not just said: a line on the status
                            // bar is gone by the next keystroke, and the
                            // address is what a writer comes back to ask for.
                            editor.set_preview_at(Some(url.clone()));
                            editor.set_status(say!("preview.running", url));
                        }
                        // **這一下之後，正文就不必存盤也看得見了。**
                        // 見 `Job::listen_in`。
                        if let Some(at) = said.control {
                            running.listen_in(&at);
                        }
                    }
                    // **正文一變就推過去**，節流交給服務器自己的 `refresh_style`
                    // ——它每收一條就重編一次，而重編是增量的（量過：68 µs）。
                    //
                    // Warning: **推的是眼前這一個緩衝區，不一定是被預覽的那一個。** 一
                    // 本書是一份主文件 `include` 幾十章，而寫的人整天待在**章**裏
                    // ——只推主文件就等於這個功能對長篇一次都不生效。`updateMemory
                    // Files` 認的是路徑，主文件也好一章也好都收得下。
                    //
                    // Warning: **但只推這本書裏的檔**：判準是它在被預覽那個檔的目錄底下。
                    // 開着預覽去改隔壁項目的一個 `.md`，把它塞進這個排版器的虛擬
                    // 檔案系統裏是沒有道理的。
                    let buffer = editor.current_buffer();
                    if let Some(path) = buffer.path() {
                        let book = running.named.parent().map(std::path::Path::to_path_buf);
                        let here = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                        if book.is_some_and(|root| here.starts_with(root)) {
                            let version = (buffer.id(), buffer.revision());
                            // Warning: **問在造字串之前。** `rope().to_string()` 把整
                            // 份稿子複製一遍，而九成九的幀正文沒動——無條件跑的話，
                            // 一章三百 KB 就是每一幀三百 KB。
                            if running.wants(version) {
                                let text = buffer.rope().to_string();
                                running.push(&here, &text, version);
                            }
                            // 光標也告訴它，預覽就跟着走（`preview::panel_scroll_to`）。
                            let rope = buffer.rope();
                            let at = editor.cursor().min(rope.len_chars());
                            let line = rope.char_to_line(at);
                            let character = at - rope.line_to_char(line);
                            running.look_at(&here, (buffer.id(), line, character));
                        }
                    }
                }
                // **`:reload-config`：重讀設定檔，推一遍**：設置在下次啓動時生效，
                // 或者用這一個命令當場生效。
                //
                // Warning: **同一支 `apply`，啓動叫的那一支。** 換一份 `Config` 只讓
                // 前端**畫**得不一樣（配色、邊欄寬、行號那一族是每一幀直接讀它
                // 的）；推進 `Editor` 的那一批要再推一遍，而那正是把它抽出來的
                // 理由——否則這裏要把一百多行再抄一遍，抄漏的那一項就是一個
                // 「重載之後悄悄退回舊值」的洞。
                //
                // Warning: **`layout` 傳 `None`**：`-v` 是這一趟啓動的答案，重載說了
                // 不算——這時候配置說什麼就是什麼。
                reload_and_settle(editor, config, ime, &mut system_ime, &mut settings, &mut was_themed);
                if let Some(tag) = editor.take_scheme_request() {
                    // `:yume` **is** an answer
                    // about the language, typed on the command line that
                    // borrowed it. Putting the borrow back afterwards would
                    // undo the command the writer had just run, silently, one
                    // keystroke later.
                    //
                    // **Spelled the way the request is spelled** (#412): not
                    // `+` and `-`, which nothing sends since there are three
                    // answers to give (#290) — asking for those would let the
                    // undoing this line exists to prevent quietly come back.
                    if answers_the_language(&tag) {
                        borrowed.settled();
                    }
                    // The page says what it is doing before it stops answering
                    // for a tenth of a second (#341).
                    if loading_the_table(&tag, ime) {
                        editor.set_status(say!("ime.loading"));
                        if let Err(err) =
                            terminal.draw(|frame| draw(frame, editor, config, ime, &mut viewport, Pages::default()))
                        {
                            break Err(err);
                        }
                    }
                    // `:yume-where` answers with a page, not a line — see
                    // `where_report`. Everything else rides `switch_scheme`.
                    if tag == "where" {
                        let report = where_report(ime);
                        editor.open_report(&say!("yume.where.name"), &report);
                        editor.set_status(say!("yume.where.opened"));
                    } else {
                        editor.set_status(switch_scheme(ime, &tag, config));
                    }
                    editor.set_ime_available(ime.available());
                    editor.set_chaifen_available(ime.chaifen_available());
                    // The scheme's own language data may be better than what
                    // was loaded before it.
                    let words = ime.segmenter();
                    if words.is_available() {
                        editor.set_segmenter(Box::new(words));
                    }
                    // A 自定義方案 may bring its own 拆分表, so the readings
                    // are re-read with the scheme.
                    editor.set_reader(Box::new(ime.reader()));
                }
                // `:chaifen` configures the IME, which the core cannot reach;
                // it leaves the request here and the answer goes back, so the
                // next toggle starts from what the engine actually did.
                // Keep a recovery copy of anything unsaved (Feature #79).
                // Throttled inside, so this is a clock check on most keys.
                editor.autosave_tick();
                // …and ask the disk whether the file moved under us
                // (Feature #214). Throttled inside too, and **on by default**.
                // Also asked on the idle path above, which is where it
                // matters.
                editor.disk_tick();
                // **預覽：打到一半就照它畫**（helix 的三個 prompt 事件）。
                //
                // 記下的舊樣子歸這裏管，不歸命令管——命令只說「照這個畫」，
                // 放回去是命令行的事（`prompt.rs` 的 `end_a_trial`）。
                if let Some(trial) = editor.take_trial() {
                    use yumete_core::editor::{Shown, Trial};
                    match trial {
                        Trial::Show(Shown::Theme(name)) => {
                            // 頭一次纔記：一路打下去中間那幾個樣子都不是原樣。
                            if was_themed.is_none() {
                                was_themed = Some(crate::theme::snapshot());
                            }
                            // 不報話：預覽不是一件做完的事。
                            let _ = set_theme(config, Some(name), None);
                        }
                        Trial::Undo => {
                            if let Some(was) = was_themed.take() {
                                crate::theme::put_back(was);
                            }
                        }
                        Trial::Keep => was_themed = None,
                    }
                }
                let quiet = editor.take_theme_replayed();
                if let Some((name, mood)) = editor.take_theme_request() {
                    let said = set_theme(config, name, mood);
                    if !quiet {
                        editor.set_status(said);
                    }
                }
                if let Some(on) = editor.take_fill_request() {
                    let on = crate::theme::set_fill(on, config);
                    if !quiet {
                        editor.set_status(match on {
                            true => say!("theme.fill-on"),
                            false => say!("theme.fill-off"),
                        });
                    }
                }
                if let Some(word) = editor.take_annotation_request() {
                    editor.set_status(annotate(ime, word.as_deref()));
                }
            }
            // Text arriving whole, from the system clipboard by way of the
            // terminal. It is inserted as writing, never run as keys.
            // **…unless the settings panel is open**: then it
            // is the panel's, and the document behind it is not touched.
            Ok(Event::Paste(_)) if genda.pasted() || words.pasted() => {}
            Ok(Event::Paste(text)) => {
                if !settings.pasted(editor, &text) {
                    editor.paste_text(&text);
                    // A paste into the panel's search narrows it too.
                    settings.settle(editor);
                }
            }
            // **The settings panel takes the mouse while it is open**: a click
            // picks a row, the wheel walks the list, and nothing reaches the
            // document behind it — no caret moved, no selection left, no
            // scroll — the `:` line over the panel included.
            // The typing trainer is the keyboard's alone.
            Ok(Event::Mouse(_)) if genda.open() || words.open() => {}
            Ok(Event::Mouse(mouse)) if settings.open() => {
                let pointer = match mouse.kind {
                    MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                        let notches = 1 + drain_the_flick(mouse.kind, &events, &mut inbox);
                        Some(settings_page::Pointer::Wheel { back: mouse.kind == MouseEventKind::ScrollUp, notches })
                    }
                    MouseEventKind::Down(MouseButton::Left) => Some(settings_page::Pointer::Click),
                    _ => None,
                };
                if let Some(pointer) = pointer {
                    settings.mouse(editor, pointer, mouse.column, mouse.row);
                    // A click on a value in a choice's list writes it, and the
                    // wheel there tries a theme.
                    reload_and_settle(editor, config, ime, &mut system_ime, &mut settings, &mut was_themed);
                }
            }
            Ok(Event::Mouse(mouse)) => match mouse.kind {
                // A notch moves `[editor] wheel_step` 縱 — three by default,
                // the three lines a terminal scrolls by, counted in the unit
                // the page is set in and settable with `:wheel` (#222).
                //
                // **The whole flick is taken at once** (Feature #268). A wheel
                // sends one event per notch and a trackpad sends hundreds per
                // gesture; a frame drawn for each is a frame the terminal has
                // to paint, and a fast scroll down 資治通鑑 measured 3000
                // frames and 60 MB of escape sequences — long enough that the
                // reader's only way out was to kill the tab. Reading the rest
                // of the burst first turns a flick into one scroll and one
                // frame.
                MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                    diag::beat(diag::Stage::Wheel, 0);
                    let notches = 1 + drain_the_flick(mouse.kind, &events, &mut inbox);
                    diag::beat(diag::Stage::Scrolling, notches as u64);
                    wheel_scroll(editor, config, terminal.size().ok(), &mut viewport, mouse, notches, ime.is_composing());
                }
                MouseEventKind::Down(MouseButton::Left)
                | MouseEventKind::Drag(MouseButton::Left)
                | MouseEventKind::Up(MouseButton::Left) => {
                    left_button(editor, config, terminal.size().ok(), &mut viewport, &mut pointer, mouse);
                }
                _ => {}
            },
            // The release is not coming: whatever was held when focus left is
            // not a tap any more. Upstream keeps a `reset` for exactly this,
            // and without calling it the *next* genuine tap is eaten.
            Ok(Event::FocusLost) => {
                shift.reset();
                // **And give the keyboard back** — the window in front is
                // somebody else's, and arriving there in a layout yumete
                // chose is worse than anything this feature prevents.
                system_ime.set_focus(false);
                ime.save_learning();
            }
            Ok(Event::FocusGained) => {
                system_ime.set_focus(true);
                ime.refresh_user_words();
            }
            Ok(_) => {}
            Err(err) => break Err(err),
        }
    };

    // What this session learned is written before the process goes.
    ime.save_learning();
    // A preview server outlives nothing: it was started for this session and
    // has no reason to go on holding a port after it.
    if let Some(mut running) = job.take() {
        let _ = running.child.kill();
        let _ = running.child.wait();
    }
    if let Some(page) = md_page.take() {
        page.remove();
    }
    forget_the_server();
    // **語言服務器也不活過這一場**（#53/#54）：`shutdown`/`exit` 先說，說不動
    // 就殺掉——這一步跑在終端交還回去的路上，留一個孩子在後面握着管道，下一次
    // 跑起來的 yumete 會撞上它。
    servers.stop();

    let _ = execute!(
        stdout(),
        DisableBracketedPaste,
        DisableMouseCapture,
        SetCursorStyle::DefaultUserShape
    );
    MOUSE_HELD.store(false, std::sync::atomic::Ordering::Relaxed);
    // **Give the terminal its own three colours back** (#493, #502). They
    // outlive the process, so a page that set them and did not put them back
    // leaves the reader's shell wearing yumete's ink and paper.
    let _ = write!(stdout(), "\x1b]110\x07\x1b]111\x07\x1b]112\x07");
    // …and the formulas it was shown: a picture stays in the
    // terminal until it is freed.
    let _ = stdout().write_all(&crate::graphics::release_all());
    if enhanced {
        if all_keys {
            let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
        }
        let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
    }
    // `try_restore`, not `restore`: the latter prints its failure with
    // `eprintln!`, which panics when the terminal is gone (the window closed),
    // and a panic here would run the restore hook again and abort, before any
    // recovery copy was written. For the same reason the
    // terminal is not dropped: its `Drop` shows the cursor and prints when it
    // cannot. The cursor is shown here, quietly.
    let _ = terminal.show_cursor();
    std::mem::forget(terminal);
    let _ = ratatui::try_restore();
    result
}

/// **`:reload-config`, and the settings panel's answers** — after a key
/// (and after a click, which can write a value too).
///
/// Warning: **同一支 `apply`，啓動叫的那一支。** 換一份 `Config` 只讓前端**畫**得
/// 不一樣；推進 `Editor` 的那一批要再推一遍。`layout` 傳 `None`：`-v` 是這一趟
/// 啓動的答案，重載說了不算。
fn reload_and_settle(
    editor: &mut Editor,
    config: &mut Config,
    ime: &mut ImeSession,
    system_ime: &mut crate::system_ime::SystemIme,
    settings: &mut crate::settings_page::Seat,
    was_themed: &mut Option<Option<yumete_config::ThemeConfig>>,
) {
    // 那扇設置面板（`:settings`）：開，和命令行交回來的那一段字——**先於重讀**：
    // 一個值在那裏寫下去，下面這一下就讓它生效。
    settings.settle(editor);
    let back = editor.take_config_back();
    if editor.take_config_reload() {
        // 項目配置從**工作路徑**往上找，同啓動那一趟。
        let (fresh, said) = Config::load_reporting_from_with(&editor.root(), &settings.session_toml());
        // **What was said before stays**: pushing a setting can
        // say something of its own (「夾行：按視覺縱」), and it must not cover
        // the settings panel's 「已寫入 …」 on every change.
        let was = editor.status().to_string();
        settings::apply(&fresh, editor, None, None);
        editor.set_status(was);
        if back {
            settings::view_back_to_config(editor, &fresh);
        }
        settings::apply_ime(&fresh, ime);
        system_ime.set_others(fresh.ime.others);
        *config = fresh;
        hold_the_mouse(config.editor.mouse);
        // Back to the saved settings means the saved theme too: what
        // `:theme` chose would otherwise stay on.
        if back {
            crate::theme::forget_choices();
        }
        // 主題是進程級的一格，要重新問一次，否則配色改了畫面不動。
        crate::theme::settle(config, crate::theme::terminal_answer());
        // Warning: **存完那一句不許被蓋掉。** 設置面板存完會自己
        // 要求重載，而讀者要看見的是「存進哪一份」——「配置重新載入了」是
        // `:reload-config` 自己按下去的時候纔有人在等的答案。
        //
        // 報錯那一路照說不誤，而且蓋過存盤那一句：打錯的設定要出聲，那比
        // 存進哪一份要緊（同 `lib.rs` 載入那一支的規矩）。
        match said.is_empty() {
            false => editor
                .set_status(say!("config.reload-said", said.join(&say!("label.comma")))),
            true if editor.status().is_empty() => {
                editor.set_status(say!("config.reloaded"))
            }
            true => {}
        }
    }
    // **A theme tried in the panel's list**: drawn as
    // the cursor walks the list, put back on Esc. Kept, the file
    // now names it and the reload has drawn it, so the try is let
    // go and the config rules again.
    if let Some(preview) = settings.take_preview() {
        match preview {
            settings_page::Preview::Show(name) => {
                if was_themed.is_none() {
                    *was_themed = Some(crate::theme::snapshot());
                }
                let _ = set_theme(config, Some(name), None);
            }
            settings_page::Preview::Undo => {
                if let Some(was) = was_themed.take() {
                    crate::theme::put_back(was);
                }
            }
            settings_page::Preview::Keep => {
                *was_themed = None;
                crate::theme::forget_choices();
                crate::theme::settle(config, crate::theme::terminal_answer());
            }
        }
    }
}

/// **Whether the editor holds the mouse** (`[editor] mouse`), so that a
/// reload turning it off gives the mouse back at once, and a program run
/// in the terminal (`:!`, `C-z`) hands the editor back only what it held.
static MOUSE_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Take the mouse from the terminal, or give it back, when that changes.
fn hold_the_mouse(on: bool) {
    if MOUSE_HELD.swap(on, std::sync::atomic::Ordering::Relaxed) == on {
        return;
    }
    let _ = match on {
        true => execute!(stdout(), EnableMouseCapture),
        false => execute!(stdout(), DisableMouseCapture),
    };
}

/// Put the terminal back after a panic tore the loop down (#300).
///
/// `run`'s own teardown is at the end of `run`, which a panic goes straight
/// past — so the reader would be left in raw mode, inside the alternate
/// screen, with the mouse captured. Every step is best effort and none of them
/// mind being done twice.
pub fn restore_terminal() {
    let _ = execute!(
        stdout(),
        DisableMouseCapture,
        DisableBracketedPaste,
        DisableFocusChange,
        PopKeyboardEnhancementFlags
    );
    let _ = ratatui::try_restore();
}

/// How long one gesture is swallowed before the page is drawn anyway.
///
/// A trackpad's momentum can go on sending for seconds after the finger has
/// left it. Without a ceiling the page would stay on the frame the flick
/// started at until the terminal's buffer ran dry.
///
/// **A count is the wrong unit.** A notch costs about 20 µs, so a ceiling of
/// 64 notches bounds the work at 1.3 ms while a hard flick queues
/// *thousands* of events, which come back as hundreds of turns of the loop,
/// each drawing a frame, long after the finger has stopped. Measured on this
/// project's own roadmap (`the_cost_of_a_flick`): 1,024 notches is 20 ms of
/// scrolling and 2 ms of drawing, so the work is not the problem — the
/// number of frames is. A time box bounds what matters instead: spend at
/// most this long swallowing what has arrived, then act on all of it at
/// once. Events are unbounded, latency is not.
const WHEEL_DRAIN: std::time::Duration = std::time::Duration::from_millis(12);

/// Read the terminal on a thread of its own, and hand the events over.
///
/// **The deadlock this breaks** (#360). `terminal.draw` *writes* — while
/// scrolling, every row changes, so the diff is the whole screen and that is a
/// hundred thousand characters of escape sequence. A terminal that has fallen
/// behind stops reading it, and the write blocks. Meanwhile the same terminal
/// is trying to write *to us*: a hard trackpad flick sends thousands of mouse
/// reports, and with nobody reading them that write blocks too — so it stops
/// reading ours, and both sides wait for the other. It takes a few gestures to
/// fill both buffers, so it looks like a freeze on the fourth flick, with the
/// heartbeat stopped in `drawing` after a frame that cost 8 ms.
///
/// A reader that never draws cannot be blocked by drawing. The channel is
/// unbounded, so the terminal's write to us always completes and it goes on
/// consuming what we send.
///
/// The same channel carries the language servers' doorbell, the second thing
/// handed back: the loop sleeps on this one channel, so whatever should wake
/// it has to come through here.
fn spawn_reader() -> (std::sync::mpsc::Receiver<Arrival>, crate::server::Doorbell) {
    let (tx, rx) = std::sync::mpsc::channel();
    let bell = tx.clone();
    let doorbell: crate::server::Doorbell = std::sync::Arc::new(move || {
        let _ = bell.send(Arrival::Answer);
    });
    // **What the reader typed before the editor was on screen goes first.**
    // The two start-up probes read the descriptor directly, and throwing away
    // everything that is not the terminal's reply would lose the first four
    // tenths of a second of the session. See [`crate::typed_ahead`] for what
    // is kept and what is deliberately not.
    for c in crate::typed_ahead::take() {
        let code = match c {
            '\r' | '\n' => KeyCode::Enter,
            '\t' => KeyCode::Tab,
            c => KeyCode::Char(c),
        };
        let event = KeyEvent::new(code, KeyModifiers::NONE);
        if tx.send(Arrival::Terminal(Ok(Event::Key(event)))).is_err() {
            break;
        }
    }
    catch_hang_ups();
    let watcher = tx.clone();
    // It keeps ringing until the loop is gone: a wait elsewhere (`hand_over`)
    // can take one ring and return to a loop that then blocks on `recv`.
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if hung_up() && watcher.send(Arrival::HungUp).is_err() {
            break;
        }
    });
    // **The lone Shift on the Windows console** ([`crate::console_shift`]):
    // the head of the queue is looked at first, and crossterm, asked with no
    // wait, then reads exactly that one record.
    #[cfg(windows)]
    let console = crate::console_shift::console::Console::open();
    #[cfg(windows)]
    let mut lone_shift = crate::console_shift::LoneShift::default();
    let mut last_cell: Option<(u16, u16)> = None;
    std::thread::spawn(move || loop {
        // **Off the terminal while a program has it** ([`pause_the_reader`]):
        // a reader still reading would take half the keys typed to it.
        if READER_PAUSE.load(std::sync::atomic::Ordering::Acquire) {
            READER_PAUSED.store(true, std::sync::atomic::Ordering::Release);
            #[cfg(windows)]
            lone_shift.reset();
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }
        READER_PAUSED.store(false, std::sync::atomic::Ordering::Release);
        #[cfg(windows)]
        let wait = match &console {
            Some(console) => {
                use crate::console_shift::console::Head;
                match console.next(std::time::Duration::from_millis(50)) {
                    Head::Empty => continue,
                    Head::Taken(record) => {
                        if let Some(key) = lone_shift.feed(record) {
                            for event in crate::console_shift::as_events(key) {
                                if tx.send(Arrival::Terminal(Ok(event))).is_err() {
                                    return;
                                }
                            }
                        }
                        continue;
                    }
                    Head::Crossterm(record) => {
                        lone_shift.feed(record);
                        std::time::Duration::ZERO
                    }
                }
            }
            None => std::time::Duration::from_millis(50),
        };
        #[cfg(not(windows))]
        let wait = std::time::Duration::from_millis(50);
        // Waited for in slices, so a pause is seen within one.
        match event::poll(wait) {
            Ok(false) => continue,
            Ok(true) => {}
            Err(err) => {
                let _ = tx.send(Arrival::Terminal(Err(err)));
                break;
            }
        }
        let outcome = event::read();
        let hover = HOVER_WANTED.load(std::sync::atomic::Ordering::Relaxed);
        if outcome.as_ref().is_ok_and(|event| !worth_a_pass(event, hover, &mut last_cell)) {
            continue;
        }
        let failed = outcome.is_err();
        // A send that fails means the loop has gone; so does an error, and it
        // is delivered first so the loop can say why.
        if tx.send(Arrival::Terminal(outcome)).is_err() || failed {
            break;
        }
    });
    (rx, doorbell)
}

/// Asked of the key reader: stop reading the terminal ([`pause_the_reader`]).
static READER_PAUSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The key reader's answer: it has stopped.
static READER_PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// **Keep the key reader off the terminal** while a program has it, and
/// return once it has let go, or after half a second.
fn pause_the_reader() {
    READER_PAUSE.store(true, std::sync::atomic::Ordering::Release);
    let start = std::time::Instant::now();
    while !READER_PAUSED.load(std::sync::atomic::Ordering::Acquire) && start.elapsed() < std::time::Duration::from_millis(500) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The key reader reads the terminal again.
fn resume_the_reader() {
    READER_PAUSE.store(false, std::sync::atomic::Ordering::Release);
}

/// What wakes the loop: the terminal, or a language server that has answered.
enum Arrival {
    Terminal(io::Result<Event>),
    /// Nothing to carry: the answer itself waits in the server's own channel.
    Answer,
    /// SIGHUP or SIGTERM: the terminal closed, or the system is shutting the
    /// editor down. The loop ends and every dirty buffer gets its recovery
    /// copy on the way out (see [`hung_up`]).
    HungUp,
}

/// **The terminal closed or the editor was told to stop.**
///
/// Closing a terminal window sends SIGHUP, a shutdown sends SIGTERM, and
/// either would end the process on the spot, losing whatever was typed since
/// the last recovery copy (up to five seconds of it). The handler only
/// sets this flag, which is all a signal handler may safely do; a thread
/// watching it wakes the loop, and `main` writes the copies.
static HUNG_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether SIGHUP or SIGTERM arrived during this run.
pub fn hung_up() -> bool {
    HUNG_UP.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(unix)]
extern "C" fn on_hang_up(_: libc::c_int) {
    HUNG_UP.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Catch SIGHUP and SIGTERM instead of dying of them.
fn catch_hang_ups() {
    #[cfg(unix)]
    unsafe {
        let handler = on_hang_up as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::signal(libc::SIGHUP, handler);
        libc::signal(libc::SIGTERM, handler);
    }
}

/// **把隊列裏的一個 `Esc` 挑走**，有就回 `true`。
///
/// 替換那一趟每做完一批就 `continue`，鍵全排在收件箱裏等着——而「停」這一件
/// 等不得。別的鍵原樣留在隊列裏，次序也不動：挑走的只有 `Esc`。
fn take_an_escape(inbox: &mut std::collections::VecDeque<Event>) -> bool {
    let at = inbox.iter().position(|event| {
        matches!(event, Event::Key(key) if key.code == KeyCode::Esc && key.kind != KeyEventKind::Release)
    });
    match at {
        Some(at) => {
            inbox.remove(at);
            true
        }
        None => false,
    }
}

/// Move everything the reader has ready into the inbox, without waiting.
fn take_what_arrived(
    events: &std::sync::mpsc::Receiver<Arrival>,
    inbox: &mut std::collections::VecDeque<Event>,
) {
    loop {
        match events.try_recv() {
            Ok(Arrival::Terminal(Ok(event))) => inbox.push_back(event),
            // The loop collects from the servers on every turn anyway.
            Ok(Arrival::Answer) => {}
            Ok(Arrival::HungUp) | Ok(Arrival::Terminal(Err(_))) | Err(_) => break,
        }
    }
}

/// Take the rest of a wheel gesture off the queue, and say how many more
/// notches of the same direction it held.
///
/// Anything that is *not* that same scroll is left at the front of the inbox
/// for the next turn of the loop: a burst ends at the first event of any other
/// kind, so a click or a keystroke landing mid-flick is neither swallowed nor
/// reordered.
fn drain_the_flick(
    kind: MouseEventKind,
    events: &std::sync::mpsc::Receiver<Arrival>,
    inbox: &mut std::collections::VecDeque<Event>,
) -> usize {
    let began = std::time::Instant::now();
    let mut more = 0;
    loop {
        take_what_arrived(events, inbox);
        // However much has arrived, only this long is spent taking it. The
        // scroll that follows stops itself at the end of the buffer, so a
        // gesture nobody could have meant costs one document, not one queue.
        if began.elapsed() >= WHEEL_DRAIN {
            break;
        }
        match inbox.front() {
            Some(Event::Mouse(next)) if next.kind == kind => {
                inbox.pop_front();
                more += 1;
            }
            // Nothing waiting, or something that is not this gesture: a
            // gesture that has paused is over as far as the page is concerned.
            _ => break,
        }
    }
    more
}

/// The longest the page may go unrefreshed while input is still arriving (#314).
///
/// Skipping a frame when input is already waiting is what stops a held key from
/// queueing one full redraw per repeat — but skipping *every* frame would hold
/// the screen still for as long as the finger is down. This is the floor: at
/// worst the reader sees the page ten times a second while a key repeats.
///
/// **It is a floor, not the rule** (#360). A frame is not free and it is not
/// even mostly ours: `terminal.draw` computes the page in a millisecond or two
/// and then *writes it to a terminal*, and while scrolling every row changes,
/// so the diff is the whole screen — a hundred thousand characters of escape
/// sequence. If the emulator falls behind, that write **blocks**, and a fixed
/// floor then does exactly the wrong thing: forcing a frame every 100 ms when
/// one costs 200 ms spends the whole loop drawing and never drains the
/// gesture. So the real floor is whichever is longer, this or a multiple of
/// what the last frame actually cost — the page gives way to the backlog when
/// the terminal says it cannot keep up.
const FRAME_FLOOR: std::time::Duration = std::time::Duration::from_millis(100);

/// How many times the last frame's cost must pass before another is forced.
///
/// Four, so at most a quarter of a congested loop goes on drawing and the rest
/// goes on catching up with what the reader is still doing.
const FRAME_SLACK: u32 = 4;

/// …and however slow a frame was, no longer than this between two of them.
///
/// The other half of the same mistake: a frame that blocked for two seconds
/// would buy eight seconds of not drawing, and eight seconds of a page that
/// does not move is 「frozen」 whatever the loop is doing underneath. Half a
/// second is long enough to drain a gesture and short enough to still read as
/// a screen that is alive.
const FRAME_CEILING: std::time::Duration = std::time::Duration::from_millis(500);

/// Whether the IME may run for what is being typed **right now** (#225).
///
/// Whether the IME may run for what is being typed **right now** (#225).
///
/// Warning: **The command line is ASCII from `:` to the end**, arguments
/// included. Permitting 中文 once the caret has walked past the command's
/// name — `:e 第三章.md` — would be two things at once: a rule the writer
/// has to hold in their head, and a boundary the caret crosses back and
/// forth over, which with 模態掛起 means the system's input method is told to
/// stand down and stand up again with every step of `←`. One line, one
/// answer: no 中文 anywhere in command mode keeps yume mode clean.
///
/// Nothing is lost that has nowhere else to go: `::` (命令搜索) takes 中文 and
/// finds the command **by what it does**, the picker (`空格 f`) takes 中文 and
/// finds the file, and `/` takes 中文 and finds the words. Those are the three
/// places a Chinese name is actually typed.
fn composes_here(editor: &Editor) -> bool {
    // A picker is typed into, and `composes()` says it takes 中文; with the
    // keys on its list (`[editor] picker_browse`) nothing is typed there, and
    // the input method would take the `j` and `k` that walk it. A line
    // opened over the list (the name `a` and `r` ask for) is typed into.
    if editor.picker_lists() && editor.mode() == Mode::Picker {
        return false;
    }
    // The settings panel's `:` line is a command, as the editor's own `:`
    // is: no composing there.
    if editor.value_line_is_plain() {
        return false;
    }
    if editor.mode().composes() {
        return true;
    }
    // `f`、`r`、`ms`、`mi`、`mr` 打中文 (§5.2.3 ②, #414): Normal mode, but
    // the next character is *text*. One line, because every gate in this file
    // asks this one question — the preedit, the panel and the lone-Shift tap
    // all light up together.
    editor.wants_the_ime()
}

/// Is this scheme request an answer about the **language**, as against the
/// 碼表 (#412)?
///
/// The two sides of this are written in different files — the core spells the
/// request, the loop reads it — and they came apart once already, so
/// [`the_language_requests_are_spelled_the_way_the_loop_reads_them`] drives
/// the commands and reads what actually comes out.
fn answers_the_language(tag: &str) -> bool {
    tag.starts_with("lang:")
}

/// What Insert's 中/英 was when a prompt borrowed it (#225).
///
/// A prompt is one line of somebody else's text on top of the page, and the
/// language it wants is rarely the language the page was in. So the engine's
/// state is **borrowed**: taken on the way in, handed back on the way out.
/// `None` means nothing is owed — no prompt is open, or something said what
/// the language should be and that answer is not a state to put back.
#[derive(Default)]
struct Borrow {
    owed: Option<bool>,
}

/// What the engine is owed on a change of mode.
#[derive(Debug, Default, PartialEq, Eq)]
struct AtTheDoor {
    /// End a composition that the new line has no way to finish.
    escape: bool,
    /// Flip 中/英.
    toggle: bool,
}

impl Borrow {
    /// `crossing_into`, the mode alone saying whether the line opens in 英.
    #[cfg(test)]
    fn crossing(&mut self, was: Option<Mode>, now: Mode, chinese: bool) -> AtTheDoor {
        self.crossing_into(was, now, now.prompt_opens_in_english(), chinese)
    }

    /// Crossing out of `was` into `now`, with the engine in `chinese`, and
    /// `english` when the line crossed into opens in 英 — the editor's
    /// answer, since one kind of value line is a search through text and
    /// keeps the language ([`Editor::prompt_opens_in_english`]).
    ///
    /// `:` and `::` are **one** prompt for this purpose (Feature #224):
    /// stepping between them is not leaving the command line, and handing
    /// Insert its language back on the way *in* to `::` would put 中文 on a
    /// line that is about to be typed in 英.
    fn crossing_into(&mut self, was: Option<Mode>, now: Mode, english: bool, chinese: bool) -> AtTheDoor {
        let was_prompt = was.is_some_and(Mode::is_prompt);
        if was_prompt && !now.is_prompt() {
            // Only one way round: a prompt opened from 英, during which
            // something turned 中 on, must not hand Insert a language it
            // never had — which is why the answer is compared, not applied.
            return match self.owed.take() {
                Some(owed) => AtTheDoor {
                    escape: false,
                    toggle: chinese != owed,
                },
                None => AtTheDoor::default(),
            };
        }
        if now.is_prompt() && !was_prompt {
            self.owed = Some(chinese);
            return AtTheDoor {
                escape: true,
                toggle: english && chinese,
            };
        }
        AtTheDoor::default()
    }

    /// The language was answered outright — a lone-Shift tap, or `:yume` (on).
    ///
    /// **Only when the answer is about Insert** (#338). A tap on an open
    /// prompt changes that one line and nothing else; forgetting the borrow
    /// there threw away the way back halfway through the trip, and 英 Insert
    /// came out of `:e 第三章.md` speaking 中文 for the rest of the session.
    fn answered_in(&mut self, mode: Mode) {
        if !mode.is_prompt() {
            self.owed = None;
        }
    }

    /// The language was answered by a command typed on the prompt itself.
    ///
    /// `:yume` **is** an answer about the language, and it
    /// was typed on the very line that borrowed it. Putting the borrow back
    /// afterwards undid the command the writer had just run, one keystroke
    /// later and without a word.
    fn settled(&mut self) {
        self.owed = None;
    }
}

/// **A lone-Shift tap answers 中/ABC, in every mode.**
///
/// Returns whether the tap was answered. 中 and ABC decide what the next
/// letter means, and that answer is wanted before entering Insert as much as
/// inside it: `i` lands in whichever one is standing. The stand-in key (#339)
/// works in every mode — this is the same question asked with
/// the hand instead, so it gives the same answer.
///
/// Warning: **the settings panel's rows are the one place left out.** There
/// the page takes every key before the IME is offered one, so nothing
/// composes and no letter could be Chinese; a stray tap would only flip the
/// switch in silence, under a page that cannot use either side of it. Its
/// search, its `:` line and a value in its cell are typed, and take the tap
/// ([`route_a_shift_tap`]).
fn answer_a_shift_tap(
    ime: &mut ImeSession,
    editor: &mut Editor,
    borrowed: &mut Borrow,
    tapped: FuncKey,
    on_the_settings_rows: bool,
) -> bool {
    if !ime.holding_the_keys() || on_the_settings_rows {
        return false;
    }
    // The same answer as `:yume` (on), given by the hand rather than by the
    // command line, so it ends the borrow the same way (#225) — but only when
    // the hand is answering about Insert (#338).
    borrowed.answered_in(editor.mode());
    // **What Shift means here is yume's to say.** On an empty buffer the
    // factory value is the 中/英 toggle; mid-code it commits the raw code
    // first, so a half-typed 拆分 lands in the manuscript instead of
    // vanishing. Rebind it in yume and this follows, because nothing here
    // decides it. Outside a place that composes there is no code to commit
    // and nothing to insert, so the tap is only the switch — the same split
    // the stand-in key makes.
    match composes_here(editor) {
        true => {
            if ime.press_modifier(tapped) {
                editor.insert_committed(&ime.take_committed());
            }
        }
        false => ime.toggle_language(),
    }
    true
}

/// **Where a lone-Shift tap lands**: the editor the next key would go to.
///
/// Mid-code in the typing trainer's pad, the tap commits the code there; a
/// value typed in the settings panel's cell takes it as the text does; the
/// panel's search and `:` line are the editor's own prompt, so they take it
/// as every other prompt does. Only the panel's rows leave it out.
fn route_a_shift_tap(
    ime: &mut ImeSession,
    editor: &mut Editor,
    settings: &mut crate::settings_page::Seat,
    genda: &mut crate::genda_page::Seat,
    borrowed: &mut Borrow,
    tapped: FuncKey,
) -> bool {
    if let Some(mut pad) = genda.lend_pad_for_tap(ime) {
        let answered = answer_a_shift_tap(ime, &mut pad, borrowed, tapped, false);
        genda.take_back_pad(editor, pad);
        return answered;
    }
    if let Some(mut cell) = settings.lend_cell() {
        let answered = answer_a_shift_tap(ime, &mut cell, borrowed, tapped, false);
        settings.take_back_cell(cell);
        return answered;
    }
    let on_the_rows = settings.keys_are_its_own(editor);
    let answered = answer_a_shift_tap(ime, editor, borrowed, tapped, on_the_rows);
    // A code the tap committed into the panel's search narrows it, as a key does.
    if settings.open() {
        settings.settle(editor);
    }
    answered
}

/// Whether a key event should drive the editor.
///
/// Presses and **auto-repeat** both do; releases only feed the lone-Shift
/// tracker. The repeat case is the one that matters: under the Kitty keyboard
/// protocol a held key arrives as one `Press` followed by a stream of
/// `Repeat`s, so ignoring `Repeat` makes holding `j` move the cursor exactly
/// once. Terminals without the protocol send plain `Press` events for repeats
/// and were never affected.
fn is_actionable(kind: KeyEventKind) -> bool {
    matches!(kind, KeyEventKind::Press | KeyEventKind::Repeat)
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

/// The key that stands in for a lone-Shift tap on a terminal that cannot report
/// one (#339), as `[editor] language_key` names it.
///
/// `C-<char>`, `A-<char>`, `F1`…`F12`, `off`. Anything else is `None` — a
/// misspelt key is no key, and the start-up line says which key there is.
fn language_key(config: &Config) -> Option<(KeyCode, KeyModifiers)> {
    // The grammar is the config layer's — one answer, and that is the layer
    // that can complain about a misspelling (see `LanguageKey`).
    match yumete_config::LanguageKey::parse(&config.editor.language_key)? {
        yumete_config::LanguageKey::Off => None,
        yumete_config::LanguageKey::Function(n) => Some((KeyCode::F(n), KeyModifiers::NONE)),
        yumete_config::LanguageKey::Ctrl(c) => {
            let mods = KeyModifiers::CONTROL;
            Some((KeyCode::Char(control_alias(c, mods)), mods))
        }
        yumete_config::LanguageKey::Alt(c) => {
            let mods = KeyModifiers::ALT;
            Some((KeyCode::Char(control_alias(c, mods)), mods))
        }
    }
}

/// The one name a control chord has, whichever protocol delivered it.
///
/// A legacy terminal sends `Ctrl+^` as the single byte `0x1E`, and crossterm
/// reads `0x1C`–`0x1F` back as `4`–`7` — so on Apple Terminal `C-^` *is* `C-6`,
/// and the terminal this whole feature exists for is exactly that one. Under
/// the Kitty protocol the same chord arrives as `^`. Both are folded here, so
/// the configured name matches either way.
fn control_alias(c: char, mods: KeyModifiers) -> char {
    if !mods.contains(KeyModifiers::CONTROL) {
        return c;
    }
    match c {
        '\\' => '4',
        ']' => '5',
        '^' => '6',
        '_' => '7',
        _ => c.to_ascii_lowercase(),
    }
}

/// Whether this keystroke is the [`language_key`].
fn is_language_key(want: (KeyCode, KeyModifiers), code: KeyCode, mods: KeyModifiers) -> bool {
    // Shift is not compared: it is how `^` is typed in the first place.
    let real = |m: KeyModifiers| m & (KeyModifiers::CONTROL | KeyModifiers::ALT);
    if real(want.1) != real(mods) {
        return false;
    }
    match (want.0, code) {
        (KeyCode::Char(a), KeyCode::Char(b)) => a == control_alias(b, mods),
        (a, b) => a == b,
    }
}

/// The result of feeding a key event to the lone-Shift-tap tracker.
enum ShiftResult {
    /// A lone tap of this modifier completed — ask yume what it means.
    Tap(FuncKey),
    /// A Shift key event that isn't a completed tap; swallow it.
    Consumed,
    /// Not a Shift key event; handle it normally.
    Pass,
}

/// Detects a *lone* Shift tap (press then release with no other key in between).
///
/// **The state machine is yume's** ([`ModifierTap`]), not a fourth copy of it.
/// This is only the part that is genuinely terminal: turning crossterm's
/// `KeyEvent` into the three questions upstream asks — which modifier, down or
/// up, and were any *other* real modifiers held at that moment. Left and
/// right Shift are tracked apart (one shared `down` flag would let
/// `LeftShift↓ RightShift↓ RightShift↑` fire a toggle with the left one still
/// held), and losing a release — ⌘-Tab away with Shift down — is
/// recoverable, because upstream gives a [`ModifierTap::reset`] for exactly
/// that and the loop calls it on `FocusLost`.
///
/// Requires the Kitty keyboard protocol so bare modifier presses and releases
/// arrive at all — or, on the Windows console, the reader's own look at the
/// console's records, which hands a completed tap in as the same two events
/// (`console_shift`).
#[derive(Default)]
struct ShiftTap(ModifierTap);

impl ShiftTap {
    fn update(&mut self, key: &KeyEvent) -> ShiftResult {
        let shift = match key.code {
            KeyCode::Modifier(ModifierKeyCode::LeftShift) => Some(FuncKey::ShiftL),
            KeyCode::Modifier(ModifierKeyCode::RightShift) => Some(FuncKey::ShiftR),
            _ => None,
        };
        // 「Any *other* real modifier held right now」 — Shift itself does not
        // count, and crossterm reports it on the Shift event's own modifiers.
        let others = key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
        match (shift, key.kind) {
            (Some(key), KeyEventKind::Press | KeyEventKind::Repeat) => {
                self.0.modifier(key, true, others);
                ShiftResult::Consumed
            }
            (Some(key), KeyEventKind::Release) => match self.0.modifier(key, false, others) {
                Some(tapped) => ShiftResult::Tap(tapped),
                None => ShiftResult::Consumed,
            },
            // Any other key press while Shift is held taints the tap.
            (None, KeyEventKind::Press | KeyEventKind::Repeat) => {
                self.0.other_key();
                ShiftResult::Pass
            }
            (None, KeyEventKind::Release) => ShiftResult::Pass,
        }
    }

    /// The release is not coming — the terminal lost focus while a key was down.
    fn reset(&mut self) {
        self.0.reset();
    }
}

/// Apply a held Shift to a lowercase letter, so `Shift+a` is `A` regardless of
/// how the keyboard protocol reports it (the enhanced protocol may deliver the
/// base key plus a Shift modifier).
fn normalize_shift(code: KeyCode, mods: KeyModifiers) -> (KeyCode, KeyModifiers) {
    if let KeyCode::Char(c) = code {
        if mods.contains(KeyModifiers::SHIFT) && c.is_ascii_lowercase() {
            return (KeyCode::Char(c.to_ascii_uppercase()), mods);
        }
    }
    (code, mods)
}

/// Run a command line through the shell and bring back what it said.
///
/// Through the shell, not split by hand: a writer typing `:sh wc -w *.md | sort`
/// means the pipe and the glob, and a command line that quietly did not is
/// worse than one that says it cannot.
fn run_capturing(line: &str, input: Option<&str>, in_dir: &std::path::Path) -> io::Result<Ran> {
    let mut child = shell_command(line, in_dir)
        .stdin(if input.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    // Warning: **The manuscript goes down the pipe on its own thread.** Writing it
    // here and only then reading the answer deadlocks on anything longer than
    // a pipe buffer: a filter that reads and writes as it goes (`sed`, `cat`,
    // `opencc` — nearly all of them) fills its stdout, blocks on the write,
    // and stops draining its stdin, while this side is still blocked filling
    // it. Both wait forever, **on the main thread** — the screen freezes, no
    // key answers, `:w` cannot be typed, and only `kill -9` ends it, which
    // skips the panic handler and so writes no recovery copy. Measured before
    // the fix: `:!cat` hung at ~150 KB, `:!sed` at ~200,000 characters,
    // `:convert` with real opencc at 3.1 MB. `sort` never hung, which is why
    // the manual's own example was safe and this stayed hidden.
    //
    // Writing on a thread while the parent drains stdout means neither side
    // can be the one that stops reading.
    let feeder = match (input, child.stdin.take()) {
        (Some(text), Some(mut pipe)) => {
            let text = text.to_string();
            Some(std::thread::spawn(move || {
                // Written and *closed* — a filter still waiting for more input
                // never gets round to answering. `pipe` is dropped at the end
                // of the closure, which is the close.
                io::Write::write_all(&mut pipe, text.as_bytes())
            }))
        }
        // Nothing to feed, or the child took no stdin: nothing to close either.
        _ => None,
    };
    let out = child.wait_with_output()?;
    if let Some(feeder) = feeder {
        // A filter is allowed to stop reading early (`head -1` does), and the
        // broken pipe that follows is not the writer's failure — the exit
        // status is what says whether the run worked. A panic in the thread is
        // not reachable from `write_all`, and treating it as a failed run is
        // the safe reading if it ever were.
        match feeder.join() {
            Ok(Ok(())) => {}
            Ok(Err(err)) if err.kind() == io::ErrorKind::BrokenPipe => {}
            Ok(Err(err)) => return Err(err),
            Err(_) => return Err(io::Error::other("could not feed the command")),
        }
    }
    Ok(Ran {
        ok: out.status.success(),
        said: String::from_utf8_lossy(&out.stdout).into_owned(),
        complained: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

/// What a command said, and whether it thinks it worked.
///
/// The two streams are kept apart because the two callers want different
/// things: `:sh` is *showing* you the run and wants the complaints in with the
/// answer, while `!` is *editing your text* and must never put either a
/// complaint or a half-answer into it.
struct Ran {
    ok: bool,
    said: String,
    complained: String,
}

impl Ran {
    /// The one line worth putting on the status bar.
    /// The first line of what the command complained of, without the
    /// terminal colours many commands write even into a pipe: the status
    /// line would show their escapes as text.
    fn why(&self) -> String {
        let plain = without_escapes(&self.complained);
        plain
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| say!("shell.failed"))
    }
}

/// `text` without its terminal escape sequences (`ESC [ … m` and the other
/// CSI ones, and a lone `ESC` with the character after it).
fn without_escapes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        // CSI: parameters and intermediates, then one final byte.
        if let Some('[') = chars.next() {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
    }
    out
}

/// **跑一條命令，`C-c` 只打中它，不打中編輯器。**
///
/// Warning: **`:!` 是把終端整個還回去的**（見 [`hand_over`]），於是命令和 yumete 在同一
/// 個前台進程組裏——`C-c` 發給整個組，兩個一起死，而死的那一個手上還握着沒存的稿子。
///
/// 標準的兩手：**父進程在子進程跑的時候忽略 `SIGINT`，子進程在 `exec` 之前恢復成默認**。
/// ⚠ **第二手少不了**：忽略會**跨 `exec` 繼承**，只做第一手的話連命令自己也不理 `C-c`，
/// 那就更糟——人按了半天停不下來。
///
/// `SIGQUIT`（`C-\`）同理一起管。沒動 `SIGTSTP`（`C-z`）：那要整套作業控制
/// （`setpgid` ＋ `tcsetpgrp` ＋ 躲 `SIGTTOU`），而這一支只是為了讓 `C-c` 停對人。
#[cfg(not(windows))]
fn run_in_the_terminal(line: &str, in_dir: &std::path::Path) -> io::Result<std::process::ExitStatus> {
    use std::os::unix::process::CommandExt;
    let mut cmd = shell_command(line, in_dir);
    // Safety: `pre_exec` 跑在 fork 之後、exec 之前，那一刻只有一條執行緒，
    // 而 `signal` 是 async-signal-safe 的。
    unsafe {
        cmd.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGQUIT, libc::SIG_DFL);
            Ok(())
        });
    }
    let (was_int, was_quit) = unsafe {
        (
            libc::signal(libc::SIGINT, libc::SIG_IGN),
            libc::signal(libc::SIGQUIT, libc::SIG_IGN),
        )
    };
    // Started with standard error the process's own: a formula being drawn
    // may point it away for a moment (`tex.rs`).
    let status = {
        let steady = crate::tex::stderr_steady();
        let child = cmd.spawn();
        drop(steady);
        child.and_then(|mut child| child.wait())
    };
    unsafe {
        libc::signal(libc::SIGINT, was_int);
        libc::signal(libc::SIGQUIT, was_quit);
    }
    status
}

/// 同一件事在 Windows 上的形狀：沒有 POSIX 信號，兩手併成一手。
///
/// 控制臺上按 `C-c`，Windows 在**掛在那個控制臺上的每一個進程**裏起一條執行緒去跑
/// 它自己那串處理函數；誰都沒裝，默認就是死。所以這一端只要**編輯器自己裝一個什麽
/// 都不做、回 `TRUE` 的處理函數**，跑完撤掉。
///
/// Warning: **裝的得是一個真的處理函數，不能是 `SetConsoleCtrlHandler(None, TRUE)`。**
/// 後者是「本進程忽略 `C-c`」那一格旗標，而那一格**跨 `CreateProcess` 繼承**——於是
/// 命令自己也不理 `C-c` 了，正是 unix 那一端 `pre_exec` 要撤掉的同一個坑。處理函數
/// 是每個進程自己的、不繼承，所以子進程照樣收得到、照樣自己死。
///
/// 只接 `C-c` 與 `C-Break`，別的（關窗口、註銷、關機）回 `FALSE` 讓默認那串接着
/// 走——那幾則說的不是「停下手上這條命令」。
#[cfg(windows)]
fn run_in_the_terminal(line: &str, in_dir: &std::path::Path) -> io::Result<std::process::ExitStatus> {
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };
    unsafe extern "system" fn swallow(kind: u32) -> i32 {
        match kind {
            CTRL_C_EVENT | CTRL_BREAK_EVENT => 1,
            _ => 0,
        }
    }
    // Safety: 往本進程那串處理函數上掛一個，再摘掉同一個。
    unsafe { SetConsoleCtrlHandler(Some(swallow), 1) };
    // Started with standard error the process's own (`tex.rs`).
    let status = {
        let steady = crate::tex::stderr_steady();
        let child = shell_command(line, in_dir).spawn();
        drop(steady);
        child.and_then(|mut child| child.wait())
    };
    unsafe { SetConsoleCtrlHandler(Some(swallow), 0) };
    status
}

/// **`C-z`: stop until `fg`** (helix's `suspend`). Everything
/// the terminal was asked for is put back first, as on the way out (the
/// keyboard's flags, the mouse, the three colours), and asked for again
/// after. `false` where there is no job control to stop for.
fn suspend_to_the_shell<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    enhanced: bool,
    all_keys: bool,
) -> io::Result<bool> {
    if !cfg!(unix) {
        return Ok(false);
    }
    step_aside(terminal, enhanced, all_keys)?;
    #[cfg(unix)]
    // Safety: raising a signal at this process; the shell's `fg` sends the
    // `SIGCONT` that lets `raise` return.
    unsafe {
        libc::raise(libc::SIGTSTP);
    }
    step_back(terminal, enhanced, all_keys)?;
    Ok(true)
}

/// **Give the terminal back as it was found**, for the shell (`C-z`) or a
/// program (`:!`, `:run-in-terminal`): the keyboard protocol, mouse,
/// pastes, cursor shape and colours as the terminal had them, the
/// pictures freed, the main screen showing.
fn step_aside<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    enhanced: bool,
    all_keys: bool,
) -> io::Result<()> {
    if enhanced {
        if all_keys {
            let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
        }
        let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(
        stdout(),
        DisableMouseCapture,
        DisableBracketedPaste,
        DisableFocusChange,
        SetCursorStyle::DefaultUserShape
    );
    let _ = write!(stdout(), "\x1b]110\x07\x1b]111\x07\x1b]112\x07");
    // The pictures are freed as on the way out, or a formula or a page can
    // stay on the shell's screen; the next frame uploads them again.
    let _ = stdout().write_all(&crate::graphics::release_all());
    execute!(terminal.backend_mut(), ratatui::crossterm::terminal::LeaveAlternateScreen)?;
    let _ = terminal.show_cursor();
    ratatui::crossterm::terminal::disable_raw_mode()?;
    let _ = io::Write::flush(&mut stdout());
    Ok(())
}

/// **Take the terminal again** after [`step_aside`], everything the editor
/// asked of it asked again and the screen drawn afresh.
fn step_back<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    enhanced: bool,
    all_keys: bool,
) -> io::Result<()> {
    ratatui::crossterm::terminal::enable_raw_mode()?;
    execute!(terminal.backend_mut(), ratatui::crossterm::terminal::EnterAlternateScreen)?;
    // The pictures may have gone with the screen; upload again.
    crate::graphics::forget();
    if MOUSE_HELD.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = execute!(stdout(), EnableMouseCapture);
    }
    let _ = execute!(
        stdout(),
        EnableBracketedPaste,
        // Asked for so a lost Shift release can be noticed: ⌘-Tab away with a
        // modifier down and the release never arrives (see `ShiftTap`).
        EnableFocusChange
    );
    if enhanced {
        let base = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
            | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
            | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS;
        let _ = execute!(stdout(), PushKeyboardEnhancementFlags(base));
        if all_keys {
            let _ = execute!(
                stdout(),
                PushKeyboardEnhancementFlags(base | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES)
            );
        }
    }
    terminal.clear()?;
    Ok(())
}

/// **Give a program the terminal until it ends** (`:run-in-terminal`,
/// lazygit, yazi), with no key asked for afterwards: a program that draws
/// the whole screen has nothing left on it to read.
fn hand_over_program<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    line: &str,
    in_dir: &std::path::Path,
    enhanced: bool,
    all_keys: bool,
) -> io::Result<std::process::ExitStatus> {
    step_aside(terminal, enhanced, all_keys)?;
    pause_the_reader();
    let status = run_in_the_terminal(line, in_dir);
    resume_the_reader();
    step_back(terminal, enhanced, all_keys)?;
    status
}

/// **What the status line says of a run in the terminal that failed**, or
/// `None` when it succeeded. One rule for every route that hands a program
/// the terminal (`:!`, `:run-in-terminal`, lazygit, yazi): the shell's own
/// complaint went to a screen the editor has since taken back, so a program
/// that is not there is named here rather than called finished.
fn failed_run(line: &str, status: &std::process::ExitStatus) -> Option<String> {
    if status.success() {
        return None;
    }
    let program = line.split_whitespace().next().unwrap_or("").to_string();
    Some(match status.code() {
        // A POSIX shell's 127, and cmd.exe's 9009.
        Some(127 | 9009) => say!("shell.program-not-found", program),
        Some(126) => say!("shell.program-not-runnable", program),
        _ => say!("shell.finished", format!("{line} — {status}")),
    })
}

/// Give the terminal back, run the command in it, and take it again.
///
/// This is what `:!` has meant since vi, and it is the only honest answer to
/// "where do I see it run": **in the terminal you started the editor in**. A
/// captured pipe cannot show a progress bar, cannot colour anything, and cannot
/// ask you a question. So the editor gets off the screen for the duration and
/// waits for a key before taking it back, so what was printed can be read.
fn hand_over<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    line: &str,
    events: &std::sync::mpsc::Receiver<Arrival>,
    in_dir: &std::path::Path,
    enhanced: bool,
    all_keys: bool,
    system_ime: &mut crate::system_ime::SystemIme,
) -> io::Result<std::process::ExitStatus> {
    step_aside(terminal, enhanced, all_keys)?;
    pause_the_reader();
    let status = run_in_the_terminal(line, in_dir);
    resume_the_reader();
    // **The key that comes back is the editor's**: the system's input
    // method, given to the program, is set aside again, or it composes the
    // key pressed to return and nothing reaches the editor.
    system_ime.want(true);
    println!();
    match &status {
        Ok(code) if code.success() => println!("[{line}]"),
        Ok(code) => println!("[{line} — {code}]"),
        Err(err) => println!("[{line} — {err}]"),
    }
    println!("{}", say!("shell.press-any-key"));
    let _ = io::Write::flush(&mut stdout());
    ratatui::crossterm::terminal::enable_raw_mode()?;
    // Anything at all: this is "I have read it", not a command.
    //
    // **From the reader, not from the terminal.** Since #360 a thread of its
    // own is the only thing reading stdin, so a second reader here would race
    // it for the key — and lose, because the thread is already blocked in
    // `read`. This waited forever the first time it was tried.
    loop {
        match events.recv() {
            Ok(Arrival::Terminal(Ok(Event::Key(key)))) if is_actionable(key.kind) => break,
            Ok(Arrival::Terminal(Ok(_))) | Ok(Arrival::Answer) => {}
            // The terminal has nothing more to say; do not wait for a key that
            // is not coming.
            Ok(Arrival::HungUp) | Ok(Arrival::Terminal(Err(_))) | Err(_) => break,
        }
    }
    step_back(terminal, enhanced, all_keys)?;
    status
}

/// Answer a `:theme`, and say where things stand afterwards.
///
/// A theme is two questions — which one, and dark or light — and either may be
/// left out, so a bare `:theme` changes nothing and reports. The config's own
/// `[theme]` is not rewritten: this is for the afternoon the room gets bright,
/// and the file is for what you want every day.
pub fn set_theme(
    config: &Config,
    name: Option<String>,
    mood: Option<yumete_core::command::Mood>,
) -> String {
    use yumete_core::command::Mood;
    if let Some(asked) = &name {
        match yumete_config::ThemeConfig::named(asked) {
            Some(theme) => crate::theme::choose(theme),
            // …unless it is the name the reader gave their *own* theme in the
            // config, which is a theme too.
            None if asked == &config.theme.name => crate::theme::choose(config.theme.clone()),
            None => return say!("theme.no-such-theme", asked),
        }
    }
    if let Some(mood) = mood {
        match mood {
            Mood::Dark => crate::theme::choose_mood(true),
            Mood::Light => crate::theme::choose_mood(false),
            // Back to whatever the terminal said at start-up; a terminal that
            // never answered keeps what the config settled on.
            Mood::System => crate::theme::choose_the_terminals_mood(
                crate::theme::terminal_answer().unwrap_or(crate::theme::dark()),
            ),
        }
    }
    // Warning: **說出來之前先把明暗定下來。** 這一句問
    // `dark()`，而那一格在還沒 settle 過的時候交的是預設值——離屏那條路
    // （`--shot`）正是這樣：`:theme bw` 之後狀態欄會寫「（淺色）」，而 `frame_to` 隨後
    // settle 出來的是深色，**同一幀裏話和畫對不上**。`settle` 對「有人明說過
    // 明暗」是空操作（`CHOSEN_MOOD`），所以上面那一段剛選過的不會被它蓋掉。
    crate::theme::settle(config, crate::theme::terminal_answer());
    // **A theme with no light half is drawn dark whatever the mood says**,
    // so that is what the status line says — and a light mood asked for
    // out loud is answered, not quietly ignored.
    let dark_only = crate::theme::dark_only(config);
    if dark_only && matches!(mood, Some(Mood::Light)) {
        return say!("theme.dark-only", crate::theme::name(config));
    }
    let mood = match crate::theme::dark() || dark_only {
        true => say!("cmd.moods.dark"),
        false => say!("cmd.moods.light"),
    };
    say!("theme.set", crate::theme::name(config), mood)
}

/// Photograph the terminal's window — onto the clipboard (`:shot`), or into
/// `dest` (`:shot png`).
///
/// The window system's job, so it is a shell line in the config rather than
/// something built in here — and it is run **without** giving up the terminal,
/// because handing the screen over is exactly what would spoil the picture.
///
/// This photographs the **window**, title bar and tab strip included. `:shot
/// html` draws the page instead (#189), which is the one a review or a bug
/// report about the *text* wants.
///
/// **One config line does both**, because they are one decision — which
/// window, and how to take it. Where the picture goes is passed in the
/// environment as `$YUMETE_SHOT`, which the shipped line spends as
/// `"${YUMETE_SHOT:--c}"`: a path when there is one, and `screencapture`'s own
/// 「onto the clipboard」 flag when there is not. Which window is passed too,
/// as `$YUMETE_WINDOW` (its `CGWindowID`) and `$YUMETE_WINDOW_RECT`
/// (`x,y,w,h` in points) — see [`terminal_window`]. A line somebody wrote
/// themselves before `:shot png` existed does not know `$YUMETE_SHOT`, so the
/// file is looked for afterwards and its absence is said out loud rather than
/// passed off as a picture that was never written.
///
/// Warning: **nothing the command says may reach the screen.**
/// The editor's picture of the terminal is ratatui's, and it redraws only the
/// cells it believes changed: a line `osascript` wrote across the bottom rows
/// would stay there under every later frame, mixed with old status-line
/// pieces, until something forced a full redraw. So the command gets no
/// terminal at all — see [`photograph_command`] — and what it complained of
/// comes back as one line on the status bar.
fn photograph_the_screen(
    config: &Config,
    dest: Option<&std::path::Path>,
    in_dir: &std::path::Path,
) -> String {
    let window = terminal_window::find();
    let mut command = match photograph_command(
        &config.editor.screenshot,
        dest,
        in_dir,
        window.as_ref(),
        terminal_window::may_record_the_screen(),
    ) {
        Ok(command) => command,
        Err(refused) => return refused,
    };
    match command.output() {
        Ok(out) if out.status.success() => match dest {
            None => say!("ui.screenshot-taken"),
            Some(path) if path.exists() => say!("ui.shot-photographed", path.display()),
            Some(_) => say!("ui.shot-kept-the-clipboard"),
        },
        Ok(out) => say!(
            "ui.screenshot-failed",
            first_complaint(&out.stderr)
                .or_else(|| first_complaint(&out.stdout))
                .unwrap_or_else(|| out.status.to_string())
        ),
        Err(err) => say!("ui.screenshot-failed", err),
    }
}

/// The screenshot command, ready to run — or why it must not run at all.
///
/// Split from [`photograph_the_screen`] so the refusals can be tested without
/// a window server: **no window, no `screencapture`** (a line that crops to
/// `$YUMETE_WINDOW` with nothing in it photographs nothing, and the old line's
/// `-R ""` was exactly that), and **no Screen Recording, no `screencapture`**
/// (it would hand back a picture of the wallpaper, or fail without saying
/// why).
///
/// Warning: **stdin, stdout and stderr are never the terminal**, and on Unix
/// the command starts a session of its own, so it has no controlling terminal
/// to open `/dev/tty` on either.
fn photograph_command(
    line: &str,
    dest: Option<&std::path::Path>,
    in_dir: &std::path::Path,
    window: Option<&terminal_window::Window>,
    may_record: bool,
) -> Result<std::process::Command, String> {
    let line = line.trim();
    if line.is_empty() {
        return Err(say!("ui.no-screenshot-command"));
    }
    if window.is_none() && line.contains("YUMETE_WINDOW") {
        return Err(say!("ui.shot-no-window"));
    }
    if !may_record && line.contains("screencapture") {
        let app = window.map(|w| w.owner.as_str()).filter(|o| !o.is_empty()).unwrap_or("the terminal");
        return Err(say!("ui.shot-needs-screen-recording", app));
    }
    let mut command = shell_command(line, in_dir);
    match dest {
        Some(path) => command.env("YUMETE_SHOT", path),
        None => command.env_remove("YUMETE_SHOT"),
    };
    match window {
        Some(window) => command
            .env("YUMETE_WINDOW", window.id.to_string())
            .env("YUMETE_WINDOW_RECT", window.rect()),
        None => command.env_remove("YUMETE_WINDOW").env_remove("YUMETE_WINDOW_RECT"),
    };
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Safety: `setsid` is async-signal-safe, and between fork and exec is
        // where it belongs.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    Ok(command)
}

/// The first thing worth saying in what a command printed, without the
/// coordinates `osascript` puts in front (`142:158: execution error: `).
fn first_complaint(said: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(said);
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let line = match line.split_once(": execution error: ") {
        Some((at, rest)) if at.chars().all(|c| c.is_ascii_digit() || c == ':') => rest,
        _ => line,
    };
    Some(line.to_string())
}

/// Whether a `:shot` runs a program that might have written to the terminal
/// behind ratatui's back — after which the whole screen is drawn again.
fn shot_runs_a_program(job: &ShotJob) -> bool {
    !matches!(job, ShotJob::Page { .. })
}

/// A command that runs `line` through the shell.
///
/// The program and the flag come from **one** place because they are one
/// decision: `cmd.exe` wants `/C` and every Unix shell wants `-c`, and a call
/// site that got the program right and the flag wrong would run a shell that
/// sits waiting for input on a terminal the editor has taken over.
///
/// `$SHELL` on Unix, `%ComSpec%` on Windows — what the machine says it uses,
/// falling back to what it is certain to have.
/// Warning: **跑在[工作路徑][`yumete_core::editor::Editor::working_dir`]上。**
/// 不設 `current_dir` 的話，外部命令繼承的是**進程的 cwd**——`:cd` 改了也沒用，
/// 而 vim 的 `:help current-directory` 明寫着那一條「It also makes a difference
/// for executing external commands, e.g. `:!ls`」。
fn shell_command(line: &str, in_dir: &std::path::Path) -> std::process::Command {
    #[cfg(windows)]
    {
        let shell = std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".to_string());
        let mut command = std::process::Command::new(shell);
        // `/C` and not `/c`: identical to `cmd.exe`, and it reads as a flag
        // rather than as a stray letter in the line being run.
        //
        // Warning: **the line goes over as written, in one pair of quotes that
        // `/S` takes off.** `arg` would quote it again the C runtime's way,
        // each `"` as `\"`, and cmd.exe does not read `\"`: `decimo "1+1"`
        // would reach decimo with the quote marks in its argument.
        use std::os::windows::process::CommandExt;
        command.arg("/S").arg("/C").raw_arg(format!("\"{line}\""));
        command.current_dir(in_dir);
        command
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let mut command = std::process::Command::new(shell);
        command.arg("-c").arg(line);
        command.current_dir(in_dir);
        command
    }
}

/// **The status line's strip**, for the editor and for every page that puts
/// one at its foot (`:settings`).
pub(crate) fn status_bar_style(config: &Config) -> Style {
    status_bar_style_in(config, crate::theme::Palette::of(config))
}

/// The same, in a palette already chosen — the completion panel's ground is
/// this strip's, read through this one function.
pub(crate) fn status_bar_style_in(config: &Config, ink: crate::theme::Palette) -> Style {
    match config.theme.status_bar {
        yumete_config::StatusBar::Sunken => Style::default().bg(ink.sunken()).fg(ink.text()),
        yumete_config::StatusBar::Raised => ink.ground(yumete_config::rung::CHROME).fg(ink.text()),
    }
}

/// `~` at the front of a path, the way a shell would read it.
///
/// The config crate's, so that a `~` in a command line and a `~` in
/// `config.toml` mean the same directory — including on Windows, where the
/// home is `%USERPROFILE%` and nobody sets `HOME`.
fn shellexpand(path: &str) -> String {
    yumete_config::expand_tilde(path)
}

/// A typesetter running in the background, and where its output is to be seen.
///
/// **Not a terminal panel.** What a preview server has to say is one line — the
/// address — and after that it is a process that should be left alone. Giving
/// it a pane would mean watching a log scroll where the writing used to be, and
/// would cost this editor a terminal emulator it is already sitting inside one
/// of. A job is a handle, an address, and a way to stop it.
struct Job {
    what: &'static str,
    child: std::process::Child,
    /// The addresses it printed, once it has printed them.
    said: std::sync::mpsc::Receiver<Addresses>,
    /// **The document it is previewing**: when the preview shown in the
    /// browser moves to another document, or closes with its last buffer,
    /// this one is stopped and, for the next, another started.
    file: std::path::PathBuf,
    /// The preview it shows, by its tab's id.
    preview: u64,
    /// The address the browser already had open when this one started in
    /// place of another: the page there reconnects by itself, and is not
    /// opened a second time.
    shown: Option<String>,
    /// **The socket the buffer goes down** — see [`yumete_core::preview`].
    ///
    /// `None` until the server has printed its control address and the dial
    /// has succeeded, and `None` again for ever if it failed: a preview that
    /// only redraws on save is the old behaviour, which is worth keeping when
    /// the new one cannot be had.
    ///
    /// Warning: **Closing this kills the preview.** The standalone `tinymist
    /// preview` treats the control socket going away as 「the editor left」 and
    /// shuts down (its log: `failed to receive message` → `graceful shutdown
    /// signal received`). That is the behaviour we want — the preview's life
    /// is the job's — but it means the socket must be held, not opened per
    /// message.
    control: Option<std::net::TcpStream>,
    /// **控制面在哪** —— 記着它纔接得回來。
    ///
    /// Warning: 只有那個 socket 的話，一斷就**這一場都沒有了**，而排版器還好好地跑着，
    /// 於是預覽從某一刻起悄悄不再跟着按鍵走，沒有任何跡象。
    control_at: Option<String>,
    /// 下一次可以重撥的時刻 —— 斷了不許每一幀撥一次。
    redial: Option<std::time::Instant>,
    /// 上一次告訴排版器的光標位置（緩衝區、行、字）。
    caret: Option<(u64, usize, usize)>,
    /// Which revision of which buffer was last pushed, so that a page that has
    /// not changed costs nothing.
    pushed: Option<(u64, u64)>,
    /// **[`Job::file`], made absolute** — the name the typesetter knows it by.
    ///
    /// Warning: **A relative path names nothing in its world.** `yumete s.typ` opens
    /// a buffer whose path is `s.typ`, and `updateMemoryFiles` carrying that
    /// name is read, matched against nothing, and dropped without a word — the
    /// pushes go out, the preview never moves, and both sides look healthy.
    /// `preview.rs` says the same.
    named: std::path::PathBuf,
}

/// Where the pid of a running typesetter is written.
///
/// A preview server holds a port and a few hundred megabytes, and it is killed
/// when the session ends — but only when the session ends *properly*. A panic,
/// a `SIGKILL`, a closed terminal window, and it is still there tomorrow, still
/// holding both, and nothing in the editor knows it exists. So the pid goes to
/// a file, and the next yumete to start looks.
fn server_note() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("yumete-preview-{}.pid", whose()))
}

/// Which user's file this is: two people on one machine do not share a pid.
fn whose() -> String {
    std::env::var("USER").unwrap_or_else(|_| "anon".to_string())
}

/// Remember that this process is running a typesetter, and which one.
///
/// **The name goes in beside the pid.** Adoption has to check that the pid is
/// still the program we started — a pid is reused, and killing whatever
/// inherited it would be far worse than leaving a server running — and a
/// check against the literal string `tinymist` would never adopt a preview
/// server declared in a project's own config (`[language.markdown]
/// preview`): exactly the orphan nobody would think to look for.
///
/// **Written without following a symlink.** The path is predictable and lives
/// in a directory anyone can write to, so the plain `fs::write` would happily
/// follow a link somebody left there and truncate the file at the other end.
fn note_the_server(pid: u32, program: &str) {
    let line = format!("{pid}\t{program}");
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let opened = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(server_note());
        if let Ok(mut file) = opened {
            let _ = file.write_all(line.as_bytes());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = std::fs::write(server_note(), line);
    }
}

/// Forget it: the server has been stopped.
fn forget_the_server() {
    let _ = std::fs::remove_file(server_note());
}

/// Kill a typesetter left behind by a session that ended badly.
///
/// **Checked before it is killed**, because a pid is reused: the process must
/// still be one of ours by name. A pid file naming something else — or nothing —
/// is simply removed. Returns what it did, for the status line.
#[cfg(unix)]
fn adopt_an_orphan() -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let note = server_note();
    // Read without following a link, for the same reason it is written that
    // way: the path is predictable and the directory is public.
    let mut wrote = String::new();
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&note)
        .ok()?
        .read_to_string(&mut wrote)
        .ok()?;
    let (pid, started) = match wrote.trim().split_once('\t') {
        Some((pid, program)) => (pid, program.to_string()),
        // A note from a version that wrote the pid alone.
        None => (wrote.trim(), "tinymist".to_string()),
    };
    let pid: u32 = pid.trim().parse().ok()?;
    let named = std::process::Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .output()
        .ok()?;
    let name = String::from_utf8_lossy(&named.stdout).trim().to_string();
    let _ = std::fs::remove_file(&note);
    // Still the program we started? `ps` gives a path for some programs and a
    // bare name for others, and the config may have named either.
    let started = std::path::Path::new(&started)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(started);
    if started.is_empty() || !name.ends_with(&started) {
        return None;
    }
    // SAFETY: a pid this process wrote down, checked to still be the program
    // we started, and SIGTERM, which is the polite one.
    let killed = unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) } == 0;
    killed.then(|| say!("preview.orphan-stopped", pid))
}

#[cfg(not(unix))]
fn adopt_an_orphan() -> Option<String> {
    let _ = std::fs::remove_file(server_note());
    None
}

impl Job {
    /// Start `tinymist preview`, watching its log for the address it opens on.
    fn typst(path: &std::path::Path) -> Result<Job, String> {
        Job::server(
            "tinymist",
            &[
                "preview".to_string(),
                "--no-open".to_string(),
                path.display().to_string(),
            ],
            path,
        )
    }

    /// Start a long-running program and watch its output for an address.
    ///
    /// **No shell**, and the arguments arrive already split — see
    /// `yumete_config::Runner::argv`. A server declared in a project's config
    /// is therefore a program with arguments, never a line somebody can hide a
    /// second command in.
    fn server(program: &str, args: &[String], file: &std::path::Path) -> Result<Job, String> {
        // Not the terminal's stdin: the editor's reader thread owns that, and
        // a server reading it would take keystrokes.
        let mut child = std::process::Command::new(program)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| {
                yumete_core::messages::could_not_start(program, &e)
                    .unwrap_or_else(|| say!("find.file-and-message", program, e))
            })?;
        note_the_server(child.id(), program);
        let (send, said) = std::sync::mpsc::channel();
        if let Some(log) = child.stderr.take() {
            std::thread::spawn(move || {
                use std::io::BufRead;
                let lines = std::io::BufReader::new(log).lines().map_while(Result::ok);
                let _ = send.send(server_addresses(lines));
            });
        }
        Ok(Job {
            what: Box::leak(program.to_string().into_boxed_str()),
            child,
            said,
            file: file.to_path_buf(),
            preview: 0,
            shown: None,
            control: None,
            control_at: None,
            redial: None,
            caret: None,
            pushed: None,
            named: std::fs::canonicalize(file).unwrap_or_else(|_| {
                std::env::current_dir().unwrap_or_default().join(file)
            }),
        })
    }

    /// **Dial the control plane**, once its address is known.
    ///
    /// Best effort: a preview server that has no control plane — every one but
    /// tinymist, today — simply never gets a socket, and the feature is absent
    /// rather than broken.
    fn listen_in(&mut self, at: &str) {
        use std::io::{Read, Write};
        trace(&format!("dial {at}"));
        self.control_at = Some(at.to_string());
        let Ok(mut socket) = std::net::TcpStream::connect(at) else {
            trace("  cannot connect");
            return;
        };
        // The handshake is written and the answer read before anything else
        // goes down the wire: a frame sent to a server that has not upgraded
        // is read as HTTP and the connection is dropped.
        let key = yumete_core::preview::key(a_number());
        if socket.write_all(yumete_core::preview::handshake(at, &key).as_bytes()).is_err() {
            return;
        }
        let mut head = [0u8; 1024];
        let Ok(n) = socket.read(&mut head) else { return };
        let head = String::from_utf8_lossy(&head[..n]).to_string();
        if !yumete_core::preview::accepted(&head) {
            trace(&format!("  refused: {:?}", head.lines().next()));
            return;
        }
        trace("  upgraded");
        // Warning: **Nobody reads this socket again, so nobody may block on it.**
        // The server talks back — compile status, the outline, a scroll
        // request — and a socket whose buffer fills would wedge *it*, which is
        // the same lesson the language server's stderr taught (`server.rs`).
        // Non-blocking plus a drainer thread would be the full answer; for now
        // the writes are what matter and the reads are thrown away by a thread
        // that ends when the socket closes.
        if let Ok(sink) = socket.try_clone() {
            std::thread::spawn(move || {
                let mut sink = sink;
                let mut bin = [0u8; 8192];
                while matches!(sink.read(&mut bin), Ok(n) if n > 0) {}
            });
        }
        self.control = Some(socket);
    }

    /// **Hand the typesetter what the buffer says now**, without saving it.
    ///
    /// Silent when there is no socket, when the text has not moved, or when
    /// the write fails — a preview is a convenience, and none of its failures
    /// are worth a line on a status bar that the writing needs.
    /// **這一版要不要推？**
    ///
    /// Warning: **問在把整份正文變成字串之前。** 這一句若在 `push` 裏面，呼叫方
    /// 每一幀就得先 `rope().to_string()` 再問——一章三百 KB 的稿子，**每一幀複製一
    /// 遍**，而九成九的幀正文根本沒動。
    fn wants(&self, version: (u64, u64)) -> bool {
        if self.pushed == Some(version) {
            return false;
        }
        self.control.is_some() || self.can_redial()
    }

    /// 斷了之後，這一刻可不可以再撥一次。
    fn can_redial(&self) -> bool {
        self.control_at.is_some()
            && self.redial.is_some_and(|when| std::time::Instant::now() >= when)
    }

    /// 斷了就接回來 —— 接上了回 `true`。
    ///
    /// Warning: **兩秒一次，不是每一幀一次。** 排版器真的關掉之後，每按一個鍵撥一次
    /// TCP 是打字時看得見的頓。
    fn redial(&mut self) -> bool {
        if self.control.is_some() {
            return true;
        }
        if !self.can_redial() {
            return false;
        }
        let Some(at) = self.control_at.clone() else { return false };
        self.redial = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        trace("redial");
        self.listen_in(&at);
        // 接回來了就當沒推過：那一頭的虛擬檔案系統是新的。
        if self.control.is_some() {
            self.pushed = None;
            self.caret = None;
        }
        self.control.is_some()
    }

    fn push(&mut self, path: &std::path::Path, text: &str, version: (u64, u64)) {
        use std::io::Write;
        if self.pushed == Some(version) {
            return;
        }
        if !self.redial() {
            trace("push: no socket");
            return;
        }
        let Some(socket) = self.control.as_mut() else {
            trace("push: no socket");
            return;
        };
        let said = yumete_core::preview::update_memory_files(path, text);
        let frame = yumete_core::preview::frame(&said, mask());
        trace(&format!("push {} bytes of {}", frame.len(), path.display()));
        match socket.write_all(&frame) {
            Ok(()) => self.pushed = Some(version),
            // 排版器走了，或者正在走。放掉這個 socket——但**記着地址**，過兩秒
            // 再撥一次：它可能只是重啓了一下。
            Err(_) => {
                self.control = None;
                self.redial = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
            }
        }
    }

    /// **光標在這裏** —— 預覽跟着走。
    ///
    /// Warning: **這一支是開這條 socket 的理由之一**，要真有人叫它——寫好了而沒接上
    /// 就是死代碼，預覽悄悄不再跟着按鍵走。
    ///
    /// 光標不動就不說：一幀一條的話那是每秒幾十次無謂的往返。
    fn look_at(&mut self, path: &std::path::Path, where_to: (u64, usize, usize)) {
        use std::io::Write;
        if self.caret == Some(where_to) || self.control.is_none() {
            return;
        }
        let (_, line, character) = where_to;
        let said = yumete_core::preview::panel_scroll_to(path, line, character);
        let frame = yumete_core::preview::frame(&said, mask());
        if let Some(socket) = self.control.as_mut() {
            match socket.write_all(&frame) {
                Ok(()) => self.caret = Some(where_to),
                Err(_) => {
                    self.control = None;
                    self.redial =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
                }
            }
        }
    }
}

/// **What crossed the control plane, when `YUMETE_PREVIEW_TRACE` names a file.**
///
/// The same bargain [`crate::server::trace`] makes for the language server: a
/// preview that does not redraw looks exactly like a preview that was never
/// told, and the only thing that tells them apart is whether the message went
/// out. Off unless asked for.
fn trace(what: &str) {
    let Some(path) = std::env::var_os("YUMETE_PREVIEW_TRACE") else { return };
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{what}");
    }
}

/// Four bytes that vary — all a websocket mask has to be on a loopback socket
/// we opened ourselves. See [`yumete_core::preview::frame`].
fn mask() -> [u8; 4] {
    (a_number() as u32).to_ne_bytes()
}

/// Something different every time, without a `rand` dependency: the clock, and
/// the address of a fresh allocation for the case where two calls land in the
/// same nanosecond.
fn a_number() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let here = Box::into_raw(Box::new(0u8));
    // Safety: the pointer came from `Box::into_raw` one line above and has not
    // been used for anything but its own value.
    unsafe { drop(Box::from_raw(here)) };
    now ^ (here as u128).rotate_left(64)
}

/// **Which of the addresses a preview server prints is the page.**
///
/// `tinymist preview` 開**兩個**端口，而先印出來的那個不是頁面：
///
/// ```text
/// preview server listening on http://127.0.0.1:23626
/// Control panel server listening on: 127.0.0.1:23626
/// preview server listening on http://127.0.0.1:23625
/// Data plane server listening on: 127.0.0.1:23625
/// Static file server listening on: 127.0.0.1:23625
/// ```
///
/// `curl` 過兩個：**23626 對 `GET /` 什麽都不回**，23625 回的纔是
/// `<!doctype html>`。取第一個 `http://` 就收工的話，瀏覽器打開的是控制面
/// 板——一張空白頁，而且看起來像「預覽壞了」。
///
/// 判準用**它自己說的那句話**（「端着靜態文件的那一個」），不用「第二個」：次序
/// 是那個程序的實現細節，說法是它的接口。Warning: 那一行**自己不帶 `http://`**，它寫
/// 的是 `… listening on: 127.0.0.1:23625`，所以地址是拼出來的。
///
/// 認不出來就退回第一個地址——對別的預覽服務器（`:preview` 是每個語言自己配的）
/// 總比什麽都不開強。
/// **Both of the addresses a preview server prints**, from one pass.
///
/// The page is what the browser opens. The control plane is a **websocket the
/// editor talks on** — see [`yumete_core::preview`] — and the two are found
/// together because they are printed together, by the same program, in the
/// same handful of lines.
///
/// Warning: **The control line comes first.** In the log above it is line two and the
/// static file server is line five, so one pass that remembers the control
/// address and stops at the page address gets both. Stopping matters: the
/// iterator is a live pipe, and reading it to the end would mean reading until
/// the typesetter exits.
#[derive(Default)]
struct Addresses {
    /// `http://…` — what the browser is pointed at.
    page: Option<String>,
    /// `127.0.0.1:…` — host and port, no scheme: it is dialled, not fetched.
    control: Option<String>,
}

fn server_addresses(lines: impl Iterator<Item = String>) -> Addresses {
    let mut first: Option<String> = None;
    let mut control: Option<String> = None;
    for line in lines {
        if let Some(rest) = line.split("Control panel server listening on:").nth(1) {
            let at = rest.trim();
            if !at.is_empty() {
                control = Some(at.to_string());
            }
        }
        if let Some(rest) = line.split("Static file server listening on:").nth(1) {
            let at = rest.trim();
            if !at.is_empty() {
                return Addresses { page: Some(format!("http://{at}")), control };
            }
        }
        if let Some(at) = line.find("http://") {
            let url: String = line[at..].chars().take_while(|c| !c.is_whitespace()).collect();
            first.get_or_insert(url);
        }
    }
    Addresses { page: first, control }
}

/// Run what a language declares for this verb (Feature #197).
///
/// **No shell.** The line is split by [`yumete_config::Runner::argv`] and the
/// placeholders become whole arguments, so nothing in a file name can turn
/// into a second command — which is what makes it safe for a *project's* config
/// to declare these, and a project's config is where they belong: whether a
/// `.typ` is formatted by `typstfmt` is a fact about this book, not about the
/// editor.
fn run_for_language(
    editor: &mut Editor,
    config: &Config,
    want: &yumete_core::editor::LanguageRun,
) -> String {
    // 外部程序跑在工作路徑上，同 `!cmd`。
    let here = editor.working_dir();
    let Some(runner) = config
        .language
        .get(&want.language)
        .and_then(|verbs| verbs.get(&want.verb))
    else {
        return say!(
            "language.no-such-action",
            want.language,
            want.verb
        );
    };
    // Warning: **交給程序的是絕對路徑。** 緩衝區存的路徑
    // 是**當初給的樣子**（可能是 `src/a.rs` 這種相對的），而這一支把子進程
    // 放在工作路徑上跑——給相對路徑的話 `rustfmt src/a.rs` 在 `/repo/src` 裏找
    // `/repo/src/src/a.rs`。
    let file = match want.path.is_absolute() {
        true => want.path.clone(),
        false => std::env::current_dir().unwrap_or_default().join(&want.path),
    };
    let file = file.display().to_string();
    let Some(argv) = runner.argv(&file) else {
        return say!("command.broken-line", runner.run);
    };
    let Some((program, args)) = argv.split_first() else {
        return say!("command.broken-line", runner.run);
    };
    match runner.kind {
        // The buffer goes in and comes back: the file on disk is not touched,
        // so a formatter that fails cannot destroy anything, and `u` takes the
        // formatting back like any other edit.
        yumete_config::RunKind::Filter => {
            let text = editor.current_buffer().text();
            match run_program(program, args, Some(&text), &here) {
                Ok(ran) if ran.ok => {
                    // **整份進去，整份回來。** 不走 `provide_pipe_output`：
                    // 那一支換的是選區——Normal 模式下選區是一個字，於是整份格
                    // 式化好的稿子會貼在那一個字上，原文留在後面。
                    editor.provide_formatted_text(&ran.said);
                    say!("language.replaced", want.verb)
                }
                Ok(ran) => say!("language.text-untouched", ran.why()),
                Err(err) => cannot_run(program, &err),
            }
        }
        // It reads and rewrites the file itself, so the buffer is re-read
        // afterwards — and only when it is clean, because re-reading over
        // unsaved changes is losing them.
        yumete_config::RunKind::Once => {
            if editor.current_buffer().is_modified() {
                return say!("language.save-first");
            }
            match run_program(program, args, None, &here) {
                Ok(ran) if ran.ok => {
                    let _ = editor.current_buffer_mut().reread();
                    say!("language.done", want.verb)
                }
                Ok(ran) => say!("find.file-and-message", want.verb, ran.why()),
                Err(err) => cannot_run(program, &err),
            }
        }
        // A server is a life of its own; `:preview` owns that path.
        yumete_config::RunKind::Server => {
            say!("language.is-a-server", want.verb)
        }
    }
}

/// Why a language's program did not run: the words `:!` uses for a missing
/// program, else the system's own.
fn cannot_run(program: &str, err: &io::Error) -> String {
    yumete_core::messages::could_not_start(program, err).unwrap_or_else(|| say!("language.cannot-run", err))
}

/// Run a program **directly**, with no shell between.
fn run_program(
    program: &str,
    args: &[String],
    input: Option<&str>,
    in_dir: &std::path::Path,
) -> io::Result<Ran> {
    let mut child = std::process::Command::new(program)
        .args(args)
        .current_dir(in_dir)
        .stdin(match input.is_some() {
            true => std::process::Stdio::piped(),
            false => std::process::Stdio::null(),
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    // Warning: **餵料要在另一條線程上** —— 同 [`run_capturing`]，同一個理由：直接
    // `write_all` 再 `wait_with_output` 的話，子進程的 stdout 管道一滿
    // （macOS 64 KB）它就不再讀 stdin，兩邊一起等。**屏幕凍住、`:w` 敲不進去、
    // 只能 `kill -9`，而 `kill -9` 跳過 panic 鉤子，一份搶救副本都不寫。**
    //
    // 這一支走的是 `[language.<語言>]` 的 `kind = "filter"` ＋ `:format`，和
    // `run_capturing`（`:!cat` 在 ~150 KB、`:convert` 3.1 MB 就會掛）是同一個檔裏
    // 兩支孿生函數，要一起守這一條。
    let feeder = match (input, child.stdin.take()) {
        (Some(text), Some(mut pipe)) => {
            let text = text.to_string();
            // 寫完**並且關掉**——還等着更多輸入的過濾器不會回答。`pipe` 在閉包
            // 末尾被丟掉，那一下就是關。
            Some(std::thread::spawn(move || io::Write::write_all(&mut pipe, text.as_bytes())))
        }
        _ => None,
    };
    let out = child.wait_with_output()?;
    if let Some(feeder) = feeder {
        // 過濾器可以提前不讀了（`head -1` 就是），隨之而來的 broken pipe 不是寫
        // 的那一頭的錯——這一趟成沒成，看退出碼。
        match feeder.join() {
            Ok(Ok(())) => {}
            Ok(Err(err)) if err.kind() == io::ErrorKind::BrokenPipe => {}
            Ok(Err(err)) => return Err(err),
            Err(_) => return Err(io::Error::other("the writer did not finish")),
        }
    }
    Ok(Ran {
        ok: out.status.success(),
        said: String::from_utf8_lossy(&out.stdout).into_owned(),
        complained: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

/// **What the browser shows now**: the preview, by its tab's id, and its
/// document — of the typesetter running, or of the Markdown page written.
fn in_the_browser(job: &Option<Job>, md_page: &Option<MdPage>) -> Option<(u64, std::path::PathBuf)> {
    job.as_ref()
        .map(|running| (running.preview, running.file.clone()))
        .or_else(|| md_page.as_ref().map(|page| (page.preview, page.main.clone())))
}

/// **Make the browser show what the editor says it shows**
/// (`:preview-browser`, and a window that could not be drawn): start what
/// serves the preview, start it again on the new document when the
/// following preview moved, stop it when the browser is to show nothing.
/// The Markdown page is written again as its document changes. `why`, when
/// a window could not be drawn, is said once the browser shows the preview
/// in its place.
fn follow_in_the_browser(
    editor: &mut Editor,
    config: &Config,
    job: &mut Option<Job>,
    md_page: &mut Option<MdPage>,
    why: &mut Option<String>,
) {
    let want = editor.browser_preview();
    if want.as_ref().map(|(id, _, main)| (*id, main.clone())) != in_the_browser(job, md_page) {
        // The page open in the browser, which follows to the next document
        // by itself when that is served at the same address.
        let shown = editor.preview_at().map(str::to_string);
        let stopped = stop_the_browser_preview(editor, job, md_page);
        match want {
            Some((id, kind, main)) => {
                let target = BrowserTarget { preview: id, path: &main, syntax: kind.syntax(), shown };
                match start_the_browser_preview(editor, config, job, md_page, target) {
                    true => {
                        if let Some(why) = why.take() {
                            editor.set_status(say!("preview.in-the-browser", why));
                        }
                    }
                    false => {
                        editor.stop_the_browser();
                        // A preview opened only to be shown in the browser
                        // goes with it.
                        if why.take().is_some() && !editor.preview_on_screen(id) {
                            editor.close_preview(id);
                        }
                    }
                }
            }
            None => {
                if let Some(what) = stopped {
                    editor.set_status(say!("preview.stopped", what));
                }
            }
        }
    }
    if let Some(page) = md_page.as_mut() {
        page.follow(editor);
    }
}

/// Stop what serves the browser's preview; the typesetter's name, when one
/// was running.
fn stop_the_browser_preview(editor: &mut Editor, job: &mut Option<Job>, md_page: &mut Option<MdPage>) -> Option<&'static str> {
    let mut stopped = None;
    if let Some(mut running) = job.take() {
        let _ = running.child.kill();
        let _ = running.child.wait();
        forget_the_server();
        stopped = Some(running.what);
    }
    if let Some(page) = md_page.take() {
        page.remove();
    }
    editor.set_preview_at(None);
    stopped
}

/// **What the browser is to show**: a preview, by its tab's id, its
/// document and the document's syntax, and the address the browser has
/// open already, if any.
struct BrowserTarget<'a> {
    preview: u64,
    path: &'a std::path::Path,
    syntax: yumete_core::syntax::Syntax,
    shown: Option<String>,
}

/// **The browser's preview of `target`**: the typesetter in the background
/// for Typst, its address arriving on a later turn of the loop; for
/// Markdown, the export written to a page the browser reloads by itself
/// ([`MdPage`]). Whether it started; the status line says what happened
/// either way.
fn start_the_browser_preview(
    editor: &mut Editor,
    config: &Config,
    job: &mut Option<Job>,
    md_page: &mut Option<MdPage>,
    target: BrowserTarget,
) -> bool {
    let BrowserTarget { preview, path, syntax, shown } = target;
    // **What the config says, if it says anything.** The
    // typesetter for a language is a fact about the
    // reader's machine, not about the editor — see
    // `yumete_config::Runner`. The built-in tinymist below
    // is what happens when nobody has said otherwise.
    let declared = config
        .language
        .get(syntax.name())
        .and_then(|verbs| verbs.get("preview"))
        .filter(|r| r.kind == yumete_config::RunKind::Server);
    if let Some(runner) = declared {
        let file = path.display().to_string();
        match runner.argv(&file).and_then(|argv| argv.split_first().map(|(p, a)| (p.clone(), a.to_vec()))) {
            Some((program, args)) => match Job::server(&program, &args, path) {
                Ok(mut started) => {
                    editor.set_status(say!("preview.starting", program));
                    started.preview = preview;
                    started.shown = shown;
                    *job = Some(started);
                    return true;
                }
                Err(why) => editor.set_status(why),
            },
            None => editor.set_status(say!("command.broken-line", runner.run)),
        }
        return false;
    }
    match syntax {
        yumete_core::syntax::Syntax::Typst => match Job::typst(path) {
            Ok(mut started) => {
                editor.set_status(say!("preview.typst-starting"));
                started.preview = preview;
                started.shown = shown;
                *job = Some(started);
                true
            }
            Err(why) => {
                editor.set_status(why);
                false
            }
        },
        // Markdown has no server to run: the export *is* the
        // preview, written again as the document changes.
        yumete_core::syntax::Syntax::Markdown => match MdPage::start(editor, preview, path) {
            Ok(page) => {
                let url = page.page.display().to_string();
                // The page open already reloads itself onto the next document.
                if shown.as_deref() != Some(url.as_str()) {
                    show(&url);
                }
                editor.set_preview_at(Some(url.clone()));
                editor.set_status(say!("preview.made", url));
                *md_page = Some(page);
                true
            }
            Err(err) => {
                editor.set_status(say!("preview.failed", err));
                false
            }
        },
        // Nothing to typeset: a file with no markup is
        // already what it is going to look like, and a
        // `:diff` listing is a report about two of them.
        yumete_core::syntax::Syntax::Text | yumete_core::syntax::Syntax::Diff | yumete_core::syntax::Syntax::Code(_) => {
            editor.set_status(say!("preview.nothing-to-preview"));
            false
        }
    }
}

/// How long the typing has to be still before the browser's Markdown page
/// is written again.
const MD_PAGE_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// **The browser's Markdown preview.**
///
/// The document's HTML export, as `:export html` makes it, written to a
/// page of its own in the temporary folder, and written again once the
/// typing has been still and whenever the following preview moves to
/// another document. **No server**: the browser reads the files. A short
/// script in the page loads a stamp file beside it every 700 ms and reloads
/// the page when the stamp is no longer the one it was written with — a
/// script element, since a page opened from a file may load a script from
/// beside it but may not fetch one.
struct MdPage {
    /// The preview it shows, by its tab's id.
    preview: u64,
    /// The document.
    main: std::path::PathBuf,
    /// The page, and the stamp file its script loads.
    page: std::path::PathBuf,
    stamp: std::path::PathBuf,
    /// Which revision of which buffer was written last.
    written: Option<(u64, u64)>,
    /// When a newer one was first seen.
    changed: Option<std::time::Instant>,
    /// How many times the page was written: the stamp.
    count: u64,
}

impl MdPage {
    /// Write the page of `main` for the first time.
    fn start(editor: &Editor, preview: u64, main: &std::path::Path) -> Result<MdPage, String> {
        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let mut page = MdPage {
            preview,
            main: main.to_path_buf(),
            page: dir.join(format!("yumete-preview-{pid}.html")),
            stamp: dir.join(format!("yumete-preview-{pid}.js")),
            written: None,
            changed: None,
            count: 0,
        };
        page.write(editor)?;
        Ok(page)
    }

    /// Write the page, and the stamp that tells the open page to reload.
    fn write(&mut self, editor: &Editor) -> Result<(), String> {
        self.count += 1;
        let stamp = format!("{}-{}", std::process::id(), self.count);
        let html = editor.html_of(&self.main).map_err(|e| e.to_string())?;
        let html = String::from_utf8_lossy(&html);
        let name = self.stamp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let html = with_reload(&html, &name, &stamp);
        std::fs::write(&self.page, html).map_err(|e| e.to_string())?;
        std::fs::write(&self.stamp, format!("window.yumeteStamp = \"{stamp}\";\n")).map_err(|e| e.to_string())?;
        self.written = editor.revision_of(&self.main);
        Ok(())
    }

    /// **One turn**: the page written again once the document's buffer has
    /// changed and the typing has been still.
    fn follow(&mut self, editor: &mut Editor) {
        let now = editor.revision_of(&self.main);
        if now == self.written {
            self.changed = None;
            return;
        }
        let since = *self.changed.get_or_insert_with(std::time::Instant::now);
        if since.elapsed() >= MD_PAGE_SETTLE {
            self.changed = None;
            if let Err(why) = self.write(editor) {
                editor.set_status(say!("preview.failed", why));
                self.written = now;
            }
        }
    }

    /// How long the loop may sleep before the page is due to be written.
    fn due_in(&self) -> Option<std::time::Duration> {
        self.changed.map(|since| MD_PAGE_SETTLE.saturating_sub(since.elapsed()).max(std::time::Duration::from_millis(1)))
    }

    /// Take the page and its stamp away.
    fn remove(self) {
        let _ = std::fs::remove_file(&self.page);
        let _ = std::fs::remove_file(&self.stamp);
    }
}

/// **`html` with the script that reloads it** when the stamp file `stamp`
/// beside it says anything but `seen`: before `</body>`, or at the end.
fn with_reload(html: &str, stamp: &str, seen: &str) -> String {
    let script = format!(
        "<script>(function () {{ var seen = \"{seen}\"; setInterval(function () {{ \
         var s = document.createElement('script'); s.src = '{stamp}?' + Date.now(); \
         s.onload = function () {{ s.remove(); if (window.yumeteStamp && window.yumeteStamp !== seen) location.reload(); }}; \
         s.onerror = function () {{ s.remove(); }}; document.head.appendChild(s); }}, 700); }})();</script>\n"
    );
    match html.rfind("</body>") {
        Some(at) => format!("{}{script}{}", &html[..at], &html[at..]),
        None => format!("{html}{script}"),
    }
}

/// Open a URL or a file the way the platform opens things.
fn show(target: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    // Warning: **no terminal at all**, stdin included: the opener runs while
    // the editor holds the screen, and anything it printed would sit under
    // later frames (see `photograph_command`).
    let _ = std::process::Command::new(opener)
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// **The programs the system clipboard is read with**, tried in this order;
/// `ye --health` names the first one installed.
pub const CLIPBOARD_READERS: &[(&str, &[&str])] = &[
    ("pbpaste", &[]),
    ("wl-paste", &["--no-newline"]),
    ("xclip", &["-selection", "clipboard", "-o"]),
    ("xsel", &["--clipboard", "--output"]),
];

/// What the system clipboard holds, asked of the platform.
///
/// Writing goes out through the terminal itself (OSC 52), which works over ssh
/// and inside tmux. Reading cannot: almost every terminal refuses an OSC 52
/// read, and rightly — it would let any program on the far end of a pipe empty
/// your clipboard into a file. So this asks the machine the editor is running
/// on, and says so plainly when there is nothing to ask.
pub(crate) fn read_clipboard() -> Option<String> {
    for &(program, args) in CLIPBOARD_READERS {
        if let Ok(out) = std::process::Command::new(program).args(args).output() {
            if out.status.success() {
                return String::from_utf8(out.stdout).ok();
            }
        }
    }
    None
}

/// What is said when [`read_clipboard`] finds nothing to ask.
fn clipboard_unreadable() -> String {
    "cannot read the system clipboard here — ⌘V pastes into the terminal".to_string()
}

/// 上屏方式, in the words the input method's own panel uses.
fn commit_name(cs: CommitStrategy) -> String {
    match cs {
        CommitStrategy::Delayed => say!("commit.name.delayed"),
        CommitStrategy::Unique => say!("commit.name.unique"),
        CommitStrategy::Fluency => say!("commit.name.fluency"),
    }
}

/// `:yume-commit [default|delayed|unique|fluency]` — **when** a finished code
/// goes to the page (Feature #209).
///
/// The three methods are yume's own, merged in yume's own core, so what is
/// chosen here is what the same word means in the input method everywhere
/// else. A scheme that can only be typed as whole sentences — 拼音 has no 碼表
/// to look a segment up in — says so rather than pretending the choice took.
///
/// **`default` 是第四個詞，意思是「沒有覆蓋」**：撥回去，由那個
/// 方案自己說了算，同配置檔不寫 `[ime] commit` 那一格。撥過一次也回得去。
fn commit_method(ime: &mut ImeSession, mode: &str) -> String {
    if mode.is_empty() {
        return say!("commit.set", commit_name(ime.commit_strategy()));
    }
    if mode == "default" {
        ime.set_commit_strategy(None);
        // 撥掉覆蓋之後方案自己答什麼，就報什麼——報「預設」等於什麼都沒說。
        return say!("commit.set", commit_name(ime.commit_strategy()));
    }
    let Some(cs) = CommitStrategy::from_str_tag(mode) else {
        return say!("commit.no-such-method", mode);
    };
    ime.set_commit_strategy(Some(cs));
    let now = ime.commit_strategy();
    if now != cs {
        return say!(
            "commit.scheme-is-sentence-only",
            ime.scheme_name(),
            commit_name(now)
        );
    }
    say!("commit.set", commit_name(now))
}

/// 候選面板: the bordered list, or the sentence itself (Feature #211).
///
/// The other axis from [`commit_method`], and independent of it: **when** a
/// word lands on the page and **where** you read the candidate are two
/// questions. `bare` is 空空如也 — yume's own front end already has a full
/// panel, and the surface a novel is written on does not need a second one
/// hanging off the caret.
fn panel_method(ime: &mut ImeSession, mode: &str) -> String {
    if mode.is_empty() {
        return say!("panel.set", panel_name(ime.panel_display()));
    }
    let Some(display) = PanelDisplay::parse(mode) else {
        return say!("panel.no-such-panel", mode);
    };
    ime.set_panel_display(display);
    say!("panel.set", panel_name(display))
}

/// `:yume-inline-preedit off|composition|preview` —— 正在打的那一段寫在哪、寫什麼。
///
/// 和 `:yume-panel` 分開：面板畫不畫，和正在打的那一段寫在哪，是兩件事。
fn inline_preedit_method(ime: &mut ImeSession, mode: &str) -> String {
    if mode.is_empty() {
        return say!("inline-preedit.set", preedit_name(ime.inline_preedit()));
    }
    let Some(preedit) = InlinePreedit::parse(mode) else {
        return say!("inline-preedit.no-such", mode);
    };
    ime.set_inline_preedit(preedit);
    say!("inline-preedit.set", preedit_name(preedit))
}

/// `:yume-menu-size` — how many candidates a page holds.
///
/// **A session property, not a config one.** It is read out of the session on
/// every scheme switch (see [`switch_scheme`]), so a size set here survives
/// changing schemes; the config seeds the first session at startup and has no
/// further say.
fn menu_size(ime: &mut ImeSession, n: &str) -> String {
    if let Some(n) = n.parse::<usize>().ok().filter(|n| (1..=9).contains(n)) {
        // 記下要的那個數，窗口矮的時候照舊夾小——而窗口長高了還長得回去（#516）。
        want_page_size(n);
        // **答的是剛設的那一頁，不是上一頁。** [`fit_the_page`] 要到下一幀纔
        // 夾，而這一行現在就要寫出去：不然 `:yume-menu-size 3` 回「候選面板一頁
        // 6 條」——上一個數——再問一次纔說 3。夾法與那一支同一支，所以窗口矮的
        // 時候答的仍是畫得下的那個數。
        let room = PANEL_ROOM.load(std::sync::atomic::Ordering::Relaxed);
        ime.set_page_size(match u16::try_from(room) {
            Ok(0) | Err(_) => n,
            Ok(room) => page_for_window(n, room),
        });
    }
    match ime.page_size() {
        1 => say!("ime.menu-size-is-one", 1),
        n => say!("ime.menu-size-is", n),
    }
}

/// `:yume-autocompletion` — 輸入預測 on, off, or (bare) the other one.
fn autocompletion(ime: &mut ImeSession, want: &str) -> String {
    let now = ime.prediction_enabled();
    let on = match want {
        "on" => true,
        "off" => false,
        "toggle" => !now,
        // The bare command asks, like every other switch.
        _ => now,
    };
    ime.set_prediction_enabled(on);
    say!(
        "ime.autocompletion-is",
        match on {
            true => say!("label.on"),
            false => say!("label.off"),
        }
    )
}

/// The name a 候選面板 is called by, in the language the writer reads.
fn panel_name(display: PanelDisplay) -> String {
    match display {
        PanelDisplay::Box => say!("panel.name.box"),
        PanelDisplay::Bottom => say!("panel.name.bottom"),
        PanelDisplay::Inline => say!("panel.name.inline"),
    }
}

/// 正在打的那一段寫在哪，用讀的人看得懂的話說。
fn preedit_name(preedit: InlinePreedit) -> String {
    match preedit {
        InlinePreedit::Off => say!("inline-preedit.name.off"),
        InlinePreedit::Composition => say!("inline-preedit.name.composition"),
        InlinePreedit::Preview => say!("inline-preedit.name.preview"),
    }
}

/// The data files that are installed and doing nothing, in one clause (#220).
///
/// A file that is simply **not there** is left out: half the manifest is
/// optional and an ordinary install is missing several, so listing those would
/// bury the line that matters. What is left is 「somebody put this here and the
/// core will not have it」, which is what a binary format changing its magic
/// under an old data directory looks like from the writer's chair — and which
/// would otherwise be completely silent: the 拆分 comments simply stop
/// appearing and nothing anywhere says why.
///
/// Only the first is spelled out. One reason is enough to send somebody to
/// `scripts/build.sh`, and they are nearly always the same reason.
fn data_faults(ime: &ImeSession) -> String {
    let loud: Vec<&DataProblem> = ime.problems().iter().filter(|p| p.is_loud()).collect();
    let Some(first) = loud.first() else {
        return String::new();
    };
    let one = match &first.fault {
        DataFault::Rejected {
            reason,
            magic: Some(magic),
        } => say!(
            "data.refused-magic",
            first.file,
            reason,
            magic.expected,
            magic.found
        ),
        DataFault::Rejected { reason, magic: None } => {
            say!("data.refused", first.file, reason)
        }
        DataFault::Unreadable(why) => say!("data.unreadable", first.file, why),
        // `is_loud` admits no others.
        _ => return String::new(),
    };
    match loud.len() {
        1 => one,
        n => say!("data.and-more-failed", one, n - 1),
    }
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
fn settle_inline_candidate(editor: &mut Editor, ime: &ImeSession) {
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
fn inline_text(editor: &Editor, ime: &ImeSession) -> String {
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
fn candidate_shape(editor: &Editor, ime: &ImeSession) -> PanelDisplay {
    match ime.panel_is_full()
        || !page_can_hold_a_candidate(editor)
        || editor.picker().is_some()
        || editor.mode() == Mode::Field
    {
        true => PanelDisplay::Box,
        false => ime.panel_display(),
    }
}

/// **The values the key menus show that live here**, handed to the editor
/// before a frame: the theme's mood and the input method's dials, each in
/// the word its command takes, for `空格 ,` and `空格 z` to show beside their
/// keys. Only while a menu is open: nothing else reads them.
fn tell_the_menus(editor: &mut Editor, config: &Config, ime: &ImeSession) {
    if editor.pending_menu().is_none() {
        return;
    }
    let mood = crate::theme::chosen_mood().unwrap_or(match config.theme.mode {
        yumete_config::Mode::Auto => "system",
        yumete_config::Mode::Dark => "dark",
        yumete_config::Mode::Light => "light",
    });
    editor.set_front_value("theme-mode", mood);
    editor.set_front_value("commit", ime.commit_strategy().as_str());
    editor.set_front_value("panel", ime.panel_display().tag());
    editor.set_front_value("inline-preedit", ime.inline_preedit().tag());
    editor.set_front_value("predict", match ime.prediction_enabled() {
        true => "on",
        false => "off",
    });
    editor.set_front_value("scheme", ime.scheme_name());
    editor.set_front_value("menu", ime.page_size().to_string());
    editor.set_front_value("charset", ime.charsets().filter.as_str());
    editor.set_front_value("charset-sort", ime.charsets().sort.as_str());
    editor.set_front_value("single-char", ime.active_single_char().as_str());
    if let Some(first) = ime.charsets().lanes.first() {
        editor.set_front_value("lanes", first.clone());
    }
}

/// **The `:yume-…` requests that only move a dial on the session.**
///
/// Two readers, one list. The interactive loop reads it through
/// [`switch_scheme`], and `--shot` reads it directly, between one `--keys`
/// press and the next.
///
/// Warning: **離屏那一支也要答這幾句。** 這五句一不開進程、二不碰磁碟、三不等人——
/// 動的就是這一幀畫成什麼樣。整個 `:yume-…` 家族當成「要事件循環」丟掉的話，這個
/// 倉審前端靠的那張照片恰恰照不到 `:yume-panel` 改出來的東西：三檔候選欄一張金樣
/// 都拍不了。同 #470 給 `:theme` 開的那個口子，判準逐字相同。
///
/// `None` 是「這一句不歸這裏答」——換方案要讀磁碟，報告要印幾行，那些留給循環。
pub fn settings_request(ime: &mut ImeSession, tag: &str) -> Option<String> {
    if let Some(mode) = tag.strip_prefix("commit:") {
        return Some(commit_method(ime, mode));
    }
    if let Some(mode) = tag.strip_prefix("panel:") {
        return Some(panel_method(ime, mode));
    }
    if let Some(mode) = tag.strip_prefix("inline-preedit:") {
        return Some(inline_preedit_method(ime, mode));
    }
    if let Some(n) = tag.strip_prefix("menu:") {
        return Some(menu_size(ime, n));
    }
    if let Some(want) = tag.strip_prefix("predict:") {
        return Some(autocompletion(ime, want));
    }
    if let Some(word) = tag.strip_prefix("charset:") {
        return Some(charset_method(ime, word));
    }
    if let Some(word) = tag.strip_prefix("charset-sort:") {
        return Some(charset_sort_method(ime, word));
    }
    if let Some(word) = tag.strip_prefix("lanes:") {
        return Some(lanes_method(ime, word));
    }
    if let Some(word) = tag.strip_prefix("single-char:") {
        return Some(single_char_method(ime, word));
    }
    None
}

/// 單字派's value in the interface's language: Yume's own names.
pub fn single_char_label(mode: yumete_ime::SingleCharMode) -> String {
    use yumete_ime::SingleCharMode as M;
    match mode {
        M::Both => say!("ime.single-char.both"),
        M::Primary => say!("ime.single-char.primary"),
        M::Strict => say!("ime.single-char.strict"),
    }
}

/// `:yume-single-char`: `next` steps the copy for the 上屏方式 in force the
/// way Yume's ⌃⇧D does, a word sets it, `""` asks. A scheme that does not
/// filter (拼音) is set all the same — the copy is the writer's, kept for the
/// next scheme — and says it changes nothing here.
fn single_char_method(ime: &mut ImeSession, word: &str) -> String {
    let now = ime.active_single_char();
    let want = match word {
        "" => now,
        "next" => yumete_ime::SingleChars::next(now),
        word => match yumete_ime::SingleCharMode::from_str_tag(word) {
            Some(mode) => mode,
            None => return say!("ime.charset-no-such", word),
        },
    };
    if want != now {
        ime.set_active_single_char(want);
    }
    if !ime.single_char_applies() {
        return say!("ime.single-char-inert", ime.scheme_name());
    }
    let copy = match ime.single_char_is_sentence() {
        true => say!("ime.single-char.copy.sentence"),
        false => say!("ime.single-char.copy.char"),
    };
    say!("ime.single-char-is", copy, single_char_label(ime.active_single_char()))
}

/// 字集過濾's value in the interface's language: Yume's own names.
pub fn charset_label(filter: yumete_ime::CharsetFilterMode) -> String {
    use yumete_ime::CharsetFilterMode as F;
    match filter {
        F::All => say!("ime.charset.all"),
        F::Common => say!("ime.charset.common"),
        F::Tonggui => say!("ime.charset.tonggui"),
        F::Harmonic => say!("ime.charset.harmonic"),
        F::Custom => "custom".to_string(),
    }
}

/// 字集排序's value in the interface's language.
pub fn charset_sort_label(sort: yumete_ime::CharsetSortMode) -> String {
    use yumete_ime::CharsetSortMode as S;
    match sort {
        S::Original => say!("ime.sort.original"),
        S::Common => say!("ime.sort.common"),
        S::Tonggui => say!("ime.sort.tonggui"),
        S::Harmonic => say!("ime.sort.harmonic"),
        S::Custom => "custom".to_string(),
    }
}

/// One lane's name, Yume's own, or its id when it has none.
pub fn lane_label(id: &str) -> String {
    match id {
        "tonggui" => say!("ime.lane.tonggui"),
        "tongfan" => say!("ime.lane.tongfan"),
        "tai" => say!("ime.lane.tai"),
        "common" => say!("ime.lane.common"),
        "harmonic" => say!("ime.lane.harmonic"),
        "guji" => say!("ime.lane.guji"),
        "gang" => say!("ime.lane.gang"),
        other => other.to_string(),
    }
}

/// `:yume-charset`: `""` asks, or a filter by yume's name.
fn charset_method(ime: &mut ImeSession, word: &str) -> String {
    if !word.is_empty() {
        let filter = yumete_ime::CharsetFilterMode::from_str_tag(word)
            .filter(|f| *f != yumete_ime::CharsetFilterMode::Custom);
        let Some(filter) = filter else {
            return say!("ime.charset-no-such", word);
        };
        let mut charsets = ime.charsets().clone();
        charsets.filter = filter;
        ime.set_charsets(charsets);
    }
    say!("ime.charset-is", charset_label(ime.charsets().filter))
}

/// `:yume-charset-sort`. Under a scheme whose candidates come from the
/// sentence lattice it is set all the same and says it does nothing there,
/// as Yume's own key does.
fn charset_sort_method(ime: &mut ImeSession, word: &str) -> String {
    if !word.is_empty() {
        let sort = yumete_ime::CharsetSortMode::from_str_tag(word)
            .filter(|s| *s != yumete_ime::CharsetSortMode::Custom);
        let Some(sort) = sort else {
            return say!("ime.charset-no-such", word);
        };
        let mut charsets = ime.charsets().clone();
        charsets.sort = sort;
        ime.set_charsets(charsets);
    }
    let said = say!("ime.sort-is", charset_sort_label(ime.charsets().sort));
    match ime.commit_strategy() == CommitStrategy::Fluency && !ime.active_lanes().is_empty() {
        true => format!("{said} · {}", say!("ime.sort-inert")),
        false => said,
    }
}

/// `:yume-lanes`: `""` asks, a lane's id puts it first (any of Yume's seven,
/// as `[ime] lanes` takes them), `default` is Yume's order.
fn lanes_method(ime: &mut ImeSession, word: &str) -> String {
    let mut charsets = ime.charsets().clone();
    match word {
        "" => {}
        "default" => charsets.lanes = yumete_ime::LANES.iter().map(|l| l.to_string()).collect(),
        id if yumete_config::LANE_WORDS.contains(&id) => charsets.put_first(id),
        other => return say!("ime.charset-no-such", other),
    }
    if !word.is_empty() {
        ime.set_charsets(charsets);
    }
    say!("ime.lanes-is", lanes_said(&ime.charsets().lanes))
}

/// The lanes in order, the first one marked.
pub fn lanes_said(lanes: &[String]) -> String {
    lanes
        .iter()
        .enumerate()
        .map(|(i, id)| match i {
            0 => format!("{}{}", lane_label(id), say!("ime.lane.first")),
            _ => lane_label(id),
        })
        .collect::<Vec<_>>()
        .join(&say!("ime.lane.separator"))
}

/// Switch the IME to the named scheme, and say what happened.
///
/// Only 靈明 ships with yumete. The others are yume's own data, installed the
/// way yume installs it — `scripts/build.sh`, or a download from
/// yuhao-assess-data into the data directory — and a 碼表 of one's own goes in
/// `.yumete/` beside the manuscript. So the failure worth naming is not "no
/// such scheme" but "that scheme's tables are not on this machine".
/// Put the input method into one of its three states, and say which (#290).
///
/// **Loading is part of `Chinese`**: turning it on with no 碼表 loaded is
/// 「開始打中文」, and nobody who asked for that wanted to be told they are not
/// ready. The other two need nothing loaded — handing the keyboard back is
/// something a session with no table can do just as well.
///
/// Handing it back leaves 中/ABC alone, so coming back comes back to what you
/// were typing in.
fn engage(ime: &mut ImeSession, want: Engagement, config: &Config) -> String {
    if want == Engagement::Chinese && !ime.available() {
        let loaded = switch_scheme(ime, "", config);
        if !ime.available() {
            return loaded;
        }
    }
    ime.set_engaged(want != Engagement::Off);
    let chinese = want == Engagement::Chinese;
    if want != Engagement::Off && ime.is_chinese() != chinese {
        ime.toggle_language();
    }
    match want {
        Engagement::Chinese => say!("ime.chinese", ime.scheme_name()),
        Engagement::Ascii => say!("ime.abc"),
        Engagement::Off => say!("ime.off"),
    }
}

/// Will this request go to the disk for a 碼表 (#341)?
///
/// Loading is a tenth of a second and more — 134.7 ms for the binary form of
/// 一百二十五萬條, 546.1 ms for the same table as text — and it happens inside
/// the keystroke that asked for it. The loop paints 「正在載入碼表…」 before
/// making the call rather than loading on a thread of its own: what the writer
/// wants to type next is 漢字 out of the table that is not there yet, so there
/// is nothing useful for them to do while it loads, and a session swapped in
/// under a half-typed code is a way to be wrong that a sentence on the status
/// line is not.
///
/// Erring towards saying it: a request that turns out to load nothing has
/// painted one frame too many, and that frame is the truth one keystroke early.
/// It is the same shape as the cold start, which puts the page up first and
/// reads the 14 MB after (`Deferred`) — this is that line reached from a
/// command instead of from launch.
fn loading_the_table(tag: &str, ime: &ImeSession) -> bool {
    match tag {
        // The question, and the two settings: all three answer out of the
        // session that is already here.
        "?" => false,
        _ if tag.starts_with("commit:")
            || tag.starts_with("charset:")
            || tag.starts_with("charset-sort:")
            || tag.starts_with("lanes:")
            || tag.starts_with("single-char:")
            || tag.starts_with("panel:")
            || tag.starts_with("menu:")
            || tag.starts_with("predict:") =>
        {
            false
        }
        // Handing the keyboard back needs no 碼表, and asking for 中文 needs
        // one only when there is none — that is the once-a-session cost that
        // startup did not pay (#290).
        _ if tag.starts_with("lang:") => tag == "lang:chinese" && !ime.available(),
        // A named scheme, a file of one's own, the system's copy, the builtin:
        // every one of them reads a table.
        _ => true,
    }
}

/// The ASCII stamp a 碼表 or 字料 file opens with, when it has one.
///
/// Every yume binary format starts with a magic carrying the day that format
/// last changed — `YTB20260828` for a 碼表, `YFL20260913` for the 讀音表. The
/// core refuses a file whose stamp it does not know, and the refusal reads as
/// 「bad magic」, which says nothing about *which* generation the file is. On
/// this page the stamp turns a bug report into one screenshot.
///
/// `None` for anything without one: text, fonts, and a file too short to hold a
/// stamp. A stamp is ASCII alphanumerics from the first byte, and every format
/// yume has ever written begins with `Y`.
fn magic_of(path: &std::path::Path) -> Option<String> {
    use std::io::Read as _;
    let mut head = [0u8; 11];
    let read = std::fs::File::open(path).ok()?.read(&mut head).ok()?;
    let stamp: String = head[..read]
        .iter()
        .copied()
        .take_while(u8::is_ascii_alphanumeric)
        .map(char::from)
        .collect();
    (stamp.len() >= 4 && stamp.starts_with('Y')).then_some(stamp)
}

/// Where the editor looks for 碼表 and 字料, layer by layer, and what it found.
///
/// **Why this is a command and not a comment.** Six directories are searched in
/// an order nobody can see, and the failure it exists for is silent: a reader
/// installs 宇浩, types 漢字, gets the cut table anyway, and has no way to ask
/// *which* of the six the editor read. `:yume-where` is that question, and the
/// answer opens as a buffer so it can be searched and its paths followed.
///
/// The order is `yumete_config::data_search_layers()` — first directory holding
/// a file wins — with the built-in tables named last, because they are what
/// answers when none of the six do.
fn where_report(ime: &ImeSession) -> String {
    use std::fmt::Write as _;
    use yumete_config::DataSource;
    let manifest = ime.data_file_names();
    let mut out = String::new();
    let _ = writeln!(out, "{}\n", say!("yume.where.head"));
    let mut last: Option<DataSource> = None;
    let mut nth = 0;
    // **The first layer is drawn even when it is empty.** It is the
    // one place a reader may name for himself, and the page is where he finds
    // out that he can: an unset layer that is simply missing teaches nothing,
    // and a layer like `~/.local/share/yumete` would teach the wrong thing by
    // being writable with a file copy.
    let layers = yumete_config::data_search_layers();
    if !layers.iter().any(|l| l.source == DataSource::Config) {
        nth += 1;
        let _ = writeln!(out, "{}", say!("yume.where.layer", nth, say!("yume.where.from.config")));
        let _ = writeln!(out, "    {}", say!("yume.where.not-named"));
    }
    for found in layers {
        if last != Some(found.source) {
            nth += 1;
            let label = match found.source {
                DataSource::Config => say!("yume.where.from.config"),
                DataSource::Env => say!("yume.where.from.env"),
                DataSource::Prefix => say!("yume.where.from.prefix"),
                DataSource::BesideExe => say!("yume.where.from.beside-exe"),
                DataSource::Yume => say!("yume.where.from.yume"),
            };
            let _ = writeln!(out, "{}", say!("yume.where.layer", nth, label));
            last = Some(found.source);
        }
        // **Name every file, and the generation stamp it carries.** Folding
        // the list after four names (「… 共 19 個」) would keep the wrong four:
        // a reader whose 拼音 is gone needs to see `data/pinyin.yflb` on the
        // list, not a count. The stamp is here for the same reason — tables
        // one format generation behind (`YFL3` where the core wants
        // `YFL20260913`) are settled by one screenshot when both are on the
        // page, instead of by downloading the reader's package.
        //
        // The name is the path **as it was found**, relative to the directory,
        // because the two layouts in the wild differ exactly there: 宇浩's own
        // tree and the macOS bundle keep `data/pinyin.yflb`, and an older Linux
        // install lays the same file flat (see `data_paths_in`).
        let here: Vec<String> = manifest
            .iter()
            // Warning: **同一條規矩問兩處**：找得到的與報得出的必須是同一批文件，
            // 否則這張單子會說「沒有」而輸入法明明讀到了（見 `data_paths_in`）。
            .filter_map(|rel| {
                let path =
                    yumete_ime::data_paths_in(&found.dir, rel).into_iter().find(|p| p.is_file())?;
                let shown = path.strip_prefix(&found.dir).unwrap_or(&path).display().to_string();
                Some(match magic_of(&path) {
                    Some(stamp) => format!("{shown}  {stamp}"),
                    None => shown,
                })
            })
            .collect();
        let _ = writeln!(out, "    {}", found.dir.display());
        match here.is_empty() {
            true => {
                let _ = writeln!(out, "        {}", say!("yume.where.nothing"));
            }
            false => {
                for one in &here {
                    let _ = writeln!(out, "        {one}");
                }
            }
        }
    }
    let _ = writeln!(out, "{}", say!("yume.where.layer", nth + 1, say!("yume.where.builtin")));
    // **一家一行**：二進制裏嵌了幾張（靈明 ＋ 星陳）就報幾行，不寫死一張。
    let built_in = yumete_ime::builtin_tables();
    // **全息拆分表也在裏面。** 它不分方案，所以是自己一行，沒有版
    // 本——上面那個日期是 `VERSION` 裏碼表的戳記。這張單子是全樹唯一答得出「我
    // 這份二進制到底帶了什麼」的地方，而 `空格 n` 查不出東西時缺的可能正是它。
    let chaifen = yumete_ime::has_builtin_chaifen();
    match built_in.is_empty() && !chaifen {
        true => {
            let _ = writeln!(out, "    {}", say!("yume.where.nothing"));
        }
        false => {
            for scheme in built_in {
                let name = scheme.factory_name().unwrap_or_else(|| scheme.tag());
                let when = yumete_ime::builtin_version().unwrap_or_default();
                let _ = writeln!(out, "    {}", say!("yume.where.builtin-is", name, when));
            }
            if chaifen {
                let _ = writeln!(out, "    {}", say!("yume.where.builtin-chaifen"));
            }
        }
    }
    words_report(&mut out, ime);
    // 沒有表的時候由這一頭說——`table_source` 住在一個沒有文案表的 crate 裏。
    let now = match source_said(ime) {
        Some(said) => said,
        None => say!("yume.where.no-table"),
    };
    let _ = writeln!(out, "\n{}", say!("yume.where.now", now));
    out
}

/// **The word lists read for this scheme**: the Yume app's, which yumete
/// only reads, then yumete's own. Paths and counts, never an entry — what a
/// writer taught an input method is theirs, and this page may be shared.
fn words_report(out: &mut String, ime: &ImeSession) {
    use std::fmt::Write as _;
    let read = ime.user_files_read();
    for (own, head) in [(false, say!("yume.where.words-app")), (true, say!("yume.where.words-own"))] {
        let _ = writeln!(out, "\n{head}");
        let files: Vec<_> = read.iter().filter(|f| f.own == own).collect();
        let root = ime.user_word_roots().and_then(|r| match own {
            true => r.own.clone(),
            false => r.app.clone(),
        });
        if let Some(root) = &root {
            let _ = writeln!(out, "    {}", root.display());
        }
        match (files.is_empty(), root.is_some() && ime.available()) {
            (true, false) => {
                let _ = writeln!(out, "        {}", say!("yume.where.words-unread"));
            }
            (true, true) => {
                let _ = writeln!(out, "        {}", say!("yume.where.nothing"));
            }
            (false, _) => {
                for file in files {
                    let shown = match &root {
                        Some(root) => file.path.strip_prefix(root).unwrap_or(&file.path),
                        None => &file.path,
                    };
                    let _ = writeln!(
                        out,
                        "        {}",
                        say!("yume.where.words-file", shown.display(), file.entries)
                    );
                }
            }
        }
    }
    // Whether anything goes into yumete's own folder, and where to look at it.
    let learn = match ime.learn() {
        true => say!("yume.where.learn-on"),
        false => say!("yume.where.learn-off"),
    };
    let _ = writeln!(out, "    {learn}");
}

/// Where the 碼表 in use came from, in words (`:yume-which`, `:yume ?`).
fn source_said(ime: &ImeSession) -> Option<String> {
    Some(match ime.table_source()? {
        yumete_ime::TableSource::File(path) => path,
        yumete_ime::TableSource::Builtin(Some(version)) => say!("ime.source.builtin-version", version),
        yumete_ime::TableSource::Builtin(None) => say!("ime.source.builtin"),
        yumete_ime::TableSource::Installed => say!("ime.source.installed"),
    })
}

/// What to answer when a 方案名 is not one of ours. Both the `!` form and the
/// plain form land here so the misspelling gets the same list either way.
fn no_such_scheme(tag: &str) -> String {
    let names = Scheme::all()
        .iter()
        .map(|s| s.tag())
        .collect::<Vec<_>>()
        .join(" ");
    format!("no scheme '{tag}' — one of: {names}")
}

fn switch_scheme(ime: &mut ImeSession, tag: &str, config: &Config) -> String {
    // Two questions ride the same request, because both are about the session
    // the front end holds and neither is worth a second channel.
    if tag == "?" {
        let head = if ime.available() {
            say!(
                "ime.state",
                ime.scheme_name(),
                // 這一支只在 `available()` 爲真的時候走得到，所以一定說得出。
                source_said(ime).unwrap_or_default(),
                annotation_state(ime),
                commit_name(ime.commit_strategy()),
            )
        } else if yumete_ime::has_builtin_table() {
            say!("ime.not-started")
        } else {
            say!("ime.not-started-no-builtin")
        };
        // 面板 only when there is not one: a writer who sees no candidate list
        // and wonders where it went is the only one who needs telling, and the
        // line is already four clauses long (Feature #211).
        let head = match ime.panel_display() {
            PanelDisplay::Box => head,
            display => format!("{head} · {}", say!("scheme.panel-is", panel_name(display))),
        };
        // 單字派, the copy for the 上屏方式 in force, where the scheme has one.
        let head = match ime.available() && ime.single_char_applies() {
            true => format!(
                "{head} · {}",
                say!("ime.single-char-state", single_char_label(ime.active_single_char()))
            ),
            false => head,
        };
        // 內嵌也只在不是出廠那一檔的時候纔報，理由同上：出廠的樣子不用告訴人。
        let head = match ime.inline_preedit() {
            InlinePreedit::Off => head,
            preedit => format!("{head} · {}", say!("scheme.preedit-is", preedit_name(preedit))),
        };
        // The one thing `:yume` could not say before #220: a file that is
        // installed and doing nothing. It goes last because it is rare, and it
        // goes here because this is the question it answers.
        let faults = data_faults(ime);
        return match faults.is_empty() {
            true => head,
            false => format!("{head} · {faults}"),
        };
    }
    // The five that only move a dial on the session — one list, two readers
    // (see [`settings_request`]).
    if let Some(said) = settings_request(ime, tag) {
        return said;
    }
    if let Some(path) = tag.strip_prefix('=') {
        let path = std::path::PathBuf::from(shellexpand(path));
        return match ImeSession::from_table_file(&path) {
            Ok(mut table) => {
                table.set_page_size(ime.page_size());
                ime.save_learning();
                table.set_learn(ime.learn());
                // Kept for the next scheme: a table of one's own reads no word lists.
                if let Some(roots) = ime.user_word_roots().cloned() {
                    table.set_user_word_roots(roots);
                }
                table.set_charsets(ime.charsets().clone());
                table.set_single_chars(ime.single_chars());
                table.carry_annotation_from(ime);
                table.set_commit_strategy(ime.commit_override());
                table.set_panel_display(ime.panel_display());
                table.set_inline_preedit(ime.inline_preedit());
                let skipped = table.table_skipped();
                *ime = table;
                let loaded = say!("ime.table-loaded", path.display());
                // Said only when there is something to say. A table of your
                // own is a path you typed, and the quiet failure is pointing
                // it at the wrong file: rows that do not fit are dropped, so
                // without this the panel would answer from a table with
                // holes in it and nothing would have mentioned them (#344).
                match skipped {
                    0 => loaded,
                    n => format!("{loaded} · {}", say!("ime.table-skipped", n)),
                }
            }
            Err(yumete_ime::TableRefused::Unread(why)) => why,
            Err(yumete_ime::TableRefused::NoRows(path)) => say!("ime.table-no-rows", path.display()),
        };
    }
    // The three states, by name (#290). The lone-Shift tap crosses between
    // the first two; the third is reached from here and nowhere else.
    if let Some(want) = tag.strip_prefix("lang:") {
        let want = match want {
            "chinese" => Engagement::Chinese,
            "abc" => Engagement::Ascii,
            // **`空格 空格` 翻個面。** 哪一頭由這裏答，因為「此刻
            // 挂着沒有」只有這一邊知道——核心那頭發的是「翻一下」，不是一個狀態。
            // 挂着就摘下來；摘着的就挂上**並且直接是中文**。中文還是字母那一根軸
            // 歸 Shift。
            "toggle" => match ime.holding_the_keys() {
                true => Engagement::Off,
                false => Engagement::Chinese,
            },
            _ => Engagement::Off,
        };
        return engage(ime, want, config);
    }
    // The 碼表 the system has — `builtin`'s other half.
    // `Space z n`: the next scheme in menu order, as ⌃⇧N is in Yume.
    // Past the schemes whose 碼表 is not installed, rather than stopping at
    // the first of those and saying so on every press, round to the start.
    if tag == "scheme:next" {
        let start = ime.scheme();
        let mut next = start.next();
        let mut said = String::new();
        while next != start {
            said = switch_scheme(ime, next.tag(), config);
            if ime.scheme() == next && ime.available() {
                return said;
            }
            next = next.next();
        }
        return said;
    }
    if tag == "~" {
        let mut full = ImeSession::from_default_dirs(ime.scheme());
        // The binary's own tables answer when nothing is installed, and they
        // are not what was asked for.
        if !full.available() || full.is_builtin() {
            return say!("ime.no-table-installed", ime.scheme_name());
        }
        full.carry_settings_from(ime);
        *ime = full;
        return say!("ime.scheme-from-system", ime.scheme_name());
    }
    // **`!` 後面跟得了一個方案名**；`! xingchen` 是內嵌的星陳。
    // `!` 光着是**眼下這個方案**的內嵌那一份：拼音、靈明、星陳三家都在二進制裏。
    if let Some(rest) = tag.strip_prefix('!') {
        let rest = rest.trim();
        let scheme = match rest.is_empty() {
            true => Some(ime.scheme()),
            false => yumete_ime::Scheme::from_tag(rest),
        };
        let Some(scheme) = scheme else {
            return no_such_scheme(rest);
        };
        let Some(mut full) = ImeSession::builtin(scheme) else {
            return match yumete_ime::builtin_tables().is_empty() {
                true => say!("ime.no-builtin-table"),
                false => say!("ime.no-builtin-table-for", scheme.factory_name().unwrap_or(scheme.found_name())),
            };
        };
        full.carry_settings_from(ime);
        *ime = full;
        return say!("ime.builtin-scheme", ime.scheme_name());
    }
    // No name means "the one this project writes in" — `:yume s` is the whole
    // of starting to type, and the config already said which.
    let tag = if tag.is_empty() {
        config.ime.scheme.as_str()
    } else {
        tag
    };
    let Some(scheme) = Scheme::from_tag(tag) else {
        return no_such_scheme(tag);
    };
    // The session may be the language-only one that starts every launch, in
    // which case there is no 碼表 in it to switch *from* — so this is the
    // hundred milliseconds nobody paid at startup, paid now, once, by the
    // person who asked to type.
    if !ime.available() {
        let mut full = ImeSession::from_default_dirs(scheme);
        if full.available() {
            full.carry_settings_from(ime);
            let name = full.scheme_name().to_string();
            *ime = full;
            return say!("ime.scheme-now", name);
        }
        return say!("scheme.table-not-installed", tag);
    }
    let was = ime.scheme();
    if ime.set_scheme(scheme) {
        return say!("ime.scheme-now", ime.scheme_name());
    }
    // Put back what was working rather than leaving the writer unable to type.
    ime.set_scheme(was);
    say!("scheme.table-not-installed", tag)
}

/// **A mode's name as the reader sees it**: yume's two and
/// `off` in the interface's language, a mode the config adds as written.
pub fn annotation_label(mode: Option<&str>) -> String {
    match mode {
        None | Some("off") => say!("annotation.mode.off"),
        Some("multi") => say!("annotation.mode.multi"),
        Some("double") => say!("annotation.mode.double"),
        Some(other) => other.to_string(),
    }
}

/// `:yume-annotation`: `None` asks, `off`, `next`, or a mode by name. Says
/// what is in force afterwards, or why nothing changed.
fn annotate(ime: &mut ImeSession, word: Option<&str>) -> String {
    if !ime.annotations_available() {
        return say!("annotation.unavailable");
    }
    match word {
        None => {}
        Some("off") => {
            ime.set_annotation(None);
        }
        Some("next") => {
            ime.cycle_annotation();
        }
        Some(name) if ime.annotation_modes().iter().any(|m| m.name == name) => {
            ime.set_annotation(Some(name));
        }
        Some(name) => {
            let names: Vec<String> =
                ime.annotation_modes().iter().map(|m| m.name.clone()).collect();
            return say!("annotation.unknown", name, names.join(" "));
        }
    }
    annotation_said(ime)
}

/// The annotation in force, as a label: the mode's name, or under 拼音,
/// which draws its own fields whatever the mode, on or off.
fn annotation_state(ime: &ImeSession) -> String {
    match (ime.scheme_owns_fields(), ime.annotation()) {
        (true, Some(_)) => say!("annotation.mode.on"),
        (true, None) => say!("annotation.mode.off"),
        (false, mode) => annotation_label(mode),
    }
}

/// The status line's word on the annotation: 「注解：多重」, or under 拼音
/// 「拼音模式注解：开」.
fn annotation_said(ime: &ImeSession) -> String {
    match ime.scheme_owns_fields() {
        true => say!("annotation.pinyin-now", annotation_state(ime)),
        false => say!("annotation.now", annotation_state(ime)),
    }
}

/// End a half-typed composition before something that is not a key moves the
/// caret (#336).
///
/// **`Event::Mouse` and `Event::Paste` are siblings of `Event::Key`, and they
/// never asked whether the IME was in the middle of a word.** Type half a 拆分,
/// click another tab, and `show_buffer_at` changes the buffer while the preedit
/// is still alive — it redraws at the caret of the **new file**, and the next
/// space commits it *there*. A few characters of somebody else's chapter, in a
/// document they were not even looking at, and nothing on the screen said so.
///
/// Whether an event is about to move the caret, so a half-typed word must
/// end before it does: a paste, a click, a drag. Not the wheel, which moves
/// the page, and not the pointer merely passing over the screen. An open
/// picker takes no mouse ([`mouse_held_off`]), so a click over it moves
/// nothing and the word typed into its query stands.
fn moves_the_caret(event: &Event, picker_open: bool) -> bool {
    match event {
        Event::Paste(_) => true,
        Event::Mouse(mouse) => {
            !matches!(mouse.kind, MouseEventKind::ScrollDown | MouseEventKind::ScrollUp | MouseEventKind::Moved)
                && !picker_open
        }
        _ => false,
    }
}

/// Whether an event read from the terminal is worth a pass of the loop. The
/// pointer passing over the screen with no button held answers nothing, yet
/// the terminal reports every cell it crosses, and each pass draws a whole
/// frame: one sweep across the screen was dozens of frames for nothing.
///
/// **Except where a hover panel may be wanted** (`hover`, the loop's
/// [`HOVER_WANTED`]): then the pointer coming to a cell it was not on is
/// news, since resting there may bring a panel up and leaving puts one
/// away. Motion within a cell still costs nothing. `last` is the cell of
/// the last mouse event read, whichever kind.
fn worth_a_pass(event: &Event, hover: bool, last: &mut Option<(u16, u16)>) -> bool {
    let Event::Mouse(mouse) = event else { return true };
    let cell = (mouse.column, mouse.row);
    let new = *last != Some(cell);
    *last = Some(cell);
    mouse.kind != MouseEventKind::Moved || (hover && new)
}

/// **Whether the reader passes the pointer's motion on** ([`worth_a_pass`]):
/// set by the loop from `[editor] mouse` and `mouse_hover`, read by the
/// reader thread on every event.
static HOVER_WANTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// **What the hover panel hears** (`crate::hover`): the pointer coming to a
/// cell — over nothing a panel is for when a page that takes the mouse is
/// open or a picker or a `:` menu holds it off ([`mouse_held_off`]) — and
/// whatever puts a panel away: a key, a click, a drag, the wheel, a paste,
/// the window resized, focus leaving.
///
/// **Over the word a rest is about, the pointer has not left**: while a
/// word of the text has a question out or a panel up, its other cells are
/// the same place, so the panel stays as the pointer moves along the word.
fn hear_for_the_hover(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &mut Seats,
    event: &Event,
    pages: bool,
    now: std::time::Instant,
) {
    use ratatui::crossterm::event::KeyEventKind;
    match event {
        Event::Mouse(mouse) if mouse.kind == MouseEventKind::Moved => {
            let free = !pages && !mouse_held_off(editor, seats, *mouse);
            let on_the_word = free
                && seats.hover.word().is_some_and(|word| {
                    text_hit(editor, config, size, seats, *mouse, None).is_some_and(|hit| hit.on && word.over.contains(&hit.at))
                });
            if !on_the_word {
                seats.hover.moved(free.then_some((mouse.column, mouse.row)), now);
            }
        }
        Event::Mouse(mouse) => seats.hover.pressed((mouse.column, mouse.row), now),
        Event::Key(key) if key.kind != KeyEventKind::Release => seats.hover.dismiss(),
        Event::Paste(_) | Event::Resize(..) => seats.hover.dismiss(),
        Event::FocusLost => seats.hover.lost_focus(),
        _ => {}
    }
}

/// **Ask the text what the word under the rested pointer is** (`[editor]
/// mouse_hover_text`), once per rest ([`crate::hover::Hover::text_owed`]):
/// what `Space k` would show with the cursor there
/// ([`Editor::what_is_at`]). Writing answers at once; in code the question
/// goes to the language servers, and the answer comes back through
/// [`crate::server::Servers::take_pointed`]. The cell is read as a click
/// reads it ([`text_hit`]), and only a cell with a character of the file
/// in it asks.
fn ask_the_text(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &mut Seats,
    servers: &mut crate::server::Servers,
) {
    use yumete_core::editor::Pointed;
    let Some((column, row)) = seats.hover.text_owed() else { return };
    let mouse = ratatui::crossterm::event::MouseEvent { kind: MouseEventKind::Moved, column, row, modifiers: KeyModifiers::NONE };
    let hit = text_hit(editor, config, size, seats, mouse, None).filter(|hit| hit.on);
    let word = |over: std::ops::Range<usize>| crate::hover::Word { over, zong: hit.as_ref().and_then(|hit| hit.zong) };
    match hit.as_ref().and_then(|hit| editor.what_is_at(hit.at)) {
        Some(Pointed::Entry { over, view }) => {
            // No more of the entry than a screen could hold.
            let upto = size.map_or(0, |size| size.height.max(size.width) as usize);
            seats.hover.text_says(word(over), crate::hover::entry_words(&view, upto));
        }
        Some(Pointed::Code { over, path, line, utf16 }) if servers.ask_at_the_pointer(editor, config, &path, line, utf16) => {
            seats.hover.text_waits(word(over));
        }
        _ => seats.hover.text_has_nothing(),
    }
}

/// Discarded rather than committed. A preedit is not writing yet: half a code
/// has not chosen a character, and inserting whatever the engine happens to
/// have on top would be putting a word in the writer's mouth. What is lost is
/// three keystrokes they were about to abandon anyway — they clicked away.
///
/// Warning: **Not on the wheel.** The wheel leaves the caret alone while a code is
/// half-typed ([`wheel_scroll`]), so the composition is still where the writer
/// left it and cancelling it because they looked somewhere would be its own
/// small betrayal.
fn end_the_composition(ime: &mut ImeSession, editor: &mut Editor) {
    if !ime.is_composing() {
        return;
    }
    ime.escape();
    // Anything the engine had already handed over is writing, and belongs in
    // the buffer the writer typed it into — which is still the current one,
    // because this runs before the click is acted on.
    let committed = ime.take_committed();
    if !committed.is_empty() {
        editor.insert_committed(&committed);
    }
}

/// Route one Insert-mode key press to the IME. Returns `true` when the IME
/// consumed it (so the editor must not also see it). Committed text is inserted
/// into the editor at the cursor.
fn ime_handle(
    ime: &mut ImeSession,
    editor: &mut Editor,
    code: KeyCode,
    mods: KeyModifiers,
) -> bool {
    if !ime.is_chinese() {
        // ASCII pass-through: the editor inserts the character normally.
        return false;
    }
    let composing = ime.is_composing();
    // **A letter the open surround menu lists is that entry** (`md` `m`, `ds`
    // `t`, `ys` `b`), not the first letter of a code: with nothing composed
    // yet it goes to the editor, and punctuation still goes through the
    // engine, so `ms(` writes `（…）`.
    if !composing && map_key(code, mods).is_some_and(|key| editor.takes_as_a_menu_entry(key)) {
        return false;
    }
    // **快捷符號 owns the keyboard while it is up** — every printable key goes
    // straight to the engine, which has `shortcut_input` for exactly this: a
    // letter commits its symbol, the lead key again commits 「；」, anything
    // else leaves the mode and is re-read as a fresh keypress.
    //
    // Warning: **Ahead of the 選重 arms, not after them.** The buffer holds the lead
    // key and the table counts as candidates, so `key_action` reads the state
    // as 「組字中，有候選」 — and in 靈明 that makes `;` mean 選二. `;;` then
    // committed the **second entry** (`b` ＝ 「～」) instead of 「；」, and `'`
    // would have committed the third. The mode has no 選重 in it at all, which
    // is why yume's own front ends branch on it before anything else
    // (`frontends/windows/src/KeyHandler.cpp:675`).
    if ime.is_shortcut() {
        match code {
            // The lead key again, Space: both 「；」. Enter commits the raw
            // buffer, Backspace and Esc put the table away.
            KeyCode::Char(' ') => ime.space(),
            KeyCode::Enter => ime.enter(),
            KeyCode::Backspace => {
                ime.backspace();
            }
            KeyCode::Esc => ime.escape(),
            KeyCode::Char('c') if mods.contains(KeyModifiers::CONTROL) && editor.picker_box_is_a_search() => ime.escape(),
            // Nothing here to navigate: the choosing is done with letters.
            KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Delete
            | KeyCode::Tab
            | KeyCode::BackTab => {}
            KeyCode::Char(_)
                if mods.intersects(
                    KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META,
                ) => {}
            KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) => ime.input(c),
            _ => return false,
        }
        let committed = ime.take_committed();
        if !committed.is_empty() {
            editor.insert_committed(&committed);
        }
        return true;
    }
    match code {
        KeyCode::Enter if composing => ime.enter(),
        KeyCode::Backspace if composing => {
            ime.backspace();
        }
        KeyCode::Esc if composing => ime.escape(),
        // **On a picker list's filter line `C-c` is `Esc`** (`[editor]
        // picker_browse`): it puts the code away first, and only the next
        // press leaves the line. Passed through, it would leave for the list,
        // where nothing composes, with the code still in the engine.
        KeyCode::Char('c') if composing && mods.contains(KeyModifiers::CONTROL) && editor.picker_box_is_a_search() => {
            ime.escape()
        }
        KeyCode::Char(' ') if composing => ime.space(),
        // A digit only selects when a candidate is actually under it: with a
        // five-candidate page, `7` must not commit the second candidate of the
        // page the reader cannot see.
        // Warning: **…而窗口矮到一個候選都畫不出來的時候，一個數字都不許選。**
        // `page_for_window` 那一下 `.max(1)` 是硬的，於是三行高的窗口上
        // `page_has(1)` 照樣答真，而面板那一塊畫出來只有兩道框——不攔的話按 `1`
        // 上屏的是一個從沒畫出來過的字。這是 #516 的另一端。面板本來就不以框示人
        // 的時候（`display = off`/內嵌）不受這一條管，那是配置說了算。
        KeyCode::Char(c)
            if composing
                && ('1'..='9').contains(&c)
                && ime.page_has((c as u8 - b'0') as usize)
                && !(ime.panel_is_full() && !ime.panel_has_room()) =>
        {
            ime.select_in_page((c as u8 - b'1') as usize);
        }
        // …and one that names nothing is *swallowed*, which is the engine's own
        // factory rule: a digit brushed while typing a code should not push the
        // candidate list out into the manuscript.
        KeyCode::Char(c) if composing && ('1'..='9').contains(&c) => {}
        // The keys the scheme binds to a function. 靈明 puts 選二 on `;` and 選三
        // on `'`; the engine owns that table, and asking it is also what lets a
        // custom 碼表 keep a key it uses as a code.
        KeyCode::Char(c @ (';' | '\'' | '-' | '=' | '/')) if composing => {
            let was = ime.annotation().map(str::to_string);
            if !ime.press_func(c) {
                return false;
            }
            // `/` moved the annotation on: say to which, as the status line
            // says every other mode it changes.
            if ime.annotation() != was.as_deref() {
                editor.set_status(annotation_said(ime));
            }
        }
        // **方向鍵走候選欄**，`=`/`-` 翻頁照舊。兩個走候選，兩個翻頁，哪兩
        // 個由候選排在哪一軸上定——見 [`candidate_step`]。
        //
        // 它們不穿過去：穿過去會把光標挪走，碼還留在引擎裏，後面上屏的字就落到了
        // 別處。
        KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down
            if composing && !ime.is_shortcut() =>
        {
            match candidate_step(editor, ime, code) {
                Some(CandidateStep::Next) => ime.move_highlight(1),
                Some(CandidateStep::Previous) => ime.move_highlight(-1),
                Some(CandidateStep::NextPage) => ime.page_down(),
                Some(CandidateStep::PreviousPage) => ime.page_up(),
                None => {}
            }
        }
        // …and the two page keys page, whichever way the list is lying.
        KeyCode::PageDown if composing && !ime.is_shortcut() => ime.page_down(),
        KeyCode::PageUp if composing && !ime.is_shortcut() => ime.page_up(),
        // Nothing else reaches the editor mid-composition.
        KeyCode::Left
        | KeyCode::Right
        | KeyCode::Up
        | KeyCode::Down
        | KeyCode::Home
        | KeyCode::End
        | KeyCode::PageUp
        | KeyCode::PageDown
        | KeyCode::Delete
        | KeyCode::BackTab
            if composing => {}
        // `Tab` is the 字典 on the candidate the highlight is on (#215) — the
        // candidate bar has one line per candidate and spends it on 拆分 and a
        // code, and this is where the rest of what the 拆分表 knows about that
        // character is. A 詞 is asked about by its first character: a 拆分 is a
        // thing a single 字 has. Swallowed either way — a Tab typed
        // mid-composition has never been an indent.
        //
        // **One press, with the box off too**: the candidates are always shown
        // (on the command row when the box is off), so there is nothing to
        // summon and the 字典 answers on the first press whatever the setting
        // is.
        //
        // Warning: **It floats unless the sidebar is already showing info**:
        // shown first in a floating panel, and in the sidebar only if the
        // sidebar is open. `look_up` is `空格 N` — and that one *means* 「put it
        // in the sidebar」, so it would open the sidebar and move the page out
        // from under somebody in the middle of typing a word. `look_up_afloat`
        // is `空格 n`: it draws into the info slot when that slot is open and
        // floats by the caret when it is not, and it never opens or closes the
        // sidebar itself.
        KeyCode::Tab if composing => {
            // 一個候選的頭一個**字簇**，不是頭一個碼位：帶變體選擇符的
            // 候選（`🈚️`）按碼位切出來是殘的，查不着。
            if let Some(ch) = yumete_cjk::graphemes(&ime.top_candidate()).next() {
                let _ = editor.look_up_afloat(ch);
            }
        }
        // Any other printable character (letters start/continue a composition;
        // punctuation and digits are handled by the engine). A literal space
        // with no composition falls through to the editor.
        // ⌘ is the terminal's; read as a bare letter it would be typed.
        KeyCode::Char(_)
            if mods.intersects(KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META) => {}
        KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) && c != ' ' => ime.input(c),
        _ => return false,
    }
    let committed = ime.take_committed();
    if !committed.is_empty() {
        editor.insert_committed(&committed);
    }
    true
}

/// **一個方向鍵在候選欄上是什麼意思。**
///
/// 兩個鍵走候選，另兩個翻頁，而**哪兩個要看候選排在哪一軸上**——方向要和候選的
/// 位置對得上。候選欄有三種擺法，兩種排版，所以這張表有五行：
///
/// | 擺在哪 | 候選順着 | 下一個 | 上一個 | 下一頁 | 上一頁 |
/// | --- | --- | --- | --- | --- | --- |
/// | `box`，橫排 | 往下一列 | `↓` | `↑` | `→` | `←` |
/// | `box`，竪排 | 自右往左 | `←` | `→` | `↓` | `↑` |
/// | `bottom`，兩種 | 自左往右 | `→` | `←` | `↓` | `↑` |
/// | `inline`，橫排 | 自左往右 | `→` | `←` | `↓` | `↑` |
/// | `inline`，竪排 | 自上往下 | `↓` | `↑` | `←` | `→` |
///
/// 一條規矩推得出這五行：**走候選的那一軸就是候選排開的那一軸**，而翻頁走另一
/// 軸，指着「這一頁讀完往哪走」的那一頭是下一頁——橫排往下往右，竪排往下往左。
///
/// 走到這一頁的末一個再走，自己落到下一頁的頭一個上（`move_highlight` 本來就跨
/// 頁繞）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CandidateStep {
    Next,
    Previous,
    NextPage,
    PreviousPage,
}

fn candidate_step(editor: &Editor, ime: &ImeSession, code: KeyCode) -> Option<CandidateStep> {
    use KeyCode::{Down, Left, Right, Up};
    use PanelDisplay::{Bottom, Inline};
    use WritingLayout::{Horizontal, Vertical};
    // 指着「下一個候選」的那一個鍵，和指着「下一頁」的那一個。
    let (forward, ahead) = match (candidate_shape(editor, ime), editor.layout()) {
        // 橫排的框是一列，從上往下讀；翻頁走橫軸，橫排往右。
        (PanelDisplay::Box, Horizontal) => (Down, Right),
        // 竪排的框跟着頁面排版走：首選在最右
        // （`vertical_candidate_panel_runs_right_to_left`）；翻頁走竪軸，往下。
        (PanelDisplay::Box, Vertical) => (Left, Down),
        // 底行那一條是窗飾，窗飾一律自左往右——竪排也一樣。
        (Bottom, _) => (Right, Down),
        // 行中那一條在頁面上，所以跟着頁面轉：橫排是一行，竪排是一縱。
        (Inline, Horizontal) => (Right, Down),
        (Inline, Vertical) => (Down, Left),
    };
    let other = |key: KeyCode| match key {
        Down => Up,
        Up => Down,
        Left => Right,
        _ => Left,
    };
    match code {
        c if c == forward => Some(CandidateStep::Next),
        c if c == other(forward) => Some(CandidateStep::Previous),
        c if c == ahead => Some(CandidateStep::NextPage),
        c if c == other(ahead) => Some(CandidateStep::PreviousPage),
        _ => None,
    }
}

/// **把一個 [`Key`] 交給真正的那一支輸入法派發**，回「它收下了沒有」。
///
/// 給 `--shot --keys` 用的。Warning: **不許在那邊另寫一份。** `main.rs` 裏手抄一段
/// 「打字要用的那幾個鍵」的話，真正的 [`ime_handle`] 一直在長，兩邊就分岔——離屏
/// 按 `;` 出「；」而真機出「辶」（靈明的選二）、`=` 離屏出 `=` 而真機翻頁、方向鍵
/// 離屏把光標移走並把字上到別處。**這個倉審前端靠的那張照片，在輸入法這一塊照的
/// 就成了另一個程序。**
///
/// 判準和互動循環那一處逐字相同（`composes_here` / `available` / `engaged`），
/// 所以離屏與真機只有一份答案。
pub fn offline_ime_key(ime: &mut ImeSession, editor: &mut Editor, key: Key) -> bool {
    let (code, mods) = terminal_key(key);
    composes_here(editor) && ime.holding_the_keys() && ime_handle(ime, editor, code, mods)
}

/// [`map_key`] 的另一半：一個核心的 [`Key`] 寫成終端機報出來的那一對。
fn terminal_key(key: Key) -> (KeyCode, KeyModifiers) {
    let plain = KeyModifiers::NONE;
    match key {
        Key::Char(c) => (KeyCode::Char(c), plain),
        Key::Ctrl(c) => (KeyCode::Char(c), KeyModifiers::CONTROL),
        Key::Alt('\n') => (KeyCode::Enter, KeyModifiers::ALT),
        Key::Alt(c) => (KeyCode::Char(c), KeyModifiers::ALT),
        Key::Enter => (KeyCode::Enter, plain),
        Key::Backspace => (KeyCode::Backspace, plain),
        Key::Delete => (KeyCode::Delete, plain),
        Key::Esc => (KeyCode::Esc, plain),
        Key::Left => (KeyCode::Left, plain),
        Key::Right => (KeyCode::Right, plain),
        Key::Up => (KeyCode::Up, plain),
        Key::Down => (KeyCode::Down, plain),
        Key::Home => (KeyCode::Home, plain),
        Key::End => (KeyCode::End, plain),
        Key::PageUp => (KeyCode::PageUp, plain),
        Key::PageDown => (KeyCode::PageDown, plain),
        Key::Tab => (KeyCode::Tab, plain),
        Key::BackTab => (KeyCode::BackTab, plain),
        Key::ShiftLeft => (KeyCode::Left, KeyModifiers::SHIFT),
        Key::ShiftRight => (KeyCode::Right, KeyModifiers::SHIFT),
        Key::ShiftUp => (KeyCode::Up, KeyModifiers::SHIFT),
        Key::ShiftDown => (KeyCode::Down, KeyModifiers::SHIFT),
        Key::ShiftHome => (KeyCode::Home, KeyModifiers::SHIFT),
        Key::ShiftEnd => (KeyCode::End, KeyModifiers::SHIFT),
    }
}

/// Translate a terminal key event into a core [`Key`], or `None` to ignore it.
fn map_key(code: KeyCode, modifiers: KeyModifiers) -> Option<Key> {
    // ⌘ belongs to the terminal, and with the Kitty protocol on, the terminal
    // hands us the keypress anyway. Read as a bare letter, `⌘C` is `c` — which
    // in Normal mode is *change*, so asking for a copy deleted the selection.
    // Nothing modified by ⌘ is ours.
    if modifiers.intersects(KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META) {
        return None;
    }
    match code {
        // Warning: **`C-[` is Esc, and it is ours to give back** (#514). On a
        // terminal with the Kitty protocol, `DISAMBIGUATE_ESCAPE_CODES` — which
        // this editor asks for, a few hundred lines up — makes the terminal
        // report `C-[` as a chord instead of as the escape byte it has always
        // been. That flag buys `Esc` telling itself apart from the head of an
        // arrow-key sequence, and it costs this: a reader for whom `C-[` has
        // meant Esc since vi found that it meant it everywhere *except* here.
        // The flag stays and the key is handed back.
        KeyCode::Char('[') if modifiers.contains(KeyModifiers::CONTROL) => Some(Key::Esc),
        // Chords first: Helix binds `C-a`/`C-x` and `A-.`, and a bare control
        // character must never reach the buffer as a literal control code.
        KeyCode::Char(c) if modifiers.contains(KeyModifiers::CONTROL) => {
            Some(Key::Ctrl(c.to_ascii_lowercase()))
        }
        KeyCode::Char(c) if modifiers.contains(KeyModifiers::ALT) => Some(Key::Alt(c)),
        KeyCode::Char(c) => Some(Key::Char(c)),
        // `A-Enter` (helix's picker opens an entry and stays): `ESC CR` from
        // a terminal without the Kitty protocol, `CSI 13;3u` with it.
        KeyCode::Enter if modifiers.contains(KeyModifiers::ALT) => Some(Key::Alt('\n')),
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Backspace => Some(Key::Backspace),
        KeyCode::Delete => Some(Key::Delete),
        KeyCode::Esc => Some(Key::Esc),
        KeyCode::Left => Some(Key::Left),
        KeyCode::Right => Some(Key::Right),
        KeyCode::Up => Some(Key::Up),
        KeyCode::Down => Some(Key::Down),
        KeyCode::Home => Some(Key::Home),
        KeyCode::End => Some(Key::End),
        KeyCode::PageUp => Some(Key::PageUp),
        KeyCode::PageDown => Some(Key::PageDown),
        KeyCode::Tab => Some(Key::Tab),
        KeyCode::BackTab => Some(Key::BackTab),
        _ => None,
    }
}

/// How much air stands between a line number and the writing.
///
/// **Two cells, and the second one is spoken for** (#484). It is where the
/// 改動條 goes — the column that says which lines differ from the disk, or from
/// git (#298, #55) — so the space is being left now rather than taken from the
/// writing later: a page whose measure shifts by a cell the day a feature
/// lands is a page that reflows under the reader.
///
/// Until then it is air, and air is no loss: one cell beside a 漢字 is half a
/// character's margin, and the numbers crowded the text.
const GUTTER_AIR: usize = 2;

/// 語言服務器那一欄：記號一格，再一格空氣（#53/#54）。
///
/// **次序照 helix**（`GutterConfig::default`，25.07.1 的出廠值是
/// `[Diagnostics, Spacer, LineNumbers, Spacer, Diff]`）——診斷在**最左**，號碼在
/// 它右邊。
///
/// Warning: **只有代碼檔纔有這一欄。** 小説不會有語言服務器，而這兩格是從正文身上要
/// 的——中文裏兩格是一個整字。判準是這個緩衝區的語法是不是 `Code`，不是「服務
/// 器起來了沒有」：後者會讓版心隨一個子進程的生死伸縮。
const PROBLEM_GUTTER: usize = 2;

/// How lines are numbered: what `:line-numbers` chose this session, else
/// the config.
pub(crate) fn numbers(editor: &Editor, config: &Config) -> LineNumbers {
    use yumete_core::editor::LineNumbers as Mode;
    if editor.zen() {
        return LineNumbers::None;
    }
    match editor.line_numbers_chosen() {
        Some(Mode::Absolute) => LineNumbers::Absolute,
        Some(Mode::Relative) => LineNumbers::Relative,
        Some(Mode::None) => LineNumbers::None,
        None => config.editor.line_numbers,
    }
}

/// The gutter, or nothing when the frame cannot afford it **and** two cells of
/// writing.
///
/// Warning: **A 漢字 needs two cells, and one cell draws nothing at all.** At a frame
/// width of 4 a 3-cell gutter would leave 1, and ratatui cannot put a two-cell
/// glyph in one cell — so 春夏秋冬 would come out as four blank rows with the
/// manuscript untouched underneath, while Latin stays readable and hides it.
///
/// Helix 25.07.1, measured in a pty at every width from 4 to 12: it drops its
/// gutter below 8 columns and gives the writing the whole frame (at 4 it draws
/// 春夏), and from 8 it draws the gutter — where **its** text column is 1 cell
/// and 春夏秋冬天氣好 draws blank, which is this same bug one window wider.
/// So the rule here is the one it is reaching for rather than the width it
/// reaches for it at: the writing never gets fewer than two cells.
fn gutter_in(width: usize, total_lines: usize, mode: LineNumbers, code: bool) -> usize {
    let want = gutter_width(total_lines, mode, code);
    match width >= want + 2 {
        true => want,
        false => 0,
    }
}

/// The width of the line-number gutter for a given mode (digits + the air),
/// plus the diagnostics column when this buffer is code.
fn gutter_width(total_lines: usize, mode: LineNumbers, code: bool) -> usize {
    match mode {
        LineNumbers::None => 0,
        _ => {
            total_lines.max(1).to_string().len()
                + GUTTER_AIR
                + match code {
                    true => PROBLEM_GUTTER,
                    false => 0,
                }
        }
    }
}

/// 檔末那個換行符後面的那一格，若有。
///
/// `foo\n` 在 ropey 裏是兩行，而寫稿的人只寫了一行：第二格是上一行的**結束符**
/// 畫出來的，不是檔裏的一行。所以它不報行號——報了，末尾的換行符就看成「多出來
/// 一行」。helix 的答案是行還在、光標進得去，但號碼欄畫 `~`，這裏跟它一樣。
///
/// 空檔沒有這一格：它只有一行，而那一行不是誰的結束符畫出來的。
pub(crate) fn tail_row(rope: &yumete_core::Rope) -> Option<usize> {
    let last = rope.len_lines().checked_sub(1)?;
    (last > 0 && rope.line(last).len_chars() == 0).then_some(last)
}

/// The gutter text for line `i` (0-based) given the cursor line and mode.
/// `tail` marks [`tail_row`], which gets `~` in place of a number.
fn gutter_text(i: usize, cursor_line: usize, width: usize, mode: LineNumbers, tail: bool) -> String {
    if tail && mode != LineNumbers::None {
        return format!("{:>w$}{}", "~", " ".repeat(GUTTER_AIR), w = width - GUTTER_AIR);
    }
    match mode {
        LineNumbers::None => String::new(),
        LineNumbers::Absolute => {
            format!("{:>w$}{}", i + 1, " ".repeat(GUTTER_AIR), w = width - GUTTER_AIR)
        }
        LineNumbers::Relative => {
            let air = " ".repeat(GUTTER_AIR);
            let w = width - GUTTER_AIR;
            if i == cursor_line {
                // Show the absolute number on the cursor line, left-aligned.
                format!("{:<w$}{air}", i + 1)
            } else {
                format!("{:>w$}{air}", i.abs_diff(cursor_line))
            }
        }
    }
}

/// 剪口的上緣：`▔`（U+2594，八分之一上塊）。
///
/// **刪掉的行沒有自己的一行可以塗**——它是兩行之間的一道縫。所以這一種不鋪滿
/// 一格，只在缺口下面那一行的頭上畫一條細線：位置說的是「剪口在這兒」，鋪滿
/// 一格說的會是「這一行沒了」，而那一行好端端地在那裏。helix 也是把它記在下面
/// 那一行（`hunk.after.start`，純刪的 after 是個空區間），這裏跟它一樣。
///
/// Warning: **順帶一個好處：形狀也分得開。** 另外兩種是鋪滿的一格，這一種是一條邊。
/// 百個男人裏有八個分不出紅綠，而「綠/藍/朱」這一組只有靠形狀纔不必單靠顏色
/// 說話——`theme.rs` 的 `word_hue` 為同一件事寫過同一條理由。
const CUT_ABOVE: &str = "▔";

/// 剪口在檔尾：下面沒有行了，線畫在最後一行的腳下（`▁`，U+2581）。
const CUT_BELOW: &str = "▁";

/// 改動條本身的字形：`▍`（U+258D，左五八分塊）。
///
/// **畫一個字，不塗滿一格**（同 helix：更細，而且和正文中間還有一些距離）。helix
/// 畫的就是這個字（`helix-view/src/gutter.rs` 的 `diff`），用前景色——字形只佔格子的
/// 八分之五又靠左，所以右邊自己留出一條縫，離正文遠一點。塗滿底色又粗又貼着字。
///
/// Warning: 和剪口同一個毛病：整個方塊區是 East Asian Ambiguous，CJK 字體下佔兩格。
/// 量出兩格就退回塗滿底色——那一版寬窄是對的，只是粗。
const CHANGE_BAR: &str = "▍";

/// 剪口畫成哪個字符。
///
/// Warning: **U+2580–U+259F 整個方塊區都是 East Asian Ambiguous**，在 CJK 字體的終端
/// 上一個方塊佔**兩格**——而這一格只有一格寬，多出來的那一格會把整行往右推。所以
/// 量一量再畫，量出兩格就退回 ASCII：`-` 正是 git 自己給刪掉那一行的記號，`_` 是
/// 它落在腳下的樣子，兩個都是一格，任何字體都一樣。
///
/// `narrow` 由呼叫方量（`yumete_cjk::char_width`，答案是啓動時問終端問來的），
/// 分開是為了這一支能單獨測——那個寬度是個行程全局，測試裏翻它會弄紅鄰居。
fn cut_glyph(above: bool, narrow: bool) -> &'static str {
    match (above, narrow) {
        (true, true) => CUT_ABOVE,
        (false, true) => CUT_BELOW,
        (true, false) => "-",
        (false, false) => "_",
    }
}

/// 這一列的改動條要不要畫，畫哪一種。
///
/// 剪口**只畫在段首那一列**：它說的是「這一段和上一段之間剪掉了東西」，而折行
/// 折出來的每一列並不是一段的開頭。新添與改過反過來，**整段每一列都畫**——那纔
/// 成其為一「條」，也纔是「改動條」這個名字的意思。
fn diff_mark(editor: &Editor, row: &wrap::Row) -> Option<yumete_core::vcs::Change> {
    let change = editor.vcs_mark(row.line)?;
    (row.starts_line() || !change.is_cut()).then_some(change)
}

/// 改動條那一格：新添與改過是**底色**，剪口是一條邊。
///
/// `band` 是這一格本來的底（頁面，或者 `:view-numbers-fill` 的那一條）——剪口
/// 借它，因為那一條線是畫**在**紙上的，不是一塊自己的地。
fn diff_cell(change: yumete_core::vcs::Change, ink: crate::theme::Palette, band: Style) -> Span<'static> {
    use crate::theme::Accent;
    use yumete_core::vcs::Change;
    // `▍` 一格畫得下纔畫它；畫不下就退回塗滿（見 `CHANGE_BAR`）。
    let bar = |accent: Accent| -> Span<'static> {
        let colour = ink.vcs(accent);
        match yumete_cjk::char_width(CHANGE_BAR.chars().next().unwrap_or(' ')) == 1 {
            true => Span::styled(CHANGE_BAR, band.fg(colour)),
            false => Span::styled(" ", Style::default().bg(colour)),
        }
    };
    match change {
        // 綠＝新添、藍＝改過，和 `:diff` 那張單子、和 git 自己一個意思。
        Change::Added => bar(Accent::Green),
        Change::Changed => bar(Accent::Azure),
        Change::CutAbove | Change::CutBelow => {
            let narrow = yumete_cjk::char_width(CUT_ABOVE.chars().next().unwrap_or(' ')) == 1
                && yumete_cjk::char_width(CUT_BELOW.chars().next().unwrap_or(' ')) == 1;
            let glyph = cut_glyph(change == Change::CutAbove, narrow);
            Span::styled(glyph, band.fg(ink.mark()))
        }
    }
}

/// 語言服務器那一格：**朱是一塊鋪滿的顏色，另外三檔是淡底加一個字**。
///
/// 符號可以不要，只要鋪滿；別的顏色不要太突出，紅色可以突出——而淡底太淡的三檔
/// 光靠底色認不出，所以它們帶符號。
///
/// 落下來的形狀正好各司其職：
///
/// - **錯**是一塊原色的朱，**不寫字**——它要的是一眼看見，而一塊滿的顏色比任何
///   字都響。朱在這本書裏只說一句話：「這裏不對」。
/// - **警告/說明/建議**是很淡的底（1.5:1）加一個字（`!`/`i`/`·`）。底太淡，
///   光靠它認不出是哪一檔，字把這件事補上；而字又讓它們**不必**畫響——安靜正是
///   這三檔要的。
///
/// Warning: **響度分兩級，而那是不靠顏色的那條線索。** 百個男人裏有八個分不出紅綠
/// （`theme.rs` 的 `word_hue` 和剪口那一格爲同一件事寫過同一條理由）。分不出
/// 色相的人照樣分得出「一塊滿的亮顏色」和「一個字」，也就照樣看得見哪一行是錯。
/// 所以「朱最響、另外三檔都不許升上來」是**要求**，不是風格，釘了測試。
///
/// Warning: **為什麼錯那一檔不能也畫個記號。** 在 CJK 等寬字體（LXGW 文楷 Mono GB）裏
/// 量過：一格 7.5px，而 `●`/`⬤`/`■`/`▮`/`◉` **全是 15px，整整兩格**；一格寬
/// 的只有 `•` `·` `@` `#` `0` `O` `o` `Q` `*`，**沒有一個是大的實心圓**。
/// helix 四檔都寫 `●` 只換顏色（`helix-view/src/gutter.rs` 的 `diagnostic`），它在拉丁字體裏
/// 剛好一格又大又圓——**那個辦法在中文字體下不存在**。鋪滿繞開了整件事：一格就
/// 是一格，不可能溢出，也不可能被裁掉半邊。
fn problem_cell(
    severity: yumete_core::problem::Severity,
    ink: crate::theme::Palette,
    band: Style,
) -> Span<'static> {
    use crate::theme::Accent;
    use yumete_core::problem::Severity;
    // `·` 是 East Asian **Ambiguous**：終端自己說它算幾格（啓動時問來的），說兩
    // 格就退回 `.`——ASCII，任何字體下都是一格。`!` 與 `i` 本來就是 ASCII。
    let narrow = yumete_cjk::char_width('·') == 1;
    let (ground, glyph, ink_of) = match severity {
        // 朱——一塊滿的顏色，上面什麽都不寫。
        Severity::Error => (ink.mark(), " ", None),
        Severity::Warn => (ink.short_wash(Accent::Amber), "!", Some(ink.amber())),
        Severity::Note => (ink.short_wash(Accent::Azure), "i", Some(ink.azure())),
        // 最輕的那一檔不借品色：一塊最安靜的地，字和行號同色。四個品色都用掉了
        // 而它是「你也許想知道」——給它一個顏色，就等於說它和警告一樣要緊。
        Severity::Hint => (
            ink.at(yumete_config::rung::HEAD),
            match narrow {
                true => "·",
                false => ".",
            },
            Some(ink.furniture()),
        ),
    };
    // `band` 是這一格本來那張紙（或者 `:view-numbers-fill` 的那一條）——這裏整格
    // 都塗掉了，所以它只剩下不被用到。
    let _ = band;
    let style = Style::default().bg(ground);
    Span::styled(
        glyph,
        match ink_of {
            Some(colour) => style.fg(colour),
            None => style,
        },
    )
}

/// Where each part of the window goes.
///
/// **Worked out in one place**, because three parts of this program need the
/// answer: the drawing, the mouse looking for what it landed on, and the
/// event loop settling the wrap length and the page size *before* the keys
/// that use them run. Worked out separately they disagree by the hint row,
/// the tab bar and the detail panel — so the 縱 the cursor moves on is one
/// longer than the 縱 on the screen, and a click resolves to the wrong
/// character.
#[derive(Debug, Clone)]
struct Areas {
    /// **The two panel slots**, indexed by [`Side`] (#293). A slot with
    /// nothing in it is zero columns wide, which is how the page stays exactly
    /// as wide as it was before there were two.
    panels: [Rect; 2],
    /// The windows' writing, in the tree's order (`Windows::leaves`) —
    /// always one at least. Which holds the keys is [`Editor::live_pane`],
    /// an index into this, and it is a different question on purpose:
    /// splitting must not make a window change its place under its viewport.
    panes: Vec<Rect>,
    /// **Each window's scrollbar**, in the same order as `panes`: the cell
    /// column right of the writing, taken off the window's width when it is
    /// laid out ([`keeps_a_bar`]), so the wrap, the drawing, a click and the
    /// grid all count from the narrower `panes` — or on a vertical page the
    /// row along its foot, inside the pane ([`vertical::Bar`]). Zero wide in
    /// a window that keeps none. Still the window's for [`window_at`].
    bars: Vec<Rect>,
    /// **Each window's own status line**, the row under its writing, in the
    /// same order as `panes`. In a stack the upper window's line is the
    /// boundary between the two, as in helix and vim.
    lines: Vec<Rect>,
    /// The rules between windows side by side, running down through the
    /// status-line row so the two lines read as two.
    dividers: Vec<Rect>,
    tabs: Rect,
    /// **The sidebars' blocks at the two ends of the tab line**, by [`Side`],
    /// as wide as a click on them reaches ([`BLOCK`]); the outer cell of
    /// each is the one drawn ([`drawn_block`]). Zero wide when there is no
    /// tab line, the setting is off or the window has no room for a sidebar.
    blocks: [Rect; 2],
    /// **Two rows at the top of the page, or none** (#379): the column numbers
    /// and names of a table whose own head has scrolled away.
    ///
    /// A region rather than an overlay, which is the whole of why it exists at
    /// all — the page is two rows shorter and nothing else changes, the same
    /// arithmetic the tab bar and the command row already do.
    head: Rect,
    /// What the windows are laid out in: their writing and their status
    /// lines.
    text: Rect,
    /// The status line of the window with the keys.
    status: Rect,
    /// **The row the floating panels stand on**: menus, the picker and the
    /// candidate panel stop above it. The bottom row of the windows — their
    /// status lines — with a command row under it; without one, the line of
    /// the window with the keys, which is where a `:` is then typed.
    floor: u16,
    /// **The bottom row of all, or none** (#302): where `:` and `/` are typed,
    /// where a message about what just happened lands, and where the keys you
    /// can press are listed.
    ///
    /// Below the status line and not above it, which is the whole point of the
    /// order: the status line then sits against the writing and marks its
    /// bottom edge with its own ground, and this row — on the page's ground —
    /// reads as the margin it is until something is typed into it.
    command: Rect,
}

impl Areas {
    /// Window `i`'s writing with its scrollbar's column: where its caret may
    /// stand, after a row that fills the page.
    fn with_bar(&self, i: usize) -> Rect {
        let pane = self.panes.get(i).copied().unwrap_or(self.panes[0]);
        Rect { width: pane.width + self.bars.get(i).map_or(0, |&b| beside(pane, b)), ..pane }
    }
}

/// **How many columns a window's bar adds to its right**: a column bar's
/// one, a vertical page's row bar none, since it lies inside the pane.
fn beside(pane: Rect, bar: Rect) -> u16 {
    match bar.x >= pane.x + pane.width {
        true => bar.width,
        false => 0,
    }
}

/// Divide `area` up. Pure: it draws nothing and depends only on what the
/// editor and the config say.
/// **The window under the pointer**, by the rectangles the frame drew.
fn window_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<yumete_core::window::WindowId> {
    let size = size?;
    let top = seats[editor.live_pane()].top.line;
    let head_rows = 2 * u16::from(!editor.grid_has_the_pane() && editor.table_head_is_off_the_page(top));
    let areas = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), head_rows);
    let leaves = editor.windows().leaves();
    // A window's status line is the window's too: a click on it goes there.
    // …and so is its scrollbar's column.
    areas.panes.iter().enumerate().find_map(|(i, a)| {
        let bottom = areas.lines.get(i).map_or(a.y + a.height, |l| l.y + l.height);
        let right = a.x + a.width + areas.bars.get(i).map_or(0, |&b| beside(*a, b));
        let inside = mouse.column >= a.x && mouse.column < right && mouse.row >= a.y && mouse.row < bottom;
        inside.then(|| leaves.get(i).copied()).flatten()
    })
}

/// **What the left button is doing between a press and its release.**
#[derive(Default)]
struct Pointer {
    /// The last left press on the page, to pair a second one with
    /// ([`is_double_click`]).
    last_press: Option<(std::time::Instant, u16, u16)>,
    /// The thumb held, from a press on a scrollbar to the release: the
    /// window whose bar it is, and how many cells below the thumb's first
    /// the press took it, which the thumb keeps under the pointer as it is
    /// dragged. A drag that starts here moves the page, never a selection.
    bar: Option<(yumete_core::window::WindowId, usize)>,
    /// The sidebar whose inner border is held, from a press on it to the
    /// release: a drag sets the side's width step by step
    /// ([`drag_the_border`]), and a press let go where it was does nothing.
    border: Option<Side>,
    /// The window whose text the press put the caret in, from the press to
    /// the release: only a drag from there picks out a range, and only
    /// while that window still has the keys. A press anywhere else — a
    /// scrollbar, a sidebar, a tab — leaves it empty, so dragging on from
    /// there into the text selects nothing.
    text: Option<yumete_core::window::WindowId>,
}

/// **The columns a window without the keys folds its text to**: its
/// rectangle's `width` less its gutter, asked through a peek since the
/// gutter depends on its buffer. What the frame draws it at and what a
/// scroll in it steps rows by.
fn peeked_width(editor: &Editor, config: &Config, pane: &yumete_core::editor::Pane, width: u16) -> usize {
    let _look = editor.view_pane(pane);
    let gutter = gutter_in(width as usize, editor.current_buffer().line_count(), numbers(editor, config), editor.has_a_problem_lane());
    (width as usize).saturating_sub(gutter)
}

/// **How `window` was last drawn**, for the wheel to scroll it where it
/// stands: its [`peeked_width`], the span its last frame showed and its
/// rows. `None` for the live window, whose page the editor is told before
/// every key, or before a frame.
fn drawn_window(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    window: yumete_core::window::WindowId,
) -> Option<(usize, yumete_core::editor::DrawnWindow)> {
    let pane = editor.pane_of(window)?;
    let areas = drawn_areas(editor, config, size?, seats);
    let i = editor.windows().leaves().iter().position(|&w| w == window)?;
    let area = areas.panes.get(i)?;
    let width = peeked_width(editor, config, pane, area.width);
    Some((i, yumete_core::editor::DrawnWindow { width, span: seats[i].drawn_span, rows: area.height as usize }))
}

/// **Whether the mouse stops at something drawn over the page**: the open
/// picker, which stands everything behind it back and keeps the keys until
/// it closes, or a `:` or `::` menu under the pointer. A press or a drag
/// there reaches nothing at all — not the sidebar, the scrollbar or the
/// text drawn under it — and neither does the wheel, but for the picker's
/// own two panes ([`wheel_scroll`]).
fn mouse_held_off(editor: &Editor, seats: &Seats, mouse: ratatui::crossterm::event::MouseEvent) -> bool {
    if editor.picker().is_some() {
        return true;
    }
    let menu_open = editor.prompt().is_some_and(|(prompt, _)| prompt == ":" || prompt == "::");
    menu_open
        && seats.menus.iter().any(|m| {
            (m.x..m.x.saturating_add(m.width)).contains(&mouse.column) && (m.y..m.y.saturating_add(m.height)).contains(&mouse.row)
        })
}

/// **A flick of the wheel**, `notches` of it: the window under the pointer
/// scrolls ([`Editor::scroll_window`]) and the keys stay where they are,
/// wherever they are. A sidebar keeps its own place by its highlight, so
/// the wheel over one moves nothing; off every window and sidebar — the
/// tab line, the command row — the live window scrolls. Over a `:` menu
/// nothing does ([`mouse_held_off`]).
///
/// **An open picker takes the wheel for its two panes** as the last frame
/// drew them: over the preview it moves the preview by the lines the text
/// would move, over the list it moves the highlight an entry a notch and
/// stops at the list's ends. Anywhere else, and behind the picker, nothing
/// moves.
///
/// **While a code is half-typed (`composing`) the live window holds still.**
/// Its page scrolling would push the caret in at scrolloff, and the preedit
/// is drawn at the caret and committed there, so the code would land
/// somewhere the writer never put it. Scrolling the page away from the
/// caret is no better: the preedit and its candidates would go off the
/// window with it. Other windows scroll as ever: their carets are not the
/// one being written at.
fn wheel_scroll(
    editor: &mut Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &mut Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
    notches: usize,
    composing: bool,
) {
    let back = mouse.kind == MouseEventKind::ScrollUp;
    if editor.picker().is_some() {
        let over = |pane: Option<Rect>| {
            pane.is_some_and(|r| {
                (r.x..r.x.saturating_add(r.width)).contains(&mouse.column) && (r.y..r.y.saturating_add(r.height)).contains(&mouse.row)
            })
        };
        if over(seats.picker.preview) {
            editor.scroll_picker_preview(!back, editor.wheel_step() * notches);
        } else if over(seats.picker.list) {
            editor.wheel_picker_list(!back, notches);
        }
        return;
    }
    if mouse_held_off(editor, seats, mouse) {
        return;
    }
    let amount = editor.wheel_step() * notches;
    match window_at(editor, config, size, seats, mouse) {
        Some(window) if composing && window == editor.live_window() => {}
        Some(window) => {
            let drawn = drawn_window(editor, config, size, seats, window);
            let left = editor.scroll_window(window, amount, back, drawn.map(|(_, d)| d));
            // What the window is left showing stands for its last frame till
            // the next is drawn, as the live window's guess does.
            if let (Some((i, _)), Some(span)) = (drawn, left) {
                seats[i].drawn_span = Some(span);
            }
        }
        None if composing || sidebar_row_at(editor, config, size, seats, mouse).is_some() => {}
        None => editor.scroll(amount, back),
    }
}

/// **The left button, pressed, dragged and let go.**
///
/// A press on a sidebar's block, a tab, another window or the text does
/// what it says; a press on a window's scrollbar takes its thumb — on the
/// thumb where it was pressed, off it with the thumb jumped to stand
/// centred on the press — and a drag then carries the thumb, and the page
/// with it, until the release. A press on a sidebar's inner border takes
/// the border, and a drag snaps the side from step to step.
/// A drag from the text picks out a range.
fn left_button(
    editor: &mut Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &mut Seats,
    pointer: &mut Pointer,
    mouse: ratatui::crossterm::event::MouseEvent,
) {
    if !matches!(mouse.kind, MouseEventKind::Up(_)) && mouse_held_off(editor, seats, mouse) {
        pointer.bar = None;
        pointer.border = None;
        pointer.text = None;
        return;
    }
    if let Some(side) = pointer.border {
        match mouse.kind {
            MouseEventKind::Drag(_) => {
                if !drag_the_border(editor, size, side, mouse.column) {
                    pointer.border = None;
                }
                return;
            }
            MouseEventKind::Up(_) => {
                pointer.border = None;
                return;
            }
            _ => pointer.border = None,
        }
    }
    match mouse.kind {
        MouseEventKind::Up(_) => {
            pointer.bar = None;
            pointer.text = None;
        }
        MouseEventKind::Drag(_) => match pointer.bar {
            Some((window, grab)) if window == editor.live_window() => {
                if let Some(held) = held_bar(editor, config, size, seats) {
                    let y = held.cell_of(mouse).saturating_sub(grab);
                    scroll_by_the_bar(editor, seats, &held, y);
                }
            }
            Some(_) => pointer.bar = None,
            // Dragging picks out a range — the thing the terminal's own
            // selection does, given back inside the editor, where it
            // can become a yank, an edit, or the system clipboard —
            // from a press that put the caret in this window's text.
            None if pointer.text == Some(editor.live_window()) && editor.panel_focus().is_none() => {
                if let Some(at) = text_at(editor, config, size, seats, mouse) {
                    editor.drag_to(at);
                }
            }
            None => pointer.text = None,
        },
        _ => {
            pointer.bar = None;
            pointer.text = None;
            // A tab is a thing you point at; the mouse is already captured
            // for the wheel, so this costs nothing but the arithmetic.
            if let Some(side) = sidebar_border_at(editor, config, size, mouse) {
                pointer.border = Some(side);
            } else if let Some(side) = sidebar_block_at(editor, config, size, mouse) {
                editor.toggle_sidebar(side);
            } else if let Some((side, row)) = sidebar_row_at(editor, config, size, seats, mouse) {
                editor.click_sidebar(side, row);
            } else if let Some(i) = tab_at(editor, config, size, mouse) {
                editor.show_buffer_at(i);
            } else if let Some(window) = bar_at(editor, config, size, seats, mouse) {
                // **A press on a bar gives its window the keys**, as a click
                // on its text does, and takes the thumb.
                if window != editor.live_window() || editor.panel_focus().is_some() {
                    editor.focus_window(window);
                }
                if let Some(held) = held_bar(editor, config, size, seats) {
                    let (at, cells) = held.thumb;
                    let y = held.cell_of(mouse);
                    let grab = match y >= at && y < at + cells {
                        true => y - at,
                        // Off the thumb: it jumps to stand centred on the
                        // press, and is held there.
                        false => {
                            let to = y.saturating_sub(cells / 2).min(held.length().saturating_sub(cells));
                            scroll_by_the_bar(editor, seats, &held, to);
                            y.saturating_sub(to)
                        }
                    };
                    pointer.bar = Some((window, grab));
                }
            } else if let Some(window) = window_at(editor, config, size, seats, mouse)
                .filter(|&w| w != editor.live_window() || editor.panel_focus().is_some() || editor.is_page_window(w))
            {
                // **A click gives the window under it the keys**: a
                // preview takes them as it is; a text window also
                // takes the caret where it was clicked.
                editor.focus_window(window);
                if !editor.is_page_window(window) {
                    if let Some(at) = text_at(editor, config, size, seats, mouse) {
                        editor.point_at(at);
                        pointer.text = Some(editor.live_window());
                    }
                }
            } else if let Some(left) = other_diff_column_at(editor, config, size, seats, mouse) {
                // **A click in the column without the keys hands it the
                // keys**, the caret where it landed, as a click in another
                // window does. The page stays put: its top becomes the row
                // beside the one it was, before the click is read.
                let was = seats[editor.live_pane()].diff_side;
                if editor.diff_to_column(left) {
                    let width = editor.wrap_width().unwrap_or(usize::MAX / 2).max(1);
                    let seat = &mut seats[editor.live_pane()];
                    if let Some(was) = was {
                        seat.top = editor.diff_twin_top(was, seat.top, width);
                        seat.left = 0;
                    }
                    seat.diff_side = Some(match left {
                        true => yumete_core::align::Side::Old,
                        false => yumete_core::align::Side::New,
                    });
                    if let Some(at) = text_at(editor, config, size, seats, mouse) {
                        editor.point_at(at);
                    }
                    pointer.text = Some(editor.live_window());
                }
            } else if let Some(at) = text_at(editor, config, size, seats, mouse) {
                let now = std::time::Instant::now();
                let double = is_double_click(pointer.last_press, now, mouse.column, mouse.row);
                // A third press starts a new pair rather than making
                // a second double out of the second and third.
                pointer.last_press = (!double).then_some((now, mouse.column, mouse.row));
                match double {
                    true => editor.point_into(at),
                    false => editor.point_at(at),
                }
                pointer.text = Some(editor.live_window());
                // **Ctrl-click follows a link** (Feature #285) — the
                // gesture every other editor already means by it, and
                // the one modifier that survives a terminal. A bare
                // click stays a bare click: a manuscript is clicked in
                // all day, and a link that opened on one would open by
                // accident all day.
                if mouse.modifiers.contains(KeyModifiers::CONTROL) {
                    editor.follow_link_here();
                }
            }
        }
    }
}

/// **The window whose scrollbar is under the pointer**, by the rectangles
/// the frame drew; none where a window keeps no bar.
fn bar_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<yumete_core::window::WindowId> {
    let areas = drawn_areas(editor, config, size?, seats);
    let i = areas.bars.iter().position(|b| {
        b.width > 0 && mouse.column >= b.x && mouse.column < b.x + b.width && mouse.row >= b.y && mouse.row < b.y + b.height
    })?;
    editor.windows().leaves().get(i).copied()
}

/// The page's rectangles as the last frame drew them, the table head's two
/// rows included when they were on it.
fn drawn_areas(editor: &Editor, config: &Config, size: ratatui::layout::Size, seats: &Seats) -> Areas {
    let top = seats[editor.live_pane()].top.line;
    let head_rows = 2 * u16::from(!editor.grid_has_the_pane() && editor.table_head_is_off_the_page(top));
    page_areas(editor, config, Rect::new(0, 0, size.width, size.height), head_rows)
}

/// **The live window's bar as the last frame drew it**: where it is, its
/// thumb as `(first cell, cells)`, and what a dragged thumb is measured
/// against — the window and the document in rows over the spread, or in 縱
/// on a vertical page, whose bar lies along its foot.
struct Held {
    bar: Rect,
    thumb: (usize, usize),
    window: usize,
    total: usize,
    /// The 縱 length a vertical page's bar counts in; `None` for rows.
    zongs: Option<usize>,
}

impl Held {
    /// The bar's cells, along whichever way it lies.
    fn length(&self) -> usize {
        match self.zongs {
            Some(_) => self.bar.width as usize,
            None => self.bar.height as usize,
        }
    }

    /// Which cell of the bar the pointer is level with: rows down a column
    /// bar, columns leftward along a vertical page's.
    fn cell_of(&self, mouse: ratatui::crossterm::event::MouseEvent) -> usize {
        match self.zongs {
            Some(_) => vertical::along_nth(self.bar, mouse.column),
            None => (mouse.row as usize).saturating_sub(self.bar.y as usize),
        }
    }
}

/// **The live window's bar, its thumb as the last frame drew it, and the
/// rows it was measured in** — `None` while the whole file is in view, or
/// before a frame. The editor is first told the page as it is told before
/// a key, so a window that has just taken the keys scrolls at its own
/// width.
fn held_bar(
    editor: &mut Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &mut Seats,
) -> Option<Held> {
    let areas = drawn_areas(editor, config, size?, seats);
    let live = editor.live_pane();
    let bar = areas.bars.get(live).copied().filter(|b| b.width > 0 && b.height > 0)?;
    let page = areas.panes[live];
    editor.set_page_top(seats[live].top.line);
    let (a, b) = seats[live].drawn_span?;
    editor.set_page_span(a, b);
    let len = editor.current_buffer().rope().len_chars();
    if editor.layout() == WritingLayout::Vertical {
        let lines = editor.current_buffer().line_count();
        let look = vertical::Look::of(editor, config);
        let zong_len = vertical::zong_length_for(config, page.height, lines, look);
        editor.set_zong_length(zong_len);
        editor.set_page(page.height as usize, vertical::Metrics::new(config, page.height, lines, look).capacity(page.width));
        if a == 0 && b >= len {
            return None;
        }
        let window = seats[live].held.max(1);
        let folds = editor.closed_folds();
        let top = seats[live].zong;
        let top = WrapAnchor { line: top.line, index_in_line: top.index_in_line };
        let rows = seats.rows.zongs(editor, zong_len);
        let (above, total) = scrollbar::rows_above_and_total(rows, &folds, top);
        let thumb = scrollbar::window_thumb(bar.width as usize, window, above, total, b >= len)?;
        return Some(Held { bar, thumb, window, total, zongs: Some(zong_len) });
    }
    settle_the_pages(editor, config, page);
    if a == 0 && b >= len {
        return None;
    }
    let chain = match editor.diff_in_view() {
        true => 1,
        false => horizontal_pages(editor, config, page).len().max(1),
    };
    let folds = editor.closed_folds();
    let top = seats[live].top;
    let rows = seats.rows.rows(editor);
    let (thumb, total) = scrollbar::place(rows, &folds, top, bar.height as usize, chain, b >= len);
    Some(Held { bar, thumb: thumb?, window: bar.height as usize * chain, total, zongs: None })
}

/// **Scroll the live window so its thumb's first cell is `at`**: the cell
/// turned into a row, the row into a line and a row in it, and the page
/// put there as `C-e` puts it — the caret stays while it is on the page
/// and is pushed in from the edge it fell past otherwise. The foot of the
/// bar is the document's end, as `G` shows it. On a vertical page the same
/// in 縱, as the wheel turns it.
fn scroll_by_the_bar(editor: &mut Editor, seats: &mut Seats, held: &Held, at: usize) {
    let length = held.length();
    let at = at.min(length.saturating_sub(held.thumb.1));
    let folds = editor.closed_folds();
    match (scrollbar::row_at(length, held.window, held.total, at), held.zongs) {
        (None, Some(_)) => {
            editor.scroll_the_zongs_to_end();
        }
        (None, None) => editor.scroll_the_page_to_end(),
        (Some(row), Some(zong_len)) => {
            let (line, zongs_in) = scrollbar::line_at(seats.rows.zongs(editor, zong_len), &folds, row);
            editor.scroll_the_zongs_to(line, zongs_in);
        }
        (Some(row), None) => {
            let (line, rows_in) = scrollbar::line_at(seats.rows.rows(editor), &folds, row);
            editor.scroll_the_page_to(line, rows_in);
        }
    }
}

/// **When the whole screen is drawn again** (`:redraw`): when it is asked
/// for, and when the windows are laid out otherwise than in the last frame
/// drawn — a window opened, closed, moved, swapped or resized, a sidebar or a
/// preview opened or closed, the terminal resized. Typing and scrolling move
/// no window, so they never come here.
///
/// **Compared a drawn frame at a time**, so a burst of changes between two
/// frames (a drag of the terminal's corner, keys queued behind a slow frame)
/// is one redraw; the first frame only notes the layout, since starting up
/// already cleared the screen.
#[derive(Default)]
struct Repaint {
    layout: Option<u64>,
}

impl Repaint {
    /// Whether this frame draws everything again: `asked`, or `layout` is
    /// not the last frame's.
    fn due(&mut self, layout: u64, asked: bool) -> bool {
        let moved = self.layout.is_some_and(|was| was != layout);
        self.layout = Some(layout);
        asked || moved
    }
}

/// **The layout, as one number**: the terminal's size, the sidebars' and
/// the tab line's places, and each window's place with the window and the
/// preview in it — enough that a swap of two windows the same size counts.
/// Laid out without a table's head rows, which come and go with the scroll.
fn layout_of(editor: &Editor, config: &Config, size: ratatui::layout::Size) -> u64 {
    use std::hash::{Hash, Hasher};
    let areas = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), 0);
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (size.width, size.height).hash(&mut hash);
    (areas.panels, areas.tabs, areas.blocks, &areas.dividers, &areas.lines).hash(&mut hash);
    let leaves = editor.windows().leaves();
    for (i, pane) in areas.panes.iter().enumerate() {
        let window = leaves.get(i).copied();
        (pane, window, window.and_then(|w| editor.preview_in(w))).hash(&mut hash);
    }
    hash.finish()
}

/// **Draw the whole terminal again**: the screen cleared, so whatever
/// another program left on it goes, every cell written afresh by the frame
/// about to be drawn, and every preview's picture sent again
/// ([`md_window::MdPreviews::redraw`]). The clear waits for that frame and
/// goes out with it ([`backend::Dotted`]).
fn redraw_everything<B: ratatui::backend::Backend>(
    terminal: &mut ratatui::Terminal<B>,
    editor: &Editor,
    markdown: &mut crate::md_window::MdPreviews,
) -> io::Result<()> {
    terminal.clear()?;
    markdown.redraw(editor);
    Ok(())
}

fn page_areas(editor: &Editor, config: &Config, area: Rect, head_rows: u16) -> Areas {
    // **Each window ends in its own status line; the command row under them
    // all is one.** A status line answers *where am I* for the window it
    // stands under; the row below answers *what am I typing, what just
    // happened, and what can I press*, and is blank when it is none of the
    // three. Splitting them is what lets a status line stay still: a message
    // never pushes the position along the line or takes it away, and a `:`
    // never replaces the whole row.
    let command_rows = u16::from(config.editor.command_line && area.height > 4);
    let body_h = area.height.saturating_sub(command_rows);
    let command = Rect::new(area.x, area.y + body_h, area.width, command_rows);
    // A panel takes its columns off its own side; set vertically the left is
    // still the left, because the 縱 fill from the right edge and the page
    // simply ends sooner. **Its box reaches the command row**: a sidebar is
    // no window — its frame and its name say what it is — and has no line.
    // Warning: **兩側一起算**：右側若拿 `area.width - left`，它就是「左側剩下的那點的
    // 1/3」——同一檔在右邊比在左邊窄一大截（60 欄下 20 對 13）。超了是兩邊一起按
    // 比例縮。
    let [left, right] = sidebar_columns(editor, area.width);
    let panels = [
        Rect::new(area.x, area.y, left, body_h),
        Rect::new(area.x + area.width.saturating_sub(right), area.y, right, body_h),
    ];
    let body = Rect::new(
        area.x + left,
        area.y,
        area.width.saturating_sub(left + right),
        body_h,
    );
    // The tab bar takes the row off the top of what is left — when a row of
    // writing and the status line are still left under it.
    let (tabs, page) = match config.editor.tabs.showing(editor.buffer_count()) && body.height > 2 && !editor.zen() {
        true => (
            Rect::new(body.x, body.y, body.width, 1),
            Rect::new(body.x, body.y + 1, body.width, body.height - 1),
        ),
        false => (Rect::new(body.x, body.y, body.width, 0), body),
    };
    // Two cells at each end of the tab line for the sidebars, taken from
    // the tabs and not from the text: the outer one drawn, over the first
    // window's first column and the last one's scrollbar, the inner one
    // air before the first tab and after the last.
    let blocked = config.editor.sidebar_buttons && tabs.height > 0 && editor.room_for_a_panel() && tabs.width > 12;
    let (tabs, blocks) = match blocked {
        true => (
            Rect::new(tabs.x + BLOCK, tabs.y, tabs.width - 2 * BLOCK, 1),
            [
                Rect::new(tabs.x, tabs.y, BLOCK, 1),
                Rect::new(tabs.x + tabs.width - BLOCK, tabs.y, BLOCK, 1),
            ],
        ),
        false => (tabs, [Rect::new(tabs.x, tabs.y, 0, 0); 2]),
    };
    // …and the column bar takes its rows off what the tab bar left, for the
    // same reason and by the same arithmetic, leaving a row of writing and
    // the status line.
    let head_rows = head_rows.min(page.height.saturating_sub(2));
    let head = Rect::new(page.x, page.y, page.width, head_rows);
    let text = Rect::new(page.x, page.y + head_rows, page.width, page.height - head_rows);
    // 工作區 (Feature #176). **The cut runs across the direction the text
    // advances in**: 橫排 advances downward, so the panes are 上下; 縱書
    // advances leftward, so they are 左右 and the second takes the left. That
    // is what keeps the measure untouched — both panes keep the full width in
    // 橫排 and the full height in 縱書, so not one row rewraps and not one 縱
    // is shortened.
    let text_area = yumete_core::window::Area::new(text.x, text.y, text.width, text.height);
    editor.note_text_area(text_area);
    let (placed, rules) = editor.windows().place(text_area);
    let rect = |a: yumete_core::window::Area| Rect::new(a.x, a.y, a.width, a.height);
    let mut windows: Vec<Rect> = placed.iter().map(|p| rect(p.area)).collect();
    if windows.is_empty() {
        windows.push(text);
    }
    // **The last row of every window is its status line**, and what is
    // above it is the writing — less the scrollbar's column at its right.
    let leaves = editor.windows().leaves();
    // Zen draws no status line, while there is a command row to type a `:`
    // on; with none, the status line is where it is typed, and stays.
    let status_rows = u16::from(!editor.zen() || command_rows == 0);
    let (panes, lines): (Vec<Rect>, Vec<Rect>) = windows
        .iter()
        .map(|w| {
            let writing = w.height.saturating_sub(status_rows);
            (
                Rect::new(w.x, w.y, w.width, writing),
                Rect::new(w.x, w.y + writing, w.width, w.height.min(status_rows)),
            )
        })
        .unzip();
    let (panes, bars): (Vec<Rect>, Vec<Rect>) = panes
        .iter()
        .enumerate()
        .map(|(i, &pane)| match keeps_a_bar(editor, leaves.get(i).copied(), pane) {
            Some(BarLies::Down) => (
                Rect { width: pane.width - 1, ..pane },
                Rect { x: pane.x + pane.width - 1, width: 1, ..pane },
            ),
            Some(BarLies::Along) => (pane, Rect { y: pane.y + pane.height - 1, height: 1, ..pane }),
            None => (pane, Rect { x: pane.x + pane.width, width: 0, ..pane }),
        })
        .unzip();
    // The caret after a full row stands in that column, so the rows `j`
    // walks must know it is there before the keys run.
    let live = editor.live_pane();
    editor.note_cell_past_the_row(bars.get(live).zip(panes.get(live)).is_some_and(|(&b, &p)| beside(p, b) > 0));
    let dividers: Vec<Rect> = rules.iter().map(|r| rect(r.area)).collect();
    let status = lines.get(editor.live_pane()).copied().unwrap_or(lines[0]);
    let floor = match command_rows {
        0 => status.y,
        _ => command.y.saturating_sub(1).max(area.y),
    };
    Areas {
        panels,
        tabs,
        blocks,
        head,
        text,
        panes,
        bars,
        lines,
        dividers,
        status,
        floor,
        command,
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

/// The **question panel**: the editor has stopped, and this is what it asked.
///
/// Drawn last and in the middle, which is the opposite of every other panel
/// here — the which-key menu, the candidate list and the command menu all dodge
/// the caret, because they are things you read *while* you write. This one is
/// not: the editor is stopped behind it (`Editor::on_key` gives it every key),
/// and a modal question that hides in a corner is one a writer answers without
/// reading. Centre, border, name in gold — #273's panel, at the middle.
/// **替換走到哪了**，畫在剛纔問話那一扇窗的位置上。
///
/// 和 [`draw_query`] 同一個殼、同一個落點：按下 `y` 的那一下窗不該跳走，它只是
/// 從一個問句變成一條進度。所以這一支是那一支去掉選項、加上一條槽和一個檔名。
///
/// Warning: **問句站着的時候不畫**——按了 `Esc` 之後擺在那裏的是那一問，兩扇疊在
/// 同一個位置上就只剩一團亂碼。
fn draw_replacing(frame: &mut Frame, editor: &Editor, config: &Config, area: Rect) {
    if editor.query().is_some() {
        return;
    }
    let Some((done, total, name)) = editor.replace_progress() else { return };
    let ink = crate::theme::Palette::of(config);
    let head = say!("search.replacing-progress", done, total);
    let foot = say!("hint.replacing.stop");
    let inner = [&head, &name, &foot]
        .iter()
        .map(|line| yumete_cjk::str_width(line))
        .max()
        .unwrap_or(0)
        .max(30);
    // A cell of air inside each wall; the walls take `chrome::wall` cells each.
    let wall = crate::chrome::wall() as usize;
    let inner = inner + inner % wall;
    let width = (inner + 2 + 2 * wall).min(area.width as usize) as u16;
    // 三行正文（數字、槽、檔名）＋ 一行空＋ 一行鍵提示 ＋ 上下兩道牆。
    let height = 7u16;
    if width < 16 || height + 2 > area.height {
        return;
    }
    let Some(panel) = crate::chrome::place(area, (width, height), crate::chrome::Anchor::Centre)
    else {
        return;
    };
    let inside = crate::chrome::draw(frame, panel, &crate::chrome::Ring {
        foot: None,
        rounded: config.panel.rounded,
        open_sides: false,
        border: Style::default().fg(ink.rule()).bg(crate::chrome::panel_ground(ink)),
        ground: Style::default().bg(crate::chrome::panel_ground(ink)),
        title: Some((
            say!("write.oversize-title"),
            Style::default().fg(ink.gold()).bg(crate::chrome::panel_ground(ink)),
        )),
    });
    let ground = Style::default();
    let limit = inside.x + inside.width;
    let left = inside.x + 1;
    let room = (inside.width as usize).saturating_sub(2);
    let buf = frame.buffer_mut();
    put_fit(buf, left, panel.y + 1, limit, &head, ground.fg(ink.text()));
    // **槽畫成兩段同一個字符，分色**——不是 `█` 配 `░`：那兩個字在不同字體下
    // 寬窄不一樣，而這一條要和上下兩行逐格對齊。
    //
    // Counted in strokes, not cells: under `ambiguous_width = "wide"` each
    // stroke takes two, and a bar counted in cells fills at half way.
    let room = room / yumete_cjk::str_width("─").max(1);
    let filled = match total {
        0 => 0,
        _ => room * done / total,
    };
    let bar: String = "─".repeat(room);
    put_text(buf, left, panel.y + 2, limit, &bar, ground.fg(ink.rule()));
    put_text(
        buf,
        left,
        panel.y + 2,
        limit,
        &"━".repeat(filled),
        ground.fg(ink.gold()),
    );
    // A file's name is its tail, so that is the half kept.
    put_text(buf, left, panel.y + 3, limit, &elide_head(&name, limit.saturating_sub(left) as usize), ground.fg(ink.quiet()));
    put_fit(buf, left, panel.y + 5, limit, &foot, ground.fg(ink.quiet()));
}

fn draw_query(frame: &mut Frame, editor: &Editor, config: &Config, area: Rect) {
    let Some(asked) = editor.query() else { return };
    let ink = crate::theme::Palette::of(config);
    // Wide enough to read a sentence on, narrow enough to read as a panel: the
    // body is the only thing here that wraps, so it decides the width.
    let want = 56usize.min(area.width.saturating_sub(4 + 2 * crate::chrome::wall()) as usize);
    let body = wrap_to(&asked.body, want.max(16));
    let keys: Vec<String> = asked
        .choices
        .iter()
        .map(|a| format!("{}  {}", a.key, a.label))
        .collect();
    let inner = body
        .iter()
        .chain(keys.iter())
        .map(|l| yumete_cjk::str_width(l))
        .max()
        .unwrap_or(0)
        .max(yumete_cjk::str_width(&asked.title) + 2);
    // A cell of air inside each wall; the walls take `chrome::wall` cells each.
    let wall = crate::chrome::wall() as usize;
    let inner = inner + inner % wall;
    let width = (inner + 2 + 2 * wall).min(area.width as usize) as u16;
    let height = (body.len() + keys.len() + 3) as u16;
    // Nowhere to put it is not a reason to answer for the writer: the question
    // stays open and the status line still carries the command that asked it.
    if width < 12 || height + 2 > area.height {
        return;
    }
    let Some(panel) = crate::chrome::place(area, (width, height), crate::chrome::Anchor::Centre)
    else {
        return;
    };
    let inside = crate::chrome::draw(frame, panel, &crate::chrome::Ring {
        foot: None,
        rounded: config.panel.rounded,
        open_sides: false,
        border: Style::default().fg(ink.rule()).bg(crate::chrome::panel_ground(ink)),
        ground: Style::default().bg(crate::chrome::panel_ground(ink)),
        title: Some((
            asked.title.clone(),
            Style::default().fg(ink.gold()).bg(crate::chrome::panel_ground(ink)),
        )),
    });
    // Warning: **The body sets no ground of its own**: text on it is
    // transparent, whatever is beneath shows through. The ring has already
    // painted the panel; text that carried its own copy of that colour would
    // drag a patch of the *old* one behind every line whenever the panel's
    // ground moves. `Cell::set_style` patches, so a style with no `bg` keeps
    // whatever is under it.
    let ground = Style::default();
    let limit = inside.x + inside.width;
    let left = inside.x + 1;
    let buf = frame.buffer_mut();
    let mut y = panel.y + 1;
    for line in &body {
        put_text(buf, left, y, limit, line, ground.fg(ink.text()));
        y += 1;
    }
    y += 1;
    for (a, row) in asked.choices.iter().zip(&keys) {
        // The key is gold and what it does is text: the same two rungs the
        // which-key panel uses, so one glance reads the same way in both.
        put_text(buf, left, y, limit, &a.key.to_string(), ground.fg(ink.gold()));
        put_text(
            buf,
            left + 3,
            y,
            limit,
            row.split_at(3).1,
            ground.fg(ink.text()),
        );
        y += 1;
    }
}

/// Fold `text` into lines no wider than `width` terminal columns.
///
/// Breaks between 漢字 and at ASCII spaces, and never leaves a closing mark at
/// the head of a line — the same 禁則 the page itself keeps, in the one place
/// a panel has running prose in it.
fn wrap_to(text: &str, width: usize) -> Vec<String> {
    const NO_START: &str = "。，、；：！？」』）〕】》〉…·";
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut wide = 0usize;
    for ch in text.chars() {
        // **換行符就在那裏換。** 中央那扇窗的正文也裝得下一張名單（「這幾個檔沒有
        // 撤銷」底下一行一個名字），所以它不當成一個要量寬度的字推進行裏去。
        if ch == '\n' {
            lines.push(std::mem::take(&mut line));
            wide = 0;
            continue;
        }
        let w = yumete_cjk::str_width(&ch.to_string());
        if wide + w > width && !line.is_empty() && !NO_START.contains(ch) {
            // **An ASCII word is not cut** (「149」, 「27.8×」, `Ln 1204` stay
            // whole). The word so far moves down with
            // its next letter, when there is somewhere before it to break.
            if ch == ' ' {
                lines.push(std::mem::take(&mut line));
                wide = 0;
                continue;
            }
            let carry_from = match ch.is_ascii_graphic() {
                true => line
                    .char_indices()
                    .rev()
                    .take_while(|(_, c)| c.is_ascii_graphic())
                    .last()
                    .map(|(at, _)| at)
                    .filter(|&at| at > 0),
                false => None,
            };
            let carry = carry_from.map(|at| line.split_off(at)).unwrap_or_default();
            lines.push(line.trim_end().to_string());
            line = carry;
            wide = yumete_cjk::str_width(&line);
        }
        line.push(ch);
        wide += w;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The 中/英 indicator, or empty when the IME is not engaged in this mode.
///
/// It has to show in a `/` prompt as much as in Insert: the whole point of
/// composing there is that the pattern is Chinese, and without the tag there is
/// no way to tell why letters are or are not turning into 漢字.
fn language_tag(editor: &Editor, ime: &ImeSession) -> String {
    if !composes_here(editor) {
        return String::new();
    }
    standing_language_tag(ime)
}

/// The same tag, in **every** mode — what the status line stands (#337).
///
/// [`language_tag`] answers「is 漢字 being typed *here*」, so it goes quiet
/// wherever keys are commands. The status line asks the other question:「what
/// will `i` land in」. The language belongs to the process, not to the mode
/// (one `ImeSession` for the whole editor), so that answer exists in Normal
/// too — and shown there, nobody has to learn it by pressing `i`, typing a
/// word and watching it come out wrong.
///
/// It still says nothing when yume has handed the keyboard back
/// (`Engagement::Off`): then there is no 中/ABC to be in.
fn standing_language_tag(ime: &ImeSession) -> String {
    if !ime.available() || !ime.engaged() {
        return String::new();
    }
    if ime.is_chinese() {
        say!("ime.chinese-tag", ime.scheme_name())
    } else {
        "[ABC]".to_string()
    }
}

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
const MENU_COLUMNS: usize = 6;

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

/// Cut `line` to `width` cells, marking that something was cut — **the one
/// rule for text that does not fit: it ends with a `…`**, never stops dead at
/// an edge, where it would read as the whole of it.
///
/// By display width, not by `char`s — a Chinese sentence half-cut by a `char`
/// count overruns the panel it was measured for. The mark is measured too:
/// `…` is East Asian Ambiguous, one cell for most readers and two under
/// `ambiguous_width = "wide"`, so what is kept is that much less.
pub fn elide(line: &str, width: usize) -> String {
    if yumete_cjk::str_width(line) <= width {
        return line.to_string();
    }
    let room = width.saturating_sub(yumete_cjk::str_width("…"));
    let mut kept = String::new();
    let mut wide = 0;
    for g in yumete_cjk::graphemes(line) {
        let w = yumete_cjk::grapheme_width(g).max(1);
        if wide + w > room {
            break;
        }
        kept.push_str(g);
        wide += w;
    }
    kept.push('…');
    kept
}

/// Cut `line` to `width` cells **from the left**, marking that something was cut.
///
/// The mirror of [`elide`], for text whose identity is at its **end**: a path.
/// `crates/yumete-core/src/editor/find.rs` cut the usual way is
/// `crates/yumete-core…`, and in a 項目 search five different files would come
/// out as five identical rows — with the count beside each one cut off too,
/// nothing at all would tell them apart.
pub fn elide_head(line: &str, width: usize) -> String {
    if yumete_cjk::str_width(line) <= width {
        return line.to_string();
    }
    let room = width.saturating_sub(1);
    let mut kept: Vec<&str> = Vec::new();
    let mut wide = 0;
    for g in yumete_cjk::graphemes(line).collect::<Vec<_>>().into_iter().rev() {
        let w = yumete_cjk::grapheme_width(g);
        if wide + w > room {
            break;
        }
        kept.push(g);
        wide += w;
    }
    let mut out = String::from("…");
    out.extend(kept.into_iter().rev());
    out
}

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
        Row { text, note: None, dim: false }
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

/// **一段話折成幾行，按顯示寬度**（說明塊用）。
///
/// Warning: **折的是格子，不是字節**：一個漢字兩格。拉丁詞之間有空格的在空格上折，
/// 中文沒有空格——所以折不動的時候就在字與字之間斷，那正是中文本來的斷法。
fn fold_to_width(text: &str, room: usize) -> Vec<String> {
    if room == 0 {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut wide = 0usize;
    // 記住這一行最後一個空格在哪，拉丁詞纔不會被劈開。
    let mut space: Option<(usize, usize)> = None;
    for c in text.chars() {
        let w = yumete_cjk::str_width(&c.to_string());
        if wide + w > room && !line.is_empty() {
            match space {
                // 在空格上斷，空格自己丟掉。
                Some((at, _)) if at > 0 => {
                    let rest = line[at..].trim_start().to_string();
                    out.push(line[..at].trim_end().to_string());
                    wide = yumete_cjk::str_width(&rest);
                    line = rest;
                }
                _ => {
                    out.push(std::mem::take(&mut line));
                    wide = 0;
                }
            }
            space = None;
        }
        if c == ' ' {
            space = Some((line.len(), wide));
        }
        line.push(c);
        wide += w;
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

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
        let across = (room / widest.saturating_add(2).max(1))
            .clamp(1, MENU_COLUMNS);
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
        let deep = deep.min((area.height.min(bottom.saturating_sub(area.y)) as usize)
            .saturating_sub(2))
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
    let inside = crate::chrome::draw(frame, menu, &crate::chrome::Ring {
        open_sides: false,
        // 計數寫在下邊框上，省一行——標題寫在上邊框上，同一個辦法。
        foot: match footer.is_empty() {
            true => None,
            false => Some((
                footer.to_string(),
                Style::default().fg(ink.quiet()).bg(crate::chrome::panel_ground(ink)),
            )),
        },
        rounded,
        border: Style::default().fg(ink.rule()).bg(crate::chrome::panel_ground(ink)),
        ground: Style::default().bg(crate::chrome::panel_ground(ink)),
        title: Some((
            title.to_string(),
            Style::default().fg(ink.gold()).bg(crate::chrome::panel_ground(ink)),
        )),
    });

    // Warning: **The body sets no ground of its own**: text on it is
    // transparent, whatever is beneath shows through. The ring has already
    // painted the panel; text that carried its own copy of that colour would
    // drag a patch of the *old* one behind every line whenever the panel's
    // ground moves. `Cell::set_style` patches, so a style with no `bg` keeps
    // whatever is under it.
    let ground = Style::default();
    let text = ground.fg(ink.text());
    let quiet = ground.fg(ink.quiet());
    let on = Style::default().bg(ink.text()).fg(crate::chrome::panel_ground(ink));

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
            let rule = Style::default().fg(ink.rule()).bg(crate::chrome::panel_ground(ink));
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

/// What the mark under the caret says: a half-typed command, or a half-typed
/// code (Feature #211).
///
/// Two callers with one answer — the HUD row and the command row's right end
/// (the status line's, with no command row) — so the two surfaces can never
/// disagree about what is being typed.
///
/// **編碼不走這一支。** 它站在底行那一條候選的前頭；這裏和狀態行右端再各寫一份
/// 的話，就只是同一串碼畫三次。
fn hud_line(editor: &Editor) -> String {
    if editor.prompt().is_some() {
        return String::new();
    }
    match editor.mode() {
        Mode::Normal => editor.typed_so_far(),
        _ => String::new(),
    }
}

/// The **HUD**: what you have typed, beside the caret.
///
/// The command row's right end is where vim's showcmd puts this, and it is
/// twenty rows from where the eyes are. So it is drawn twice: there, and here,
/// one row under the caret — small, 金 on the band, and gone the moment the
/// command completes. What it says is [`hud_line`]'s to decide.
#[allow(clippy::too_many_arguments)]
fn draw_hud(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    page: Rect,
    caret: crate::chrome::Spot,
    panels: &[Rect],
    candidate_panel: bool,
) {
    let how = editor.hud();
    if how == Hud::Off {
        return;
    }
    let typed = hud_line(editor);
    if typed.is_empty() || page.height < 2 {
        return;
    }
    let ink = crate::theme::Palette::of(config);
    let (caret_x, caret_y) = caret.at;
    if how == Hud::Full {
        draw_hud_panel(
            frame,
            config,
            ink,
            page,
            caret,
            &typed,
            panels,
            candidate_panel,
        );
        return;
    }
    // A 藥丸, not a thread (#284): the corner still points back at the caret,
    // and a cell of ground closes the other end, so what is drawn reads as one
    // small object rather than as a line trailing off the writing. Every
    // corner is as wide as the others (two cells under
    // `ambiguous_width = "wide"`), so the width does not depend on which
    // corner the placement ends up choosing.
    let corner_w = yumete_cjk::str_width("╰") as u16;
    let width = yumete_cjk::str_width(&typed) as u16 + 2 + corner_w;
    if width >= page.width {
        return;
    }
    let right = page.x + page.width;
    // **Never over the writing.** Starting at the caret's own column would
    // paint over whatever is on the row below — 整整 covered by `╰ 30`, and
    // in 縱書 over a live 縱, with the leading `╰` swallowed by a wide
    // glyph's second cell. So it goes where nothing is drawn: the margin is
    // the only part of a page that is not somebody's writing.
    //
    // **And margin is a run of blank cells, not the column after the last
    // glyph.** The latter is the margin only on a page that fills left to
    // right. 縱書 fills right to left, so on every row that holds any writing
    // at all that column lands hard against the right edge, no candidate can
    // fit, and **the HUD would never be drawn for a vertical reader**. Runs
    // are the same answer in both directions, and they also find the gap
    // between two short 縱 that a scan for the last glyph walks straight past.
    let free_runs = |frame: &mut Frame, y: u16| -> Vec<(u16, u16)> {
        let mut free = vec![true; page.width as usize];
        {
            let buf = frame.buffer_mut();
            for i in 0..page.width {
                let Some(cell) = buf.cell((page.x + i, y)) else { continue };
                let symbol = cell.symbol();
                if symbol.trim().is_empty() {
                    continue;
                }
                // **The whole glyph, not the cell it starts in.** A wide
                // character's second cell reads back empty, and writing into it
                // is writing into the middle of a 漢字: the terminal never
                // receives it, so the mark simply vanishes.
                for k in 0..yumete_cjk::str_width(symbol).max(1) as u16 {
                    if let Some(slot) = free.get_mut((i + k) as usize) {
                        *slot = false;
                    }
                }
            }
        }
        let mut runs = Vec::new();
        let mut i = 0usize;
        while i < free.len() {
            if !free[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < free.len() && free[i] {
                i += 1;
            }
            runs.push((page.x + start as u16, page.x + i as u16));
        }
        runs
    };
    // **Anchor, then take the nearest — not the first that fits.**
    //
    // The old rule was 「the row below, else the row above」, and it went wrong
    // exactly where it mattered: a short line being typed with a long line of
    // prose under it put the HUD at the *far end of that prose*, half a screen
    // from the caret, while the empty margin one row up went unused. Whether
    // the mark landed near the eye was decided by how long somebody else's
    // sentence happened to be.
    //
    // This is the placement problem every floating UI has — an anchor (the
    // caret), a **flip** when the preferred side does not fit, a **shift**
    // along the other axis to stay inside the page — with one addition that
    // the usual libraries leave to the caller: the candidates are *scored*, and
    // the winner is the one whose drawn corner ends up closest to the anchor.
    // A row costs eight columns, four 漢字: a mark one row away and level with
    // the caret beats a mark on the caret's own row thirty columns to the
    // right.
    //
    // The caret's own row is a candidate too, and in 橫排 usually the winner:
    // while a sentence is being typed the caret is at the end of it, so the
    // margin immediately to its right is both empty and as near as anything
    // can be.
    let mut best: Option<(u16, u16, u32, String)> = None;
    for step in [0i32, 1, -1, 2, -2] {
        let y = caret_y as i32 + step;
        if y < page.y as i32 || y >= (page.y + page.height) as i32 {
            continue;
        }
        let y = y as u16;
        for (lo, hi) in free_runs(frame, y) {
            // On the caret's own row, stay off the caret and leave it one cell
            // of air on whichever side the mark lands — a mark butted against
            // the character being typed reads as part of it. The caret may be
            // sitting on a wide glyph, so its own cell is two, and the run is
            // cut into the piece before it and the piece after.
            let mut spans = Vec::new();
            if step == 0 {
                let shut = caret_x.saturating_sub(1);
                if lo < shut {
                    spans.push((lo, hi.min(shut)));
                }
                if hi > caret_x + 2 {
                    spans.push((lo.max(caret_x + 2), hi));
                }
            } else {
                spans.push((lo, hi));
            }
            for (lo, hi) in spans {
                if hi.saturating_sub(lo) < width {
                    continue;
                }
                let x = caret_x.clamp(lo, hi - width);
                // The mark points back at the caret, and which end it hangs
                // from depends on which side of the caret the margin turned out
                // to be: in 橫排 nearly always the right, in 縱書 nearly always
                // the left. A corner pointing away from the caret is worse than
                // no corner at all.
                let leftward = x + width <= caret_x;
                let near = if leftward { x + width - corner_w } else { x };
                let score = near.abs_diff(caret_x) as u32 + step.unsigned_abs() * 8;
                let corner = match (step.signum(), leftward) {
                    (1, false) => '╰',
                    (1, true) => '╯',
                    (-1, false) => '╭',
                    (-1, true) => '╮',
                    _ => '─',
                };
                let text = if leftward {
                    format!(" {typed} {corner}")
                } else {
                    format!("{corner} {typed} ")
                };
                if best.as_ref().is_none_or(|(_, _, was, _)| score < *was) {
                    best = Some((x, y, score, text));
                }
            }
        }
    }
    let Some((x, y, _, text)) = best else {
        return;
    };
    let style = Style::default()
        .bg(ink.at(yumete_config::rung::BAND))
        .fg(ink.gold());
    put_text(frame.buffer_mut(), x, y, right, &text, style);
}

/// `:view-hud full`: the same string in a **bordered panel, pinned under the
/// caret** — and over whatever is written there (#284).
///
/// The frame and the covering are one decision. A 藥丸 needs five blank cells
/// on one row and can nearly always find them; a panel needs a 3 × (寬+2)
/// rectangle *near the caret*, which a page of prose does not have — so the
/// frame forces the covering. And the converse: once the mark stands on the
/// same paper as the manuscript, nothing but the ring says which characters
/// are not the writer's.
///
/// What that costs is not 「some prose」. In Normal the HUD carries
/// [`Editor::typed_so_far`], so a panel two rows under the caret hides exactly
/// the characters `3`, `2t` and `d3l` are counting. `basic` is one word away
/// for anyone who would rather keep them.
///
/// It keeps off the other panels, which it cannot see: reading the
/// buffer back cannot tell a drawn 漢字 from a drawn ring, and this level
/// covers 漢字 on purpose. So every panel says where it went (`panels`), and
/// the candidate panel — which wants this same cell and is drawn after — wins
/// outright.
#[allow(clippy::too_many_arguments)]
fn draw_hud_panel(
    frame: &mut Frame,
    config: &Config,
    ink: crate::theme::Palette,
    page: Rect,
    caret: crate::chrome::Spot,
    typed: &str,
    panels: &[Rect],
    candidate_panel: bool,
) {
    if candidate_panel {
        return;
    }
    let (caret_x, caret_y) = caret.at;
    // The walls take `chrome::wall` cells each.
    let wall = crate::chrome::wall();
    let typed_w = yumete_cjk::str_width(typed) as u16;
    let width = typed_w + typed_w % wall + 2 * wall;
    if width > page.width || page.height < 3 {
        return;
    }
    // Pinned: the column is the caret's, shifted only as far as the page edge
    // makes it. 位置更固定 is what was asked for — a mark that moves with the
    // shape of somebody else's sentence is one the eye has to look for.
    let x = caret_x.min(page.x + page.width - width);
    // Under the caret, and above it when there is no room below. Never *on*
    // it: the character being typed is the one thing the panel must not hide.
    let below = caret_y + 1;
    let above = caret_y.saturating_sub(3);
    let fits = |y: u16| {
        y >= page.y
            && y + 3 <= page.y + page.height
            && !panels.iter().any(|p| {
                p.x < x + width && x < p.x + p.width && p.y < y + 3 && y < p.y + p.height
            })
    };
    let y = if fits(below) {
        below
    } else if caret_y >= page.y + 3 && fits(above) {
        above
    } else {
        // Every place it could stand is somebody else's panel, and a panel
        // with a hole punched in it is worse than one mark fewer.
        return;
    };
    let panel = Rect::new(x, y, width, 3);
    let inside = crate::chrome::draw(frame, panel, &crate::chrome::Ring {
        foot: None,
        rounded: config.panel.rounded,
        open_sides: false,
        // The same ring at the same rung as every other panel on the screen:
        // what separates a panel from the page is its rule and its 金墨, not a
        // lighter ground.
        border: Style::default().fg(ink.rule()).bg(crate::chrome::panel_ground(ink)),
        ground: Style::default().bg(crate::chrome::panel_ground(ink)),
        // No name: it is one line of what you just typed, and a title over it
        // would be taller than the thing it names.
        title: None,
    });
    put_text(
        frame.buffer_mut(),
        inside.x,
        inside.y,
        inside.x + inside.width,
        typed,
        Style::default().bg(ink.paper()).fg(ink.gold()),
    );
}

/// **What the editor has half-pressed**, as the key menu's clock reads it
/// (`crate::key_menu`): what has been typed so far, and this step's menu.
fn half_pressed(editor: &Editor) -> crate::key_menu::Pending {
    crate::key_menu::Pending { typed: editor.typed_so_far(), menu: editor.pending_menu().map(|(title, _)| title) }
}

/// The **which-key panel**: what the half-pressed key can be finished with.
///
/// A bordered list, titled in its own top border, in the corner the writing
/// ends at — bottom right in 橫排, bottom left in 縱書, because that is where
/// the eye already is when a line runs out. It replaces the command row for the
/// sequence it is about: two surfaces saying the same thing is the thing this
/// editor keeps taking apart.
///
/// One column while it fits, more when it does not, and taller than half the
/// page only while that saves its meanings from being cut — never over the
/// caret's line (`panel::draw`). Not scrolling: a menu you have to
/// scroll is one you cannot answer at a glance, which is the whole of what it
/// is for.
/// The panel for a half-pressed key sequence — `空格` and every other prefix.
fn draw_which_key(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    area: Rect,
    bottom: u16,
    caret: crate::chrome::Spot,
) -> Option<Rect> {
    let (title, keys) = editor.pending_menu()?;
    let vertical = editor.layout() == WritingLayout::Vertical;
    panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
        stand: panel::Stand::Corner,
        accent: None,
            pages: false,
            reading: false,
            scroll: 0,
        title,
        lede: None,
        entry: false,
        body: panel::Body::Keys(keys.into_iter().map(|(k, what)| (k.to_string(), what)).collect()),
        tag: None,
        which: None,
        typing: false,
        marked: false,
        vertical_text: false,
        code: Vec::new(),
    })
}

/// **As much of a line as the row can hold, centred on one word** — #419.
///
/// 結果名單那一行圍着命中截：從行首截的話，一行上兩處命中就出現兩條一模一樣的
/// 行，而站着的那一處常常在截斷線外面看不見。
///
/// Three pieces: what comes before the match, the match, and what comes
/// after — so the row can pick the match out however it draws. `…` is added
/// to whichever end was cut, and only to that end: the mark is what the
/// reader is looking for, so it is the last thing to go.
///
/// Warning: **The text may already carry a `…` of its own** (a hit in another file
/// was cut when the search ran). It is an ordinary character here, so a cut
/// that reaches it drops it and puts one back — the two never stack up.
fn fit_around(
    text: &str,
    mark: std::ops::Range<usize>,
    room: usize,
) -> (String, String, String) {
    // Warning: **字簇，不是 `char`**（#422）。`Warning: ` 是兩個 `char`（U+26A0 ＋
    // VS16）：逐字加是 1，而終端給 2。兩個後果——交回來的東西比 `room` 寬
    // 一格（結果行頂穿面板的右牆），以及**切點落在 `Warning: ` 和 VS16 之間**，剩下
    // `"…\u{fe0f}中間…"`：一個沒人要的 VS16，和別處一個光禿禿的 `Warning: `。
    //
    // 命中的範圍 `mark` 是按 `char` 數的（搜索那一頭就是那麽算的），所以先把它摺到
    // 它所在的字簇上——落在字簇中間的下標歸那個字簇，因為字簇是不可分的最小單位。
    let gs: Vec<&str> = yumete_cjk::graphemes(text).collect();
    let mut char_at: Vec<usize> = Vec::with_capacity(gs.len() + 1);
    let mut seen = 0usize;
    for g in &gs {
        char_at.push(seen);
        seen += g.chars().count();
    }
    char_at.push(seen);
    let fold = |c: usize| char_at.partition_point(|&x| x <= c).saturating_sub(1).min(gs.len());
    let start = fold(mark.start);
    let end = fold(mark.end).max(start);
    let width = |cs: &[&str]| cs.iter().copied().map(yumete_cjk::grapheme_width).sum::<usize>();
    if room == 0 {
        return (String::new(), String::new(), String::new());
    }
    // It all fits: leave it alone. `…` is the mark of a cut, and nothing was
    // cut — a row that shows the whole line should not claim otherwise.
    if width(&gs) <= room {
        return (
            gs[..start].concat(),
            gs[start..end].concat(),
            gs[end..].concat(),
        );
    }
    // Warning: **The ellipses are part of the budget from the first line.** Counting
    // them only while growing let a match exactly `room − 1` wide come out one
    // cell too wide with a `…` at each end, and the end of the row is where
    // the one that says 「there is more」 would be lost.
    let cut = |lo: usize, hi: usize| usize::from(lo > 0) + usize::from(hi < gs.len());
    // The match alone is wider than the row (`.*` matches a whole paragraph).
    // Its head, and a `…` to say the rest of *it* is missing.
    if width(&gs[start..end]) + cut(start, end) > room {
        let mut hit = String::new();
        let mut used = 0;
        for g in &gs[start..end] {
            let w = yumete_cjk::grapheme_width(g);
            if used + w + 1 > room {
                break;
            }
            hit.push_str(g);
            used += w;
        }
        return (String::new(), hit, "…".to_string());
    }
    // Grow one character each way per round, so the word ends up in the
    // middle of what is shown rather than at one edge of it.
    let (mut lo, mut hi) = (start, end);
    let mut used = width(&gs[lo..hi]);
    loop {
        let mut moved = false;
        if lo > 0 {
            let w = yumete_cjk::grapheme_width(gs[lo - 1]);
            if used + w + cut(lo - 1, hi) <= room {
                lo -= 1;
                used += w;
                moved = true;
            }
        }
        if hi < gs.len() {
            let w = yumete_cjk::grapheme_width(gs[hi]);
            if used + w + cut(lo, hi + 1) <= room {
                hi += 1;
                used += w;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let mut before = String::new();
    if lo > 0 {
        before.push('…');
    }
    before.push_str(&gs[lo..start].concat());
    let mut after: String = gs[end..hi].concat();
    if hi < gs.len() {
        after.push('…');
    }
    (before, gs[start..end].concat(), after)
}

/// The panel for a footnote or a `%%註釋%%` — what the cursor is standing on.
///
/// Not a **full-width four-row strip** along the bottom of the page (#294),
/// which is the wrong price twice over: a note is one short paragraph, so
/// most of those four rows by the whole width would be blank, and the four
/// rows would come off the manuscript whether the note needed them or not.
/// The panel is the size of what it holds and stands over the page rather
/// than pushing it.
fn draw_note(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    area: Rect,
    bottom: u16,
    caret: crate::chrome::Spot,
    composing: bool,
) -> Option<Rect> {
    let vertical = editor.layout() == WritingLayout::Vertical;
    // **What the language server said about this line** (#53/#54): a red
    // line has to say what its error is. The cell beside the number says how
    // loud, and nothing else; this says what.
    //
    // **First in the queue, and that is not a contest.** LSP errors matter
    // when writing code and the dictionary when writing prose; the two
    // scenes rarely meet. A 百科 name and a compiler error do not appear on
    // the same page — one is a manuscript, the other is code — so the order
    // here settles a case that barely arises, and settles it for the file
    // you are actually in.
    // **服務器提的那張單子浮在最最前**（#53 ④）。It is a list being *walked* —
    // the caret is in it, `C-n` moves inside it, `Tab` takes one — and a float
    // that covered the thing the hand is on would be the worst of the three.
    // **Not while the input method is composing**: the code being typed is
    // the start of the next character, so the list under the caret is about a
    // word that has already ended, and it would lie under the IME's
    // candidates. It comes back, worked out afresh, once the text is
    // committed, and as it was if the composition is let go.
    // **The completion panel**: words, paths, a server's list and references
    // share it (`completion.rs`), so the reference list `[[` opens stands
    // under the caret too, as the word list always has.
    if let Some(panel) = editor.completion_panel().filter(|_| !composing) {
        return crate::completion::draw(frame, config, area, bottom, caret, vertical, &panel);
    }
    // **「這是什麽」浮在最前**（#53 ③）。It was *asked for*, and the diagnostic
    // under it was not: a float that answered a question the reader did not
    // just ask, over the one they did, would be the editor arguing.
    // Warning: **只有 `空格 k` 問的那一次纔浮**：`空格 K` 的答案在邊欄裏，兩個地方
    // 同時畫着同一段話不行。
    if let Some(told) = editor.hover_afloat() {
        return panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
            stand: panel::Stand::Corner,
            accent: None,
            // 這一扇翻得動——四個鍵，同 helix 的浮窗（#426）。
            pages: true,
            reading: true,
            scroll: editor.info_scroll(),
            title: yumete_core::messages::say(Info::Docs.tag(), &[]),
            lede: None,
            entry: false,
            body: panel::Body::Prose(told.to_string()),
            // 讀不完就去邊欄——與字典那一份逐字同形：服務器說的話可以有十幾行，
            // 浮窗又不收鍵。
            tag: None,
            which: None,
            typing: false,
            vertical_text: vertical,
            // **服務器自己說了它送的是什麽**，不寫死 `true`
            // ——只會說純文本的服務器不許被 Markdown 的墨誤畫。
            marked: editor.hover_is_markdown(),
            code: editor.hover_code().to_vec(),
        });
    }
    // **簽名提示：插入態打 `(` 之後的那一則。**
    //
    // 它不會搶 instant-info diagnostics 的浮窗/邊欄：它是在 insert 模式下打
    // `(` 和 `,` 纔觸發的，而 diagnostics 是在 normal 狀態下移動光標時即時觸發的。
    //
    // 理由寫在下面那一段裏：診斷那一扇在插入模式下根本不畫（對着 nvim 的
    // `update_in_insert=false` 和 VS Code 量的）。所以兩者不會搶同一格——不是碰巧，
    // 是那一條規矩保證了。補全那張單子排在它前面：單子一收，它自己回來。
    //
    // Warning: **簽名那幾行不當 Markdown 讀。** 簽名裏 `*mut T`、`_: T` 這種寫法在
    // Markdown 眼裏是強調，一渲染就少兩個星號——而它是代碼。那幾行全在
    // `shown.code` 裏，照語法的顏色畫；正在填的那個參數換一層選區的底
    // （`Panel::accent`）。說明照它自己說的：Markdown 照 Markdown 讀，純文本照字面。
    if let Some(shown) = editor.signature_here() {
        // `[editor] signature_help_docs` off: the signature alone. An answer
        // with no signature, only words (`println!(`'s hover), is shown all
        // the same: it is the only answer, not documentation under one.
        let (text, code) = match config.editor.signature_help_docs || shown.label_rows == 0 {
            true => (shown.text.clone(), shown.code.clone()),
            false => (shown.label(), shown.code.iter().filter(|c| c.line < shown.label_rows).cloned().collect()),
        };
        if !text.is_empty() {
            return panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
                // **貼着光標畫，和補全那一扇一樣。** 它的目的在於及時的提示，故而在
                // 光標旁邊，不進側欄——它答的是「這個括號裏該填什麼」，與補全同
                // 一類；`tag: None` 就是「這一扇不進側欄」。
                stand: panel::Stand::UnderCaret,
                // **正在填第幾個參數，那一段加重。** 服務器說得出來；
                // 它說不出來（或者說的是這一頭對不上的形狀）就是 `None`——寧可不加重。
                accent: shown.accent,
                pages: false,
                reading: false,
                scroll: 0,
                // **叫「簽名」，不叫「文檔」**：它們本質不同。同一扇浮窗答兩種問題，
                // 名字是唯一說得出「剛才答的是哪一個」的地方。
                title: say!("lsp.signature"),
                lede: None,
                entry: false,
                body: panel::Body::Prose(text),
                tag: None,
                // 重載不止一個：底邊右端 `2/10`，`Alt-n`／`Alt-p` 換。
                which: (shown.of > 1).then_some((shown.nth + 1, shown.of)),
                typing: true,
                // 代碼是橫着讀的，竪排的頁上也一樣。
                vertical_text: false,
                marked: true,
                code,
            });
        }
    }
    // Warning: **插入模式下不畫**：每打幾個字母就出 warning 的浮窗，比自動補全
    // 提示都快，先收到的總是 warning。
    //
    // **正在打的那一行本來就是壞的**——報它沒有意義，而它一報就搶在補全前頭。
    // 三家的做法量過：
    //
    // | | 插入模式下的診斷 |
    // | --- | --- |
    // | Neovim | **默認不更新**（`vim.diagnostic` 的 `update_in_insert` 出廠 `false`），離開插入模式纔刷 |
    // | VSCode | 消息**從不自動彈**：只有波浪綫與邊欄格子，要看消息得懸停或按 `F8` |
    // | helix | 畫，但畫在**視口右上角**（`render_diagnostics`），不蓋在正在打的字上 |
    //
    // 貼着光標畫、插入模式也畫、每次停頓就刷——三樣去掉中間那一條最省：行號左邊
    // 那一格照舊亮着（那是「這裏有問題」，不打斷），退出插入模式，浮窗自己回來。
    let writing = editor.mode() == Mode::Insert;
    // Warning: **問 `problem_afloat`，不是 `problem_here`。** 前者多
    // 問兩句：文檔那一份正浮着嗎（不許疊在一起），以及這一則是即時
    // 那一檔冒出來的還是剛按過 `空格 i`。
    if let Some((severity, said)) = editor.problem_afloat().filter(|_| !writing) {
        use yumete_core::problem::Severity;
        return panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
            stand: panel::Stand::Corner,
            accent: None,
            pages: true,
            reading: true,
            scroll: editor.info_scroll(),
            // Warning: **標題是那一扇面板的名字，不是響度。**
            // 浮着和進邊欄是同一件東西的兩個去處，不該有兩個名字——響度改寫在
            // 每一句前頭，和邊欄裏那幾行逐字相同。
            title: yumete_core::messages::say(Info::Problems.tag(), &[]),
            lede: None,
            entry: false,
            // Warning: **An empty line between them, not a bullet.** Two complaints
            // on one line are two sentences, and a compiler's sentences are
            // long enough to wrap — a marker in front of each would be read as
            // part of the first line of each.
            body: panel::Body::Prose(
                said.iter()
                    .map(|one| {
                        let loud = match severity {
                            Severity::Error => say!("problem.error"),
                            Severity::Warn => say!("problem.warn"),
                            Severity::Note => say!("problem.note"),
                            Severity::Hint => say!("problem.hint"),
                        };
                        format!("{loud}　{one}")
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            ),
            tag: Some(say!("problem.whole-list")),
            which: None,
            typing: false,
            marked: false,
            vertical_text: vertical,
            code: Vec::new(),
        });
    }
    // **這一塊改之前寫的是什麼，浮在旁邊**（`空格 x`）。
    //
    // 記號借 diff 自己的：`-` 是 `HEAD` 說的，`+` 是現在寫的。一條一行，所以走
    // `Body::Lines` 那一種（同字典、記錄、診斷），不是百科那種軟折行的文章。
    if editor.info_afloat() == Some(Info::Change) && !writing {
        // **一份算出來的，三處畫**：行號、記號、改過的詞都由
        // `Editor::change_drafts` 給，和 `:git-diff` 的報告、邊欄那一扇逐格
        // 相同。這一頭自己走一趟 `change_marks` 的話，那一趟不配行——一塊裏
        // 三舊兩新的時候，詞級的記號會落在對不上的那一行上。
        let drafts = editor.change_drafts();
        // **帶着行號槽一起畫。** 行號右邊那一格本來就是改動條的
        // 位置（`GUTTER_AIR`），`+ -` 放進去是物歸原主——而且這樣一來「從哪裏對
        // 齊」這個問題不存在了：整條帶子從最左畫到最右，和正文逐格對得上。
        //
        // 刪掉的那幾行在**現在這份檔**裏沒有行號，所以標的是它們在 `HEAD` 裏的號
        //（`Run::was_at`）。號太長放不下就只留 `+ -`。
        let count = editor.current_buffer().line_count();
        let gutter = gutter_width(count, numbers(editor, config), editor.has_a_problem_lane());
        // 號碼那一截和正文**逐格相同**：`gutter_text` 排的是 `{:>w$}` 外加
        // `GUTTER_AIR` 兩格空氣，這裏把中間那一格空氣換成 `+ -`。
        let digits = gutter.saturating_sub(GUTTER_AIR);
        // 帶子從最左畫到最右，所以一條折得下的寬度就是這一塊的寬度；竪排那一
        // 邊是浮窗，留給它自己的框去夾。
        let room = match vertical {
            true => usize::MAX,
            false => area.width as usize,
        };
        let lines: Vec<panel::Tint> = drafts
            .iter()
            .flat_map(|row| {
                let num = match digits > 0 && row.line.to_string().len() <= digits {
                    true => format!("{:>digits$}", row.line),
                    // 號太長放不下就只留記號（機率很小）。
                    false => " ".repeat(digits),
                };
                let mark = match row.gone {
                    true => '-',
                    false => '+',
                };
                band_rows(row, format!("{num}{mark} "), room)
            })
            .collect();
        if !lines.is_empty() {
            return panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
                stand: match vertical {
                    true => panel::Stand::Corner,
                    false => panel::Stand::Band,
                },
                accent: None,
                // **底邊右端留給 `u`／`y`**：`pages` 開着的話，
                // 「還有，翻得動」那一句會把它頂掉，而那兩個鍵纔是這一扇的用處。
                // 「還有多少」由底邊左端那個 `9/120` 說，它不佔同一頭。
                pages: false,
                reading: true,
                scroll: editor.info_scroll(),
                // **帶子不掛名字**：它不是一扇飄在正文上的窗，而是
                // 「這幾行此刻換了一種畫法」——上邊框只是一道綫。竪排那一邊照舊
                // 是浮窗，名字留着。
                title: match vertical {
                    true => yumete_core::messages::say(Info::Change.tag(), &[]),
                    false => String::new(),
                },
                lede: None,
                entry: false,
                body: panel::Body::Tinted(lines),
                tag: Some(say!("hint.change.keys")),
                which: None,
                typing: false,
                marked: false,
                vertical_text: vertical,
                code: Vec::new(),
            });
        }
    }
    // **這一行的字段，浮在旁邊**（#426）。
    //
    // Warning: **記錄也要有浮窗。** 邊欄只由人開由人關，所以它跟別的四種一樣要有一個
    // 浮窗——模型是「右側欄就是固定的『浮窗』」，反過來說，每一種都得浮得起來。
    if editor.info_afloat() == Some(Info::Record) {
        if let Some(detail) = editor.detail() {
            let rows: Vec<(String, String)> = detail
                .rows
                .iter()
                // **A line break is drawn as the grid draws it.**
                // `Body::Keys` gives a value one line, so without the mark the
                // break would vanish — 「兩行的值」 beside a grid that shows
                // 「兩行␊的值」. The sidebar has the room to break it for real;
                // this shows where the break is.
                .map(|(name, value)| {
                    let value = value.clone().unwrap_or_default();
                    (name.clone(), value.replace('\n', &yumete_cjk::LINE_FEED_PICTURE.to_string()))
                })
                .collect();
            return panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
            stand: panel::Stand::Corner,
            accent: None,
            pages: false,
            reading: true,
                scroll: 0,
                // Warning: **標題要寫「數據」**：不空就顯示對應的標題——邊欄那一份
                // 和浮窗這一份同一個名字，不許浮窗只寫行號。
                title: format!(
                    "{} {}",
                    yumete_core::messages::say(Info::Record.tag(), &[]),
                    detail.title
                ),
                lede: None,
                entry: false,
                body: panel::Body::Keys(rows),
                // 讀不完就去邊欄——浮窗不收鍵，那是浮窗的通則。Warning: 數據沒有
                // 自己的那一個鍵（字典是 `空格 D`、文檔是 `空格 K`），去邊欄的
                // 通路是那一格的區號，而它跟着配置走。
                tag: None,
                which: None,
                typing: false,
                vertical_text: false,
                marked: false,
                code: Vec::new(),
            });
        }
    }
    // **`空格 d` 問的那個字，浮在旁邊。**
    //
    // Warning: **排在百科前面。** 次序是「一個字同時有 wiki 和 dict，顯示 wiki；只有
    // 用了 `空格 d` 的時候纔顯示字典」——而這一則**只在按過那個
    // 鍵之後才存在**，所以它在這裏就等於「按過鍵」。不按，它根本不在。
    if let Some((ch, answer)) = editor.dictionary_afloat() {
        let rows: Vec<(String, String)> = match answer {
            Some(found) => {
                let mut rows: Vec<(String, String)> = found.said_rows();
                // **「沒有拆法」寫在下面，隔一行**（同邊欄那一半）。
                // 一行空名字的在 `Body::Keys` 裏畫得淡——上面幾行是這個字的事實，
                // 這一句是這一次查詢的事實。
                if let Some(note) = editor.character_info_note(ch, found) {
                    rows.push((String::new(), String::new()));
                    rows.push((String::new(), note));
                }
                rows
            }
            // 問出去了，答案還没回來——前端下一趟循環纔去查。
            None => vec![(say!("ui.looking-it-up"), String::new())],
        };
        // **`y` copies the answer**, as it copies the old text under the
        // change band, so the bottom edge says so the same way. Only once the
        // answer is there: before that `y` is the text's own.
        let tag = answer.is_some().then(|| say!("hint.character-info.keys"));
        return panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
            stand: panel::Stand::Corner,
            accent: None,
            pages: false,
            reading: true,
            scroll: 0,
            title: ch.to_string(),
            lede: None,
            entry: false,
            body: panel::Body::Keys(rows),
            // 讀不完就去邊欄——浮窗不收鍵，那是浮窗的通則；`y` 是正文的鍵，
            // 浮窗開着時它複製這一份答案（同改動那條帶子）。
            tag,
            which: None,
            typing: false,
            vertical_text: false,
            marked: false,
            code: Vec::new(),
        });
    }
    // **公式：光標在 `$…$` 裏，浮出排好的公式。** 只在畫得出圖片的
    // 終端裏（Ghostty、kitty），別處什麼都不畫，下面的浮窗照舊。It is about what
    // the cursor stands on, as the note and the 百科 entry below are, and a
    // formula is never a wiki name or a footnote, so the order among those
    // settles nothing; it gives way to everything above, which was asked for.
    if let Some(drawn) = crate::maths::float(frame, editor, config, area, bottom, caret, vertical, composing) {
        return drawn;
    }
    // **A wiki name floats the same way** (#287) — when nothing the writer
    // typed answers first, and when the sidebar's 百科 page is not already
    // showing it: one place at a time.
    // **A `[yumete]` line says whether it was read** (#287): the line is
    // inside a comment, so the 批注 panel would otherwise answer first — and
    // 「this comment says `[yumete] 人物.md`」 is not the question anybody has
    // standing on one. Which file, and what became of it, is.
    if let Some(include) = editor.wiki_include_here() {
        use yumete_core::wiki::Source;
        let said = match &include.state {
            Some(Source::Read { entries, .. }) => say!("wiki.read", &include.named, entries),
            Some(Source::Missing { .. }) | None => say!("wiki.missing", &include.named),
            Some(Source::Unreadable { why, .. }) => say!("wiki.unreadable", &include.named, why),
            Some(Source::Refused { from, .. }) => {
                say!("wiki.refused", &include.named, from.display())
            }
            Some(Source::Again { .. }) => say!("wiki.again", &include.named),
            Some(Source::TooMany { .. }) => say!("wiki.too-many", &include.named),
            Some(Source::Folder { files, entries, .. }) => {
                say!("wiki.folder", include.named.trim_end_matches('/'), files.len(), entries)
            }
        };
        return panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
            stand: panel::Stand::Corner,
            accent: None,
            pages: false,
            reading: false,
            scroll: 0,
            title: say!("wiki.title"),
            lede: None,
            entry: false,
            body: panel::Body::Prose(said),
            tag: Some(say!("wiki.open-it")),
            which: None,
            typing: false,
            marked: false,
            vertical_text: false,
            code: Vec::new(),
        });
    }
    if editor.detail().is_none() {
        let view = editor.wiki_floating()?;
        // Warning: **No 「wiki.md:3」 along the bottom.** Which file an
        // entry was written in is the *writer of the wiki*'s business, and
        // `gd` goes there without being told; a reader glancing at a name
        // wants the entry, and the line would cost a row of it.
        // Warning: **這一扇也翻得動。** 散文稿子裏默認浮
        // 的就是它，而一條長詞條被切在「…」上、`C-u`/`C-d` 卻去翻正文，等於沒
        // 有出路。取多少行要**把翻過去的那幾行算進來**，不然翻到第三屏就空了。
        let scroll = editor.info_scroll();
        return panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
            stand: panel::Stand::Corner,
            accent: None,
            pages: true,
            reading: true,
            scroll,
            title: view.name.clone(),
            // 章節行「辭典 › 君山」不是詞條說的話，是它寫在哪兒——面板把它
            // 畫在名字下面，灰的，和正文隔一行。
            lede: view.lede(),
            entry: true,
            // **No more of the entry than this page could draw** — a float is
            // a third of the page, so a row (or a 縱) per line is already a
            // generous bound, and the panel cuts it to its own room from
            // there. An entry can be a chapter: building and wrapping the
            // whole of it, every frame, was 30 ms a frame at 20000 lines.
            body: panel::Body::Prose(
                view.body_prose(scroll + area.height.max(area.width) as usize),
            ),
            // 讀不完就去邊欄——五種都有這一行。
            tag: None,
            which: None,
            typing: false,
            // **詞條是 Markdown**：`.yumete/wiki.md` 是一份 Markdown 檔，
            // `## 別名` 不許原樣畫出來。
            marked: true,
            // The one body that turns with the page.
            vertical_text: vertical,
            code: Vec::new(),
        });
    }
    if !editor.detail_visible() || editor.detail_shows_a_row() {
        return None;
    }
    let detail = editor.detail()?;
    let body = detail.rows.first().and_then(|(_, v)| v.clone()).unwrap_or_default();
    if body.is_empty() {
        return None;
    }
    panel::draw(frame, config, area, bottom, caret, vertical, &panel::Panel {
        stand: panel::Stand::Corner,
        accent: None,
            pages: false,
            reading: false,
            scroll: 0,
        title: detail.title,
        lede: None,
        entry: false,
        body: panel::Body::Prose(body),
        // Where the note is written, so `gd` has somewhere named to go.
        tag: match detail.links.first() {
            Some(&(_, Some(at))) => Some(say!("detail.on-line", at + 1)),
            _ => None,
        },
        which: None,
        typing: false,
        vertical_text: false,
        // 一條腳註/批注是稿子裏的一段話，和它周圍的正文同一種標記。
        marked: true,
        code: Vec::new(),
    })
}

/// **帶子裏一條過長的改動，折成幾條。**
///
/// 軟折行開着的時候 `空格 x` 的 diff 也跟着折。一條一行、到邊就切的話，而且
/// **一聲不吭**——一個長段落只看得見開頭那半句。
///
/// 折的是正文那一截，不是整行：`533+ ` 那個前綴只在第一條上，後面幾條縮同樣
/// 寬的空格，所以字從同一欄起。折行照頁面自己那一套（`panel::wrap` → 禁則），
/// 所以帶子裏的斷點和它底下那一段稿子的斷點是同一種。
///
/// 改過的那幾段跟着切：一段跨兩條就在兩條上各畫一半。
fn band_rows(row: &yumete_core::diff::DraftRow, head: String, room: usize) -> Vec<panel::Tint> {
    let wash = Some(match row.gone {
        true => crate::theme::Accent::Mark,
        false => crate::theme::Accent::Green,
    });
    let indent = yumete_cjk::str_width(&head);
    let pieces = panel::wrap(&row.text, room.saturating_sub(indent).max(1));
    let mut out = Vec::with_capacity(pieces.len());
    let mut at = 0usize;
    for (i, piece) in pieces.iter().enumerate() {
        let lead = match i {
            0 => head.clone(),
            _ => " ".repeat(indent),
        };
        let shift = lead.len();
        let (from, to) = (at, at + piece.len());
        let marks = row
            .marks
            .iter()
            .filter(|span| span.start < to && span.end > from)
            .map(|span| {
                span.start.max(from) - from + shift..span.end.min(to) - from + shift
            })
            .collect();
        out.push(panel::Tint { text: format!("{lead}{piece}"), wash, marks });
        at = to;
    }
    out
}

/// A drawn buffer as HTML that keeps the terminal's grid, with the sheet
/// that draws it: see [`shot_html`].
fn buffer_to_html(buffer: &ratatui::buffer::Buffer) -> String {
    shot_html::standalone(buffer)
}

/// **Put the file's name in the terminal's own title bar**, as a tab running
/// `hx FILENAME` shows the file rather than a bare `ye`.
///
/// Warning: **helix does not do this** — what is seen there is the terminal naming
/// the tab after the command line it ran. Setting it ourselves is better than
/// matching that: a tab named after the command never changes, and this one
/// follows the buffer, so twelve tabs of one book are twelve chapter names.
///
/// `was` is the last title written. Nothing is sent when it has not changed:
/// an OSC on every frame is a write to the terminal sixty times a second, and
/// some multiplexers redraw their status line for each one.
///
/// Warning: **The name is a file's, so it is untrusted** — a file can be called
/// `\x1b]0;…`. It goes through [`drawable`], the same gate every row of the
/// page goes through, for the reason written there.
fn name_the_window(editor: &Editor, was: &mut String) {
    let buffer = editor.current_buffer();
    let name = buffer.display_name();
    // **The project's folder after the file**: with
    // two tabs each on a `README.md`, the folder is what tells them apart —
    // VS Code's `file - folder - app`, nvim's `file (dir) - Nvim`. Only a
    // project's folder, found by its `.git` or `.yumete`: a lone file opened
    // in the home directory does not get the home directory's name.
    let root = editor.root();
    let marked = [".yumete", ".yumete.toml", ".git", ".jj", ".svn"]
        .iter()
        .any(|m| root.join(m).exists());
    let project = marked
        .then(|| root.file_name().map(|n| n.to_string_lossy().into_owned()))
        .flatten();
    let now = window_title(&name, buffer.is_modified(), project.as_deref());
    if *was == now {
        return;
    }
    let _ = execute!(stdout(), ratatui::crossterm::terminal::SetTitle(&now));
    *was = now;
}

/// `note.md [+] — proj — yumete`: the file first, as every editor's title has
/// it, the project's folder when there is one, and the name the window is
/// found by in a list of tabs. Not the whole path: nvim's gets cut to
/// `<…/scratchpad/ttl/proj` in a narrow tab.
fn window_title(name: &str, modified: bool, project: Option<&str>) -> String {
    let mut out = drawable(name).into_owned();
    if modified {
        out.push_str(" [+]");
    }
    if let Some(project) = project {
        out.push_str(" — ");
        out.push_str(&drawable(project));
    }
    out.push_str(" — yumete");
    out
}

/// `text` with the characters a terminal would *obey* taken out.
///
/// **A manuscript is data, not instructions.** A file can contain `\x1b]0;…\x07`
/// as easily as it can contain 「他抬頭」, and every one of those bytes handed
/// to the terminal verbatim would mean a title bar rewritten by opening a
/// file, text hidden behind an SGR run, and on a terminal with a permissive
/// OSC 52 handler, a clipboard written by a page that was only ever
/// *displayed*.
///
/// Removing them costs nothing on the page, which is why this is the whole fix:
/// a control character measures zero cells ([`yumete_cjk::char_width`]), so
/// every column, caret, wrap and click map already places the row as though it
/// were not there. Newlines never reach a row, and tabs are expanded upstream.
///
/// Borrowed when the text is clean, which is every row of every real
/// manuscript.
fn drawable(text: &str) -> std::borrow::Cow<'_, str> {
    match text.contains(|c: char| c.is_control()) {
        false => std::borrow::Cow::Borrowed(text),
        true => std::borrow::Cow::Owned(text.chars().filter(|c| !c.is_control()).collect()),
    }
}

/// [`put_text`], with the line's **Markdown set in its own inks**.
///
/// One copy of a loop that the float (`panel.rs`), the 文檔 rows in the
/// sidebar, and 百科 all need, so a fix lands in all three at once.
///
/// Warning: **逐格算樣式，不是順着往下切。** `spans` 交出來的是**嵌套**的：一行
/// 標題先壓一條蓋住整行的 `Heading`，行內的構造再壓上去。順着切的話 `was` 已經
/// 走到行尾而下一段從行中開始，`chars[尾..中]` 是反向區間，Rust 當場 panic。逐格
/// 算順帶把「內層蓋外層」也畫對了——`a.patch(b)` 是 b 蓋 a，所以底色與這一行的
/// 基本墨色在前，標記的墨色蓋在上面。
pub(crate) fn put_marked_text(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    text: &str,
    base: Style,
    ink: crate::theme::Palette,
) -> u16 {
    let mut chars: Vec<char> = text.chars().collect();
    let (mut styles, shown) = read_styles(&chars, text, base, ink);
    let mut keep = shown.iter();
    chars.retain(|_| *keep.next().unwrap_or(&true));
    let mut keep = shown.iter();
    styles.retain(|_| *keep.next().unwrap_or(&true));
    put_styled(buf, x, y, limit, &chars, &styles, base)
}

/// **A line of Markdown as it is read**: the style of each character over
/// `base`, and which of the characters are drawn.
///
/// **The marks are not drawn.** This is text to read, with no cursor in it,
/// so nothing has to stay on the screen to be edited: the marks have done
/// their work once the words have their ink. A heading's hashes go too, with
/// the space after them, since its weight already says what it is.
fn read_styles(chars: &[char], text: &str, base: Style, ink: crate::theme::Palette) -> (Vec<Style>, Vec<bool>) {
    let spans = yumete_core::markdown::spans(text);
    let styles = run_styles(chars, &spans, base, ink);
    let mut shown = vec![true; chars.len()];
    let mut hide = |from: usize, to: usize| {
        for one in shown.iter_mut().take(to).skip(from) {
            *one = false;
        }
    };
    for (from, to) in yumete_core::markdown::hidden(&spans, None) {
        hide(from, to);
    }
    for span in spans.iter().filter(|s| s.kind == yumete_core::markdown::Kind::HeadingMark) {
        let space = chars.iter().skip(span.end).take_while(|c| c.is_whitespace()).count();
        hide(span.start, span.end + space);
    }
    (styles, shown)
}

/// One row of a folded line of Markdown: the words of the row without their
/// marks, and the ink Markdown gives each character, to lay over the row's
/// own ([`put_inked`]).
#[derive(Default, Clone)]
pub(crate) struct ReadRow {
    pub text: String,
    pub inks: Vec<Style>,
    /// The row holds the first character of [`read_rows`]' `accent`.
    pub accent: bool,
}

/// **A line of Markdown folded to `width` for reading.**
///
/// The line is read whole and folded after: a run of code or bold that goes
/// over a fold has its ink on both rows and its marks on neither, and a
/// heading is a heading on every row it takes. The marks take no room, so a
/// row holds as many words as fit, as on the page.
pub(crate) fn marked_rows(text: &str, width: usize, ink: crate::theme::Palette) -> Vec<ReadRow> {
    read_rows(text, width, ink, None, None)
}

/// [`marked_rows`] for a line that may be a server's code
/// ([`yumete_core::lsp::CodeLine`]): such a line is not Markdown — nothing in a
/// code block is markup — but code in its grammar's colours, the colours the
/// page gives that language, with the backticks round it not drawn.
///
/// `accent` is a part of the line, in its own characters, set on the
/// selection's ground and in bold over whatever ink it has (the signature's
/// parameter being filled, [`crate::panel::Panel::accent`]).
pub(crate) fn read_rows(
    text: &str,
    width: usize,
    ink: crate::theme::Palette,
    code: Option<&yumete_core::lsp::CodeLine>,
    accent: Option<(usize, usize)>,
) -> Vec<ReadRow> {
    let chars: Vec<char> = text.chars().collect();
    let (mut styles, shown): (Vec<Style>, Vec<bool>) = match code {
        Some(code) => {
            let styles = run_styles(&chars, &code.spans, Style::default(), ink);
            (styles, (0..chars.len()).map(|i| code.from <= i && i < code.to).collect())
        }
        None => read_styles(&chars, text, Style::default(), ink),
    };
    if let Some((from, to)) = accent {
        let over = Style::default().bg(ink.selection()).add_modifier(Modifier::BOLD);
        for style in styles.iter_mut().take(to.min(chars.len())).skip(from) {
            *style = style.patch(over);
        }
    }
    let mut hidden: Vec<(usize, usize)> = Vec::new();
    for (i, _) in shown.iter().enumerate().filter(|(_, shown)| !**shown) {
        match hidden.last_mut() {
            Some((_, to)) if *to == i => *to = i + 1,
            _ => hidden.push((i, i + 1)),
        }
    }
    yumete_core::wrap::line_rows_hiding(text, width, &hidden)
        .into_iter()
        .map(|(from, to)| {
            let drawn = (from.min(chars.len())..to.min(chars.len())).filter(|&i| shown[i]);
            ReadRow {
                text: drawn.clone().map(|i| chars[i]).collect(),
                inks: drawn.map(|i| styles[i]).collect(),
                accent: accent.is_some_and(|(at, _)| from <= at && at < to),
            }
        })
        .collect()
}

/// [`put_text`] for a row of [`marked_rows`]: `inks` over `base`, one for
/// each character of `text`.
pub(crate) fn put_inked(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    text: &str,
    inks: &[Style],
    base: Style,
) -> u16 {
    let chars: Vec<char> = text.chars().collect();
    let styles: Vec<Style> = (0..chars.len()).map(|i| base.patch(inks.get(i).copied().unwrap_or_default())).collect();
    put_styled(buf, x, y, limit, &chars, &styles, base)
}

/// **The style of each character of a line, from the line's runs**: `base`,
/// with the ink of every run the character is in laid over it, the inner
/// over the outer.
///
/// Warning: **逐格算樣式，不是順着往下切。** `spans` 是**嵌套**的：一行標題先壓一條
/// 蓋住整行的 `Heading`，行內的構造再壓上去。順着切的話上一段已經走到行尾而
/// 下一段從行中開始，那是反向區間。
fn run_styles(
    chars: &[char],
    spans: &[yumete_core::markdown::Span],
    base: Style,
    ink: crate::theme::Palette,
) -> Vec<Style> {
    let mut styles = vec![base; chars.len()];
    for span in spans {
        let (lo, hi) = (span.start.min(chars.len()), span.end.min(chars.len()));
        for (i, one) in styles.iter_mut().enumerate().take(hi).skip(lo) {
            *one = one.patch(markup_style_at(span, spans, i, chars.get(i).copied(), ink));
        }
    }
    styles
}

/// [`put_text`] for characters that each have a style: neighbours of one
/// style are drawn as one run.
fn put_styled(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    chars: &[char],
    styles: &[Style],
    base: Style,
) -> u16 {
    let mut at = x;
    let mut was = 0usize;
    while was < chars.len() {
        let one = styles[was];
        let mut end = was + 1;
        while end < chars.len() && styles[end] == one {
            end += 1;
        }
        let run: String = chars[was..end].iter().collect();
        at = put_text(buf, at, y, limit, &run, one);
        was = end;
    }
    if chars.is_empty() {
        at = put_text(buf, at, y, limit, "", base);
    }
    at
}

/// **The runs of a Markdown file's first lines, and the ink each line starts
/// from, as its page has them**: for the picker's preview.
///
/// Blocks are read from the top, as the page reads them, because a fence
/// opened above decides what a line is: a `#` inside a fence is the code's,
/// and front matter is not markup. A fence's lines get the runs of their own
/// grammar when the fence names one, and its two fence lines the ink of a
/// mark. The marks of a run are left in the line: this is the file as it is
/// written, with nothing to hide them for.
fn markdown_runs(lines: &[String], ink: crate::theme::Palette) -> Vec<(Vec<yumete_core::markdown::Span>, Style)> {
    use yumete_core::markdown::{self, Block, Kind, Span};
    let mut scanner = markdown::BlockScanner::new();
    let blocks: Vec<Block> = lines.iter().map(|line| scanner.feed(line, line.len())).collect();
    let whole = |line: &str, kind: Kind| vec![Span { start: 0, end: line.chars().count(), kind, construct: 0, depth: 0 }];
    // A fence line: which character it is made of, how many, and what follows.
    let fence = |line: &str| -> Option<(char, usize, String)> {
        let trimmed = line.trim_start();
        let mark = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let count = trimmed.chars().take_while(|&c| c == mark).count();
        (count >= 3).then(|| (mark, count, trimmed.chars().skip(count).collect()))
    };
    let mut runs: Vec<Vec<Span>> = vec![Vec::new(); lines.len()];
    let mut i = 0usize;
    while i < lines.len() {
        match blocks[i] {
            Block::Code { .. } => {
                let Some((mark, count, info)) = fence(&lines[i]) else {
                    i += 1;
                    continue;
                };
                runs[i] = whole(&lines[i], Kind::Marker);
                let mut close = i + 1;
                while close < lines.len() && matches!(blocks[close], Block::Code { .. }) {
                    let closes = fence(&lines[close]).is_some_and(|(m, n, rest)| m == mark && n >= count && rest.trim().is_empty());
                    if closes {
                        runs[close] = whole(&lines[close], Kind::Marker);
                        break;
                    }
                    close += 1;
                }
                if let Some(language) = yumete_core::code::Language::from_info(&info) {
                    let body = &lines[i + 1..close];
                    for (k, spans) in yumete_core::code::highlight(language, body).into_iter().enumerate() {
                        runs[i + 1 + k] = spans;
                    }
                }
                // Past the closing fence, or onto the line the block ended at.
                i = match runs.get(close).is_some_and(|run| !run.is_empty()) && close > i {
                    true => close + 1,
                    false => close,
                };
                continue;
            }
            Block::Comment { close: None } => runs[i] = whole(&lines[i], Kind::Comment),
            Block::Comment { close: Some(at) } => {
                let end = (at + 3).min(lines[i].chars().count());
                runs[i] = vec![Span { start: 0, end, kind: Kind::Comment, construct: 0, depth: 0 }];
            }
            Block::Math { first, last } => runs[i] = markdown::maths_block_spans(&lines[i], first, last, false),
            block if block.is_literal() => {}
            _ => runs[i] = markdown::spans(&lines[i]),
        }
        i += 1;
    }
    runs.into_iter()
        .zip(blocks)
        .map(|(spans, block)| {
            // The block's ink and weight, never its ground: the preview is
            // one pane of the picker's panel and keeps the panel's ground.
            let of_block = block_style(block, ink).unwrap_or_default();
            let base = Style { fg: of_block.fg.or(Some(ink.text())), add_modifier: of_block.add_modifier, ..Style::default() };
            (spans, base)
        })
        .collect()
}

/// [`put_text`] for a text that is read as one piece — a title, a name, a
/// sentence: what does not fit before `limit` ends with a `…` ([`elide`]).
///
/// `put_text` itself cuts at the edge, and has to: a line drawn as several
/// runs in several inks (`put_marked_text`), a scrolled row of the page, a
/// rule of box-drawing strokes are each cut by whoever knows where the piece
/// ends. This is for everything else.
pub(crate) fn put_fit(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    text: &str,
    style: Style,
) -> u16 {
    let fitted = elide(&drawable(text), limit.saturating_sub(x) as usize);
    put_text(buf, x, y, limit, &fitted, style)
}

/// Returns the first cell it did **not** write, so a caller can put something
/// after it — a note beside a row (#291) — without measuring the text twice.
pub(crate) fn put_text(
    buf: &mut ratatui::buffer::Buffer,
    x: u16,
    y: u16,
    limit: u16,
    text: &str,
    style: Style,
) -> u16 {
    let mut at = x;
    let text = drawable(text);
    for g in yumete_cjk::graphemes(&text) {
        let w = yumete_cjk::grapheme_width(g).max(1) as u16;
        if at + w > limit {
            break;
        }
        // The trailing cell first, so a wide glyph's other half is styled and
        // never left holding whatever was drawn there before.
        for n in 1..w {
            if let Some(cell) = buf.cell_mut((at + n, y)) {
                cell.set_symbol(" ").set_style(style);
            }
        }
        if let Some(cell) = buf.cell_mut((at, y)) {
            cell.set_symbol(g).set_style(style);
        }
        at += w;
    }
    at
}

/// **`/` 與 `?` 那一扇：收的是什麼，大小寫怎麼算。**
///
/// `/` 放寬了智能大小寫，必須說明。替換是正則、默認嚴格
/// （[`yumete_core::editor`] 那頭的 `compile_exactly`），搜索放寬了一格——而放寬的
///那一格不說出來，讀者就無從知道 `/the` 為什麽把 `The` 也找了出來。
///
/// Warning: **只有 `/` 和 `?`。** 篩選那一族（`s`／`S`／`&`／`_`）借的是同一扇提示行，
/// 可它們各自的前綴說的是另一件事（選出、切開、只留、去掉），那幾句不歸這裏。
fn draw_search_hint(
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
    let wide = editor.place_keys_written(yumete_core::actions::Place::Prompt, yumete_core::actions::PlaceCmd::ToggleWideSearch);
    let about: Vec<String> = [Some(say!("ui.search-is-a-regex")), Some(say!("ui.search-smart-case")), wide.map(|k| say!("ui.search-wild", k))]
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
    let x = (area.x + (yumete_cjk::str_width(&label) + yumete_cjk::str_width(&lead)) as u16).saturating_sub(2);
    // Its last row just above the status line, which stays in sight.
    crate::completion::draw_rows(
        frame,
        config,
        area,
        status.y,
        crate::chrome::Spot::cell((x, status.y)),
        false,
        &rows,
        picked,
    )
}

/// The `:` command menu — Helix's completion popup, not a wall.
fn draw_command_menu(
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
    // **A shell line's programs and files float at the caret**, drawn the way
    // code completion is. The 命令 panel keeps its place and
    // keeps only what the line will do; the float is drawn after it, over
    // it, so the panel does not move as the list grows and shrinks.
    let offering = editor.shell_offers().is_some();
    let float = |frame: &mut Frame| draw_shell_offers(frame, editor, config, area, status);
    let joined = |frame: &mut Frame, menu: Option<Rect>| match (menu, float(frame)) {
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
    let highlight = selected.filter(|_| !matches.is_empty()).map(|i| i.min(matches.len() - 1));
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
            let unmet: Vec<String> =
                editor.unmet_needs(what.needs).iter().map(|need| need.says()).collect();
            if !unmet.is_empty() {
                lines.push(say!("ui.needs-these-first", unmet.join(&say!("label.comma"))));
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
        false => editor.switch_state(typed).or_else(|| switch_held_here(typed, config, ime)),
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
    let head = line.strip_prefix(':').unwrap_or(line).split_whitespace().next()?;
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
fn draw_lookfor_menu(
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
                over_status: false,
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
            let name = format!("{}{}", hit.leading(), hit.written_with(|n| editor.keys_now(n)));
            let said = yumete_core::messages::say(hit.help(), &[]);
            let left = room.saturating_sub(yumete_cjk::str_width(&name) + NOTE_GAP);
            Row { text: name, note: Some(elide(&said, left)), dim: false }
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
    let about: Vec<String> =
        vec![yumete_core::messages::say(found[focus].help(), &[])];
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

/// Which character of the buffer a click landed on, if it landed on the page.
///
/// Worked out the same way the page was drawn — the sidebar's columns, the tab
/// bar's row, the gutter, and then the row model itself — rather than
/// remembered from the last frame, which could be a frame out of date.
/// **Does the cell the caret was painted in read back as the caret?**
///
/// The page maps a character forward to a cell, and the mouse maps a cell back
/// to a character ([`text_at`]) — two walks over one page, which have to
/// agree. When they disagree the only evidence a reader can give is a
/// photograph: the block stands a row below the character `d` would delete,
/// in a state nobody can open again, and a picture cannot say which walk is
/// wrong.
///
/// So the frame asks itself. In a build with debug assertions it is a panic,
/// which makes **every `--shot` picture and every golden frame** a test of
/// this; in a release build it is one line in the log with the keys that led
/// there, so the next sighting arrives as state instead of a screenshot.
///
/// Warning: **The caret past the last character of its line is exempt.** There
/// is no character under it to read back — `text_at` answers with the last one
/// on the row, which is the right answer to 「what did I click」 and the wrong
/// one to ask here.
///
/// One inverse walk per frame, on the page the reader is looking at.
fn the_caret_reads_back(
    editor: &Editor,
    config: &Config,
    area: Rect,
    seats: &Seats,
    at: (u16, u16),
    head_rows: Option<u16>,
) {
    let rope = editor.current_buffer().rope();
    let want = editor.cursor();
    // A line ending has no cell of its own, `\r\n` as much as `\n`, so the
    // end of a CRLF line does not flood the log every frame.
    if want >= rope.len_chars() || matches!(rope.char(want), '\n' | '\r') {
        return;
    }
    // **Nor is a closed fold's line**: its characters are all off the page
    // and the caret stands at its head whichever one it is on (`3Gzfj`).
    if editor.fold_head(rope.char_to_line(want)) {
        return;
    }
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: MouseEventKind::Moved,
        column: at.0,
        row: at.1,
        modifiers: KeyModifiers::NONE,
    };
    let size = ratatui::layout::Size::new(area.width, area.height);
    let Some(back) = text_at_under(editor, config, Some(size), seats, mouse, head_rows) else {
        return;
    };
    if back == want {
        return;
    }
    let line = |c: usize| rope.char_to_line(c.min(rope.len_chars()));
    let body = format!(
        "painted at ({}, {}) for char {want} on line {}, \
         but that cell reads back as char {back} on line {}\n\
         keys: {}",
        at.0,
        at.1,
        line(want) + 1,
        line(back) + 1,
        yumete_core::diag::recent_keys(),
    );
    debug_assert!(false, "{body}");
    yumete_core::diag::note("caret drawn off the character it is on", &body);
}

fn text_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<usize> {
    text_at_under(editor, config, size, seats, mouse, None)
}

/// **Whether a click fell in a side-by-side diff's column without the
/// keys** — `Some(true)` for the left one — by the rectangles the frame drew.
fn other_diff_column_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<bool> {
    let columns = editor.diff_columns()?;
    let size = size?;
    let top = seats[editor.live_pane()].top.line;
    let head_rows = 2 * u16::from(!editor.grid_has_the_pane() && editor.table_head_is_off_the_page(top));
    let area = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), head_rows).panes[editor.live_pane()];
    if mouse.row < area.y || mouse.row >= area.y + area.height {
        return None;
    }
    let strips = horizontal_pages(editor, config, area);
    let other = *strips.get(usize::from(columns.keys_left))?;
    (mouse.column >= other.x && mouse.column < other.x + other.width).then_some(!columns.keys_left)
}

/// [`text_at`], with the table head's rows the frame was drawn with when the
/// caller knows them: inside a draw the scroll has already moved on, and
/// working the rows out again from it answers for the next frame (the
/// read-back check would fire on the frame a head leaves the page).
fn text_at_under(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
    drawn_head_rows: Option<u16>,
) -> Option<usize> {
    text_hit(editor, config, size, seats, mouse, drawn_head_rows).map(|hit| hit.at)
}

/// **What the pointer is on, on the page.** A click means a character
/// wherever on the page it lands — in the gutter the row's first, past a
/// line's end its last — while the pointer resting asks about a word only
/// when it is on that word (`crate::hover`), so the walk says both.
struct TextHit {
    /// The character a click there means.
    at: usize,
    /// The pointer is on that character's own cells: not in the gutter, a
    /// margin or an indent, not past the row's end, not on text that is
    /// drawn and not in the file, not on a reading over the row.
    on: bool,
    /// On a 竪排 page, the cells across of the 縱 the character is in.
    zong: Option<(u16, u16)>,
}

/// The first cell the pointer reads as on the character `at`.
#[cfg(test)]
fn cell_on(editor: &Editor, config: &Config, size: ratatui::layout::Size, seats: &Seats, at: usize) -> Option<(u16, u16)> {
    (0..size.height).flat_map(|row| (0..size.width).map(move |column| (column, row))).find(|&(column, row)| {
        let mouse = ratatui::crossterm::event::MouseEvent { kind: MouseEventKind::Moved, column, row, modifiers: KeyModifiers::NONE };
        text_hit(editor, config, Some(size), seats, mouse, None).is_some_and(|hit| hit.on && hit.at == at)
    })
}

/// [`text_at_under`], and whether the pointer is on the character itself.
fn text_hit(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
    drawn_head_rows: Option<u16>,
) -> Option<TextHit> {
    let off = |at: usize| TextHit { at, on: false, zong: None };
    let size = size?;
    // The very rectangle the page was drawn into — command row, tab bar, sidebar
    // and detail panel all already taken off. Working it out again by hand
    // lands a click a row or two from where it was pointed.
    // …and the work area it landed in, which with two of them is the one
    // question a click has to answer before any of the others.
    //
    // Warning: **包括表頭那兩行**（`the_caret_reads_back` 守着）。寫死 `0` 的話，
    // `|` 表的表頭一捲出去，整頁往下兩行而點擊照舊按没有表頭算，**每一下都落在
    // 低兩行的那一行上**。這一支和 `draw` 問的是同一句話，就要拿同一個答案。
    let top = seats[editor.live_pane()].top.line;
    let head_rows = drawn_head_rows.unwrap_or_else(|| {
        2 * u16::from(!editor.grid_has_the_pane() && editor.table_head_is_off_the_page(top))
    });
    let areas =
        page_areas(editor, config, Rect::new(0, 0, size.width, size.height), head_rows);
    let live = editor.live_pane();
    let area = areas.panes[live];
    if mouse.column < area.x
        || mouse.column >= area.x + area.width
        || mouse.row < area.y
        || mouse.row >= area.y + area.height
    {
        return None;
    }
    let viewport = &seats[live];
    // **A grid is drawn by the grid.** Its columns are padded to line up while
    // the file behind them is ragged, and it scrolls sideways by whole columns
    // — so resolving a click as if the page were prose landed it somewhere
    // else on every table, off by the padding of every column to the left.
    if editor.grid_has_the_pane() {
        return table::char_at(editor, config, area, &viewport.table, mouse).map(off);
    }
    match editor.layout() {
        WritingLayout::Horizontal => {
            let buffer = editor.current_buffer();
            // **Which page of `:view-pages-horizontal` the click is in**:
            // that page is the area, and its first row is
            // where the pages before it ended.
            let strips = horizontal_pages(editor, config, area);
            // In a side-by-side diff the column with the keys is the page; a
            // click in the other column lands nowhere.
            let strips = match editor.diff_columns() {
                Some(columns) => {
                    let keyed = strips[usize::from(!columns.keys_left).min(strips.len() - 1)];
                    if mouse.column < keyed.x || mouse.column >= keyed.x + keyed.width {
                        return None;
                    }
                    vec![keyed]
                }
                None => strips,
            };
            // A click in a centred page's left margin is a click in its
            // gutter: the row's first character, as the page it stands
            // beside is the first.
            let page = strips
                .iter()
                .position(|s| mouse.column >= s.x && mouse.column < s.x + s.width)
                .or_else(|| (mouse.column < strips.first()?.x).then_some(0))?;
            let area = strips[page];
            let gutter = gutter_in(
                area.width as usize,
                editor.gutter_lines(),
                numbers(editor, config),
                editor.has_a_problem_lane(),
            );
            let width = editor.wrap_width().unwrap_or(usize::MAX / 2).max(1);
            let hide = |line: usize| editor.hidden_on_line(line);
            // The same measure the page was drawn with — the indent changes
            // where a row breaks, so a click resolved without it lands `indent`
            // cells off on every paragraph's first row.
            let fold = |line: usize| editor.line_is_folded(line);
            let drawn = |line: usize| editor.drawn_on_line(line);
            let typed = |line: usize| editor.typed_on_line(line);
            let flat = |line: usize| editor.table_row_at(line);
            // 一行的前綴寬度索引：不折行的長行上，光標的列
            // 不必每動一下就把前面那一整段逐字素走一遍。
            let widths = |rope: &yumete_core::Rope, line: usize, span: usize| {
                editor.line_widths(rope, line, span)
            };
            let pads = |line: usize| editor.diff_pads(width, line);
            let measure = wrap::Measure::new(width, &hide)
                .with_indent(editor.paragraph_indent())
                .with_folds(&fold)
                .with_drawn(&drawn)
                .with_typed_drawn(&typed)
                .with_unwrapped(&flat)
                .with_widths(&widths)
                .with_version(editor.current_buffer().id(), editor.current_buffer().revision())
                .with_edit(editor.current_buffer().edit())
                .with_open_line(editor.open_line())
                .with_caret(editor.caret_for_the_wrap())
                .with_pads(&pads, editor.diff_lead(width));
            // The same walk the page was drawn with: a row with a reading
            // over it takes two screen rows, so counting rows from the top
            // would land a click one row low for every reading above it.
            let mut top = viewport.top;
            for before in &strips[..page] {
                let rows = rows_on_screen(editor, buffer.rope(), measure, top, before.height as usize);
                let (_, last) = rows.last()?;
                let here = WrapAnchor { line: last.line, index_in_line: last.index_in_line };
                top = wrap::advance(buffer.rope(), here, measure, 1);
                if top == here {
                    return None;
                }
            }
            let left = match page {
                0 => viewport.left,
                k => viewport.page_left.get(k - 1).copied().unwrap_or(0),
            };
            let want_row = (mouse.row - area.y) as usize;
            let (y, row) = rows_on_screen(
                editor,
                buffer.rope(),
                measure,
                top,
                // One row further, or the row *below* a reading — the row the
                // reading belongs to — is never in the list, and the click was
                // dropped.
                want_row + 2,
            )
            .into_iter()
            // A click on a reading belongs to the row it reads: that is the
            // 字 the reader was pointing at.
            .find(|(y, _)| *y == want_row || *y == want_row + 1)?;
            // Which character of that row the column landed on, counting only
            // what is drawn — hidden markup takes no columns.
            let want = mouse.column.saturating_sub(area.x) as usize;
            let in_the_text = y == want_row && mouse.column >= area.x && want >= gutter;
            // …plus what is off the left edge, so a click on a long line that
            // the page has scrolled sideways to follow lands on the 字 under
            // the pointer and not on one a screenful back (Feature #221). A
            // click in the gutter means the first character on the page.
            let goal = want.saturating_sub(gutter) + left;
            let hidden = editor.hidden_on_line(row.line);
            let runs = editor.drawn_on_line(row.line);
            let line_start = buffer.rope().line_to_char(row.line);
            // A closed fold's line shows none of its characters: a click on
            // it means the fold, at its first.
            if editor.fold_head(row.line) {
                return Some(off(line_start));
            }
            // The row starts where it was drawn: a click anywhere in a
            // paragraph's opening indent means its first character.
            let mut column =
                measure.indent_of(
                    row.line,
                    &wrap::line_head(buffer.rope(), row.line),
                    row.index_in_line,
                );
            // **A click on drawn text means the character it stands before.**
            // The cells are on the page but not in the file, so they are the
            // one thing a click cannot land *in*.
            let drawn_width = |at: usize| -> usize {
                runs
                    .iter()
                    .filter(|&&(g, _)| g == at)
                    .map(|(_, text)| yumete_cjk::str_width(text))
                    .sum()
            };
            // Warning: **這一趟按 `char` 走，而寬度是字簇的**（#422）：走的是檔裏的字符
            // 位置（點到哪就回答哪一個 `char`），可「這個位置佔幾格」只有整個字簇答
            // 得出來。`cells_per_char` 把字簇的格數記在它第一個 `char` 上。一行的
            // 字符取一次——這是點擊那條路，不是每一幀。
            let text: Vec<char> = (row.start..row.end).map(|at| buffer.rope().char(at)).collect();
            let cells = yumete_cjk::cells_per_char(&text);
            for (k, at) in (row.start..row.end).enumerate() {
                let g = drawn_width(at - line_start);
                if goal < column + g {
                    return Some(off(at));
                }
                column += g;
                let unseen = hidden
                    .iter()
                    .any(|&(a, b)| at - line_start >= a && at - line_start < b);
                if unseen {
                    continue;
                }
                let w = cells[k];
                if goal < column + w {
                    return Some(TextHit { at, on: in_the_text && goal >= column, zong: None });
                }
                column += w;
            }
            Some(off(row.end.saturating_sub(1).max(row.start)))
        }
        // Vertical: the page is laid out by the vertical renderer, which knows
        // where every 縱 was put.
        WritingLayout::Vertical => vertical::hit(editor, config, area, viewport.zong, mouse)
            .map(|hit| TextHit { at: hit.at, on: hit.ink.is_some(), zong: hit.ink }),
    }
}

/// **How much of the tab line a sidebar's block answers a click on**: as
/// wide as one 字, an easy target. Only the outer cell of it is drawn
/// ([`drawn_block`]); the inner one is the tab line's air, so the first
/// tab keeps a cell of the bar's ground between it and the block.
const BLOCK: u16 = 2;

/// **The cell of a block that is drawn**: the outer one, so the left block
/// stands in the first window's first column and the right one in the last
/// window's scrollbar column, each over the edge it opens.
fn drawn_block(side: Side, hit: Rect) -> Rect {
    match side {
        Side::Left => Rect { width: hit.width.min(1), ..hit },
        Side::Right => Rect { x: hit.x + hit.width.saturating_sub(1), width: hit.width.min(1), ..hit },
    }
}

/// **What a block says a click does**, as an arrow the way the edge will
/// move: a closed side opens toward the page, an open one closes back to
/// the window's edge. ASCII, so one cell in every terminal however it draws
/// the ambiguous triangles.
fn block_arrow(side: Side, open: bool) -> &'static str {
    match (side, open) {
        (Side::Left, false) | (Side::Right, true) => ">",
        (Side::Left, true) | (Side::Right, false) => "<",
    }
}

/// **The sidebars' blocks**: a coloured cell at each end of the tab line,
/// the rule's grey when that side is closed, the panel's frame colour when
/// it is open, gold when the keys are in it, with the arrow of
/// [`block_arrow`] knocked out of it in the paper's colour. The other cell
/// a click answers on keeps the tab line's ground.
fn draw_sidebar_blocks(frame: &mut Frame, editor: &Editor, config: &Config, blocks: [Rect; 2]) {
    let ink = crate::theme::Palette::of(config);
    let air = ink.ground(yumete_config::rung::CHROME);
    let buf = frame.buffer_mut();
    for side in Side::BOTH {
        let hit = blocks[side as usize];
        if hit.width == 0 || hit.height == 0 {
            continue;
        }
        let open = editor.panel(side).is_some();
        let colour = match (open, editor.panel_focus() == Some(side)) {
            (true, true) => ink.gold(),
            (true, false) => ink.quiet(),
            (false, _) => ink.at(yumete_config::rung::RULE),
        };
        let drawn = drawn_block(side, hit);
        for x in hit.x..hit.x + hit.width {
            if let Some(cell) = buf.cell_mut((x, hit.y)) {
                match x == drawn.x {
                    true => cell.set_symbol(block_arrow(side, open)).set_style(Style::default().bg(colour).fg(ink.paper())),
                    false => cell.set_symbol(" ").set_style(air),
                };
            }
        }
    }
}

/// The sidebar whose block the mouse is on, if it is on one.
fn sidebar_block_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<Side> {
    let size = size?;
    let blocks = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), 0).blocks;
    Side::BOTH.into_iter().find(|&side| {
        let r = blocks[side as usize];
        r.width > 0 && mouse.row == r.y && mouse.column >= r.x && mouse.column < r.x + r.width
    })
}

/// Which tab a click landed on, if it landed on the bar at all.
///
/// The bar's rectangle is worked out the same way `draw` works it out — below
/// nothing, to the right of the sidebar — rather than remembered, so a click
/// cannot be answered from a layout that is a frame out of date.
fn tab_at(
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

/// [`markup_style`], with the rest of the line to hand: under a borrowed theme
/// a mark takes the colour of **what it marks**.
///
/// One Dark Pro colours `**` as bold, a backtick yellow, a link's brackets red
/// and its address purple; this editor's own themes set every mark back in one
/// grey, which is what [`markup_style`] answers alone. `ch` is the character
/// being drawn: a link's closing mark is `](address)` in one run, and only its
/// brackets are brackets.
pub(crate) fn markup_style_in(
    span: &yumete_core::markdown::Span,
    all: &[yumete_core::markdown::Span],
    ch: Option<char>,
    ink: crate::theme::Palette,
) -> Style {
    use yumete_core::markdown::Kind;
    // A heading's level is how many `#`s open it — Tokyo Night gives each
    // level its own colour. A line has one heading mark at most.
    if matches!(span.kind, Kind::Heading | Kind::HeadingMark) && ink.borrowed() {
        let level = all
            .iter()
            .find(|s| s.kind == Kind::HeadingMark)
            .map_or(1, |mark| mark.end - mark.start)
            .clamp(1, 6);
        let colour = ink.pinned(|p| p.headings[level - 1]).unwrap_or_else(|| ink.text());
        return match span.kind {
            Kind::Heading => Style::default().fg(colour).add_modifier(Modifier::BOLD),
            // Gruvbox's `#`s are punctuation grey whatever the level.
            _ => {
                let mark = ink.pinned(|p| p.heading_mark.unwrap_or(p.headings[level - 1]));
                Style::default().fg(mark.unwrap_or(colour))
            }
        };
    }
    // 墨香 gives each heading level a hue; the `#`s stay grey,
    // since their count already says the level.
    if span.kind == Kind::Heading {
        let level = all
            .iter()
            .find(|s| s.kind == Kind::HeadingMark)
            .map_or(1, |mark| mark.end - mark.start)
            .clamp(1, 6);
        if let Some(colour) = ink.prose(|p| p.headings[level - 1]) {
            return Style::default().fg(colour).add_modifier(Modifier::BOLD);
        }
    }
    // **Inline code's backticks are the code's**: Typst's highlighter draws a
    // raw span whole, delimiters and all, and Markdown's inline code follows
    // the same rule. A borrowed theme keeps its own colour for them
    // (`code_mark`, below).
    if span.kind == Kind::Marker
        && !ink.borrowed()
        && all.iter().any(|s| s.construct == span.construct && s.kind == Kind::Code)
    {
        return markup_style(Kind::Code, ink);
    }
    if span.kind != Kind::Marker || !ink.borrowed() {
        return markup_style(span.kind, ink);
    }
    let owner = all
        .iter()
        .find(|s| s.construct == span.construct && s.kind != Kind::Marker);
    let pin = |pick: fn(&yumete_config::Pinned) -> (u8, u8, u8)| {
        Style::default().fg(ink.pinned(pick).unwrap_or_else(|| ink.marker()))
    };
    match owner.map(|o| o.kind) {
        Some(Kind::Strong) => pin(|p| p.bold_mark).add_modifier(Modifier::BOLD),
        Some(Kind::Emphasis) => pin(|p| p.italic_mark).add_modifier(Modifier::ITALIC),
        Some(Kind::Code) => pin(|p| p.code_mark),
        Some(Kind::Strike) => pin(|p| p.deleted_mark),
        Some(Kind::Link | Kind::WikiLink) => match ch {
            Some('[' | ']' | '!') => pin(|p| p.link_bracket),
            Some('(' | ')') => pin(|p| p.link_paren),
            _ => pin(|p| p.link_address),
        },
        _ => markup_style(span.kind, ink),
    }
}

/// [`markup_style_in`] for the character at `at` (a char index in its line),
/// with the answer that needs the position: a character both
/// bold and italic takes the theme's colour for both, whichever run is laid
/// last. Both renderers ask this, so 橫書 and 縱書 agree.
pub(crate) fn markup_style_at(
    span: &yumete_core::markdown::Span,
    all: &[yumete_core::markdown::Span],
    at: usize,
    ch: Option<char>,
    ink: crate::theme::Palette,
) -> Style {
    use yumete_core::markdown::Kind;
    let style = markup_style_in(span, all, ch, ink);
    let other = match span.kind {
        Kind::Strong => Kind::Emphasis,
        Kind::Emphasis => Kind::Strong,
        _ => return style,
    };
    match ink.prose(|p| p.bold_italic) {
        Some(both) if all.iter().any(|r| r.kind == other && r.start <= at && at < r.end) => style.fg(both),
        _ => style,
    }
}

/// **The runs a line is coloured by, from its syntax tree**: a
/// Typst manuscript's, where the editor holds a tree for it, or `None`, and
/// the markup runs colour the line. A theme that sets no prose colours
/// leaves Typst to the markup runs: `None` there too.
pub(crate) fn tree_colours(
    editor: &Editor,
    line: usize,
    ink: crate::theme::Palette,
) -> Option<Vec<yumete_core::markdown::Span>> {
    ink.prose(|p| p.bold)?;
    editor.typst_colours(line)
}

/// **The tags in a line's comments, in the diagnostics' colours**:
/// `TODO:`, `FIXME(ann):`, a bare `NOTE`, as helix marks them
/// ([`yumete_core::code::comment_tags`]), as `(start, end, style)` in the
/// line's chars. Comments only, code's and prose's alike (`//`, `<!-- -->`,
/// `%%…%%`): a 「Note:」 in a sentence is a word. Both renderers ask this.
pub(crate) fn comment_tag_styles(
    line: impl FnOnce() -> Vec<char>,
    runs: &[yumete_core::markdown::Span],
    ink: crate::theme::Palette,
) -> Vec<(usize, usize, Style)> {
    use yumete_core::code::{Token, TagLevel};
    use yumete_core::markdown::Kind;
    let comment = |kind: Kind| matches!(kind, Kind::Comment | Kind::Token(Token::Comment));
    if !runs.iter().any(|r| comment(r.kind)) {
        return Vec::new();
    }
    let line = line();
    let mut out = Vec::new();
    for run in runs.iter().filter(|r| comment(r.kind)) {
        let (a, b) = (run.start.min(line.len()), run.end.min(line.len()));
        for tag in yumete_core::code::comment_tags(&line[a..b]) {
            let colour = match tag.level {
                TagLevel::Error => ink.mark(),
                TagLevel::Warning => ink.amber(),
                TagLevel::Info => ink.azure(),
                TagLevel::Hint => ink.furniture(),
            };
            out.push((a + tag.name.start, a + tag.name.end, Style::default().fg(colour).add_modifier(Modifier::BOLD)));
            if let Some(user) = tag.user {
                out.push((a + user.start, a + user.end, markup_style(Kind::Token(Token::Constant), ink)));
            }
        }
    }
    out
}

/// **The colours the input wrote**, over a cell drawn in `under`
/// (`ye --pager`, [`yumete_core::ink`]), with `page` the page's own ink and
/// paper. The sixteen basic colours are the terminal's own palette entries,
/// so the reader's terminal theme decides them; what the input leaves unset
/// stays the cell's, or the page's.
///
/// Reverse swaps the two here, on the cell, so the layers drawn over it
/// later (a search hit, the selection, the caret) are not turned inside out
/// with it. A side neither the cell nor the page names is the terminal's own
/// (`[theme] ground = "terminal"`), which only the terminal knows: there the
/// terminal is asked to reverse the cell itself.
pub(crate) fn input_ink_style(ink: &yumete_core::ink::Ink, under: Style, page: Style) -> Style {
    use yumete_core::ink::Shade;
    let colour = |shade: Shade| match shade {
        Shade::Rgb(r, g, b) => Color::Rgb(r, g, b),
        Shade::Palette(n) => match n {
            0 => Color::Black,
            1 => Color::Red,
            2 => Color::Green,
            3 => Color::Yellow,
            4 => Color::Blue,
            5 => Color::Magenta,
            6 => Color::Cyan,
            7 => Color::Gray,
            8 => Color::DarkGray,
            9 => Color::LightRed,
            10 => Color::LightGreen,
            11 => Color::LightYellow,
            12 => Color::LightBlue,
            13 => Color::LightMagenta,
            14 => Color::LightCyan,
            15 => Color::White,
            n => Color::Indexed(n),
        },
    };
    let named = |c: Option<Color>| c.filter(|c| *c != Color::Reset);
    let mut fg = ink.fg.map(colour).or(named(under.fg)).or(named(page.fg));
    let mut bg = ink.bg.map(colour).or(named(under.bg)).or(named(page.bg));
    let mut style = under;
    match (ink.reverse, fg.is_some() && bg.is_some()) {
        (true, true) => std::mem::swap(&mut fg, &mut bg),
        (true, false) => style = style.add_modifier(Modifier::REVERSED),
        (false, _) => {}
    }
    style.fg = fg.or(under.fg);
    style.bg = bg.or(under.bg);
    for (on, bit) in [
        (ink.bold, Modifier::BOLD),
        (ink.dim, Modifier::DIM),
        (ink.italic, Modifier::ITALIC),
        (ink.underline, Modifier::UNDERLINED),
    ] {
        if on {
            style = style.add_modifier(bit);
        }
    }
    style
}

/// **Where a list item's marker is** in its line — `-`, `*`, `+`, `3.` or `3)` —
/// as a char range, for a borrowed theme to colour it.
pub(crate) fn list_mark(line: &str) -> Option<std::ops::Range<usize>> {
    let indent = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
    let rest: Vec<char> = line.chars().skip(indent).collect();
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    let len = match (rest.first(), digits) {
        (Some('-' | '*' | '+'), 0) => 1,
        (_, 1..=9) if matches!(rest.get(digits), Some('.' | ')')) => digits + 1,
        _ => return None,
    };
    matches!(rest.get(len), Some(' ' | '\t') | None).then_some(indent..indent + len)
}

/// How a Markdown run is set.
///
/// The markup itself is *shown* and set back; what it marks is set forward.
/// Nothing is hidden, because the file is the manuscript — the page says what
/// is in it, and says which part of that is scaffolding.
pub(crate) fn markup_style(kind: yumete_core::markdown::Kind, ink: crate::theme::Palette) -> Style {
    use yumete_core::markdown::Kind;
    // **A borrowed theme's Markdown is its own**: One Dark Pro's
    // `markup.*` colours, value for value. The weight stays this editor's — a
    // terminal cannot make a heading bigger, so it is still bold.
    if ink.borrowed() {
        let pin = |pick: fn(&yumete_config::Pinned) -> (u8, u8, u8)| {
            Style::default().fg(ink.pinned(pick).unwrap_or_else(|| ink.text()))
        };
        match kind {
            Kind::Heading => return pin(|p| p.headings[0]).add_modifier(Modifier::BOLD),
            Kind::HeadingMark => return pin(|p| p.heading_mark.unwrap_or(p.headings[0])),
            Kind::Strong => return pin(|p| p.bold).add_modifier(Modifier::BOLD),
            Kind::Emphasis => return pin(|p| p.italic).add_modifier(Modifier::ITALIC),
            Kind::Code => return pin(|p| p.code),
            Kind::Link | Kind::WikiLink => {
                let style = pin(|p| p.link_text).add_modifier(Modifier::UNDERLINED);
                return match ink.pinned_says(|p| p.link_italic) {
                    true => style.add_modifier(Modifier::ITALIC),
                    false => style,
                };
            }
            Kind::Strike => return pin(|p| p.deleted).add_modifier(Modifier::CROSSED_OUT),
            _ => {}
        }
    }
    // **Weight for prose, 品色 for what is not prose** (#449).
    //
    // Bold, italic and a heading *are* writing, marked by weight — and in 墨香
    // by hues as well ([`yumete_config::Prose`]), since weight alone makes a
    // page duller than Catppuccin. But 行内代碼, a quotation and a link are
    // **not writing**, and marking them by being one rung dimmer says 「less
    // important」 about the most exact thing on the line. It is also the first
    // mark to go as the page darkens: dimming the ink from 13.7:1 to 10:1
    // takes 行内代碼 from 7.3:1 to 5.5:1 against the paper, because every rung
    // is a fraction of the ink.
    //
    // So the three of them take 官服品色 — an ordered system, spent in order:
    // 紫 for a literal, 綠 for someone else's words, 藍 for an address. All of
    // them sit **below the prose** in contrast, so the writing is still the
    // brightest thing on the page.
    //
    // A **ground** is not part of this: the backtick is drawn, so the run's
    // extent is already visible. `:theme-fill` (on) adds one for whoever wants
    // the box.
    let filled = |style: Style, rung| match ink.fill() {
        true => style.bg(ink.at(rung)),
        false => style,
    };
    match kind {
        // A real rung, not `DIM`: a terminal that ignores DIM would draw
        // `**` exactly like the word between them, which is the whole of
        // 所見即所得 gone.
        Kind::Marker | Kind::HeadingMark | Kind::Html => Style::default().fg(ink.marker()),
        // A 夾注 is part of the book and read beside it: the ink of an
        // aside, upright, where a 批注 is set further back and slanted.
        Kind::Jiazhu => Style::default().fg(ink.quiet()),
        // A terminal cannot make a heading bigger, and bold is what it has.
        // A colour five ΔE from the ink gives a third of a stop of contrast
        // — the weight does all the work.
        // 金, because a heading is not prose and the page is otherwise grey.
        // Weight alone says it in a hundred-line file and stops saying it in
        // a chapter: bold prose and a heading are the same colour, and the eye
        // has to read them to tell them apart. (A theme with `Prose` colours
        // each level instead, in `markup_style_in`, which knows the level.)
        Kind::Heading => Style::default().fg(ink.gold()).add_modifier(Modifier::BOLD),
        // Bold and italic: weight or slant, and the theme's rose if it has one.
        Kind::Strong => match ink.prose(|p| p.bold) {
            Some(c) => Style::default().fg(c).add_modifier(Modifier::BOLD),
            None => Style::default().add_modifier(Modifier::BOLD),
        },
        Kind::Emphasis => match ink.prose(|p| p.italic) {
            Some(c) => Style::default().fg(c).add_modifier(Modifier::ITALIC),
            None => Style::default().add_modifier(Modifier::ITALIC),
        },
        // 一至三品: a literal, to be read character for character.
        Kind::Code => filled(
            Style::default().fg(ink.purple()),
            yumete_config::rung::BAND,
        ),
        // **公式和代碼是同一種東西**：一個要逐字讀的字面。同一個紫，**但沒有那塊
        // 底色**——一段公式常常佔半行，給它一塊底等於在正文裏開一個方塊；而代碼
        // 是行內的一小截，那塊底正是它的邊界。
        Kind::Math => Style::default().fg(ink.purple()),
        // 一個交叉引用就是一條鏈接，指向這本書裏的別處。
        Kind::Ref => Style::default()
            .fg(ink.azure())
            .add_modifier(Modifier::UNDERLINED),
        // 標籤是被指的那一頭——它不是正文，是寫稿的人留給自己的一個錨。
        Kind::Label => Style::default().fg(ink.furniture()),
        // CROSSED_OUT is not everywhere, so the rung carries it as well.
        Kind::Strike => Style::default()
            .fg(ink.furniture())
            .add_modifier(Modifier::CROSSED_OUT),
        // 八至九品: an address is the lowest rank on the page. The underline
        // stays — it is what says 「link」 on a terminal with no colour.
        Kind::Link | Kind::WikiLink => Style::default()
            .fg(ink.azure())
            .add_modifier(Modifier::UNDERLINED),
        // A highlighter pen leaves a ground, so this is a ground — and the pen
        // is 朱, washed until the ink still reads on it.
        Kind::Highlight => Style::default().bg(ink.wash()).fg(ink.text()),
        // A footnote *is* a 朱批.
        Kind::Footnote => Style::default().fg(ink.mark()),
        // **紅刪綠增** (#499), the one place on this page where a colour means
        // what it means everywhere else in the world rather than what the 品色
        // ladder says. 朱 is already 「這裏不對」 and 綠 is already 六七品, so
        // the two ranks that were free are also the two a reader of any diff
        // already knows. The ink says which and the ground says *where* — a
        // changed 的 is one character wide, and one character of coloured ink
        // in a paragraph is not findable.
        // Warning: **走 `vcs`，不走 `short_wash`。** 這幾個字坐在**整行那一層淡底上**，
        // 不是坐在白紙上——而 `panel.rs` 那一頭量過：「中間那一檔（`short_wash`，
        // 1.5）量過，離淡底太近，一眼分不出來」。浮窗用的也是這一檔。
        Kind::Gone => Style::default()
            .bg(ink.vcs(crate::theme::Accent::Mark))
            .fg(ink.text()),
        Kind::Added => Style::default()
            .bg(ink.vcs(crate::theme::Accent::Green))
            .fg(ink.text()),
        // **一整行的底，比詞那一層淡。** 兩稿並排讀，行是「哪一
        // 稿」，詞是「改了哪幾個」——同一個顏色兩個響度，而 `washed` 正是「攤
        // 在一大片上」那一檔（它的註釋寫着一片 1.5:1 的色太髒）。
        Kind::GoneRow => Style::default()
            .bg(ink.washed(crate::theme::Accent::Mark))
            .fg(ink.text()),
        Kind::AddedRow => Style::default()
            .bg(ink.washed(crate::theme::Accent::Green))
            .fg(ink.text()),
        // Not part of the book: set back, but never hidden and never below
        // reading — a note you cannot see is a note you will not act on, and
        // this one measured 2.54:1.
        Kind::Comment => Style::default()
            .fg(ink.furniture())
            .add_modifier(Modifier::ITALIC),
        // Typst's own code: the instructions that make the page, not decoration
        // around writing. Set back, never taken away.
        // Typst's own code: a literal too, and the same rank.
        Kind::Code2 => Style::default().fg(ink.purple()),
        // **Code in its own grammar's colours** (#420), after the themes
        // everyone already reads code in — One Dark, Catppuccin, VS Code's
        // Dark+ agree on nearly all of it: keywords purple, functions blue,
        // types yellow, strings green, numbers orange, comments grey and
        // italic, and **names in the plain foreground**.
        //
        // Every rank and its second tone has a job here, **except 朱**, which
        // only ever says 「這裏不對」:
        //
        // | 主調 | 變調 |
        // | --- | --- |
        // | 金 property, key, attribute | 黃 type |
        // | 朱 — | 橙 number, constant |
        // | 紫 keyword | 粉 self, this |
        // | 藍 function | 青 escape, `{…}` |
        // | 綠 string | 黃綠 HTML tag |
        Kind::Token(token) => {
            use yumete_core::code::Token;
            let fg = |c| Style::default().fg(c);
            // **A borrowed theme's code is its own, value for value**:
            // a reader who knows One Dark finds every keyword
            // where it was. Operators and punctuation are the text colour there.
            if ink.borrowed() {
                let pin = |pick: fn(&yumete_config::Pinned) -> (u8, u8, u8)| {
                    fg(ink.pinned(pick).unwrap_or_else(|| ink.text()))
                };
                let leaning = |style: Style, italic: bool| match italic {
                    true => style.add_modifier(Modifier::ITALIC),
                    false => style,
                };
                let italic = |pick: fn(&yumete_config::Pinned) -> bool| ink.pinned_says(pick);
                return match token {
                    Token::Plain => pin(|p| p.plain),
                    Token::Operator => pin(|p| p.operator),
                    Token::Punctuation => pin(|p| p.punctuation),
                    Token::Number => pin(|p| p.number),
                    Token::Parameter => leaning(pin(|p| p.parameter), italic(|p| p.parameter_italic)),
                    Token::Keyword => pin(|p| p.keyword),
                    Token::Builtin => leaning(pin(|p| p.this), italic(|p| p.this_italic)),
                    Token::Function => leaning(pin(|p| p.function), italic(|p| p.function_italic)),
                    Token::BuiltinFunction => leaning(
                        pin(|p| p.builtin_function),
                        italic(|p| p.builtin_function_italic),
                    ),
                    Token::Escape => pin(|p| p.escape),
                    Token::Property => pin(|p| p.property),
                    Token::Attribute => leaning(pin(|p| p.attribute), italic(|p| p.attribute_italic)),
                    Token::Type => leaning(pin(|p| p.types), italic(|p| p.types_italic)),
                    Token::String => pin(|p| p.string),
                    Token::Tag => pin(|p| p.tag),
                    Token::Constant => pin(|p| p.constant),
                    Token::Comment => leaning(pin(|p| p.comment), italic(|p| p.comment_italic)),
                };
            }
            match token {
                Token::Plain | Token::Operator | Token::Parameter => fg(ink.text()),
                Token::Keyword => fg(ink.purple()),
                Token::Builtin => fg(ink.pink()),
                Token::Function | Token::BuiltinFunction => fg(ink.azure()),
                Token::Escape => fg(ink.cyan()),
                Token::Property | Token::Attribute => fg(ink.gold()),
                Token::Type => fg(ink.amber()),
                Token::String => fg(ink.green()),
                Token::Tag => fg(ink.lime()),
                Token::Constant | Token::Number => fg(ink.orange()),
                Token::Comment => fg(ink.furniture()).add_modifier(Modifier::ITALIC),
                Token::Punctuation => fg(ink.marker()),
            }
        }
    }
}

/// Where [`draw_indent_guides`] draws: the text area, the gutter beside it,
/// the columns scrolled off the left, and the cursor's line for its block.
struct Guides {
    area: Rect,
    gutter: usize,
    left: usize,
    cursor_line: Option<usize>,
}

/// The columns of a line's leading blanks, tabs to their stops; `None` for a
/// line with nothing else on it.
fn leading_columns(rope: &yumete_core::Rope, line: usize, tab: usize) -> Option<usize> {
    let mut columns = 0;
    for c in rope.line(line).chars() {
        match c {
            ' ' => columns += 1,
            '\t' => columns += tab - columns % tab,
            '\n' | '\r' => return None,
            _ => return Some(columns),
        }
    }
    None
}

/// **helix's indent guides** (`[editor] indent_guides`): a rule
/// at each level of a code line's leading blanks, `skip_levels` outer ones
/// left out, as helix's `draw_indent_guides` places them: a line indented
/// two levels has rules at columns 0 and one level. A blank line takes the
/// line above's, as helix's does. Only into blank cells.
///
/// **The cursor's block a rung darker** (`indent_guides_scope`, LazyVim's
/// snacks.indent and mini.indentscope): the rule just inside the cursor
/// line's indent, on the lines around it indented at least as far, blank
/// lines included. Read off the rows on screen only.
fn draw_indent_guides(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    rope: &yumete_core::Rope,
    rows: &[(usize, usize)],
    at: Guides,
    ink: crate::theme::Palette,
) {
    let tab = editor.tab_stop().max(1);
    let width = editor.indent_width().max(1);
    let skip = config.editor.indent_guides_skip_levels;
    let glyph = match yumete_cjk::str_width(&config.editor.indent_guides_character) {
        1 => config.editor.indent_guides_character.as_str(),
        _ => "│",
    };
    // A blank line at the top takes the indent of the line above the page.
    let above = |line: usize| (line.saturating_sub(200)..line).rev().find_map(|l| leading_columns(rope, l, tab));
    let mut carried = rows.first().map_or(0, |&(_, line)| above(line).unwrap_or(0));
    let mut levels: Vec<(usize, usize, usize)> = Vec::with_capacity(rows.len());
    for &(y, line) in rows {
        if let Some(columns) = leading_columns(rope, line, tab) {
            carried = columns;
        }
        levels.push((y, line, carried));
    }
    // The cursor's block: its line's indent (a blank line's, the nearer of
    // the lines round it), and the lines on screen it runs over.
    let scope = at.cursor_line.filter(|_| config.editor.indent_guides_scope).and_then(|cursor| {
        let deep = leading_columns(rope, cursor, tab).or_else(|| {
            let below = (cursor + 1..rope.len_lines().min(cursor + 200)).find_map(|l| leading_columns(rope, l, tab));
            above(cursor).max(below)
        })?;
        let column = deep.checked_sub(width)? / width * width;
        let inside = |line: usize| leading_columns(rope, line, tab).is_none_or(|c| c >= deep);
        let first = levels.first()?.1;
        let last = levels.last()?.1;
        let from = (first..=cursor).rev().take_while(|&l| inside(l)).last().unwrap_or(cursor);
        let to = (cursor..=last).take_while(|&l| inside(l)).last().unwrap_or(cursor);
        Some((column, from, to))
    });
    let plain = Style::default().fg(ink.rule());
    let dark = Style::default().fg(ink.furniture());
    // A guide stands in the leading blanks, so a whitespace mark there is
    // one of those blanks and the guide takes its cell, in the same ink.
    let blanks = BlankMarks::of(config, false, Vec::new());
    let marks: Vec<String> = match blanks.show {
        yumete_core::whitespace::Show::Off => Vec::new(),
        _ => vec![blanks.space.to_string(), blanks.tab.to_string()],
    };
    let buf = frame.buffer_mut();
    for (y, line, columns) in levels {
        let y = at.area.y + y as u16;
        for level in skip..columns / width {
            let column = level * width;
            if column < at.left {
                continue;
            }
            let x = at.area.x as usize + at.gutter + column - at.left;
            if x >= (at.area.x + at.area.width) as usize {
                break;
            }
            let Some(cell) = buf.cell_mut((x as u16, y)) else { continue };
            if !cell.symbol().trim().is_empty() && !marks.iter().any(|m| m == cell.symbol()) {
                continue;
            }
            let style = match scope {
                Some((c, from, to)) if c == column && (from..=to).contains(&line) => dark,
                _ => plain,
            };
            cell.set_symbol(glyph);
            cell.fg = style.fg.unwrap_or(cell.fg);
        }
    }
}

/// **The ground a table's row `nth` sits on** — the one answer, for every way
/// a table is drawn (#458).
///
/// `0` is the header, `1` the `---` rule under it, and the body counts on from
/// `2`. There are two renderers — a `|` table read in a chapter, and the
/// whole-window grid `t t` hands the pane — and 「to tf tb tt 的隔行底色应该是
/// 统一的参数」: a reader who turns the same table over four ways must not get
/// four answers. So neither renderer holds a number; both call this.
///
/// Warning: **第 88, not the paper.** The stripe began a whole rung out, at 第 90 —
/// which *is* the page — so every other row said two things at once: 「a
/// different row」 and 「out of the table」. 「对比太强烈」.
///
/// Warning: **And a ground is not a mark: the area does the work.** 1.09:1 is
/// invisible on a tick or a rule and plenty across a row of cells — 「底色虽然
/// 靠近，但是因为面积大，还是有很好的区分效果」.
pub(crate) fn table_row_depth(nth: usize) -> Option<i32> {
    // **Two grounds, and one of them is the paper** (#480). Three grounds —
    // a louder one for the header, two quieter ones alternating under the
    // body — would be one more than a table has things to say: the rows
    // already alternate.
    //
    // So the rows simply alternate, the header included, and every other row
    // is the page itself. Warning: **The header is still told apart** — by its ink,
    // which is 金, the colour this palette gives a table's header
    // row. Ground says 「which row」, ink says 「which kind of row」, and neither
    // is asked to do the other's job.
    // Warning: **`None` is 「whatever is under it」, not 「the paper」.** Naming the
    // paper would be right on a page and wrong inside a `:::`, where what is
    // under the row is the callout's wash — the table would punch a hole in
    // it.
    match nth {
        // Warning: **The header and the rule under it are one thing** (#486), so they
        // take one ground — and the page's, because the header is already told
        // apart by its ink. Banding the header alone would split the two: a
        // band that stops at the `---` reads as a row of its own with a line
        // under it, rather than as a head.
        0 | 1 => None,
        // **How deep, not which rung** (#488). Four rungs under whatever the
        // row sits on: the paper on an ordinary page — which is 第 86 檔 to the
        // character, so nothing there moves — and the callout's own wash inside
        // a `:::`, which is what makes the band read as part of the block
        // instead of a patch stuck on it.
        n if n % 2 == 0 => {
            Some(i32::from(yumete_config::rung::PAPER - yumete_config::rung::WORD_TINT))
        }
        _ => None,
    }
}

/// A 品色 block's style: the colour on the writing, and what is under it.
///
/// Three cases, and the third is the one that was missed: **inside a `:::` the
/// callout's wash is the ground**, whatever `:theme-fill` says, because the
/// callout is a rectangle and a hole in it is not a style, it is a mistake.
fn inked(
    colour: ratatui::style::Color,
    inside: Option<yumete_core::markdown::Callout>,
    ink: crate::theme::Palette,
) -> Style {
    match (inside, ink.fill()) {
        (Some(callout), _) => Style::default().bg(ink.washed(wash_of(callout))).fg(colour),
        (None, true) => Style::default().bg(ink.at(yumete_config::rung::BAND)).fg(colour),
        (None, false) => Style::default().fg(colour),
    }
}

/// Which colour a callout wears — GitHub's five, 「从轻到重」 (#483).
///
/// | | | 為什麼 |
/// | --- | --- | --- |
/// | `[!NOTE]` | 藍 八九品 | 記一筆 |
/// | `[!TIP]` | 綠 六七品 | 幫得上忙 |
/// | `[!IMPORTANT]` | 紫 一三品 | 不知道會辦不成 |
/// | `[!WARNING]` | 黃 皇室 | 有風險，現在就看 |
/// | `[!CAUTION]` | 朱 | 會出事 |
///
/// Warning: **朱 is not a rank here.** It is 四五品 on the robe chart and the last of
/// these all the same: red for the worst thing is the one convention nobody has
/// to learn, and in this editor 朱 already means 這裏不對 — a merge conflict's
/// markers, a footnote's number, a row with the wrong number of columns. Two
/// colours both meaning that is neither of them meaning it.
fn wash_of(callout: yumete_core::markdown::Callout) -> crate::theme::Accent {
    use crate::theme::Accent;
    use yumete_core::markdown::Callout;
    match callout {
        Callout::Note => Accent::Azure,
        Callout::Tip => Accent::Green,
        Callout::Important => Accent::Purple,
        Callout::Warning => Accent::Amber,
        Callout::Caution => Accent::Mark,
    }
}

/// **How `[editor] selection_highlight` matches**, from its two companions.
/// A case word the config did not know was already refused on loading, so
/// anything else here is the factory's `respect`.
pub(crate) fn copy_rule(config: &Config) -> yumete_core::editor::CopyRule {
    yumete_core::editor::CopyRule {
        case: yumete_core::editor::CopyCase::parse(&config.editor.selection_highlight_case).unwrap_or_default(),
        glyphs: config.editor.selection_highlight_glyphs,
    }
}

/// **Whitespace marks on this page** (`[editor] whitespace`): which blanks
/// wear one, the glyph a space and a tab's first cell take, and the drawn
/// selections the `selection` mode marks inside. Off in a pane only being
/// read, as the selection's copies are.
pub(crate) struct BlankMarks {
    pub show: yumete_core::whitespace::Show,
    pub space: char,
    pub tab: char,
    pub selected: Vec<(usize, usize)>,
}

impl BlankMarks {
    /// From the config, with the selections drawn on this page. A glyph the
    /// running width setting would draw in other than one cell falls back to
    /// the factory's, as the indent guide's does.
    pub(crate) fn of(config: &Config, peek: bool, selected: Vec<(usize, usize)>) -> Self {
        let glyph = |written: &str, factory: char| match (yumete_cjk::str_width(written), written.chars().next()) {
            (1, Some(c)) if written.chars().count() == 1 => c,
            _ => factory,
        };
        let show = match peek {
            true => yumete_core::whitespace::Show::Off,
            false => yumete_core::whitespace::Show::parse(&config.editor.whitespace).unwrap_or_default(),
        };
        BlankMarks {
            show,
            space: glyph(&config.editor.whitespace_space_character, '\u{22c5}'),
            tab: glyph(&config.editor.whitespace_tab_character, '\u{21e5}'),
            selected,
        }
    }

    /// **The selections the `selection` mode marks inside**: the primary
    /// when it is grown or while `v` is on, where a selection of one
    /// character is still one the reader made, and the secondaries. A bare
    /// cursor outside `v` marks nothing. A peek marks no blanks at all
    /// ([`Self::of`]).
    pub(crate) fn selections(editor: &Editor, has_selection: bool, primary: (usize, usize), secondary: &[(usize, usize)]) -> Vec<(usize, usize)> {
        let chosen = has_selection || (editor.is_extending() && editor.mode() == Mode::Normal);
        chosen.then_some(primary).into_iter().chain(secondary.iter().copied()).collect()
    }

    /// The blanks of `from..to` on `line` to mark, as rope indices.
    pub(crate) fn on(&self, rope: &yumete_core::Rope, line: usize, from: usize, to: usize) -> Vec<usize> {
        yumete_core::whitespace::marks(rope, line, from, to, self.show, &self.selected)
    }
}

/// How a whole row is set, given the block its line belongs to.
///
/// Blocks colour the *row*, inline runs colour the characters, and the two
/// compose — a bold word inside a `::: warning` keeps its bold and gains the
/// container's ground.
fn block_style(block: yumete_core::markdown::Block, ink: crate::theme::Palette) -> Option<Style> {
    use yumete_core::conflict::Side;
    use yumete_core::markdown::Block;
    // **The four callouts are four 品色** (#459), in the order the ranks
    // themselves run — 從輕到重:
    //
    //   note 藍（八九品） · tip 綠（六七品） · warning 紫（一三品） · danger 朱
    //
    // Warning: **Hue, not grey.** Four greys 1.4–2.4 ΔE apart are below the
    // threshold at which two flat grounds can be told apart at all. What
    // tells them apart here is hue, held at a fixed distance off the page by
    // [`Palette::washed`]: the distance says 「這是一塊」 and the hue says
    // 「哪一塊」.
    //
    // Warning: **朱 stays at the bottom**, though the ranks would put 紫 there. It is
    // the only colour in this editor with an existing hard meaning — a merge
    // conflict's markers, a footnote's number, a row with the wrong number of
    // columns — and two colours both meaning 「這裏不對」 is neither of them
    // meaning it. Red as the worst thing is also the one convention nobody has
    // to learn.
    let band = || Some(Style::default().bg(ink.at(yumete_config::rung::BAND)));
    match block {
        // A note running over several lines has its ink from its runs, and no
        // ground: a one-line note has none either (#288).
        // A borrowed theme's list item takes its `markup.list` colour, which
        // Monokai gives the whole item.
        Block::Item { .. } if ink.borrowed() => {
            ink.pinned(|p| p.list_text).map(|c| Style::default().fg(c))
        }
        // Display maths over several lines has its ink from its runs, the
        // same as the one-line form.
        Block::Prose
        | Block::Heading(_)
        | Block::Item { .. }
        | Block::Comment { .. }
        | Block::Math { .. } => None,
        // An aside is a block on the page because it is a block on paper.
        // **A table is a block too** (#270): a shape on the page with no
        // ground under it would make a table in a chapter read as prose that
        // happens to have `|` in it. The same rung as the fence and the
        // quote: 「這裏是一塊」 is the whole message, and the cell tint a grid
        // draws (#212, #229) is patched onto this rather than instead of it.
        // 六至七品: a quotation is another voice. 一至三品 for a fence, the
        // same rank as the 行内 form: it is a literal that happens to be
        // several lines long.
        //
        // The ground stays only when `:theme-fill` asks for it — 「>」 is drawn
        // on every line of a quote and a fence has its own ``` — **except
        // inside a `:::`**, where the callout's own wash has to carry on
        // underneath or the block is cut in half (#468).
        // A borrowed theme's quote is its `markup.quote`, and its fence is the
        // text colour — One Dark Pro has no rule for a fence's body.
        Block::Quote { inside } if ink.borrowed() => {
            let style = inked(ink.pinned(|p| p.quote).unwrap_or_else(|| ink.green()), inside, ink);
            Some(match ink.pinned_says(|p| p.quote_italic) {
                true => style.add_modifier(Modifier::ITALIC),
                false => style,
            })
        }
        Block::Code { inside } if ink.borrowed() => {
            Some(inked(ink.pinned(|p| p.plain).unwrap_or_else(|| ink.text()), inside, ink))
        }
        Block::Quote { inside } => Some(inked(ink.green(), inside, ink)),
        Block::Code { inside } => Some(inked(ink.purple(), inside, ink)),
        // A callout keeps its ground whatever `:theme-fill` says: 「這是一塊」
        // is half of what it has to say, and it has no marker of its own on
        // every line the way a quote and a fence do.
        Block::Container(callout) => Some(Style::default().bg(ink.washed(wash_of(callout)))),
        // **A table is read across, so the rows are banded alternately** — one
        // row's cells must be tellable from the next's, and in 縱書 a cell that
        // wraps to three lines is unreadable without it. The header takes the
        // rung the panels' own headers take; the body alternates either side of
        // the page, which is a difference the eye finds and does not read.
        //
        // Grounds, not hues: this has to survive a 16-colour terminal and a
        // light page, and it must not spend one of the four 品色 on a shape.
        // The ground is [`table_row_depth`]'s, for every renderer; the header's
        // ink is 金, which is what this palette has always called a table's
        // header row — the same colour the panels label a column with.
        Block::Table { nth, inside } => {
            // Inside a `:::` the two grounds stack: the callout's wash is what
            // the row's *width* is painted with (it is the callout that runs to
            // the edge), and the table's own band goes over it under the row's
            // own characters — see the fill in `draw_horizontal`.
            let under = match inside {
                Some(callout) => Style::default().bg(ink.washed(wash_of(callout))),
                None => Style::default(),
            };
            let beneath = under.bg.unwrap_or(ink.paper());
            let ground = match table_row_depth(nth) {
                Some(depth) => under.bg(ink.over(beneath, depth)),
                None => under,
            };
            Some(match nth {
                0 => ground.fg(ink.gold()),
                1 => ground.fg(ink.furniture()),
                _ => ground,
            })
        }
        // Metadata and scene breaks are furniture, not writing.
        Block::FrontMatter | Block::Rule | Block::FootnoteDef => {
            Some(Style::default().fg(ink.furniture()))
        }
        // **A merge conflict is two grounds and a warning** (#249). The two
        // sides have to be told apart at a glance and there are exactly two of
        // them, so this is the one place hue is doing real work: ours on the
        // same quiet band every other block sits on, theirs on 金 — 「這不是正
        // 文」 — which is as far from a grey band as this palette goes without
        // reaching for 朱. 朱 is kept for the markers themselves, because an
        // unresolved conflict is the definition of 這裏不對. The ancestor is
        // furniture: it is what nobody wrote, only what both sides left.
        Block::Conflict(None) => Some(Style::default().fg(ink.mark())),
        Block::Conflict(Some(Side::Ours)) => band(),
        Block::Conflict(Some(Side::Theirs)) => Some(Style::default().bg(ink.wash())),
        Block::Conflict(Some(Side::Base)) => Some(Style::default().fg(ink.furniture())),
    }
}

/// Where each tab sits on the bar, so a click can find the one it landed on.
///
/// Recomputed from the same rule the drawing uses rather than remembered from
/// the last frame: a remembered layout is one that can be a frame out of date,
/// and a click that opens the wrong file is worse than no click at all.
fn tab_spans(editor: &Editor, icons: yumete_config::Icons, area: Rect) -> Vec<(u16, u16, usize)> {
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
fn tabs_show_everything(editor: &Editor, config: &Config, area: Rect) -> bool {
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
    format!(" {}{name}{} ", icon.unwrap_or(""), if dirty { " +" } else { "" })
}

/// What stands in the icon column of one row (#1040).
#[derive(Clone, Copy)]
enum Iconed<'a> {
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
fn icon_cell(icons: yumete_config::Icons, what: Iconed) -> Option<String> {
    use yumete_config::Icons;
    use yumete_core::icons;
    match (icons, what) {
        (Icons::None, _) => None,
        (_, Iconed::Blank) | (Icons::Ascii, Iconed::Folder(_)) => Some("   ".to_string()),
        (Icons::Ascii, Iconed::File(name)) => {
            Some(icons::of(name).map_or_else(|| "   ".to_string(), |t| format!("{} ", t.tag)))
        }
        (Icons::Nerd, Iconed::Folder(open)) => {
            Some(format!("{} ", if open { icons::FOLDER_OPEN } else { icons::FOLDER }))
        }
        (Icons::Nerd, Iconed::File(name)) => Some(format!("{} ", icons::of(name).map_or(icons::FILE, |t| t.glyph))),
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
fn draw_tabs(frame: &mut Frame, editor: &Editor, config: &Config, area: Rect) {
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
        put_text(buf, x, area.y, x + w, &tab_label(name, *dirty, icon.as_deref()), style);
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

/// **每一側的邊欄佔幾欄**，兩側一起算。
///
/// One rule, asked three times — by the drawing, by the mouse looking for what
/// it landed on, and by the tab bar working out where it starts. A remembered
/// number would be a frame out of date, and a click would open the wrong file.
///
/// **整條規矩就這三行**：
///
/// ```text
/// 想要 = 窗口 × {窄 1/4, 中 1/3, 寬 1/2}     ← 檔位記在那一側上
/// 正文保底 = max(窗口/3, 24)
/// 兩側加起來超了就按比例一起縮
/// ```
///
/// Warning: **面板說不上話**：面板自身不能改變側欄的寬度，它只是借用了側欄這個
/// 容器。所以沒有「這扇面板最少要多寬」，沒有「攤開到最長那一行」，字典
/// 和表格詳情也不自己量內容——**一個格子一套規矩，不管裏面裝的是什麼**。
///
/// 這一條不要的東西：
///
/// | 不要 | 為什麼 |
/// | --- | --- |
/// | `editor.sidebar_width`（下限） | 下限正是三檔會撞在一起的原因 |
/// | `editor.detail_width` | 那是「面板說寬度」 |
/// | `SEARCH_WIDTH`（搜索要 32 欄） | 同上 |
/// | 攤開＝「讀得下最長那一行」 | 最長那行通常比 1/3 短，於是 `w` 十次有九次沒反應 |
/// | 常駐層按內容算寬、下限 12 | 同一個格子裏兩套規矩 |
/// | 右欄拿左欄剩下的再取 1/3 | 同一檔在左在右不一樣寬 |
///
/// Warning: **單調是算出來的，不是試出來的。** 一個條件分支就會跳（72 欄給 24、
/// 71 欄給 35）；這裏只有 `×`、`max` 和按比例縮，全是單調的，所以窗口變窄邊欄
/// 不可能變寬。
///
/// Warning: **檔位是意圖，寬度是結果。** 兩側都開而窗口又小時，中和寬會被保底咬成一樣；
/// 那時 `w` 照走檔位，窗口一拉大它就真的寬了。
fn sidebar_columns(editor: &Editor, total: u16) -> [u16; 2] {
    // **擺不下就一欄都不給**，和 `note_window` 那道閘同一個數：那邊
    // 把鍵還給正文、說「窗口過窄」，這邊若照樣畫一條四五欄寬的框，每一行只剩
    // 一個號和一個省略號——鍵已經不在它那裏了，它還佔着正文的地方。
    // **Zen keeps a sidebar only while it has the keys**: the explorer
    // opened from a zen page shows, and goes when the keys leave it.
    if !editor.room_for_a_panel() || editor.zen() && editor.panel_focus().is_none() {
        return [0, 0];
    }
    columns_for(total, Side::BOTH.map(|side| editor.panel(side).is_some().then(|| editor.width_of(side))))
}

/// **[`sidebar_columns`]' arithmetic on its own**: the columns each side
/// gets of `total` when it asks for the step in `asked`, `None` for a
/// closed side. Pure, so dragging a border can ask it what every step
/// would come to before choosing one ([`snap_width`]).
fn columns_for(total: u16, asked: [Option<yumete_core::sidebar::Width>; 2]) -> [u16; 2] {
    let total = total as usize;
    let mut want = asked.map(|step| step.map_or(0, |step| step.of(total)));
    // **正文保底**，而這是唯一的硬約束：24 欄是十二個漢字，比那更窄的正文不成其為
    // 正文。Warning: 它也封住了「兩側都要一半」那一種——那時兩邊一起縮，而不是後算的那
    // 一邊吃虧。
    let keep = (total / 3).max(24);
    let cap = total.saturating_sub(keep);
    let sum: usize = want.iter().sum();
    if sum > cap && sum > 0 {
        for w in want.iter_mut() {
            *w = *w * cap / sum;
        }
    }
    // **An open side is never squeezed out of sight**: the 1/10 step beside
    // a wide other side in a small window comes to a column or two, which
    // draws nothing, and a side that holds the keys and draws nothing is
    // the one thing a step must not do. It keeps the least a frame can be,
    // taken from the other side while that one has more. A window with
    // room for a panel at all keeps twelve columns for the two, so both
    // fit.
    for side in [0, 1] {
        if asked[side].is_some() && want[side] < LEAST_PANEL {
            let short = LEAST_PANEL - want[side];
            want[side] = LEAST_PANEL;
            let other = 1 - side;
            if asked[other].is_some() {
                want[other] = want[other].saturating_sub(short).max(LEAST_PANEL);
            }
        }
    }
    // 三欄以下畫不出一個格子，也就不發那個矩形——發了不畫，原封不動留在那裏的
    // 矩形在淺色頁面上是一條黑帶。只有窗口本身窄過三欄時纔會走到這一支。
    want.map(|w| match (w as u16).min(total as u16) {
        got if (got as usize) < LEAST_PANEL => 0,
        got => got,
    })
}

/// The fewest columns a sidebar's frame can be drawn in: two walls and a
/// cell between them.
const LEAST_PANEL: usize = 3;

/// **The step a dragged border lands on**: `side` of a window `total` columns wide, the other side asking what
/// `asked` says, the pointer saying the side should be `wanted` columns.
///
/// There is no width between the steps — the width is a step, so the
/// status line, `w` and a reopened side all name it — and **each step is
/// judged by the columns it would really get**, the text's keep and the
/// other side's share included, not by its fraction: in a narrow window
/// two steps can come to the same columns, and the one already set is
/// kept among them, so the border never jumps to a step that looks the
/// same. Of two steps as near, the one nearer the step already set wins.
///
/// Past the narrowest step the border stops at it: a drag never closes the
/// side — closing is the tab line's block, or the keys, where it is meant.
fn snap_width(
    total: u16,
    side: Side,
    asked: [Option<yumete_core::sidebar::Width>; 2],
    now: yumete_core::sidebar::Width,
    wanted: usize,
) -> yumete_core::sidebar::Width {
    use yumete_core::sidebar::Width;
    let gets = |step: Width| {
        let mut asked = asked;
        asked[side as usize] = Some(step);
        columns_for(total, asked)[side as usize] as usize
    };
    Width::every()
        .min_by_key(|&step| (gets(step).abs_diff(wanted), step.fraction().0.abs_diff(now.fraction().0)))
        .unwrap_or(now)
}

/// **The sidebar whose inner border is under the pointer**: the whole
/// column of the frame that faces the page, any row of it. A closed side
/// has no border, so a drag only ever narrows or widens an open one.
fn sidebar_border_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<Side> {
    let size = size?;
    let panels = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), 0).panels;
    Side::BOTH.into_iter().find(|&side| {
        let p = panels[side as usize];
        let inside = match side {
            Side::Left => p.x + p.width.saturating_sub(1),
            Side::Right => p.x,
        };
        editor.panel(side).is_some() && p.width > 0 && mouse.column == inside && mouse.row >= p.y && mouse.row < p.y + p.height
    })
}

/// **The sidebar under the pointer, and the row of its list there**: any
/// cell of an open side's frame but its inner wall (the border's, for a
/// drag), with the list's row when the pointer is on one — the rows start
/// under the title and are counted from where the list was last scrolled
/// to, as the frame drew them. `None` for the row on the title, the foot
/// or past the last row; whether the side shows a list at all is
/// [`Editor::click_sidebar`]'s to ask.
fn sidebar_row_at(
    editor: &Editor,
    config: &Config,
    size: Option<ratatui::layout::Size>,
    seats: &Seats,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<(Side, Option<usize>)> {
    let size = size?;
    let panels = page_areas(editor, config, Rect::new(0, 0, size.width, size.height), 0).panels;
    let side = Side::BOTH.into_iter().find(|&side| {
        let p = panels[side as usize];
        editor.panel(side).is_some()
            && p.width > 0
            && (p.x..p.x + p.width).contains(&mouse.column)
            && (p.y..p.y + p.height).contains(&mouse.row)
    })?;
    let p = panels[side as usize];
    let foot = match p.height >= 3 {
        true => p.y + p.height - 1,
        false => p.y + p.height,
    };
    let row = (mouse.row > p.y && mouse.row < foot)
        .then(|| seats.listed[usize::from(side == Side::Right)] + (mouse.row - p.y - 1) as usize);
    Some((side, row))
}

/// **A held border dragged to the pointer's column**: the side set to the
/// step [`snap_width`] chooses for the width the pointer implies — the
/// columns from the window's edge to the pointer, the border's own
/// included. `false` once there is no border left to hold.
fn drag_the_border(editor: &mut Editor, size: Option<ratatui::layout::Size>, side: Side, column: u16) -> bool {
    let Some(size) = size else { return false };
    if editor.panel(side).is_none() || !editor.room_for_a_panel() {
        return false;
    }
    let wanted = match side {
        Side::Left => column as usize + 1,
        Side::Right => (size.width as usize).saturating_sub(column as usize),
    };
    let asked = Side::BOTH.map(|s| editor.panel(s).is_some().then(|| editor.width_of(s)));
    editor.set_width_of(side, snap_width(size.width, side, asked, editor.width_of(side), wanted));
    true
}

/// The file sidebar, in the columns taken off the left of the page.
///
/// A rule rather than a border: one column of `│` says "this is a different
/// thing" and costs one cell, where a box costs four and a corner.
fn draw_sidebar(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    side: Side,
    area: Rect,
    scrolled: &mut usize,
) -> Option<Position> {
    let sidebar = editor.panel(side)?;
    if area.width < 3 {
        return None;
    }
    // A form and a list of hits, not rows of a tree (#419).
    if sidebar.view() == View::Search {
        return draw_search(frame, editor, config, side, area, scrolled);
    }
    // **信息那一格：擺着哪一種就照那一種畫**（#426）。
    //
    // Warning: **空了也照畫一扇框**——這一扇是常駐的，不是光標停上去纔冒出來的那
    // 一種，所以它不許一開一關，空的也不關。
    // 空着的時候標題寫「信息」，不空就寫對應的標題。
    if sidebar.view() == View::Info {
        match editor.info_now() {
            // 詞條是排過版的散文，自己一支（#287）。
            Some(Info::Wiki) => draw_wiki(frame, editor, config, side, area),
            // 字典是成對的字段，文檔與診斷是成行的句子——同一張單子，差別只在
            // 要不要折行、照不照 Markdown 畫。
            one => draw_dictionary(
                frame,
                editor,
                config,
                side,
                area,
                !matches!(one, Some(Info::Dictionary)),
                // 文檔照服務器說的算；字典是拆分與編碼，診斷是編譯器的話——
                // 兩樣都不是 Markdown。
                one == Some(Info::Docs) && editor.hover_is_markdown(),
            ),
        }
        return None;
    }
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    let text = ground.fg(ink.text());
    let dir = ground.fg(ink.gold()).add_modifier(Modifier::BOLD);
    // Unfocused, the highlight is a quiet band; focused, it is inked — so which
    // half of the screen the keys are going to is never in doubt.
    // Focused, it is ink and paper changing places — the most robust 「這裏」
    // a terminal has, and it costs no colour and survives a light/dark flip.
    let on = match editor.panel_focus() == Some(side) {
        true => Style::default().bg(ink.text()).fg(ink.paper()),
        false => Style::default().bg(ink.selection()).fg(ink.text()),
    };

    frame.render_widget(Clear, area);
    // **A 漢字 cannot be covered by halves.** It owns two cells, and the
    // renderer skips whatever a wide glyph covers — so a border written into
    // the second of them is stored and then never emitted, and the panel opens
    // with its whole left wall missing. Blank the glyph; the wall gets a cell.
    vertical::clear_wide_left_edge(frame.buffer_mut(), area);
    // **The rule goes on the side facing the writing**, so the panel's own
    // columns always sit against the page and its outer edge is the window's.
    let name = yumete_core::messages::say(Panel::from(sidebar.view()).tag(), &[]);
    let shell = sidebar_shell(frame, editor, ink, ground, side, area, &name);
    let (from, to, area) = (shell.from, shell.to, shell.area);
    let buf = frame.buffer_mut();

    // **標題由框畫，這裏只接自己那一句**：文件樹接的是根目錄名（「文件樹  yumete」）。
    // 別的視圖沒有主語，什麼都不接。
    let subject = sidebar.subject();
    if !subject.is_empty() {
        put_fit(buf, shell.head_at + 2, area.y, to, &subject, shell.head);
    }
    // The tree, scrolled to keep the highlight on screen.
    let rows = sidebar.rows();
    let visible = (area.height as usize).saturating_sub(1);
    if visible == 0 {
        return None;
    }
    let first = window_start(*scrolled, sidebar.selected(), visible, rows.len());
    *scrolled = first;
    for slot in 0..visible.min(rows.len().saturating_sub(first)) {
        let i = first + slot;
        let row = &rows[i];
        let y = area.y + 1 + slot as u16;
        let picked = i == sidebar.selected();
        // **The page's folds, in the outline**: a closed
        // section gets the leader its fold line has on the page, and the
        // headings inside it go quiet.
        let in_text = match sidebar.view() {
            View::Outline => editor.outline_row_in_text(row),
            _ => None,
        };
        let style = if picked {
            on
        } else if in_text == Some(yumete_core::sidebar::InText::Hidden) {
            text.fg(ink.quiet())
        } else if row.is_dir {
            dir
        } else if row.quiet {
            // 一句關於這一扇窗的話，不是窗裏的一條內容——退一級，同浮窗那一半。
            text.fg(ink.quiet())
        } else {
            text
        };
        if picked {
            // Warning: **從 `from + 1` 起，不從 `from` 起**：`from` 那一
            // 格是外面那一堵牆，有焦點時它是金的，整條抹過去會在金線上咬掉一格。
            // 字本來也是從 `from + 1` 起的，所以底色跟着它。
            for x in from + 1..to {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_symbol(" ").set_style(style);
                }
            }
        }
        // In the tree a directory says which way it is facing, and a file is
        // indented past where that mark would be so the names line up. The flat
        // views spend `depth` on an index instead, so they get no indent — and
        // in the buffer list `expanded` marks the one being written, while in
        // the outline the pair means 「holds other headings」 and 「open」.
        //
        // **The file's type after the mark** (#1040), where `[editor] icons`
        // asks for it: `icon` is the column's text and `icon_at` how many
        // cells into the row it starts.
        let (icon, icon_at) = match sidebar.view() {
            View::Explorer if !row.quiet => {
                let what = match row.is_dir {
                    true => Iconed::Folder(row.expanded),
                    false => Iconed::File(&row.name),
                };
                (icon_cell(config.editor.icons, what), row.depth * 2 + 2)
            }
            View::Buffers => {
                let name = row.path.file_name().map(|n| n.to_string_lossy().into_owned());
                let what = name.as_deref().map_or(Iconed::Blank, Iconed::File);
                (icon_cell(config.editor.icons, what), 2)
            }
            _ => (None, 0),
        };
        let icon_text = icon.as_deref().unwrap_or("");
        let line = match sidebar.view() {
            View::Explorer => {
                let mark = match (row.is_dir, row.expanded) {
                    (true, true) => "▾ ",
                    (true, false) => "▸ ",
                    (false, _) => "  ",
                };
                format!("{}{mark}{icon_text}{}", "  ".repeat(row.depth), row.name)
            }
            View::Buffers => format!("{} {icon_text}{}", if row.expanded { "▸" } else { " " }, row.name),
            // The mark goes in front of the indent rather than after it, so
            // that 「does this fold, and is it open」 reads down one column
            // (#37). Spending two cells per level on marks instead would cost
            // a narrow sidebar the titles it exists to show.
            View::Outline => {
                let mark = match (row.is_dir, row.expanded) {
                    (true, true) => "▾ ",
                    (true, false) => "▸ ",
                    (false, _) => "  ",
                };
                format!("{mark}{}", row.name)
            }
            // The links panel keeps its marks and indent inside the name.
            View::Links => row.name.clone(),
            // Handled above: they fill no rows.
            View::Search | View::Info => row.name.clone(),
        };
        // Warning: **裁到頭要有省略號。** `put_text` 到 `to` 就
        // 停，於是一個長標題是**悄悄**斷在那裏——而「斷了」和「本來就這麼長」是
        // 兩件事，讀者得看得出是哪一件。搜索結果那邊也是這麼畫的（`elide`）。
        let room = to.saturating_sub(from + 1) as usize;
        // **A heading's count at the right edge**, quiet, the way a table of
        // contents sets its page numbers. It goes when the
        // title would be left fewer than eight cells.
        let aside = row.aside.as_deref().filter(|a| room >= yumete_cjk::str_width(a) + 9);
        let room = match aside {
            Some(a) => room - yumete_cjk::str_width(a) - 1,
            None => room,
        };
        let closed = in_text == Some(yumete_core::sidebar::InText::Closed);
        // A closed row keeps two cells for at least one dot.
        let title = elide(&line, if closed { room.saturating_sub(2) } else { room });
        put_text(buf, from + 1, y, to, &title, style);
        // One ink for a file's icon: the quiet one, and the row's own on the
        // chosen row. A folder's stays in the folder's gold.
        if let Some(icon) = icon.as_deref().filter(|_| !picked && !row.is_dir) {
            if yumete_cjk::str_width(&title) >= icon_at + yumete_cjk::str_width(icon) {
                put_text(buf, from + 1 + icon_at as u16, y, to, icon.trim_end(), text.fg(ink.quiet()));
            }
        }
        // **A row cut with `…` has its whole name in a hover panel**; a row
        // shown whole has nothing to add.
        crate::hover::offer(Rect::new(from + 1, y, room as u16, 1), false, |_| {
            crate::hover::cut_words(&line, &title).map(|_| crate::hover::Said::new(String::new(), row.name.clone()))
        });
        if closed {
            let start = from as usize + 2 + yumete_cjk::str_width(&title);
            let end = from as usize + 1 + room;
            if end > start {
                let quiet = match picked {
                    true => style,
                    false => text.fg(ink.quiet()),
                };
                put_text(buf, start as u16, y, to, &"·".repeat(end - start), quiet);
            }
        }
        if let Some(a) = aside {
            let x = to.saturating_sub(yumete_cjk::str_width(a) as u16);
            let quiet = match picked {
                true => style,
                false => text.fg(ink.quiet()),
            };
            put_text(buf, x, y, to, a, quiet);
        }
    }
    // Only the search panel has a caret to report.
    None
}

/// **The grip on a sidebar's inner wall**, on the two rows at its middle
/// ([`grip_rows`]): the wall can be dragged. `⣿` fills the whole Braille
/// cell, two columns of four dots, so the two rows stack into two unbroken
/// columns of eight — the look of a handle. Warning: not `⠿`, which leaves
/// the cell's bottom row empty and shows as a gap between the two rows.
/// Braille is neutral in East Asian width, so one cell in every terminal.
const BORDER_GRIP: &str = "\u{28ff}";

/// **The rows of a sidebar's wall the grip stands on**: the two in the
/// middle of those between its corners, or the one there is.
fn grip_rows(area: Rect) -> std::ops::Range<u16> {
    let between = area.height.saturating_sub(2);
    let rows = between.min(2);
    let first = area.y + 1 + (between - rows) / 2;
    first..first + rows
}

/// **邊欄這個容器**：一圈框、標題、底邊，以及它說的第二件事——鍵在不在這一欄裏。
///
/// **容器歸容器，內容歸內容**：側邊欄的外框、底色、標題和底部 tab 提示都是容器，
/// 裏面是內容；各個面板調用這個容器，告訴它標題是什麼，這樣就解耦、好維護。
/// 面板遞進來一個名字，拿回一塊可以寫字的地方（[`Shell::area`]）；框怎麼畫、
/// 標題擺在哪、有焦點時什麼樣，面板一概不必知道。
///
/// 開了左右兩個邊欄之後 `空格 s` 切換，要看得出焦點在哪一欄裏。狀態欄那一行
/// （「邊欄　j k …」）說得出來，可它離面板有半屏遠。
///
/// Warning: **一圈，不是一條**：邊欄四周都是框線，焦點過去之後變成金色，被圍起來，
/// 醒目而且是個整體。四邊：
///
/// | 邊 | 沒焦點 | 有焦點 |
/// | --- | --- | --- |
/// | 上（**就是標題那一行**） | `─`，標題寫在上面 | 金色雙線，標題寫在上面 |
/// | 左右 | 細的 `│` ＋灰 | 金色雙線 |
/// | 下 | `─` ＋兩個角 | 金色雙線，寫着 `Tab` 的循環次序 |
///
/// Warning: **只多花一行**：只加底邊，標題行當頂邊。邊欄本來就窄，而頂上
/// 那一行本來就有標題——讓它兼做上邊，四邊照樣閉合，文件列表少的是一行不是兩行。
/// 底下那一行自己掙得回位子：它寫着 `Tab` 走的次序，不必按下去纔知道。
///
/// Warning: **形狀和顏色各說一遍。** 有焦點是「雙線」，沒焦點是「一圈細線」——百個
/// 男人裏有八個分不出紅綠（同診斷那一格的理由），粗細他們分得出。
///
/// Warning: **`│` `─` 在 box-drawing 那一塊**（U+2500–257F），終端按 ambiguous 算，寬度
/// 與一個半角相同。Block Elements（`▏▌█`）在中文字體裏是**兩格**，當不了這條線——
/// 那是 `cut_glyph` 的 ASCII 退路存在的同一個理由。
///
/// Warning: **標題也由這一支畫**，所有面板一致，不搞特殊化：名字當參數遞進來，
/// 畫在哪、什麼顏色、有焦點時什麼樣，只有這裏說了算。**面板自己還有話說就接在
/// `head_at` 後面**——文件樹接的是根目錄名，表格詳情接的是那張表的標題。
///
/// 回報的是**正文能用的那一段**（`from`, `to`）：`from` 是留白那一格，字從
/// `from + 1` 起；`area` 含標題那一行、不含底邊。
pub(crate) fn sidebar_shell(
    frame: &mut Frame,
    editor: &Editor,
    ink: crate::theme::Palette,
    ground: Style,
    side: Side,
    area: Rect,
    name: &str,
) -> Shell {
    // **裏面那一堵在朝着正文的那一邊**，所以邊欄自己的欄目總是貼着正文，
    // 外面那一堵就落在窗口的邊上。
    //
    // Each wall takes the cells its stroke is counted (`chrome::wall`). With
    // two, the walls stand an even number of cells apart so the rules meet
    // the corners, and an odd width leaves its spare cell at the window's
    // edge, keeping the inner wall where a drag finds it.
    let step = crate::chrome::wall();
    let spare = area.width % step;
    let (inside, outside) = match side {
        Side::Left => (area.x + area.width - step, area.x + spare),
        Side::Right => (area.x, area.x + area.width - step - spare),
    };
    let (from, to) = match side {
        Side::Left => (outside + step - 1, inside),
        Side::Right => (inside + 1, outside),
    };
    let focused = editor.panel_focus() == Some(side);
    // **有焦點：同一個框，換成雙線、金色。** 整圈刷成金底實心條太刺眼；雙線一樣
    // 說得出「鍵在這一邊」，可它是**線**不是**塊**——佔的墨少了一個數量級。
    let line = match focused {
        true => ground.fg(ink.gold()),
        false => ground.fg(ink.quiet()),
    };
    let (bar, rule) = match focused {
        true => ("║", "═"),
        false => ("│", "─"),
    };
    // 上下兩條橫線鋪在**兩堵牆之間**，不是「正文那一段」——右邊欄的正文從牆後面
    // 第二格起（留白一格），照正文起算會在角旁邊漏出一個洞。
    let (wall_a, wall_b) = (inside.min(outside), inside.max(outside));
    // 底邊那一行。窗口矮到只剩標題就不畫它——一個把正文擠沒了的框不是框。
    let floor = (area.height >= 3).then(|| area.y + area.height - 1);
    let buf = frame.buffer_mut();
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol(" ").set_style(ground);
            }
        }
        for wall in [inside, outside] {
            put_text(buf, wall, y, wall + step, bar, line);
        }
    }
    // **上邊就是標題那一行**：這裏只鋪底，字由各個面板自己寫（它們的標題各不
    // 相同），寫的時候用回報的 `head`。
    for x in (wall_a + step..wall_b).step_by(step as usize) {
        put_text(buf, x, area.y, wall_b, rule, line);
    }
    if let Some(cell) = buf.cell_mut((outside, area.y)) {
        cell.set_symbol(corner(side, true, false, focused)).set_style(line);
    }
    if let Some(cell) = buf.cell_mut((inside, area.y)) {
        cell.set_symbol(corner(side, true, true, focused)).set_style(line);
    }
    // **The wall facing the page is a handle**: the whole column drags the
    // side wider or narrower ([`sidebar_border_at`]), and two `⣿` at its
    // middle, in the wall's own ink, say so without a word. Between the
    // corners only.
    for y in grip_rows(area) {
        if let Some(cell) = buf.cell_mut((inside, y)) {
            cell.set_symbol(BORDER_GRIP).set_style(line);
        }
    }
    let head = match focused {
        true => line.add_modifier(Modifier::BOLD),
        false => ground.fg(ink.quiet()),
    };
    if let Some(y) = floor {
        for x in (wall_a + step..wall_b).step_by(step as usize) {
            put_text(buf, x, y, wall_b, rule, line);
        }
        if let Some(cell) = buf.cell_mut((outside, y)) {
            cell.set_symbol(corner(side, false, false, focused)).set_style(line);
        }
        if let Some(cell) = buf.cell_mut((inside, y)) {
            cell.set_symbol(corner(side, false, true, focused)).set_style(line);
        }
        if focused {
            {
                // **底邊上寫着 `Tab` 走的次序。** 算出來的，
                // 不是寫死的：哪個視圖歸哪一欄使用者配得動。放不下就不寫——一行
                // 擠成半句的字比沒有字更難懂（同開關那一欄的號碼）。
                let at = from + 1;
                let names: Vec<String> = editor
                    .views_on(side)
                    .into_iter()
                    .map(|v| yumete_core::messages::say(Panel::from(v).tag(), &[]))
                    .collect();
                if !names.is_empty() && at < to {
                    // Warning: **放不下就截，不是不畫**：出廠 23 欄的邊欄裝不下整條
                    // 「Tab 文件 > 緩衝區 > 大綱 > 尋找」（31 格），而截成
                    // 「Tab 文件 > 緩衝…」照樣把那件要說的事說了——`Tab` 換的是
                    // 視圖。想看全的按 `w` 放寬。
                    // **分隔符不留空**，緊湊一些：` > ` 三格一個、三個就是九格，
                    // 而這一行本來就裝不下；`>` 一格，整行 29 → 23。
                    let says = format!("Tab {}", names.join(">"));
                    // With two-cell strokes one stroke of rule is kept before
                    // the corner: words ending on a stroke's blank would
                    // leave the rule short of it.
                    let end = match step {
                        1 => to,
                        _ => to.saturating_sub(step),
                    };
                    let room = end.saturating_sub(at) as usize;
                    put_text(buf, at, y, end, &elide(&says, room), line);
                }
            }
        }
    }
    // 正文那一塊：底邊之上。上邊留在裏面，它就是標題那一行。
    let mut room = area;
    if floor.is_some() {
        room.height -= 1;
    }
    put_text(buf, from + 1, area.y, to, name, head);
    let head_at = from + 1 + yumete_cjk::str_width(name) as u16;
    // On a stroke, so what a panel adds two cells on starts on one too.
    let head_at = head_at + head_at.saturating_sub(wall_a) % step;
    let floor_ink = line;
    Shell { from, to, head, head_at, area: room, floor, floor_ink, walls: (wall_a, wall_b), step }
}

/// **How close two presses must be to be one double click.** Terminals
/// report presses and never clicks, so the pairing is the editor's: the same
/// cell of the screen, within 400 ms — inside every desktop's default, and
/// longer than a hand takes to press twice on purpose.
const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(400);

/// Whether a press at (`column`, `row`) at `now` completes a double click
/// begun by `last`.
fn is_double_click(
    last: Option<(std::time::Instant, u16, u16)>,
    now: std::time::Instant,
    column: u16,
    row: u16,
) -> bool {
    last.is_some_and(|(at, c, r)| {
        c == column && r == row && now.saturating_duration_since(at) <= DOUBLE_CLICK
    })
}

/// 框的四個角。`top` 說上下，`inner` 說是不是朝着正文的那一邊。
///
/// `double` ＝ 有焦點那一圈。Warning: **雙線沒有圓角**——Unicode 裏就沒有這四個字
/// （`╔╗╚╝` 只有直角），所以有焦點的時候那一圈是方的，沒焦點是圓的。
fn corner(side: Side, top: bool, inner: bool, double: bool) -> &'static str {
    let left = match side {
        Side::Left => !inner,
        Side::Right => inner,
    };
    match (double, top, left) {
        (false, true, true) => "╭",
        (false, true, false) => "╮",
        (false, false, true) => "╰",
        (false, false, false) => "╯",
        (true, true, true) => "╔",
        (true, true, false) => "╗",
        (true, false, true) => "╚",
        (true, false, false) => "╝",
    }
}

/// [`sidebar_shell`] 交還給內容的那幾樣：能寫字的地方，以及標題那一行的樣式。
pub(crate) struct Shell {
    /// 留白那一格；字從 `from + 1` 起。
    from: u16,
    /// 正文能用到哪一欄（不含）。
    to: u16,
    /// **標題那一行的樣式**——上邊就是它，有焦點時金底深字。面板自己要在那一行
    /// 上再寫點什麼（根目錄名、命中數目）就用它。
    head: Style,
    /// 標題寫完之後的那一欄。面板自己的那句話從這裏加兩格空氣接上去。
    head_at: u16,
    /// 標題行加正文，**不含底邊**。
    area: Rect,
    /// **底邊在哪一行**，`None` ＝ 窗口矮到沒有底邊。
    ///
    /// 交出來是為了讓面板自己在上面寫「讀到第幾行」——那個數要先折過行纔算得
    /// 出來，而折多寬又要先有這個框，所以它只能在畫完之後補。
    floor: Option<u16>,
    /// 底邊那一行的墨：有焦點是金底，沒有是淡的橫線。
    floor_ink: Style,
    /// The two walls' columns, left one first.
    walls: (u16, u16),
    /// **How many cells one stroke of the frame takes** (`chrome::wall`): a
    /// stroke and the blank after it when ambiguous characters are wide.
    step: u16,
}

impl Shell {
    /// **Where words written over the top or bottom rule may start**: `x`,
    /// or the cell before it when that is where a stroke stands, so the words
    /// cover whole strokes (`chrome::on_the_rule`).
    fn on_the_rule(&self, x: u16) -> u16 {
        x - x.saturating_sub(self.walls.0) % self.step
    }

    /// **A rule from wall to wall on row `y`**, a tee at each end, its strokes
    /// on the same cells as the top rule's.
    fn rule_across(&self, buf: &mut ratatui::buffer::Buffer, y: u16, tee: (&str, &str), stroke: &str, style: Style) {
        let (a, b) = self.walls;
        put_text(buf, a, y, a + self.step, tee.0, style);
        let mut x = a + self.step;
        while x < b {
            put_text(buf, x, y, b, stroke, style);
            x += self.step;
        }
        put_text(buf, b, y, b + self.step, tee.1, style);
    }
}

/// **邊欄底邊：左端「讀到第幾行 / 共幾行」，右端「怎麽翻」。**
///
/// `at >= all` ＝ 整份都在眼前，兩頭都不寫——數字出現本身就是「還有沒露出來
/// 的」。和浮窗底邊逐字同形（`panel.rs`）。
///
/// Warning: **數字兩邊各留一格空氣。** 貼着角寫出來的是「╰8/11───」，讀起來像
/// 被擠出去的。
fn count_on_the_floor(frame: &mut Frame, shell: &Shell, at: usize, all: usize) {
    let (Some(y), true) = (shell.floor, at < all) else { return };
    let buf = frame.buffer_mut();
    put_text(buf, shell.from + 1, y, shell.to, &format!(" {at}/{all} "), shell.floor_ink);
    // 右端那一句：鍵在正文裏的時候那四個鍵照樣翻這一格（`scroll_the_float`），
    // 所以這一格也該說一聲怎麽翻。
    let paged = say!("info.page-it");
    let w = yumete_cjk::str_width(&paged) as u16;
    // 離角留一格，同浮窗那一份（`panel.rs` 的 `limit - w - 1`）。
    if shell.to > shell.from + 2 + shell.step + w {
        put_text(buf, shell.on_the_rule(shell.to - w - shell.step), y, shell.to, &paged, shell.floor_ink);
    }
}

/// **The sidebar's 百科 page** (#287): the entry the cursor is on, kept in
/// place. The name in 金, the breadcrumb set back, sub-headings in 金 at the
/// depth they have *within* the entry, and the global entries under 「全局」.
fn draw_wiki(frame: &mut Frame, editor: &Editor, config: &Config, side: Side, area: Rect) {
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    let text = ground.fg(ink.text());
    let head = ground.fg(ink.gold()).add_modifier(Modifier::BOLD);
    let quiet = ground.fg(ink.quiet());
    frame.render_widget(Clear, area);
    vertical::clear_wide_left_edge(frame.buffer_mut(), area);
    // Warning: **百科這一扇也有標題行。** 上邊框佔着那一行，所以它也得有一個名字——
    // 五扇面板都有，剩它一扇沒有就不整齊。
    let name = yumete_core::messages::say(Info::Wiki.tag(), &[]);
    let shell = sidebar_shell(frame, editor, ink, ground, side, area, &name);
    let (from, to) = (shell.from, shell.to);
    let buf = frame.buffer_mut();
    let mut area = shell.area;
    area.y += 1;
    area.height = area.height.saturating_sub(1);
    let from_x = from + 1;
    let bottom = area.y + area.height;
    let width = to.saturating_sub(from_x).max(1) as usize;
    // Warning: **走不到這裏了**（#426）：`draw_wiki` 只在 `info_now()` 答「百科」
    // 的時候纔叫得到，而那一句本身就要求 `wiki_here()` 有東西。留着當個兜底。
    let Some(view) = editor.wiki_here() else { return };
    // Warning: **`y` 是**這一條**裏的第幾行，不是屏幕的第幾行。** 屏幕那一行是
    // `area.y + y - scroll`——`scroll` 之前的照走不畫，這樣
    // 折行、表格、分隔綫的計算一個字都不用動，而 `j` 真的翻得動。
    let deep = bottom.saturating_sub(area.y) as usize;
    let mut scroll = editor.wiki_scroll_now().0;
    let mut rows: Vec<WikiRow> = Vec::new();
    // **走一趟，順手把底在哪帶回來。** 走完了就說明這一條
    // 的最後一行已經在眼前——這時候纔夾得出 `scroll` 的上限，而且正是需要夾的
    // 那一刻；沒走完就說明下面還有，本來也不用夾。`G` 存的是 `usize::MAX`，所以
    // 它走的是整條（一條兩萬行的詞條走一趟是二十毫秒，一次 `G` 一趟，不是一幀
    // 一趟）。
    let total = walk_wiki(&view, width, scroll, deep, &mut rows, head, quiet, text, ink);
    if let Some(total) = total {
        let last = total.saturating_sub(deep);
        if scroll > last {
            scroll = last;
            rows.clear();
            walk_wiki(&view, width, scroll, deep, &mut rows, head, quiet, text, ink);
        }
    }
    editor.set_wiki_scroll(scroll);
    for (y, row, style, inks) in rows {
        let y = area.y + (y - scroll) as u16;
        // **詞條是 Markdown，照 Markdown 畫**，`## 別名` 不許原樣躺在邊欄裏。
        //
        // Warning: **只有正文那一種行**。`walk_wiki` 也交標題行與分隔綫，那是面板
        // 自己的家具，各有各的墨色（同 `panel.rs` 裏那一條規矩）。
        match (inks, style == text) {
            (Some(inks), _) => put_inked(buf, from_x, y, to, &row, &inks, style),
            (None, true) => put_marked_text(buf, from_x, y, to, &row, style, ink),
            (None, false) => put_text(buf, from_x, y, to, &row, style),
        };
    }
    // **讀到第幾行 / 共幾行**，寫在底邊左端。
    //
    // Warning: **總數要再走一趟。** 上面那一趟走到屏幕滿了就停（那是它便宜的原
    // 因），所以它多半不知道總數。這一趟靠 `scroll = CAP、deep = 0` 空走：一行
    // 都不收，走過 `CAP` 行就放棄回 `None`——一條長到那個地步的詞條，每一幀重
    // 數一遍不值得，那時候就不寫數字。
    const CAP: usize = 5_000;
    let mut nothing = Vec::new();
    let all = total.or_else(|| walk_wiki(&view, width, CAP, 0, &mut nothing, head, quiet, text, ink));
    if let Some(all) = all {
        count_on_the_floor(frame, &shell, (scroll + deep).min(all), all);
    }
}

/// A screen row of the 百科 panel: which row, its words, its ink, and for a
/// line read as Markdown the ink of each character over that.
type WikiRow = (usize, String, Style, Option<Vec<Style>>);

/// **百科那一條攤成屏幕行**，把落在 `[scroll, scroll + deep)` 裏的收進 `rows`。
///
/// 回 `Some(總行數)` 當這一條走完了——也就是底已經在眼前；回 `None` 當它在夠了
/// 一頁的地方停下，那時候下面還有，總數既不知道也用不着。上限與畫的那一趟同一
/// 個，所以數一遍不比畫一遍貴。
#[allow(clippy::too_many_arguments)]
fn walk_wiki(
    view: &yumete_core::editor::WikiView<'_>,
    width: usize,
    scroll: usize,
    deep: usize,
    rows: &mut Vec<WikiRow>,
    head: Style,
    quiet: Style,
    text: Style,
    ink: crate::theme::Palette,
) -> Option<usize> {
    use yumete_core::editor::WikiLine;
    let stop = scroll.saturating_add(deep);
    let mut y = 0usize;
    // **The entry's own lines are Markdown, read whole and folded after**
    // (`marked_rows`). A line above the page that fits in one row is counted
    // without being read: its marks could only make it shorter.
    let read = |rows: &mut Vec<WikiRow>, y: &mut usize, s: &str| {
        if *y < scroll && yumete_cjk::str_width(s) <= width {
            *y += 1;
            return true;
        }
        for row in marked_rows(s, width, ink) {
            if *y >= stop {
                return false;
            }
            if *y >= scroll {
                rows.push((*y, row.text, text, Some(row.inks)));
            }
            *y += 1;
        }
        true
    };
    let line = |rows: &mut Vec<WikiRow>, y: &mut usize, s: &str, style: Style| {
        let chars: Vec<char> = s.chars().collect();
        for (a, b) in yumete_core::wrap::line_rows(s, width) {
            if *y >= stop {
                return false;
            }
            if *y >= scroll {
                let row: String = chars[a.min(chars.len())..b.min(chars.len())].iter().collect();
                rows.push((*y, row, style, None));
            }
            *y += 1;
        }
        true
    };
    let mixed = view.parts.iter().any(|p| p.global) && view.parts.iter().any(|p| !p.global);
    let mut global_said = false;
    for (i, part) in view.parts.iter().enumerate() {
        if i > 0 {
            y += 1;
            let mark = match mixed && part.global && !global_said {
                true => {
                    global_said = true;
                    format!("── {} ──", say!("wiki.global"))
                }
                false => "──".to_string(),
            };
            if !line(rows, &mut y, &mark, head) {
                return None;
            }
        }
        if !line(rows, &mut y, &view.name, head) {
            return None;
        }
        if !part.trail.is_empty() && !line(rows, &mut y, &part.trail.join(" › "), quiet) {
            return None;
        }
        y += 1;
        // **A table is drawn as a table here too.** Wrapped like prose a grid
        // stops being one — the tail of every row lands under the head of the
        // next — so, as in the float (`panel::table_rows`): lay it out at the
        // width there is, never wrap it, and cut what will not fit.
        let mut at = 0;
        let body: Vec<&str> = part
            .lines
            .iter()
            .map(|one| match one {
                WikiLine::Heading(_, title) => *title,
                WikiLine::Text(t) => *t,
            })
            .collect();
        while at < part.lines.len() {
            // Warning: **Stop at the foot of the page.** Walking on to the end
            // of the entry would wrap every one of its lines into row ranges it
            // then throws away — 20 ms a frame on a 20000-line entry.
            if y >= stop {
                return None;
            }
            let table = matches!(&part.lines[at], WikiLine::Text(t) if panel::is_table_row(t));
            if !table {
                let drawn = match &part.lines[at] {
                    WikiLine::Heading(depth, title) => {
                        line(rows, &mut y, &format!("{} {title}", "#".repeat(*depth)), head)
                    }
                    WikiLine::Text(t) => read(rows, &mut y, t),
                };
                if !drawn {
                    return None;
                }
                at += 1;
                continue;
            }
            let from = at;
            while at < part.lines.len()
                && matches!(&part.lines[at], WikiLine::Text(t) if panel::is_table_row(t))
            {
                at += 1;
            }
            for row in panel::table_rows(&body[from..at], width) {
                if y >= stop {
                    return None;
                }
                // 表格的行也照同一條規矩：`scroll` 之前的照走不畫。
                if y >= scroll {
                    rows.push((y, row, text, None));
                }
                y += 1;
            }
        }
    }
    Some(y)
}

/// **The search panel** — Feature #419.
///
/// A form above a list: what to look for, three switches, and what it found.
/// One line per hit, because a line of a novel is a paragraph — the context of
/// the highlighted one goes in the command row, which is the width of the
/// window instead of the width of a column.
/// Answers **where it put its caret**, when the keys are in one of its boxes.
///
/// Warning: The candidate panel has to stand under the caret it belongs to. It knew
/// about the command line's caret and the picker's, and fell back to the
/// *writing's* cursor for anything else — so typing 中文 into this panel's
/// query box drew the candidates halfway down the manuscript, nowhere near the
/// characters they were for.
fn draw_search(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    side: Side,
    area: Rect,
    scrolled: &mut usize,
) -> Option<Position> {
    use yumete_core::search_panel::Field;
    let find = editor.search();
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    let text = ground.fg(ink.text());
    let head = ground.fg(ink.gold()).add_modifier(Modifier::BOLD);
    let quiet = ground.fg(ink.quiet());
    let wrong = ground.fg(ink.mark());
    // **三檔底色，只鋪在打得了字的那一段上**：沒被選擇的時候是中間色，被選擇了
    // 是白色，insert 是全黑；三檔都只對可以輸入的部分起效，不包括前面的提示文字。
    //
    // 量出來的（墨香，`--shot --html`）：面板 81 檔 `#2B2C2E` 亮度 43.9，框
    // 90 檔 `#181A1D` 亮度 25.8，100 檔 `#03060A` 亮度 5.7。
    //
    // Warning: **「沒被選中」和「正在打字」不許是同一個顏色**，不然那三格看着一個樣，
    // 讀者分不出自己在不在插入模式。中間那一檔是 90（正好「介於面板底與黑之間」），
    // **打字那一檔**走到梯子的盡頭去。
    //
    // Warning: **不寫死黑色，走第 100 檔。** 梯子是 墨 → 紙 → 更主題色，淺色主題下
    // 第 100 檔是更淺的那一頭——「再離面板遠一步」是一個意思，不是兩個。
    let sunk = Style::default().bg(ink.sunken()).fg(ink.text());
    // **那三格都不鋪底色。**
    //
    // #447 要的是讓人知道這裏有個可以輸入的地方，而每一格前面都寫着
    // `位置:`/`搜:`/`換:`，底色會是第二重說法。
    //
    // 剩下三檔說的是**狀態**不是「這裏能打字」：打字全黑、整條選中
    // 反白、鍵在這一格畫一個塊光標。
    let keys_here = editor.panel_focus() == Some(side);
    // Whichever cell the keys are on is inked; the rest are quiet — the same
    // 「這裏」 the tree marks its row with, and it costs no colour.
    let on = Style::default().bg(ink.text()).fg(ink.paper());

    frame.render_widget(Clear, area);
    vertical::clear_wide_left_edge(frame.buffer_mut(), area);
    // **數目先算**：標題要給它讓地方。算在後面、畫在標題上面的話，80 欄下
    // `Find & Replace` 撞上 `204 hits`，屏幕上是 `Find & Replac204 hits`——
    // 三位數起每一次都撞。
    let (tally, style) = match (find.broken, editor.search_is_stale(), find.asked()) {
        // **正在走磁盤**：這一幀畫完，主循環就回頭把那一趟跑掉。
        _ if editor.is_scanning() => (say!("search.scanning"), head),
        (true, _, _) => (say!("search.bad-pattern"), wrong),
        (_, true, true) => (say!("search.enter-to-look"), head),
        (false, _, false) => (String::new(), quiet),
        // Warning: **半截的名單不許說「無結果」。** 零那一格最
        // 像「真的沒有」，而它恰恰不是——`cut` 要比數目先說話。
        // Warning: **寫錯了 glob 也不許說「無結果」**：那一趟
        // 連找都沒找，而狀態欄正說着這件事——標題不能反着說。
        (false, _, true) if find.bad_glob => (String::new(), quiet),
        // **還在找的時候是「N+結果」**（§5.93）。那個加號本來就說
        // 「這不是全部」——截斷和還没跑完是同一句話，而它跑着的時候數字一直在跳。
        // Warning: **它要排在「無結果」前面**，同 `cut` 那一條：剛按下去一條都還沒
        // 找到，而那一刻最不能說的就是「無結果」。
        (false, _, true) if editor.still_searching() => {
            (say!("search.hits-more", find.total), quiet)
        }
        (false, _, true) if find.total == 0 && !find.cut => (say!("search.none"), quiet),
        // **走到第幾處也寫在這裏**：`4/11`，不寫「第」「共」——那一格在標題右邊，
        // 字越少越好。
        (false, _, true) if find.nth_hit().is_some() && !find.cut => {
            (say!("search.nth-hit", find.nth_hit().unwrap_or(1), find.total), quiet)
        }
        // Warning: 英文分單複數，而中文不分：不然 `1 hits` 每搜一個獨一無二的詞就
        // 出現一次。兩則文案，中文那兩份寫得一模一樣。
        (false, _, true) if find.total == 1 && !find.cut => (say!("search.hits-one", 1), quiet),
        // **沒走完就停了，數目後面一個加號**（「21+结果」）。
        // 一張半截的清單看着和全部一個樣，而那一格是唯一說得出這件事的地方。
        (false, _, true) if find.cut => (say!("search.hits-more", find.total), quiet),
        (false, _, true) => (say!("search.hits", find.total), quiet),
    };
    // **轉圈不在這一行。** 這個數是畫在**上邊框**上的——轉圈不轉的時候那一格是
    // 「有底色的空白」，壓在 `═` 上看着像框缺了一口。它在「搜:」前面那一格（見下面
    // `draw_box` 那一段），那裏本來就是面板自己的底色，**什麼邏輯都不用加**。
    // **勾上「替換」之後，標題也要說出來**：`:replace` 開出來的面板比搜索多一整行
    // 和三個會改稿子的鍵，頂上不能仍舊只寫「搜索」。
    let name = match find.replacing {
        true => say!("label.panel.replace"),
        false => yumete_core::messages::say(Panel::Search.tag(), &[]),
    };
    // 標題讓到數目左邊一格為止；讓不下就截，截的是標題不是數目——數目是答案。
    let room = (area.width as usize).saturating_sub(yumete_cjk::str_width(&tally) + 4).max(2);
    let name = match yumete_cjk::str_width(&name) > room {
        false => name,
        true => {
            let mut kept = String::new();
            for g in yumete_cjk::graphemes(&name) {
                if yumete_cjk::str_width(&kept) + yumete_cjk::grapheme_width(g) > room {
                    break;
                }
                kept.push_str(g);
            }
            kept
        }
    };
    // **整扇面板，底邊那一行也算**——`shell.area` 是減掉底邊之後的那一塊，而
    // `PAN.INS` 下退後的是**整扇**，最下面那一行也淡化。
    let whole = area;
    let shell = sidebar_shell(frame, editor, ink, ground, side, area, &name);
    let (from, to, area) = (shell.from, shell.to, shell.area);
    let buf = frame.buffer_mut();
    let left = from + 1;
    // **The title says where it is looking.** One panel behaves two ways —
    // this file is searched as you type, a folder waits for `Enter` — and the
    // difference has to be on the screen (#419).
    // Spelled out rather than asked of `Where`, so the tags sit where the
    // messages test can see them (`messages.rs::said` reads `say!` calls).
    let place = match &find.scope {
        yumete_core::search_panel::Where::Buffer => say!("search.where.buffer"),
        yumete_core::search_panel::Where::Buffers => say!("search.where.buffers"),
        yumete_core::search_panel::Where::Working => say!("search.where.working"),
        yumete_core::search_panel::Where::Project => say!("search.where.project"),
        // 指定文件夾：說使用者打的那個名字；還沒打就說這一檔本身叫什麼。
        // 空着的時候寫一個真的名字，那一格纔看得出是四選一裏
        // 的一檔，而不是一個空盒子。
        yumete_core::search_panel::Where::Named(path) if path.as_os_str().is_empty() => {
            say!("search.where.named")
        }
        yumete_core::search_panel::Where::Named(path) => path.display().to_string(),
    };
    // **標題那一行就是「哪裏找」那一格。** 它畫在查詢框之上，
    // 所以 `k` 從框裏往上走第一個碰到的是它，`i` 進去改，Enter 落地。
    // Warning: 正在打字的時候畫的是**框裏的字**，不是算出來的名字：那一刻它是一個
    // 輸入框，不是一句說明。
    // Warning: **位置那一格不是輸入框**：它是四選一，`0` 換一
    // 檔，指定文件夾只能 `:search 某目錄` 進來。所以這裏畫的永遠是算出來的名字。
    let typing = editor.mode() == yumete_core::input::Mode::Field;
    let shown = place;
    // **The count, and nothing when nothing was asked.** `0 處` and 「not
    // asked yet」 are two different findings (#419).
    //
    // Warning: **算在標題之前**：「哪裏找」那一格鋪底色，而底色不許鋪到這個數目
    // 上面去，所以要先知道它有多寬。
    // Warning: **問編輯器，不是問面板**：正文改過之後名單就過期了，而那件事面板自己看
    // 不見（`Editor::search_is_stale`）。
    // **標題那一行只有面板的名字和右上角那個計數**；「位置」在下面一行，標題就是
    // 「高級搜索」。
    //
    // Warning: **那一行是框的上邊**：有焦點時是金色的框，而「位置」是一個
    // **能打字的格子**，格子靠底色說「這裏打得了字」——一塊深色壓在金框上，看着
    // 像畫壞了。在下面它和 `搜:`/`換:` 並排，三個格子一個樣子，`jk` 走的也
    // 正是這三格。
    if !tally.is_empty() {
        let w = yumete_cjk::str_width(&tally) as u16;
        // **這個數目也在上邊那一行，底色歸框管。**
        // Warning: **連字色一起換，不能只換底色**：「Enter 開找」那一檔本來是金字，金字
        // 落在金底上就沒有了；安靜那一檔的灰在金底上也讀不出來。壞了的那一檔留着
        // 朱——它要的就是刺眼。
        let style = match keys_here {
            true => {
                let fg = match style.fg == wrong.fg {
                    true => ink.mark(),
                    false => ink.paper(),
                };
                Style::default().bg(ink.gold()).fg(fg).add_modifier(style.add_modifier)
            }
            false => style,
        };
        put_text(buf, shell.on_the_rule(to.saturating_sub(w + shell.step)), area.y, to, &tally, style);
    }

    // The boxes. A caret where the keys are, and the whole of one inked when
    // it arrived selected — `空格 /` leaves it that way so one key does both.
    // Warning: **不畫上下兩道橫線**——沒什麼用，還能節約兩行。邊欄本來就窄，而那兩行
    // 說的事標題行與標籤已經說過了。
    let mut y = area.y + 1;
    let mut caret: Option<Position> = None;
    // **正在打字的那一格佔了哪幾格**——收尾的時候整扇面板退後，就它不退。
    //
    // Warning: **記的是那個框，不是那一行**：留整行的話，「搜: 」那個標籤和那一行
    // 兩頭的邊條照舊亮着——人要找的是「我在哪個框裏打字」，標籤不是框。
    let mut lit: Option<Rect> = None;
    // **標籤各佔各的寬，不補齊**：半角冒號＋一個半角空格跟着搜索框，四個搜索框
    // 都這樣。
    //
    // Warning: **補齊到同一寬是拿最寬那一個（「位置: 」）當尺**，於是「搜: 」後面白白
    // 空兩格——邊欄本來就窄，而那兩格每一行都在交。不補齊的代價是四個框不豎着
    // 對齊：「搜」「換」的框比「包含」「排除」的早兩格開始。這一條要的是把格子
    // 還給正文。
    let mut draw_box = |buf: &mut ratatui::buffer::Buffer, which: Field, tag: &str, what: &str, y: u16| {
        // **名字在格子外面**：三檔底色說的是「這裏打得了字」，
        // 而名字不是打得了字的地方，所以它留在面板自己的底色上。
        // Warning: **矮窗口裏走到頭就不畫。** `switch` 和 `draw_box` 各有這道閘：
        // 位置/包含/排除三格在最下面，10 到 12 行的窗口裏沒有閘它們就畫到
        // 「Tab 文件 > …」那一行上。
        if y >= area.y + area.height {
            return;
        }
        // **最左邊那兩欄歸號碼**：位置那一格畫 `0`，搜/換那兩格
        // 空着。三個格子和底下七個開關於是對在同一欄上。
        //
        // **走查還跑着的時候，「搜:」前面那一格轉一個圈。** 那一格是
        // 面板自己的底色（真空格），而且本來就是號碼那一欄（底下七個開關的
        // `1`…`7` 就在它正下方），所以不必為框線設計複雜的邏輯，轉與不轉都佔着，
        // 一個字都不會跳。
        if which == Field::Query {
            // **金的，和正下方那七個號碼同一個墨**，而且更醒目。
            // 它上下就是同一欄（見下面 `shortcut`），一欄裡兩種墨說不出別的事。
            let mark = spinner::frame(editor.searching_since());
            put_text(buf, left, y, to, mark, ground.fg(ink.gold()));
        }
        let tag_at = left + 2;
        put_text(buf, tag_at, y, to, tag, quiet);
        let box_at = tag_at + yumete_cjk::str_width(tag) as u16;
        if box_at >= to {
            return;
        }
        let room = (to - box_at) as usize;
        // **路徑留尾，名字留頭。** 一條路徑截掉前面還認得出
        // 是哪一個檔，所以那一種留尾；可位置那一格平常裝的是一個**名字**，留尾
        // 留出來的是「king directory」——讀着像打錯了字，不像被截斷。
        let keeps_the_tail = which != Field::Scope || find.naming();
        // ⚠️ **按格數裁，不是按字數。** `room` 是格子數，拿 `chars().count()` 跟它比、
        // 拿 `skip`/`take` 去切的話——一個漢字兩格，於是整整多出一倍：字被牆截掉
        // （`put_text` 不出聲），而 `box_in` 拿到的是**截短了的** `shown` 配上
        // **整條**的那個 caret，算出來的 `at` 越過了右牆，它就回 `None`——**光標
        // 當場消失**。
        //
        // 窗口要含住 caret：留尾那幾格是正在打字的，窗口貼着 caret 往左展；位置
        // 那一格裝的是名字，從頭展。
        let (shown, caret_in) = window_on(what, find.caret, room, keeps_the_tail);
        let here = find.field == which;
        // **Inked means 「the whole of this is selected」, not 「the keys are
        // here」.** While it is being typed into, the caret says where you
        // are — and a box drawn the same way whether or not `空格 /` had
        // selected its contents would hide what that selection is for.
        //
        // Warning: **鍵在這一格，底色照舊是中間那一檔**，只有光標所在的那個字反白，
        // 和正文 normal 時光標所在的那個字一樣。整條反白的話，那一格看着像被
        // 選中了一整段，而框裏其實站着一個光標——`hl` 挪的就是它。
        let style = match typing && here {
            true => sunk,
            false => text,
        };
        // **The whole row is painted, not just the characters.** A box with
        // one word in it and no ground behind it does not read as a box —
        // there is nothing to say where you may type or how much room there
        // is. Padded to the panel's width so the field has edges.
        let used = yumete_cjk::str_width(&shown);
        let filled = format!("{shown}{}", " ".repeat(room.saturating_sub(used)));
        put_text(buf, box_at, y, to, &filled, style);
        // **空框上寫一句灰的，說它要什麼**：點進去之後不許只剩一個空格子、命令行
        // 一個字的提示都沒有。灰的纔讀得出那是提示不是值——`shown` 有字的時候一個字
        // 都不畫。
        //
        // Warning: **搜那一格裏全是空格也算空。** `Search::asked`
        // 本來就 `trim` 過（一框空格不是一個問題），所以標題不寫數目、名單也空
        // 着；這一句若看 `is_empty`，提示那句話也不畫——**整扇面板一個字
        // 都不說**，而框裏那幾個空格看不見。打空格的人只會以為編輯器死了。
        //
        // 只有搜那一格這樣判。換那一格裏一串空格是**真的要換成空格**，拿提示蓋
        // 掉它就是說謊。
        let blank = match which {
            Field::Query => shown.trim().is_empty(),
            _ => shown.is_empty(),
        };
        if blank {
            // **記着的那個詞頂掉「要找什麼」**：兩句都是灰的、都寫
            // 在空框裏，而「上次搜的是這個」比「要找什麼」說得多——`Tab` 收它、
            // `Enter` 直接再找一次它。同 `/` 那一行。
            let asks = match which {
                Field::Scope => say!("search.ask.folder"),
                Field::Replace => say!("search.ask.replace"),
                // **包含/排除空着就空着。** 一句說得清寫法的話在
                // 這一欄裏放不下，截一半比不寫更糟。
                Field::Include | Field::Exclude => String::new(),
                _ => match find.ghost_now() {
                    "" => say!("search.ask.query"),
                    remembered => remembered.to_string(),
                },
            };
            // **提示只在打字的時候出現，而且比旁註還要淡。**
            //
            // Warning: **Normal 態下一個字都不畫。** 框裏站着一個方塊光標，它壓在提示
            // 的頭一個字上——於是提示看着和真有一個字一模一樣，都是反亮的。沒有光標
            // 可壓的時候（打字態是一根竪線）纔畫得出「這是提示」。
            //
            // Warning: **第 80 檔（`GUESS`），不是旁註那一檔。** 旁註是「讀它，只是它
            // 不是正文」；這一句要的是**看得見、可是一眼就知道那裏沒有字**，所以要
            // 更淡。四檔都畫出來比過（25/40/50/84），定的是 80。
            let hint = ink.at(yumete_config::rung::GUESS);
            // Warning: **只換字色，底色照舊是這一格的**：底色說的是「這裏打得了字」，
            // 提示字拿走它就等於把那句話擦了。
            // Warning: **只問模式，不問「鍵在不在這一格」。** 連帶把別的框的提示也關掉
            // 的話，填表單的時候「換成什麼」就沒了——而那句話正是在那一刻告訴你那一格
            // 是幹什麼的。壓住提示的是方塊光標，而方塊光標只在 Normal 態有；打字態是
            // 一根竪線，壓不住誰。
            if typing {
                put_text(buf, box_at, y, to, &asks, Style { fg: Some(hint), ..style });
            }
        }
        if here {
            let box_is = Rect::new(box_at, y, to.saturating_sub(box_at), 1);
            lit = Some(box_is);
            caret = box_in(buf, box_is, &shown, caret_in, typing, ink);
        }
    };
    draw_box(buf, Field::Query, &say!("search.label.query"), &find.query, y);
    // **The replace row is only there when it is meant to be** — `:search` is
    // for looking, `:replace` for changing, and `r`/`R` are live only here.
    if find.replacing {
        y += 1;
        draw_box(buf, Field::Replace, &say!("search.label.replace"), &find.replace, y);
    }
    // The switches. 大小寫 is three ways, not a tick, so it says which one.
    let tick = |on: bool| match on {
        true => "[x]",
        false => "[ ]",
    };
    // **One switch to a row.** Sharing a row — 正則 on the left, 完整匹配
    // pushed to the right edge — would make the second one simply not appear
    // in a narrow panel, because there is no room for it at the right and
    // nowhere else for it to go. Three rows, always all three.
    // Warning: **模糊 stands in place of the two pattern switches**, and says so by
    // drawing them quiet: 正則 is a *shape* and 完整匹配 is a word boundary,
    // and neither means anything when the question is 「差不多是這幾個字」.
    // 大小寫 still applies, so it is not dimmed.
    // Warning: **開關那幾行不認「鍵在不在這一格上」**：光標走不上去，
    // 按 `1`–`5`。所以它們只有「亮着」和「畫灰」兩種樣子。
    // Spelled out rather than asked of `Case`, so the tags sit where the
    // messages test can see them: it reads `say!` calls, and a tag returned
    // from a `match` is a tag nobody can find (`messages.rs::said`).
    let which = match find.case {
        yumete_core::search_panel::Case::Smart => say!("search.case.smart"),
        yumete_core::search_panel::Case::Sensitive => say!("search.case.sensitive"),
        yumete_core::search_panel::Case::Insensitive => say!("search.case.insensitive"),
    };
    // **大小寫 wears the same brackets as the ticks**: `[智能] 大小寫`, so the
    // reader knows it toggles with a space like the other options. 它是三態，所以
    // 括號裏裝的是狀態的名字而不是一個叉——可它**和別的一樣用方框**，於是四行讀成
    // 同一族。
    //
    // Warning: **方框不自成一欄。** 那一欄的寬度若按最長的狀態名量出來，「智能大小寫」
    // 這樣一個狀態會把每一行的名字都往右推六格，24 格的面板當場出界。方框跟在名字
    // 後面，長狀態名只佔自己那一行。
    // **每一行寫着按哪個號。** 號就是**行的次序**，從上往下數，所以讀者數行就
    // 行，不用記一張表。
    //
    // Warning: **號碼在最左邊。** 名字後面自成一欄的話，那一欄還是量出來的，而英文
    // 界面的名字比中文長三成，於是**窄到 118 欄那一列就整個出了界**：屏幕上只剩
    // 七行 `[ ] regex`，而鍵位行照樣寫着「1–7 開關」。左邊那一欄不會出界，號碼與它
    // 說明的那一行也貼得最近。
    let shortcut = ground.fg(ink.gold());
    let bottom = area.y + area.height;
    let switch = |buf: &mut ratatui::buffer::Buffer, y: u16, box_text: &str, label: &str, nth: usize, style: Style| {
        // Warning: **矮窗口裏走到頭就不畫**：`area` 已經扣掉了底邊那一行，而開關是按固定
        // 的行距往下排的，不擋着就會畫到框上去（14 行的窗口裏「替換」壓在
        // 「Tab 文件 > …」上）。
        if y >= bottom {
            return;
        }
        put_text(buf, left, y, to, &nth.to_string(), shortcut);
        // **方框在名字後面**：方框自成一欄、寬度按最長的那個狀態名量出來的話，
        // 一個「智能大小寫」把每一行的名字都往右推六格，面板當場出界。
        // Warning: **放不下就加省略號，別直接切掉**（候選面板也是同一條，
        // `draw_panel_rows`）。`put_text` 到了邊上一聲不吭地剪斷：
        // 80 欄的英文面板上「Chinese [glyphs+pinyin]」會畫成「Chinese [glyphs+piny」
        // ——讀着像拼錯了字，不像被截斷；更糟的是「whole word (Latin)」把**方框
        // 整個**切掉，按 `4` 屏幕上什麼都不變。
        let line = format!("{label} {box_text}");
        let room = to.saturating_sub(left + 2) as usize;
        put_text(buf, left + 2, y, to, &crate::elide(&line, room), style);
    };
    let y = y + 1;
    switch(buf, y, &format!("[{which}]"), &say!("search.case"), 1, text);
    // **中文匹配：簡繁異體與拼音合成一行。** 四態，方框裏列開着
    // 的那幾個。Warning: **兩者都不會失效**（`glyphs::widen_pattern` 與
    // `nearby` 的字形折疊），所以這一行不必畫灰，也沒有半句是假的。
    let y = y + 1;
    let mut chinese: Vec<String> = Vec::new();
    if find.glyphs {
        chinese.push(say!("search.chinese.glyphs"));
    }
    if find.pinyin {
        chinese.push(say!("search.chinese.pinyin"));
    }
    let chinese = match chinese.is_empty() {
        true => " ".to_string(),
        false => chinese.join("+"),
    };
    switch(buf, y, &format!("[{chinese}]"), &say!("search.chinese"), 2, text);
    // **匹配模式：字面/正則/模糊，三選一。** 不是兩個獨立的勾：那樣「兩個都關」
    // 纔是默認——那一檔沒有名字，只能從兩個空方框去推。
    let y = y + 1;
    let how = match (find.regex, find.fuzzy) {
        (true, _) => say!("search.matching.regex"),
        (false, true) => say!("search.matching.fuzzy"),
        (false, false) => say!("search.matching.plain"),
    };
    switch(buf, y, &format!("[{how}]"), &say!("search.matching"), 3, text);
    // **西文整詞不併進匹配模式**：它和正則疊得起來（`\b式子\b`），只和模糊互斥。
    // Warning: **模糊底下畫灰，位子留着**——不畫的話底下每一行都往上跳一格，而「跳」
    // 是這個面板最不該有的東西：讀者的眼睛正落在某一行上。
    let y = y + 1;
    let whole_cell = match find.fuzzy {
        true => quiet,
        false => text,
    };
    switch(buf, y, tick(find.whole), &say!("search.whole"), 4, whole_cell);
    // **替換是一行三態**，一行裏輪轉：關 → 字面替換 → 智能大小寫。不分兩行，
    // 第二行只在勾上之後纔畫得出來的那種。
    let y = y + 1;
    let swap = match (find.replacing, find.preserve_case) {
        (false, _) => say!("search.replace.off"),
        (true, false) => say!("search.replace.literal"),
        (true, true) => say!("search.replace.smart"),
    };
    switch(buf, y, &format!("[{swap}]"), &say!("search.replacing"), 5, text);
    let mut y = y;

    // **「搜哪裏、搜哪些」四格，攢在最下面**，位置在「包含和排除」上方：位置說的
    // 是範圍，和底下三格是一夥的。
    y += 1;
    draw_box(buf, Field::Scope, &say!("search.label.scope"), &shown, y);
    // Warning: **號碼和框分開畫，所以也要分開攔**：`draw_box`
    // 在矮窗口裏讓開了，而這個金色的 `6` 若照畫，就蓋在「Tab 文件 > …」的 `T` 上。
    if y < area.y + area.height {
        put_text(buf, left, y, to, "6", ground.fg(ink.gold()));
    }
    // Warning: **範圍不走磁碟的時候，底下三行整行不畫**，不是畫灰：灰着的三行佔着
    // 結果列表的位子，說的又是「這裏什麼都做不了」。本文件與緩衝區是一張現成的表，
    // 按路徑篩它沒有意思。
    if find.on_disk() {
        y += 1;
        draw_box(buf, Field::Include, &say!("search.label.include"), &find.include, y);
        y += 1;
        draw_box(buf, Field::Exclude, &say!("search.label.exclude"), &find.exclude, y);
        y += 1;
        // **方框裏列「不搜哪些」。**
        // 所以它和上面幾行反着讀：方框空了纔是「全都搜」。存着的那個布爾沒有翻
        // ——它記的是「走查要不要收隱藏和忽略」，走查那一層要的就是這個意思。
        let skipped = match (find.hidden, find.ignored) {
            (false, false) => say!("search.hidden.what"),
            (false, true) => say!("search.hidden.what.hidden"),
            (true, false) => say!("search.hidden.what.ignored"),
            (true, true) => say!("search.hidden.what.nothing"),
        };
        switch(buf, y, &format!("[{skipped}]"), &say!("search.hidden"), 7, text);
    }

    // Warning: **名單這一段用帶標籤的塊包着，不是直接 `return`。**
    // 它裏面有兩處「擺不下就不畫了」，而收尾那一段（`PAN.INS` 下整扇面板退後）
    // 排在它後面——直接返回就把退後一起跳過了，於是**矮窗口下按 `空格 /` 什麼都
    // 不變暗**（10 行的窗口看得出，24 行的看不出來）。
    'list: {
    // **開關和名單之間畫一道雙橫線。** 那一行本來就是空着的
    // ——一道線不多佔地方，而它把「設定」和「找到了什麼」分成兩塊。
    //
    // Warning: **從牆畫到牆，兩頭是丁字**，和兩邊豎線相連。接頭跟着邊框的粗細走，
    // 墨色也跟着它——`shell.floor_ink` 就是邊框那一筆，所以有焦點時這幾道線一起是
    // 金的。
    //
    // **橫筆也跟着**：沒焦點時是單線，當且僅當這一區有焦點時纔是金色雙線。
    // 「單豎、雙橫」（`╞═╡`）的話，一道雙橫線在一圈單線框裏，看着還是在喊人。
    let rule = shell.floor_ink;
    let (tee, stroke) = match editor.panel_focus() == Some(side) {
        true => (("╠", "╣"), "═"),
        false => (("├", "┤"), "─"),
    };
    let rule_across = |buf: &mut ratatui::buffer::Buffer, y: u16| {
        // Warning: **擋在內容區的邊上，不是整扇面板的邊上。** `area` 已經減掉了底邊
        // 那一行，而底邊上寫着 `Tab 文件>…`——拿整扇面板的高度當閘，14 行的窗口
        // 裏這一道線就畫到那一行上，把它整條蓋掉。同 `draw_box`。
        if y >= area.y + area.height {
            return;
        }
        shell.rule_across(buf, y, tee, stroke, rule);
    };
    rule_across(buf, y + 1);
    // What it found. Quiet when the pattern is broken: these are the answer to
    // what the box held a keystroke ago, not to what it holds now.
    let top = y + 2;
    let mut room = (area.y + area.height).saturating_sub(top) as usize;
    if room == 0 {
        break 'list;
    }
    // **走查走到哪了，在最底下**（§5.101）：給人一個「搜索還在後台進行」的信號——
    // 一個 `-uu` 開着的大資料夾頭一處命中可以在一分鐘開外，面板在那一分鐘裏不能
    // 只有一個不動的 `0+結果`。
    //
    // 它先跟名單要行（同「換後」那一塊），而名單矮下來的時候它第一個讓位：名單
    // 纔是主體。走完就收，不留一行說廢話——標題上那個數目已經說了結果。
    let going = editor
        .still_searching()
        .then(|| editor.search_progress())
        .filter(|(_, at)| !at.is_empty());
    let going_rows = match going.is_some() && room >= 5 {
        true => 2usize,
        false => 0,
    };
    room = room.saturating_sub(going_rows);
    // **「換後」那一塊，在名單底下。** 它先跟名單要行，所以要在
    // 走名單之前算——名單有多少行，看它拿走幾行。
    //
    // Warning: **名單至少留三行。** 名單纔是主體；面板矮的時候先壓這一塊。
    let after = editor.replace_preview().filter(|_| find.field == Field::Results);
    let wide = to.saturating_sub(left) as usize;
    let mut after_rows = 0usize;
    if let Some((prose, mark, now)) = &after {
        // 要幾行：上下文加換上去的那一段，按這一欄的寬度折出來的行數，外加一行
        // 標題。上限是面板的三分之一。
        let asked = 1 + preview_lines(prose, mark, now, wide).len();
        let cap = ((area.height as usize) / 3).max(2);
        after_rows = asked.min(cap).min(room.saturating_sub(3));
    }
    room = room.saturating_sub(after_rows);
    if room == 0 {
        break 'list;
    }
    let rows = find.rows();
    // **行號那一欄，按真的用得上的寬度**，不寫死五格——一份三百行的稿子不必讓出
    // 五格來擺一個「7」。
    // Warning: **一次量遍整張單子**，不是逐行算：幾個檔的命中混在一起，欄要對得齊，
    // 摘出來的正文纔會從同一欄起。
    let numbered = find
        .hits
        .iter()
        .map(|h| (h.line + 1).to_string().chars().count())
        .max()
        .unwrap_or(1);
    let first = window_start(*scrolled, find.selected, room, rows.len());
    *scrolled = first;
    for slot in 0..room.min(rows.len().saturating_sub(first)) {
        let i = first + slot;
        let y = top + slot as u16;
        let picked = i == find.selected && !find.broken;
        let inked = picked && keys_here && find.field == Field::Results;
        if inked {
            // 同文件樹那一條：`from` 是外面那一堵牆，別抹它。
            for x in from + 1..to {
                if let Some(c) = buf.cell_mut((x, y)) {
                    c.set_symbol(" ").set_style(on);
                }
            }
        }
        let (line, plain) = match &rows[i] {
            // A file, with the mark the tree and the outline already use for
            // 「there is more under this」.
            yumete_core::search_panel::Row::File { path, hits, folded, .. } => {
                // Warning: **The path is cut from the left, and the count is never
                // cut at all.** Drawn as one string and truncated the usual
                // way, a 項目 search over this repo would give five rows all
                // reading 「▾ crates/yumete-core」 — same mark, same text, no
                // count — for five different files. What identifies a path is
                // its tail, so that is the half that is kept, and the count is
                // measured out of the room first.
                let mark = if *folded { "▸" } else { "▾" };
                let tally = format!("  {hits}");
                let room = to.saturating_sub(left) as usize;
                let for_path = room
                    .saturating_sub(yumete_cjk::str_width(mark) + 1)
                    .saturating_sub(yumete_cjk::str_width(&tally));
                let shown = elide_head(&path.display().to_string(), for_path);
                (format!("{mark} {shown}{tally}"), head)
            }
            yumete_core::search_panel::Row::Hit(at) => {
                let hit = &find.hits[*at];
                // Warning: **不縮進。** 檔名那一行自己就帶着 `▾`/`▸`、又是金色粗體，
                // 看顏色就知道什麼是文件、什麼是具體的搜索結果，縮進會是第三重說法，
                // 白佔幾格。本檔與跨檔用同一種畫法。
                (
                    format!("{:>numbered$}  ", hit.line + 1),
                    text,
                )
            }
        };
        let style = match (find.broken, inked) {
            (true, _) => quiet,
            (false, true) => on,
            (false, false) => plain,
        };
        put_text(buf, left, y, to, &line, style);
        // **命中那一行圍着命中截，命中本身反白**：一行上兩處命中不許出現兩條
        // 一模一樣的行，你站着的那一處也不許落在截斷線外面。
        //
        // 摘要是圍着命中摘的（`AROUND`），而接在行號後面一路畫到面板右邊硬截的話，
        // **截的那一刀是從左邊數的**，摘要的右半截掉哪兒算哪兒。所以把剩下的寬度
        // 交給 `fit_around`，它按顯示寬度往兩邊長，命中落在中間。
        if let yumete_core::search_panel::Row::Hit(at) = &rows[i] {
            let hit = &find.hits[*at];
            let mut x = left + yumete_cjk::str_width(&line) as u16;
            let room = to.saturating_sub(x) as usize;
            let (before, lit, after) = fit_around(&hit.excerpt, hit.mark.clone(), room);
            let mut ink_it = |text: &str, style: Style, x: &mut u16| {
                put_text(buf, *x, y, to, text, style);
                *x += yumete_cjk::str_width(text) as u16;
            };
            ink_it(&before, style, &mut x);
            // 整行反白的時候命中不能再反一次——反的反就是不反了。
            let hot = match inked {
                true => style,
                false => style.add_modifier(Modifier::REVERSED),
            };
            ink_it(&lit, hot, &mut x);
            ink_it(&after, style, &mut x);
        }
    }

    // **「換後」那一塊。** 名單底下自己一塊地方，畫的是「這一處
    // 換完長什麼樣」：上下文只印一遍，變的那一段出現兩次——換下來的朱加刪除線，
    // 換上去的綠。
    //
    // Warning: **上面一道雙橫線，名字是「替換預覽」。** 查詢框不夾橫線，可這一道分的
    // 是**結果和預覽**——兩塊都滿着的時候光靠朱和綠認不出界在哪裏。線上寫着名字，
    // 同面板自己的標題。
    //
    // Warning: **刪除線不是所有終端都畫得出來**，所以朱那個顏色也得說一遍——同
    // Markdown 的 `~~刪除線~~`（`Kind::Strike`），那裏的註釋寫的是同一件事。
    if after_rows > 0 {
        // Warning: `prose`，不叫 `text`——那個名字在這一支裏是正文那一檔的樣式。
        if let Some((prose, mark, now)) = &after {
            let head = area.y + area.height - (after_rows + going_rows) as u16;
            let name = say!("search.after");
            // 線先鋪滿、名字再壓上去，兩頭的丁字和上面那一道同一支。
            rule_across(buf, head);
            put_text(buf, left, head, to, &name, quiet);
            let gone = ground.fg(ink.mark()).add_modifier(Modifier::CROSSED_OUT);
            let come = ground.fg(ink.green());
            for (slot, row) in preview_lines(prose, mark, now, wide)
                .into_iter()
                .take(after_rows.saturating_sub(1))
                .enumerate()
            {
                let y = head + 1 + slot as u16;
                let mut x = left;
                for (part, which) in row {
                    let style = match which {
                        Part::Gone => gone,
                        Part::Come => come,
                        Part::Same => text,
                    };
                    put_text(buf, x, y, to, &part, style);
                    x += yumete_cjk::str_width(&part) as u16;
                }
            }
        }
    }
    // 一道線，底下一行字。路徑從**左邊**摺，留住檔名——那是「走到哪了」裏唯一
    // 認得出來的一半（`elide_head`，邊欄那張單子摺的也是它）。
    if going_rows > 0 {
        if let Some((looked, at)) = &going {
            let head = area.y + area.height - going_rows as u16;
            rule_across(buf, head);
            let counted = looked.to_string();
            // 留給路徑的寬度：整行減掉文案裏除路徑以外的那些字。
            let bare = say!("search.progress", counted, "");
            let room = wide.saturating_sub(yumete_cjk::str_width(&bare));
            let line = say!("search.progress", counted, elide_head(at, room.max(8)));
            put_text(buf, left, head + 1, to, &elide(&line, wide), quiet);
        }
    }
    // **`PAN.INS` 下，整扇面板退後一步，只剩正在打字的那一行亮着**：把左邊欄中
    // 除了輸入框外的其他字灰掉，人就立馬知道自己在 insert 模式。
    //
    // 走的是挑選器開着時正文退後的同一支 [`stand_back`]——那裏是突出浮着的挑選器，
    // 這裏問的是同一件事，只是浮着的那一塊換成了一個輸入框。
    //
    } // 'list
    // Warning: **亮着的是「正在打字的那一格」，不一定是查詢框**——這扇面板有四個框
    // （查詢/換成/包含/排除），在「包含」裏打字就該是「包含」那一行亮着。
    if editor.mode() == Mode::Field {
        let rows = |from: u16, upto: u16| match upto > from {
            true => Some(Rect::new(whole.x, from, whole.width, upto - from)),
            false => None,
        };
        let cells = |from: u16, upto: u16, y: u16| match upto > from {
            true => Some(Rect::new(from, y, upto - from, 1)),
            false => None,
        };
        let bottom = whole.y + whole.height;
        let right = whole.x + whole.width;
        // 亮着那個框的上面、下面，加上同一行裏它左右兩頭——那一行的標籤和邊條
        // 都在這兩截裏。
        let parts = match lit {
            Some(box_is) => [
                rows(whole.y, box_is.y),
                rows(box_is.y + 1, bottom),
                cells(whole.x, box_is.x, box_is.y),
                cells(box_is.x + box_is.width, right, box_is.y),
            ],
            None => [rows(whole.y, bottom), None, None, None],
        };
        for part in parts.into_iter().flatten() {
            stand_back(frame, ink, part);
        }
    }
    caret
}

/// 「換後」那一塊裏，一小段字是什麼身份。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// 上下文，兩邊一樣的那些字。
    Same,
    /// 換下來的那一段。
    Gone,
    /// 換上去的那一段。
    Come,
}

/// **把「換後」那一塊折成幾行**，每行是若干小段，各帶身份。
///
/// 上下文只印一遍，變的那一段印兩次（先舊後新）——上下文兩邊一模一樣，印兩遍等
/// 於把最稀缺的東西（窄面板的行數）花在重複上，而舊新挨着，眼睛直接對比。
///
/// 按**顯示寬度**折，漢字不許劈成兩半。
fn preview_lines(
    text: &str,
    mark: &std::ops::Range<usize>,
    now: &str,
    wide: usize,
) -> Vec<Vec<(String, Part)>> {
    if wide == 0 {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let cut = |a: usize, b: usize| -> String {
        chars[a.min(chars.len())..b.min(chars.len())].iter().collect()
    };
    let pieces = [
        (cut(0, mark.start), Part::Same),
        (cut(mark.start, mark.end), Part::Gone),
        (now.to_string(), Part::Come),
        (cut(mark.end, chars.len()), Part::Same),
    ];
    let mut rows: Vec<Vec<(String, Part)>> = vec![Vec::new()];
    let mut used = 0usize;
    for (piece, which) in pieces {
        let mut run = String::new();
        // Warning: **字簇，不是 `char`**（#422）：折在 `Warning: ` 和 VS16 中間，上一行留一個一格
        // 寬的 `Warning: `、下一行開頭是一個沒人要的 VS16——而「換後」那一塊正是要一眼看清
        // 換了什麼的地方。
        for g in yumete_cjk::graphemes(&piece) {
            let w = yumete_cjk::grapheme_width(g);
            if used + w > wide {
                if !run.is_empty() {
                    rows.last_mut().expect("一行總是有的").push((run.clone(), which));
                    run.clear();
                }
                rows.push(Vec::new());
                used = 0;
            }
            run.push_str(g);
            used += w;
        }
        if !run.is_empty() {
            rows.last_mut().expect("一行總是有的").push((run, which));
        }
    }
    rows.retain(|row| !row.is_empty());
    rows
}

/// **The 字典, in the bottom layer of a slot** — Feature #215, #293.
///
/// A list of 名/值 pairs with no indent and no marks: they are lined up into
/// columns already, and a narrow slot has no cells to spend on decorating
/// them. Nothing is highlighted either — nothing here is chosen, only read —
/// so what says the keys are in it is the title, inked.
fn draw_dictionary(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    side: Side,
    area: Rect,
    // **這一份是文檔而不是字典**：文檔與診斷要折行，而且它們的
    // 名字是各自那扇面板的名字。
    docs: bool,
    // **照不照 Markdown 畫**，和 `docs` 是兩格：診斷是編譯器的話，不是 Markdown；
    // 而文檔照不照 Markdown 畫是**服務器自己說的**（`MarkupContent.kind`），浮窗
    // 和邊欄兩頭都問它。
    marked: bool,
) {
    if area.width < 3 || area.height == 0 {
        return;
    }
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    let text = ground.fg(ink.text());
    let head = ground.fg(ink.gold()).add_modifier(Modifier::BOLD);

    frame.render_widget(Clear, area);
    vertical::clear_wide_left_edge(frame.buffer_mut(), area);
    // Warning: **標題不反白**：上邊框就是這一行，有焦點時整行
    // 是金的，再單獨反白一次是同一句話說兩遍。
    // Warning: **hover 那一份的名字就是它那扇面板的名字**：它是一扇自己的面板
    // （`Panel::Docs`/「文檔」），浮着和進邊欄是同一件東西的
    // 兩個去處，不該有兩個名字。
    let name = match editor.info_in_this_sidebar(side) {
        Some(one) => yumete_core::messages::say(one.tag(), &[]),
        None => yumete_core::messages::say(Panel::Info.tag(), &[]),
    };
    let shell = sidebar_shell(frame, editor, ink, ground, side, area, &name);
    let (from, to, area) = (shell.from, shell.to, shell.area);

    let rows = editor.info_rows(side);
    // **邊欄窄，服務器說的話長，所以折行**，不然很多信息顯示不出來。
    //
    // Warning: **折在畫的這一頭，不在核心那一頭**：折多寬看這一欄此刻多寬，而寬度是
    // 使用者拖得動的（`空格 w` 四檔）。折完之後 `jk` 走的是**看得見的行**，這也
    // 正是讀一段長文字時想要的。
    // The ink Markdown gives each character of a row, for the rows read as
    // Markdown.
    let mut inks: Vec<Vec<Style>> = Vec::new();
    let rows = match (docs, marked) {
        // **What the server wrote as Markdown is read whole and folded
        // after** (`marked_rows`), as in the float.
        (true, true) => {
            let width = to.saturating_sub(from + 1).max(1) as usize;
            let mut folded = Vec::new();
            // A row of the answer is a line of its text, so the code lines
            // are found by the row's number.
            let code = editor.hover_code();
            for (n, row) in rows.into_iter().enumerate() {
                for read in read_rows(&row.name, width, ink, code.iter().find(|c| c.line == n), None) {
                    inks.push(read.inks);
                    folded.push(yumete_core::sidebar::Row { name: read.text, marks: Vec::new(), ..row.clone() });
                }
            }
            folded
        }
        (true, false) => {
            let width = to.saturating_sub(from + 1).max(1) as usize;
            rows.into_iter()
                .flat_map(|row| {
                    let folded = match row.name.trim().is_empty() {
                        // 空行是段落之間的氣口，折行器會把它吃掉。
                        true => vec![String::new()],
                        false => wrap_to(&row.name, width),
                    };
                    // **改過的那幾段跟着折**：一段跨兩行就在兩行
                    // 上各畫一半。別的面板沒有記號，這一步對它們是空轉。
                    let mut at = 0usize;
                    folded
                        .into_iter()
                        .map(move |name| {
                            let (from, to) = (at, at + name.len());
                            at = to;
                            let marks = row
                                .marks
                                .iter()
                                .filter(|span| span.start < to && span.end > from)
                                .map(|span| span.start.max(from) - from..span.end.min(to) - from)
                                .collect();
                            yumete_core::sidebar::Row { name, marks, ..row.clone() }
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        }
        (false, _) => rows,
    };
    let visible = (area.height as usize).saturating_sub(1);
    let first = editor
        .panel_scroll()
        .min(rows.len().saturating_sub(visible.max(1)));
    // 讀到第幾行，寫在底邊左端——折過行之後纔算得出，所以補在這裏。
    count_on_the_floor(frame, &shell, (first + visible).min(rows.len()), rows.len());
    let buf = frame.buffer_mut();
    for slot in 0..visible.min(rows.len().saturating_sub(first)) {
        let row = &rows[first + slot];
        // **整行鋪一層淡底**——改動那一格，色與 `:git-diff` 同一套。
        //
        // Warning: **走 `washed`，不走 `short_wash`。**
        // 響度由面積定：一整行是 1.08–1.12，幾個字纔是 3:1。浮窗那一頭也是
        // 這麽畫的（`panel.rs` 那段註釋量過），拿幾個字那一檔鋪一整行的話，
        // 同一份 diff 在兩處兩個響度。
        let style = match row.wash {
            Some(yumete_core::sidebar::Wash::Gone) => {
                text.bg(ink.washed(crate::theme::Accent::Mark))
            }
            Some(yumete_core::sidebar::Wash::Added) => {
                text.bg(ink.washed(crate::theme::Accent::Green))
            }
            None if row.is_dir => head,
            None => text,
        };
        let y = area.y + 1 + slot as u16;
        // Warning: **服務器送的是 Markdown，邊欄裏也照 Markdown 畫**——和浮窗裏那一份
        // 一個字不差。走的是正文用的那一支墨色表。
        match marked {
            true => {
                let inks = inks.get(first + slot).map(Vec::as_slice).unwrap_or_default();
                put_inked(buf, from + 1, y, to, &row.name, inks, style);
            }
            // 字典那一份不是 Markdown——它是拆分與編碼，一個 `*` 就是一個 `*`。
            //
            // **切了就說一聲。** 文檔那一份折行，字典這一份是兩欄
            // 對齊的，折行會把值排到名字底下去——所以它硬切。硬切不留記
            // 號的話，「讀音　nà_nā_nuó_nuò_」看着就是一條讀完了的答案，而它
            // 後面還有。`clip` 是浮窗切標題用的那一支，連「…」在寬字體下佔兩
            // 格這件事也一起算過了。
            false => {
                let room = to.saturating_sub(from + 1) as usize;
                // **鋪底色就鋪整行**：半行底色讀起來是兩塊東西，而
                // 這一行說的是「這一整行是刪掉的／新添的」。
                let shown = match row.wash.is_some() {
                    true => {
                        let cut = elide(&row.name, room);
                        let wide = yumete_cjk::str_width(&cut);
                        format!("{cut}{}", " ".repeat(room.saturating_sub(wide)))
                    }
                    false => elide(&row.name, room),
                };
                put_text(buf, from + 1, y, to, &shown, style);
                // **真改掉的那幾段再蓋一遍，底重一檔**——和浮窗
                // 那一頭逐格相同（`panel.rs` 的 `Body::Tinted`）。只鋪整行那一層
                // 的話，說得出「這一稿」說不出「改了哪幾個字」。
                if let Some(accent) = match row.wash {
                    Some(yumete_core::sidebar::Wash::Gone) => Some(crate::theme::Accent::Mark),
                    Some(yumete_core::sidebar::Wash::Added) => Some(crate::theme::Accent::Green),
                    None => None,
                } {
                    let strong = style.bg(ink.vcs(accent));
                    for at in &row.marks {
                        let (Some(before), Some(text)) =
                            (row.name.get(..at.start), row.name.get(at.clone()))
                        else {
                            continue;
                        };
                        let x = from + 1 + yumete_cjk::str_width(before) as u16;
                        put_text(buf, x, y, to, text, strong);
                    }
                }
            }
        };
    }
}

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
fn stand_back(frame: &mut Frame, ink: crate::theme::Palette, area: Rect) {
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
    let Color::Rgb(pr, pg, pb) = ink.paper() else { return };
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
fn picker_height(area: Rect) -> u16 {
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
fn picker_box(area: Rect) -> Option<(u16, u16)> {
    let rows = picker_height(area);
    let wide = (area.width * 9 / 10).clamp(24, 200).min(area.width.saturating_sub(2));
    (wide >= 8 && rows <= area.height).then_some((wide, rows))
}

/// **The widest picker box drawn without its preview**: helix's
/// `MIN_AREA_WIDTH_FOR_PREVIEW` (`ui/picker.rs`), so the list of a
/// picker in an 80-column terminal is not squeezed to a third of it.
const PICKER_PREVIEW_MIN_WIDTH: u16 = 72;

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
fn draw_filter_line(
    buf: &mut ratatui::buffer::Buffer,
    editor: &Editor,
    ime: &ImeSession,
    row: Rect,
    ink: crate::theme::Palette,
    ground: Style,
) -> Option<Position> {
    let picker = editor.picker().filter(|_| editor.picker_box_is_a_search())?;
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
    put_text(buf, row.x, row.y, right, &label, ground.fg(ink.gold()).add_modifier(Modifier::BOLD));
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
    Some(Position::new((at + yumete_cjk::str_width(&before) as u16).min(right.saturating_sub(1)), row.y))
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
fn picker_depth(rows: u16, boxed: bool) -> usize {
    let boxed = usize::from(boxed);
    let ruled = usize::from(rows >= 6);
    let footed = usize::from(rows >= 5);
    (rows as usize).saturating_sub(2 + boxed + ruled + footed).max(1)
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
            format!("{} · {count} · {}", say!("picker.filter-mark", text), say!("picker.filter-clear", key))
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
fn draw_picker(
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
        .map(|i| (i.label().to_string(), picker.hits(i.label()), i.blurb().to_string()))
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
        .flat_map(|r| [r.clone(), std::fs::canonicalize(r).unwrap_or_else(|_| r.clone())])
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
    let lettered = picker.items().iter().any(|i| matches!(i, yumete_core::picker::Item::Changed(..)));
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
            matches!(i, Item::File(_) | Item::Dir(_) | Item::Buffer(..) | Item::Changed(..) | Item::Project(_))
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
    let inside = crate::chrome::draw(frame, left, &crate::chrome::Ring {
        foot: None,
        rounded: config.panel.rounded,
        open_sides: false,
        border: ground.fg(ink.rule()),
        ground,
        title: Some((picker.title.clone(), ground.fg(ink.gold()))),
    });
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
    let on = Style::default().bg(ink.at(yumete_config::rung::SELECTION)).fg(ink.text());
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
    let (shown, caret_in) =
        window_on(&said, picker.caret() + preedit.chars().count(), room, true);
    {
        let buf = frame.buffer_mut();
        for slot in 0..deep {
            let row = first + slot;
            let y = list_at + slot as u16;
            // 那條虛線：整列一道 `┄`，和別的框綫同一支墨，所以讀起來是「這裏分了
            // 一下」而不是「這是另一塊區域」——a soft division。
            let Some(which) = item_of(row) else {
                let wide = limit.saturating_sub(inside.x) as usize / yumete_cjk::str_width("┄").max(1);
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
            // **A commit's hash, the last word of its row, in the quiet ink**:
            // the row is read by its time and its message, and the hash is
            // there to be typed or copied, not read.
            let hash_at = match matches[which] {
                yumete_core::picker::Item::Commit(..) => {
                    clusters.iter().rposition(|&(_, g)| g == " ").map_or(clusters.len(), |i| i + 1)
                }
                _ => clusters.len(),
            };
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
                if !ink_at(Some(i), clusters[i].1, &mut x, i >= hash_at) {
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
            put_text(buf, box_at, left.y + 1, limit, &shown, ground.fg(ink.text()));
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
                    let (mark, text) =
                        filter_mark(query, &footer, clear.as_deref(), limit.saturating_sub(inside.x) as usize);
                    let y = left.y + rows - 2;
                    put_text(buf, inside.x, y, limit, &mark, ground.fg(ink.quiet()));
                    if !text.is_empty() {
                        let x = inside.x + yumete_cjk::str_width(&say!("picker.filter-mark", "")) as u16;
                        put_text(buf, x, y, limit, &text, ground.fg(ink.text()));
                    }
                }
                None => {
                    put_text(buf, inside.x, left.y + rows - 2, limit, &footer, ground.fg(ink.quiet()));
                }
            }
        }
    }
    // The preview, in the columns the names left: the head of the file, or of
    // the buffer if it is already open and has unsaved writing in it.
    let over = Rect::new(box_.x + names, box_.y, box_.width.saturating_sub(names), rows);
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
            box_at + yumete_cjk::str_width(&shown.chars().take(caret_in).collect::<String>()) as u16,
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
const PREVIEW_READS_ON: usize = 300;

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
    // and a blank row. Half the pane at most, so a long message cannot push
    // the text it describes off the pane.
    let head: Vec<String> = editor.picker_preview_head().into_iter().take(shown / 2).collect();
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
    let asked = match (editor.picker_preview_page().is_some(), editor.picker_preview_is_a_head()) {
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
    let inside = crate::chrome::draw(frame, area, &crate::chrome::Ring {
        foot: None,
        rounded: config.panel.rounded,
        open_sides: false,
        border: ground.fg(ink.rule()),
        ground,
        title: Some((name.clone(), ground.fg(ink.gold()))),
    });
    // **A version of the file is previewed as its word diff**, painted as a
    // `:diff` listing is: the rows in 朱 and 綠, the changed words louder,
    // the `[-` `{+` scaffolding left off the page.
    {
        let buf = frame.buffer_mut();
        let limit = inside.x + inside.width;
        for (i, line) in head.iter().enumerate() {
            put_text(buf, inside.x, area.y + 1 + i as u16, limit, line, ground.fg(ink.quiet()));
        }
    }
    // **A sentence said in a text's place** — this version holds no text,
    // the two are the same — is wrapped to the pane: it is the whole of
    // what the pane has to say, and cut at the edge it says half of it.
    if editor.picker_preview_is_a_notice() {
        let buf = frame.buffer_mut();
        let limit = inside.x + inside.width;
        let rows = lines.iter().flat_map(|line| wrap_to(line, inside.width as usize));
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
                let kind = spans.iter().rev().find(|s| (s.start..s.end).contains(&at)).map(|s| s.kind);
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
    let folder = matches!(editor.picker().and_then(|p| p.chosen()), Some(yumete_core::picker::Item::Dir(_)));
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
    let file = std::path::Path::new(&name).file_name().and_then(|n| n.to_str()).unwrap_or(&name);
    let language = yumete_core::code::Language::from_extension(
        std::path::Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or(""),
    );
    let colours_of = |text: &[String]| {
        // What kind of writing it is, is asked of its head, paged or not.
        let sniffed = &text[..text.len().min(shown + PREVIEW_READS_ON)];
        let coloured = language.map(|language| yumete_core::code::highlight(language, text));
        let marked = (language.is_none() && editor.syntax_named(file, sniffed) == yumete_core::syntax::Syntax::Markdown)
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
    let (coloured, marked, first) = match page.as_ref().and_then(|p| p.whole.map(|whole| (whole, p.first))) {
        Some((whole, first)) => {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (whole, format!("{ink:?}")).hash(&mut hasher);
            let stamp = hasher.finish();
            if seat.inks.as_ref().is_none_or(|kept| kept.stamp != stamp) {
                seat.parses += 1;
                let (coloured, marked) = editor.with_picker_preview_whole(colours_of).unwrap_or_default();
                seat.inks = Some(PreviewInks { stamp, coloured, marked });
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

/// The composition in progress, when a `/` or `:` prompt — or a picker's
/// query, which is the same thing wearing a list — is open.
fn prompt_preedit(editor: &Editor, ime: &ImeSession) -> String {
    let typing = editor.prompt().is_some() || editor.picker().is_some();
    if typing && ime.available() && ime.is_composing() {
        ime.display_buffer()
    } else {
        String::new()
    }
}

/// Give every character the second cell this editor counts for it.
///
/// [`yumete_cjk::needs_a_second_cell`] names the characters this is for, and
/// says why each one needs it. Everything that measures in this editor counts
/// them two — but the manuscript body is handed to ratatui as spans, and
/// ratatui lays spans out with plain Annex #11, where they are one cell.
///
/// Warning: **The private-use area and the rest of the Ambiguous block are one
/// predicate**, so a third block of this kind cannot be fixed on one side
/// only. With `ambiguous_width = "wide"` in force, `a—b—c—d` walked with `l`
/// twice must have the status line's 列 4 · `b` and the caret's block on the
/// same cell — a row a cell short per `—` would drift. Without the second
/// cell, `A` `字根` `B` comes out `A` at 3, the 字根 at 4 and `B` at **5**,
/// where a 漢字 in the same place leaves 5 blank and puts `B` at 6: one column
/// short per 字根, while the caret, the ground and the click map all count
/// the other way.
///
/// [`put_text`] does not need this — it walks grapheme by grapheme and
/// blanks the trailing cell itself, which is why the panels, the candidate bar
/// and the vertical page need nothing.
///
/// Warning: **Every `Paragraph` on the page goes through this**, not only the body.
/// The status line's readout is laid out against `str_width`, which counts
/// the 字根 two, so without this the row is placed as if it were two cells
/// and drawn as if it were one: the glyph's ink eats the space after it and
/// the row finishes a column short of its own edge.
///
/// The space goes **inside the span the character is in**, so it carries that
/// character's own style: a selected 字根 keeps its ground across both of its
/// cells rather than half of one.
///
/// Warning: **After [`scrolled`], not before.** That one cuts the row in this editor's
/// own cells, so it has to see the text the way the rest of the layout does.
fn with_room_for_wide_glyphs(lines: Vec<Line<'static>>) -> Vec<Line<'static>> {
    lines.into_iter().map(room_for_wide_glyphs).collect()
}

fn room_for_wide_glyphs(line: Line<'static>) -> Line<'static> {
    let wants = |s: &Span<'_>| s.content.chars().any(yumete_cjk::needs_a_second_cell);
    if !line.spans.iter().any(wants) {
        return line;
    }
    let style = line.style;
    let spans: Vec<Span<'static>> = line
        .spans
        .into_iter()
        .map(|span| match wants(&span) {
            false => span,
            true => {
                let mut text = String::with_capacity(span.content.len() + 4);
                for c in span.content.chars() {
                    text.push(c);
                    if yumete_cjk::needs_a_second_cell(c) {
                        text.push(' ');
                    }
                }
                Span::styled(text, span.style)
            }
        })
        .collect();
    Line::from(spans).style(style)
}

/// A drawn row with `left` columns of **writing** taken off its left edge.
///
/// The gutter is furniture and does not scroll: line numbers that slid away
/// with the text would leave the reader with no way to say where they are. So
/// the cut is made between the two — the first `gutter` columns are kept, the
/// next `left` are dropped, and the rest moves over.
///
/// A 漢字 the cut lands in the middle of becomes air: half a 字 is not a
/// character the terminal can draw, and drawing the whole one would put a
/// column of writing where the reader is owed none.
fn scrolled(line: Line<'static>, gutter: usize, left: usize) -> Line<'static> {
    if left == 0 {
        return line;
    }
    let cut = gutter + left;
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut column = 0usize;
    let style = line.style;
    for span in line.spans {
        let span_style = span.style;
        let mut text = String::new();
        // Warning: **字簇，不是 `char`**（#422）。橫向捲動是按格數切的，而 `Warning: ` 的兩個
        // `char` 逐個算是一格——切點會落在它們中間，半個字簇留在頁面上。
        for g in yumete_cjk::graphemes(span.content.as_ref()) {
            let end = column + yumete_cjk::grapheme_width(g);
            if end <= gutter || column >= cut {
                text.push_str(g);
            } else if column < gutter {
                // A character straddling the gutter's edge: only the part of it
                // that is furniture survives.
                text.push_str(&" ".repeat(gutter - column));
            } else if end > cut {
                text.push_str(&" ".repeat(end - cut));
            }
            column = end;
        }
        if !text.is_empty() {
            out.push(Span::styled(text, span_style));
        }
    }
    Line::from(out).style(style)
}

/// **空手打開 `ye` 看見的那一屏。**
///
/// 不畫它的話是一片空白加一個 `[scratch]`——一個新來的人不知道可以按什麼。vim
/// 那一屏至少說了三件事：這是什麼、怎麼學、怎麼出去。
///
/// Warning: **居中，可是不佔行**：它寫進已經畫好的那些格子裏，所以窗口多高、正文
/// 將來有多少字，都和它無關。
fn draw_the_intro(frame: &mut Frame, editor: &Editor, config: &Config, area: Rect) {
    let ink = crate::theme::Palette::of(config);
    // **整串都印。** 正式版的版本號本來就是乾淨的——`build.rs` 裏
    // `YUMETE_RELEASE` 一撥，印出來就是 `0.4.0`，没有時間戳也没有提交號；用的人
    // 拿到的都是正式版。那一長串只在 dev 構建上出現，而那正是要看全的時候。
    //
    // 寬度不成問題：`0.4.0-dev.20261006140729+a2e1701.dirty` 連標籤四十六格，而
    // 開場屏放不下就整屏不畫（下面那道閘），六十格的窗口也夠。
    let short = editor.build_name();
    let rows: Vec<(String, String)> = vec![
        (":tutor".into(), say!("intro.learn")),
        (":help".into(), say!("intro.help")),
        // **語言與鍵位排在 `:help` 底下。** 它們是新來的人最先
        // 要改的兩件，而這一屏正是他看見的第一樣東西；兩者都藏在命令裏，不寫出來
        // 就只有讀過手冊的人知道。
        (":lang".into(), say!("intro.lang")),
        (":keymap".into(), say!("intro.keymap")),
        (say!("intro.space-f-key"), say!("intro.open-a-file")),
        ("::".into(), say!("intro.all-commands")),
        (":manual".into(), say!("intro.manual")),
        (":yuhao".into(), say!("intro.yuhao")),
        (":q".into(), say!("intro.leave")),
    ];
    // 鍵那一欄補齊到同一寬，說明纔對得齊。
    let widest = rows.iter().map(|(k, _)| yumete_cjk::str_width(k)).max().unwrap_or(0);
    // 版本與作者那兩行的標籤也補到同一寬，三欄纔對得齊。
    let label = |word: String, what: String| {
        let pad = " ".repeat(widest.saturating_sub(yumete_cjk::str_width(&word)) + 4);
        format!("{word}{pad}{what}")
    };
    let mut lines: Vec<String> = vec![
        say!("intro.title"),
        String::new(),
        label(say!("intro.version"), short.to_string()),
        label(say!("intro.by"), say!("intro.author")),
        String::new(),
    ];
    for (key, what) in &rows {
        let pad = " ".repeat(widest.saturating_sub(yumete_cjk::str_width(key)) + 4);
        lines.push(format!("{key}{pad}{what}"));
    }
    // 鍵位那一句（第 1 條）落在最底下，空一行隔開。
    let note = editor.start_note();
    if !note.is_empty() {
        lines.push(String::new());
        lines.push(note.to_string());
    }
    let wide = lines.iter().map(|l| yumete_cjk::str_width(l)).max().unwrap_or(0);
    if wide + 2 > area.width as usize || lines.len() + 2 > area.height as usize {
        return;
    }
    let left = area.x + (area.width - wide as u16) / 2;
    let top = area.y + (area.height.saturating_sub(lines.len() as u16)) / 3;
    let quiet = ink.page().fg(ink.quiet());
    let gold = ink.page().fg(ink.gold()).add_modifier(Modifier::BOLD);
    let buf = frame.buffer_mut();
    for (n, line) in lines.iter().enumerate() {
        let style = match n {
            0 => gold,
            _ => quiet,
        };
        put_text(buf, left, top + n as u16, area.x + area.width, line, style);
    }
}

/// **`[editor] rulers` 的那幾道底紋**（#424），`:rulers` 這一趟蓋過它。
///
/// 出廠一道都沒有；`:rulers 80 100 120` 繪製多條。
///
/// Warning: **是底紋不是綫。** 一條真的竪綫要佔一欄，而那一欄本來是寫字的；鋪底
/// 紋不佔地方，字照樣寫在上面。
///
/// Warning: **只補底色，不動已經有底色的格。** 選區、光標行、表格的間色都自帶
/// 底——蓋掉它們就成了「底紋壓過選區」。所以這一趟只給還是紙色的那些格上色。
///
/// Warning: **竪排下不畫。** 那一頭的單位是「第幾縱」不是「第幾欄」，「第 80 欄」
/// 在那裏沒有意思（#424 的第一個問題：先不畫，等真有人要）。
fn tint_the_rulers(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    text_area: Rect,
    gutter: usize,
    left: usize,
) {
    let at = editor.rulers();
    if at.is_empty() || text_area.width == 0 || text_area.height == 0 {
        return;
    }
    let ink = crate::theme::Palette::of(config);
    let paper = ink.paper();
    // 「the tint past the measure」那一檔——底紋這件事它本來就在管。
    let tint = ink.at(yumete_config::rung::BAND);
    let buf = frame.buffer_mut();
    for &column in at {
        // 第 `column` 欄是 0 起算的第 `column - 1` 格，再減掉橫向滾動。
        let Some(into) = column.checked_sub(1).and_then(|n| n.checked_sub(left)) else {
            continue;
        };
        let x = text_area.x + (gutter + into) as u16;
        if x >= text_area.x + text_area.width {
            continue;
        }
        for y in text_area.y..text_area.y + text_area.height {
            // **跱到哪個字就塗整個字。**
            //
            // Warning: **一道底紋落在漢字的後半格上，整行就沒有了。** 一個漢字佔兩
            // 格，而 ratatui 把第二格存成一個默認樣式的空格；終端畫完寬字形就
            // **跳過那一格**（`Buffer::diff` 按 `symbol().width()` 算跳幾格），於是
            // 塗在那裏的顏色寫進了緩衝區、永遠送不出去。三種樣子輪流出現：半角字
            // 上一欄寬、漢字的前半格上兩欄寬、漢字的後半格上一欄都沒有——一頁中文
            // 看着就是一道忽粗忽斷的線。
            //
            // **半格是畫不出來的**，這是格子終端的硬限制：屏幕是一張格子網，格與格
            // 之間沒有位置。所以往左退一格找到蓋住這一欄的那個字，塗它——中文行上
            // 兩欄寬，可是永遠看得見。
            //
            // Warning: **helix 有一模一樣的毛病**（`render_rulers` 那一句
            // `surface.set_style(area, ruler_theme)`，`helix-term/src/ui/editor.rs`）。
            // nvim 的 `ColorColumn` 也只是一個 `guibg`。照底色塗這個方向是對的，
            // 寬字那一步是我們自己要補的。
            let at = match buf.cell((x, y)).map(|c| c.symbol().is_empty() || c.symbol() == " ") {
                Some(true) if x > text_area.x => {
                    let before = buf.cell((x - 1, y)).map(|c| yumete_cjk::str_width(c.symbol()));
                    match before {
                        Some(2) => x - 1,
                        _ => x,
                    }
                }
                _ => x,
            };
            if let Some(cell) = buf.cell_mut((at, y)) {
                if cell.bg == ratatui::style::Color::Reset || cell.bg == paper {
                    cell.set_bg(tint);
                }
            }
        }
    }
}

/// **The narrowest a page of `:view-pages-horizontal` may be**, in cells of
/// text past its gutter: below 30 cells each it falls back to one column.
/// Thirty cells is fifteen 漢字.
const PAGE_LEAST: usize = 30;

/// **Blank cells before each page after the first**: two, as the vertical
/// pages have. The page's own gutter divides it from the
/// page before; without air a two-digit number would touch the last
/// character of the left page (「…霜金10第10段」).
const PAGE_GAP: u16 = 2;

/// **What stands in the column right of a page**: a row that fills the page
/// puts its `␊`, and the caret resting after it, there rather than on the
/// row's last character or on a row of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PastThePage {
    /// The window's edge: nothing of the page's goes past it.
    Nothing,
    /// The air before the next page of a spread.
    Gap,
    /// The scrollbar's column, which takes the tint of the margin it ends.
    Bar,
}

/// **The pages a horizontal pane is cut into**, left to right.
///
/// As many as `:view-pages-horizontal` asks for while each still holds
/// [`PAGE_LEAST`] cells of text; fewer when the window is too narrow, as the
/// vertical pages fall back to fewer bands when a band cannot hold a 縱. The
/// last page takes the cells the division leaves over.
fn horizontal_pages(editor: &Editor, config: &Config, rect: Rect) -> Vec<Rect> {
    if editor.diff_in_view() {
        return diff_columns(editor, config, rect);
    }
    let lines = editor.current_buffer().line_count();
    let mut n = editor.pages_horizontal().max(1);
    let wide = |n: usize| rect.width.saturating_sub(PAGE_GAP * (n as u16 - 1)) / n as u16;
    while n > 1 {
        let w = wide(n) as usize;
        let gutter = gutter_in(w, lines, numbers(editor, config), editor.has_a_problem_lane());
        if w.saturating_sub(gutter) >= PAGE_LEAST {
            break;
        }
        n -= 1;
    }
    let w = wide(n);
    let strips = (0..n)
        .map(|k| {
            let x = rect.x + k as u16 * (w + PAGE_GAP);
            let width = match k + 1 == n {
                true => rect.x + rect.width - x,
                false => w,
            };
            Rect::new(x, rect.y, width, rect.height)
        })
        .collect();
    centre_the_pages(editor, config, rect, strips)
}

/// **A page written to a measure stands in the middle of its window**
/// (`:view-centre`, on by default): the spare width is split into two
/// margins, the odd cell going to the right one.
///
/// What is centred is the block a page is drawn as, **its gutter with it** —
/// VS Code's centred layout and zen-mode.nvim both centre the editor with
/// its line numbers, and numbers standing off at the window's edge, a margin
/// away from the lines they count, would not read as those lines' numbers.
/// Pages side by side are one spread and are centred as one: each page as
/// narrow as its gutter and the measure, [`PAGE_GAP`] between them, as in a
/// book held open; centring each in a share of the window would part them by
/// a margin and make two windows of one text.
///
/// Only the left edge moves. The last page keeps the window's right edge, so
/// what may run past the measure — a `|` table's row, which never folds —
/// keeps the room to the window's edge, and the right margin is the page's
/// own tint past the measure. The left margin is painted to match by whoever
/// draws the pages ([`left_margin`]).
///
/// Nothing moves without a measure, with the rows not folding (`:view-wrap`
/// off on a single page), or when the window has no spare width; this runs
/// for every caller of [`horizontal_pages`], so the page drawn, the caret,
/// a click and the rows `j` walks are worked out from the same rectangles.
fn centre_the_pages(editor: &Editor, config: &Config, rect: Rect, strips: Vec<Rect>) -> Vec<Rect> {
    let folds = editor.soft_wrap() || strips.len() > 1;
    let (Some(_), true, true, Some(first)) = (editor.measure(), editor.centre(), folds, strips.first()) else {
        return strips;
    };
    let lines = editor.current_buffer().line_count();
    let gutter = |w: u16| gutter_in(w as usize, lines, numbers(editor, config), editor.has_a_problem_lane());
    let text = editor.wrap_for((first.width as usize).saturating_sub(gutter(first.width)));
    let widths: Vec<u16> = strips
        .iter()
        .map(|s| s.width.min(u16::try_from(gutter(s.width) + text).unwrap_or(u16::MAX)))
        .collect();
    let used = widths.iter().sum::<u16>() + PAGE_GAP * (strips.len() as u16 - 1);
    let mut x = rect.x + centred_margin(rect.width, used);
    let last = strips.len() - 1;
    widths
        .iter()
        .enumerate()
        .map(|(k, &w)| {
            let width = match k == last {
                true => rect.x + rect.width - x,
                false => w,
            };
            let page = Rect::new(x, rect.y, width, rect.height);
            x += w + PAGE_GAP;
            page
        })
        .collect()
}

/// **The two columns of a side-by-side diff** (#518), under the row their
/// titles stand in: each as wide as its gutter and the measure, or half the
/// window when that is narrower, both the same width so a line the two texts
/// share folds the same way on both; centred as one spread, as pages are.
/// Never one column, however narrow the window.
fn diff_columns(editor: &Editor, config: &Config, rect: Rect) -> Vec<Rect> {
    let rect = diff_body(rect);
    let lines = editor.gutter_lines();
    let half = rect.width.saturating_sub(PAGE_GAP) / 2;
    let gutter = gutter_in(half as usize, lines, numbers(editor, config), editor.has_a_problem_lane());
    let text = editor.wrap_for((half as usize).saturating_sub(gutter));
    let width = half.min(u16::try_from(gutter + text).unwrap_or(u16::MAX)).max(1);
    let used = 2 * width + PAGE_GAP;
    let x = rect.x + match editor.centre() {
        true => centred_margin(rect.width, used),
        false => 0,
    };
    let right = x + width + PAGE_GAP;
    vec![
        Rect::new(x, rect.y, width, rect.height),
        // The right column keeps the window's right edge, as the last page
        // of a spread does: the cells past its measure are its own page, not
        // a strip of margin tint between the text and the scrollbar. Both
        // fold at the left column's width (`settle_the_pages`).
        Rect::new(right, rect.y, (rect.x + rect.width).saturating_sub(right).max(width), rect.height),
    ]
}

/// A side-by-side diff's window less the row its titles stand in.
fn diff_body(rect: Rect) -> Rect {
    match rect.height > 1 {
        true => Rect { y: rect.y + 1, height: rect.height - 1, ..rect },
        false => rect,
    }
}

/// **Draw a side-by-side diff** (#518): the column with the keys scrolls as
/// any page does, and the other is drawn from the row beside its top — the
/// alignment and the filler rows in both measures make the rows below line
/// up by themselves. A dim title over each column names its text. Answers
/// where the caret is.
fn draw_diff(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    rect: Rect,
    seat: &mut Viewport,
    peek: Option<&yumete_core::editor::Pane>,
    bar: Option<Rect>,
) -> (u16, u16) {
    let ink = match peek {
        None => crate::theme::Palette::of(config),
        Some(_) => crate::theme::Palette::of(config).reading(editor.focus()),
    };
    let strips = horizontal_pages(editor, config, rect);
    let (Some(columns), &[left, right]) = (editor.diff_columns(), &strips[..]) else {
        return (rect.x, rect.y);
    };
    // The page under everything; the margins either side of the spread in
    // the tint past the measure, as pages have them.
    frame.render_widget(Paragraph::new("").style(ink.page()), rect);
    let margin = ink.page().bg(ink.at(yumete_config::rung::BAND));
    let body = diff_body(rect);
    let end = right.x + right.width;
    for cells in [
        Rect::new(rect.x, body.y, left.x - rect.x, body.height),
        Rect::new(end, body.y, (rect.x + rect.width).saturating_sub(end), body.height),
    ] {
        if cells.width > 0 {
            frame.render_widget(Paragraph::new("").style(margin), cells);
        }
    }
    if body.y > rect.y {
        let title = ink.page().fg(ink.furniture());
        for (strip, name) in [(left, &columns.left), (right, &columns.right)] {
            let head = Rect::new(strip.x, rect.y, strip.width, 1);
            let text = cut_to_width(&format!(" {name}"), strip.width as usize);
            frame.render_widget(Paragraph::new(text).style(title), head);
        }
    }
    let (keyed, other) = match columns.keys_left {
        true => (left, right),
        false => (right, left),
    };
    let spill = |strip: Rect| match (strip == left, bar.is_some()) {
        (true, _) => PastThePage::Gap,
        (false, true) => PastThePage::Bar,
        (false, false) => PastThePage::Nothing,
    };
    let width = editor.wrap_width().unwrap_or(usize::MAX / 2).max(1);
    // The keys crossed to the other column: the page stays where it was, so
    // its top is the row beside the old one.
    let side = columns.side;
    if let Some(was) = seat.diff_side.filter(|&was| was != side) {
        seat.top = editor.diff_twin_top(was, seat.top, width);
        seat.left = 0;
    }
    seat.diff_side = Some(side);
    let (caret, _) = draw_horizontal(
        frame,
        editor,
        config,
        keyed,
        &mut seat.top,
        &mut seat.left,
        &mut seat.drawn_span,
        peek,
        None,
        1,
        true,
        spill(keyed),
    );
    let mut top = editor.diff_other_top(seat.top, width);
    if let Some((_viewing, pane)) = editor.view_diff_other(width) {
        let (mut left, mut span) = (0, None);
        draw_horizontal(frame, editor, config, other, &mut top, &mut left, &mut span, Some(&pane), None, 1, false, spill(other));
    }
    if let Some(bar) = bar {
        frame.render_widget(Paragraph::new("").style(ink.page()), bar);
    }
    caret.unwrap_or((keyed.x, keyed.y))
}

/// **The left margin of a block `used` cells wide centred in `room`**: half
/// the spare width, rounded down, so an odd cell goes to the right margin;
/// none when the block does not fit.
fn centred_margin(room: u16, used: u16) -> u16 {
    room.saturating_sub(used) / 2
}

/// **The cells left of the first page** that [`centre_the_pages`] opened,
/// as a rectangle `rect`'s height; zero wide when nothing is centred.
fn left_margin(rect: Rect, strips: &[Rect]) -> Rect {
    let to = strips.first().map_or(rect.x, |s| s.x);
    Rect::new(rect.x, rect.y, to.saturating_sub(rect.x), rect.height)
}

/// Draw the buffer as horizontal rows with a line-number gutter, returning the
/// cell the cursor sits on.
///
/// A row is a *wrapped piece* of a paragraph, not a paragraph (Feature #77).
/// The two coincide when soft wrap is off, and then a long paragraph runs off
/// the right edge — which is why wrapping is on by default for
/// prose, where a paragraph is routinely one line of several hundred
/// characters.
///
/// One page of the horizontal layout — the whole of it, or one of the pages
/// `:view-pages-horizontal` sets side by side.
///
/// `chain` is how many pages the text runs through, and `scrolls` whether this
/// is the first of them: the first decides where the chain starts, treating
/// the pages as one page `chain` times as tall, and the others start where the
/// page before them ended. The caret comes back only from the page it is on;
/// the second value is where the next page starts, `None` past the end.
///
/// Warning: **Eleven parameters, and `too_many_arguments` allowed.** `viewport`,
/// `left` and `span` are three fields of one
/// [`Viewport`], but that struct also holds the vertical and grid positions,
/// and passing it whole would let this function reach them; as it is, the
/// compiler keeps horizontal drawing away from where 縱書 is scrolled to.
#[allow(clippy::too_many_arguments)]
fn draw_horizontal(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    text_area: Rect,
    viewport: &mut WrapAnchor,
    left: &mut usize,
    span: &mut Option<(usize, usize)>,
    peek: Option<&yumete_core::editor::Pane>,
    head: Option<Rect>,
    chain: usize,
    scrolls: bool,
    past: PastThePage,
) -> (Option<(u16, u16)>, Option<WrapAnchor>) {
    let buffer = editor.current_buffer();
    let total_lines = editor.gutter_lines();
    let height = text_area.height as usize;
    // The height the scrolling rules measure: every page of the chain.
    let reach = height * chain.max(1);
    let mode = numbers(editor, config);
    let gutter = gutter_in(
        text_area.width as usize,
        total_lines,
        mode,
        editor.has_a_problem_lane(),
    );
    // Dropped with the gutter it lives in: there is no lane for a diagnostic
    // mark when there is no lane.
    let problem_gutter = match gutter > 0 && editor.has_a_problem_lane() && mode != LineNumbers::None {
        true => PROBLEM_GUTTER,
        false => 0,
    };
    let rope = buffer.rope();
    // The half that is only being read is drawn a rung back, all of it — that
    // is how you can see which half the keys are in without looking for the
    // cursor.
    let ink = match peek {
        None => crate::theme::Palette::of(config),
        Some(_) => crate::theme::Palette::of(config).reading(editor.focus()),
    };

    // Unwrapped, every paragraph is one row and anything past the right edge is
    // simply clipped, which is what the row model produces at an unreachable
    // width.
    let width = editor.wrap_width().unwrap_or(usize::MAX / 2).max(1);
    // A closed fold's line fills the row it is drawn on.
    editor.note_fold_width((text_area.width as usize).saturating_sub(gutter).min(width).max(1));

    // The measure is the width *and* what is off the page: a row holds what
    // fits on the screen, so markup taken off it takes no room.
    let hide = |line: usize| editor.hidden_on_line(line);
    // 首行縮進 is part of the measure, not of this function: it changes where a
    // row breaks, so the cursor and the page have to be asking about the same
    // one. Here it is only *drawn*.
    let fold = |line: usize| editor.line_is_folded(line);
    let drawn = |line: usize| editor.drawn_on_line(line);
    let typed = |line: usize| editor.typed_on_line(line);
    // **表格所在的行不再 soft wrap** (#275): a cell folded onto the next screen
    // row is not in its column any more, so a table row is one row however long
    // it is and what runs off the right edge is reached by scrolling sideways.
    let flat = |line: usize| editor.table_row_at(line);
    // 一行的前綴寬度索引：不折行的長行上，光標的列
    // 不必每動一下就把前面那一整段逐字素走一遍。
    let widths =
        |rope: &yumete_core::Rope, line: usize, span: usize| editor.line_widths(rope, line, span);
    // The filler rows of a side-by-side diff (#518): none outside one.
    let pads = |line: usize| editor.diff_pads(width, line);
    let measure = wrap::Measure::new(width, &hide)
        .with_indent(editor.paragraph_indent())
        .with_folds(&fold)
        .with_drawn(&drawn)
        .with_typed_drawn(&typed)
        .with_unwrapped(&flat)
        .with_widths(&widths)
        .with_version(editor.current_buffer().id(), editor.current_buffer().revision())
        .with_edit(editor.current_buffer().edit())
        .with_open_line(editor.open_line())
        .with_caret(editor.caret_for_the_wrap())
        .with_pads(&pads, editor.diff_lead(width));

    // A pane that is only being read has no cursor: it is drawn from the
    // place it was left at, and *that* is what the page is scrolled around.
    let at = peek.map_or_else(|| editor.cursor(), |pane| pane.cursor());
    let cursor_line = rope.char_to_line(at.min(rope.len_chars()));
    let cursor_pos = wrap::position(rope, at, measure);
    let cursor_anchor = WrapAnchor::from(cursor_pos);

    // …and sideways, by the same promise: **the caret is on the page**. With
    // soft wrap on this never moves — a row is folded before it can reach the
    // right edge, so the column is always inside the window and `left` settles
    // back to zero. With `:view-wrap` (off) a paragraph is one row of whatever length
    // it happens to be, and until this was here the window showed its first
    // screenful and nothing else: `gl` walked the cursor off the right edge and
    // the writing it landed in was never drawn (Feature #221).
    //
    // Scrolled by the single column that is needed and no more — no
    // half-screen jump — because a caret walking one 字 at a time along a long
    // line should not make the whole page slide out from under the reader.
    let page = (text_area.width as usize).saturating_sub(gutter).max(1);

    // Scroll so the cursor's row stays on the page with `scrolloff` rows of
    // context above and below. Counted from the page's own anchor rather than
    // from a global row number, which cannot be found without walking the
    // document from the top on every keystroke.
    let scrolloff = config.editor.scrolloff.min(reach.saturating_sub(1) / 2);
    let last_row = height.saturating_sub(1);
    let last_reach = reach.saturating_sub(1);
    // **Where the cursor sits on a page is the editor's answer** — one rule,
    // asked by this page, by 縱書 and by the grid. Off the page, helix's
    // searches and jump list land in the middle and its other moves come in
    // by `scrolloff` from the edge they crossed (see `Centring`); vim's are
    // below. Typewriter mode keeps the row being written in the middle
    // whatever it was.
    // The page of the chain the caret is on, once the page has been scrolled.
    let mut caret_page: Option<usize> = None;
    if scrolls {
    let found = wrap::distance(rope, *viewport, cursor_anchor, measure, last_reach);
    let vim = editor.key_preset() == yumete_core::KeyPreset::Vim;
    editor.note_scrolloff(config.editor.scrolloff);
    let page_inset = editor.page_inset(found, cursor_anchor < *viewport, last_reach, scrolloff);
    // The file's last row, past which vim's page does not go.
    let file_end = || {
        let mut line = yumete_core::motion::last_line(rope);
        while line > 0 && measure.folded(line) {
            line -= 1;
        }
        wrap::Anchor { line, index_in_line: wrap::row_count_in_line(rope, line, measure).saturating_sub(1) }
    };
    // The rows the file has below the cursor, as far as the page counts.
    let rows_after = |end: wrap::Anchor| match end < cursor_anchor {
        true => 0,
        false => wrap::distance(rope, cursor_anchor, end, measure, reach).unwrap_or(reach),
    };
    // **A scrolloff over half the window pins vim's cursor to the middle
    // row, the upper of two** (nvim, six rows and scrolloff 5:
    // `j`, `k`, `zt`, `zb` and a jump all leave it on the third). From the
    // top of the file it walks down to the row below the middle before the
    // page moves; at the end, the page stops at the last line.
    let mid = last_reach / 2;
    let pin = match vim && 2 * config.editor.scrolloff > reach && !editor.aimed() && !editor.typewriter() && !editor.holds_the_page() {
        false => None,
        true => match found {
            Some(d) if d == mid => None,
            Some(d) if *viewport == wrap::Anchor::default() && d <= reach / 2 => None,
            Some(_) => Some(mid),
            None => Some(mid.max(last_reach.saturating_sub(rows_after(file_end())))),
        },
    };
    let cursor_row = match page_inset {
        _ if pin.is_some() => {
            let was = *viewport;
            *viewport = wrap::retreat(rope, cursor_anchor, measure, pin.unwrap_or(mid));
            let full = wrap::retreat(rope, file_end(), measure, last_reach);
            if *viewport > was && *viewport > full {
                *viewport = full.max(was);
            }
            wrap::distance(rope, *viewport, cursor_anchor, measure, reach).unwrap_or(0)
        }
        None => found.unwrap_or(0),
        // **vim's page follows a cursor off it as nvim's does**,
        // a step and a jump alike: near, it scrolls as far as scrolloff
        // asks; far, the cursor is centred (see `Editor::vim_landing_row`).
        Some(_) if vim && found.is_none() && !editor.aimed() && !editor.typewriter() => {
            let landing = match wrap::distance(rope, cursor_anchor, *viewport, measure, reach) {
                Some(n) if n > 0 => yumete_core::editor::Landing::Above(n),
                _ => yumete_core::editor::Landing::Below(wrap::distance(rope, *viewport, cursor_anchor, measure, 2 * reach + 1)),
            };
            let end = file_end();
            // nvim's own margin, up to half the window: a clamp to (h-1)/2
            // would lose the even-height case (`17G` on ten rows, scrolloff
            // 5, would land a row low).
            let margin = config.editor.scrolloff.min(reach / 2);
            let inset = Editor::vim_landing_row(reach, margin, landing, rows_after(end));
            let was = *viewport;
            *viewport = wrap::retreat(rope, cursor_anchor, measure, inset);
            // Never past the file's end, as below.
            let full = wrap::retreat(rope, end, measure, last_reach);
            if *viewport > was && *viewport > full {
                *viewport = full.max(was);
            }
            wrap::distance(rope, *viewport, cursor_anchor, measure, reach).unwrap_or(0)
        }
        Some(inset) => {
            let was = *viewport;
            *viewport = wrap::retreat(rope, cursor_anchor, measure, inset);
            // **vim never goes past the file's end to keep scrolloff or to
            // centre a jump** (`G`, `j` on the last lines; measured in nvim):
            // the page stops where its last row is the file's.
            // helix does go past it, and so do the scrolls asked for.
            if vim && !editor.aimed() && !editor.typewriter() && *viewport > was {
                let full = wrap::retreat(rope, file_end(), measure, last_reach);
                if *viewport > full {
                    *viewport = full.max(was);
                }
            }
            wrap::distance(rope, *viewport, cursor_anchor, measure, reach).unwrap_or(0)
        }
    };

    // …and the readings push it further down: a row with one over it takes
    // two screen rows, so the cursor can be on the page by row count and off
    // it by *screen* row. Walked rather than guessed, and one row at a time,
    // because how many readings there are is a property of what is on screen.
    let mut cursor_row = cursor_row;
    while cursor_row > 0 {
        let rows = wrap::rows_from(rope, *viewport, measure, cursor_row + 1);
        let fits = match chain > 1 {
            // **Page by page**, so that with readings on and two pages the
            // caret sits on one of them. Each page drops a row
            // whose reading does not fit under it, so the chain holds fewer
            // rows than one tall page would; rows are laid out the way the
            // pages lay them, a reading taking two screen rows.
            true => {
                let (mut on_page, mut used) = (0usize, 0usize);
                for row in &rows {
                    let need = 1 + usize::from(row_has_reading(editor, rope, row));
                    if used + need > height {
                        on_page += 1;
                        used = 0;
                    }
                    used += need;
                }
                on_page < chain
            }
            false => {
                let above = rows.iter().filter(|row| row_has_reading(editor, rope, row)).count();
                cursor_row + above < reach
            }
        };
        if fits {
            break;
        }
        *viewport = wrap::advance(rope, *viewport, measure, 1);
        cursor_row -= 1;
    }
    // Which page the caret is on, packed as the pages pack their rows: a row
    // with a reading takes two screen rows (counted as one, a caret on page
    // two would read as on page one).
    caret_page = Some({
        let rows = wrap::rows_from(rope, *viewport, measure, cursor_row + 1);
        let (mut page_of, mut used) = (0usize, 0usize);
        for row in &rows {
            let need = 1 + usize::from(row_has_reading(editor, rope, row));
            if used + need > height {
                page_of += 1;
                used = 0;
            }
            used += need;
        }
        page_of
    });
    }

    // …and sideways, **by the page the caret is on**: with a table row on the
    // second page, the first page must not slide to the caret's column (its
    // prose would go blank) while the second page, where the caret is, stands
    // still. The first page keeps its offset while the caret is on it; a
    // later page works its own out each frame.
    let caret_on_this_page = match scrolls {
        true => caret_page == Some(0),
        false => wrap::distance(rope, *viewport, cursor_anchor, measure, last_row).is_some(),
    };
    // A key asked for the view sideways (`zl`, `zs`, helix's `zm`), having
    // already put the cursor inside it.
    if let Some(asked) = peek.is_none().then(|| editor.take_side_aim()).flatten() {
        *left = asked;
    }
    if caret_on_this_page {
        // The caret's whole character has to be in view, not its first cell:
        // a 漢字 at the edge would otherwise leave its right half off the page
        // and the caret on a blank cell.
        let wide = match at < rope.len_chars() {
            true => yumete_cjk::char_width(rope.char(at)).max(1),
            false => 1,
        };
        // vim puts a caret half a page or more off the side in the middle
        // (`curs_columns`, measured in nvim: `300|`); helix and a
        // nearer caret scroll just enough.
        // A caret after the end of its line may stand in the cell past
        // the page, where it stands after a row that fills it.
        let at_a_break = at >= rope.len_chars() || matches!(rope.char(at), '\n' | '\r');
        let room = page + usize::from(past != PastThePage::Nothing && at_a_break);
        let off = match cursor_pos.column < *left {
            true => *left - cursor_pos.column,
            false => (cursor_pos.column + wide).saturating_sub(*left + room),
        };
        if off > 0 && off >= page / 2 && editor.key_preset() == yumete_core::KeyPreset::Vim {
            *left = cursor_pos.column.saturating_sub(page / 2);
        } else if cursor_pos.column < *left {
            *left = cursor_pos.column;
        } else if cursor_pos.column + wide > *left + room {
            *left = (cursor_pos.column + wide).saturating_sub(room);
        }
    } else {
        *left = 0;
    }
    let left = *left;
    if peek.is_none() {
        editor.note_sideways(left, page);
    }

    // What is marked: the live pane's selection, or the hit the other one was
    // opened to show.
    let (sel_start, sel_end) = match peek {
        None => editor.selection(),
        Some(pane) => pane.highlight.unwrap_or((at, at)),
    };
    // **The one you are standing on**, told apart from every other mark on the
    // page. A hit in the ordinary selection ground is easy to lose in a long
    // line of 漢字, so it gets 朱 washed to a highlighter's ground — the one
    // colour on the page that is not a quantity of ink — and the row it sits
    // on carries a band, the way a table bands the row the cursor is in.
    let hit = editor.current_hit().filter(|_| {
        peek.is_some_and(|pane| pane.highlight.is_some()) || peek.is_none()
    });
    // **光標停在括號上的時候，另一半那一格塗成金的**（helix 的
    // `ui.cursor.match`）。
    //
    // **只畫遠那一半。** 近那一半底下已經坐着光標自己那個反白塊——再點亮一次是同
    // 一句話說兩遍，而兩個反白塊讀起來是兩個光標。vim 的 matchparen 與 VS Code
    // 都點兩半，這一條照 helix（`highlight_focused_view_elements`）。
    //
    // 金，不換底色：底色在這一頁上是**讀者的**記號（選區、朱底的命中、光標那一
    // 條帶），而金是這一頁說「你在的那個東西」用的墨色——挑候選時打中的那幾個
    // 字母、簽名裏正在填的那個參數、格子兩邊那兩道豎線，用的都是它。
    //
    // 只在自己這一半問：`peek` 那一半是只讀的一眼，它沒有光標。
    let partner = match peek {
        None => editor.matching_bracket(),
        Some(_) => None,
    };
    let hit_line = hit.map(|(from, _)| rope.char_to_line(from.min(rope.len_chars())));
    let hit_style = Style::default().bg(ink.wash());
    // **同屏別的那幾處命中，淡一層**，防止混淆。兩層各說一件事：站着的那一處說
    // 「按 `r` 它會變成這樣」，別的那幾處說「這裏也有一處」。
    //
    // Warning: **一幀問一次**：它要拿眼前這一份的真實路徑去比命中身上那個相對路徑。
    let search_marks = editor.search_marks();
    let faint_style = Style::default().bg(ink.faint_wash());
    let alarm_style = Style::default().bg(ink.short_wash(crate::theme::Accent::Amber));
    // Asked of the editor, not of the range: the selection always covers the
    // cursor's own grapheme, so a bare cursor would otherwise be drawn as a
    // one-character highlight and the word-tint overlay would never appear.
    let has_selection = match peek {
        None => editor.has_selection(),
        Some(pane) => pane.highlight.is_some(),
    };
    // A ground, and only a ground.
    let sel_style = Style::default().bg(ink.selection());
    // **次選區用同一塊底色**（#405）。灰梯子上沒有第三檔可退——量過十套
    // 主題，淺色模式下選區（第 63 檔）到光標行（第 73 檔）之間一共只有 1.26:1，中間插
    // 一檔兩邊各剩 1.13 上下，而兩塊平底色要分得開需要 1.24。主次的分別因此交給**光標**：
    // 主選區帶着終端自己那個墨色光標，次選區沒有。
    //
    // 只在自己這一半畫：另一半是只讀的一眼（`peek`），它沒有光標。
    let secondary = match peek {
        None => editor.secondary_selections(),
        Some(_) => Vec::new(),
    };
    // **What a yank just copied, lit for a moment** (`[editor] yank_flash`,
    // nvim's `vim.hl.on_yank`): the selection's ground, under the
    // selection as the secondaries are. It lights no line numbers: nothing
    // is selected there.
    let flashed = match peek.is_none() && config.editor.yank_flash {
        true => editor.yank_flash(),
        false => Vec::new(),
    };
    // **The lines a selection touches** carry their number in the writing's
    // ink rather than the furniture's (as Zed, VS Code and helix
    // light theirs). A run ending just past a line break does not light the
    // line after it: `x` takes the break, not the next line.
    let lit_lines: Vec<(usize, usize)> = std::iter::once((sel_start, sel_end))
        .chain(secondary.iter().copied())
        .map(|(from, to)| {
            let last = to.saturating_sub(1).max(from).min(rope.len_chars());
            (rope.char_to_line(from.min(rope.len_chars())), rope.char_to_line(last))
        })
        .collect();
    let lit = |line: usize| lit_lines.iter().any(|&(a, b)| a <= line && line <= b);
    // **The cell you are standing on** (#229). Insert is confined to it, and
    // the column name in the status line is not enough of a sign — a table
    // you are editing would look exactly like a table you are not. The grid
    // renderer says this too (#118: a cursor row banded at `HEAD`, the cell
    // itself at `SELECTION`); this is the same answer for the table that is
    // drawn as part of a page.
    //
    // A rung quieter than the grid's, because here the ground is competing with
    // prose and with a real selection: the cell takes `HEAD`, so a selection
    // inside it — `SELECTION`, one rung louder and patched on afterwards — is
    // still the ground you see first.
    //
    // The **box**, not the content: a `|` table's padding is the column's own
    // width, and an empty cell has no content to tint at all.
    //
    // Asked of the **region**, not of `:table` being on. `j`, `G`, a search and
    // the mouse all walk the cursor out of a `|` table — into the prose under
    // it, or onto a table quoted inside a fence — and nothing puts `:table`
    // away when they do; `cell_position` answers「cell 0」for any line at all,
    // so the ground would be drawn on prose. The rule row goes with them: it is
    // the drawing of the alignments, `clear_cell` refuses it and
    // `move_cell_row` steps over it, so a ground saying「an edit lands here」
    // would be a lie.
    //
    // Either kind of region: a block recognised in a document (#216) stops
    // where its delimiter does, and the tint is the only thing on the page
    // that says where that is.
    let cell = match peek.is_none() && !editor.grid_has_the_pane() {
        true => editor.prose_region().and_then(|region| {
            editor
                .cell_position()
                .filter(|&(line, _)| region.holds(line) && !region.is_rule(line))
                .and_then(|(line, at)| editor.cell_box(line, at))
        }),
        // A whole-file grid draws its own cell, and the peek pane is showing
        // somebody else's buffer — the cursor is not in it.
        false => None,
    };
    let show_segmentation = editor.segmentation_visible();
    let mark = editor.word_mark();
    let show_markup = editor.markup_visible();
    // The measure is counted in *text*: `tint_past = 80` means eighty columns of
    // writing, which is what a writer means by it. The line-number gutter is
    // furniture, not text, so it does not eat into the measure — and the tint
    // moves with the gutter rather than the writing moving under it.
    // A measure set with `:view-wrap-width 50` is where the tint starts by definition — it is the width
    // the writer asked to write to — so it stands in for the configured one,
    // **but only while it is folding rows**. `:view-wrap` (off) stops the folding and
    // keeps the number, so that `:view-wrap` on its own can put it back; tinting
    // everything past fifty, while the rows run straight
    // through it, names an edge the page no longer has. A `tint_past` out of the
    // config is a mark the reader asked for and stands either way.
    let tint_past = editor
        .measure()
        .filter(|_| editor.wrap_width().is_some())
        .unwrap_or(config.editor.tint_past);

    // Word ranges are per paragraph and consecutive rows usually share one, so
    // each paragraph the page touches is segmented once. Its Markdown runs are
    // held the same way, for the same reason.
    let mut segmented: Option<(usize, Vec<(usize, usize)>)> = None;
    let mut marked: Option<(usize, Vec<yumete_core::markdown::Span>)> = None;
    // Which block each line belongs to, walked from the top of the document
    // down to the bottom of this page — a fence opened above decides what the
    // lines below it mean, and there is no way to know that from a line alone.
    let blocks = if show_markup {
        let last = wrap::rows_from(rope, *viewport, measure, height)
            .last()
            .map_or(0, |row| row.line);
        editor.blocks_through(last)
    } else {
        Vec::new()
    };

    // 焦點模式 (#246): every row but the paragraph being written stands back a
    // rung — the same `faded()` a peeked pane recedes by, a row at a time.
    // **The 段, not the row**: a wrap point is not a unit of writing, and a
    // sentence that has just wrapped is still the sentence being written.
    //
    // Not in a pane that is only being read: that half is already a rung back.
    let focus = peek.is_none() && editor.focus();
    // 檔末換行符畫出來的那一格，若有：它的號碼欄寫 `~`，不是一個行號。
    let tail = tail_row(rope);
    let stood_back = ink.stood_back();
    let mut lines: Vec<Line> = Vec::new();
    // What the bar at the top of the page will hold, taken from the first row
    // of the table this page shows (#379).
    let mut bar_lines: Option<(Option<Line<'static>>, Option<Line<'static>>)> = None;
    // **`gw` 的標籤畫在整頁畫完之後**（#406）：一行是一個 `Line` 推進 `lines`，
    // 而 `Paragraph` 是最後一次性渲染的——在循環裏往 buffer 上塗，會被它蓋掉。
    // 所以循環裏只記座標，收尾再蓋上去（同上面那條 measure 帶子的辦法）。
    let mut label_cells: Vec<(u16, u16, String)> = Vec::new();
    // The `␊` of each row that fills the page, put past it once the page is
    // drawn: the screen row, and the selection's style when it reaches over
    // the break.
    let mut breaks_past: Vec<(u16, Option<Style>)> = Vec::new();
    // **這一趟畫了哪一段**，交給核心去算 `gw` 的落腳點（#406）。畫的這一支是唯一
    // 知道的：`page_top` 只是一個行號，而一屏放得下幾個邏輯行要問 measure。
    let on_screen = rows_on_screen(editor, rope, measure, *viewport, height);
    *span = match (on_screen.first(), on_screen.last(), scrolls, *span) {
        // A later page of a chain carries the span on to its own last row.
        (_, Some((_, b)), false, Some((a, _))) => Some((a, b.end)),
        (Some((_, a)), Some((_, b)), _, _) => Some((a.start, b.end)),
        (_, _, false, kept) => kept,
        _ => None,
    };
    // **The selection's other copies on this page** (`[editor]
    // selection_highlight`), looked for in the rows drawn and nowhere else:
    // each line's rows as one span, cut where the row loop below cuts a long
    // one, so a line of a megabyte costs the window's width. This frame's
    // rows, not the span the editor was told after the last frame: a page
    // just scrolled would light its new lines a key late.
    let copies = match peek.is_none() && config.editor.selection_highlight {
        true => {
            let keep = (left + page) * 2 + 1024;
            let mut spans: Vec<(usize, usize)> = Vec::new();
            for (_, row) in &on_screen {
                let end = row.end.min(row.start + keep);
                match spans.last_mut() {
                    Some(last) if last.1 == row.start => last.1 = end,
                    _ => spans.push((row.start, end)),
                }
            }
            editor.selection_copies(&spans, copy_rule(config))
        }
        false => Vec::new(),
    };
    // **Whitespace marks** (`[editor] whitespace`), asked row by row below:
    // inside a selection means under a ground the selection paints, so a bare
    // cursor marks nothing.
    let blank_marks = BlankMarks::of(
        config,
        peek.is_some(),
        BlankMarks::selections(editor, has_selection, (sel_start, sel_end), &secondary),
    );
    // Where the next page of a chain starts: the row after this page's last.
    // `None` once the text has run out, so a page past the end stays blank.
    let next_page = on_screen.last().and_then(|(_, row)| {
        let here = WrapAnchor { line: row.line, index_in_line: row.index_in_line };
        let next = wrap::advance(rope, here, measure, 1);
        (next != here).then_some(next)
    });
    let caret_here = on_screen.iter().any(|(_, row)| {
        row.line == cursor_pos.line && row.index_in_line == cursor_pos.index_in_line
    });
    // **The caret's screen row is read off the list the page was drawn from.**
    // The text comes out of `on_screen`, which has already spent a screen row
    // on every row and every reading; working the row out again
    // (`wrap::distance`, `page_inset`, a correction loop, a walk counting the
    // readings above) would be two derivations of one rule — the same thing
    // the caret's *column* avoids below — and when they disagree the block is
    // painted a row below the character the editor is standing on, so `d`
    // deletes a character the caret is not drawn on.
    //
    // A row that is not on the page has no right answer — `rows_on_screen`
    // drops the last row when its reading would not fit — so the caret goes
    // to the bottom of what *was* drawn, which is where clamping would put
    // it anyway.
    let caret_row = on_screen
        .iter()
        .find(|(_, row)| {
            row.line == cursor_pos.line && row.index_in_line == cursor_pos.index_in_line
        })
        .or_else(|| on_screen.last())
        .map_or(0, |&(y, _)| y);
    // The lines the indent guides go on, by screen row (`[editor]
    // indent_guides`, code files only), read before the rows are spent:
    // a line's first row only.
    let guide_rows: Vec<(usize, usize)> = match config.editor.indent_guides && editor.writes_code() {
        // A wrapped line's later rows hold its words, not its indent.
        true => on_screen.iter().filter(|(_, row)| row.starts_line()).map(|(y, row)| (*y, row.line)).collect(),
        false => Vec::new(),
    };
    // The display formulas drawn as their pictures, read before the rows are
    // spent; laid over the page once it is drawn.
    let maths_spots = match crate::maths::in_place_wanted(config) {
        true => maths_spots(editor, rope, measure, &on_screen),
        false => Vec::new(),
    };
    // **A side-by-side diff's tints** (#518): the old text's changes washed
    // with 朱, the new's with 綠, the words that changed a step louder; a
    // line moved unchanged in the quieter 藍 on both sides.
    let diff_wash = |d: &yumete_core::editor::DiffInk| match (d.moved, d.side) {
        (true, _) => crate::theme::Accent::Azure,
        (false, yumete_core::align::Side::Old) => crate::theme::Accent::Mark,
        (false, yumete_core::align::Side::New) => crate::theme::Accent::Green,
    };
    for (row_y, row) in on_screen {
        // **A filler row is page with nothing on it**: a faint ground beside
        // the lines the other column has, no number and no text.
        if row.filler {
            let band = match editor.number_fill() {
                true => ink.ground(yumete_config::rung::HEAD),
                false => ink.page(),
            };
            let ground = Style::default().bg(ink.at(yumete_config::rung::BAND));
            let room = text_area.width as usize + left;
            let line = Line::from(vec![Span::styled(" ".repeat(gutter), band), Span::styled(" ".repeat(room), ground)]);
            lines.push(scrolled(line, gutter, left));
            continue;
        }
        let diff_ink = editor.diff_ink(row.line).filter(|d| d.changed);
        // The screen row it is drawn on, for a hover panel's places on it.
        let screen_y = text_area.y + row_y as u16;
        // Which palette this row is drawn off. Everything below asks `ink`, so
        // the whole of 焦點模式 is this one decision. The gutter goes with the
        // row: a line number is the row's own furniture, unlike the 縱書 number
        // band, which is the page's.
        let ink = match focus && row.line != cursor_line {
            true => stood_back,
            false => ink,
        };
        // **一行再長，一幀畫出來的也只有窗口那麼寬。**
        //
        // `:view-wrap` (off) 把一段變成一行，而一行四十兆的檔上把**整整兩千萬個
        // 字符**拷成一個 `String`、再拆成一個 `Vec<char>`，底下每一道樣式都在那上面
        // 走一遍的話，一幀要十幾秒——慢的不是檔有多大，是這一行有多長。
        //
        // 窗口右邊之外的東西本來就不畫（`scrolled` 砍掉左邊 `left` 格，右邊由
        // ratatui 截掉），所以只取夠畫的那一截。上限放得很寬——一格一個字符算，
        // 再加一千個——於是正常的稿子一行都碰不到它，碰到的只有這一種。
        let keep = (left + page) * 2 + 1024;
        let row_end = row.end.min(row.start + keep);
        // 截了的那一行就不再是「走到行尾」的那一行：行尾那一格的光標與選區在
        // 屏幕外面，畫出來會多一格反白。
        let ends_line = row.ends_line && row_end == row.end;
        let text: String = rope.slice(row.start..row_end).to_string();
        let mut spans = Vec::new();
        if gutter > 0 {
            // A continuation row carries no number: the number belongs to the
            // paragraph, and repeating it down a wrapped paragraph would read as
            // several paragraphs of the same number.
            // 診斷那一欄（若有）在最左，號碼那一條從它右邊開始。
            let numbers = gutter - problem_gutter;
            let label = if row.starts_line() {
                gutter_text(row.line, cursor_line, numbers, mode, Some(row.line) == tail)
            } else {
                " ".repeat(numbers)
            };
            // A rung, not `DIM`: several terminals ignore DIM outright, and a
            // line number that is the same colour as the writing is worse than
            // no line number.
            let band = match editor.number_fill() {
                true => ink.ground(yumete_config::rung::HEAD),
                false => ink.page(),
            };
            // 朱 on the number of the row the current hit is on. **The number
            // is kept** — an arrow in its place would take away the one thing
            // the gutter is for, which is saying *which* line; a coloured
            // number says both at once and costs no column.
            // A line pinned beside its partner (`:diff-align`) says so on its
            // number, in the marker's ink; one still waiting is underlined.
            let pinned = row.starts_line().then(|| editor.diff_anchor_at(row.line)).flatten();
            let band = match (hit_line == Some(row.line), lit(row.line)) {
                _ if pinned == Some(true) => band.fg(ink.marker()).add_modifier(Modifier::BOLD),
                _ if pinned == Some(false) => band.fg(ink.marker()).add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                (true, _) if row.starts_line() => band.fg(ink.mark()).add_modifier(Modifier::BOLD),
                (_, true) => band.fg(ink.text()),
                _ => band.fg(ink.furniture()),
            };
            // **helix 的五欄，照它的次序**（`GutterConfig::default`）：
            // 診斷、空、號碼、空、改動條。頭尾兩欄各一格，中間兩格空氣就是
            // `GUTTER_AIR` 本來留着的——所以散文稿一格都没多。
            //
            // 診斷只畫在段首那一列：它說的是「這一行」，而折行折出來的每一列並
            // 不是一行的開頭（同 `diff_mark` 裏剪口那一條理由）。
            if problem_gutter > 0 {
                match row.starts_line().then(|| editor.problem_on_line(row.line)).flatten() {
                    None => spans.push(Span::styled(" ", band)),
                    Some(severity) => {
                        spans.push(problem_cell(severity, ink, band));
                        // **The sign has every diagnostic of its line** in a
                        // hover panel; the lane has room for one mark.
                        crate::hover::offer(Rect::new(text_area.x, screen_y, problem_gutter as u16, 1), false, |_| {
                            crate::hover::problem_words(editor.problems_here().iter().filter(|p| p.line == row.line))
                        });
                    }
                }
                spans.push(Span::styled(" ", band));
            }
            let head: String = label.chars().take(numbers - GUTTER_AIR + 1).collect();
            spans.push(Span::styled(head, band));
            // 貼着正文的那一格歸 git（改動條，#55/#298）。
            // Not in a side-by-side diff: the wash says it there.
            match (!editor.diff_in_view()).then(|| diff_mark(editor, &row)).flatten() {
                None => spans.push(Span::styled(" ", band)),
                Some(change) => {
                    spans.push(diff_cell(change, ink, band));
                    // **The bar has the text from before the change** in a
                    // hover panel; the cell has room for its colour.
                    crate::hover::offer(Rect::new(text_area.x + gutter as u16 - 1, screen_y, 1, 1), false, |_| {
                        crate::hover::change_words(editor.change_on(row.line).map_or(&[], |run| run.was.as_slice()))
                    });
                }
            }
        }
        // The paragraph opens two squares in, the way a Chinese paragraph is
        // marked — and the blank line it replaces costs a whole row.
        let indent = measure.indent_of(row.line, &wrap::line_head(rope, row.line), usize::from(!row.starts_line()));
        if indent > 0 {
            spans.push(indent_span(indent, editor, ink));
        }

        // Three layers, composed rather than fighting: Markdown sets the ink
        // and the weight, the word overlay and the selection set the ground.
        // Not an if/else where one wins, or a bold word inside a selection
        // would lose its bold and a heading its colour the moment the overlay
        // came on.
        let row_len = row_end - row.start;
        // **A tab is drawn as the cell it occupies** (#374). The editor counts
        // a tab as one cell — `grapheme_width` gives every ASCII byte one, and
        // the space it advances over is drawn beside it — but `unicode-width`
        // answers `None` for a control character, so ratatui laid the tab out
        // in *no* cell at all and the row came up one short of the column the
        // caret was told it was in. Replaced, never taken off: one character,
        // one cell, exactly as the grid replaces a wall below.
        // …and **every other control character is drawn as its picture**
        // (#398). A NUL left alone reaches the terminal as a NUL: the cell it
        // was charged for comes out blank, so a file with one in it looks like
        // a file with nothing there. Unicode has a block for exactly this —
        // `␀` `␁` … `␡`, one cell each, which is the cell the editor already
        // measured — so the byte stays in the buffer and gets a face on the
        // page. A lone `\r` is **not** among them: `wrap::line_text` takes it
        // off with the rest of the break, so it never reaches this row at all
        // — which is #395, and a different question (is it a line?).
        // **哪幾格本來是 tab**，下面要給它們和它們拉出來的那一段同一個底色。
        let mut tabs: Vec<usize> = Vec::new();
        let mut chars: Vec<char> = text
            .chars()
            .enumerate()
            .map(|(i, c)| match c {
                '\t' => {
                    tabs.push(i);
                    ' '
                }
                _ => yumete_cjk::control_picture(c).unwrap_or(c),
            })
            .collect();
        // …and **a combining mark with nothing to combine with gets a dotted
        // circle**, for the same reason and in the same cell the
        // editor had already charged it.
        yumete_cjk::show_orphan_marks(&mut chars);
        // The block grounds the whole row; the inline runs are patched onto it.
        // **The page is painted.** Until this line, the manuscript itself was
        // drawn with no colour at all — the terminal's own ink on the
        // terminal's own ground — while 墨香 dressed five panels around it. A
        // theme that does not own its ground cannot promise anything about
        // contrast, because every tint in it is measured against a colour the
        // editor has never seen.
        let block = blocks.get(row.line).copied();
        // A table's ground stops at its last `|` — unless it is inside a
        // `:::`, where the callout's own wash carries on to the edge under it.
        use yumete_core::markdown::Block as Blk;
        let table_in = match block {
            Some(Blk::Table { inside, .. }) => Some(inside),
            _ => None,
        };
        let row_is_a_table = matches!(table_in, Some(None));
        // Which callout this row is inside, whatever kind of block it is — the
        // fill below is the callout's, so a fence or a quote in a `:::` reaches
        // the edge the way the prose around it does (#468).
        let in_callout = match block {
            Some(Blk::Table { inside, .. }) | Some(Blk::Quote { inside }) | Some(Blk::Code { inside }) => inside,
            _ => None,
        };
        let ground = ink
            .page()
            .patch(block.and_then(|b| block_style(b, ink)).unwrap_or_default());
        // The fill behind a table inside a callout is the **callout's**, so the
        // block still reaches the edge as a block; the table's band is only
        // under the row itself.
        let fill = match in_callout {
            Some(callout) => ink
                .page()
                .patch(block_style(Blk::Container(callout), ink).unwrap_or_default()),
            None => ground,
        };
        // The row the current hit is on, banded — 「在哪一行」 answered before
        // you have found the word itself.
        //
        // Warning: **The fill takes it too** (#469). `fill` was snapshotted from
        // `ground` above and this line shadows `ground` alone, so without this
        // the band stops at the last character instead of crossing the row —
        // and with `ground = "terminal"`, where the band is the *only* thing
        // that ever gives `fill` a background, it is not drawn past the text
        // at all.
        let (ground, fill) = match hit_line == Some(row.line) {
            true => {
                let band = ink.ground(yumete_config::rung::BAND);
                (ground.patch(band), fill.patch(band))
            }
            false => (ground, fill),
        };
        // A changed line of a side-by-side diff, washed across the row.
        let (ground, fill) = match &diff_ink {
            Some(d) => {
                let wash = Style::default().bg(ink.washed(diff_wash(d)));
                (ground.patch(wash), fill.patch(wash))
            }
            None => (ground, fill),
        };
        // 焦點模式 has to name its ink out loud on a page that has none of its
        // own. With `[theme] ground = "terminal"` the page's style is empty on
        // purpose — the reader's palette — so standing a row back by swapping
        // palettes changes nothing that ever reaches a cell, and `:view-focus`
        // would be a silent no-op for everybody who gives the ground back while
        // the status line says 「焦點：開」. The 縱書 page does the same
        // (`vertical.rs`).
        let ground = match focus && row.line != cursor_line && ground.fg.is_none() {
            true => ground.fg(ink.text()),
            false => ground,
        };
        // 所見即所得: the markup comes off the page. It is dropped from what is
        // *drawn*, not from the buffer — and never on the construct the cursor
        // is in, so the cursor is never inside text that is not on the screen.
        let hide = editor.hidden_on_line(row.line);
        let drawn_runs = editor.drawn_runs_on_line(row.line);
        let start_in_line = row.start - rope.line_to_char(row.line);
        let shown: Vec<bool> = (0..chars.len())
            .map(|i| {
                let at = start_in_line + i;
                !hide.iter().any(|&(a, b)| at >= a && at < b)
            })
            .collect();
        // **Text on the page the file has no bytes for** (Feature #210): the
        // candidate being typed, a table's padding. Anchored at a column and
        // drawn before the character there, which is exactly where the measure
        // charged it — so the caret, `j` and the mouse land on the same cells.
        let runs: Vec<yumete_core::drawn::Run> = drawn_runs
            .iter()
            .filter(|run| {
                run.column >= start_in_line
                    && (run.column < start_in_line + chars.len()
                        || (ends_line && run.column == start_in_line + chars.len()))
            })
            .map(|run| yumete_core::drawn::Run {
                column: run.column - start_in_line,
                text: run.text.clone(),
                ink: run.ink,
            })
            .collect();
        // A rung back from the writing, the way a reading is set: it is *about*
        // the text and is not in it, and drawn text in the text's own ink reads
        // as something that has already been written. A note (#248) is further
        // back still and in the marker's ink: it is not a word of the
        // manuscript at all, it is the editor pointing at one.
        // Ink and weight rather than a ground, because a ground on this page
        // is the *reader's* mark — the selection, the 朱 wash, the cursor's
        // band — and what is drawn here is the editor's.
        let run_style = |kind: yumete_core::drawn::Ink| match kind {
            yumete_core::drawn::Ink::Note => ground.fg(ink.marker()),
            // 與源碼形態的 `[^1]` 同一個墨色（`Kind::Footnote`），所以開不開
            // `:render` 看着是同一件東西，只是換了個寫法。
            yumete_core::drawn::Ink::Footnote => ground.fg(ink.mark()),
            // A tab is the one drawn thing with nothing written in it: what
            // shows it is the ground (#374).
            yumete_core::drawn::Ink::Tab => ground.bg(ink.at(yumete_config::rung::BAND)),
            // On the word marks' ground: it is one of them.
            yumete_core::drawn::Ink::DiffBreak => match &diff_ink {
                Some(d) => ground.bg(ink.vcs(diff_wash(d))),
                None => ground.fg(ink.quiet()),
            },
            _ => ground.fg(ink.quiet()),
        };
        // **真表格顯示** (#275): 「完全画成表格」. The `|` the writer typed *is*
        // the wall between two cells, so in this mode it is drawn as one, and
        // the `| --- |` row as the line under the head. Every glyph is one cell
        // wide and replaces one character, so nothing else on this page — the
        // caret, the wrap, the click map, #212's padding — has to know.
        let grid = editor.grid_on_line(row.line);
        // #212's padding writes the rule row's own dashes, so a rule being
        // *drawn* has to draw those too — otherwise the line stops where the
        // file's dashes stop and the rest of the row is bare.
        let runs: Vec<yumete_core::drawn::Run> = match editor.grid_rule_row(row.line) {
            false => runs,
            true => runs
                .into_iter()
                .map(|run| match run.ink {
                    yumete_core::drawn::Ink::Padding => yumete_core::drawn::Run {
                        text: run.text.chars().map(|_| '┄').collect(),
                        ..run
                    },
                    _ => run,
                })
                .collect(),
        };
        // What the *measure* was told, which is one answer per anchor: the
        // widths have to be the ones the wrap and the click map counted.
        let flat: Vec<(usize, String)> = yumete_core::drawn::flat(&runs);
        for &(at, glyph) in &grid {
            if let Some(ch) = at.checked_sub(start_in_line).and_then(|i| chars.get_mut(i)) {
                *ch = glyph;
            }
        }

        let mut styles = vec![ground; chars.len()];
        // Warning: **A table's ground starts at its first `|` as well** (#472). The
        // right edge was trimmed to the last wall and the left was not, so a
        // table indented inside a list item wore a two-cell tab sticking out
        // to the left of it. The indent is the list's, not the table's.
        if row_is_a_table {
            // What is under a table is the page, or the callout it sits in —
            // `fill` is the table's own band here, which is the thing being
            // trimmed away.
            let under = match in_callout {
                Some(_) => fill,
                None => ink.page(),
            };
            let indent = chars.iter().take_while(|c| c.is_whitespace()).count();
            for style in styles.iter_mut().take(indent) {
                *style = under;
            }
        }
        // **一個 tab 的八格是同一塊。**
        //
        // 一個 tab 在這裏是**一格真字符 ＋ 一段畫出來的空白**（`tab_stops_on_line`），
        // 而那一段有自己的底色（`Ink::Tab`），真字符那一格若走頁面的底色，八格裏
        // 七格一個色、第八格另一個色，看着像畫錯了。
        //
        // 只給**拉出過那一段**的 tab 上色：表格拿 tab 當分隔符的時候它就是一堵牆，
        // 不拉空白，也不該有底色（見 `Editor::wall_columns`）。
        for &at in &tabs {
            let pulled = runs
                .iter()
                .any(|r| r.ink == yumete_core::drawn::Ink::Tab && r.column == at);
            if let (true, Some(style)) = (pulled, styles.get_mut(at)) {
                *style = run_style(yumete_core::drawn::Ink::Tab);
            }
        }
        // Where a `==highlight==` covers this row, in this row's own indices,
        // so the cell ground below can step around it.
        //
        // **The run, not the colour.** 「The ground here is already `wash`」
        // would be the wrong test: `wash` has three painters — a highlight, a
        // `::: danger` container, and the current search hit — so a `|` table
        // inside a callout would have every character of every row already
        // washed, the cell ground skipped on all of them, and the mode drawing
        // nothing at all.
        let mut highlighted: Vec<(usize, usize)> = Vec::new();

        if show_markup {
            let start_in_line = row.start - rope.line_to_char(row.line);
            let runs = match &marked {
                Some((line, runs)) if *line == row.line => runs,
                _ => {
                    // Inside a fence or a page's metadata nothing is markup;
                    // colouring `**` there misreports what the file says.
                    let block = blocks.get(row.line).copied().unwrap_or_default();
                    marked = Some((row.line, editor.markup_line_in(row.line, block)));
                    &marked.as_ref().unwrap().1
                }
            };
            for run in runs.iter().filter(|r| r.kind == yumete_core::markdown::Kind::Highlight) {
                let a = run.start.saturating_sub(start_in_line);
                let b = run.end.saturating_sub(start_in_line).min(chars.len());
                highlighted.push((a.min(b), b));
            }
            // A Typst manuscript takes its colours from its syntax tree;
            // everything else, and Typst where the tree does not speak, from
            // the markup runs.
            let colours = tree_colours(editor, row.line, ink);
            let painted = colours.as_deref().unwrap_or(runs);
            // A line of a code body has the block's code ink under it, and
            // what the tree leaves uncoloured there is writing — the `第` of
            // `[第#n卷]` — so it starts from the page's ink.
            if colours.is_some() && matches!(blocks.get(row.line), Some(yumete_core::markdown::Block::Code { .. })) {
                for style in styles.iter_mut() {
                    *style = style.fg(ink.text());
                }
            }
            for run in painted {
                let a = run.start.saturating_sub(start_in_line);
                let b = run.end.saturating_sub(start_in_line).min(chars.len());
                // Patched onto the block's ground rather than replacing it, so
                // a bold word inside a `::: warning` keeps both.
                for (i, style) in styles.iter_mut().enumerate().take(b).skip(a.min(b)) {
                    let ch = chars.get(i).copied();
                    *style = style.patch(markup_style_at(run, painted, i + start_in_line, ch, ink));
                }
            }
            for (a, b, tag) in comment_tag_styles(|| rope.line(row.line).chars().collect(), painted, ink) {
                let (a, b) = (a.saturating_sub(start_in_line), b.saturating_sub(start_in_line).min(chars.len()));
                for style in styles.iter_mut().take(b).skip(a.min(b)) {
                    *style = style.patch(tag);
                }
            }
            // A list item's `-` or `3.` in the theme's colour: a borrowed
            // theme's, or 墨香's gold.
            let item = matches!(
                blocks.get(row.line),
                Some(yumete_core::markdown::Block::Item { .. })
            );
            let colour = ink.pinned(|p| p.list_mark).or_else(|| ink.prose(|p| p.list_mark));
            if item && start_in_line == 0 {
                let line: String = chars.iter().collect();
                if let (Some(at), Some(color)) = (list_mark(&line), colour) {
                    // A task's box is part of its marker. Not in a
                    // borrowed theme, whose own rules have no colour for it.
                    let boxed: String = line.chars().skip(at.end).take(4).collect();
                    let end = match ink.borrowed() {
                        false if matches!(boxed.as_str(), " [ ]" | " [x]" | " [X]") => at.end + 4,
                        _ => at.end,
                    };
                    for style in styles.iter_mut().take(end).skip(at.start) {
                        *style = style.fg(color);
                    }
                }
            }
            // …and a quotation's `>`, which Zed colours apart from its words.
            let quoted = matches!(
                blocks.get(row.line),
                Some(yumete_core::markdown::Block::Quote { .. })
            );
            if quoted && start_in_line == 0 && ink.borrowed() {
                if let Some(color) = ink.pinned(|p| p.quote_mark) {
                    let lead = chars.iter().take_while(|c| matches!(c, ' ' | '\t' | '>')).count();
                    for (c, style) in chars.iter().zip(styles.iter_mut()).take(lead) {
                        if *c == '>' {
                            *style = style.fg(color);
                        }
                    }
                }
            }
        }

        // **The input's own colours** (`ye --pager`), over the page's and
        // under everything the reader asked for since: the selection, the
        // search hits and the caret are laid after this.
        let inked = buffer.input_ink_on_line(row.line);
        if !inked.is_empty() {
            let start_in_line = row.start - rope.line_to_char(row.line);
            for run in inked {
                let a = run.start.saturating_sub(start_in_line);
                let b = run.end.saturating_sub(start_in_line).min(chars.len());
                for style in styles.iter_mut().take(b).skip(a.min(b)) {
                    *style = input_ink_style(&run.ink, *style, ink.page());
                }
            }
        }

        // Furniture, not writing: a rule is the same rung as the gutter it
        // lines up under. Set after the markup so a table inside a `::: note`
        // keeps the container's ground and still draws its own shell.
        for &(at, _) in &grid {
            if let Some(style) = at
                .checked_sub(start_in_line)
                .and_then(|i| styles.get_mut(i))
            {
                *style = style.fg(ink.furniture()).remove_modifier(Modifier::BOLD);
            }
        }

        // **A wiki name is underlined with dots** (#287, §5.8.4): told apart
        // from a link's solid line by shape, which survives any theme. The
        // cells ask for it with a modifier bit only `backend::Dotted` reads.
        let wiki = editor.wiki_marks_on_line(row.line);
        let wiki_color = editor.wiki_mark() == yumete_core::wiki::Mark::Color;
        if !wiki.is_empty() {
            let start_in_line = row.start - rope.line_to_char(row.line);
            // Inside a link the link wins; the core leaves those names out
            // (`Editor::wiki_marks_on_line`).
            for &(a, b) in &wiki {
                let a = a.saturating_sub(start_in_line);
                let b = b.saturating_sub(start_in_line).min(chars.len());
                for style in styles.iter_mut().take(b).skip(a.min(b)) {
                    *style = match wiki_color {
                        true => style.fg(ink.gold()),
                        false => style.add_modifier(Modifier::UNDERLINED | crate::backend::DOTTED),
                    };
                }
            }
        }

        // Warning: **Not `&& !has_selection`** (#450). That would put the overlay
        // out on **every paragraph on the screen** the moment anything was
        // selected — and in this editor a motion *is* a selection, so holding
        // `w` down would make the whole page flash: 選到單字 (a bare cursor, no
        // selection) it comes back, 選到多字詞 it goes out again, once a
        // keystroke.
        //
        // There is nothing to avoid. The selection's own ground is painted
        // further down, **after** this, and patched over whatever is here — so
        // the cells it covers never show a word tint, and the cells it does
        // not cover have no reason to lose one.
        if show_segmentation {
            let page_bg = ink.page().bg;
            let page_fg = ink.page().fg;
            // Tint each word with an alternating background (Feature #24). The
            // words are the paragraph's, sliced to this row, so a word split by
            // a wrap keeps one colour across the break.
            let words = match &segmented {
                Some((line, words)) if *line == row.line => words,
                _ => {
                    segmented = Some((row.line, editor.segment_line(row.line)));
                    &segmented.as_ref().unwrap().1
                }
            };
            let start_in_line = row.start - rope.line_to_char(row.line);
            let visible =
                |&&(a, b): &&(usize, usize)| b > start_in_line && a < start_in_line + row_len;
            // Which word of the paragraph the row opens on, so the two colours
            // keep alternating across the break instead of restarting.
            // The word's index *in the paragraph* picks its colour, so the two
            // keep alternating across a wrap instead of restarting each row.
            for (n, &(a, b)) in words.iter().enumerate().filter(|(_, w)| visible(w)) {
                // One tint, every other word, and bare page between: the pair
                // of tints it replaces differed by *temperature* at 1.04 and
                // 1.07 against the ground, so one read as the ground and the
                // other as a stain.
                if n % 2 != 0 {
                    continue;
                }
                let a = a.saturating_sub(start_in_line);
                let b = (b - start_in_line).min(chars.len());
                for style in styles.iter_mut().take(b).skip(a.min(b)) {
                    match mark {
                        // Only where nothing has already claimed the ground. A
                        // word tint is the quietest of the three layers — it
                        // must not rub out a `==highlight==`, which exists *to
                        // be* a ground, nor a container's own colour. The page
                        // itself is not a claim: every style on the row starts
                        // from it since the paper is painted, and reading
                        // that as taken would leave the overlay with
                        // nowhere it is allowed to draw.
                        WordMark::Tint => {
                            if style.bg.is_none() || style.bg == page_bg {
                                *style = style.bg(ink.word());
                            }
                        }
                        // The other ink asks the opposite question: the ground
                        // is left alone — a highlight or a container keeps it —
                        // and the *writing* takes the mark.
                        //
                        // Warning: **Whatever colour it already has, stepped back**
                        // (#461). Drawing only where the writing is plain, so a
                        // link's 藍 or a heading's 金 is not rubbed out, would
                        // leave a link four lines long with no word boundaries
                        // in it at all. Stepping the colour that is there keeps
                        // the colour *and* the boundary.
                        WordMark::Ink => {
                            let from = style.fg.or(page_fg).unwrap_or(ink.text());
                            *style = style.fg(ink.marked(from, yumete_config::rung::WORD_INK));
                        }
                        // The same question again, answered with hue instead
                        // of weight (#501) — see [`Ink::word_hue`].
                        WordMark::Color => {
                            let from = style.fg.or(page_fg).unwrap_or(ink.text());
                            // `None` where the writing already has a colour of
                            // its own — a heading's 金, a link's 藍. See
                            // [`Ink::word_hue`].
                            if let Some(hue) = ink.word_hue(from) {
                                *style = style.fg(hue);
                            }
                        }
                        // **Nothing on the writing at all**: a rule under the
                        // word, and bare line between. 橫排 can underline the
                        // whole word because the break between two runs of it
                        // *is* the boundary; 縱書 cannot (there a continuous
                        // underline is one tick per character), so that page
                        // marks each word's last cell instead.
                        // Warning: **Never on a cell that is underlined already.** A
                        // link's underline is its own and it wins: 「链接就是用
                        // 链接颜色 overwrite 掉分词下划线」. Composing the two was
                        // tried (the table-band-over-a-callout trick) and came
                        // out `#002857` — a black line on a dark page.
                        WordMark::Line
                            if !style.add_modifier.contains(Modifier::UNDERLINED) =>
                        {
                            *style = style
                                .add_modifier(Modifier::UNDERLINED)
                                .underline_color(ink.word_rule());
                        }
                        WordMark::Line => {}
                    }
                }
            }
        }

        // Past the measure, tinted. Information even with soft wrap on: it
        // says this row has run past the length the writer wants a sentence to
        // be, which is what somebody breaking long ones by hand is looking for.
        if tint_past > 0 {
            // Warning: **一個 `char` 一個樣式，而寬度是字簇的**（#422）：`cells_per_char`
            // 把字簇的格數記在它第一個 `char` 上，後面那幾個記 0。逐字加的話，一行
            // 上每有一個 `Warning: `，尺子就往後挪一格。
            let cells = yumete_cjk::cells_per_char(&chars);
            let mut column = 0;
            for i in 0..chars.len() {
                if column >= tint_past {
                    styles[i] = styles[i].bg(ink.at(yumete_config::rung::BAND));
                }
                column += cells[i];
            }
        }

        // The cell first, so that everything louder — the selection, the hit —
        // still goes over it.
        if let Some((from, to)) = cell {
            if to > row.start && from < row_end {
                let a = from.saturating_sub(row.start).min(chars.len());
                let b = to.saturating_sub(row.start).min(chars.len());
                // **The cell is the two walls, and nothing in between** (#407).
                // A `HEAD` ground under the selection's `SELECTION` is one
                // rung apart at the paper end — far enough to measure and not
                // far enough to read, so the selection made by `w` could not be
                // told from the cell. Which cell you are in is said by a
                // *mark* — the two walls, in the one colour on the page that is
                // not a quantity of ink — and the only thing using a ground is
                // the selection.
                let gold = Style::default().fg(ink.gold());
                for edge in [a.checked_sub(1), (b < styles.len()).then_some(b)] {
                    if let Some(style) = edge.and_then(|i| styles.get_mut(i)) {
                        *style = style.patch(gold);
                    }
                }
            }
        }

        // 次選區墊在主選區之前。不變式保證它們不重疊，所以這個次序眼下看不出分別；
        // 寫成這樣是因為「主選區壓在最上面」是這一族唯一不許被推翻的次序。
        let reach = row.start + row_len + usize::from(ends_line);
        let mut break_cell = "";
        // **A cursor on the line break is drawn there** (as helix
        // draws it): one blank cell after the row, as the primary selection's
        // break is. Cut off at the row's last character, `C` from the end of
        // a line would make a cursor nobody sees.
        // The end of the file is such a place too, on its last row.
        let row_end_at = row.start + row_len;
        let ends_file = row_end_at == rope.len_chars();
        for &(from, to) in secondary.iter().chain(&flashed) {
            if to > row.start && from < reach {
                let a = from.saturating_sub(row.start).min(row_len);
                let b = (to - row.start).min(row_len);
                for style in styles.iter_mut().take(b).skip(a) {
                    *style = style.patch(sel_style);
                }
            }
            if (ends_line || ends_file) && from <= row_end_at && to > row_end_at {
                break_cell = " ";
            }
        }

        // The selection's ground goes over everything, because it is the answer
        // to "what would an edit take" and nothing may obscure that.
        if has_selection && sel_end > row.start && sel_start < reach {
            let a = sel_start.saturating_sub(row.start).min(row_len);
            let b = (sel_end - row.start).min(row_len);
            for style in styles.iter_mut().take(b).skip(a) {
                *style = style.patch(sel_style);
            }
            if ends_line && sel_end > row.start + row_len {
                break_cell = " ";
            }
            // **A flash over the selection is drawn reversed**: helix's `y`
            // leaves the text selected, and the selection's ground over the
            // selection's ground would show nothing.
            for &(from, to) in &flashed {
                let (from, to) = (from.max(sel_start), to.min(sel_end));
                if from < to && to > row.start && from < reach {
                    let a = from.saturating_sub(row.start).min(row_len);
                    let b = (to - row.start).min(row_len);
                    for style in styles.iter_mut().take(b).skip(a) {
                        *style = ink.reversed(*style);
                    }
                }
            }
        }

        // The reading goes above the row it reads — pushed after the row's
        // own spans are styled, because it is placed by the columns the row
        // is actually drawn in.
        let drawn = Drawn {
            chars: &chars,
            shown: &shown,
            flat: &flat,
        };
        // **The bar at the top of the page** (#379), filled from the *first*
        // row of the table the page is showing — the numbers and the names have
        // to stand over the columns as that row draws them, so they are placed
        // by the same `Drawn` and the same lead the row itself is placed by.
        // Anything else and the bar names one column while pointing at another.
        if head.is_some_and(|bar| bar.height > 0) && bar_lines.is_none() {
            let cells = editor.table_cells_on_line(row.line);
            if !cells.is_empty() {
                let start_in_line = row.start - rope.line_to_char(row.line);
                let lead = gutter + indent;
                let names = editor.table_headings();
                // **The pinned copy wears what the real header wears** (#477).
                // The bar is the table's own top two rows brought up the page,
                // and it was drawn on the page in furniture grey while the row
                // it stands for is banded at 第 82 檔 in 金 — so a scrolled
                // table's header read as something floating outside the table
                // rather than the top of it.
                let head_ground = match table_row_depth(0) {
                    Some(depth) => Style::default().bg(ink.over(ink.paper(), depth)),
                    None => ink.page(),
                };
                let above = Above { ink, ground: head_ground, gutter, drawn, lead };
                bar_lines = Some((
                    labels_line(&cells, |i| (i + 1).to_string(), above, start_in_line),
                    labels_line(
                        &cells,
                        |i| names.get(i).cloned().unwrap_or_default(),
                        Above { ground: head_ground.fg(ink.gold()), ..above },
                        start_in_line,
                    ),
                ));
            }
        }
        // **Whether** the row is bought is `row_has_reading`'s answer and only
        // its own — `rows_on_screen` spends the screen row off that same
        // function, and the mouse, the scroll and the caret are all placed by
        // it. `reading_line` says *what* goes in the row it bought. Asking the
        // second one whether the row exists drifts the whole page up a row
        // whenever the two disagree, and they disagree twice: a ruby group the
        // wrap cut in half is drawn over the row its base **begins** on, so the
        // tail row buys a reading nobody will draw; and 疏排's row of air is
        // only reached when the line has no ruby at all, so `:view-margin always` over a
        // line that does have some loses its air row too.
        if row_has_reading(editor, rope, &row) {
            // Warning: **The row above belongs to the block below it** (#464). This
            // took the page's own ground, and a `:::` with a table in it was
            // cut in half: the 列號 row over the table came out page-coloured,
            // a bare stripe straight across the callout. A reading over a line
            // of a quote had the same hole.
            //
            // Not the table's band, though — that one belongs to the row
            // itself, and a ruler wearing it would read as another row of the
            // table.
            // A plain table's ruler sits on the page — the table's own band
            // belongs to its rows, and a ruler wearing it reads as one. Inside
            // a callout it is a line of the callout like any other, and the
            // wash has to run under the numbers as well as past them: half a
            // row of page is a notch cut in the box (#468).
            let over = match row_is_a_table {
                true => ink.page(),
                false => fill,
            };
            let above = Above { ink, ground: over, gutter, drawn, lead: gutter + indent };
            let mut reading = reading_line(editor, above, rope, &row)
                .unwrap_or_else(|| Line::from(Span::styled("", over)));
            if over.bg.is_some() {
                reading.spans.push(Span::styled(
                    " ".repeat(text_area.width as usize + left),
                    over,
                ));
            }
            lines.push(scrolled(reading, gutter, left));
        }

        // **別的那幾處命中，墊在最底下一層**——站着的那一處畫在它之後，所以蓋
        // 在它上面。兩層的次序就是它們的要緊程度。
        //
        // The selection's copies wear the same ground: both say 「this too」.
        // None of them overlaps a selection, so this layer coming after the
        // selection's hides nothing.
        //
        // The words a side-by-side diff marks go under them all: they are
        // the page's, and the reader's marks are laid over the page.
        if let Some(d) = &diff_ink {
            // `vcs`, as the change popup's words: on a row already washed,
            // `short_wash` is too near that ground to be told from it.
            let mark = Style::default().bg(ink.vcs(diff_wash(d)));
            for range in &d.marks {
                let a = range.start.saturating_sub(start_in_line).min(chars.len());
                let b = range.end.saturating_sub(start_in_line).min(chars.len());
                for style in styles.iter_mut().take(b).skip(a) {
                    *style = style.patch(mark);
                }
            }
        }
        for (from, to) in search_marks.iter().chain(&copies) {
            if *to > row.start && *from < row_end {
                let a = from.saturating_sub(row.start).min(chars.len());
                let b = to.saturating_sub(row.start).min(chars.len());
                for style in styles.iter_mut().take(b).skip(a) {
                    *style = style.patch(faint_style);
                }
            }
        }

        // **The Unicode alarm** (#252): the cell after a hidden
        // control, and a space that is not a space. Under the hits, which
        // the reader asked for.
        if config.editor.unicode_alarm {
            for i in yumete_core::alarm::cells(&chars) {
                if let Some(style) = styles.get_mut(i) {
                    *style = style.patch(alarm_style);
                }
            }
        }

        // …and the hit itself, over everything else on the row.
        if let Some((from, to)) = hit {
            if to > row.start && from < row_end {
                let a = from.saturating_sub(row.start).min(chars.len());
                let b = (to.saturating_sub(row.start)).min(chars.len());
                for style in styles.iter_mut().take(b).skip(a) {
                    *style = style.patch(hit_style);
                }
            }
        }

        // …and 配對的那一半，一格金（見上面 `partner` 那一段）。擺在最後：它只改
        // 墨色，而它上面每一層改的都是底色——所以朱底的命中、選區那一塊都還在，
        // 只有那一個括號的字變成金的。
        if let Some(mate) = partner.filter(|&m| m >= row.start && m < row_end) {
            if let Some(style) = styles.get_mut(mate - row.start) {
                *style = style.fg(ink.gold());
            }
        }

        // **Whitespace marks** (`[editor] whitespace`): a blank cell takes the
        // glyph, in the indent guide's faint ink, and nothing else — its
        // ground, the caret's place, the wrap and the click map are as they
        // were. Set last, so the markup above read the row's own spaces. A
        // tab's glyph goes in the first cell of the space it opens (the
        // drawing in front of it), or in its own cell when it opens none.
        let mut marked_tabs: Vec<usize> = Vec::new();
        let mut swaps: Vec<(usize, char)> = Vec::new();
        if blank_marks.show != yumete_core::whitespace::Show::Off {
            for at in blank_marks.on(rope, row.line, row.start, row.start + chars.len()) {
                let i = at - row.start;
                if chars.get(i) != Some(&' ') || !shown[i] {
                    continue;
                }
                let pulled = || runs.iter().any(|r| r.ink == yumete_core::drawn::Ink::Tab && r.column == i);
                match tabs.contains(&i) {
                    true if pulled() => {
                        marked_tabs.push(i);
                        continue;
                    }
                    true => swaps.push((i, blank_marks.tab)),
                    false => swaps.push((i, blank_marks.space)),
                }
                styles[i] = styles[i].fg(ink.rule());
            }
        }
        let chars: std::borrow::Cow<[char]> = match swaps.is_empty() {
            true => std::borrow::Cow::Borrowed(&chars),
            false => {
                let mut swapped = chars.clone();
                for (i, glyph) in swaps {
                    swapped[i] = glyph;
                }
                std::borrow::Cow::Owned(swapped)
            }
        };

        // Coalesce the per-character styles into as few spans as the row needs,
        // leaving out what is not on the page.
        let mut at = 0;
        let mut gi = 0;
        loop {
            while gi < runs.len() && runs[gi].column <= at {
                if runs[gi].ink == yumete_core::drawn::Ink::Tab && marked_tabs.contains(&runs[gi].column) {
                    let rest: String = runs[gi].text.chars().skip(1).collect();
                    let style = run_style(runs[gi].ink).fg(ink.rule());
                    spans.push(Span::styled(format!("{}{rest}", blank_marks.tab), style));
                    gi += 1;
                    continue;
                }
                // Padding inside the cell is part of the cell. Without this the
                // tint stops at the last character the file actually holds and
                // the column it is squaring up to stays bare — the one place
                // the drawing is *about* alignment is the one place it would
                // have looked ragged.
                // 格子沒有底色了（見上面那一段），所以補白也不必另算——它從
                // 前跟着格子的底走，好讓底色鋪滿對齊出來的那一截。
                let style = run_style(runs[gi].ink);
                spans.push(Span::styled(runs[gi].text.clone(), style));
                gi += 1;
            }
            if at >= chars.len() {
                break;
            }
            let style = styles[at];
            let mut to = at + 1;
            while to < chars.len()
                && styles[to] == style
                && shown[to] == shown[at]
                && runs.get(gi).is_none_or(|run| run.column != to)
            {
                to += 1;
            }
            // Warning: **一段不許斷在一個字的中間。**
            // 這一段是按**字符**切的，而分詞的着色也是按字符給的下標；一個詞的邊
            // 界落在基字和它的組合符號之間，那個符號就自己成了一段，而一段只有一
            // 個零寬符號**畫不出任何一格**——屏幕上 `が`（か＋U+3099）成了 `か`，
            // **換了一個字**，而稿子裏那兩個碼位都在。
            //
            // 往後吞掉後面那些零寬的，一段就總是整字整字的。
            while to < chars.len()
                && shown[to] == shown[at]
                && yumete_cjk::char_width(chars[to]) == 0
                && runs.get(gi).is_none_or(|run| run.column != to)
            {
                to += 1;
            }
            if shown[at] {
                let text: String = chars[at..to].iter().filter(|c| !c.is_control()).collect();
                spans.push(Span::styled(text, style));
            }
            at = to;
        }
        // **The line break, shown** (`:view-line-breaks`): the table's own `␊`,
        // in the gutter's ink, in the cell the break already owns — the one a
        // cursor resting on the break is drawn in, so a selection reaching
        // over it lights the mark. Drawn, never measured. **A row that fills
        // its width puts it in the cell past the page** — the scrollbar's
        // column, or the gap before the next page — where the caret after
        // that row stands too; with neither, the row goes without, since the
        // mark would have to cover the row's last character or push it onto a
        // row of its own, and the writing outranks the mark.
        // Not after a last line with no break, nor on a closed fold's line,
        // whose break is the fold's.
        let mark_break = editor.line_breaks()
            && ends_line
            && row.line + 1 < rope.len_lines()
            && !editor.fold_head(row.line);
        let fills = spans.iter().map(|s| yumete_cjk::str_width(&s.content)).sum::<usize>()
            >= text_area.width as usize + left;
        let mark_style = |bare: bool| {
            let quiet = fill.fg(ink.furniture());
            if bare { quiet } else { quiet.patch(sel_style) }
        };
        match (mark_break, fills, break_cell.is_empty()) {
            (true, false, bare) => {
                spans.push(Span::styled(yumete_cjk::LINE_FEED_PICTURE.to_string(), mark_style(bare)));
            }
            (true, true, bare) if past != PastThePage::Nothing => {
                breaks_past.push((text_area.y + lines.len() as u16, (!bare).then_some(sel_style)));
            }
            (_, _, false) => spans.push(Span::styled(break_cell, sel_style)),
            _ => {}
        }
        // **helix's end-of-line diagnostic**: the loudest message
        // of the line, two cells after its last row, in the lane's ink, cut
        // with `…` at the edge. Drawn, never measured: the caret, `j` and the
        // mouse never meet it. Not on a closed fold's line, nor in a table.
        let mut said_after_the_line = false;
        if ends_line && !row_is_a_table && !editor.fold_head(row.line) {
            if let Some((severity, message)) = editor.problem_at_end_of(row.line) {
                let used: usize = spans.iter().map(|s| yumete_cjk::str_width(&s.content)).sum();
                let room = (text_area.width as usize + left).saturating_sub(used + 2);
                if room >= 3 {
                    let colour = match severity {
                        yumete_core::problem::Severity::Error => ink.mark(),
                        yumete_core::problem::Severity::Warn => ink.amber(),
                        yumete_core::problem::Severity::Note => ink.azure(),
                        yumete_core::problem::Severity::Hint => ink.furniture(),
                    };
                    let said = format!("  {}", elide(&message, room));
                    // **…and so has the message drawn after the line**, which
                    // is only the loudest, and cut at the edge.
                    let from = text_area.x + used.saturating_sub(left) as u16 + 2;
                    let wide = yumete_cjk::str_width(&said).saturating_sub(2) as u16;
                    let to = (from + wide).min(text_area.x + text_area.width);
                    crate::hover::offer(Rect::new(from, screen_y, to.saturating_sub(from), 1), false, |_| {
                        crate::hover::problem_words(editor.problems_here().iter().filter(|p| p.line == row.line))
                    });
                    // On the row's own ground, or a banded row has a hole.
                    spans.push(Span::styled(said, fill.fg(colour)));
                    said_after_the_line = true;
                }
            }
        }
        // **The cursor line's blame** (`:view-blame`): who last committed
        // the line, when and why, in the furniture's ink, two cells after its
        // last row. Whole, or cut inside the summary, or not at all: it never
        // takes a row of its own and never covers a character. A diagnostic
        // on the line speaks first.
        if ends_line && !said_after_the_line && !row_is_a_table && !editor.fold_head(row.line) {
            if let Some(blamed) = editor.blame_at_end_of(row.line) {
                let used: usize = spans.iter().map(|s| yumete_cjk::str_width(&s.content)).sum();
                let room = (text_area.width as usize + left).saturating_sub(used + 2);
                let now = yumete_core::blame::now();
                let whole = yumete_core::blame::words(blamed, now);
                // The name and the date are the least worth drawing.
                let least = yumete_cjk::str_width(&yumete_core::say!(
                    "blame.line",
                    blamed.author,
                    yumete_core::blame::ago(blamed.time, now),
                    "…"
                ));
                if room >= least {
                    let said = format!("  {}", elide(&whole, room));
                    let from = text_area.x + used.saturating_sub(left) as u16 + 2;
                    let wide = yumete_cjk::str_width(&said).saturating_sub(2) as u16;
                    let to = (from + wide).min(text_area.x + text_area.width);
                    crate::hover::offer(Rect::new(from, screen_y, to.saturating_sub(from), 1), false, |_| {
                        crate::hover::blame_words(blamed)
                    });
                    spans.push(Span::styled(said, fill.fg(ink.furniture())));
                }
            }
        }
        // A row's ground runs its whole width, not just under its words: an
        // aside is a block on the page because it is a block on paper, and a
        // painted page is painted to the edge.
        //
        // Warning: **A table is the exception** (#460): its edge is the last `|`, not
        // the window's. A quote or a callout is a block *of the page* and takes
        // the page's width; a table is a shape **on** the page and has a width
        // of its own, so a band carried past its last wall paints page as if it
        // were table. 「表格的底色不需要延伸到整个页宽，而是表格宽度就可以了。」
        if fill.bg.is_some() && (!row_is_a_table || hit_line == Some(row.line)) {
            // A whole width of spaces, and the page truncates them. Working out
            // where the row ends and padding *exactly* the rest is one width
            // question too many: it asks `char_width`, while the columns are
            // dealt out by ratatui, and the two disagree about every East-Asian
            // ambiguous character (`—` `…` `▓`). One `——` in a fenced line and
            // the ground would stop two cells short of the edge. Over-filling
            // cannot be wrong: nothing is drawn past the area.
            // …plus what the sideways scroll will cut off the front of it, so a
            // scrolled row is still painted to the right edge.
            spans.push(Span::styled(
                " ".repeat(text_area.width as usize + left),
                fill,
            ));
        }
        if editor.showing_labels() {
            // `drawn_columns` 是「這個字在第幾格」的唯一答案——注音、列號問的
            // 都是它，標籤問的是同一件事，只是畫在行上而不是行上面。
            let column = drawn_columns(drawn, gutter + indent);
            let y = text_area.y + lines.len() as u16;
            for (at, label) in editor.labels_on_the_page() {
                if at < row.start || at >= row.start + row_len {
                    continue;
                }
                let Some(&cell) = column.get(at - row.start) else {
                    continue;
                };
                // 捲到左邊去了、或者落在行號欄上，就不畫——`scrolled` 留着行號
                // 欄、砍掉它後面 `left` 格。
                if cell < gutter + left {
                    continue;
                }
                label_cells.push((text_area.x + (cell - left) as u16, y, label.to_string()));
            }
        }
        lines.push(scrolled(Line::from(spans), gutter, left));
    }
    // `.style` paints the **whole area**, not only the rows there is writing
    // on: past the last line of a short file the page is still the page, and
    // 墨香's light page on a dark terminal made that half of the window black.
    frame.render_widget(
        Paragraph::new(with_room_for_wide_glyphs(lines)).style(ink.page()),
        text_area,
    );

    // **A display formula drawn in place** covers its own rows, the text's
    // columns only: the gutter keeps the block's line numbers. Centred in the
    // measure, the way a display formula is set on paper.
    if !maths_spots.is_empty() {
        let text = (text_area.width as usize).saturating_sub(gutter);
        let area = Rect {
            x: text_area.x + gutter as u16,
            y: text_area.y,
            width: text.min(width) as u16,
            height: text_area.height,
        };
        crate::maths::in_place(frame.buffer_mut(), ink, area, &maths_spots);
    }

    // **空手打開的那一屏**（照 vim 的開場）。
    //
    // Warning: **畫在正文裏，可它不是正文**——同 `gw` 的標籤，整頁畫完之後蓋上去。
    // 它不攔路、沒有要按的鍵：**打一個字就沒了**（`Editor::intro` 問的是「緩衝區
    // 還空着嗎」，所以不必誰去清它）。
    if editor.intro() {
        draw_the_intro(frame, editor, config, text_area);
    }

    // **標籤，蓋在那個字上。** 一個漢字兩格、兩個字母也兩格，所以蓋掉的正好是那
    // 一個字，整行一格都沒挪——Warning: 而那是這個功能成立的前提：按 `gw` 之前眼睛已經
    // 鎖定了要去的地方，版面一動那個地方就跑了。
    //
    // Warning: **和 helix 有意不同**：它在頭**兩個**字素上各放一個 overlay，西文剛好，
    // 中文就是拿兩格蓋掉四格、那一行當場縮短。見 `editor/labels.rs` 的開頭。
    if !label_cells.is_empty() {
        // Warning: **金，不是朱。** 金是這個倉裏「編輯器在說話」的顏色
        // ——鍵位行、模式詞、檔名都是它——而標籤正是編輯器在說話。朱是**搜索命中**
        // 的顏色，兩件事共用一個色，一屏六十個標籤下去就分不出哪個是命中、哪個是
        // 落腳點。
        let mark = ink.page().fg(ink.paper()).bg(ink.gold()).add_modifier(Modifier::BOLD);
        let buf = frame.buffer_mut();
        for (x, y, label) in label_cells {
            // **標籤蓋住那一個字，整行一格都沒挪**：兩個字母正好兩格，也就是一個
            // 漢字的寬度。落腳點窄過兩格的（英文的 `a`）根本不給標籤，見
            // `editor/labels.rs` 的 `LABEL`。
            //
            // Warning: **標籤可以比那個字窄**（單字母標籤那一檔）：一個
            // 字母一格，而它底下那個漢字兩格。底下那一格 ratatui 存的是
            // `Cell::reset()` ——一個**默認樣式**的空格，所以行不會錯位，可它會在
            // 一串金底標籤中間露出一格頁面底色的缺口。所以寬度不夠的補上去。
            let under = buf
                .cell((x, y))
                .map_or(1, |c| yumete_cjk::str_width(c.symbol()).max(1));
            let mut wide = 0usize;
            for g in yumete_cjk::graphemes(&label) {
                let at = x + wide as u16;
                if at >= text_area.x + text_area.width {
                    break;
                }
                if let Some(cell) = buf.cell_mut((at, y)) {
                    cell.set_symbol(g).set_style(mark);
                }
                wide += yumete_cjk::grapheme_width(g).max(1);
            }
            for n in wide..under {
                let at = x + n as u16;
                if at >= text_area.x + text_area.width {
                    break;
                }
                if let Some(cell) = buf.cell_mut((at, y)) {
                    cell.set_symbol(" ").set_style(mark);
                }
            }
        }
    }

    // **The bar, into its own region** (#379): two rows reserved at the top
    // (列號 ＋ 列名), standing apart, so it never intrudes on the text. A row
    // drawn *over* the text would be a screen row that does not belong to the
    // line it sits on, and the wrap, the caret and the click map would each
    // have to learn what that means. A region is just a region: the page
    // is two rows shorter, which is arithmetic this file already does twice.
    if let Some(bar) = head.filter(|bar| bar.height > 0) {
        let head_bar = match table_row_depth(0) {
            Some(depth) => Style::default().bg(ink.over(ink.paper(), depth)),
            None => ink.page(),
        };
        let (numbers, names) = bar_lines.unwrap_or((None, None));
        let blank = || Line::from(Span::styled("", ink.page()));
        // **The order the table's own top has**: the 列號標尺 above the head
        // row, and the head row's names under it. The bar is those two rows
        // brought up the page, so seeing it and seeing the table's real top
        // are the same sight. Warning: compare the bar to the ruler *and* what
        // the ruler sits above, or the numbers end up under the names.
        let rows = vec![
            scrolled(numbers.unwrap_or_else(blank), gutter, left),
            scrolled(names.unwrap_or_else(blank), gutter, left),
        ];
        frame.render_widget(
            Paragraph::new(with_room_for_wide_glyphs(rows)).style(head_bar),
            bar,
        );
    }

    // The margin: everything past the measure, whether or not there is writing
    // in it. Tinting only the characters that run past says nothing at all
    // when nothing does — which is exactly the case under `:view-wrap-width 50`, where
    // the rows are folded before they can reach it. A region is what a writer
    // means by a measure: this is the paper, that is the edge of it.
    //
    // Only cells nothing else has coloured, so a selection reaching into the
    // margin still reads as selected.
    if tint_past > 0 {
        let edge = text_area.x + (gutter + tint_past.saturating_sub(left)) as u16;
        // The scrollbar's column ends the margin it stands in.
        let past = u16::from(past == PastThePage::Bar && edge <= text_area.x + text_area.width);
        let buf = frame.buffer_mut();
        for y in text_area.y..text_area.y + text_area.height {
            for x in edge..text_area.x + text_area.width + past {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    if cell.bg == Color::Reset || cell.bg == ink.paper() {
                        cell.set_bg(ink.at(yumete_config::rung::BAND));
                    }
                }
            }
        }
    }

    if !guide_rows.is_empty() {
        let at = Guides { area: text_area, gutter, left, cursor_line: peek.is_none().then_some(cursor_line) };
        draw_indent_guides(frame, editor, config, rope, &guide_rows, at, ink);
    }

    tint_the_rulers(frame, editor, config, text_area, gutter, left);

    // The `␊` of the rows that fill the page, in the cell past it.
    if past != PastThePage::Nothing {
        let x = text_area.x + text_area.width;
        let buf = frame.buffer_mut();
        for (y, selected) in breaks_past {
            if let Some(cell) = buf.cell_mut((x, y)) {
                // On the ground the cell has — the page, the margin's tint —
                // unless the selection reaches over the break.
                let quiet = Style::default().bg(cell.bg).fg(ink.furniture());
                let style = selected.map_or(quiet, |sel| quiet.patch(sel));
                cell.set_symbol(&yumete_cjk::LINE_FEED_PICTURE.to_string()).set_style(style);
            }
        }
    }

    // The caret sits where the writing is, not where the source is — and
    // `wrap::position` is where that is decided, for the caret and for `j`
    // alike. Not worked out **again** here by subtracting the hidden width
    // from a column measured over the source: two derivations of one rule
    // agree about the caret and disagree about every motion, which is exactly
    // the shape this editor keeps getting wrong.
    // Clamped to the page: a caret resting past a row that exactly fills the
    // width would otherwise be drawn in the column after the last one.
    // Saturating: on a window a few columns wide `left` can pass the caret's
    // column, and the subtraction would overflow.
    // …or, with a cell past the page, in that cell: the measure opened no
    // row for it ([`Editor::caret_for_the_wrap`]).
    let x = (gutter + cursor_pos.column)
        .saturating_sub(left)
        .min(text_area.width.saturating_sub(u16::from(past == PastThePage::Nothing)) as usize);
    let caret = (
        text_area.x + x as u16,
        // …in **screen** rows, taken off `on_screen` where the page itself
        // took them: a reading spends a row of its own above the row it
        // reads, and counting those again here is what put the caret on the
        // wrong row.
        text_area.y + caret_row.min(last_row) as u16,
    );
    // The first page answers anyway, where the caret was always clamped to,
    // so a single page behaves as it did; a later page only when it has it.
    let caret = match (caret_here, scrolls) {
        (true, _) | (false, true) => Some(caret),
        (false, false) => None,
    };
    (caret, next_page)
}

/// Draw the status line of the window with the keys: where am I, and
/// nothing else.
///
/// `command_row` says whether the row below the windows exists. When it does
/// not — a window too short for two, or `[editor] command_line = false` — this
/// line has to take in the things that row would have carried: a `:` or `/`
/// being typed, a message about what just happened, the sidebar's keys, the
/// keys typed so far and the session's standing marks.
fn draw_status(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    status_area: Rect,
    tab_area: Rect,
    command_row: bool,
) {
    let ink = crate::theme::Palette::of(config);
    // **A raised strip, or a sunken one — never a reversal.** Reversing gave a
    // white bar under a dark page: the loudest thing on the screen, saying the
    // least. Sinking goes the other way, below the page instead of above it,
    // and on a light theme there is nothing below white so the strip rises
    // as before (`Palette::sunken`).
    let bar = status_bar_style(config);
    // The sidebar does not take the whole status line to list its keys. It has
    // the row below for that, and taking this one as well would mean losing
    // the file name and the position for as long as the sidebar has focus.
    // **The second of the three is the mode word**, and it is empty on every
    // shape of this line but the last: the sidebar's own row starts with its
    // keys, and an open prompt starts with `:` or 「搜索:」. Only the ordinary
    // line begins with the mode, and only it gets the gold below.
    let (status, mode, tail, spans) = if editor.sidebar_focused() && !command_row {
        let keys = say!("ui.sidebar-mode", editor.sidebar_keys());
        let readout = char_info(editor, config);
        let used = yumete_cjk::str_width(&keys) + 2;
        let tail = readout
            .into_iter()
            .find(|t| yumete_cjk::str_width(t) + 2 < (status_area.width as usize).saturating_sub(used))
            .unwrap_or_default();
        (keys, String::new(), tail, StatusSpans::default())
    } else if let (false, Some(_)) = (command_row, editor.prompt()) {
        // A value line is fitted as on its own row ([`prompt_view`]), where
        // the caret is put, and stops short of the tag.
        let (prefix, skip) = prompt_view(editor, ime, status_area.width).unwrap_or_default();
        let text = &editor.prompt_drawn().chars().skip(skip).collect::<String>();
        // The composition in progress belongs at the caret, so a search reads as
        // the pattern being typed rather than jumping into place on commit. The
        // 中/英 tag is pushed to the right edge, where it cannot be mistaken for
        // part of the pattern.
        let line = format!("{prefix}{text}{}", prompt_preedit(editor, ime));
        let drawn = editor.prompt_ghost();
        let tag = value_line_tag(editor, ime, status_area.width);
        let line = match editor.mode() == Mode::Value {
            true => cut_to_width(&line, (status_area.width as usize).saturating_sub(tag_room(&tag))),
            false => line,
        };
        let used = yumete_cjk::str_width(&line)
            + yumete_cjk::str_width(&drawn)
            + yumete_cjk::str_width(&tag);
        let gap = (status_area.width as usize).saturating_sub(used);
        // Rendered as three spans so the guess can be a lighter ink than what
        // was actually typed — it has to be visibly *not yet* part of the line.
        // The guess is a rung back from what was actually typed — a colour,
        // not `DIM`, so it is still visibly *not yet* part of the line on a
        // terminal that drops the attribute.
        let guess = bar.fg(ink.at(yumete_config::rung::RULE));
        frame.render_widget(
            Paragraph::new(room_for_wide_glyphs(Line::from(vec![
                Span::styled(line, bar),
                Span::styled(drawn, guess),
                Span::styled(format!("{}{tag}", " ".repeat(gap)), bar),
            ])))
            .style(bar),
            status_area,
        );
        return;
    } else {
        ordinary_status(editor, config, ime, status_area, tab_area, command_row)
    };
    // **左邊留一格，轉圈那八個點在 `NOR` 後面。**
    //
    // 一、行首空一格，和下面的命令行對齊。
    // 二、那八個點在 `NOR` 後面，不在前面：`NOR X lib.rs`
    // ——helix 的次序就是 `Mode → Spinner → FileName`
    // （`StatusLineConfig::default`）。
    //
    // Warning: **那一格不轉的時候也佔着**（同 helix：「reserve its space to
    // avoid elements frequently shifting」），所以這一行永遠是「一格空白 ＋
    // NOR ＋ 空格 ＋ 那一格 ＋ 空格 ＋ 檔名」，轉不轉都一樣寬。
    let used = yumete_cjk::str_width(&status) + 2;
    let room = (status_area.width as usize).saturating_sub(used);
    let gap = room.saturating_sub(yumete_cjk::str_width(&tail));
    // **The mode word is the only thing on this line that is not「where you
    // are」** — the file, the position, the character readout all answer that,
    // and this one answers「what will the next key do」. So it is the one thing
    // painted differently: gold, bold, and first. The word is ASCII, so its
    // byte length is its width and the cut is always on a boundary.
    let cut = mode.len().min(status.len());
    let (word, rest) = status.split_at(cut);
    // **The hover panel's four places on this line** (`crate::hover`): the
    // language-server cell, the input method's, the file name and a message
    // cut short. The line
    // is drawn a cell in, with the server's cell set in after the mode word,
    // so a cell `c` of the line built stands at `c + 2`.
    if crate::hover::wanted() {
        let y = status_area.y;
        let modes = yumete_cjk::str_width(word) as u16 + u16::from(!mode.is_empty());
        crate::hover::offer(Rect::new(status_area.x + 1 + modes, y, 1, 1), true, |_| crate::hover::servers());
        let at = |(from, to): (usize, usize)| Rect::new(status_area.x + 2 + from as u16, y, to.saturating_sub(from) as u16, 1);
        if let Some(span) = spans.ime {
            crate::hover::offer(at(span), true, |_| {
                let (series, author) = ime.scheme_credits();
                crate::hover::scheme_words(ime.scheme_name(), &series, &author, spans.scheme_shown)
            });
        }
        if let Some(span) = spans.name {
            crate::hover::offer(at(span), true, |_| Some(crate::hover::file_words(&editor.file_facts())));
        }
        if let Some(span) = spans.message {
            crate::hover::offer(at(span), true, |_| crate::hover::cut_words(&drawable(editor.status()), &drawable(&spans.said)));
        }
    }
    frame.render_widget(
        Paragraph::new(room_for_wide_glyphs(Line::from(vec![
            // 左邊那一格是留白，和底下那一行對齊。
            Span::styled(" ".to_string(), bar),
            Span::styled(
                drawable(word).into_owned(),
                bar.fg(ink.gold()).add_modifier(Modifier::BOLD),
            ),
            // `NOR` 之後、檔名之前——語言服務器那一格（轉圈、錯、`!`、`i`、
            // `?`，見 [`server_cell`]），兩邊各一格空氣。
            //
            // Warning: **那一格是從 `rest` 借的。** 模式那一欄本來就是
            // `「{mode}  」`（兩格空白），這裏借走一格給點站，於是轉不轉都只多
            // 佔一格，而不是三格。`mode` 是空的時候（鍵在邊欄裏）沒得借，
            // 也沒有點要站。
            Span::styled(
                match mode.is_empty() {
                    true => String::new(),
                    false => " ".to_string(),
                },
                bar,
            ),
            server_cell(
                ServerCell::of(editor.server_busy_since(), editor.problem_counts(), editor.server_is_missing()),
                ink,
                bar,
            ),
            Span::styled(
                drawable(match mode.is_empty() {
                    true => rest,
                    false => rest.get(1..).unwrap_or(rest),
                })
                .into_owned(),
                bar,
            ),
            Span::styled(drawable(&format!("{}{tail}", " ".repeat(gap))).into_owned(), bar),
        ])))
        .style(bar),
        status_area,
    );
}

/// **`:info`'s language-server row**, `None` when no server is in question
/// for this file (the row is left out, as the cell is blank).
pub(crate) fn standing_in_words(standing: &crate::server::Standing) -> Option<String> {
    use crate::server::Standing;
    Some(match standing {
        Standing::Unserved => return None,
        Standing::Unsaved => say!("lsp.buffer-unsaved"),
        Standing::Serving(running) => running
            .iter()
            .map(|(name, ready)| match ready {
                true => say!("file.server-ready", name),
                false => say!("file.server-starting", name),
            })
            .collect::<Vec<_>>()
            .join(if yumete_cjk::speaks_english() { ", " } else { "、" }),
        Standing::NotFound(names) => say!("file.server-not-found", names),
        Standing::Lost(lost) => lost.in_words(),
    })
}

/// **The one cell right of the mode word**: what the language server of
/// this file has to say, in one character.
///
/// One cell, five things, the loudest first: the server is busy (the
/// spinner), the file has errors, warnings, only notes and hints, or a
/// server belongs here and is not running. Ready with nothing to say, and a
/// file no server is expected for, are both blank: a blank cell is the one
/// that needs no attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServerCell {
    Busy(std::time::Instant),
    Problem(yumete_core::problem::Severity),
    Missing,
    Blank,
}

impl ServerCell {
    /// `counts` is `[errors, warnings, info]` ([`Editor::problem_counts`]).
    ///
    /// Problems outrank the `?`: a file whose server is gone may still carry
    /// what another checker said (yumete's own config check needs no server).
    fn of(busy: Option<std::time::Instant>, counts: [usize; 3], missing: bool) -> ServerCell {
        use yumete_core::problem::Severity;
        let [errors, warnings, info] = counts;
        match busy {
            Some(since) => ServerCell::Busy(since),
            None if errors > 0 => ServerCell::Problem(Severity::Error),
            None if warnings > 0 => ServerCell::Problem(Severity::Warn),
            None if info > 0 => ServerCell::Problem(Severity::Note),
            None if missing => ServerCell::Missing,
            None => ServerCell::Blank,
        }
    }
}

/// The cell drawn.
///
/// **The problem marks are the gutter's own** ([`problem_cell`]): a solid
/// 朱 cell for errors, `!` on amber, `i` on azure — so the lane and the
/// status line are one set of marks, and a reader who knows one reads the
/// other. Hints draw as notes: one character cannot be both `i` and `·`
/// and still be told apart from a blank at a glance.
///
/// Warning: **Every state is a different shape, not only a different
/// colour**: a braille spinner, a filled cell, `!`, `i`, `?`, nothing. In the
/// `bw` theme the colours collapse and the shapes are all that is left.
/// The `?` is the quietest ink on the bar: a missing server is worth
/// knowing, not worth looking at.
fn server_cell(cell: ServerCell, ink: crate::theme::Palette, bar: Style) -> Span<'static> {
    match cell {
        ServerCell::Busy(since) => Span::styled(spinner::frame(Some(since)), bar.fg(ink.gold())),
        ServerCell::Problem(severity) => problem_cell(severity, ink, bar),
        ServerCell::Missing => Span::styled("?", bar.fg(ink.furniture())),
        ServerCell::Blank => Span::styled(spinner::frame(None), bar),
    }
}

/// What a status line keeps, worked down field by field as the window
/// narrows ([`ordinary_status`]).
#[derive(Clone)]
struct Kept {
    search: bool,
    preview: bool,
    count: bool,
    gap: usize,
    ime: bool,
    /// The scheme's name inside the language tag: `[中 靈明]` or `[中]`.
    scheme: bool,
    /// Which of the right end's lengths is shown; past the last, none.
    right: usize,
    zi: bool,
    locks: bool,
    which: bool,
    /// How wide the file name may be; `None` for whole.
    name: Option<usize>,
    recording: bool,
    selections: bool,
    dirty: bool,
    position: bool,
}

impl Kept {
    /// These fields, with whatever one step took between `before` and
    /// `after` given back as `before` had it.
    fn given_back(&self, before: &Kept, after: &Kept) -> Kept {
        let mut k = self.clone();
        macro_rules! back {
            ($($f:ident),*) => {$(if before.$f != after.$f { k.$f = before.$f; })*};
        }
        back!(search, preview, count, gap, ime, scheme, right, zi, locks, which, name, recording, selections, dirty, position);
        k
    }
}

/// The ordinary line of the window with the keys: the line, the mode word
/// it starts with, and what goes at its right end.
///
/// **Whole fields give way, in order — the line is never cut through a
/// word.** One `format!` sliced on a narrow window would turn
/// `long.csv   Ln 1, Col 1` at twenty columns into `long.c`, losing the
/// position first — the one thing the status line exists to answer (#394).
/// From the first to go to the last: the search index, `[preview]`, the
/// count, the spaces before the position, the code point, the position's 字,
/// the scheme's name in the language tag (`[中 靈明]` becomes `[中]`), the
/// encoding and the other marks of the file, `[n/total]`, the file name (cut
/// from the left, its extension kept), the recording mark, the selections,
/// `[+]`, the position, the language tag itself — and the mode never.
///
/// **The language tag is the last field to go** because its absence is a
/// statement of its own: no tag means the input method is off, and a letter
/// typed next will land as itself. A tag dropped for room would say that
/// falsely.
///
/// **Then whatever fits again comes back**: a field taken away early for
/// room that a later step freed is put back, cheapest last, so the line never
/// shows blank cells while something it could have said is missing.
fn ordinary_status(
    editor: &Editor,
    config: &Config,
    ime: &ImeSession,
    status_area: Rect,
    tab_area: Rect,
    command_row: bool,
) -> (String, String, String, StatusSpans) {
    let buffer = editor.current_buffer();
    // **A preview has no text**: no place in it, no count, and
    // no lock to mention — its name is all the line says of it.
    let page = editor.page_window_has_the_keys();
    let count = match page {
        true => String::new(),
        false => status_count_of(editor, config),
    };
    let dirty = if buffer.is_modified() { " [+]" } else { "" };
    // A recovered draft is worth a standing tag, not just the one-off notice
    // at open: the status line is cleared by the next keystroke, and the
    // writer must still be able to see that `:recover` has something to do.
    let draft = if buffer.recovered_draft().is_some() { " [draft]" } else { "" };
    // Locked, and said so standing (Feature #213). A writer who cannot type
    // needs to know that from the screen and not from the status line's
    // memory of a refusal three keystrokes ago.
    let locked = match buffer.is_readonly() && !page {
        true => say!("ui.readonly-tag"),
        false => String::new(),
    };
    // **The encoding, only when it is not UTF-8**, as helix
    // shows it: a Big5 file says so standing, so a save that refuses 简 is
    // never a surprise. **The line ending likewise, only when it is not LF.**
    let encoded = match buffer.encoding() == yumete_core::encoding::UTF_8 {
        true => String::new(),
        false => format!(" [{}]", yumete_core::encoding::name(buffer.encoding())),
    };
    let crlf = match buffer.ending() == "\r\n" && !page {
        true => " [CRLF]",
        false => "",
    };
    let locks = format!("{locked}{draft}{encoded}{crlf}");
    // 中/英 + scheme, in every mode — Normal included (#337): it is what
    // the next `i` will land in, and there is no other way to find out.
    let ime_tag = match standing_language_tag(ime).as_str() {
        "" => String::new(),
        tag => format!("{tag} "),
    };
    let ime_bare = match ime.available() && ime.engaged() && ime.is_chinese() {
        true => format!("{} ", say!("ime.chinese-tag-bare")),
        false => ime_tag.clone(),
    };
    // With more than one file open, say which — unless the tab bar is up,
    // which says it better and already says it.
    // Warning: **`[n/total]` outranks the file name**, which looks backwards until
    // you notice when it is drawn at all: only when the tab bar could not
    // show every file — and the bar does carry the name of the one you are
    // in. So the name is the duplicate here and the fraction is the only
    // copy of what it says.
    let (n, total) = editor.buffer_position();
    let which = if total > 1 && !tabs_show_everything(editor, config, tab_area) {
        format!(" [{n}/{total}]")
    } else {
        String::new()
    };
    // **The session's standing marks belong to the command row**; with no
    // command row they come here, since a mark nobody can see is not one.
    let (recording, preview) = match command_row {
        true => (String::new(), String::new()),
        false => (
            editor.recording_register().map(|r| format!(" @{r}")).unwrap_or_default(),
            match editor.preview_at().is_some() {
                true => " [preview]".to_string(),
                false => String::new(),
            },
        ),
    };
    let (position_full, position_bare) = match page {
        true => (String::new(), String::new()),
        false => (position_of(editor), position_short(editor)),
    };
    // **`2/5`: which selection is the primary, of how many** — only with more
    // than one, as helix writes it.
    let selections = editor
        .selection_counter()
        .map(|(n, of)| format!("{n}/{of}"))
        .unwrap_or_default();
    // **`[3/17]`: which match the caret stands in** after `/`, `n` or `N`,
    // until it leaves the match (vim's `searchcount()`).
    // …or, in a side-by-side diff, **which change of how many** (`]c`).
    let search = editor
        .search_index()
        .map(|(n, of)| format!("[{n}/{of}]"))
        // A moved line says where it went or came from instead.
        .or_else(|| editor.diff_moved())
        .or_else(|| editor.diff_counter().map(|(n, of)| say!("diff.counter", n, of)))
        .unwrap_or_default();
    // Warning: **Not `-- NORMAL --`.** Twelve cells for one word, on
    // the one line where everything else gives way when the window narrows.
    // Three letters and no dashes, painted in gold below — the dashes were
    // vi's way of making it stand out, and a colour does that in one cell
    // instead of eight. Five modes draw nothing at all: [`Mode::label`]
    // says which, and why.
    let mode = editor.mode_label().unwrap_or_default();
    let mode_field = match mode.is_empty() {
        true => String::new(),
        false => format!("{mode}  "),
    };
    // **有話要說而底下那一行正被 `:`/`/` 佔着，就說在這一行上。**
    // 那一行上畫着提示符的時候它輪不到消息——「窗口要 36 欄纔擺得下搜索面板」
    // 這一類當場退回行內搜索的話就得在這裏說。那一行空着的時候照舊歸它說，
    // 不會說兩遍。
    let taken = command_row && editor.prompt().is_none();
    // Fitted beforehand to what is left when every field but the mode and
    // the language tag has given way, so a long one never takes those two.
    let message = match taken || editor.status().is_empty() {
        true => String::new(),
        false => {
            let floor = yumete_cjk::str_width(&mode_field) + yumete_cjk::str_width(&ime_bare) + 3 + 2;
            fit_said(editor.status(), (status_area.width as usize).saturating_sub(floor))
        }
    };
    // **What has been typed so far** stands at the command row's right end,
    // where vim's showcmd and helix put it; with no command row it is here,
    // taking the place of the character readout — that readout is about the
    // character you are standing on, and right now you are in the middle of
    // saying something.
    let typed = match command_row {
        true => String::new(),
        false => hud_line(editor),
    };
    let right: Vec<String> = match typed.is_empty() {
        true => char_info(editor, config),
        false => vec![typed],
    };
    let name = buffer.display_name();
    let width = status_area.width as usize;
    // **The line and where its file name and message landed**, in one pass:
    // the fields shift as others give way, so the spans a hover panel is
    // found by are the ones of the line as built.
    let assemble = |k: &Kept| -> (String, StatusSpans) {
        let name = match k.name {
            None => name.clone(),
            Some(room) => shorten_name(&name, room),
        };
        let mut left = String::new();
        left.push_str(&mode_field);
        let ime_from = yumete_cjk::str_width(&left);
        let ime_cell = match (k.ime, k.scheme) {
            (false, _) => "",
            (true, true) => ime_tag.as_str(),
            (true, false) => ime_bare.as_str(),
        };
        left.push_str(ime_cell);
        let ime_to = ime_from + yumete_cjk::str_width(ime_cell.trim_end());
        let name_from = yumete_cjk::str_width(&left);
        left.push_str(&name);
        let name_to = yumete_cjk::str_width(&left);
        if k.dirty {
            left.push_str(dirty);
        }
        if k.locks {
            left.push_str(&locks);
        }
        if k.which {
            left.push_str(&which);
        }
        if k.preview {
            left.push_str(&preview);
        }
        if k.recording {
            left.push_str(&recording);
        }
        let left = left.trim_end();
        // **左邊什麼都不剩了就別再留那三格。** 那三格是名字與話之
        // 間的距離；名字讓完之後它只是在把話往外推，而被推出去的是話的尾巴。
        let lead = match left.is_empty() || message.is_empty() {
            true => "",
            false => "   ",
        };
        let message_from = yumete_cjk::str_width(left) + lead.len();
        let position = match (k.position, k.zi) {
            (false, _) => "",
            (true, true) => position_full.as_str(),
            (true, false) => position_bare.as_str(),
        };
        // **The live count rides after the position** and is the
        // first thing to give way of the two: it says how long the file is,
        // and the position says where you are, which is what this line is for.
        let readout: Vec<&str> = [
            position,
            if k.selections { selections.as_str() } else { "" },
            if k.count { count.as_str() } else { "" },
            if k.search { search.as_str() } else { "" },
        ]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect();
        let readout = readout.join("   ");
        let gap = match readout.is_empty() {
            true => String::new(),
            false => " ".repeat(k.gap),
        };
        // 末尾那一段空隙是給位置讀數留的，位置讓完之後它什麼都不隔。
        let line = format!("{left}{lead}{message}{gap}{readout}").trim_end().to_string();
        let drawn = yumete_cjk::str_width(&line);
        let spans = StatusSpans {
            ime: (ime_to > ime_from).then_some((ime_from, ime_to.min(drawn))),
            scheme_shown: k.scheme && ime_tag != ime_bare,
            name: (name_to > name_from).then_some((name_from, name_to.min(drawn))),
            message: (!message.is_empty())
                .then(|| (message_from, (message_from + yumete_cjk::str_width(&message)).min(drawn))),
            said: message.clone(),
        };
        (line, spans)
    };
    let build = |k: &Kept| -> String { assemble(k).0 };
    // Warning: **那兩格是畫出來的，不是算出來的。** 這一行畫的是
    // 「行首一格留白 ＋ 模式 ＋ 轉圈那一格 ＋ 其餘」，轉不轉都佔着，所以左半邊
    // 真正能用的比 `width` 少兩格。右端那一段也減了 2，兩邊是同一筆賬。
    //
    // Warning: **右端要的不只是自己那幾格。** 只算它的話，算到頭剛好用完的時候
    // 兩半**貼在一起**：`行 1, 列 1, 字 1U+0023`。所以再要一格，當作真的空隙。
    let tail = |k: &Kept, line: &str| -> Option<String> {
        let t = right.get(k.right).filter(|t| !t.is_empty())?;
        let room = width.saturating_sub(yumete_cjk::str_width(line) + 2);
        (yumete_cjk::str_width(t) + 2 < room).then(|| t.clone())
    };
    let fits = |k: &Kept, line: &str| -> bool {
        yumete_cjk::str_width(line) + 2 <= width
            && (right.get(k.right).is_none_or(|t| t.is_empty()) || tail(k, line).is_some())
    };
    let mut k = Kept {
        search: true,
        preview: true,
        count: true,
        gap: 3,
        ime: true,
        scheme: true,
        right: 0,
        zi: true,
        locks: true,
        which: true,
        name: None,
        recording: true,
        selections: true,
        dirty: true,
        position: true,
    };
    let mut taken: Vec<Kept> = Vec::new();
    let mut line = loop {
        let line = build(&k);
        if fits(&k, &line) {
            break line;
        }
        // Each step takes one thing away, the cheapest first; a step that
        // has nothing left to take passes to the next.
        let before = k.clone();
        if k.search && !search.is_empty() {
            k.search = false;
        } else if k.preview && !preview.is_empty() {
            k.preview = false;
        } else if k.count && !count.is_empty() {
            k.count = false;
        } else if k.gap > 1 {
            // **The gap goes before the writing does.** One column over is
            // not a reason to lose `[20/20]` whole.
            k.gap = 1;
        } else if k.right < right.len() && !right.iter().all(String::is_empty) {
            k.right += 1;
        } else if k.zi && position_full != position_bare {
            // Warning: **字 goes before any field does** (#500). It is the third
            // number of three, and the other two are what the status line
            // exists to answer; a name or a `[3/20]` is worth more than it.
            k.zi = false;
        } else if k.scheme && ime_tag != ime_bare {
            // `[中]` still says what the next letter does; which scheme
            // will take it is the part a narrow window can spare.
            k.scheme = false;
        } else if k.locks && !locks.is_empty() {
            k.locks = false;
        } else if k.which && !which.is_empty() {
            k.which = false;
        } else if name_can_shrink(&name, k.name) {
            let now = k.name.unwrap_or_else(|| yumete_cjk::str_width(&name));
            k.name = Some(now.saturating_sub(1));
        } else if k.recording && !recording.is_empty() {
            k.recording = false;
        } else if k.selections && !selections.is_empty() {
            k.selections = false;
        } else if k.dirty && !dirty.is_empty() {
            k.dirty = false;
        } else if k.position && !position_full.is_empty() {
            // Warning: **一句話贏過位置。** 位置一直在那裏，剛發生
            // 的事只說一次——擺不下時把話截一半，截掉的恰恰是它要說的那一半。
            k.position = false;
        } else if k.ime && !ime_tag.is_empty() {
            k.ime = false;
        } else {
            // The mode is the floor; below it the terminal is too narrow for
            // anything and the renderer's own cut answers.
            break line;
        }
        taken.push(before);
    };
    // **What a later step made room for comes back**, the dearest first:
    // each state the loop left behind differs from the next by one field,
    // so putting that one field back on the line as it stands is a single
    // try, kept when it fits.
    let afters: Vec<Kept> = taken.iter().skip(1).cloned().chain(std::iter::once(k.clone())).collect();
    for (before, after) in taken.iter().zip(&afters).rev().skip(1) {
        let tried = k.given_back(before, after);
        let built = build(&tried);
        if fits(&tried, &built) {
            k = tried;
            line = built;
        }
    }
    let tail = tail(&k, &line).unwrap_or_default();
    let (line, spans) = assemble(&k);
    (line, mode, tail, spans)
}

/// **Where the file name and the message landed on the status line**, in
/// cells from the start of the line [`ordinary_status`] builds: the hover
/// panel's places on it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StatusSpans {
    /// The input method's `[中 靈明]`.
    ime: Option<(usize, usize)>,
    /// That cell names the scheme: a narrow window has not taken it away,
    /// and the input method is set to Chinese.
    scheme_shown: bool,
    name: Option<(usize, usize)>,
    message: Option<(usize, usize)>,
    /// The message as drawn, cut to fit or whole.
    said: String,
}

/// **Something said, fitted to `room` cells with its point kept** — the one
/// place every message on the command row and the status line is fitted.
///
/// A path is what a message has least to lose in: it is long, and its point
/// is its last name. So paths are shortened first, **in the middle**, each
/// down to `…/book.pdf` at the least (`/private/var/…/export-d4/book.pdf`),
/// the widest first; the sentence around them is left whole. Only when that
/// is not enough is the end cut, and the cut is said with a `…` rather than
/// left to look like the whole of it.
fn fit_said(text: &str, room: usize) -> String {
    let mut said = text.to_string();
    loop {
        let over = yumete_cjk::str_width(&said).saturating_sub(room);
        if over == 0 {
            return said;
        }
        let widest = paths_in(&said)
            .into_iter()
            .map(|(at, path)| (at, path, path_floor(path)))
            .filter(|&(_, path, floor)| yumete_cjk::str_width(path) > floor)
            .max_by_key(|&(_, path, floor)| yumete_cjk::str_width(path) - floor);
        let Some((at, path, floor)) = widest else { break };
        let wide = yumete_cjk::str_width(path);
        let short = shorten_path(path, wide.saturating_sub(over).max(floor));
        said = format!("{}{short}{}", &said[..at], &said[at + path.len()..]);
    }
    if room == 0 {
        return String::new();
    }
    let mut kept = String::new();
    let mut wide = 0;
    for g in yumete_cjk::graphemes(&said) {
        let w = yumete_cjk::grapheme_width(g);
        if wide + w + 1 > room {
            break;
        }
        wide += w;
        kept.push_str(g);
    }
    format!("{}…", kept.trim_end())
}

/// The paths in a message, by byte offset: a run without spaces, its
/// quotes and closing punctuation taken off, that starts at a root (`/`,
/// `~`, `.`) or has two slashes in it — so `up/down` is not one.
fn paths_in(said: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut at = 0;
    for word in said.split(' ') {
        let start = at;
        at += word.len() + 1;
        let open: &[char] = &['\'', '"', '`', '(', '「', '『', '‘', '“'];
        let close: &[char] = &['\'', '"', '`', ')', '」', '』', '’', '”', ',', '.', ':', ';', '，', '。', '：', '；'];
        let bare = word.trim_start_matches(open);
        let lead = word.len() - bare.len();
        let bare = bare.trim_end_matches(close);
        let rooted = bare.starts_with('/') || bare.starts_with("~/") || bare.starts_with("./") || bare.starts_with("../");
        if bare.contains('/') && (rooted || bare.matches('/').count() >= 2) {
            found.push((start + lead, bare));
        }
    }
    found
}

/// How far [`shorten_path`] may take a path: `…/` and its last name.
fn path_floor(path: &str) -> usize {
    let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    yumete_cjk::str_width(last) + 2
}

/// A path cut to `room` cells **in the middle**: the folder it starts from,
/// `…`, and the end — its last name whole, and as much of the folders just
/// above it as fits, since those say which copy of the file it is.
fn shorten_path(path: &str, room: usize) -> String {
    if yumete_cjk::str_width(path) <= room {
        return path.to_string();
    }
    let parts: Vec<&str> = yumete_cjk::graphemes(path).collect();
    let floor = path_floor(path);
    // A third of what is spare goes to the head, the rest to the tail.
    let spare = room.saturating_sub(floor);
    let head_room = spare / 3;
    let mut head = String::new();
    let mut head_wide = 0;
    for g in &parts {
        let w = yumete_cjk::grapheme_width(g);
        if head_wide + w > head_room {
            break;
        }
        head_wide += w;
        head.push_str(g);
    }
    let tail_room = room.saturating_sub(head_wide + 1);
    let mut tail: Vec<&str> = Vec::new();
    let mut tail_wide = 0;
    for g in parts.iter().rev() {
        let w = yumete_cjk::grapheme_width(g);
        if tail_wide + w > tail_room {
            break;
        }
        tail_wide += w;
        tail.push(g);
    }
    tail.reverse();
    format!("{head}…{}", tail.concat())
}

/// **A file name cut to `room` cells from the left, its extension kept**:
/// `…集市（初稿）.md`. The end of a name is what tells two drafts apart, and
/// the extension says what kind of file it is. Empty when not even `….md`
/// fits.
fn shorten_name(name: &str, room: usize) -> String {
    if yumete_cjk::str_width(name) <= room {
        return name.to_string();
    }
    let ext = match name.rfind('.') {
        Some(at) if at > 0 => &name[at..],
        _ => "",
    };
    let stem = &name[..name.len() - ext.len()];
    let fixed = 1 + yumete_cjk::str_width(ext);
    if room < fixed {
        return String::new();
    }
    let mut kept: Vec<&str> = Vec::new();
    let mut wide = fixed;
    for g in yumete_cjk::graphemes(stem).collect::<Vec<_>>().into_iter().rev() {
        let w = yumete_cjk::grapheme_width(g);
        if wide + w > room {
            break;
        }
        wide += w;
        kept.push(g);
    }
    kept.reverse();
    format!("…{}{ext}", kept.concat())
}

/// Whether [`shorten_name`] at a cell less than `now` still says something.
fn name_can_shrink(name: &str, now: Option<usize>) -> bool {
    let at = now.unwrap_or_else(|| yumete_cjk::str_width(name));
    at > 0 && !name.is_empty()
}

/// **The status line of a window without the keys**: which file it shows,
/// whether it has unsaved changes, and whether it is locked — nothing about a
/// caret that is not there.
///
/// Two ways, by `[editor] inactive_status`. `"line"`: the full line on the
/// same ground as the live one, in faded ink, the mode's place left blank so
/// the name does not jump as the keys move from window to window (helix's).
/// `"rule"`: a thin rule with the name in it, so the one window with a
/// ground under its line is the one with the keys. As the window narrows
/// the blank place goes first, then the lock, then the name is cut from the
/// left; `[+]` stays.
fn draw_other_status(frame: &mut Frame, editor: &Editor, config: &Config, id: yumete_core::window::WindowId, area: Rect) {
    // The live window's own buffer when the keys are in a sidebar; any
    // other window's through its pane.
    let _viewing = editor.pane_of(id).map(|pane| editor.view_pane(pane));
    let buffer = editor.current_buffer();
    let page = editor.is_page_window(id);
    let name = buffer.display_name();
    let dirty = match buffer.is_modified() {
        true => " [+]",
        false => "",
    };
    let locked = match buffer.is_readonly() && !page {
        true => say!("ui.readonly-tag"),
        false => String::new(),
    };
    let ink = crate::theme::Palette::of(config);
    let width = area.width as usize;
    let rule = config.editor.inactive_status.trim() == "rule";
    // What stands before the name: the live line's mode place (a cell, the
    // three letters, the spinner's cell with its air), or the rule's two
    // cells and a space.
    let (lead, fixed) = match rule {
        true => (3usize, 1usize),
        false => (7usize, 1usize),
    };
    let after = |lead: usize, name: &str, lock: &str| lead + yumete_cjk::str_width(name) + yumete_cjk::str_width(dirty) + yumete_cjk::str_width(lock) + fixed;
    let mut lead_now = lead;
    // The rule carries the name and `[+]` only: it is a boundary, and the
    // lock is the full line's to say.
    let mut lock = match rule {
        true => "",
        false => locked.as_str(),
    };
    let mut shown = name.clone();
    if after(lead_now, &shown, lock) > width {
        lead_now = 1;
    }
    if after(lead_now, &shown, lock) > width {
        lock = "";
    }
    if after(lead_now, &shown, lock) > width {
        let room = width.saturating_sub(lead_now + yumete_cjk::str_width(dirty) + fixed);
        shown = shorten_name(&name, room);
    }
    let buf = frame.buffer_mut();
    match rule {
        false => {
            let bar = status_bar_style(config);
            let quiet = bar.fg(ink.quiet());
            for x in area.x..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, area.y)) {
                    cell.set_symbol(" ").set_style(bar);
                }
            }
            let text = format!("{shown}{dirty}{lock}");
            put_text(buf, area.x + lead_now as u16, area.y, area.x + area.width, &drawable(&text), quiet);
        }
        true => {
            let line = ink.page().fg(ink.rule());
            for x in area.x..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, area.y)) {
                    cell.set_symbol("─").set_style(line);
                }
            }
            let end = area.x + area.width;
            let mut x = area.x + lead_now.saturating_sub(1) as u16;
            let text = format!(" {shown}");
            put_text(buf, x, area.y, end, &drawable(&text), ink.page().fg(ink.quiet()));
            x += yumete_cjk::str_width(&text) as u16;
            // `[+]` in gold, as on the tab line: unsaved work is the one
            // thing about another window worth catching the eye.
            put_text(buf, x, area.y, end, dirty, ink.page().fg(ink.gold()));
            x += yumete_cjk::str_width(dirty) as u16;
            put_text(buf, x, area.y, end, " ", ink.page());
        }
    }
}

/// Whether `row` has any reading over it — which costs it a screen row.
fn row_has_reading(editor: &Editor, rope: &yumete_core::Rope, row: &wrap::Row) -> bool {
    use yumete_cjk::Margin;
    // **None in a side-by-side diff, and none on a filler row**: a row above a
    // row is drawn by the renderer alone, and one column having it and the
    // other not would put the two out of line (#518).
    if row.filler || editor.diff_in_view() {
        return false;
    }
    // A table drawn among the prose (#275) takes one row above its first line
    // for its 列號標尺 — the same mechanism, and the reason this function is
    // the one that answers: the page already knows how to give a row two.
    // **Not the margin.** The ruler is the table's own top edge, so no
    // `:view-margin` answer takes it away.
    if row.starts_line() && !editor.table_ruler_on_line(row.line).is_empty() {
        return true;
    }
    // Across the page the margin lane is **the row above** — which is what a
    // reading and 平仄 (#247) are drawn in — so `:view-margin` decides which
    // rows buy it, the same four ways it decides which 縱 do down the page.
    match editor.margin() {
        Margin::Never => false,
        // A row of air above every row: what `:view-dense off` means across
        // the page, and the only thing it means here.
        Margin::Always => editor.layout() == WritingLayout::Horizontal,
        // This row, if **it** carries something. A reading is drawn over the
        // row its base begins on, so that is the row that asks.
        Margin::Dense => {
            !readings_in_row(editor, rope, row).is_empty()
                || !meter_in_row(editor, rope, row).is_empty()
        }
        // Every row of the line, if **any** of it carries something — a
        // wrapped paragraph keeps one line spacing all the way down.
        Margin::Loose => {
            !editor.readings_on_line(row.line).is_empty()
                || (editor.meter_drawn() && !editor.meter_on_line(row.line).is_empty())
        }
    }
}

/// The readings **drawn over** `row` — the groups whose base begins on it.
///
/// The one predicate both halves ask. A ruby group is drawn over the row its
/// base *starts* on, so that is what buys the row as well: asking whether the
/// line has any readings at all made a group on the second half of a wrapped
/// paragraph claim the first half's row, which cost that half its 平仄 — and a
/// group the wrap cut in half claimed a row on the tail that nothing would
/// ever be drawn in.
fn readings_in_row(
    editor: &Editor,
    rope: &yumete_core::Rope,
    row: &wrap::Row,
) -> Vec<yumete_core::ruby::Ruby> {
    let start = row.start - rope.line_to_char(row.line);
    let end = start + (row.end - row.start);
    editor
        .readings_on_line(row.line)
        .into_iter()
        .filter(|g| g.base.0 >= start && g.base.0 < end)
        .collect()
}

/// The 平仄 marks that fall on `row`, as columns within the *line*.
///
/// Asked twice — once to buy the row and once to draw in it — and both have to
/// give the same answer or a page of poetry would gain and lose a row as it
/// scrolls. The editor caches the line's marks, so asking twice is a lookup.
fn meter_in_row(
    editor: &Editor,
    rope: &yumete_core::Rope,
    row: &wrap::Row,
) -> Vec<yumete_core::meter::Mark> {
    if !editor.meter_drawn() {
        return Vec::new();
    }
    let start = row.start - rope.line_to_char(row.line);
    let end = start + (row.end - row.start);
    editor
        .meter_on_line(row.line)
        .into_iter()
        .filter(|m| m.column >= start && m.column < end)
        .collect()
}

/// **Where each display formula drawn in place is on this page**: the
/// blocks [`Editor::maths_in_place`] names among the lines `on_screen` shows,
/// each with the screen row its first row is on and how many screen rows it
/// takes in all — counted the way `on_screen` counts them, a reading's row
/// and all, so a block the page cuts at its top keeps the picture's size and
/// shows its lower part.
fn maths_spots(
    editor: &Editor,
    rope: &yumete_core::Rope,
    measure: wrap::Measure,
    on_screen: &[(usize, wrap::Row)],
) -> Vec<crate::maths::Spot> {
    let (Some((_, top)), Some((_, bottom))) = (on_screen.first(), on_screen.last()) else {
        return Vec::new();
    };
    editor
        .maths_in_place(top.line, bottom.line)
        .into_iter()
        .filter_map(|block| {
            let most: usize = (block.first..=block.last).map(|l| wrap::row_count_in_line(rope, l, measure)).sum();
            let head = WrapAnchor { line: block.first, index_in_line: 0 };
            let mut below_first = Vec::new();
            let mut y = 0usize;
            for (n, row) in wrap::rows_from(rope, head, measure, most).into_iter().enumerate() {
                if row.line > block.last {
                    break;
                }
                if n > 0 {
                    y += usize::from(row_has_reading(editor, rope, &row));
                }
                below_first.push(((row.line, row.index_in_line), y));
                y += 1;
            }
            let (at, below) = on_screen.iter().find_map(|(at, row)| {
                below_first
                    .iter()
                    .find(|(here, _)| *here == (row.line, row.index_in_line))
                    .map(|(_, below)| (*at, *below))
            })?;
            Some(crate::maths::Spot {
                maths: block.maths,
                top: at as i32 - below as i32,
                rows: y.min(u16::MAX as usize) as u16,
            })
        })
        .collect()
}

/// The rows a page of `height` screen rows holds, and where each is drawn.
///
/// **One walk, asked by three** — the drawing, the mouse, and the scroll —
/// because a row with a reading over it takes two screen rows and the three
/// would otherwise disagree about which row a given line of the terminal is.
fn rows_on_screen(
    editor: &Editor,
    rope: &yumete_core::Rope,
    measure: wrap::Measure,
    top: wrap::Anchor,
    height: usize,
) -> Vec<(usize, wrap::Row)> {
    let mut out = Vec::with_capacity(height);
    let mut y = 0usize;
    for row in wrap::rows_from(rope, top, measure, height) {
        // The reading sits *above* its base, so the row it belongs to moves
        // down one — and a row whose reading would be the last thing on the
        // page is not drawn at all, rather than drawn without it.
        y += usize::from(row_has_reading(editor, rope, &row));
        if y >= height {
            break;
        }
        out.push((y, row));
        y += 1;
    }
    out
}

/// One row as it is **drawn**: the characters on it, which of them reach the
/// page at all, and the text standing between them that the file has no bytes
/// for.
///
/// Three answers to one question — which cell does each thing go in — so they
/// travel together. Anything placed by column rather than by character (a
/// reading, a rule, a highlight) needs all three or it lands somewhere else.
#[derive(Clone, Copy)]
struct Drawn<'a> {
    chars: &'a [char],
    shown: &'a [bool],
    flat: &'a [(usize, String)],
}

/// Where each of a row's characters is drawn, in cells from the left edge of
/// the page — the gutter and the paragraph's indent included — with one more
/// entry past the end for where the row stops.
///
/// **The one answer to「which cell is this character in」**, for everything
/// placed above a row rather than on it: a reading over its own 字, a column
/// number over its own column. The markup that came off the page and the drawn
/// text that was never in the file have both moved every character after them.
fn drawn_columns(drawn: Drawn, lead: usize) -> Vec<usize> {
    let Drawn {
        chars,
        shown,
        flat,
    } = drawn;
    let mut column = Vec::with_capacity(chars.len() + 1);
    let mut at = lead;
    let drawn_before = |i: usize| -> usize {
        flat.iter()
            .filter(|&&(g, _)| g == i)
            .map(|(_, text)| yumete_cjk::str_width(text))
            .sum()
    };
    // Warning: **字簇的格數記在它第一個 `char` 上**（#422）：這張表是按 `char` 索引的
    // ——注音畫在它自己那個字的頭上、列號畫在它自己那一欄的頭上——而「幾格」只有
    // 整個字簇答得出來。逐字加的話，一行上有一個 `Warning: `，它後面每一個注音都往左錯
    // 一格。
    let cells = yumete_cjk::cells_per_char(chars);
    for i in 0..chars.len() {
        at += drawn_before(i);
        column.push(at);
        if shown[i] {
            at += cells[i];
        }
    }
    at += drawn_before(chars.len());
    column.push(at);
    column
}

/// The 列號標尺 along a drawn table's top edge (#275), as the line above its
/// first row.
///
/// 「畫，貼在表格上緣」 — one ruler per table, numbering that table's own
/// columns, because every numeric key in a grid (`t3/`, `t20,20g`, `t1s`) asks
/// the reader to count columns and on a 拆分表 that is counting to seventeen by
/// eye. Right-aligned in each column and a rung quieter than the writing, the
/// same way the pane draws it.
/// 一行**上面**那一行是怎麼畫的。
///
/// 注音、平仄、格線、列號、表頭名——畫的東西各不相同，要知道的事卻是同五件：
/// 拿哪套顏色、底是什麼、行號欄佔幾格、它下面那一行畫成了什麼樣、從第幾格起
/// 算。五個參數一路往下傳，傳岔一個就整行偏開。
///
/// `Copy`，所以換一個底寫 `Above { ground: …, ..above }` 就是了——表頭那兩行
/// 只差一個顏色。
#[derive(Clone, Copy)]
struct Above<'a> {
    ink: crate::theme::Palette,
    ground: Style,
    gutter: usize,
    drawn: Drawn<'a>,
    lead: usize,
}

fn ruler_line(
    cells: &[(usize, usize)],
    above: Above<'_>,
    start_in_line: usize,
) -> Option<Line<'static>> {
    labels_line(cells, |i| (i + 1).to_string(), above, start_in_line)
}

/// The same, with something other than a number over each column (#379).
///
/// The bar at the top of the page wants two of these — the numbers and the
/// names — and they are the same placement problem: a label right up against
/// the wall its column ends at, never on top of the one before it. Written
/// once, because a name a cell off its column and a number a cell off its
/// column are the same mistake.
fn labels_line(
    cells: &[(usize, usize)],
    label: impl Fn(usize) -> String,
    above: Above<'_>,
    start_in_line: usize,
) -> Option<Line<'static>> {
    let Above { ink, ground, gutter, drawn, lead } = above;
    let column = drawn_columns(drawn, lead);
    let mut out = String::new();
    let mut col = 0usize;
    for (i, &(_, end)) in cells.iter().enumerate() {
        let Some(&edge) = column.get(end.saturating_sub(start_in_line)) else {
            break;
        };
        let n = label(i);
        if n.is_empty() {
            continue;
        }
        // Right up against the wall it belongs to, and never on top of the
        // number before it — a number a cell off its column is still readable,
        // two numbers run together are not.
        let wide = yumete_cjk::str_width(&n);
        let want = edge.saturating_sub(wide).max(col + usize::from(col > 0));
        out.push_str(&" ".repeat(want - col));
        out.push_str(&n);
        col = want + wide;
    }
    // The ground may already name an ink — the pinned header's 金 — and when it
    // does that is the answer; furniture is the default for a ruler.
    let style = match ground.fg {
        Some(_) => ground,
        None => ground.fg(ink.furniture()),
    };
    if out.trim().is_empty() {
        return None;
    }
    // Warning: **The line-number gutter is not part of the table** (#481). This line
    // is built from column zero, so a ground meant for the table ran back
    // across the numbers — 「表格列号的背景色侵入了序号栏」. Every other row
    // draws its number on the page; so does this one.
    let cut = out
        .char_indices()
        .take_while(|&(i, _)| i < gutter)
        .last()
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    let (numbers, rest) = out.split_at(cut.min(out.len()));
    Some(Line::from(vec![
        Span::styled(numbers.to_string(), ink.page()),
        Span::styled(rest.to_string(), style),
    ]))
}

/// The readings over one row, as the line that is drawn above it.
///
/// Placed by *column*, not by character: a reading belongs over the base it
/// reads, and the base may be anywhere along the row once the markup that
/// wrote it has come off the page. Two readings that would collide are not
/// squeezed — the second is left out, because a reading over the wrong 字 is
/// worse than no reading at all.
fn reading_line(
    editor: &Editor,
    above: Above<'_>,
    rope: &yumete_core::Rope,
    row: &wrap::Row,
) -> Option<Line<'static>> {
    let Above { ink, drawn, lead, .. } = above;
    // **The ruler owns the row above its table** (#275), ahead of both a reading
    // and 疏排's row of air: it is the table's top edge, and a `|` header with
    // ruby over it is not a thing anybody has written.
    let ruler = editor.table_ruler_on_line(row.line);
    if !ruler.is_empty() && row.starts_line() {
        let start_in_line = row.start - rope.line_to_char(row.line);
        return ruler_line(&ruler, above, start_in_line);
    }
    let groups = readings_in_row(editor, rope, row);
    if groups.is_empty() {
        // 平仄 (#247), where no reading wants the row. A reading wins it
        // outright rather than sharing: the two would have to be interleaved
        // per character, and a 詞譜 column with holes in it says the wrong
        // thing — the missing marks would read as 輕聲 rather than as
        // 「something else is written here」.
        let marks = meter_in_row(editor, rope, row);
        if !marks.is_empty() {
            let column = drawn_columns(drawn, lead);
            let start_in_line = row.start - rope.line_to_char(row.line);
            let mut out = String::new();
            let mut col = 0usize;
            for mark in marks {
                let i = mark.column.saturating_sub(start_in_line);
                let Some(&want) = column.get(i) else { continue };
                if want < col {
                    continue;
                }
                let glyph = crate::vertical::meter_glyph(mark);
                out.push_str(&" ".repeat(want - col));
                out.push(glyph);
                col = want + yumete_cjk::char_width(glyph);
            }
            // Furniture, not writing, and the same rung the 縱書 margin sets
            // them on: this is the editor talking about the poem.
            return Some(Line::from(Span::styled(
                out,
                ink.page().fg(ink.furniture()),
            )));
        }
        // A row the margin bought with nothing in it — `always`, or a `loose`
        // row whose paragraph carries something elsewhere. Painted rather than
        // skipped, so the page keeps its ground.
        return row_has_reading(editor, rope, row)
            .then(|| Line::from(Span::styled("", ink.page())));
    }
    let line_start = rope.line_to_char(row.line);
    let start_in_line = row.start - line_start;
    // Control characters get their pictures here too (#398) — a reading is
    // text on the page like any other, and a NUL in one would draw nothing.
    let mut text: Vec<char> = yumete_core::zong::line_chars(rope, row.line)
        .into_iter()
        .map(|c| yumete_cjk::control_picture(c).unwrap_or(c))
        .collect();
    yumete_cjk::show_orphan_marks(&mut text);
    let text = text;
    let column = drawn_columns(drawn, lead);
    let mut out = String::new();
    let mut col = 0usize;
    for group in &groups {
        let i = group.base.0.saturating_sub(start_in_line);
        let Some(&want) = column.get(i) else { continue };
        // **A reading wider than its base runs on past it**, and the next one
        // then wants to start before the pen has got there. Push it right
        // rather than drop it: 「<ruby>永<rt>ㄩㄥˇ</rt></ruby><ruby>和<rt>ㄏㄜˊ</rt></ruby>」
        // is two 字 and two readings, and neither may silently go. A reading a
        // cell off its base is a misalignment the reader can see and correct
        // for; a missing one is a reading they will never know was there.
        let mut want = want.max(col + usize::from(col > 0));
        // As it reads: a reading per character (`qì|xiàng` in the brace
        // form) is drawn with a space where the bar is.
        let reading: String = match group.reading.1 <= text.len() {
            true => group.reading_of(&text).replace(yumete_core::ruby::SPLIT, " "),
            false => String::new(),
        };
        if reading.is_empty() {
            continue;
        }
        // **Group ruby is centred over its base** (JLREQ §3.3.6): 「大阪」 read
        // 「おおさか」 is one reading of one word, and setting it flush left
        // over a four-square base leaves it pointing at the first character.
        // Only when there is room — a reading wider than its base already
        // starts where its base does.
        let base_end = group.base.1.saturating_sub(start_in_line);
        if let Some(&end) = column.get(base_end) {
            let base_width = end.saturating_sub(want);
            let reading_width = yumete_cjk::str_width(&reading);
            if base_width > reading_width {
                want += (base_width - reading_width) / 2;
            }
        }
        out.push_str(&" ".repeat(want - col));
        out.push_str(&reading);
        col = want + yumete_cjk::str_width(&reading);
    }
    (!out.trim().is_empty()).then(|| {
        // A rung back from the writing, the way the 縱書 margin sets one: a
        // reading is *about* the text, and a reading in the text's own colour
        // reads as a second line of it.
        Line::from(Span::styled(out, ink.page().fg(ink.quiet())))
    })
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

/// A paragraph's opening squares, and what is drawn in them.
///
/// White by default — that is what a book prints — with two answers for a
/// draft being edited, where 「這裏原本有個空行」 is a live question: a band,
/// or a mark in the first square. Both are set **back**, not forward: this is
/// furniture about the writing, not the writing.
fn indent_span(indent: usize, editor: &Editor, ink: crate::theme::Palette) -> Span<'static> {
    use yumete_core::zong::IndentHint;
    match editor.indent_hint() {
        IndentHint::None => Span::styled(" ".repeat(indent), ink.page()),
        IndentHint::Colour => Span::styled(
            " ".repeat(indent),
            ink.ground(yumete_config::rung::BAND),
        ),
        IndentHint::Symbol => {
            let mark = editor.indent_symbol().to_string();
            let width = yumete_cjk::str_width(&mark).min(indent);
            let text = format!("{mark}{}", " ".repeat(indent.saturating_sub(width)));
            Span::styled(text, ink.page().fg(ink.rule()))
        }
    }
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
/// drawn after the line, and the caret after it.
///
/// **The 中/英 tag at the right has its own room**, so a long value and its
/// caret do not run under `[中 靈明]`: the line is fitted to
/// the row less the tag and a space before it ([`value_line_tag`]).
fn prompt_view(editor: &Editor, ime: &ImeSession, width: u16) -> Option<(String, usize)> {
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
    while skip < before.len() && yumete_cjk::str_width(&before[skip..].iter().collect::<String>()) > room {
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
fn value_line_tag(editor: &Editor, ime: &ImeSession, width: u16) -> String {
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
fn tag_room(tag: &str) -> usize {
    match tag.is_empty() {
        true => 0,
        false => yumete_cjk::str_width(tag) + 1,
    }
}

/// `text` cut to `width` cells, a wide character that would straddle the
/// edge left out.
fn cut_to_width(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut wide = 0;
    for g in yumete_cjk::graphemes(text) {
        let w = yumete_cjk::grapheme_width(g);
        if wide + w > width {
            break;
        }
        out.push_str(g);
        wide += w;
    }
    out
}

/// The bottom row: what you are typing, what just happened, or what you can
/// press — in that order, because only one of them can have the row (#302).
///
/// Quieter than the status line, and deliberately: the status line is the
/// page's own footing and is always there, while this only sometimes has
/// something to say. Set on the page's own ground rather than reversed, so a
/// blank one reads as part of the margin instead of as an empty bar.
fn draw_command(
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
        let line = format!("{prefix}{text}{}", prompt_preedit(editor, ime));
        // The guess is a rung back from what was actually typed — a colour,
        // not `DIM`, so it is still visibly *not yet* part of the line on a
        // terminal that drops the attribute.
        let guess = page.fg(ink.at(yumete_config::rung::RULE));
        let drawn = editor.prompt_ghost();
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
                for (piece, part) in &parts {
                    let paint = match part {
                        yumete_core::command::SubstPart::Find => page.fg(ink.mark()),
                        yumete_core::command::SubstPart::Replace => page.fg(ink.green()),
                        _ => page.fg(ink.gold()),
                    };
                    put_text(buf, x, area.y, right, &drawable(piece), paint);
                    x += yumete_cjk::str_width(piece) as u16;
                }
                let rest = prompt_preedit(editor, ime);
                put_text(buf, x, area.y, right, &drawable(&rest), news);
                x += yumete_cjk::str_width(&rest) as u16;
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
                let rest = format!("{text}{}", prompt_preedit(editor, ime));
                put_text(buf, x, area.y, right, &drawable(&rest), page.fg(ink.mark()));
                x += yumete_cjk::str_width(&rest) as u16;
            }
            // **A shell line's label is gold**, as `搜索:` is: it
            // says who the line is for, and the rest is what is typed.
            None if editor.mode() == yumete_core::input::Mode::Command
                && editor.prompt_label().is_some_and(|l| l != ":") =>
            {
                put_text(buf, x, area.y, right, &drawable(&prefix), label);
                x += yumete_cjk::str_width(&prefix) as u16;
                let rest = format!("{text}{}", prompt_preedit(editor, ime));
                put_text(buf, x, area.y, right, &drawable(&rest), news);
                x += yumete_cjk::str_width(&rest) as u16;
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
                let at = edge.saturating_sub(yumete_cjk::str_width(&tag) as u16).max(area.x);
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
        editor.recording_register().map(|r| format!("@{r}")).unwrap_or_default(),
        match editor.preview_at().is_some() {
            true => "[preview]".to_string(),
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
            put_text(buf, right - wide, area.y, right, &drawable(&text), page.fg(ink.gold()));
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

/// **一個框裝得下的那一段，以及光標落在它的第幾個字上**。
///
/// `room` 是**格子**數。一個漢字兩格，所以「裝得下幾個字」要一個字一個字加寬度
/// 加出來——按字數算的話一句中文會多出一倍，而多出來的那一半是看不見地被牆截掉
/// 的。寬字只剩一格的時候整個不要：半個字畫不出來。
///
/// `keep_tail` 為真時窗口**貼着光標往左展**（正在打字的那幾格），否則從頭展（位
/// 置那一格裝的是一個名字，留頭纔認得出來）。
fn window_on(text: &str, caret: usize, room: usize, keep_tail: bool) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    if yumete_cjk::str_width(text) <= room {
        return (text.to_string(), caret.min(chars.len()));
    }
    let caret = caret.min(chars.len());
    match keep_tail {
        // **窗口含住光標，而光標後面那一截照畫。**
        //
        // 只回 `chars[from..caret]` 的話**光標後面一個字都不畫**：打完一長串再按 `h`
        // 往左走，字一個一個消失。
        //
        // 所以先往右佔滿，再把剩下的預算往左補：光標貼着右邊的時候（打字的常態）
        // 後面沒有東西，而光標退回中間的時候後面那一截還在。
        true => {
            let mut wide = 0usize;
            let mut upto = caret;
            while upto < chars.len() {
                let w = yumete_cjk::char_width(chars[upto]);
                if wide + w > room {
                    break;
                }
                wide += w;
                upto += 1;
            }
            let mut from = caret;
            while from > 0 {
                let w = yumete_cjk::char_width(chars[from - 1]);
                if wide + w > room {
                    break;
                }
                wide += w;
                from -= 1;
            }
            (chars[from..upto].iter().collect(), caret - from)
        }
        false => {
            let mut wide = 0usize;
            let mut upto = 0usize;
            while upto < chars.len() {
                let w = yumete_cjk::char_width(chars[upto]);
                if wide + w > room {
                    break;
                }
                wide += w;
                upto += 1;
            }
            (chars[..upto].iter().collect(), caret.min(upto))
        }
    }
}

fn box_in(
    buf: &mut ratatui::buffer::Buffer,
    at: Rect,
    shown: &str,
    caret: usize,
    typing: bool,
    ink: crate::theme::Palette,
) -> Option<Position> {
    // 一格高的一條：`at.x` 是框的左邊，`at.right()` 是它右邊的牆。
    let (box_at, y, to) = (at.x, at.y, at.right());
    // Where that character starts, in cells: everything before it, measured.
    // Warning: **Cells, not characters** — 一個漢字佔兩格, and a cursor placed by
    // character count lands half a word to the left on a line of prose.
    let before: String = shown.chars().take(caret).collect();
    let at = box_at + yumete_cjk::str_width(&before) as u16;
    if at >= to {
        return None;
    }
    if typing {
        // Warning: **不畫那根豎槓，交給終端自己的光標。** `set_symbol("▏")` 會**蓋掉
        // 那一格原來的字**——光標停在末尾時看不出來（末尾本來就是空格），可 `I`、`c`
        // 能把它停在字中間，於是「冬雪很冷」畫成「冬雪▏ 冷」，「很」被吃了。
        //
        // 下面那一句本來就把硬件光標放在這裏了，而命令行那條路（`:` 提示）也
        // 只放光標、不畫槓。一個位置一種說法就夠。
        return Some(Position { x: at, y });
    }
    // The block: the character as it stands, ink and ground swapped. A 漢字
    // covers two cells and the second one carries no symbol, so both are
    // painted or the block comes out half-width.
    //
    // Warning: **What it stands on is a cluster, not a `char`** (#422). `caret` counts
    // `char`s, so the cluster it is standing on is the one whose own `char`s
    // reach it — for `Warning: ` that is two cells, and `char_width` of the first
    // `char` alone says one, leaving the right half of the emoji un-inverted.
    let mut wide = 1u16;
    let mut seen = 0usize;
    for g in yumete_cjk::graphemes(shown) {
        let n = g.chars().count();
        if caret < seen + n {
            wide = yumete_cjk::grapheme_width(g) as u16;
            break;
        }
        seen += n;
    }
    let block = Style::default().bg(ink.text()).fg(ink.paper());
    for step in 0..wide.max(1) {
        if let Some(c) = buf.cell_mut((at + step, y)) {
            c.set_style(block);
        }
    }
    None
}


/// **The live count**, as the status line writes it: empty where
/// `[editor] status_count` says not to show it — by default, in a code file.
fn status_count_of(editor: &Editor, config: &Config) -> String {
    let show = match config.editor.status_count.trim() {
        "all" => true,
        "off" => false,
        _ => !editor.writes_code(),
    };
    match show.then(|| editor.live_count()).flatten() {
        // English counts one word in the singular.
        Some((Some(picked), 1)) => say!("ui.count-of-one", picked, 1),
        Some((Some(picked), whole)) => say!("ui.count-of", picked, whole),
        Some((None, 1)) => say!("ui.count-one", 1),
        Some((None, whole)) => say!("ui.count", whole),
        None => String::new(),
    }
}

/// Where the cursor is, in the terms the layout is read in.
///
/// Vertically the coordinates are named for the directions they run in:
/// paragraphs stack across the page, so a paragraph number is a 橫 position;
/// the 縱 is which run of it; 字 is how far down that run. "Ln" and "Col"
/// would each mean two things here. In a grid the useful pair is the row and
/// *which column* — "column 143" of a line of 拆分 means nothing to anybody.
fn position_of(editor: &Editor) -> String {
    position_in(editor, true)
}

/// The same, one field shorter (#500).
///
/// Warning: **字 is the field that gives way.** Adding it made the position six cells
/// wider, and the position is the status line's floor — so on a sixty-cell
/// terminal it pushed the character readout off the line altogether, and that
/// readout is the only thing on the screen that can answer 「is this character
/// wrong, or is it the font?」. 行 and 列 place the caret; 字 is the extra one,
/// so 字 is the one that goes. The readout already gives way in three stages;
/// this is the same idea one field to the left.
fn position_short(editor: &Editor) -> String {
    position_in(editor, false)
}

fn position_in(editor: &Editor, full: bool) -> String {
    if let Some(where_) = editor.table_status() {
        // **The number the gutter shows.** In the window that is this
        // table's own row; in prose it is the file's line, which is what the
        // gutter draws there.
        // **Row, column, and which column that is** (#497): 「行 105, 列 2
        // [星陳]」. The same shape as the prose line below it, so the two read
        // as one readout rather than two — and the column *number* is what the
        // `t1/` and `t2-10?` keys are addressed by, so it has to be on the
        // page somewhere.
        let column = editor.cell_position().map(|(_, cell)| cell + 1).unwrap_or(1);
        // **A table with no rows has no row number**: 「行 —, 列 1 [名]」, not
        // 「行 2」 on a `.csv` one `␣t d` past its last row — a row the grid
        // draws nothing on. The column half stays: it is what `t1/` and
        // `t2-10?` address a column by, and `␣t H` and `o` are both about the
        // column you are in.
        let row = match editor.table_is_rowless() {
            true => "—".to_string(),
            false => editor.table_row_number().to_string(),
        };
        return say!("ui.position-in-table", row, column, where_);
    }
    if editor.layout() == WritingLayout::Vertical {
        let at = editor.zong_position();
        // **縱橫字, and they are 行列字 turned a quarter turn** (#500).
        // The mapping: 「竖排的纵＝横排的行，竖排的横＝横排的列。我用纵横
        // 是因为不想和行列混淆。」 So the three numbers mean exactly what the
        // three on a horizontal page mean, and the names are different only so
        // that a reader never has to ask which page they are looking at:
        //
        // * 縱 is the **logical line** — absolute, not the visual column. A
        //   paragraph long enough to wrap runs over several columns and they
        //   all carry the same 縱 number, exactly as a wrapped line on a
        //   horizontal page carries one 行 number.
        // * 橫 is how far along that line, in slots — the 列.
        // * 字 is how far along in characters. It parts company with 橫 wherever
        //   緃中横 packs two half-width characters into one slot.
        // **Spelt out both ways, not looked up.** `messages.toml` is audited
        // against the literal tags the tree says, so a key held in a variable
        // reads as a tag nobody says.
        return match full {
            true => say!(
                "ui.position-vertical",
                at.line + 1,
                at.slot_in_line + 1,
                editor.cursor_column() + 1
            ),
            false => say!("ui.position-vertical-short", at.line + 1, at.slot_in_line + 1),
        };
    }
    // **A cursor a closed fold hides is said where it is**, as vim says it
    // (`:3` in a fold of lines 2–4 reads Ln 3).
    if let Some(at) = editor.hidden_place() {
        let rope = editor.current_buffer().rope();
        let line = rope.char_to_line(at);
        let column = yumete_core::motion::visual_column(rope, at);
        let chars = at - rope.line_to_char(line);
        return match full {
            true => say!("ui.position", line + 1, column + 1, chars + 1),
            false => say!("ui.position-short", line + 1, column + 1),
        };
    }
    // Warning: **Said, not spelt out** (#497). This was a hardcoded `Ln {}, Col {}`,
    // so the one part of the status line a reader looks at most was English on
    // a 繁體 page and stayed English under `--lang=zhs` too.
    // **列 and 字 are two different numbers on a Chinese page** (#500), and
    // Both are wanted: 「横排因为有全角半角，列和字不一定一样，字表示的是字符
    // （半角+全角），而列就是半角。」 Eleven cells into a line is the sixth
    // character when five of them are 漢字, and which one you want depends on
    // what you are doing — a ruler at 40 counts cells, a publisher counts 字.
    match full {
        true => say!(
            "ui.position",
            editor.cursor_line() + 1,
            editor.cursor_visual_column() + 1,
            // **「字」數的是字素，不是碼位**——`cursor_column`
            // 交的是字符下標，那是別處要的東西。見 `Editor::cursor_grapheme`。
            editor.cursor_grapheme() + 1
        ),
        false => say!(
            "ui.position-short",
            editor.cursor_line() + 1,
            editor.cursor_visual_column() + 1
        ),
    }
}

/// What to say about the character under the cursor: its code point,
/// `U+6625`, in as many lengths as it can give way in.
///
/// The code point alone, not the character — it is on the page under the
/// cursor already — and not its Unicode block, which a status line per window
/// has no room for. It still answers the question the readout exists for: is
/// the character wrong, or the font? An invisible character the Unicode alarm
/// tints keeps its name, in a longer first length: that name is the only way
/// to tell what is hidden there.
fn char_info(editor: &Editor, config: &Config) -> Vec<String> {
    if !config.editor.char_info || editor.prompt().is_some() {
        return Vec::new();
    }
    // **A table with no rows has no character under the caret**: the caret
    // waits on the header line, and the grid draws that line frozen at the top
    // and never as a row — so 「U+540D」 there would name a cell the reader
    // cannot see, beside a row number that already says 「—」.
    if editor.table_is_rowless() {
        return Vec::new();
    }
    // **The Unicode alarm names what the tint stands for** (#252): the tinted
    // cell is an ordinary character, and the reason it is tinted is hidden
    // before it.
    if let Some(c) = editor.alarm_at_cursor().filter(|_| config.editor.unicode_alarm) {
        let point = yumete_cjk::blocks::codepoint(c);
        let name = yumete_core::alarm::name(c).unwrap_or_default();
        return vec![format!("{point} · {name}"), point];
    }
    // **一個字簇，不是一個碼位**。屏幕上的一個「字」可以是好幾個：
    // 帶異體字選擇符的漢字是漢字 ＋ 一個 Plane-14 的標籤，`🈚️` 是 U+1F21A ＋
    // U+FE0F。按碼位問，這一欄說的是那一串的頭一個——而讀者指着的是整個，同
    // `空格 n` 那一扇（`glosses`）。
    let Some(g) = editor.grapheme_at_cursor().filter(|g| !g.is_empty()) else {
        return Vec::new();
    };
    // 逐個寫 `U+`，不把後面幾個接在頭一個屁股上：`U+3402+E0101` 讀起來像一個
    // 碼位多了條尾巴。
    //
    // A character with no printable form — a TAB — is said by its code point
    // like any other, never handed to the terminal (#375).
    vec![g.chars().map(yumete_cjk::blocks::codepoint).collect::<Vec<_>>().join(" ")]
}

/// Draw the floating candidate panel below the cursor (Feature #28).
///
/// The first line is the preedit (raw / segmented code); the rows below are the
/// current page's candidates as `n 候選 下標`, with the highlighted one on the
/// highlight's ground from border to border (see [`vertical::Skin`]). The panel
/// is clamped to stay within `area`.
#[allow(clippy::too_many_arguments)]
fn draw_candidate_panel(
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
        let rows = shortcut_lines(&shortcut, room).into_iter().map(PanelRow::from).collect();
        let what = Floating { head, rows, lit: None, keep_off_the_caret: false };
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
fn candidate_rows(config: &Config, candidates: &[Candidate], width: u16) -> Vec<PanelRow> {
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
fn under_the_caret(pane: Rect, cursor_y: u16) -> Rect {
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
    format!("{} {}", vertical::index_mark(&config.panel.markers, i), text)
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
fn draw_candidate_row(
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
        spans.push(Span::styled(code, Style::default().bg(skin.paper()).fg(skin.helper())));
    }
    let chosen = Style::default().bg(skin.highlight()).fg(skin.on_highlight());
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
        spans.extend(parts.into_iter().map(|(text, style)| Span::styled(text, style)));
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
fn shortcut_lines(rows: &[(String, String)], room: u16) -> Vec<String> {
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
struct PanelRow(Vec<(String, Tone)>);

impl PanelRow {
    fn push(&mut self, text: String, tone: Tone) {
        self.0.push((text, tone));
    }
    fn width(&self) -> usize {
        self.0.iter().map(|(text, _)| yumete_cjk::str_width(text)).sum()
    }
    /// The row as it reads, without its colours.
    fn text(&self) -> String {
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
struct Floating {
    /// 打頭那一行，退一步的顏色：碼串或者標題。候選面板在碼寫進了正文的
    /// 時候沒有這一行。
    head: Option<String>,
    /// 一行一條，不算打頭那一行。
    rows: Vec<PanelRow>,
    /// `rows` 裏哪一條是選中的（候選面板的首選）。
    lit: Option<usize>,
    /// **這一扇不許蓋住光標那一行。**
    ///
    /// 只有候選面板是 `true`：「正在打的那個字是這扇面板唯一不許藏的東西」只是它
    /// 那一扇的規矩。快捷符號表**有意**鋪滿整個區域（它自己在末尾加一行「還有更
    /// 多」），`a_shortcut_table_taller_than_the_window_says_there_is_more` 攔過一次。
    keep_off_the_caret: bool,
}

/// Frame `what` in the floating panel below the caret, lighting its `lit` row.
///
/// Shared by the candidate list and 快捷符號 because the frame, the placing and
/// the clamping are the same job — only the rows and whether anything is
/// selected differ. `lit` is `None` for 快捷符號: nothing there is selected,
/// and a lit first row would read as 「press Space for this one」.
fn draw_panel_rows(
    frame: &mut Frame,
    config: &Config,
    area: Rect,
    cursor_x: u16,
    cursor_y: u16,
    what: Floating,
) {
    let Floating { mut head, rows, lit, keep_off_the_caret } = what;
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
    let chosen = Style::default().bg(skin.highlight()).fg(skin.on_highlight());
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
            Line::from(Span::styled(format!("{}{}", row.text(), " ".repeat(pad)), chosen))
        } else {
            let spans: Vec<Span> = row.0.into_iter().map(|(text, t)| Span::styled(text, tone(t))).collect();
            Line::from(spans)
        };
        lines.push(line);
    }

    let inner = crate::chrome::draw(frame, panel, &crate::chrome::Ring {
        foot: None,
        rounded: config.panel.rounded,
        open_sides: false,
        border: Style::default().fg(skin.border()).bg(skin.paper()),
        ground,
        title: None,
    });
    // The rows go inside the ring rather than through a `Paragraph`'s own
    // block: the ring is `chrome`'s, and one thing should draw it.
    frame.render_widget(Paragraph::new(with_room_for_wide_glyphs(lines)).style(ground), inner);
}

// Warning: **測試模組一律擺在檔尾。** `messages.rs` 那張「每個標籤都有條目」的網把源碼
// 切在**第一個**頂格的 `#[cfg(test)]\nmod ` 處——擺在檔案中間，它後面**所有的
// `say!` 都從網裏消失**，於是測試轉而報「messages.toml 裏有一堆沒人說」。那一條
// 就寫在 `messages.rs::source` 的註釋裏。
#[cfg(test)]
mod preview_wire {
    use super::*;

    /// 一個什麽都不做的 `Job`，只為了問它那幾個判斷。
    fn idle() -> Job {
        let (_tx, rx) = std::sync::mpsc::channel();
        Job {
            what: "test",
            child: std::process::Command::new("true").spawn().expect("`true` 跑得起來"),
            said: rx,
            file: std::path::PathBuf::from("/nowhere/a.typ"),
            preview: 0,
            shown: None,
            named: std::path::PathBuf::from("/nowhere/a.typ"),
            control: None,
            control_at: None,
            redial: None,
            caret: None,
            pushed: None,
        }
    }

    /// **沒有 socket 也沒有地址，就不要把整份稿子變成字串。**
    ///
    /// Warning: 這一條守的是一個看不見的開銷：`rope().to_string()` 若無條件跑在
    /// `wants` 之前，一章三百 KB 的稿子**每一幀複製一遍**，而九成九的幀正文沒動。
    /// 判準是「問得出要不要推」，而不是「推的時候發現不用推」。
    #[test]
    fn nothing_to_push_into_costs_nothing() {
        let job = idle();
        assert!(!job.wants((1, 1)), "沒有 socket 也沒有地址");
    }

    /// 同一版不推第二遍；換了一版纔推。
    #[test]
    fn the_same_revision_is_not_pushed_twice() {
        let mut job = idle();
        // 裝作接上了：有地址、而且已經可以撥。
        job.control_at = Some("127.0.0.1:1".to_string());
        job.redial = Some(std::time::Instant::now());
        assert!(job.wants((1, 7)), "沒推過");
        job.pushed = Some((1, 7));
        assert!(!job.wants((1, 7)), "推過了");
        assert!(job.wants((1, 8)), "改了一個字");
        assert!(job.wants((2, 7)), "換了一個緩衝區");
    }

    /// **斷了之後兩秒纔撥一次，不是每一幀撥一次。**
    ///
    /// Warning: 每按一個鍵撥一次 TCP，在排版器真的關掉之後是打字時看得見的頓。
    #[test]
    fn a_dropped_socket_is_redialled_on_a_clock_not_every_frame() {
        let mut job = idle();
        job.control_at = Some("127.0.0.1:1".to_string());
        job.redial = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        assert!(!job.can_redial(), "還沒到點");
        assert!(!job.wants((1, 1)), "沒到點就別造字串");
        job.redial = Some(std::time::Instant::now());
        assert!(job.can_redial(), "到點了");
    }

    /// 地址記着纔接得回來 —— 沒記地址的時候撥不了。
    #[test]
    fn without_an_address_there_is_nothing_to_redial() {
        let mut job = idle();
        job.redial = Some(std::time::Instant::now());
        assert!(!job.can_redial());
    }
}

#[cfg(test)]
mod window_title_tests {
    use super::window_title;

    /// **File, project, app**.
    #[test]
    fn the_title_names_the_file_the_project_and_the_app() {
        assert_eq!(window_title("note.md", false, Some("proj")), "note.md — proj — yumete");
        assert_eq!(window_title("note.md", true, Some("proj")), "note.md [+] — proj — yumete");
        assert_eq!(window_title("note.md", false, None), "note.md — yumete", "no project, no folder");
        assert_eq!(window_title("a\x1b]0;x\x07b", false, None), "a]0;xb — yumete", "a file's own escapes never reach the title");
    }
}

#[cfg(test)]
mod shot_tests {
    use super::*;
    use crate::terminal_window::Window;

    fn ghostty() -> Window {
        Window { id: 187, pid: 20, owner: "Ghostty".to_string(), layer: 0, bounds: (10, 40, 800, 600) }
    }

    fn here() -> std::path::PathBuf {
        std::env::temp_dir()
    }

    /// The old line's failure in two shapes: no window must mean no
    /// `screencapture`, not `screencapture -R ""`.
    #[test]
    fn no_window_means_nothing_runs() {
        let line = "screencapture -x -o -l\"$YUMETE_WINDOW\" \"${YUMETE_SHOT:--c}\"";
        let refused = photograph_command(line, None, &here(), None, true).err();
        assert_eq!(refused, Some(say!("ui.shot-no-window")));
        // A line of somebody's own that never asks which window still runs.
        assert!(photograph_command("true", None, &here(), None, true).is_ok());
        assert_eq!(photograph_command("  ", None, &here(), None, true).err(), Some(say!("ui.no-screenshot-command")));
    }

    #[test]
    fn a_missing_permission_is_named_with_the_terminal_and_nothing_runs() {
        let line = "screencapture -x -o -l\"$YUMETE_WINDOW\" \"${YUMETE_SHOT:--c}\"";
        let refused = photograph_command(line, None, &here(), Some(&ghostty()), false).err();
        assert_eq!(refused, Some(say!("ui.shot-needs-screen-recording", "Ghostty")));
        assert!(photograph_command(line, None, &here(), Some(&ghostty()), true).is_ok());
    }

    /// Everything the command prints comes back to the editor — none of it
    /// reaches the terminal — and it is told which window and where to.
    #[cfg(unix)]
    #[test]
    fn the_command_prints_to_the_editor_not_the_terminal() {
        let line = "echo \"$YUMETE_WINDOW $YUMETE_WINDOW_RECT $YUMETE_SHOT\"; echo complaint >&2; \
                    if (: </dev/tty) 2>/dev/null; then echo has-a-tty >&2; fi; exit 3";
        let dest = std::path::Path::new("/tmp/a.png");
        let out = photograph_command(line, Some(dest), &here(), Some(&ghostty()), true)
            .expect("a command")
            .output()
            .expect("it runs");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "187 10,40,800,600 /tmp/a.png\n");
        assert_eq!(String::from_utf8_lossy(&out.stderr), "complaint\n", "and no controlling terminal");
        assert_eq!(out.status.code(), Some(3));
    }

    #[cfg(unix)]
    #[test]
    fn a_failure_is_one_line_on_the_status_bar() {
        let mut config = Config::default();
        config.editor.screenshot = "echo first >&2; echo second >&2; exit 1".to_string();
        assert_eq!(photograph_the_screen(&config, None, &here()), say!("ui.screenshot-failed", "first"));
    }

    #[test]
    fn osascript_s_coordinates_are_left_out() {
        let said = b"142:158: execution error: System Events got an error: osascript is not allowed assistive access. (-25211)\n";
        assert_eq!(
            first_complaint(said).as_deref(),
            Some("System Events got an error: osascript is not allowed assistive access. (-25211)")
        );
        assert_eq!(
            first_complaint(b"\n screencapture: -R requires a valid rect (x,y,w,h)\n").as_deref(),
            Some("screencapture: -R requires a valid rect (x,y,w,h)")
        );
        assert_eq!(first_complaint(b"  \n"), None);
    }

    #[test]
    fn the_screen_is_drawn_whole_after_a_program_ran() {
        assert!(shot_runs_a_program(&ShotJob::Screen));
        assert!(shot_runs_a_program(&ShotJob::Png { target: "a.png".into() }));
        assert!(!shot_runs_a_program(&ShotJob::Page { target: "a.html".into(), text: false }));
    }
}

#[cfg(test)]
mod fit_tests {
    use super::*;

    fn row(buf: &ratatui::buffer::Buffer, y: u16) -> String {
        buffer_to_text(buf).lines().nth(y as usize).unwrap_or_default().trim_end().to_string()
    }

    /// **What does not fit ends with a `…`**, inside the room it was given.
    #[test]
    fn elide_ends_a_cut_with_the_mark_and_stays_inside_the_room() {
        assert_eq!(elide("雪下得早", 8), "雪下得早", "it fits: nothing is cut, nothing is said");
        for room in 3..12 {
            let cut = elide("山路斷了，她在門口站着", room);
            assert!(cut.ends_with('…'), "{room}: {cut:?}");
            assert!(yumete_cjk::str_width(&cut) <= room, "{room}: {cut:?} runs past the room");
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
        assert_eq!(row(&cut, 0), "a sentence l", "put_text cuts at the edge, unmarked");
        assert_eq!(row(&fit, 0), "a sentence …");
        assert_eq!(after, 12, "and it hands back the cell after the mark");
        // What fits is drawn exactly as put_text draws it.
        let mut a = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 16, 1));
        let mut b = a.clone();
        assert_eq!(put_text(&mut a, 2, 0, 12, "冬天", Style::default()), put_fit(&mut b, 2, 0, 12, "冬天", Style::default()));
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
        let line = text.lines().find(|l| l.contains("a-command")).unwrap_or_default();
        assert!(line.contains('…'), "the cut is not marked:\n{text}");
        assert!(!line.contains("on-and-on"), "{text}");
    }
}
