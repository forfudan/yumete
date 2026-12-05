//! **多選區的那幾個鍵**（#405，方案在 `local/development.md §5.13`）。
//!
//! 造出第二段的是 `C`/`A-C`，收回去的是 `,`。語義照 helix
//! （`helix-term/src/commands.rs` 的 `copy_selection_on_line`，基準 commit `079a789e8`），
//! 但**「行」走的是這個倉自己的那一套**：`crate::wrap` 的視覺行，也就是 `j`/`k` 踩的那個
//! 頁面。Warning: 軟折行開着的時候，一個自然段是好幾行，而使用者看見的「下一行」是折出來的那
//! 一行，不是檔案裏的那一行。竪排同理（§5.13.8 二：「複製到視覺上的下一列」與橫排是同
//! 一句話）。

use super::*;
use crate::selection::Range;

/// **正則那一族在等什麽**（#405 Phase 2）。
///
/// 四個鍵共用搜索那一扇提示行——於是**拼音、簡繁、模糊、正則四個開關一起白拿**，
/// 搜「书斋」選得出「書齋」。helix 没有這一件，它的 `s` 只認正則。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sift {
    /// `s` — 在每一段選區**裏面**選出所有匹配。
    Select,
    /// `S` — 拿匹配當分隔符，把每一段切開。
    Split,
    /// `A-k` — 只留下匹配的那幾段。
    Keep,
    /// `A-K` — 去掉匹配的那幾段。
    Drop,
}

impl Sift {
    /// 提示行前面寫什麼。
    ///
    /// Warning: **寫字，不寫字母。** `s/` `S/` `k/` `K/` 那一套省三格，可是按下去之後屏幕上
    /// 那一行說不出它要做什麼，而這四件事做完的樣子差得很遠（選出、切開、只留、去掉）。
    pub fn prefix(self) -> &'static str {
        match self {
            Sift::Select => "選出: ",
            Sift::Split => "切開: ",
            Sift::Keep => "只留: ",
            Sift::Drop => "去掉: ",
        }
    }
}

impl super::Editor {
    /// **往下/往上再加一個選區**（`C`/`A-C`）。
    ///
    /// 每一段各複製 `count` 份：兩端各自記住自己的**列**，然後一行一行往下走，走到哪一
    /// 行兩端的列都還在，就在那一行放一份。
    ///
    /// Warning: **太短的行跳過，不是把選區壓到行尾**（helix 的規矩）。一串 md 列表項長短不一，
    /// 壓到行尾等於在每一行的不同位置放一個光標，那不是「同一列」。
    ///
    /// Warning: **新長出來的那一段是主選區**：讀者的注意力就在剛長出來的那一個上，而且連按
    /// `C` 要沿着它繼續往下長。
    pub(super) fn copy_selection_on_row(&mut self, down: bool, count: usize) {
        if !self.can_be_plural() {
            return;
        }
        let made = {
            let hide = |line: usize| self.hidden_on_line(line);
            let fold = |line: usize| self.line_is_folded(line);
            let drawn = |line: usize| self.drawn_on_line(line);
            let typed = |line: usize| self.typed_on_line(line);
            let flat = |line: usize| self.table_row_at(line);
            // 一行的前綴寬度索引：不折行的長行上，光標的列
            // 不必每動一下就把前面那一整段逐字素走一遍。
            let widths =
                |rope: &ropey::Rope, line: usize, span: usize| self.line_widths(rope, line, span);
            let width = self.wrap_width().unwrap_or(crate::wrap::NO_WRAP);
            let pads = |line: usize| self.diff_pads(width, line);
            let m = crate::wrap::Measure::new(width, &hide)
                .with_indent(self.paragraph_indent())
                .with_folds(&fold)
                .with_drawn(&drawn)
                .with_typed_drawn(&typed)
                .with_unwrapped(&flat)
                .with_widths(&widths)
                .with_version(self.current_buffer().id(), self.current_buffer().revision())
                .with_edit(self.current_buffer().edit())
                .with_open_line(self.open_line())
                .with_caret(self.caret_for_the_wrap())
                .with_pads(&pads, self.diff_lead(width));
            let rope = self.current_buffer().rope();
            let step = |pos: usize, goal: usize| match down {
                true => crate::wrap::next_row(rope, pos, m, goal),
                false => crate::wrap::prev_row(rope, pos, m, goal),
            };
            // Warning: **主選區那一段的複製件排在最後推**。`push` 把剛推進去的那一段當主選
            // 區，而 `normalize` 是按**值**把主選區認回來的，所以「最後推的是誰」就決定
            // 了新的主選區是誰。helix 同樣把主選區交給它自己那一段的最後一個複製件
            // （`copy_selection_on_line`），而不是交給頁面上最下面那一個。
            let primary = self.sel.primary();
            let mut made: Vec<Range> = Vec::new();
            let mut mine: Vec<Range> = Vec::new();
            for one in self.sel.iter() {
                let into = match *one == primary {
                    true => &mut mine,
                    false => &mut made,
                };
                let anchor_goal = crate::wrap::column_of(rope, one.anchor, m);
                let head_goal = crate::wrap::column_of(rope, one.head, m);
                // **How many rows the selection spans: a copy goes that many
                // down** (helix's `copy_selection_on_line` steps by the
                // selection's height). Two lines selected, `C` selects the next
                // two, not one row down, overlapping.
                let height = {
                    let (top, bottom) = one.span();
                    let mut rows = 1;
                    let mut at = top;
                    loop {
                        let next = crate::wrap::next_row(rope, at, m, 0);
                        if next == at || next > bottom {
                            break rows;
                        }
                        rows += 1;
                        at = next;
                    }
                };
                let (mut anchor, mut head) = (one.anchor, one.head);
                let mut placed = 0;
                while placed < count {
                    let (mut next_anchor, mut next_head) = (anchor, head);
                    for _ in 0..height {
                        next_anchor = step(next_anchor, anchor_goal);
                        next_head = step(next_head, head_goal);
                    }
                    // 兩端都走不動了就是到頭了。Warning: 判的是「有没有動」而不是「在不在檔
                    // 尾」：折行、摺疊、表格都會讓「還有没有下一行」不等於「行號還夠」。
                    if next_anchor == anchor && next_head == head {
                        break;
                    }
                    anchor = next_anchor;
                    head = next_head;
                    if crate::wrap::column_of(rope, anchor, m) == anchor_goal
                        && crate::wrap::column_of(rope, head, m) == head_goal
                    {
                        // Warning: 複製件記下**它自己那一列**：它就是照這一列放下去的，
                        // 而接着按 `j` 要瞄準的正是這一列。
                        into.push(Range {
                            anchor,
                            head,
                            goal: Some(head_goal),
                            goal_slot: None,
                        });
                        placed += 1;
                    }
                }
            }
            made.extend(mine);
            made
        };
        // Warning: **這一支造出來的重疊不報。** 兩段相鄰的選區各往下複製一份，下面那一份必然
        // 落在上面那一段原來的位置上，於是每按一次 `C` 都會併掉幾段——那是機制，不是意
        // 外。[`Self::say_the_merge`] 要說的是別的：移動或編輯把兩段撞到一起。
        let before = self.sel.len();
        for one in made {
            self.sel.push(one);
        }
        if self.sel.len() == before {
            self.status = say!("selection.no-room");
        }
    }

    /// **把「作用在主選區上的一件事」逐段各做一次**（#405 Phase 1）。
    ///
    /// 辦法是把每一段輪流擺成唯一的那一段，跑一次 `what`，取回結果。Warning: **這樣三百多處
    /// 讀寫主選區的代碼一行都不用改**——它們本來就只管主選區，而這一支保證它們每次看見
    /// 的都是一段真的、當下該管的選區。
    ///
    /// Warning: **只給移動用，不給編輯用。** 編輯會挪動別的選區的下標，那要走 Phase 1 第五步
    /// 的 `edit_each`（從後往前做，一個撤銷點）。這一支假定 `what` 不改文本。
    ///
    /// Warning: **目標列不在這裏管。** 它跟着每一段自己走（`Range::goal`），所以連按 `j` 跨過
    /// 一行短行之後，每一段記得住的還是它自己原來那一列，不會 N 段一起瞄準主選區
    /// 那一列。
    pub(super) fn each_selection(&mut self, what: impl Fn(&mut Self)) {
        if !self.sel.is_plural() {
            what(self);
            return;
        }
        let was = self.sel.clone();
        let primary = was.primary();
        let mut out: Vec<Range> = Vec::with_capacity(was.len());
        let mut which = 0;
        // Warning: **一次性的那幾格要每一段都看得見。** 第一段跑完就把 `pending` 吃掉了
        // （`f` 補上字符之後 `Pending::Find` 就没了），後面幾段於是把那個字符當成一個
        // 普通的鍵——`f丙` 只有第一段走得動，別的原地不動。`count` 同理（`3w`）。
        // 每一段開跑之前擺回去，跑完之後留最後一段的那一份。
        let pending = self.pending;
        let count = self.count;
        // `2mi(` keeps its count for every selection, not only the first:
        // the answer spends it.
        let operator_count = self.operator_count;
        // Warning: **`"` 指的那個寄存器也是一次性的**：`take_register` 是
        // **take**，第一趟就把它拿走，後面幾段就會去讀無名的那一個，`"#p` 只有一段
        // 貼得上號。同 `pending` 和 `count`，每一段開跑之前擺回去。
        let named = self.pending_register;
        // Warning: **模式也是一次性的**。一組選區上按 `a`：第一趟跑完編輯器已經在
        // 插入態了，而 `selection()` **在插入態不含光標下那一格**（那時光標是兩個字
        // 之間的一條綫），不擺回去的話第二趟起 `append_position` 交出來的是那一格
        // 本身——`!` 插在 `。` 前面而不是後面。
        //
        // 同上面那三格，每一段開跑之前擺回去；跑完之後留最後一趟那一份。
        let mode = self.mode;
        // Warning: **`extend` 和模式是同一件事的兩半**：合起來纔說得出「現在
        // 在哪個模式裏」。vim 鍵位下漏掉它會改掉鍵的意思——`d` 在可視模式裏當場剪，
        // 出了可視模式就變成一個等移動的算符（`Pending::VimOperator`）。
        let extend = self.extend;
        // Warning: **`V` 立起來的那一格也是一次性的**：`vim_lines` 說的是
        // 「這一段選的是整行」，而第一趟的 `extend_to_line_bounds` 會把它花掉，後面幾
        // 段於是按字符那一路走——`Vy` 三段只有一段拿整行。同上面那四格。
        let lines = self.vim_lines;
        // A count typed inside a vim operator (`d2w`) is one too.
        let alias_count = self.alias_count;
        // 寄存器要分得出「這一趟」——見 `Editor::store`。
        self.edit_round += 1;
        for (nth, one) in was.iter().enumerate() {
            self.sel = crate::selection::Selections::one(*one);
            self.pending = pending;
            self.alias_count = alias_count;
            self.count = count;
            self.operator_count = operator_count;
            self.pending_register = named;
            self.mode = mode;
            self.extend = extend;
            self.vim_lines = lines;
            // **複製也要一段一份**：`y` 走的是這一支（它不改文本），而
            // `store` 按 `edit_nth` 把 N 段各擺一格。見 [`Editor::copies_every_selection`]。
            self.edit_nth = Some(nth);
            what(self);
            self.edit_nth = None;
            if *one == primary {
                which = nth;
            }
            out.push(self.sel.primary());
        }
        let mut merged = self.sel.rebuild(out, which);
        if self.mode == crate::input::Mode::Normal {
            merged += self.sel.merge_sharing();
        }
        self.say_the_merge(merged);
    }

    /// **`y` 要不要逐段各複製一次**。
    ///
    /// 它不改文本，所以走的是 [`Self::each_selection`] 那一支：不報撤銷點，也不開 undo
    /// group。要的只是 `edit_nth`——`store` 按它把 N 段各擺一格寄存器（同 `d`），
    /// 於是 `y` 再 `P` 和 `d` 再 `P` 一樣逐段還原。
    ///
    /// Warning: **vim 鍵位下没選東西的時候 `y` 不是複製，是個算符**（`Pending::VimOperator`，
    /// 它在等一個移動）。那一下讓它照舊走一次就好：立一個算符立 N 次是白跑。
    pub(super) fn copies_every_selection(&self, key: crate::input::Key) -> bool {
        matches!(key, crate::input::Key::Char('y'))
            && matches!(self.pending, Pending::None)
            && !(!self.keymap_rules().yank_every_selection && !self.extend)
    }

    /// **逐段各編輯一次：從後往前做，只留一個撤銷點**（#405 Phase 1 第五步）。
    ///
    /// 和 [`Self::each_selection`] 是同一個形狀，多兩件事。
    ///
    /// Warning: **一、從後往前。** 一次編輯會把它後面所有的下標都挪掉，所以先做下標最大的那一
    /// 段：輪到前面那幾段的時候，它們記着的下標還是對的。
    ///
    /// Warning: **二、已經算完的結果要跟着挪。** 從後往前保住的是**輸入**，不是輸出：做完第
    /// 五段再去做第三段，第三段那一刀會把第四、第五段的新位置一起推走。所以每做完一段
    /// 就量一次文本長度的差，把手上收着的那幾段各挪一次。
    ///
    /// Warning: **三、一個撤銷點。** `what` 自己會叫 `snapshot`，N 段就是 N 個撤銷點，按一次
    /// `u` 只退回去一段。這裏先自己報一個點，然後開一個 undo group 把裏面那 N 次
    /// `snapshot` 全堵掉（`buffer.rs` 的 `begin_undo_group`），做完再放開。
    pub(super) fn edit_each(&mut self, what: impl Fn(&mut Self)) {
        self.edit_each_from(true, what);
    }

    /// 同上，`point` 說要不要自己報一個撤銷點。
    ///
    /// Warning: **插入模式下不報。** 進插入的那一下已經報過一個了，而這個倉的規矩是「一次插入
    /// 是一次撤銷」（§5.12.3）。每敲一鍵報一次，`u` 就只退一個字。
    pub(super) fn edit_each_from(&mut self, point: bool, what: impl Fn(&mut Self)) {
        if !self.sel.is_plural() {
            what(self);
            return;
        }
        if point {
            self.snapshot();
        }
        let grouping = self.current_buffer_mut().begin_undo_group();
        let was = self.sel.clone();
        let primary = was.primary();
        let pending = self.pending;
        let count = self.count;
        // `2mi(` keeps its count for every selection, not only the first:
        // the answer spends it.
        let operator_count = self.operator_count;
        // Warning: **`"` 指的那個寄存器也是一次性的**：`take_register` 是
        // **take**，第一趟就把它拿走，後面幾段就會去讀無名的那一個，`"#p` 只有一段
        // 貼得上號。同 `pending` 和 `count`，每一段開跑之前擺回去。
        let named = self.pending_register;
        // 模式、`extend` 與 `V` 那一格同上一支，見那裏的註釋。
        let mode = self.mode;
        let extend = self.extend;
        let lines = self.vim_lines;
        let alias_count = self.alias_count;
        // **What was typed is recorded once, not once per cursor**, or `3iX`
        // with two cursors would replay `XX`. Every
        // cursor types the same keys, so the primary's recording is kept.
        let recorded = self.insert_recording.clone();
        let mut kept_recording = None;
        let whole = was
            .iter()
            .all(|one| self.spans_whole_lines(one.anchor, one.head));
        self.every_selection_whole_lines = Some(whole);
        self.edit_round += 1;
        let mut out: Vec<Range> = Vec::with_capacity(was.len());
        let mut which = 0;
        let mut ranges: Vec<Range> = was.iter().copied().collect();
        for nth in (0..ranges.len()).rev() {
            let one = &ranges[nth];
            let before = self.current_buffer().rope().len_chars();
            // Warning: **每一趟都先收進當下的文本裏**。從後往前做保住的是下標**不被
            // 後面的編輯挪走**，保不住「前面那幾段本來就没越界」——手上留着兩段舊的，
            // 第一刀把整檔刪光，第二段指着虛空，`apply` 裏的 `next_grapheme` 當場 panic。
            //
            // 這一句是安全網：要緊的是別讓越界的選區留下來（`%` 那一支收成一段）。可是「編輯不許 panic」不能靠別人守規矩。
            let mut one = *one;
            one.anchor = one.anchor.min(before);
            one.head = one.head.min(before);
            self.sel = crate::selection::Selections::one(one);
            self.pending = pending;
            self.alias_count = alias_count;
            self.count = count;
            self.operator_count = operator_count;
            self.pending_register = named;
            self.mode = mode;
            self.extend = extend;
            self.vim_lines = lines;
            // Warning: **文檔次序，不是執行次序**：這一趟從後往前跑，而讀者數的是從上往下
            // 第幾個。`#` 寄存器讀它。
            self.insert_recording.clone_from(&recorded);
            self.edit_nth = Some(nth);
            let listening = self.current_buffer().id();
            self.current_buffer_mut().journal = Some(Vec::new());
            what(self);
            self.edit_nth = None;
            let changes = self.take_the_journal(listening);
            let after = self.current_buffer().rope().len_chars();
            match changes {
                // **Through each change where it was made**: `md` on a pair
                // enclosing another cursor moves that cursor by the bracket
                // before it, whether or not that cursor has run yet. The
                // ones still to run move too: an edit here can reach before
                // them, as an opening bracket does.
                Some(changes) => {
                    for other in out.iter_mut().chain(ranges[..nth].iter_mut()) {
                        other.anchor = through(&changes, other.anchor).min(after);
                        other.head = through(&changes, other.head).min(after);
                    }
                }
                // The whole text was swapped: the old rule, every finished
                // one moved by the difference in length.
                None => {
                    let moved = after as isize - before as isize;
                    for done in out.iter_mut() {
                        let shift = |at: usize| ((at as isize + moved).max(0) as usize).min(after);
                        done.anchor = shift(done.anchor);
                        done.head = shift(done.head);
                    }
                }
            }
            if was.iter().nth(nth) == Some(&primary) {
                which = nth;
                kept_recording = Some(self.insert_recording.clone());
            }
            out.push(self.sel.primary());
        }
        // 收的時候是從後往前收的，擺回去。Warning: `which` 記的是**原來那一組**裏的下標，
        // 反過來之後纔對得上。
        out.reverse();
        self.every_selection_whole_lines = None;
        if let Some(kept) = kept_recording {
            self.insert_recording = kept;
        }
        self.current_buffer_mut().end_undo_group(grouping);
        let merged = self.sel.rebuild(out, which);
        self.clamp_cursor();
        self.refresh_goal_column();
        self.say_the_merge(merged);
    }

    /// What [`Self::after_a_primary_edit`] needs: the buffer and its text
    /// before a key that is not one every selection runs. `None` with one
    /// selection, where there is nothing to follow.
    pub(super) fn before_a_primary_edit(&mut self) -> Option<(u64, u64, ropey::Rope, Vec<Range>)> {
        self.selections_restored = false;
        if !self.sel.is_plural() {
            return None;
        }
        self.current_buffer_mut().journal = Some(Vec::new());
        let buffer = self.current_buffer();
        let others: Vec<Range> = self.sel.secondaries().copied().collect();
        Some((
            buffer.id(),
            buffer.revision(),
            buffer.rope().clone(),
            others,
        ))
    }

    /// For each line a selection starts on, the first selection (in document
    /// order) that starts there. See `J` in `keys.rs`.
    pub(super) fn first_cursor_on_each_line(&self) -> std::collections::HashMap<usize, usize> {
        let rope = self.current_buffer().rope();
        let mut owners = std::collections::HashMap::new();
        for (nth, one) in self.sel.iter().enumerate() {
            let (from, _) = self.drawn(*one);
            owners
                .entry(rope.char_to_line(from.min(rope.len_chars())))
                .or_insert(nth);
        }
        owners
    }

    /// For each number a selection's `C-a` would change, the first selection
    /// that reaches it, keyed by where the number starts.
    pub(super) fn first_cursor_on_each_number(&self) -> std::collections::HashMap<usize, usize> {
        let mut owners = std::collections::HashMap::new();
        for (nth, one) in self.sel.iter().enumerate() {
            if let Some((from, _)) = self.number_to_bump(one.anchor, one.head) {
                owners.entry(from).or_insert(nth);
            }
        }
        owners
    }

    /// Stop listening on buffer `id` and take what it heard. Asked by id: the
    /// edit may have opened another buffer, and a journal left running there
    /// would grow for the rest of the session.
    fn take_the_journal(&mut self, id: u64) -> Option<Vec<(usize, usize, usize)>> {
        let heard = self
            .buffers
            .iter_mut()
            .find(|b| b.id() == id)?
            .journal
            .take();
        heard.filter(|_| self.current_buffer().id() == id)
    }

    /// **The other selections follow an edit made at the primary alone**:
    /// after `Space c` with three cursors the other two do not point at
    /// shifted text.
    ///
    /// The safety net for any key that edits once rather than at every
    /// selection: the change is found as the one span where the old and new
    /// text differ, and every other selection is moved through it — after it
    /// by the difference in length, inside it to its start. A ropey clone is
    /// shared, so keeping the old text costs nothing until it is compared.
    pub(super) fn after_a_primary_edit(
        &mut self,
        before: Option<(u64, u64, ropey::Rope, Vec<Range>)>,
    ) {
        let Some((id, revision, old, others)) = before else {
            return;
        };
        let changes = self.take_the_journal(id);
        // `u` and `U` put every selection back themselves, so the restored
        // cursors are not moved a second time.
        if std::mem::take(&mut self.selections_restored) {
            return;
        }
        let buffer = self.current_buffer();
        if buffer.id() != id || buffer.revision() == revision || !self.sel.is_plural() {
            return;
        }
        // A key that placed every selection itself (`Space c` does) is not
        // moved a second time.
        if !self.sel.secondaries().copied().eq(others) {
            return;
        }
        let new = buffer.rope().clone();
        let primary = self.sel.primary_index();
        // The changes as made, when the buffer kept them; else the one span
        // where the texts differ.
        if let Some(changes) = changes {
            let top = new.len_chars();
            let ranges: Vec<Range> = self
                .sel
                .iter()
                .enumerate()
                .map(|(nth, one)| match nth == primary {
                    true => *one,
                    false => Range {
                        anchor: through(&changes, one.anchor).min(top),
                        head: through(&changes, one.head).min(top),
                        ..*one
                    },
                })
                .collect();
            let merged = self.sel.rebuild(ranges, primary);
            self.say_the_merge(merged);
            return;
        }
        let (same_start, same_end) = common_ends(&old, &new);
        let old_end = old.len_chars() - same_end;
        let moved = new.len_chars() as isize - old.len_chars() as isize;
        let follow = |at: usize| -> usize {
            if at < same_start {
                at
            } else if at >= old_end {
                ((at as isize + moved).max(0) as usize).min(new.len_chars())
            } else {
                same_start
            }
        };
        let ranges: Vec<Range> = self
            .sel
            .iter()
            .enumerate()
            .map(|(nth, one)| match nth == primary {
                true => *one,
                false => Range {
                    anchor: follow(one.anchor),
                    head: follow(one.head),
                    ..*one
                },
            })
            .collect();
        let merged = self.sel.rebuild(ranges, primary);
        self.say_the_merge(merged);
    }

    /// **一段選區在屏幕上蓋住的是哪一截**（字符下標，左閉右開）。
    ///
    /// Warning: **`Range` 的 head 是包含在內的**（光標站的那個字素在選區裏，helix 的模型），
    /// 而「切開」「選出」這一族算的是半開區間。兩套下標混在一起是這一族最容易錯的地
    /// 方，所以進出各走一支。
    pub(super) fn drawn(&self, one: Range) -> (usize, usize) {
        let rope = self.current_buffer().rope();
        let (from, to) = one.span();
        (from, crate::motion::next_grapheme(rope, to))
    }

    /// 上一支的反面：半開區間變回一段選區。
    ///
    /// Warning: 名字裏的 `from_` 不是構造函數那個 `from_`——它讀作「從畫出來
    /// 的那一對還原」，主語是編輯器。
    #[allow(clippy::wrong_self_convention)]
    pub(super) fn from_drawn(&self, from: usize, to: usize) -> Range {
        let rope = self.current_buffer().rope();
        let head = crate::motion::prev_grapheme(rope, to).max(from);
        Range {
            anchor: from,
            head,
            goal: None,
            goal_slot: None,
        }
    }

    /// **把每一段選區按行切開**（`A-s`，helix 的 `split_selection_on_newline`）。
    ///
    /// Warning: **一行選區不會被切成零段。** 選區只佔一行的時候這一支什麼都不改——那正是
    /// 「按行切」在只有一行上的答案，不是失敗。
    pub(super) fn split_on_newline(&mut self) {
        if !self.can_be_plural() {
            return;
        }
        let rope = self.current_buffer().rope().clone();
        let mut out: Vec<Range> = Vec::new();
        let mut which = 0;
        let primary = self.sel.primary();
        for one in self.sel.iter() {
            if *one == primary {
                which = out.len();
            }
            let (from, to) = self.drawn(*one);
            let first = rope.char_to_line(from);
            let last = rope.char_to_line(to.saturating_sub(1).max(from));
            // **An empty line gets a cursor too** (helix's `split_on_newline`:
            // `%` `A-s` `A` reaches the blank lines as well). It sits on that line's break.
            for line in first..=last {
                let head = rope.line_to_char(line);
                let a = head.max(from);
                let b = (head + crate::zong::line_chars(&rope, line).len()).min(to);
                if b >= a {
                    out.push(self.from_drawn(a, b));
                }
            }
        }
        if out.is_empty() {
            self.status = say!("selection.nothing-to-split");
            return;
        }
        let merged = self.sel.rebuild(out, which);
        self.say_the_merge(merged);
    }

    /// **這裏開得了多選區没有。**
    ///
    /// Warning: **佔滿整扇窗的那種表格裏開不了**（§5.13.8 三）。
    ///
    /// 硬衝突只有一條，而且只在那一種裏：**橫向滾動的規矩是「把光標那一格整個留在屏幕
    /// 上」**（`yumete-tui/src/table.rs`），兩個光標在不同列的時候這句話没有答案。滿版
    /// 的表格是 CSV、碼表那一類——整個檔就是一張表（`Bounds::WholeFile`）。
    ///
    /// Warning: **稿子裏的 `|` 表格不擋，量過。** 格內光標是一個 `Option` 不是一個列表，
    /// 可那是**建模上的**不順，不是畫面上的壞：格子的底色跟着主選區走，和硬件光標、
    /// 候選面板一樣，一屏上本來就只有一個。在稿子裏的表格上按 `C`，兩塊選區底色畫得
    /// 好好的。而**批量改一整欄正是表格最常做的事**，把
    /// 它一起擋掉是拿一條没發生的毛病換一件真用得上的功能。
    ///
    /// Warning: 不用「表格模式開着」當閘，太寬：開檔的時候編輯器會**自己猜**出一張表，於是
    /// 稿子裏的表格一個都開不了多選區。
    ///
    /// 「這一欄每行一個光標」往後做成 `空格 t` 底下的一條命令，不讓通用的複製鍵去撞格子
    /// 的邊界（§5.13.12b 五：不留鍵）。
    fn can_be_plural(&mut self) -> bool {
        if self.table().is_some_and(|view| view.takes_the_pane()) {
            self.status = say!("selection.not-in-a-table");
            return false;
        }
        true
    }

    /// 開那一扇提示行，並且記下 Enter 按下去要做哪一件。
    pub(super) fn open_sift(&mut self, what: Sift) {
        if !self.can_be_plural() {
            return;
        }
        self.sift = Some(what);
        self.command_line.clear();
        self.command_caret = 0;
        self.mode = crate::input::Mode::Search;
    }

    /// **正則那一族**（`s`/`S`/`A-k`/`A-K`，#405 Phase 2）。
    ///
    /// 匹配器是搜索那一支（[`Look`]），所以拼音、簡繁、模糊、正則四個開關一起管用。
    ///
    /// Warning: **主選區留在離原來那一段最近的地方。** helix 這三個命令一律把 primary 重置成
    /// 0（`selection.rs` 三處都留着同一句 `// TODO: figure out a new primary index`），
    /// 於是在第八十行選出二十處之後，屏幕當場跳回檔首。§5.13.11 的坑 6。
    ///
    /// Warning: **一個都不剩就什麽都不做**，並且說一句。把選區清空是没有這個狀態的
    /// （`Selections` 永遠至少一段），而靜靜地留在原地會讓人以為是鍵没按上。
    pub(super) fn sift(&mut self, what: Sift) {
        if !self.can_be_plural() {
            return;
        }
        let Some(look) = self.looker() else {
            self.status = say!("selection.sift-needs-a-pattern");
            return;
        };
        let rope = self.current_buffer().rope().clone();
        let was = self.sel.primary().span().0;
        let mut out: Vec<Range> = Vec::new();
        for one in self.sel.iter() {
            let (from, to) = self.drawn(*one);
            let text: String = rope.slice(from..to).chars().collect();
            let hits = look.spans(&text);
            match what {
                Sift::Select => {
                    for (a, b) in hits {
                        if b > a {
                            out.push(self.from_drawn(from + a, from + b));
                        }
                    }
                }
                // **An empty piece is a piece** (helix's
                // `split_on_matches` pushes one per match): `a,b,,c` cut on
                // `,` is four selections, the third a cursor on the second
                // comma. Only the piece after the last match must have
                // something in it.
                Sift::Split => {
                    let mut cut = 0usize;
                    for (a, b) in hits {
                        if a >= cut {
                            out.push(self.from_drawn(from + cut, from + a));
                        }
                        cut = b.max(cut);
                    }
                    let len = text.chars().count();
                    if cut < len {
                        out.push(self.from_drawn(from + cut, to));
                    }
                }
                Sift::Keep if !hits.is_empty() => out.push(*one),
                Sift::Drop if hits.is_empty() => out.push(*one),
                _ => {}
            }
        }
        if out.is_empty() {
            self.status = say!("selection.sift-found-nothing");
            return;
        }
        // 離原來的主選區最近的那一段。
        let which = out
            .iter()
            .enumerate()
            .min_by_key(|(_, r)| r.span().0.abs_diff(was))
            .map(|(nth, _)| nth)
            .unwrap_or(0);
        let count = out.len();
        let merged = self.sel.rebuild(out, which);
        self.clamp_cursor();
        self.refresh_goal_column();
        self.status = say!("selection.sift-done", count.to_string());
        self.say_the_merge(merged);
    }

    /// **換一個選區當主選區**（`)` 往後、`(` 往前，#405 Phase 3）。
    ///
    /// Warning: **一段都不動**，動的只是「哪一段是主的」。主選區是那些只能有一個的東西要挑
    /// 的那一段：終端的硬件光標、跟着光標跑的候選面板、頁面滾動跟誰。選了二十處之後要
    /// 一處一處看過去，靠的就是它。
    pub(super) fn rotate_primary(&mut self, forward: bool) {
        if !self.sel.is_plural() {
            self.status = say!("selection.already-one");
            return;
        }
        self.sel.turn(forward);
        self.clamp_cursor();
        self.refresh_goal_column();
        self.status = say!(
            "selection.which-one",
            (self.sel.primary_index() + 1).to_string(),
            self.sel.len().to_string()
        );
    }

    /// **把每一段兩端的空白去掉**（`_`，helix 的 `trim_selections`）。
    ///
    /// Warning: **整段都是空白的那些會被丟掉。** `A-s` 按行切開之後空行就是這一種，而留着它們
    /// 等於在空行上放一個光標——接着打字會在空行上寫東西。全丟光了就只剩主選區的光標
    /// 那一格（helix 的 `collapse_selection` 加 `keep_primary_selection`）：選區不能為空。
    pub(super) fn trim_selections(&mut self) {
        let rope = self.current_buffer().rope().clone();
        let mut out: Vec<Range> = Vec::new();
        let was = self.sel.primary().span().0;
        for one in self.sel.iter() {
            let (mut a, mut b) = self.drawn(*one);
            while a < b && rope.char(a).is_whitespace() {
                a += 1;
            }
            while b > a && rope.char(b - 1).is_whitespace() {
                b -= 1;
            }
            if b > a {
                out.push(self.from_drawn(a, b));
            }
        }
        if out.is_empty() {
            let head = self.sel.head();
            self.sel = crate::selection::Selections::one(Range::at(head));
            self.clamp_cursor();
            return self.refresh_goal_column();
        }
        let which = out
            .iter()
            .enumerate()
            .min_by_key(|(_, r)| r.span().0.abs_diff(was))
            .map(|(nth, _)| nth)
            .unwrap_or(0);
        let merged = self.sel.rebuild(out, which);
        self.clamp_cursor();
        self.refresh_goal_column();
        self.say_the_merge(merged);
    }

    /// **把每一段選區對齊成一欄一欄**（`&`，helix 的 `align_selections`）。
    ///
    /// 同一行上的第 n 段歸第 n 欄。每一欄量的是選區的**頭**（往後選的那一段是它的末
    /// 尾、往前選的是開頭）離上一欄的頭有多寬，取各行最寬的那一個；空格補在選區的開頭
    /// 前面，補完每一欄的頭在同一格上。一行三段、一行兩段，就對齊頭兩欄，第三欄只有
    /// 一段，它跟着前面挪。
    ///
    /// Warning: **算的是顯示寬度，不是字數。** 一個漢字兩格，所以「三個字」和「三個字母」
    /// 對不齊——這一族在中文稿子裏用不對齊就等於没用。
    ///
    /// Warning: **跨行的選區不對齊**，一處都不改（helix 同樣拒絕）：它的頭和尾不在同一行，
    /// 說不出它屬於哪一欄。
    ///
    /// Warning: **從後往前插**，並且把已經處理過的那幾段跟着挪——同 [`Self::edit_each`]，
    /// 理由也一樣。一個撤銷點。
    pub(super) fn align_selections(&mut self) {
        if !self.sel.is_plural() {
            self.status = say!("selection.already-one");
            return;
        }
        let rope = self.current_buffer().rope().clone();
        let mut out: Vec<Range> = self.sel.iter().copied().collect();
        let column_of = |at: usize| {
            let line = rope.char_to_line(at);
            (
                line,
                yumete_cjk::str_width(&rope.slice(rope.line_to_char(line)..at).to_string()),
            )
        };
        // Each selection's line and the column of its head, as helix
        // measures it: past the last character of a forward one.
        let mut heads: Vec<(usize, usize)> = Vec::with_capacity(out.len());
        for one in &out {
            let (from, to) = self.drawn(*one);
            let head = match one.head >= one.anchor {
                true => to,
                false => from,
            };
            let tail = match one.head >= one.anchor {
                true => from,
                false => to,
            };
            let (line, column) = column_of(head);
            if rope.char_to_line(tail) != line {
                self.status = say!("selection.align-multi-line");
                return;
            }
            heads.push((line, column));
        }
        // How wide each column is: from the head before it on the line, the
        // widest on any line.
        let mut widths: Vec<usize> = Vec::new();
        let mut row = usize::MAX;
        let (mut nth, mut before) = (0usize, 0usize);
        for &(line, column) in &heads {
            if line != row {
                (row, nth, before) = (line, 0, 0);
            }
            let width = column - before;
            match widths.get_mut(nth) {
                Some(w) => *w = (*w).max(width),
                None => widths.push(width),
            }
            before = column;
            nth += 1;
        }
        let ends: Vec<usize> = widths
            .iter()
            .scan(0, |sum, w| {
                *sum += w;
                Some(*sum)
            })
            .collect();
        let mut pads: Vec<usize> = Vec::with_capacity(heads.len());
        row = usize::MAX;
        let mut added = 0usize;
        for &(line, column) in &heads {
            if line != row {
                (row, nth, added) = (line, 0, 0);
            }
            let pad = ends[nth] - column - added;
            pads.push(pad);
            added += pad;
            nth += 1;
        }
        if pads.iter().all(|&pad| pad == 0) {
            self.status = say!("selection.already-aligned");
            return;
        }
        self.snapshot();
        let grouping = self.current_buffer_mut().begin_undo_group();
        for nth in (0..out.len()).rev() {
            let pad = pads[nth];
            if pad == 0 {
                continue;
            }
            let from = self.drawn(out[nth]).0;
            if self.edit_insert(from, &" ".repeat(pad)) {
                // 這一段自己、以及下標比它大的那幾段，都往後挪。
                for one in out.iter_mut().skip(nth) {
                    one.anchor += pad;
                    one.head += pad;
                }
            }
        }
        self.current_buffer_mut().end_undo_group(grouping);
        let which = self.sel.primary_index().min(out.len() - 1);
        let merged = self.sel.rebuild(out, which);
        self.clamp_cursor();
        self.refresh_goal_column();
        self.say_the_merge(merged);
    }

    /// **把每一段選區的文字輪轉一格**（`A-)` 往後、`A-(` 往前，helix 的
    /// `rotate_selection_contents_*`）。
    ///
    /// Warning: **邊界不動，動的是裝在裏面的字。** `(`/`)` 是換「哪一段是主的」，這一對是
    /// 把甲段的字搬到乙段去。表格裏換兩欄、對話裏換兩個人說的話，都是這一件。
    ///
    /// Warning: **各段長短不一，所以要從後往前換，並且把後面幾段跟着挪**——同
    /// [`Self::edit_each`]。一個撤銷點。
    pub(super) fn rotate_contents(&mut self, forward: bool) {
        if !self.sel.is_plural() {
            self.status = say!("selection.already-one");
            return;
        }
        let rope = self.current_buffer().rope().clone();
        let mut out: Vec<Range> = self.sel.iter().copied().collect();
        let count = out.len();
        let texts: Vec<String> = out
            .iter()
            .map(|one| {
                let (a, b) = self.drawn(*one);
                rope.slice(a..b).chars().collect()
            })
            .collect();
        self.snapshot();
        let grouping = self.current_buffer_mut().begin_undo_group();
        for nth in (0..count).rev() {
            // 往後輪：第 n 段拿的是第 n−1 段的字。
            let from = match forward {
                true => (nth + count - 1) % count,
                false => (nth + 1) % count,
            };
            let text = &texts[from];
            let (a, b) = self.drawn(out[nth]);
            let was = b - a;
            let now = text.chars().count();
            if !self.edit_remove(a..b) || !self.edit_insert(a, text) {
                break;
            }
            out[nth] = self.from_drawn(a, a + now);
            let moved = now as isize - was as isize;
            if moved != 0 {
                for one in out.iter_mut().skip(nth + 1) {
                    one.anchor = (one.anchor as isize + moved).max(0) as usize;
                    one.head = (one.head as isize + moved).max(0) as usize;
                }
            }
        }
        self.current_buffer_mut().end_undo_group(grouping);
        let which = self.sel.primary_index().min(out.len().saturating_sub(1));
        let merged = self.sel.rebuild(out, which);
        self.clamp_cursor();
        self.refresh_goal_column();
        self.say_the_merge(merged);
    }

    /// **`:sort` over several selections** (helix's `sort`): the texts sorted,
    /// the first in order put into the first selection, the next into the
    /// next. The boundaries stay where they are, as [`Self::rotate_contents`]
    /// keeps them; one undo point.
    ///
    /// `n` sorts them by number as it sorts lines; `u` is for lines, and
    /// says so rather than leaving equal selections in place unannounced.
    pub(super) fn sort_selections(&mut self, how: crate::command::SortHow) {
        let rope = self.current_buffer().rope().clone();
        let mut out: Vec<Range> = self.sel.iter().copied().collect();
        let mut texts: Vec<String> = out
            .iter()
            .map(|one| {
                let (a, b) = self.drawn(*one);
                rope.slice(a..b).chars().collect()
            })
            .collect();
        let was = texts.clone();
        if how.unique {
            self.status = say!("edit.sort-unique-needs-lines");
        }
        super::verbs::sort_texts(&mut texts, how);
        if texts == was {
            return;
        }
        self.snapshot();
        let grouping = self.current_buffer_mut().begin_undo_group();
        for nth in (0..out.len()).rev() {
            let (a, b) = self.drawn(out[nth]);
            let now = texts[nth].chars().count();
            if !self.edit_remove(a..b) || !self.edit_insert(a, &texts[nth]) {
                break;
            }
            out[nth] = self.from_drawn(a, a + now);
            let moved = now as isize - (b - a) as isize;
            if moved != 0 {
                for one in out.iter_mut().skip(nth + 1) {
                    one.anchor = (one.anchor as isize + moved).max(0) as usize;
                    one.head = (one.head as isize + moved).max(0) as usize;
                }
            }
        }
        self.current_buffer_mut().end_undo_group(grouping);
        let which = self.sel.primary_index().min(out.len().saturating_sub(1));
        let merged = self.sel.rebuild(out, which);
        self.clamp_cursor();
        self.refresh_goal_column();
        self.say_the_merge(merged);
    }

    /// **只留主選區**（`,`）。
    pub(super) fn keep_primary_selection(&mut self) {
        match self.sel.keep_primary() {
            0 => self.status = say!("selection.already-one"),
            gone => self.murmur(say!("selection.kept-one", gone.to_string())),
        }
    }

    /// **去掉主選區**（`A-,`，helix 的 `remove_primary_selection`）——`,` 的反面。
    ///
    /// 只剩一段的時候什麼都不做並說一句：helix 在那時也不動（它那條規矩是「最後
    /// 一段刪不得」），而一個不說話的鍵看起來就是壞的。
    pub(super) fn remove_primary_selection(&mut self) {
        if !self.sel.is_plural() {
            self.status = say!("selection.already-one");
            return;
        }
        let which = self.sel.primary_index();
        let rest: Vec<_> = self
            .sel
            .iter()
            .enumerate()
            .filter(|&(n, _)| n != which)
            .map(|(_, r)| *r)
            .collect();
        // 下一段接手當主選區，到頭了就回第一段——同 helix。
        let next = which.min(rest.len() - 1);
        self.sel.rebuild(rest, next);
        self.clamp_cursor();
        self.refresh_goal_column();
        // 「只留主選區，去掉 N 處」的反面，說法對稱。
        self.murmur(say!(
            "selection.dropped-the-primary",
            self.sel.len().to_string()
        ));
    }

    /// **合併**（`A--` 全併成一段、`A-_` 只併挨着的那些）。
    ///
    /// helix 的 `merge_selections` / `merge_consecutive_selections`。前者把最前
    /// 和最後兩端拉成一段；後者只把**首尾相接**的併起來，中間隔着字的留着。
    pub(super) fn merge_selections(&mut self, only_touching: bool) {
        if !self.sel.is_plural() {
            self.status = say!("selection.already-one");
            return;
        }
        let was = self.sel.len();
        let ranges: Vec<_> = self.sel.iter().copied().collect();
        let out = match only_touching {
            false => {
                let from = ranges.iter().map(|r| r.span().0).min().unwrap_or(0);
                let to = ranges.iter().map(|r| r.span().1).max().unwrap_or(0);
                vec![crate::selection::Range::new(from, to)]
            }
            true => {
                let mut out: Vec<crate::selection::Range> = Vec::new();
                for one in ranges {
                    let (from, to) = one.span();
                    match out.last_mut() {
                        // 挨着就是「上一段的末尾够得着這一段的開頭」。
                        // Warning: **`+ 1`**。helix 的判準是
                        // `prev.to() == curr.from()`，而它的 `to()` 是半開的；這個
                        // 倉的 `span().1` 是最後那個字符自己，所以「首尾相接」寫
                        // 出來是 `last.span().1 + 1 == from`。少了那個 1，這個謂詞
                        // 只在**已經重疊**時成立——而重疊的 `normalize` 早併掉了，
                        // `A-_` 就成了空操作。
                        Some(last) if last.span().1 + 1 >= from => {
                            let end = last.span().1.max(to);
                            *last = crate::selection::Range::new(last.span().0, end);
                        }
                        _ => out.push(crate::selection::Range::new(from, to)),
                    }
                }
                out
            }
        };
        let left = out.len();
        self.sel.rebuild(out, 0);
        self.clamp_cursor();
        self.refresh_goal_column();
        self.say_the_merge(was - left);
    }

    /// **每一段都轉成正向**（`A-:`，helix 的 `ensure_selections_forward`）：頭在後、
    /// 錨在前。按了一串 `b` 之後整組是反着的，而 `;` 塌向頭那一端——方向這時是
    /// 一件看得見的事。
    pub(super) fn face_them_forward(&mut self) {
        self.sel.map(|one| {
            let (from, to) = one.span();
            crate::selection::Range {
                anchor: from,
                head: to,
                ..one
            }
        });
        self.clamp_cursor();
    }

    /// **合併是靜默地少掉一段，所以要說一句**。
    ///
    /// helix 不說。中文更常撞上：打一個字要按好幾下，相鄰的兩個光標很容易在中途撞到一
    /// 起，而那一刻屏幕上少一個光標、没有任何提示。走 murmur 而不是 status，因為它不該
    /// 擋住鍵位提示。
    pub(super) fn say_the_merge(&mut self, merged: usize) {
        if merged > 0 {
            let left = self.sel.len().to_string();
            self.murmur(say!("selection.merged", merged.to_string(), left));
        }
    }
}

/// **哪些鍵要逐段各做一次**（#405 Phase 1 第四步）。
///
/// Warning: **這是一張明寫的表，不是規則。** 反過來寫（除了這幾個以外全都逐段做）在腦子裏
/// 推一遍就知道不行：`:`、空格選單、`u`、`/`、面板那一族、進插入的那幾個，每一個都是
/// 「整個編輯器做一次」的事，漏一個就是一次很難查的怪象。明寫的表漏掉一個鍵，症狀是那個
/// 鍵只動主選區，看得見、好查。
///
/// Warning: **不收會改文本的鍵。** 編輯會挪動後面每一段的下標，那要走第五步的 `edit_each`
/// （從後往前做，一個撤銷點）。
///
/// Warning: **不收要再等一個鍵的**（`f` `t` `g` `m` `[` `]` `空格` 這些前綴）：真正該逐段做的
/// 是**補上那個字符的時候**，不是按下前綴的時候。那一半見 [`each_selection_key`] 的
/// `Pending` 各臂與 `answer_with_char`。
fn moves_every_selection(key: crate::input::Key) -> bool {
    use crate::input::Key;
    matches!(
        key,
        Key::Char('h' | 'l' | 'j' | 'k')
            | Key::Left
            | Key::Right
            | Key::Up
            | Key::Down
            | Key::Char('w' | 'b' | 'e' | 'W' | 'B' | 'E')
            | Key::Char(';')
            | Key::Alt(';')
            | Key::Char('x' | 'X')
            // Sentences, paragraphs, line ends: helix moves every selection
            // (measured).
            | Key::Char('H' | 'L' | '{' | '}')
            | Key::Home
            | Key::End
            // The flavour's line keys, as `gh` `gs` `gl`.
            | Key::Char('0' | '^' | '$')
    )
}

/// **這一鍵該不該逐段各做一次**——問的是鍵，也是**手上還等着什麽**。
///
/// Warning: **等着一個字符的時候，鍵本身說明不了問題。** 按 `f` 的那一下只是把 `Pending::Find`
/// 立起來，真正的移動發生在補上那個字符的時候，而那個字符可以是任何字——包括 `x`，而 `x`
/// 自己在上面那張表裏。所以先看 `pending`，再看鍵。
pub(super) fn each_selection_key(pending: &super::Pending, key: crate::input::Key) -> bool {
    match pending {
        // `f` `F` `t` `T` 補上的那一個字符：逐段各找各的。
        super::Pending::Find(_) => true,
        // `mi`/`ma` and their object, `mm` (helix's `m` group):
        // each selection takes its own pair, as helix's transform does.
        super::Pending::MatchPair { .. } => true,
        super::Pending::Match => matches!(key, crate::input::Key::Char('m')),
        // Warning: **`g` 那一層只有幾個是移動。** `gf` 開檔、`gd` 看定義、`gw` 撒標籤，每一個
        // 都是「整個編輯器做一次」。逐段做的是**行內**的那三個：到行首、到行首第一個
        // 字、到行尾……
        //
        // **…and `gg`, `ge`, `gj`, `gk`**, though N selections then merge
        // into one. Helix moves every
        // selection to the file's start or end and lets them merge into one
        // (`goto_file_start_impl` transforms each). Merging is helix's answer,
        // so it is ours.
        super::Pending::Goto => {
            matches!(
                key,
                crate::input::Key::Char('h' | 's' | 'l' | 'g' | 'e' | 'j' | 'k')
            )
        }
        // `]f` `]t` `]c` `]p` `]g` and their `[`: helix transforms every
        // selection (`goto_ts_object_impl`, `goto_next_paragraph`,
        // `goto_next_change_impl`). `]d` is a jump to one place and `]m` to
        // one conflict, so they stay single.
        super::Pending::Hop { .. } => {
            matches!(key, crate::input::Key::Char('f' | 't' | 'c' | 'p' | 'g'))
        }
        super::Pending::None => moves_every_selection(key),
        _ => false,
    }
}

/// **哪些鍵要逐段各編輯一次**（#405 Phase 1 第五步）。
///
/// Warning: **進插入模式的那幾個也在裏面**（`i` `a` `I` `A` `o` `O` `c` `A-c`）。它們有的不改
/// 文本（`i` 只是把光標挪到選區開頭），走同一支不虧：文本没動的時候那一趟挪位是零。收進
/// 來的理由是它們要**逐段各進各的插入點**，然後插入模式那一支
/// （[`types_at_every_selection`]）接着把每一個鍵送到 N 處。
///
/// Warning: **`y` 不在，它走 [`Editor::each_selection`]。** 複製不改文本，用不着撤銷點，也
/// 用不着從後往前；要的只是那一支同樣給的 `edit_nth`。派它的那道閘在
/// [`Editor::copies_every_selection`]。
pub(super) fn edits_every_selection(pending: &super::Pending, key: crate::input::Key) -> bool {
    use crate::input::Key;
    match pending {
        // `r` 補上的那一個字符：逐段各換各的。
        super::Pending::Replace => true,
        // `ms`, `md` and the second key of `mr` (helix's `m` group): every selection is wrapped, unwrapped or changed — `md`/`mr`
        // after `every_selection_has_its_own_pair` has said they may.
        super::Pending::Surround => {
            matches!(key, crate::input::Key::Char(_) | crate::input::Key::Enter)
        }
        super::Pending::SurroundOff | super::Pending::SurroundTo(_) => {
            matches!(key, crate::input::Key::Char(_))
        }
        // The Glyph group (`` `u `` `` `s `` …): every selection converted.
        super::Pending::Case => matches!(key, crate::input::Key::Char(_)),
        // **A vim operator's motion, at every cursor**: `dw`, `cw`, `yiw` do
        // not reach the primary alone and leave the others on stale indexes. A count or the first half of a two-key motion only
        // sets the wait again, and does so the same at each.
        super::Pending::VimOperator { .. } => true,
        super::Pending::None => {
            matches!(
            key,
            Key::Char('d') | Key::Alt('d') | Key::Char('p' | 'P')
        // Warning: **not `>` and `<`**: they indent every selection's lines in
        // one pass, each line once (`Editor::indent`).
        // `~`, `J`, `A-J` and `R` change every selection, as helix does
        // (measured).
        ) || matches!(key, Key::Char('~' | 'J' | 'R') | Key::Alt('J'))
            || matches!(
            key,
            Key::Char('i' | 'a' | 'I' | 'A' | 'o' | 'O' | 'c') | Key::Alt('c')
        // `C-a`/`C-x` 給每一段各加各的（#405 Phase 3）。
        ) || matches!(key, Key::Ctrl('a') | Key::Ctrl('x'))
            // The flavour's `D` / `A-D`, as `d` / `A-d`.
            || matches!(key, Key::Char('D') | Key::Alt('D'))
        }
        _ => false,
    }
}

/// **插入模式下，這一鍵要不要在每一段各做一次**（#405 Phase 1 第六步）。
///
/// 會在稿子上留下字的那幾個都要：打字、換行、退格、刪除、`Tab`。
///
/// Warning: **剩下的一次就夠**：`Esc` 是「離開插入模式」，補全單子那一族（`C-n`、`Tab` 在單子
/// 開着的時候）是一張浮在上面的單子，`C-g u` 是撤銷斷點。這些都是整個編輯器做一次的事。
///
/// Warning: **輸入法的 preedit 不在這裏。** 中文碼串還在 IME 手裏的時候一個鍵都不進
/// `on_insert_key`，上屏的那一下纔進來，那時它就是一串
/// 字符，和打拉丁字母走同一條路。**N 個光標同時畫出自己的拼音串**是另一件事，排在
/// Phase 4（§5.13.8 一）。
pub(super) fn types_at_every_selection(key: crate::input::Key) -> bool {
    use crate::input::Key;
    matches!(
        key,
        Key::Char(_) | Key::Enter | Key::Backspace | Key::Delete | Key::Tab
        // Moving and deleting by word or to the line's end, as helix's
        // insert mode does at every cursor (measured).
            | Key::Left
            | Key::Right
            | Key::Up
            | Key::Down
            | Key::Home
            | Key::End
            | Key::Ctrl('w' | 'u' | 'k' | 'h' | 'd')
            | Key::Alt('d')
    )
}

/// How many characters two texts share at the start, and how many at the end
/// after that (never overlapping the start).
fn common_ends(a: &ropey::Rope, b: &ropey::Rope) -> (usize, usize) {
    let start = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let room = a.len_chars().min(b.len_chars()) - start;
    let end = a
        .chars_at(a.len_chars())
        .reversed()
        .zip(b.chars_at(b.len_chars()).reversed())
        .take(room)
        .take_while(|(x, y)| x == y)
        .count();
    (start, end)
}

/// Where `at` lands after `changes` (`(at, removed, inserted)`, in the order
/// made): before a change it stays, after it it moves by the difference,
/// inside what was removed it goes to the change's start.
pub(super) fn through(changes: &[(usize, usize, usize)], mut at: usize) -> usize {
    for &(start, removed, inserted) in changes {
        if at < start {
            continue;
        }
        at = match at >= start + removed {
            true => at - removed + inserted,
            false => start,
        };
    }
    at
}
