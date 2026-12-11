//! **把一份配置推進編輯器** —— 一處，兩個人叫。
//!
//! 配置要能**改完不重啓**：下次啓動生效，或者一個重載設置的命令當場生效。
//!
//! 所以它有名字。啓動叫一次，`:reload-config` 叫一次，將來那扇設置面板存完盤
//! 再叫一次——**同一支函數**，所以不會出現「啓動時認這個設定、重載時忘了它」。
//!
//! Warning: **只放「推設定」，不放「開東西」。** 恢復會話、開檔、造輸入法、認 `--flag`
//! 都留在 `main.rs`：它們一趟只能做一次，而這一支要能叫第二次。判準是
//! **冪等** —— 叫兩遍和叫一遍一樣。
//!
//! Warning: **這裏少一項就是一個無聲的洞。** 加了新設定而忘了加進來，`:reload-config`
//! 之後它會**退回舊值**——而屏幕上什麼都不說。没有一條測試掃遍所有設定：各項有
//! 自己那一條「從配置來」的測試，`the_startup_path_pushes_nothing_this_one_does_not`
//! 釘着啓動那一段不在這裏之外另推。

use yumete_config::Config;
use yumete_core::editor::Editor;
use yumete_core::{say, TextStore as _};

/// **每一項設定，推一遍。** 冪等——見本檔開頭。
///
/// `layout` 與 `language` 各收一個覆蓋：`-v`/`--horizontal` 和 `--language` 是這一
/// 趟啓動的答案，不是配置的。重載的時候兩個都傳 `None`，配置說什麼就是什麼。
/// **打錯的值要出聲，而這幾格的解析器在核心裏**。
///
/// `yumete-config` 自己那一支（`into_config_saying`）已經盯住它看得見的每一格，
/// 可 `syntax`／`table_rules`／`indent_hint` 的判準寫在 `yumete-core`
/// 裏，而那兩個 crate 是兄弟、互不依賴——於是這幾格打錯只是 `parse` 回 `None`、
/// 悄悄退回出廠值，和「這個設定不管用」在屏幕上長得一模一樣。這一支站在兩邊都看
/// 得見的地方補上那一半。
///
/// **The config file, checked while you are looking at it** — what a
/// language server for `config.toml` would do (§5.155 ②).
///
/// Warning: **no server, and that is the point.** Everything it needs is already
/// here — the checks ([`yumete_config::faults::faults_in`] and the four below
/// that need `yumete-core`'s own parsers), the place to put the answer
/// ([`Editor::set_problems`]), and the gutter and 診斷 panel that draw whatever
/// is in it. A language server would have added a process, a socket and a
/// second copy of the rules.
///
/// It follows the **current** buffer, like the language servers do: a config
/// file open in the other pane and not being looked at is not where the
/// reader's attention is, and the check is cheap enough to run the moment it
/// comes back.
#[derive(Default)]
pub struct ConfigWatch {
    /// The file and the revision already answered for, so the walk happens on
    /// an edit rather than on every frame.
    seen: Option<(std::path::PathBuf, u64)>,
}

impl ConfigWatch {
    /// Whether this path is one of the files the loader actually reads.
    ///
    /// Matched by shape rather than by canonical path: a buffer may hold a
    /// relative path, and `~/.config/yumete/config.toml` through a symlinked
    /// home is the same file by two names. The three shapes are
    /// [`yumete_config::config_dir`]'s `config.toml`, a project's
    /// `.yumete/config.toml`, and a project's `.yumete.toml` — and the
    /// `config.imported.toml` (or `-2`, `-3`…) an import puts beside the
    /// global one, which is read to be copied in.
    fn is_a_config(path: &std::path::Path) -> bool {
        let named = |what: &str| path.file_name().is_some_and(|n| n == what);
        if named(".yumete.toml") {
            return true;
        }
        let imported = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("config.imported") && n.ends_with(".toml"));
        if imported {
            return path.parent() == Some(yumete_config::config_dir().as_path());
        }
        if !named("config.toml") {
            return false;
        }
        let parent = path.parent();
        parent.is_some_and(|p| p.file_name().is_some_and(|n| n == ".yumete"))
            || parent == Some(yumete_config::config_dir().as_path())
    }

    /// Check the current buffer if it is a config file and has changed.
    pub fn follow(&mut self, editor: &mut Editor) {
        let Some(path) = editor
            .current_buffer()
            .path()
            .map(std::path::Path::to_path_buf)
        else {
            return;
        };
        if !Self::is_a_config(&path) {
            return;
        }
        let now = (path.clone(), editor.current_buffer().revision());
        if self.seen.as_ref() == Some(&now) {
            return;
        }
        self.seen = Some(now);
        let text = editor.current_buffer().text();
        editor.set_problems(path, String::from(Self::WHOSE), Self::faults(&text));
    }

    /// The name this checker signs its complaints with — it stands where a
    /// server's name stands, and `Problems` keeps one list per name.
    const WHOSE: &'static str = "yumete-config";

    /// Everything wrong with this text, as the editor draws complaints.
    fn faults(text: &str) -> Vec<yumete_core::problem::Problem> {
        use yumete_core::problem::{Problem, Severity};
        let say = |line: usize, severity: Severity, message: String| Problem {
            line,
            // **The line, not a column.** Every one of these is about a key,
            // and a key is the line it is written on; pointing at a column
            // would be pointing at the quote marks.
            utf16_column: 0,
            severity,
            message,
            source: Some(String::from(Self::WHOSE)),
            code: None,
        };
        let mut out: Vec<Problem> = yumete_config::faults::faults_in(text)
            .into_iter()
            .map(|f| {
                let loud = match f.fatal {
                    // **這一條讓整份不生效**，所以它要說出那個後果，不能只說
                    // 哪個字不認得——同啓動那一行（§5.155）。
                    true => Severity::Error,
                    false => Severity::Warn,
                };
                let said = match f.fatal {
                    true => say!(
                        "config.said-and-dropped",
                        f.said,
                        say!("config.whole-file-dropped")
                    ),
                    false => f.said,
                };
                say(f.line, loud, said)
            })
            .collect();
        // **The four whose rules live in `yumete-core`.** `yumete-config` is
        // its sibling and cannot see them; this crate sees both, which is why
        // `complaints` is here and not there.
        if out.iter().all(|p| p.severity != Severity::Error) {
            for said in complaints(&Config::from_toml(text)) {
                let line = yumete_config::faults::line_for(text, &said);
                out.push(say(line, Severity::Warn, said));
            }
        }
        out.sort_by_key(|p| p.line);
        out
    }
}

/// **`:check-config` — both config files, without opening either**.
///
/// The editor's own checks already run at start-up and, since
/// [`ConfigWatch`], on the file while it is open. This is the third question
/// a reader asks — 「is anything wrong *right now*」 — and it is the one that
/// does not require knowing where the files are.
///
/// The listing is `path:line: 說的話`, which is the shape `gf` and `Enter`
/// already walk, so every complaint is one keystroke from the line it is
/// about. Absolute paths: the two files are in two different places and
/// neither is under the project.
pub fn answer_config_check(editor: &mut Editor) {
    if !editor.take_config_check() {
        return;
    }
    let mut lines = Vec::new();
    let mut looked = 0;
    for path in config_files(editor) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        looked += 1;
        let mut said: Vec<(usize, String)> = yumete_config::faults::faults_in(&text)
            .into_iter()
            .map(|f| (f.line, f.said))
            .collect();
        // The four whose rules are `yumete-core`'s, located the same way.
        if !text.trim().is_empty() {
            for one in complaints(&Config::from_toml(&text)) {
                said.push((yumete_config::faults::line_for(&text, &one), one));
            }
        }
        // **Down the file, not in the order the checks happen to run.** A
        // listing is walked with `Enter`, and one that jumps 6 → 3 → 2 makes
        // a reader lose their place in their own config.
        said.sort_by_key(|(line, _)| *line);
        // **The path in full.** `~` would read better and `gf` would then have
        // to expand it; the listing's whole value is that every line is one
        // keystroke from the place it is about.
        lines.extend(
            said.into_iter()
                .map(|(line, one)| format!("{}:{}: {one}", path.display(), line + 1)),
        );
    }
    // The keys a table took are not a fault, but asking is when a reader
    // wants the whole list: it is said once at start-up.
    let taken = editor.taken_keys_note();
    if lines.is_empty() {
        let clean = say!("config.check-clean", looked);
        editor.set_status(taken.map_or(clean.clone(), |note| format!("{clean} · {note}")));
        return;
    }
    let n = lines.len();
    lines.extend(taken);
    editor.open_report(
        &say!("config.check-name"),
        &format!(
            "{}
",
            lines.join(
                "
"
            )
        ),
    );
    editor.set_status(say!("config.check-found", n));
}

/// **Whether the keys a table took are news**: they differ from the ones
/// last said under the same project config, which `dir`'s `taken-keys` file
/// keeps. Saying them every start-up would say the same thing to someone who
/// chose it; a config that takes no key forgets its record, so taking them
/// again is said again.
///
/// **One record per project config** (`scope`, `None` for a project without
/// one). The tables themselves are read from the global config only, but
/// what they take is not: a project's `keymap` or `[keys.flavor]` decides
/// which commands sit under the keys, so two projects can take different
/// keys with the same tables. A single record would flip at every switch
/// between them and say both again each time. Keyed by the config file
/// rather than the folder, because folders without one all take the same
/// keys: opening yumete in a new folder is no news.
///
/// The file holds one `scope<TAB>key` line per key; a line without a tab
/// belongs to no scope and is dropped at the next write.
pub fn taken_keys_are_news(
    taken: &[String],
    dir: &std::path::Path,
    scope: Option<&std::path::Path>,
) -> bool {
    let file = dir.join("taken-keys");
    // A tab or line break in the path would break the line it is written on.
    let scope = scope
        .map(|path| {
            path.to_string_lossy()
                .replace(['\t', '\n', '\r'], "\u{FFFD}")
        })
        .unwrap_or_default();
    let held = std::fs::read_to_string(&file).unwrap_or_default();
    let mut others: Vec<&str> = Vec::new();
    let mut said: Vec<&str> = Vec::new();
    for line in held.lines() {
        match line.split_once('\t') {
            Some((of, key)) if of == scope => said.push(key),
            Some(_) => others.push(line),
            None => {}
        }
    }
    if said.iter().copied().eq(taken.iter().map(String::as_str)) {
        return false;
    }
    let mine = taken
        .iter()
        .map(|key| format!("{scope}\t{}", key.replace(['\n', '\r'], " ")));
    let lines: Vec<String> = others.into_iter().map(str::to_string).chain(mine).collect();
    match lines.is_empty() {
        true => {
            let _ = std::fs::remove_file(&file);
        }
        false => {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(&file, lines.join("\n") + "\n");
        }
    }
    !taken.is_empty()
}

/// The config files that exist, global first — the order the loader reads
/// them in, so a reader sees them the way they are applied.
fn config_files(editor: &Editor) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let global = yumete_config::config_dir().join("config.toml");
    if global.is_file() {
        out.push(global);
    }
    out.extend(yumete_config::local_config_path(&editor.root()));
    out
}

/// `at = "word"` is not one of `names`, in the reader's language.
fn only(at: &str, word: &str, names: &[&str]) -> String {
    say!(
        "config.only-one-of",
        at,
        format!("\"{word}\""),
        names.join(&say!("cmd.takes.separator"))
    )
}

pub fn complaints(config: &Config) -> Vec<String> {
    let mut said = Vec::new();
    let word = config.editor.syntax.trim();
    if !word.is_empty() && yumete_core::syntax::Syntax::parse(word).is_none() {
        said.push(say!(
            "config.not-a-syntax",
            "[editor] syntax",
            format!("\"{word}\"")
        ));
    }
    for (name, language) in &config.syntax.by_name {
        if yumete_core::syntax::Syntax::parse(language).is_none() {
            said.push(say!(
                "config.not-a-syntax",
                format!("[syntax] {name}"),
                format!("\"{language}\"")
            ));
        }
    }
    let word = config.editor.table_rules.trim();
    if !word.is_empty() && yumete_core::table::Rules::parse(word).is_none() {
        said.push(only(
            "[editor] table_rules",
            word,
            &["off", "color", "line", "line dash", "line double"],
        ));
    }
    let word = config.editor.indent_hint.trim();
    if !word.is_empty() && yumete_core::zong::IndentHint::parse(word).is_none() {
        said.push(only(
            "[editor] indent_hint",
            word,
            &["none", "color", "symbol"],
        ));
    }
    let word = config.editor.auto_pairs.trim();
    if !word.is_empty() && yumete_core::editor::AutoPairs::parse(word).is_none() {
        said.push(only(
            "[editor] auto_pairs",
            word,
            &["off", "minimal", "basic", "full"],
        ));
    }
    let word = config.editor.undo_steps.trim();
    if !word.is_empty() && yumete_core::editor::UndoSteps::parse(word).is_none() {
        said.push(only(
            "[editor] undo_steps",
            word,
            yumete_core::editor::UndoSteps::NAMES,
        ));
    }
    let word = config.editor.status_count.trim();
    if !word.is_empty() && !matches!(word, "text" | "all" | "off") {
        said.push(only("[editor] status_count", word, &["text", "all", "off"]));
    }
    let word = config.editor.hud.trim();
    if !word.is_empty() && yumete_core::editor::Hud::parse(word).is_none() {
        said.push(only("[editor] hud", word, yumete_core::editor::Hud::NAMES));
    }
    let word = config.editor.inactive_status.trim();
    if !word.is_empty() && !matches!(word, "line" | "rule") {
        said.push(only("[editor] inactive_status", word, &["line", "rule"]));
    }
    let word = config.editor.table_cell.trim();
    if !word.is_empty() && !matches!(word, "wash" | "fill") {
        said.push(only("[editor] table_cell", word, &["wash", "fill"]));
    }
    let word = config.editor.preview_fit.trim();
    if !word.is_empty() && yumete_core::editor::PreviewFit::parse(word).is_none() {
        said.push(only("[editor] preview_fit", word, &["width", "page"]));
    }
    said
}

/// **How the page looks, as the `:` commands that would set it**,
/// without the colon: the layout, the `:view-*` settings (not `:preview`,
/// which starts a server) and the theme. Order matters where one sets another:
/// `view-wrap-width 40` turns wrapping on, so the width comes before the
/// switch. The switches are written `on`/`off`, which only the replay reads
/// ([`yumete_core::command::setting`]): typed, they are plain toggles.
fn view_lines(editor: &Editor) -> Vec<String> {
    use yumete_core::editor::Hud;
    use yumete_core::zong::Layout;
    let on = |b: bool| if b { "on" } else { "off" };
    let marks = editor.scrollbar_marks();
    vec![
        // What was chosen, not what this buffer shows: a program file or a
        // drawn table is horizontal whatever the reader chose: quitting on a
        // `.rs` must not keep `horizontal` over a vertical config.
        match editor.layout_chosen() {
            Layout::Vertical => "vertical on".to_string(),
            Layout::Horizontal => "vertical off".to_string(),
        },
        format!("view-wrap-width {}", editor.measure().unwrap_or(0)),
        format!("view-wrap {}", on(editor.soft_wrap())),
        format!("view-centre {}", on(editor.centre())),
        format!("view-scrollbar {}", on(editor.scrollbar())),
        format!("view-heading-path {}", on(editor.heading_path())),
        // One line a kind, so the session keeps only the kinds turned.
        format!("view-scrollbar-marks search {}", on(marks.search)),
        format!("view-scrollbar-marks listing {}", on(marks.listing)),
        format!("view-scrollbar-marks selections {}", on(marks.selections)),
        format!("view-scrollbar-marks changes {}", on(marks.changes)),
        format!("view-scrollbar-marks problems {}", on(marks.problems)),
        match editor.rulers() {
            [] => "rulers off".to_string(),
            at => format!(
                "rulers {}",
                at.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        },
        format!("view-wrap-height {}", editor.zong_measure().unwrap_or(0)),
        format!("view-pages-vertical {}", editor.pages_vertical()),
        format!("view-pages-horizontal {}", editor.pages_horizontal()),
        format!("view-margin {}", editor.margin().name()),
        format!("view-hanging {}", on(editor.hanging_punctuation())),
        format!("view-numbers-fill {}", on(editor.number_fill())),
        format!("line-numbers {}", editor.line_numbers().name()),
        format!("view-focus {}", on(editor.focus())),
        format!("view-typewriter {}", on(editor.typewriter())),
        format!(
            "view-hud {}",
            match editor.hud() {
                Hud::Off => "off",
                Hud::Basic => "basic",
                Hud::Full => "full",
            }
        ),
        format!("view-sentence {}", on(editor.sentences())),
        format!("view-punct {}", on(editor.notes())),
        format!("view-meter {}", on(editor.meter())),
        format!("view-diff {}", on(editor.diff_gutter())),
        format!("view-code {}", on(editor.code_colours())),
        format!("view-line-breaks {}", on(editor.line_breaks())),
        match editor.long_line() {
            Some(upto) => format!("view-long-line {upto}"),
            None => "view-long-line off".to_string(),
        },
        format!("preview-fit {}", editor.preview_fit().name()),
        format!("preview-theme {}", on(editor.preview_theme())),
        format!("preview-vertical {}", on(editor.preview_vertical())),
    ]
}

/// **What the session keeps of how the page looks**: each line of
/// `view_lines` the config would not give, then the theme that `:theme`,
/// `:theme-mode` or `:theme-fill` chose. What the config gives is worked out on
/// a fresh editor with the config applied, so a `:reload-config` part-way
/// through is counted, and a setting put back the way the config has it is
/// not kept.
pub fn view_to_keep(editor: &Editor, config: &Config) -> Vec<String> {
    let given = view_lines(&as_configured(config));
    let lines = view_lines(editor);
    // **The wrap width and the switch go together**: a
    // kept `view-wrap-width 40` without its `view-wrap off` turned wrapping
    // on when replayed, since a width turns it on.
    let wrapping = |l: &String| l.starts_with("view-wrap ") || l.starts_with("view-wrap-width ");
    let wrap_differs = lines
        .iter()
        .filter(|l| wrapping(l))
        .any(|l| !given.contains(l));
    let mut keep: Vec<String> = lines
        .into_iter()
        .filter(|line| !given.contains(line) || (wrap_differs && wrapping(line)))
        .collect();
    // **Not what the config says already**: a chosen
    // theme or mood the config gives too was kept, and then outlived a later
    // change to the config.
    let name = crate::theme::name(config);
    if crate::theme::snapshot().is_some() && name != config.theme.name {
        keep.push(format!("theme {name}"));
    }
    let configured = match config.theme.mode {
        yumete_config::Mode::Auto => "system",
        yumete_config::Mode::Dark => "dark",
        yumete_config::Mode::Light => "light",
    };
    if let Some(mood) = crate::theme::chosen_mood().filter(|&mood| mood != configured) {
        keep.push(format!("theme-mode {mood}"));
    }
    if let Some(fill) = crate::theme::chosen_fill() {
        keep.push(format!("theme-fill {}", if fill { "on" } else { "off" }));
    }
    keep
}

/// A fresh editor with `config` applied: what the config gives.
///
/// Warning: **The editor half only**: the whole of
/// [`apply`] also asks the terminal about ambiguous widths and sets the
/// process's language, and this runs at every quit, after the terminal has
/// been handed back: a 120 ms wait, and over ssh a late reply printed at the
/// shell prompt.
fn as_configured(config: &Config) -> Editor {
    let mut plain = Editor::new();
    apply_to_editor(config, &mut plain, None);
    plain
}

/// **Every view setting back the way the config has it**, for
/// `:reload-config`. [`apply`] sets only what a config writes, so without this
/// a page count, `:view-focus` or `:view-hud` set by command would outlive the
/// reload that was meant to undo it. The status line is the reload's to fill.
pub fn view_back_to_config(editor: &mut Editor, config: &Config) {
    let was = editor.status().to_string();
    // Asked afresh before each line: one line can change
    // another (`view-wrap-width 0` turns wrapping on), so what was true before the
    // first is not true before the third. Quietly, so a setting that needs
    // 竪排 is put back on a horizontal page too.
    for line in view_lines(&as_configured(config)) {
        if !view_lines(editor).contains(&line) {
            editor.execute_quietly(&format!(":{line}"));
        }
    }
    editor.set_status(was);
}

pub fn apply(
    config: &Config,
    editor: &mut Editor,
    layout: Option<yumete_core::zong::Layout>,
    language: Option<yumete_core::messages::Language>,
) {
    apply_to_the_process(config, language);
    editor.set_config_file(yumete_config::config_dir().join("config.toml"));
    apply_to_editor(config, editor, layout);
}

thread_local! {
    /// The language `--lang` asked for, kept for the reloads that come later
    /// and pass none. Per thread, so a test that passes one does not reach
    /// the tests after it.
    static HELD_LANGUAGE: std::cell::Cell<Option<yumete_core::messages::Language>> =
        const { std::cell::Cell::new(None) };
}

/// The language asked for on the command line: this one, kept, or the one
/// kept from an earlier call when none is asked now.
fn held(asked: Option<yumete_core::messages::Language>) -> Option<yumete_core::messages::Language> {
    match asked {
        Some(language) => {
            HELD_LANGUAGE.with(|held| held.set(Some(language)));
            Some(language)
        }
        None => HELD_LANGUAGE.with(std::cell::Cell::get),
    }
}

/// The settings that belong to the process rather than to one editor.
fn apply_to_the_process(config: &Config, language: Option<yumete_core::messages::Language>) {
    // 進程級的那幾個：不屬於某一個 editor，但同樣是配置說了算。
    if !config.ime.data_dirs.is_empty() {
        yumete_config::set_data_dirs(config.ime.data_dirs.clone());
    }
    // **這三格也在這裏推，不只啓動那一趟**。不推的話，面板裏改了界面語言、歧義
    // 寬度或顯示注音，存盤，`:reload-config`——屏幕上寫着「設定重讀了」，而那
    // 三樣原封不動。這一支的開頭就寫着「每一項設定，推一遍」，漏掉的那幾項正是
    // 「加一個設定要動三處，漏了第三處」那一族。
    yumete_core::set_ambiguous_wide(match config.editor.ambiguous_width {
        yumete_config::Ambiguity::Wide => true,
        yumete_config::Ambiguity::Narrow => false,
        // 只有終端自己知道它的字體把 `—` 和 `…` 畫成幾格。問不出來就當窄的：
        // 正文本來就是那麼排的，至少光標落在字上。
        yumete_config::Ambiguity::Auto => {
            crate::ambiguous::ask_the_terminal_about_width().unwrap_or(false)
        }
    });
    // **`--lang` holds for the whole run**: with `--lang=zh`, `:w` in the
    // settings panel reloads the config, and the screen must not turn to the
    // locale's English. The flag was typed for this
    // run; a reload is part of the run.
    let language = held(language);
    // **`auto` is the locale's**: an English system starts in
    // English, a Chinese one in its own script.
    let language =
        language.or_else(|| yumete_core::messages::Language::parse(&config.editor.language));
    let language = match config.editor.language.trim() {
        "auto" | "" => language.or_else(|| Some(the_locale())),
        _ => language,
    };
    if let Some(language) = language {
        yumete_core::messages::set_language(language);
    }
}

/// The language the locale asks for — in a test build, always 繁體.
///
/// Warning: **The language is process-wide, and the tests share a process.**
/// A test that reloads a default config would otherwise switch every test
/// after it into the machine's locale — English here, something else in CI —
/// and they assert on the text they see.
#[cfg(not(test))]
fn the_locale() -> yumete_core::messages::Language {
    yumete_core::messages::locale_language()
}

#[cfg(test)]
fn the_locale() -> yumete_core::messages::Language {
    yumete_core::messages::Language::Traditional
}

/// **The config's keys, laid on an editor**: the bindings, the preset and
/// the flavour, and nothing that asks the terminal or sets the process — so
/// an import can see where its keys put yumete's commands.
pub fn lay_keys(config: &Config, editor: &mut Editor) {
    editor.lay_keys_once(|editor| {
        editor.set_key_aliases(config.keys.normal.clone());
        editor.set_select_aliases(config.keys.select.clone());
        editor.set_key_labels(config.keys.labels.clone());
        editor.set_key_shapes(config.keys.shapes.clone());
        editor.set_insert_aliases(config.keys.insert.clone());
        for (keymap, own) in [
            (yumete_cjk::KeyPreset::Helix, &config.keys.helix),
            (yumete_cjk::KeyPreset::Vim, &config.keys.vim),
        ] {
            editor.set_keymap_aliases(
                keymap,
                own.normal.clone(),
                own.select.clone(),
                own.insert.clone(),
            );
            editor.set_keymap_labels(keymap, own.labels.clone());
            editor.set_keymap_shapes(keymap, own.shapes.clone());
        }
        editor.set_table_aliases(config.keys.table.clone());
        editor.set_key_preset(config.keys.preset);
        // **`d`/`c` 進不進寄存器**（`:yank-on-delete`）。和上面兩句同一族：
        // 鍵位那一層的事，所以擺在一起。
        editor.set_flavor(config.keys.flavor.clone());
    });
}

/// The settings that belong to one editor.
pub(crate) fn apply_to_editor(
    config: &Config,
    editor: &mut Editor,
    layout: Option<yumete_core::zong::Layout>,
) {
    // **`remember = false` takes hold without a restart**: unticked in the
    // panel, the session is not written at the next quit.
    // Only off: turning it on needs the session's place, worked out at start.
    if !config.editor.remember {
        editor.set_remembering(false);
    }
    // How much ruby is laid out. Both ruby syntaxes are always read, so
    // there is no per-dialect switch here.
    editor
        .execute(match config.editor.show_ruby {
            true => ":ruby-render full",
            // 中階，不是 `off`：沒人要看的讀音也還是讀音，所以字數知道「錢塘」是
            // 兩個字而標記一個都不是（#283）。
            false => ":ruby-render basic",
        })
        .ok();
    // The key trees are laid once, after every setter.
    lay_keys(config, editor);
    use yumete_core::actions::Place;
    editor.set_place_bindings(Place::Prompt, config.keys.prompt.clone());
    editor.set_place_bindings(Place::Picker, config.keys.picker.clone());
    editor.set_place_bindings(Place::PickerList, config.keys.picker_list.clone());
    editor.set_place_bindings(Place::Sidebar, config.keys.sidebar.clone());
    editor.set_place_bindings(Place::Field, config.keys.field.clone());
    editor.set_place_bindings(Place::Preview, config.keys.preview.clone());
    editor.set_place_inheritance(config.keys.inherit);
    editor.set_which_wrap(config.editor.which_wrap.clone());
    editor.set_layout(layout.unwrap_or(config.editor.layout));
    // **0 is a value here, not 「unset」**: the factory values in `Editor` are
    // the config's own 0 — no indent, the window's width — so pushing the 0
    // is pushing the factory value, and a 0 saved from the panel, or a reset
    // with `r`, takes effect on the reload that follows.
    editor.set_indent(config.editor.indent);
    // Warning: **1 is a page count, not 「unset」**: set back to 1 in the
    // panel, two pages must not stay.
    if config.editor.pages_vertical > 0 {
        editor.set_pages_vertical(config.editor.pages_vertical);
    }
    editor.set_word_completion(config.editor.word_completion);
    if config.editor.pages_horizontal > 0 {
        editor.set_pages_horizontal(config.editor.pages_horizontal);
    }
    // The 縱 length keeps its guard: the event loop works it out from the
    // config before every key and every frame (`vertical::zong_length_for`,
    // where 0 is the window's), so a 0 here would only be a one-縱 grid until
    // then.
    if config.editor.zong_length > 0 {
        editor.set_zong_length(config.editor.zong_length);
    }
    editor.set_measure((config.editor.measure > 0).then_some(config.editor.measure));
    editor.set_hard_wrap(config.editor.hard_wrap);
    editor.set_line_numbers_baseline(match config.editor.line_numbers {
        yumete_config::LineNumbers::Absolute => yumete_core::editor::LineNumbers::Absolute,
        yumete_config::LineNumbers::Relative => yumete_core::editor::LineNumbers::Relative,
        yumete_config::LineNumbers::None => yumete_core::editor::LineNumbers::None,
    });
    let export = &config.export;
    editor.set_export_settings(yumete_core::export::Settings {
        vertical: export.vertical,
        hanging: export.hanging,
        ruby_html: export.ruby_html,
        ruby_typst: export.ruby_typst,
        ruby_markdown: export.ruby_markdown,
        latin: match export.vertical_latin {
            yumete_config::VerticalLatin::Turn => yumete_core::export::Latin::Turn,
            yumete_config::VerticalLatin::Jlreq => yumete_core::export::Latin::Jlreq,
        },
        paper: yumete_core::export::Paper {
            width: export.page.0,
            height: export.page.1,
        },
        fonts: export.font_family.clone(),
    });
    editor.set_indent_width(config.editor.indent_width);
    editor.set_tab_spaces(config.editor.tab_spaces);
    editor.set_tab_stop(config.editor.tab_width);
    editor.set_tatechuyoko(config.editor.tatechuyoko);
    editor.set_heading_folds(config.editor.heading_folds);
    editor.set_block_comment_lines(config.editor.block_comment_lines);
    editor.set_vertical_keys(config.editor.vertical_keys);
    editor.set_code_colours(config.editor.code_highlight);
    editor.set_hanging_punctuation(config.editor.hanging_punctuation);
    editor.set_soft_wrap(config.editor.soft_wrap);
    editor.set_insert_final_newline(config.editor.insert_final_newline);
    editor.set_keeping_history(config.editor.history);
    editor.set_picker_browse(config.editor.picker_browse);
    // Warning: `--syntax` 是**這一趟**的答案，比配置大——所以 `main.rs` 在這一支之後
    // 再設一次。這裏設的是配置說的那一個，重載纔認得出它改了。
    editor.set_default_syntax(yumete_core::syntax::Syntax::parse(&config.editor.syntax));
    editor.set_syntax_by_name(
        config
            .syntax
            .by_name
            .iter()
            .filter_map(|(name, language)| {
                yumete_core::syntax::Syntax::parse(language).map(|s| (name.clone(), s))
            })
            .collect(),
    );
    editor.set_autosave(config.editor.autosave);
    editor.set_reload_auto(config.editor.reload_auto);
    editor.set_smart_case(config.editor.smart_case);
    editor.set_fuzzy_search(config.editor.fuzzy_search);
    editor.set_wheel_step(config.editor.wheel_step);
    editor.set_margin(config.editor.margin);
    editor.set_word_level(config.editor.word_level);
    editor.set_segmentation_visible(config.editor.show_segmentation);
    editor.set_word_mark(config.editor.word_mark);
    if let Some(rules) = yumete_core::table::Rules::parse(&config.editor.table_rules) {
        editor.set_table_rules(rules);
    }
    editor.set_table_row_lines(config.editor.table_row_lines);
    editor.set_number_fill(config.editor.line_number_fill);
    editor.set_line_breaks(config.editor.show_line_breaks);
    editor.set_centre(config.editor.centre_measure);
    editor.set_scrollbar(config.editor.scrollbar);
    editor.set_heading_path(config.editor.heading_path);
    if let Some(how) = yumete_core::editor::Hud::parse(&config.editor.hud) {
        editor.set_hud(how);
    }
    editor.set_scrollbar_marks(yumete_core::editor::ScrollbarMarks::from_words(
        &config.editor.scrollbar_marks,
    ));
    editor.set_rulers(config.editor.rulers.clone());
    editor.set_diff_gutter(config.editor.diff_gutter);
    editor.set_diff_fold(config.editor.diff_fold);
    editor.set_modeline(config.editor.modeline);
    editor.set_editorconfig(config.editor.editorconfig);
    if let Some(level) =
        yumete_core::problem::level_from_word(&config.editor.end_of_line_diagnostics)
    {
        editor.set_end_of_line_diagnostics(level);
    }
    if let Some(hint) = yumete_core::zong::IndentHint::parse(&config.editor.indent_hint) {
        editor.set_indent_hint(hint, Some(config.editor.indent_symbol.clone()));
    }
    if let Some(steps) = yumete_core::editor::UndoSteps::parse(&config.editor.undo_steps) {
        editor.set_undo_steps(steps);
    }
    if let Some(level) = yumete_core::editor::AutoPairs::parse(&config.editor.auto_pairs) {
        editor.set_auto_pairs(level);
    }
    if let Some(fit) = yumete_core::editor::PreviewFit::parse(&config.editor.preview_fit) {
        editor.set_preview_fit(fit);
    }
    editor.set_preview_theme(config.editor.preview_theme);
    editor.set_preview_vertical(config.editor.preview_vertical);
    editor.set_preview_fonts(&config.editor.preview_font_family);
    editor.set_usage_groups(config.editor.usage_groups.clone());
    editor.set_ghost_text_on(config.ghost_text.on);
}

/// **The settings the input method keeps**, for the same reason as [`apply`].
///
/// Warning: **碼表不在這裏。** `[ime] scheme` 換一個要讀幾十兆的表，那是一件看得見的
/// 事（`:yume-scheme` 自己會報進度），不是一次重載順手做的。重載改得動的是面板
/// 那幾格——它們是純設定，不碰磁盤。
pub fn apply_ime(config: &Config, ime: &mut crate::ImeSession) {
    ime.set_page_size(config.panel.page_size);
    // The modes, not the mode in force: that is the writer's, moved with `/`,
    // and a reload is not a reason to move it back.
    ime.set_annotation_modes(&config.ime.annotation_modes);
    ime.set_panel_display(config.panel.display);
    ime.set_inline_preedit(config.panel.inline_preedit);
    // **上屏方式也在這裏推**，不只啓動那一趟（`main.rs` 的 `load`）：不然面板裏
    // 改了上屏方式、存了、`:reload-config`，屏幕上說「設定重讀了」而那一格原封不動。
    //
    // `None` 要一路傳下去，不能折成一個值：配置沒說話的時候，意思是「這個方案
    // 自己說了算」，而不是「拿拼音的整句去套每一個形碼方案」。
    ime.set_commit_strategy(
        config
            .ime
            .commit
            .as_deref()
            .and_then(yumete_ime::CommitStrategy::from_str_tag),
    );
    // 字集過濾、排序與整句字集軌, picked in the panel.
    ime.set_charsets(yumete_ime::Charsets::from_words(
        &config.ime.charset,
        &config.ime.charset_sort,
        &config.ime.lanes,
    ));
    // 單字派, both copies, and the words 主單副詞 still shows.
    ime.set_single_chars(yumete_ime::SingleChars::from_words(
        &config.ime.single_char,
        &config.ime.sentence_single_char,
        &config.ime.word_show,
    ));
    // Whether what is learned is kept, yumete's own files beside the app's.
    ime.set_learn(config.ime.learn);
}

/// **單字派 is pushed by a reload** — both copies and `word_show`, read
/// from the config words.
#[cfg(test)]
#[test]
fn single_char_is_pushed_from_the_config() {
    let config = Config::from_toml(
        "[ime]\nsingle_char = \"strict\"\nsentence_single_char = \"primary\"\nword_show = [\"three\"]\n",
    );
    let mut ime = crate::ImeSession::from_table_text(yumete_ime::Scheme::LINGMING, "a 啊\n");
    apply_ime(&config, &mut ime);
    let got = ime.single_chars();
    assert_eq!(got.char_by_char, yumete_ime::SingleCharMode::Strict);
    assert_eq!(got.sentence, yumete_ime::SingleCharMode::Primary);
    assert!(got.word_show.show_three && !got.word_show.show_two);
}

/// **`[ime] learn` is pushed by a reload**, off at the factory.
#[cfg(test)]
#[test]
fn learning_is_pushed_from_the_config() {
    let mut ime = crate::ImeSession::from_table_text(yumete_ime::Scheme::LINGMING, "a 啊\n");
    apply_ime(&Config::default(), &mut ime);
    assert!(!ime.learn());
    apply_ime(&Config::from_toml("[ime]\nlearn = true\n"), &mut ime);
    assert!(ime.learn());
}

#[cfg(test)]
mod every_setting_is_pushed_here {
    /// **`:reload-config` 推得到的，和啓動時推的，要是同一批**。
    ///
    /// 這一支開頭就寫着「每一項設定，推一遍」，而四樣東西最容易只留在 `main.rs`
    /// 的啓動那一段：界面語言、歧義寬度、顯示注音＋注音寫法、輸入法上屏方式。
    /// 那樣面板裏改了、存了、`:reload-config`——屏幕上寫着「設定重讀了」，那四樣
    /// 原封不動。這是「加一個設定要動三處，漏了第三處」那一族。
    ///
    /// 釘的是**源碼**：那幾個推送器只許在這個檔裏叫，不許散回啓動那一段去。源碼
    /// 比行為好釘——這四樣是進程級的全局，測試裏撥一下會弄紅鄰居。
    #[test]
    fn the_startup_path_pushes_nothing_this_one_does_not() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let main = std::fs::read_to_string(format!("{root}/crates/yumete/src/main.rs"))
            .expect("the front end's main");
        let here = std::fs::read_to_string(format!("{root}/crates/yumete-tui/src/settings.rs"))
            .expect("this file");
        // **問的是「推」那一句，不是那個名字**。拿名字在整個 `main.rs` 上搜會撞上
        // `--help` 那一大段字——那裏寫着 `:ruby-render off|basic|full` 這種行，而
        // 没有任何東西跑回啓動那一段。釘的是命令串，命令串只出現在真去推它的地方。
        let (what, needle) = ("顯示注音", "\":ruby-render ");
        assert!(here.contains(needle), "{what} 要在這個檔裏推：{needle}");
        assert!(
            !main.contains(needle),
            "{what} 又跑回啓動那一段了（{needle}）——那樣 `:reload-config` 就推不到它"
        );
        // 這三樣兩頭都有，而且必須。前兩個要趕在第一幀／第一句話之前；上屏方式
        // 是因為啓動那一趟會把整個輸入法會話**換掉**（`ImeSession::language_only`），
        // 換完的那一個沒聽過 `apply_ime`。所以釘的是「這個檔裏也有」，不是「那邊
        // 沒有」。
        for needle in [
            "set_ambiguous_wide",
            "messages::set_language",
            "set_commit_strategy",
            "set_charsets",
            "set_single_chars",
        ] {
            assert!(here.contains(needle), "{needle} 要在這個檔裏也推一遍");
        }
    }
}

/// **`--lang` outlives a reload**: `:w` in the settings panel does not turn
/// a `--lang=zh` session English. Asked of `held`
/// rather than of the process's language, which the tests share.
#[cfg(test)]
mod held_language_tests {
    use yumete_core::messages::Language;

    #[test]
    fn a_language_asked_for_is_kept_for_the_reloads_after_it() {
        assert_eq!(super::held(None), None, "nothing asked, nothing kept");
        assert_eq!(
            super::held(Some(Language::Simplified)),
            Some(Language::Simplified)
        );
        assert_eq!(
            super::held(None),
            Some(Language::Simplified),
            "a reload passes none"
        );
        assert_eq!(
            super::held(Some(Language::English)),
            Some(Language::English)
        );
        assert_eq!(super::held(None), Some(Language::English));
    }
}

#[cfg(test)]
mod config_watch_tests {
    use super::ConfigWatch;
    use yumete_core::editor::Editor;
    use yumete_core::problem::Severity;
    use yumete_core::TextStore as _;

    /// **Which files the checker owns.** Too wide and it would complain about
    /// somebody else's `config.toml`; too narrow and the one file a reader
    /// actually edits goes unchecked.
    #[test]
    fn it_knows_a_yumete_config_from_any_other_toml() {
        // **The global one is asked for, not spelt out**: where it lives
        // depends on `XDG_CONFIG_HOME` and on the platform, and a literal
        // here would pass on one machine and fail on the next.
        let global = yumete_config::config_dir().join("config.toml");
        assert!(ConfigWatch::is_a_config(&global), "{}", global.display());
        // An import's file beside it, and only beside it.
        for name in ["config.imported.toml", "config.imported-2.toml"] {
            let beside = yumete_config::config_dir().join(name);
            assert!(ConfigWatch::is_a_config(&beside), "{}", beside.display());
            assert!(
                !ConfigWatch::is_a_config(&std::path::Path::new("/book").join(name)),
                "{name} elsewhere"
            );
        }
        let yes = [
            "/book/.yumete/config.toml",
            ".yumete/config.toml",
            "/book/.yumete.toml",
        ];
        let no = [
            "/book/Cargo.toml",
            "/book/config.toml",
            "/book/.config/config.toml",
            "/book/.yumete/keys.toml",
            "/book/notes.md",
        ];
        for one in yes {
            assert!(ConfigWatch::is_a_config(std::path::Path::new(one)), "{one}");
        }
        for one in no {
            assert!(
                !ConfigWatch::is_a_config(std::path::Path::new(one)),
                "{one}"
            );
        }
    }

    /// **The keys a table took are said once per change**, and
    /// again after a config that took none.
    #[test]
    fn taken_keys_are_said_once_for_each_change() {
        let dir = std::env::temp_dir().join(format!("yumete-taken-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = vec!["<Space>f".to_string()];
        let fb = vec!["<Space>f".to_string(), "<Space>b".to_string()];
        assert!(super::taken_keys_are_news(&f, &dir, None), "the first time");
        assert!(
            !super::taken_keys_are_news(&f, &dir, None),
            "the same keys again"
        );
        assert!(super::taken_keys_are_news(&fb, &dir, None), "one more key");
        assert!(!super::taken_keys_are_news(&[], &dir, None), "none taken");
        assert!(
            super::taken_keys_are_news(&fb, &dir, None),
            "taken again after none"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **Two projects that take different keys are each told once**:
    /// switching between them says nothing more, and a change in one is
    /// said in that one only.
    #[test]
    fn taken_keys_are_remembered_for_each_project_config() {
        let dir =
            std::env::temp_dir().join(format!("yumete-taken-keys-scoped-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = std::path::Path::new("/书/甲/.yumete/config.toml");
        let b = std::path::Path::new("/书/乙/.yumete.toml");
        let f = vec!["<Space>f".to_string()];
        let fb = vec!["<Space>f".to_string(), "<Space>b".to_string()];
        assert!(
            super::taken_keys_are_news(&f, &dir, Some(a)),
            "project A, first time"
        );
        assert!(
            super::taken_keys_are_news(&fb, &dir, Some(b)),
            "project B, first time"
        );
        for _ in 0..3 {
            assert!(!super::taken_keys_are_news(&f, &dir, Some(a)), "back in A");
            assert!(!super::taken_keys_are_news(&fb, &dir, Some(b)), "back in B");
        }
        assert!(
            super::taken_keys_are_news(&f, &dir, None),
            "a folder with no project config"
        );
        assert!(
            !super::taken_keys_are_news(&f, &dir, None),
            "another such folder"
        );
        assert!(super::taken_keys_are_news(&fb, &dir, Some(a)), "A changed");
        assert!(!super::taken_keys_are_news(&fb, &dir, Some(b)), "B did not");
        assert!(
            !super::taken_keys_are_news(&[], &dir, Some(a)),
            "A takes none"
        );
        assert!(
            super::taken_keys_are_news(&fb, &dir, Some(a)),
            "A takes them again"
        );
        assert!(
            !super::taken_keys_are_news(&f, &dir, None),
            "the folders kept theirs"
        );
        // A line with no scope is no one's record.
        std::fs::write(dir.join("taken-keys"), "<Space>f\n").unwrap();
        assert!(
            super::taken_keys_are_news(&f, &dir, None),
            "an unscoped line is forgotten"
        );
        for scope in [None, Some(a)] {
            assert!(!super::taken_keys_are_news(&[], &dir, scope));
        }
        assert!(
            !dir.join("taken-keys").exists(),
            "nothing taken anywhere leaves no file"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`:check-config` — both files, without opening either**.
    #[test]
    fn check_config_lists_every_fault_with_its_line() {
        let dir = std::env::temp_dir().join(format!("yumete-check-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".yumete")).unwrap();
        std::fs::write(
            dir.join(".yumete").join("config.toml"),
            "[editor]\nindent = 50\nsyntax = \"klingon\"\n",
        )
        .unwrap();
        let mut ed = Editor::new();
        ed.set_root(&dir);

        ed.execute(":check-config").unwrap();
        super::answer_config_check(&mut ed);
        let page = ed.current_buffer().text();
        // The global config of the machine running this is listed too, and
        // what it says is not this test's business: only the project's lines
        // are counted, and a clean project opens nothing only when the global
        // one is clean as well.
        let project = dir.file_name().unwrap().to_string_lossy().to_string();
        let global = page.lines().filter(|line| !line.contains(&project)).count();
        // One line per fault, each `path:line: what`, **down the file**.
        let lines: Vec<&str> = page
            .lines()
            .filter(|line| line.contains(&project))
            .collect();
        assert_eq!(lines.len(), 2, "{page}");
        assert!(
            lines[0].contains(":2: ") && lines[0].contains("indent"),
            "{}",
            lines[0]
        );
        // The one whose rule is `yumete-core`'s, located the same way.
        assert!(
            lines[1].contains(":3: ") && lines[1].contains("syntax"),
            "{}",
            lines[1]
        );
        assert!(
            ed.status().contains(&(2 + global).to_string()),
            "{}",
            ed.status()
        );

        // **A clean config says so and opens nothing.**
        std::fs::write(
            dir.join(".yumete").join("config.toml"),
            "[editor]\nindent = 4\n",
        )
        .unwrap();
        let before = ed.current_buffer().id();
        ed.execute(":check-config").unwrap();
        super::answer_config_check(&mut ed);
        if global == 0 {
            assert_eq!(
                ed.current_buffer().id(),
                before,
                "no second page: {}",
                ed.status()
            );
        } else {
            assert!(
                !ed.current_buffer().text().contains(&project),
                "{}",
                ed.current_buffer().text()
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The error says what it costs; a warning is one key and says so.
    #[test]
    fn the_one_that_drops_the_file_says_that_it_does() {
        let fatal = ConfigWatch::faults("[editor]\nlayout = \"vertical\"\n\n[nope]\na = 1\n");
        assert_eq!(fatal.len(), 1);
        assert_eq!(fatal[0].severity, Severity::Error);
        assert_eq!(fatal[0].line, 3);
        assert!(
            fatal[0]
                .message
                .contains(&yumete_core::say!("config.whole-file-dropped")),
            "{}",
            fatal[0].message
        );
        assert_eq!(fatal[0].source.as_deref(), Some("yumete-config"));

        // **一句都不說的那一種**：文件好好的。
        assert!(ConfigWatch::faults("[editor]\nlayout = \"vertical\"\n").is_empty());

        // 這一格的規矩在 `yumete-core` 裏，`yumete-config` 看不見它——所以它走
        // 的是這個檔自己那一支 `complaints`，而行號照樣找得到。
        let core = ConfigWatch::faults("[editor]\nsyntax = \"klingon\"\n");
        assert_eq!(core.len(), 1, "{core:?}");
        assert_eq!(core[0].severity, Severity::Warn);
        assert_eq!(core[0].line, 1);
    }

    /// A session keeps the view settings the config would not give, and none
    /// that it would.
    #[test]
    fn the_session_keeps_only_what_differs_from_the_config() {
        let config = yumete_config::Config::default();
        let mut ed = yumete_core::Editor::new();
        super::apply(&config, &mut ed, None, None);
        let view = |ed: &yumete_core::Editor| -> Vec<String> {
            super::view_to_keep(ed, &config)
                .into_iter()
                .filter(|line| !line.starts_with("theme"))
                .collect()
        };
        assert!(view(&ed).is_empty(), "{:?}", view(&ed));
        ed.execute(":view-focus").unwrap();
        ed.execute(":view-pages-vertical 2").unwrap();
        ed.execute(":vertical").unwrap();
        assert_eq!(
            view(&ed),
            ["vertical on", "view-pages-vertical 2", "view-focus on"]
        );
        ed.execute(":view-focus").unwrap();
        assert_eq!(
            view(&ed),
            ["vertical on", "view-pages-vertical 2"],
            "put back, not kept"
        );

        // `:reload-config` puts the rest back too.
        ed.execute(":view-hud off").unwrap();
        super::view_back_to_config(&mut ed, &config);
        assert!(view(&ed).is_empty(), "{:?}", view(&ed));
    }

    /// **A 0 is applied by the reload**: `measure = 0` and `indent = 0`
    /// written by the panel put the window's width and no indent back.
    #[test]
    fn a_zero_in_the_config_is_applied_by_the_reload() {
        let mut config = yumete_config::Config::default();
        config.editor.measure = 40;
        config.editor.indent = 2;
        let mut ed = yumete_core::Editor::new();
        super::apply_to_editor(&config, &mut ed, None);
        assert_eq!(ed.measure(), Some(40));
        assert_eq!(ed.paragraph_indent(), 2);
        config.editor.measure = 0;
        config.editor.indent = 0;
        super::apply_to_editor(&config, &mut ed, None);
        assert_eq!(ed.measure(), None, "the window's width again");
        assert_eq!(ed.paragraph_indent(), 0, "no indent again");
    }

    /// **`[editor] centre_measure`**: on out of the box, `false` in the
    /// config keeps the page at the left edge, a `:view-centre` the config
    /// would not give is kept by the session, and the reload puts it back.
    #[test]
    fn the_centring_switch_comes_from_the_config_and_is_kept_by_the_session() {
        let mut config = yumete_config::Config::default();
        assert!(config.editor.centre_measure, "on out of the box");
        let mut ed = yumete_core::Editor::new();
        super::apply_to_editor(&config, &mut ed, None);
        assert!(ed.centre());
        config.editor.centre_measure = false;
        super::apply_to_editor(&config, &mut ed, None);
        assert!(!ed.centre(), "the config turns it off");
        ed.execute(":view-centre").unwrap();
        assert!(ed.centre(), "the bare command turns it round");
        let kept = super::view_to_keep(&ed, &config);
        assert!(kept.contains(&"view-centre on".to_string()), "{kept:?}");
        super::view_back_to_config(&mut ed, &config);
        assert!(!ed.centre(), "the reload puts the config's back");
    }

    /// **`[editor] scrollbar`**: on out of the box, `false` in the config
    /// gives the column back, a `:view-scrollbar` the config would not give
    /// is kept by the session, and the reload puts the config's back.
    #[test]
    fn the_scrollbar_switch_comes_from_the_config_and_is_kept_by_the_session() {
        let mut config = yumete_config::Config::default();
        assert!(config.editor.scrollbar, "on out of the box");
        let mut ed = yumete_core::Editor::new();
        super::apply_to_editor(&config, &mut ed, None);
        assert!(ed.scrollbar());
        config.editor.scrollbar = false;
        super::apply_to_editor(&config, &mut ed, None);
        assert!(!ed.scrollbar(), "the config turns it off");
        ed.execute(":view-scrollbar").unwrap();
        assert!(ed.scrollbar(), "the bare command turns it round");
        let kept = super::view_to_keep(&ed, &config);
        assert!(kept.contains(&"view-scrollbar on".to_string()), "{kept:?}");
        super::view_back_to_config(&mut ed, &config);
        assert!(!ed.scrollbar(), "the reload puts the config's back");
    }

    /// **`[editor] heading_path`**: off out of the box, `true` in the config
    /// keeps the row, a `:view-heading-path` the config would not give is
    /// kept by the session and put back by its replay, and the reload puts
    /// the config's back.
    #[test]
    fn the_heading_path_switch_comes_from_the_config_and_is_kept_by_the_session() {
        let mut config = yumete_config::Config::default();
        assert!(!config.editor.heading_path, "off out of the box");
        assert!(
            !yumete_config::Config::from_toml("").editor.heading_path
                && yumete_config::Config::from_toml("[editor]\nheading_path = true\n")
                    .editor
                    .heading_path,
            "the config reads it"
        );
        let mut ed = yumete_core::Editor::new();
        super::apply_to_editor(&config, &mut ed, None);
        assert!(!ed.heading_path());
        assert!(
            !super::view_to_keep(&ed, &config)
                .iter()
                .any(|l| l.starts_with("view-heading-path")),
            "what the config gives is not kept"
        );
        ed.execute(":view-heading-path").unwrap();
        assert!(ed.heading_path(), "the bare command turns it round");
        assert_eq!(ed.status(), yumete_core::say!("layout.heading-path-on"));
        let kept = super::view_to_keep(&ed, &config);
        assert!(
            kept.contains(&"view-heading-path on".to_string()),
            "{kept:?}"
        );
        let mut replayed = yumete_core::Editor::new();
        super::apply_to_editor(&config, &mut replayed, None);
        for line in &kept {
            replayed.execute_quietly(&format!(":{line}"));
        }
        assert!(replayed.heading_path(), "the session puts it back");
        super::view_back_to_config(&mut ed, &config);
        assert!(!ed.heading_path(), "the reload puts the config's back");
        config.editor.heading_path = true;
        super::apply_to_editor(&config, &mut ed, None);
        assert!(ed.heading_path(), "the config turns it on");
        ed.execute(":view-heading-path off").unwrap();
        assert_eq!(ed.status(), yumete_core::say!("layout.heading-path-off"));
        assert!(
            super::view_to_keep(&ed, &config).contains(&"view-heading-path off".to_string()),
            "off over a config that says on is kept too"
        );
    }

    /// **`[editor] scrollbar_marks`**: the config's kinds, the same five
    /// words as the command's; a kind turned by `:view-scrollbar-marks` is
    /// kept by the session as its own line, and the reload puts the
    /// config's back.
    #[test]
    fn the_scrollbar_marks_come_from_the_config_and_are_kept_by_the_session() {
        use yumete_core::editor::ScrollbarMarks;
        assert_eq!(
            yumete_config::SCROLLBAR_MARK_WORDS,
            ScrollbarMarks::WORDS,
            "one list of kinds"
        );
        let mut config = yumete_config::Config::default();
        let mut ed = yumete_core::Editor::new();
        super::apply_to_editor(&config, &mut ed, None);
        assert_eq!(ed.scrollbar_marks(), ScrollbarMarks::default());
        assert_eq!(
            ed.scrollbar_marks().words(),
            ["search", "listing", "selections"]
        );
        config.editor.scrollbar_marks = vec!["problems".into()];
        super::apply_to_editor(&config, &mut ed, None);
        assert_eq!(
            ed.scrollbar_marks().words(),
            ["problems"],
            "the config's kinds"
        );
        ed.execute(":view-scrollbar-marks changes on").unwrap();
        ed.execute(":view-scrollbar-marks selections on").unwrap();
        let kept = super::view_to_keep(&ed, &config);
        assert!(
            kept.contains(&"view-scrollbar-marks changes on".to_string()),
            "{kept:?}"
        );
        assert!(
            kept.contains(&"view-scrollbar-marks selections on".to_string()),
            "{kept:?}"
        );
        assert!(
            !kept
                .iter()
                .any(|l| l.starts_with("view-scrollbar-marks problems")),
            "not what the config gives: {kept:?}"
        );
        let mut replayed = yumete_core::Editor::new();
        super::apply_to_editor(&config, &mut replayed, None);
        for line in &kept {
            replayed.execute_quietly(&format!(":{line}"));
        }
        assert_eq!(
            replayed.scrollbar_marks(),
            ed.scrollbar_marks(),
            "the session puts it back"
        );
        super::view_back_to_config(&mut ed, &config);
        assert_eq!(
            ed.scrollbar_marks().words(),
            ["problems"],
            "the reload puts the config's back"
        );
    }

    /// **`[editor] rulers` with `:rulers` over it**: the config's columns
    /// out of the box; `:rulers` sets others, or none, for the session, which
    /// keeps them as its own line; the reload puts the config's back; and
    /// columns the config gives are not kept.
    #[test]
    fn the_rulers_come_from_the_config_and_the_command_sets_them_for_the_session() {
        let mut config = yumete_config::Config::default();
        let mut ed = yumete_core::Editor::new();
        super::apply_to_editor(&config, &mut ed, None);
        assert!(ed.rulers().is_empty(), "none out of the box");
        config.editor.rulers = vec![72];
        super::apply_to_editor(&config, &mut ed, None);
        assert_eq!(ed.rulers(), [72], "the config's");
        assert!(
            !super::view_to_keep(&ed, &config)
                .iter()
                .any(|l| l.starts_with("rulers")),
            "what the config gives"
        );
        ed.execute(":rulers").unwrap();
        assert_eq!(
            ed.rulers(),
            [80, 100],
            "bare is 80 and 100, over the config's"
        );
        assert_eq!(ed.status(), yumete_core::say!("rulers.on", "80 100"));
        let kept = super::view_to_keep(&ed, &config);
        assert!(kept.contains(&"rulers 80 100".to_string()), "{kept:?}");
        let mut replayed = yumete_core::Editor::new();
        super::apply_to_editor(&config, &mut replayed, None);
        for line in &kept {
            replayed.execute_quietly(&format!(":{line}"));
        }
        assert_eq!(replayed.rulers(), ed.rulers(), "the session puts it back");
        ed.execute(":rulers off").unwrap();
        assert!(ed.rulers().is_empty());
        assert_eq!(ed.status(), yumete_core::say!("rulers.off"));
        assert!(
            super::view_to_keep(&ed, &config).contains(&"rulers off".to_string()),
            "none is kept too"
        );
        super::view_back_to_config(&mut ed, &config);
        assert_eq!(ed.rulers(), [72], "the reload puts the config's back");
    }

    /// **The session and the reload**: the
    /// layout chosen, not the one a program file shows; the wrap width kept
    /// with its switch; a reload that puts wrapping and a 竪排-only setting
    /// back although one line changes another and the page is horizontal.
    #[test]
    fn the_session_and_the_reload_after_the_review() {
        let mut config = yumete_config::Config::default();
        config.editor.soft_wrap = false;
        let view = |ed: &yumete_core::Editor, config: &yumete_config::Config| -> Vec<String> {
            super::view_to_keep(ed, config)
                .into_iter()
                .filter(|line| !line.starts_with("theme"))
                .collect()
        };
        let fresh = |config: &yumete_config::Config| {
            let mut ed = yumete_core::Editor::new();
            super::apply_to_editor(config, &mut ed, None);
            ed
        };

        // A code file in front does not make the session say `horizontal`.
        let mut vertical = config.clone();
        vertical.editor.layout = yumete_core::zong::Layout::Vertical;
        let mut ed = fresh(&vertical);
        ed.set_syntax(yumete_core::syntax::Syntax::Code(
            yumete_core::code::Language::Rust,
        ));
        assert!(
            view(&ed, &vertical).is_empty(),
            "{:?}",
            view(&ed, &vertical)
        );

        // The width and the switch go together.
        let mut ed = fresh(&config);
        ed.execute(":view-wrap-width 40").unwrap();
        ed.execute(":view-wrap").unwrap();
        let kept = view(&ed, &config);
        assert!(
            kept.contains(&"view-wrap-width 40".to_string())
                && kept.contains(&"view-wrap off".to_string()),
            "{kept:?}"
        );

        // The reload puts wrapping back off after a width turned it on.
        let mut ed = fresh(&config);
        ed.execute(":view-wrap-width 40").unwrap();
        super::view_back_to_config(&mut ed, &config);
        assert!(!ed.soft_wrap(), "wrapping back off, as the config has it");

        // …and a 竪排-only setting, on a page the config turns horizontal.
        let mut ed = fresh(&config);
        ed.execute(":vertical").unwrap();
        ed.execute(":view-sentence").unwrap();
        assert!(ed.sentences());
        super::view_back_to_config(&mut ed, &config);
        assert!(!ed.sentences(), "put back although it needs 竪排");
        assert!(view(&ed, &config).is_empty(), "{:?}", view(&ed, &config));
    }
}

/// **The key tree read from a config**: tables are groups,
/// flat runs are held, and the menus say so.
#[cfg(test)]
mod key_tree_tests {
    use yumete_config::Config;
    use yumete_core::editor::Editor;
    use yumete_core::input::Key;
    use yumete_core::TextStore as _;

    /// An editor laid with `config`, which reads without a problem, holding
    /// `one two three` with the cursor at its start.
    fn laid(config: &str) -> Editor {
        let (config, problems) = Config::from_toml_saying(config);
        assert!(problems.is_empty(), "{problems:?}");
        let mut ed = Editor::new();
        super::apply_to_editor(&config, &mut ed, None);
        ed.on_key(Key::Char('i'));
        for c in "one two three".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Esc);
        ed.on_key(Key::Home);
        ed
    }

    fn press(ed: &mut Editor, keys: &str) {
        for c in keys.chars() {
            ed.on_key(Key::Char(c));
        }
    }

    /// The menu open now, as (title, [(keys, line)]).
    fn menu(ed: &Editor) -> (String, Vec<(String, String)>) {
        let (title, rows) = ed.pending_menu().expect("a menu");
        (
            title,
            rows.into_iter().map(|(k, v)| (k.into_owned(), v)).collect(),
        )
    }

    fn line_of<'a>(rows: &'a [(String, String)], keys: &str) -> Option<&'a str> {
        rows.iter()
            .find(|(k, _)| k == keys)
            .map(|(_, v)| v.as_str())
    }

    /// **`Space w` with the reader's keys under it still lists `C-w`'s**,
    /// and the reader's key is `C-w`'s too: one group, two doors.
    #[test]
    fn a_table_under_space_w_keeps_the_window_keys() {
        let mut ed = laid("[keys.normal.space.w]\nz = \"select_all\"\n");
        press(&mut ed, " w");
        let (_, rows) = menu(&ed);
        for keys in ["z", "v", "q"] {
            assert!(line_of(&rows, keys).is_some(), "{keys}: {rows:?}");
        }
        ed.on_key(Key::Esc);
        ed.on_key(Key::Ctrl('w'));
        press(&mut ed, "z");
        assert_eq!(ed.selection(), (0, 13), "C-w z is Space w z");
    }

    /// **A group moved to another key keeps the reader's keys**, a table of
    /// theirs in it included.
    #[test]
    fn a_moved_space_keeps_the_readers_tables() {
        let mut ed = laid(
            "[keys.normal]\n\";\" = \"@ \"\n\"<space>\" = \"@l\"\n\n[keys.normal.space.b]\nlabel = \"buffer\"\nd = \"select_all\"\n",
        );
        press(&mut ed, " ");
        assert_eq!(ed.cursor(), 1, "Space moves right");
        press(&mut ed, ";");
        let (_, rows) = menu(&ed);
        assert_eq!(line_of(&rows, "b"), Some("+buffer"), "{rows:?}");
        press(&mut ed, "bd");
        assert_eq!(ed.selection(), (0, 13));
    }

    /// **What a group's table gets wrong is said**: a
    /// `label` that is not text, one key written twice, and a table with no
    /// keys in it.
    #[test]
    fn a_groups_mistakes_are_said() {
        let (_, problems) = Config::from_toml_saying("[keys.normal.space.b]\nlabel = 3\n");
        assert!(
            problems.iter().any(|p| p.contains("label 只能是一段文字")),
            "{problems:?}"
        );

        let twice = "[keys.normal]\n\"<space>bx\" = \"move_line_down\"\n\n[keys.normal.space.b]\nx = \"move_line_up\"\n";
        let (_, problems) = Config::from_toml_saying(twice);
        assert!(
            problems.iter().any(
                |p| p.contains("[keys.normal.space.b] x 與 [keys.normal] <space>bx 是同一個鍵")
            ),
            "{problems:?}"
        );

        let ed = laid("[keys.normal.space.b]\ne = { label = \"no run\" }\nf = { run = \":write\", label = \"save\" }\n");
        let mistakes = ed.key_mistakes().join(" ");
        assert!(mistakes.contains("<Space>be 是空的鍵組"), "{mistakes}");
        let ed = laid("[keys.normal.space.w]\nlabel = \"windows\"\n");
        assert!(
            !ed.key_mistakes().join(" ").contains("空的鍵組"),
            "a built-in group renamed is not hollow"
        );
    }

    /// **A table grid's group that takes a key is said too**: `Q` replays a
    /// macro, and `[keys.table.Q]` takes it there.
    #[test]
    fn a_table_grids_group_says_the_key_it_took() {
        let ed = laid("[keys.table.Q]\nl = \"move_char_right\"\n");
        assert!(
            ed.taken_keys().iter().any(|k| k == "Q"),
            "{:?}",
            ed.taken_keys()
        );
    }

    /// **A moved Space menu says the key that opened it**, and a named key
    /// in a menu reads as the hint row writes it.
    #[test]
    fn a_moved_space_echoes_its_own_key_and_tab_reads_tab() {
        let mut ed = laid("[keys.normal]\n\";\" = \"space_mode\"\n\n[keys.normal.space.tab]\nlabel = \"tabs\"\nn = \":new\"\n");
        press(&mut ed, ";");
        assert_eq!(ed.typed_so_far(), ";");
        let (title, rows) = menu(&ed);
        assert_eq!(title, ";");
        assert_eq!(line_of(&rows, "Tab"), Some("+tabs"), "{rows:?}");
        ed.on_key(Key::Tab);
        assert_eq!(ed.typed_so_far(), ";Tab");
        ed.on_key(Key::Esc);
        press(&mut ed, " ");
        assert_eq!(ed.typed_so_far(), "␣", "Space itself still says Space");
    }

    /// **A count typed in a group is in the key echo**:
    /// `Space a b 3` says `␣ab3`, and `Backspace` takes the 3 back.
    #[test]
    fn a_count_in_a_group_is_echoed() {
        let mut ed = laid("[keys.normal.space.a.b]\nl = \"move_char_right\"\n");
        press(&mut ed, " ab3");
        assert_eq!(ed.typed_so_far(), "␣ab3");
        ed.on_key(Key::Backspace);
        assert_eq!(ed.typed_so_far(), "␣ab");
        press(&mut ed, "2l");
        assert_eq!(ed.cursor(), 2, "Space a b 2 l");
    }

    /// **A group with nothing in it is no group**:
    /// emptied by `inherit = false`, or holding only `no_op`, it closes as
    /// it opens, and the Space menu does not list it.
    #[test]
    fn an_empty_group_closes_as_it_opens() {
        for config in [
            "[keys.normal.space.t]\ninherit = false\n",
            "[keys.normal.space.t]\ninherit = false\nx = \"no_op\"\n",
        ] {
            let mut ed = laid(config);
            press(&mut ed, " ");
            let (_, rows) = menu(&ed);
            assert!(line_of(&rows, "t").is_none(), "{config}: {rows:?}");
            press(&mut ed, "t");
            assert!(
                ed.pending_menu().is_none(),
                "{config}: Space t waits for nothing"
            );
            press(&mut ed, "l");
            assert_eq!(ed.cursor(), 1, "{config}: l is l again");
        }
        let mut ed = laid("[keys.normal.Q]\nj = \"no_op\"\n");
        press(&mut ed, "Ql");
        assert_eq!(ed.cursor(), 1, "Q opened nothing, and l moved");
    }

    /// **`[keys.normal.space]` is the Space group's beside a flat
    /// `"<space>v"`**: with the Space menu on `\`, the
    /// flat run held the Space key, and the table's keys landed on it too.
    #[test]
    fn a_space_table_follows_the_group_beside_a_flat_space_run() {
        let mut ed = laid(
            "[keys]\npreset = \"vim\"\nflavor = \"off\"\n\n[keys.normal]\n\"<space>v\" = \"select_all\"\n\n[keys.normal.space]\nq = \"goto_line_end\"\n",
        );
        press(&mut ed, "\\");
        let (_, rows) = menu(&ed);
        assert!(line_of(&rows, "q").is_some(), "{rows:?}");
        press(&mut ed, "q");
        assert_eq!(ed.cursor(), 12, "\\ q");
        ed.on_key(Key::Home);
        press(&mut ed, " v");
        assert_eq!(ed.selection(), (0, 13), "Space v is still the flat run");
    }

    /// **Under vim with Space moving right, `\` is the Space group**, and
    /// `[keys.normal.space.b]` is reached by `\ b`.
    #[test]
    fn backslash_reaches_the_space_tables_under_vim() {
        let mut ed = laid(
            "[keys]\npreset = \"vim\"\nflavor = \"off\"\n\n[keys.normal.space.b]\nlabel = \"buffer\"\nd = \"select_all\"\n",
        );
        press(&mut ed, "\\b");
        let (title, rows) = menu(&ed);
        assert_eq!(title, "buffer");
        assert!(line_of(&rows, "d").is_some(), "{rows:?}");
        press(&mut ed, "d");
        assert!(ed.pending_menu().is_none());
        assert!(ed.selection().1 >= 12, "{:?}", ed.selection());
    }

    /// **A table takes its key, and a key its group lacks closes it**: with
    /// LazyVim's `Space f`, `Space f x` opens no picker, and the startup
    /// list says once what the table took.
    #[test]
    fn a_table_takes_its_key_and_says_so() {
        let mut ed = laid("[keys.normal.space.f]\nlabel = \"file/find\"\nn = \":new\"\n");
        press(&mut ed, " f");
        let (title, _) = menu(&ed);
        assert_eq!(title, "file/find");
        press(&mut ed, "x");
        assert!(ed.pending_menu().is_none(), "x closed the group");
        assert_eq!(
            ed.current_buffer().text(),
            "one two three",
            "and typed nothing"
        );
        assert_eq!(ed.cursor(), 0, "nor moved");
        let note = ed.taken_keys_note().expect("the table took a key");
        assert!(note.contains("<Space>f"), "{note}");
        assert!(
            ed.key_mistakes().is_empty(),
            "taking a key is not a mistake: {:?}",
            ed.key_mistakes()
        );
        // Several, and deeper ones, on one line by their whole path.
        let ed = laid(
            "[keys.normal.space.f]\nn = \":new\"\n[keys.normal.space.b]\nd = \":buffer-close\"\n",
        );
        let note = ed.taken_keys_note().expect("the tables took keys");
        assert!(
            note.contains("<Space>f") && note.contains("<Space>b"),
            "{note}"
        );
    }

    /// **A run written flat keeps the keys before it**: `"<space>bd"` holds
    /// after `Space b`, and a key that does not go on lets Space b's own
    /// meaning act, the reader's when they bound it.
    #[test]
    fn a_flat_run_holds_and_lets_go() {
        let mut ed = laid(
            "[keys.normal]\n\"<space>bd\" = \"select_all\"\n\"<space>b\" = \"move_char_right\"\n",
        );
        press(&mut ed, " bl");
        assert_eq!(ed.cursor(), 2, "Space b was the reader's, then l");
        press(&mut ed, " bd");
        assert_eq!(ed.selection(), (0, 13));
    }

    /// **`label` alone renames a built-in group**, on its parent's row as
    /// `+name` and as the title of its own menu.
    #[test]
    fn a_label_alone_renames_a_group() {
        let mut ed = laid("[keys.normal.space.w]\nlabel = \"windows\"\n");
        press(&mut ed, " ");
        let (_, rows) = menu(&ed);
        assert_eq!(line_of(&rows, "w"), Some("+windows"), "{rows:?}");
        press(&mut ed, "w");
        let (title, rows) = menu(&ed);
        assert_eq!(title, "windows");
        assert!(line_of(&rows, "v").is_some(), "its keys stay: {rows:?}");
    }

    /// **Backspace goes back a level** where the group has none of its own,
    /// and Space's own `⌫` still turns the page.
    #[test]
    fn backspace_goes_back_a_level() {
        let mut ed = laid("[keys.normal.space.g]\nlabel = \"git\"\n\n[keys.normal.space.g.h]\nlabel = \"hunks\"\np = \"show_change\"\n");
        press(&mut ed, " gh");
        assert_eq!(menu(&ed).0, "hunks");
        ed.on_key(Key::Backspace);
        assert_eq!(menu(&ed).0, "git");
        ed.on_key(Key::Backspace);
        assert!(menu(&ed).1.iter().any(|(k, _)| k == "f"), "back in Space");
        ed.on_key(Key::Esc);
        // Space w, then back to Space.
        press(&mut ed, " w");
        ed.on_key(Key::Backspace);
        assert!(
            menu(&ed)
                .1
                .iter()
                .any(|(k, v)| k == "w" && v.starts_with('+')),
            "{:?}",
            menu(&ed)
        );
        // Esc closes every level.
        press(&mut ed, "gh");
        ed.on_key(Key::Esc);
        assert!(ed.pending_menu().is_none());
    }

    /// **The menu keeps the config's order**; a key of the reader's over a
    /// built-in one keeps that row's place, and a command row says its own
    /// text.
    #[test]
    fn the_menu_keeps_the_configs_order() {
        let mut ed = laid(
            r#"[keys.normal.space]
z = "select_all"
"," = "buffer_picker"
f = { run = ":new", label = "scratch" }
q = ":quit"
"#,
        );
        press(&mut ed, " ");
        let (_, rows) = menu(&ed);
        let keys: Vec<&str> = rows.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys.first(), Some(&"f"), "f keeps its place: {keys:?}");
        assert_eq!(line_of(&rows, "f"), Some("scratch"));
        let at = |k: &str| keys.iter().position(|one| *one == k).unwrap_or(usize::MAX);
        let mut plain = laid("");
        press(&mut plain, " ");
        let factory: Vec<String> = menu(&plain).1.into_iter().map(|(k, _)| k).collect();
        let was = factory
            .iter()
            .position(|k| k == "z")
            .expect("the input method's row");
        assert_eq!(at("z"), was, "z keeps the input method's place: {keys:?}");
        assert_ne!(
            line_of(&rows, "z"),
            menu(&plain)
                .1
                .iter()
                .find(|(k, _)| k == "z")
                .map(|(_, v)| v.as_str())
        );
        assert!(
            at(",") < at("q"),
            "the new ones in the file's order: {keys:?}"
        );
        assert!(at("q") == keys.len() - 1, "{keys:?}");
    }

    /// **`sticky = true` keeps a group open**, and `inherit = false` takes
    /// a built-in group's own keys away.
    #[test]
    fn sticky_and_inherit() {
        let mut ed = laid(
            "[keys.normal.space.h]\nlabel = \"hydra\"\nsticky = true\nl = \"move_char_right\"\n",
        );
        press(&mut ed, " hll");
        assert_eq!(ed.cursor(), 2);
        assert_eq!(menu(&ed).0, "hydra", "still open");
        ed.on_key(Key::Esc);
        assert!(ed.pending_menu().is_none());

        let mut ed = laid("[keys.normal.g]\ninherit = false\nx = \"goto_last_line\"\n");
        press(&mut ed, "g");
        let (_, rows) = menu(&ed);
        assert_eq!(rows.len(), 1, "only the reader's: {rows:?}");
        press(&mut ed, "e");
        assert!(ed.pending_menu().is_none(), "g e is gone");
    }

    /// **A group left with no keys leaves its parent's menu**: `no_op` on
    /// each key of the merge-conflict group, or on the group's own key.
    #[test]
    fn an_empty_group_leaves_the_menu() {
        let mut ed = laid("[keys.normal.space.m]\no = \"no_op\"\nt = \"no_op\"\nb = \"no_op\"\n");
        press(&mut ed, " ");
        assert!(line_of(&menu(&ed).1, "m").is_none(), "{:?}", menu(&ed).1);
        let mut ed = laid("[keys.normal.space]\nw = \"no_op\"\n");
        press(&mut ed, " ");
        assert!(line_of(&menu(&ed).1, "w").is_none());
    }

    /// **The LazyVim page's config reads without a problem**, and its groups
    /// are `+name` rows on the Space menu.
    #[test]
    fn the_lazyvim_config_reads_and_shows_its_groups() {
        // CI checks the docs out beside the repo, as the site tests read them.
        let docs = match std::env::var_os("YUMETE_DOCS") {
            Some(dir) => std::path::PathBuf::from(dir),
            None => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../yumete-docs"),
        };
        let page = std::fs::read_to_string(docs.join("src/from/lazyvim.md"))
            .expect("the docs site beside yumete, with from/lazyvim.md");
        let mut config = String::new();
        let mut inside = false;
        for line in page.lines() {
            match (inside, line.trim()) {
                (false, "```toml") => inside = true,
                (true, "```") => inside = false,
                (true, _) => {
                    config.push_str(line);
                    config.push('\n');
                }
                _ => {}
            }
        }
        let mut ed = laid(&config);
        press(&mut ed, " ");
        let (_, rows) = menu(&ed);
        for (keys, name) in [
            ("b", "+buffer"),
            ("c", "+code"),
            ("f", "+file/find"),
            ("g", "+git"),
            ("s", "+search"),
            ("Tab", "+tabs"),
        ] {
            assert_eq!(line_of(&rows, keys), Some(name), "{rows:?}");
        }
        press(&mut ed, "g");
        assert_eq!(line_of(&menu(&ed).1, "h"), Some("+hunks"));
    }

    /// **A flat `"<space>…"` is the Space key**, as in 0.18: where Space is
    /// not the Space menu (vim at flavour off, `vim_space_menu = false`, a
    /// Space of the reader's) the run holds Space and waits. Only
    /// `[keys.normal.space]` is the Space group wherever it is opened.
    #[test]
    fn a_flat_space_run_is_the_space_key() {
        let flat =
            "[keys.normal]\n\"<space>x\" = \"select_all\"\n\"<space>ff\" = \"goto_line_end\"\n";
        for head in [
            "[keys]\npreset = \"vim\"\nflavor = \"off\"\n",
            "[keys]\npreset = \"vim\"\n[keys.flavor_items]\nvim_space_menu = false\n",
            "",
        ] {
            let mut ed = laid(&format!("{head}{flat}"));
            press(&mut ed, " x");
            assert_eq!(ed.selection(), (0, 13), "{head}");
            assert_eq!(
                ed.current_buffer().text(),
                "one two three",
                "nothing deleted: {head}"
            );
            ed.on_key(Key::Esc);
            ed.on_key(Key::Home);
            press(&mut ed, " ff");
            assert!(ed.cursor() >= 12, "{head}: {}", ed.cursor());
        }
        // Under vim at flavour off `\` is the Space group, and a flat run
        // of the Space key is not in it.
        let mut ed = laid(&format!(
            "[keys]\npreset = \"vim\"\nflavor = \"off\"\n{flat}"
        ));
        press(&mut ed, "\\");
        let (_, rows) = menu(&ed);
        let mut helix = laid(flat);
        press(&mut helix, " ");
        let says = line_of(&menu(&helix).1, "x")
            .expect("x in helix's Space menu")
            .to_string();
        assert!(rows.iter().all(|(_, v)| *v != says), "{rows:?}");
        // A Space of the reader's acts first when the run does not go on.
        let mut ed =
            laid("[keys.normal]\n\" \" = \"move_char_right\"\n\"<space>x\" = \"goto_line_end\"\n");
        press(&mut ed, " x");
        assert!(ed.cursor() >= 12, "the run: {}", ed.cursor());
        ed.on_key(Key::Home);
        press(&mut ed, " l");
        assert_eq!(ed.cursor(), 2, "Space, then l");
        // The table is the group, and `\` reaches it.
        let mut ed = laid(
            "[keys]\npreset = \"vim\"\nflavor = \"off\"\n[keys.normal.space]\nx = \"select_all\"\n",
        );
        press(&mut ed, "\\x");
        assert_eq!(ed.selection(), (0, 13));
    }

    /// **Two spellings into one group** (`"C-wz"`, `"<space>wz"`): the one
    /// later in the file wins, and startup says which it replaced.
    #[test]
    fn of_two_spellings_into_one_group_the_later_wins() {
        for (config, select) in [
            (
                "\"<space>wz\" = \"goto_file_end\"\n\"C-wz\" = \"select_all\"\n",
                true,
            ),
            (
                "\"C-wz\" = \"select_all\"\n\"<space>wz\" = \"goto_file_end\"\n",
                false,
            ),
        ] {
            let mut ed = laid(&format!("[keys.normal]\n{config}"));
            ed.on_key(Key::Ctrl('w'));
            press(&mut ed, "z");
            assert_eq!(ed.selection() == (0, 13), select, "{config}");
            ed.on_key(Key::Esc);
            ed.on_key(Key::Home);
            press(&mut ed, " wz");
            assert_eq!(ed.selection() == (0, 13), select, "{config}");
            let mistakes = ed.key_mistakes();
            let (kept, lost) = match select {
                true => ("<C-w>z", "<Space>wz"),
                false => ("<Space>wz", "<C-w>z"),
            };
            assert_eq!(mistakes.len(), 1, "{mistakes:?}");
            let at = |path: &str| mistakes[0].find(path);
            assert!(
                at(kept).is_some_and(|k| at(lost).is_some_and(|l| k < l)),
                "{mistakes:?}"
            );
        }
        // vim's two doors into Space, `\` and Space itself.
        for (config, select) in [
            (
                "\"<space>x\" = \"goto_line_end\"\n\"\\\\x\" = \"select_all\"\n",
                true,
            ),
            (
                "\"\\\\x\" = \"select_all\"\n\"<space>x\" = \"goto_line_end\"\n",
                false,
            ),
        ] {
            let mut ed = laid(&format!(
                "[keys]\npreset = \"vim\"\n[keys.normal]\n{config}"
            ));
            press(&mut ed, "\\x");
            let (from, to) = ed.selection();
            assert_eq!(from == 0 && to >= 12, select, "{config}: {from}..{to}");
            assert_eq!(ed.key_mistakes().len(), 1, "{config}");
        }
    }

    /// **A group stays the same group when the tree in force changes**:
    /// a sticky group whose key enters select mode keeps its own keys, not
    /// those of the node at its place in select mode's tree.
    #[test]
    fn a_sticky_group_survives_select_mode() {
        let mut ed = laid(
            "[keys.normal.space.h]\nlabel = \"hop\"\nsticky = true\nv = \"select_mode\"\nl = \"move_char_right\"\n\n[keys.select.\",\"]\nlabel = \"commasel\"\nx = \"select_all\"\n",
        );
        press(&mut ed, " hv");
        assert_eq!(menu(&ed).0, "hop");
        press(&mut ed, "l");
        assert_eq!(menu(&ed).0, "hop", "still the group");
        assert_eq!(ed.cursor(), 1, "l moved");
    }

    /// **A deep group's menu costs one look at each level**, not 2^24 menus
    /// for twenty-four unnamed levels.
    #[test]
    fn a_deep_menu_is_drawn_at_once() {
        let mut config = String::new();
        let mut path = String::from("[keys.normal.space.q");
        for _ in 0..24 {
            config.push_str(&format!(
                "{path}]\nx = \"select_all\"\ny = \"goto_file_end\"\n"
            ));
            path.push_str(".q");
        }
        let mut ed = laid(&config);
        let started = std::time::Instant::now();
        press(&mut ed, " ");
        let (_, rows) = menu(&ed);
        assert!(
            line_of(&rows, "q").is_some_and(|l| l.starts_with('+')),
            "{rows:?}"
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }

    /// **A label on vim's `Z` table titles the held `Z`'s menu.**
    #[test]
    fn a_label_on_vims_z_titles_its_menu() {
        let mut ed = laid(
            "[keys]\npreset = \"vim\"\n[keys.normal.Z]\nlabel = \"zed\"\nx = \"goto_file_end\"\n",
        );
        press(&mut ed, "Z");
        let (title, rows) = menu(&ed);
        assert_eq!(title, "zed");
        assert!(line_of(&rows, "x").is_some(), "{rows:?}");
    }

    /// **The startup note**: a `,` path is quoted, and a group a later
    /// line took back is not claimed.
    #[test]
    fn the_note_quotes_a_comma_and_forgets_a_group_taken_back() {
        let ed =
            laid("[keys.normal.\",\"]\nx = \"select_all\"\n[keys.normal.space.f]\nn = \":new\"\n");
        let note = ed.taken_keys_note().expect("the tables took keys");
        assert!(note.contains("\",\", <Space>f"), "{note}");
        let ed = laid("[keys]\npreset = \"vim\"\n[keys.normal.space.f]\nn = \":new\"\n[keys.vim.normal]\n\"<space>f\" = \"file_picker\"\n");
        assert_eq!(ed.taken_keys_note(), None);
        assert!(ed.key_mistakes().is_empty(), "{:?}", ed.key_mistakes());
    }

    /// **A key made a group is not shown for the action it had**: with
    /// `[keys.normal.space.f]`, `Space f` opens a group, so neither the
    /// palette nor `:keymap-actions` names it for `file_picker`.
    #[test]
    fn a_key_made_a_group_leaves_the_action_list() {
        // The column of the keymap in force: helix's, out of the box.
        let in_force = |ed: &mut Editor| -> String {
            ed.execute(":keymap-actions").unwrap();
            let listing = ed.current_buffer().text();
            let row = listing
                .lines()
                .find(|l| l.starts_with("| `file_picker`"))
                .expect("a row");
            row.split('|')
                .nth(3)
                .expect("the helix column")
                .trim()
                .to_string()
        };
        let mut plain = laid("");
        assert_eq!(in_force(&mut plain), "`Space f`");
        let mut ed = laid("[keys.normal.space.f]\nx = \"goto_file_start\"\n");
        assert_eq!(ed.keys_now("file_picker"), None);
        assert_eq!(in_force(&mut ed), "");
    }

    /// **A `[keys.vim.normal]` line holds in Visual mode too**:
    /// `ye --import vim` writes a vim reader's Normal-mode maps there, and
    /// says so. Not under helix's keys.
    #[test]
    fn a_vim_normal_line_holds_in_visual_mode() {
        let line = "[keys.vim.normal]\nQ = \"goto_line_end\"\n";
        let mut ed = laid(&format!("[keys]\npreset = \"vim\"\n{line}"));
        press(&mut ed, "vQ");
        assert!(ed.is_extending(), "still in Visual mode");
        assert!(
            ed.cursor() > 10,
            "Q went to the line's end: {}",
            ed.cursor()
        );
        // Without the line, vim's Visual Q does not move.
        let mut ed = laid("[keys]\npreset = \"vim\"\n");
        press(&mut ed, "vQ");
        assert_eq!(ed.cursor(), 0);
        // Under helix's keys the vim table is not read.
        let mut ed = laid(line);
        press(&mut ed, "vQ");
        assert!(ed.cursor() < 10, "{}", ed.cursor());
    }

    /// **The sign shows the whole run held** (`␣b` of `Space bd`), and
    /// Backspace takes a digit typed in a group back before the level.
    #[test]
    fn the_sign_shows_a_held_run_and_backspace_takes_a_digit() {
        let mut ed = laid("[keys.normal]\n\"<space>bd\" = \"select_all\"\n");
        press(&mut ed, " b");
        assert_eq!(ed.typed_so_far(), "␣b");
        let mut ed = laid("[keys.normal.space.g]\nlabel = \"git\"\n[keys.normal.space.g.h]\nlabel = \"hunks\"\nl = \"move_char_right\"\n");
        press(&mut ed, " gh3");
        ed.on_key(Key::Backspace);
        assert_eq!(menu(&ed).0, "hunks", "the digit went, not the level");
        press(&mut ed, "l");
        assert_eq!(ed.cursor(), 1, "and with it the count");
    }

    /// **`[editor] undo_steps`**: `"insert"` out of the box, `"sentence"`
    /// from the config and back again at a reload; a word that is neither
    /// is said.
    #[test]
    fn undo_steps_come_from_the_config() {
        use yumete_core::editor::UndoSteps;
        let mut config = yumete_config::Config::default();
        assert_eq!(config.editor.undo_steps, "insert");
        let mut ed = yumete_core::Editor::new();
        config.editor.undo_steps = "sentence".to_string();
        super::apply_to_editor(&config, &mut ed, None);
        assert_eq!(ed.undo_steps(), UndoSteps::Sentence);
        let config = yumete_config::Config::default();
        super::apply_to_editor(&config, &mut ed, None);
        assert_eq!(
            ed.undo_steps(),
            UndoSteps::Insert,
            "the reload puts the config's back"
        );
        let config = yumete_config::Config::from_toml("[editor]\nundo_steps = \"word\"\n");
        assert!(
            super::complaints(&config)
                .iter()
                .any(|c| c.contains("undo_steps")),
            "{:?}",
            super::complaints(&config)
        );
    }

    /// **`[editor] hud`**: `"full"` out of the box, the config's word at
    /// start, a `:view-hud` the config would not give kept by the session,
    /// and the config's put back at a reload; a word that is none of the
    /// three is said.
    #[test]
    fn the_hud_comes_from_the_config_and_view_hud_is_kept_by_the_session() {
        use yumete_core::editor::Hud;
        let mut config = yumete_config::Config::default();
        assert_eq!(config.editor.hud, "full");
        let mut ed = yumete_core::Editor::new();
        config.editor.hud = "off".to_string();
        super::apply_to_editor(&config, &mut ed, None);
        assert_eq!(ed.hud(), Hud::Off, "the config's at start");
        ed.execute(":view-hud basic").unwrap();
        assert_eq!(ed.hud(), Hud::Basic);
        let kept = super::view_to_keep(&ed, &config);
        assert!(kept.contains(&"view-hud basic".to_string()), "{kept:?}");
        super::view_back_to_config(&mut ed, &config);
        assert_eq!(ed.hud(), Hud::Off, "the reload puts the config's back");
        assert!(super::view_to_keep(&ed, &config)
            .iter()
            .all(|l| !l.starts_with("view-hud")));
        let config = yumete_config::Config::from_toml("[editor]\nhud = \"pill\"\n");
        assert!(
            super::complaints(&config)
                .iter()
                .any(|c| c.contains("[editor] hud")),
            "{:?}",
            super::complaints(&config)
        );
    }
}
