//! Soft wrap, and the shape of the page it wraps into (#77).

use super::*;

/// The width a zen page is written to when the writer has set none: forty
/// 漢字, a line a reader takes in without turning the head.
pub const ZEN_MEASURE: usize = 80;

impl Editor {
    // ---- Soft wrap (Feature #77) ------------------------------------------

    /// **這一行的前綴寬度索引**，長得值得建一份的話。見
    /// [`crate::wrap::Widths`]，以及它掛在哪裏：`crate::wrap::Measure::widths`。
    ///
    /// 兩種情形回 `None`，都是「建它比不建貴」：
    ///
    /// - **這一行不到一塊長**——索引裏連一個內部切點都没有，走的就是不建索引那一條
    ///   路，一個格子也不差；尋常的一段也就不佔備忘那 512 格。
    /// - **這一問跨不到一塊**（`span`）——逐字素走至多 86 µs，而建一份要把那一行
    ///   整個走一遍。1242 萬字那一行上建一次 190 ms，而光標一直在行首附近的人一
    ///   條切點都用不上：量過，`gh` 之後不往右走，少了這一道就白付
    ///   192 ms。
    ///
    /// `rope` 收的是調用方手上那一份，與 `crate::wrap::Measure::version` 同一條
    /// 約定：它必須是這個 buffer 的。
    pub fn line_widths(
        &self,
        rope: &ropey::Rope,
        line: usize,
        span: usize,
    ) -> Option<std::rc::Rc<crate::wrap::Widths>> {
        if span <= crate::wrap::BLOCK
            || line >= rope.len_lines()
            || rope.line(line).len_chars() <= crate::wrap::BLOCK
        {
            return None;
        }
        let stamp = super::memo::stamp((
            self.current_buffer().revision(),
            yumete_cjk::ambiguous_is_wide(),
        ));
        Some(
            self.width_memo
                .or_work_out(self.current_buffer().id(), line, stamp, || {
                    std::rc::Rc::new(crate::wrap::Widths::of(rope, line))
                }),
        )
    }

    /// Whether long paragraphs wrap onto further screen rows.
    pub fn soft_wrap(&self) -> bool {
        self.soft_wrap
    }

    /// Set whether long paragraphs wrap, returning the new state.
    ///
    /// With it off a paragraph wider than the terminal runs off the right edge
    /// and the rest cannot be reached with the eye — which is why it is on by
    /// default in an editor for prose.
    pub fn set_soft_wrap(&mut self, on: bool) -> bool {
        self.soft_wrap = on;
        self.soft_wrap
    }

    /// Tell the editor how much room the renderer has, so `j` and `k` walk the
    /// same rows the reader sees. The renderer calls this once per frame.
    ///
    /// A measure the writer has set wins, but only downwards: `:view-wrap-width 50` on a
    /// 40-column terminal still has to wrap at 40, because rows that do not fit
    /// cannot be read.
    /// Warning: **那道下限不許大過真有的地方**。
    /// `.max(MIN_WRAP_WIDTH)` 要是排在 `.min(available)` 後面，正文欄不到八格的
    /// 時候，折行按八格折而畫只畫得下五格——**中間那幾個字一格都没畫，也走不到**
    /// （軟折行開着，没有橫向滾動）。
    ///
    /// `MIN_WRAP_WIDTH` 那句註釋說的是「與其一行一個字，不如承認終端太窄」——
    /// 承認得對，可代價不該是把字吃掉。真有幾格就按幾格折：窄到那個地步本來就
    /// 不好看，但一個字都不會不見。
    pub fn set_wrap_width(&mut self, available: usize) {
        self.wrap_width = Some(self.wrap_for(available));
    }

    /// The width text folds to in `available` cells: the measure when one is
    /// set and fits, never under the floor.
    pub fn wrap_for(&self, available: usize) -> usize {
        let width = self.measure().map_or(available, |m| m.min(available));
        let floor = crate::wrap::MIN_WRAP_WIDTH.min(available.max(1));
        width.max(floor)
    }

    /// The gap between 縱, if the writer has set one for this session.
    ///
    /// Its own setting and nothing else's; the factory gap is 0.
    pub fn zong_gap(&self) -> Option<usize> {
        self.zong_gap
    }

    /// Which 縱 — and which rows, across — keep the margin lane
    /// (`:view-margin`, see [`yumete_cjk::Margin`]).
    ///
    /// **A view, not a change of settings.** `never` *suppresses* readings,
    /// hung 句讀, 着重號, 平仄 and ticks; it does not turn them off, because
    /// those are choices about the book and this is a choice about the window.
    /// So going back needs nothing remembered: what was configured was never
    /// touched, and simply applies again.
    ///
    /// It does the same job in every layout — down the page and across alike
    /// — and nothing about spacing: the gap between 縱 is its own setting.
    pub fn set_margin(&mut self, margin: yumete_cjk::Margin) {
        self.margin = margin;
        self.status = self.margin_report();
    }

    /// What the reader is told about the margin: which of the four, in words.
    pub(super) fn margin_report(&self) -> String {
        match self.margin {
            yumete_cjk::Margin::Never => say!("layout.margin-never"),
            yumete_cjk::Margin::Dense => say!("layout.margin-dense"),
            yumete_cjk::Margin::Loose => say!("layout.margin-loose"),
            yumete_cjk::Margin::Always => say!("layout.margin-always"),
        }
    }

    /// Which margin is in force.
    pub fn margin(&self) -> yumete_cjk::Margin {
        self.margin
    }

    /// One 句 to a 縱 (`:view-sentence`, Feature #237).
    ///
    /// **A view, and the point is that it is one.** Reading a draft back one
    /// sentence at a time with `:%s/。/。\n/g` is a substitution that edits the
    /// manuscript in order to read it, and has to be undone before anybody can
    /// write again. This is that, without touching the file: the page breaks a 縱 at the end of every
    /// 句 as well as at the measure, so a long sentence still wraps rather than
    /// running off the foot of the page.
    ///
    /// The boundaries are `motion::sentence_starts`', which is what `(` and `)`
    /// jump between — one answer, so the cursor cannot walk to a place the page
    /// does not break at.
    pub fn set_sentences(&mut self, on: bool) {
        self.sentences = on;
        self.status = match on {
            true => say!("sentence.on"),
            false => say!("sentence.off"),
        };
    }

    /// Whether every 句 opens a 縱 of its own.
    pub fn sentences(&self) -> bool {
        self.sentences
    }

    /// The measure the page is written to, if any: the writer's, else, in
    /// zen, [`ZEN_MEASURE`].
    pub fn measure(&self) -> Option<usize> {
        self.measure.or(self.zen.then_some(ZEN_MEASURE))
    }

    /// Set the measure — `None` for "as wide as the window".
    ///
    /// Bounded below by the width a row can wrap at, since a measure narrower
    /// than that would fold a single wide character onto its own row forever.
    ///
    /// A number past either bound is set to the bound, **and the status says
    /// so**: 「400 列」 alone after `:view-wrap-width 99999` reads as if the
    /// number had been taken.
    pub fn set_measure(&mut self, measure: Option<usize>) {
        let (low, high) = (crate::wrap::MIN_WRAP_WIDTH, 400);
        self.measure = measure.map(|m| m.clamp(low, high));
        self.status = match (self.measure, measure) {
            (Some(m), Some(asked)) if m != asked => say!("layout.measure-clamped", m, low, high),
            (Some(m), _) => say!("layout.measure-columns", m),
            (None, _) => say!("layout.measure-window"),
        };
    }

    /// **一列寫幾個字** —— `:view-wrap-height`。`None` ＝ 窗口有多高就寫多長。
    pub fn zong_measure(&self) -> Option<usize> {
        self.zong_measure
    }

    /// 定它。`None` ＝ 跟着窗口。
    ///
    /// Warning: **下界和橫排同一個數，而且是一條安全線不是口味**（`MIN_WRAP_WIDTH`，
    /// 8）：比它窄的時候一個全角字會被擠到自己那一行上，没完没了。上界 64 是設置
    /// 面板與手冊本來就寫着的那個數。
    ///
    /// Past a bound it is set to the bound and says so, as [`Self::set_measure`] does.
    pub fn set_zong_measure(&mut self, measure: Option<usize>) {
        let (low, high) = (crate::wrap::MIN_WRAP_WIDTH, 64);
        self.zong_measure = measure.map(|m| m.clamp(low, high));
        self.status = match (self.zong_measure, measure) {
            (Some(m), Some(asked)) if m != asked => {
                say!("layout.zong-measure-clamped", m, low, high)
            }
            (Some(m), _) => say!("layout.zong-measure", m),
            (None, _) => say!("layout.zong-measure-window"),
        };
    }

    /// The width horizontal motion should wrap at, or `None` when the buffer is
    /// drawn as unwrapped logical lines.
    pub fn wrap_width(&self) -> Option<usize> {
        // **Pages side by side always wrap** — bands wrap inside each column
        // anyway: a line run past a page's edge would run into the next page,
        // and the text is meant to flow down them.
        let paged = self.pages_on_screen > 1 || self.diff_in_view();
        if (self.soft_wrap || paged) && self.layout() == Layout::Horizontal {
            // A window being peeked at folds to its own width.
            self.viewing_wrap.get().or(self.wrap_width)
        } else {
            None
        }
    }

    /// **How many pages the horizontal page is drawn in right now** — what
    /// `:view-pages-horizontal` asked for, less what the window is too narrow
    /// for. The front end knows, since it measures the window; it says so
    /// before the keys, as it does the wrap width.
    pub fn set_pages_on_screen(&mut self, n: usize) {
        self.pages_on_screen = n.max(1);
    }

    /// Tell the editor how much fits on screen, for the page motions.
    pub fn set_page(&mut self, lines: usize, columns: usize) {
        self.page_lines = lines.max(1);
        self.page_columns = columns.max(1);
    }

    /// Say which line the page starts at (#378).
    ///
    /// The front end settles this while it draws, so what arrives here is last
    /// frame's answer — which is the only one there is before the page is
    /// divided, and a frame's lag on a column's width is not a thing anybody
    /// can see. What it buys is that a table's columns are measured against
    /// **the rows on the screen** and no others, so a long cell a page below
    /// the window does not widen every column around it, with nothing visible
    /// to say why.
    pub fn set_page_top(&mut self, line: usize) {
        self.page_top = line;
    }

    /// How far a TAB advances — to the next multiple of `stop` (#374).
    pub fn set_tab_stop(&mut self, stop: usize) {
        self.tab_stop_global = stop.max(1);
    }

    /// The same, for whoever is drawing: this buffer's own when it has one
    /// (a modeline's `ts`), then its `.editorconfig`'s `tab_width`, else the
    /// editor's.
    pub fn tab_stop(&self) -> usize {
        let buffer = self.current_buffer();
        buffer
            .local()
            .tab_stop
            .or(buffer.editorconfig().tab_stop)
            .unwrap_or(self.tab_stop_global)
    }

    pub fn set_indent_width(&mut self, width: usize) {
        self.indent_width_global = width.max(1);
    }

    /// How many columns `>` adds and `<` removes: this buffer's modeline,
    /// then its `.editorconfig`, then what its own indentation shows, then
    /// the editor's.
    ///
    /// A modeline's `sw=0` follows the tab stop, and so does a file indented
    /// with TABs.
    pub fn indent_width(&self) -> usize {
        let buffer = self.current_buffer();
        match buffer
            .local()
            .indent_width
            .or(buffer.editorconfig().indent_width)
            .or(buffer.guessed().indent_width)
        {
            Some(0) => self.tab_stop(),
            Some(width) => width,
            None => self.indent_width_global,
        }
    }

    /// Whether Tab types spaces (Shift-Tab then types a TAB), or the other
    /// way round.
    pub fn set_tab_spaces(&mut self, spaces: bool) {
        self.tab_spaces_global = spaces;
    }

    /// The same question asked: this buffer's own answer first, as for
    /// [`Self::indent_width`].
    pub fn tab_spaces(&self) -> bool {
        let buffer = self.current_buffer();
        buffer
            .local()
            .tab_spaces
            .or(buffer.editorconfig().tab_spaces)
            .or(buffer.guessed().tab_spaces)
            .unwrap_or(self.tab_spaces_global)
    }

    /// This buffer's own text width: a modeline's or `:set`'s `tw`, then its
    /// `.editorconfig`'s `max_line_length` (none for `off`). Only `:hard-wrap`
    /// and `gq` fill to it; the page's measure and wrapping never look.
    pub fn text_width(&self) -> Option<usize> {
        let buffer = self.current_buffer();
        buffer
            .local()
            .text_width
            .or(buffer.editorconfig().text_width)
    }

    /// **vim's `:set` words**, after `:settings` or `:settings-buffer`: read as a
    /// modeline is read, so they take exactly what a modeline takes (`ft`, `ts`,
    /// `sw`, `et`, `tw`) into this buffer, and the file type as one set by hand.
    ///
    /// **A question is answered**: `:set ts?`, and
    /// `:set ts` bare for an option with a value, says `ts=4`, as vim
    /// does. A file type nobody knows is said to be one, not an option
    /// `:set` does not take.
    pub(super) fn vim_set(&mut self, options: &str) -> Result<CommandOutcome, EditorError> {
        let mut answers = Vec::new();
        let mut sets = Vec::new();
        for word in options.split_whitespace() {
            let asked = word.strip_suffix('?');
            let name = asked.unwrap_or(word);
            let answer = match name {
                "ft" | "filetype" => Some(self.syntax().name().to_string()),
                "ts" | "tabstop" => Some(self.tab_stop().to_string()),
                "sw" | "shiftwidth" => Some(self.indent_width().to_string()),
                "tw" | "textwidth" => Some(self.text_width().unwrap_or(0).to_string()),
                "et" | "expandtab" | "noet" | "noexpandtab" if asked.is_some() => {
                    let long = name.trim_start_matches("no").len() > 2;
                    answers.push(match (self.tab_spaces(), long) {
                        (true, false) => "et".to_string(),
                        (false, false) => "noet".to_string(),
                        (true, true) => "expandtab".to_string(),
                        (false, true) => "noexpandtab".to_string(),
                    });
                    continue;
                }
                _ if asked.is_some() => {
                    self.status = say!("cmd.set-takes", name);
                    return Ok(CommandOutcome::Continue);
                }
                _ => None,
            };
            match answer {
                Some(value) => answers.push(format!("{name}={value}")),
                None => sets.push(word),
            }
        }
        if sets.is_empty() {
            self.status = answers.join(" ");
            return Ok(CommandOutcome::Continue);
        }
        let typed_type = sets.iter().find_map(|w| {
            w.strip_prefix("ft=")
                .or_else(|| w.strip_prefix("filetype="))
        });
        match typed_type {
            Some("") if sets.len() == 1 => {
                self.status = say!("render.markup-is", self.syntax().name());
                return Ok(CommandOutcome::Continue);
            }
            Some(name)
                if crate::modeline::scan(&[&format!("vim: set ft={name}:")])
                    .syntax
                    .is_none() =>
            {
                self.status = say!("render.no-such-markup", name);
                return Ok(CommandOutcome::Continue);
            }
            _ => {}
        }
        let options = sets.join(" ");
        let read = crate::modeline::scan(&[&format!("vim: set {options}:")]);
        // **`name=value` that is none of vim's is yumete's to read**:
        // the front end holds the settings, so the word goes there as
        // `:set name value` would, and is refused there as vim's
        // `:set` refuses it when it names no setting either.
        if read.is_empty() && answers.is_empty() && sets.len() == 1 && sets[0].contains('=') {
            self.settings_target = Some(sets[0].to_string());
            self.settings_request = true;
            return Ok(CommandOutcome::Continue);
        }
        if read.is_empty() {
            self.status = say!("cmd.set-takes", options.trim());
            return Ok(CommandOutcome::Continue);
        }
        let local = self.current_buffer_mut().local_mut();
        local.tab_stop = read.tab_stop.or(local.tab_stop);
        local.indent_width = read.indent_width.or(local.indent_width);
        local.tab_spaces = read.tab_spaces.or(local.tab_spaces);
        local.text_width = read.text_width.or(local.text_width);
        if let Some(syntax) = read.syntax {
            self.set_syntax(syntax);
        }
        self.status = say!("cmd.set-took", read.said.join(" "));
        if !answers.is_empty() {
            self.status = format!("{} {}", self.status, answers.join(" "));
        }
        Ok(CommandOutcome::Continue)
    }

    /// The count typed so far (`3` of a pending `3w`).
    #[cfg(test)]
    pub fn pending_count(&self) -> Option<usize> {
        self.count
    }

    /// Take one key of a sequence's numeric argument, if that is what it is.
    ///
    /// Returns whether the key was swallowed — in which case the sequence stays
    /// open, waiting for its verb.
    pub(super) fn take_sequence_argument(&mut self, key: Key) -> bool {
        let Key::Char(c) = key else {
            return false;
        };
        if let Some(digit) = c.to_digit(10) {
            let at = self.sequence.get_or_insert_with(Sequence::started).last();
            *at = at
                .saturating_mul(10)
                .saturating_add(digit as usize)
                .min(1_000_000);
            return true;
        }
        // **`-` is a range and `,` is a list** (§5.7), and a sequence is one or
        // the other. Both only ever follow a number, so neither key is taken
        // away from anything: `t-` and `t,` are still whatever they were.
        let joint = match c {
            '-' => Joint::Span,
            ',' => Joint::List,
            _ => return false,
        };
        if let Some(sequence) = self.sequence.as_mut() {
            // A span has exactly two ends, so a second `-` is not part of it;
            // a list goes on as long as commas do.
            let room = match sequence.joint {
                None => true,
                Some(Joint::List) => joint == Joint::List,
                Some(Joint::Span) => false,
            };
            if room {
                sequence.joint = Some(joint);
                sequence.numbers.push(0);
                return true;
            }
        }
        false
    }

    /// Take one `<column><a|d>` of a sort, if that is what this key is.
    ///
    /// `t1a2d8as` — 「對第一列升序，第二列降序，第八列升序，最後的 s 發出動作指
    /// 令」. Returns whether the key was swallowed, in which case the sequence
    /// stays open for the next column.
    ///
    /// Only after a plain number, so `t d` is still 「delete this row」 and
    /// `t2-5d` — a *span*, which no sort key is — is still whatever it was.
    pub(super) fn take_sort_key(&mut self, key: Key) -> bool {
        let Key::Char(c @ ('a' | 'd')) = key else {
            return false;
        };
        let Some(column) = self.sequence.as_ref().and_then(Sequence::one) else {
            return false;
        };
        self.sort_keys.push((column, c == 'd'));
        self.sequence = None;
        true
    }

    /// The sequence's argument as a span, if it was given one.
    pub(super) fn sequence_span(&self) -> Option<(usize, usize)> {
        self.sequence.as_ref()?.span()
    }

    /// Every column the sequence names, 1-based — `t3`, `t2-10`, `t1,5,9`.
    pub(super) fn sequence_columns(&self) -> Option<Vec<usize>> {
        Some(self.sequence.as_ref()?.columns())
    }

    /// **The command as far as it has been typed** — `3`, `3-5`, `g`, `2t`.
    ///
    /// A modal editor asks you to type a command a key at a time and then says
    /// nothing about what you have typed: press `3` and the editor looks
    /// exactly as it did, so `30d` and `3d` are told apart by memory alone.
    /// vi has answered this since 1976 (`showcmd`, in the bottom right) and so
    /// does Helix; this is that string, and the front end draws it in both
    /// places yumete draws it — the status line's right edge, and beside the
    /// caret, where the eyes already are.
    ///
    /// Empty when nothing is pending, which is most of the time.
    /// **「`ze` 爲無效按鍵組合，請重試」**——一句話，所有的層共用。
    ///
    /// 不是每一層自己寫一句（`z 後面要 z 中間、t 頂上、b 底下`）：那樣每加一個鍵
    /// 就要改一句中文，而那幾句話一加長就没人讀得完。[`Self::typed_so_far`] 本來就答得出按過的那幾個
    /// 鍵，接上這一個，就是手指真按出來的那一串。
    /// Warning: **按過的那一串要在層關掉之前取**。每一層進門第一句就是
    /// `self.pending = Pending::None`，那之後 [`Self::typed_so_far`] 答的是空的
    /// ——於是報出來的會是光禿禿一個 `e`，而那正是讀者最看不懂的那一種。
    pub(super) fn no_such_combination(&mut self, prefix: &str, key: crate::input::Key) {
        let typed = format!("{prefix}{}", spell_one(key));
        self.status = say!("keys.no-such-combination", typed);
    }

    /// **What the reader typed to reach a surround's wait** under vim:
    /// `ds`, `cs)`, `ysiw`, Visual `S`, not this editor's own `md` `mr`
    /// `ms`. The keys are the command's own as `.` records them, without
    /// the register named before it, and without the count when the count
    /// is shown apart.
    fn surround_keys_typed(&self) -> Option<String> {
        let mut keys = self.edit_keys.as_slice();
        if let [Key::Char('"'), _, rest @ ..] = keys {
            keys = rest;
        }
        if self.operator_count.is_some() {
            while let [Key::Char(c), rest @ ..] = keys {
                if !c.is_ascii_digit() {
                    break;
                }
                keys = rest;
            }
        }
        let typed: String = keys
            .iter()
            .map(|key| match key {
                Key::Char(c) => Some(*c),
                _ => None,
            })
            .collect::<Option<String>>()?;
        (!typed.is_empty()).then_some(typed)
    }

    pub fn typed_so_far(&self) -> String {
        // **`gx`/`gz` 打到一半，HUD 寫的是 `gxa`、`gzdon`**（鍵見 `groups.rs` 的
        // `GOTO`）。
        //
        // Warning: **按下 `x`/`z` 的那一刻 `pending` 就回到了 `None`**，而這兩個鍵
        // 還要再打幾個字母才算完——HUD 從那一刻起到標籤亮起來為止一個字都不說，
        // 人會以為自己回到了 Normal。所以 HUD 一直顯示到出現雙字母標籤：打
        // `gxab` 的話，打完 `b` 纔清，打 `a` 的時候 HUD 依舊在。
        //
        // 和 vim operator 那一條同一個道理：**把打進去的那幾個字符原樣交回來**。
        if let Some(seeking) = self.seeking.as_ref().filter(|s| s.labels.is_empty()) {
            let key = match seeking.reading {
                true => 'z',
                false => 'x',
            };
            return format!("g{key}{}", seeking.typed);
        }
        // **The vim operator is spelled out, not named** (#429): what was
        // typed is `d`, or `dg` on the way to `dgg`, and the HUD's whole job
        // is to hand those characters back.
        if let Pending::VimOperator { op, first } = self.pending {
            // `ys` 内部記作一個字符 `s`；牌子上寫的是手按過的那兩個鍵。
            // vim 的 `ds`/`cs` 不走這條路——它們落在 `SurroundOff`/`SurroundFrom`
            // 上，牌子由底下 [`Self::surround_keys_typed`] 照按過的鍵寫。
            // `gu` `gU` `g~` `gq` are typed with their `g`, and the sign says
            // so, not a bare `u`.
            let mut word = match op {
                's' => String::from("ys"),
                'S' => String::from("yS"),
                'u' | 'U' | '~' | 'q' | 'w' => format!("g{op}"),
                '#' => String::from("gc"),
                'Z' => String::from("zf"),
                _ => String::from(op),
            };
            if let Some(f) = first {
                word.push(f);
            }
            return word;
        }
        let word = match self.pending {
            // 撤銷已經斷了，光標旁邊那個牌子没什麽好報的。範圍寫反了那一問同理：
            // 它問的是剛打的那一條命令，不是光標旁邊正在攢的一串鍵。
            Pending::UndoBreak | Pending::Literal(_) | Pending::SwapRange | Pending::None => "",
            // A group of the reader's: the keys that opened it, below.
            Pending::Node(_) => "",
            Pending::Goto => "g",
            Pending::Space => "␣",
            // 輸入法那一組：`␣z`，再按一個字母就進了它的值那一層。
            Pending::Open => "␣o",
            Pending::Yume => "␣z",
            Pending::YumeValue(_) => "␣z…",
            Pending::Quick => "␣,",
            Pending::QuickValue(_) => "␣,…",
            // 區域那一組：光標旁邊那個牌子寫 `C-w`（它有兩扇門，這一個短）。
            Pending::Region => "C-w",
            Pending::RegionNew => "C-w n",
            Pending::Find(FindKind::Forward) => "f",
            Pending::Find(FindKind::Backward) => "F",
            Pending::Find(FindKind::Till) => "t",
            Pending::Find(FindKind::TillBack) => "T",
            Pending::Replace => "r",
            Pending::Register => "\"",
            Pending::MacroRegister { record: true, .. } => "q",
            Pending::MacroRegister { record: false, .. } => "@",
            Pending::Match => "m",
            Pending::Aim => "z",
            Pending::AimStuck => "Z",
            Pending::MatchPair { around: false } => "mi",
            Pending::MatchPair { around: true } => "ma",
            Pending::Surround => "ms",
            Pending::SurroundOff => "md",
            Pending::SurroundFrom | Pending::SurroundTo(_) => "mr",
            Pending::Table => "t",
            Pending::TableConvert => "tx",
            Pending::Hop { forward: true } => "]",
            Pending::Hop { forward: false } => "[",
            // Warning: **`␣m`，不是 `␣c`**。合併衝突在 `空格 m`（#409，`空格 c`
            // 是行註釋）；這一格寫錯的話，按 `␣m` 畫出合併衝突那扇面板，而光標旁邊
            // 的小牌子寫着 `␣c`，那是另一個活着的鍵。
            Pending::Conflict => "␣m",
            Pending::Case => "`",
            Pending::Mark => "M",
            Pending::Recall => "'",
            // Nothing was typed to get here — the command opened it, and the
            // status line is already carrying the whole question.
            Pending::Confirm => "",
            // Answered above, where its own characters are.
            Pending::VimOperator { .. } => "",
        };
        // **The keys that really opened it**: under vim with the flavour's
        // `vim_space_menu` off the Space menu is on `\`, and vim's case menu is
        // `` g` ``. The table menu is under Space, so its sign is not a bare `t`.
        let space = self.space_sign();
        let word: String = match self.pending {
            Pending::Space
            | Pending::Open
            | Pending::Yume
            | Pending::YumeValue(_)
            | Pending::Quick
            | Pending::QuickValue(_)
            | Pending::Conflict => word.replacen('␣', &space, 1),
            Pending::Surround
            | Pending::SurroundOff
            | Pending::SurroundFrom
            | Pending::SurroundTo(_)
                if self.vim_keymap() =>
            {
                self.surround_keys_typed()
                    .unwrap_or_else(|| word.to_string())
            }
            Pending::Table | Pending::TableConvert => format!("{space}{word}"),
            Pending::Case if self.vim_keymap() => "g`".to_string(),
            Pending::Node(_) => self.node_sign().unwrap_or_default(),
            _ => word.to_string(),
        };
        // And a run of the reader's held in it: `␣b` of `Space bd`.
        let word = word + &self.held_sign();
        // And a count typed in a group of the reader's, after the keys before
        // it: `␣abc3`.
        let word = match self.alias_count.filter(|_| self.node_here().is_some()) {
            Some(n) => format!("{word}{n}"),
            None => word,
        };
        // **In the order it was typed.** Inside a sequence the number comes
        // *after* the prefix — `g3` is on its way to `g3d` — and outside one it
        // comes before the key it multiplies, which is `3w`.
        let mut out = String::new();
        if self.pending != Pending::None {
            out.push_str(&word);
            // The columns a sort has already been told about, so `t1a2d` reads
            // back as `t1a2d` and not as `t2d` — the whole point of the
            // grammar is that it is typed a column at a time.
            for &(column, down) in &self.sort_keys {
                out.push_str(&column.to_string());
                out.push(match down {
                    true => 'd',
                    false => 'a',
                });
            }
            match self.sequence.as_ref() {
                Some(sequence) => out.push_str(&sequence.spelled()),
                // A count typed the other way round is still part of what was
                // typed: `30gg` says `30g` here, not `g`.
                None => {
                    if let Some(n) = self.operator_count {
                        out.insert_str(0, &n.to_string());
                    }
                }
            }
            return out;
        }
        if let Some(n) = self.count {
            out.push_str(&n.to_string());
        }
        out
    }
}

/// **一個鍵在屏幕上怎麼寫**——`Esc`、`C-d`、`␣`，其餘就是它自己。
fn spell_one(key: crate::input::Key) -> String {
    use crate::input::Key;
    match key {
        Key::Char(' ') => "␣".into(),
        Key::Char(c) => c.to_string(),
        Key::Esc => "Esc".into(),
        Key::Enter => "Enter".into(),
        Key::Tab => "Tab".into(),
        Key::Backspace => "Backspace".into(),
        Key::Ctrl(c) => format!("C-{c}"),
        Key::Alt(c) => format!("A-{c}"),
        other => format!("{other:?}"),
    }
}
