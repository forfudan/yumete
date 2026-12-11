//! **每一項設定，說成一行** —— 那扇設置面板（#421）讀的就是這張表。
//!
//! 用戶（特別是寫小説的）不必面對 toml 和一堆 key、不知道它們是幹啥的，也不必
//! 去查到底有哪些 key 可以用。
//!
//! 所以這張表要說出 `RawConfig` 說不出的三件事：**這一項叫什麽**（給人看的名
//! 字）、**它是什麽**（打勾/幾選一/數字/一段字）、**它歸哪一組**。類型與取值
//! 域**抄 `into_config`**，不是想出來的——那一支纔是真正在鉗值的地方。
//!
//! Warning: **一張 Rust 常量表，不是一個 toml。** Yume 那頭是 `settings_layout.toml`
//! ＋ codegen，這個倉没有那一套；而這張表要和 `RawEditor` 的字段名對得上，
//! **編譯期對得上比運行期對得上好**——`tests/suite/settings_ui.rs` 讀源碼逐條核，少一
//! 項就紅。
//!
//! Warning: **少一項是一個無聲的洞。** 加了新設定而忘了加進這張表，面板上就没有它，
//! 而編譯照過、面板照樣顯示別的設定的對的值——記事本裏那條「全局設置加一項要動
//! 三處，漏掉第三處編譯照過」說的就是這一族。

/// **左側那張單子的一格。**
///
/// 判準是**「改了它，屏幕上哪一塊會變」**，不是 toml 的 `[表]`：`[editor]` 一張
/// 表裝了 45 個鍵（87 個裏的一半），`tab_width`（寫程序的）和 `zong_gap`（寫小
/// 説的）在同一節底下。按 section 分只會得到一個 45 行的巨面板。
///
/// 次序是**寫小説的人當天就會碰的排前面**。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// 版面：字怎麽排在紙上。
    Layout,
    /// 標記：畫在正文上面的那些。
    Marks,
    /// 界面：編輯器自己那幾條邊。
    Interface,
    /// 配色。
    Colours,
    /// 輸入法。
    Ime,
    /// 編輯：縮進、存檔、搜索的脾氣。
    Editing,
    /// 預覽：頁面窗口怎麽畫。
    Preview,
    /// 文件：打開、存盤、記住。
    Files,
    /// 導出：導出成什麽樣子。
    Export,
    /// 鍵盤。
    Keys,
}

/// 一組，和它的名字。
///
/// Warning: **名字寫成一個 `label:` 字段，不是一支 `match`。** 兩個理由，第二個是硬的：
/// ① 次序與名字在同一張表上，加一組不會只加一半；② `messages.rs` 那張「每個標籤
/// 都有條目」的網是**讀源碼**找的，而它看得見 `label:`，看不見 `match` 的返回值
/// ——寫成 `match` 的話，八個組名可以一條條目都没有而全樹皆綠，面板上逐行寫着
/// `set.group.layout`。
pub struct Named {
    pub group: Group,
    pub label: &'static str,
}

/// **八組，畫出來的次序。**
pub const GROUPS: &[Named] = &[
    Named {
        group: Group::Layout,
        label: "settings.group.layout",
    },
    Named {
        group: Group::Marks,
        label: "settings.group.marks",
    },
    Named {
        group: Group::Preview,
        label: "settings.group.preview",
    },
    Named {
        group: Group::Interface,
        label: "settings.group.interface",
    },
    Named {
        group: Group::Colours,
        label: "settings.group.colours",
    },
    Named {
        group: Group::Ime,
        label: "settings.group.ime",
    },
    Named {
        group: Group::Editing,
        label: "settings.group.editing",
    },
    Named {
        group: Group::Files,
        label: "settings.group.files",
    },
    Named {
        group: Group::Export,
        label: "settings.group.export",
    },
    Named {
        group: Group::Keys,
        label: "settings.group.keys",
    },
];

impl Group {
    /// 這一組的名字，給 `say!` 用。
    pub fn label(self) -> &'static str {
        GROUPS
            .iter()
            .find(|n| n.group == self)
            .map(|n| n.label)
            .unwrap_or("settings.group.layout")
    }
}

/// 幾選一裏的一個。`word` 是寫進 toml 的那個字，`label` 是給人看的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub word: &'static str,
    pub label: &'static str,
}

/// **這一項是什麽東西** —— 決定它畫成什麽控件，也決定 `:w` 寫回去什麽類型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 打勾。`[x]` / `[ ]`。
    Tick,
    /// 一個數，**鉗在這個範圍裏**——範圍抄 `into_config`，那一支纔是真在鉗的。
    ///
    /// Warning: **`zero` 不是 `None` 的時候，`low` 是「最小的**非零**值」**，而真正的
    /// 域是「0，或者 `low` 到 `high`」——中間没有別的。`zong_length` 是「0，或者
    /// 8 到 64」，`tatechuyoko` 是「0，或者 2 到 8」。把 `low` 寫成 0 的話面板停
    /// 得到域外的數，寫進檔裏而 `into_config` 當場鉗掉——**面板顯示的值不是編輯器
    /// 用的值**。`tests/suite/settings_ui.rs` 那條
    /// `every_value_the_panel_can_set_is_its_own` 盯着這件事。
    Count {
        low: usize,
        high: usize,
        /// `0` 另有意思的時候，這裏是那句話的 tag；没有就是 `None`。
        zero: Option<&'static str>,
        /// **Below zero means off**, said by this tag: the one value under
        /// the range, written `-1` (`key_menu_delay`, whose `0` is 「at
        /// once」 and so cannot also be 「never」). `None` for every other
        /// number, which has no value below its range.
        off: Option<&'static str>,
    },
    /// **A list of column numbers**, each `low` to `high`: typed as the
    /// numbers apart by spaces (`80 100`), written as a TOML array
    /// (`[80, 100]`). Nothing typed is the empty list.
    Columns { low: usize, high: usize },
    /// 幾選一，狀態名裝在方括號裏——同搜索面板的 `[智能] 大小寫`。
    Pick(&'static [Choice]),
    /// 幾選一，**可是別的也收**：撥得過這幾個，也可以自己打一個名字進去。
    ///
    /// 主題與方案是這一種：有一個集合可撥，就不該要人手打 `lingming`——可它並不
    /// 是真的只有那幾個：讀者自己裝的主題和碼表不在表裏，而 `:theme` 的參數也正是 `WordsOr` 不是
    /// `Words`。所以空格與 `Enter` 在出廠那幾個之間輪，`i` 永遠是「我自己打」。
    PickOr(&'static [Choice]),
    /// 一段自己打的字。
    Text,
    /// **A row that opens a page of its own**: the flavour's
    /// items, one tick each, under `[keys.flavor_items]`, and the annotation
    /// modes' fields under `[ime.annotation_modes]`. `l`, Space, Enter and
    /// `i` go in; the page is [`crate::panel::Panel::page`].
    Page,
    /// **A `#RRGGBB` colour of the theme's**, one of [`THEME_COLOURS`]: typed
    /// as the config file writes it, checked by the loader, and empty to
    /// follow the theme again.
    Colour,
}

/// **一項設定。**
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    /// toml 裏的表名：`editor`、`theme`、`panel`、`ime`、`export`、`keys`。
    pub table: &'static str,
    /// toml 裏的鍵名，**和 `RawXxx` 的字段名逐字相同**。
    pub key: &'static str,
    pub group: Group,
    pub kind: Kind,
    /// 給人看的名字。
    pub label: &'static str,
    /// 一句話說它幹什麽。
    pub hint: &'static str,
    /// **出廠是什麽，照 toml 的寫法**：`0`、`true`、`"horizontal"`。
    ///
    /// 面板要說「這一項你没設，出廠是這個」，而那句話得有個地方來。Warning: 它是一個
    /// **抄來的**字面量，所以一定會漂——除非有人盯着。盯着的是
    /// `tests/suite/settings_ui.rs` 那兩條：把整張表的 `factory` 拼成一份 toml 讀回來，
    /// 必須和 `Config::default()` 逐位元組相同；再逐項餵一個**不是**出廠的值，
    /// 必須真的改出點什麽來（不然就是鍵名打錯了，而
    /// `#[serde(deny_unknown_fields)]` 會把整份默默丟掉，兩條都綠）。
    pub factory: &'static str,
}

impl Setting {
    /// `editor.zong_length` —— 寫進 toml 的路徑，也是面板記「哪一項改過了」的鍵。
    pub fn path(&self) -> String {
        format!("{}.{}", self.table, self.key)
    }
}

/// 出廠的主題，設置面板撥的那一圈，**與 `command.rs` 的 `THEMES` 同名同序**。
///
/// 這是 `yumete-config` 裏唯一的一份主題名單：`yumete-tui` 的測試也讀它。
///
/// Warning: **與 `command.rs` 那一張要一起改。** 那一張是 `:theme` 的參數；
/// `yumete-core` 不依賴 `yumete-config`，所以讀不到這一張。這裏寫錯一個名字，由
/// `tests/suite/settings_ui.rs` 的 `every_theme_the_panel_can_turn_to_is_one_the_editor_knows`
/// 當場說出來；反方向（`THEMES` 多了一套而這裏沒跟上）沒有閘。說明用的是同一批
/// tag，所以兩邊的字永遠一樣。
pub const THEME_NAMES: &[Choice] = &[
    Choice {
        word: "ink",
        label: "cmd.themes.ink",
    },
    Choice {
        word: "one-dark",
        label: "cmd.themes.one-dark",
    },
    Choice {
        word: "github",
        label: "cmd.themes.github",
    },
    Choice {
        word: "monokai",
        label: "cmd.themes.monokai",
    },
    Choice {
        word: "dracula",
        label: "cmd.themes.dracula",
    },
    Choice {
        word: "tokyo-night",
        label: "cmd.themes.tokyo-night",
    },
    Choice {
        word: "catppuccin",
        label: "cmd.themes.catppuccin",
    },
    Choice {
        word: "gruvbox",
        label: "cmd.themes.gruvbox",
    },
    Choice {
        word: "bw",
        label: "cmd.themes.bw",
    },
    Choice {
        word: "morandi",
        label: "cmd.themes.morandi",
    },
];

/// 出廠的碼表，**與 `command.rs` 的 `SCHEMES` 同名同序**（同上）。
const SCHEME_NAMES: &[Choice] = &[
    Choice {
        word: "lingming",
        label: "cmd.schemes.lingming",
    },
    Choice {
        word: "xingchen",
        label: "cmd.schemes.xingchen",
    },
    Choice {
        word: "qingyun",
        label: "cmd.schemes.qingyun",
    },
    Choice {
        word: "riyue",
        label: "cmd.schemes.riyue",
    },
    Choice {
        word: "pinyin",
        label: "cmd.schemes.pinyin",
    },
];

const LAYOUT_WAYS: &[Choice] = &[
    Choice {
        word: "horizontal",
        label: "settings.layout.horizontal",
    },
    Choice {
        word: "vertical",
        label: "settings.layout.vertical",
    },
];

const EXPORT_VERTICAL_LATIN_WAYS: &[Choice] = &[
    Choice {
        word: "turn",
        label: "settings.pick.vertical-latin.turn",
    },
    Choice {
        word: "jlreq",
        label: "settings.pick.vertical-latin.jlreq",
    },
];

const MARGIN_WAYS: &[Choice] = &[
    Choice {
        word: "never",
        label: "settings.margin.never",
    },
    Choice {
        word: "dense",
        label: "settings.margin.dense",
    },
    Choice {
        word: "loose",
        label: "settings.margin.loose",
    },
    Choice {
        word: "always",
        label: "settings.margin.always",
    },
];

const EDITOR_LINE_NUMBERS_WAYS: &[Choice] = &[
    Choice {
        word: "absolute",
        label: "settings.pick.line-numbers.absolute",
    },
    Choice {
        word: "relative",
        label: "settings.pick.line-numbers.relative",
    },
    Choice {
        word: "none",
        label: "settings.pick.line-numbers.none",
    },
];

const EDITOR_WORD_LEVEL_WAYS: &[Choice] = &[
    Choice {
        word: "strict",
        label: "settings.pick.word-level.strict",
    },
    Choice {
        word: "balanced",
        label: "settings.pick.word-level.balanced",
    },
    Choice {
        word: "full",
        label: "settings.pick.word-level.full",
    },
];

const EDITOR_WORD_MARK_WAYS: &[Choice] = &[
    Choice {
        word: "off",
        label: "settings.pick.word-mark.off",
    },
    Choice {
        word: "color",
        label: "settings.pick.word-mark.color",
    },
    Choice {
        word: "ink",
        label: "settings.pick.word-mark.ink",
    },
    Choice {
        word: "tint",
        label: "settings.pick.word-mark.tint",
    },
    Choice {
        word: "line",
        label: "settings.pick.word-mark.line",
    },
];

const EDITOR_VERTICAL_KEYS_WAYS: &[Choice] = &[
    Choice {
        word: "logical",
        label: "settings.pick.vertical-keys.logical",
    },
    Choice {
        word: "visual",
        label: "settings.pick.vertical-keys.visual",
    },
];

const EDITOR_UNDO_STEPS_WAYS: &[Choice] = &[
    Choice {
        word: "insert",
        label: "settings.pick.undo-steps.insert",
    },
    Choice {
        word: "sentence",
        label: "settings.pick.undo-steps.sentence",
    },
];

const EDITOR_AUTO_PAIRS_WAYS: &[Choice] = &[
    Choice {
        word: "off",
        label: "settings.pick.auto-pairs.off",
    },
    Choice {
        word: "minimal",
        label: "settings.pick.auto-pairs.minimal",
    },
    Choice {
        word: "basic",
        label: "settings.pick.auto-pairs.basic",
    },
    Choice {
        word: "full",
        label: "settings.pick.auto-pairs.full",
    },
];

const EDITOR_PREVIEW_FIT_WAYS: &[Choice] = &[
    Choice {
        word: "width",
        label: "settings.pick.preview-fit.width",
    },
    Choice {
        word: "page",
        label: "settings.pick.preview-fit.page",
    },
];

const EDITOR_STATUS_COUNT_WAYS: &[Choice] = &[
    Choice {
        word: "text",
        label: "settings.pick.status-count.text",
    },
    Choice {
        word: "all",
        label: "settings.pick.status-count.all",
    },
    Choice {
        word: "off",
        label: "settings.pick.status-count.off",
    },
];

const EDITOR_HUD_WAYS: &[Choice] = &[
    Choice {
        word: "off",
        label: "settings.pick.hud.off",
    },
    Choice {
        word: "basic",
        label: "settings.pick.hud.basic",
    },
    Choice {
        word: "full",
        label: "settings.pick.hud.full",
    },
];

const EDITOR_INACTIVE_STATUS_WAYS: &[Choice] = &[
    Choice {
        word: "line",
        label: "settings.pick.inactive-status.line",
    },
    Choice {
        word: "rule",
        label: "settings.pick.inactive-status.rule",
    },
];

const EDITOR_TABLE_CELL_WAYS: &[Choice] = &[
    Choice {
        word: "wash",
        label: "settings.pick.table-cell.wash",
    },
    Choice {
        word: "fill",
        label: "settings.pick.table-cell.fill",
    },
];

const EDITOR_INDENT_HINT_WAYS: &[Choice] = &[
    Choice {
        word: "none",
        label: "settings.pick.indent-hint.none",
    },
    Choice {
        word: "symbol",
        label: "settings.pick.indent-hint.symbol",
    },
    Choice {
        word: "color",
        label: "settings.pick.indent-hint.color",
    },
];

const EDITOR_TABLE_RULES_WAYS: &[Choice] = &[
    Choice {
        word: "line dash",
        label: "settings.pick.table-rules.line-dash",
    },
    Choice {
        word: "line",
        label: "settings.pick.table-rules.line",
    },
    Choice {
        word: "line double",
        label: "settings.pick.table-rules.line-double",
    },
    Choice {
        word: "color",
        label: "settings.pick.table-rules.color",
    },
    Choice {
        word: "off",
        label: "settings.pick.table-rules.off",
    },
];

const EDITOR_TABS_WAYS: &[Choice] = &[
    Choice {
        word: "auto",
        label: "settings.pick.tabs.auto",
    },
    Choice {
        word: "always",
        label: "settings.pick.tabs.always",
    },
    Choice {
        word: "never",
        label: "settings.pick.tabs.never",
    },
];

const EDITOR_ICONS_WAYS: &[Choice] = &[
    Choice {
        word: "none",
        label: "settings.pick.icons.none",
    },
    Choice {
        word: "ascii",
        label: "settings.pick.icons.ascii",
    },
    Choice {
        word: "nerd",
        label: "settings.pick.icons.nerd",
    },
];

/// 上屏方式的三檔。**名字借命令那一套**（`commit.name.*`）：同一件事在設置頁和
/// 在 `:yume-commit` 的回話裏得叫同一個名字，兩張表就會各自漂走。
const IME_COMMIT_WAYS: &[Choice] = &[
    // **`default` 打頭，因為它是出廠那一檔**：寫下去等於不寫，由方案自己說了算。
    Choice {
        word: "default",
        label: "commit.name.default",
    },
    Choice {
        word: "delayed",
        label: "commit.name.delayed",
    },
    Choice {
        word: "unique",
        label: "commit.name.unique",
    },
    Choice {
        word: "fluency",
        label: "commit.name.fluency",
    },
];

/// 字集過濾, yume's words with Yume's own names.
const IME_CHARSETS: &[Choice] = &[
    Choice {
        word: "all",
        label: "ime.charset.all",
    },
    Choice {
        word: "common",
        label: "ime.charset.common",
    },
    Choice {
        word: "tonggui",
        label: "ime.charset.tonggui",
    },
    Choice {
        word: "harmonic",
        label: "ime.charset.harmonic",
    },
];

/// 單字派, yume's words with Yume's own names, in the order ⌃⇧D steps.
const IME_SINGLE_CHARS: &[Choice] = &[
    Choice {
        word: "both",
        label: "ime.single-char.both",
    },
    Choice {
        word: "primary",
        label: "ime.single-char.primary",
    },
    Choice {
        word: "strict",
        label: "ime.single-char.strict",
    },
];

/// 字集排序.
const IME_CHARSET_SORTS: &[Choice] = &[
    Choice {
        word: "original",
        label: "ime.sort.original",
    },
    Choice {
        word: "common",
        label: "ime.sort.common",
    },
    Choice {
        word: "tonggui",
        label: "ime.sort.tonggui",
    },
    Choice {
        word: "harmonic",
        label: "ime.sort.harmonic",
    },
];

const PANEL_DISPLAY_WAYS: &[Choice] = &[
    Choice {
        word: "box",
        label: "settings.pick.display.box",
    },
    Choice {
        word: "bottom",
        label: "settings.pick.display.bottom",
    },
    Choice {
        word: "inline",
        label: "settings.pick.display.inline",
    },
];

/// `off` and yume's two modes. The labels are the names the status line
/// and the page use too.
pub const IME_ANNOTATION_WAYS: &[Choice] = &[
    Choice {
        word: "off",
        label: "annotation.mode.off",
    },
    Choice {
        word: "multi",
        label: "annotation.mode.multi",
    },
    Choice {
        word: "double",
        label: "annotation.mode.double",
    },
];

const GHOST_SERVER_WAYS: &[Choice] = &[
    Choice {
        word: "llama",
        label: "settings.pick.ghost-server.llama",
    },
    Choice {
        word: "ollama",
        label: "settings.pick.ghost-server.ollama",
    },
];

const PANEL_PREEDIT_WAYS: &[Choice] = &[
    Choice {
        word: "off",
        label: "settings.pick.inline-preedit.off",
    },
    Choice {
        word: "composition",
        label: "settings.pick.inline-preedit.composition",
    },
    Choice {
        word: "preview",
        label: "settings.pick.inline-preedit.preview",
    },
];

const THEME_MODE_WAYS: &[Choice] = &[
    Choice {
        word: "auto",
        label: "settings.pick.mode.auto",
    },
    Choice {
        word: "dark",
        label: "settings.pick.mode.dark",
    },
    Choice {
        word: "light",
        label: "settings.pick.mode.light",
    },
];

const THEME_GROUND_WAYS: &[Choice] = &[
    Choice {
        word: "paint",
        label: "settings.pick.ground.paint",
    },
    Choice {
        word: "terminal",
        label: "settings.pick.ground.terminal",
    },
];

const THEME_STATUS_BAR_WAYS: &[Choice] = &[
    Choice {
        word: "sunken",
        label: "settings.pick.status-bar.sunken",
    },
    Choice {
        word: "raised",
        label: "settings.pick.status-bar.raised",
    },
];

/// Warning: **兩個詞，没有同義詞**（`SystemImePolicy::parse` 自己的註釋這麽寫）：別的
/// 字一律讀成 `auto`。所以這裏不許多寫一個「看着像」的選項——面板上切過去、檔裏
/// 寫下去，而編輯器當它是 `auto`。「改一項要真的改得動」那條測試攔的就是這個。
const KEYS_PRESET_WAYS: &[Choice] = &[
    Choice {
        word: "helix",
        label: "settings.pick.preset.helix",
    },
    Choice {
        word: "vim",
        label: "settings.pick.preset.vim",
    },
];

const KEYS_FLAVOR_WAYS: &[Choice] = &[
    Choice {
        word: "off",
        label: "keys.flavor.off",
    },
    Choice {
        word: "basic",
        label: "keys.flavor.basic",
    },
    Choice {
        word: "full",
        label: "keys.flavor.full",
    },
];

const IME_SYSTEM_WAYS: &[Choice] = &[
    Choice {
        word: "auto",
        label: "settings.pick.system.auto",
    },
    Choice {
        word: "keep",
        label: "settings.pick.system.keep",
    },
];

const SELECTION_HIGHLIGHT_CASE_WAYS: &[Choice] = &[
    Choice {
        word: "respect",
        label: "settings.pick.selection-highlight-case.respect",
    },
    Choice {
        word: "ignore",
        label: "settings.pick.selection-highlight-case.ignore",
    },
    Choice {
        word: "by_place",
        label: "settings.pick.selection-highlight-case.by-place",
    },
];

const WHITESPACE_WAYS: &[Choice] = &[
    Choice {
        word: "off",
        label: "settings.pick.whitespace.off",
    },
    Choice {
        word: "boundary",
        label: "settings.pick.whitespace.boundary",
    },
    Choice {
        word: "selection",
        label: "settings.pick.whitespace.selection",
    },
    Choice {
        word: "trailing",
        label: "settings.pick.whitespace.trailing",
    },
    Choice {
        word: "all",
        label: "settings.pick.whitespace.all",
    },
];

const EOL_DIAGNOSTIC_WAYS: &[Choice] = &[
    Choice {
        word: "off",
        label: "settings.pick.eol-diagnostics.off",
    },
    Choice {
        word: "basic",
        label: "settings.pick.eol-diagnostics.basic",
    },
    Choice {
        word: "full",
        label: "settings.pick.eol-diagnostics.full",
    },
];

const IME_OTHERS_WAYS: &[Choice] = &[
    Choice {
        word: "off",
        label: "settings.pick.others.off",
    },
    Choice {
        word: "aside",
        label: "settings.pick.others.aside",
    },
    Choice {
        word: "aside-and-back",
        label: "settings.pick.others.aside-and-back",
    },
];

const EDITOR_TAB_INSERTS_WAYS: &[Choice] = &[
    Choice {
        word: "spaces",
        label: "settings.pick.tab-inserts.spaces",
    },
    Choice {
        word: "tab",
        label: "settings.pick.tab-inserts.tab",
    },
];

const EDITOR_LANGUAGE_WAYS: &[Choice] = &[
    Choice {
        word: "auto",
        label: "settings.pick.language.auto",
    },
    Choice {
        word: "zht",
        label: "settings.pick.language.zh",
    },
    Choice {
        word: "zhs",
        label: "settings.pick.language.zhs",
    },
    Choice {
        word: "en",
        label: "settings.pick.language.en",
    },
];

const EDITOR_AMBIGUOUS_WIDTH_WAYS: &[Choice] = &[
    Choice {
        word: "auto",
        label: "settings.pick.ambiguous-width.auto",
    },
    Choice {
        word: "wide",
        label: "settings.pick.ambiguous-width.wide",
    },
    Choice {
        word: "narrow",
        label: "settings.pick.ambiguous-width.narrow",
    },
];

/// **整張表。**
///
/// Warning: **八組都有東西了**。[`LATER`] 裏剩下的是二十四個色位（收在
/// 二級入口，見那張表自己的註釋）和幾項要新控件纔畫得出來的（列表、路徑）。
/// 那張一致性測試讀的是三張表的**並集**，所以漏一項照樣紅。
/// **一項設定自己聲明的數域**，`(最小、最大、`0` 另有意思嗎)`。
///
/// 給 `into_config` 用的：鉗的規矩和面板畫的規矩必須是**同一個事實**。兩邊各寫
/// 一遍就會分岔：`indent_width` 從配置檔進來没有上界（`999` 一下 `>` 把正文推
/// 到第 1008 欄推出屏幕），而同一個數從 `:indent-width` 打進去是拒的；
/// `tab_width`、`wheel_step` 的上界與 `scrolloff` 的整個域也一樣。
pub fn counted(table: &str, key: &str) -> Option<(usize, usize, bool)> {
    SETTINGS.iter().find_map(|one| match one.kind {
        Kind::Count {
            low, high, zero, ..
        } if one.table == table && one.key == key => Some((low, high, zero.is_some())),
        _ => None,
    })
}

/// **The range each column of a list of columns is held to** (`rulers`),
/// declared once for the loader, the panel and `:rulers`, as [`counted`] is
/// for a single number.
pub fn columns(table: &str, key: &str) -> Option<(usize, usize)> {
    SETTINGS.iter().find_map(|one| match one.kind {
        Kind::Columns { low, high } if one.table == table && one.key == key => Some((low, high)),
        _ => None,
    })
}

pub const SETTINGS: &[Setting] = &[
    // ---- 版面 --------------------------------------------------------------
    Setting {
        table: "editor",
        key: "layout",
        group: Group::Layout,
        kind: Kind::Pick(LAYOUT_WAYS),
        label: "settings.editor.layout",
        hint: "settings.editor.layout.hint",
        factory: r#""horizontal""#,
    },
    Setting {
        table: "editor",
        key: "vertical_keys",
        group: Group::Layout,
        kind: Kind::Pick(EDITOR_VERTICAL_KEYS_WAYS),
        label: "settings.editor.vertical-keys",
        hint: "settings.editor.vertical-keys.hint",
        factory: r#""visual""#,
    },
    Setting {
        table: "editor",
        key: "zong_length",
        group: Group::Layout,
        // Warning: **`low` 是「最小的非零值」，不是「最小值」。** `into_config` 寫的是
        // `if length == 0 {0} else {length.clamp(8,64)}`——真正的域是「0，或者
        // 8 到 64」。寫 `low: 0` 的時候面板停得到 1/2/3，寫進檔裏而編輯器按下界
        // 排版。
        //
        // Warning: **下界是 8**，和 `:view-wrap-height` 對齊：那一頭用的是
        // `wrap::MIN_WRAP_WIDTH`，而比它窄會把一個全角字擠到自己那一行上。面板、
        // 命令、檔案三處要是同一個下界。
        kind: Kind::Count {
            low: 8,
            high: 64,
            zero: Some("settings.zero.as-tall-as-the-window"),
            off: None,
        },
        label: "settings.editor.zong-length",
        hint: "settings.editor.zong-length.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "zong_gap",
        group: Group::Layout,
        kind: Kind::Count {
            low: 0,
            high: 4,
            zero: None,
            off: None,
        },
        label: "settings.editor.zong-gap",
        hint: "settings.editor.zong-gap.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "pages_vertical",
        group: Group::Layout,
        kind: Kind::Count {
            low: 1,
            high: 4,
            zero: None,
            off: None,
        },
        label: "settings.editor.pages-vertical",
        hint: "settings.editor.pages-vertical.hint",
        factory: "1",
    },
    Setting {
        table: "editor",
        key: "pages_horizontal",
        group: Group::Layout,
        kind: Kind::Count {
            low: 1,
            high: 4,
            zero: None,
            off: None,
        },
        label: "settings.editor.pages-horizontal",
        hint: "settings.editor.pages-horizontal.hint",
        factory: "1",
    },
    Setting {
        table: "editor",
        key: "indent",
        group: Group::Layout,
        kind: Kind::Count {
            low: 0,
            high: 8,
            zero: Some("settings.zero.no-indent"),
            off: None,
        },
        label: "settings.editor.indent",
        hint: "settings.editor.indent.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "measure",
        group: Group::Layout,
        kind: Kind::Count {
            low: 0,
            high: 400,
            zero: Some("settings.zero.as-wide-as-the-window"),
            off: None,
        },
        label: "settings.editor.measure",
        hint: "settings.editor.measure.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "centre_measure",
        group: Group::Layout,
        kind: Kind::Tick,
        label: "settings.editor.centre-measure",
        hint: "settings.editor.centre-measure.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "scrollbar",
        group: Group::Layout,
        kind: Kind::Tick,
        label: "settings.editor.scrollbar",
        hint: "settings.editor.scrollbar.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "heading_path",
        group: Group::Layout,
        kind: Kind::Tick,
        label: "settings.editor.heading-path",
        hint: "settings.editor.heading-path.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "hard_wrap",
        group: Group::Layout,
        kind: Kind::Count {
            low: 1,
            high: 400,
            zero: Some("settings.zero.hard-wrap-unset"),
            off: None,
        },
        label: "settings.editor.hard-wrap",
        hint: "settings.editor.hard-wrap.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "rulers",
        group: Group::Layout,
        kind: Kind::Columns { low: 1, high: 400 },
        label: "settings.editor.rulers",
        hint: "settings.editor.rulers.hint",
        factory: "[]",
    },
    Setting {
        table: "editor",
        key: "tint_past",
        group: Group::Layout,
        kind: Kind::Count {
            low: 0,
            high: 400,
            zero: Some("settings.zero.no-tint"),
            off: None,
        },
        label: "settings.editor.tint-past",
        hint: "settings.editor.tint-past.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "soft_wrap",
        group: Group::Layout,
        kind: Kind::Tick,
        label: "settings.editor.soft-wrap",
        hint: "settings.editor.soft-wrap.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "hanging_punctuation",
        group: Group::Layout,
        kind: Kind::Tick,
        label: "settings.editor.hanging-punctuation",
        hint: "settings.editor.hanging-punctuation.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "margin",
        group: Group::Layout,
        kind: Kind::Pick(MARGIN_WAYS),
        label: "settings.editor.margin",
        hint: "settings.editor.margin.hint",
        factory: r#""dense""#,
    },
    Setting {
        table: "editor",
        key: "tatechuyoko",
        group: Group::Layout,
        // 一格裝幾個半角字：**0（關），或者 2 到 8**。`into_config` 把 1 當成 0
        // （`at_most >= TATECHUYOKO_CLASSIC`），所以 `low` 是 2 而不是 0。
        kind: Kind::Count {
            low: 2,
            high: 8,
            zero: Some("settings.zero.off"),
            off: None,
        },
        label: "settings.editor.tatechuyoko",
        hint: "settings.editor.tatechuyoko.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "paper_ticks",
        group: Group::Layout,
        kind: Kind::Count {
            low: 0,
            high: 64,
            zero: Some("settings.zero.off"),
            off: None,
        },
        label: "settings.editor.paper-ticks",
        hint: "settings.editor.paper-ticks.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "ambiguous_width",
        group: Group::Layout,
        kind: Kind::Pick(EDITOR_AMBIGUOUS_WIDTH_WAYS),
        label: "settings.editor.ambiguous-width",
        hint: "settings.editor.ambiguous-width.hint",
        factory: r#""auto""#,
    },
    // ---- 標記 --------------------------------------------------------------
    Setting {
        table: "editor",
        key: "line_numbers",
        group: Group::Marks,
        kind: Kind::Pick(EDITOR_LINE_NUMBERS_WAYS),
        label: "settings.editor.line-numbers",
        hint: "settings.editor.line-numbers.hint",
        factory: r#""absolute""#,
    },
    Setting {
        table: "editor",
        key: "line_number_fill",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.line-number-fill",
        hint: "settings.editor.line-number-fill.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "diff_gutter",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.diff-gutter",
        hint: "settings.editor.diff-gutter.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "diff_fold",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.diff-fold",
        hint: "settings.editor.diff-fold.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "end_of_line_diagnostics",
        group: Group::Marks,
        kind: Kind::Pick(EOL_DIAGNOSTIC_WAYS),
        label: "settings.editor.eol-diagnostics",
        hint: "settings.editor.eol-diagnostics.hint",
        factory: r#""off""#,
    },
    Setting {
        table: "editor",
        key: "yank_flash",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.yank-flash",
        hint: "settings.editor.yank-flash.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "selection_highlight",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.selection-highlight",
        hint: "settings.editor.selection-highlight.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "selection_highlight_case",
        group: Group::Marks,
        kind: Kind::Pick(SELECTION_HIGHLIGHT_CASE_WAYS),
        label: "settings.editor.selection-highlight-case",
        hint: "settings.editor.selection-highlight-case.hint",
        factory: r#""respect""#,
    },
    Setting {
        table: "editor",
        key: "selection_highlight_glyphs",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.selection-highlight-glyphs",
        hint: "settings.editor.selection-highlight-glyphs.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "indent_guides",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.indent-guides",
        hint: "settings.editor.indent-guides.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "indent_guides_character",
        group: Group::Marks,
        kind: Kind::Text,
        label: "settings.editor.indent-guides-character",
        hint: "settings.editor.indent-guides-character.hint",
        factory: r#""│""#,
    },
    Setting {
        table: "editor",
        key: "indent_guides_skip_levels",
        group: Group::Marks,
        kind: Kind::Count {
            low: 0,
            high: 8,
            zero: None,
            off: None,
        },
        label: "settings.editor.indent-guides-skip-levels",
        hint: "settings.editor.indent-guides-skip-levels.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "indent_guides_scope",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.indent-guides-scope",
        hint: "settings.editor.indent-guides-scope.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "word_level",
        group: Group::Marks,
        kind: Kind::Pick(EDITOR_WORD_LEVEL_WAYS),
        label: "settings.editor.word-level",
        hint: "settings.editor.word-level.hint",
        factory: r#""balanced""#,
    },
    Setting {
        table: "editor",
        key: "word_mark",
        group: Group::Marks,
        kind: Kind::Pick(EDITOR_WORD_MARK_WAYS),
        label: "settings.editor.word-mark",
        hint: "settings.editor.word-mark.hint",
        factory: r#""color""#,
    },
    Setting {
        table: "editor",
        key: "code_highlight",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.code-highlight",
        hint: "settings.editor.code-highlight.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "show_line_breaks",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.show-line-breaks",
        hint: "settings.editor.show-line-breaks.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "show_ruby",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.show-ruby",
        hint: "settings.editor.show-ruby.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "indent_hint",
        group: Group::Marks,
        kind: Kind::Pick(EDITOR_INDENT_HINT_WAYS),
        label: "settings.editor.indent-hint",
        hint: "settings.editor.indent-hint.hint",
        factory: r#""none""#,
    },
    Setting {
        table: "editor",
        key: "indent_symbol",
        group: Group::Marks,
        kind: Kind::Text,
        label: "settings.editor.indent-symbol",
        hint: "settings.editor.indent-symbol.hint",
        factory: r#""↵""#,
    },
    Setting {
        table: "editor",
        key: "table_rules",
        group: Group::Marks,
        kind: Kind::Pick(EDITOR_TABLE_RULES_WAYS),
        label: "settings.editor.table-rules",
        hint: "settings.editor.table-rules.hint",
        factory: r#""line dash""#,
    },
    Setting {
        table: "editor",
        key: "table_cell",
        group: Group::Marks,
        kind: Kind::Pick(EDITOR_TABLE_CELL_WAYS),
        label: "settings.editor.table-cell",
        hint: "settings.editor.table-cell.hint",
        factory: r#""wash""#,
    },
    Setting {
        table: "editor",
        key: "table_row_lines",
        group: Group::Marks,
        kind: Kind::Count {
            low: 1,
            high: 99,
            zero: Some("settings.zero.no-cap"),
            off: None,
        },
        label: "settings.editor.table-row-lines",
        hint: "settings.editor.table-row-lines.hint",
        factory: "0",
    },
    Setting {
        table: "editor",
        key: "unicode_alarm",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.unicode-alarm",
        hint: "settings.editor.unicode-alarm.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "whitespace",
        group: Group::Marks,
        kind: Kind::Pick(WHITESPACE_WAYS),
        label: "settings.editor.whitespace",
        hint: "settings.editor.whitespace.hint",
        factory: r#""off""#,
    },
    Setting {
        table: "editor",
        key: "whitespace_space_character",
        group: Group::Marks,
        kind: Kind::Text,
        label: "settings.editor.whitespace-space-character",
        hint: "settings.editor.whitespace-space-character.hint",
        factory: "\"\u{22c5}\"",
    },
    Setting {
        table: "editor",
        key: "whitespace_tab_character",
        group: Group::Marks,
        kind: Kind::Text,
        label: "settings.editor.whitespace-tab-character",
        hint: "settings.editor.whitespace-tab-character.hint",
        factory: "\"\u{21e5}\"",
    },
    Setting {
        table: "editor",
        key: "maths_preview",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.maths-preview",
        hint: "settings.editor.maths-preview.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "maths_in_place",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.maths-in-place",
        hint: "settings.editor.maths-in-place.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "heading_folds",
        group: Group::Marks,
        kind: Kind::Tick,
        label: "settings.editor.heading-folds",
        hint: "settings.editor.heading-folds.hint",
        factory: "true",
    },
    // ---- 預覽 --------------------------------------------------------------
    Setting {
        table: "editor",
        key: "preview_fit",
        group: Group::Preview,
        kind: Kind::Pick(EDITOR_PREVIEW_FIT_WAYS),
        label: "settings.editor.preview-fit",
        hint: "settings.editor.preview-fit.hint",
        factory: r#""width""#,
    },
    Setting {
        table: "editor",
        key: "preview_theme",
        group: Group::Preview,
        kind: Kind::Tick,
        label: "settings.editor.preview-theme",
        hint: "settings.editor.preview-theme.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "preview_vertical",
        group: Group::Preview,
        kind: Kind::Tick,
        label: "settings.editor.preview-vertical",
        hint: "settings.editor.preview-vertical.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "preview_font_family",
        group: Group::Preview,
        kind: Kind::Text,
        label: "settings.editor.preview-font-family",
        hint: "settings.editor.preview-font-family.hint",
        factory: r#""""#,
    },
    // ---- 界面 --------------------------------------------------------------
    Setting {
        table: "editor",
        key: "language",
        group: Group::Interface,
        kind: Kind::Pick(EDITOR_LANGUAGE_WAYS),
        label: "settings.editor.language",
        hint: "settings.editor.language.hint",
        factory: r#""auto""#,
    },
    Setting {
        table: "editor",
        key: "scrolloff",
        group: Group::Interface,
        kind: Kind::Count {
            low: 0,
            high: 20,
            zero: None,
            off: None,
        },
        label: "settings.editor.scrolloff",
        hint: "settings.editor.scrolloff.hint",
        factory: "5",
    },
    Setting {
        table: "editor",
        key: "wheel_step",
        group: Group::Interface,
        kind: Kind::Count {
            low: 1,
            high: 10,
            zero: None,
            off: None,
        },
        label: "settings.editor.wheel-step",
        hint: "settings.editor.wheel-step.hint",
        factory: "3",
    },
    Setting {
        table: "editor",
        key: "mouse",
        group: Group::Interface,
        kind: Kind::Tick,
        label: "settings.editor.mouse",
        hint: "settings.editor.mouse.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "picker_browse",
        group: Group::Interface,
        kind: Kind::Tick,
        label: "settings.editor.picker-browse",
        hint: "settings.editor.picker-browse.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "mouse_hover",
        group: Group::Interface,
        kind: Kind::Tick,
        label: "settings.editor.mouse-hover",
        hint: "settings.editor.mouse-hover.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "mouse_hover_text",
        group: Group::Interface,
        kind: Kind::Tick,
        label: "settings.editor.mouse-hover-text",
        hint: "settings.editor.mouse-hover-text.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "mouse_hover_delay",
        group: Group::Interface,
        kind: Kind::Count {
            low: 0,
            high: 5000,
            zero: None,
            off: None,
        },
        label: "settings.editor.mouse-hover-delay",
        hint: "settings.editor.mouse-hover-delay.hint",
        factory: "500",
    },
    Setting {
        table: "editor",
        key: "tabs",
        group: Group::Interface,
        kind: Kind::Pick(EDITOR_TABS_WAYS),
        label: "settings.editor.tabs",
        hint: "settings.editor.tabs.hint",
        factory: r#""auto""#,
    },
    Setting {
        table: "editor",
        key: "icons",
        group: Group::Interface,
        kind: Kind::Pick(EDITOR_ICONS_WAYS),
        label: "settings.editor.icons",
        hint: "settings.editor.icons.hint",
        factory: r#""none""#,
    },
    Setting {
        table: "editor",
        key: "command_line",
        group: Group::Interface,
        kind: Kind::Tick,
        label: "settings.editor.command-line",
        hint: "settings.editor.command-line.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "status_count",
        group: Group::Interface,
        kind: Kind::Pick(EDITOR_STATUS_COUNT_WAYS),
        label: "settings.editor.status-count",
        hint: "settings.editor.status-count.hint",
        factory: r#""text""#,
    },
    Setting {
        table: "editor",
        key: "inactive_status",
        group: Group::Interface,
        kind: Kind::Pick(EDITOR_INACTIVE_STATUS_WAYS),
        label: "settings.editor.inactive-status",
        hint: "settings.editor.inactive-status.hint",
        factory: r#""line""#,
    },
    Setting {
        table: "editor",
        key: "hud",
        group: Group::Interface,
        kind: Kind::Pick(EDITOR_HUD_WAYS),
        label: "settings.editor.hud",
        hint: "settings.editor.hud.hint",
        factory: r#""full""#,
    },
    Setting {
        table: "editor",
        key: "key_menu_delay",
        group: Group::Interface,
        kind: Kind::Count {
            low: 0,
            high: 5000,
            zero: Some("settings.zero.at-once"),
            off: Some("settings.below-zero.never"),
        },
        label: "settings.editor.key-menu-delay",
        hint: "settings.editor.key-menu-delay.hint",
        factory: "500",
    },
    Setting {
        table: "editor",
        key: "char_info",
        group: Group::Interface,
        kind: Kind::Tick,
        label: "settings.editor.char-info",
        hint: "settings.editor.char-info.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "signature",
        group: Group::Interface,
        kind: Kind::Tick,
        label: "settings.editor.signature",
        hint: "settings.editor.signature.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "sidebar_buttons",
        group: Group::Interface,
        kind: Kind::Tick,
        label: "settings.editor.sidebar-buttons",
        hint: "settings.editor.sidebar-buttons.hint",
        factory: "true",
    },
    Setting {
        table: "panel",
        key: "rounded",
        group: Group::Interface,
        kind: Kind::Tick,
        label: "settings.panel.rounded",
        hint: "settings.panel.rounded.hint",
        factory: "true",
    },
    // ---- 配色 --------------------------------------------------------------
    Setting {
        table: "theme",
        key: "name",
        group: Group::Colours,
        kind: Kind::PickOr(THEME_NAMES),
        label: "settings.theme.name",
        hint: "settings.theme.name.hint",
        factory: r#""ink""#,
    },
    Setting {
        table: "theme",
        key: "mode",
        group: Group::Colours,
        kind: Kind::Pick(THEME_MODE_WAYS),
        label: "settings.theme.mode",
        hint: "settings.theme.mode.hint",
        factory: r#""auto""#,
    },
    Setting {
        table: "theme",
        key: "ground",
        group: Group::Colours,
        kind: Kind::Pick(THEME_GROUND_WAYS),
        label: "settings.theme.ground",
        hint: "settings.theme.ground.hint",
        factory: r#""paint""#,
    },
    Setting {
        table: "theme",
        key: "status_bar",
        group: Group::Colours,
        kind: Kind::Pick(THEME_STATUS_BAR_WAYS),
        label: "settings.theme.status-bar",
        hint: "settings.theme.status-bar.hint",
        factory: r#""sunken""#,
    },
    Setting {
        table: "theme",
        key: "fill",
        group: Group::Colours,
        kind: Kind::Tick,
        label: "settings.theme.fill",
        hint: "settings.theme.fill.hint",
        factory: "false",
    },
    Setting {
        table: "theme",
        key: "inactive",
        group: Group::Colours,
        kind: Kind::Count {
            low: 50,
            high: 100,
            zero: None,
            off: None,
        },
        label: "settings.theme.inactive",
        hint: "settings.theme.inactive.hint",
        factory: "100",
    },
    Setting {
        table: "theme",
        key: "focus",
        group: Group::Colours,
        kind: Kind::Count {
            low: 10,
            high: 100,
            zero: None,
            off: None,
        },
        label: "settings.theme.focus",
        hint: "settings.theme.focus.hint",
        factory: "50",
    },
    // ---- 輸入法 ------------------------------------------------------------
    Setting {
        table: "ime",
        key: "scheme",
        group: Group::Ime,
        kind: Kind::PickOr(SCHEME_NAMES),
        label: "settings.ime.scheme",
        hint: "settings.ime.scheme.hint",
        factory: r#""pinyin""#,
    },
    // **上屏方式也有一行**：`[ime]` 那一張表上的每一格設置頁上都有，`commit`
    // 不只走命令與配置檔。出廠「未設」，同
    // `ImeConfig::commit` 是 `Option<String>`：不寫就由方案自己定。
    Setting {
        table: "ime",
        key: "commit",
        group: Group::Ime,
        kind: Kind::Pick(IME_COMMIT_WAYS),
        label: "settings.ime.commit",
        hint: "settings.ime.commit.hint",
        factory: r#""default""#,
    },
    Setting {
        table: "ime",
        key: "charset",
        group: Group::Ime,
        kind: Kind::Pick(IME_CHARSETS),
        label: "settings.ime.charset",
        hint: "settings.ime.charset.hint",
        factory: r#""all""#,
    },
    Setting {
        table: "ime",
        key: "charset_sort",
        group: Group::Ime,
        kind: Kind::Pick(IME_CHARSET_SORTS),
        label: "settings.ime.charset-sort",
        hint: "settings.ime.charset-sort.hint",
        factory: r#""common""#,
    },
    // **單字派兩行**，同 Yume：逐字與整句各一份，出廠一個字詞同出、一個嚴格單字。
    Setting {
        table: "ime",
        key: "single_char",
        group: Group::Ime,
        kind: Kind::Pick(IME_SINGLE_CHARS),
        label: "settings.ime.single-char",
        hint: "settings.ime.single-char.hint",
        factory: r#""both""#,
    },
    Setting {
        table: "ime",
        key: "sentence_single_char",
        group: Group::Ime,
        kind: Kind::Pick(IME_SINGLE_CHARS),
        label: "settings.ime.sentence-single-char",
        hint: "settings.ime.sentence-single-char.hint",
        factory: r#""strict""#,
    },
    Setting {
        table: "ime",
        key: "start",
        group: Group::Ime,
        kind: Kind::Tick,
        label: "settings.ime.start",
        hint: "settings.ime.start.hint",
        factory: "false",
    },
    // **Off at the factory**: yumete reads the Yume app's words, order and
    // pins and writes nothing of its own until this is ticked.
    Setting {
        table: "ime",
        key: "learn",
        group: Group::Ime,
        kind: Kind::Tick,
        label: "settings.ime.learn",
        hint: "settings.ime.learn.hint",
        factory: "false",
    },
    Setting {
        table: "ime",
        key: "system",
        group: Group::Ime,
        kind: Kind::Pick(IME_SYSTEM_WAYS),
        label: "settings.ime.system",
        hint: "settings.ime.system.hint",
        factory: r#""auto""#,
    },
    Setting {
        table: "ime",
        key: "others",
        group: Group::Ime,
        kind: Kind::Pick(IME_OTHERS_WAYS),
        label: "settings.ime.others",
        hint: "settings.ime.others.hint",
        factory: r#""off""#,
    },
    // **候選欄那幾項歸「輸入法」，不歸「界面」**：一個從不用 Yume 輸入法的英文
    // 用戶在「界面」那一頁看見它們會不知所云。擺在 `ime.*` 後面，因為「用
    // 哪一張碼表」是先問的那一句。
    //
    // Warning: **`panel.rounded` 没跟過來**，它不只管候選欄：`panel.rs` 那一支
    // 畫的是編輯器自己每一扇浮動面板（`空格` which-key、腳注、`:write` 核驗、
    // 命令行、`:` 選單），候選欄只是它的第二個讀者。判準就是這一條。
    Setting {
        table: "panel",
        key: "display",
        group: Group::Ime,
        kind: Kind::Pick(PANEL_DISPLAY_WAYS),
        label: "settings.panel.display",
        hint: "settings.panel.display.hint",
        factory: r#""box""#,
    },
    Setting {
        table: "panel",
        key: "inline_preedit",
        group: Group::Ime,
        kind: Kind::Pick(PANEL_PREEDIT_WAYS),
        label: "settings.panel.inline-preedit",
        hint: "settings.panel.inline-preedit.hint",
        factory: r#""off""#,
    },
    Setting {
        table: "panel",
        key: "page_size",
        group: Group::Ime,
        kind: Kind::Count {
            low: 1,
            high: 9,
            zero: None,
            off: None,
        },
        label: "settings.panel.page-size",
        hint: "settings.panel.page-size.hint",
        factory: "6",
    },
    Setting {
        table: "panel",
        key: "markers",
        group: Group::Ime,
        kind: Kind::Text,
        label: "settings.panel.markers",
        hint: "settings.panel.markers.hint",
        factory: r#""１２３４５６７８９""#,
    },
    Setting {
        table: "ime",
        key: "annotation",
        // **注解歸「輸入法」，不歸「標記」**。它只在打字的時候
        // 說得上話，而且撐寬每一條候選——那是候選欄的事；「標記」問的是稿子自己
        // 畫出什麼（注音、詞界、縮排提示）。`PickOr`: a mode the config adds
        // is typed by name.
        group: Group::Ime,
        kind: Kind::PickOr(IME_ANNOTATION_WAYS),
        label: "settings.ime.annotation",
        hint: "settings.ime.annotation.hint",
        factory: r#""off""#,
    },
    Setting {
        table: "ime",
        key: "annotation_modes",
        group: Group::Ime,
        kind: Kind::Page,
        label: "settings.ime.annotation-modes",
        hint: "settings.ime.annotation-modes.hint",
        factory: "{}",
    },
    // ---- 編輯 --------------------------------------------------------------
    Setting {
        table: "editor",
        key: "word_completion",
        group: Group::Editing,
        kind: Kind::Count {
            low: 0,
            high: 20,
            zero: Some("settings.zero.off"),
            off: None,
        },
        label: "settings.editor.word-completion",
        hint: "settings.editor.word-completion.hint",
        factory: "7",
    },
    Setting {
        table: "editor",
        key: "completion_page_size",
        group: Group::Editing,
        kind: Kind::Count {
            low: 1,
            high: 20,
            zero: None,
            off: None,
        },
        label: "settings.editor.completion-page-size",
        hint: "settings.editor.completion-page-size.hint",
        factory: "6",
    },
    Setting {
        table: "editor",
        key: "signature_help_docs",
        group: Group::Editing,
        kind: Kind::Tick,
        label: "settings.editor.signature-help-docs",
        hint: "settings.editor.signature-help-docs.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "auto_pairs",
        group: Group::Editing,
        kind: Kind::Pick(EDITOR_AUTO_PAIRS_WAYS),
        label: "settings.editor.auto-pairs",
        hint: "settings.editor.auto-pairs.hint",
        factory: r#""basic""#,
    },
    Setting {
        table: "editor",
        key: "undo_steps",
        group: Group::Editing,
        kind: Kind::Pick(EDITOR_UNDO_STEPS_WAYS),
        label: "settings.editor.undo-steps",
        hint: "settings.editor.undo-steps.hint",
        factory: r#""insert""#,
    },
    Setting {
        table: "editor",
        key: "indent_width",
        group: Group::Editing,
        kind: Kind::Count {
            low: 1,
            high: 16,
            zero: None,
            off: None,
        },
        label: "settings.editor.indent-width",
        hint: "settings.editor.indent-width.hint",
        factory: "4",
    },
    Setting {
        table: "editor",
        key: "tab_width",
        group: Group::Editing,
        kind: Kind::Count {
            low: 1,
            high: 16,
            zero: None,
            off: None,
        },
        label: "settings.editor.tab-width",
        hint: "settings.editor.tab-width.hint",
        factory: "8",
    },
    Setting {
        table: "editor",
        key: "tab_inserts",
        group: Group::Editing,
        kind: Kind::Pick(EDITOR_TAB_INSERTS_WAYS),
        label: "settings.editor.tab-inserts",
        hint: "settings.editor.tab-inserts.hint",
        factory: r#""spaces""#,
    },
    Setting {
        table: "editor",
        key: "smart_case",
        group: Group::Editing,
        kind: Kind::Tick,
        label: "settings.editor.smart-case",
        hint: "settings.editor.smart-case.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "fuzzy_search",
        group: Group::Editing,
        kind: Kind::Tick,
        label: "settings.editor.fuzzy-search",
        hint: "settings.editor.fuzzy-search.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "block_comment_lines",
        group: Group::Editing,
        kind: Kind::Tick,
        label: "settings.editor.block-comment-lines",
        hint: "settings.editor.block-comment-lines.hint",
        factory: "true",
    },
    // Ghost text: a local model's guess after the caret.
    Setting {
        table: "ghost_text",
        key: "on",
        group: Group::Editing,
        kind: Kind::Tick,
        label: "settings.ghost-text.on",
        hint: "settings.ghost-text.on.hint",
        factory: "false",
    },
    Setting {
        table: "ghost_text",
        key: "server",
        group: Group::Editing,
        kind: Kind::Pick(GHOST_SERVER_WAYS),
        label: "settings.ghost-text.server",
        hint: "settings.ghost-text.server.hint",
        factory: r#""llama""#,
    },
    Setting {
        table: "ghost_text",
        key: "endpoint",
        group: Group::Editing,
        kind: Kind::Text,
        label: "settings.ghost-text.endpoint",
        hint: "settings.ghost-text.endpoint.hint",
        factory: r#""http://127.0.0.1:8080""#,
    },
    Setting {
        table: "ghost_text",
        key: "model",
        group: Group::Editing,
        kind: Kind::Text,
        label: "settings.ghost-text.model",
        hint: "settings.ghost-text.model.hint",
        factory: r#""""#,
    },
    Setting {
        table: "ghost_text",
        key: "pause",
        group: Group::Editing,
        kind: Kind::Count {
            low: 100,
            high: 5000,
            zero: None,
            off: None,
        },
        label: "settings.ghost-text.pause",
        hint: "settings.ghost-text.pause.hint",
        factory: "500",
    },
    Setting {
        table: "ghost_text",
        key: "infill",
        group: Group::Editing,
        kind: Kind::Tick,
        label: "settings.ghost-text.infill",
        hint: "settings.ghost-text.infill.hint",
        factory: "false",
    },
    // ---- 文件 --------------------------------------------------------------
    Setting {
        table: "editor",
        key: "reload_auto",
        group: Group::Files,
        kind: Kind::Tick,
        label: "settings.editor.reload-auto",
        hint: "settings.editor.reload-auto.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "autosave",
        group: Group::Files,
        kind: Kind::Tick,
        label: "settings.editor.autosave",
        hint: "settings.editor.autosave.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "session",
        group: Group::Files,
        kind: Kind::Tick,
        label: "settings.editor.session",
        hint: "settings.editor.session.hint",
        factory: "false",
    },
    Setting {
        table: "editor",
        key: "remember",
        group: Group::Files,
        kind: Kind::Tick,
        label: "settings.editor.remember",
        hint: "settings.editor.remember.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "history",
        group: Group::Files,
        kind: Kind::Tick,
        label: "settings.editor.history",
        hint: "settings.editor.history.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "insert_final_newline",
        group: Group::Files,
        kind: Kind::Tick,
        label: "settings.editor.insert-final-newline",
        hint: "settings.editor.insert-final-newline.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "modeline",
        group: Group::Files,
        kind: Kind::Tick,
        label: "settings.editor.modeline",
        hint: "settings.editor.modeline.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "editorconfig",
        group: Group::Files,
        kind: Kind::Tick,
        label: "settings.editor.editorconfig",
        hint: "settings.editor.editorconfig.hint",
        factory: "true",
    },
    // ---- 導出 --------------------------------------------------------------
    // The export: what only shows once a file is written out,
    // and nothing of the editing window's.
    Setting {
        table: "export",
        key: "vertical",
        group: Group::Export,
        kind: Kind::Tick,
        label: "settings.export.vertical",
        hint: "settings.export.vertical.hint",
        factory: "false",
    },
    Setting {
        table: "export",
        key: "vertical_latin",
        group: Group::Export,
        kind: Kind::Pick(EXPORT_VERTICAL_LATIN_WAYS),
        label: "settings.export.vertical-latin",
        hint: "settings.export.vertical-latin.hint",
        factory: r#""turn""#,
    },
    Setting {
        table: "export",
        key: "hanging",
        group: Group::Export,
        kind: Kind::Tick,
        label: "settings.export.hanging",
        hint: "settings.export.hanging.hint",
        factory: "false",
    },
    Setting {
        table: "export",
        key: "page",
        group: Group::Export,
        kind: Kind::Text,
        label: "settings.export.page",
        hint: "settings.export.page.hint",
        factory: r#""a5""#,
    },
    Setting {
        table: "export",
        key: "font_family",
        group: Group::Export,
        kind: Kind::Text,
        label: "settings.export.font-family",
        hint: "settings.export.font-family.hint",
        factory: r#"'-apple-system, BlinkMacSystemFont, "Segoe WPC", "Segoe UI", system-ui, "Ubuntu", "Droid Sans", sans-serif'"#,
    },
    Setting {
        table: "export",
        key: "ruby_html",
        group: Group::Export,
        kind: Kind::Tick,
        label: "settings.export.ruby-html",
        hint: "settings.export.ruby-html.hint",
        factory: "true",
    },
    Setting {
        table: "export",
        key: "ruby_typst",
        group: Group::Export,
        kind: Kind::Tick,
        label: "settings.export.ruby-typst",
        hint: "settings.export.ruby-typst.hint",
        factory: "true",
    },
    Setting {
        table: "export",
        key: "ruby_markdown",
        group: Group::Export,
        kind: Kind::Tick,
        label: "settings.export.ruby-markdown",
        hint: "settings.export.ruby-markdown.hint",
        factory: "true",
    },
    // ---- 鍵位 --------------------------------------------------------------
    Setting {
        table: "keys",
        key: "preset",
        group: Group::Keys,
        kind: Kind::Pick(KEYS_PRESET_WAYS),
        label: "settings.keys.preset",
        hint: "settings.keys.preset.hint",
        factory: r#""helix""#,
    },
    Setting {
        table: "keys",
        key: "flavor",
        group: Group::Keys,
        kind: Kind::Pick(KEYS_FLAVOR_WAYS),
        label: "settings.keys.flavor",
        hint: "settings.keys.flavor.hint",
        factory: r#""basic""#,
    },
    Setting {
        table: "keys",
        key: "flavor_items",
        group: Group::Keys,
        kind: Kind::Page,
        label: "settings.keys.flavor-items",
        hint: "settings.keys.flavor-items.hint",
        factory: "{}",
    },
    Setting {
        table: "keys",
        key: "inherit",
        group: Group::Keys,
        kind: Kind::Tick,
        label: "settings.keys.inherit",
        hint: "settings.keys.inherit.hint",
        factory: "true",
    },
    Setting {
        table: "editor",
        key: "language_key",
        group: Group::Keys,
        kind: Kind::Text,
        label: "settings.editor.language-key",
        hint: "settings.editor.language-key.hint",
        factory: r#""C-\\""#,
    },
    Setting {
        table: "editor",
        key: "which_wrap",
        group: Group::Keys,
        kind: Kind::Text,
        label: "settings.editor.which-wrap",
        hint: "settings.editor.which-wrap.hint",
        factory: r#""b""#,
    },
];

/// **The row under 配色 that opens the theme's colours.** No key of its
/// own: its rows are [`THEME_COLOURS`], drawn by the list in place of its
/// rows ([`crate::panel::Panel::colours`]). Kept out of [`SETTINGS`], which
/// holds one row per key.
pub static THEME_COLOURS_ROW: Setting = Setting {
    table: "theme",
    key: "colours",
    group: Group::Colours,
    kind: Kind::Page,
    label: "settings.theme.colours",
    hint: "settings.theme.colours.hint",
    factory: "{}",
};

/// One of the theme's colours. Its name on the page says what it paints,
/// and its key, as the config file and the themes guide write it, stands
/// on the row's description line; the factory is the theme's own colour
/// ([`crate::panel::Panel::factory_of`]).
const fn colour(key: &'static str, label: &'static str) -> Setting {
    Setting {
        table: "theme",
        key,
        group: Group::Colours,
        kind: Kind::Colour,
        label,
        hint: "settings.theme.colour.hint",
        factory: r#""""#,
    }
}

/// **The theme's twenty-four colours**, twelve and their `_light` twins,
/// in the order the config's `[theme]` lists them.
pub const THEME_COLOURS: &[Setting] = &[
    colour("ink", "settings.theme.colour.ink"),
    colour("paper", "settings.theme.colour.paper"),
    colour("ink_light", "settings.theme.colour.ink-light"),
    colour("paper_light", "settings.theme.colour.paper-light"),
    colour("mark", "settings.theme.colour.mark"),
    colour("mark_light", "settings.theme.colour.mark-light"),
    colour("gold", "settings.theme.colour.gold"),
    colour("gold_light", "settings.theme.colour.gold-light"),
    colour("purple", "settings.theme.colour.purple"),
    colour("purple_light", "settings.theme.colour.purple-light"),
    colour("green", "settings.theme.colour.green"),
    colour("green_light", "settings.theme.colour.green-light"),
    colour("azure", "settings.theme.colour.azure"),
    colour("azure_light", "settings.theme.colour.azure-light"),
    colour("amber", "settings.theme.colour.amber"),
    colour("amber_light", "settings.theme.colour.amber-light"),
    colour("orange", "settings.theme.colour.orange"),
    colour("orange_light", "settings.theme.colour.orange-light"),
    colour("pink", "settings.theme.colour.pink"),
    colour("pink_light", "settings.theme.colour.pink-light"),
    colour("cyan", "settings.theme.colour.cyan"),
    colour("cyan_light", "settings.theme.colour.cyan-light"),
    colour("lime", "settings.theme.colour.lime"),
    colour("lime_light", "settings.theme.colour.lime-light"),
];

/// **還没填進 [`SETTINGS`] 的那些。**
///
/// 一組一組填，這張表跟着縮短。Warning: **它不是「不做」的名單**——那一張是
/// [`NOT_IN_THE_PANEL`]，兩者的區別是「還没輪到」與「有理由不進去」。
#[doc(hidden)]
pub const LATER: &[&str] = &[
    // An ordered list of lanes, each on or off: Yume's panel has a row per
    // lane with up and down; this one has ticks and values only. `Space z g`
    // and `:yume-lanes` put one first meanwhile.
    "ime.lanes",
    // Five ticks for 主單副詞 (two, three, four, longer, the whitelist): a
    // row of ticks of its own, as Yume's 更多詞語功能設置 has. The config holds
    // them meanwhile.
    "ime.word_show",
    // Five kinds, each on or off: a row of ticks of its own, as `word_show`
    // wants. `:view-scrollbar-marks` turns each meanwhile.
    "editor.scrollbar_marks",
    "editor.usage_groups",
    "editor.syntax",
    // Read and dropped: the candidate panel takes the theme's
    // colours, and an old config that still writes these keeps working.
    "panel.ink",
    "panel.paper",
    "ime.data_dirs",
];

/// **有理由不進面板的那幾個。**
///
/// Warning: **判準一（決定性的）：值是一條會被執行的命令行的，不進。**
/// `[editor] screenshot` 是全樹唯一一條經過 shell 的設定——本地配置寫了它會被
/// 當場拒收（`load_reporting`）。`[lsp.*]` 與 `[language.*]` 同理。理由不是
/// 「難畫」，是**一扇設置面板不該變成從選單裏運行任意程序的入口**。
///
/// Warning: **鍵集開放的表是編輯器，不是設置。** `[keys.normal]` 左邊是任意鍵序列、
/// 右邊是動作名／`:命令`／`@一串鍵` 三者之一；`[syntax]` 的鍵是任意擴展名。要做進
/// 面板得有「捕獲任意鍵序列」加「動作名補全」兩個新控件，那是另一個功能。
///
/// Warning: **`segmentation_threshold` 已經退役**，留在結構裏只為了報一句話。
#[doc(hidden)]
pub const NOT_IN_THE_PANEL: &[&str] = &[
    "editor.screenshot",
    "editor.segmentation_threshold",
    // Folded into `word_mark` as its `off`; kept to say so.
    "editor.show_segmentation",
    // Retired: `[ime] annotation` says this; kept to say so.
    "editor.show_chaifen",
    // Retired: both ruby syntaxes are always read; kept to say so.
    "editor.ruby_dialects",
    // **一張表，面板畫不出來**：勾和數字說不完「哪個鍵配哪個動作」。
    // 不進面板的只有它，風味那一格進（它只是一個勾）。
    "keys.normal",
    // The same, for select and Insert mode.
    "keys.select",
    "keys.insert",
    "keys.table",
    // And for a prompt, a picker and a sidebar.
    "keys.prompt",
    "keys.picker",
    "keys.picker_list",
    "keys.sidebar",
    "keys.field",
    "keys.preview",
    // A keymap's own tables, the same shape as the shared ones.
    "keys.helix",
    "keys.vim",
];
