use super::*;

/// The panel for a footnote or a `%%註釋%%` — what the cursor is standing on.
///
/// Not a **full-width four-row strip** along the bottom of the page (#294),
/// which is the wrong price twice over: a note is one short paragraph, so
/// most of those four rows by the whole width would be blank, and the four
/// rows would come off the manuscript whether the note needed them or not.
/// The panel is the size of what it holds and stands over the page rather
/// than pushing it.
pub(crate) fn draw_note(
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
        return panel::draw(
            frame,
            config,
            area,
            bottom,
            caret,
            vertical,
            &panel::Panel {
                stand: panel::Stand::Corner,
                accent: None,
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
            },
        );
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
            false => (
                shown.label(),
                shown
                    .code
                    .iter()
                    .filter(|c| c.line < shown.label_rows)
                    .cloned()
                    .collect(),
            ),
        };
        if !text.is_empty() {
            return panel::draw(
                frame,
                config,
                area,
                bottom,
                caret,
                vertical,
                &panel::Panel {
                    // **貼着光標畫，和補全那一扇一樣。** 它的目的在於及時的提示，故而在
                    // 光標旁邊，不進側欄——它答的是「這個括號裏該填什麼」，與補全同
                    // 一類；`tag: None` 就是「這一扇不進側欄」。
                    stand: panel::Stand::UnderCaret,
                    // **正在填第幾個參數，那一段加重。** 服務器說得出來；
                    // 它說不出來（或者說的是這一頭對不上的形狀）就是 `None`——寧可不加重。
                    accent: shown.accent,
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
                },
            );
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
        return panel::draw(
            frame,
            config,
            area,
            bottom,
            caret,
            vertical,
            &panel::Panel {
                stand: panel::Stand::Corner,
                accent: None,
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
            },
        );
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
            return panel::draw(
                frame,
                config,
                area,
                bottom,
                caret,
                vertical,
                &panel::Panel {
                    stand: match vertical {
                        true => panel::Stand::Corner,
                        false => panel::Stand::Band,
                    },
                    accent: None,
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
                },
            );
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
                    (
                        name.clone(),
                        value.replace('\n', &yumete_cjk::LINE_FEED_PICTURE.to_string()),
                    )
                })
                .collect();
            return panel::draw(
                frame,
                config,
                area,
                bottom,
                caret,
                vertical,
                &panel::Panel {
                    stand: panel::Stand::Corner,
                    accent: None,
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
                },
            );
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
        return panel::draw(
            frame,
            config,
            area,
            bottom,
            caret,
            vertical,
            &panel::Panel {
                stand: panel::Stand::Corner,
                accent: None,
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
            },
        );
    }
    // **公式：光標在 `$…$` 裏，浮出排好的公式。** 只在畫得出圖片的
    // 終端裏（Ghostty、kitty），別處什麼都不畫，下面的浮窗照舊。It is about what
    // the cursor stands on, as the note and the 百科 entry below are, and a
    // formula is never a wiki name or a footnote, so the order among those
    // settles nothing; it gives way to everything above, which was asked for.
    if let Some(drawn) = crate::maths::float(
        frame, editor, config, area, bottom, caret, vertical, composing,
    ) {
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
                say!(
                    "wiki.folder",
                    include.named.trim_end_matches('/'),
                    files.len(),
                    entries
                )
            }
        };
        return panel::draw(
            frame,
            config,
            area,
            bottom,
            caret,
            vertical,
            &panel::Panel {
                stand: panel::Stand::Corner,
                accent: None,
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
            },
        );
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
        return panel::draw(
            frame,
            config,
            area,
            bottom,
            caret,
            vertical,
            &panel::Panel {
                stand: panel::Stand::Corner,
                accent: None,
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
            },
        );
    }
    if !editor.detail_visible() || editor.detail_shows_a_row() {
        return None;
    }
    let detail = editor.detail()?;
    let body = detail
        .rows
        .first()
        .and_then(|(_, v)| v.clone())
        .unwrap_or_default();
    if body.is_empty() {
        return None;
    }
    panel::draw(
        frame,
        config,
        area,
        bottom,
        caret,
        vertical,
        &panel::Panel {
            stand: panel::Stand::Corner,
            accent: None,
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
        },
    )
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
            .map(|span| span.start.max(from) - from + shift..span.end.min(to) - from + shift)
            .collect();
        out.push(panel::Tint {
            text: format!("{lead}{piece}"),
            wash,
            marks,
        });
        at = to;
    }
    out
}
