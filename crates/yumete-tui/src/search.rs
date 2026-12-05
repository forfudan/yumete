use super::*;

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
pub(crate) fn fit_around(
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
    let fold = |c: usize| {
        char_at
            .partition_point(|&x| x <= c)
            .saturating_sub(1)
            .min(gs.len())
    };
    let start = fold(mark.start);
    let end = fold(mark.end).max(start);
    let width = |cs: &[&str]| {
        cs.iter()
            .copied()
            .map(yumete_cjk::grapheme_width)
            .sum::<usize>()
    };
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
pub(crate) fn draw_search(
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
        (false, _, true) if find.nth_hit().is_some() && !find.cut => (
            say!("search.nth-hit", find.nth_hit().unwrap_or(1), find.total),
            quiet,
        ),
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
    let room = (area.width as usize)
        .saturating_sub(yumete_cjk::str_width(&tally) + 4)
        .max(2);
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
                Style::default()
                    .bg(ink.gold())
                    .fg(fg)
                    .add_modifier(style.add_modifier)
            }
            false => style,
        };
        put_text(
            buf,
            shell.on_the_rule(to.saturating_sub(w + shell.step)),
            area.y,
            to,
            &tally,
            style,
        );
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
    let mut draw_box =
        |buf: &mut ratatui::buffer::Buffer, which: Field, tag: &str, what: &str, y: u16| {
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
                    put_text(
                        buf,
                        box_at,
                        y,
                        to,
                        &asks,
                        Style {
                            fg: Some(hint),
                            ..style
                        },
                    );
                }
            }
            if here {
                let box_is = Rect::new(box_at, y, to.saturating_sub(box_at), 1);
                lit = Some(box_is);
                caret = box_in(buf, box_is, &shown, caret_in, typing, ink);
            }
        };
    draw_box(
        buf,
        Field::Query,
        &say!("search.label.query"),
        &find.query,
        y,
    );
    // **The replace row is only there when it is meant to be** — `:search` is
    // for looking, `:replace` for changing, and `r`/`R` are live only here.
    if find.replacing {
        y += 1;
        draw_box(
            buf,
            Field::Replace,
            &say!("search.label.replace"),
            &find.replace,
            y,
        );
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
    let switch = |buf: &mut ratatui::buffer::Buffer,
                  y: u16,
                  box_text: &str,
                  label: &str,
                  nth: usize,
                  style: Style| {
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
    switch(
        buf,
        y,
        &format!("[{chinese}]"),
        &say!("search.chinese"),
        2,
        text,
    );
    // **匹配模式：字面/正則/模糊，三選一。** 不是兩個獨立的勾：那樣「兩個都關」
    // 纔是默認——那一檔沒有名字，只能從兩個空方框去推。
    let y = y + 1;
    let how = match (find.regex, find.fuzzy) {
        (true, _) => say!("search.matching.regex"),
        (false, true) => say!("search.matching.fuzzy"),
        (false, false) => say!("search.matching.plain"),
    };
    switch(
        buf,
        y,
        &format!("[{how}]"),
        &say!("search.matching"),
        3,
        text,
    );
    // **西文整詞不併進匹配模式**：它和正則疊得起來（`\b式子\b`），只和模糊互斥。
    // Warning: **模糊底下畫灰，位子留着**——不畫的話底下每一行都往上跳一格，而「跳」
    // 是這個面板最不該有的東西：讀者的眼睛正落在某一行上。
    let y = y + 1;
    let whole_cell = match find.fuzzy {
        true => quiet,
        false => text,
    };
    switch(
        buf,
        y,
        tick(find.whole),
        &say!("search.whole"),
        4,
        whole_cell,
    );
    // **替換是一行三態**，一行裏輪轉：關 → 字面替換 → 智能大小寫。不分兩行，
    // 第二行只在勾上之後纔畫得出來的那種。
    let y = y + 1;
    let swap = match (find.replacing, find.preserve_case) {
        (false, _) => say!("search.replace.off"),
        (true, false) => say!("search.replace.literal"),
        (true, true) => say!("search.replace.smart"),
    };
    switch(
        buf,
        y,
        &format!("[{swap}]"),
        &say!("search.replacing"),
        5,
        text,
    );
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
        draw_box(
            buf,
            Field::Include,
            &say!("search.label.include"),
            &find.include,
            y,
        );
        y += 1;
        draw_box(
            buf,
            Field::Exclude,
            &say!("search.label.exclude"),
            &find.exclude,
            y,
        );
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
        switch(
            buf,
            y,
            &format!("[{skipped}]"),
            &say!("search.hidden"),
            7,
            text,
        );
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
        let after = editor
            .replace_preview()
            .filter(|_| find.field == Field::Results);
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
                yumete_core::search_panel::Row::File {
                    path, hits, folded, ..
                } => {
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
                    (format!("{:>numbered$}  ", hit.line + 1), text)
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
        chars[a.min(chars.len())..b.min(chars.len())]
            .iter()
            .collect()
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
                    rows.last_mut()
                        .expect("一行總是有的")
                        .push((run.clone(), which));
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
