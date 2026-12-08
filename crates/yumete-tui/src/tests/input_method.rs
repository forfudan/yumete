//! The input method outside its panel: composing in prompts and modes,
//! committing, the language tag and its borrowing, the shift tap and how keys
//! reach the editor.

use super::*;

/// **The name `a` and `r` ask for over a picker's list composes**:
/// the list walks with letters, the line opened over it is typed into.
#[test]
fn the_name_line_over_a_pickers_list_composes() {
    let dir = std::env::temp_dir().join(format!("yumete-tui-name-line-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.set_working_dir(&dir);
    ed.open_file(dir.join("a.txt")).unwrap();
    ed.set_picker_browse(true);
    for c in " e".chars() {
        ed.on_key(Key::Char(c));
    }
    assert!(!composes_here(&ed), "the list walks with letters");
    ed.on_key(Key::Char('a'));
    assert!(
        composes_here(&ed),
        "the name of a new entry takes the input method"
    );
    ed.on_key(Key::Esc);
    assert!(!composes_here(&ed), "back on the list");
    ed.on_key(Key::Char('G'));
    ed.on_key(Key::Char('r'));
    assert!(composes_here(&ed), "so does the new name of an entry");
    ed.on_key(Key::Esc);
    let _ = std::fs::remove_dir_all(&dir);
}

/// **What the input method commits in Normal mode is in the macro**, the
/// keys routed as the loop routes them: vim's `f`, `t` and `r` with a
/// character typed through the input method, recorded with `qa` and
/// played back with `@a`, do on the next place what they did on the first.
#[test]
fn a_macro_replays_what_the_input_method_committed_in_normal_mode() {
    let run = |text: &str, keys: &str| {
        let mut ed = Editor::new();
        ed.execute(":keymap vim").unwrap();
        ed.replace_everything(text);
        let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "di 地\nxr 玄\n");
        for c in keys.chars() {
            let (code, key) = match c {
                '⎋' => (KeyCode::Esc, Key::Esc),
                c => (KeyCode::Char(c), Key::Char(c)),
            };
            if !(composes_here(&ed) && ime_handle(&mut ime, &mut ed, code, KeyModifiers::NONE)) {
                ed.on_key(key);
            }
        }
        (ed.current_buffer().text().to_string(), ed.cursor())
    };
    assert_eq!(
        run("天地天地天地\n", "qafdi q@a").1,
        3,
        "`f` finds the next 地"
    );
    assert_eq!(
        run("天地天地天地\n", "qatdi lq@a").1,
        3,
        "`t` stops short of the next 地"
    );
    assert_eq!(
        run("天地\n天地\n", "qarxr jq@a").0,
        "玄地\n玄地\n",
        "`r` writes 玄 again"
    );
}

#[test]
fn the_caret_lands_past_the_candidate_it_typed() {
    let mut editor = editor_with("春夏秋冬");
    editor.set_candidate(vec![(0, 2, "候補".to_string())]);
    let mut config = Config::default();
    config.editor.line_numbers = LineNumbers::None;
    editor.set_line_numbers_baseline(yumete_core::editor::LineNumbers::None);
    config.editor.show_segmentation = false;
    editor.set_wrap_width(20);
    // On 秋 — which is drawn four cells further right than the file alone
    // would put it, and the caret has to be there and not on 候.
    editor.on_key(Key::Char('l'));
    editor.on_key(Key::Char('l'));
    let (_, at) = render_caret(&editor, &config, 20, 4);
    assert_eq!(at.map(|p| p.x), Some(8));
}

/// **A click does not carry a half-typed word into another file** (#336).
///
/// `Event::Mouse` and `Event::Paste` are siblings of `Event::Key` and never
/// asked whether the IME was mid-word. Type half a 拆分, click another tab,
/// and the preedit was still alive — redrawn at the caret of the **new**
/// file, where the next space committed it. A few characters of somebody
/// else's chapter, and nothing said so.
#[test]
fn ending_a_composition_leaves_nothing_behind_to_land_elsewhere() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime.input('b');
    assert!(ime.is_composing(), "the fixture composes");

    end_the_composition(&mut ime, &mut editor);
    assert!(!ime.is_composing(), "nothing is left in flight");
    // Discarded, not committed: half a code has not chosen a character, and
    // guessing one would be putting a word in the writer's mouth.
    assert_eq!(editor.current_buffer().text(), "", "and nothing was typed");
    assert_eq!(ime.display_buffer(), "", "no preedit to redraw anywhere");

    // Idempotent, because the guard runs on every click and most clicks
    // arrive with nothing in flight.
    end_the_composition(&mut ime, &mut editor);
    assert_eq!(editor.current_buffer().text(), "");
}

#[test]
fn the_commit_method_says_which_one_is_answering() {
    // `:yume-commit` with nothing after it is the question (Feature #209).
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    let said = commit_method(&mut ime, "");
    assert!(said.contains("延遲"), "{said}");
    let said = commit_method(&mut ime, "unique");
    assert!(said.contains("唯一"), "{said}");
    assert_eq!(ime.commit_strategy(), CommitStrategy::Unique);
    // A word it cannot read names the three rather than picking one.
    let said = commit_method(&mut ime, "slow");
    assert!(said.contains("slow") && said.contains("fluency"), "{said}");
    assert_eq!(ime.commit_strategy(), CommitStrategy::Unique, "unchanged");
    // …and `:yume` itself says which one is answering, beside the 方案 and
    // the 碼表 — the question a writer asks is 「what is it doing」.
    let said = switch_scheme(&mut ime, "?", &Config::default());
    assert!(said.contains("上屏 唯一"), "{said}");
}

/// **`:yume-commit default` 撥掉覆蓋**。
///
/// 另三個詞都是一個具體的方式；配置檔不寫 `[ime] commit` 那一格的意思
/// （「這個方案自己說了算」）要在命令行上也說得出，撥過一次纔回得去。
#[test]
fn the_commit_method_can_be_handed_back_to_the_scheme() {
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    let scheme_says = ime.commit_strategy();
    commit_method(&mut ime, "fluency");
    assert_eq!(ime.commit_strategy(), CommitStrategy::Fluency);
    let said = commit_method(&mut ime, "default");
    assert_eq!(ime.commit_strategy(), scheme_says, "{said}");
    // 報的是方案自己答的那一個，不是「預設」——報「預設」等於什麼都沒說。
    assert!(said.contains(&commit_name(scheme_says)), "{said}");
    // 打錯的字照舊是打錯的字，而名單上多了一個。
    let said = commit_method(&mut ime, "defualt");
    assert!(
        said.contains("defualt") && said.contains("default"),
        "{said}"
    );
}

/// **字集過濾、排序、整句字集軌**: each is set, says what it
/// is now in Yume's words, and refuses a word yume does not have.
#[test]
fn the_charset_dials_say_what_they_are() {
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    assert_eq!(*ime.charsets(), yumete_ime::Charsets::default());
    let said = charset_method(&mut ime, "tonggui");
    assert_eq!(
        ime.charsets().filter,
        yumete_ime::CharsetFilterMode::Tonggui
    );
    assert!(said.contains(&say!("ime.charset.tonggui")), "{said}");
    let said = charset_sort_method(&mut ime, "harmonic");
    assert_eq!(ime.charsets().sort, yumete_ime::CharsetSortMode::Harmonic);
    assert!(said.contains(&say!("ime.sort.harmonic")), "{said}");
    // One lane first; the others keep their order.
    let said = lanes_method(&mut ime, "tai");
    assert_eq!(ime.charsets().lanes, ["tai", "tonggui", "tongfan"]);
    assert!(said.contains(&say!("ime.lane.first")), "{said}");
    lanes_method(&mut ime, "default");
    assert_eq!(ime.charsets().lanes, ["tonggui", "tongfan", "tai"]);
    // A word yume does not have changes nothing.
    let said = charset_method(&mut ime, "custom");
    assert!(said.contains("custom"), "{said}");
    assert_eq!(
        ime.charsets().filter,
        yumete_ime::CharsetFilterMode::Tonggui
    );
    // A new scheme keeps them: the session re-applies them to its engine.
    ime.set_scheme(Scheme::XINGCHEN);
    assert_eq!(
        ime.charsets().filter,
        yumete_ime::CharsetFilterMode::Tonggui
    );
}

/// **單字派**: bare steps the copy for the 上屏方式 in force in Yume's
/// order and says the copy and the value in Yume's words; a word sets it;
/// `:yume-which` shows it; 拼音 says it changes nothing there.
#[test]
fn single_char_steps_and_says_yumes_names() {
    use yumete_ime::SingleCharMode as M;
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    let said = single_char_method(&mut ime, "next");
    assert_eq!(ime.single_chars().char_by_char, M::Primary);
    assert!(said.contains(&say!("ime.single-char.primary")), "{said}");
    assert!(said.contains(&say!("ime.single-char.copy.char")), "{said}");
    single_char_method(&mut ime, "next");
    assert_eq!(ime.single_chars().char_by_char, M::Strict);
    single_char_method(&mut ime, "next");
    assert_eq!(ime.single_chars().char_by_char, M::Both);
    // Under 整句 the other copy moves, and the line says which.
    commit_method(&mut ime, "fluency");
    let said = single_char_method(&mut ime, "both");
    assert_eq!(ime.single_chars().sentence, M::Both);
    assert_eq!(ime.single_chars().char_by_char, M::Both);
    assert!(
        said.contains(&say!("ime.single-char.copy.sentence")),
        "{said}"
    );
    let said = single_char_method(&mut ime, "");
    assert!(said.contains(&say!("ime.single-char.both")), "{said}");
    let said = single_char_method(&mut ime, "words");
    assert!(said.contains("words"), "{said}");
    let said = switch_scheme(&mut ime, "?", &Config::default());
    assert!(
        said.contains(&say!("ime.single-char-state", say!("ime.single-char.both"))),
        "{said}"
    );
    // 拼音 does not filter: set all the same, and said so.
    let mut pinyin = ImeSession::from_table_text(Scheme::PINYIN, "a 啊\n");
    let said = single_char_method(&mut pinyin, "strict");
    assert!(said.contains(pinyin.scheme_name()), "{said}");
    assert_eq!(said, say!("ime.single-char-inert", pinyin.scheme_name()));
    let said = switch_scheme(&mut pinyin, "?", &Config::default());
    assert!(!said.contains(&say!("ime.single-char.strict")), "{said}");
}

/// **`!` 後面跟得了一個方案名**：二進制裏不止一張表，`! xingchen`
/// 是走到星陳那一張的辦法。
#[test]
fn the_bang_takes_a_scheme_name() {
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    let config = Config::default();
    // 寫錯的方案名給的是方案清單，和不帶 `!` 的那條路一個字不差——同一支
    // `no_such_scheme`。
    let said = switch_scheme(&mut ime, "!nosuch", &config);
    assert!(
        said.contains("nosuch") && said.contains("xingchen"),
        "{said}"
    );
    assert_eq!(ime.scheme(), Scheme::LINGMING, "沒換成半個方案");
    // 帶不帶表是編譯時決定的，所以斷言跟着二進制走：有表就該真換過去，沒
    // 表就該照實說這個二進制不帶。
    for (tag, want) in [("!", Scheme::LINGMING), ("! xingchen", Scheme::XINGCHEN)] {
        let said = switch_scheme(&mut ime, tag, &config);
        match ImeSession::builtin(want).is_some() {
            true => {
                assert_eq!(ime.scheme(), want, "{tag}: {said}");
                assert!(
                    said.contains(&say!("ime.builtin-scheme", ime.scheme_name())),
                    "{tag}: {said}"
                );
            }
            false => assert!(
                said.contains(&say!("ime.no-builtin-table")),
                "{tag}: {said}"
            ),
        }
    }
}

/// **正在打的那一段那一格，也有設置、命令和問句**。
#[test]
fn the_preedit_says_where_it_is_writing() {
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    let said = inline_preedit_method(&mut ime, "");
    assert!(said.contains(&say!("inline-preedit.name.off")), "{said}");
    let said = inline_preedit_method(&mut ime, "preview");
    assert!(
        said.contains(&say!("inline-preedit.name.preview")),
        "{said}"
    );
    assert_eq!(ime.inline_preedit(), InlinePreedit::Preview);
    let said = switch_scheme(&mut ime, "?", &Config::default());
    assert!(
        said.contains(&say!(
            "scheme.preedit-is",
            say!("inline-preedit.name.preview")
        )),
        "{said}"
    );
    // 面板那一格沒被動過——這正是分成兩格的意思。
    assert_eq!(ime.panel_display(), PanelDisplay::Box);
    let said = inline_preedit_method(&mut ime, "inline");
    assert!(
        said.contains("inline") && said.contains("composition"),
        "{said}"
    );
    assert_eq!(ime.inline_preedit(), InlinePreedit::Preview, "unchanged");
}

#[test]
fn the_ime_composes_into_a_search_prompt() {
    let mut editor = editor_with("春江潮水連海平");
    editor.on_key(Key::Char('/'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");

    // Letters typed at a `/` prompt compose instead of landing literally.
    assert!(ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char('b'),
        KeyModifiers::NONE
    ));
    assert!(ime.is_composing());
    assert_eq!(editor.prompt(), Some(("/", "")), "nothing committed yet");

    // …and the committed candidate lands in the pattern, not the buffer.
    assert!(ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char(' '),
        KeyModifiers::NONE
    ));
    assert_eq!(editor.prompt(), Some(("/", "吧")));
    assert_eq!(editor.current_buffer().text(), "春江潮水連海平");
}

#[test]
fn the_prompt_shows_the_preedit_and_the_language_tag() {
    let mut editor = editor_with("春江潮水");
    editor.on_key(Key::Char('/'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧\n");
    ime.input('b');
    let config = Config::default();
    let buffer = render_with(&editor, &config, &ime, 60, 8);

    let status: String = (0..buffer.area.width)
        .map(|x| buffer[(x, buffer.area.height - 1)].symbol())
        .collect();
    // **`搜索:` now, not `/`** (#505) — the prompt says the word the way
    // helix's does; `/` is still the key that opens it.
    let label = yumete_core::messages::say("ui.prompt-search", &[]);
    // Spaces out, because a 漢字 leaves its continuation cell blank in the
    // test backend and the label is two of them.
    // Spaces out, because a 漢字 leaves its continuation cell blank in the
    // test backend and the label is two of them — **and the label ends in a
    // space of its own** (#505), so that `搜索:` and a typed `:s` do not run
    // together.
    assert!(
        status.replace(' ', "").starts_with(&label.replace(' ', "")),
        "the prompt says its name: {status:?}"
    );
    assert!(
        status
            .replace(' ', "")
            .contains(&format!("{}b", label.trim_end())),
        "preedit missing: {status:?}"
    );
    assert!(status.contains("[中"), "language tag missing: {status:?}");
}

/// `:yume` (on) is an answer about the language, and the loop must see it
/// as one (#412).
///
/// It asked for `+` and `-` — the spelling from before there were three
/// answers to give (#290) — and nothing has sent either since. So this
/// runs the commands and reads what the core really puts on the channel.
/// #341: 讀盤之前先畫一句，而問狀態、調設定、交還鍵盤都不讀盤。
#[test]
fn only_the_requests_that_read_a_table_say_they_are_loading() {
    let none = ImeSession::empty(Scheme::LINGMING);
    let loaded = ImeSession::from_table_text(Scheme::LINGMING, "a 啊\n");
    // 換方案、指一個檔、要系統那份、要出廠那份——手上有沒有碼表都要讀盤。
    for tag in ["", "lingming", "=~/my.txt", "~", "!"] {
        assert!(loading_the_table(tag, &none), "{tag:?}");
        assert!(loading_the_table(tag, &loaded), "{tag:?}");
    }
    for tag in ["?", "commit:unique", "panel:bare", "lang:abc", "lang:off"] {
        assert!(!loading_the_table(tag, &none), "{tag:?}");
    }
    // 開始打中文只在手上還沒有碼表的那一次讀盤。
    assert!(loading_the_table("lang:chinese", &none));
    assert!(!loading_the_table("lang:chinese", &loaded));
}

#[test]
fn the_language_requests_are_spelled_the_way_the_loop_reads_them() {
    let mut editor = Editor::new();
    // `:yume` is a plain toggle and sends what `空格 空格`
    // sends, `lang:toggle`.
    editor.execute("yume").unwrap();
    let tag = editor
        .take_scheme_request()
        .expect("yume asked the front end nothing");
    assert_eq!(tag, "lang:toggle");
    assert!(answers_the_language(&tag), "yume sent {tag:?}");
    assert!(
        answers_the_language("lang:toggle"),
        "`空格 空格` 發的那一個"
    );
    // …and the requests about the 碼表 are not answers about the
    // language: putting the borrow back after one of those is right.
    for line in ["yume-scheme", "yume-panel", "yume-commit"] {
        editor.execute(line).unwrap();
        if let Some(tag) = editor.take_scheme_request() {
            assert!(!answers_the_language(&tag), "{line} sent {tag:?}");
        }
    }
}

/// A prompt is left in the language it was handed, whichever prompt it is.
///
/// No list of which modes count is written out here: such a list said
/// `:` and `::` (#340), and `/` neither ended the composition on the way
/// in nor gave anything back on the way out.
#[test]
fn every_prompt_borrows_the_language_and_gives_it_back() {
    for prompt in [
        Mode::Command,
        Mode::Lookfor,
        Mode::Search,
        Mode::Ruby,
        Mode::Picker,
    ] {
        // Out of 中文 Insert and into the prompt: the composition is
        // ended either way, and only `:` and `::` force 英.
        let mut borrow = Borrow::default();
        let door = borrow.crossing(Some(Mode::Insert), prompt, true);
        assert!(door.escape, "{prompt:?} has nothing to finish it with");
        assert_eq!(
            door.toggle,
            prompt.prompt_opens_in_english(),
            "{prompt:?} forcing 英"
        );
        // …and back out, into whatever the prompt left the engine in.
        let chinese = !door.toggle;
        let back = borrow.crossing(Some(prompt), Mode::Insert, chinese);
        assert!(!back.escape, "nothing to end on the way back");
        assert_eq!(back.toggle, !chinese, "{prompt:?} owes 中 back");
        assert_eq!(
            borrow.crossing(Some(Mode::Insert), Mode::Normal, true),
            AtTheDoor::default(),
            "and owes nothing twice"
        );
    }
}

/// `:` and `::` are one prompt: stepping between them is not leaving.
#[test]
fn the_command_line_and_its_lookup_are_one_prompt() {
    let mut borrow = Borrow::default();
    assert!(
        borrow
            .crossing(Some(Mode::Insert), Mode::Command, true)
            .toggle
    );
    let across = borrow.crossing(Some(Mode::Command), Mode::Lookfor, false);
    assert_eq!(across, AtTheDoor::default(), "not a door at all");
    let out = borrow.crossing(Some(Mode::Lookfor), Mode::Normal, false);
    assert!(out.toggle, "中 was Insert's and comes back at the end");
}

/// A lone-Shift tap **on a prompt** changes that one line (#338).
///
/// Repro: write English in Insert, `:`, `e `, tap Shift, `第三章.md`,
/// Enter — and Insert came out speaking 中文, because the tap had thrown
/// away the way back.
#[test]
fn a_tap_on_the_command_line_does_not_end_the_borrow() {
    let mut borrow = Borrow::default();
    // 英 Insert opens `:` — nothing to force, it is already 英.
    assert!(
        !borrow
            .crossing(Some(Mode::Insert), Mode::Command, false)
            .toggle
    );
    // The tap that turns the file name 中文 is about this line only.
    borrow.answered_in(Mode::Command);
    let out = borrow.crossing(Some(Mode::Command), Mode::Insert, true);
    assert!(out.toggle, "英 is what Insert lent and what it gets back");
    // The same tap in Insert *is* the answer, and settles the debt.
    let mut borrow = Borrow::default();
    borrow.crossing(Some(Mode::Insert), Mode::Command, false);
    borrow.answered_in(Mode::Insert);
    assert_eq!(
        borrow.crossing(Some(Mode::Command), Mode::Insert, true),
        AtTheDoor::default(),
        "nothing owed"
    );
}

/// Modes that are typed into compose — the `:` line among them, once a tap
/// has turned it 中; Normal must not, or `/` itself would be swallowed by
/// the IME.
#[test]
fn only_prose_modes_compose() {
    assert!(Mode::Insert.composes());
    assert!(Mode::Search.composes());
    assert!(Mode::Ruby.composes());
    assert!(Mode::Command.composes());
    assert!(!Mode::Normal.composes());
}

/// Normal mode is not prose — except for the character `f`、`r`、`ms`、
/// `mr` are waiting for (§5.2.3 ②, #414), which in a Chinese manuscript is
/// 中文 and needs the engine. Every gate in this file asks `composes_here`,
/// so this one answer opens the preedit, the panel and the lone-Shift tap
/// at once.
///
/// Warning: **`mi`/`ma` 在下面那一列，不在上面那一列。** 它們等的是**物件的名字**
/// （`mik` 的 `k` 是「標記」），不是要寫進稿子的字——打 `mam`，最後一個 `m`
/// 不許變成輸入法候選框。vim 的 `di`/`da` 是同一個理由。全角括號不靠輸入法：
/// `ma[` 自己就認得「」。
#[test]
fn a_key_waiting_for_a_character_composes_in_normal_mode() {
    let mut editor = Editor::new();
    assert!(!composes_here(&editor), "Normal mode is keys, not text");
    editor.on_key(Key::Char('r'));
    assert!(composes_here(&editor), "`r` is waiting for a character");
    editor.on_key(Key::Esc);
    assert!(!composes_here(&editor), "and it stops when `r` is answered");
    // The ones that could not do this before #414.
    for keys in [&["f"][..], &["F"], &["m", "s"], &["m", "r"]] {
        let mut editor = Editor::new();
        for key in keys {
            editor.on_key(Key::Char(key.chars().next().unwrap()));
        }
        assert!(
            composes_here(&editor),
            "`{}` is waiting for a character of the manuscript",
            keys.concat()
        );
    }
    // …while the keys waiting for the *name* of something are still keys.
    // `mi`/`ma` are in this list, not the one above: what follows them is
    // `w`、`p`、`s`、`m` or a bracket — a name, which the engine would eat.
    for keys in [
        &["\""][..],
        &["m"],
        &["Z"],
        &["z"],
        &["g"],
        &[" "],
        &["m", "i"],
        &["m", "a"],
    ] {
        let mut editor = Editor::new();
        for key in keys {
            editor.on_key(Key::Char(key.chars().next().unwrap()));
        }
        assert!(
            !composes_here(&editor),
            "`{}` is waiting for a letter that names a command",
            keys.concat()
        );
    }
}

/// **One seat at the editor, the keys sent the way the loop sends them**:
/// each to the input method first (`offline_ime_key`, the gate and the
/// dispatch the loop runs), then to the editor if it was not taken; the
/// emptied `:` line asked after it, and the door of a prompt crossed when
/// the mode changes — the loop's own functions, in the loop's order.
struct Seat {
    ed: Editor,
    ime: ImeSession,
    borrow: Borrow,
    mode: Mode,
}

impl Seat {
    /// A page with `text` on it in Normal mode, and 靈明 in 中 with `table`.
    fn new(text: &str, table: &str) -> Seat {
        let ed = editor_with(text);
        let mode = ed.mode();
        Seat {
            ed,
            ime: ImeSession::from_table_text(Scheme::LINGMING, table),
            borrow: Borrow::default(),
            mode,
        }
    }

    fn key(&mut self, key: Key) {
        let held = command_line_holds_text(&self.ed);
        if !offline_ime_key(&mut self.ime, &mut self.ed, key) {
            self.ed.on_key(key);
        }
        english_again_when_emptied(&mut self.ime, &self.ed, held);
        let now = self.ed.mode();
        if now != self.mode {
            let english = self.ed.prompt_opens_in_english();
            through_the_door(
                &mut self.borrow,
                &mut self.ime,
                Some(self.mode),
                now,
                english,
            );
            self.mode = now;
        }
    }

    /// Keys written as text: `⏎` Enter, `⎋` Esc, `⌫` Backspace, `←` and
    /// `→`, `⇥` Tab, `⇧` a lone Shift tap, `^x` Control-x.
    fn keys(&mut self, keys: &str) {
        let mut chars = keys.chars();
        while let Some(c) = chars.next() {
            let key = match c {
                '⏎' => Key::Enter,
                '⎋' => Key::Esc,
                '⌫' => Key::Backspace,
                '←' => Key::Left,
                '→' => Key::Right,
                '⇥' => Key::Tab,
                '⇧' => {
                    self.tap();
                    continue;
                }
                '^' => Key::Ctrl(chars.next().expect("a key after ^")),
                c => Key::Char(c),
            };
            self.key(key);
        }
    }

    fn tap(&mut self) {
        answer_a_shift_tap(
            &mut self.ime,
            &mut self.ed,
            &mut self.borrow,
            FuncKey::ShiftL,
            false,
        );
    }

    fn line(&self) -> &str {
        self.ed.command_line()
    }
}

/// **The `:` line composes once Shift has turned it 中**, the whole of it:
/// it opens in 英, a tap turns that one line 中, and leaving it hands Insert
/// back the language Insert lent.
#[test]
fn the_command_line_composes_after_a_shift_tap() {
    let mut seat = Seat::new("天\n", "de 的\nmo 墨\n");
    seat.keys(":");
    assert!(!seat.ime.is_chinese(), "the line opens in 英");
    seat.keys("theme ");
    assert_eq!(seat.line(), "theme ", "letters are letters until the tap");
    assert!(!seat.ime.is_composing());
    seat.keys("⇧mo ");
    assert_eq!(seat.line(), "theme 墨", "after the tap they compose");
    // No part of the line is left out: the caret walked back onto the
    // command's name composes there too.
    for _ in 0..seat.line().chars().count() {
        seat.key(Key::Left);
        assert!(composes_here(&seat.ed), "at {}", seat.ed.prompt_caret());
    }
    // Turned 英 again on the line, and left: the page lent 中 and has it back.
    seat.keys("⇧⎋");
    assert_eq!(seat.ed.mode(), Mode::Normal);
    assert!(seat.ime.is_chinese(), "the page lent 中 and has it back");
    // A second `:` on an empty line is still 命令搜索, opened as before.
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys("::");
    assert_eq!(seat.ed.mode(), Mode::Lookfor);
    assert!(composes_here(&seat.ed), "命令搜索 is asked in 中文");
}

/// **The system's input method is told nothing while the caret walks the
/// `:` line**: the keys there are yumete's from `:` to Enter, so the answer
/// the loop gives `SystemIme::want` is the same at every step of `←`, with
/// yume holding the keys or not, and the line 中 or 英.
#[test]
fn the_system_input_method_is_never_signalled_on_the_command_line() {
    let mut seat = Seat::new("天\n", "di 第\nsj 三\njh 章\n");
    seat.keys(":o ⇧di sj jh ⇧.md");
    assert_eq!(seat.line(), "o 第三章.md");
    let wanted = |seat: &Seat| {
        (
            keys_are_yumetes(&seat.ed),
            system_ime_aside(&seat.ed, false, true),
            system_ime_aside(&seat.ed, false, false),
        )
    };
    let first = wanted(&seat);
    assert_eq!(first, (true, true, true), "aside, whoever holds the keys");
    for chinese in [false, true] {
        if seat.ime.is_chinese() != chinese {
            seat.tap();
        }
        seat.key(Key::End);
        for _ in 0..=seat.line().chars().count() {
            assert_eq!(
                wanted(&seat),
                first,
                "caret at {} ({})",
                seat.ed.prompt_caret(),
                if chinese { "中" } else { "英" }
            );
            seat.key(Key::Left);
        }
    }
}

/// **Without yume the `:` line still moves the system's input method
/// aside**, and the `/` line still lets it type: `:w` cannot have its `w`
/// composed by somebody else, and a search for 「第三章」 needs it.
#[test]
fn with_yume_off_the_command_line_is_aside_and_the_search_line_is_not() {
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.ime.set_engaged(false);
    seat.keys(":");
    assert!(system_ime_aside(
        &seat.ed,
        false,
        seat.ime.holding_the_keys()
    ));
    seat.keys("⎋/");
    assert_eq!(seat.ed.mode(), Mode::Search);
    assert!(!system_ime_aside(
        &seat.ed,
        false,
        seat.ime.holding_the_keys()
    ));
}

/// **The `:` line's punctuation is ASCII in 中**: it is the syntax of the
/// line. A code in progress is committed before it (`de/` → `的/`), the
/// 快捷符號 lead still opens its table (`;,` → `，`), and `:` on an empty
/// line still goes to `::`.
#[test]
fn punctuation_on_the_command_line_is_its_syntax() {
    let mut seat = Seat::new("天\n", "de 的\ndi 地\n");
    seat.keys(":%s/⇧de/di/⇧g");
    assert_eq!(seat.line(), "%s/的/地/g");
    assert!(!seat.ime.is_composing());
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys(":s/⇧de ;,");
    assert_eq!(seat.line(), "s/的，", "`;,` is 「，」 after a commit");
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys(":⇧;,");
    assert_eq!(seat.line(), "，", "`;` opens 快捷符號 on an empty buffer");
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys(":⇧");
    assert!(seat.ime.is_chinese());
    seat.keys(":");
    assert_eq!(seat.ed.mode(), Mode::Lookfor, "`::`, not `：`");
    assert_eq!(seat.line(), "");
}

/// **Enter, Esc and `C-c` on a half-typed code**: Enter puts the raw code
/// on the line and runs nothing; Esc and `C-c` put the code away and leave
/// the line open, and only the next Esc closes it.
#[test]
fn a_half_typed_code_on_the_command_line_is_put_away_first() {
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys(":s/⇧de⏎");
    assert_eq!(seat.ed.mode(), Mode::Command, "the line did not run");
    assert_eq!(seat.line(), "s/de");
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys(":s/⇧de⎋");
    assert_eq!(seat.ed.mode(), Mode::Command);
    assert_eq!(seat.line(), "s/");
    assert!(!seat.ime.is_composing());
    seat.keys("⎋");
    assert_eq!(seat.ed.mode(), Mode::Normal, "the second Esc closes");
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys(":s/⇧de^c");
    assert_eq!(seat.ed.mode(), Mode::Command);
    assert_eq!(seat.line(), "s/");
    assert!(!seat.ime.is_composing());
    // …on every prompt line: `/` too.
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys("/de^c");
    assert_eq!(seat.ed.mode(), Mode::Search);
    assert!(!seat.ime.is_composing());
}

/// **No chord gets past a code on the line**: `C-u` `C-w` `C-k` would cut
/// the line, `C-a` `C-e` move its caret, `C-p` `C-n` walk the history and
/// `C-r` put a register in — under a code that would then be committed
/// into a line it was not typed for.
#[test]
fn chords_are_swallowed_while_a_code_is_typed_on_the_command_line() {
    for chord in ['u', 'w', 'k', 'a', 'e', 'p', 'n', 'r'] {
        let mut seat = Seat::new("天\n", "de 的\n");
        seat.keys(":abc⏎:abc ⇧de");
        seat.key(Key::Ctrl(chord));
        assert_eq!(seat.line(), "abc ", "C-{chord} left the line alone");
        assert_eq!(seat.ed.prompt_caret(), 4, "C-{chord} left the caret alone");
        assert!(
            seat.ime.is_composing(),
            "C-{chord}: the code is still there"
        );
        seat.keys(" ");
        assert_eq!(
            seat.line(),
            "abc 的",
            "C-{chord}: and lands where it was typed"
        );
    }
}

/// **A commit changes the `:` line as a typed character does**: the line is
/// tried as it now stands, and a completion in progress starts again from
/// what is on the line.
#[test]
fn a_commit_on_the_command_line_is_typing() {
    let mut seat = Seat::new("天\n", "mo 墨\n");
    seat.keys(":theme ");
    let _ = seat.ed.take_trial();
    seat.keys("⇧mo ");
    assert_eq!(seat.line(), "theme 墨");
    assert!(
        matches!(
            seat.ed.take_trial(),
            Some(yumete_core::editor::Trial::Show(_))
        ),
        "`:theme 墨` is tried as it stands"
    );
    let mut seat = Seat::new("天\n", "mo 墨\n");
    seat.keys(":the⇥");
    let completed = seat.line().to_string();
    assert!(completed.starts_with("the"), "{completed:?}");
    assert!(seat.ed.command_menu().1.is_some(), "⇥ is walking the list");
    seat.keys("⇧mo ");
    assert_eq!(seat.line(), format!("{completed}墨"));
    assert_eq!(
        seat.ed.command_menu().1,
        None,
        "the next ⇥ starts from the line, not from `the`"
    );
}

/// **The code is drawn at the caret**, in the middle of `:s//地/g` when the
/// caret was walked back into it — and no grey guess beside it; and the
/// line's 中/英 stands at the right end of its row.
#[test]
fn the_preedit_is_drawn_at_the_caret_on_a_prompt_line() {
    let config = Config::default();
    let row = |seat: &Seat| -> String {
        let buffer = render_with(&seat.ed, &config, &seat.ime, 60, 30);
        (0..buffer.area.width)
            .map(|x| buffer[(x, buffer.area.height - 1)].symbol())
            .collect::<String>()
            .replace(' ', "")
    };
    // The line's one state is drawn at its right end, as on `/`.
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys(":");
    assert!(row(&seat).ends_with("[ABC]"), "{:?}", row(&seat));
    seat.keys("⇧");
    assert!(row(&seat).contains("[中"), "{:?}", row(&seat));
    let mut seat = Seat::new("天\n", "de 的\ndi 地\n");
    seat.keys(":s//⇧di ⇧/g");
    assert_eq!(seat.line(), "s//地/g");
    for _ in 0.."/地/g".chars().count() {
        seat.key(Key::Left);
    }
    seat.keys("⇧de");
    assert!(seat.ime.is_composing());
    assert!(row(&seat).starts_with(":s/de/地/g"), "{:?}", row(&seat));
    // `/` too.
    let mut seat = Seat::new("天\n", "de 的\ndi 地\n");
    seat.keys("/di ←de");
    let label = yumete_core::messages::say("ui.prompt-search", &[]).replace(' ', "");
    assert!(
        row(&seat).starts_with(&format!("{label}de地")),
        "{:?}",
        row(&seat)
    );
    // An empty `:` line guesses the last command in grey — not while a code
    // is being typed on it.
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys(":zzq⏎:");
    assert!(row(&seat).contains("zzq"), "the guess: {:?}", row(&seat));
    seat.keys("⇧de");
    assert!(row(&seat).starts_with(":de"), "{:?}", row(&seat));
    assert!(!row(&seat).contains("zzq"), "{:?}", row(&seat));
}

/// **A `:` line emptied by an edit is 英 again**, and still owes Insert
/// the language it lent.
#[test]
fn an_emptied_command_line_is_english_again() {
    for (typed, empty) in [(":s/⇧de ", "^u"), (":⇧de ", "^w"), (":s/⇧de ", "⌫⌫⌫")] {
        let mut seat = Seat::new("天\n", "de 的\n");
        seat.keys(typed);
        assert!(seat.line().ends_with('的'), "{typed}: {:?}", seat.line());
        seat.keys(empty);
        assert_eq!(seat.line(), "", "{empty}");
        assert!(!seat.ime.is_chinese(), "{empty}: 英 again");
        seat.keys("w");
        assert_eq!(seat.line(), "w", "{empty}: a command name");
        seat.keys("⎋");
        assert!(seat.ime.is_chinese(), "{empty}: Insert has its 中 back");
    }
    // A 中 line that still holds text stays 中.
    let mut seat = Seat::new("天\n", "de 的\n");
    seat.keys(":s/⇧de ⌫");
    assert_eq!(seat.line(), "s/");
    assert!(seat.ime.is_chinese());
}

/// **The settings panel's `:` line never composes**: it runs the panel's
/// own commands, and its keys are yumete's.
#[test]
fn the_settings_panels_command_line_never_composes() {
    let mut ed = Editor::new();
    ed.open_value_command_line(":", "");
    assert!(ed.value_line_is_plain());
    assert!(!composes_here(&ed));
    assert!(keys_are_yumetes(&ed));
}

/// **`C-r` then a register's name, `C-v` then a code, are read as keys**
/// on every line and in Insert: composed, `C-r a` turned `a` into a code
/// and never named the register.
#[test]
fn a_register_name_and_a_literal_are_keys_not_codes() {
    let mut seat = Seat::new("abc\n", "a 啊\n");
    seat.ed.execute(":keymap vim").unwrap();
    seat.keys("\"ay$");
    seat.keys("/^ra");
    assert_eq!(seat.line(), "abc", "`/` takes register a");
    assert!(!seat.ime.is_composing());
    let mut seat = Seat::new("abc\n", "a 啊\n");
    seat.ed.execute(":keymap vim").unwrap();
    seat.keys("\"ay$:⇧^ra");
    assert_eq!(seat.line(), "abc", "so does a 中 `:` line");
    let mut seat = Seat::new("abc\n", "a 啊\n");
    seat.ed.execute(":keymap vim").unwrap();
    seat.keys("\"ay$o^ra⎋");
    assert_eq!(seat.ed.current_buffer().text(), "abc\nabc\n", "and Insert");
    let mut seat = Seat::new("abc\n", "a 啊\n");
    seat.ed.execute(":keymap vim").unwrap();
    seat.keys("o^v");
    assert!(!composes_here(&seat.ed), "`C-v` waits for a key");
}

/// **A macro replays a `:s` with 中文 committed on it**: the commit is
/// recorded as the characters it typed.
#[test]
fn a_macro_replays_a_command_line_with_a_commit() {
    let mut seat = Seat::new("的天\n的地\n", "de 的\n");
    seat.ed.execute(":keymap vim").unwrap();
    seat.keys("qa:s/⇧de ⇧//⏎jq@a");
    assert_eq!(seat.ed.current_buffer().text(), "天\n地\n");
}

#[test]
fn typing_then_space_commits_into_the_editor() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");

    assert!(ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char('b'),
        KeyModifiers::NONE
    ));
    assert!(ime.is_composing());
    // Space commits the highlighted candidate into the editor buffer.
    assert!(ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char(' '),
        KeyModifiers::NONE
    ));
    assert_eq!(editor.current_buffer().text(), "吧");
    assert!(!ime.is_composing());
}

#[test]
fn digit_selects_a_candidate_into_the_editor() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char('b'),
        KeyModifiers::NONE,
    );
    // Digit 2 picks the second candidate, 八.
    ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char('2'),
        KeyModifiers::NONE,
    );
    assert_eq!(editor.current_buffer().text(), "八");
}

/// The three states (#290), and the two switches that reach them.
///
/// **ABC and 關 are not the same state**, although the keyboard behaves
/// the same way in both: only one of them is yume holding the keys, and
/// the front end holds the terminal flag that reports a bare Shift for
/// exactly as long as that is true.
#[test]
fn the_input_method_has_three_states_not_two() {
    let config = Config::default();
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    assert!(ime.is_chinese(), "a loaded table starts in Chinese");
    assert!(ime.engaged(), "…and holding the keyboard");

    // Inner switch: 中文 ⇄ ABC, which is what a lone Shift tap does. yume
    // still has the keys.
    let said = engage(&mut ime, Engagement::Ascii, &config);
    assert!(!ime.is_chinese(), "{said}");
    assert!(
        ime.engaged(),
        "ABC is still yume holding the keyboard: {said}"
    );

    // Outer switch: hand it back. The language is left alone on the way
    // out, so coming back comes back to what you were typing in.
    let said = engage(&mut ime, Engagement::Off, &config);
    assert!(!ime.engaged(), "{said}");
    assert!(
        !ime.is_chinese(),
        "handing it back is not a language answer"
    );

    // …and `:yume` (on) from there is 中文, not ABC: the way back in is
    // the way you meant to type.
    let said = engage(&mut ime, Engagement::Chinese, &config);
    assert!(ime.engaged(), "{said}");
    assert!(ime.is_chinese(), "{said}");
}

/// What the status line says about each of the three (#290).
#[test]
fn the_language_tag_goes_quiet_when_yume_has_handed_the_keyboard_back() {
    let config = Config::default();
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");

    assert!(
        language_tag(&editor, &ime).contains("靈明"),
        "中文 names the scheme"
    );
    engage(&mut ime, Engagement::Ascii, &config);
    assert_eq!(language_tag(&editor, &ime), "[ABC]");
    engage(&mut ime, Engagement::Off, &config);
    assert_eq!(
        language_tag(&editor, &ime),
        "",
        "nothing to say about a keyboard yume does not have"
    );
}

/// Normal mode is where you need it most, and it was the one place it
/// never showed (#337).
#[test]
fn the_status_line_says_which_language_the_next_i_lands_in() {
    let config = Config::default();
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    let editor = Editor::new();

    assert_eq!(
        language_tag(&editor, &ime),
        "",
        "Normal mode composes nothing"
    );
    assert!(
        standing_language_tag(&ime).contains("靈明"),
        "but the status line still says what `i` would land in"
    );
    engage(&mut ime, Engagement::Ascii, &config);
    assert_eq!(standing_language_tag(&ime), "[ABC]");
    engage(&mut ime, Engagement::Off, &config);
    assert_eq!(
        standing_language_tag(&ime),
        "",
        "and nothing at all once yume has the keyboard back"
    );
}

/// The stand-in key, and the one thing about it that is not obvious: a
/// legacy terminal — the only kind that needs this key — cannot tell `C-^`
/// from `C-6`, so the two names are one key (#339).
#[test]
fn the_stand_in_for_shift_is_the_same_key_under_either_protocol() {
    let mut config = Config::default();
    let want = language_key(&config).expect("bound out of the box");

    // Out of the box it is `C-\`, Emacs's `toggle-input-method`.
    // Apple Terminal sends 0x1C, which crossterm reads back as `4`.
    assert!(is_language_key(
        want,
        KeyCode::Char('4'),
        KeyModifiers::CONTROL
    ));
    // A Kitty-protocol terminal sends the character that was typed.
    assert!(is_language_key(
        want,
        KeyCode::Char('\\'),
        KeyModifiers::CONTROL
    ));
    assert!(
        !is_language_key(want, KeyCode::Char('4'), KeyModifiers::NONE),
        "a bare 4 is a count, not a language switch"
    );
    assert!(
        !is_language_key(want, KeyCode::Char('6'), KeyModifiers::CONTROL),
        "C-^ is vim's"
    );

    config.editor.language_key = "A-l".to_string();
    let want = language_key(&config).expect("A- is a name too");
    assert!(is_language_key(want, KeyCode::Char('l'), KeyModifiers::ALT));
    assert!(!is_language_key(
        want,
        KeyCode::Char('l'),
        KeyModifiers::CONTROL
    ));

    config.editor.language_key = "F9".to_string();
    assert_eq!(
        language_key(&config),
        Some((KeyCode::F(9), KeyModifiers::NONE))
    );

    // No key at all, and a name that is not a key, are the same answer.
    for name in ["off", "", "  ", "C-", "Ctrl-x", "F13"] {
        config.editor.language_key = name.to_string();
        assert_eq!(language_key(&config), None, "{name:?}");
    }
}

#[test]
fn ascii_mode_lets_keys_fall_through_to_the_editor() {
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧\n");
    // Switch to ASCII: the IME does not consume letters.
    ime.toggle_language();
    assert!(!ime.is_chinese());
    assert!(!ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char('b'),
        KeyModifiers::NONE
    ));
}

#[test]
fn lone_shift_tap_toggles_but_shift_chords_do_not() {
    let shift = || KeyCode::Modifier(ModifierKeyCode::LeftShift);

    // Press then release Shift with nothing in between → a tap.
    let mut tap = ShiftTap::default();
    assert!(matches!(
        tap.update(&key(shift(), KeyEventKind::Press)),
        ShiftResult::Consumed
    ));
    assert!(matches!(
        tap.update(&key(shift(), KeyEventKind::Release)),
        ShiftResult::Tap(FuncKey::ShiftL)
    ));

    // Shift + a letter (a chord) must NOT toggle.
    let mut tap = ShiftTap::default();
    tap.update(&key(shift(), KeyEventKind::Press));
    assert!(matches!(
        tap.update(&key(KeyCode::Char('a'), KeyEventKind::Press)),
        ShiftResult::Pass
    ));
    assert!(matches!(
        tap.update(&key(shift(), KeyEventKind::Release)),
        ShiftResult::Consumed
    ));
}

/// **一下 Shift 在哪裏都翻得動 中/ABC**。
///
/// 這一臂不問 `composes_here`：那個替身鍵（#339）在每個模式裏都管用，兩條路
/// 對同一個問題要給同一個答案，所以 Normal 模式按下去也翻。
///
/// Warning: **設置面板的那幾行不算。** 那裏每一鍵都歸面板（`Seat::took`），輸入法
/// 一個鍵都看不見，所以打不出中文；一下誤觸只會悄悄把開關翻過去。面板上打字的地方
/// （搜索、`:`、值的格子）照舊翻，見 `settings_page` 那一條。
#[test]
fn a_lone_shift_tap_answers_in_every_mode_but_not_on_the_settings_rows() {
    let answer = |on_the_settings_rows: bool, enter_insert: bool| -> bool {
        let mut editor = Editor::new();
        if enter_insert {
            editor.on_key(Key::Char('i'));
        }
        let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧\n");
        let mut borrowed = Borrow::default();
        assert!(ime.is_chinese(), "開機是中文");
        answer_a_shift_tap(
            &mut ime,
            &mut editor,
            &mut borrowed,
            FuncKey::ShiftL,
            on_the_settings_rows,
        );
        !ime.is_chinese()
    };
    assert!(answer(false, false), "Normal 模式也翻");
    assert!(answer(false, true), "Insert 模式照舊");
    assert!(!answer(true, false), "設置面板的行上不翻");

    // 鍵盤不在 yume 手裏的時候更不翻——那時候 中/ABC 本來就沒有一格。
    let mut editor = Editor::new();
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧\n");
    ime.set_engaged(false);
    let mut borrowed = Borrow::default();
    assert!(!answer_a_shift_tap(
        &mut ime,
        &mut editor,
        &mut borrowed,
        FuncKey::ShiftL,
        false
    ));
    assert!(ime.is_chinese(), "`:yume off` 之下一動不動");
}

#[test]
fn the_two_shifts_are_tracked_apart() {
    // One shared `down` flag made this fire a toggle while the *left*
    // Shift was still held: the right one's release ended a tap nobody
    // started. Upstream watches one key at a time, so pressing the other
    // one re-targets and the stale half is dropped on the spot.
    let (l, r) = (
        KeyCode::Modifier(ModifierKeyCode::LeftShift),
        KeyCode::Modifier(ModifierKeyCode::RightShift),
    );
    let mut tap = ShiftTap::default();
    tap.update(&key(l, KeyEventKind::Press));
    tap.update(&key(r, KeyEventKind::Press));
    assert!(
        matches!(
            tap.update(&key(r, KeyEventKind::Release)),
            ShiftResult::Tap(FuncKey::ShiftR)
        ),
        "the release that ends a tap is the key that was being watched"
    );
}

#[test]
fn a_lost_release_does_not_eat_the_next_tap() {
    // ⌘-Tab away with Shift held and the release never arrives; the next
    // ordinary key then taints a tap that is not being made any more.
    // Without the reset on FocusLost, the *following* genuine tap answers
    // `Consumed` — the writer presses Shift, nothing happens, and the next
    // word goes in in the wrong language.
    let shift = || KeyCode::Modifier(ModifierKeyCode::LeftShift);
    let mut tap = ShiftTap::default();
    tap.update(&key(shift(), KeyEventKind::Press));
    // …focus leaves, the release is lost, and the loop says so.
    tap.reset();
    tap.update(&key(KeyCode::Char('n'), KeyEventKind::Press));

    tap.update(&key(shift(), KeyEventKind::Press));
    assert!(matches!(
        tap.update(&key(shift(), KeyEventKind::Release)),
        ShiftResult::Tap(FuncKey::ShiftL)
    ));
}

#[test]
fn a_held_key_repeats() {
    // Holding a key under the Kitty protocol sends one Press and then
    // Repeats; both must reach the editor, or the cursor moves once and
    // stops.
    assert!(is_actionable(KeyEventKind::Press));
    assert!(is_actionable(KeyEventKind::Repeat));
    assert!(!is_actionable(KeyEventKind::Release));
}

#[test]
fn command_key_chords_are_the_terminals_not_ours() {
    // With the Kitty protocol on, ⌘C really does arrive. Read as a bare
    // letter it is `c` — *change* — so asking for a copy deleted the
    // selection. Nothing modified by ⌘ is ours.
    for c in ['c', 'v', 'a', 'z', 'q'] {
        assert_eq!(map_key(KeyCode::Char(c), KeyModifiers::SUPER), None, "⌘{c}");
    }
    // …and the modifiers that *are* ours still work.
    assert_eq!(
        map_key(KeyCode::Char('c'), KeyModifiers::CONTROL),
        Some(Key::Ctrl('c'))
    );
    assert_eq!(
        map_key(KeyCode::Char('c'), KeyModifiers::NONE),
        Some(Key::Char('c'))
    );

    // The IME does not take them either: in Insert, ⌘C would have typed a
    // `c` into the manuscript.
    let mut editor = Editor::new();
    editor.on_key(Key::Char('i'));
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧 八\n");
    ime_handle(
        &mut ime,
        &mut editor,
        KeyCode::Char('c'),
        KeyModifiers::SUPER,
    );
    assert_eq!(editor.current_buffer().text(), "");
    assert!(!ime.is_composing());
}

#[test]
fn shift_normalizes_lowercase_letters_to_uppercase() {
    let (code, _) = normalize_shift(KeyCode::Char('d'), KeyModifiers::SHIFT);
    assert_eq!(code, KeyCode::Char('D'));
    // Without Shift, unchanged.
    let (code, _) = normalize_shift(KeyCode::Char('d'), KeyModifiers::NONE);
    assert_eq!(code, KeyCode::Char('d'));
}

/// **`A-Enter` is a key of its own**, for helix's picker: `ESC CR` and
/// the Kitty protocol's `CSI 13;3u` both arrive as Enter with Alt.
#[test]
fn alt_enter_is_not_enter() {
    assert_eq!(
        map_key(KeyCode::Enter, KeyModifiers::ALT),
        Some(Key::Alt('\n'))
    );
    assert_eq!(
        map_key(KeyCode::Enter, KeyModifiers::NONE),
        Some(Key::Enter)
    );
    assert_eq!(
        terminal_key(Key::Alt('\n')),
        (KeyCode::Enter, KeyModifiers::ALT)
    );
}

/// **Esc and then a letter, as two key events, are Esc and the letter.** A
/// terminal without the Kitty keyboard protocol sends `A-j` as the bytes
/// `ESC j` together, which crossterm hands over as one event, the letter
/// with Alt. An Esc that comes as an event of its own is Esc at once,
/// whatever follows: nothing here holds it back to see whether a letter
/// comes and joins the two.
#[test]
fn esc_then_a_letter_as_two_events_is_esc_then_the_letter() {
    let feed = |editor: &mut Editor, events: &[(KeyCode, KeyModifiers)]| {
        for &(code, mods) in events {
            let key = map_key(code, mods).expect("a key the editor has");
            editor.on_key(key);
        }
    };
    let text = "reed\nheron\nstone";
    for vim in [false, true] {
        let mut editor = editor_with(text);
        if vim {
            editor.execute(":keymap vim").unwrap();
        }
        editor.on_key(Key::Char('i'));
        assert_eq!(editor.mode(), yumete_core::Mode::Insert);
        feed(
            &mut editor,
            &[
                (KeyCode::Esc, KeyModifiers::NONE),
                (KeyCode::Char('j'), KeyModifiers::NONE),
            ],
        );
        assert_eq!(editor.mode(), yumete_core::Mode::Normal, "vim {vim}");
        assert_eq!(editor.cursor_line(), 1, "j moved down a line (vim {vim})");
        assert_eq!(editor.current_buffer().text(), text, "vim {vim}");
    }
    // The chord is one event, and another key: the flavour's `A-j` moves
    // the line down.
    let mut editor = editor_with(text);
    feed(&mut editor, &[(KeyCode::Char('j'), KeyModifiers::ALT)]);
    assert_eq!(editor.current_buffer().text(), "heron\nreed\nstone");
}
