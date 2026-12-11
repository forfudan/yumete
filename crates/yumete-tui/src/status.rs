use super::*;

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

/// Draw the status line of the window with the keys: where am I, and
/// nothing else.
///
/// `command_row` says whether the row below the windows exists. When it does
/// not — a window too short for two, or `[editor] command_line = false` — this
/// line has to take in the things that row would have carried: a `:` or `/`
/// being typed, a message about what just happened, the sidebar's keys, the
/// keys typed so far and the session's standing marks.
pub(crate) fn draw_status(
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
            .find(|t| {
                yumete_cjk::str_width(t) + 2 < (status_area.width as usize).saturating_sub(used)
            })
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
        let line = format!("{prefix}{}", with_the_preedit(editor, ime, text, skip));
        let drawn = prompt_guess(editor, ime);
        let tag = value_line_tag(editor, ime, status_area.width);
        let line = match editor.mode() == Mode::Value {
            true => cut_to_width(
                &line,
                (status_area.width as usize).saturating_sub(tag_room(&tag)),
            ),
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
        crate::hover::offer(Rect::new(status_area.x + 1 + modes, y, 1, 1), true, |_| {
            crate::hover::servers()
        });
        let at = |(from, to): (usize, usize)| {
            Rect::new(
                status_area.x + 2 + from as u16,
                y,
                to.saturating_sub(from) as u16,
                1,
            )
        };
        if let Some(span) = spans.ime {
            crate::hover::offer(at(span), true, |_| {
                let (series, author) = ime.scheme_credits();
                crate::hover::scheme_words(ime.scheme_name(), &series, &author, spans.scheme_shown)
            });
        }
        if let Some(span) = spans.name {
            crate::hover::offer(at(span), true, |_| {
                Some(crate::hover::file_words(&editor.file_facts()))
            });
        }
        if let Some(span) = spans.message {
            crate::hover::offer(at(span), true, |_| {
                crate::hover::cut_words(&drawable(editor.status()), &drawable(&spans.said))
            });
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
                ServerCell::of(
                    editor.server_busy_since(),
                    editor.problem_counts(),
                    editor.server_is_missing(),
                ),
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
            Span::styled(
                drawable(&format!("{}{tail}", " ".repeat(gap))).into_owned(),
                bar,
            ),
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
            .join(if yumete_cjk::speaks_english() {
                ", "
            } else {
                "、"
            }),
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
pub(crate) enum ServerCell {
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
    pub(crate) fn of(
        busy: Option<std::time::Instant>,
        counts: [usize; 3],
        missing: bool,
    ) -> ServerCell {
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
pub(crate) fn server_cell(
    cell: ServerCell,
    ink: crate::theme::Palette,
    bar: Style,
) -> Span<'static> {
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
        back!(
            search, preview, count, gap, ime, scheme, right, zi, locks, which, name, recording,
            selections, dirty, position
        );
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
    let draft = if buffer.recovered_draft().is_some() {
        " [draft]"
    } else {
        ""
    };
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
    // …and a zoomed window which window it is, since the others are not
    // on the screen to count.
    let which = format!("{which}{}", zoom_tag(editor));
    // **The session's standing marks belong to the command row**; with no
    // command row they come here, since a mark nobody can see is not one.
    let (recording, preview) = match command_row {
        true => (String::new(), String::new()),
        false => (
            editor
                .recording_register()
                .map(|r| format!(" @{r}"))
                .unwrap_or_default(),
            format!(
                "{}{}",
                match editor.preview_at().is_some() {
                    true => " [preview]".to_string(),
                    false => String::new(),
                },
                match editor.ghost_text_on() {
                    true => format!(" {}", say!("ui.ghost-text-tag")),
                    false => String::new(),
                }
            ),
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
        .or_else(|| {
            editor
                .diff_counter()
                .map(|(n, of)| say!("diff.counter", n, of))
        })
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
            let floor =
                yumete_cjk::str_width(&mode_field) + yumete_cjk::str_width(&ime_bare) + 3 + 2;
            fit_said(
                editor.status(),
                (status_area.width as usize).saturating_sub(floor),
            )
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
            if k.selections {
                selections.as_str()
            } else {
                ""
            },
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
        let line = format!("{left}{lead}{message}{gap}{readout}")
            .trim_end()
            .to_string();
        let drawn = yumete_cjk::str_width(&line);
        let spans = StatusSpans {
            ime: (ime_to > ime_from).then_some((ime_from, ime_to.min(drawn))),
            scheme_shown: k.scheme && ime_tag != ime_bare,
            name: (name_to > name_from).then_some((name_from, name_to.min(drawn))),
            message: (!message.is_empty()).then(|| {
                (
                    message_from,
                    (message_from + yumete_cjk::str_width(&message)).min(drawn),
                )
            }),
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
    let afters: Vec<Kept> = taken
        .iter()
        .skip(1)
        .cloned()
        .chain(std::iter::once(k.clone()))
        .collect();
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
pub(crate) fn fit_said(text: &str, room: usize) -> String {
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
        let Some((at, path, floor)) = widest else {
            break;
        };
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

/// **[`fit_said`], told the paths the text holds.** A path with spaces in it
/// is not found by reading the text, so one the caller knows is shortened
/// first, in the middle and down to its last name at the least, as a path
/// found is; what is left is fitted as any message.
pub(crate) fn fit_said_naming(text: &str, room: usize, paths: &[String]) -> String {
    let mut said = text.to_string();
    for path in paths {
        let over = yumete_cjk::str_width(&said).saturating_sub(room);
        let (wide, floor) = (yumete_cjk::str_width(path), path_floor(path));
        let Some(at) = said
            .find(path.as_str())
            .filter(|_| over > 0 && wide > floor)
        else {
            continue;
        };
        let short = shorten_path(path, wide.saturating_sub(over).max(floor));
        said = format!("{}{short}{}", &said[..at], &said[at + path.len()..]);
    }
    fit_said(&said, room)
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
        let close: &[char] = &[
            '\'', '"', '`', ')', '」', '』', '’', '”', ',', '.', ':', ';', '，', '。', '：', '；',
        ];
        let bare = word.trim_start_matches(open);
        let lead = word.len() - bare.len();
        let bare = bare.trim_end_matches(close);
        let rooted = bare.starts_with('/')
            || bare.starts_with("~/")
            || bare.starts_with("./")
            || bare.starts_with("../");
        if bare.contains('/') && (rooted || bare.matches('/').count() >= 2) {
            found.push((start + lead, bare));
        }
    }
    found
}

/// How far [`shorten_path`] may take a path: `…/` and its last name.
fn path_floor(path: &str) -> usize {
    let last = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path);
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
pub(crate) fn shorten_name(name: &str, room: usize) -> String {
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
    for g in yumete_cjk::graphemes(stem)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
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
/// **What a zoomed window's status line says of the zoom**: the word and
/// which window of how many, a space before it; empty unzoomed. Plain
/// text, in the line's own ink.
fn zoom_tag(editor: &Editor) -> String {
    match editor.zoom_place() {
        Some((n, of)) => format!(" {}", say!("ui.zoom-of", n, of)),
        None => String::new(),
    }
}

pub(crate) fn draw_other_status(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    id: yumete_core::window::WindowId,
    area: Rect,
) {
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
    // The zoomed window, the keys in a sidebar: the last thing on its
    // line, cut by the line's end when there is no room.
    let zoom = match editor.windows().zoomed() == Some(id) {
        true => zoom_tag(editor),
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
    let after = |lead: usize, name: &str, lock: &str| {
        lead + yumete_cjk::str_width(name)
            + yumete_cjk::str_width(dirty)
            + yumete_cjk::str_width(lock)
            + fixed
    };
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
            let text = format!("{shown}{dirty}{lock}{zoom}");
            put_text(
                buf,
                area.x + lead_now as u16,
                area.y,
                area.x + area.width,
                &drawable(&text),
                quiet,
            );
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
            put_text(
                buf,
                x,
                area.y,
                end,
                &drawable(&text),
                ink.page().fg(ink.quiet()),
            );
            x += yumete_cjk::str_width(&text) as u16;
            // `[+]` in gold, as on the tab line: unsaved work is the one
            // thing about another window worth catching the eye.
            put_text(buf, x, area.y, end, dirty, ink.page().fg(ink.gold()));
            x += yumete_cjk::str_width(dirty) as u16;
            let zoom = drawable(&zoom);
            put_text(buf, x, area.y, end, &zoom, ink.page().fg(ink.quiet()));
            x += yumete_cjk::str_width(&zoom) as u16;
            put_text(buf, x, area.y, end, " ", ink.page());
        }
    }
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
pub(crate) fn position_of(editor: &Editor) -> String {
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
pub(crate) fn position_short(editor: &Editor) -> String {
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
        let column = editor
            .cell_position()
            .map(|(_, cell)| cell + 1)
            .unwrap_or(1);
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
            false => say!(
                "ui.position-vertical-short",
                at.line + 1,
                at.slot_in_line + 1
            ),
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
pub(crate) fn char_info(editor: &Editor, config: &Config) -> Vec<String> {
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
    if let Some(c) = editor
        .alarm_at_cursor()
        .filter(|_| config.editor.unicode_alarm)
    {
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
    vec![g
        .chars()
        .map(yumete_cjk::blocks::codepoint)
        .collect::<Vec<_>>()
        .join(" ")]
}
