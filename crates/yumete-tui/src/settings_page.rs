//! **那扇設置面板，畫出來** —— Feature #421。
//!
//! 狀態在 [`yumete_config::panel`]（那一頭讀得到設置表，核心讀不到）；這裏只管
//! 把它畫成一頁，和把鍵交給它。
//!
//! ```text
//!  設置  全局  本項目                            ~/.config/yumete/config.toml
//!  ────────────┬──────────────────────────────────────────────────────────────
//!   版面       │ 版面
//!   標記       │   排版方向          [橫排]                              出廠
//!   界面       │ * 每縱字數           32                                 全局
//!  ────────────┴──────────────────────────────────────────────────────────────
//!              │  一縱寫幾個字；0 ＝與窗口同高
//!              │  數字，0，或 8 到 64；出廠 0
//!   jk 上下, / 搜索, Enter 修改, ␣ 切換, r 重置, u 撤銷 …
//! ```
//!
//! **一個鍵在每一行上只有一個意思**：同一個鍵在不同的行上做不同的事，是設置面板
//! 最常見的毛病。改一個值打開的是和 `:` 命令行同一條單行編輯器
//! （[`yumete_core::input::Mode::Value`]），每一次確認的改動當場寫進檔裏並生效，
//! `u` 反悔。

use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::widgets::Clear;
use ratatui::Frame;

use yumete_config::panel::{
    all_rows, AnnotationRow, CellView, FlavorRow, FlavorSection, ItemFrom, Layer, PageFound, Panel,
    Refusal, SaveError, Saved, Subpage, Typing,
};
use yumete_config::settings_ui::{Kind, Setting, GROUPS, THEME_COLOURS, THEME_COLOURS_ROW};
use yumete_config::Config;
use yumete_core::input::Key;
use yumete_core::say;
use yumete_core::Editor;

/// **`say!`，但標籤是個變量。**
///
/// Warning: `say!` 只收字面量（那是有意的：`messages.rs` 那張「每個標籤都有條目」的網
/// 是讀源碼找的，一個算出來的標籤它看不見）。這一扇面板的標籤**全部**來自
/// `settings_ui` 那張表，所以它們是變量——而那張網照樣看得見，因為它們在表上寫成
/// `label:` 與 `hint:`。
fn said(tag: &str) -> String {
    yumete_core::messages::say(tag, &[])
}

/// **A message in every language it is written in**: a
/// setting's name typed after `:settings` is found in the script it is
/// typed in, whichever script the panel is drawn in.
fn every_name(tag: &str) -> Vec<String> {
    match yumete_core::messages::table().get(tag) {
        Some(entry) => [entry.zht, entry.zhs, entry.en]
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        None => vec![said(tag)],
    }
}

/// **What closes the panel after a `:`**: the habit of closing
/// with a command, which here writes nothing more — every change is written
/// already.
const CLOSING: &[&str] = &["q", "q!", "wq", "wq!", "x"];

/// **The setting a `:settings <name>` typed on the panel's `:` line names**
/// (not 「not a command」), or `:set <name>` —
/// empty when none is named; `None` when it is not that command.
fn setting_named(typed: &str) -> Option<&str> {
    let (word, rest) = typed.split_once(char::is_whitespace).unwrap_or((typed, ""));
    matches!(word, "settings" | "set" | "se").then(|| rest.trim())
}

use crate::{put_fit, put_text};

/// 左邊那張組目録有多寬（全角格）。
const GROUPS_WIDE: u16 = 14;

/// **Below this width the groups' column goes first**: `h` `l` walk the
/// groups without it, and each group's name is on its heading row.
const GROUPS_FROM: u16 = 80;

/// **Below this height the keys take one row**, so the list keeps its rows.
const KEYS_FOLD_FROM: u16 = 24;

thread_local! {
    /// The first line of the list last drawn: the list scrolls only when the
    /// cursor comes within `scrolloff` of an edge, as the text does.
    static FIRST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// **一段話折成幾行**，按顯示寬度。
///
/// 中文可以在任何一個字之間斷，所以貪心地裝滿一行就斷；可是**空格那一種斷點更好
/// 讀**——鍵那一行是一組一組的，斷在組裏面會把一組拆成兩半。所以裝滿之後往回找最
/// 近的那個空格（只找這一行的後四分之一），找得到就斷在那裏。
/// **The key row folded between its pairs**, so a key never ends one row
/// with what it does beginning the next. The pairs are the ones `, ` stands between; a pair wider than the row is
/// folded as text is.
pub(crate) fn fold_pairs(text: &str, wide: usize) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    let mut line = String::new();
    let pairs: Vec<&str> = text.split(", ").collect();
    for (i, pair) in pairs.iter().enumerate() {
        let piece = match i + 1 < pairs.len() {
            true => format!("{pair},"),
            false => pair.to_string(),
        };
        let with = match line.is_empty() {
            true => piece.clone(),
            false => format!("{line} {piece}"),
        };
        if yumete_cjk::str_width(&with) <= wide {
            line = with;
            continue;
        }
        if !line.is_empty() {
            rows.push(std::mem::take(&mut line));
        }
        match yumete_cjk::str_width(&piece) <= wide {
            true => line = piece,
            false => {
                let mut folded = fold(&piece, wide);
                line = folded.pop().unwrap_or_default();
                rows.extend(folded);
            }
        }
    }
    if !line.is_empty() {
        rows.push(line);
    }
    rows
}

fn fold(text: &str, wide: usize) -> Vec<String> {
    if wide == 0 {
        return Vec::new();
    }
    let mut rows: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut at = 0usize;
    // Punctuation that may not open a line (禁則): it hangs at the end of
    // the line before instead.
    let closes = |g: &str| {
        matches!(
            g,
            "，" | "。"
                | "、"
                | "；"
                | "："
                | "！"
                | "？"
                | "）"
                | "」"
                | "』"
                | "》"
                | "〉"
                | "】"
                | ","
                | "."
                | ";"
                | ":"
                | ")"
        )
    };
    for g in yumete_cjk::graphemes(text) {
        let w = yumete_cjk::grapheme_width(g).max(1);
        if at + w > wide && closes(g) && !line.is_empty() {
            line.push_str(g);
            rows.push(std::mem::take(&mut line));
            at = 0;
            continue;
        }
        if at + w > wide {
            match line.rfind(' ').filter(|i| *i * 4 >= wide * 3) {
                Some(cut) => {
                    let rest = line.split_off(cut);
                    rows.push(std::mem::take(&mut line));
                    line = rest.trim_start().to_string();
                    at = yumete_cjk::str_width(&line);
                }
                None => {
                    rows.push(std::mem::take(&mut line));
                    at = 0;
                }
            }
        }
        line.push_str(g);
        at += w;
    }
    if !line.is_empty() {
        rows.push(line);
    }
    rows
}

/// **右邊那幾欄從哪裏開始**。
///
/// Warning: **量出來的，不是寫死的**，而且**量的是檔與出廠說的，不是
/// 正在改的**：不然長的出廠字體一換成短的，整組的值那一欄就從第 44 格跳到
/// 第 26 格。
struct Columns {
    /// 名字那一欄從哪裏開始。
    name: u16,
    /// 值那一欄。
    value: u16,
    /// 頁的右邊。
    right: u16,
    /// 來源那一欄的格線：值寫到它前面，來源寫在它後面。
    source: u16,
}

impl Columns {
    fn of(area: Rect, panel: &Panel, groups: u16) -> Columns {
        let right = area.x + area.width;
        let name = area.x + groups + 2;
        let room = right.saturating_sub(name).saturating_sub(SOURCE_WIDE);
        let rows = all_rows();
        let widest = |it: &mut dyn Iterator<Item = String>| {
            it.map(|t| yumete_cjk::str_width(&t) as u16)
                .max()
                .unwrap_or(0)
        };
        // The theme's colours count on their own page, where they are the rows.
        let colours = THEME_COLOURS.iter().filter(|_| panel.colours.is_some());
        let want_name = widest(&mut rows.iter().copied().chain(colours).map(|s| said(s.label))) + 2;
        let want_value = widest(&mut rows.iter().flat_map(|s| {
            let path = s.path();
            let said = [
                Some(s.factory.to_string()),
                panel.global.declared(&path).cloned(),
                panel.local.declared(&path).cloned(),
            ];
            said.into_iter()
                .flatten()
                .map(move |v| row_value(panel, s, &v))
        }));
        let name_wide = match want_name + want_value <= room {
            true => want_name,
            // `max` then `min`, not `clamp`: under 22 columns `room` is below
            // six, and `clamp(6, room)` panics.
            false => room
                .saturating_sub(want_value.min(room / 2))
                .max(6)
                .min(room),
        };
        let value = name + name_wide;
        // As wide as the longest source the rows say now (「本項目（全局也設了）」),
        // so a source is never cut.
        let source_wide = widest(&mut rows.iter().map(|s| source_of(panel, s))).max(4) + 2;
        Columns {
            name,
            value,
            right,
            source: right.saturating_sub(source_wide).max(value + 1),
        }
    }
    /// How wide the value is drawn while it is typed: from the value's rule to
    /// the source's, a cell short of it.
    fn cell_room(&self) -> usize {
        self.source.saturating_sub(1).saturating_sub(self.value) as usize
    }
}

/// How much of a row's right end the source of its value may take.
const SOURCE_WIDE: u16 = 18;

/// What the mouse did, as the panel takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointer {
    /// The left button went down.
    Click,
    /// The wheel turned, so many notches, up (`back`) or down.
    Wheel { back: bool, notches: usize },
}

/// What a cell of the last panel drawn was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Group(usize),
    Row(usize),
    PageRow(usize),
    Choice(usize),
}

thread_local! {
    /// **Where the last panel drawn put each line it can be clicked on**:
    /// `(y, from x, to x, what)`. The layout is worked out while drawing, so a
    /// click asks what was drawn rather than working it out a second time.
    static HITS: std::cell::RefCell<Vec<(u16, u16, u16, Hit)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn hit(y: u16, from: u16, to: u16, what: Hit) {
    HITS.with(|hits| hits.borrow_mut().push((y, from, to, what)));
}

fn hit_at(x: u16, y: u16) -> Option<Hit> {
    HITS.with(|hits| {
        hits.borrow()
            .iter()
            .find(|(at, from, to, _)| *at == y && (*from..*to).contains(&x))
            .map(|(_, _, _, what)| *what)
    })
}

/// **A theme tried while its list is open**, for the loop to draw: the one
/// under the cursor, back to what it was, or kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preview {
    Show(String),
    Undo,
    Keep,
}

/// **那扇面板在前端的一個座位** —— 開、收鍵、寫、關，一整圈。
///
/// Warning: **這一支存在的理由是「別寫兩遍」。** 主循環（`run`）與 `--keys`
/// （`yumete/src/main.rs`）都走同一套。
#[derive(Default)]
pub struct Seat {
    /// 開着的那一扇；`None` ＝ 沒開。
    pub panel: Option<Panel>,
    /// **`"` and the register it named**, for the `p` after it, as in the
    /// editor: `Some(None)` is a `"` waiting for its name.
    register: Option<Option<char>>,
    /// The first `g` of `gg`.
    g_pending: bool,
    /// Where `"+p` reads the system clipboard from; `None` is the machine's
    /// own (`pbpaste` and its kin). A test hands in its own.
    pub clipboard: Option<fn() -> Option<String>>,
    /// Where the cell's editor reads the keys it lays; `None` is the config
    /// the editor loads. A test hands in its own.
    pub config: Option<fn(&std::path::Path) -> Config>,
    /// The status line holds what the panel said about a row: it goes when
    /// the cursor or a value moves ([`Seat::say`]).
    row_said: bool,
    /// A theme to try, put back or keep, for the loop ([`Seat::take_preview`]).
    preview: Option<Preview>,
    /// A theme is being tried on the screen.
    trying: bool,
    /// **A file was found changed outside, and nobody may have read so**:
    /// the key that found it opened a cell over the news. The write that
    /// follows says it instead.
    outside: bool,
    /// **The cell's own editor**, while a value is edited in its cell: every
    /// key of the text, its undo and the IME, on one value. The loop lends
    /// it the keys the panel gives back ([`Seat::lend_cell`]).
    cell: Option<Box<Editor>>,
    /// The value the cell opened with: left so, nothing is written.
    cell_from: String,
    /// **The IME holds a half-typed word**, set by the loop before each key:
    /// `Enter` then commits the word instead of writing the value.
    pub composing: bool,
    /// **What `:set key value` gave for this run**, by TOML path: read over
    /// the config files at every reload ([`Seat::session_toml`]), written to
    /// neither, as helix's `:set` is.
    session: std::collections::BTreeMap<(String, String), String>,
}

impl Seat {
    /// The values `:set key value` gave, as a TOML document.
    pub fn session_toml(&self) -> String {
        let mut text = String::new();
        let mut table = "";
        for ((t, key), value) in &self.session {
            if t != table {
                text.push_str(&format!("[{t}]\n"));
                table = t;
            }
            text.push_str(&format!("{key} = {value}\n"));
        }
        text
    }

    /// **`:set key value`** (helix's `:set-option`): the setting the panel
    /// would go to for `key` — its TOML path, its key in helix's kebab case or
    /// yumete's own, its name — given `value` for this run, by the panel's
    /// own rules; helix's own names and values (`auto-pairs false`,
    /// `end-of-line-diagnostics warning`) read as the config import reads
    /// them. **An on/off setting's name alone flips it**, as vim's
    /// `:set wrap!` and helix's `:toggle`. `None` when the text is any other
    /// setting's name alone, or one word, for the panel to open on;
    /// otherwise what the status line says.
    fn set_from_the_line(&mut self, editor: &mut Editor, text: &str) -> Option<String> {
        let mut page = Panel::open(
            Some(yumete_config::config_dir().join("config.toml")),
            Some(yumete_config::panel::local_sheet_path(&editor.root())),
        );
        // `name=value` is `name value` for a setting of yumete's own; with a
        // name that is none of them it came by vim's spelling, and is
        // answered as vim's `:set` answers a word it does not know.
        let spaced;
        let text = match text.trim().split_once('=') {
            Some((name, value)) if !name.is_empty() && !name.contains(char::is_whitespace) => {
                if !page.go_to(name, |s| every_name(s.label)) {
                    return Some(say!("cmd.set-takes", text.trim()));
                }
                spaced = format!("{name} {}", value.trim());
                spaced.as_str()
            }
            _ => text,
        };
        // vim's spellings of one word: `name!` flips, `noname` turns off,
        // `name?` says the value. The name as typed wins over them, so a
        // setting whose own name starts with `no` is still itself.
        let word = text.trim();
        let (name, spelling) = match () {
            _ if word.contains(char::is_whitespace)
                || page.go_to(word, |s| every_name(s.label)) =>
            {
                (word, None)
            }
            _ => match (
                word.strip_suffix('!'),
                word.strip_suffix('?'),
                word.strip_prefix("no"),
            ) {
                (Some(name), _, _) => (name, Some('!')),
                (_, Some(name), _) => (name, Some('?')),
                (_, _, Some(name)) => (name, Some('n')),
                _ => (word, None),
            },
        };
        if spelling.is_none() || page.go_to(name, |s| every_name(s.label)) {
            if let Some(setting) = page.here().filter(|_| !word.contains(char::is_whitespace)) {
                // What this run reads now: an earlier `:set` over the files.
                let path = (setting.table.to_string(), setting.key.to_string());
                let now = self
                    .session
                    .get(&path)
                    .cloned()
                    .unwrap_or_else(|| page.shown(setting).value);
                if spelling == Some('?') {
                    return Some(format!("{} = {}", path.1, now.trim()));
                }
                if !matches!(setting.kind, Kind::Tick) {
                    return spelling.map(|_| say!("settings.not-on-off", name));
                }
                let on = match spelling {
                    Some('n') => false,
                    _ => now.trim() != "true",
                };
                return Some(self.set_for_the_run(editor, vec![(path.0, path.1, on.to_string())]));
            }
        }
        let (key, value) = text.trim().split_once(char::is_whitespace)?;
        let value = value.trim();
        let ours = page
            .go_to(key, |s| every_name(s.label))
            .then(|| page.here())
            .flatten();
        // An on/off setting takes yumete's own `on`/`off` as well as the
        // config file's `true`/`false`.
        let value = match (ours.map(|s| matches!(s.kind, Kind::Tick)), value) {
            (Some(true), "on") => "true",
            (Some(true), "off") => "false",
            _ => value,
        };
        let checked = ours.map(|setting| page.check(setting, value));
        let lines: Vec<(String, String, String)> = match (ours, checked) {
            (Some(setting), Some(Ok(change))) => {
                vec![(
                    setting.table.to_string(),
                    setting.key.to_string(),
                    yumete_config::panel::written(&change),
                )]
            }
            (ours, checked) => match yumete_config::helix::option(key, value) {
                Ok(lines) => lines,
                Err(why) => {
                    return Some(match checked {
                        Some(Err(refused)) => refusal_said(&refused),
                        _ if ours.is_some() || why.is_some() => why.unwrap_or_default(),
                        _ => say!("settings.no-such-setting-from-text", key),
                    })
                }
            },
        };
        Some(self.set_for_the_run(editor, lines))
    }

    /// `(table, key, value)` given for this run, and what the status line says.
    fn set_for_the_run(
        &mut self,
        editor: &mut Editor,
        lines: Vec<(String, String, String)>,
    ) -> String {
        let said: Vec<String> = lines
            .iter()
            .map(|(_, key, value)| format!("{key} = {value}"))
            .collect();
        for (table, key, value) in lines {
            self.session.insert((table, key), value);
        }
        editor.set_config_reload();
        say!(
            "settings.set-for-the-session",
            said.join(&say!("label.comma"))
        )
    }
    /// **那扇窗開着嗎？** 開着的時候一個鍵都到不了正文。
    pub fn open(&self) -> bool {
        self.panel.is_some()
    }

    /// The theme to try or put back, once.
    pub fn take_preview(&mut self) -> Option<Preview> {
        self.preview.take()
    }

    /// **這一鍵歸面板嗎？** 歸就收下並回 `true`。
    ///
    /// While the search or a `:` is typed the keys are the command row's, and
    /// while a value is in its cell they are the cell's editor's, but for the
    /// `Esc` and `Enter` that write it: those it gives back.
    pub fn took(&mut self, editor: &mut Editor, key: Option<Key>) -> bool {
        if self.panel.is_none() {
            return false;
        }
        let noticed = self.notice(editor);
        if editor.mode().is_prompt() {
            return false;
        }
        // **The keys typed in a cell are its own**, as a line's are: the news
        // they came in over is the write's to say.
        if self.cell.is_some() {
            return self.took_in_cell(editor, key);
        }
        // Said, and the key after it came in plain sight of it.
        if !noticed {
            self.outside = false;
        }
        let Some(page) = self.panel.as_ref() else {
            return false;
        };
        let before = page.spot();
        let said = self.take(editor, key);
        // The key that found a file changed outside does not take the news
        // away again by moving.
        if !(noticed && said.is_none()) {
            self.say(editor, &before, said);
        }
        true
    }

    /// **A file changed outside, read again and said once**:
    /// asked before every key, click and paste, and on the loop's clock
    /// while the panel stands open ([`Seat::due_in`]).
    /// Gives whether it said so, for the key that found it to leave the line.
    fn notice(&mut self, editor: &mut Editor) -> bool {
        let Some(page) = self.panel.as_mut() else {
            return false;
        };
        let moved = page.refresh();
        if moved.is_empty() {
            return false;
        }
        let names = moved
            .iter()
            .map(|p| shorten(p))
            .collect::<Vec<_>>()
            .join(&say!("label.comma"));
        editor.set_status(say!("settings.changed-outside", names));
        self.row_said = true;
        self.outside = true;
        true
    }

    /// **The loop's clock**: how long until the files are looked at again,
    /// while the panel is open.
    pub fn due_in(&self) -> Option<std::time::Duration> {
        self.open().then_some(std::time::Duration::from_secs(1))
    }

    /// The clock struck: a file changed outside is read again.
    pub fn watch(&mut self, editor: &mut Editor) {
        let _ = self.notice(editor);
    }

    /// **What a key said, or the stale line taken away**: 「本層没有設這一項」
    /// must not stay after the row is set. A line
    /// the panel said about a row lasts until the cursor or a value moves.
    fn say(
        &mut self,
        editor: &mut Editor,
        before: &yumete_config::panel::Spot,
        said: Option<String>,
    ) {
        let Some(page) = self.panel.as_ref() else {
            self.row_said = false;
            return;
        };
        match said {
            Some(said) => {
                editor.set_status(said);
                self.row_said = true;
            }
            None if self.row_said && page.spot() != *before => {
                editor.set_status(String::new());
                self.row_said = false;
            }
            None => {}
        }
    }

    /// One key, and what the status line is to say.
    fn take(&mut self, editor: &mut Editor, key: Option<Key>) -> Option<String> {
        // Warning: **認不出的鍵也算收下了**：面板開着的時候一個 F13 不該掉進正文。
        let key = key?;
        if let (Some(None), Key::Char(name)) = (self.register, key) {
            self.register = Some(Some(name));
            return None;
        }
        let named = self.register.take();
        let g = std::mem::take(&mut self.g_pending);
        let page = self.panel.as_mut()?;
        if page.popup.is_some() {
            return self.take_in_list(editor, key);
        }
        let on_page = page.page.is_some();
        // The theme's colours are the list's own rows, but `h` and Esc go
        // back from them, as from a page, and a search is the list's.
        let in_colours = page.colours.is_some();
        match key {
            // **No commands in the panel**: its changes are
            // written as they are made, and `q` closes it. Warning: **the `:`
            // opens a line all the same**, or `:e notes.md` would run `e` as
            // the panel's key and type the rest into the config file it
            // opened — what is typed after it is the
            // line's until Enter or Esc, and never a key of the panel's.
            Key::Char(':') => self.colon(editor),
            Key::Char('j') | Key::Down if on_page => page.page_step(true),
            Key::Char('k') | Key::Up if on_page => page.page_step(false),
            Key::Char('j') | Key::Down => page.step(true),
            Key::Char('k') | Key::Up => page.step(false),
            Key::Char('g') if g && on_page => page.page = Some(0),
            Key::Char('g') if g => page.first(),
            Key::Char('g') => self.g_pending = true,
            Key::Char('G') if on_page => page.page = Some(page.page_len().saturating_sub(1)),
            Key::Char('G') => page.last(),
            Key::Char('/') if !on_page && !in_colours => {
                page.typing = Some(Typing::Search);
                let text = page.search.clone();
                editor.open_value_line(&say!("settings.prompt-search"), &text);
            }
            Key::Enter | Key::Char(' ') if on_page => {
                page.page_press();
                return self.write(editor);
            }
            Key::Enter | Key::Char(' ') if page.types_here() => self.edit(editor, None),
            // **`c` empties the cell and types a new value**, as `c` does
            // to a table's cell.
            Key::Char('c') if page.types_here() => {
                let text = page.typing_from();
                self.open_cell(editor, &text, true);
            }
            Key::Enter => {
                page.change();
                return self.write(editor);
            }
            Key::Char(' ') => {
                page.press();
                return self.write(editor);
            }
            Key::Char('h') | Key::Left if on_page || in_colours => page.close_page(),
            // **`h` `l` walk the left column**: a page's row opens on `Enter`
            // or `Space`, so `l` means one thing in the list.
            Key::Char('h') | Key::Left => page.step_group(false),
            Key::Char('l') | Key::Right => page.step_group(true),
            Key::Char('r') => {
                return match page.reset() {
                    Some(true) => self.write(editor),
                    Some(false) => Some(say!("settings.nothing-to-drop")),
                    None => None,
                };
            }
            Key::Char('u') => return self.replay(editor, true),
            // **Redo is either editor's**: helix's `U` and vim's `C-r`.
            Key::Char('U') | Key::Ctrl('r') => return self.replay(editor, false),
            Key::Char('"') => self.register = Some(None),
            // `P` too: a value is replaced whole, so there is no before.
            Key::Char('p' | 'P') => return self.paste_register(editor, named.flatten()),
            Key::Char('y') => {
                let value = page.value_here()?;
                editor.yank_text(&value);
                return Some(say!("settings.yanked", value));
            }
            Key::Tab => page.flip_into(),
            Key::Char('?') => page.all_keys = !page.all_keys,
            Key::Char('e') => return self.open_the_file(editor),
            Key::Char('q') => self.close(editor),
            // **`Esc` steps back**: off a page, then off a search, and no
            // further. Only `q` closes: Esc is what the hand presses to get
            // back to Normal, and it must not throw the panel away.
            Key::Esc if on_page || in_colours => page.close_page(),
            Key::Esc if !page.search.is_empty() => {
                page.search.clear();
                page.narrow(None);
            }
            _ => {}
        }
        None
    }

    /// A key while a choice's list is open: walk it (a theme is tried as the
    /// cursor goes), take one, or put it away.
    fn take_in_list(&mut self, editor: &mut Editor, key: Key) -> Option<String> {
        let page = self.panel.as_mut()?;
        match key {
            Key::Char('j') | Key::Down => page.popup_step(true),
            Key::Char('k') | Key::Up => page.popup_step(false),
            Key::Enter | Key::Char(' ') => {
                page.popup_choose();
                if std::mem::take(&mut self.trying) {
                    self.preview = Some(Preview::Keep);
                }
                return self.write(editor);
            }
            Key::Esc => {
                page.popup = None;
                self.untry();
                return None;
            }
            // **`q` closes the panel here as everywhere**, and
            // the theme being tried goes back with it.
            Key::Char('q') => {
                self.close(editor);
                return None;
            }
            Key::Char(':') => {
                self.colon(editor);
                return None;
            }
            _ => return None,
        }
        self.try_theme();
        None
    }

    /// **`:`**: the command row opens, and takes every key up to Enter or Esc.
    fn colon(&mut self, editor: &mut Editor) {
        let Some(page) = self.panel.as_mut() else {
            return;
        };
        page.typing = Some(Typing::Command);
        editor.open_value_command_line(":", "");
    }

    /// The theme under the list's cursor, tried: themes preview while the
    /// list is walked.
    fn try_theme(&mut self) {
        let Some(page) = self.panel.as_ref() else {
            return;
        };
        if page.here().map(|s| s.path()).as_deref() != Some("theme.name") {
            return;
        }
        if let Some(word) = page.popup_word() {
            self.preview = Some(Preview::Show(word.to_string()));
            self.trying = true;
        }
    }

    fn untry(&mut self) {
        if std::mem::take(&mut self.trying) {
            self.preview = Some(Preview::Undo);
        }
    }

    /// **Into the row's cell** to edit its value. `text` replaces the value
    /// (a paste); else the value is there to change.
    fn edit(&mut self, editor: &mut Editor, text: Option<String>) {
        let Some(page) = self.panel.as_mut() else {
            return;
        };
        let text = text.unwrap_or_else(|| page.typing_from());
        self.open_cell(editor, &text, false);
    }

    /// **Into the cell** (`CEL.NOR`, or `CEL.INS` emptied for `c`): a fresh editor
    /// on the value with the keys the config lays, and the unnamed register
    /// of the text, so a `p` there puts what was copied.
    fn open_cell(&mut self, editor: &mut Editor, text: &str, change: bool) {
        let Some(page) = self.panel.as_mut() else {
            return;
        };
        if page.here().is_none() {
            return;
        }
        let config = match self.config {
            Some(load) => load(&editor.root()),
            None => Config::load_reporting_from(&editor.root()).0,
        };
        let mut cell = Box::new(Editor::new());
        crate::settings::lay_keys(&config, &mut cell);
        let copied = editor.register_contents(None);
        if !copied.is_empty() {
            cell.yank_text(&copied);
        }
        cell.open_field(text, change);
        page.refusal = None;
        page.cell = Some(view_of(&cell));
        self.cell = Some(cell);
        // What the row holds now, not what the cell opened with: a `p` that
        // put a new value in the cell is a change.
        self.cell_from = page.typing_from();
    }

    /// **A key while a value is in its cell**: `Esc` with nothing left to
    /// cancel, or `Enter` with no word half-typed, writes it and goes back to
    /// the row; every other key is the cell's editor's, given back to the loop.
    fn took_in_cell(&mut self, editor: &mut Editor, key: Option<Key>) -> bool {
        let Some(cell) = self.cell.as_ref() else {
            return false;
        };
        let Some(key) = key else { return true };
        let normal = cell.mode() == yumete_core::input::Mode::Normal;
        let idle = normal
            && !cell.is_waiting_for_keys()
            && !cell.is_extending()
            && !cell.has_many_selections();
        let writes = match key {
            Key::Esc => idle,
            Key::Enter => {
                idle || (cell.mode() == yumete_core::input::Mode::Insert && !self.composing)
            }
            _ => false,
        };
        if !writes {
            return false;
        }
        let Some(page) = self.panel.as_ref() else {
            return true;
        };
        let before = page.spot();
        let said = self.leave_cell(editor);
        self.say(editor, &before, said);
        true
    }

    /// **Out of the cell, writing**: a value the config takes is written and
    /// the cell closes; one it refuses stays in the cell, the reason under
    /// the row.
    fn leave_cell(&mut self, editor: &mut Editor) -> Option<String> {
        let cell = self.cell.as_ref()?;
        let text = cell.field_text();
        let page = self.panel.as_mut()?;
        // **Left as it opened, nothing is written**: an `Enter` and an `Esc`
        // on a factory value must not write it into the file.
        let unchanged = text == self.cell_from;
        if !unchanged && !page.commit_value(&text) {
            return None;
        }
        let cell = self.cell.take()?;
        page.cell = None;
        page.refusal = None;
        // What was copied in the cell is the text's to put, as from a row.
        let copied = cell.register_contents(None);
        if !copied.is_empty() && copied != editor.register_contents(None) {
            editor.yank_text(&copied);
        }
        match unchanged {
            true => None,
            false => self.write(editor),
        }
    }

    /// **The cell's editor, lent to the loop for one key**: the IME and the
    /// keys go to it as they go to the text. `None` on the rows.
    pub fn lend_cell(&mut self) -> Option<Box<Editor>> {
        self.cell.take()
    }

    /// **The cell's editor back after its key**: a command line or a search
    /// it opened is closed (a cell has none), the clipboard it asked for is
    /// read, and the page shows what the key did.
    pub fn take_back_cell(&mut self, mut cell: Box<Editor>) {
        if cell.mode().is_prompt() {
            cell.on_key(Key::Esc);
        }
        if let Some(how) = cell.take_clipboard_read() {
            let read = self.clipboard.unwrap_or(crate::read_clipboard);
            if let Some(text) = read() {
                cell.provide_clipboard(&text, how);
            }
        }
        if let Some(page) = self.panel.as_mut() {
            page.cell = Some(view_of(&cell));
        }
        self.cell = Some(cell);
    }

    /// **The keys are the panel's own**: it is open and nothing is typed on
    /// it, neither a value in its cell nor the search or a `:` on its line.
    /// That is where a lone-Shift tap is not the 中/英 switch: nothing there
    /// is typed, so a stray tap would only flip it in silence.
    pub fn keys_are_its_own(&self, editor: &Editor) -> bool {
        self.open() && self.cell.is_none() && !editor.mode().is_prompt()
    }

    /// Whether a value is being edited in its cell.
    #[cfg(test)]
    pub fn in_cell(&self) -> bool {
        self.cell.is_some()
    }

    /// **Write what the key changed**, and say where: every confirmed change
    /// is written at once and takes effect.
    fn write(&mut self, editor: &mut Editor) -> Option<String> {
        let page = self.panel.as_mut()?;
        let mut wrote = page.flush();
        if let Ok(Some(saved)) = &mut wrote {
            if std::mem::take(&mut self.outside) {
                saved.changed_underneath = saved.wrote.clone();
            }
        }
        said_of_a_write(editor, wrote, false)
    }

    /// `u` or `C-r`.
    fn replay(&mut self, editor: &mut Editor, back: bool) -> Option<String> {
        let page = self.panel.as_mut()?;
        let wrote = match back {
            true => page.undo(),
            false => page.redo(),
        };
        // **A file taken away is said to be removed**, not
        // written: `u` of the change that made it.
        let removed = match &wrote {
            Ok(Some(saved)) => saved
                .removed
                .iter()
                .map(|p| shorten(p))
                .collect::<Vec<_>>()
                .join(&say!("label.comma")),
            _ => String::new(),
        };
        let wrote_any = matches!(&wrote, Ok(Some(saved)) if !saved.wrote.is_empty());
        match (&wrote, back) {
            (Ok(None), true) => Some(say!("settings.nothing-to-undo")),
            (Ok(None), false) => Some(say!("settings.nothing-to-redo")),
            _ => said_of_a_write(editor, wrote, true).map(|said| {
                let mut out = match (back, wrote_any || removed.is_empty()) {
                    (true, true) => say!("settings.undone", said),
                    (false, true) => say!("settings.redone", said),
                    (true, false) => say!("settings.undone-removed", removed.clone()),
                    (false, false) => say!("settings.redone-removed", removed.clone()),
                };
                if wrote_any && !removed.is_empty() {
                    out.push_str(&say!("settings.also-removed", removed));
                }
                out
            }),
        }
    }

    /// **`p` puts a register in place of the value**: the
    /// editor opens with it, and `Enter` keeps it. `"+p` is the system
    /// clipboard, as in the editor.
    fn paste_register(&mut self, editor: &mut Editor, named: Option<char>) -> Option<String> {
        let page = self.panel.as_ref()?;
        if !page.types_here() || page.page.is_some() {
            return Some(say!("settings.paste-nowhere"));
        }
        let named = named.filter(|&name| name != '"');
        let text = match named {
            Some('+' | '*') => match self.clipboard.unwrap_or(crate::read_clipboard)() {
                Some(text) => text,
                None => return Some(crate::clipboard_unreadable()),
            },
            name => editor.register_contents(name),
        };
        if text.is_empty() {
            return Some(match named {
                Some('+' | '*') => say!("edit.clipboard-empty"),
                Some(name) => say!("register.empty", name),
                // Not the editor's 「␣p」: Space here changes the row.
                None => say!("settings.nothing-yanked", "\"+p"),
            });
        }
        self.edit(editor, Some(one_line(&text)));
        None
    }

    /// **Text pasted through the terminal** (bracketed paste, ⌘V): it takes
    /// the value's place, in its cell, for `Esc` to write.
    /// In a cell or on the command row, the paste is theirs, at the caret.
    /// Gives whether it was the panel's.
    pub fn pasted(&mut self, editor: &mut Editor, text: &str) -> bool {
        if self.panel.is_none() {
            return false;
        }
        let _ = self.notice(editor);
        // **Pasted into the cell**, at its caret, one line.
        if let Some(mut cell) = self.lend_cell() {
            cell.paste_text(&one_line(text));
            self.take_back_cell(cell);
            return true;
        }
        let Some(page) = self.panel.as_ref() else {
            return false;
        };
        // Text pasted into a value being typed is the line's, and what the
        // editor says of it is a row message: it goes when the value does.
        if editor.mode().is_prompt() {
            self.row_said = true;
            return false;
        }
        let before = page.spot();
        let said = match page.types_here() && page.page.is_none() && page.popup.is_none() {
            true => {
                self.edit(editor, Some(one_line(text)));
                None
            }
            false => Some(say!("settings.paste-nowhere")),
        };
        self.say(editor, &before, said);
        true
    }

    /// **`e` opens the file this page writes into, at the row's line**
    /// `Tab` says which file.
    fn open_the_file(&mut self, editor: &mut Editor) -> Option<String> {
        let page = self.panel.as_ref()?;
        let path = page.sheet().path.clone()?;
        let line = page.line_here();
        self.close(editor);
        if let Err(why) = editor.open_file(&path) {
            return Some(say!("buffer.cannot-open", shorten(&path), why));
        }
        let _ = editor.execute(&format!(":{}", line + 1));
        None
    }

    /// **The mouse, while the panel is open**: it never goes on to the
    /// document behind the panel. A click on a group, a row or a
    /// value in a list goes to it, the wheel walks the list, and anything
    /// else is taken and does nothing. Gives whether it was the panel's.
    pub fn mouse(&mut self, editor: &mut Editor, pointer: Pointer, x: u16, y: u16) -> bool {
        if self.panel.is_none() {
            return false;
        }
        let noticed = self.notice(editor);
        let Some(page) = self.panel.as_mut() else {
            return false;
        };
        // A value in its cell keeps the keys until `Esc` or `Enter`.
        if editor.mode().is_prompt() || self.cell.is_some() {
            return true;
        }
        let before = page.spot();
        let mut said = None;
        // A click away from a choice's list puts it away, and the theme
        // being tried goes back as Esc puts it back.
        let listed = page.popup.is_some();
        match pointer {
            Pointer::Click => match hit_at(x, y) {
                Some(Hit::Group(i)) => {
                    page.page = None;
                    page.popup = None;
                    page.to_group(i);
                    if listed {
                        self.untry();
                    }
                }
                Some(Hit::Row(i)) => {
                    page.popup = None;
                    page.row = i;
                    if listed {
                        self.untry();
                    }
                }
                Some(Hit::PageRow(i)) => page.page = Some(i),
                Some(Hit::Choice(i)) => {
                    if let Some(popup) = page.popup.as_mut() {
                        popup.at = i;
                    }
                    said = self.take_in_list(editor, Key::Enter);
                }
                None => {}
            },
            Pointer::Wheel { back, notches } => {
                for _ in 0..notches.min(64) {
                    match (page.popup.is_some(), page.page.is_some()) {
                        (true, _) => page.popup_step(!back),
                        (false, true) => page.page_step(!back),
                        (false, false) => page.step(!back),
                    }
                }
                if page.popup.is_some() {
                    self.try_theme();
                }
            }
        }
        self.register = None;
        if !(noticed && said.is_none()) {
            self.say(editor, &before, said);
        }
        true
    }

    /// 核心那幾張條子：`:settings` 開這一扇（帶一個名字就停在那一項上），和命令行
    /// 交回來的那一段字。
    pub fn settle(&mut self, editor: &mut Editor) {
        let _ = self.notice(editor);
        // `:set key value` sets it and opens nothing.
        if self.panel.is_none() {
            if let Some(said) = editor
                .settings_target()
                .map(str::to_string)
                .and_then(|text| self.set_from_the_line(editor, &text))
            {
                editor.take_settings_request();
                editor.take_settings_target();
                editor.set_status(said);
                return;
            }
        }
        let opening = editor.take_settings_request() && self.panel.is_none();
        if opening {
            // 本項目那一頁跟着工作路徑走。
            let local = Some(yumete_config::panel::local_sheet_path(&editor.root()));
            let mut page =
                Panel::open(Some(yumete_config::config_dir().join("config.toml")), local);
            // The schemes there are, as the input method reads a name.
            page.schemes = Some(yumete_config::panel::Names {
                takes: |name| yumete_ime::Scheme::from_tag(name).is_some(),
                names: yumete_ime::Scheme::all()
                    .into_iter()
                    .map(|s| s.tag().to_string())
                    .collect(),
            });
            self.panel = Some(page);
            self.row_said = false;
            editor.set_settings_open(true);
            editor.set_status(String::new());
        }
        if let Some(name) = editor.take_settings_target() {
            if let Some(page) = self.panel.as_mut() {
                page.search.clear();
                if !page.go_to(&name, |s| every_name(s.label)) {
                    // **From the text, a name the panel lacks opens nothing**:
                    // it is most often vim's `:set nu` or `:set nowrap`, and a
                    // panel opened on no row answers a question nobody asked.
                    if opening {
                        self.close(editor);
                        editor.set_status(say!("settings.no-such-setting-from-text", name));
                        return;
                    }
                    editor.set_status(say!("settings.no-such-setting", name));
                    self.row_said = true;
                }
            }
        }
        let Some(page) = self.panel.as_mut() else {
            return;
        };
        page.redo_key = redo_key(editor);
        match (page.typing, editor.take_value_answer()) {
            // What was typed after a `:`: the habit of closing, or a word
            // that it is not taken. Nothing of it ever reaches the panel or
            // the document.
            (Some(Typing::Command), Some(Some(text))) => {
                page.typing = None;
                let typed = text.trim().to_string();
                if CLOSING.contains(&typed.as_str()) {
                    self.close(editor);
                    return;
                }
                // `:settings <name>` (or `:set <name>`) goes to that setting,
                // as it opens the panel on it from the editor.
                if let Some(name) = setting_named(&typed) {
                    match name.is_empty() || page.go_to(name, |s| every_name(s.label)) {
                        true if !name.is_empty() => page.search.clear(),
                        true => {}
                        false => {
                            editor.set_status(say!("settings.no-such-setting", name));
                            self.row_said = true;
                        }
                    }
                    return;
                }
                if !typed.is_empty() {
                    editor.set_status(say!("settings.not-a-command", typed));
                    self.row_said = true;
                }
            }
            (Some(Typing::Command), Some(None)) => page.typing = None,
            (Some(Typing::Search), Some(answer)) => {
                page.typing = None;
                page.search = answer.unwrap_or_default();
                apply_search(page);
            }
            (Some(_), None) if editor.mode() != yumete_core::input::Mode::Value => {
                page.typing = None;
                page.refusal = None;
            }
            _ => {}
        }
        let Some(page) = self.panel.as_mut() else {
            return;
        };
        // The search narrows as it is typed.
        if page.typing == Some(Typing::Search) {
            if let Some(text) = editor.value_typed() {
                if text != page.search {
                    page.search = text.to_string();
                    apply_search(page);
                }
            }
        }
    }

    /// 走 —— 改動早已寫下去了，没有什麼要問的。
    fn close(&mut self, editor: &mut Editor) {
        self.untry();
        editor.close_value_line();
        self.cell = None;
        self.panel = None;
        self.row_said = false;
        editor.set_settings_open(false);
        editor.set_status(String::new());
    }
}

/// **The redo key the hints name**: the one the text's keymap puts redo on
/// now, of the two the panel takes (helix's `U`, vim's `C-r`).
fn redo_key(editor: &Editor) -> String {
    ["redo", "vim_redo"]
        .iter()
        .filter_map(|name| editor.keys_now(name))
        .find(|key| key == "U" || key == "C-r")
        .unwrap_or_else(|| "C-r".to_string())
}

/// **What the cell shows**, read off its editor after a key.
fn view_of(cell: &Editor) -> CellView {
    let text = cell.field_text();
    let (start, end) = cell.selection();
    let selection = match cell.has_selection() {
        true => (start, end),
        false => (0, 0),
    };
    let word = cell.mode_label().unwrap_or_default();
    // The word after `CEL.`: a grid's prefix, if the editor gave one, is off.
    let word = word.rsplit('.').next().unwrap_or_default().to_string();
    CellView {
        text,
        caret: cell.cursor(),
        selection,
        word,
        bar: cell.mode() == yumete_core::input::Mode::Insert,
    }
}

/// What to say of a write, and the reload it asks for; `None` when nothing
/// was written. `bare` gives the files alone, for `u` and `C-r` to frame.
fn said_of_a_write(
    editor: &mut Editor,
    wrote: Result<Option<Saved>, SaveError>,
    bare: bool,
) -> Option<String> {
    let names = |paths: &[std::path::PathBuf]| {
        paths
            .iter()
            .map(|p| shorten(p))
            .collect::<Vec<_>>()
            .join(&say!("label.comma"))
    };
    match wrote {
        Ok(None) => None,
        Ok(Some(saved)) => {
            // **寫完要讓編輯器重讀一遍**（見 `Editor::set_config_reload`）。
            editor.set_config_reload();
            Some(match (bare, saved.changed_underneath.is_empty()) {
                (true, _) => names(&saved.wrote),
                (false, true) => say!("settings.saved", names(&saved.wrote)),
                (false, false) => say!("settings.saved-moved", names(&saved.wrote)),
            })
        }
        Err(SaveError::Unread { path, line, said }) => Some(say!(
            "settings.cannot-save-unread",
            shorten(&path),
            line + 1,
            said
        )),
        Err(SaveError::Io(why)) => Some(say!("settings.cannot-save", why)),
        Err(SaveError::LinkToNothing(path)) => {
            Some(say!("settings.cannot-save-link-to-nothing", shorten(&path)))
        }
    }
}

/// **How well a text holds a search.**
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    No,
    /// Its letters in order, near one another (`windows` in `window_sides`).
    Near,
    /// Whole, in either script, or as its reading.
    Whole,
}

/// **How well a text holds the search**, any case, or `None` with no
/// search. **Either script, or the reading**: 「預覽」 finds 预览, and a full
/// pinyin reading such as `yulan` finds the name it reads, as the picker
/// finds 「書齋」 by `shuzhai`.
fn matcher(text: &str) -> Option<impl Fn(&str) -> Fit> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    let needle: Vec<char> = text.chars().collect();
    let reading = yumete_core::pinyin::atoms(&text);
    Some(move |t: &str| {
        let t = t.to_lowercase();
        if t.contains(&text) {
            return Fit::Whole;
        }
        let hay: Vec<char> = t.chars().collect();
        let spans = yumete_core::nearby::spans(&hay, &needle, true, true);
        let read = reading
            .as_ref()
            .is_some_and(|r| !yumete_core::pinyin::spans_of(&t, r, true).is_empty());
        match () {
            _ if read || spans.iter().any(|(a, b)| b - a == needle.len()) => Fit::Whole,
            _ if !spans.is_empty() => Fit::Near,
            _ => Fit::No,
        }
    })
}

/// **The rows of a page a search holds**: those it holds whole, or, when it
/// holds none whole, those it holds near; a page lists the rows that answer
/// the search best, not every row a loose match reaches.
fn best_fits<R>(rows: impl IntoIterator<Item = (R, Fit)>) -> Vec<R> {
    let rows: Vec<(R, Fit)> = rows.into_iter().filter(|(_, fit)| *fit > Fit::No).collect();
    let best = rows.iter().map(|(_, fit)| *fit).max();
    rows.into_iter()
        .filter(|(_, fit)| Some(*fit) == best)
        .map(|(row, _)| row)
        .collect()
}

/// **The rows a search leaves**, as places in [`all_rows`]: a setting whose
/// name, description or TOML key holds the text, any case, or whose entry
/// has it among the words it is also found by ([`also`]). Empty is no
/// search.
fn found(text: &str) -> Option<Vec<usize>> {
    let matches = matcher(text)?;
    Some(
        all_rows()
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                [
                    said(s.label),
                    said(s.hint),
                    s.path(),
                    also(s.label),
                    also(s.hint),
                ]
                .iter()
                .any(|t| matches(t) > Fit::No)
            })
            .map(|(i, _)| i)
            .collect(),
    )
}

/// Each page's row in the list (a place in [`all_rows`]), with the names of
/// the rows a search found on its page.
type Inside = Vec<(usize, Vec<String>)>;

/// **What a search finds, the pages' rows too**: the list's rows
/// ([`found`]), and a page's row among them when the search holds any row of
/// that page, which the page then narrows to ([`PageFound`]). A page's row
/// found by its own name keeps every row of its page. With each page's row,
/// the names of the rows found on it, for [`best_found`].
fn searched(text: &str, panel: &Panel) -> (Option<Vec<usize>>, PageFound, Inside) {
    let (Some(mut rows), Some(matches)) = (found(text), matcher(text)) else {
        return (None, PageFound::default(), Vec::new());
    };
    let all = all_rows();
    let at = |path: &str| all.iter().position(|s| s.path() == path);
    let mut pages = PageFound::default();
    let mut inner = Vec::new();
    let fit = |texts: Vec<String>| texts.iter().map(|t| matches(t)).max().unwrap_or(Fit::No);
    let flavor: Vec<FlavorRow> = best_fits(
        panel
            .every_flavor_row()
            .into_iter()
            .map(|(_, row)| (row, fit(flavor_row_texts(panel, row)))),
    );
    if let Some(i) = at("keys.flavor_items").filter(|_| !flavor.is_empty()) {
        inner.push((
            i,
            flavor
                .iter()
                .flat_map(|row| flavor_row_names(*row))
                .collect(),
        ));
        if !rows.contains(&i) {
            rows.push(i);
            pages.flavor = Some(flavor);
        }
    }
    let annotation: Vec<AnnotationRow> =
        best_fits(panel.every_annotation_row().into_iter().map(|(_, row)| {
            let fit = fit(annotation_row_texts(&row));
            (row, fit)
        }));
    if let Some(i) = at("ime.annotation_modes").filter(|_| !annotation.is_empty()) {
        inner.push((
            i,
            annotation
                .iter()
                .flat_map(|row| {
                    [
                        said(yumete_config::annotation_field_label(row.field)),
                        row.field.to_string(),
                    ]
                })
                .collect(),
        ));
        if !rows.contains(&i) {
            rows.push(i);
            pages.annotation = Some(annotation);
        }
    }
    rows.sort_unstable();
    (Some(rows), pages, inner)
}

/// What a row of the flavour's page is found by: its name, its description,
/// its keys, its TOML key, and the words its entry is also found by.
fn flavor_row_texts(panel: &Panel, row: FlavorRow) -> Vec<String> {
    match row {
        FlavorRow::Level => vec![
            said("settings.keys.flavor"),
            said(SETTINGS_FLAVOR_HINT),
            "keys.flavor".to_string(),
            also("settings.keys.flavor"),
            also(SETTINGS_FLAVOR_HINT),
        ],
        FlavorRow::Item(item) => {
            let info = item.info();
            vec![
                said(info.label),
                said(info.hint),
                item_keys(item.keys_under(panel.item_keymap(item))),
                format!("keys.flavor_items.{}", item.id()),
                also(info.label),
                also(info.hint),
            ]
        }
    }
}

/// A flavour row's names, as drawn and as the config writes them.
fn flavor_row_names(row: FlavorRow) -> Vec<String> {
    match row {
        FlavorRow::Level => vec![said("settings.keys.flavor"), "flavor".to_string()],
        FlavorRow::Item(item) => vec![said(item.info().label), item.id().to_string()],
    }
}

/// What a field of the annotation page is found by: its name, its mode's,
/// its TOML key, and the words its entry is also found by.
fn annotation_row_texts(row: &AnnotationRow) -> Vec<String> {
    let label = yumete_config::annotation_field_label(row.field);
    vec![
        said(label),
        crate::annotation_label(Some(&row.mode)),
        format!("ime.annotation_modes.{}.{}", row.mode, row.field),
        also(label),
    ]
}

/// **The words a message is also found by**: its entry's `find` line, which
/// is searched and never drawn. They hold what the name and the description
/// have no room for: the word of another program for the same thing, the
/// flag that does it, the other script's spelling. They are the same in
/// every language the page is drawn in.
fn also(tag: &str) -> String {
    yumete_core::messages::table()
        .get(tag)
        .map(|entry| entry.find.to_string())
        .unwrap_or_default()
}

/// **The row a search lands on**: the setting the text
/// names — its name as drawn, or its key — then the first of the table it
/// names, then one whose name begins with it or that is also found by the
/// very word, then the first in list order. A page's row is ranked by the
/// rows found on its page as well (`inner`, from [`searched`]).
fn best_found(
    text: &str,
    found: Option<&[usize]>,
    inner: &[(usize, Vec<String>)],
) -> Option<usize> {
    let text = text.trim().to_lowercase();
    let all = all_rows();
    let names_of = |i: usize| {
        inner
            .iter()
            .filter(|(at, _)| *at == i)
            .flat_map(|(_, names)| names.iter().map(|n| n.trim().to_lowercase()))
            .collect::<Vec<String>>()
    };
    found?.iter().copied().min_by_key(|&i| {
        let s = all[i];
        let name = said(s.label).trim().to_lowercase();
        let inside = names_of(i);
        let rank = match () {
            _ if name == text || s.key == text || s.path() == text => 0,
            _ if inside.contains(&text) => 0,
            _ if s.table == text => 1,
            _ if name.starts_with(&text) || s.key.starts_with(&text) => 2,
            _ if inside.iter().any(|n| n.starts_with(&text)) => 2,
            _ if also(s.label)
                .split_whitespace()
                .chain(also(s.hint).split_whitespace())
                .any(|word| word == text) =>
            {
                2
            }
            _ => 3,
        };
        (rank, i)
    })
}

/// **The search in force, applied**: the list narrowed to what it finds, the
/// pages too, the cursor on the best row.
fn apply_search(page: &mut Panel) {
    let (found, pages, inner) = searched(&page.search, page);
    let best = best_found(&page.search, found.as_deref(), &inner);
    page.page_found = pages;
    page.narrow_to(found, best);
}

/// Pasted text made one line: a break is one space, with the spaces either
/// side of it, and the breaks at either end go (a whole line copied with its
/// break is the line).
fn one_line(text: &str) -> String {
    let lines: Vec<&str> = text
        .split(['\n', '\r'])
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines
        .join(" ")
        .chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect()
}

/// 一個值畫成什麽樣。
///
/// Warning: **打勾與幾選一戴的是同一副方括號** —— 同搜索面板那條規矩：方括號告訴
/// 人這裏可以按空格切換。數字與一段字不戴：它們按空格
/// 也動，但動的是「加一」而不是「換一個」，戴上會讓人以為只有兩三個值。
/// **值那一格要的是名字，不是那一句話。**
///
/// 幾選一的說明有兩種形狀。多數本來就是名字（`[問終端]`、`[橫排]`），而主題那十個
/// 寫的是「墨香：黑墨、白金墨、金墨、紅墨，其餘的色階都算出來」——那是給 `:theme`
/// 的菜單寫的，那裏一行一個詞，整句放得下。值那一格放不下，撥一格就只換了半句話
/// 的開頭。冒號前面那一截就是名字，而這十條都是那個形狀；沒有冒號的原樣不動。
///
/// **English writes the colon `: `**, or the English theme value would be
/// the whole sentence, `[moxiang: black, white-gold, …]`, so the name is cut
/// at whichever comes first.
fn name_of(label: String) -> String {
    let cut = [label.find('：'), label.find(": ")]
        .into_iter()
        .flatten()
        .min();
    match cut {
        Some(at) => label[..at].to_string(),
        None => label,
    }
}

fn drawn(setting: &Setting, value: &str) -> String {
    match setting.kind {
        Kind::Tick => match value {
            "true" => "[x]".to_string(),
            _ => "[ ]".to_string(),
        },
        Kind::Pick(choices) | Kind::PickOr(choices) => {
            // 同底下那一支：`trim_matches` 不是 toml 轉義的反函數，而字面串
            // （`layout = 'horizontal'`）它一個字都剝不掉。
            let word = yumete_config::panel::unwritten(value);
            let word = word.as_str();
            let label = choices
                .iter()
                .find(|c| c.word == word)
                .map(|c| name_of(said(c.label)))
                // 檔裏寫了一個我們不認得的詞：照原樣畫出來，別假裝它是第一個。
                .unwrap_or_else(|| word.to_string());
            format!("[{label}]")
        }
        // Warning: **`trim_matches` 不是 toml 轉義的反函數**（見
        // `yumete_config::panel::unwritten`）——`"a\"b"` 畫出來是 `a\"b`。
        Kind::Count { .. } | Kind::Text | Kind::Colour => yumete_config::panel::unwritten(value),
        // The columns as they are typed, `80 100`; the empty list says so.
        Kind::Columns { .. } => match yumete_config::panel::columns_typed(value) {
            typed if typed.is_empty() => say!("settings.columns.none"),
            typed => typed,
        },
        // The page's own row draws its counts (see [`row_value`]).
        Kind::Page => String::new(),
    }
}

/// A row's value as the list draws it: a page's row says how many items
/// are on, and that it opens.
fn row_value(panel: &Panel, setting: &Setting, value: &str) -> String {
    match setting.kind {
        Kind::Page if setting.path() == "ime.annotation_modes" => {
            format!(
                "{}  ›",
                say!(
                    "settings.annotation-modes.count",
                    panel.annotation_modes().len()
                )
            )
        }
        Kind::Page if setting.path() == THEME_COLOURS_ROW.path() => {
            let set = THEME_COLOURS
                .iter()
                .filter(|c| panel.shown(c).from != Layer::Factory)
                .count();
            format!(
                "{}  ›",
                say!("settings.theme.colours.count", set, THEME_COLOURS.len())
            )
        }
        Kind::Page => {
            let (on, of, _) = panel.flavor_counts();
            format!("{}  ›", say!("settings.flavor-items.count", on, of))
        }
        // Two cells for the swatch, painted in the colour by [`draw_row`].
        Kind::Colour => format!("{SWATCH} {}", drawn(setting, value)),
        _ => drawn(setting, value),
    }
}

/// **A colour's swatch**: two full cells before its value, their ink the
/// colour itself.
const SWATCH: &str = "██";

/// An item's keys under a keymap, as the page writes them: `gz`, `]m`,
/// `C-w e`, `空格 t`.
fn item_keys(keys: &[&str]) -> String {
    keys.iter()
        .map(|key| {
            let internal = yumete_core::actions::written(key);
            let mut presses: Vec<String> = Vec::new();
            let mut chars = internal.chars();
            while let Some(c) = chars.next() {
                let one = match c {
                    yumete_core::actions::ALT => {
                        format!("{c}{}", chars.next().map(String::from).unwrap_or_default())
                    }
                    c => c.to_string(),
                };
                presses.push(yumete_core::actions::spell(&one).trim().to_string());
            }
            // A one-character group key runs into what follows (`gz`, `]m`);
            // a named or held one is set apart (`C-w e`, `空格 t`).
            match presses.split_first() {
                Some((first, rest)) if first.chars().count() == 1 && !rest.is_empty() => {
                    format!("{first}{}", rest.join(""))
                }
                _ => presses.join(" "),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// One line of the list: a group's heading, a row, the reason under a row,
/// or a value in the list a choice opened.
enum Line {
    Heading(usize),
    Row(usize),
    /// A further line of the current row's value, the `k`th of its cell,
    /// typed in or only read.
    More(usize, usize),
    Refused(String),
    Choice(usize),
}

/// **Where a row's value comes from**, at its right end: the layer, and the
/// other file when it says something too (VS Code's 「Modified
/// in」).
fn source_of(panel: &Panel, setting: &Setting) -> String {
    let shown = panel.shown(setting);
    let path = setting.path();
    let other = match shown.from {
        Layer::Local => panel.global.says(&path).map(|_| Layer::Global),
        Layer::Global => panel.local.says(&path).map(|_| Layer::Local),
        Layer::Factory => None,
    };
    match other {
        Some(other) => say!(
            "settings.from-both",
            said(shown.from.label()),
            said(other.label())
        ),
        None => layer_name(setting, shown.from),
    }
}

/// **A layer's name on a row**: a colour no file sets is the theme's, so
/// its bottom layer is named the theme, not the factory.
fn layer_name(setting: &Setting, layer: Layer) -> String {
    match (setting.kind, layer) {
        (Kind::Colour, Layer::Factory) => say!("settings.layer.theme"),
        _ => said(layer.label()),
    }
}

/// **畫一頁。** Gives the terminal's caret while a value is typed in its
/// cell (a bar, in Insert); a search's caret is the command row's.
pub fn draw(
    frame: &mut Frame,
    panel: &Panel,
    config: &Config,
    area: Rect,
) -> Option<ratatui::layout::Position> {
    let ink = crate::theme::Palette::of(config);
    let ground = ink.ground(yumete_config::rung::CHROME);
    let text = ground.fg(ink.text());
    let head = ground.fg(ink.gold()).add_modifier(Modifier::BOLD);
    let quiet = ground.fg(ink.quiet());
    let on = ground.fg(ink.gold()).add_modifier(Modifier::REVERSED);
    let changed = ground.fg(ink.mark());

    HITS.with(|hits| hits.borrow_mut().clear());
    // A window too short for the page and the line being typed: the line
    // keeps its row, and the page gives up everything.
    if area.width == 0 || area.height == 0 {
        return None;
    }
    frame.render_widget(Clear, area);
    let rows = panel.rows();
    // **The groups' column only where there is room for it** (`GROUPS_FROM`).
    let groups = match area.width >= GROUPS_FROM {
        true => GROUPS_WIDE,
        false => 0,
    };
    let col = Columns::of(area, panel, groups);
    let right = col.right;
    let buf = frame.buffer_mut();
    for y in area.y..area.y + area.height {
        for x in area.x..right {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol(" ").set_style(ground);
            }
        }
    }

    // ---- 頂上那一行：三欄的名字 ---------------------------------------------
    //
    // **The page's title, the layer written into and the file are on the
    // status line at its foot**, where the text's mode and file are: this row
    // names the columns, as a table's heading does.
    if panel.page.is_none() {
        let rule = ground.fg(ink.rule());
        put_text(
            buf,
            col.name,
            area.y,
            col.value,
            &say!("settings.column.name"),
            head,
        );
        put_text(buf, col.value.saturating_sub(1), area.y, right, "┆", rule);
        put_text(
            buf,
            col.value,
            area.y,
            col.source,
            &say!("settings.column.value"),
            head,
        );
        put_text(buf, col.source, area.y, right, "┆", rule);
        put_text(
            buf,
            col.source + 1,
            area.y,
            right,
            &say!("settings.column.source"),
            head,
        );
    }

    // ---- 最底下一行：和正文同一條狀態行 ----------------------------------------
    let bottom = match area.height >= 3 {
        true => {
            let y = area.y + area.height - 1;
            draw_status_line(buf, panel, config, area.x, right, y, rows.len());
            y
        }
        false => area.y + area.height,
    };

    // ---- 底下那幾塊有多高，上面那一欄就剩多少 --------------------------------
    //
    // 從下往上排：鍵那一塊、一條橫線、說明那一塊（這一行是什麼、
    // 取什麼值、三層各說了什麼）。說明和鍵都可以折成幾行。
    let split = area.x + groups;
    let note_wide = right.saturating_sub(split + 3) as usize;
    let note_rows: Vec<String> = note_lines(panel)
        .iter()
        .flat_map(|line| fold(line, note_wide))
        .collect();
    // **Only the keys that work now**: the list, a page, a
    // choice's list, a value typed, a search typed.
    let keys = match (
        panel.typing,
        panel.popup.is_some(),
        panel.subpage().filter(|_| panel.page.is_some()),
    ) {
        _ if panel.cell.is_some() => say!("settings.keys-cell"),
        // The `:` line takes no IME, so no `C-^`.
        (Some(Typing::Command), _, _) => say!("settings.keys-command"),
        (Some(Typing::Search), _, _) => say!("settings.keys-search"),
        (None, true, _) => say!("settings.keys-list"),
        (None, false, Some(Subpage::Flavor)) => say!("settings.keys-flavor-page", &panel.redo_key),
        (None, false, Some(Subpage::Annotation)) => {
            say!("settings.keys-annotation-page", &panel.redo_key)
        }
        // **Not a key that does nothing**: with no row there is
        // nothing to change or reset, and a page's row has no value to copy
        // or put back.
        (None, false, None) if panel.colours.is_some() => {
            say!("settings.keys-colours-page", &panel.redo_key, "\"+p")
        }
        (None, false, None) if rows.is_empty() => say!("settings.keys-no-match", &panel.redo_key),
        (None, false, None) if panel.here().is_some_and(|s| s.kind == Kind::Page) => {
            say!("settings.keys-page-row", &panel.redo_key)
        }
        (None, false, None) if !panel.search.is_empty() => {
            say!("settings.keys-searched", &panel.redo_key)
        }
        (None, false, None) => say!("settings.keys", &panel.redo_key, "\"+p"),
    };
    let mut keys_rows = fold_pairs(&keys, right.saturating_sub(area.x + 2) as usize);
    // **A short window gives the keys one row**, and `?` the rest: the
    // list's rows are worth more than keys a glance at the row already shows.
    if area.height < KEYS_FOLD_FROM && keys_rows.len() > 1 && !panel.all_keys {
        let more = say!("settings.keys-more");
        let wide = right.saturating_sub(area.x + 2) as usize;
        // Whole pairs, as many as fit before `? 全部鍵`.
        let room = wide.saturating_sub(yumete_cjk::str_width(&more) + 2);
        let first = fold_pairs(&keys, room)
            .into_iter()
            .next()
            .unwrap_or_default();
        keys_rows = vec![format!("{}  {more}", first.trim_end_matches(','))];
    }
    // Warning: **矮窗口上一塊一塊地讓**：先讓說明那一塊，鍵那一塊最後讓。
    let room = bottom.saturating_sub(area.y + 3);
    let keys_high = (keys_rows.len() as u16 + 1).min(room);
    let block = note_rows.len() as u16 + 4;
    let fits = block < room.saturating_sub(keys_high)
        && bottom.saturating_sub(keys_high + block + 1) >= area.y + 2 + 4;
    let block_high = if fits { block } else { 0 };
    let keys_at = bottom.saturating_sub(keys_high.saturating_sub(1));
    let foot = bottom.saturating_sub(keys_high).max(area.y + 2);
    let block_at = foot.saturating_sub(block_high);
    let note_at = block_at;
    let layers_at = block_at + note_rows.len() as u16 + 1;
    let list_ends = if block_high > 0 {
        block_at.saturating_sub(1)
    } else {
        foot
    };
    let rule = |buf: &mut ratatui::buffer::Buffer, y: u16, from: u16, join: Option<&str>| {
        for x in from..right {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol("─").set_style(quiet);
            }
        }
        if let (Some(join), true) = (join, groups > 0) {
            if let Some(cell) = buf.cell_mut((split, y)) {
                cell.set_symbol(join).set_style(quiet);
            }
        }
    };
    if area.y + 1 < bottom {
        rule(buf, area.y + 1, area.x, Some("┬"));
    }
    if foot < bottom && foot > area.y + 1 {
        rule(buf, foot, area.x, Some("┴"));
    }
    for y in (area.y + 2..foot).filter(|_| groups > 0) {
        if let Some(cell) = buf.cell_mut((split, y)) {
            cell.set_symbol("│").set_style(quiet);
        }
    }
    if block_high > 0 && block_at > area.y + 2 {
        rule(
            buf,
            block_at.saturating_sub(1),
            split + (groups > 0) as u16,
            None,
        );
        if let (Some(cell), true) = (
            buf.cell_mut((split, block_at.saturating_sub(1))),
            groups > 0,
        ) {
            cell.set_symbol("├").set_style(quiet);
        }
    }

    // ---- A file that cannot be read, said at the top ----------
    let banner: Vec<String> = panel
        .unread()
        .iter()
        .flat_map(|(which, (line, why))| {
            fold(
                &say!(
                    "settings.unread",
                    said(which.layer().label()),
                    line + 1,
                    why
                ),
                note_wide,
            )
        })
        .collect();
    let top = (area.y + 2 + banner.len() as u16).min(list_ends);
    for (i, row) in banner.iter().enumerate() {
        let y = area.y + 2 + i as u16;
        if y >= list_ends {
            break;
        }
        put_text(buf, split + 2, y, right, row, changed);
    }

    // ---- 左邊：八組的目録，光標那一組亮着；點一下去它的第一行 -------------------
    let here_group = panel.group();
    let room_for_groups = foot.saturating_sub(area.y + 2) as usize;
    let first_group = match room_for_groups {
        0 => 0,
        _ => here_group.saturating_sub(room_for_groups - 1),
    };
    for (i, named) in GROUPS
        .iter()
        .enumerate()
        .skip(first_group)
        .filter(|_| groups > 0)
    {
        let y = area.y + 2 + (i - first_group) as u16;
        if y >= foot {
            break;
        }
        let name = said(named.label);
        let pad = (groups as usize).saturating_sub(yumete_cjk::str_width(&name) + 2);
        put_text(
            buf,
            area.x,
            y,
            split,
            &format!("  {name}{}", " ".repeat(pad)),
            if i == here_group { head } else { text },
        );
        hit(y, area.x, split, Hit::Group(i));
    }

    // ---- 右邊 --------------------------------------------------------------
    let from = col.name;
    if panel.page.is_some() {
        let (above, below) = match panel.subpage() {
            Some(Subpage::Annotation) => {
                draw_annotation_page(buf, panel, &ink, ground, from, right, top, list_ends)
            }
            _ => draw_flavor_page(buf, panel, &ink, ground, from, right, top, list_ends),
        };
        more_marks(
            buf,
            from,
            right,
            (area.y + 1, list_ends),
            (above, below),
            quiet,
            bottom,
        );
        if block_high > 0 {
            draw_flavor_block(
                buf,
                panel,
                &ink,
                ground,
                split + 3,
                right,
                note_at,
                &note_rows,
                layers_at,
                foot,
            );
        }
        for (i, row) in keys_rows.iter().enumerate() {
            let y = keys_at + i as u16;
            if y >= bottom {
                break;
            }
            put_text(buf, area.x + 2, y, right, row, text);
        }
        return None;
    }
    if rows.is_empty() {
        put_fit(
            buf,
            from,
            top,
            right,
            &say!("settings.no-match", &panel.search),
            quiet,
        );
    }
    // **One list, the groups its headings**, and under the
    // row the reason a value was refused, or the list a choice opened.
    let mut lines: Vec<Line> = Vec::new();
    let mut cursor_line = 0;
    let mut cursor_end = 0;
    for (i, setting) in rows.iter().enumerate() {
        let group = GROUPS
            .iter()
            .position(|n| n.group == setting.group)
            .unwrap_or(0);
        if i == 0 || rows[i - 1].group != setting.group {
            lines.push(Line::Heading(group));
        }
        if i == panel.row {
            cursor_line = lines.len();
        }
        lines.push(Line::Row(i));
        if i == panel.row {
            let tall = match &panel.cell {
                Some(cell) => cell_shape(cell, col.cell_room()).1.len(),
                None => value_lines(panel, setting, &col).len(),
            };
            for k in 1..tall {
                lines.push(Line::More(i, k));
            }
            if let (true, Some(why)) = (panel.cell.is_some(), &panel.refusal) {
                lines.push(Line::Refused(refusal_said(why)));
            }
            if let Some(popup) = &panel.popup {
                for n in 0..popup.words.len() {
                    lines.push(Line::Choice(n));
                }
            }
            cursor_end = lines.len() - 1;
        }
    }
    // **光標走到哪，那一行就跳進畫面**，連同它下面那幾行；它上面
    // 那一組的標題放得下就一起放。
    //
    // **It scrolls as the text does**: the first line stays where it was
    // until the cursor comes within `scrolloff` lines of an edge, rather than
    // the cursor riding the bottom edge all the way down.
    let room = list_ends.saturating_sub(top) as usize;
    let off = config.editor.scrolloff.min(room.saturating_sub(1) / 2);
    let was = FIRST.with(|f| f.get()).min(lines.len().saturating_sub(1));
    let mut first = match room {
        0 => cursor_line,
        _ => {
            let low = (cursor_end + 1 + off).min(lines.len()).saturating_sub(room);
            let high = cursor_line.saturating_sub(off);
            was.clamp(low.min(high), high)
        }
    };
    if first == cursor_line
        && first > 0
        && matches!(lines[first - 1], Line::Heading(_))
        && cursor_end - first + 2 <= room
    {
        first -= 1;
    }
    FIRST.with(|f| f.set(first));
    let mut y = top;
    let mut caret = None;
    let mut last = first;
    for line in lines.iter().skip(first) {
        if y >= list_ends {
            break;
        }
        last += 1;
        match line {
            Line::Heading(group) => {
                put_text(
                    buf,
                    from.saturating_sub(1),
                    y,
                    right,
                    &said(GROUPS[*group].label),
                    head,
                );
            }
            Line::Refused(why) => {
                let why = crate::elide(why, right.saturating_sub(from + 3) as usize);
                put_text(buf, from + 2, y, right, &why, changed);
            }
            Line::Choice(n) => {
                let Some(popup) = &panel.popup else { continue };
                let word = &popup.words[*n];
                let setting = panel.here();
                let line = setting
                    .map(|s| choice_line(s, word))
                    .unwrap_or_else(|| word.clone());
                let line = format!(" {line}");
                let line = crate::elide(&line, right.saturating_sub(col.value + 1) as usize);
                let style = if *n == popup.at {
                    on
                } else {
                    ground.fg(ink.text())
                };
                put_text(buf, col.value, y, right, &line, style);
                hit(y, col.value, right, Hit::Choice(*n));
            }
            Line::Row(i) => {
                let setting = rows[*i];
                let here = *i == panel.row;
                hit(y, from, right, Hit::Row(*i));
                if let Some(at) =
                    draw_row(buf, panel, config, setting, here, (&ink, ground), &col, y)
                {
                    caret = Some(at);
                }
            }
            Line::More(i, k) => {
                hit(y, from, right, Hit::Row(*i));
                if let Some(at) = draw_more(buf, panel, config, rows[*i], &ink, &col, y, *k) {
                    caret = Some(at);
                }
            }
        }
        y += 1;
    }
    let rows_in = |part: &[Line]| part.iter().filter(|l| matches!(l, Line::Row(_))).count();
    let above = rows_in(&lines[..first.min(lines.len())]);
    let below = rows_in(&lines[last.min(lines.len())..]);
    more_marks(
        buf,
        from,
        right,
        (area.y + 1, list_ends),
        (above, below),
        quiet,
        bottom,
    );

    // ---- 右半邊底下那一塊：這一行是什麼，取什麼值，三層各說了什麼 ----------------
    if block_high > 0 {
        for (i, row) in note_rows.iter().enumerate() {
            let y = note_at + i as u16;
            if y >= foot {
                break;
            }
            put_text(buf, split + 3, y, right, row, text);
        }
        if let Some(setting) = panel.here().filter(|s| s.kind != Kind::Page) {
            draw_layers(
                buf,
                panel,
                setting,
                (&ink, ground),
                split + 3,
                right,
                layers_at,
                foot,
            );
        }
    }
    for (i, row) in keys_rows.iter().enumerate() {
        let y = keys_at + i as u16;
        if y >= bottom {
            break;
        }
        put_text(buf, area.x + 2, y, right, row, text);
    }
    caret
}

/// **The page's status line**, the text's own strip at the same place:
/// the mode word in gold where `NOR` stands, the page, the layer a change is
/// written into (`Tab` turns it), its file, and how far down the list the
/// cursor is.
fn draw_status_line(
    buf: &mut ratatui::buffer::Buffer,
    panel: &Panel,
    config: &Config,
    x: u16,
    right: u16,
    y: u16,
    rows: usize,
) {
    let ink = crate::theme::Palette::of(config);
    let bar = crate::status_bar_style(config);
    for at in x..right {
        if let Some(cell) = buf.cell_mut((at, y)) {
            cell.set_symbol(" ").set_style(bar);
        }
    }
    let mode = match panel.cell.as_ref() {
        Some(cell) => format!("CEL.{}", cell.word),
        None => "TBL.NOR".to_string(),
    };
    let mut at = put_text(
        buf,
        x + 1,
        y,
        right,
        &mode,
        bar.fg(ink.gold()).add_modifier(Modifier::BOLD),
    ) + 2;
    let mut said_left = format!(
        "{}   {}",
        say!("settings.title"),
        say!("settings.writing-into", said(panel.into.layer().label()))
    );
    if panel.page.is_some() || panel.colours.is_some() {
        let label = match panel.colours {
            Some(_) => THEME_COLOURS_ROW.label,
            None => panel
                .here()
                .map(|s| s.label)
                .unwrap_or("settings.keys.flavor-items"),
        };
        said_left.push_str(&format!(" › {}", said(label)));
    } else if !panel.search.is_empty() {
        said_left.push_str(&format!(
            "   {}{}",
            say!("settings.prompt-search"),
            panel.search
        ));
    }
    let position = match (panel.page.is_none(), rows) {
        (true, 1..) => say!("settings.position", panel.row + 1, rows),
        _ => String::new(),
    };
    let position_wide = yumete_cjk::str_width(&position) as u16;
    // Three spaces before the position, as on the text's status line.
    let ends = right.saturating_sub(position_wide + 4);
    at = put_text(buf, at, y, ends, &said_left, bar);
    // The file, as much of it as fits, its head given up first.
    let sheet = panel.sheet();
    let file = match (&sheet.path, sheet.there) {
        (Some(p), true) => shorten(p),
        // **那個檔還沒有就在名字後面加一個 `+`**：寫第一項的時候它是被建出來的。
        (Some(p), false) => format!("{}+", shorten(p)),
        (None, _) => say!("settings.no-file"),
    };
    let room = ends.saturating_sub(at + 3) as usize;
    if room > 4 {
        put_text(
            buf,
            at + 3,
            y,
            ends,
            &crate::elide_head(&file, room),
            bar.fg(ink.quiet()),
        );
    }
    if !position.is_empty() {
        put_text(
            buf,
            right.saturating_sub(position_wide + 1),
            y,
            right,
            &position,
            bar,
        );
    }
}

/// One row: the mark of a row set in the file switched to, the name, the
/// value, and where the value comes from.
#[allow(clippy::too_many_arguments)]
fn draw_row(
    buf: &mut ratatui::buffer::Buffer,
    panel: &Panel,
    config: &Config,
    setting: &Setting,
    here: bool,
    (ink, ground): (&crate::theme::Palette, ratatui::style::Style),
    col: &Columns,
    y: u16,
) -> Option<ratatui::layout::Position> {
    let from = col.name;
    let right = col.right;
    let shown = panel.shown(setting);
    let band = match here {
        true => ink.ground(yumete_config::rung::HEAD),
        false => ground,
    };
    if here {
        for x in from..right {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol(" ").set_style(band);
            }
        }
    }
    // **Set in this file**: a mark in the gap before the name.
    if panel.set_here(&setting.path()) {
        put_text(
            buf,
            from.saturating_sub(1),
            y,
            from,
            "*",
            ground.fg(ink.mark()),
        );
    }
    let name = said(setting.label);
    let label = crate::elide(&name, col.value.saturating_sub(from + 1) as usize);
    put_text(
        buf,
        from,
        y,
        col.value.saturating_sub(1),
        &label,
        band.fg(ink.text()),
    );
    // **Rules between the columns, as a table's**, gold on either side of the
    // value under the cursor: the cell a change goes into.
    let rule = match here {
        true => band.fg(ink.gold()),
        false => ground.fg(ink.rule()),
    };
    put_text(buf, col.value.saturating_sub(1), y, right, "┆", rule);
    put_text(buf, col.source, y, right, "┆", rule);
    // The source in its own column, quiet for the factory's.
    let source = match setting.kind {
        Kind::Page => String::new(),
        _ => source_of(panel, setting),
    };
    let source_at = col.source + 1;
    let value_style = value_style(panel, setting, ink, band);
    let caret = match panel.cell.as_ref().filter(|_| here) {
        Some(cell) => draw_cell(
            buf,
            cell,
            (ink, band),
            col.value,
            col.source.saturating_sub(1),
            y,
            0,
        ),
        None => {
            let value = match here {
                true => value_lines(panel, setting, col).swap_remove(0),
                false => crate::elide(&row_value(panel, setting, &shown.value), value_room(col)),
            };
            put_text(buf, col.value, y, col.source, &value, value_style);
            None
        }
    };
    // **The cell under the cursor, as a table's at its top layer**: the
    // whole cell marked, rule to rule, the one look every grid has
    // ([`crate::table::tint_the_cell`]). In the cell, the caret says it.
    if here && panel.cell.is_none() {
        crate::table::tint_the_cell(
            buf,
            ink,
            config,
            col.value.saturating_sub(1),
            (col.source + 1).min(right),
            y,
        );
    }
    if setting.kind == Kind::Colour && !(here && panel.cell.is_some()) {
        if let Some((r, g, b)) =
            yumete_config::parse_hex(&yumete_config::panel::unwritten(&shown.value))
        {
            for x in col.value..(col.value + SWATCH.chars().count() as u16).min(col.source) {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_fg(ratatui::style::Color::Rgb(r, g, b));
                }
            }
        }
    }
    if source_at > col.value + 2 {
        let style = match shown.from {
            Layer::Factory => band.fg(ink.quiet()),
            _ => band.fg(ink.azure()),
        };
        put_text(buf, source_at, y, right, &source, style);
    }
    caret
}

/// **A further line of the current row**: the band and the gold rules
/// carried down, the name and source columns empty, and the `k`th line of
/// the value in its cell — as its editor has it while it is typed, tinted as
/// the cell's first line while it is only read.
#[allow(clippy::too_many_arguments)]
fn draw_more(
    buf: &mut ratatui::buffer::Buffer,
    panel: &Panel,
    config: &Config,
    setting: &Setting,
    ink: &crate::theme::Palette,
    col: &Columns,
    y: u16,
    k: usize,
) -> Option<ratatui::layout::Position> {
    let band = ink.ground(yumete_config::rung::HEAD);
    for x in col.name..col.right {
        if let Some(c) = buf.cell_mut((x, y)) {
            c.set_symbol(" ").set_style(band);
        }
    }
    let rule = band.fg(ink.gold());
    put_text(buf, col.value.saturating_sub(1), y, col.right, "┆", rule);
    put_text(buf, col.source, y, col.right, "┆", rule);
    if let Some(cell) = panel.cell.as_ref() {
        return draw_cell(
            buf,
            cell,
            (ink, band),
            col.value,
            col.source.saturating_sub(1),
            y,
            k,
        );
    }
    let line = value_lines(panel, setting, col)
        .into_iter()
        .nth(k)
        .unwrap_or_default();
    put_text(
        buf,
        col.value,
        y,
        col.source,
        &line,
        value_style(panel, setting, ink, band),
    );
    crate::table::tint_the_cell(
        buf,
        ink,
        config,
        col.value.saturating_sub(1),
        (col.source + 1).min(col.right),
        y,
    );
    None
}

/// How wide a value is drawn in its row: from the value's rule to the
/// source's.
fn value_room(col: &Columns) -> usize {
    col.source.saturating_sub(col.value + 1) as usize
}

/// **The current row's value, whole, in the lines of its cell**: the
/// grid's own breaker at the cell's width, so a font list or a long path is
/// read at once rather than cut; the other rows keep one line and its `…`.
/// Never empty: an empty value still has its line.
fn value_lines(panel: &Panel, setting: &Setting, col: &Columns) -> Vec<String> {
    let value = row_value(panel, setting, &panel.shown(setting).value);
    let mut lines = crate::table::cell_lines(&value, value_room(col).max(1), true);
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// A value's ink: the factory's in the text's colour, a file's in azure.
fn value_style(
    panel: &Panel,
    setting: &Setting,
    ink: &crate::theme::Palette,
    band: ratatui::style::Style,
) -> ratatui::style::Style {
    match panel.shown(setting).from {
        Layer::Factory => band.fg(ink.text()),
        _ => band.fg(ink.azure()),
    }
}

/// Most lines a value being typed takes; a longer one slides by whole lines
/// so the caret's line stays in sight.
const CELL_LINES: usize = 8;

/// **A value in its cell, cut into the lines the cell is drawn on** (`room`
/// cells wide): a long value — a list of fonts — is read whole while it is
/// typed, rather than sliding past the caret on one line. The caret after the
/// last character needs a cell of its own, and gets a line if the last one is
/// full. Gives the characters (a line break drawn as one mark: a value is one
/// line), the lines drawn — at most [`CELL_LINES`], those around the caret —
/// and which of them the caret is on.
fn cell_shape(cell: &CellView, room: usize) -> (Vec<char>, Vec<(usize, usize)>, usize) {
    let chars: Vec<char> = cell
        .text
        .chars()
        .map(|c| if c == '\n' { '↵' } else { c })
        .collect();
    let room = room.max(2);
    // The grid's own breaker, so a value breaks where a table's cell would.
    let text: String = chars.iter().collect();
    let mut lines = yumete_core::mdtable::cell_drawn_rows(&text, room, true);
    if lines.is_empty() {
        lines.push((0, 0));
    }
    // The breaker leaves trailing blanks undrawn; here they are being typed,
    // and the caret goes after them.
    if let Some(last) = lines.last_mut() {
        last.1 = chars.len();
    }
    let last = lines.last().copied().unwrap_or((0, 0));
    let used = drawn_width(&chars[last.0.min(chars.len())..last.1.min(chars.len())]);
    if used + 1 > room && last.1 >= chars.len() && !chars.is_empty() {
        lines.push((chars.len(), chars.len()));
    }
    let caret = cell.caret.min(chars.len());
    let on = lines.iter().rposition(|&(s, _)| s <= caret).unwrap_or(0);
    let first = (on + 1)
        .saturating_sub(CELL_LINES)
        .min(lines.len().saturating_sub(CELL_LINES));
    let shown: Vec<(usize, usize)> = lines.into_iter().skip(first).take(CELL_LINES).collect();
    (chars, shown, on - first)
}

/// **Cells a line of the value takes**: a mark that combines (width 0) rides
/// on the character before it, as the breaker counts a grapheme, and takes a
/// cell only at the start of a line.
fn drawn_width(chars: &[char]) -> usize {
    chars
        .iter()
        .enumerate()
        .map(|(i, &c)| cell_width(c, i == 0))
        .sum()
}

fn cell_width(c: char, first: bool) -> usize {
    match yumete_cjk::char_width(c) {
        0 if first => 1,
        w => w,
    }
}

/// **The value in its cell, being edited**, its `k`th drawn line: as its
/// editor has it, the selection on its ground, the caret a block in Normal
/// and the terminal's bar in Insert (given back for the loop to place).
fn draw_cell(
    buf: &mut ratatui::buffer::Buffer,
    cell: &CellView,
    (ink, band): (&crate::theme::Palette, ratatui::style::Style),
    x: u16,
    end: u16,
    y: u16,
    k: usize,
) -> Option<ratatui::layout::Position> {
    let room = end.saturating_sub(x) as usize;
    if room == 0 {
        return None;
    }
    let (chars, lines, on) = cell_shape(cell, room);
    let &(from, to) = lines.get(k)?;
    let caret = cell.caret.min(chars.len());
    let text = band.fg(ink.text());
    let mut at = x;
    let mut shown = None;
    let mut before: Option<u16> = None;
    for (i, &c) in chars.iter().enumerate().take(to).skip(from) {
        let w = cell_width(c, i == from) as u16;
        if w == 0 {
            if let Some(cell) = before.and_then(|b| buf.cell_mut((b, y))) {
                let joined = format!("{}{c}", cell.symbol());
                cell.set_symbol(&joined);
            }
            continue;
        }
        if at + w > end {
            break;
        }
        before = Some(at);
        let mut style = text;
        if i >= cell.selection.0 && i < cell.selection.1 {
            style = style.bg(ink.selection());
        }
        if i == caret {
            shown = Some(ratatui::layout::Position::new(at, y));
            if !cell.bar {
                style = style.add_modifier(Modifier::REVERSED);
            }
        }
        put_text(buf, at, y, end, &c.to_string(), style);
        at += w;
    }
    if k == on && caret >= chars.len() && at < end {
        if !cell.bar {
            put_text(buf, at, y, end, " ", text.add_modifier(Modifier::REVERSED));
        }
        shown = Some(ratatui::layout::Position::new(at, y));
    }
    shown.filter(|_| cell.bar)
}

/// **The three layers of the row**, one a line, the one in force in gold;
/// a file that cannot be read is unknown, not unset.
#[allow(clippy::too_many_arguments)]
fn draw_layers(
    buf: &mut ratatui::buffer::Buffer,
    panel: &Panel,
    setting: &Setting,
    (ink, ground): (&crate::theme::Palette, ratatui::style::Style),
    x: u16,
    right: u16,
    layers_at: u16,
    foot: u16,
) {
    let shown = panel.shown(setting);
    for (i, (layer, said_value)) in panel.layers(setting).iter().enumerate() {
        let y = layers_at + i as u16;
        if y >= foot {
            break;
        }
        let unread = match layer {
            Layer::Factory => false,
            Layer::Global => panel.global.unread.is_some(),
            Layer::Local => panel.local.unread.is_some(),
        };
        let value = match (said_value, unread) {
            (Some(v), _) => drawn(setting, v),
            (None, true) => say!("settings.layer.unknown"),
            (None, false) => say!("settings.layer.unset"),
        };
        let name = layer_name(setting, *layer);
        let pad = 8usize.saturating_sub(yumete_cjk::str_width(&name));
        let mut line = format!("{name}{}{value}", " ".repeat(pad));
        let mark = format!("   {}", say!("settings.layer.in-force"));
        let room = right.saturating_sub(x) as usize;
        if *layer == shown.from
            && yumete_cjk::str_width(&line) + yumete_cjk::str_width(&mark) <= room
        {
            line.push_str(&mark);
        }
        let style = match (said_value.is_some(), *layer == shown.from) {
            (_, true) => ground.fg(ink.gold()),
            (true, _) => ground.fg(ink.azure()),
            (false, _) => ground.fg(ink.quiet()),
        };
        put_text(buf, x, y, right, &crate::elide(&line, room), style);
    }
}

/// **A value as its list shows it**: its name, then what it means — a
/// theme's description after its name, or the word the file writes when the
/// name says it all (`從不  never`). An annotation mode the config adds and a
/// scheme the input method found are their names.
fn choice_line(setting: &Setting, word: &str) -> String {
    let (Kind::Pick(choices) | Kind::PickOr(choices)) = setting.kind else {
        return word.to_string();
    };
    let label = match choices.iter().find(|c| c.word == word) {
        Some(choice) => said(choice.label),
        None if setting.path() == "ime.annotation" => crate::annotation_label(Some(word)),
        None => return word.to_string(),
    };
    let cut = [
        label.find('：').map(|at| (at, '：'.len_utf8())),
        label.find(": ").map(|at| (at, 2)),
    ]
    .into_iter()
    .flatten()
    .min();
    match cut {
        Some((at, len)) => format!("{}  {}", &label[..at], label[at + len..].trim()),
        None if label == word => label,
        None => format!("{label}  {word}"),
    }
}

/// **The description line, always there for the row under the cursor**:
/// what it does, then what it is and takes — a switch, a
/// number and its range, the choices, a piece of text — and its factory
/// value, then what `0` means where it means something.
fn note_lines(panel: &Panel) -> Vec<String> {
    let mut lines = vec![note_for(panel)];
    if panel.page.is_some() {
        return lines;
    }
    let Some(setting) = panel.here() else {
        return lines;
    };
    let factory = drawn(setting, &panel.factory_of(setting));
    let english = yumete_core::messages::language() == yumete_core::messages::Language::English;
    let about = match setting.kind {
        Kind::Tick => say!("settings.about.tick", factory),
        Kind::Count {
            low,
            high,
            zero,
            off,
        } => {
            let range = match zero.is_some() && low > 0 {
                true => say!("settings.range-or-zero", low, high),
                false => say!("settings.range", low, high),
            };
            let mut about = say!("settings.about.count", range, factory);
            for tag in [zero, off].into_iter().flatten() {
                match english {
                    true => about.push_str(&format!(" ({})", said(tag))),
                    false => about.push_str(&format!("（{}）", said(tag))),
                }
            }
            about
        }
        Kind::Pick(_) | Kind::PickOr(_) => {
            let names: Vec<String> = panel
                .choices(setting)
                .iter()
                .map(|w| drawn(setting, &format!("{w:?}")))
                .collect();
            say!(
                "settings.about.choice",
                names.join(&say!("label.comma")),
                factory
            )
        }
        Kind::Columns { low, high } => say!(
            "settings.about.columns",
            say!("settings.range", low, high),
            factory
        ),
        Kind::Text => say!("settings.about.text", factory),
        Kind::Colour => say!("settings.about.colour", factory),
        Kind::Page => return lines,
    };
    lines.push(about);
    // **A borrowed theme's code is its own** (`Pinned`): the colours named
    // for code do not paint it there, and the page says so.
    if setting.kind == Kind::Colour && panel.theme().pinned.is_some() {
        lines.push(say!("settings.theme.colours.borrowed"));
    }
    lines
}

/// **The annotation modes' page**: each mode under its name,
/// its eight fields with their ticks, and on the right the file that set
/// a field when one did.
#[allow(clippy::too_many_arguments)]
fn draw_annotation_page(
    buf: &mut ratatui::buffer::Buffer,
    panel: &Panel,
    ink: &crate::theme::Palette,
    ground: ratatui::style::Style,
    from: u16,
    right: u16,
    top: u16,
    ends: u16,
) -> (usize, usize) {
    let text = ground.fg(ink.text());
    let quiet = ground.fg(ink.quiet());
    // One line each, headings among them: (row index, heading or field).
    let mut lines: Vec<(
        Option<usize>,
        String,
        Option<yumete_config::panel::AnnotationRow>,
    )> = Vec::new();
    for (i, (heading, row)) in panel.annotation_rows().into_iter().enumerate() {
        if let Some(mode) = heading {
            let label = crate::annotation_label(Some(&mode));
            let mut head = match label == mode {
                true => mode.clone(),
                false => format!("{label}  {mode}"),
            };
            if panel.mode_fields(&mode).is_empty() {
                head.push_str(&format!("  {}", say!("settings.annotation-modes.empty")));
            }
            lines.push((None, head, None));
        }
        lines.push((Some(i), String::new(), Some(row)));
    }
    let here = panel.page.unwrap_or(0);
    let at = lines
        .iter()
        .position(|(i, _, _)| *i == Some(here))
        .unwrap_or(0);
    let room = ends.saturating_sub(top) as usize;
    let first = match room {
        0 => 0,
        _ => at.saturating_sub(room - 1),
    };
    let shown = (ends.saturating_sub(top) as usize).min(lines.len().saturating_sub(first));
    let rows_in = |part: &[(
        Option<usize>,
        String,
        Option<yumete_config::panel::AnnotationRow>,
    )]| { part.iter().filter(|(i, _, _)| i.is_some()).count() };
    let out_of_sight = (rows_in(&lines[..first]), rows_in(&lines[first + shown..]));
    for (n, (index, head, row)) in lines.iter().enumerate().skip(first) {
        let y = top + (n - first) as u16;
        if y >= ends {
            break;
        }
        let Some(row) = row else {
            put_text(buf, from, y, right, head, quiet);
            continue;
        };
        if let Some(i) = index {
            hit(y, from, right, Hit::PageRow(*i));
        }
        if panel.set_here(&format!("ime.annotation_modes.{}.{}", row.mode, row.field)) {
            put_text(
                buf,
                from.saturating_sub(1),
                y,
                from,
                "*",
                ground.fg(ink.mark()),
            );
        }
        let on_it = *index == Some(here);
        let band = match on_it {
            true => ink.ground(yumete_config::rung::HEAD),
            false => ground,
        };
        if on_it {
            for x in from..right {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_symbol(" ").set_style(band);
                }
            }
        }
        let lit = |style: ratatui::style::Style| match (on_it, band.bg) {
            (true, Some(bg)) => style.bg(bg),
            _ => style,
        };
        let (on, layer) = panel.field_shown(row);
        let tick = match on {
            true => "[x]",
            false => "[ ]",
        };
        let tick_style = match on_it {
            true => band.fg(ink.gold()).add_modifier(Modifier::REVERSED),
            false => text,
        };
        put_text(buf, from + 1, y, right, tick, tick_style);
        let note = match layer {
            Layer::Factory => String::new(),
            other => said(other.label()),
        };
        let note_wide = yumete_cjk::str_width(&note) as u16;
        let note_at = right.saturating_sub(note_wide + 1);
        let name_at = from + 5;
        let name = crate::elide(
            &said(yumete_config::annotation_field_label(row.field)),
            note_at.saturating_sub(name_at + 1) as usize,
        );
        put_text(buf, name_at, y, note_at, &name, lit(text));
        if !note.is_empty() && note_at > name_at {
            put_text(buf, note_at, y, right, &note, lit(ground.fg(ink.azure())));
        }
    }
    out_of_sight
}

/// The level row's own hint, shown on the page as on the list.
const SETTINGS_FLAVOR_HINT: &str = "settings.keys.flavor.hint";

/// One line of the page: a heading, or a row with its index.
enum PageLine {
    Heading(String),
    Row(usize, FlavorRow),
}

/// **The flavour's page, in the right half**: the level,
/// then each item with its tick, its keys, its name, and on the right
/// where its state comes from or which binding took its keys.
#[allow(clippy::too_many_arguments)]
fn draw_flavor_page(
    buf: &mut ratatui::buffer::Buffer,
    panel: &Panel,
    ink: &crate::theme::Palette,
    ground: ratatui::style::Style,
    from: u16,
    right: u16,
    top: u16,
    ends: u16,
) -> (usize, usize) {
    let text = ground.fg(ink.text());
    let quiet = ground.fg(ink.quiet());
    let keymap = panel.flavor_keymap();
    let mut lines: Vec<PageLine> = Vec::new();
    for (i, (section, row)) in panel.flavor_rows().into_iter().enumerate() {
        if let Some(section) = section {
            lines.push(PageLine::Heading(match section {
                FlavorSection::Basic => say!("keys.flavor.basic"),
                FlavorSection::Full => say!("keys.flavor.full"),
                FlavorSection::Other(other, level) => say!(
                    "settings.flavor.only-under",
                    other.name(),
                    match level {
                        yumete_cjk::FlavorLevel::Full => say!("keys.flavor.full"),
                        _ => say!("keys.flavor.basic"),
                    }
                ),
            }));
        }
        lines.push(PageLine::Row(i, row));
    }
    let here = panel.page.unwrap_or(0);
    let at = lines
        .iter()
        .position(|l| matches!(l, PageLine::Row(i, _) if *i == here))
        .unwrap_or(0);
    let room = ends.saturating_sub(top) as usize;
    let first = match room {
        0 => 0,
        _ => at.saturating_sub(room - 1),
    };
    // The keys column is as wide as the widest keys, at most 14.
    let keys_of =
        |item: yumete_cjk::FlavorItem| item_keys(item.keys_under(panel.item_keymap(item)));
    let keys_wide = yumete_cjk::FlavorItem::ALL
        .iter()
        .map(|i| yumete_cjk::str_width(&keys_of(*i)))
        .max()
        .unwrap_or(0)
        .min(14) as u16;
    let shown = (ends.saturating_sub(top) as usize).min(lines.len().saturating_sub(first));
    let rows_in = |part: &[PageLine]| {
        part.iter()
            .filter(|l| matches!(l, PageLine::Row(..)))
            .count()
    };
    let out_of_sight = (rows_in(&lines[..first]), rows_in(&lines[first + shown..]));
    for (n, line) in lines.iter().enumerate().skip(first) {
        let y = top + (n - first) as u16;
        if y >= ends {
            break;
        }
        match line {
            PageLine::Heading(name) => {
                put_text(buf, from, y, right, name, quiet);
            }
            PageLine::Row(i, row) => {
                hit(y, from, right, Hit::PageRow(*i));
                let path = match row {
                    FlavorRow::Level => "keys.flavor".to_string(),
                    FlavorRow::Item(item) => format!("keys.flavor_items.{}", item.id()),
                };
                if panel.set_here(&path) {
                    put_text(
                        buf,
                        from.saturating_sub(1),
                        y,
                        from,
                        "*",
                        ground.fg(ink.mark()),
                    );
                }
                let on_it = *i == here;
                let band = match on_it {
                    true => ink.ground(yumete_config::rung::HEAD),
                    false => ground,
                };
                if on_it {
                    for x in from..right {
                        if let Some(cell) = buf.cell_mut((x, y)) {
                            cell.set_symbol(" ").set_style(band);
                        }
                    }
                }
                let lit = |style: ratatui::style::Style| match (on_it, band.bg) {
                    (true, Some(bg)) => style.bg(bg),
                    _ => style,
                };
                match row {
                    FlavorRow::Level => {
                        let level = panel.flavor_level();
                        let name = format!("{} ", say!("settings.keys.flavor"));
                        put_text(buf, from, y, right, &name, lit(text));
                        let value = format!(
                            "[{}]",
                            match level {
                                yumete_cjk::FlavorLevel::Off => say!("keys.flavor.off"),
                                yumete_cjk::FlavorLevel::Basic => say!("keys.flavor.basic"),
                                yumete_cjk::FlavorLevel::Full => say!("keys.flavor.full"),
                            }
                        );
                        let x = from + yumete_cjk::str_width(&name) as u16;
                        let style = match on_it {
                            true => band.fg(ink.gold()).add_modifier(Modifier::REVERSED),
                            false => text,
                        };
                        put_text(buf, x, y, right, &value, style);
                        let (on, of, named) = panel.flavor_counts();
                        let mut sum = format!(
                            "{}  {}",
                            keymap.name(),
                            say!("settings.flavor-items.count", on, of)
                        );
                        if named > 0 {
                            sum.push_str(&format!(
                                "，{}",
                                say!("settings.flavor-items.named", named)
                            ));
                        }
                        let x = x + yumete_cjk::str_width(&value) as u16 + 3;
                        put_fit(buf, x, y, right, &sum, lit(quiet));
                    }
                    FlavorRow::Item(item) => {
                        let (on, source) = panel.item_shown(*item);
                        let tick = match on {
                            true => "[x]",
                            false => "[ ]",
                        };
                        let other = !item.info().keymaps.contains(&keymap);
                        let body = match other {
                            true => lit(quiet),
                            false => lit(text),
                        };
                        let tick_style = match on_it {
                            true => band.fg(ink.gold()).add_modifier(Modifier::REVERSED),
                            false => body,
                        };
                        put_text(buf, from + 1, y, right, tick, tick_style);
                        let keys = crate::elide(&keys_of(*item), keys_wide as usize);
                        put_text(buf, from + 5, y, right, &keys, body);
                        let name_at = from + 5 + keys_wide + 2;
                        // The right end: who set it, or who took its keys.
                        let taken = panel.item_taken(*item);
                        let (note, note_style) = match (taken.is_empty(), source) {
                            (false, _) => (
                                say!(
                                    "settings.flavor.taken",
                                    item_keys(&taken),
                                    match item.info().insert {
                                        true => "[keys.insert]",
                                        false => "[keys.normal]",
                                    }
                                ),
                                lit(ground.fg(ink.mark())),
                            ),
                            (true, ItemFrom::Layer(layer)) => {
                                (said(layer.label()), lit(ground.fg(ink.azure())))
                            }
                            (true, ItemFrom::Level) => (String::new(), body),
                        };
                        let note_wide = yumete_cjk::str_width(&note) as u16;
                        let note_at = right.saturating_sub(note_wide + 1);
                        let name = crate::elide(
                            &said(item.info().label),
                            note_at.saturating_sub(name_at + 1) as usize,
                        );
                        put_text(buf, name_at, y, note_at, &name, body);
                        if !note.is_empty() && note_at > name_at {
                            put_text(buf, note_at, y, right, &note, note_style);
                        }
                    }
                }
            }
        }
    }
    out_of_sight
}

/// The page's note and layers: what the item does and what its key does
/// with it off, then the level's answer and each file's.
#[allow(clippy::too_many_arguments)]
fn draw_flavor_block(
    buf: &mut ratatui::buffer::Buffer,
    panel: &Panel,
    ink: &crate::theme::Palette,
    ground: ratatui::style::Style,
    x: u16,
    right: u16,
    note_at: u16,
    note_rows: &[String],
    layers_at: u16,
    foot: u16,
) {
    for (i, row) in note_rows.iter().enumerate() {
        let y = note_at + i as u16;
        if y >= foot {
            break;
        }
        put_text(buf, x, y, right, row, ground.fg(ink.text()));
    }
    // A field of a mode: the factory's tick, then each file's.
    if let Some(row) = panel.annotation_here() {
        let (_, from) = panel.field_shown(&row);
        let layers = panel.field_layers(&row);
        let from = match from {
            Layer::Factory => ItemFrom::Level,
            other => ItemFrom::Layer(other),
        };
        return draw_tick_layers(
            buf,
            ink,
            ground,
            x,
            right,
            layers_at,
            foot,
            layers,
            from,
            said(Layer::Factory.label()),
        );
    }
    let Some(FlavorRow::Item(item)) = panel.flavor_here() else {
        return;
    };
    let (_, from) = panel.item_shown(item);
    draw_tick_layers(
        buf,
        ink,
        ground,
        x,
        right,
        layers_at,
        foot,
        panel.item_layers(item),
        from,
        say!("settings.layer.level"),
    );
}

/// A tick's three layers, one a line, the one in force in gold.
#[allow(clippy::too_many_arguments)]
fn draw_tick_layers(
    buf: &mut ratatui::buffer::Buffer,
    ink: &crate::theme::Palette,
    ground: ratatui::style::Style,
    x: u16,
    right: u16,
    layers_at: u16,
    foot: u16,
    layers: [(Layer, Option<bool>); 3],
    from: ItemFrom,
    factory: String,
) {
    for (i, (layer, value)) in layers.iter().enumerate() {
        let y = layers_at + i as u16;
        if y >= foot {
            break;
        }
        let name = match layer {
            Layer::Factory => factory.clone(),
            other => said(other.label()),
        };
        let shown = match value {
            Some(true) => "[x]".to_string(),
            Some(false) => "[ ]".to_string(),
            None => say!("settings.layer.unset"),
        };
        let pad = 8usize.saturating_sub(yumete_cjk::str_width(&name));
        let mut line = format!("{name}{}{shown}", " ".repeat(pad));
        let in_force = match from {
            ItemFrom::Level => *layer == Layer::Factory,
            ItemFrom::Layer(l) => *layer == l,
        };
        if in_force {
            line.push_str(&format!("   {}", say!("settings.layer.in-force")));
        }
        let style = match (value.is_some(), in_force) {
            (_, true) => ground.fg(ink.gold()),
            (true, _) => ground.fg(ink.azure()),
            (false, _) => ground.fg(ink.quiet()),
        };
        put_fit(buf, x, y, right, &line, style);
    }
}

/// **How many rows are out of sight, said on the rules above and below the
/// list**: at 80×24 half of 標記 is cut off, and that needs a sign.
#[allow(clippy::too_many_arguments)]
fn more_marks(
    buf: &mut ratatui::buffer::Buffer,
    from: u16,
    right: u16,
    (up, down): (u16, u16),
    (above, below): (usize, usize),
    style: ratatui::style::Style,
    bottom: u16,
) {
    if above > 0 {
        put_text(
            buf,
            from,
            up,
            right,
            &format!(" {} ", say!("settings.more-above", above)),
            style,
        );
    }
    if below > 0 && down < bottom && down > up {
        put_text(
            buf,
            from,
            down,
            right,
            &format!(" {} ", say!("settings.more-below", below)),
            style,
        );
    }
}

/// Why a value was not taken, as the line under its row says it: what is
/// taken, by name or by range.
fn refusal_said(why: &Refusal) -> String {
    let range = |low: usize, high: usize, zero: bool| match zero {
        true => say!("settings.range-or-zero", low, high),
        false => say!("settings.range", low, high),
    };
    let names = |names: &[String]| names.join(&say!("label.comma"));
    match why {
        Refusal::NotANumber { low, high, zero } => {
            say!("settings.refused.not-a-number", range(*low, *high, *zero))
        }
        Refusal::OutOfRange { low, high, zero } => {
            say!("settings.refused.out-of-range", range(*low, *high, *zero))
        }
        Refusal::Empty { names: list } if list.is_empty() => say!("settings.refused.empty"),
        Refusal::Empty { names: list } => say!("settings.refused.empty-names", names(list)),
        Refusal::NotOneOf { word, names: list } => {
            say!("settings.refused.not-one-of", word, names(list))
        }
        Refusal::Loader(said) => said.clone(),
    }
}

/// 底下那一句說明：這一項是幹什麽的。
fn note_for(panel: &Panel) -> String {
    // A hint marks keys and names with backticks, which the generated
    // reference draws as code; here they would show as themselves.
    note_text(panel).replace('`', "")
}

fn note_text(panel: &Panel) -> String {
    if let Some(row) = panel.annotation_here() {
        let english = yumete_core::messages::language() == yumete_core::messages::Language::English;
        let gap = if english { "  " } else { "　" };
        let mut note = format!("[ime.annotation_modes.{}] {}", row.mode, row.field);
        if panel.mode_fields(&row.mode).is_empty() {
            note.push_str(&format!("{gap}{}", say!("settings.annotation-modes.empty")));
        }
        return note;
    }
    match panel.flavor_here() {
        Some(FlavorRow::Level) => return said(SETTINGS_FLAVOR_HINT),
        Some(FlavorRow::Item(item)) => {
            let english =
                yumete_core::messages::language() == yumete_core::messages::Language::English;
            let gap = if english { "  " } else { "　" };
            return format!("{}{gap}{}", item.id(), said(item.info().hint));
        }
        None => {}
    }
    let Some(setting) = panel.here() else {
        return String::new();
    };
    let mut note = said(setting.hint);
    // A colour's name says what it paints; its key, as `config.toml` writes
    // it, goes first here, as an annotation field's and a flavour item's do.
    if setting.kind == Kind::Colour {
        let english = yumete_core::messages::language() == yumete_core::messages::Language::English;
        let gap = if english { "  " } else { "　" };
        note = format!("[{}] {}{gap}{note}", setting.table, setting.key);
    }
    // Warning: **改的那一層被蓋着就說一句。** 不說的話，一個人在全局上按空格而
    // 本項目壓着這一項，螢幕上那一行紋絲不動——看起來像鍵壞了。
    if panel.shadowed(setting) {
        let english = yumete_core::messages::language() == yumete_core::messages::Language::English;
        let gap = if english { "  " } else { "　" };
        note.push_str(&format!("{gap}{}", say!("settings.shadowed")));
    }
    note
}

/// 家目録寫成 `~`。
pub(crate) fn shorten(path: &std::path::Path) -> String {
    let shown = path.display().to_string();
    match std::env::var("HOME").ok().filter(|h| !h.is_empty()) {
        Some(home) if shown.starts_with(&home) => format!("~{}", &shown[home.len()..]),
        _ => shown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yumete_config::panel::Which;
    use yumete_core::input::Mode;

    /// **畫一頁，讀回來。** 用真的緩衝區。
    fn shot(panel: &Panel, width: u16, height: u16) -> String {
        let config = Config::default();
        crate::theme::settle(&config, None);
        let backend = ratatui::backend::TestBackend::new(width, height);
        let mut terminal = ratatui::Terminal::new(backend).expect("a terminal");
        terminal
            .draw(|frame| {
                draw(frame, panel, &config, Rect::new(0, 0, width, height));
            })
            .expect("one frame");
        crate::buffer_to_text(terminal.backend().buffer())
    }

    /// Where `text` is on a frame drawn by [`shot`]: `(x, y)`.
    fn find_on(page: &str, text: &str) -> (u16, u16) {
        for (y, line) in page.lines().enumerate() {
            if let Some(at) = line.find(text) {
                return (yumete_cjk::str_width(&line[..at]) as u16, y as u16);
            }
        }
        panic!("no {text:?} on:\n{page}")
    }

    /// A fresh directory under the temporary one.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("yumete-setpage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// An editor holding a line of text, and a seat with a panel on `global`
    /// (a file in `dir`) open on `path`.
    fn seated(dir: &std::path::Path, global: &str, path: &str) -> (Editor, Seat) {
        let file = dir.join("config.toml");
        if !global.is_empty() {
            std::fs::write(&file, global).unwrap();
        }
        let mut panel = Panel::open(Some(file), Some(dir.join("local.toml")));
        assert!(panel.go_to(path, |_| Vec::new()), "{path}");
        let mut ed = Editor::new();
        ed.on_key(Key::Char('i'));
        for c in "稿子上的一行".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Esc);
        ed.set_settings_open(true);
        (
            ed,
            Seat {
                panel: Some(panel),
                config: Some(|_| Config::default()),
                ..Default::default()
            },
        )
    }

    /// Keys as the loop gives them: the panel first, the cell's editor or the
    /// text's when the panel gives them back, and the panel settled after each.
    fn keys(seat: &mut Seat, ed: &mut Editor, keys: &[Key]) {
        for key in keys {
            if !seat.took(ed, Some(*key)) {
                match seat.lend_cell() {
                    Some(mut cell) => {
                        cell.on_key(*key);
                        seat.take_back_cell(cell);
                    }
                    None => {
                        ed.on_key(*key);
                    }
                }
            }
            seat.settle(ed);
        }
    }

    fn chars(text: &str) -> Vec<Key> {
        text.chars().map(Key::Char).collect()
    }

    fn file(dir: &std::path::Path) -> String {
        std::fs::read_to_string(dir.join("config.toml")).unwrap_or_default()
    }

    fn page(seat: &Seat) -> &Panel {
        seat.panel.as_ref().expect("open")
    }

    /// **The page**: the groups down the left, one list with the groups as
    /// headings, both files as tabs, the keys of the list at the foot.
    #[test]
    fn the_page_has_its_groups_tabs_and_list() {
        let p = Panel::open(None, None);
        let page = shot(&p, 110, 34);
        for named in GROUPS {
            assert!(
                page.contains(&said(named.label)),
                "{}:\n{page}",
                named.label
            );
        }
        assert!(
            page.contains(&say!("settings.layer.global"))
                && page.contains(&say!("settings.layer.local")),
            "{page}"
        );
        for row in ["排版方向", "每縱字數"] {
            assert!(page.contains(row), "{row}:\n{page}");
        }
        assert!(
            page.contains('┬') && page.contains('┴') && page.contains('│'),
            "{page}"
        );
        assert!(
            page.contains(&say!("settings.keys").chars().take(8).collect::<String>()),
            "{page}"
        );
        // The heading of the first group stands above its first row.
        let (_, heading) = find_on(
            &page.lines().skip(2).collect::<Vec<_>>().join("\n"),
            &said(GROUPS[0].label),
        );
        let (_, first) = find_on(
            &page.lines().skip(2).collect::<Vec<_>>().join("\n"),
            "排版方向",
        );
        assert_eq!(heading + 1, first, "{page}");
    }

    /// **`j` walks across groups**, `gg` and `G` go to the ends, and the
    /// left column lights the group the cursor is in.
    #[test]
    fn j_crosses_groups_and_gg_g_go_to_the_ends() {
        let dir = scratch("walk");
        let last = all_rows()
            .iter()
            .rposition(|s| s.group == GROUPS[0].group)
            .unwrap();
        let (mut ed, mut seat) = seated(&dir, "", &all_rows()[last].path());
        let last_of_layout = page(&seat).row;
        assert_eq!(page(&seat).group(), 0);
        keys(&mut seat, &mut ed, &[Key::Char('j')]);
        assert_eq!(
            (page(&seat).row, page(&seat).group()),
            (last_of_layout + 1, 1)
        );
        keys(&mut seat, &mut ed, &[Key::Char('G')]);
        assert_eq!(page(&seat).row, all_rows().len() - 1);
        keys(&mut seat, &mut ed, &[Key::Char('g'), Key::Char('g')]);
        assert_eq!(page(&seat).row, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A switch is written at once, `u` writes it back, `C-r` or `U`
    /// again** (save model A): no 「未保存」, nothing to ask on leaving. The
    /// hints name the redo key the text's keymap uses.
    #[test]
    fn a_change_is_written_at_once_and_u_takes_it_back() {
        let dir = scratch("write");
        let (mut ed, mut seat) = seated(&dir, "# mine\n[editor]\nindent = 4\n", "editor.soft_wrap");
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert!(
            file(&dir).contains("soft_wrap = false") && file(&dir).contains("# mine"),
            "{}",
            file(&dir)
        );
        assert!(ed.status().contains("config.toml"), "{}", ed.status());
        assert!(ed.take_config_reload(), "and it takes effect");
        keys(&mut seat, &mut ed, &[Key::Char(' ')]);
        assert!(
            file(&dir).contains("soft_wrap = true"),
            "Space flips it back: {}",
            file(&dir)
        );
        keys(&mut seat, &mut ed, &[Key::Char('u')]);
        assert!(file(&dir).contains("soft_wrap = false"));
        assert!(
            ed.status().starts_with(
                &say!("settings.undone", "")
                    .chars()
                    .take(2)
                    .collect::<String>()
            ),
            "{}",
            ed.status()
        );
        keys(&mut seat, &mut ed, &[Key::Char('u'), Key::Char('u')]);
        assert_eq!(file(&dir), "# mine\n[editor]\nindent = 4\n");
        assert_eq!(ed.status(), say!("settings.nothing-to-undo"));
        keys(&mut seat, &mut ed, &[Key::Ctrl('r')]);
        assert!(file(&dir).contains("soft_wrap = false"), "{}", file(&dir));
        keys(&mut seat, &mut ed, &[Key::Char('U')]);
        assert!(file(&dir).contains("soft_wrap = true"), "{}", file(&dir));
        // Helix's keymap: the hints say `U`; vim's: `C-r`.
        let hint = |seat: &Seat| shot(page(seat), 200, 34);
        assert!(
            hint(&seat).contains("U 重做") || hint(&seat).contains("U redo"),
            "{}",
            hint(&seat)
        );
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        keys(&mut seat, &mut ed, &[Key::Char('j'), Key::Char('k')]);
        assert!(
            hint(&seat).contains("C-r 重做") || hint(&seat).contains("C-r redo"),
            "{}",
            hint(&seat)
        );
        // `q` closes, with nothing to ask.
        keys(&mut seat, &mut ed, &[Key::Char('q')]);
        assert!(seat.panel.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **Enter on a choice opens its list**, each value with what it means;
    /// `j` and Enter pick one, Esc puts the list away; a theme is tried as
    /// the cursor walks, put back on Esc, kept on Enter.
    #[test]
    fn enter_on_a_choice_opens_a_list_and_a_theme_is_tried() {
        let dir = scratch("choice");
        let (mut ed, mut seat) = seated(&dir, "", "editor.margin");
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(page(&seat).popup_word(), Some("dense"));
        let drawn = shot(page(&seat), 110, 40);
        assert!(
            drawn.contains("loose") && drawn.contains(&said("settings.margin.loose")),
            "{drawn}"
        );
        assert!(
            drawn.contains(
                &say!("settings.keys-list")
                    .chars()
                    .take(6)
                    .collect::<String>()
            ),
            "{drawn}"
        );
        keys(&mut seat, &mut ed, &[Key::Char('j'), Key::Enter]);
        assert!(file(&dir).contains("margin = \"loose\""), "{}", file(&dir));
        assert!(page(&seat).popup.is_none());

        let mut seat2 = seat;
        page_mut(&mut seat2).go_to("theme.name", |_| Vec::new());
        keys(&mut seat2, &mut ed, &[Key::Enter, Key::Char('j')]);
        assert!(matches!(seat2.take_preview(), Some(Preview::Show(name)) if name == "one-dark"));
        keys(&mut seat2, &mut ed, &[Key::Esc]);
        assert_eq!(seat2.take_preview(), Some(Preview::Undo));
        assert!(!file(&dir).contains("[theme]"));
        keys(
            &mut seat2,
            &mut ed,
            &[Key::Enter, Key::Char('j'), Key::Char('j'), Key::Enter],
        );
        let _ = seat2.take_preview();
        assert!(file(&dir).contains("name = \"github\""), "{}", file(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn page_mut(seat: &mut Seat) -> &mut Panel {
        seat.panel.as_mut().expect("open")
    }

    /// **A number is edited in its cell** with the text's keys (`CEL.NOR`):
    /// **配色's custom colours open the theme's 24 colours**, each named by
    /// what it paints with its key on the description line, with its swatch
    /// and the theme's colour, said to be the theme's, until a file sets it;
    /// a value typed in the cell writes the override, an empty one takes it
    /// away, and one the loader refuses is refused in the loader's words.
    /// `h` comes back to the row they were opened from.
    #[test]
    fn the_colours_page_lists_sets_and_clears_the_theme_colours() {
        let dir = scratch("colours");
        let (mut ed, mut seat) = seated(&dir, "", "theme.colours");
        let entry = page(&seat).row;
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(page(&seat).rows().len(), 24);
        assert_eq!(page(&seat).here().map(|s| s.key), Some("ink"));
        let (r, g, b) = yumete_config::ThemeConfig::default()
            .colour("gold")
            .unwrap();
        let theirs = format!("#{r:02x}{g:02x}{b:02x}");
        let drawn = shot(page(&seat), 110, 40);
        assert!(
            drawn.contains(&said("settings.theme.colour.lime-light"))
                && drawn.contains(&format!("██ {theirs}")),
            "{drawn}"
        );
        assert!(drawn.contains(&say!("settings.position", 1, 24)), "{drawn}");
        // A colour no file sets comes from the theme, and says so.
        let (_, row) = find_on(&drawn, &said("settings.theme.colour.gold"));
        let line = drawn.lines().nth(row as usize).unwrap_or_default();
        assert!(
            line.trim_end().ends_with(&say!("settings.layer.theme")),
            "{line}"
        );
        assert!(!line.contains(&said(Layer::Factory.label())), "{line}");
        // The key the config file writes stands on the description line.
        assert!(drawn.contains("[theme] ink"), "{drawn}");
        // 墨香 paints code with these colours, so the page has nothing to add.
        assert!(
            !drawn.contains(&say!("settings.theme.colours.borrowed")),
            "{drawn}"
        );
        // gold, typed in its cell.
        keys(&mut seat, &mut ed, &[Key::Char('j'); 6]);
        assert_eq!(page(&seat).here().map(|s| s.key), Some("gold"));
        keys(&mut seat, &mut ed, &[Key::Char('c')]);
        keys(&mut seat, &mut ed, &chars("#d4a017"));
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert!(file(&dir).contains("gold = \"#d4a017\""), "{}", file(&dir));
        let drawn = shot(page(&seat), 110, 40);
        assert!(drawn.contains("██ #d4a017"), "{drawn}");
        assert!(drawn.contains("[theme] gold"), "{drawn}");
        let (_, row) = find_on(&drawn, &said("settings.theme.colour.gold"));
        let line = drawn.lines().nth(row as usize).unwrap_or_default();
        assert!(
            !line.contains(&say!("settings.layer.theme")),
            "set in a file, not the theme's: {line}"
        );
        // Empty: the line goes, and the theme's colour is back.
        keys(&mut seat, &mut ed, &[Key::Char('c'), Key::Enter]);
        assert!(!file(&dir).contains("gold"), "{}", file(&dir));
        assert_eq!(page(&seat).value_here(), Some(theirs));
        // A value that is not a colour stays in the cell, refused as the
        // loader refuses it in the file.
        keys(&mut seat, &mut ed, &[Key::Char('c')]);
        keys(&mut seat, &mut ed, &chars("nosuch"));
        keys(&mut seat, &mut ed, &[Key::Enter]);
        let said = yumete_config::faults::faults_in("[theme]\ngold = \"nosuch\"\n");
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(
            page(&seat).refusal,
            Some(Refusal::Loader(said[0].said.clone()))
        );
        assert!(
            page(&seat).cell.is_some() && !file(&dir).contains("gold"),
            "{}",
            file(&dir)
        );
        keys(
            &mut seat,
            &mut ed,
            &[Key::Esc, Key::Char('x'), Key::Char('c'), Key::Enter],
        );
        assert!(
            page(&seat).cell.is_none() && !file(&dir).contains("gold"),
            "{}",
            file(&dir)
        );
        // `h` goes back to the row they were opened from.
        keys(&mut seat, &mut ed, &[Key::Char('h')]);
        assert_eq!((page(&seat).colours, page(&seat).row), (None, entry));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **Under a borrowed theme the colours page says code keeps that
    /// theme's own colours**, since the code colours do not paint it there.
    #[test]
    fn a_borrowed_theme_says_its_code_keeps_its_own_colours() {
        let dir = scratch("colours-borrowed");
        let (mut ed, mut seat) = seated(&dir, "[theme]\nname = \"dracula\"\n", "theme.colours");
        keys(&mut seat, &mut ed, &[Key::Enter]);
        let drawn = shot(page(&seat), 110, 40);
        assert!(
            drawn.contains(&say!("settings.theme.colours.borrowed")),
            "{drawn}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **Every theme colour has a name of its own in every language**, none
    /// the same as another's, so no row of the page reads as its tag or as
    /// its twin.
    #[test]
    fn every_theme_colour_is_named_in_every_language() {
        let table = yumete_core::messages::table();
        let mut seen = std::collections::BTreeSet::new();
        for colour in THEME_COLOURS {
            let entry = table
                .get(colour.label)
                .unwrap_or_else(|| panic!("{} has no message", colour.key));
            for (language, name) in [("zht", entry.zht), ("zhs", entry.zhs), ("en", entry.en)] {
                assert!(!name.is_empty(), "{} has no {language} name", colour.key);
                assert!(
                    seen.insert((language, name)),
                    "{} shares its {language} name {name:?}",
                    colour.key
                );
            }
        }
        // The source of a colour no file sets.
        let theirs = table
            .get("settings.layer.theme")
            .expect("the theme's source has a message");
        assert!(
            ![theirs.zht, theirs.zhs, theirs.en].contains(&""),
            "{theirs:?}"
        );
    }

    /// `Esc` writes a value the config takes, and a value it refuses stays
    /// in the cell with the reason under the row. `c` on the row empties the
    /// cell and types; one cell is one `u`.
    #[test]
    fn a_number_is_edited_in_its_cell_and_checked() {
        let dir = scratch("number");
        let (mut ed, mut seat) = seated(&dir, "", "editor.pages_vertical");
        let cell = |seat: &Seat| page(seat).cell.clone();
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(
            ed.mode(),
            Mode::Normal,
            "the editor behind the panel stays where it was"
        );
        assert_eq!(
            cell(&seat).map(|c| (c.text, c.word)),
            Some(("1".to_string(), "NOR".to_string()))
        );
        let drawn = shot(page(&seat), 110, 34);
        assert!(drawn.contains("CEL.NOR"), "{drawn}");
        assert!(
            drawn.contains(
                &say!("settings.keys-cell")
                    .chars()
                    .take(6)
                    .collect::<String>()
            ),
            "{drawn}"
        );
        // The text's keys: helix's `c` changes the character under the caret.
        keys(&mut seat, &mut ed, &[Key::Char('c')]);
        assert_eq!(
            cell(&seat).map(|c| (c.text, c.word, c.bar)),
            Some((String::new(), "INS".to_string(), true))
        );
        assert!(shot(page(&seat), 110, 34).contains("CEL.INS"));
        keys(&mut seat, &mut ed, &chars("99"));
        // The first Esc leaves Insert, the second writes: refused, kept.
        keys(&mut seat, &mut ed, &[Key::Esc, Key::Esc]);
        assert_eq!(
            cell(&seat).map(|c| c.text),
            Some("99".to_string()),
            "kept in the cell"
        );
        assert!(!file(&dir).contains("pages_vertical"));
        let drawn = shot(page(&seat), 110, 34);
        let why = say!(
            "settings.refused.out-of-range",
            say!("settings.range", 1, 4)
        );
        let (_, at) = find_on(&drawn, &why);
        let (_, row) = find_on(&drawn, &say!("settings.editor.pages-vertical"));
        assert_eq!(at, row + 1, "under the row:\n{drawn}");
        // `x` takes the line, `c` changes it, Enter writes from Insert.
        keys(
            &mut seat,
            &mut ed,
            &[Key::Char('x'), Key::Char('c'), Key::Char('3'), Key::Enter],
        );
        assert!(cell(&seat).is_none());
        assert!(file(&dir).contains("pages_vertical = 3"), "{}", file(&dir));
        assert!(page(&seat).refusal.is_none());
        // Esc on a value left as it was writes nothing.
        keys(&mut seat, &mut ed, &[Key::Enter, Key::Esc]);
        assert!(cell(&seat).is_none());
        assert!(file(&dir).contains("pages_vertical = 3"));
        assert!(
            seat.panel.is_some(),
            "Esc in the cell does not close the panel"
        );
        // `c` on the row: an empty cell, typed into at once.
        keys(
            &mut seat,
            &mut ed,
            &[
                Key::Char('c'),
                Key::Char('2'),
                Key::Char('2'),
                Key::Backspace,
                Key::Esc,
                Key::Esc,
            ],
        );
        assert!(file(&dir).contains("pages_vertical = 2"), "{}", file(&dir));
        // Everything done in the cell is one `u`.
        keys(&mut seat, &mut ed, &[Key::Char('u')]);
        assert!(file(&dir).contains("pages_vertical = 3"), "{}", file(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A long value is typed whole in its cell**: past the cell's width it
    /// takes further lines, the band and the gold rules carried down, every
    /// character on the page and the caret after the last one; the rows
    /// under it move down rather than being drawn over.
    #[test]
    fn a_long_value_takes_more_lines_in_its_cell() {
        let dir = scratch("long-value");
        let (mut ed, mut seat) = seated(&dir, "", "editor.preview_font_family");
        keys(&mut seat, &mut ed, &[Key::Char('c')]);
        let long = "Alpha Sans, Beta Serif, Gamma Mono, Delta Display, Epsilon Text, Zeta Round";
        keys(&mut seat, &mut ed, &chars(long));
        let drawn = shot(page(&seat), 110, 34);
        let read: String = drawn
            .lines()
            .flat_map(|l| l.split('┆').nth(1))
            .collect::<Vec<_>>()
            .join("");
        let squeezed: String = read.chars().filter(|c| !c.is_whitespace()).collect();
        let want: String = long.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            squeezed.contains(&want),
            "the whole value is in its cell:\n{drawn}"
        );
        let (_, row) = find_on(&drawn, &say!("settings.editor.preview-font-family"));
        let (_, last) = find_on(&drawn, "Round");
        assert!(last > row, "it took more lines than one:\n{drawn}");
        // The row under it starts below the value's last line.
        let next = drawn
            .lines()
            .enumerate()
            .skip(row as usize + 1)
            .find(|(_, l)| {
                l.split('┆').nth(1).is_some_and(|v| !v.trim().is_empty())
                    && !l.contains("Round")
                    && l.split('┆').next().is_some_and(|n| !n.trim().is_empty())
            });
        assert!(
            next.is_some_and(|(y, _)| y as u16 > last),
            "the next row is under it:\n{drawn}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A combining mark rides on its letter in a wrapped value**: the lines
    /// are broken by grapheme, so each accent is drawn, none past the cell.
    #[test]
    fn a_long_value_with_combining_marks_keeps_every_mark() {
        let dir = scratch("long-combining");
        let (mut ed, mut seat) = seated(&dir, "", "editor.preview_font_family");
        keys(&mut seat, &mut ed, &[Key::Char('c')]);
        let long: String = "e\u{301}".repeat(40) + "X";
        keys(&mut seat, &mut ed, &chars(&long));
        let drawn = shot(page(&seat), 70, 24);
        assert_eq!(
            drawn.matches('\u{301}').count(),
            40,
            "every accent is drawn:\n{drawn}"
        );
        assert!(drawn.contains('X'), "the last letter is drawn:\n{drawn}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The current row's long value is read whole in its cell**, wrapped
    /// by display width with the row grown under it; off the cursor it is one
    /// line cut by `…`. A click on the row under the grown one lands on it.
    #[test]
    fn the_current_rows_long_value_is_drawn_whole() {
        let dir = scratch("long-current");
        let long = "甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳午未申酉戌亥天地玄黃宇宙洪荒日月盈昃辰宿列張寒來暑往秋收冬藏";
        let global = format!("[editor]\npreview_font_family = \"{long}\"\n");
        let (mut ed, mut seat) = seated(&dir, &global, "editor.preview_font_family");
        let drawn = shot(page(&seat), 110, 34);
        let (_, row) = find_on(&drawn, &say!("settings.editor.preview-font-family"));
        let (_, end) = find_on(&drawn, "冬藏");
        assert!(end > row, "it took more lines than one:\n{drawn}");
        let read: String = drawn
            .lines()
            .skip(row as usize)
            .take((end - row + 1) as usize)
            .filter_map(|l| l.split('┆').nth(1))
            .map(str::trim)
            .collect();
        assert_eq!(read, long, "the whole value, in order:\n{drawn}");
        // The row under it starts below the value's last line, and a click
        // there selects it.
        let below = page(&seat).rows()[page(&seat).row + 1];
        let (x, y) = find_on(&drawn, &said(below.label));
        assert!(y > end, "{drawn}");
        assert!(seat.mouse(&mut ed, Pointer::Click, x, y));
        assert_eq!(page(&seat).here().map(|s| s.path()), Some(below.path()));
        // Off the cursor: one line, cut.
        let drawn = shot(page(&seat), 110, 34);
        let (_, row) = find_on(&drawn, &say!("settings.editor.preview-font-family"));
        let line = drawn
            .lines()
            .nth(row as usize)
            .and_then(|l| l.split('┆').nth(1))
            .unwrap_or_default()
            .trim()
            .to_string();
        assert!(
            line.starts_with('甲') && line.ends_with('…'),
            "{line:?}:\n{drawn}"
        );
        assert!(!drawn.contains("冬藏"), "{drawn}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A lone Shift is the 中/英 switch wherever the panel is typed**: on the
    /// `/` search, on its `:` line and in a value's cell, as on every other
    /// prompt; mid-code on the search it commits the code there, which
    /// narrows the list. On the rows it is nothing.
    #[test]
    fn a_lone_shift_switches_the_language_on_the_search_line_and_in_a_cell() {
        use crate::{route_a_shift_tap, Borrow, FuncKey, ImeSession};
        use yumete_ime::Scheme;
        let dir = scratch("shift-tap");
        let (mut ed, mut seat) = seated(&dir, "", "editor.pages_vertical");
        let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧\n");
        let mut genda = crate::genda_page::Seat::default();
        let mut borrowed = Borrow::default();
        let mut tap = |ime: &mut ImeSession, seat: &mut Seat, ed: &mut Editor| {
            route_a_shift_tap(ime, ed, seat, &mut genda, &mut borrowed, FuncKey::ShiftL)
        };
        assert!(ime.is_chinese());
        assert!(!tap(&mut ime, &mut seat, &mut ed), "not on the rows");
        assert!(ime.is_chinese());

        keys(&mut seat, &mut ed, &[Key::Char('/')]);
        assert!(tap(&mut ime, &mut seat, &mut ed));
        assert!(!ime.is_chinese(), "the search takes it");
        assert!(tap(&mut ime, &mut seat, &mut ed));
        assert!(ime.is_chinese(), "and back");
        assert!(crate::ime_handle(
            &mut ime,
            &mut ed,
            crate::KeyCode::Char('b'),
            crate::KeyModifiers::NONE
        ));
        assert!(ime.is_composing());
        assert!(tap(&mut ime, &mut seat, &mut ed));
        assert_eq!(
            ed.value_typed(),
            Some("b"),
            "mid-code, the code is committed on the line"
        );
        assert_eq!(page(&seat).search, "b", "and the list narrows to it");
        keys(&mut seat, &mut ed, &[Key::Esc]);
        if !ime.is_chinese() {
            ime.toggle_language();
        }

        keys(&mut seat, &mut ed, &[Key::Char(':')]);
        assert!(tap(&mut ime, &mut seat, &mut ed));
        assert!(
            !ime.is_chinese(),
            "the `:` line takes it, as the editor's own does"
        );
        keys(&mut seat, &mut ed, &[Key::Esc]);
        ime.toggle_language();

        page_mut(&mut seat).go_to("editor.pages_vertical", |_| Vec::new());
        keys(&mut seat, &mut ed, &[Key::Enter, Key::Char('c')]);
        assert!(seat.in_cell());
        assert!(tap(&mut ime, &mut seat, &mut ed));
        assert!(!ime.is_chinese(), "a value's cell takes it");
        assert!(seat.in_cell(), "and is still open");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The cell's keys are the config's**: under the vim keys `fx` finds,
    /// `D` deletes to the end and `a` appends, and an `Esc` that cancels a
    /// pending `f` does not write.
    #[test]
    fn a_cell_takes_the_keys_the_config_lays() {
        let dir = scratch("cell-vim");
        let (mut ed, mut seat) = seated(&dir, "", "export.page");
        seat.config = Some(|_| Config::from_toml("[keys]\npreset = \"vim\"\n"));
        let cell = |seat: &Seat| page(seat).cell.as_ref().map(|c| c.text.clone());
        keys(&mut seat, &mut ed, &[Key::Char('c')]);
        keys(&mut seat, &mut ed, &chars("137x195"));
        keys(
            &mut seat,
            &mut ed,
            &[Key::Esc, Key::Char('0'), Key::Char('f'), Key::Esc],
        );
        assert_eq!(
            cell(&seat).as_deref(),
            Some("137x195"),
            "an Esc that cancels `f` stays in the cell"
        );
        keys(
            &mut seat,
            &mut ed,
            &[
                Key::Char('f'),
                Key::Char('x'),
                Key::Char('D'),
                Key::Char('a'),
            ],
        );
        keys(&mut seat, &mut ed, &chars("x200"));
        assert_eq!(cell(&seat).as_deref(), Some("137x200"));
        keys(&mut seat, &mut ed, &[Key::Esc, Key::Esc]);
        assert!(cell(&seat).is_none());
        assert!(file(&dir).contains("page = \"137x200\""), "{}", file(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`r` takes this file's line away**, and says so when there is none.
    #[test]
    fn r_resets_to_the_layer_below() {
        let dir = scratch("reset");
        let (mut ed, mut seat) = seated(
            &dir,
            "[editor]\nindent = 4\nmeasure = 30\n",
            "editor.indent",
        );
        keys(&mut seat, &mut ed, &[Key::Char('r')]);
        assert!(!file(&dir).contains("indent"), "{}", file(&dir));
        keys(&mut seat, &mut ed, &[Key::Char('r')]);
        assert_eq!(ed.status(), say!("settings.nothing-to-drop"));
        keys(&mut seat, &mut ed, &[Key::Char('j')]);
        assert_eq!(
            ed.status(),
            "",
            "a line about a row goes when the cursor moves"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`p` and ⌘V put the paste in place of the value**, in the editor for
    /// Enter to keep; `y` copies the value; nowhere to paste says so.
    #[test]
    fn p_and_a_paste_replace_the_value_and_y_copies_it() {
        let dir = scratch("paste");
        let (mut ed, mut seat) = seated(&dir, "", "export.page");
        // Nothing yanked: the hint names `"+p`, not the editor's `␣p` —
        // Space here would change the row.
        keys(&mut seat, &mut ed, &[Key::Char('p')]);
        assert_eq!(ed.status(), say!("settings.nothing-yanked", "\"+p"));
        assert!(ed.status().contains("\"+p"), "{}", ed.status());
        keys(&mut seat, &mut ed, &[Key::Char('y')]);
        assert_eq!(ed.register_contents(None), "a5");
        assert_eq!(ed.status(), say!("settings.yanked", "a5"));
        ed.yank_text("b6\n");
        let cell = |seat: &Seat| page(seat).cell.as_ref().map(|c| c.text.clone());
        keys(&mut seat, &mut ed, &[Key::Char('p')]);
        assert_eq!(cell(&seat).as_deref(), Some("b6"));
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert!(file(&dir).contains("page = \"b6\""), "{}", file(&dir));
        assert!(seat.pasted(&mut ed, "a4\n"));
        assert_eq!(cell(&seat).as_deref(), Some("a4"));
        // In the cell, a paste is the cell's, at its caret: `c` takes the
        // `a`, and the paste goes where it was.
        keys(&mut seat, &mut ed, &[Key::Char('c')]);
        keys(&mut seat, &mut ed, &[Key::Char('4')]);
        assert!(seat.pasted(&mut ed, "b"));
        assert_eq!(cell(&seat).as_deref(), Some("4b4"));
        keys(
            &mut seat,
            &mut ed,
            &[Key::Esc, Key::Char('x'), Key::Char('c')],
        );
        assert!(seat.pasted(&mut ed, "b5"));
        assert_eq!(cell(&seat).as_deref(), Some("b5"));
        keys(&mut seat, &mut ed, &[Key::Esc, Key::Esc]);
        assert!(cell(&seat).is_none());
        assert!(file(&dir).contains("page = \"b5\""), "{}", file(&dir));
        page_mut(&mut seat).go_to("editor.soft_wrap", |_| Vec::new());
        keys(&mut seat, &mut ed, &[Key::Char('p')]);
        assert_eq!(ed.status(), say!("settings.paste-nowhere"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The key row folds between its pairs**, never inside one.
    #[test]
    fn the_key_row_folds_between_its_pairs() {
        let english = "jk move, hl group, / search, Enter change, Space toggle, r reset, u undo, C-r redo, p paste, y copy, Tab global/project, e open file, q close";
        for (keys, wide) in [
            (english.to_string(), 98),
            (say!("settings.keys"), 78),
            (say!("settings.keys"), 40),
        ] {
            let rows = super::fold_pairs(&keys, wide);
            assert!(rows.len() > 1, "{rows:?}");
            for row in &rows {
                assert!(yumete_cjk::str_width(row) <= wide, "{row:?}");
                assert!(
                    row.ends_with(',') || row == rows.last().unwrap(),
                    "a row ends after a pair: {row:?}"
                );
            }
            assert_eq!(rows.join(" "), keys, "nothing lost");
        }
    }

    /// **A search lands on the setting it names**: `/theme` Enter Enter opens
    /// the theme, not the first match in list order.
    #[test]
    fn a_search_lands_on_the_setting_it_names() {
        let dir = scratch("search-best");
        let (mut ed, mut seat) = seated(&dir, "", "editor.layout");
        keys(&mut seat, &mut ed, &[Key::Char('/')]);
        keys(&mut seat, &mut ed, &chars("theme"));
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(
            page(&seat).here().map(|s| s.path()).as_deref(),
            Some("theme.name")
        );
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert!(!file(&dir).contains("preview_theme"), "{}", file(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A setting is found by a word that is in neither its name nor its
    /// description**: the words its entry is also found by.
    #[test]
    fn a_search_finds_a_setting_by_a_word_that_is_not_drawn() {
        let session = all_rows()
            .into_iter()
            .find(|s| s.path() == "editor.session")
            .unwrap();
        for tag in [session.label, session.hint] {
            assert!(
                every_name(tag).iter().all(|said| !said.contains("reopen")),
                "{tag} is not written with the word"
            );
        }
        let found = found("reopen").unwrap();
        assert_eq!(
            best_found("reopen", Some(&found), &[])
                .map(|i| all_rows()[i].path())
                .as_deref(),
            Some("editor.session")
        );
    }

    /// **The search reads the pages' rows too**: `windows` is no setting's
    /// name, but it is a flavour item's, so the flavour's row is found and
    /// the search lands on it; its page shows that item alone, under its
    /// level's heading. Back on the list the search holds, and the page
    /// with it; Esc lets the search go and the page is whole again.
    #[test]
    fn a_search_finds_a_row_on_a_page() {
        use yumete_cjk::FlavorItem;
        let dir = scratch("search-page");
        let (mut ed, mut seat) = seated(&dir, "", "editor.layout");
        let whole = page(&seat).every_flavor_row().len();
        keys(&mut seat, &mut ed, &[Key::Char('/')]);
        keys(&mut seat, &mut ed, &chars("windows"));
        keys(&mut seat, &mut ed, &[Key::Enter]);
        let rows: Vec<String> = page(&seat).rows().iter().map(|s| s.path()).collect();
        assert!(rows.contains(&"keys.flavor_items".to_string()), "{rows:?}");
        assert_eq!(
            page(&seat).here().map(|s| s.path()).as_deref(),
            Some("keys.flavor_items"),
            "{rows:?}"
        );
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(
            page(&seat).flavor_rows(),
            vec![(
                Some(FlavorSection::Full),
                FlavorRow::Item(FlavorItem::WindowsKeys)
            )]
        );
        assert_eq!(
            page(&seat).flavor_here(),
            Some(FlavorRow::Item(FlavorItem::WindowsKeys))
        );
        let drawn = shot(page(&seat), 110, 34);
        assert!(
            drawn.contains(&said("keys.flavor.item.windows-keys")),
            "{drawn}"
        );
        assert!(!drawn.contains(&said("keys.flavor.item.tables")), "{drawn}");
        keys(&mut seat, &mut ed, &[Key::Esc]);
        assert_eq!(page(&seat).page, None);
        assert_eq!(page(&seat).search, "windows", "the search holds");
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(page(&seat).page_len(), 1, "and the page with it");
        keys(&mut seat, &mut ed, &[Key::Esc, Key::Esc]);
        assert!(page(&seat).search.is_empty());
        assert_eq!(page(&seat).flavor_rows().len(), whole);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A page found by its own name shows every row**; a field of the
    /// annotation page finds that page's row, which narrows to it; and a
    /// search that only a page's row holds lands on that row.
    #[test]
    fn a_page_found_by_its_own_name_is_whole() {
        let p = Panel::open(None, None);
        let all = all_rows();
        let flavor = all
            .iter()
            .position(|s| s.path() == "keys.flavor_items")
            .unwrap();
        let (found, pages, _) = searched("keys.flavor_items", &p);
        assert!(found.unwrap().contains(&flavor));
        assert_eq!(pages.flavor, None);
        let annotation = all
            .iter()
            .position(|s| s.path() == "ime.annotation_modes")
            .unwrap();
        let field = yumete_config::ANNOTATION_FIELDS[0];
        let (found, pages, _) = searched(&format!("annotation_modes.multi.{field}"), &p);
        assert!(found.unwrap().contains(&annotation));
        let row = AnnotationRow {
            mode: "multi".to_string(),
            field,
        };
        assert!(pages.annotation.unwrap().contains(&row));
        let (found, pages, inner) = searched("windows", &p);
        let found = found.unwrap();
        assert_eq!(best_found("windows", Some(&found), &inner), Some(flavor));
        assert!(pages.flavor.is_some());
    }

    /// **`/` narrows the list as it is typed**, across groups; Enter keeps
    /// the search, Esc in the list clears it, and Esc again leaves the panel
    /// open: only `q` closes it.
    #[test]
    fn slash_searches_every_setting() {
        let dir = scratch("search");
        let (mut ed, mut seat) = seated(&dir, "", "editor.layout");
        keys(&mut seat, &mut ed, &[Key::Char('/')]);
        assert_eq!(ed.mode(), Mode::Value);
        keys(&mut seat, &mut ed, &chars("font"));
        let rows: Vec<String> = page(&seat).rows().iter().map(|s| s.path()).collect();
        assert!(rows.contains(&"export.font_family".to_string()), "{rows:?}");
        assert!(!rows.contains(&"editor.layout".to_string()), "{rows:?}");
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(page(&seat).search, "font");
        let drawn = shot(page(&seat), 110, 34);
        assert!(
            drawn.contains(&format!("{}font", say!("settings.prompt-search"))),
            "{drawn}"
        );
        assert!(
            drawn.contains(
                &say!("settings.keys-searched")
                    .chars()
                    .take(6)
                    .collect::<String>()
            ),
            "{drawn}"
        );
        keys(&mut seat, &mut ed, &[Key::Esc]);
        assert!(page(&seat).search.is_empty() && page(&seat).found.is_none());
        // By name in the reader's language, and by key.
        keys(&mut seat, &mut ed, &[Key::Char('/')]);
        keys(&mut seat, &mut ed, &chars("scrolloff"));
        assert_eq!(page(&seat).here().map(|s| s.key), Some("scrolloff"));
        keys(&mut seat, &mut ed, &[Key::Esc]);
        assert!(page(&seat).found.is_none(), "Esc on the line clears it");
        keys(&mut seat, &mut ed, &[Key::Esc, Key::Esc]);
        assert!(seat.panel.is_some(), "Esc never closes the panel");
        keys(&mut seat, &mut ed, &[Key::Char('q')]);
        assert!(seat.panel.is_none(), "q does");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`:` opens a line that swallows what follows**, so `:e notes.md` does
    /// not run `e` as the panel's key, open the config file and type the rest
    /// into it. Enter on a command says the panel
    /// takes none; `q` and its kin close it; nothing reaches a panel key or
    /// the document.
    #[test]
    fn a_colon_line_swallows_the_command_and_q_closes() {
        let dir = scratch("colon");
        let (mut ed, mut seat) = seated(&dir, "[editor]\nindent = 4\n", "editor.soft_wrap");
        let text = ed.current_buffer().rope().to_string();
        keys(&mut seat, &mut ed, &[Key::Char(':')]);
        assert_eq!(ed.mode(), Mode::Value);
        assert_eq!(ed.prompt_label().as_deref(), Some(":"));
        keys(&mut seat, &mut ed, &chars("e notes.md"));
        assert!(
            seat.panel.is_some() && ed.mode() == Mode::Value,
            "still the line's"
        );
        assert_eq!(ed.value_typed(), Some("e notes.md"));
        let drawn = shot(page(&seat), 110, 34);
        assert!(
            drawn.contains(
                &say!("settings.keys-command")
                    .chars()
                    .take(8)
                    .collect::<String>()
            ),
            "{drawn}"
        );
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert!(seat.panel.is_some(), "the panel stays");
        assert_eq!(ed.status(), say!("settings.not-a-command", "e notes.md"));
        assert_eq!(
            file(&dir),
            "[editor]\nindent = 4\n",
            "no key of the panel's ran"
        );
        assert_eq!(
            ed.current_buffer().rope().to_string(),
            text,
            "the document is not touched"
        );
        assert!(ed
            .current_buffer()
            .path()
            .is_none_or(|p| !p.ends_with("config.toml")));
        // A space or `j` typed after `:` is the line's too.
        keys(
            &mut seat,
            &mut ed,
            &[Key::Char(':'), Key::Char(' '), Key::Char('j'), Key::Esc],
        );
        assert!(
            file(&dir).contains("indent = 4") && !file(&dir).contains("soft_wrap"),
            "{}",
            file(&dir)
        );
        assert_eq!(
            page(&seat).here().map(|s| s.key),
            Some("soft_wrap"),
            "the cursor did not move"
        );
        assert!(
            seat.panel.is_some(),
            "Esc on the line leaves the panel open"
        );
        for closing in ["q", "q!", "wq", "x", "wq!"] {
            page_mut(&mut seat).typing = None;
            keys(&mut seat, &mut ed, &[Key::Char(':')]);
            keys(&mut seat, &mut ed, &chars(closing));
            keys(&mut seat, &mut ed, &[Key::Enter]);
            assert!(seat.panel.is_none(), ":{closing} closes the panel");
            assert_eq!(ed.mode(), Mode::Normal);
            seat.panel = seated(&dir, "", "editor.soft_wrap").1.panel;
            ed.set_settings_open(true);
        }
        // In a choice's list too.
        page_mut(&mut seat).go_to("editor.margin", |_| Vec::new());
        keys(
            &mut seat,
            &mut ed,
            &[Key::Enter, Key::Char(':'), Key::Char('j'), Key::Esc],
        );
        assert_eq!(
            page(&seat).popup_word(),
            Some("dense"),
            "j went to the line, not the list"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`:settings <name>` on the panel's `:` line goes to that setting**
    /// (not 「not a command」), and so does `:set <name>`;
    /// a name there is not is said so. The line takes keys as they are, as
    /// the editor's own `:` does: the IME does not compose there.
    #[test]
    fn settings_on_the_colon_line_goes_to_the_setting() {
        let dir = scratch("colon-settings");
        let (mut ed, mut seat) = seated(&dir, "", "editor.soft_wrap");
        keys(&mut seat, &mut ed, &[Key::Char(':')]);
        assert!(ed.value_line_is_plain(), "a command, not a value: no IME");
        keys(&mut seat, &mut ed, &chars("settings editor.scrolloff"));
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(
            page(&seat).here().map(|s| s.path()).as_deref(),
            Some("editor.scrolloff")
        );
        assert_ne!(
            ed.status(),
            say!("settings.not-a-command", "settings editor.scrolloff")
        );
        keys(&mut seat, &mut ed, &[Key::Char(':')]);
        keys(&mut seat, &mut ed, &chars("set editor.indent"));
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(
            page(&seat).here().map(|s| s.path()).as_deref(),
            Some("editor.indent")
        );
        keys(&mut seat, &mut ed, &[Key::Char(':')]);
        keys(&mut seat, &mut ed, &chars("settings no.such"));
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(ed.status(), say!("settings.no-such-setting", "no.such"));
        assert_eq!(
            page(&seat).here().map(|s| s.path()).as_deref(),
            Some("editor.indent"),
            "stays"
        );
        assert!(seat.panel.is_some());
        // A value is typed in its cell, in Insert, where the IME composes.
        keys(&mut seat, &mut ed, &[Key::Enter, Key::Char('i')]);
        assert!(page(&seat).cell.as_ref().is_some_and(|c| c.bar));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A click away from a theme's list puts the theme back**,
    /// as Esc does, on a row or on a group; **`q` in the list closes the
    /// panel**, the theme put back too.
    #[test]
    fn leaving_a_themes_list_puts_the_theme_back() {
        let dir = scratch("untry");
        let (mut ed, mut seat) = seated(&dir, "", "theme.name");
        keys(&mut seat, &mut ed, &[Key::Enter, Key::Char('j')]);
        assert!(matches!(seat.take_preview(), Some(Preview::Show(_))));
        let drawn = shot(page(&seat), 110, 40);
        let above = page(&seat).rows()[page(&seat).row - 1].label;
        let (x, y) = find_on(&drawn, &said(above));
        assert!(seat.mouse(&mut ed, Pointer::Click, x, y));
        assert!(page(&seat).popup.is_none());
        assert_eq!(seat.take_preview(), Some(Preview::Undo), "a click on a row");
        page_mut(&mut seat).go_to("theme.name", |_| Vec::new());
        keys(&mut seat, &mut ed, &[Key::Enter, Key::Char('j')]);
        let _ = seat.take_preview();
        let drawn = shot(page(&seat), 110, 40);
        let (x, y) = find_on(&drawn, &format!("  {}", said(GROUPS[1].label)));
        assert!(seat.mouse(&mut ed, Pointer::Click, x + 2, y));
        assert_eq!(
            seat.take_preview(),
            Some(Preview::Undo),
            "a click on a group"
        );
        page_mut(&mut seat).go_to("theme.name", |_| Vec::new());
        keys(&mut seat, &mut ed, &[Key::Enter, Key::Char('j')]);
        let _ = seat.take_preview();
        keys(&mut seat, &mut ed, &[Key::Char('q')]);
        assert!(seat.panel.is_none(), "q closes the panel from the list");
        assert_eq!(seat.take_preview(), Some(Preview::Undo));
        assert!(!file(&dir).contains("[theme]"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A file changed outside is read again and said once**:
    /// the panel shows its new value, a change and its `u` start from it,
    /// and a file deleted outside gets only the new line.
    #[test]
    fn a_file_changed_outside_is_read_again_and_said_once() {
        let dir = scratch("outside");
        let (mut ed, mut seat) = seated(
            &dir,
            "[editor]\nscrolloff = 3 # a\nindent = 2\n",
            "editor.scrolloff",
        );
        // A second apart, so the stamp tells it on any file system.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(
            dir.join("config.toml"),
            "[editor]\nscrolloff = 9 # a\nindent = 2\ntint_past = 80\n",
        )
        .unwrap();
        seat.watch(&mut ed);
        assert_eq!(
            ed.status(),
            say!(
                "settings.changed-outside",
                shorten(&dir.join("config.toml"))
            )
        );
        assert_eq!(page(&seat).shown(page(&seat).here().unwrap()).value, "9");
        seat.watch(&mut ed);
        ed.set_status(String::new());
        seat.watch(&mut ed);
        assert_eq!(ed.status(), "", "once");
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(
            page(&seat).cell.as_ref().map(|c| c.text.as_str()),
            Some("9"),
            "the cell starts from the file as it is"
        );
        keys(
            &mut seat,
            &mut ed,
            &[Key::Char('c'), Key::Char('5'), Key::Enter],
        );
        assert_eq!(
            file(&dir),
            "[editor]\nscrolloff = 5 # a\nindent = 2\ntint_past = 80\n"
        );
        keys(&mut seat, &mut ed, &[Key::Char('u')]);
        assert_eq!(
            file(&dir),
            "[editor]\nscrolloff = 9 # a\nindent = 2\ntint_past = 80\n",
            "back to 9, not 3"
        );
        // Deleted outside: read as empty, said, and only the new line written.
        std::fs::remove_file(dir.join("config.toml")).unwrap();
        keys(&mut seat, &mut ed, &[Key::Char('j')]);
        assert_eq!(
            ed.status(),
            say!(
                "settings.changed-outside",
                shorten(&dir.join("config.toml"))
            )
        );
        assert!(!page(&seat).global.there);
        page_mut(&mut seat).go_to("editor.soft_wrap", |_| Vec::new());
        keys(&mut seat, &mut ed, &[Key::Char(' ')]);
        assert!(
            file(&dir).contains("soft_wrap = false") && !file(&dir).contains("scrolloff"),
            "{}",
            file(&dir)
        );
        // Found by the key that opens the cell: the write says it.
        std::fs::remove_file(dir.join("config.toml")).unwrap();
        page_mut(&mut seat).go_to("editor.tint_past", |_| Vec::new());
        keys(
            &mut seat,
            &mut ed,
            &[Key::Char('c'), Key::Char('8'), Key::Char('0'), Key::Enter],
        );
        assert_eq!(
            ed.status(),
            say!("settings.saved-moved", shorten(&dir.join("config.toml")))
        );
        assert_eq!(file(&dir).trim(), "[editor]\ntint_past = 80");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`:settings` takes the rest of the line as the name**:
    /// spaces in it, quotes or not, in any language the panel speaks — the
    /// simplified name finds the row drawn in Traditional.
    #[test]
    fn settings_takes_a_name_with_spaces_in_any_script() {
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        for name in [
            "first-line indent",
            "\"first-line indent\"",
            "First-Line Indent",
            "首行缩进",
            "首行縮進",
            "'首行缩进'",
        ] {
            ed.execute(":settings editor.scrolloff").unwrap();
            seat.settle(&mut ed);
            ed.execute(&format!(":settings {name}")).unwrap();
            seat.settle(&mut ed);
            assert_eq!(
                page(&seat).here().map(|s| s.label),
                Some("settings.editor.indent"),
                "{name}"
            );
        }
        ed.execute(":settings no such thing").unwrap();
        seat.settle(&mut ed);
        assert_eq!(
            ed.status(),
            say!("settings.no-such-setting", "no such thing")
        );
        assert!(seat.panel.is_some(), "already open, it stays");
    }

    /// **The keys at the foot are keys that do something**: no
    /// `y` or `r` on a page's row, no Enter, Space or `r` when a search found
    /// nothing.
    #[test]
    fn the_foot_lists_only_keys_that_work_here() {
        let mut p = Panel::open(None, None);
        let foot = |p: &Panel| {
            shot(p, 200, 34)
                .lines()
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .join("\n")
        };
        p.go_to("keys.flavor_items", |_| Vec::new());
        let drawn = foot(&p);
        assert!(
            drawn.contains(&say!("settings.keys-page-row", "C-r")),
            "{drawn}"
        );
        for gone in ["r ", "y ", "p "] {
            assert!(
                !say!("settings.keys-page-row", "C-r").contains(&format!(", {gone}")),
                "{gone}"
            );
        }
        p.go_to("ime.annotation_modes", |_| Vec::new());
        assert!(foot(&p).contains(&say!("settings.keys-page-row", "C-r")));
        p.search = "zzzq".into();
        p.narrow(Some(Vec::new()));
        let drawn = foot(&p);
        assert!(
            drawn.contains(&say!("settings.keys-no-match", "C-r")),
            "{drawn}"
        );
        for gone in ["Enter", "␣", "Space", ", r "] {
            assert!(
                !say!("settings.keys-no-match", "C-r").contains(gone),
                "{gone}"
            );
        }
    }

    /// **A guide and a paragraph mark are one character**: `""` and `"ab"`
    /// are refused with the loader's own words, not written.
    #[test]
    fn a_single_character_setting_refuses_two_or_none() {
        let dir = scratch("one-char");
        let (mut ed, mut seat) = seated(&dir, "", "editor.indent_symbol");
        keys(&mut seat, &mut ed, &[Key::Char('c')]);
        keys(&mut seat, &mut ed, &chars("ab"));
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert!(page(&seat).cell.is_some(), "two kept in the cell");
        assert!(
            matches!(&page(&seat).refusal, Some(Refusal::Loader(said)) if said.contains("indent_symbol"))
        );
        // Taken back to the value it opened with, Esc writes nothing.
        keys(&mut seat, &mut ed, &[Key::Esc, Key::Char('u'), Key::Esc]);
        assert!(page(&seat).cell.is_none());
        assert!(!file(&dir).contains("indent_symbol"), "{}", file(&dir));
        keys(
            &mut seat,
            &mut ed,
            &[Key::Char('c'), Key::Char('¶'), Key::Enter],
        );
        assert!(
            file(&dir).contains("indent_symbol = \"¶\""),
            "{}",
            file(&dir)
        );
        // None at all is refused too.
        keys(&mut seat, &mut ed, &[Key::Char('c'), Key::Enter]);
        assert!(
            matches!(&page(&seat).refusal, Some(Refusal::Loader(said)) if said.contains("indent_symbol"))
        );
        keys(&mut seat, &mut ed, &[Key::Esc, Key::Char('u'), Key::Esc]);
        assert!(page(&seat).cell.is_none() && file(&dir).contains("indent_symbol = \"¶\""));
        page_mut(&mut seat).go_to("editor.indent_guides_character", |_| Vec::new());
        keys(
            &mut seat,
            &mut ed,
            &[Key::Char('c'), Key::Char('字'), Key::Enter],
        );
        assert!(page(&seat).cell.is_some(), "a guide is one cell wide");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The list scrolls as the text does**: walking down, the cursor stops
    /// `scrolloff` rows short of the bottom rather than riding the edge.
    #[test]
    fn the_list_keeps_scrolloff_rows_under_the_cursor() {
        let dir = scratch("scrolloff");
        let (mut ed, mut seat) = seated(&dir, "", "editor.layout");
        let off = Config::default().editor.scrolloff;
        for _ in 0..30 {
            keys(&mut seat, &mut ed, &[Key::Char('j')]);
            let _ = shot(page(&seat), 100, 34);
        }
        let drawn = shot(page(&seat), 100, 34);
        let here = said(page(&seat).here().unwrap().label);
        let lines: Vec<&str> = drawn.lines().collect();
        let at = lines
            .iter()
            .position(|l| l.contains(&format!(" {here} ")))
            .expect("the cursor's row is drawn");
        let more = lines
            .iter()
            .position(|l| l.contains('↓'))
            .unwrap_or(lines.len());
        assert!(
            more - at > off,
            "{off} rows under the cursor, not {}:\n{drawn}",
            more - at - 1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A narrow window gives up the groups' column first**, and a short
    /// one gives the keys one row, `?` showing them all.
    #[test]
    fn a_narrow_window_drops_the_groups_and_a_short_one_folds_the_keys() {
        let dir = scratch("narrow");
        let (mut ed, mut seat) = seated(&dir, "", "editor.layout");
        let wide = shot(page(&seat), 100, 34);
        let narrow = shot(page(&seat), 70, 34);
        assert!(
            wide.lines().nth(3).is_some_and(|l| l.contains('│')),
            "{wide}"
        );
        assert!(
            !narrow.lines().nth(3).is_some_and(|l| l.contains('│')),
            "{narrow}"
        );
        let more = say!("settings.keys-more");
        assert!(shot(page(&seat), 70, 20).contains(&more));
        assert!(
            !shot(page(&seat), 70, 34).contains(&more),
            "a tall window has room for every key"
        );
        keys(&mut seat, &mut ed, &[Key::Char('?')]);
        assert!(
            !shot(page(&seat), 70, 20).contains(&more),
            "? shows them all"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`Tab` switches the file written into**, and the mark of a row set
    /// in that file follows it; the source says the other file too.
    #[test]
    fn tab_switches_files_and_rows_say_where_their_value_comes_from() {
        let dir = scratch("tab");
        std::fs::write(dir.join("local.toml"), "[editor]\nindent = 2\n").unwrap();
        let (mut ed, mut seat) = seated(&dir, "[editor]\nindent = 4\n", "editor.indent");
        let drawn = shot(page(&seat), 110, 34);
        let line = drawn
            .lines()
            .find(|l| l.contains(&say!("settings.editor.indent")))
            .unwrap()
            .to_string();
        assert!(line.contains('*'), "set in the global file: {line}");
        let both = say!(
            "settings.from-both",
            say!("settings.layer.local"),
            say!("settings.layer.global")
        );
        assert!(line.contains(&both), "{line}");
        keys(&mut seat, &mut ed, &[Key::Tab]);
        assert_eq!(page(&seat).into, Which::Local);
        keys(&mut seat, &mut ed, &[Key::Char('r')]);
        assert_eq!(
            std::fs::read_to_string(dir.join("local.toml"))
                .unwrap()
                .trim(),
            ""
        );
        let drawn = shot(page(&seat), 110, 34);
        let line = drawn
            .lines()
            .find(|l| l.contains(&say!("settings.editor.indent")))
            .unwrap()
            .to_string();
        assert!(
            !line.contains('*') && line.contains(&say!("settings.layer.global")),
            "{line}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`e` opens the file at the row's line**.
    #[test]
    fn e_opens_the_file_at_the_rows_line() {
        let dir = scratch("e");
        let (mut ed, mut seat) = seated(
            &dir,
            "[editor]\nindent = 4\nscrolloff = 8\n",
            "editor.scrolloff",
        );
        keys(&mut seat, &mut ed, &[Key::Char('e')]);
        assert!(seat.panel.is_none(), "the panel makes way");
        assert!(ed.current_buffer().path().unwrap().ends_with("config.toml"));
        assert_eq!(ed.cursor_line(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The mouse is the panel's**: a click picks a row, a
    /// group or a value in a list, the wheel walks, the document is not
    /// touched.
    #[test]
    fn the_mouse_picks_rows_and_never_reaches_the_document() {
        let dir = scratch("mouse");
        let (mut ed, mut seat) = seated(&dir, "", "editor.layout");
        let caret = ed.cursor();
        let drawn = shot(page(&seat), 110, 34);
        let (x, y) = find_on(&drawn, "每縱字數");
        assert!(seat.mouse(&mut ed, Pointer::Click, x, y));
        assert_eq!(page(&seat).here().map(|s| s.key), Some("zong_length"));
        let marks = said(GROUPS[1].label);
        let (x, y) = find_on(&drawn, &format!("  {marks}"));
        assert!(seat.mouse(&mut ed, Pointer::Click, x + 2, y));
        assert_eq!(page(&seat).group(), 1);
        let row = page(&seat).row;
        assert!(seat.mouse(
            &mut ed,
            Pointer::Wheel {
                back: false,
                notches: 3
            },
            0,
            0
        ));
        assert_eq!(page(&seat).row, row + 3);
        // A value in a list.
        page_mut(&mut seat).go_to("editor.margin", |_| Vec::new());
        keys(&mut seat, &mut ed, &[Key::Enter]);
        let drawn = shot(page(&seat), 110, 40);
        let (x, y) = find_on(&drawn, " always");
        assert!(seat.mouse(&mut ed, Pointer::Click, x + 1, y));
        assert!(file(&dir).contains("margin = \"always\""), "{}", file(&dir));
        assert!(
            seat.mouse(&mut ed, Pointer::Click, 109, 0),
            "taken, though nothing is there"
        );
        assert_eq!(ed.cursor(), caret, "the document's caret did not move");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The description line is always there**: what the row does, what it
    /// takes and its factory value, what 0 means.
    #[test]
    fn the_description_says_what_a_row_takes() {
        let mut p = Panel::open(None, None);
        p.go_to("editor.zong_length", |_| Vec::new());
        let drawn = shot(&p, 120, 40);
        let range = say!("settings.range-or-zero", 8, 64);
        assert!(drawn.contains(&range), "{drawn}");
        p.go_to("editor.margin", |_| Vec::new());
        let drawn = shot(&p, 120, 40);
        assert!(
            drawn.contains(&name_of(said("settings.margin.loose"))),
            "{drawn}"
        );
        p.go_to("editor.soft_wrap", |_| Vec::new());
        let lines = note_lines(&p);
        assert_eq!(lines[1], say!("settings.about.tick", "[x]"));
    }

    /// **`:settings <name>` opens the panel on that setting**; a name there
    /// is not says so.
    #[test]
    fn settings_with_a_name_opens_on_it() {
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":settings editor.scrolloff").unwrap();
        seat.settle(&mut ed);
        assert_eq!(page(&seat).here().map(|s| s.key), Some("scrolloff"));
        ed.execute(":settings nosuch").unwrap();
        seat.settle(&mut ed);
        assert_eq!(ed.status(), say!("settings.no-such-setting", "nosuch"));
        assert_eq!(
            page(&seat).here().map(|s| s.key),
            Some("scrolloff"),
            "where it was"
        );
    }

    /// **vim's `:set nu` from the text opens no panel**: a name the panel
    /// lacks is refused on the status line, saying what `:set` takes.
    #[test]
    fn a_name_the_panel_lacks_opens_nothing_from_the_text() {
        for words in ["nu", "nowrap", "ic", "invnu", "no such thing"] {
            let mut ed = Editor::new();
            let mut seat = Seat::default();
            ed.execute(&format!(":set {words}")).unwrap();
            seat.settle(&mut ed);
            assert!(seat.panel.is_none(), "{words}");
            // `key value` names its key.
            let key = words.split_whitespace().next().unwrap();
            assert_eq!(ed.status(), say!("settings.no-such-setting-from-text", key));
        }
    }

    /// **`:set key value` sets it for this run and opens nothing**
    /// (helix's `:set-option`): yumete's key or helix's kebab-case one,
    /// helix's values read as the config import reads them, a value out of
    /// range refused by the panel's own rules, and nothing written to a file.
    #[test]
    fn set_with_a_value_sets_it_for_the_run() {
        let set = |line: &str| {
            let mut ed = Editor::new();
            let mut seat = Seat::default();
            ed.execute(line).unwrap();
            seat.settle(&mut ed);
            assert!(seat.panel.is_none(), "{line}: no panel");
            let reload = ed.take_config_reload();
            (seat.session_toml(), ed.status().to_string(), reload)
        };
        let (toml, said, reload) = set(":set-option scrolloff 3");
        assert_eq!(toml, "[editor]\nscrolloff = 3\n");
        assert!(reload, "the config is read again with it");
        assert_eq!(said, say!("settings.set-for-the-session", "scrolloff = 3"));
        assert_eq!(set(":set scrolloff 3").0, "[editor]\nscrolloff = 3\n");
        assert_eq!(
            set(":set editor.scrolloff 3").0,
            "[editor]\nscrolloff = 3\n"
        );
        assert_eq!(
            set(":set auto-pairs false").0,
            "[editor]\nauto_pairs = \"off\"\n"
        );
        assert_eq!(
            set(":set auto_pairs minimal").0,
            "[editor]\nauto_pairs = \"minimal\"\n"
        );
        assert_eq!(
            set(":set end-of-line-diagnostics warning").0,
            "[editor]\nend_of_line_diagnostics = \"basic\"\n"
        );
        assert_eq!(
            set(":set end-of-line-diagnostics hint").0,
            "[editor]\nend_of_line_diagnostics = \"full\"\n"
        );
        assert_eq!(
            set(":set soft-wrap.enable true").0,
            "[editor]\nsoft_wrap = true\n"
        );
        let (toml, said, reload) = set(":set scrolloff 99");
        assert_eq!((toml.as_str(), reload), ("", false), "refused: {said}");
        assert_eq!(
            said,
            say!(
                "settings.refused.out-of-range",
                say!("settings.range", 0, 20)
            )
        );
        let (toml, said, _) = set(":set nosuch 3");
        assert_eq!(toml, "");
        assert_eq!(said, say!("settings.no-such-setting-from-text", "nosuch"));
        // vim's `name=value` spelling of any of yumete's own settings; vim's
        // own five as before; any other name refused as vim's `:set` does.
        assert_eq!(
            set(":set mouse_hover_delay=300").0,
            "[editor]\nmouse_hover_delay = 300\n"
        );
        assert_eq!(set(":set scrolloff=3").0, "[editor]\nscrolloff = 3\n");
        let (toml, said, _) = set(":set foo=1");
        assert_eq!(toml, "");
        assert_eq!(said, say!("cmd.set-takes", "foo=1"));
        let (toml, said, _) = set(":set ts=4");
        assert_eq!(toml, "", "vim's tabstop is the buffer's, not a setting");
        assert_eq!(said, say!("cmd.set-took", "ts=4"));
        // A name alone still opens the panel on its row.
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set end-of-line-diagnostics").unwrap();
        seat.settle(&mut ed);
        assert_eq!(
            page(&seat).here().map(|s| s.key),
            Some("end_of_line_diagnostics")
        );
    }

    /// **`:set rulers` takes the columns as typed or as helix writes them**,
    /// each 1 to 400, and `:set tint_past` one column.
    #[test]
    fn set_takes_rulers_as_numbers_or_a_list() {
        let set = |line: &str| {
            let mut ed = Editor::new();
            let mut seat = Seat::default();
            ed.execute(line).unwrap();
            seat.settle(&mut ed);
            assert!(seat.panel.is_none(), "{line}: no panel");
            (seat.session_toml(), ed.status().to_string())
        };
        assert_eq!(
            set(":set rulers 100 80").0,
            "[editor]\nrulers = [80, 100]\n"
        );
        assert_eq!(
            set(":set rulers [72, 120]").0,
            "[editor]\nrulers = [72, 120]\n"
        );
        let (toml, said) = set(":set rulers 80 401");
        assert_eq!(toml, "", "refused: {said}");
        assert_eq!(set(":set tint_past 72").0, "[editor]\ntint_past = 72\n");
    }

    /// **`[editor] picker_browse` is an on/off setting a bare `:set` flips.**
    #[test]
    fn set_reaches_the_picker_browse() {
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set picker_browse off").unwrap();
        seat.settle(&mut ed);
        assert_eq!(seat.session_toml(), "[editor]\npicker_browse = false\n");
        ed.execute(":set picker_browse").unwrap();
        seat.settle(&mut ed);
        assert!(seat.panel.is_none());
        assert_eq!(
            seat.session_toml(),
            "[editor]\npicker_browse = true\n",
            "a bare :set flips it"
        );
    }

    /// **`[editor] selection_highlight` is an on/off setting a bare `:set`
    /// flips**, and its case rule takes its three words and no other.
    #[test]
    fn set_reaches_the_selection_highlight() {
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        // Off first, so the bare flip below is the same on any machine's config.
        ed.execute(":set selection_highlight off").unwrap();
        seat.settle(&mut ed);
        assert_eq!(
            seat.session_toml(),
            "[editor]\nselection_highlight = false\n",
            "off is false"
        );
        ed.execute(":set selection_highlight on").unwrap();
        seat.settle(&mut ed);
        assert_eq!(
            seat.session_toml(),
            "[editor]\nselection_highlight = true\n",
            "on is true"
        );
        ed.execute(":set selection_highlight false").unwrap();
        seat.settle(&mut ed);
        ed.execute(":set selection_highlight").unwrap();
        seat.settle(&mut ed);
        assert!(seat.panel.is_none());
        assert_eq!(
            seat.session_toml(),
            "[editor]\nselection_highlight = true\n"
        );
        ed.execute(":set selection_highlight_case by_place")
            .unwrap();
        seat.settle(&mut ed);
        assert!(
            seat.session_toml()
                .contains("selection_highlight_case = \"by_place\"\n"),
            "{}",
            seat.session_toml()
        );
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set selection_highlight_case smart").unwrap();
        seat.settle(&mut ed);
        assert_eq!(seat.session_toml(), "", "refused: {}", ed.status());
    }

    /// **`[editor] whitespace` takes the core's five words and no other**,
    /// and its glyphs one character one cell wide.
    #[test]
    fn set_reaches_the_whitespace_marks() {
        assert_eq!(
            yumete_config::WHITESPACE_WORDS,
            yumete_core::whitespace::Show::NAMES
        );
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set whitespace boundary").unwrap();
        seat.settle(&mut ed);
        assert_eq!(seat.session_toml(), "[editor]\nwhitespace = \"boundary\"\n");
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set whitespace none").unwrap();
        seat.settle(&mut ed);
        assert_eq!(seat.session_toml(), "", "refused: {}", ed.status());
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set whitespace_tab_character ab").unwrap();
        seat.settle(&mut ed);
        assert_eq!(seat.session_toml(), "", "refused: {}", ed.status());
        ed.execute(":set whitespace_tab_character >").unwrap();
        seat.settle(&mut ed);
        assert_eq!(
            seat.session_toml(),
            "[editor]\nwhitespace_tab_character = \">\"\n"
        );
    }

    /// **A bare `:set` on an on/off setting flips it** for the run, from
    /// what the run reads now, and opens nothing; any other setting's name
    /// alone opens the panel on its row, as before.
    #[test]
    fn a_bare_set_on_an_on_off_setting_flips_it() {
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        let factory = Config::default().editor.mouse;
        for (flips, name) in [(1, "mouse"), (2, "editor.mouse")] {
            ed.execute(&format!(":set {name}")).unwrap();
            seat.settle(&mut ed);
            assert!(seat.panel.is_none(), "{name}: no panel");
            assert!(ed.take_config_reload(), "the config is read again with it");
            let value = if flips % 2 == 1 { !factory } else { factory };
            assert_eq!(seat.session_toml(), format!("[editor]\nmouse = {value}\n"));
            assert_eq!(
                ed.status(),
                say!("settings.set-for-the-session", format!("mouse = {value}"))
            );
        }
        // vim's spellings: `!` flips, `no` turns off, `?` says the value.
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        for (line, value) in [
            ("mouse!", !factory),
            ("nomouse", false),
            ("mouse!", true),
            ("noeditor.mouse", false),
        ] {
            ed.execute(&format!(":set {line}")).unwrap();
            seat.settle(&mut ed);
            assert!(seat.panel.is_none(), "{line}: no panel");
            assert_eq!(
                seat.session_toml(),
                format!("[editor]\nmouse = {value}\n"),
                "{line}"
            );
        }
        ed.execute(":set mouse?").unwrap();
        seat.settle(&mut ed);
        assert_eq!(ed.status(), "mouse = false");
        assert!(seat.panel.is_none());
        ed.execute(":set scrolloff?").unwrap();
        seat.settle(&mut ed);
        assert_eq!(
            ed.status(),
            format!("scrolloff = {}", Config::default().editor.scrolloff)
        );
        ed.execute(":set scrolloff!").unwrap();
        seat.settle(&mut ed);
        assert_eq!(ed.status(), say!("settings.not-on-off", "scrolloff"));
        assert!(seat.panel.is_none());
        // A count's name alone opens its row and sets nothing.
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set scrolloff").unwrap();
        seat.settle(&mut ed);
        assert_eq!(page(&seat).here().map(|s| s.key), Some("scrolloff"));
        assert_eq!(seat.session_toml(), "");
        assert!(!ed.take_config_reload());
    }

    /// The values `:set` gave come back over the files at every reload, a
    /// later one for the same key winning.
    #[test]
    fn what_set_gave_is_read_over_the_files() {
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        for line in [
            ":set scrolloff 3",
            ":set auto-pairs false",
            ":set scrolloff 4",
        ] {
            ed.execute(line).unwrap();
            seat.settle(&mut ed);
        }
        let dir = std::env::temp_dir().join(format!("yumete-set-session-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (config, said) = Config::load_reporting_from_with(&dir, &seat.session_toml());
        assert_eq!(config.editor.scrolloff, 4, "{said:?}");
        assert_eq!(config.editor.auto_pairs, "off");
    }

    /// **A file that cannot be read is said at the top**, its layer is
    /// unknown rather than unset, and a change to it writes nothing and says
    /// why.
    #[test]
    fn an_unreadable_file_is_said_and_not_written() {
        let dir = scratch("broken");
        let (mut ed, mut seat) = seated(
            &dir,
            "[editor]\nscrolloff = 8\nlayout = \n",
            "editor.soft_wrap",
        );
        let drawn = shot(page(&seat), 140, 34);
        assert!(drawn.contains("第 3 行"), "{drawn}");
        assert!(drawn.contains(&say!("settings.layer.unknown")), "{drawn}");
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert!(
            ed.status().contains("config.toml") && ed.status().contains("第 3 行"),
            "{}",
            ed.status()
        );
        assert_eq!(file(&dir), "[editor]\nscrolloff = 8\nlayout = \n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A list cut off says how many rows are out of sight**.
    #[test]
    fn a_list_cut_off_says_how_many_more() {
        let mut p = Panel::open(None, None);
        let drawn = shot(&p, 80, 24);
        assert!(drawn.contains('↓') && !drawn.contains('↑'), "{drawn}");
        p.last();
        let drawn = shot(&p, 80, 24);
        assert!(drawn.contains('↑') && !drawn.contains('↓'), "{drawn}");
    }

    /// **The value column stays put while a value changes**.
    #[test]
    fn the_value_column_does_not_move_with_a_value() {
        let dir = scratch("column");
        let (mut ed, mut seat) = seated(&dir, "", "export.font_family");
        let column = |p: &Panel| {
            let drawn = shot(p, 120, 34);
            let line = drawn
                .lines()
                .find(|l| l.contains(&say!("settings.export.page")))
                .unwrap()
                .to_string();
            line.find("a5").map(|at| yumete_cjk::str_width(&line[..at]))
        };
        let before = column(page(&seat));
        keys(&mut seat, &mut ed, &[Key::Enter, Key::Ctrl('u')]);
        keys(&mut seat, &mut ed, &chars("serif"));
        assert_eq!(column(page(&seat)), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A page opens from its row and Esc comes back**, its keys at the foot.
    #[test]
    fn a_page_opens_from_its_row_and_esc_comes_back() {
        let dir = scratch("page");
        let (mut ed, mut seat) = seated(&dir, "", "keys.flavor_items");
        keys(&mut seat, &mut ed, &[Key::Enter]);
        assert_eq!(page(&seat).page, Some(0));
        let drawn = shot(page(&seat), 110, 34);
        assert!(drawn.contains(&said("keys.flavor.item.tables")), "{drawn}");
        assert!(
            drawn.contains(
                &say!("settings.keys-flavor-page")
                    .chars()
                    .take(6)
                    .collect::<String>()
            ),
            "{drawn}"
        );
        keys(&mut seat, &mut ed, &[Key::Esc]);
        assert_eq!(page(&seat).page, None);
        assert!(seat.panel.is_some(), "back on the row, not out");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The search reads either script and the pinyin**: 「預覽」 and
    /// `yulan` both find 预览字体, as `font` finds it by its key.
    #[test]
    fn the_search_reads_either_script_and_pinyin() {
        let paths = |text: &str| -> Vec<String> {
            let all = all_rows();
            found(text)
                .unwrap_or_default()
                .into_iter()
                .map(|i| all[i].path())
                .collect()
        };
        let preview_fonts = "editor.preview_font_family".to_string();
        assert!(paths("font").contains(&preview_fonts));
        if !yumete_cjk::speaks_english() {
            assert!(
                paths("預覽字體").contains(&preview_fonts),
                "{:?}",
                paths("預覽字體")
            );
            assert!(
                paths("yulanziti").contains(&preview_fonts),
                "{:?}",
                paths("yulanziti")
            );
        }
    }

    /// **`h` `l` go to the group before and after**, as the left
    /// column lists them, and a group a search left empty is passed over.
    #[test]
    fn h_and_l_walk_the_groups() {
        let dir = scratch("groups");
        let (mut ed, mut seat) = seated(&dir, "", "editor.scrolloff");
        let at = page(&seat).group();
        keys(&mut seat, &mut ed, &[Key::Char('l')]);
        assert_eq!(page(&seat).group(), at + 1);
        let first = page(&seat)
            .rows()
            .iter()
            .position(|s| s.group == GROUPS[at + 1].group);
        assert_eq!(Some(page(&seat).row), first, "on the group's first row");
        keys(&mut seat, &mut ed, &[Key::Char('h'), Key::Char('h')]);
        assert_eq!(page(&seat).group(), at.saturating_sub(1));
        keys(
            &mut seat,
            &mut ed,
            &[Key::Char('g'), Key::Char('g'), Key::Left],
        );
        assert_eq!(page(&seat).group(), 0, "the first group stays");
        keys(&mut seat, &mut ed, &[Key::Char('G'), Key::Right]);
        assert_eq!(
            page(&seat).group(),
            GROUPS.len() - 1,
            "the last group stays"
        );
        // A search that leaves two groups: `l` goes from one to the other.
        let all = all_rows();
        let a = all.iter().position(|s| s.group == GROUPS[0].group).unwrap();
        let b = all
            .iter()
            .position(|s| s.group == GROUPS[GROUPS.len() - 1].group)
            .unwrap();
        seat.panel.as_mut().unwrap().narrow(Some(vec![a, b]));
        keys(
            &mut seat,
            &mut ed,
            &[Key::Char('g'), Key::Char('g'), Key::Char('l')],
        );
        assert_eq!(page(&seat).group(), GROUPS.len() - 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A theme's value is its name in English too**.
    #[test]
    fn a_name_is_cut_at_either_colon() {
        assert_eq!(name_of("墨香：黑、白金".into()), "墨香");
        assert_eq!(
            name_of(
                "moxiang: black, white-gold, gold and red ink; every other shade computed".into()
            ),
            "moxiang"
        );
        assert_eq!(name_of("横排".into()), "横排");
    }

    /// **No line opens on a comma** (禁則).
    #[test]
    fn a_folded_line_never_opens_on_punctuation() {
        for wide in 4..30 {
            for row in fold(
                "在 helix/vim 键位之上的改动。基本：看得见的改动，如菜单、新键；完整：再加。",
                wide,
            ) {
                assert!(
                    !row.starts_with(['，', '。', '、', '；', '：']),
                    "{wide}: {row:?}"
                );
            }
        }
    }

    /// 打勾與幾選一戴方括號，數字不戴；不認得的詞照原樣畫。
    #[test]
    fn a_tick_and_a_pick_wear_brackets() {
        let find = |key: &str| {
            yumete_config::settings_ui::SETTINGS
                .iter()
                .find(|s| s.key == key)
                .unwrap()
        };
        assert_eq!(drawn(find("soft_wrap"), "true"), "[x]");
        assert_eq!(drawn(find("pages_vertical"), "3"), "3");
        assert_eq!(drawn(find("layout"), "\"vertcal\""), "[vertcal]");
    }

    /// Pasted text made one line.
    #[test]
    fn a_paste_is_made_one_line() {
        assert_eq!(one_line("a,\n  b"), "a, b");
        assert_eq!(one_line("a5\r\n"), "a5");
        assert_eq!(one_line("a\tb\u{7}"), "a b");
    }

    /// **`[editor] mouse`**: on by default, `false` in the config, from
    /// `:set` (yumete's key or helix's) and from a helix config.
    #[test]
    fn mouse_is_a_setting_set_like_the_others() {
        assert!(Config::default().editor.mouse);
        assert!(!Config::from_toml("[editor]\nmouse = false\n").editor.mouse);
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set mouse false").unwrap();
        seat.settle(&mut ed);
        assert!(seat.panel.is_none());
        assert!(ed.take_config_reload(), "the config is read again with it");
        assert_eq!(seat.session_toml(), "[editor]\nmouse = false\n");
        assert_eq!(
            yumete_config::helix::option("mouse", "false"),
            Ok(vec![(
                "editor".to_string(),
                "mouse".to_string(),
                "false".to_string()
            )])
        );
    }

    /// **`[editor] mouse_hover` and `mouse_hover_delay`**: on and 500 ms by
    /// default, from the config and from `:set`, the delay held to its range.
    #[test]
    fn mouse_hover_is_a_setting_set_like_the_others() {
        assert!(Config::default().editor.mouse_hover);
        assert_eq!(Config::default().editor.mouse_hover_delay, 500);
        let config = Config::from_toml("[editor]\nmouse_hover = false\nmouse_hover_delay = 300\n");
        assert!(!config.editor.mouse_hover);
        assert_eq!(config.editor.mouse_hover_delay, 300);
        assert_eq!(
            Config::from_toml("[editor]\nmouse_hover_delay = 99999\n")
                .editor
                .mouse_hover_delay,
            5000
        );
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set mouse_hover false").unwrap();
        seat.settle(&mut ed);
        ed.execute(":set mouse_hover_delay 300").unwrap();
        seat.settle(&mut ed);
        assert!(seat.panel.is_none());
        assert!(ed.take_config_reload(), "the config is read again with it");
        assert_eq!(
            seat.session_toml(),
            "[editor]\nmouse_hover = false\nmouse_hover_delay = 300\n"
        );
    }

    /// **`[editor] key_menu_delay`**: 500 ms by default, any number below
    /// zero is the one value `-1` (never), the rest held to 0–5000, from the
    /// config and from `:set`, and a row of the settings page.
    #[test]
    fn key_menu_delay_is_one_setting_with_never_below_zero() {
        assert_eq!(Config::default().editor.key_menu_delay, 500);
        let read = |toml: &str| Config::from_toml(toml).editor.key_menu_delay;
        assert_eq!(read("[editor]\nkey_menu_delay = 0\n"), 0);
        assert_eq!(read("[editor]\nkey_menu_delay = 250\n"), 250);
        assert_eq!(read("[editor]\nkey_menu_delay = -7\n"), -1);
        assert_eq!(read("[editor]\nkey_menu_delay = 9000\n"), 5000);
        let (_, problems) = Config::from_toml_saying("[editor]\nkey_menu_delay = 9000\n");
        assert!(
            problems.iter().any(|p| p.contains("key_menu_delay")),
            "a wait past the range is said"
        );
        let (_, problems) = Config::from_toml_saying("[editor]\nkey_menu_delay = -1\n");
        assert!(
            problems.is_empty(),
            "-1 is a value, not a mistake: {problems:?}"
        );
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set key_menu_delay -1").unwrap();
        seat.settle(&mut ed);
        assert!(seat.panel.is_none());
        assert!(ed.take_config_reload(), "the config is read again with it");
        assert_eq!(seat.session_toml(), "[editor]\nkey_menu_delay = -1\n");
        ed.execute(":set key_menu_delay -30").unwrap();
        seat.settle(&mut ed);
        assert_eq!(
            seat.session_toml(),
            "[editor]\nkey_menu_delay = -1\n",
            "any number below zero is -1"
        );
        ed.execute(":set key_menu_delay 0").unwrap();
        seat.settle(&mut ed);
        assert_eq!(seat.session_toml(), "[editor]\nkey_menu_delay = 0\n");
        ed.execute(":set key_menu_delay=-1").unwrap();
        seat.settle(&mut ed);
        assert_eq!(
            seat.session_toml(),
            "[editor]\nkey_menu_delay = -1\n",
            "vim's `name=value` spelling too"
        );
        assert!(
            yumete_config::settings_ui::SETTINGS
                .iter()
                .any(|s| s.table == "editor" && s.key == "key_menu_delay"),
            "a row of the settings page"
        );
    }

    /// **`[editor] mouse_hover_text`**: off by default, from the config and
    /// from `:set`, and a row of the settings page.
    #[test]
    fn mouse_hover_text_is_a_setting_off_by_default() {
        assert!(!Config::default().editor.mouse_hover_text);
        assert!(
            Config::from_toml("[editor]\nmouse_hover_text = true\n")
                .editor
                .mouse_hover_text
        );
        assert!(
            !Config::from_toml("[editor]\nmouse_hover_text = false\n")
                .editor
                .mouse_hover_text
        );
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set mouse_hover_text true").unwrap();
        seat.settle(&mut ed);
        assert!(seat.panel.is_none());
        assert!(ed.take_config_reload(), "the config is read again with it");
        assert_eq!(seat.session_toml(), "[editor]\nmouse_hover_text = true\n");
        assert!(
            Config::from_toml(&seat.session_toml())
                .editor
                .mouse_hover_text
        );
        let row = yumete_config::settings_ui::SETTINGS
            .iter()
            .find(|s| s.table == "editor" && s.key == "mouse_hover_text")
            .expect("a row of the settings page");
        assert_eq!(row.factory, "false");
    }

    /// **`:set hud basic`** sets the editor key for the run, as any other.
    #[test]
    fn set_hud_sets_it_for_the_run() {
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set hud basic").unwrap();
        seat.settle(&mut ed);
        assert!(seat.panel.is_none());
        assert_eq!(seat.session_toml(), "[editor]\nhud = \"basic\"\n");
        let mut ed = Editor::new();
        let mut seat = Seat::default();
        ed.execute(":set hud pill").unwrap();
        seat.settle(&mut ed);
        assert_eq!(seat.session_toml(), "", "refused: {}", ed.status());
    }
}
