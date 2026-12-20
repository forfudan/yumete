use super::*;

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
    /* 那扇設置面板，`--keys` 開過的話 */
    settings: Option<&yumete_config::panel::Panel>,
) -> String {
    frame_to(
        editor,
        config,
        ime,
        width,
        height,
        Form::Text,
        Pages {
            settings,
            genda: None,
            words: None,
        },
    )
}

/// [`frame_to_text`] with every page `--keys` may have opened over the text.
pub fn frame_to_text_with(
    editor: &mut Editor,
    config: &Config,
    ime: &ImeSession,
    width: u16,
    height: u16,
    pages: Pages,
) -> String {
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
        let grow = |at: u16, want: u16, got: u16| {
            (i32::from(at) + i32::from(want) - i32::from(got)).clamp(1, i32::from(u16::MAX / 4))
                as u16
        };
        (w, h) = (grow(w, width, pane.width), grow(h, height, pane.height));
    }
    (w, h)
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
    Ansi {
        width: u16,
        height: u16,
    },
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
        Pages {
            settings,
            genda: None,
            words: None,
        }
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
    /* 那扇設置面板，`--keys` 開過的話 */
    settings: Option<&yumete_config::panel::Panel>,
) -> String {
    frame_to(
        editor,
        config,
        ime,
        width,
        height,
        Form::Html,
        Pages {
            settings,
            genda: None,
            words: None,
        },
    )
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
    let Offscreen {
        mut terminal,
        mut seats,
    } = Offscreen::new(width, height);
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
/// no reader would ever see. So the screen and its `Seats` live as long as
/// the keys do, and each key gets the frame [`run`] would have drawn before it.
pub struct Offscreen {
    pub(crate) terminal: ratatui::Terminal<ratatui::backend::TestBackend>,
    pub(crate) seats: Seats,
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
    pub fn between_keys(
        &mut self,
        editor: &mut Editor,
        config: &Config,
        ime: &mut ImeSession,
        pages: Pages,
    ) {
        let (width, height) = self.size();
        // A guess asked for by hand (`ghost_text_ask`), answered before the
        // frame: there is no pause to wait through between pressed keys.
        crate::ghost_text::answer_at_once(editor, config, ime.is_composing());
        loop {
            measure_for_the_keys(editor, config, ime, width, height, &self.seats);
            editor.keep_the_lists_current();
            fit_the_page(ime, editor, config, width, height);
            editor.move_the_problems();
            offscreen_frame(
                &mut self.terminal,
                &mut self.seats,
                editor,
                config,
                ime,
                pages,
            );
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
    pub fn shot(
        &mut self,
        editor: &mut Editor,
        config: &Config,
        ime: &mut ImeSession,
        form: Form,
        pages: Pages,
    ) -> String {
        let (width, height) = self.size();
        crate::ghost_text::answer_at_once(editor, config, ime.is_composing());
        measure_for_the_keys(editor, config, ime, width, height, &self.seats);
        fit_the_page(ime, editor, config, width, height);
        frame_into(
            &mut self.terminal,
            &mut self.seats,
            editor,
            config,
            ime,
            form,
            pages,
        )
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
        editor.set_page_top_row(seats[editor.live_pane()].top);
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
        editor.set_dictionary(
            &ch,
            yumete_core::editor::Found {
                rows: found.rows,
                divided: found.divided,
            },
        );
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
    let pages = Pages {
        settings: settings.or(mine.as_ref()),
        ..pages
    };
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
        Form::Ansi {
            width: most_w,
            height: most_h,
        } => {
            let pane = page_areas(editor, config, Rect::new(0, 0, width, height), 0).panes
                [editor.live_pane()];
            let pane = Rect {
                width: pane.width.min(most_w),
                height: pane.height.min(most_h),
                ..pane
            };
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
pub(crate) fn measure_for_the_keys(
    editor: &mut Editor,
    config: &Config,
    ime: &ImeSession,
    width: u16,
    height: u16,
    seats: &Seats,
) {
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
        picker_height(Rect {
            height: areas.floor.max(1),
            ..Rect::new(0, 0, width, height)
        }),
        editor.picker_box_shown(),
    ));
    // **…以及這一頁真畫了哪一段**（#406）：`gw` 的落腳點只算屏幕上的，而
    // 「屏幕上」是畫的那一支上一幀量出來的。同上一句，上一幀的答案。
    if let Some((a, b)) = seats[editor.live_pane()].drawn_span {
        editor.set_page_span(a, b);
        editor.set_page_top_row(seats[editor.live_pane()].top);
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

/// Which build drew the pictures — set once, by the binary, at start-up.
///
/// A shot pasted into a bug report is useless if nobody can say what it is a
/// picture *of*: 「面板畫錯了」 about a binary three days old is a different
/// conversation from the same sentence about HEAD. The binary knows its own
/// stamp ([`env!("YUMETE_VERSION")`]) and hands it over here; a caller that
/// never does — every test in this crate — gets frames with no footer, which
/// is what a frame compared against an expected picture needs.
static BUILD: std::sync::OnceLock<String> = std::sync::OnceLock::new();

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
            || style
                .add_modifier
                .intersects(Modifier::REVERSED | Modifier::UNDERLINED | Modifier::CROSSED_OUT)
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

/// A drawn buffer as HTML that keeps the terminal's grid, with the sheet
/// that draws it: see [`shot_html`].
pub(crate) fn buffer_to_html(buffer: &ratatui::buffer::Buffer) -> String {
    shot_html::standalone(buffer)
}
