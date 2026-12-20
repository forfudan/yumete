use super::*;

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
    answer_theme_requests(editor, config, false);
    let mut screen = Screen::enter(config.editor.mouse)?;
    let enhanced = screen.enhanced;

    let mut viewport = Seats::default();
    let mut shift = ShiftTap::default();
    // What the left button is doing between a press and its release.
    let mut pointer = Pointer::default();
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
    // Where keys come from, for the hints an unbound key may give.
    editor.knows_the_key_sources(crate::key_sources::of(config.ime.others));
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
    let mut detection = Detection::new();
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
    // **Ghost text**: the same bell, rung when the model answers.
    let mut ghosts = crate::ghost_text::Ghosts::default();
    crate::ghost_text::ring_on_answers(doorbell.clone());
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
        // **Is yumete going to read this key itself?** Wherever the keys are
        // yumete's (`keys_are_yumetes`: commands, names, the whole `:` line)
        // the answer is always yes; where text is typed, only if yume can
        // actually type it — which is the same pair the status line stands on
        // (`standing_language_tag`) and the same pair the keyboard flags are
        // pushed for, two lines apart on purpose.
        //
        // Warning: **not `mode != Normal`, and not `composes_here` either.**
        // `[ime] start` is `false` out of the box, so a fresh session is
        // engaged with **no 碼表**: asking only `engaged` would take the
        // system's input method away from a writer whose yumete cannot type
        // 漢字 either, leaving nothing to type with in Insert. Handing the
        // keyboard back wherever yume could compose would include the `:`
        // line, where `:w` would have its `w` composed by the system's input
        // method and the file would never be written — and a line that is
        // 中 for an argument and 英 for a name would send the system a signal
        // with every step of the caret across the two.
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
        let typing_in_a_cell = settings
            .panel
            .as_ref()
            .and_then(|p| p.cell.as_ref())
            .is_some_and(|c| c.bar)
            || genda.typing();
        system_ime.want(system_ime_aside(
            editor,
            typing_in_a_cell,
            yume_has_the_keys,
        ));
        // **The hover panel's settings, and never while composing.** The
        // reader passes the pointer's motion on only while one may be wanted.
        let hover_on = config.editor.mouse && config.editor.mouse_hover;
        HOVER_WANTED.store(hover_on, std::sync::atomic::Ordering::Relaxed);
        viewport.hover.configure(
            hover_on,
            std::time::Duration::from_millis(config.editor.mouse_hover_delay as u64),
        );
        viewport
            .hover
            .configure_text(hover_on && config.editor.mouse_hover_text);
        viewport.hover.composing(ime.is_composing());
        viewport.key_menu.configure(config.editor.key_menu_delay);
        // 挑選器只有打字這一層，走的是 `is_prompt()` 那條路，豎線是對的。
        // **Typing a value in the settings panel is typing**: the
        // editor stays in Normal behind the panel, so its mode alone would
        // leave a block over the value being typed.
        let typing_a_setting = settings
            .panel
            .as_ref()
            .is_some_and(|p| p.typing.is_some() || p.cell.as_ref().is_some_and(|c| c.bar))
            || genda.typing();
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
            through_the_door(
                &mut borrowed,
                ime,
                last_mode.map(|(m, _)| m),
                mode,
                editor.prompt_opens_in_english(),
            );
            last_mode = Some(shown);
        }
        // Where the loop is, for the watchdog (#359). Two relaxed stores.
        diag::beat(diag::Stage::Measuring, 0);
        // The 縱 wrap length depends on the terminal height, and the motions
        // that cross 縱 run before the next draw, so settle it up front.
        if let Ok(size) = screen.terminal.size() {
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
            let size = screen.terminal.size()?;
            fit_the_page(ime, editor, config, size.width, size.height);
            // **The whole screen, when asked or when the windows moved** —
            // once for the event, in the frame that shows it.
            if repaint.due(layout_of(editor, config, size), editor.take_redraw()) {
                redraw_everything(&mut screen.terminal, editor, &mut markdown)?;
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
                if let Ok(window) =
                    ratatui::backend::Backend::window_size(screen.terminal.backend_mut())
                {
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
                crate::hover::server_words(
                    &servers.standing(editor, config),
                    &servers.facts(editor),
                    editor.problem_counts(),
                )
            });
            // **The word of the text under the rested pointer**, asked once
            // the rest is long enough (`[editor] mouse_hover_text`).
            ask_the_text(editor, config, Some(size), &mut viewport, &mut servers);
            tell_the_menus(editor, config, ime);
            let began = std::time::Instant::now();
            let completed = match screen.terminal.draw(|frame| {
                draw(
                    frame,
                    editor,
                    config,
                    ime,
                    &mut viewport,
                    Pages {
                        settings: settings.panel.as_ref(),
                        genda: Some(&genda),
                        words: Some(&words),
                    },
                )
            }) {
                Ok(completed) => completed,
                Err(err) => break Err(err),
            };
            last_frame = began.elapsed();
            // **A question that came by itself is now on the screen**: the
            // keys typed before this frame were typed at something else and
            // are let go, so only a key pressed at the question answers it.
            if crate::question::was_drawn() && editor.the_question_was_seen() {
                take_what_arrived(&events, &mut inbox);
                inbox.retain(|event| !matches!(event, Event::Key(_) | Event::Paste(_)));
            }
            painted = std::time::Instant::now();
            // **The page as just drawn, for the keys that come next.** Said
            // only before the draw, it would be the frame before this one:
            // `C-e C-e` would scroll once and `Z jjjj` skip steps.
            if let Some((a, b)) = viewport[editor.live_pane()].drawn_span {
                editor.set_page_span(a, b);
                editor.set_page_top_row(viewport[editor.live_pane()].top);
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
                    editor.set_page_top_row(viewport[editor.live_pane()].top);
                }
                editor.run_owed_jump();
                continue;
            }
            // `go`/`gu` 同病，同一道門（§5.73）。
            if let Some(only_han) = editor.take_owed_seek() {
                if let Some((a, b)) = viewport[editor.live_pane()].drawn_span {
                    editor.set_page_span(a, b);
                    editor.set_page_top_row(viewport[editor.live_pane()].top);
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
                screen.terminal.clear()?;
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
        screen.hold_all_keys(ime.holding_the_keys());
        detect_words(editor, ime, &mut detection);
        // **語言服務器**（#53/#54）: start what this file needs, tell it what
        // changed, and take whatever has come back. Both halves are
        // non-blocking; what is not here yet lands on the next turn round.
        servers.turn(editor, config);
        // **Ghost text**: the model's answer drawn, and a guess asked for
        // after a pause or by hand — never under a code being composed, nor
        // while a page holds the keys. An answer drawn is drawn now, for the
        // same reason as the servers' below.
        let pages_hold = settings.open() || genda.open() || words.open();
        // What arrived while this turn drew is read first, so a key already
        // pressed is seen as waiting.
        take_what_arrived(&events, &mut inbox);
        let queued = !inbox.is_empty();
        if ghosts.turn(editor, config, ime.is_composing() || pages_hold, queued) {
            continue;
        }
        // **yumete 自己的設定檔，也要有人挑毛病。** 同一個鉤子，不開服務器：
        // 查的規矩本來就在手上，畫的地方（槽邊的標記、診斷面板）也是現成的。
        config_watch.follow(editor);
        crate::settings::answer_config_check(editor);
        let server_said_something = take_the_answers(
            editor,
            config,
            &mut servers,
            &mut viewport.hover,
            &mut markdown,
            &mut pages,
            &mut browser_why,
        );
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
                editor
                    .yank_flash_due_in()
                    .filter(|_| config.editor.yank_flash),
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
                // The pause after which ghost text asks the model.
                ghosts.due_in(editor, config),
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
            let size = viewport
                .hover
                .word()
                .and_then(|_| screen.terminal.size().ok());
            hear_for_the_hover(
                editor,
                config,
                size,
                &mut viewport,
                event,
                pages,
                std::time::Instant::now(),
            );
            // A click, a drag or the wheel counts as a key for the pause.
            if let Event::Mouse(mouse) = event {
                ghosts.heard_the_mouse(mouse.kind);
            }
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
                        route_a_shift_tap(
                            ime,
                            editor,
                            &mut settings,
                            &mut genda,
                            &mut borrowed,
                            tapped,
                        );
                        continue;
                    }
                    ShiftResult::Consumed => continue,
                    ShiftResult::Pass => {}
                }
                if !is_actionable(key.kind) {
                    continue;
                }
                ghosts.heard_a_key();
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
                let held = command_line_holds_text(editor);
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
                    if !taken
                        && ime.available()
                        && ime.engaged()
                        && !vims_own
                        && (vims_switch
                            || language_key(config).is_some_and(|k| is_language_key(k, code, mods)))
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
                        let consumed = !taken
                            && composes_here(editor)
                            && ime.available()
                            && ime.engaged()
                            && ime_handle(ime, editor, code, mods);
                        let mut quit = false;
                        if !consumed && !taken {
                            if let Some(k) = map_key(code, mods) {
                                // Shift with an arrow, Home or End is a key of
                                // its own only where the editor selects with it.
                                let k = match mods.contains(KeyModifiers::SHIFT)
                                    && editor.selects_with_shift()
                                {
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
                english_again_when_emptied(ime, editor, held);
                genda.settle(editor, ime);
                words.settle(editor, ime);
                // The key menu's clock hears of every key, not only of the
                // frames drawn: a sequence ended and begun again between two
                // frames is a new sequence (`crate::key_menu`).
                viewport
                    .key_menu
                    .follow(half_pressed(editor), std::time::Instant::now());
                if answered {
                    continue;
                }
                let with = Answering {
                    screen: &mut screen,
                    system_ime: &mut system_ime,
                    last_caret: &mut last_caret,
                    events: &events,
                    servers: &mut servers,
                    pages: &mut pages,
                    job: &mut job,
                    md_page: &mut md_page,
                    browser_why: &mut browser_why,
                    settings: &mut settings,
                    was_themed: &mut was_themed,
                    borrowed: &mut borrowed,
                    viewport: &mut viewport,
                };
                if let Err(err) = answer_requests(editor, config, ime, with) {
                    break Err(err);
                }
            }
            // Text arriving whole, from the system clipboard by way of the
            // terminal. It is inserted as writing, never run as keys.
            // **…unless the settings panel is open**: then it
            // is the panel's, and the document behind it is not touched.
            Ok(Event::Paste(_)) if genda.pasted() || words.pasted() => {}
            Ok(Event::Paste(text)) => {
                ghosts.heard_a_key();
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
                        Some(settings_page::Pointer::Wheel {
                            back: mouse.kind == MouseEventKind::ScrollUp,
                            notches,
                        })
                    }
                    MouseEventKind::Down(MouseButton::Left) => Some(settings_page::Pointer::Click),
                    _ => None,
                };
                if let Some(pointer) = pointer {
                    settings.mouse(editor, pointer, mouse.column, mouse.row);
                    // A click on a value in a choice's list writes it, and the
                    // wheel there tries a theme.
                    reload_and_settle(
                        editor,
                        config,
                        ime,
                        &mut system_ime,
                        &mut settings,
                        &mut was_themed,
                    );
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
                    wheel_scroll(
                        editor,
                        config,
                        screen.terminal.size().ok(),
                        &mut viewport,
                        mouse,
                        notches,
                        ime.is_composing(),
                    );
                }
                MouseEventKind::Down(MouseButton::Left)
                | MouseEventKind::Drag(MouseButton::Left)
                | MouseEventKind::Up(MouseButton::Left) => {
                    left_button(
                        editor,
                        config,
                        screen.terminal.size().ok(),
                        &mut viewport,
                        &mut pointer,
                        mouse,
                    );
                }
                _ => {}
            },
            // The release is not coming: whatever was held when focus left is
            // not a tap any more. Upstream keeps a `reset` for exactly this,
            // and without calling it the *next* genuine tap is eaten.
            //
            // **Focus reports are not asked of the terminal**: asking would
            // hand the system input method back and take it again at every
            // change of window. One that reports them unasked is still read.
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

    drop(screen);
    result
}

/// **The terminal as the editor holds it**: raw mode, the alternate screen,
/// the keyboard protocol's levels, the mouse and bracketed paste — taken by
/// [`Screen::enter`] and given back, in the reverse order, when this is
/// dropped.
///
/// Warning: **Given back on every way out but a panic.** An error that ends the
/// loop early leaves the reader's shell as it was found, like a quit; a panic
/// is the hook's to restore (see `enter`), which has already run by the time
/// anything is dropped.
struct Screen {
    /// Never dropped on the way out: its `Drop` shows the cursor and prints
    /// when it cannot (see `drop`).
    terminal: std::mem::ManuallyDrop<ratatui::Terminal<crate::backend::Dotted<io::Stdout>>>,
    /// Whether the terminal speaks the Kitty keyboard protocol, asked once.
    enhanced: bool,
    /// Whether the extra enhancement level — the one with
    /// `REPORT_ALL_KEYS_AS_ESCAPE_CODES` in it — is on the terminal's stack.
    /// Pushed and popped as the input method takes and gives back the keyboard,
    /// so it has to be counted: popping one that was never pushed takes the
    /// base level away with it.
    all_keys: bool,
}

impl Screen {
    /// Take the terminal: the panic hook first, then raw mode, the alternate
    /// screen, the keyboard protocol's base level, the mouse (when `mouse`)
    /// and bracketed paste.
    fn enter(mouse: bool) -> io::Result<Screen> {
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
        // Raw mode is on from here, so a step that fails gives it back before
        // the failure is said.
        let terminal = match execute!(stdout(), ratatui::crossterm::terminal::EnterAlternateScreen)
            .and_then(|()| ratatui::Terminal::new(crate::backend::Dotted::new(stdout())))
        {
            Ok(terminal) => terminal,
            Err(err) => {
                let _ = ratatui::try_restore();
                return Err(err);
            }
        };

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
        // **And it is the only flag that reports a bare Shift** (the protocol
        // sends events for pressing the modifier keys under that flag and under
        // no other), so leaving it out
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
        hold_the_mouse(mouse);
        // Bracketed paste, so text arriving from the system clipboard is *text*.
        // Without it a paste is a stream of keystrokes: in Normal mode every
        // character of the pasted paragraph runs as a command, which is not a
        // paste going wrong so much as an editor running a macro nobody wrote.
        let _ = execute!(stdout(), EnableBracketedPaste);
        Ok(Screen {
            terminal: std::mem::ManuallyDrop::new(terminal),
            enhanced,
            all_keys: false,
        })
    }

    /// Push or pop the level that reports every key, so that it is on the
    /// stack exactly while `want` — on a terminal that has the protocol.
    fn hold_all_keys(&mut self, want: bool) {
        if self.enhanced && want != self.all_keys {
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
            self.all_keys = want;
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        // **A panic unwinding through here leaves the screen to the hook**,
        // and the terminal is dropped as any value is.
        if std::thread::panicking() {
            // SAFETY: `self.terminal` is not touched again; this is the only
            // place it is dropped.
            unsafe { std::mem::ManuallyDrop::drop(&mut self.terminal) };
            return;
        }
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
        if self.enhanced {
            if self.all_keys {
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
        let _ = self.terminal.show_cursor();
        let _ = ratatui::try_restore();
    }
}

/// **自動認詞** (#448): the book's own names, found without being asked.
/// The counting runs on a thread and the answer arrives here; nothing waits
/// for it, and until it lands the page is segmented by the language model
/// alone. **This file only** (#452) — the wider reads are the three
/// `:word-discover-*` spellings, asked for by hand.
struct Detection {
    /// The words, and how many 漢字 were read to find them — the cap is a
    /// share of the second, not a constant (`discover::cap`).
    found_tx: std::sync::mpsc::Sender<(Vec<yumete_core::discover::Found>, usize)>,
    found_rx: std::sync::mpsc::Receiver<(Vec<yumete_core::discover::Found>, usize)>,
    /// Whether a scan is running.
    detecting: bool,
    /// The file the last scan read, and when it started.
    detected: Option<(String, std::time::Instant)>,
}

impl Detection {
    fn new() -> Detection {
        let (found_tx, found_rx) = std::sync::mpsc::channel();
        Detection {
            found_tx,
            found_rx,
            detecting: false,
            detected: None,
        }
    }
}

/// **自動認詞, off the front of the loop** (#448). Opening a file
/// asks for a scan; whether one actually runs is decided here,
/// because only this side knows one is already running and how
/// long ago the last one finished.
///
/// Warning: **Nothing is said and nothing is opened.** The whole point
/// is that the writer's own words work without being asked for,
/// and a scan nobody asked for must not take the screen, the
/// status line or a tab. `:word-discover` is the one that talks.
fn detect_words(editor: &mut Editor, ime: &ImeSession, detection: &mut Detection) {
    let Detection {
        found_tx,
        found_rx,
        detecting,
        detected,
    } = detection;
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
        let due = match &*detected {
            // Another file is always due: its words are not the ones in
            // hand, and 自動認詞 reads the file being written.
            Some((was, _)) if *was != name => true,
            Some((_, when)) => when.elapsed() >= DETECT_AGAIN,
            None => true,
        };
        if !*detecting && due {
            *detecting = true;
            *detected = Some((name, std::time::Instant::now()));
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
                let joins = |w: &str| yumete_cjk::Segmenter::segment(&seg, w).len() == 1;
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
                    let (near, _, near_han) = yumete_core::editor::detect_words_in(folder, &joins);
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
        *detecting = false;
        install_detected(editor, &found);
    }
}

/// **What the servers and the previews have to say this turn**, after
/// `follow` has started what this file needs: the questions put, the answers
/// taken, the previews moved along. Whether anything arrived that the frame
/// should show, since this turn's frame is already drawn.
fn take_the_answers(
    editor: &mut Editor,
    config: &Config,
    servers: &mut crate::server::Servers,
    hover: &mut crate::hover::Hover,
    markdown: &mut crate::md_window::MdPreviews,
    pages: &mut crate::page_window::PagePreview,
    browser_why: &mut Option<String>,
) -> bool {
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
        hover.text_answered(told.map(|told| told.coloured(editor.code_language())));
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
    match pages.follow(editor, servers, config) {
        crate::page_window::Outcome::Nothing => {}
        crate::page_window::Outcome::Redraw => server_said_something = true,
        crate::page_window::Outcome::Browser { preview, path, why } => {
            let locked = editor.preview_is_locked(preview);
            editor.close_preview(preview);
            editor.show_in_the_browser(path, yumete_core::buffer::PreviewKind::Typst, locked);
            *browser_why = Some(why);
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
    server_said_something
}

/// The loop's own state that answering the editor's requests reaches: the
/// terminal, the system's input method, the previews and the panels.
struct Answering<'a> {
    screen: &'a mut Screen,
    system_ime: &'a mut crate::system_ime::SystemIme,
    last_caret: &'a mut Option<(theme::Rgb, theme::Rgb)>,
    events: &'a std::sync::mpsc::Receiver<Arrival>,
    servers: &'a mut crate::server::Servers,
    pages: &'a mut crate::page_window::PagePreview,
    job: &'a mut Option<Job>,
    md_page: &'a mut Option<MdPage>,
    browser_why: &'a mut Option<String>,
    settings: &'a mut crate::settings_page::Seat,
    was_themed: &'a mut Option<Option<yumete_config::ThemeConfig>>,
    borrowed: &'a mut Borrow,
    viewport: &'a mut Seats,
}

/// **What the key asked the front end for**: the requests the editor leaves
/// in its mailbox for what only this side can do — the clipboard, a shell,
/// a preview, the input method's scheme, a theme — answered after each key.
/// An error is the terminal failing to draw, and ends the loop.
fn answer_requests(
    editor: &mut Editor,
    config: &mut Config,
    ime: &mut ImeSession,
    with: Answering,
) -> io::Result<()> {
    let Answering {
        screen,
        system_ime,
        last_caret,
        events,
        servers,
        pages,
        job,
        md_page,
        browser_why,
        settings,
        was_themed,
        borrowed,
        viewport,
    } = with;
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
        let _ = write!(
            io::stdout(),
            "\x1b]52;c;{}\x07",
            graphics::base64(text.as_bytes())
        );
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
        match suspend_to_the_shell(&mut screen.terminal, screen.enhanced, screen.all_keys) {
            Ok(true) => *last_caret = None,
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
                match hand_over(
                    &mut screen.terminal,
                    &want.line,
                    events,
                    &editor.working_dir(),
                    screen.enhanced,
                    screen.all_keys,
                    system_ime,
                ) {
                    Ok(status) => editor.set_status(
                        failed_run(&want.line, &status)
                            .unwrap_or_else(|| say!("shell.finished", want.line)),
                    ),
                    Err(err) => editor.set_status(say!("shell.cannot-run", err)),
                }
                editor.check_the_disk_now();
                *last_caret = None;
            }
            // A program that draws the whole screen: back to the
            // editor the moment it ends, the files it chose
            // opened and the disk looked at again.
            How::Program { dir, chooser } => {
                system_ime.release();
                match hand_over_program(
                    &mut screen.terminal,
                    &want.line,
                    &dir,
                    screen.enhanced,
                    screen.all_keys,
                ) {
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
                *last_caret = None;
            }
            // Showing you the run: the complaints belong with the
            // answer, since between them they are what happened.
            How::Capture => match run_capturing(&want.line, None, &editor.working_dir()) {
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
            How::Pipe(input, put) => {
                match run_capturing(&want.line, Some(&input), &editor.working_dir()) {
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
                }
            }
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
        let said = run_for_language(editor, config, &want, servers);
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
            Preview::Window {
                path,
                syntax,
                fallback,
                locked,
            } => {
                // A Markdown file's own preview: drawn here, so
                // only the terminal can refuse it.
                let markdown = syntax == yumete_core::syntax::Syntax::Markdown;
                let why = match markdown {
                    true => crate::md_window::why_not(),
                    false => crate::page_window::why_not(syntax, servers, config, editor),
                };
                let main = crate::page_window::absolute(&path);
                let kind = yumete_core::buffer::PreviewKind::for_syntax(syntax);
                match why {
                    None => {
                        if editor
                            .open_page_window_of(main.clone(), kind, locked)
                            .is_some()
                            && !markdown
                        {
                            if let Some(id) = editor.preview_of(&main) {
                                pages.opened(id, fallback);
                            }
                        }
                    }
                    Some(why) if fallback => {
                        editor.show_in_the_browser(main, kind, locked);
                        *browser_why = Some(why);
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
    follow_in_the_browser(editor, config, job, md_page, browser_why);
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
    reload_and_settle(editor, config, ime, system_ime, settings, was_themed);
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
            screen
                .terminal
                .draw(|frame| draw(frame, editor, config, ime, viewport, Pages::default()))?;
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
                    *was_themed = Some(crate::theme::snapshot());
                }
                // 不報話：預覽不是一件做完的事。
                let _ = set_theme(config, Some(name), None);
            }
            Trial::Undo => {
                if let Some(was) = was_themed.take() {
                    crate::theme::put_back(was);
                }
            }
            Trial::Keep => *was_themed = None,
        }
    }
    answer_theme_requests(editor, config, true);
    if let Some(word) = editor.take_annotation_request() {
        editor.set_status(annotate(ime, word.as_deref()));
    }
    Ok(())
}

/// **The theme and the fill a command asked for**, or a resumed session's
/// replay. `speak` says the answer on the status line; a replayed request
/// never does, and neither does anything answered before the first frame.
fn answer_theme_requests(editor: &mut Editor, config: &mut Config, speak: bool) {
    let quiet = editor.take_theme_replayed() || !speak;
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
        let (fresh, said) =
            Config::load_reporting_from_with(&editor.root(), &settings.session_toml());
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
        editor.knows_the_key_sources(crate::key_sources::of(fresh.ime.others));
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
            false => editor.set_status(say!("config.reload-said", said.join(&say!("label.comma")))),
            true if editor.status().is_empty() => editor.set_status(say!("config.reloaded")),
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
