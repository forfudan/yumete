use super::*;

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
pub(crate) fn composes_here(editor: &Editor) -> bool {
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
pub(crate) fn answers_the_language(tag: &str) -> bool {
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
pub(crate) struct Borrow {
    owed: Option<bool>,
}

/// What the engine is owed on a change of mode.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct AtTheDoor {
    /// End a composition that the new line has no way to finish.
    pub(crate) escape: bool,
    /// Flip 中/英.
    pub(crate) toggle: bool,
}

impl Borrow {
    /// `crossing_into`, the mode alone saying whether the line opens in 英.
    #[cfg(test)]
    pub(crate) fn crossing(&mut self, was: Option<Mode>, now: Mode, chinese: bool) -> AtTheDoor {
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
    pub(crate) fn crossing_into(&mut self, was: Option<Mode>, now: Mode, english: bool, chinese: bool) -> AtTheDoor {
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
    pub(crate) fn answered_in(&mut self, mode: Mode) {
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
    pub(crate) fn settled(&mut self) {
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
pub(crate) fn answer_a_shift_tap(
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
pub(crate) fn route_a_shift_tap(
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

/// The key that stands in for a lone-Shift tap on a terminal that cannot report
/// one (#339), as `[editor] language_key` names it.
///
/// `C-<char>`, `A-<char>`, `F1`…`F12`, `off`. Anything else is `None` — a
/// misspelt key is no key, and the start-up line says which key there is.
pub(crate) fn language_key(config: &Config) -> Option<(KeyCode, KeyModifiers)> {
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
pub(crate) fn is_language_key(want: (KeyCode, KeyModifiers), code: KeyCode, mods: KeyModifiers) -> bool {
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
pub(crate) enum ShiftResult {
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
pub(crate) struct ShiftTap(ModifierTap);

impl ShiftTap {
    pub(crate) fn update(&mut self, key: &KeyEvent) -> ShiftResult {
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
    pub(crate) fn reset(&mut self) {
        self.0.reset();
    }
}

/// Apply a held Shift to a lowercase letter, so `Shift+a` is `A` regardless of
/// how the keyboard protocol reports it (the enhanced protocol may deliver the
/// base key plus a Shift modifier).
pub(crate) fn normalize_shift(code: KeyCode, mods: KeyModifiers) -> (KeyCode, KeyModifiers) {
    if let KeyCode::Char(c) = code {
        if mods.contains(KeyModifiers::SHIFT) && c.is_ascii_lowercase() {
            return (KeyCode::Char(c.to_ascii_uppercase()), mods);
        }
    }
    (code, mods)
}

/// The 中/英 indicator, or empty when the IME is not engaged in this mode.
///
/// It has to show in a `/` prompt as much as in Insert: the whole point of
/// composing there is that the pattern is Chinese, and without the tag there is
/// no way to tell why letters are or are not turning into 漢字.
pub(crate) fn language_tag(editor: &Editor, ime: &ImeSession) -> String {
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
pub(crate) fn standing_language_tag(ime: &ImeSession) -> String {
    if !ime.available() || !ime.engaged() {
        return String::new();
    }
    if ime.is_chinese() {
        say!("ime.chinese-tag", ime.scheme_name())
    } else {
        "[ABC]".to_string()
    }
}
