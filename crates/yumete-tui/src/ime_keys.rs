use super::*;

/// Whether a key event should drive the editor.
///
/// Presses and **auto-repeat** both do; releases only feed the lone-Shift
/// tracker. The repeat case is the one that matters: under the Kitty keyboard
/// protocol a held key arrives as one `Press` followed by a stream of
/// `Repeat`s, so ignoring `Repeat` makes holding `j` move the cursor exactly
/// once. Terminals without the protocol send plain `Press` events for repeats
/// and were never affected.
pub(crate) fn is_actionable(kind: KeyEventKind) -> bool {
    matches!(kind, KeyEventKind::Press | KeyEventKind::Repeat)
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
pub(crate) fn moves_the_caret(event: &Event, picker_open: bool) -> bool {
    match event {
        Event::Paste(_) => true,
        Event::Mouse(mouse) => {
            !matches!(
                mouse.kind,
                MouseEventKind::ScrollDown | MouseEventKind::ScrollUp | MouseEventKind::Moved
            ) && !picker_open
        }
        _ => false,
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
pub(crate) fn end_the_composition(ime: &mut ImeSession, editor: &mut Editor) {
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
pub(crate) fn ime_handle(
    ime: &mut ImeSession,
    editor: &mut Editor,
    code: KeyCode,
    mods: KeyModifiers,
) -> bool {
    if !ime.is_chinese() {
        // ASCII pass-through: the editor inserts the character normally.
        return false;
    }
    // `C-[` is Esc ([`map_key`]), here as everywhere: it puts a code away.
    let (code, mods) = match code {
        KeyCode::Char('[') if mods.contains(KeyModifiers::CONTROL) => {
            (KeyCode::Esc, KeyModifiers::NONE)
        }
        _ => (code, mods),
    };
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
            KeyCode::Char('c') if mods.contains(KeyModifiers::CONTROL) && on_a_line(editor) => {
                ime.escape()
            }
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
                if mods
                    .intersects(KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META) => {
            }
            KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) => ime.input(c),
            _ => return false,
        }
        let committed = ime.take_committed();
        if !committed.is_empty() {
            editor.insert_committed(&committed);
        }
        return true;
    }
    // **The `:` line's punctuation is its syntax**, 中 or not: `/` `:` `%`
    // `|` `!` `.` go in as they are, and a code in progress is committed
    // first, so `de/` writes `的/`. What the engine keeps here is
    // [`ImeSession::takes_on_a_command_line`]'s to say — the scheme's own
    // code keys, the 快捷符號 lead on an empty buffer, the keys that choose
    // mid-code. A digit mid-code is still a choice (the arms below).
    if editor.mode() == Mode::Command {
        if let KeyCode::Char(c) = code {
            let plain = !mods.intersects(
                KeyModifiers::CONTROL
                    | KeyModifiers::ALT
                    | KeyModifiers::SUPER
                    | KeyModifiers::HYPER
                    | KeyModifiers::META,
            );
            if plain
                && c != ' '
                && !(composing && c.is_ascii_digit())
                && !ime.takes_on_a_command_line(c)
            {
                if composing {
                    ime.space();
                    let committed = ime.take_committed();
                    if !committed.is_empty() {
                        editor.insert_committed(&committed);
                    }
                }
                return false;
            }
        }
    }
    match code {
        KeyCode::Enter if composing => ime.enter(),
        KeyCode::Backspace if composing => {
            ime.backspace();
        }
        KeyCode::Esc if composing => ime.escape(),
        // **On a prompt line `C-c` is `Esc` while a code is in progress**: it
        // puts the code away, and only the next press does what `C-c` does
        // there — leaves the line, or, on a picker list's filter line, goes
        // back to the list. Passed through, the line would go with the code
        // still in the engine.
        KeyCode::Char('c')
            if composing && mods.contains(KeyModifiers::CONTROL) && on_a_line(editor) =>
        {
            ime.escape()
        }
        // **…and no other chord gets past a code on a line**: `C-w` `C-u`
        // `C-k` would cut the line, `C-a` `C-e` move its caret, `C-p` `C-n`
        // put another line from the history in its place, `C-r` put a
        // register in — each under a code that is still in the engine and
        // would then be committed into a line it was not typed for. The
        // same reason the arrows are kept below.
        KeyCode::Char(_)
            if composing && mods.contains(KeyModifiers::CONTROL) && on_a_line(editor) => {}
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

/// **A prompt line**: the `:`, `::`, `/` and reading lines, a value typed
/// on the command row, and a picker list's filter line — one line of text
/// with an Esc that closes it. A picker's own box and a panel's field are
/// not: `C-c` keeps what it does there.
fn on_a_line(editor: &Editor) -> bool {
    editor.mode().types_into_command_line() || editor.picker_box_is_a_search()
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
pub(crate) enum CandidateStep {
    Next,
    Previous,
    NextPage,
    PreviousPage,
}

pub(crate) fn candidate_step(
    editor: &Editor,
    ime: &ImeSession,
    code: KeyCode,
) -> Option<CandidateStep> {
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
/// 「打字要用的那幾個鍵」的話，真正的 `ime_handle` 一直在長，兩邊就分岔——離屏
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
pub(crate) fn terminal_key(key: Key) -> (KeyCode, KeyModifiers) {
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
pub(crate) fn map_key(code: KeyCode, modifiers: KeyModifiers) -> Option<Key> {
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
