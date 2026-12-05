use super::*;

/// 上屏方式, in the words the input method's own panel uses.
pub(crate) fn commit_name(cs: CommitStrategy) -> String {
    match cs {
        CommitStrategy::Delayed => say!("commit.name.delayed"),
        CommitStrategy::Unique => say!("commit.name.unique"),
        CommitStrategy::Fluency => say!("commit.name.fluency"),
    }
}

/// `:yume-commit [default|delayed|unique|fluency]` — **when** a finished code
/// goes to the page (Feature #209).
///
/// The three methods are yume's own, merged in yume's own core, so what is
/// chosen here is what the same word means in the input method everywhere
/// else. A scheme that can only be typed as whole sentences — 拼音 has no 碼表
/// to look a segment up in — says so rather than pretending the choice took.
///
/// **`default` 是第四個詞，意思是「沒有覆蓋」**：撥回去，由那個
/// 方案自己說了算，同配置檔不寫 `[ime] commit` 那一格。撥過一次也回得去。
pub(crate) fn commit_method(ime: &mut ImeSession, mode: &str) -> String {
    if mode.is_empty() {
        return say!("commit.set", commit_name(ime.commit_strategy()));
    }
    if mode == "default" {
        ime.set_commit_strategy(None);
        // 撥掉覆蓋之後方案自己答什麼，就報什麼——報「預設」等於什麼都沒說。
        return say!("commit.set", commit_name(ime.commit_strategy()));
    }
    let Some(cs) = CommitStrategy::from_str_tag(mode) else {
        return say!("commit.no-such-method", mode);
    };
    ime.set_commit_strategy(Some(cs));
    let now = ime.commit_strategy();
    if now != cs {
        return say!(
            "commit.scheme-is-sentence-only",
            ime.scheme_name(),
            commit_name(now)
        );
    }
    say!("commit.set", commit_name(now))
}

/// 候選面板: the bordered list, or the sentence itself (Feature #211).
///
/// The other axis from [`commit_method`], and independent of it: **when** a
/// word lands on the page and **where** you read the candidate are two
/// questions. `bare` is 空空如也 — yume's own front end already has a full
/// panel, and the surface a novel is written on does not need a second one
/// hanging off the caret.
pub(crate) fn panel_method(ime: &mut ImeSession, mode: &str) -> String {
    if mode.is_empty() {
        return say!("panel.set", panel_name(ime.panel_display()));
    }
    let Some(display) = PanelDisplay::parse(mode) else {
        return say!("panel.no-such-panel", mode);
    };
    ime.set_panel_display(display);
    say!("panel.set", panel_name(display))
}

/// `:yume-inline-preedit off|composition|preview` —— 正在打的那一段寫在哪、寫什麼。
///
/// 和 `:yume-panel` 分開：面板畫不畫，和正在打的那一段寫在哪，是兩件事。
pub(crate) fn inline_preedit_method(ime: &mut ImeSession, mode: &str) -> String {
    if mode.is_empty() {
        return say!("inline-preedit.set", preedit_name(ime.inline_preedit()));
    }
    let Some(preedit) = InlinePreedit::parse(mode) else {
        return say!("inline-preedit.no-such", mode);
    };
    ime.set_inline_preedit(preedit);
    say!("inline-preedit.set", preedit_name(preedit))
}

/// `:yume-menu-size` — how many candidates a page holds.
///
/// **A session property, not a config one.** It is read out of the session on
/// every scheme switch (see [`switch_scheme`]), so a size set here survives
/// changing schemes; the config seeds the first session at startup and has no
/// further say.
fn menu_size(ime: &mut ImeSession, n: &str) -> String {
    if let Some(n) = n.parse::<usize>().ok().filter(|n| (1..=9).contains(n)) {
        // 記下要的那個數，窗口矮的時候照舊夾小——而窗口長高了還長得回去（#516）。
        want_page_size(n);
        // **答的是剛設的那一頁，不是上一頁。** [`fit_the_page`] 要到下一幀纔
        // 夾，而這一行現在就要寫出去：不然 `:yume-menu-size 3` 回「候選面板一頁
        // 6 條」——上一個數——再問一次纔說 3。夾法與那一支同一支，所以窗口矮的
        // 時候答的仍是畫得下的那個數。
        let room = PANEL_ROOM.load(std::sync::atomic::Ordering::Relaxed);
        ime.set_page_size(match u16::try_from(room) {
            Ok(0) | Err(_) => n,
            Ok(room) => page_for_window(n, room),
        });
    }
    match ime.page_size() {
        1 => say!("ime.menu-size-is-one", 1),
        n => say!("ime.menu-size-is", n),
    }
}

/// `:yume-autocompletion` — 輸入預測 on, off, or (bare) the other one.
fn autocompletion(ime: &mut ImeSession, want: &str) -> String {
    let now = ime.prediction_enabled();
    let on = match want {
        "on" => true,
        "off" => false,
        "toggle" => !now,
        // The bare command asks, like every other switch.
        _ => now,
    };
    ime.set_prediction_enabled(on);
    say!(
        "ime.autocompletion-is",
        match on {
            true => say!("label.on"),
            false => say!("label.off"),
        }
    )
}

/// The name a 候選面板 is called by, in the language the writer reads.
fn panel_name(display: PanelDisplay) -> String {
    match display {
        PanelDisplay::Box => say!("panel.name.box"),
        PanelDisplay::Bottom => say!("panel.name.bottom"),
        PanelDisplay::Inline => say!("panel.name.inline"),
    }
}

/// 正在打的那一段寫在哪，用讀的人看得懂的話說。
fn preedit_name(preedit: InlinePreedit) -> String {
    match preedit {
        InlinePreedit::Off => say!("inline-preedit.name.off"),
        InlinePreedit::Composition => say!("inline-preedit.name.composition"),
        InlinePreedit::Preview => say!("inline-preedit.name.preview"),
    }
}

/// The data files that are installed and doing nothing, in one clause (#220).
///
/// A file that is simply **not there** is left out: half the manifest is
/// optional and an ordinary install is missing several, so listing those would
/// bury the line that matters. What is left is 「somebody put this here and the
/// core will not have it」, which is what a binary format changing its magic
/// under an old data directory looks like from the writer's chair — and which
/// would otherwise be completely silent: the 拆分 comments simply stop
/// appearing and nothing anywhere says why.
///
/// Only the first is spelled out. One reason is enough to send somebody to
/// `scripts/build.sh`, and they are nearly always the same reason.
pub(crate) fn data_faults(ime: &ImeSession) -> String {
    let loud: Vec<&DataProblem> = ime.problems().iter().filter(|p| p.is_loud()).collect();
    let Some(first) = loud.first() else {
        return String::new();
    };
    let one = match &first.fault {
        DataFault::Rejected {
            reason,
            magic: Some(magic),
        } => say!(
            "data.refused-magic",
            first.file,
            reason,
            magic.expected,
            magic.found
        ),
        DataFault::Rejected {
            reason,
            magic: None,
        } => {
            say!("data.refused", first.file, reason)
        }
        DataFault::Unreadable(why) => say!("data.unreadable", first.file, why),
        // `is_loud` admits no others.
        _ => return String::new(),
    };
    match loud.len() {
        1 => one,
        n => say!("data.and-more-failed", one, n - 1),
    }
}

/// **The values the key menus show that live here**, handed to the editor
/// before a frame: the theme's mood and the input method's dials, each in
/// the word its command takes, for `空格 ,` and `空格 z` to show beside their
/// keys. Only while a menu is open: nothing else reads them.
pub(crate) fn tell_the_menus(editor: &mut Editor, config: &Config, ime: &ImeSession) {
    if editor.pending_menu().is_none() {
        return;
    }
    let mood = crate::theme::chosen_mood().unwrap_or(match config.theme.mode {
        yumete_config::Mode::Auto => "system",
        yumete_config::Mode::Dark => "dark",
        yumete_config::Mode::Light => "light",
    });
    editor.set_front_value("theme-mode", mood);
    editor.set_front_value("commit", ime.commit_strategy().as_str());
    editor.set_front_value("panel", ime.panel_display().tag());
    editor.set_front_value("inline-preedit", ime.inline_preedit().tag());
    editor.set_front_value(
        "predict",
        match ime.prediction_enabled() {
            true => "on",
            false => "off",
        },
    );
    editor.set_front_value("scheme", ime.scheme_name());
    editor.set_front_value("menu", ime.page_size().to_string());
    editor.set_front_value("charset", ime.charsets().filter.as_str());
    editor.set_front_value("charset-sort", ime.charsets().sort.as_str());
    editor.set_front_value("single-char", ime.active_single_char().as_str());
    if let Some(first) = ime.charsets().lanes.first() {
        editor.set_front_value("lanes", first.clone());
    }
}

/// **The `:yume-…` requests that only move a dial on the session.**
///
/// Two readers, one list. The interactive loop reads it through
/// `switch_scheme`, and `--shot` reads it directly, between one `--keys`
/// press and the next.
///
/// Warning: **離屏那一支也要答這幾句。** 這五句一不開進程、二不碰磁碟、三不等人——
/// 動的就是這一幀畫成什麼樣。整個 `:yume-…` 家族當成「要事件循環」丟掉的話，這個
/// 倉審前端靠的那張照片恰恰照不到 `:yume-panel` 改出來的東西：三檔候選欄一張金樣
/// 都拍不了。同 #470 給 `:theme` 開的那個口子，判準逐字相同。
///
/// `None` 是「這一句不歸這裏答」——換方案要讀磁碟，報告要印幾行，那些留給循環。
pub fn settings_request(ime: &mut ImeSession, tag: &str) -> Option<String> {
    if let Some(mode) = tag.strip_prefix("commit:") {
        return Some(commit_method(ime, mode));
    }
    if let Some(mode) = tag.strip_prefix("panel:") {
        return Some(panel_method(ime, mode));
    }
    if let Some(mode) = tag.strip_prefix("inline-preedit:") {
        return Some(inline_preedit_method(ime, mode));
    }
    if let Some(n) = tag.strip_prefix("menu:") {
        return Some(menu_size(ime, n));
    }
    if let Some(want) = tag.strip_prefix("predict:") {
        return Some(autocompletion(ime, want));
    }
    if let Some(word) = tag.strip_prefix("charset:") {
        return Some(charset_method(ime, word));
    }
    if let Some(word) = tag.strip_prefix("charset-sort:") {
        return Some(charset_sort_method(ime, word));
    }
    if let Some(word) = tag.strip_prefix("lanes:") {
        return Some(lanes_method(ime, word));
    }
    if let Some(word) = tag.strip_prefix("single-char:") {
        return Some(single_char_method(ime, word));
    }
    None
}

/// 單字派's value in the interface's language: Yume's own names.
fn single_char_label(mode: yumete_ime::SingleCharMode) -> String {
    use yumete_ime::SingleCharMode as M;
    match mode {
        M::Both => say!("ime.single-char.both"),
        M::Primary => say!("ime.single-char.primary"),
        M::Strict => say!("ime.single-char.strict"),
    }
}

/// `:yume-single-char`: `next` steps the copy for the 上屏方式 in force the
/// way Yume's ⌃⇧D does, a word sets it, `""` asks. A scheme that does not
/// filter (拼音) is set all the same — the copy is the writer's, kept for the
/// next scheme — and says it changes nothing here.
pub(crate) fn single_char_method(ime: &mut ImeSession, word: &str) -> String {
    let now = ime.active_single_char();
    let want = match word {
        "" => now,
        "next" => yumete_ime::SingleChars::next(now),
        word => match yumete_ime::SingleCharMode::from_str_tag(word) {
            Some(mode) => mode,
            None => return say!("ime.charset-no-such", word),
        },
    };
    if want != now {
        ime.set_active_single_char(want);
    }
    if !ime.single_char_applies() {
        return say!("ime.single-char-inert", ime.scheme_name());
    }
    let copy = match ime.single_char_is_sentence() {
        true => say!("ime.single-char.copy.sentence"),
        false => say!("ime.single-char.copy.char"),
    };
    say!(
        "ime.single-char-is",
        copy,
        single_char_label(ime.active_single_char())
    )
}

/// 字集過濾's value in the interface's language: Yume's own names.
fn charset_label(filter: yumete_ime::CharsetFilterMode) -> String {
    use yumete_ime::CharsetFilterMode as F;
    match filter {
        F::All => say!("ime.charset.all"),
        F::Common => say!("ime.charset.common"),
        F::Tonggui => say!("ime.charset.tonggui"),
        F::Harmonic => say!("ime.charset.harmonic"),
        F::Custom => "custom".to_string(),
    }
}

/// 字集排序's value in the interface's language.
fn charset_sort_label(sort: yumete_ime::CharsetSortMode) -> String {
    use yumete_ime::CharsetSortMode as S;
    match sort {
        S::Original => say!("ime.sort.original"),
        S::Common => say!("ime.sort.common"),
        S::Tonggui => say!("ime.sort.tonggui"),
        S::Harmonic => say!("ime.sort.harmonic"),
        S::Custom => "custom".to_string(),
    }
}

/// One lane's name, Yume's own, or its id when it has none.
fn lane_label(id: &str) -> String {
    match id {
        "tonggui" => say!("ime.lane.tonggui"),
        "tongfan" => say!("ime.lane.tongfan"),
        "tai" => say!("ime.lane.tai"),
        "common" => say!("ime.lane.common"),
        "harmonic" => say!("ime.lane.harmonic"),
        "guji" => say!("ime.lane.guji"),
        "gang" => say!("ime.lane.gang"),
        other => other.to_string(),
    }
}

/// `:yume-charset`: `""` asks, or a filter by yume's name.
pub(crate) fn charset_method(ime: &mut ImeSession, word: &str) -> String {
    if !word.is_empty() {
        let filter = yumete_ime::CharsetFilterMode::from_str_tag(word)
            .filter(|f| *f != yumete_ime::CharsetFilterMode::Custom);
        let Some(filter) = filter else {
            return say!("ime.charset-no-such", word);
        };
        let mut charsets = ime.charsets().clone();
        charsets.filter = filter;
        ime.set_charsets(charsets);
    }
    say!("ime.charset-is", charset_label(ime.charsets().filter))
}

/// `:yume-charset-sort`. Under a scheme whose candidates come from the
/// sentence lattice it is set all the same and says it does nothing there,
/// as Yume's own key does.
pub(crate) fn charset_sort_method(ime: &mut ImeSession, word: &str) -> String {
    if !word.is_empty() {
        let sort = yumete_ime::CharsetSortMode::from_str_tag(word)
            .filter(|s| *s != yumete_ime::CharsetSortMode::Custom);
        let Some(sort) = sort else {
            return say!("ime.charset-no-such", word);
        };
        let mut charsets = ime.charsets().clone();
        charsets.sort = sort;
        ime.set_charsets(charsets);
    }
    let said = say!("ime.sort-is", charset_sort_label(ime.charsets().sort));
    match ime.commit_strategy() == CommitStrategy::Fluency && !ime.active_lanes().is_empty() {
        true => format!("{said} · {}", say!("ime.sort-inert")),
        false => said,
    }
}

/// `:yume-lanes`: `""` asks, a lane's id puts it first (any of Yume's seven,
/// as `[ime] lanes` takes them), `default` is Yume's order.
pub(crate) fn lanes_method(ime: &mut ImeSession, word: &str) -> String {
    let mut charsets = ime.charsets().clone();
    match word {
        "" => {}
        "default" => charsets.lanes = yumete_ime::LANES.iter().map(|l| l.to_string()).collect(),
        id if yumete_config::LANE_WORDS.contains(&id) => charsets.put_first(id),
        other => return say!("ime.charset-no-such", other),
    }
    if !word.is_empty() {
        ime.set_charsets(charsets);
    }
    say!("ime.lanes-is", lanes_said(&ime.charsets().lanes))
}

/// The lanes in order, the first one marked.
fn lanes_said(lanes: &[String]) -> String {
    lanes
        .iter()
        .enumerate()
        .map(|(i, id)| match i {
            0 => format!("{}{}", lane_label(id), say!("ime.lane.first")),
            _ => lane_label(id),
        })
        .collect::<Vec<_>>()
        .join(&say!("ime.lane.separator"))
}

/// Switch the IME to the named scheme, and say what happened.
///
/// Only 靈明 ships with yumete. The others are yume's own data, installed the
/// way yume installs it — `scripts/build.sh`, or a download from
/// yuhao-assess-data into the data directory — and a 碼表 of one's own goes in
/// `.yumete/` beside the manuscript. So the failure worth naming is not "no
/// such scheme" but "that scheme's tables are not on this machine".
/// Put the input method into one of its three states, and say which (#290).
///
/// **Loading is part of `Chinese`**: turning it on with no 碼表 loaded is
/// 「開始打中文」, and nobody who asked for that wanted to be told they are not
/// ready. The other two need nothing loaded — handing the keyboard back is
/// something a session with no table can do just as well.
///
/// Handing it back leaves 中/ABC alone, so coming back comes back to what you
/// were typing in.
pub(crate) fn engage(ime: &mut ImeSession, want: Engagement, config: &Config) -> String {
    if want == Engagement::Chinese && !ime.available() {
        let loaded = switch_scheme(ime, "", config);
        if !ime.available() {
            return loaded;
        }
    }
    ime.set_engaged(want != Engagement::Off);
    let chinese = want == Engagement::Chinese;
    if want != Engagement::Off && ime.is_chinese() != chinese {
        ime.toggle_language();
    }
    match want {
        Engagement::Chinese => say!("ime.chinese", ime.scheme_name()),
        Engagement::Ascii => say!("ime.abc"),
        Engagement::Off => say!("ime.off"),
    }
}

/// Will this request go to the disk for a 碼表 (#341)?
///
/// Loading is a tenth of a second and more — 134.7 ms for the binary form of
/// 一百二十五萬條, 546.1 ms for the same table as text — and it happens inside
/// the keystroke that asked for it. The loop paints 「正在載入碼表…」 before
/// making the call rather than loading on a thread of its own: what the writer
/// wants to type next is 漢字 out of the table that is not there yet, so there
/// is nothing useful for them to do while it loads, and a session swapped in
/// under a half-typed code is a way to be wrong that a sentence on the status
/// line is not.
///
/// Erring towards saying it: a request that turns out to load nothing has
/// painted one frame too many, and that frame is the truth one keystroke early.
/// It is the same shape as the cold start, which puts the page up first and
/// reads the 14 MB after (`Deferred`) — this is that line reached from a
/// command instead of from launch.
pub(crate) fn loading_the_table(tag: &str, ime: &ImeSession) -> bool {
    match tag {
        // The question, and the two settings: all three answer out of the
        // session that is already here.
        "?" => false,
        _ if tag.starts_with("commit:")
            || tag.starts_with("charset:")
            || tag.starts_with("charset-sort:")
            || tag.starts_with("lanes:")
            || tag.starts_with("single-char:")
            || tag.starts_with("panel:")
            || tag.starts_with("menu:")
            || tag.starts_with("predict:") =>
        {
            false
        }
        // Handing the keyboard back needs no 碼表, and asking for 中文 needs
        // one only when there is none — that is the once-a-session cost that
        // startup did not pay (#290).
        _ if tag.starts_with("lang:") => tag == "lang:chinese" && !ime.available(),
        // A named scheme, a file of one's own, the system's copy, the builtin:
        // every one of them reads a table.
        _ => true,
    }
}

/// The ASCII stamp a 碼表 or 字料 file opens with, when it has one.
///
/// Every yume binary format starts with a magic carrying the day that format
/// last changed — `YTB20260828` for a 碼表, `YFL20260913` for the 讀音表. The
/// core refuses a file whose stamp it does not know, and the refusal reads as
/// 「bad magic」, which says nothing about *which* generation the file is. On
/// this page the stamp turns a bug report into one screenshot.
///
/// `None` for anything without one: text, fonts, and a file too short to hold a
/// stamp. A stamp is ASCII alphanumerics from the first byte, and every format
/// yume has ever written begins with `Y`.
fn magic_of(path: &std::path::Path) -> Option<String> {
    use std::io::Read as _;
    let mut head = [0u8; 11];
    let read = std::fs::File::open(path).ok()?.read(&mut head).ok()?;
    let stamp: String = head[..read]
        .iter()
        .copied()
        .take_while(u8::is_ascii_alphanumeric)
        .map(char::from)
        .collect();
    (stamp.len() >= 4 && stamp.starts_with('Y')).then_some(stamp)
}

/// Where the editor looks for 碼表 and 字料, layer by layer, and what it found.
///
/// **Why this is a command and not a comment.** Six directories are searched in
/// an order nobody can see, and the failure it exists for is silent: a reader
/// installs 宇浩, types 漢字, gets the cut table anyway, and has no way to ask
/// *which* of the six the editor read. `:yume-where` is that question, and the
/// answer opens as a buffer so it can be searched and its paths followed.
///
/// The order is `yumete_config::data_search_layers()` — first directory holding
/// a file wins — with the built-in tables named last, because they are what
/// answers when none of the six do.
pub(crate) fn where_report(ime: &ImeSession) -> String {
    use std::fmt::Write as _;
    use yumete_config::DataSource;
    let manifest = ime.data_file_names();
    let mut out = String::new();
    let _ = writeln!(out, "{}\n", say!("yume.where.head"));
    let mut last: Option<DataSource> = None;
    let mut nth = 0;
    // **The first layer is drawn even when it is empty.** It is the
    // one place a reader may name for himself, and the page is where he finds
    // out that he can: an unset layer that is simply missing teaches nothing,
    // and a layer like `~/.local/share/yumete` would teach the wrong thing by
    // being writable with a file copy.
    let layers = yumete_config::data_search_layers();
    if !layers.iter().any(|l| l.source == DataSource::Config) {
        nth += 1;
        let _ = writeln!(
            out,
            "{}",
            say!("yume.where.layer", nth, say!("yume.where.from.config"))
        );
        let _ = writeln!(out, "    {}", say!("yume.where.not-named"));
    }
    for found in layers {
        if last != Some(found.source) {
            nth += 1;
            let label = match found.source {
                DataSource::Config => say!("yume.where.from.config"),
                DataSource::Env => say!("yume.where.from.env"),
                DataSource::Prefix => say!("yume.where.from.prefix"),
                DataSource::BesideExe => say!("yume.where.from.beside-exe"),
                DataSource::Yume => say!("yume.where.from.yume"),
            };
            let _ = writeln!(out, "{}", say!("yume.where.layer", nth, label));
            last = Some(found.source);
        }
        // **Name every file, and the generation stamp it carries.** Folding
        // the list after four names (「… 共 19 個」) would keep the wrong four:
        // a reader whose 拼音 is gone needs to see `data/pinyin.yflb` on the
        // list, not a count. The stamp is here for the same reason — tables
        // one format generation behind (`YFL3` where the core wants
        // `YFL20260913`) are settled by one screenshot when both are on the
        // page, instead of by downloading the reader's package.
        //
        // The name is the path **as it was found**, relative to the directory,
        // because the two layouts in the wild differ exactly there: 宇浩's own
        // tree and the macOS bundle keep `data/pinyin.yflb`, and an older Linux
        // install lays the same file flat (see `data_paths_in`).
        let here: Vec<String> = manifest
            .iter()
            // Warning: **同一條規矩問兩處**：找得到的與報得出的必須是同一批文件，
            // 否則這張單子會說「沒有」而輸入法明明讀到了（見 `data_paths_in`）。
            .filter_map(|rel| {
                let path = yumete_ime::data_paths_in(&found.dir, rel)
                    .into_iter()
                    .find(|p| p.is_file())?;
                let shown = path
                    .strip_prefix(&found.dir)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                Some(match magic_of(&path) {
                    Some(stamp) => format!("{shown}  {stamp}"),
                    None => shown,
                })
            })
            .collect();
        let _ = writeln!(out, "    {}", found.dir.display());
        match here.is_empty() {
            true => {
                let _ = writeln!(out, "        {}", say!("yume.where.nothing"));
            }
            false => {
                for one in &here {
                    let _ = writeln!(out, "        {one}");
                }
            }
        }
    }
    let _ = writeln!(
        out,
        "{}",
        say!("yume.where.layer", nth + 1, say!("yume.where.builtin"))
    );
    // **一家一行**：二進制裏嵌了幾張（靈明 ＋ 星陳）就報幾行，不寫死一張。
    let built_in = yumete_ime::builtin_tables();
    // **全息拆分表也在裏面。** 它不分方案，所以是自己一行，沒有版
    // 本——上面那個日期是 `VERSION` 裏碼表的戳記。這張單子是全樹唯一答得出「我
    // 這份二進制到底帶了什麼」的地方，而 `空格 n` 查不出東西時缺的可能正是它。
    let chaifen = yumete_ime::has_builtin_chaifen();
    match built_in.is_empty() && !chaifen {
        true => {
            let _ = writeln!(out, "    {}", say!("yume.where.nothing"));
        }
        false => {
            for scheme in built_in {
                let name = scheme.factory_name().unwrap_or_else(|| scheme.tag());
                let when = yumete_ime::builtin_version().unwrap_or_default();
                let _ = writeln!(out, "    {}", say!("yume.where.builtin-is", name, when));
            }
            if chaifen {
                let _ = writeln!(out, "    {}", say!("yume.where.builtin-chaifen"));
            }
        }
    }
    words_report(&mut out, ime);
    // 沒有表的時候由這一頭說——`table_source` 住在一個沒有文案表的 crate 裏。
    let now = match source_said(ime) {
        Some(said) => said,
        None => say!("yume.where.no-table"),
    };
    let _ = writeln!(out, "\n{}", say!("yume.where.now", now));
    out
}

/// **The word lists read for this scheme**: the Yume app's, which yumete
/// only reads, then yumete's own. Paths and counts, never an entry — what a
/// writer taught an input method is theirs, and this page may be shared.
fn words_report(out: &mut String, ime: &ImeSession) {
    use std::fmt::Write as _;
    let read = ime.user_files_read();
    for (own, head) in [
        (false, say!("yume.where.words-app")),
        (true, say!("yume.where.words-own")),
    ] {
        let _ = writeln!(out, "\n{head}");
        let files: Vec<_> = read.iter().filter(|f| f.own == own).collect();
        let root = ime.user_word_roots().and_then(|r| match own {
            true => r.own.clone(),
            false => r.app.clone(),
        });
        if let Some(root) = &root {
            let _ = writeln!(out, "    {}", root.display());
        }
        match (files.is_empty(), root.is_some() && ime.available()) {
            (true, false) => {
                let _ = writeln!(out, "        {}", say!("yume.where.words-unread"));
            }
            (true, true) => {
                let _ = writeln!(out, "        {}", say!("yume.where.nothing"));
            }
            (false, _) => {
                for file in files {
                    let shown = match &root {
                        Some(root) => file.path.strip_prefix(root).unwrap_or(&file.path),
                        None => &file.path,
                    };
                    let _ = writeln!(
                        out,
                        "        {}",
                        say!("yume.where.words-file", shown.display(), file.entries)
                    );
                }
            }
        }
    }
    // Whether anything goes into yumete's own folder, and where to look at it.
    let learn = match ime.learn() {
        true => say!("yume.where.learn-on"),
        false => say!("yume.where.learn-off"),
    };
    let _ = writeln!(out, "    {learn}");
}

/// Where the 碼表 in use came from, in words (`:yume-which`, `:yume ?`).
pub(crate) fn source_said(ime: &ImeSession) -> Option<String> {
    Some(match ime.table_source()? {
        yumete_ime::TableSource::File(path) => path,
        yumete_ime::TableSource::Builtin(Some(version)) => {
            say!("ime.source.builtin-version", version)
        }
        yumete_ime::TableSource::Builtin(None) => say!("ime.source.builtin"),
        yumete_ime::TableSource::Installed => say!("ime.source.installed"),
    })
}

/// What to answer when a 方案名 is not one of ours. Both the `!` form and the
/// plain form land here so the misspelling gets the same list either way.
fn no_such_scheme(tag: &str) -> String {
    let names = Scheme::all()
        .iter()
        .map(|s| s.tag())
        .collect::<Vec<_>>()
        .join(" ");
    format!("no scheme '{tag}' — one of: {names}")
}

pub(crate) fn switch_scheme(ime: &mut ImeSession, tag: &str, config: &Config) -> String {
    // Two questions ride the same request, because both are about the session
    // the front end holds and neither is worth a second channel.
    if tag == "?" {
        let head = if ime.available() {
            say!(
                "ime.state",
                ime.scheme_name(),
                // 這一支只在 `available()` 爲真的時候走得到，所以一定說得出。
                source_said(ime).unwrap_or_default(),
                annotation_state(ime),
                commit_name(ime.commit_strategy()),
            )
        } else if yumete_ime::has_builtin_table() {
            say!("ime.not-started")
        } else {
            say!("ime.not-started-no-builtin")
        };
        // 面板 only when there is not one: a writer who sees no candidate list
        // and wonders where it went is the only one who needs telling, and the
        // line is already four clauses long (Feature #211).
        let head = match ime.panel_display() {
            PanelDisplay::Box => head,
            display => format!("{head} · {}", say!("scheme.panel-is", panel_name(display))),
        };
        // 單字派, the copy for the 上屏方式 in force, where the scheme has one.
        let head = match ime.available() && ime.single_char_applies() {
            true => format!(
                "{head} · {}",
                say!(
                    "ime.single-char-state",
                    single_char_label(ime.active_single_char())
                )
            ),
            false => head,
        };
        // 內嵌也只在不是出廠那一檔的時候纔報，理由同上：出廠的樣子不用告訴人。
        let head = match ime.inline_preedit() {
            InlinePreedit::Off => head,
            preedit => format!(
                "{head} · {}",
                say!("scheme.preedit-is", preedit_name(preedit))
            ),
        };
        // The one thing `:yume` could not say before #220: a file that is
        // installed and doing nothing. It goes last because it is rare, and it
        // goes here because this is the question it answers.
        let faults = data_faults(ime);
        return match faults.is_empty() {
            true => head,
            false => format!("{head} · {faults}"),
        };
    }
    // The five that only move a dial on the session — one list, two readers
    // (see [`settings_request`]).
    if let Some(said) = settings_request(ime, tag) {
        return said;
    }
    if let Some(path) = tag.strip_prefix('=') {
        let path = std::path::PathBuf::from(shellexpand(path));
        return match ImeSession::from_table_file(&path) {
            Ok(mut table) => {
                table.set_page_size(ime.page_size());
                ime.save_learning();
                table.set_learn(ime.learn());
                // Kept for the next scheme: a table of one's own reads no word lists.
                if let Some(roots) = ime.user_word_roots().cloned() {
                    table.set_user_word_roots(roots);
                }
                table.set_charsets(ime.charsets().clone());
                table.set_single_chars(ime.single_chars());
                table.carry_annotation_from(ime);
                table.set_commit_strategy(ime.commit_override());
                table.set_panel_display(ime.panel_display());
                table.set_inline_preedit(ime.inline_preedit());
                let skipped = table.table_skipped();
                *ime = table;
                let loaded = say!("ime.table-loaded", path.display());
                // Said only when there is something to say. A table of your
                // own is a path you typed, and the quiet failure is pointing
                // it at the wrong file: rows that do not fit are dropped, so
                // without this the panel would answer from a table with
                // holes in it and nothing would have mentioned them (#344).
                match skipped {
                    0 => loaded,
                    n => format!("{loaded} · {}", say!("ime.table-skipped", n)),
                }
            }
            Err(yumete_ime::TableRefused::Unread(why)) => why,
            Err(yumete_ime::TableRefused::NoRows(path)) => {
                say!("ime.table-no-rows", path.display())
            }
        };
    }
    // The three states, by name (#290). The lone-Shift tap crosses between
    // the first two; the third is reached from here and nowhere else.
    if let Some(want) = tag.strip_prefix("lang:") {
        let want = match want {
            "chinese" => Engagement::Chinese,
            "abc" => Engagement::Ascii,
            // **`空格 空格` 翻個面。** 哪一頭由這裏答，因為「此刻
            // 挂着沒有」只有這一邊知道——核心那頭發的是「翻一下」，不是一個狀態。
            // 挂着就摘下來；摘着的就挂上**並且直接是中文**。中文還是字母那一根軸
            // 歸 Shift。
            "toggle" => match ime.holding_the_keys() {
                true => Engagement::Off,
                false => Engagement::Chinese,
            },
            _ => Engagement::Off,
        };
        return engage(ime, want, config);
    }
    // The 碼表 the system has — `builtin`'s other half.
    // `Space z n`: the next scheme in menu order, as ⌃⇧N is in Yume.
    // Past the schemes whose 碼表 is not installed, rather than stopping at
    // the first of those and saying so on every press, round to the start.
    if tag == "scheme:next" {
        let start = ime.scheme();
        let mut next = start.next();
        let mut said = String::new();
        while next != start {
            said = switch_scheme(ime, next.tag(), config);
            if ime.scheme() == next && ime.available() {
                return said;
            }
            next = next.next();
        }
        return said;
    }
    if tag == "~" {
        let mut full = ImeSession::from_default_dirs(ime.scheme());
        // The binary's own tables answer when nothing is installed, and they
        // are not what was asked for.
        if !full.available() || full.is_builtin() {
            return say!("ime.no-table-installed", ime.scheme_name());
        }
        full.carry_settings_from(ime);
        *ime = full;
        return say!("ime.scheme-from-system", ime.scheme_name());
    }
    // **`!` 後面跟得了一個方案名**；`! xingchen` 是內嵌的星陳。
    // `!` 光着是**眼下這個方案**的內嵌那一份：拼音、靈明、星陳三家都在二進制裏。
    if let Some(rest) = tag.strip_prefix('!') {
        let rest = rest.trim();
        let scheme = match rest.is_empty() {
            true => Some(ime.scheme()),
            false => yumete_ime::Scheme::from_tag(rest),
        };
        let Some(scheme) = scheme else {
            return no_such_scheme(rest);
        };
        let Some(mut full) = ImeSession::builtin(scheme) else {
            return match yumete_ime::builtin_tables().is_empty() {
                true => say!("ime.no-builtin-table"),
                false => say!(
                    "ime.no-builtin-table-for",
                    scheme.factory_name().unwrap_or(scheme.found_name())
                ),
            };
        };
        full.carry_settings_from(ime);
        *ime = full;
        return say!("ime.builtin-scheme", ime.scheme_name());
    }
    // No name means "the one this project writes in" — `:yume s` is the whole
    // of starting to type, and the config already said which.
    let tag = if tag.is_empty() {
        config.ime.scheme.as_str()
    } else {
        tag
    };
    let Some(scheme) = Scheme::from_tag(tag) else {
        return no_such_scheme(tag);
    };
    // The session may be the language-only one that starts every launch, in
    // which case there is no 碼表 in it to switch *from* — so this is the
    // hundred milliseconds nobody paid at startup, paid now, once, by the
    // person who asked to type.
    if !ime.available() {
        let mut full = ImeSession::from_default_dirs(scheme);
        if full.available() {
            full.carry_settings_from(ime);
            let name = full.scheme_name().to_string();
            *ime = full;
            return say!("ime.scheme-now", name);
        }
        return say!("scheme.table-not-installed", tag);
    }
    let was = ime.scheme();
    if ime.set_scheme(scheme) {
        return say!("ime.scheme-now", ime.scheme_name());
    }
    // Put back what was working rather than leaving the writer unable to type.
    ime.set_scheme(was);
    say!("scheme.table-not-installed", tag)
}

/// **A mode's name as the reader sees it**: yume's two and
/// `off` in the interface's language, a mode the config adds as written.
pub(crate) fn annotation_label(mode: Option<&str>) -> String {
    match mode {
        None | Some("off") => say!("annotation.mode.off"),
        Some("multi") => say!("annotation.mode.multi"),
        Some("double") => say!("annotation.mode.double"),
        Some(other) => other.to_string(),
    }
}

/// `:yume-annotation`: `None` asks, `off`, `next`, or a mode by name. Says
/// what is in force afterwards, or why nothing changed.
pub(crate) fn annotate(ime: &mut ImeSession, word: Option<&str>) -> String {
    if !ime.annotations_available() {
        return say!("annotation.unavailable");
    }
    match word {
        None => {}
        Some("off") => {
            ime.set_annotation(None);
        }
        Some("next") => {
            ime.cycle_annotation();
        }
        Some(name) if ime.annotation_modes().iter().any(|m| m.name == name) => {
            ime.set_annotation(Some(name));
        }
        Some(name) => {
            let names: Vec<String> = ime
                .annotation_modes()
                .iter()
                .map(|m| m.name.clone())
                .collect();
            return say!("annotation.unknown", name, names.join(" "));
        }
    }
    annotation_said(ime)
}

/// The annotation in force, as a label: the mode's name, or under 拼音,
/// which draws its own fields whatever the mode, on or off.
fn annotation_state(ime: &ImeSession) -> String {
    match (ime.scheme_owns_fields(), ime.annotation()) {
        (true, Some(_)) => say!("annotation.mode.on"),
        (true, None) => say!("annotation.mode.off"),
        (false, mode) => annotation_label(mode),
    }
}

/// The status line's word on the annotation: 「注解：多重」, or under 拼音
/// 「拼音模式注解：开」.
pub(crate) fn annotation_said(ime: &ImeSession) -> String {
    match ime.scheme_owns_fields() {
        true => say!("annotation.pinyin-now", annotation_state(ime)),
        false => say!("annotation.now", annotation_state(ime)),
    }
}
